//! Scoped track jobs on persistent native render helpers. The caller renders
//! its own part of each block and can take any work a helper hasn't started.
//! Jobs never outlive the output callback that lent their DSP state.
use std::{
    any::Any,
    cell::UnsafeCell,
    mem::MaybeUninit,
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicU8, AtomicUsize, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
};

#[cfg(target_os = "macos")]
mod workgroup;
#[cfg(target_os = "macos")]
pub use workgroup::{AudioWorkgroup, TrackWorkgroupControl};

const IDLE: u8 = 0;
const READY: u8 = 1;
const BUSY: u8 = 2;
const HELPED: u8 = 3;
const STOLEN: u8 = 4;
const EXIT: u8 = 5;
const STARTING: u8 = 6;
#[cfg(target_os = "macos")]
const WAITING: u8 = 7;

type Panic = Box<dyn Any + Send>;

#[derive(Clone, Copy)]
struct Invocation {
    items: *mut (),
    count: usize,
    render: *const (),
    invoke: unsafe fn(Invocation),
}

impl Invocation {
    fn new<T: Send, F: Fn(&mut T) + Sync>(items: &mut [T], render: &F) -> Self {
        unsafe fn invoke<T, F: Fn(&mut T)>(call: Invocation) {
            // SAFETY: new erased these exact types. The winning claimant owns
            // this chunk exclusively; run keeps both borrows alive until done.
            let items =
                unsafe { std::slice::from_raw_parts_mut(call.items.cast::<T>(), call.count) };
            let render = unsafe { &*call.render.cast::<F>() };
            for item in items {
                render(item);
            }
        }
        Self {
            items: items.as_mut_ptr().cast(),
            count: items.len(),
            render: (render as *const F).cast(),
            invoke: invoke::<T, F>,
        }
    }
}

struct Mailbox {
    state: AtomicU8,
    call: UnsafeCell<MaybeUninit<Invocation>>,
    failure: UnsafeCell<Option<Panic>>,
    wake: platform::Wake,
    #[cfg(target_os = "macos")]
    group: workgroup::Request,
    #[cfg(target_os = "macos")]
    completion: platform::Wake,
}

// SAFETY: run owns all mailboxes exclusively between scopes. It publishes
// disjoint chunks of Send items and a shared Sync closure with READY/release.
// Only the READY -> BUSY winner reads the call and writes the failure; it
// releases HELPED/STOLEN before the caller can reclaim either borrowed value.
unsafe impl Send for Mailbox {}
unsafe impl Sync for Mailbox {}

impl Mailbox {
    fn claim(&self, finished: u8) -> bool {
        if self
            .state
            .compare_exchange(READY, BUSY, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return false;
        }
        // SAFETY: only this claimant runs the initialized call. A panic is
        // transported to the caller after all the other borrows have ended.
        let call = unsafe { (*self.call.get()).assume_init_read() };
        let failure = catch_unwind(AssertUnwindSafe(|| unsafe { (call.invoke)(call) })).err();
        unsafe {
            *self.failure.get() = failure;
        }
        #[cfg(target_os = "macos")]
        if self.state.swap(finished, Ordering::AcqRel) == WAITING {
            self.completion.signal();
        }
        #[cfg(not(target_os = "macos"))]
        self.state.store(finished, Ordering::Release);
        true
    }
}

struct Helper {
    mailbox: Arc<Mailbox>,
    thread: JoinHandle<()>,
}

// Exports may overlap a live session or another export. Bound the total
// number of offline helpers process-wide; the bounce caller always participates.
static OFFLINE_HELPERS: AtomicUsize = AtomicUsize::new(0);

pub struct TrackWorkers {
    offline_slots: usize,
    helpers: Vec<Helper>,
    #[cfg(target_os = "macos")]
    groups: TrackWorkgroupControl,
}

impl TrackWorkers {
    /// Construct on the ordinary device/preparation thread. A machine with
    /// fewer cores, or failure to create helpers, leaves more work to the caller.
    pub fn new(max_helpers: usize, rate: u32) -> Self {
        let available = thread::available_parallelism().map_or(0, |n| n.get() - 1);
        Self::start(max_helpers.min(available), Some(rate))
    }

    pub fn offline(max_helpers: usize) -> Self {
        let cores = thread::available_parallelism().map_or(1, |n| n.get());
        let budget = (cores / 2).min(max_helpers);
        let held = OFFLINE_HELPERS.fetch_max(budget, Ordering::AcqRel);
        let reserved = budget.saturating_sub(held);
        let mut pool = Self::start(reserved, None);
        pool.offline_slots = pool.helpers.len();
        OFFLINE_HELPERS.fetch_sub(reserved - pool.offline_slots, Ordering::AcqRel);
        pool
    }

    fn start(count: usize, realtime_rate: Option<u32>) -> Self {
        let mut helpers = Vec::with_capacity(count);
        for index in 0..count {
            let Some(wake) = platform::Wake::new() else {
                break;
            };
            #[cfg(target_os = "macos")]
            let Some(completion) = platform::Wake::new() else {
                break;
            };
            let mailbox = Arc::new(Mailbox {
                state: AtomicU8::new(STARTING),
                call: UnsafeCell::new(MaybeUninit::uninit()),
                failure: UnsafeCell::new(None),
                wake,
                #[cfg(target_os = "macos")]
                group: Default::default(),
                #[cfg(target_os = "macos")]
                completion,
            });
            let worker = mailbox.clone();
            let handle = thread::Builder::new()
                .name(format!("note-render-{}", index + 1))
                .spawn(move || {
                    platform::prepare(realtime_rate);
                    #[cfg(target_os = "macos")]
                    let mut group = workgroup::Membership::default();
                    worker.state.store(IDLE, Ordering::Release);
                    loop {
                        worker.wake.wait();
                        if worker.state.load(Ordering::Acquire) == EXIT {
                            break;
                        }
                        #[cfg(target_os = "macos")]
                        group.update(&worker.group);
                        worker.claim(HELPED);
                    }
                });
            let Ok(thread) = handle else { break };
            // Finish thread initialization before the renderer can be handed
            // to Core Audio. This wait is on the preparation thread only.
            while mailbox.state.load(Ordering::Acquire) == STARTING && !thread.is_finished() {
                thread::yield_now();
            }
            if thread.is_finished() {
                let _ = thread.join();
                break;
            }
            helpers.push(Helper { mailbox, thread });
        }
        Self {
            #[cfg(target_os = "macos")]
            groups: TrackWorkgroupControl::new(&helpers),
            helpers,
            offline_slots: 0,
        }
    }

    pub fn helper_count(&self) -> usize {
        #[cfg(target_os = "macos")]
        {
            self.groups.helper_limit()
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.helpers.len()
        }
    }

    #[cfg(target_os = "macos")]
    pub fn workgroup_control(&self) -> TrackWorkgroupControl {
        self.groups.clone()
    }

    /// Each item is rendered exactly once; returns how many actually ran on
    /// helper threads. The caller takes ready jobs itself before waiting for
    /// in-flight work. Returning early from an in-flight job would let the next
    /// callback mutate live DSP memory still in use by a worker.
    pub fn run<T: Send, F: Fn(&mut T) + Sync>(&mut self, jobs: &mut [T], render: F) -> usize {
        let used = self.helper_count().min(jobs.len().saturating_sub(1));
        if used == 0 {
            jobs.iter_mut().for_each(render);
            return 0;
        }

        let lanes = used + 1;
        let base = jobs.len() / lanes;
        let extra = jobs.len() % lanes;
        let (caller, mut rest) = jobs.split_at_mut(base + usize::from(extra > 0));
        let active = &self.helpers[..used];
        for (i, helper) in active.iter().enumerate() {
            let count = base + usize::from(i + 1 < extra);
            let (chunk, tail) = rest.split_at_mut(count);
            rest = tail;
            // SAFETY: &mut self excludes another run. Last scope waited for
            // completion before reuse. READY publishes these initialized borrows.
            unsafe {
                (*helper.mailbox.call.get()).write(Invocation::new(chunk, &render));
            }
            helper.mailbox.state.store(READY, Ordering::Release);
            helper.mailbox.wake.notify(helper.thread.thread());
        }

        let mut failure =
            catch_unwind(AssertUnwindSafe(|| caller.iter_mut().for_each(&render))).err();
        for helper in active {
            helper.mailbox.claim(STOLEN);
        }
        let mut helped = 0;
        for (i, helper) in active.iter().enumerate() {
            let mut spins = 0;
            loop {
                match helper.mailbox.state.load(Ordering::Acquire) {
                    HELPED => {
                        helped += base + usize::from(i + 1 < extra);
                        break;
                    }
                    STOLEN => break,
                    _ if spins < 64 => {
                        std::hint::spin_loop();
                        spins += 1;
                    }
                    #[cfg(target_os = "macos")]
                    BUSY => {
                        // Yielding a realtime thread may defer it for a whole
                        // scheduler quantum. Sleep only when the worker has
                        // already claimed this job, and wake at completion.
                        // A finish racing the CAS either prevents this wait or
                        // supplies its one counted semaphore token.
                        if helper
                            .mailbox
                            .state
                            .compare_exchange(BUSY, WAITING, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                        {
                            helper.mailbox.completion.wait_for_signal();
                        }
                    }
                    #[cfg(target_os = "macos")]
                    _ => std::hint::spin_loop(),
                    #[cfg(not(target_os = "macos"))]
                    _ => thread::yield_now(),
                }
            }
        }
        // All helpers have released the borrowed items and closure, even
        // if more than one panicked. Propagate panics on the caller thread.
        for helper in active {
            let error = unsafe { (*helper.mailbox.failure.get()).take() };
            if failure.is_none() {
                failure = error;
            }
        }
        if let Some(error) = failure {
            resume_unwind(error);
        }
        helped
    }
}

impl Drop for TrackWorkers {
    fn drop(&mut self) {
        for helper in &self.helpers {
            helper.mailbox.state.store(EXIT, Ordering::Release);
            helper.mailbox.wake.notify(helper.thread.thread());
        }
        for helper in self.helpers.drain(..) {
            let _ = helper.thread.join();
        }
        if self.offline_slots != 0 {
            OFFLINE_HELPERS.fetch_sub(self.offline_slots, Ordering::AcqRel);
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::{
        ffi::c_void,
        sync::atomic::{AtomicBool, Ordering},
        thread::Thread,
    };

    unsafe extern "C" {
        static mach_task_self_: u32;
        fn semaphore_create(task: u32, semaphore: *mut u32, policy: i32, initial: i32) -> i32;
        fn semaphore_destroy(task: u32, semaphore: u32) -> i32;
        fn semaphore_signal(semaphore: u32) -> i32;
        fn semaphore_wait(semaphore: u32) -> i32;
        fn mach_timebase_info(info: *mut Timebase) -> i32;
        fn pthread_self() -> *mut c_void;
        fn pthread_mach_thread_np(thread: *mut c_void) -> u32;
        fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
        fn thread_policy_set(thread: u32, flavor: u32, policy: *mut u32, count: u32) -> i32;
    }

    // A counted Mach semaphore permits a signal before the helper sleeps.
    // Coalesce outstanding signals if the callback repeatedly steals work.
    // The callback signals the work semaphore. A separate semaphore can
    // acknowledge one specific, already-running chunk.
    pub(super) struct Wake {
        semaphore: u32,
        notified: AtomicBool,
    }
    impl Wake {
        pub(super) fn new() -> Option<Self> {
            let mut semaphore = 0;
            // SYNC_POLICY_FIFO, initially unsignalled.
            (unsafe { semaphore_create(mach_task_self_, &mut semaphore, 0, 0) } == 0).then(|| {
                Self {
                    semaphore,
                    notified: AtomicBool::new(false),
                }
            })
        }
        pub(super) fn notify(&self, _: &Thread) {
            if !self.notified.swap(true, Ordering::AcqRel) {
                self.signal();
            }
        }
        pub(super) fn signal(&self) {
            unsafe {
                semaphore_signal(self.semaphore);
            }
        }
        pub(super) fn wait_for_signal(&self) {
            // KERN_ABORTED interrupts a wait without consuming the signal.
            while unsafe { semaphore_wait(self.semaphore) } == 14 {}
        }
        pub(super) fn wait(&self) {
            self.wait_for_signal();
            self.notified.swap(false, Ordering::AcqRel);
        }
    }
    impl Drop for Wake {
        fn drop(&mut self) {
            unsafe {
                semaphore_destroy(mach_task_self_, self.semaphore);
            }
        }
    }

    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }

    pub(super) fn prepare(rate: Option<u32>) {
        let Some(rate) = rate else {
            unsafe {
                pthread_set_qos_class_self_np(0x11, 0);
            } // QOS_CLASS_UTILITY
            return;
        };
        // Mach time-constraint units are absolute-time ticks. The small period
        // also serves the 128-frame live buffer; the callback dispatches only
        // when it has enough DSP to divide. An OS refusing real-time policy
        // keeps the ordinary user-interactive quality of service.
        let mut timebase = Timebase { numer: 0, denom: 0 };
        unsafe {
            pthread_set_qos_class_self_np(0x21, 0); // QOS_CLASS_USER_INTERACTIVE
            if rate == 0 || mach_timebase_info(&mut timebase) != 0 || timebase.numer == 0 {
                return;
            }
            let period = ((128.0e9 / f64::from(rate)) * f64::from(timebase.denom)
                / f64::from(timebase.numer)) as u32;
            let mut policy = [period, period / 2, period, 1]; // preemptible
                                                              // pthread_mach_thread_np borrows the calling thread's port.
            thread_policy_set(
                pthread_mach_thread_np(pthread_self()),
                2,
                policy.as_mut_ptr(),
                4,
            );
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    pub(super) struct Wake;
    impl Wake {
        pub(super) fn new() -> Option<Self> {
            Some(Self)
        }
        pub(super) fn notify(&self, thread: &std::thread::Thread) {
            thread.unpark();
        }
        pub(super) fn wait(&self) {
            std::thread::park();
        }
    }
    pub(super) fn prepare(_: Option<u32>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn runs_disjoint_borrowed_jobs_once_across_varying_scopes() {
        let mut pool = TrackWorkers::new(3, 48_000);
        for length in 0..20 {
            let mut values = vec![0; length];
            for n in 1..=10 {
                pool.run(&mut values, |value| {
                    assert_eq!(*value, n - 1);
                    *value = n;
                });
            }
            assert_eq!(values, vec![10; length]);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_already_running_helper_wakes_each_waiting_callback() {
        let mut pool = TrackWorkers::new(1, 48_000);
        if pool.helper_count() == 0 {
            return;
        }
        for _ in 0..6 {
            let mut jobs = [0, 1];
            let started = std::sync::atomic::AtomicBool::new(false);
            let helped = pool.run(&mut jobs, |item| {
                if *item == 0 {
                    let until = Instant::now() + Duration::from_secs(2);
                    while !started.load(Ordering::Acquire) && Instant::now() < until {
                        thread::yield_now();
                    }
                    assert!(started.load(Ordering::Acquire));
                } else {
                    started.store(true, Ordering::Release);
                    thread::sleep(Duration::from_millis(2));
                }
                *item += 1;
            });
            assert_eq!(helped, 1);
            assert_eq!(jobs, [1, 2]);
        }
    }

    #[test]
    fn worker_and_caller_panics_release_the_entire_scope() {
        let mut pool = TrackWorkers::new(1, 48_000);
        if pool.helper_count() == 0 {
            return;
        }
        for panic_in_worker in [true, false] {
            let here = thread::current().id();
            let started = std::sync::atomic::AtomicBool::new(false);
            let mut jobs = [false, true];
            let failed = catch_unwind(AssertUnwindSafe(|| {
                pool.run(&mut jobs, |helper| {
                    if *helper {
                        assert_ne!(here, thread::current().id());
                        started.store(true, Ordering::Release);
                        if panic_in_worker {
                            panic!("worker");
                        }
                    } else {
                        let until = Instant::now() + Duration::from_secs(2);
                        while !started.load(Ordering::Acquire) && Instant::now() < until {
                            thread::yield_now();
                        }
                        assert!(started.load(Ordering::Acquire));
                        if !panic_in_worker {
                            panic!("caller");
                        }
                    }
                })
            }));
            assert!(failed.is_err());
            let mut second = [0; 4];
            pool.run(&mut second, |item| *item += 1);
            assert_eq!(second, [1; 4]);
        }
    }
}
