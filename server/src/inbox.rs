//! Owner commands from the console, from the command line while the server is stopped, and through
//! `data/inbox` while it runs (a service has no console): one `<id>.req` file with the words, the server
//! answers in `<id>.ans` within a second or two.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::accounts::Accounts;
use crate::collab::proto::Role;
use crate::collab::server::unix_now;

pub const HELP: &str = "Команды:
  invite owner | invite editor | invite viewer — новое приглашение (код показывается один раз);
      то же по-русски: пригласить хозяин | редактор | зритель
  users (люди) — кто есть на сервере и какие приглашения ждут
  stop (стоп) — сохранить карту и остановить сервер (только в консоли работающего сервера)
  help (помощь) — эта подсказка";

pub fn role_word(w: &str) -> Option<Role> {
    match w.to_lowercase().as_str() {
        "owner" | "хозяин" | "хозяина" => Some(Role::Owner),
        "editor" | "редактор" | "редактора" => Some(Role::Editor),
        "viewer" | "зритель" | "зрителя" => Some(Role::Viewer),
        _ => None,
    }
}

fn when(t: u64) -> String {
    if t == 0 {
        return "ещё не входил(а)".into();
    }
    let ago = unix_now().saturating_sub(t);
    match ago {
        0..=119 => "только что".into(),
        120..=7199 => format!("{} мин назад", ago / 60),
        7200..=172_799 => format!("{} ч назад", ago / 3600),
        _ => format!("{} дн назад", ago / 86400),
    }
}

/// One command's answer, or None for `stop` (the caller stops).
pub fn command(acc: &Accounts, line: &str, online: &[String]) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let Some(first) = words.first() else { return Some(String::new()) };
    Some(match first.to_lowercase().as_str() {
        "invite" | "пригласить" | "приглашение" => match words.get(1).and_then(|w| role_word(w)) {
            Some(role) => match acc.invite(role, None, "консоль") {
                Ok(code) => format!("Приглашение («{}»): {code}\nДействует {} дней, один раз. В редакторе: «Править вместе» → «Подключиться к серверу» → «У меня приглашение».", role.word(), crate::accounts::INVITE_DAYS),
                Err(e) => format!("Приглашение не сделано: {e}"),
            },
            None => "Кого пригласить? invite owner | invite editor | invite viewer".into(),
        },
        "users" | "люди" => {
            use crate::collab::server::Gate;
            let p = acc.people(online);
            let mut out = String::new();
            if p.users.is_empty() {
                out.push_str("Людей пока нет.\n");
            }
            for u in &p.users {
                out.push_str(&format!(
                    "  {} — «{}»{}{}, правок {}, вход {}\n",
                    u.name,
                    u.role.word(),
                    if u.online { ", сейчас на сервере" } else { "" },
                    if u.blocked { ", ВХОД ЗАКРЫТ" } else { "" },
                    u.changes,
                    when(u.last_seen)
                ));
            }
            for i in &p.invites {
                out.push_str(&format!("  приглашение {}… — «{}»{}, ещё {} ч\n", i.hint, i.role.word(), i.for_user.as_ref().map(|u| format!(" для {u}")).unwrap_or_default(), i.expires.saturating_sub(unix_now()) / 3600));
            }
            out.trim_end().to_string()
        }
        "stop" | "стоп" | "quit" | "exit" => return None,
        "help" | "помощь" | "?" => HELP.into(),
        _ => format!("Не знаю команду «{first}».\n{HELP}"),
    })
}

/// The running server: answers every request waiting in the inbox. Returns true when one asked to stop.
pub fn serve(dir: &Path, acc: &Accounts, online: &[String]) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    let mut stop = false;
    for e in rd.flatten() {
        let p = e.path();
        // a link could make the server read or write elsewhere
        if p.extension().is_none_or(|x| x != "req") || !std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_file()) {
            continue;
        }
        let line = std::fs::read_to_string(&p).unwrap_or_default();
        let _ = std::fs::remove_file(&p);
        let answer = match command(acc, line.lines().next().unwrap_or(""), online) {
            Some(a) => a,
            None => {
                stop = true;
                "Сервер сохраняет карту и останавливается".into()
            }
        };
        let ans = p.with_extension("ans");
        let _ = std::fs::remove_file(&ans);
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(&ans) {
            use std::io::Write;
            let _ = f.write_all(answer.as_bytes());
        }
    }
    stop
}

/// The command line while the server runs: leaves the request and waits for the answer.
pub fn ask(dir: &Path, line: &str) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let id = crate::accounts::new_code();
    let tmp = dir.join(format!("{id}.tmp"));
    std::fs::write(&tmp, line).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(format!("{id}.req"))).map_err(|e| e.to_string())?;
    let ans = dir.join(format!("{id}.ans"));
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(15) {
        if let Ok(a) = std::fs::read_to_string(&ans) {
            let _ = std::fs::remove_file(&ans);
            return Ok(a);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = std::fs::remove_file(dir.join(format!("{id}.req")));
    Err("Сервер не ответил за 15 секунд. Он точно работает из этой папки?".into())
}
