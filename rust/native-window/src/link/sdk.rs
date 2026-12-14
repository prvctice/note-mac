//! The C ABI shipped by the pinned rusty_link 0.4.9 build, declared from
//! link/extensions/abl_link/include/abl_link.h. Its C factory creates an
//! ableton::LinkAudio. Its Rust high-level wrapper hides the raw handles
//! and does not expose audio. Keep *one* SDK client for tempo, transport
//! and audio. No layout casts on Rust structs or private crate fields.
use std::ffi::{c_char, c_void};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, MutexGuard,
};

#[derive(Clone, Copy)]
#[repr(C)]
struct Client(*mut c_void);
#[derive(Clone, Copy)]
#[repr(C)]
struct State(*mut c_void);
#[derive(Clone, Copy)]
#[repr(C)]
struct SinkHandle(*mut c_void);
#[repr(C)]
struct Buffer {
    handle: *mut c_void,
    samples: *mut i16,
    capacity: usize,
}

unsafe extern "C" {
    fn abl_link_create(bpm: f64) -> Client;
    fn abl_link_destroy(client: Client);
    fn abl_link_enable(client: Client, on: bool);
    fn abl_link_num_peers(client: Client) -> u64;
    fn abl_link_enable_start_stop_sync(client: Client, on: bool);
    fn abl_link_clock_micros(client: Client) -> i64;
    fn abl_link_create_session_state() -> State;
    fn abl_link_destroy_session_state(state: State);
    fn abl_link_capture_app_session_state(client: Client, state: State);
    fn abl_link_commit_app_session_state(client: Client, state: State);
    fn abl_link_tempo(state: State) -> f64;
    fn abl_link_set_tempo(state: State, bpm: f64, at: i64);
    fn abl_link_beat_at_time(state: State, at: i64, quantum: f64) -> f64;
    fn abl_link_time_at_beat(state: State, beat: f64, quantum: f64) -> i64;
    fn abl_link_request_beat_at_time(state: State, beat: f64, at: i64, quantum: f64);
    fn abl_link_set_is_playing(state: State, playing: bool, at: i64);
    fn abl_link_is_playing(state: State) -> bool;
    fn abl_link_time_for_is_playing(state: State) -> i64;
    fn abl_link_audio_set_peer_name(client: Client, name: *const c_char);
    fn abl_link_audio_enable_link_audio(client: Client, on: bool);
    fn abl_link_audio_sink_create(
        client: Client,
        name: *const c_char,
        capacity: usize,
    ) -> SinkHandle;
    fn abl_link_audio_sink_destroy(sink: SinkHandle);
    fn abl_link_audio_sink_retain_buffer(sink: SinkHandle) -> Buffer;
    fn abl_link_audio_sink_buffer_is_valid(buffer: *const Buffer) -> bool;
    fn abl_link_audio_sink_buffer_release(buffer: *mut Buffer);
    fn abl_link_audio_sink_buffer_commit(
        buffer: *mut Buffer,
        state: State,
        beat: f64,
        quantum: f64,
        frames: usize,
        channels: usize,
        rate: u32,
    ) -> bool;
}

pub(super) struct AblLink(Client, Mutex<()>);
pub(super) struct SessionState(State);

// SAFETY: the SDK specifies the client calls below as thread-safe. Only
// the music owner commits. The sender reads into a private app snapshot.
// The device callback never uses this interface or the SDK's RT state.
unsafe impl Send for AblLink {}
unsafe impl Sync for AblLink {}
// SAFETY: unique ownership, mutable operations require &mut and no Sync.
unsafe impl Send for SessionState {}

// SAFETY throughout: the owning wrappers create non-null opaque handles
// via the C factory (C++ new), never expose, alias mutably or clone them,
// and pair them with their destructor once, after all borrows end.
impl AblLink {
    pub(super) fn new(bpm: f64) -> Self {
        let client = Self(unsafe { abl_link_create(bpm) }, Mutex::new(()));
        unsafe { abl_link_audio_set_peer_name(client.0, c"NOTE".as_ptr()) };
        client
    }
    pub(super) fn enable(&self, on: bool) {
        unsafe { abl_link_enable(self.0, on) }
    }
    pub(super) fn enable_start_stop_sync(&self, on: bool) {
        unsafe { abl_link_enable_start_stop_sync(self.0, on) }
    }
    pub(super) fn enable_audio(&self, on: bool) {
        unsafe { abl_link_audio_enable_link_audio(self.0, on) }
    }
    pub(super) fn num_peers(&self) -> u64 {
        unsafe { abl_link_num_peers(self.0) }
    }
    pub(super) fn clock_micros(&self) -> i64 {
        unsafe { abl_link_clock_micros(self.0) }
    }
    pub(super) fn capture_app_session_state(&self, state: &mut SessionState) {
        unsafe { abl_link_capture_app_session_state(self.0, state.0) }
    }
    pub(super) fn commit_app_session_state(&self, state: &SessionState) {
        unsafe { abl_link_commit_app_session_state(self.0, state.0) }
    }
}

impl Drop for AblLink {
    fn drop(&mut self) {
        unsafe { abl_link_destroy(self.0) }
    }
}

impl SessionState {
    pub(super) fn new() -> Self {
        Self(unsafe { abl_link_create_session_state() })
    }
    pub(super) fn tempo(&self) -> f64 {
        unsafe { abl_link_tempo(self.0) }
    }
    pub(super) fn set_tempo(&mut self, bpm: f64, at: i64) {
        unsafe { abl_link_set_tempo(self.0, bpm, at) }
    }
    pub(super) fn beat_at_time(&self, at: i64, quantum: f64) -> f64 {
        unsafe { abl_link_beat_at_time(self.0, at, quantum) }
    }
    pub(super) fn time_at_beat(&self, beat: f64, quantum: f64) -> i64 {
        unsafe { abl_link_time_at_beat(self.0, beat, quantum) }
    }
    pub(super) fn request_beat_at_time(&mut self, beat: f64, at: i64, quantum: f64) {
        unsafe { abl_link_request_beat_at_time(self.0, beat, at, quantum) }
    }
    pub(super) fn set_is_playing(&mut self, playing: bool, at: i64) {
        unsafe { abl_link_set_is_playing(self.0, playing, at) }
    }
    pub(super) fn is_playing(&self) -> bool {
        unsafe { abl_link_is_playing(self.0) }
    }
    pub(super) fn time_for_is_playing(&self) -> i64 {
        unsafe { abl_link_time_for_is_playing(self.0) }
    }
}

impl Drop for SessionState {
    fn drop(&mut self) {
        unsafe { abl_link_destroy_session_state(self.0) }
    }
}

/// Sole writer on the send worker. Never exposed to the device callback:
/// even retaining a buffer in this version of the C wrapper calls new.
pub(super) struct Sink<'a> {
    client: &'a AblLink,
    state: SessionState,
    handle: SinkHandle,
    retired: &'a AtomicBool,
    _lease: MutexGuard<'a, ()>,
}
impl<'a> Sink<'a> {
    pub(super) fn new(client: &'a AblLink, retired: &'a AtomicBool) -> Option<Self> {
        // A replacement worker waits for its predecessor's sink destructor,
        // never on the device or control thread. Even a late worker cannot
        // re-announce an already revoked channel.
        let lease = client.1.lock().unwrap_or_else(|poison| poison.into_inner());
        if retired.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: the SDK copies the channel name and client outlives sink.
        let handle = unsafe { abl_link_audio_sink_create(client.0, c"Mix".as_ptr(), 512) };
        Some(Self {
            client,
            handle,
            state: SessionState::new(),
            retired,
            _lease: lease,
        })
    }
    /// False includes the normal no-receiver case. Never buffer for later.
    pub(super) fn send(&mut self, pcm: &[i16], rate: u32, at_us: i64, quantum: f64) -> bool {
        if pcm.is_empty() || pcm.len() % 2 != 0 || rate == 0 {
            return false;
        }
        // SAFETY: one handle at a time, paired with release or commit,
        // including an invalid handle allocated without an active listener.
        unsafe {
            let mut buf = abl_link_audio_sink_retain_buffer(self.handle);
            if !abl_link_audio_sink_buffer_is_valid(&buf)
                || buf.samples.is_null()
                || buf.capacity < pcm.len()
            {
                abl_link_audio_sink_buffer_release(&mut buf);
                return false;
            }
            self.client.capture_app_session_state(&mut self.state);
            let beat = self.state.beat_at_time(at_us, quantum);
            // The SDK's writable buffer is independent from the Rust tap.
            std::ptr::copy_nonoverlapping(pcm.as_ptr(), buf.samples, pcm.len());
            if self.retired.load(Ordering::Acquire) {
                abl_link_audio_sink_buffer_release(&mut buf);
                return false;
            }
            abl_link_audio_sink_buffer_commit(
                &mut buf,
                self.state.0,
                beat,
                quantum,
                pcm.len() / 2,
                2,
                rate,
            )
        }
    }
}
impl Drop for Sink<'_> {
    fn drop(&mut self) {
        unsafe { abl_link_audio_sink_destroy(self.handle) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_c_abi_round_trips_state_without_joining_any_session() {
        let client = AblLink::new(120.);
        let mut state = SessionState::new();
        client.capture_app_session_state(&mut state);
        assert_eq!(state.tempo(), 120.);
        let at = client.clock_micros() + 2_000;
        state.set_tempo(96., at);
        state.request_beat_at_time(5., at, 4.);
        state.set_is_playing(true, at);
        client.commit_app_session_state(&state);
        let mut readback = SessionState::new();
        client.capture_app_session_state(&mut readback);
        assert_eq!(readback.tempo(), 96.);
        assert!(readback.is_playing());
        assert_eq!(readback.time_for_is_playing(), at);
        assert!((readback.beat_at_time(at, 4.) - 5.).abs() < 0.001);
        assert!((readback.time_at_beat(5., 4.) - at).abs() < 2);
        assert_eq!(client.num_peers(), 0);
    }
}
