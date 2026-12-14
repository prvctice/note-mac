//! Test support: how much of a thread's stack a piece of work uses. The
//! thread paints its unused stack with a pattern before the work and scans
//! for the lowest overwritten word after it (macOS only; elsewhere the
//! guard page alone stands between the work and its budget).
#[cfg(target_os = "macos")]
const PAINT: u64 = 0x5afe_c0de_5afe_c0de;

#[cfg(target_os = "macos")]
mod bounds {
    use std::ffi::c_void;
    extern "C" {
        fn pthread_self() -> *mut c_void;
        fn pthread_get_stackaddr_np(thread: *mut c_void) -> *mut c_void;
        fn pthread_get_stacksize_np(thread: *mut c_void) -> usize;
    }
    /// This thread's stack: (lowest usable address, top).
    pub fn of_this_thread() -> (usize, usize) {
        // SAFETY: plain queries about the calling thread.
        unsafe {
            let thread = pthread_self();
            let top = pthread_get_stackaddr_np(thread) as usize;
            (top - pthread_get_stacksize_np(thread), top)
        }
    }
}

/// The current stack depth's address (just below the caller's frame).
#[cfg(target_os = "macos")]
#[inline(never)]
fn here() -> usize {
    let marker = 0u8;
    std::hint::black_box(&marker) as *const u8 as usize
}

/// Fill this thread's unused stack with `PAINT`, from 8 KiB below the
/// current depth (clear of every live frame) down to the bottom. Returns
/// the painted floor.
#[cfg(target_os = "macos")]
#[inline(never)]
pub(crate) fn paint_below_caller() -> usize {
    let (low, _) = bounds::of_this_thread();
    let floor = (low + 1024).next_multiple_of(8);
    let ceiling = (here() - 8 * 1024) & !7;
    let mut at = floor;
    while at < ceiling {
        // SAFETY: inside this thread's own mapped stack, below every live
        // frame (the callers' and this function's are above `ceiling`).
        unsafe { std::ptr::write_volatile(at as *mut u64, PAINT) };
        at += 8;
    }
    floor
}

/// Bytes of this thread's stack ever used, from its top down to the lowest
/// word no longer holding `PAINT`.
#[cfg(target_os = "macos")]
#[inline(never)]
pub(crate) fn high_water(floor: usize) -> usize {
    let (_, top) = bounds::of_this_thread();
    let mut at = floor;
    // SAFETY: reads the region painted by `paint_below_caller`.
    while at < top && unsafe { std::ptr::read_volatile(at as *const u64) } == PAINT {
        at += 8;
    }
    top - at
}

/// Run `work` on a thread of exactly `stack` bytes and return its result
/// and, on macOS, the most stack it used (the thread's start included).
/// Overflowing `stack` aborts the test binary ("has overflowed its stack").
pub(crate) fn on_stack<T: Send + 'static>(
    name: &str,
    stack: usize,
    work: impl FnOnce() -> T + Send + 'static,
) -> (T, Option<usize>) {
    std::thread::Builder::new()
        .name(name.into())
        .stack_size(stack)
        .spawn(move || {
            #[cfg(target_os = "macos")]
            let floor = paint_below_caller();
            let out = work();
            #[cfg(target_os = "macos")]
            return (out, Some(high_water(floor)));
            #[cfg(not(target_os = "macos"))]
            (out, None)
        })
        .unwrap()
        .join()
        .unwrap()
}
