//! The server's own certificate: made once on the first start, kept in `data/tls`. Editors remember its
//! fingerprint, so it must stay the same: deleting the folder makes every editor warn that the server
//! changed.

use std::path::Path;
use std::sync::Arc;

use crate::collab::server::write_durable;
use crate::collab::tls;

pub struct Cert {
    pub config: Arc<rustls::ServerConfig>,
    pub fingerprint: String,
    /// Made just now (the first start).
    pub fresh: bool,
}

pub fn load_or_make(dir: &Path) -> Result<Cert, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (cert_p, key_p) = (dir.join("cert.der"), dir.join("key.der"));
    let mut fresh = false;
    if !cert_p.exists() || !key_p.exists() {
        let mut params = rcgen::CertificateParams::new(vec!["rusty-hammer.server".to_string()]).map_err(|e| e.to_string())?;
        params.distinguished_name.push(rcgen::DnType::CommonName, "Rusty Hammer server");
        // the fingerprint is what is trusted; a certificate that expires would only make editors warn
        params.not_before = rcgen::date_time_ymd(2024, 1, 1);
        params.not_after = rcgen::date_time_ymd(4000, 1, 1);
        let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
        let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
        write_durable(&key_p, &key.serialize_der())?;
        crate::accounts::restrict(&key_p);
        write_durable(&cert_p, cert.der())?;
        let _ = std::fs::write(dir.join("cert.pem"), cert.pem());
        fresh = true;
    }
    let cert = std::fs::read(&cert_p).map_err(|e| format!("{}: {e}", cert_p.display()))?;
    let key = std::fs::read(&key_p).map_err(|e| format!("{}: {e}", key_p.display()))?;
    let fingerprint = tls::fingerprint(&cert);
    let _ = std::fs::write(dir.join("fingerprint.txt"), format!("{}\n{fingerprint}\n", tls::grouped(&fingerprint)));
    Ok(Cert { config: tls::server_config(cert, key)?, fingerprint, fresh })
}
