//! What editors and the server say to each other over one TCP connection.
//!
//! A frame is a little-endian u32 length, then a kind byte and the body: kind 0 is one JSON message,
//! kind 1 the raw text of a map that the JSON message before it announced, kind 2 a piece of a content
//! file (see `encode_part`). Lengths are checked before anything is read: a stranger that has not given the
//! room code may send only small frames.

use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

use crate::doc::{NetKey, NetState};

/// Bumped whenever a message changes meaning; both sides must have the same. 5: ground strokes as the numbers
/// they changed (`NetKey::Ground`).
pub const PROTO: u32 = 5;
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
pub const KIND_PART: u8 = 2;
/// File bytes in one part frame.
pub const PART_MAX: usize = 256 << 10;
/// A part frame's whole body: hash, offset, bytes.
pub const PART_FRAME: u32 = (PART_MAX + 40 + 1) as u32;
/// Bytes one `Fetch` asks for at most.
pub const FETCH_MAX: u64 = 1 << 20;
/// Files named in one `Offer`.
pub const OFFER_MAX: usize = 4096;

/// This build, as the version check names it.
pub fn build() -> String {
    format!("{} {}", env!("CARGO_PKG_VERSION"), crate::app::version::ID)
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
    /// The account behind this connection on a server with accounts; empty in a room.
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub role: Role,
}

/// What a person may do on a server with accounts. In a room everyone is an editor.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// «Зритель»: sees the map and the others, changes nothing.
    Viewer,
    /// «Редактор»: edits.
    #[default]
    Editor,
    /// «Хозяин»: edits, manages people, sends the map.
    Owner,
}

impl Role {
    pub fn word(self) -> &'static str {
        match self {
            Role::Viewer => "Зритель",
            Role::Editor => "Редактор",
            Role::Owner => "Хозяин",
        }
    }

    pub fn can_edit(self) -> bool {
        self >= Role::Editor
    }
}

/// How a server lets people in.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A room an editor started: one shared code, plain TCP.
    #[default]
    Code,
    /// A standing server: TLS, a name and a password per person.
    Accounts,
}

/// Name and password, sent only inside TLS. With `invite`, the invitation code is redeemed first: a new
/// account of that name (or, for an invitation made by «Сбросить пароль», a new password for its account).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Login {
    pub user: String,
    pub password: String,
    #[serde(default)]
    pub invite: Option<String>,
}

pub const MIN_PASSWORD: usize = 6;
pub const MAX_PASSWORD: usize = 128;
pub const MIN_USER: usize = 2;
pub const MAX_USER: usize = 32;

/// One thing a change touched, for the journal: its key and how a person would call it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ThingRef {
    pub key: NetKey,
    /// «свет», «блок», «настройка мира skyname»…
    pub label: String,
}

/// One line of «кто что сделал».
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct JournalEntry {
    pub seq: u64,
    /// Unix seconds, server clock.
    pub at: u64,
    /// Account name (in a room: the name the person gave).
    pub user: String,
    /// In plain words: «поставил свет», «изменил 3 блока»…
    pub what: String,
    /// At most [`JOURNAL_THINGS`] of them; `more` counts the rest.
    pub things: Vec<ThingRef>,
    #[serde(default)]
    pub more: u32,
    /// Set on a change the server made itself for «Отменить правки этого человека»: whose changes it took back.
    #[serde(default)]
    pub reverts: Option<String>,
}

pub const JOURNAL_THINGS: usize = 20;
pub const JOURNAL_PAGE: u32 = 200;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UserInfo {
    pub name: String,
    pub role: Role,
    pub online: bool,
    pub blocked: bool,
    /// Unix seconds of the last login, 0 never.
    #[serde(default)]
    pub last_seen: u64,
    /// Changes accepted from this person, all time.
    #[serde(default)]
    pub changes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct InviteInfo {
    /// The first characters of the code: the whole code is shown once, when it is made.
    pub hint: String,
    pub role: Role,
    /// An invitation made by «Сбросить пароль» is for this account only.
    #[serde(default)]
    pub for_user: Option<String>,
    /// Unix seconds.
    pub expires: u64,
}

/// What «Хозяин» does to people. Every one is checked on the server; others get `AdminDone { ok: false }`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "a", rename_all = "snake_case")]
pub enum AdminAct {
    /// A new invitation; its code comes back in `AdminDone.invite`.
    Invite { role: Role },
    CancelInvite { hint: String },
    SetRole { user: String, role: Role },
    /// Sends away now; may come back.
    Kick { user: String },
    /// Sends away and refuses every login until unblocked.
    Block { user: String },
    Unblock { user: String },
    /// The old password stops working; an invitation for this account comes back in `AdminDone.invite`.
    ResetPassword { user: String },
    /// Takes back this person's changes newer than `since` (a change number; none: the last `count`, at most
    /// [`REVERT_MAX`]) wherever nobody changed the same things after them. What was taken back and what
    /// not is in `AdminDone.text`.
    Revert {
        user: String,
        #[serde(default)]
        since: Option<u64>,
        #[serde(default)]
        count: Option<u32>,
    },
}

pub const REVERT_MAX: u32 = 1000;

/// One person's list of the server's people and open invitations.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct People {
    pub users: Vec<UserInfo>,
    pub invites: Vec<InviteInfo>,
}

/// A content pack the map uses: what a joining editor must have to see it as the host does.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct PackInfo {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub bytes: u64,
}

/// A file a thing of the map needs, as the editor that has it offers it: game path (lower case, `/`),
/// SHA-256 in hex, size.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FileOffer {
    pub path: String,
    pub hash: String,
    pub bytes: u64,
}

/// Send this file from this byte on.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Want {
    pub hash: String,
    pub from: u64,
}

/// A file the server will not take: `why` for programs, `text` for the person.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Refused {
    pub path: String,
    pub why: String,
    pub text: String,
}

/// One line of the map's shared content. `refused`: the file is not there and why, in words; then `hash`
/// is empty and `user` is who placed the thing that needs it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ContentEntry {
    pub path: String,
    pub hash: String,
    pub bytes: u64,
    pub user: String,
    /// Unix seconds.
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// Still being sent: not on the server's list yet, nothing to fetch, but the thing will get it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coming: bool,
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

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Caps {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ground_size: bool,
}

impl Caps {
    pub fn is_empty(&self) -> bool {
        !self.ground_size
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
        /// On a server with accounts, instead of `proof` (which is then empty).
        #[serde(default)]
        login: Option<Login>,
    },
    /// Changes of this editor; `op` counts up per session.
    /// `base`: the last change from the server this editor had when it made this one.
    /// `strict_base`: when true, the server requires its current seq to equal `base` before applying.
    Op {
        op: u64,
        items: Vec<Item>,
        #[serde(default)]
        base: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        strict_base: bool,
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
    /// «Хозяин» only: the map file follows as the next frame (kind 1). It becomes the server's map; the one
    /// there before goes to the backups. Answer: `Uploaded`.
    Upload { name: String, bytes: u64 },
    /// Lines of «кто что сделал», newest first: older than `before` (a change number), of one person, or of
    /// one thing (its history). Any role. Answer: `Journal`.
    Journal {
        #[serde(default)]
        before: Option<u64>,
        #[serde(default)]
        user: Option<String>,
        #[serde(default)]
        thing: Option<u64>,
        #[serde(default)]
        limit: Option<u32>,
    },
    /// «Хозяин» only. Answer: `People`.
    People,
    /// «Хозяин» only. Answer: `AdminDone`.
    Admin { act: AdminAct },
    /// Any logged-in person, own password. Answer: `AdminDone`.
    Password { old: String, new: String },
    /// «Хозяин» and «Редактор»: files things of the map need; `missing`, files the sender itself lacks.
    /// Answer: `Wanted`. The files then come as part frames, each from where `Wanted` said, in order.
    Offer {
        files: Vec<FileOffer>,
        #[serde(default)]
        missing: Vec<String>,
    },
    /// Any role: up to `FETCH_MAX` bytes of a file of the list from `from`. Answer: part frames, or `NoPart`.
    Fetch { hash: String, from: u64, len: u64 },
    /// «Хозяин» only: takes a line off the map's content list.
    Unshare { path: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToClient {
    /// First words of the server, before the editor says who it is.
    Challenge {
        proto: u32,
        build: String,
        nonce: String,
        map: String,
        #[serde(default)]
        mode: Mode,
        /// The name the server's owner gave it (config `название`); empty in a room.
        #[serde(default)]
        server_name: String,
    },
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
        /// Optional server capabilities; omitted when empty for v5 backwards compatibility.
        #[serde(default, skip_serializing_if = "Caps::is_empty")]
        caps: Caps,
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
    /// A change accepted from someone else. `by` is 0 for a change the server made itself (an owner's
    /// «Отменить правки»); `user` and `at` say whose and when for the journal.
    Applied {
        seq: u64,
        by: u32,
        items: Vec<Item>,
        #[serde(default)]
        user: String,
        #[serde(default)]
        at: u64,
    },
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
    /// Instead of `Welcome`, to «Хозяин» on a server that has no map yet: the connection stays open for
    /// `Upload`. Everyone else gets `Refuse { why: "nomap" }`.
    NoMap,
    Uploaded { ok: bool, text: String },
    Journal { entries: Vec<JournalEntry>, more: bool },
    People { people: People },
    /// The answer to `Admin` and `Password`. `invite`: the code of a new invitation, shown once.
    AdminDone {
        ok: bool,
        text: String,
        #[serde(default)]
        invite: Option<String>,
    },
    /// Someone's role changed while they are here (yours too: then `peer` is your id).
    Role { peer: u32, role: Role },
    /// The map's shared content: all of it after `Welcome` (`full`), later only lines added or changed.
    Contents { entries: Vec<ContentEntry>, full: bool },
    /// Lines the owner took off the list.
    Unshared { paths: Vec<String>, by: String },
    /// The answer to `Offer`.
    Wanted { want: Vec<Want>, refused: Vec<Refused> },
    /// How much of a file being sent the server holds now.
    Got { hash: String, have: u64 },
    /// A file sent in full: kept (`ok`), or thrown away and why.
    Stored { hash: String, ok: bool, text: String },
    /// A `Fetch` that cannot be served.
    NoPart { hash: String, text: String },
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
    /// A piece of a content file; read it with `parse_part`.
    Part(Vec<u8>),
}

/// A part frame: the file's SHA-256, where the bytes start in it, the bytes (at most `PART_MAX`).
pub fn encode_part(hash: &[u8; 32], offset: u64, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(40 + data.len());
    body.extend_from_slice(hash);
    body.extend_from_slice(&offset.to_le_bytes());
    body.extend_from_slice(data);
    encode(KIND_PART, &body)
}

/// The body of a part frame as hash, offset and bytes; None when it is shorter than its head or too long.
pub fn parse_part(body: &[u8]) -> Option<([u8; 32], u64, &[u8])> {
    if body.len() < 40 || body.len() > 40 + PART_MAX {
        return None;
    }
    let hash: [u8; 32] = body[..32].try_into().ok()?;
    let offset = u64::from_le_bytes(body[32..40].try_into().ok()?);
    Some((hash, offset, &body[40..]))
}

/// A SHA-256 in the lower-case hex the messages carry.
pub fn hash_hex(h: &[u8; 32]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// The 32 bytes of a hash written as 64 lower-case hex digits; anything else is None.
pub fn hash_bytes(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return None;
    }
    let mut out = [0u8; 32];
    for (k, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[k * 2..k * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn write_json<T: Serialize>(w: &mut impl Write, msg: &T) -> std::io::Result<()> {
    let body = serde_json::to_vec(msg).map_err(std::io::Error::other)?;
    write_raw(w, KIND_JSON, &body)
}

pub fn encode_json<T: Serialize>(msg: &T) -> Vec<u8> {
    let body = serde_json::to_vec(msg).unwrap_or_default();
    encode(KIND_JSON, &body)
}

/// Exact frame length (`kind` byte + JSON body bytes) checked against `MAX_FRAME_UP`.
pub fn json_frame_len<T: Serialize>(msg: &T) -> Option<usize> {
    serde_json::to_vec(msg).ok().map(|b| b.len() + 1)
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
    if kind[0] == KIND_PART && len > PART_FRAME {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("part frame of {len} bytes")));
    }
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
        KIND_PART if parse_part(&body).is_some() => Ok(Frame::Part(body)),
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
/// Account names are one person whatever the letter case, Cyrillic included.
pub fn same_user(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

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

    #[test]
    fn part_frames_round_trip_and_bad_ones_are_refused() {
        let h = [7u8; 32];
        let buf = encode_part(&h, 5 << 20, b"abc");
        let Frame::Part(body) = read_frame::<ToClient>(&mut buf.as_slice(), PART_FRAME).unwrap() else { panic!() };
        assert_eq!(parse_part(&body), Some((h, 5 << 20, &b"abc"[..])));
        // a head cut short is not a part
        assert!(read_frame::<ToClient>(&mut encode(KIND_PART, &[1u8; 39]).as_slice(), PART_FRAME).is_err());
        // more bytes than a part holds do not pass the frame limit
        let big = encode_part(&h, 0, &vec![0u8; PART_MAX + 1]);
        assert!(read_frame::<ToClient>(&mut big.as_slice(), PART_FRAME).is_err());
        let h = [0xab; 32];
        let hex = hash_hex(&h);
        assert_eq!(hash_bytes(&hex), Some(h));
        assert_eq!(hash_bytes(&hex.to_uppercase()), None);
        assert_eq!(hash_bytes("07"), None);
    }

    #[test]
    fn v5_welcome_caps_and_strict_op_are_backwards_compatible() {
        // An older v5 server omits `caps` from Welcome: defaults to all false.
        let legacy_welcome = br#"{"t":"welcome","you":{"id":1,"name":"A","color":[1,2,3]},"line":"l1","seq":4,"lease":[10,20],"peers":[],"holds":[],"packs":[],"caught_up":null}"#;
        let Frame::Msg(ToClient::Welcome { caps, seq, .. }) = read_frame::<ToClient>(&mut encode(KIND_JSON, legacy_welcome).as_slice(), MAX_FRAME_DOWN).unwrap() else {
            panic!("expected Welcome");
        };
        assert_eq!(seq, 4);
        assert_eq!(caps, Caps { ground_size: false });
        assert!(!caps.ground_size);

        // New Welcome with empty caps omits the `caps` key on the wire.
        let empty = ToClient::Welcome {
            you: Peer { id: 1, name: "A".into(), color: [1, 2, 3], user: String::new(), role: Role::Editor },
            line: "l1".into(),
            seq: 4,
            lease: [10, 20],
            peers: Vec::new(),
            holds: Vec::new(),
            packs: Vec::new(),
            caught_up: None,
            caps: Caps::default(),
        };
        let empty_json = serde_json::to_string(&empty).unwrap();
        assert!(!empty_json.contains("caps"), "{empty_json}");

        // New Welcome with ground_size capability round-trips and can still be parsed by a legacy v5 reader.
        let with_caps = ToClient::Welcome {
            you: Peer { id: 1, name: "A".into(), color: [1, 2, 3], user: String::new(), role: Role::Editor },
            line: "l1".into(),
            seq: 5,
            lease: [10, 20],
            peers: Vec::new(),
            holds: Vec::new(),
            packs: Vec::new(),
            caught_up: None,
            caps: Caps { ground_size: true },
        };
        let bytes = encode_json(&with_caps);
        let Frame::Msg(ToClient::Welcome { caps: got, .. }) = read_frame::<ToClient>(&mut bytes.as_slice(), MAX_FRAME_DOWN).unwrap() else {
            panic!("expected Welcome");
        };
        assert_eq!(got, Caps { ground_size: true });

        #[derive(Deserialize)]
        #[serde(tag = "t", rename_all = "snake_case")]
        enum LegacyToClient {
            Welcome { seq: u64 },
        }
        let Frame::Msg(LegacyToClient::Welcome { seq }) = read_frame::<LegacyToClient>(&mut bytes.as_slice(), MAX_FRAME_DOWN).unwrap() else {
            panic!("legacy v5 client must ignore unknown Welcome.caps");
        };
        assert_eq!(seq, 5);

        // Legacy v5 Op without `strict_base` parses with `strict_base: false`, and normal Op omits it.
        let legacy_op = br#"{"t":"op","op":7,"items":[],"base":3}"#;
        let Frame::Msg(ToServer::Op { op, base, strict_base, .. }) = read_frame::<ToServer>(&mut encode(KIND_JSON, legacy_op).as_slice(), MAX_FRAME_UP).unwrap() else {
            panic!("expected Op");
        };
        assert_eq!((op, base, strict_base), (7, 3, false));

        let normal = ToServer::Op { op: 8, items: Vec::new(), base: 3, strict_base: false };
        let normal_json = serde_json::to_string(&normal).unwrap();
        assert!(!normal_json.contains("strict_base"), "{normal_json}");

        let strict = ToServer::Op { op: 9, items: Vec::new(), base: 5, strict_base: true };
        let strict_bytes = encode_json(&strict);
        assert_eq!(json_frame_len(&strict), Some(strict_bytes.len() - 4));
        let Frame::Msg(ToServer::Op { op, base, strict_base, .. }) = read_frame::<ToServer>(&mut strict_bytes.as_slice(), MAX_FRAME_UP).unwrap() else {
            panic!("expected strict Op");
        };
        assert_eq!((op, base, strict_base), (9, 5, true));
    }
}
