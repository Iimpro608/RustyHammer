//! The name a map goes into the game under, and paths the compilers can open.
//!
//! vbsp++ opens the map it is given through the ANSI code page and then reads the path as UTF-8: any letter outside
//! ASCII in the map's folder or file name comes out as «No such file or directory», and it cuts the name at its first
//! dot. The game's own compilers take both; search paths, `-game` and the compilers' own folder are fine either way
//! (tried on vbsp++/vvis++/vrad++ of Oct 2026 and the GMod compilers of Dec 2026). The game's console splits `map`
//! at a space. So the compilers get the map under [`game_name`], in a folder reached through an ASCII path
//! ([`Alias`]), and the built map keeps that name in the build folder and in the game.

use std::path::{Path, PathBuf};

/// Longest name kept before the tag: the engine takes map names up to 64 bytes, and the 32-bit compilers stop at 260
/// characters of path.
const KEEP: usize = 48;

fn cyrillic(c: char) -> Option<&'static str> {
    Some(match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' | 'ё' | 'э' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "h",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "sch",
        'ъ' | 'ь' => "",
        'ы' => "y",
        'ю' => "yu",
        'я' => "ya",
        'і' => "i",
        'ї' => "yi",
        'є' => "ye",
        'ґ' => "g",
        _ => return None,
    })
}

/// File names Windows keeps for devices: `con.bsp` cannot be made.
fn reserved(n: &str) -> bool {
    matches!(n, "con" | "prn" | "aux" | "nul")
        || (n.len() == 4 && (n.starts_with("com") || n.starts_with("lpt")) && n.as_bytes()[3].is_ascii_digit())
}

fn tag(stem: &str) -> String {
    // FNV-1a: stable across builds and versions, unlike the std hasher
    let mut h: u32 = 0x811c_9dc5;
    for b in stem.to_lowercase().bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    format!("{:04x}", (h ^ (h >> 16)) & 0xffff)
}

/// The map's name for the compilers and the game: Latin lower case, digits, `_` and `-`; Cyrillic spelled in Latin,
/// anything else made `_`. A name that is already so stays as it is (lower-cased). A changed one gets four hex digits
/// of the original name after it, so «Карта» and «karta» in two folders do not overwrite each other in the game.
pub fn game_name(stem: &str) -> String {
    let lower = stem.to_lowercase();
    let mut out = String::new();
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
            out.push(c);
        } else if let Some(t) = cyrillic(c) {
            out.push_str(t);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    // a name the compilers and the game already took keeps its built files
    if out == lower && !out.is_empty() && !out.starts_with('-') && out.len() <= KEEP + 12 && !reserved(&out) {
        return out;
    }
    // a name starting with `-` reads as an option on a command line
    let base = out.trim_matches(|c| c == '_' || c == '-');
    let base: String = base.chars().take(KEEP).collect();
    let base = base.trim_end_matches(['_', '-']);
    if base == lower && !base.is_empty() && !reserved(base) {
        return base.to_string();
    }
    let base = if base.is_empty() { "map" } else { base };
    format!("{base}_{}", tag(stem))
}

/// [`game_name`] of a map file.
pub fn of(map: &Path) -> String {
    game_name(&map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
}

/// Whether vbsp++ opens a map at this path.
pub fn compiler_safe(p: &Path) -> bool {
    p.to_str().is_some_and(|s| s.is_ascii())
}

/// Folder of ours holding the links, in each of the places tried.
const ROOT: &str = "rh_ascii";
const MARK: &str = ".rh_alias";
const NAMES: u32 = 50;
const LINK: &str = "w";

fn our_name(n: &str) -> bool {
    use crate::gameview::field;
    let Some((pid, k)) = n.strip_prefix('a').and_then(|r| r.split_once('-')) else { return false };
    field(pid, u32::MAX.into()) && field(k, (NAMES - 1).into())
}

/// Places for the links whose own path is ASCII: the system's temporary folder, ProgramData, the public user folder,
/// the system disk's root. For a user named in Cyrillic the first one is not.
fn roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![std::env::temp_dir()];
    for k in ["ProgramData", "PUBLIC"] {
        if let Some(d) = std::env::var_os(k) {
            v.push(PathBuf::from(d));
        }
    }
    let drive = std::env::var_os("SystemDrive").map(|d| PathBuf::from(format!("{}\\", d.to_string_lossy()))).unwrap_or_else(|| PathBuf::from("C:\\"));
    v.push(drive);
    v.into_iter().map(|d| d.join(ROOT)).filter(|d| compiler_safe(d)).collect()
}

/// An ASCII path to a folder whose own path is not: a junction in a folder of ours, removed when dropped (the link,
/// never what it points to). A folder with an ASCII path is given as it is.
pub struct Alias {
    real: PathBuf,
    link: PathBuf,
    _held: Option<crate::gameview::Owned>,
}

impl std::fmt::Debug for Alias {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Alias({} -> {})", self.link.display(), self.real.display())
    }
}

impl Alias {
    pub fn of(dir: &Path) -> Result<Alias, String> {
        Self::of_in(dir, &roots())
    }

    fn of_in(dir: &Path, roots: &[PathBuf]) -> Result<Alias, String> {
        let real = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        if compiler_safe(&real) {
            return Ok(Alias { link: real.clone(), real, _held: None });
        }
        let mut why = String::from("нет подходящей папки");
        for root in roots {
            if std::fs::create_dir_all(root).is_err() || !crate::gameview::plain_dir(root) {
                why = format!("{}: не создать папку", root.display());
                continue;
            }
            crate::gameview::sweep_named(root, MARK, our_name);
            for k in 0..NAMES {
                match crate::gameview::Owned::create(root, &format!("a{}-{k}", std::process::id()), MARK) {
                    Ok(o) => {
                        let link = o.path().join(LINK);
                        match crate::gameview::junction(&link, &real) {
                            Ok(()) => {
                                crate::wlog!("путь для программ сборки: {} → {}", link.display(), real.display());
                                return Ok(Alias { real, link, _held: Some(o) });
                            }
                            Err(e) => {
                                why = e;
                                break;
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => {
                        why = format!("{}: {e}", root.display());
                        break;
                    }
                }
            }
        }
        Err(why)
    }

    /// `p` as the compilers should get it: through the link when it lies in the folder.
    pub fn map(&self, p: &Path) -> PathBuf {
        match p.strip_prefix(&self.real) {
            Ok(rest) if self.link != self.real => self.link.join(rest),
            _ => p.to_path_buf(),
        }
    }

    #[cfg(test)]
    fn linked(&self) -> bool {
        self.link != self.real
    }
}

/// Why a build folder with letters outside ASCII could not be reached: for the build window.
pub fn alias_failed(dir: &Path, why: &str) -> String {
    format!(
        "В пути к папке сборки есть русские или другие не латинские буквы ({}), а программа сборки vbsp++ такой путь не открывает. Обойти это не вышло ({why}). Выберите в «Настройки сборки» папку сборки, в пути к которой только латинские буквы, цифры и знаки, например C:\\RustyHammer\\out.",
        dir.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyrillic_is_spelled_in_latin_and_tagged() {
        let n = game_name("obschaya_karta-копия-20261209-030918(test)");
        assert!(n.starts_with("obschaya_karta-kopiya-20261209-030918_test_"), "{n}");
        assert_eq!(n.len(), "obschaya_karta-kopiya-20261209-030918_test_".len() + 4);
        assert!(n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'), "{n}");
        assert!(game_name("Тёмный лес").starts_with("temnyy_les_"));
        assert!(game_name("Щука и ёж").starts_with("schuka_i_ezh_"));
    }

    #[test]
    fn parentheses_spaces_and_dots_are_replaced() {
        assert!(game_name("my map (2)").starts_with("my_map_2_"));
        assert!(game_name("a.b.c").starts_with("a_b_c_"));
        assert!(game_name("  -dash first-  ").starts_with("dash_first_"));
        assert!(game_name("a !! b").starts_with("a_b_"));
    }

    #[test]
    fn already_safe_names_stay() {
        for n in ["gm_construct", "rp_field-2", "obschaya_karta", "map01", "a__b"] {
            assert_eq!(game_name(n), n);
        }
        // only the case differs: the same file on Windows, and the game finds it either way
        assert_eq!(game_name("Gm_Flatgrass"), "gm_flatgrass");
    }

    #[test]
    fn a_name_is_the_same_every_build() {
        let a = game_name("Карта (тест)");
        assert_eq!(a, game_name("Карта (тест)"));
        assert_eq!(of(Path::new(r"C:\maps\Карта (тест).vmf")), a);
    }

    #[test]
    fn names_that_spell_the_same_do_not_collide() {
        let names = ["Карта", "karta", "карта!", "kарта", "Карта (1)", "Карта 1", "Карта_1", "карта.1"];
        let got: Vec<String> = names.iter().map(|n| game_name(n)).collect();
        let mut uniq = got.clone();
        uniq.sort();
        uniq.dedup();
        // «Карта» and «карта» are one name on Windows
        assert_eq!(game_name("Карта"), game_name("карта"));
        assert_eq!(uniq.len(), got.len(), "{got:?}");
        assert_eq!(game_name("karta"), "karta");
    }

    #[test]
    fn long_empty_and_reserved_names() {
        let long = "очень длинное название карты которое никак не влезет в движок целиком";
        let n = game_name(long);
        assert!(n.len() <= KEEP + 5, "{n}");
        assert_ne!(n, game_name(&format!("{long} 2")));
        let safe_long = "a".repeat(60);
        assert_eq!(game_name(&safe_long), safe_long);
        assert_eq!(game_name(&"a".repeat(70)).len(), KEEP + 5);
        assert_eq!(game_name("_harbor"), "_harbor");
        assert!(game_name("()").starts_with("map_"));
        assert!(game_name("😀").starts_with("map_"));
        assert!(game_name("con").starts_with("con_"));
        assert!(game_name("COM1").starts_with("com1_"));
        assert_eq!(game_name("console"), "console");
    }

    #[test]
    fn a_folder_with_cyrillic_is_reached_through_an_ascii_link() {
        let base = std::env::temp_dir().join(format!("rh_alias_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let real = base.join("Мои карты").join("out");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("a.vmf"), "x").unwrap();
        let roots = vec![base.join("ascii_root")];
        {
            let a = Alias::of_in(&real, &roots).unwrap();
            assert!(a.linked());
            let through = a.map(&real.join("a.vmf"));
            assert!(compiler_safe(&through), "{}", through.display());
            assert_eq!(std::fs::read_to_string(&through).unwrap(), "x");
            std::fs::write(a.map(&real.join("a.bsp")), "bsp").unwrap();
            assert_eq!(a.map(Path::new(r"C:\elsewhere\b")), PathBuf::from(r"C:\elsewhere\b"));
        }
        // the link went, what it pointed to stayed
        assert_eq!(std::fs::read_to_string(real.join("a.bsp")).unwrap(), "bsp");
        assert!(std::fs::read_dir(base.join("ascii_root")).unwrap().next().is_none());
        let plain = base.join("ascii_root");
        let a = Alias::of_in(&plain, &roots).unwrap();
        assert!(!a.linked());
        assert_eq!(a.map(&plain.join("x")), plain.join("x"));
        drop(a);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
