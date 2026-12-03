//! `server.toml` beside the program: written with comments on the first start, read on every start.

use std::path::Path;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub data: String,
    pub autosave_seconds: u64,
    pub save_every_changes: u64,
    pub backups_keep: usize,
    pub content_file_mb: u64,
    pub content_total_mb: u64,
    pub content_hour_mb: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config { name: "Сервер карт".into(), address: "0.0.0.0".into(), port: crate::collab::proto::DEFAULT_PORT, data: "data".into(), autosave_seconds: 60, save_every_changes: 200, backups_keep: 30, content_file_mb: 64, content_total_mb: 2048, content_hour_mb: 1024 }
    }
}

pub const TEMPLATE: &str = r#"# Настройки сервера Rusty Hammer. Строка, начатая с #, — пояснение, сервер её не читает.
# После правки этого файла перезапустите сервер.

# Название сервера: его увидят люди, когда подключатся.
name = "Сервер карт"

# На каком адресе ждать редакторы. "0.0.0.0" — на всех адресах этого компьютера (так нужно на VPS).
# "127.0.0.1" — только с этого же компьютера (для проверки).
address = "0.0.0.0"

# Порт. Его же откройте в брандмауэре (TCP) и впишите в редакторе после двоеточия: 1.2.3.4:41414
port = 41414

# Папка, где лежат карта, люди, копии и журнал. Относительно папки с программой.
data = "data"

# Сохранять карту не реже, чем раз в столько секунд, пока её правят.
autosave_seconds = 60

# И после стольких принятых правок, даже если люди не останавливаются (0 — только по времени).
save_every_changes = 200

# Сколько прошлых версий карты хранить в data/backups (по одной на каждое сохранение).
backups_keep = 30

# Общее содержимое карты: модели, материалы и звуки, которые люди ставят на карту, а у других их нет.
# Сервер хранит их в папке data и раздаёт всем подключённым. Принимаются только файлы моделей, материалов,
# текстур, звуков и частиц — никаких программ и скриптов.

# Самый большой файл, который можно прислать, в мегабайтах.
content_file_mb = 64

# Сколько всего места может занять содержимое карты, в мегабайтах.
content_total_mb = 2048

# Сколько один человек может прислать за час, в мегабайтах.
content_hour_mb = 1024
"#;

/// Reads the config; writes the commented one first when there is none.
pub fn load(path: &Path) -> Result<(Config, bool), String> {
    if !path.exists() {
        std::fs::write(path, TEMPLATE).map_err(|e| format!("{}: {e}", path.display()))?;
        return Ok((Config::default(), true));
    }
    let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let c: Config = toml::from_str(&t).map_err(|e| format!("в {} ошибка: {e}", path.display()))?;
    if c.port == 0 {
        return Err(format!("в {}: порт должен быть числом от 1 до 65535", path.display()));
    }
    Ok((Config { autosave_seconds: c.autosave_seconds.max(5), backups_keep: c.backups_keep.max(1), ..c }, false))
}
