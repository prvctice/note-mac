//! macOS audio workgroups. Only device preparation and route management
//! publish changes; helpers join on their own thread, before claiming DSP.
use super::{Helper, Mailbox, EXIT};
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
    sync::{
        atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn os_retain(object: *mut c_void) -> *mut c_void;
    fn os_release(object: *mut c_void);
    fn os_workgroup_join(group: *mut c_void, token: *mut u32) -> i32;
    fn os_workgroup_leave(group: *mut c_void, token: *mut u32);
    fn os_workgroup_max_parallel_threads(group: *mut c_void, attr: *const c_void) -> i32;
}

/// An owning reference to an Apple audio workgroup. Membership is per thread.
pub struct AudioWorkgroup(NonNull<c_void>);
// SAFETY: OS objects support cross-thread retain/release; each thread uses
// a private token to join. No process-local group memory is dereferenced here.
unsafe impl Send for AudioWorkgroup {}
unsafe impl Sync for AudioWorkgroup {}
impl AudioWorkgroup {
    /// # Safety
    /// A non-null pointer must be a live os_workgroup_t with one ownership
    /// reference transferred to the caller (such as the HAL oswg property).
    pub unsafe fn from_owned(group: *mut c_void) -> Option<Self> {
        NonNull::new(group).map(Self)
    }
    /// # Safety
    /// A non-null pointer must be a live os_workgroup_t during this call.
    pub unsafe fn from_borrowed(group: *mut c_void) -> Option<Self> {
        let group = NonNull::new(group)?;
        unsafe {
            os_retain(group.as_ptr());
        }
        Some(Self(group))
    }

    fn into_raw(self) -> *mut c_void {
        let raw = self.0.as_ptr();
        std::mem::forget(self);
        raw
    }
}
impl Clone for AudioWorkgroup {
    fn clone(&self) -> Self {
        unsafe {
            os_retain(self.0.as_ptr());
        }
        Self(self.0)
    }
}
impl Drop for AudioWorkgroup {
    fn drop(&mut self) {
        unsafe {
            os_release(self.0.as_ptr());
        }
    }
}

static LEAVE: u8 = 0;
fn leave_request() -> *mut c_void {
    ptr::from_ref(&LEAVE).cast_mut().cast()
}

/// A latest-value mailbox. A non-null non-LEAVE value owns exactly one OS
/// reference. Atomic swap transfers ownership to the helper, or back to a
/// publisher if a newer route supersedes a change the helper hasn't seen.
#[derive(Default)]
pub(super) struct Request {
    handle: AtomicPtr<c_void>,
    revision: AtomicU64,
    applied: AtomicU64,
    joined: AtomicBool,
}

fn take_owned(raw: *mut c_void) -> Option<AudioWorkgroup> {
    if raw == leave_request() {
        None
    } else {
        unsafe { AudioWorkgroup::from_owned(raw) }
    }
}

impl Request {
    fn publish(&self, group: Option<&AudioWorkgroup>, revision: u64) {
        let handle = group.map_or_else(leave_request, |g| g.clone().into_raw());
        drop(take_owned(self.handle.swap(handle, Ordering::AcqRel)));
        self.revision.store(revision, Ordering::Release);
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        drop(take_owned(*self.handle.get_mut()));
    }
}

#[derive(Default)]
pub(super) struct Membership {
    group: Option<AudioWorkgroup>,
    // macOS LP64 os_workgroup_join_token_s: a uint32_t signature and 36
    // opaque bytes. Its location on this helper's stack stays fixed until leave.
    token: [u32; 10],
}
impl Membership {
    pub(super) fn update(&mut self, request: &Request) {
        let revision = request.revision.load(Ordering::Acquire);
        if request.applied.load(Ordering::Relaxed) == revision {
            return;
        }
        let raw = request.handle.swap(ptr::null_mut(), Ordering::AcqRel);
        if !raw.is_null() {
            let next = take_owned(raw);
            if self.group.as_ref().map(|g| g.0) != next.as_ref().map(|g| g.0) {
                self.leave();
                if let Some(group) = next {
                    if unsafe { os_workgroup_join(group.0.as_ptr(), self.token.as_mut_ptr()) } == 0
                    {
                        self.group = Some(group);
                    }
                }
            }
        }
        request
            .joined
            .store(self.group.is_some(), Ordering::Relaxed);
        request.applied.store(revision, Ordering::Release);
    }
    fn leave(&mut self) {
        if let Some(group) = self.group.take() {
            unsafe {
                os_workgroup_leave(group.0.as_ptr(), self.token.as_mut_ptr());
            }
        }
    }
}
impl Drop for Membership {
    fn drop(&mut self) {
        self.leave();
    }
}

struct Binding {
    helpers: Vec<(Arc<Mailbox>, Thread)>,
    revision: Mutex<u64>,
    limit: AtomicUsize,
}

/// An ordinary-thread handle so the device owner can update group membership
/// after a default-device route change without stopping the running stream.
#[derive(Clone)]
pub struct TrackWorkgroupControl(Arc<Binding>);
impl TrackWorkgroupControl {
    pub(super) fn new(helpers: &[Helper]) -> Self {
        Self(Arc::new(Binding {
            helpers: helpers
                .iter()
                .map(|h| (h.mailbox.clone(), h.thread.thread().clone()))
                .collect(),
            revision: Mutex::new(0),
            limit: AtomicUsize::new(helpers.len()),
        }))
    }
    /// Number of live workers with a confirmed membership. Read before
    /// dropping the stream to capture the active render group's state.
    pub fn joined_count(&self) -> usize {
        self.0
            .helpers
            .iter()
            .filter(|(m, _)| {
                m.state.load(Ordering::Acquire) != EXIT && m.group.joined.load(Ordering::Acquire)
            })
            .count()
    }
    pub(super) fn helper_limit(&self) -> usize {
        self.0.limit.load(Ordering::Relaxed)
    }
    /// Off the audio callback. Return the number of render helpers that
    /// confirmed joining. Device removal or a refused join does not stop DSP.
    pub fn bind(&self, group: Option<&AudioWorkgroup>) -> usize {
        let mut serial = self.0.revision.lock().unwrap_or_else(|e| e.into_inner());
        *serial = serial.wrapping_add(1);
        let revision = *serial;
        let helpers = &self.0.helpers;
        let limit = group.map_or(helpers.len(), |group| {
            let recommended =
                unsafe { os_workgroup_max_parallel_threads(group.0.as_ptr(), ptr::null()) };
            if recommended > 0 {
                helpers.len().min(recommended as usize - 1)
            } else {
                helpers.len()
            }
        });
        self.0.limit.store(limit, Ordering::Relaxed);
        for (i, (mailbox, thread)) in helpers.iter().enumerate() {
            if mailbox.state.load(Ordering::Acquire) != EXIT {
                mailbox
                    .group
                    .publish(if i < limit { group } else { None }, revision);
                mailbox.wake.notify(thread);
            }
        }
        // Helpers may currently own a block. Holding the device open is not
        // required for the safe update: unacknowledged requests retain the
        // group and will be applied at the helper's next wake.
        let until = Instant::now() + Duration::from_millis(30);
        while helpers.iter().any(|(m, _)| {
            m.state.load(Ordering::Acquire) != EXIT
                && m.group.applied.load(Ordering::Acquire) != revision
        }) && Instant::now() < until
        {
            thread::yield_now();
        }
        helpers
            .iter()
            .filter(|(m, _)| {
                m.group.applied.load(Ordering::Acquire) == revision
                    && m.group.joined.load(Ordering::Relaxed)
            })
            .count()
    }
}
