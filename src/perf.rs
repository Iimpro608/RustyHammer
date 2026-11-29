//! Frame times, process CPU and memory for the `perf` command and the «Скорость» line.
//!
//! Frame times come from real time between frames, so a frame that never happens (the loop asleep)
//! counts as nothing; idle cost is the process CPU time over the wall time instead.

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
}

impl Default for Perf {
    fn default() -> Self {
        Self { since: Instant::now(), last: None, frames: VecDeque::new(), cpu0: cpu_seconds(), worst: Vec::new() }
    }
}

impl Perf {
    pub fn reset(&mut self) {
        *self = Perf::default();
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
            "frames": ms.len(),
            "fps": if wall > 0.0 { ((ms.len() as f64 / wall) * 10.0).round() / 10.0 } else { 0.0 },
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
            "gpu_mem": gpu,
        })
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
    if let Some(prev) = p.last {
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
}

pub fn add(app: &mut App) {
    app.init_resource::<Perf>().add_systems(First, sample);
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
