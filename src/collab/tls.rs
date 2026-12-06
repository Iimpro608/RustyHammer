//! TLS for a standing server reached over the open internet: rustls with the ring provider, TLS 1.3 only.
//!
//! There is no certificate authority between a person and their own server, so the client trusts the server
//! the way SSH does: the first connection shows the certificate's fingerprint (sha256 of its DER) and the
//! editor remembers it; later connections must present the same one. The handshake signature is still
//! checked by rustls, so only the holder of the key can present that certificate.
//!
//! After the handshake one thread per connection owns the TLS state and the socket ([`pump`]); the rest of
//! the code reads and writes plain bytes through [`ChanReader`] and [`ChanWriter`], as it did on a bare
//! `TcpStream`, and shuts the connection down through the raw socket clone.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

/// Both sides name the protocol: a client of another program is refused during the handshake.
pub const ALPN: &[u8] = b"rusty-hammer";
/// A handshake that takes longer than this is dropped.
pub const HANDSHAKE_TIME: Duration = Duration::from_secs(10);
/// How long the pump waits on the socket before it looks at what is waiting to go out.
const TICK: Duration = Duration::from_millis(5);
/// Plain chunks in flight to the pump: past this the writer waits, so a stalled peer slows its own writer
/// instead of filling memory.
const OUT_CHUNKS: usize = 16;
const IN_CHUNKS: usize = 64;

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// sha256 of a certificate's DER, 64 lowercase hex digits.
pub fn fingerprint(der: &[u8]) -> String {
    super::sha::hex(der)
}

/// The fingerprint split in groups of four for reading out loud or comparing by eye.
pub fn grouped(fp: &str) -> String {
    fp.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect::<Vec<_>>().join(" ")
}

pub fn server_config(cert_der: Vec<u8>, key_der: Vec<u8>) -> Result<Arc<rustls::ServerConfig>, String> {
    server_config_as(cert_der, key_der, ALPN)
}

/// [`server_config`] for another protocol on the same kind of connection (the key server).
pub fn server_config_as(cert_der: Vec<u8>, key_der: Vec<u8>, alpn: &[u8]) -> Result<Arc<rustls::ServerConfig>, String> {
    let key = PrivateKeyDer::try_from(key_der).map_err(|e| format!("ключ сервера: {e}"))?;
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(cert_der)], key)
        .map_err(|e| format!("сертификат сервера: {e}"))?;
    cfg.alpn_protocols = vec![alpn.to_vec()];
    // the map goes in one frame: rustls takes all of it and the pump writes it out
    cfg.send_tls13_tickets = 0;
    Ok(Arc::new(cfg))
}

#[derive(Debug)]
struct Pinned {
    /// The fingerprint the editor remembered for this address, if any.
    known: Option<String>,
    seen: std::sync::Mutex<Option<String>>,
    algs: rustls::crypto::WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let fp = fingerprint(end.as_ref());
        *self.seen.lock().unwrap() = Some(fp.clone());
        match &self.known {
            Some(k) if !k.eq_ignore_ascii_case(&fp) => Err(rustls::Error::General(CHANGED.into())),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 не используется".into()))
    }

    fn verify_tls13_signature(&self, msg: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(msg, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

const CHANGED: &str = "rh-fingerprint-changed";

#[derive(Debug, Clone, PartialEq)]
pub enum ConnectError {
    /// The server shows another certificate than the one remembered: maybe it was set up again, maybe
    /// someone stands in between. Nothing was sent.
    Changed { was: String, now: String },
    /// The other side does not speak TLS or this protocol (an old editor's room, another program).
    NotTls(String),
    /// The network: refused, timed out, cut.
    Net(String),
}

/// A connection after the handshake.
pub struct Stream {
    pub reader: ChanReader,
    pub writer: ChanWriter,
    /// For shutting the connection down from any thread.
    pub raw: TcpStream,
    /// The server's certificate fingerprint.
    pub fingerprint: String,
}

/// Client side: TLS over an open TCP connection, the server checked against `known`. The fingerprint is
/// in the result also when it was not known before: the caller decides whether to trust it before it
/// sends anything.
pub fn connect(sock: TcpStream, known: Option<&str>, read_timeout: Duration) -> Result<Stream, ConnectError> {
    connect_as(sock, known, read_timeout, ALPN)
}

/// [`connect`] naming another protocol.
pub fn connect_as(sock: TcpStream, known: Option<&str>, read_timeout: Duration, alpn: &[u8]) -> Result<Stream, ConnectError> {
    let prov = provider();
    let verifier = Arc::new(Pinned { known: known.map(str::to_string), seen: Default::default(), algs: prov.signature_verification_algorithms });
    let mut cfg = rustls::ClientConfig::builder_with_provider(prov)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| ConnectError::NotTls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier.clone())
        .with_no_client_auth();
    cfg.alpn_protocols = vec![alpn.to_vec()];
    cfg.resumption = rustls::client::Resumption::disabled();
    // the address is typed as ip:port; the name inside the certificate is not what is checked
    let name = ServerName::try_from("rusty-hammer.server").map_err(|e| ConnectError::NotTls(e.to_string()))?;
    let conn = rustls::ClientConnection::new(Arc::new(cfg), name).map_err(|e| ConnectError::NotTls(e.to_string()))?;
    let mut conn = rustls::Connection::Client(conn);
    let mut s = sock;
    let r = handshake(&mut conn, &mut s);
    let seen = verifier.seen.lock().unwrap().clone();
    if let Err(e) = r {
        if e.contains(CHANGED) {
            return Err(ConnectError::Changed { was: known.unwrap_or_default().to_string(), now: seen.unwrap_or_default() });
        }
        return Err(if seen.is_none() { ConnectError::NotTls(e) } else { ConnectError::Net(e) });
    }
    let fp = seen.ok_or_else(|| ConnectError::NotTls("сервер не показал сертификат".into()))?;
    if conn.alpn_protocol() != Some(alpn) {
        return Err(ConnectError::NotTls("это не сервер Rusty Hammer".into()));
    }
    start(s, conn, fp, read_timeout).map_err(ConnectError::Net)
}

/// Server side: the handshake of one accepted connection; run it off the accept loop.
pub fn accept(sock: TcpStream, cfg: Arc<rustls::ServerConfig>, read_timeout: Duration) -> Result<Stream, String> {
    let offered = cfg.alpn_protocols.clone();
    let conn = rustls::ServerConnection::new(cfg).map_err(|e| e.to_string())?;
    let mut conn = rustls::Connection::Server(conn);
    let mut s = sock;
    handshake(&mut conn, &mut s)?;
    if !conn.alpn_protocol().is_some_and(|p| offered.iter().any(|a| a == p)) {
        return Err("клиент не назвал протокол".into());
    }
    start(s, conn, String::new(), read_timeout)
}

/// The socket with one deadline for the whole handshake: a peer sending a byte now and then must not keep
/// it open (complete_io loops on its own until the handshake ends).
struct Deadline<'a> {
    sock: &'a mut TcpStream,
    until: std::time::Instant,
}

impl Deadline<'_> {
    fn left(&self) -> std::io::Result<Duration> {
        let left = self.until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "рукопожатие TLS не закончилось вовремя"));
        }
        Ok(left)
    }
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.left()?;
        self.sock.set_read_timeout(Some(left))?;
        self.sock.read(buf)
    }
}

impl Write for Deadline<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let left = self.left()?;
        self.sock.set_write_timeout(Some(left))?;
        self.sock.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.sock.flush()
    }
}

fn handshake(conn: &mut rustls::Connection, sock: &mut TcpStream) -> Result<(), String> {
    let mut sock = Deadline { sock, until: std::time::Instant::now() + HANDSHAKE_TIME };
    while conn.is_handshaking() {
        match conn.complete_io(&mut sock) {
            Ok((0, 0)) if conn.is_handshaking() => return Err("соединение закрыто во время рукопожатия".into()),
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

fn start(sock: TcpStream, mut conn: rustls::Connection, fingerprint: String, read_timeout: Duration) -> Result<Stream, String> {
    // the whole of a big frame goes into rustls at once; the writer's channel limits how much waits
    conn.set_buffer_limit(None);
    let raw = sock.try_clone().map_err(|e| e.to_string())?;
    let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(OUT_CHUNKS);
    let (in_tx, in_rx) = mpsc::sync_channel::<Vec<u8>>(IN_CHUNKS);
    std::thread::Builder::new().name("tls-pump".into()).spawn(move || pump(sock, conn, out_rx, in_tx)).map_err(|e| e.to_string())?;
    Ok(Stream { reader: ChanReader { rx: in_rx, cur: Vec::new(), pos: 0, timeout: read_timeout }, writer: ChanWriter { tx: Some(out_tx) }, raw, fingerprint })
}

/// Owns the TLS state and the socket: moves plain bytes in from the writer, encrypted bytes out to the
/// socket, and decrypted bytes from the socket to the reader, until either side closes.
fn pump(mut sock: TcpStream, mut conn: rustls::Connection, out_rx: Receiver<Vec<u8>>, in_tx: SyncSender<Vec<u8>>) {
    let _ = sock.set_read_timeout(Some(TICK));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(30)));
    let mut closing = false;
    let mut buf = vec![0u8; 64 << 10];
    loop {
        loop {
            match out_rx.try_recv() {
                Ok(b) => {
                    if conn.writer().write_all(&b).is_err() {
                        return finish(&mut sock);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    closing = true;
                    break;
                }
            }
        }
        while conn.wants_write() {
            match conn.write_tls(&mut sock) {
                Ok(_) => {}
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => continue,
                Err(_) => return finish(&mut sock),
            }
        }
        if closing {
            conn.send_close_notify();
            while conn.wants_write() {
                if conn.write_tls(&mut sock).is_err() {
                    break;
                }
            }
            return finish(&mut sock);
        }
        match conn.read_tls(&mut sock) {
            Ok(0) => return finish(&mut sock),
            Ok(_) => {
                if conn.process_new_packets().is_err() {
                    // rustls queued an alert: say it, then close
                    while conn.wants_write() {
                        if conn.write_tls(&mut sock).is_err() {
                            break;
                        }
                    }
                    return finish(&mut sock);
                }
                loop {
                    match conn.reader().read(&mut buf) {
                        Ok(0) => return finish(&mut sock),
                        Ok(n) => {
                            if in_tx.send(buf[..n].to_vec()).is_err() {
                                return finish(&mut sock);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(_) => return finish(&mut sock),
                    }
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
            Err(_) => return finish(&mut sock),
        }
    }
}

fn finish(sock: &mut TcpStream) {
    let _ = sock.shutdown(std::net::Shutdown::Both);
}

/// Plain bytes coming out of a TLS connection. A read waits at most `timeout`, then fails as a socket with
/// that read timeout would; the end of the connection reads as the end of the stream.
pub struct ChanReader {
    rx: Receiver<Vec<u8>>,
    cur: Vec<u8>,
    pos: usize,
    timeout: Duration,
}

impl Read for ChanReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.pos >= self.cur.len() {
            match self.rx.recv_timeout(self.timeout) {
                Ok(b) => {
                    self.cur = b;
                    self.pos = 0;
                }
                Err(RecvTimeoutError::Timeout) => return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "nothing came in time")),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
        let n = out.len().min(self.cur.len() - self.pos);
        out[..n].copy_from_slice(&self.cur[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Plain bytes going into a TLS connection; dropping it closes the connection after what was written.
pub struct ChanWriter {
    tx: Option<SyncSender<Vec<u8>>>,
}

impl Write for ChanWriter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let tx = self.tx.as_ref().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        tx.send(b.to_vec()).map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(b.len())
    }

    fn write_all(&mut self, b: &[u8]) -> std::io::Result<()> {
        self.write(b).map(|_| ())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn cert() -> (Vec<u8>, Vec<u8>) {
        let c = rcgen::generate_simple_self_signed(vec!["rusty-hammer.server".to_string()]).unwrap();
        (c.cert.der().to_vec(), c.signing_key.serialize_der())
    }

    /// A server that answers every line with the same line, over TLS.
    fn echo_server(cfg: Arc<rustls::ServerConfig>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let mut errors = Vec::new();
            for _ in 0..3 {
                let (s, _) = l.accept().unwrap();
                match accept(s, cfg.clone(), Duration::from_secs(5)) {
                    Ok(mut st) => {
                        let mut buf = [0u8; 5];
                        if st.reader.read_exact(&mut buf).is_ok() {
                            let _ = st.writer.write_all(&buf);
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    Err(e) => errors.push(e),
                }
            }
            errors
        });
        (port, h)
    }

    #[test]
    fn talks_through_tls_pins_the_certificate_and_refuses_plain_text() {
        let (c, k) = cert();
        let fp = fingerprint(&c);
        let (port, server) = echo_server(server_config(c, k).unwrap());
        // first time: unknown, accepted, fingerprint reported
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut st = connect(s, None, Duration::from_secs(5)).unwrap();
        assert_eq!(st.fingerprint, fp);
        st.writer.write_all(b"hello").unwrap();
        let mut back = [0u8; 5];
        st.reader.read_exact(&mut back).unwrap();
        assert_eq!(&back, b"hello");
        // another remembered fingerprint: refused before anything is sent
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let wrong = "0".repeat(64);
        match connect(s, Some(&wrong), Duration::from_secs(5)) {
            Err(ConnectError::Changed { was, now }) => {
                assert_eq!(was, wrong);
                assert_eq!(now, fp);
            }
            Err(e) => panic!("expected a changed fingerprint, got {e:?}"),
            Ok(_) => panic!("expected a changed fingerprint, got a connection"),
        }
        // a client speaking the plain protocol gets no plain answer
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = crate::collab::proto::write_json(&mut s, &crate::collab::proto::ToServer::Ping);
        let mut got = Vec::new();
        let _ = s.read_to_end(&mut got);
        assert!(!got.windows(2).any(|w| w == b"{\""), "plain JSON came back: {got:?}");
        let errors = server.join().unwrap();
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    #[test]
    fn a_plain_server_is_not_taken_for_a_tls_one() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = crate::collab::proto::write_json(&mut s, &crate::collab::proto::ToClient::Ping);
            std::thread::sleep(Duration::from_millis(300));
        });
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        assert!(matches!(connect(s, None, Duration::from_secs(5)), Err(ConnectError::NotTls(_))));
        h.join().unwrap();
    }
}
