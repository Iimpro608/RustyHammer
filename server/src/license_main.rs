//! `rh-license`: the key server. Runs from its folder: `license.toml` beside it, keys, the signing key and the
//! certificate in `data/`. Without arguments it serves; the `key …` and `pubkey` commands work whether it runs
//! or not (the list of keys is shared through a lock file).

use std::net::{IpAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rh_server::collab::tls;
use rh_server::license::{self, KeyRec, Server, Signer, Store, core, stamp, unix_now};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    address: String,
    port: u16,
    data: String,
    permit_hours: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config { address: "0.0.0.0".into(), port: core::DEFAULT_PORT, data: "data".into(), permit_hours: core::PERMIT_HOURS }
    }
}

const TEMPLATE: &str = r#"# Настройки сервера ключей Rusty Hammer. Строка, начатая с #, — пояснение.
# После правки этого файла перезапустите сервер.

# На каком адресе ждать редакторы. "0.0.0.0" — на всех адресах компьютера (так нужно на VPS).
address = "0.0.0.0"

# Порт. Его же откройте в брандмауэре (TCP) и укажите при сборке редактора: RH_LICENSE_SERVER=адрес:41415
port = 41415

# Папка с ключами, ключом подписи, сертификатом и журналом. Относительно папки с программой.
data = "data"

# Сколько часов действует разрешение, выданное редактору. Редактор продлевает его сам при запуске и каждые
# несколько часов, пока есть интернет; без интернета работает, пока не кончится этот срок.
permit_hours = 32
"#;

const HELP: &str = "rh-license — сервер ключей доступа для Rusty Hammer.
  rh-license                          запустить сервер
  rh-license key new --label \"Имя\" [--devices N] [--until ГГГГ-ММ-ДД]
                                      новый ключ (по умолчанию — на один компьютер, без срока)
  rh-license key list                 все ключи
  rh-license key show <ключ>          кому выдан, компьютеры, последняя проверка, версия
  rh-license key revoke <ключ>        отозвать: редактор перестанет работать при следующей проверке
  rh-license key free <ключ>          отвязать компьютеры: ключ можно ввести на новом компьютере
  rh-license pubkey                   открытый ключ подписи и отпечаток сертификата — для сборки редактора
  --folder <папка>                    папка сервера (по умолчанию — папка программы)
  --port <число>                      порт вместо записанного в license.toml
Вместо ключа можно писать его последние пять знаков или #номер.";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(args));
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

fn load_config(path: &Path) -> Result<Config, String> {
    if !path.exists() {
        std::fs::write(path, TEMPLATE).map_err(|e| format!("{}: {e}", path.display()))?;
        return Ok(Config::default());
    }
    let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let c: Config = toml::from_str(&t).map_err(|e| format!("в {} ошибка: {e}", path.display()))?;
    if c.port == 0 || c.permit_hours == 0 {
        return Err(format!("в {}: порт и permit_hours должны быть больше нуля", path.display()));
    }
    Ok(c)
}

fn run(mut args: Vec<String>) -> i32 {
    let home = match take_value(&mut args, "--folder").map(PathBuf::from) {
        Some(f) => std::path::absolute(&f).unwrap_or(f),
        None => std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from(".")),
    };
    let port = take_value(&mut args, "--port").map(|p| p.parse::<u16>().ok().filter(|p| *p > 0));
    if port == Some(None) {
        eprintln!("--port: нужно число от 1 до 65535");
        return 2;
    }
    let _ = std::fs::create_dir_all(&home);
    let mut cfg = match load_config(&home.join("license.toml")) {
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
    if let Err(e) = std::fs::create_dir_all(&data) {
        eprintln!("Не создать папку {}: {e}", data.display());
        return 2;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700));
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] | ["run"] | ["serve"] => serve(&data, &cfg),
        ["help" | "помощь" | "--help" | "-h" | "/?"] => {
            println!("{HELP}");
            0
        }
        ["version" | "--version"] => {
            println!("rh-license {}", rh_server::app::version::ID);
            0
        }
        ["pubkey"] => pubkey(&data, &cfg),
        ["key", rest @ ..] => match key_cmd(&data, rest) {
            Ok(t) => {
                println!("{t}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        _ => {
            eprintln!("Не понял команду. {HELP}");
            2
        }
    }
}

fn tls_config(data: &Path) -> Result<(Arc<rustls::ServerConfig>, String), String> {
    let dir = data.join("tls");
    let c = rh_server::certs::load_or_make(&dir)?;
    let cert = std::fs::read(dir.join("cert.der")).map_err(|e| e.to_string())?;
    let key = std::fs::read(dir.join("key.der")).map_err(|e| e.to_string())?;
    Ok((tls::server_config_as(cert, key, core::ALPN)?, c.fingerprint))
}

fn pubkey(data: &Path, cfg: &Config) -> i32 {
    let (signer, _) = match Signer::load_or_make(data) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let fp = match tls_config(data) {
        Ok((_, fp)) => fp,
        Err(e) => {
            eprintln!("Сертификат: {e}");
            return 1;
        }
    };
    println!("Для сборки редактора с ключами (переменные окружения при cargo build --features licensed):");
    println!("RH_LICENSE_PUBKEY={}", signer.public_hex());
    println!("RH_LICENSE_FP={fp}");
    println!("RH_LICENSE_SERVER=<адрес этого сервера>:{}", cfg.port);
    0
}

fn lock_data(data: &Path) -> Option<std::fs::File> {
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(data.join("rh-license.lock")).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

fn serve(data: &Path, cfg: &Config) -> i32 {
    let Some(_lock) = lock_data(data) else {
        eprintln!("Из этой папки сервер ключей уже запущен.");
        return 1;
    };
    let (signer, fresh) = match Signer::load_or_make(data) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Ключ подписи не готов: {e}");
            return 1;
        }
    };
    let (tls, fp) = match tls_config(data) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Сертификат не готов: {e}");
            return 1;
        }
    };
    let bind: IpAddr = match cfg.address.parse() {
        Ok(a) => a,
        Err(_) => {
            eprintln!("В license.toml адрес «{}» — не адрес. Нужно, например, \"0.0.0.0\".", cfg.address);
            return 2;
        }
    };
    let listener = match TcpListener::bind((bind, cfg.port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Порт {} не открыт: {e}", cfg.port);
            return 1;
        }
    };
    let srv = Arc::new(Server::new(data, signer, cfg.permit_hours));
    if fresh {
        srv.say("Сделан ключ подписи (data/signing.pk8). Не удаляйте и никому не давайте этот файл: без него редакторы придётся собирать заново.");
    }
    srv.say(&format!("Сервер ключей {} работает: порт {}, разрешение на {} ч.", rh_server::app::version::ID, cfg.port, cfg.permit_hours));
    srv.say(&format!("Открытый ключ подписи: {}", srv.signer.public_hex()));
    srv.say(&format!("Отпечаток сертификата: {}", tls::grouped(&fp)));
    let _ = ctrlc::set_handler(|| std::process::exit(0));
    license::serve(listener, srv, tls);
    0
}

fn date(t: u64) -> String {
    let (y, m, d) = core::civil(t);
    format!("{y:04}-{m:02}-{d:02}")
}

fn state(k: &KeyRec, now: u64) -> String {
    if let Some(r) = k.revoked {
        return format!("отозван {}", date(r));
    }
    match (&k.until, k.until_ts) {
        (Some(u), Some(ts)) if now >= ts => format!("срок истёк ({u})"),
        (Some(u), _) => format!("действует до {u}"),
        _ => "действует".into(),
    }
}

fn key_cmd(data: &Path, a: &[&str]) -> Result<String, String> {
    let store = Store::new(data);
    let now = unix_now();
    match a {
        ["new", rest @ ..] => {
            let mut rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let label = take_value(&mut rest, "--label").unwrap_or_default();
            let devices = match take_value(&mut rest, "--devices") {
                Some(n) => n.parse::<u32>().ok().filter(|n| (1..=100).contains(n)).ok_or("--devices: число от 1 до 100")?,
                None => 1,
            };
            let until = match take_value(&mut rest, "--until") {
                Some(u) => Some((core::parse_until(&u).ok_or("--until: дата вида 2027-01-31")?, u)),
                None => None,
            };
            if !rest.is_empty() {
                return Err(format!("Лишнее в команде: {}", rest.join(" ")));
            }
            if label.trim().is_empty() {
                return Err("Нужна метка: --label \"кому выдан\"".into());
            }
            store.with(|keys| {
                let key = loop {
                    let mut r = [0u8; core::KEY_LEN - 1];
                    getrandom::fill(&mut r).map_err(|e| e.to_string())?;
                    let k = core::make_key(&r);
                    if !keys.keys.iter().any(|x| x.key == k) {
                        break k;
                    }
                };
                let id = keys.next.max(1);
                keys.next = id + 1;
                keys.keys.push(KeyRec { id, key: key.clone(), label: label.trim().into(), devices_max: devices, until: until.as_ref().map(|u| u.1.clone()), until_ts: until.as_ref().map(|u| u.0), revoked: None, created: now, devices: Vec::new() });
                Ok::<String, String>(format!("{key}\n#{id} «{}», компьютеров: {devices}{}", label.trim(), until.as_ref().map(|u| format!(", до {}", u.1)).unwrap_or_default()))
            })?
        }
        ["list"] => {
            let keys = store.read()?;
            if keys.keys.is_empty() {
                return Ok("Ключей пока нет. Новый: rh-license key new --label \"Имя\"".into());
            }
            Ok(keys
                .keys
                .iter()
                .map(|k| {
                    let last = k.devices.iter().map(|d| d.last).max().map(stamp).unwrap_or_else(|| "не проверялся".into());
                    format!("#{:<4} {}  «{}»  компьютеров {}/{}  {}  последняя проверка: {last}", k.id, k.key, k.label, k.devices.len(), k.devices_max, state(k, now))
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        ["show", what] => {
            let keys = store.read()?;
            let k = &keys.keys[keys.find(what)?];
            let mut out = vec![
                format!("#{} {}", k.id, k.key),
                format!("Кому: {}", k.label),
                format!("Выдан: {}", stamp(k.created)),
                format!("Состояние: {}", state(k, now)),
                format!("Компьютеров: {} из {}", k.devices.len(), k.devices_max),
            ];
            for (i, d) in k.devices.iter().enumerate() {
                out.push(format!("  {}. компьютер {}…  впервые {}  последняя проверка {}  версия {}", i + 1, &d.id[..8.min(d.id.len())], stamp(d.first), stamp(d.last), if d.version.is_empty() { "?" } else { &d.version }));
            }
            Ok(out.join("\n"))
        }
        ["revoke", what] => store.with(|keys| {
            let i = keys.find(what)?;
            let k = &mut keys.keys[i];
            if k.revoked.is_some() {
                return Ok(format!("Ключ #{} уже отозван.", k.id));
            }
            k.revoked = Some(now);
            Ok(format!("Ключ #{} «{}» отозван. Редактор с ним перестанет открывать карты при следующей проверке (при запуске или в течение нескольких часов).", k.id, k.label))
        })?,
        ["free", what] => store.with(|keys| {
            let i = keys.find(what)?;
            let k = &mut keys.keys[i];
            let n = k.devices.len();
            k.devices.clear();
            Ok(format!("Ключ #{} «{}»: отвязано компьютеров — {n}. Его можно ввести на новом компьютере.", k.id, k.label))
        })?,
        #[cfg(feature = "rig")]
        ["bind", what, device] => store.with(|keys| {
            let i = keys.find(what)?;
            let k = &mut keys.keys[i];
            if !k.devices.iter().any(|d| d.id == *device) {
                k.devices.push(license::Device { id: device.to_string(), first: now, last: now, version: "rig".into() });
            }
            Ok(format!("#{} компьютеров {}", k.id, k.devices.len()))
        })?,
        #[cfg(feature = "rig")]
        ["permit", what, device, rest @ ..] => {
            // a test rig's permit may be given a life in seconds, to watch it run out
            let life = match rest {
                [] => core::PERMIT_HOURS * 3600,
                [s] => s.parse::<u64>().map_err(|_| "срок — число секунд".to_string())?,
                _ => return Err(format!("Не понял команду key. {HELP}")),
            };
            let keys = store.read()?;
            let k = &keys.keys[keys.find(what)?];
            let (signer, _) = Signer::load_or_make(data)?;
            let p = core::Permit { v: 1, key: k.id, device: device.to_string(), issued: now, until: now + life, key_until: k.until_ts };
            let (text, sig) = signer.sign(&p);
            Ok(serde_json::json!({"key": k.key, "permit": text, "sig": sig, "seen": now, "checked": now}).to_string())
        }
        _ => Err(format!("Не понял команду key. {HELP}")),
    }
}
