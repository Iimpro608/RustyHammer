//! Which build this is, as build.rs baked it in: the same string names the folder in builds/dev and the
//! version folder of an installed copy, so a tester's report points at one exe.

/// `20261203-061322-955b738` for a published build, `dev-955b738` (`-dirty` with uncommitted edits) otherwise.
pub const ID: &str = env!("WF_BUILD_ID");
/// When it was built, yyyymmdd-hhmmss in the local time of the machine that built it.
pub const TIME: &str = env!("WF_BUILD_TIME");

pub fn published() -> bool {
    env!("WF_BUILD_KIND") == "published"
}

const MONTHS: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];

/// «3 декабря 2026, 06:13».
pub fn date_of(stamp: &str) -> Option<String> {
    let n = |a: usize, b: usize| stamp.get(a..b)?.parse::<u32>().ok();
    let (y, mo, d, h, mi) = (n(0, 4)?, n(4, 6)?, n(6, 8)?, n(9, 11)?, n(11, 13)?);
    let month = MONTHS.get((mo as usize).checked_sub(1)?)?;
    Some(format!("{d} {month} {y}, {h:02}:{mi:02}"))
}

pub fn date() -> String {
    date_of(TIME).unwrap_or_else(|| TIME.to_string())
}

/// «сборка 20261203-061322-955b738», «сборка разработчика dev-955b738».
pub fn build_text() -> String {
    if published() { format!("сборка {ID}") } else { format!("сборка разработчика {ID}") }
}

/// The one line a tester pastes into a report: name, version, build and its date.
pub fn line() -> String {
    format!("{} {}, {}, собрана {}", super::NAME, super::VERSION, build_text(), date()) + LICENSED
}

/// A build that asks for an access key says so in its line; the publishing scripts check it.
#[cfg(feature = "licensed")]
pub const LICENSED: &str = ", с ключами доступа";
#[cfg(not(feature = "licensed"))]
pub const LICENSED: &str = "";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_reads_in_russian() {
        assert_eq!(date_of("20261203-061322").as_deref(), Some("3 декабря 2026, 06:13"));
        assert_eq!(date_of("20260131-235959").as_deref(), Some("31 января 2026, 23:59"));
        assert_eq!(date_of("2026"), None);
        assert_eq!(date_of("20261303-061322"), None);
    }

    #[test]
    fn line_names_the_build() {
        let l = line();
        assert!(l.starts_with("Rusty Hammer "), "{l}");
        assert!(l.contains(ID), "{l}");
        assert!(date_of(TIME).is_some(), "{TIME}");
        if published() {
            let (stamp, hash) = ID.split_at(15);
            assert_eq!(stamp, TIME);
            assert!(hash.len() >= 8 && hash.starts_with('-'), "{ID}");
        } else {
            assert!(ID.starts_with("dev-"), "{ID}");
        }
    }
}
