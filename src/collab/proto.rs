//! What editors and the server say to each other over one TCP connection.
//!
//! A frame is a little-endian u32 length, then a kind byte and the body: kind 0 is one JSON message,
//! kind 1 the raw text of a map that the JSON message before it announced. Lengths are checked before
//! anything is read: a stranger that has not given the room code may send only small frames.

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

use crate::doc::{NetKey, NetState};

/// Bumped whenever a message changes meaning; both sides must have the same.
pub const PROTO: u32 = 2;
/// Port the editor offers unless told another; far from the game's 27015/27016.
pub const DEFAULT_PORT: u16 = 41414;
/// Before the room code is checked.
pub const MAX_FRAME_HELLO: u32 = 16 << 10;
/// After it, from an editor: one change can carry many brushes (a move of every brush of a big map is
/// about 20 MB of text).
pub const MAX_FRAME_UP: u32 = 64 << 20;
/// From the server: the map itself goes in one frame.
pub const MAX_FRAME_DOWN: u32 = 512 << 20;
/// More than this many things in one change is not something the editor makes.
pub const MAX_ITEMS: usize = 500_000;
pub const MAX_HOLD: usize = 500_000;
pub const MAX_NAME: usize = 40;
/// Up to 10 people at once, plus a few connections that have not said who they are yet.
pub const MAX_PEOPLE: usize = 10;
pub const MAX_CONNECTIONS: usize = 16;
/// New ids are given in ranges of this size.
pub const LEASE: u64 = 1 << 18;
/// Ids above this do not fit the 32-bit numbers Hammer and the compilers read.
pub const ID_LIMIT: u64 = (1 << 31) - 1;

pub const KIND_JSON: u8 = 0;
pub const KIND_MAP: u8 = 1;

/// This build, as the version check names it.
pub fn build() -> String {
    format!("{} {}", env!("CARGO_PKG_VERSION"), option_env!("WF_BUILD_STAMP").unwrap_or("dev"))
}

/// One change of one thing: its state before (as the sender saw it) and after.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub key: NetKey,
    pub before: NetState,
    pub after: NetState,
}

/// The current state of one thing, as the server holds it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Fact {
    pub key: NetKey,
    pub state: NetState,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Peer {
    pub id: u32,
    pub name: String,
    pub color: [u8; 3],
}

/// A content pack the map uses: what a joining editor must have to see it as the host does.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct PackInfo {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub bytes: u64,
}

/// A drag going on in someone's editor (Bevy space): what they hold is shown moved by it until they let go.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Moving {
    pub t: [f32; 3],
    pub pivot: [f32; 3],
    pub axis: [f32; 3],
    pub angle: f32,
}

impl Moving {
    /// Numbers a real drag can give: inside the largest map, a turn of a few rounds at most.
    pub fn finite(&self) -> bool {
        let near = |v: &f32| v.is_finite() && v.abs() <= 1.0e6;
        self.t.iter().chain(self.pivot.iter()).all(near) && self.axis.iter().all(|v| v.is_finite() && v.abs() <= 2.0) && near(&self.angle) && self.angle.abs() <= 100.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Resume {
    /// The server's history line the editor was on.
    pub line: String,
    /// The last change it had.
    pub seq: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToServer {
    Hello {
        proto: u32,
        build: String,
        name: String,
        /// sha256 of the server's nonce and the room code, in hex: the code itself is not sent.
        proof: String,
        /// Stays the same across reconnects of one editor session.
        session: String,
        #[serde(default)]
        resume: Option<Resume>,
    },
    /// Changes of this editor; `op` counts up per session.
    /// `base`: the last change from the server this editor had when it made this one.
    Op {
        op: u64,
        items: Vec<Item>,
        #[serde(default)]
        base: u64,
    },
    /// Everything this editor has selected now.
    Hold { ids: Vec<u64> },
    /// Where this person looks from: Source position, pitch and yaw.
    Look { pos: [f32; 3], ang: [f32; 2] },
    /// The drag of what this editor holds, a few times a second; none when it ends. Not a change.
    Moving { m: Option<Moving> },
    /// A new range of ids.
    Lease,
    Save,
    /// The server's state of these things (after a change came back refused).
    Facts { keys: Vec<NetKey> },
    Ping,
    Bye,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToClient {
    /// First words of the server, before the editor says who it is.
    Challenge { proto: u32, build: String, nonce: String, map: String },
    /// Not let in, or sent away: `why` is a word for programs, `text` the sentence for the person.
    Refuse { why: String, text: String },
    Welcome {
        you: Peer,
        line: String,
        seq: u64,
        lease: [u64; 2],
        peers: Vec<Peer>,
        holds: Vec<(u32, Vec<u64>)>,
        packs: Vec<PackInfo>,
        /// Present when the editor's own copy can catch up; otherwise a map follows.
        caught_up: Option<CatchUp>,
    },
    /// The map as the server has it at `seq`; its text follows as the next frame.
    /// `asides`: texts kept beside the map (the groups file), by name.
    Map {
        seq: u64,
        name: String,
        bytes: u64,
        #[serde(default)]
        asides: std::collections::BTreeMap<String, String>,
    },
    /// A change accepted from someone else.
    Applied { seq: u64, by: u32, items: Vec<Item> },
    /// Your change went in as `seq`.
    Ack { op: u64, seq: u64 },
    /// Your change did not go in; `facts` are the server's states of everything it named.
    Reject { op: u64, why: String, text: String, facts: Vec<Fact> },
    Holds { peer: u32, ids: Vec<u64> },
    /// Things of your selection someone else holds: id and who.
    Denied { ids: Vec<(u64, u32)> },
    Joined { peer: Peer },
    Left { peer: u32 },
    Look { peer: u32, pos: [f32; 3], ang: [f32; 2] },
    Moving { peer: u32, m: Option<Moving> },
    Lease { range: [u64; 2] },
    Saved { seq: u64, file: String, digest: String, ok: bool, text: String },
    Facts { facts: Vec<Fact> },
    Ping,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CatchUp {
    /// Changes since the editor's last one, in order: its own among them count as accepted.
    pub missed: Vec<(u64, u32, String, u64, Vec<Item>)>,
}

/// One frame read: a message, or a map's text.
pub enum Frame<T> {
    Msg(T),
    Map(Vec<u8>),
}

pub fn write_json<T: Serialize>(w: &mut impl Write, msg: &T) -> std::io::Result<()> {
    let body = serde_json::to_vec(msg).map_err(std::io::Error::other)?;
    write_raw(w, KIND_JSON, &body)
}

pub fn encode_json<T: Serialize>(msg: &T) -> Vec<u8> {
    let body = serde_json::to_vec(msg).unwrap_or_default();
    encode(KIND_JSON, &body)
}

pub fn encode(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 5);
    out.extend_from_slice(&((body.len() + 1) as u32).to_le_bytes());
    out.push(kind);
    out.extend_from_slice(body);
    out
}

pub fn write_raw(w: &mut impl Write, kind: u8, body: &[u8]) -> std::io::Result<()> {
    w.write_all(&encode(kind, body))?;
    w.flush()
}

/// Reads one frame of at most `max` bytes. A frame over the limit or a message that does not parse is
/// an error, and the connection is dropped by the caller.
pub fn read_frame<T: for<'de> Deserialize<'de>>(r: &mut impl Read, max: u32) -> std::io::Result<Frame<T>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len == 0 || len > max {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("frame of {len} bytes")));
    }
    let mut kind = [0u8; 1];
    r.read_exact(&mut kind)?;
    // read in steps so a peer that announces a big frame and then stalls has not made us hold all of it
    let want = (len - 1) as usize;
    let mut body = Vec::with_capacity(want.min(1 << 20));
    let got = r.take(want as u64).read_to_end(&mut body)?;
    if got != want {
        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "frame cut short"));
    }
    match kind[0] {
        KIND_JSON => serde_json::from_slice(&body).map(Frame::Msg).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        KIND_MAP => Ok(Frame::Map(body)),
        k => Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("frame kind {k}"))),
    }
}

/// The proof of the room code for a nonce.
pub fn proof(nonce: &str, code: &str) -> String {
    let code = norm_code(code);
    let mut h = super::sha::Sha256::new();
    h.update(b"rusty-hammer room\0");
    h.update(nonce.as_bytes());
    h.update(b"\0");
    h.update(code.as_bytes());
    let mut d = h.finish();
    // the handshake goes in the clear: every guess at an overheard code costs this many rounds
    for _ in 0..PROOF_ROUNDS {
        let mut h = super::sha::Sha256::new();
        h.update(&d);
        h.update(code.as_bytes());
        d = h.finish();
    }
    d.iter().map(|b| format!("{b:02x}")).collect()
}

const PROOF_ROUNDS: u32 = 100_000;

/// Codes are read out loud and typed by hand: case, spaces and dashes do not count, and letters that look
/// like digits are the digits.
pub fn norm_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect()
}

/// A random number from the system's seeded hasher: enough for codes and nonces, no extra crate.
pub fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    h.finish()
}

/// A room code of six letters and digits that cannot be mistaken for one another.
pub fn new_code() -> String {
    const ABC: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut r = random_u64() ^ random_u64().rotate_left(17);
    (0..8)
        .map(|_| {
            let c = ABC[(r % ABC.len() as u64) as usize] as char;
            r /= ABC.len() as u64;
            c
        })
        .collect()
}

pub fn random_hex(bytes: usize) -> String {
    let mut s = String::new();
    while s.len() < bytes * 2 {
        s.push_str(&format!("{:016x}", random_u64()));
    }
    s.truncate(bytes * 2);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_limits_hold() {
        let mut buf = Vec::new();
        write_json(&mut buf, &ToServer::Ping).unwrap();
        let f: Frame<ToServer> = read_frame(&mut buf.as_slice(), 100).unwrap();
        assert!(matches!(f, Frame::Msg(ToServer::Ping)));
        let mut big = Vec::new();
        big.extend_from_slice(&(1u32 << 30).to_le_bytes());
        assert!(read_frame::<ToServer>(&mut big.as_slice(), MAX_FRAME_UP).is_err());
        let junk = encode(KIND_JSON, b"{\"t\":\"op\",\"op\":\"x\"}");
        assert!(read_frame::<ToServer>(&mut junk.as_slice(), 100).is_err());
        let cut = &encode(KIND_JSON, b"{\"t\":\"ping\"}")[..8];
        assert!(read_frame::<ToServer>(&mut &cut[..], 100).is_err());
    }

    #[test]
    fn codes_read_aloud() {
        assert_eq!(norm_code("ab-c 0o1l"), "ABC0011");
        assert_eq!(proof("n", "abc-def"), proof("n", "ABCDEF"));
        // the same rounds of plain sha256 as any other client would compute them
        assert_eq!(proof("n", "ABCDEF"), "cbd430ed90dc8516ac08a4baca262a3c26b0bae19dc4363750eafbee3741554b");
        assert_ne!(proof("n", "ABCDEF"), proof("m", "ABCDEF"));
        let c = new_code();
        assert_eq!(c.len(), 8);
        assert_eq!(norm_code(&c), c);
    }
}
