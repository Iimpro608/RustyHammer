//! A picture in the system clipboard becomes an own texture: Ctrl+V with no text field in focus, or «Вставить из
//! буфера». Pixels (a screenshot, «Копировать изображение» in a browser) are saved as a PNG for the card; picture
//! files copied in Explorer are taken as they are, like a drop.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// The clipboard's change counter when the editor last copied things of the map: a picture put there later is
/// what Ctrl+V means, an older one is not.
static COPY_SEQ: AtomicU32 = AtomicU32::new(0);

const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "tga", "bmp"];

/// A test run whose machine clipboard holds something it could not put back reads a picture file in its place
/// (no file — an empty clipboard); everything after reading the clipboard is the same.
fn stand_in() -> Option<PathBuf> {
    std::env::var_os("WF_CLIPBOARD_FILE").map(PathBuf::from)
}

#[cfg(windows)]
fn seq() -> u32 {
    if let Some(f) = stand_in() {
        return std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u32 | 1).unwrap_or(0);
    }
    clipboard_win::raw::seq_num().map(|n| n.get()).unwrap_or(0)
}

#[cfg(not(windows))]
fn seq() -> u32 {
    0
}

/// Called when the editor copies things of the map (its own clipboard, not the system one).
pub fn mark_copy() {
    COPY_SEQ.store(seq(), Ordering::Relaxed);
}

/// Something was put into the system clipboard after the editor's own last copy. When the counter cannot be read
/// the editor's own copy wins, if there is one.
pub fn newer_than_copy() -> bool {
    let (s, copied) = (seq(), COPY_SEQ.load(Ordering::Relaxed));
    if s == 0 {
        return copied == 0;
    }
    s != copied
}

pub enum Got {
    Pixels(image::RgbaImage),
    Files(Vec<PathBuf>),
}

fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| PICTURES.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}

/// Only asks which formats are there: cheap enough for every Ctrl+V.
#[cfg(windows)]
pub fn may_hold_picture() -> bool {
    use clipboard_win::{formats, is_format_avail, register_format};
    if let Some(f) = stand_in() {
        return f.is_file();
    }
    is_format_avail(formats::CF_DIB) || is_format_avail(formats::CF_DIBV5) || register_format("PNG").is_some_and(|f| is_format_avail(f.get())) || is_format_avail(formats::CF_HDROP)
}

#[cfg(not(windows))]
pub fn may_hold_picture() -> bool {
    true
}

/// The picture in the clipboard, if there is one: picture files first (Explorer puts a file's icon as pixels too).
pub fn take() -> Result<Option<Got>, String> {
    if let Some(f) = stand_in() {
        return match std::fs::read(&f) {
            Ok(b) => decode(&b).map(|i| Some(Got::Pixels(i))),
            Err(_) => Ok(None),
        };
    }
    let mut c = arboard::Clipboard::new().map_err(|e| format!("буфер обмена недоступен: {e}"))?;
    if let Ok(files) = c.get().file_list() {
        let pics: Vec<PathBuf> = files.into_iter().filter(|p| is_picture(p) && p.is_file()).collect();
        // files that are not pictures: the pixels Explorer adds are their icon, not something to paste
        return Ok((!pics.is_empty()).then_some(Got::Files(pics)));
    }
    match c.get_image() {
        Ok(img) => {
            let (w, h) = (img.width as u32, img.height as u32);
            if w > 16384 || h > 16384 {
                return Err(format!("картинка {w}×{h} слишком большая — сохраните её файлом и перетащите в окно"));
            }
            image::RgbaImage::from_raw(w, h, img.bytes.into_owned()).map(|i| Some(Got::Pixels(i))).ok_or_else(|| "картинка в буфере обмена испорчена".to_string())
        }
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(e) => Err(format!("картинка из буфера обмена не читается: {e}")),
    }
}

/// Where pasted pixels wait for their card: a hidden folder of the library, one folder per paste so the card's
/// title stays «Картинка из буфера». Pastes older than a day are cleared away, except those `keep` (open cards) uses.
pub fn save_pixels(img: &image::RgbaImage, root: &Path, keep: &[PathBuf]) -> Result<PathBuf, String> {
    let base = root.join(".pasted");
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 86_400);
            if old && !keep.iter().any(|k| k.starts_with(e.path())) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let dir = base.join(crate::content::library::new_uid());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let p = dir.join("Картинка из буфера.png");
    img.save_with_format(&p, image::ImageFormat::Png).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p)
}

/// A picture as the clipboard would give it, for tests that must not touch the real clipboard.
pub fn decode(bytes: &[u8]) -> Result<image::RgbaImage, String> {
    image::load_from_memory(bytes).map(|i| i.to_rgba8()).map_err(|e| format!("картинка не читается: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_round_trip_through_the_saved_png() {
        let d = std::env::temp_dir().join(format!("rh_clip_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let img = image::RgbaImage::from_fn(37, 19, |x, y| image::Rgba([x as u8 * 6, y as u8 * 13, 90, if x < 5 { 0 } else { 255 }]));
        let p = save_pixels(&img, &d, &[]).unwrap();
        assert_eq!(p.file_stem().unwrap().to_string_lossy(), "Картинка из буфера");
        let back = decode(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(back, img);
        assert!(is_picture(Path::new("a/B.JPG")) && !is_picture(Path::new("a/b.txt")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
