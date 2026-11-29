//! Background work stays out of the owner's way: helper threads and the rayon pool run below normal
//! priority on all cores but two, child processes (Python, compilers) start below normal.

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

/// The global rayon pool: loading, terrain, brush keys, catalogue work.
pub fn init_pool() {
    let _ = rayon::ThreadPoolBuilder::new().num_threads(workers()).start_handler(|_| lower()).build_global();
}

/// Creation flag for child processes; grandchildren (vbsp, vvis, vrad) inherit the class.
pub const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
