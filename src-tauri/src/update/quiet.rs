//! An update that nobody asked for stays out of the way. Its gate holds the
//! work while NOTE sounds, its thread and helpers run at low priority, and it
//! leaves a metered network alone.
use super::Result;
use std::{
    cell::Cell,
    process::Command,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
    time::{Duration, Instant},
};

/// How long NOTE has to be silent before the work carries on.
pub const CALM: Duration = Duration::from_secs(30);
/// How often the gate listens.
const SAMPLE: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 500 });
/// How often the gate asks about the network again during a download.
const NETWORK: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 30 });

/// Why an update stopped without anything being wrong with it.
#[derive(Debug)]
pub enum Halt {
    /// Asked to stop: replaced, switched off or taken over by a click.
    Cancelled,
    /// A hotspot or Low Data Mode. The download waits for a click.
    Metered,
    /// The connection. What arrived is kept, and a later try continues.
    Lost(&'static str),
    /// The server answered that it has no such file to send.
    Refused(&'static str),
}
impl std::fmt::Display for Halt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "The update was stopped.",
            Self::Metered => "This network is metered.",
            Self::Lost(text) | Self::Refused(text) => text,
        })
    }
}
impl std::error::Error for Halt {}

/// What an unasked download listens to.
pub struct Listen<'a> {
    /// The song plays or records, or something sounds.
    pub busy: &'a dyn Fn() -> bool,
    /// None while the network cannot be told.
    pub metered: &'a dyn Fn() -> Option<bool>,
    pub calm: Duration,
    /// Free space to leave on the disk once every step has run.
    pub reserve: u64,
    /// The work is held, or carries on.
    pub held: &'a dyn Fn(bool),
}

/// Work passes here between steps. A clicked update only stops if cancelled.
pub struct Gate<'a> {
    cancel: &'a AtomicBool,
    listen: Option<Listen<'a>>,
    heard: Cell<Option<Instant>>,
    looked: Cell<Option<Instant>>,
    asked: Cell<Option<Instant>>,
}
impl<'a> Gate<'a> {
    pub fn new(cancel: &'a AtomicBool, listen: Option<Listen<'a>>) -> Self {
        Self {
            cancel,
            listen,
            heard: Cell::new(None),
            looked: Cell::new(None),
            asked: Cell::new(None),
        }
    }
    /// Nobody asked for this update.
    #[cfg(test)]
    pub fn automatic(&self) -> bool {
        self.listen.is_some()
    }
    pub fn reserve(&self) -> u64 {
        self.listen.as_ref().map_or(0, |l| l.reserve)
    }
    fn listen_now(&self, listen: &Listen) -> bool {
        self.looked.set(Some(Instant::now()));
        let busy = (listen.busy)();
        if busy {
            self.heard.set(Some(Instant::now()));
        }
        busy
    }
    fn calm(&self, listen: &Listen) -> bool {
        self.heard.get().is_none_or(|at| at.elapsed() >= listen.calm)
    }
    /// Block until the work may go on.
    pub fn wait(&self) -> Result<()> {
        let mut held = false;
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return Err(Halt::Cancelled.into());
            }
            let Some(listen) = &self.listen else {
                return Ok(());
            };
            let due = self.looked.get().is_none_or(|at| at.elapsed() >= SAMPLE);
            if !(due && self.listen_now(listen)) && self.calm(listen) {
                if held {
                    (listen.held)(false);
                }
                return Ok(());
            }
            if !held {
                (listen.held)(true);
                held = true;
            }
            std::thread::sleep(SAMPLE);
        }
    }
    /// The work under way should be put down: `wait` says why or when.
    pub fn interrupted(&self) -> bool {
        if self.cancel.load(Ordering::Acquire) {
            return true;
        }
        let Some(listen) = &self.listen else {
            return false;
        };
        self.looked.get().is_none_or(|at| at.elapsed() >= SAMPLE) && self.listen_now(listen)
    }
    /// Refuse to download unasked over a metered network. An unknown network
    /// counts as metered.
    pub fn network(&self) -> Result<()> {
        let Some(listen) = &self.listen else {
            return Ok(());
        };
        if self.asked.get().is_some_and(|at| at.elapsed() < NETWORK) {
            return Ok(());
        }
        if (listen.metered)() != Some(false) {
            return Err(Halt::Metered.into());
        }
        self.asked.set(Some(Instant::now()));
        Ok(())
    }
}

thread_local! {
    static BACKGROUND: Cell<bool> = const { Cell::new(false) };
}
/// Run this thread's work behind everything else, and its helpers too.
pub fn work_in_background(unasked: bool) {
    BACKGROUND.set(unasked);
    let class = if unasked {
        libc::qos_class_t::QOS_CLASS_BACKGROUND
    } else {
        libc::qos_class_t::QOS_CLASS_UTILITY
    };
    // SAFETY: only changes the calling thread's scheduling class.
    unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
}
/// Unpacking and checking: throttled to the background when nobody waits.
/// The system's own wrappers keep the process id, so killing it still works.
pub fn command(program: &str) -> Command {
    if !BACKGROUND.get() {
        return Command::new(program);
    }
    let mut command = Command::new("/usr/sbin/taskpolicy");
    command.args(["-b", program]);
    command
}
/// The transfer gives way on the processor, and keeps its network speed.
pub fn niced(program: &str) -> Command {
    let mut command = Command::new("/usr/bin/nice");
    command.args(["-n", "10", program]);
    command
}

// macOS knows which networks cost money (a phone's hotspot) and which the
// person asked to go easy on (Low Data Mode). Network.framework says so.
#[link(name = "Network", kind = "framework")]
extern "C" {
    fn nw_path_monitor_create() -> *mut std::ffi::c_void;
    fn nw_path_monitor_set_queue(monitor: *mut std::ffi::c_void, queue: *mut std::ffi::c_void);
    fn nw_path_monitor_set_update_handler(
        monitor: *mut std::ffi::c_void,
        handler: &block2::Block<dyn Fn(*mut std::ffi::c_void)>,
    );
    fn nw_path_monitor_start(monitor: *mut std::ffi::c_void);
    fn nw_path_is_expensive(path: *mut std::ffi::c_void) -> bool;
    fn nw_path_is_constrained(path: *mut std::ffi::c_void) -> bool;
}
extern "C" {
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut std::ffi::c_void;
}
const UNKNOWN: u8 = 0;
const FREE: u8 = 1;
const METERED: u8 = 2;
static PATH: AtomicU8 = AtomicU8::new(UNKNOWN);

/// Whether the network in use is metered; None if macOS has not said. Sends
/// nothing: one monitor, started once, reports each change.
pub fn metered() -> Option<bool> {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let handler = block2::RcBlock::new(|path: *mut std::ffi::c_void| {
            // SAFETY: the path is valid for the length of the callback.
            let metered = unsafe { nw_path_is_expensive(path) || nw_path_is_constrained(path) };
            PATH.store(if metered { METERED } else { FREE }, Ordering::Release);
        });
        // SAFETY: the monitor is created here and never released; it copies
        // the block, and the global queue lives as long as the process.
        unsafe {
            let monitor = nw_path_monitor_create();
            nw_path_monitor_set_queue(monitor, dispatch_get_global_queue(0, 0));
            nw_path_monitor_set_update_handler(monitor, &handler);
            nw_path_monitor_start(monitor);
        }
    });
    for _ in 0..200 {
        match PATH.load(Ordering::Acquire) {
            UNKNOWN => std::thread::sleep(Duration::from_millis(10)),
            path => return Some(path == METERED),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, sync::atomic::AtomicUsize};

    #[test]
    fn the_gate_holds_while_sound_plays_and_for_a_calm_spell_after() -> Result<()> {
        let cancel = AtomicBool::new(false);
        let playing = AtomicUsize::new(5); // Heard this many more times.
        let busy = || playing.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok();
        let held = RefCell::new(vec![]);
        let note = |h| held.borrow_mut().push(h);
        let calm = Duration::from_millis(200);
        let gate = Gate::new(
            &cancel,
            Some(Listen {
                busy: &busy,
                metered: &|| Some(false),
                calm,
                reserve: 0,
                held: &note,
            }),
        );
        assert!(gate.interrupted(), "playing: put the work down");
        let started = Instant::now();
        gate.wait()?;
        assert!(started.elapsed() >= calm, "a calm spell after the last sound");
        assert_eq!(*held.borrow(), [true, false]);
        gate.network()?;
        cancel.store(true, Ordering::SeqCst);
        assert!(gate.interrupted());
        assert!(matches!(gate.wait().unwrap_err().downcast_ref(), Some(Halt::Cancelled)));

        // A clicked update never waits.
        cancel.store(false, Ordering::SeqCst);
        let clicked = Gate::new(&cancel, None);
        assert!(!clicked.interrupted() && !clicked.automatic());
        clicked.wait()?;
        clicked.network()?;

        for metered in [Some(true), None] {
            let asked = || metered;
            let gate = Gate::new(
                &cancel,
                Some(Listen { busy: &|| false, metered: &asked, calm, reserve: 0, held: &|_| {} }),
            );
            assert!(matches!(gate.network().unwrap_err().downcast_ref(), Some(Halt::Metered)));
        }
        // macOS answers about this Mac's network.
        assert!(super::metered().is_some());
        Ok(())
    }
}
