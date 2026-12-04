//! `rh-server`: the standing shared-editing server. Runs from its folder: `server.toml` beside it, the map
//! and everything else in `data/`. Without arguments it serves; `rh-server invite editor`, `rh-server users`
//! and `rh-server help` work whether it runs or not.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rh_server::accounts::Accounts;
use rh_server::collab::proto;
use rh_server::collab::server::{self as core, Access, Gate, Options};
use rh_server::collab::tls;
use rh_server::{certs, config, inbox};

enum Ev {
    Stop(&'static str),
    Line(String),
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args));
}

fn take_value(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let k = args.iter().position(|a| a == flag)?;
    if k + 1 >= args.len() {
        return None;
    }
    let v = args.remove(k + 1);
    args.remove(k);
    Some(v)
}

/// The program's folder, or the one given with `--folder`.
fn folder(args: &mut Vec<String>) -> PathBuf {
    if let Some(f) = take_value(args, "--folder").map(PathBuf::from) {
        return std::path::absolute(&f).unwrap_or(f);
    }
    std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}

fn run(args: &[String]) -> i32 {
    let mut args = args.to_vec();
    let home = folder(&mut args);
    let port = take_value(&mut args, "--port").map(|p| p.parse::<u16>().ok().filter(|p| *p > 0));
    if port == Some(None) {
        eprintln!("--port: нужно число от 1 до 65535");
        return 2;
    }
    let _ = std::fs::create_dir_all(&home);
    let (mut cfg, made) = match config::load(&home.join("server.toml")) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Настройки не прочитаны: {e}");
            return 2;
        }
    };
    if let Some(Some(p)) = port {
        cfg.port = p;
    }
    let data = home.join(&cfg.data);
    if let Err(e) = std::fs::create_dir_all(data.join("map")) {
        eprintln!("Не создать папку {}: {e}", data.display());
        return 2;
    }
    // keys, password hashes and invitation codes live here; on Windows the folder keeps its parent's rights
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700));
    }
    let inbox_dir = data.join("inbox");
    match args.first().map(String::as_str) {
        None | Some("run") | Some("serve") => {}
        Some("help" | "помощь" | "--help" | "-h" | "/?") => {
            println!("rh-server — сервер для режима «Онлайн» в Rusty Hammer.\n  rh-server              запустить сервер\n  rh-server invite editor   приглашение (owner, editor, viewer)\n  rh-server users        кто есть на сервере\n  --folder <папка>       папка сервера (по умолчанию — папка программы)\n  --port <число>         порт вместо записанного в server.toml\n\n{}", inbox::HELP);
            return 0;
        }
        Some("version" | "--version") => {
            println!("rh-server {}", proto::build());
            return 0;
        }
        Some(_) => {
            let line = args.join(" ");
            // the running server owns the people file: ask it; a stopped one is changed here
            return match lock_data(&data) {
                Some(_lock) => match Accounts::open(&data.join("users.json")) {
                    Ok(acc) => match inbox::command(&acc, &line, &[]) {
                        Some(a) => {
                            println!("{a}");
                            0
                        }
                        None => {
                            println!("Сервер не запущен.");
                            0
                        }
                    },
                    Err(e) => {
                        eprintln!("{e}");
                        1
                    }
                },
                None => match inbox::ask(&inbox_dir, &line) {
                    Ok(a) => {
                        println!("{a}");
                        0
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        1
                    }
                },
            };
        }
    }
    serve(&home, &data, cfg, made)
}

/// Held for as long as the server runs from this data folder.
fn lock_data(data: &Path) -> Option<std::fs::File> {
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(data.join("rh-server.lock")).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

/// The map of the data folder: the newest `.vmf` in `data/map`, or none yet.
fn find_map(dir: &Path) -> (PathBuf, usize) {
    let mut maps: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vmf")))
                .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
                .collect()
        })
        .unwrap_or_default();
    maps.sort();
    let n = maps.len();
    (maps.pop().map(|m| m.1).unwrap_or_else(|| dir.join("map.vmf")), n)
}

fn serve(home: &Path, data: &Path, cfg: config::Config, made: bool) -> i32 {
    core::log_to(data.join("server.log"));
    let say = |s: &str| {
        eprintln!("{s}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data.join("server.log")) {
            use std::io::Write;
            let _ = writeln!(f, "{} {s}", rh_server::doc::chrono_stamp());
        }
    };
    say(&format!("Сервер Rusty Hammer {} — «{}»", proto::build(), cfg.name));
    if made {
        say(&format!("Создан файл настроек {} — в нём порт, адрес и сохранения.", home.join("server.toml").display()));
    }
    let Some(_lock) = lock_data(data) else {
        say("Из этой папки сервер уже запущен. Второй не нужен: команды можно давать так: rh-server invite editor");
        return 1;
    };
    let bind: IpAddr = match cfg.address.parse() {
        Ok(a) => a,
        Err(_) => {
            say(&format!("В server.toml адрес «{}» — не адрес. Нужно, например, \"0.0.0.0\".", cfg.address));
            return 2;
        }
    };
    let cert = match certs::load_or_make(&data.join("tls")) {
        Ok(c) => c,
        Err(e) => {
            say(&format!("Сертификат сервера не готов: {e}"));
            return 1;
        }
    };
    if cert.fresh {
        say("Сделан сертификат сервера (data/tls). Не удаляйте эту папку: по ней редакторы узнают ваш сервер.");
    }
    let acc = match Accounts::open(&data.join("users.json")) {
        Ok(a) => Arc::new(a),
        Err(e) => {
            say(&format!("Список людей не прочитан: {e}"));
            return 1;
        }
    };
    let owner_file = data.join("owner-invite.txt");
    // a lost code: deleting the file while no owner has come in gives a new one
    if !acc.has_owner() && !owner_file.exists() {
        match acc.first_owner_invite() {
            Ok(code) => {
                let text = format!(
                    "Код приглашения хозяина: {code}\nВ редакторе: «Онлайн» → «Подключиться к серверу…», адрес этого сервера, «У меня код приглашения»,\nэтот код, ваше имя и пароль. Код действует {} дней и один раз.\n",
                    rh_server::accounts::INVITE_DAYS
                );
                let _ = std::fs::write(&owner_file, &text);
                rh_server::accounts::restrict(&owner_file);
                eprintln!("\n================ ПЕРВЫЙ ЗАПУСК ================\n{text}(Код записан и в {}; файл исчезнет, когда хозяин войдёт.)\n===============================================\n", owner_file.display());
            }
            Err(e) => say(&format!("Приглашение хозяина не сделано: {e}")),
        }
    } else if !acc.has_owner() && owner_file.exists() {
        say(&format!("Хозяин ещё не вошёл. Его код — в {}", owner_file.display()));
    }
    let (map, n) = find_map(&data.join("map"));
    if n > 1 {
        say(&format!("В data/map несколько карт; сервер открывает самую новую: {}", map.display()));
    }
    let gate: Arc<dyn Gate> = acc.clone();
    let opts = Options {
        map: map.clone(),
        bind,
        port: cfg.port,
        code: String::new(),
        autosave: Duration::from_secs(cfg.autosave_seconds),
        backups: data.join("backups"),
        keep_backups: cfg.backups_keep,
        any_port: false,
        save_every: cfg.save_every_changes,
        access: Access::Accounts { gate, tls: cert.config.clone() },
        server_name: cfg.name.clone(),
        content: rh_server::collab::store::Limits { file: mb(cfg.content_file_mb), total: mb(cfg.content_total_mb), hour: mb(cfg.content_hour_mb) },
    };
    let h = match core::start(opts) {
        Ok(h) => h,
        Err(e) => {
            say(&format!("Сервер не запустился: {e}"));
            return 1;
        }
    };
    if !map.exists() {
        say("Карты на сервере ещё нет: хозяин отправит её из редактора («Отправить карту на сервер»), или положите .vmf в data/map и перезапустите сервер.");
    }
    say(&format!("Сервер работает: порт {} (адрес {}). Подключение в редакторе: <адрес этого компьютера>:{}", h.port, cfg.address, h.port));
    say(&format!("Отпечаток сервера (редактор покажет его при первом подключении — сверьте): {}", tls::grouped(&cert.fingerprint)));
    say("Остановить: Ctrl+C или команда stop. Команды: help.");
    let (tx, rx) = mpsc::channel::<Ev>();
    {
        let tx = tx.clone();
        let _ = ctrlc::set_handler(move || {
            let _ = tx.send(Ev::Stop("сигнал остановки"));
        });
    }
    {
        let tx = tx.clone();
        let _ = std::thread::Builder::new().name("console".into()).spawn(move || {
            let mut line = String::new();
            loop {
                line.clear();
                match std::io::stdin().read_line(&mut line) {
                    // no console (a service): only signals and the inbox
                    Ok(0) | Err(_) => return,
                    Ok(_) => {
                        if tx.send(Ev::Line(line.trim().to_string())).is_err() {
                            return;
                        }
                    }
                }
            }
        });
    }
    let mut last = Instant::now();
    let online = |h: &core::Handle| -> Vec<String> { h.status.lock().unwrap().people.iter().map(|p| p.user.clone()).collect() };
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Ev::Stop(why)) => {
                say(&format!("Останавливаюсь ({why}): сохраняю карту…"));
                break;
            }
            Ok(Ev::Line(l)) => match inbox::command(&acc, &l, &online(&h)) {
                Some(a) => {
                    if !a.is_empty() {
                        eprintln!("{a}");
                    }
                }
                None => {
                    say("Останавливаюсь по команде: сохраняю карту…");
                    break;
                }
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if last.elapsed() >= Duration::from_secs(1) {
            last = Instant::now();
            if inbox::serve(&data.join("inbox"), &acc, &online(&h)) {
                say("Останавливаюсь по команде из data/inbox: сохраняю карту…");
                break;
            }
            acc.flush();
            if acc.has_owner() && owner_file.exists() {
                let _ = std::fs::remove_file(&owner_file);
                say("Хозяин вошёл; код первого приглашения удалён.");
            }
        }
    }
    let status = h.status.clone();
    h.stop();
    acc.flush();
    let err = status.lock().unwrap().save_error.clone();
    match err {
        Some(e) => {
            say(&format!("Карта при остановке НЕ сохранена: {e}. Правки остались в журнале и вернутся при следующем запуске."));
            1
        }
        None => {
            say("Сервер остановлен, карта сохранена.");
            0
        }
    }
}

/// Megabytes of server.toml as bytes; at least 1 MB, at most 1 TB.
fn mb(n: u64) -> u64 {
    n.clamp(1, 1 << 20) << 20
}
