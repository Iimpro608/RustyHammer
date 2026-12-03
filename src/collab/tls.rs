use std::io::{self, BufRead, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, ring, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, Error, SignatureScheme};

use super::client::{Connected, In, Link};
use super::{proto, sha};

#[derive(Debug)]
struct Certificate {
    fingerprint: OnceLock<String>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Certificate {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let _ = self.fingerprint.set(sha::hex(cert.as_ref()));
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls13_signature(&self, msg: &[u8], cert: &CertificateDer<'_>, signature: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(msg, cert, signature, &self.algorithms)
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("Требуется TLS 1.3".into()))
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn handshake(socket: &mut TcpStream) -> io::Result<(ClientConnection, String)> {
    let provider = ring::default_provider();
    let cert = Arc::new(Certificate { fingerprint: OnceLock::new(), algorithms: provider.signature_verification_algorithms });
    let config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(cert.clone())
        .with_no_client_auth();
    let mut conn = ClientConnection::new(Arc::new(config), ServerName::try_from("rusty-hammer").unwrap()).map_err(io::Error::other)?;
    let timeout = Some(Duration::from_secs(6));
    socket.set_read_timeout(timeout)?;
    socket.set_write_timeout(timeout)?;
    conn.complete_io(socket)?;
    if conn.is_handshaking() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let fingerprint = cert.fingerprint.get().ok_or_else(|| io::Error::other("Сервер не прислал сертификат"))?;
    Ok((conn, fingerprint.clone()))
}

pub(super) fn open(mut socket: TcpStream, addr: &str, known: Option<&str>) -> Result<Connected, String> {
    let (conn, fingerprint) = handshake(&mut socket).map_err(|_| format!(
        "{addr} ответил, но это не сервер Rusty Hammer с паролями (или старая версия): проверьте адрес и порт. Для комнаты с кодом выберите «Подключиться к комнате…»."
    ))?;
    if known != Some(&fingerprint) {
        return Ok(Connected::Trust(fingerprint));
    }
    socket.set_nonblocking(true).map_err(|_| "Не удалось настроить связь с сервером")?;
    let stream = socket.try_clone().map_err(|_| "Не удалось открыть связь с сервером")?;
    let (out_tx, out_rx) = mpsc::channel();
    let (in_tx, in_rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("together-tls".into())
        .spawn(move || {
            if let Err(e) = exchange(conn, socket, out_rx, &in_tx) {
                let why = if e.kind() == io::ErrorKind::InvalidData {
                    "сервер прислал неверные данные"
                } else {
                    "связь с сервером оборвалась"
                };
                let _ = in_tx.send(In::Lost(why.into()));
                crate::idle::wake();
            }
        })
        .map_err(|_| "Не удалось запустить обмен с сервером")?;
    Ok(Connected::Ready(Link { tx: out_tx, rx: Mutex::new(in_rx), stream }))
}

fn exchange(mut conn: ClientConnection, mut socket: TcpStream, out: mpsc::Receiver<Vec<u8>>, input: &mpsc::Sender<In>) -> io::Result<()> {
    let mut frames = Frames::default();
    let mut sending = Vec::new();
    let mut offset = 0;
    let mut reported = Instant::now();
    loop {
        let mut progressed = false;
        let mut partial_frame = false;
        if !conn.wants_write() {
            if offset == sending.len() {
                match out.try_recv() {
                    Ok(next) => {
                        sending = next;
                        offset = 0;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if offset < sending.len() {
                let end = sending.len().min(offset + (64 << 10));
                offset += conn.writer().write(&sending[offset..end])?;
                if offset == sending.len() {
                    sending = Vec::new();
                    offset = 0;
                }
            }
        }
        if conn.wants_write() {
            match conn.write_tls(&mut socket) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(_) => {
                    progressed = true;
                    partial_frame = offset != 0;
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
                Err(e) => return Err(e),
            }
        }
        if conn.wants_read() {
            match conn.read_tls(&mut socket) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => {
                    conn.process_new_packets().map_err(io::Error::other)?;
                    progressed = true;
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
                Err(e) => return Err(e),
            }
        }
        let mut plain = conn.reader();
        loop {
            match plain.fill_buf() {
                Ok([]) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(chunk) => {
                    frames.push(chunk, input)?;
                    partial_frame |= frames.used != 0;
                    let used = chunk.len();
                    plain.consume(used);
                    progressed = true;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        // A large upload can occupy the socket ahead of the next ping for several minutes.
        if partial_frame && reported.elapsed() >= Duration::from_secs(3) {
            input.send(In::Transferring).map_err(|_| io::ErrorKind::BrokenPipe)?;
            reported = Instant::now();
            crate::idle::wake();
        }
        if !progressed {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

/// Record boundaries are unrelated to frame boundaries. Only the current frame owns its body.
#[derive(Default)]
struct Frames {
    header: [u8; 5],
    used: usize,
    want: usize,
    body: Vec<u8>,
}

impl Frames {
    fn push(&mut self, mut bytes: &[u8], input: &mpsc::Sender<In>) -> io::Result<()> {
        while !bytes.is_empty() {
            if self.used < self.header.len() {
                let n = bytes.len().min(self.header.len() - self.used);
                self.header[self.used..self.used + n].copy_from_slice(&bytes[..n]);
                self.used += n;
                bytes = &bytes[n..];
                if self.used < self.header.len() {
                    return Ok(());
                }
                let len = u32::from_le_bytes(self.header[..4].try_into().unwrap());
                if !(1..=proto::MAX_FRAME_DOWN).contains(&len) || !matches!(self.header[4], proto::KIND_JSON | proto::KIND_MAP) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.want = (len - 1) as usize;
                self.body.try_reserve_exact(self.want).map_err(io::Error::other)?;
            }
            let n = bytes.len().min(self.want - self.body.len());
            self.body.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.body.len() == self.want {
                let body = std::mem::take(&mut self.body);
                let frame = match self.header[4] {
                    proto::KIND_MAP => In::Map(body),
                    _ => In::Msg(serde_json::from_slice(&body).map_err(|_| io::ErrorKind::InvalidData)?),
                };
                input.send(frame).map_err(|_| io::ErrorKind::BrokenPipe)?;
                crate::idle::wake();
                self.used = 0;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::proto::{Frame, ToClient, ToServer};
    use std::io::Read;
    use std::net::TcpListener;

    #[test]
    fn fragmented_frames_and_limits() {
        let (tx, rx) = mpsc::channel();
        let mut frames = Frames::default();
        let mut data = proto::encode_json(&ToClient::Ping);
        data.extend(proto::encode(proto::KIND_MAP, b"abc"));
        data.extend(proto::encode(proto::KIND_MAP, b""));
        for byte in data.chunks(1) {
            frames.push(byte, &tx).unwrap();
        }
        assert!(matches!(rx.try_recv(), Ok(In::Msg(ToClient::Ping))));
        assert!(matches!(rx.try_recv(), Ok(In::Map(b)) if b.as_slice() == b"abc"));
        assert!(matches!(rx.try_recv(), Ok(In::Map(b)) if b.is_empty()));
        for (len, kind) in [(0, 0), (proto::MAX_FRAME_DOWN + 1, 1), (1, 2)] {
            let mut header = len.to_le_bytes().to_vec();
            header.push(kind);
            assert!(Frames::default().push(&header, &tx).is_err());
        }
    }

    #[test]
    fn tls_trust_then_duplex_frames() {
        let identity = rcgen::generate_simple_self_signed(vec!["another-name".into()]).unwrap();
        let expected = sha::hex(identity.cert.der().as_ref());
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(identity.key_pair.serialize_der());
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![identity.cert.der().clone()], key.into())
            .unwrap();
        let config = Arc::new(config);
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let wait = Duration::from_secs(10);
        let peer = std::thread::spawn(move || {
            let accept = || {
                let (socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(wait)).unwrap();
                socket.set_write_timeout(Some(wait)).unwrap();
                let conn = rustls::ServerConnection::new(config.clone()).unwrap();
                rustls::StreamOwned::new(conn, socket)
            };
            let mut first = accept();
            let mut byte = [0];
            match first.read(&mut byte) {
                Ok(0) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted | io::ErrorKind::BrokenPipe
                    ) => {}
                other => panic!("unconfirmed connection stayed open or sent data: {other:?}"),
            }
            let mut stream = accept();
            let map = proto::encode(proto::KIND_MAP, &vec![42; 250_000]);
            stream.write_all(&map[..3]).unwrap();
            stream.flush().unwrap();
            assert!(matches!(proto::read_frame(&mut stream, 1024).unwrap(), Frame::Msg(ToServer::Ping)));
            stream.write_all(&map[3..]).unwrap();
            proto::write_json(&mut stream, &ToClient::Ping).unwrap();
            let Frame::Map(upload) = proto::read_frame::<ToServer>(&mut stream, proto::MAX_FRAME_UP).unwrap() else { panic!() };
            assert_eq!(upload, vec![57; 200_000]);
            stream.conn.send_close_notify();
            stream.flush().unwrap();
        });
        let dial = |known| open(TcpStream::connect(addr).unwrap(), &addr.to_string(), known).unwrap();
        let Connected::Trust(seen) = dial(None) else { panic!() };
        assert_eq!(seen, expected);
        let Connected::Ready(link) = dial(Some(&expected)) else { panic!() };
        link.tx.send(proto::encode_json(&ToServer::Ping)).unwrap();
        let rx = link.rx.lock().unwrap();
        assert!(matches!(rx.recv_timeout(wait), Ok(In::Map(b)) if b == vec![42; 250_000]));
        assert!(matches!(rx.recv_timeout(wait), Ok(In::Msg(ToClient::Ping))));
        link.tx.send(proto::encode(proto::KIND_MAP, &vec![57; 200_000])).unwrap();
        assert!(matches!(rx.recv_timeout(wait), Ok(In::Lost(_))));
        peer.join().unwrap();
    }
}
