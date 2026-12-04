//! People of the server: names, roles, password hashes (argon2id), invitations, and limits on login
//! attempts. Kept in `data/users.json`, written whole through a file beside it.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use serde::{Deserialize, Serialize};

use crate::collab::proto::{self, AdminAct, InviteInfo, Login, People, Role, UserInfo};
use crate::collab::server::{unix_now, write_durable, Gate, Who};

/// An invitation is good this long.
pub const INVITE_DAYS: u64 = 7;
const INVITE_LEN: usize = 12;
/// Wrong logins from one address before it waits; each further round waits twice as long, up to the cap.
const IP_WRONG: u32 = 5;
const IP_WAIT: Duration = Duration::from_secs(60);
const IP_WAIT_MAX: Duration = Duration::from_secs(15 * 60);
/// Wrong passwords for one name within an hour before that name waits.
const USER_WRONG: u32 = 20;
const USER_WAIT: Duration = Duration::from_secs(15 * 60);
/// Password checks at once: each takes ~19 MB and some tens of milliseconds by design.
const CHECKS_AT_ONCE: usize = 2;
const MAX_INVITES: usize = 100;
const FIRST_START: &str = "первый запуск";
const MAX_USERS: usize = 500;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UserRec {
    name: String,
    role: Role,
    /// PHC string of argon2id; empty after «Сбросить пароль» until the invitation is used.
    hash: String,
    #[serde(default)]
    blocked: bool,
    #[serde(default)]
    created: u64,
    #[serde(default)]
    last_seen: u64,
    #[serde(default)]
    changes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct InviteRec {
    /// sha256 of the code as typed (normalised): the code itself is not kept.
    sha: String,
    hint: String,
    role: Role,
    #[serde(default)]
    for_user: Option<String>,
    expires: u64,
    #[serde(default)]
    made_by: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Store {
    format: u32,
    users: Vec<UserRec>,
    invites: Vec<InviteRec>,
}

#[derive(Default)]
struct Limits {
    /// Address → wrong tries in this round, when the round began, rounds so far, waiting until.
    ip: HashMap<IpAddr, (u32, Instant, u32, Option<Instant>)>,
    /// Name (lower case) → wrong tries within the hour, when the hour began, waiting until.
    user: HashMap<String, (u32, Instant, Option<Instant>)>,
}

pub struct Accounts {
    path: PathBuf,
    store: Mutex<Store>,
    limits: Mutex<Limits>,
    checks: (Mutex<usize>, Condvar),
    dirty: Mutex<bool>,
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("the system gives no random numbers");
    b
}

/// A code read out loud: letters and digits that cannot be mistaken for one another.
pub fn new_code() -> String {
    const ABC: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    // rejection keeps every letter equally likely
    let mut out = String::new();
    while out.len() < INVITE_LEN {
        for b in random_bytes::<32>() {
            if (b as usize) < 256 - 256 % ABC.len() && out.len() < INVITE_LEN {
                out.push(ABC[b as usize % ABC.len()] as char);
            }
        }
    }
    out
}

fn code_sha(code: &str) -> String {
    crate::collab::sha::hex(proto::norm_code(code).as_bytes())
}

pub fn hash_password(pw: &str) -> String {
    let salt = SaltString::encode_b64(&random_bytes::<16>()).expect("salt");
    Argon2::default().hash_password(pw.as_bytes(), &salt).map(|h| h.to_string()).unwrap_or_default()
}

fn password_ok(pw: &str, phc: &str) -> bool {
    PasswordHash::new(phc).is_ok_and(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
}

/// A name a person can be known by: letters, digits, spaces, `-_.`, no spaces at the ends.
pub fn name_ok(n: &str) -> Result<String, String> {
    let n = n.trim();
    let len = n.chars().count();
    if len < proto::MIN_USER || len > proto::MAX_USER {
        return Err(format!("Имя — от {} до {} знаков", proto::MIN_USER, proto::MAX_USER));
    }
    if !n.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.')) || n.contains("  ") {
        return Err("В имени можно буквы, цифры, пробел, точку, дефис и подчёркивание".into());
    }
    Ok(n.to_string())
}

pub fn password_strong(pw: &str) -> Result<(), String> {
    let len = pw.chars().count();
    if len < proto::MIN_PASSWORD {
        return Err(format!("Пароль слишком короткий: нужно не меньше {} знаков", proto::MIN_PASSWORD));
    }
    if len > proto::MAX_PASSWORD {
        return Err(format!("Пароль слишком длинный: не больше {} знаков", proto::MAX_PASSWORD));
    }
    Ok(())
}

impl Accounts {
    pub fn open(path: &Path) -> Result<Accounts, String> {
        let store = match std::fs::read_to_string(path) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{} повреждён: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Store { format: 1, ..Default::default() },
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        Ok(Accounts { path: path.to_path_buf(), store: Mutex::new(store), limits: Mutex::default(), checks: (Mutex::new(0), Condvar::new()), dirty: Mutex::new(false) })
    }

    fn save(&self, s: &Store) -> Result<(), String> {
        let t = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
        write_durable(&self.path, &t)?;
        restrict(&self.path);
        *self.dirty.lock().unwrap() = false;
        Ok(())
    }

    /// Writes counters that changed since the last write.
    pub fn flush(&self) {
        if std::mem::take(&mut *self.dirty.lock().unwrap()) {
            let s = self.store.lock().unwrap();
            let _ = self.save(&s);
        }
    }

    pub fn has_owner(&self) -> bool {
        self.store.lock().unwrap().users.iter().any(|u| u.role == Role::Owner && !u.blocked)
    }

    /// A new first-owner invitation; the earlier ones stop working, since their code may be lost.
    pub fn first_owner_invite(&self) -> Result<String, String> {
        self.store.lock().unwrap().invites.retain(|i| i.made_by != FIRST_START);
        self.invite(Role::Owner, None, FIRST_START)
    }

    /// A new invitation; the code is returned once and not kept.
    pub fn invite(&self, role: Role, for_user: Option<String>, by: &str) -> Result<String, String> {
        let code = new_code();
        let mut s = self.store.lock().unwrap();
        let now = unix_now();
        if s.invites.iter().filter(|i| i.expires > now).count() >= MAX_INVITES {
            return Err(format!("Ждут уже {MAX_INVITES} приглашений: отмените ненужные"));
        }
        s.invites.retain(|i| i.expires > now && (for_user.is_none() || i.for_user.as_deref().map(str::to_lowercase) != for_user.as_deref().map(str::to_lowercase)));
        s.invites.push(InviteRec { sha: code_sha(&code), hint: code[..4].to_string(), role, for_user, expires: now + INVITE_DAYS * 86400, made_by: by.to_string() });
        // written while still locked: two writers must not put an older picture over a newer one
        self.save(&s)?;
        Ok(code)
    }

    pub fn list(&self) -> People {
        self.people(&[])
    }

    /// Waits for a free password check slot; the guard frees it.
    fn slot(&self) -> SlotGuard<'_> {
        let (m, cv) = &self.checks;
        let mut n = m.lock().unwrap();
        while *n >= CHECKS_AT_ONCE {
            n = cv.wait(n).unwrap();
        }
        *n += 1;
        SlotGuard(self)
    }

    /// Ok when this address and name may try now.
    fn may_try(&self, ip: IpAddr, user: &str) -> Result<(), (String, String)> {
        let now = Instant::now();
        let l = self.limits.lock().unwrap();
        if let Some((_, _, _, Some(until))) = l.ip.get(&ip) {
            if *until > now {
                let s = (*until - now).as_secs().max(1);
                return Err(("wait".into(), format!("Слишком много неудачных входов с вашего адреса. Подождите {} и попробуйте снова.", wait_words(s))));
            }
        }
        if let Some((_, _, Some(until))) = l.user.get(&user.to_lowercase()) {
            if *until > now {
                let s = (*until - now).as_secs().max(1);
                return Err(("wait".into(), format!("Слишком много неудачных входов под этим именем. Подождите {} и попробуйте снова.", wait_words(s))));
            }
        }
        Ok(())
    }

    fn name_may_try(&self, user: &str) -> Result<(), (String, String)> {
        let now = Instant::now();
        if let Some((_, _, Some(until))) = self.limits.lock().unwrap().user.get(&user.to_lowercase()) {
            if *until > now {
                let s = (*until - now).as_secs().max(1);
                return Err(("wait".into(), format!("Слишком много неудачных попыток под этим именем. Подождите {} и попробуйте снова.", wait_words(s))));
            }
        }
        Ok(())
    }

    fn name_failed(&self, user: &str) {
        let now = Instant::now();
        let mut l = self.limits.lock().unwrap();
        let u = l.user.entry(user.to_lowercase()).or_insert((0, now, None));
        if now - u.1 > Duration::from_secs(3600) {
            *u = (0, now, None);
        }
        u.0 += 1;
        if u.0 >= USER_WRONG {
            u.2 = Some(now + USER_WAIT);
            u.0 = 0;
            u.1 = now;
        }
    }

    fn failed(&self, ip: IpAddr, user: &str) {
        let now = Instant::now();
        let mut l = self.limits.lock().unwrap();
        let e = l.ip.entry(ip).or_insert((0, now, 0, None));
        if now - e.1 > IP_WAIT && e.3.is_none_or(|u| u <= now) {
            e.0 = 0;
            e.1 = now;
        }
        e.0 += 1;
        if e.0 >= IP_WRONG {
            let wait = (IP_WAIT * 2u32.pow(e.2.min(4))).min(IP_WAIT_MAX);
            e.3 = Some(now + wait);
            e.2 += 1;
            e.0 = 0;
            e.1 = now;
        }
        let u = l.user.entry(user.to_lowercase()).or_insert((0, now, None));
        if now - u.1 > Duration::from_secs(3600) {
            *u = (0, now, None);
        }
        u.0 += 1;
        if u.0 >= USER_WRONG {
            u.2 = Some(now + USER_WAIT);
            u.0 = 0;
            u.1 = now;
        }
        // a flood from many addresses must not grow this without end
        if l.ip.len() > 100_000 {
            l.ip.retain(|_, v| v.3.is_some_and(|t| t > now));
        }
        if l.user.len() > 100_000 {
            l.user.retain(|_, v| v.2.is_some_and(|t| t > now));
        }
    }

    fn succeeded(&self, ip: IpAddr, user: &str) {
        let mut l = self.limits.lock().unwrap();
        if let Some(e) = l.ip.get_mut(&ip) {
            e.0 = 0;
        }
        l.user.remove(&user.to_lowercase());
    }

    fn redeem(&self, l: &Login, code: &str) -> Result<Who, (String, String)> {
        let bad = || ("invite".to_string(), "Код приглашения неверный, устарел или уже использован. Попросите у хозяина сервера новый.".to_string());
        let sha = code_sha(code);
        let now = unix_now();
        let mut s = self.store.lock().unwrap();
        let Some(k) = s.invites.iter().position(|i| i.sha == sha && i.expires > now) else { return Err(bad()) };
        password_strong(&l.password).map_err(|e| ("weak_password".to_string(), e))?;
        let inv = s.invites[k].clone();
        let name = match &inv.for_user {
            Some(u) => {
                if !proto::same_user(u, l.user.trim()) {
                    return Err(("invite".into(), format!("Это приглашение для «{u}»: впишите это имя")));
                }
                if s.users.iter().any(|r| proto::same_user(&r.name, u) && r.blocked) {
                    return Err(("blocked".into(), "Хозяин сервера закрыл вам вход.".into()));
                }
                u.clone()
            }
            None => {
                let n = name_ok(&l.user).map_err(|e| ("bad_name".to_string(), e))?;
                if s.users.len() >= MAX_USERS {
                    return Err(("invite".into(), format!("На сервере уже {MAX_USERS} человек — больше нельзя")));
                }
                if s.users.iter().any(|u| proto::same_user(&u.name, &n)) {
                    return Err(("name_taken".into(), format!("Имя «{n}» уже занято: выберите другое")));
                }
                n
            }
        };
        // the hash is slow: the store waits, but only for the people of this one server
        let hash = hash_password(&l.password);
        let role = match s.users.iter_mut().find(|u| proto::same_user(&u.name, &name)) {
            Some(u) => {
                u.hash = hash;
                u.last_seen = now;
                u.role
            }
            None => {
                s.users.push(UserRec { name: name.clone(), role: inv.role, hash, blocked: false, created: now, last_seen: now, changes: 0 });
                inv.role
            }
        };
        s.invites.remove(k);
        // written while still locked: two writers must not put an older picture over a newer one
        self.save(&s).map_err(|e| ("hello".to_string(), format!("Сервер не смог записать нового человека: {e}")))?;
        Ok(Who { user: name, role })
    }
}

struct SlotGuard<'a>(&'a Accounts);

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        let (m, cv) = &self.0.checks;
        *m.lock().unwrap() -= 1;
        cv.notify_one();
    }
}

fn wait_words(s: u64) -> String {
    if s < 90 { format!("{s} с") } else { format!("{} мин", s.div_ceil(60)) }
}

/// Only the owner of the file may read it (on Windows the folder's rights apply).
pub fn restrict(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Some fixed hash to spend the same time on when the name does not exist.
fn decoy() -> &'static str {
    static D: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    D.get_or_init(|| hash_password("decoy password of no account"))
}

impl Gate for Accounts {
    fn login(&self, ip: IpAddr, l: &Login) -> Result<Who, (String, String)> {
        let user = l.user.trim().to_string();
        self.may_try(ip, &user)?;
        if l.password.chars().count() > proto::MAX_PASSWORD || user.chars().count() > proto::MAX_USER * 2 {
            self.failed(ip, &user);
            return Err(("login".into(), "Неверное имя или пароль".into()));
        }
        let _slot = self.slot();
        if let Some(code) = l.invite.as_deref().filter(|c| !c.trim().is_empty()) {
            let r = self.redeem(l, code);
            match &r {
                Ok(w) => self.succeeded(ip, &w.user),
                Err((why, _)) if why == "invite" => self.failed(ip, &user),
                Err(_) => {}
            }
            return r;
        }
        let rec = self.store.lock().unwrap().users.iter().find(|u| proto::same_user(&u.name, &user)).cloned();
        let ok = match &rec {
            Some(u) if !u.hash.is_empty() => password_ok(&l.password, &u.hash),
            _ => {
                let _ = password_ok(&l.password, decoy());
                false
            }
        };
        let Some(u) = rec.filter(|_| ok) else {
            self.failed(ip, &user);
            return Err(("login".into(), "Неверное имя или пароль".into()));
        };
        if u.blocked {
            return Err(("blocked".into(), "Хозяин сервера закрыл вам вход.".into()));
        }
        self.succeeded(ip, &u.name);
        if let Some(r) = self.store.lock().unwrap().users.iter_mut().find(|r| r.name == u.name) {
            r.last_seen = unix_now();
        }
        *self.dirty.lock().unwrap() = true;
        Ok(Who { user: u.name, role: u.role })
    }

    fn role(&self, user: &str) -> Option<(Role, bool)> {
        self.store.lock().unwrap().users.iter().find(|u| proto::same_user(&u.name, user)).map(|u| (u.role, u.blocked || u.hash.is_empty()))
    }

    fn people(&self, online: &[String]) -> People {
        let s = self.store.lock().unwrap();
        let now = unix_now();
        let mut users: Vec<UserInfo> = s
            .users
            .iter()
            .map(|u| UserInfo { name: u.name.clone(), role: u.role, online: online.iter().any(|o| proto::same_user(o, &u.name)), blocked: u.blocked, last_seen: u.last_seen, changes: u.changes })
            .collect();
        users.sort_by(|a, b| b.role.cmp(&a.role).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        let invites = s.invites.iter().filter(|i| i.expires > now).map(|i| InviteInfo { hint: i.hint.clone(), role: i.role, for_user: i.for_user.clone(), expires: i.expires }).collect();
        People { users, invites }
    }

    fn admin(&self, by: &str, act: &AdminAct) -> Result<(String, Option<String>), String> {
        let find = |s: &Store, u: &str| s.users.iter().position(|r| proto::same_user(&r.name, u)).ok_or_else(|| format!("На сервере нет человека «{u}»"));
        let owners_left = |s: &Store, without: usize| s.users.iter().enumerate().filter(|(k, u)| *k != without && u.role == Role::Owner && !u.blocked).count();
        match act {
            AdminAct::Invite { role } => {
                let code = self.invite(*role, None, by)?;
                Ok((format!("Приглашение («{}») действует {INVITE_DAYS} дней, один раз", role.word()), Some(code)))
            }
            AdminAct::ResetPassword { user } => {
                let (name, role) = {
                    let mut s = self.store.lock().unwrap();
                    let k = find(&s, user)?;
                    s.users[k].hash.clear();
                    (s.users[k].name.clone(), s.users[k].role)
                };
                let code = self.invite(role, Some(name.clone()), by)?;
                Ok((format!("Старый пароль {name} больше не действует. Передайте ему(ей) код: войти с ним и выбрать новый пароль"), Some(code)))
            }
            _ => {
                let mut s = self.store.lock().unwrap();
                let text = match act {
                    AdminAct::CancelInvite { hint } => {
                        let n = s.invites.len();
                        s.invites.retain(|i| !proto::same_user(&i.hint, hint));
                        if s.invites.len() == n {
                            return Err("Такого приглашения нет".into());
                        }
                        format!("Приглашение {hint}… отменено")
                    }
                    AdminAct::SetRole { user, role } => {
                        let k = find(&s, user)?;
                        if s.users[k].role == Role::Owner && *role != Role::Owner && owners_left(&s, k) == 0 {
                            return Err("Должен остаться хотя бы один хозяин".into());
                        }
                        s.users[k].role = *role;
                        format!("{} теперь «{}»", s.users[k].name, role.word())
                    }
                    AdminAct::Block { user } => {
                        let k = find(&s, user)?;
                        if proto::same_user(&s.users[k].name, by) {
                            return Err("Себе закрыть вход нельзя".into());
                        }
                        if s.users[k].role == Role::Owner && owners_left(&s, k) == 0 {
                            return Err("Должен остаться хотя бы один хозяин".into());
                        }
                        s.users[k].blocked = true;
                        format!("{} больше не войдёт, пока вы не откроете вход", s.users[k].name)
                    }
                    AdminAct::Unblock { user } => {
                        let k = find(&s, user)?;
                        s.users[k].blocked = false;
                        format!("{} снова может входить", s.users[k].name)
                    }
                    _ => return Err("Это делает сам сервер".into()),
                };
                // written while still locked: two writers must not put an older picture over a newer one
                self.save(&s)?;
                Ok((text, None))
            }
        }
    }

    fn password(&self, user: &str, old: &str, new: &str) -> Result<(), String> {
        password_strong(new)?;
        self.name_may_try(user).map_err(|(_, t)| t)?;
        let hash = self.store.lock().unwrap().users.iter().find(|u| proto::same_user(&u.name, user)).map(|u| u.hash.clone()).ok_or("Нет такого человека")?;
        let _slot = self.slot();
        if !password_ok(old, &hash) {
            self.name_failed(user);
            return Err("Старый пароль неверный".into());
        }
        let new_hash = hash_password(new);
        let mut s = self.store.lock().unwrap();
        if let Some(u) = s.users.iter_mut().find(|u| proto::same_user(&u.name, user)) {
            u.hash = new_hash;
        }
        // written while still locked: two writers must not put an older picture over a newer one
        self.save(&s)
    }

    fn counted(&self, user: &str, n: u64) {
        if let Some(u) = self.store.lock().unwrap().users.iter_mut().find(|u| proto::same_user(&u.name, user)) {
            u.changes += n;
        }
        *self.dirty.lock().unwrap() = true;
    }
}
