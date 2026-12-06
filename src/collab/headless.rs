//! `rusty-hammer --serve`: a room's server alone, no window and no graphics; the editor starts one for
//! «Комната на моём компьютере…».

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::time::Duration;

use super::proto;
use super::server::{start, Access, Options};

/// `rusty-hammer --serve <map.vmf> ...` (see [`USAGE`]): the server alone, no window and no graphics. Runs
/// until killed or until a line `stop` comes on its input. `--owned` is for a server an editor started: the
/// editor gone (its end of the input closed) saves and ends it too.
pub const USAGE: &str = "rusty-hammer --serve <map.vmf> [--port N] [--bind ADDR] [--code CODE] [--autosave SECONDS] [--any-port] [--owned]";

pub fn run_headless(args: &[String]) -> i32 {
    let mut map = None;
    let mut port = proto::DEFAULT_PORT;
    let mut bind: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let mut code = None;
    let mut autosave = 60u64;
    let mut any_port = false;
    let mut owned = false;
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1);
        match (args[i].as_str(), v) {
            ("--any-port", _) => {
                any_port = true;
                i += 1;
                continue;
            }
            ("--owned", _) => {
                owned = true;
                i += 1;
                continue;
            }
            ("--port", Some(v)) => port = v.parse().unwrap_or(port),
            ("--bind", Some(v)) => bind = v.parse().unwrap_or(bind),
            ("--code", Some(v)) => code = Some(v.clone()),
            ("--autosave", Some(v)) => autosave = v.parse().unwrap_or(autosave).max(5),
            (a, _) if !a.starts_with("--") && map.is_none() => {
                map = Some(PathBuf::from(a));
                i += 1;
                continue;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
        i += 2;
    }
    let Some(map) = map else {
        eprintln!("{USAGE}");
        return 2;
    };
    let code = code.map(|c| proto::norm_code(&c)).filter(|c| c.len() >= 6).unwrap_or_else(proto::new_code);
    #[cfg(feature = "licensed")]
    {
        let _ = super::server::STILL_OPEN.set(crate::license::ok);
        crate::license::serve_watch();
    }
    let backups = crate::app::files::backups_dir(&std::path::absolute(&map).unwrap_or(map.clone()));
    let h = match start(Options { map: map.clone(), bind, port, code: code.clone(), autosave: Duration::from_secs(autosave), backups, keep_backups: crate::app::files::DEFAULT_BACKUPS, any_port, save_every: 0, access: Access::Code, server_name: String::new(), content: Default::default() }) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("Не удалось открыть комнату: {e}");
            return 1;
        }
    };
    eprintln!("код комнаты: {code}");
    eprintln!("Онлайн: слушаю {bind}:{}", h.port);
    // a line `stop` on the input saves and ends; without an input this waits for the process to be killed
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    std::thread::spawn(move || {
        let mut line = String::new();
        loop {
            line.clear();
            match std::io::stdin().read_line(&mut line) {
                Ok(0) | Err(_) => {
                    let _ = tx.send(false);
                    return;
                }
                Ok(_) if line.trim() == "stop" => {
                    let _ = tx.send(true);
                    return;
                }
                Ok(_) => {}
            }
        }
    });
    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(true) => break,
            // the input closed: an owned server ends with its editor, a free one waits to be killed
            Ok(false) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) if owned => break,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_secs(1)),
            _ => {}
        }
        // the room lives as long as the permit: the core stops taking edits the moment it ends, this saves
        // what it has and closes the room
        #[cfg(feature = "licensed")]
        if !crate::license::ok() {
            eprintln!("доступ к редактору закончился: комната закрывается, карта сохраняется");
            break;
        }
    }
    let status = h.status.clone();
    h.stop();
    // the last save is the one that counts: a script waiting on this process learns whether the map is written
    match status.lock().unwrap().save_error.clone() {
        Some(e) => {
            eprintln!("карта при остановке не сохранена: {e}");
            1
        }
        None => 0,
    }
}
