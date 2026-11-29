//! Local dates for the file lists, without a date crate.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Local {
    pub y: u16,
    pub mo: u16,
    pub d: u16,
    pub h: u16,
    pub mi: u16,
    pub s: u16,
}

#[cfg(windows)]
pub fn local(t: SystemTime) -> Local {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        lo: u32,
        hi: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct SysTime {
        y: u16,
        mo: u16,
        dow: u16,
        d: u16,
        h: u16,
        mi: u16,
        s: u16,
        ms: u16,
    }
    unsafe extern "system" {
        fn FileTimeToLocalFileTime(ft: *const FileTime, local: *mut FileTime) -> i32;
        fn FileTimeToSystemTime(ft: *const FileTime, st: *mut SysTime) -> i32;
    }
    // FILETIME counts 100 ns steps from 1601
    let since = t.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let v = since.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    let ft = FileTime { lo: v as u32, hi: (v >> 32) as u32 };
    let mut lft = FileTime::default();
    let mut st = SysTime::default();
    unsafe {
        FileTimeToLocalFileTime(&ft, &mut lft);
        FileTimeToSystemTime(&lft, &mut st);
    }
    Local { y: st.y, mo: st.mo, d: st.d, h: st.h, mi: st.mi, s: st.s }
}

#[cfg(not(windows))]
pub fn local(t: SystemTime) -> Local {
    // UTC: good enough off Windows
    let secs = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, mo, d) = civil(days);
    Local { y: y as u16, mo: mo as u16, d: d as u16, h: (rem / 3600) as u16, mi: (rem / 60 % 60) as u16, s: (rem % 60) as u16 }
}

#[cfg(not(windows))]
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

const MONTHS: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];

/// «сегодня 14:05», «вчера 09:10», «28 ноября 18:40», «3 марта 2025».
pub fn when(t: SystemTime) -> String {
    let a = local(t);
    let now = local(SystemTime::now());
    let yesterday = local(SystemTime::now() - Duration::from_secs(86400));
    let hm = format!("{}:{:02}", a.h, a.mi);
    if (a.y, a.mo, a.d) == (now.y, now.mo, now.d) {
        format!("сегодня {hm}")
    } else if (a.y, a.mo, a.d) == (yesterday.y, yesterday.mo, yesterday.d) {
        format!("вчера {hm}")
    } else if a.y == now.y {
        format!("{} {} {hm}", a.d, MONTHS[(a.mo.clamp(1, 12) - 1) as usize])
    } else {
        format!("{} {} {}", a.d, MONTHS[(a.mo.clamp(1, 12) - 1) as usize], a.y)
    }
}

/// «только что», «5 мин назад», «2 ч назад», then the date.
pub fn ago(t: SystemTime) -> String {
    let s = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    if s < 60 {
        "только что".into()
    } else if s < 3600 {
        format!("{} мин назад", s / 60)
    } else if s < 6 * 3600 {
        format!("{} ч назад", s / 3600)
    } else {
        when(t)
    }
}

pub fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn from_unix(s: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(s)
}

/// 12,3 МБ.
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 {
        format!("{:.1} МБ", b / 1024.0 / 1024.0).replace('.', ",")
    } else if b >= 1024.0 {
        format!("{:.0} КБ", b / 1024.0)
    } else {
        format!("{bytes} Б")
    }
}

/// 12 345 with a thin space between thousands.
pub fn count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    out
}

/// Russian plural: 1 вещь, 2 вещи, 5 вещей.
pub fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let m10 = n % 10;
    let m100 = n % 100;
    if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(plural(1, "вещь", "вещи", "вещей"), "вещь");
        assert_eq!(plural(12, "вещь", "вещи", "вещей"), "вещей");
        assert_eq!(plural(23, "вещь", "вещи", "вещей"), "вещи");
        assert_eq!(count(1234567), "1\u{202f}234\u{202f}567");
        assert_eq!(size(1536 * 1024), "1,5 МБ");
        assert!(when(SystemTime::now()).starts_with("сегодня"));
        let l = local(from_unix(1_700_000_000));
        assert_eq!(l.y, 2023);
    }
}
