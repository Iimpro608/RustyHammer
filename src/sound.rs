//! Sounds of the map: soundscape and sound-script names resolved to files, decoded into something the
//! audio backend accepts, and played one at a time from the properties card.
//!
//! Source keeps many .wav files as MS or IMA ADPCM, which the backend cannot read; those are turned
//! into 16-bit PCM here. Every file is test-decoded before it is handed over, because the backend
//! panics on data it does not understand.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::kv::{self, Node};
use crate::vfs::{Vfs, normalize};

#[derive(Clone, Debug)]
pub struct Wave {
    /// Path under the content roots, with `sound/`.
    pub path: String,
    /// "петля" for looping parts of a soundscape, "время от времени" for random ones.
    pub how: &'static str,
    pub volume: String,
}

#[derive(Default)]
pub struct Index {
    scapes: HashMap<String, Node>,
    scripts: HashMap<String, Node>,
    scripts_read: bool,
    pub scape_files: Vec<String>,
}

#[derive(Resource, Default)]
pub struct Sounds {
    index: Option<Index>,
    /// What is playing: the wave path and the entity of the player.
    pub playing: Option<(String, Entity)>,
    pub last_error: Option<String>,
    /// Folders outside the content roots that hold the map's own scripts (the build output).
    pub extra_dirs: Vec<PathBuf>,
}

/// Strips the sound-character prefixes (`*`, `#`, `)`, `^` and the like) and adds `sound/`.
pub fn wave_path(w: &str) -> String {
    let t = w.trim().trim_start_matches(|c: char| "*#@<>^)}(!?$&~`+%".contains(c));
    let n = normalize(t);
    if n.starts_with("sound/") { n } else { format!("sound/{n}") }
}

fn is_file_name(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.ends_with(".wav") || l.ends_with(".mp3") || l.ends_with(".ogg")
}

impl Sounds {
    pub fn with_dirs(extra_dirs: Vec<PathBuf>) -> Sounds {
        Sounds { extra_dirs, ..Default::default() }
    }

    fn index(&mut self, vfs: &Vfs) -> &mut Index {
        if self.index.is_none() {
            let mut idx = Index::default();
            let mut texts: Vec<(String, String)> = Vec::new();
            for f in vfs.list("scripts/") {
                if f.contains("soundscape") && f.ends_with(".txt") {
                    if let Some(b) = vfs.read(&f) {
                        texts.push((f.clone(), String::from_utf8_lossy(&b).into_owned()));
                    }
                }
            }
            for d in &self.extra_dirs {
                let Ok(rd) = std::fs::read_dir(d) else { continue };
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.contains("soundscape") && name.ends_with(".txt") {
                        if let Ok(t) = std::fs::read_to_string(e.path()) {
                            texts.push((e.path().display().to_string(), t));
                        }
                    }
                }
            }
            for (f, t) in texts {
                let nodes = kv::parse(&t);
                if !nodes.is_empty() {
                    idx.scape_files.push(f);
                }
                for n in nodes {
                    idx.scapes.entry(n.key.to_ascii_lowercase()).or_insert(n);
                }
            }
            self.index = Some(idx);
        }
        self.index.as_mut().unwrap()
    }

    /// Every soundscape name of the content and the map's own scripts, as written, sorted.
    pub fn scape_names(&mut self, vfs: &Vfs) -> Vec<String> {
        let mut v: Vec<String> = self.index(vfs).scapes.values().map(|n| n.key.clone()).collect();
        v.sort_by_key(|n| n.to_ascii_lowercase());
        v
    }

    /// A soundscape block by name, as written.
    pub fn scape(&mut self, vfs: &Vfs, name: &str) -> Option<Node> {
        self.index(vfs).scapes.get(&name.to_ascii_lowercase()).cloned()
    }

    /// Files a soundscape plays, following `playsoundscape` a few levels down.
    pub fn soundscape(&mut self, vfs: &Vfs, name: &str) -> Option<Vec<Wave>> {
        let idx = self.index(vfs);
        let root = idx.scapes.get(&name.to_ascii_lowercase())?.clone();
        let mut out = Vec::new();
        collect(idx, &root, &mut out, 0);
        Some(out)
    }

    /// Files behind an ambient_generic `message`: a file name as is, or a sound-script entry.
    pub fn message(&mut self, vfs: &Vfs, msg: &str) -> Vec<Wave> {
        if msg.trim().is_empty() {
            return vec![];
        }
        if is_file_name(msg) {
            return vec![Wave { path: wave_path(msg), how: "", volume: String::new() }];
        }
        let idx = self.index(vfs);
        if !idx.scripts_read {
            idx.scripts_read = true;
            for f in vfs.list("scripts/") {
                if f.contains("sound") && !f.contains("soundscape") && f.ends_with(".txt") {
                    if let Some(b) = vfs.read(&f) {
                        for n in kv::parse(&String::from_utf8_lossy(&b)) {
                            idx.scripts.entry(n.key.to_ascii_lowercase()).or_insert(n);
                        }
                    }
                }
            }
        }
        let Some(n) = idx.scripts.get(&msg.trim().to_ascii_lowercase()) else { return vec![] };
        let vol = n.get("volume").unwrap_or("").to_string();
        let mut out: Vec<Wave> = n.children().iter().filter(|c| c.key.eq_ignore_ascii_case("wave")).filter_map(|c| c.str()).map(|w| Wave { path: wave_path(w), how: "", volume: vol.clone() }).collect();
        if let Some(r) = n.block("rndwave") {
            out.extend(r.children().iter().filter_map(|c| c.str()).map(|w| Wave { path: wave_path(w), how: "одно из", volume: vol.clone() }));
        }
        out
    }

}

fn collect(idx: &Index, n: &Node, out: &mut Vec<Wave>, depth: usize) {
    for c in n.children() {
        let k = c.key.to_ascii_lowercase();
        match k.as_str() {
            "playlooping" => {
                let vol = c.get("volume").unwrap_or("").to_string();
                if let Some(w) = c.get("wave") {
                    out.push(Wave { path: wave_path(w), how: "петля", volume: vol });
                }
            }
            "playrandom" => {
                let vol = c.get("volume").unwrap_or("").to_string();
                if let Some(r) = c.block("rndwave") {
                    for w in r.children().iter().filter_map(|x| x.str()) {
                        out.push(Wave { path: wave_path(w), how: "время от времени", volume: vol.clone() });
                    }
                }
            }
            "playsoundscape" if depth < 4 => {
                if let Some(name) = c.get("name") {
                    if let Some(sub) = idx.scapes.get(&name.to_ascii_lowercase()) {
                        collect(idx, &sub.clone(), out, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------------------------------------ decoding

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]))
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

struct Fmt {
    tag: u16,
    channels: u16,
    rate: u32,
    block_align: u16,
    bits: u16,
    samples_per_block: u16,
    coefs: Vec<(i32, i32)>,
}

fn pcm_wav(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    v.extend_from_slice(&(channels * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

const MS_ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
const MS_COEF: [(i32, i32); 7] = [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];

fn ms_adpcm(f: &Fmt, data: &[u8]) -> Option<Vec<i16>> {
    let ch = f.channels as usize;
    let ba = f.block_align as usize;
    if ch == 0 || ch > 2 || ba < 7 * ch {
        return None;
    }
    let coefs = if f.coefs.is_empty() { MS_COEF.to_vec() } else { f.coefs.clone() };
    let mut out = Vec::new();
    for blk in data.chunks(ba) {
        if blk.len() < 7 * ch {
            break;
        }
        let mut pred = [0usize; 2];
        let mut delta = [0i32; 2];
        let mut s1 = [0i32; 2];
        let mut s2 = [0i32; 2];
        let mut o = 0;
        for c in 0..ch {
            pred[c] = (blk[o] as usize).min(coefs.len() - 1);
            o += 1;
        }
        for c in 0..ch {
            delta[c] = i16::from_le_bytes([blk[o], blk[o + 1]]) as i32;
            o += 2;
        }
        for c in 0..ch {
            s1[c] = i16::from_le_bytes([blk[o], blk[o + 1]]) as i32;
            o += 2;
        }
        for c in 0..ch {
            s2[c] = i16::from_le_bytes([blk[o], blk[o + 1]]) as i32;
            o += 2;
        }
        for c in 0..ch {
            out.push(s2[c] as i16);
        }
        for c in 0..ch {
            out.push(s1[c] as i16);
        }
        let mut c = 0;
        for &b in &blk[o..] {
            for nib in [(b >> 4) as i32, (b & 15) as i32] {
                let (c1, c2) = coefs[pred[c]];
                let mut p = (s1[c] * c1 + s2[c] * c2) / 256;
                let signed = if nib >= 8 { nib - 16 } else { nib };
                p += signed * delta[c];
                let p = p.clamp(-32768, 32767);
                s2[c] = s1[c];
                s1[c] = p;
                delta[c] = (MS_ADAPT[nib as usize] * delta[c] / 256).max(16);
                out.push(p as i16);
                c = (c + 1) % ch;
            }
        }
    }
    Some(out)
}

const IMA_STEP: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253,
    279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660,
    4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const IMA_INDEX: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

fn ima_adpcm(f: &Fmt, data: &[u8]) -> Option<Vec<i16>> {
    let ch = f.channels as usize;
    let ba = f.block_align as usize;
    if ch == 0 || ch > 2 || ba < 4 * ch {
        return None;
    }
    let mut out = Vec::new();
    for blk in data.chunks(ba) {
        if blk.len() < 4 * ch {
            break;
        }
        let mut val = [0i32; 2];
        let mut idx = [0i32; 2];
        for c in 0..ch {
            val[c] = i16::from_le_bytes([blk[c * 4], blk[c * 4 + 1]]) as i32;
            idx[c] = (blk[c * 4 + 2] as i32).clamp(0, 88);
        }
        let body = &blk[4 * ch..];
        // nibbles come in 4-byte groups per channel
        let groups = body.len() / (4 * ch);
        let mut per: Vec<Vec<i16>> = vec![Vec::new(); ch];
        for c in 0..ch {
            per[c].push(val[c] as i16);
        }
        for g in 0..groups {
            for c in 0..ch {
                let chunk = &body[(g * ch + c) * 4..(g * ch + c) * 4 + 4];
                for &b in chunk {
                    for nib in [(b & 15) as i32, (b >> 4) as i32] {
                        let step = IMA_STEP[idx[c] as usize];
                        let mut diff = step >> 3;
                        if nib & 1 != 0 {
                            diff += step >> 2;
                        }
                        if nib & 2 != 0 {
                            diff += step >> 1;
                        }
                        if nib & 4 != 0 {
                            diff += step;
                        }
                        if nib & 8 != 0 {
                            val[c] -= diff;
                        } else {
                            val[c] += diff;
                        }
                        val[c] = val[c].clamp(-32768, 32767);
                        idx[c] = (idx[c] + IMA_INDEX[nib as usize]).clamp(0, 88);
                        per[c].push(val[c] as i16);
                    }
                }
            }
        }
        let n = per[0].len();
        for k in 0..n {
            for c in 0..ch {
                out.push(*per[c].get(k).unwrap_or(&0));
            }
        }
    }
    Some(out)
}

/// A .wav as the backend wants it: PCM is kept, ADPCM is decoded, MP3-in-WAV is unwrapped.
fn normalize_wav(b: &[u8]) -> Result<Vec<u8>, String> {
    if b.get(0..4) != Some(b"RIFF") || b.get(8..12) != Some(b"WAVE") {
        return Err("не RIFF/WAVE".into());
    }
    let mut o = 12;
    let mut fmt: Option<Fmt> = None;
    let mut data: Option<&[u8]> = None;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let len = u32le(b, o + 4).unwrap_or(0) as usize;
        let body = &b[o + 8..(o + 8 + len).min(b.len())];
        if id == b"fmt " {
            let mut f = Fmt {
                tag: u16le(body, 0).unwrap_or(0),
                channels: u16le(body, 2).unwrap_or(0),
                rate: u32le(body, 4).unwrap_or(0),
                block_align: u16le(body, 12).unwrap_or(0),
                bits: u16le(body, 14).unwrap_or(0),
                samples_per_block: u16le(body, 18).unwrap_or(0),
                coefs: Vec::new(),
            };
            if f.tag == 2 {
                let n = u16le(body, 20).unwrap_or(0) as usize;
                for k in 0..n {
                    if let (Some(a), Some(c)) = (u16le(body, 22 + k * 4), u16le(body, 24 + k * 4)) {
                        f.coefs.push((a as i16 as i32, c as i16 as i32));
                    }
                }
            }
            fmt = Some(f);
        } else if id == b"data" {
            data = Some(body);
        }
        o += 8 + len + (len & 1);
    }
    let f = fmt.ok_or("нет блока fmt")?;
    let d = data.ok_or("нет блока data")?;
    let _ = f.samples_per_block;
    match f.tag {
        1 if f.bits == 16 || f.bits == 8 => Ok(pcm_wav_passthrough(&f, d)),
        2 => ms_adpcm(&f, d).map(|s| pcm_wav(f.channels, f.rate, &s)).ok_or_else(|| "MS ADPCM не разобран".into()),
        0x11 => ima_adpcm(&f, d).map(|s| pcm_wav(f.channels, f.rate, &s)).ok_or_else(|| "IMA ADPCM не разобран".into()),
        0x55 => Ok(d.to_vec()),
        t => Err(format!("формат WAV {t:#x} не поддерживается")),
    }
}

/// PCM rewritten with only the fmt and data chunks: Source files carry cue and loop chunks.
fn pcm_wav_passthrough(f: &Fmt, d: &[u8]) -> Vec<u8> {
    if f.bits == 16 {
        let s: Vec<i16> = d.chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect();
        pcm_wav(f.channels, f.rate, &s)
    } else {
        let s: Vec<i16> = d.iter().map(|&x| ((x as i16) - 128) << 8).collect();
        pcm_wav(f.channels, f.rate, &s)
    }
}

/// Bytes ready to play, or why not. Checked with the same decoder the backend uses.
pub fn playable(vfs: &Vfs, path: &str) -> Result<Vec<u8>, String> {
    let raw = vfs.read(path).ok_or_else(|| format!("нет файла {path}"))?;
    let bytes = if path.ends_with(".wav") { normalize_wav(&raw)? } else { raw };
    let len = bytes.len() as u64;
    rodio::Decoder::builder().with_data(Cursor::new(bytes.clone())).with_byte_len(len).build().map_err(|e| format!("не читается: {e}"))?;
    Ok(bytes)
}

/// Plays a file (stopping the previous one); `volume` 0..1.
pub fn play(world: &mut World, path: &str, looped: bool, volume: f32) -> Result<serde_json::Value, String> {
    let vfs = world.get_resource::<crate::assets::Lib>().ok_or("контент не загружен")?.vfs.clone();
    let bytes = playable(&vfs, path)?;
    let n = bytes.len();
    let h = world.resource_mut::<Assets<AudioSource>>().add(AudioSource { bytes: Arc::from(bytes) });
    let settings = if looped { PlaybackSettings::LOOP } else { PlaybackSettings::DESPAWN };
    let e = world.spawn((AudioPlayer(h), settings.with_volume(Volume::Linear(volume.clamp(0.0, 1.0))))).id();
    let old = world.resource_mut::<Sounds>().playing.replace((path.to_string(), e));
    if let Some((_, o)) = old {
        if let Ok(em) = world.get_entity_mut(o) {
            em.despawn();
        }
    }
    world.resource_mut::<Sounds>().last_error = None;
    Ok(serde_json::json!({"playing": path, "bytes": n, "from": vfs.origin(path)}))
}

pub fn stop(world: &mut World) {
    if let Some((_, e)) = world.resource_mut::<Sounds>().playing.take() {
        if let Ok(em) = world.get_entity_mut(e) {
            em.despawn();
        }
    }
}

/// Forgets a one-shot sound that has finished.
pub fn tidy(world: &mut World) {
    let gone = match &world.resource::<Sounds>().playing {
        Some((_, e)) => world.get_entity(*e).is_err(),
        None => false,
    };
    if gone {
        world.resource_mut::<Sounds>().playing = None;
    }
}
