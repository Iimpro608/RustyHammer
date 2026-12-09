//! Small pictures for long lists of materials: decoded on helper threads, newest request first, put on the
//! GPU a few per frame, and the ones not shown for a while let go.
//!
//! A scroll through thousands of tiles asks for every row it passes. Older requests are dropped from the
//! queue, so the rows the owner stopped at come first instead of after everything scrolled past.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, mpsc};

/// Requests waiting for a worker. Past this the oldest are dropped; they are asked for again if shown.
pub const QUEUE_CAP: usize = 192;
/// Pictures created on the GPU per frame: each is its own texture and bind group in the renderer.
pub const UPLOADS_PER_FRAME: usize = 24;
/// Ready pictures kept (96 px, about 36 KB each); past it the ones not shown longest are let go.
pub const KEEP: usize = 1500;

#[derive(Default)]
struct Want {
    queue: VecDeque<String>,
    closed: bool,
}

/// Newest-first request queue with a cap, shared by the workers.
#[derive(Default)]
pub struct Requests {
    want: Mutex<Want>,
    cv: Condvar,
}

impl Requests {
    /// Puts `name` at the front; returns the requests dropped off the back to stay under `cap`.
    pub fn push(&self, name: String, cap: usize) -> Vec<String> {
        let mut w = self.want.lock().unwrap_or_else(|e| e.into_inner());
        w.queue.push_front(name);
        let mut dropped = Vec::new();
        while w.queue.len() > cap.max(1) {
            if let Some(n) = w.queue.pop_back() {
                dropped.push(n);
            }
        }
        drop(w);
        self.cv.notify_one();
        dropped
    }

    /// The newest request, waiting for one; `None` once closed.
    pub fn take(&self) -> Option<String> {
        let mut w = self.want.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if w.closed {
                return None;
            }
            if let Some(n) = w.queue.pop_front() {
                return Some(n);
            }
            w = self.cv.wait(w).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn close(&self) {
        self.want.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        self.cv.notify_all();
    }
}

pub type Rgba = (u32, u32, Vec<u8>);

/// Workers decoding pictures for one content index; dropping it stops them.
pub struct Loader {
    req: Arc<Requests>,
    rx: Mutex<mpsc::Receiver<(String, Option<Rgba>)>>,
    /// Decoded and not yet on the GPU.
    pub arrived: VecDeque<(String, Option<Rgba>)>,
}

impl Loader {
    pub fn new(workers: usize, decode: impl Fn(&str) -> Option<Rgba> + Send + Sync + 'static) -> Self {
        let req = Arc::new(Requests::default());
        let (tx, rx) = mpsc::channel();
        let decode = Arc::new(decode);
        for _ in 0..workers.max(1) {
            let (req, tx, decode) = (req.clone(), tx.clone(), decode.clone());
            crate::bg::spawn(move || {
                while let Some(n) = req.take() {
                    let img = decode(&n);
                    if tx.send((n, img)).is_err() {
                        break;
                    }
                    crate::idle::wake();
                }
            });
        }
        Loader { req, rx: Mutex::new(rx), arrived: VecDeque::new() }
    }

    pub fn ask(&self, name: String) -> Vec<String> {
        self.req.push(name, QUEUE_CAP)
    }

    /// Moves what the workers finished into [`Loader::arrived`].
    pub fn collect(&mut self) {
        if let Ok(rx) = self.rx.lock() {
            self.arrived.extend(rx.try_iter());
        }
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.req.close();
    }
}

/// Which of the `used` pictures (name → frame last shown) to let go so that `keep` remain; pictures shown
/// at or after `recent` stay whatever the count. Oldest first.
pub fn stale(used: &HashMap<String, u64>, keep: usize, recent: u64) -> Vec<String> {
    if used.len() <= keep {
        return Vec::new();
    }
    let mut old: Vec<(&String, u64)> = used.iter().filter(|(_, t)| **t < recent).map(|(n, t)| (n, *t)).collect();
    old.sort_by_key(|x| x.1);
    // down to three quarters, so the sort does not run again on the very next picture
    let n = (used.len() - keep * 3 / 4).min(old.len());
    old.into_iter().take(n).map(|(n, _)| n.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_request_goes_first_and_old_ones_fall_off() {
        let r = Requests::default();
        assert!(r.push("a".into(), 2).is_empty());
        assert!(r.push("b".into(), 2).is_empty());
        assert_eq!(r.push("c".into(), 2), vec!["a".to_string()]);
        assert_eq!(r.take().as_deref(), Some("c"));
        assert_eq!(r.take().as_deref(), Some("b"));
        r.close();
        assert_eq!(r.take(), None);
    }

    #[test]
    fn stale_keeps_recent_and_lets_oldest_go() {
        let used: HashMap<String, u64> = (0..10u64).map(|k| (format!("m{k}"), k)).collect();
        assert!(stale(&used, 10, 100).is_empty());
        let gone = stale(&used, 8, 100);
        // 10 - 8*3/4 = 4, oldest first
        assert_eq!(gone, vec!["m0", "m1", "m2", "m3"]);
        // everything shown lately stays even over the limit
        assert!(stale(&used, 2, 0).is_empty());
        let gone = stale(&used, 4, 8);
        assert_eq!(gone.len(), 7);
        assert!(gone.iter().all(|n| n != "m8" && n != "m9"));
    }

    #[test]
    fn loader_decodes_and_stops_when_dropped() {
        let mut l = Loader::new(2, |n| (n == "ok").then(|| (1, 1, vec![0, 0, 0, 255])));
        l.ask("ok".into());
        l.ask("bad".into());
        let t = std::time::Instant::now();
        while l.arrived.len() < 2 && t.elapsed().as_secs() < 5 {
            l.collect();
            std::thread::yield_now();
        }
        let mut got: Vec<_> = l.arrived.drain(..).map(|(n, i)| (n, i.is_some())).collect();
        got.sort();
        assert_eq!(got, vec![("bad".to_string(), false), ("ok".to_string(), true)]);
    }
}
