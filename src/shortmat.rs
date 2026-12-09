//! Short names for long materials in the compilers' copy of the map.
//!
//! For every cubemap vbsp writes a copy of each reflecting material near it, named
//! `maps/<map>/<material>_<x>_<y>_<z>`, and stops the build when that passes 128 characters. A long map name with
//! one of the map's own blends gets there. Such materials go to the compilers under a short name; the file of
//! that name is the material's own text and ships inside the map.

use std::collections::BTreeMap;

/// vbsp's buffer, with room to spare.
const LIMIT: usize = 120;
/// `_-16384_-16384_-16384`
const COORDS: usize = 21;
const DIR: &str = "rh";

fn patch_len(map: &str, mat: &str) -> usize {
    "maps/".len() + map.len() + 1 + mat.len() + COORDS
}

fn short_of(mat: &str) -> String {
    let h = mat.bytes().fold(2166136261u32, |h, c| (h ^ c.to_ascii_lowercase() as u32).wrapping_mul(16777619));
    format!("{DIR}/{h:08x}")
}

/// `text` with the too long reflecting materials of its sides renamed, and the files (path in the game, bytes) of
/// the new names. `read` gives a material's `$envmap` and the bytes of its file.
pub fn stage(text: String, map: &str, envmap: &dyn Fn(&str) -> Option<String>, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> (String, Vec<(String, Vec<u8>)>) {
    const KEY: &str = "\"material\" \"";
    let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut files = Vec::new();
    for line in text.lines() {
        let Some(m) = line.trim().strip_prefix(KEY).and_then(|r| r.strip_suffix('"')) else { continue };
        if names.contains_key(m) {
            continue;
        }
        let short = (patch_len(map, m) > LIMIT && envmap(m).is_some_and(|e| e.trim().eq_ignore_ascii_case("env_cubemap")))
            .then(|| short_of(m))
            .filter(|s| patch_len(map, s) <= LIMIT)
            .and_then(|s| read(m).map(|bytes| (s, bytes)));
        names.insert(
            m.to_string(),
            short.map(|(s, bytes)| {
                files.push((format!("materials/{s}.vmt"), bytes));
                s.to_ascii_uppercase()
            }),
        );
    }
    if files.is_empty() {
        return (text, files);
    }
    let mut out = text;
    for (m, s) in &names {
        if let Some(s) = s {
            out = out.replace(&format!("{KEY}{m}\""), &format!("{KEY}{s}\""));
        }
    }
    files.sort();
    files.dedup_by(|a, b| a.0 == b.0);
    (out, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_reflecting_material_goes_under_a_short_name() {
        let long = "RH_OBSCHAYA_KARTA_KOPIYA_20261209_030918_TE/BLEND_TILES086_1K_JPG_TILES088_1K_JPG_2B59C9";
        let map = "obschaya_karta-kopiya-20261209-030918_test_c294";
        let t = format!("side\n{{\n\t\"material\" \"{long}\"\n}}\nside\n{{\n\t\"material\" \"{long}_DULL\"\n}}\nside\n{{\n\t\"material\" \"BRICK/WALL01\"\n}}\n");
        let envmap = |m: &str| (!m.ends_with("_DULL")).then(|| "env_cubemap".to_string());
        let read = |m: &str| Some(format!("text of {m}").into_bytes());
        let (out, files) = stage(t.clone(), map, &envmap, &read);
        assert_eq!(files.len(), 1);
        let short = files[0].0.trim_start_matches("materials/").trim_end_matches(".vmt").to_ascii_uppercase();
        assert!(patch_len(map, &short) <= LIMIT, "{short}");
        assert_eq!(files[0].1, format!("text of {long}").into_bytes());
        assert!(out.contains(&format!("\"material\" \"{short}\"")) && !out.contains(&format!("\"material\" \"{long}\"\n")), "{out}");
        // a material that reflects nothing gets no copy from vbsp, and a short one fits
        assert!(out.contains(&format!("\"material\" \"{long}_DULL\"")) && out.contains("\"material\" \"BRICK/WALL01\""));
        assert_eq!(stage(t, "m", &envmap, &read).1.len(), 0);
    }
}
