//! What the editor and the key server `rh-license` agree on: the form of an access key, the permit the
//! server signs with Ed25519, the request and the answer that travel between them, and the offline check of
//! a stored permit. No I/O here: the server includes this file as it is.

use serde::{Deserialize, Serialize};

/// Without 0, O, 1 and I, which read alike: 32 signs, five bits each.
pub const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// Signs of a key after `RH-`: fourteen random and one check sign.
pub const KEY_LEN: usize = 15;
/// TLS protocol name of the key server; an editor's shared-editing client is refused in the handshake.
pub const ALPN: &[u8] = b"rh-license/1";
pub const DEFAULT_PORT: u16 = 41415;
/// How long a permit lives unless the server is told otherwise (`permit_hours` in its config).
pub const PERMIT_HOURS: u64 = 32;
/// A clock this much behind the newest time the editor has seen counts as turned back. NTP corrections are
/// seconds; a day saving change does not touch Unix time.
pub const CLOCK_SLACK: u64 = 2 * 3600;
/// Signed bytes start with this, so a permit signature cannot be passed off as anything else.
const DOMAIN: &[u8] = b"rusty-hammer permit v1\n";
const DEVICE_SALT: &str = "rusty-hammer/device/v1";

fn value(c: u8) -> Option<u32> {
    ALPHABET.iter().position(|&a| a == c).map(|p| p as u32)
}

/// Odd weights: any one sign typed wrong changes the sum, and so do most swapped neighbours.
fn check_sign(body: &[u8]) -> u8 {
    let sum: u32 = body.iter().enumerate().map(|(i, &c)| value(c).unwrap_or(0) * (2 * i as u32 + 1)).sum();
    ALPHABET[(sum % 32) as usize]
}

/// A new key from fourteen random bytes (only their low five bits count).
pub fn make_key(random: &[u8; KEY_LEN - 1]) -> String {
    let mut body: Vec<u8> = random.iter().map(|b| ALPHABET[(b & 31) as usize]).collect();
    body.push(check_sign(&body));
    format(&body)
}

fn format(signs: &[u8]) -> String {
    let s = String::from_utf8_lossy(signs);
    format!("RH-{}-{}-{}", &s[0..5], &s[5..10], &s[10..15])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyProblem {
    Empty,
    /// Not fifteen signs after RH.
    Length,
    /// A sign the keys never have; 0, O, 1 and I most likely.
    Sign(char),
    /// The check sign does not match: a typo.
    Typo,
}

/// The key as typed — any case, with or without dashes, spaces and `RH` — in its one written form.
pub fn normalize(typed: &str) -> Result<String, KeyProblem> {
    let mut s: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '—' && *c != '–').collect::<String>().to_uppercase();
    if s.is_empty() {
        return Err(KeyProblem::Empty);
    }
    if s.starts_with("RH") && s.chars().count() == KEY_LEN + 2 {
        s.drain(..2);
    }
    if let Some(c) = s.chars().find(|c| !c.is_ascii() || value(*c as u8).is_none()) {
        if s.chars().count() == KEY_LEN {
            return Err(KeyProblem::Sign(c));
        }
    }
    if s.chars().count() != KEY_LEN {
        return Err(KeyProblem::Length);
    }
    let b = s.as_bytes();
    if check_sign(&b[..KEY_LEN - 1]) != b[KEY_LEN - 1] {
        return Err(KeyProblem::Typo);
    }
    Ok(format(b))
}

/// The last five signs, which is how a key is named on screen.
pub fn tail(key: &str) -> String {
    let k: Vec<char> = key.chars().collect();
    k[k.len().saturating_sub(5)..].iter().collect()
}

/// This computer as the server sees it: SHA-256 of the machine's own identifiers with the program's salt.
/// What goes in never leaves the computer and is not written anywhere.
pub fn device_id(parts: &[&str]) -> String {
    let mut text = String::from(DEVICE_SALT);
    for p in parts {
        text.push('\n');
        text.push_str(p.trim());
    }
    hex(ring::digest::digest(&ring::digest::SHA256, text.to_lowercase().as_bytes()).as_ref())
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// What the server allows: this key on this computer until `until` (Unix seconds, server time).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Permit {
    pub v: u32,
    /// The key's number on the server; the key itself and whom it was given to stay there.
    pub key: u64,
    pub device: String,
    pub issued: u64,
    pub until: u64,
    /// The key's own last day, when it has one.
    #[serde(default)]
    pub key_until: Option<u64>,
}

pub fn signed_bytes(text: &str) -> Vec<u8> {
    [DOMAIN, text.as_bytes()].concat()
}

/// The permit as the server sends it: its JSON text, which is what the signature covers, so the editor
/// never has to write it out again byte for byte.
pub fn permit_text(p: &Permit) -> String {
    serde_json::to_string(p).unwrap_or_default()
}

/// The text is the permit and the signature is the server's.
pub fn verify(public: &[u8], text: &str, sig_hex: &str) -> Option<Permit> {
    let sig = unhex(sig_hex)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public).verify(&signed_bytes(text), &sig).ok()?;
    serde_json::from_str(text).ok()
}

/// Why a stored permit does not let the editor work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lapse {
    /// The signature does not hold: the file was changed, or made by someone else.
    Forged,
    /// Issued for another computer: the file was copied here.
    OtherDevice,
    /// The computer's clock is behind what the editor has already seen.
    ClockBack,
    /// The key's own term is over.
    KeyExpired,
    /// Not renewed in time.
    Expired,
}

/// The offline check at start and while the editor runs. `seen` is the newest time the editor has noted;
/// the permit's own issue time counts as seen too, so deleting the note does not help.
pub fn check(public: &[u8], text: &str, sig: &str, device: &str, now: u64, seen: u64) -> Result<Permit, Lapse> {
    let p = verify(public, text, sig).ok_or(Lapse::Forged)?;
    if p.v != 1 {
        return Err(Lapse::Forged);
    }
    if p.device != device {
        return Err(Lapse::OtherDevice);
    }
    if now + CLOCK_SLACK < seen.max(p.issued) {
        return Err(Lapse::ClockBack);
    }
    if p.key_until.is_some_and(|k| now >= k) {
        return Err(Lapse::KeyExpired);
    }
    if now >= p.until {
        return Err(Lapse::Expired);
    }
    Ok(p)
}

/// One request: the editor asks for a permit for this key on this computer, the first time and on every
/// renewal alike.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    pub key: String,
    pub device: String,
    pub version: String,
}

/// Refusal codes; the editor words them itself, in the reader's language.
pub mod code {
    pub const UNKNOWN: &str = "unknown";
    pub const REVOKED: &str = "revoked";
    pub const EXPIRED: &str = "expired";
    pub const DEVICES: &str = "devices";
    pub const BUSY: &str = "busy";
    pub const BAD: &str = "bad";
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Answer {
    pub ok: bool,
    pub permit: Option<String>,
    pub sig: Option<String>,
    pub code: Option<String>,
    /// For `devices`: on how many computers the key may be.
    pub devices: Option<u32>,
    /// For `busy`: seconds until the next try is taken.
    pub wait_s: Option<u64>,
    /// The server's clock, for telling a wrong local clock from an expired permit.
    pub now: Option<u64>,
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// (year, month, day) of Unix seconds, UTC.
pub fn civil(secs: u64) -> (i64, u32, u32) {
    let z = (secs / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// `YYYY-MM-DD` as the end of that day, UTC: a key «до 2027-01-31» works through the 31st.
pub fn parse_until(s: &str) -> Option<u64> {
    let mut it = s.trim().split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(2000..=9999).contains(&y) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if civil(days as u64 * 86400) != (y, m, d) {
        return None;
    }
    Some((days as u64 + 1) * 86400)
}
