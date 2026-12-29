//! The words on screen while a backup is put back (update/backup.rs
//! `restore_asked`). That happens before NOTE opens anything, and with many
//! recordings it takes the better part of a minute. The small window is a NOTE
//! of its own, started with [`FLAG`]: it only shows, so nothing it does can
//! reach the Library, and it goes when the one that started it lets go of its
//! input, however that one ends.
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::Duration;

pub const FLAG: &str = "--restoring";
/// A small Library is back sooner than this, and shows nothing.
const DELAY: Duration = Duration::from_millis(600);

/// Shows the window while it lives, once [`DELAY`] has passed.
pub struct Shown {
    done: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}
impl Shown {
    pub fn start() -> Self {
        let program = std::env::current_exe().ok();
        Self::after(DELAY, move || {
            let mut window = Command::new(program?);
            window.arg(FLAG);
            Some(window)
        })
    }
    fn after(delay: Duration, window: impl FnOnce() -> Option<Command> + Send + 'static) -> Self {
        let (done, wait) = mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            if wait.recv_timeout(delay) != Err(RecvTimeoutError::Timeout) {
                return;
            }
            let Some(mut window) = window() else { return };
            // Without it the restore goes on just the same.
            let Ok(mut child) = window.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
                return;
            };
            let input = child.stdin.take();
            let _ = wait.recv();
            drop(input);
            let _ = child.wait();
        });
        Self { done: Some(done), thread: Some(thread) }
    }
}
impl Drop for Shown {
    fn drop(&mut self) {
        self.done.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The window, until the input ends.
pub fn window() {
    std::thread::spawn(|| {
        let mut input = std::io::stdin().lock();
        let mut rest = [0; 64];
        while matches!(input.read(&mut rest), Ok(n) if n > 0) {}
        std::process::exit(0);
    });
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    loop {
        std::thread::park();
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::encode::{Encode, Encoding};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pair(f64, f64);
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect(Pair, Pair);
    // SAFETY: CGPoint, CGSize and CGRect, field for field.
    unsafe impl Encode for Pair {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]);
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Size(f64, f64);
    unsafe impl Encode for Size {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]);
    }
    unsafe impl Encode for Rect {
        const ENCODING: Encoding = Encoding::Struct("CGRect", &[Pair::ENCODING, Size::ENCODING]);
    }
    const fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect(Pair(x, y), Pair(w, h))
    }

    /// A line of words in the window.
    unsafe fn words(view: *mut AnyObject, text: &std::ffi::CStr, size: f64, bold: bool, at: Rect) {
        let string: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()];
        let label: *mut AnyObject = msg_send![class!(NSTextField), labelWithString: string];
        let font: *mut AnyObject = if bold {
            msg_send![class!(NSFont), boldSystemFontOfSize: size]
        } else {
            msg_send![class!(NSFont), systemFontOfSize: size]
        };
        let _: () = msg_send![label, setFont: font];
        if !bold {
            let quiet: *mut AnyObject = msg_send![class!(NSColor), secondaryLabelColor];
            let _: () = msg_send![label, setTextColor: quiet];
        }
        let _: () = msg_send![label, setFrame: at];
        let _: () = msg_send![view, addSubview: label];
    }

    pub fn run() {
        // SAFETY: plain AppKit calls on the main thread of a process that does
        // nothing else; every object is alive until the process exits.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            // An accessory: a window, and no second NOTE in the Dock.
            let _: bool = msg_send![app, setActivationPolicy: 1isize];
            let window: *mut AnyObject = msg_send![class!(NSWindow), alloc];
            // Titled, without the close button: it cannot be stopped here.
            let window: *mut AnyObject = msg_send![window, initWithContentRect: rect(0., 0., 340., 84.),
                styleMask: 1usize, backing: 2usize, defer: false];
            let title: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: c"NOTE".as_ptr()];
            let _: () = msg_send![window, setTitle: title];
            let view: *mut AnyObject = msg_send![window, contentView];
            let spinner: *mut AnyObject = msg_send![class!(NSProgressIndicator), alloc];
            let spinner: *mut AnyObject = msg_send![spinner, initWithFrame: rect(24., 26., 32., 32.)];
            let _: () = msg_send![spinner, setStyle: 1usize];
            let _: () = msg_send![view, addSubview: spinner];
            let _: () = msg_send![spinner, startAnimation: std::ptr::null_mut::<AnyObject>()];
            words(view, c"Restoring your backup", 14., true, rect(74., 43., 250., 20.));
            words(view, c"NOTE opens when it is done.", 12., false, rect(74., 22., 250., 17.));
            let _: () = msg_send![window, center];
            let _: () = msg_send![window, orderFrontRegardless];
            let _: () = msg_send![app, run];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    fn stand_in(asked: &Arc<AtomicBool>) -> impl FnOnce() -> Option<Command> + Send + 'static {
        let asked = asked.clone();
        // Ends when its input does, as the window does.
        move || {
            asked.store(true, Ordering::SeqCst);
            Some(Command::new("/bin/cat"))
        }
    }
    #[test]
    fn a_short_restore_shows_nothing() {
        let asked = Arc::new(AtomicBool::new(false));
        let t = Instant::now();
        drop(Shown::after(Duration::from_secs(60), stand_in(&asked)));
        assert!(!asked.load(Ordering::SeqCst));
        assert!(t.elapsed() < Duration::from_secs(30), "and does not hold NOTE up");
    }
    #[test]
    fn a_long_one_shows_the_window_and_takes_it_away() {
        let asked = Arc::new(AtomicBool::new(false));
        let shown = Shown::after(Duration::from_millis(1), stand_in(&asked));
        while !asked.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Its end is waited for: the drop returns once the window is gone.
        drop(shown);
    }
    #[test]
    fn no_window_does_not_stop_the_restore() {
        let shown = Shown::after(Duration::from_millis(1), || Some(Command::new("/nowhere/note")));
        std::thread::sleep(Duration::from_millis(50));
        drop(shown);
    }
}
