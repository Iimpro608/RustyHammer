//! Frame times, process CPU and memory for the `perf` command and the «Скорость» line.
//!
//! Frame times come from real time between frames. A frame that follows a sleep (nothing asked for it)
//! is counted for fps but not as a frame time; idle cost is the process CPU time over the wall time.

use std::collections::VecDeque;
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::renderer::RenderDevice;
use serde_json::{Value, json};

/// About a minute at 144 fps; reports cover what happened since the last reset.
const KEEP: usize = 8192;

#[derive(Resource)]
pub struct Perf {
    since: Instant,
    last: Option<Instant>,
    /// (seconds since `since`, frame ms)
    frames: VecDeque<(f32, f32)>,
    cpu0: f64,
    /// Longest frames with their time, for hitch hunting.
    worst: Vec<(f32, f32)>,
    slept: usize,
    /// Wall-clock start of the last frames, Unix ms: the wake checks match them to input they sent.
    stamps: VecDeque<f64>,
}

impl Default for Perf {
    fn default() -> Self {
        Self { since: Instant::now(), last: None, frames: VecDeque::new(), cpu0: cpu_seconds(), worst: Vec::new(), slept: 0, stamps: VecDeque::new() }
    }
}

impl Perf {
    pub fn reset(&mut self) {
        *self = Perf::default();
        if let Ok(mut v) = crate::idle::REASONS.lock() {
            v.clear();
        }
    }

    pub fn report(&self, dev: Option<&RenderDevice>) -> Value {
        let wall = self.since.elapsed().as_secs_f64();
        let mut ms: Vec<f32> = self.frames.iter().map(|f| f.1).collect();
        ms.sort_by(|a, b| a.total_cmp(b));
        let pct = |p: f64| -> Option<f32> { (!ms.is_empty()).then(|| ms[((ms.len() as f64 - 1.0) * p).round() as usize]) };
        let avg = if ms.is_empty() { None } else { Some(ms.iter().sum::<f32>() / ms.len() as f32) };
        let r2 = |v: Option<f32>| v.map(|v| (v * 100.0).round() / 100.0);
        let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let cpu = cpu_seconds() - self.cpu0;
        let (ws, private) = memory();
        let gpu = dev.and_then(|d| d.wgpu_device().generate_allocator_report()).map(|r| {
            json!({"allocated_mb": (r.total_allocated_bytes as f64 / 1048576.0).round(), "reserved_mb": (r.total_reserved_bytes as f64 / 1048576.0).round()})
        });
        let mut worst = self.worst.clone();
        worst.sort_by(|a, b| b.1.total_cmp(&a.1));
        json!({
            "seconds": (wall * 100.0).round() / 100.0,
            "frames": ms.len() + self.slept,
            "after_sleep": self.slept,
            "fps": if wall > 0.0 { (((ms.len() + self.slept) as f64 / wall) * 10.0).round() / 10.0 } else { 0.0 },
            "ms_avg": r2(avg),
            "ms_p50": r2(pct(0.5)),
            "ms_p99": r2(pct(0.99)),
            "ms_p999": r2(pct(0.999)),
            "ms_max": r2(ms.last().copied()),
            "low1_fps": pct(0.99).map(|m| (1000.0 / m).round()),
            "low01_fps": pct(0.999).map(|m| (1000.0 / m).round()),
            "hitches_50ms": ms.iter().filter(|m| **m > 50.0).count(),
            "worst": worst.iter().take(8).map(|(t, m)| json!([(t * 100.0).round() / 100.0, (m * 10.0).round() / 10.0])).collect::<Vec<_>>(),
            "cpu_pct": if wall > 0.0 { ((cpu / wall / cpus) * 1000.0).round() / 10.0 } else { 0.0 },
            "cpu_core_pct": if wall > 0.0 { ((cpu / wall) * 1000.0).round() / 10.0 } else { 0.0 },
            "ram_mb": (ws as f64 / 1048576.0).round(),
            "private_mb": (private as f64 / 1048576.0).round(),
            "heap_mb": heap_mb(),
            "gpu_mem": gpu,
            "frame_at_ms": self.stamps.iter().copied().collect::<Vec<_>>(),
            "awake": crate::idle::REASONS.lock().map(|v| v.iter().map(|(k, n)| json!([k, n])).collect::<Vec<_>>()).unwrap_or_default(),
        })
    }

    /// Median frame time over the last `secs` and how many frames that is; hitches do not move it.
    pub fn median_ms(&self, secs: f32) -> (f32, usize) {
        let now = self.since.elapsed().as_secs_f32();
        let mut v: Vec<f32> = self.frames.iter().rev().take_while(|f| now - f.0 < secs).map(|f| f.1).collect();
        if v.is_empty() {
            return (0.0, 0);
        }
        v.sort_by(|a, b| a.total_cmp(b));
        (v[v.len() / 2], v.len())
    }

    /// Last frame in ms, and the average of the last second, for the settings line.
    pub fn recent(&self) -> (f32, f32) {
        let now = self.since.elapsed().as_secs_f32();
        let last = self.frames.back().map(|f| f.1).unwrap_or(0.0);
        let sec: Vec<f32> = self.frames.iter().rev().take_while(|f| now - f.0 < 1.0).map(|f| f.1).collect();
        (last, if sec.is_empty() { 0.0 } else { sec.len() as f32 })
    }
}

fn sample(mut p: ResMut<Perf>) {
    let now = Instant::now();
    let asked = crate::idle::ASKED.load(std::sync::atomic::Ordering::Relaxed);
    if p.last.is_some() && !asked {
        p.slept += 1;
    } else if let Some(prev) = p.last {
        let ms = (now - prev).as_secs_f32() * 1000.0;
        let t = (now - p.since).as_secs_f32();
        if p.frames.len() == KEEP {
            p.frames.pop_front();
        }
        p.frames.push_back((t, ms));
        if p.worst.len() < 32 {
            p.worst.push((t, ms));
        } else if let Some(i) = p.worst.iter().enumerate().min_by(|a, b| a.1.1.total_cmp(&b.1.1)).map(|(i, _)| i) {
            if p.worst[i].1 < ms {
                p.worst[i] = (t, ms);
            }
        }
    }
    p.last = Some(now);
    if p.stamps.len() == 64 {
        p.stamps.pop_front();
    }
    p.stamps.push_back(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0));
}

pub fn add(app: &mut App) {
    // GPU time per render pass in `perf` (timestamp queries; for measuring only)
    if std::env::var("WF_GPU_TIMES").is_ok_and(|v| v == "1") {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    }
    app.init_resource::<Perf>().init_resource::<WinState>().add_systems(First, (sample, win_state)).add_systems(Last, speed_line);
}

/// Whether the system reports the window covered or minimised: then it paces frames down to a few a second,
/// and frame times say nothing about the editor's own speed.
#[derive(Resource, Default)]
pub struct WinState {
    pub occluded: bool,
}

fn win_state(mut ev: MessageReader<bevy::window::WindowOccluded>, mut s: ResMut<WinState>) {
    for e in ev.read() {
        s.occluded = e.occluded;
    }
}

static LINE: std::sync::Mutex<(Option<Instant>, String)> = std::sync::Mutex::new((None, String::new()));
static WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The «Скорость» line of the settings; asking for it keeps it fresh (twice a second).
pub fn line() -> String {
    WANTED.store(true, std::sync::atomic::Ordering::Relaxed);
    LINE.lock().map(|l| if l.1.is_empty() { "меряю…".to_string() } else { l.1.clone() }).unwrap_or_default()
}

fn speed_line(p: Res<Perf>, dev: Option<Res<RenderDevice>>) {
    if !WANTED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Ok(mut l) = LINE.lock() else { return };
    if l.0.is_some_and(|t| t.elapsed().as_secs_f32() < 0.5) {
        return;
    }
    let (last, n) = p.recent();
    let frames = if crate::idle::ASKED.load(std::sync::atomic::Ordering::Relaxed) || n >= 10.0 {
        format!("{n:.0} к/с, кадр {last:.1} мс")
    } else {
        "в покое: кадры только при изменениях".to_string()
    };
    let vram = dev.and_then(|d| d.wgpu_device().generate_allocator_report()).map(|r| format!(" · видеопамять {:.0} МБ", r.total_reserved_bytes as f64 / 1048576.0)).unwrap_or_default();
    l.1 = format!("{frames} · память {:.0} МБ{vram}", memory().0 as f64 / 1048576.0);
    l.0 = Some(Instant::now());
}

#[cfg(feature = "memtrace")]
pub mod heap {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicIsize, Ordering};

    pub static LIVE: AtomicIsize = AtomicIsize::new(0);

    pub struct Counting;

    // SAFETY: forwards to the system allocator unchanged and only counts sizes
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(l) };
            if !p.is_null() {
                LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
            }
            p
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc_zeroed(l) };
            if !p.is_null() {
                LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) };
            LIVE.fetch_sub(l.size() as isize, Ordering::Relaxed);
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            let q = unsafe { System.realloc(p, l, n) };
            if !q.is_null() {
                LIVE.fetch_add(n as isize - l.size() as isize, Ordering::Relaxed);
            }
            q
        }
    }

    #[global_allocator]
    static GLOBAL: Counting = Counting;

    pub fn live_mb() -> f64 {
        (LIVE.load(Ordering::Relaxed) as f64 / 1048576.0).round()
    }
}

fn heap_mb() -> Option<f64> {
    #[cfg(feature = "memtrace")]
    return Some(heap::live_mb());
    #[cfg(not(feature = "memtrace"))]
    None
}

pub fn memory_mb() -> f64 {
    memory().0 as f64 / 1048576.0
}

#[cfg(windows)]
mod win {
    #[repr(C)]
    #[derive(Default)]
    pub struct FileTime {
        pub lo: u32,
        pub hi: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    pub struct MemCounters {
        pub cb: u32,
        pub page_faults: u32,
        pub peak_ws: usize,
        pub ws: usize,
        pub quota_peak_paged: usize,
        pub quota_paged: usize,
        pub quota_peak_nonpaged: usize,
        pub quota_nonpaged: usize,
        pub pagefile: usize,
        pub peak_pagefile: usize,
        pub private: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetCurrentProcess() -> isize;
        pub fn GetProcessTimes(h: isize, c: *mut FileTime, e: *mut FileTime, k: *mut FileTime, u: *mut FileTime) -> i32;
        pub fn K32GetProcessMemoryInfo(h: isize, m: *mut MemCounters, cb: u32) -> i32;
    }
}

#[cfg(windows)]
fn cpu_seconds() -> f64 {
    let (mut c, mut e, mut k, mut u) = Default::default();
    // SAFETY: plain out-parameters for the current process
    let ok = unsafe { win::GetProcessTimes(win::GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    if ok == 0 {
        return 0.0;
    }
    let t = |f: &win::FileTime| ((f.hi as u64) << 32 | f.lo as u64) as f64 / 1e7;
    t(&k) + t(&u)
}

#[cfg(windows)]
fn memory() -> (usize, usize) {
    let mut m = win::MemCounters { cb: std::mem::size_of::<win::MemCounters>() as u32, ..Default::default() };
    // SAFETY: the struct is PROCESS_MEMORY_COUNTERS_EX with its size filled in
    let ok = unsafe { win::K32GetProcessMemoryInfo(win::GetCurrentProcess(), &mut m, m.cb) };
    if ok == 0 { (0, 0) } else { (m.ws, m.private) }
}

#[cfg(not(windows))]
fn cpu_seconds() -> f64 {
    0.0
}

#[cfg(not(windows))]
fn memory() -> (usize, usize) {
    (0, 0)
}
