//! Background work stays out of the owner's way: helper threads nobody waits on (thumbnails, bake, sky cover,
//! crash copy) run below normal priority, child processes (Python, compilers) start below normal. The map
//! loader and the global rayon pool (loading, terrain strokes, brush keys) run at normal priority on all
//! cores but two: the owner is waiting for them.

use std::thread::JoinHandle;

/// Cores left to the rest of the machine.
const SPARE: usize = 2;

pub fn workers() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(SPARE).max(1)
}

#[cfg(windows)]
pub fn lower() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
#[cfg(not(windows))]
pub fn lower() {}

/// `std::thread::spawn` for background work.
pub fn spawn<F, T>(f: F) -> JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    std::thread::spawn(move || {
        lower();
        f()
    })
}

/// `std::thread::spawn` at normal priority, for work the owner waits on.
pub fn spawn_waited<F, T>(f: F) -> JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    std::thread::spawn(f)
}

/// The global rayon pool: loading, terrain, brush keys, catalogue work.
pub fn init_pool() {
    let _ = rayon::ThreadPoolBuilder::new().num_threads(workers()).build_global();
}

/// A rayon pool below normal priority, for parallel work nobody waits on (bake, sky cover).
pub fn low_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(workers()).thread_name(|i| format!("wfedit-low-{i}")).start_handler(|_| lower()).build().expect("low-priority pool"))
}

/// Creation flag for child processes; grandchildren (vbsp, vvis, vrad) inherit the class.
pub const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
