//! The session's one lifecycle: whether it is starting, ready, closing or
//! ended. Every layer reads this value; none keeps its own "closing" flag.
//!
//! Owners and writers:
//! - the control thread: `opened` (the device is open), `flushing`,
//!   `closed`, `fail`;
//! - the shell's close gate (`src-tauri/src/closing.rs`): `request_close`,
//!   `frontend_flushed`, `save_failed`, `allow`, `decide`;
//! - anyone, as a last resort: `close` (a window destroyed, a worker joined,
//!   a dropped owner) moves straight to Draining without saving again.
//!
//! Every transition goes through [`allowed`], so a closed session cannot be
//! revived and a forced close and the close dialog agree on one phase.
//! Each transition also bumps the epoch, which cancels any output change or
//! test tone admitted before it (see `device/output_worker.rs`).
//!
//! Shutdown order, owned here and run by the control thread
//! (`rust/native-window/src/session.rs`):
//! 1. Ready -> Preparing: the page stops taking gestures and drains the
//!    commands it already accepted (5 s), then acknowledges with its token.
//! 2. Preparing -> Saving: the control thread stops the transport, finalises
//!    held input and saves (10 s). A failure goes to Decision (the dialog):
//!    Retry goes back to Preparing, Keep open to Ready, Discard to Draining.
//! 3. Saving -> Draining: the host tears down (every step runs; recording
//!    takes finish within 1.5 s), voices fade out (6 s at most).
//! 4. Draining -> Flushing: the device closes (the piano lets go within 2 s),
//!    then storage writes its last records (3 s at most when nobody can
//!    answer a decision any more).
//! 5. Flushing -> Closed, or Failed when the session ended on an error.
//!
//! The worker's join budget is the sum of those stage limits
//! (`session::JOIN_BUDGET`), so a slow stage never outlives the join.
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Condvar, Mutex, MutexGuard,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for the page's first `OpenDevice`, or opening the device.
    Starting,
    /// Running: notes, edits and device changes are admitted.
    Ready,
    /// A close was requested; the page drains the commands it accepted.
    Preparing,
    /// The page drained; the session saves before it may close.
    Saving,
    /// The save failed; the user chooses Retry, Discard or Keep open.
    Decision,
    /// The close is decided (or forced): the host tears down and drains.
    Draining,
    /// The device has closed; storage writes its last records.
    Flushing,
    /// Ended cleanly.
    Closed,
    /// Ended on an error (a device or delivery fault).
    Failed,
}
impl Phase {
    const ALL: [Phase; 9] = [
        Phase::Starting,
        Phase::Ready,
        Phase::Preparing,
        Phase::Saving,
        Phase::Decision,
        Phase::Draining,
        Phase::Flushing,
        Phase::Closed,
        Phase::Failed,
    ];
    fn code(self) -> u64 {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0) as u64
    }
    fn from_code(code: u64) -> Self {
        Self::ALL[(code as usize).min(Self::ALL.len() - 1)]
    }
    /// Ordinary commands from the page. While Preparing the page is still
    /// draining commands it accepted before the close request.
    pub fn admits_commands(self) -> bool {
        matches!(self, Self::Starting | Self::Ready | Self::Preparing)
    }
    /// Note-offs and releases: they only ever end sound, so they are admitted
    /// until the session drains (a full close still releases everything).
    pub fn admits_release(self) -> bool {
        !self.ended()
    }
    /// Playing, live MIDI, device changes, test tones and arrangement loads.
    pub fn plays(self) -> bool {
        self == Self::Ready
    }
    /// A close is requested but not yet decided: input is paused.
    pub fn close_pending(self) -> bool {
        matches!(self, Self::Preparing | Self::Saving | Self::Decision)
    }
    /// Over for good: closed, or failed.
    pub fn finished(self) -> bool {
        matches!(self, Phase::Closed | Phase::Failed)
    }
    /// The session is ending or has ended; nothing new is admitted.
    pub fn ended(self) -> bool {
        matches!(
            self,
            Self::Draining | Self::Flushing | Self::Closed | Self::Failed
        )
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Ready => "ready",
            Self::Preparing => "preparing",
            Self::Saving => "saving",
            Self::Decision => "decision",
            Self::Draining => "draining",
            Self::Flushing => "flushing",
            Self::Closed => "closed",
            Self::Failed => "failed",
        }
    }
}

/// The one transition table.
fn allowed(from: Phase, to: Phase) -> bool {
    use Phase::*;
    match (from, to) {
        (Starting, Ready) => true,
        (Starting | Ready, Preparing) => true,
        // Retry after a failed save starts a new close request.
        (Decision, Preparing) => true,
        (Preparing, Saving) => true,
        (Preparing | Saving, Decision) => true,
        // Keep open.
        (Decision, Ready) => true,
        (Starting | Ready | Preparing | Saving | Decision, Draining) => true,
        (Draining, Flushing) => true,
        (Draining | Flushing, Closed) => true,
        (from, Failed) => from != Failed,
        _ => false,
    }
}

/// What the close is for, once it is allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Close the window (the app may stay in the Dock).
    Window,
    /// Quit the app.
    Quit,
    /// Quit and start again (the recovery screen's Reload).
    Restart,
}
impl Intent {
    /// A quit or restart outranks a window close requested earlier.
    fn stronger(self, other: Self) -> Self {
        match (self, other) {
            (Self::Restart, _) | (_, Self::Restart) => Self::Restart,
            (Self::Quit, _) | (_, Self::Quit) => Self::Quit,
            _ => Self::Window,
        }
    }
}

/// The answer to a close request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// A new close begins; the page acknowledges this token.
    Begun(u32),
    /// A close is already pending (its intent may have grown to a quit).
    Pending,
    /// The session has already ended or is ending: nothing is left to
    /// save, so the caller carries out the intent at once.
    Ended(Intent),
}

/// The user's answer to a failed save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Retry,
    Discard,
    KeepOpen,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decided {
    /// A new close request with this token.
    Retry(u32),
    /// Close without saving; carry out the intent.
    Discard(Intent),
    KeepOpen,
}

#[derive(Clone, Copy, Debug)]
struct State {
    phase: Phase,
    epoch: u64,
    generation: u32,
    intent: Intent,
    discarded: bool,
    /// The close request whose commands the page has drained (its token):
    /// the close may still wait (for a song open) before it saves, and the
    /// page's watchdog no longer applies.
    acknowledged: u32,
}
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// `epoch << 4 | phase`: read without a lock (the audio callback reads
    /// the epoch for the test tone).
    word: AtomicU64,
    // Independent of the command queue. Zero is open. A Stop stamps the
    // ordinary input clock so a backlogged Play cannot reopen the output.
    cut_at: AtomicU64,
    // Unlike cut_at, this survives a fast Stop/Play between device buffers.
    cut_revision: AtomicU64,
    monitor_fault: AtomicU64,
}
#[derive(Clone)]
pub struct Lifecycle(Arc<Shared>);
impl Default for Lifecycle {
    /// A lifecycle for an owner whose device is already open (the finite
    /// CLI, tests). The session starts with [`Lifecycle::starting`].
    fn default() -> Self {
        Self::with(Phase::Ready)
    }
}
/// Held while an output change commits: no transition can happen between
/// the epoch check and attaching the renderer.
pub struct Commit<'a>(#[allow(dead_code)] MutexGuard<'a, State>);
impl Lifecycle {
    pub fn starting() -> Self {
        Self::with(Phase::Starting)
    }
    fn with(phase: Phase) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                phase,
                epoch: 0,
                generation: 0,
                intent: Intent::Window,
                discarded: false,
                acknowledged: 0,
            }),
            changed: Condvar::new(),
            word: AtomicU64::new(phase.code()),
            cut_at: AtomicU64::new(0),
            cut_revision: AtomicU64::new(0),
            monitor_fault: AtomicU64::new(0),
        }))
    }
    /// Close the physical output before waiting for the transport queue.
    pub fn cut_output(&self) {
        let now = crate::audio_input::mono_ns().max(1);
        self.0.cut_at.fetch_max(now, Ordering::AcqRel);
        self.0.cut_revision.fetch_add(1, Ordering::AcqRel);
    }
    pub(crate) fn cut_revision(&self) -> u64 {
        self.0.cut_revision.load(Ordering::Acquire)
    }
    pub(crate) fn monitor_trip(&self, late: bool) {
        self.0.monitor_fault.store(if late { 1 } else { 2 }, Ordering::Release);
    }
    pub(crate) fn clear_monitor_trip(&self) {
        self.0.monitor_fault.store(0, Ordering::Release);
    }
    pub(crate) fn monitor_notice(&self) -> Option<&'static str> {
        match self.0.monitor_fault.load(Ordering::Acquire) {
            1 => Some("Sound muted after a long audio delay"),
            2 => Some("Sound muted after invalid or clipped output"),
            _ => None,
        }
    }
    pub fn output_cut(&self) -> bool {
        self.0.cut_at.load(Ordering::Acquire) != 0
    }
    /// Only fresh input can open the gate, and never over a newer Stop.
    /// This does not change the monitor mute, including an overload mute.
    pub fn resume_output_after(&self, at: u64) {
        let cut = self.0.cut_at.load(Ordering::Acquire);
        if cut != 0 && at > cut {
            let _ = self.0.cut_at.compare_exchange(cut, 0, Ordering::AcqRel, Ordering::Acquire);
        }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The only writer of the phase.
    fn apply(&self, state: &mut State, to: Phase) -> bool {
        if !allowed(state.phase, to) {
            return false;
        }
        state.phase = to;
        state.epoch = state.epoch.wrapping_add(1) & (u64::MAX >> 4);
        self.0
            .word
            .store(state.epoch << 4 | to.code(), Ordering::Release);
        self.0.changed.notify_all();
        true
    }
    pub fn phase(&self) -> Phase {
        Phase::from_code(self.0.word.load(Ordering::Acquire) & 0xf)
    }
    /// The device is open: Starting -> Ready.
    pub fn opened(&self) -> bool {
        let mut state = self.state();
        self.apply(&mut state, Phase::Ready)
    }
    pub fn request_close(&self, intent: Intent) -> Request {
        let mut state = self.state();
        match state.phase {
            Phase::Starting | Phase::Ready => {
                let Some(generation) = state.generation.checked_add(1) else {
                    // Four billion close requests: close without asking.
                    self.apply(&mut state, Phase::Draining);
                    return Request::Ended(intent);
                };
                state.generation = generation;
                state.intent = intent;
                state.discarded = false;
                self.apply(&mut state, Phase::Preparing);
                Request::Begun(generation)
            }
            Phase::Preparing | Phase::Saving | Phase::Decision => {
                state.intent = state.intent.stronger(intent);
                Request::Pending
            }
            _ => Request::Ended(state.intent.stronger(intent)),
        }
    }
    /// The page drained the commands it had accepted (still Preparing: the
    /// close may wait for a running song open before it saves).
    pub fn frontend_acknowledged(&self, token: u32) -> bool {
        let mut state = self.state();
        if state.generation != token || state.phase != Phase::Preparing {
            return false;
        }
        state.acknowledged = token;
        self.0.changed.notify_all();
        true
    }
    /// The page drained the commands it had accepted: Preparing -> Saving.
    pub fn frontend_flushed(&self, token: u32) -> bool {
        let mut state = self.state();
        state.generation == token
            && state.phase == Phase::Preparing
            && self.apply(&mut state, Phase::Saving)
    }
    /// A close stage failed (`from` is Preparing or Saving): ask the user.
    pub fn save_failed(&self, token: u32, from: Phase) -> bool {
        let mut state = self.state();
        state.generation == token
            && state.phase == from
            && matches!(from, Phase::Preparing | Phase::Saving)
            && self.apply(&mut state, Phase::Decision)
    }
    /// The close may proceed (saved, or nothing to save): -> Draining.
    pub fn allow(&self, token: u32) -> Option<Intent> {
        let mut state = self.state();
        (state.generation == token
            && state.phase.close_pending()
            && self.apply(&mut state, Phase::Draining))
        .then_some(state.intent)
    }
    /// The user's answer to a failed save. Every answer is a transition that
    /// cannot fail: Discard needs no message to reach the control thread,
    /// which reads [`Lifecycle::discarded`] while it drains.
    pub fn decide(&self, decision: Decision) -> Result<Decided, String> {
        let mut state = self.state();
        if state.phase != Phase::Decision {
            return Err("No close decision is pending.".into());
        }
        Ok(match decision {
            Decision::Retry => {
                let Some(generation) = state.generation.checked_add(1) else {
                    state.discarded = true;
                    self.apply(&mut state, Phase::Draining);
                    return Ok(Decided::Discard(state.intent));
                };
                state.generation = generation;
                self.apply(&mut state, Phase::Preparing);
                Decided::Retry(generation)
            }
            Decision::Discard => {
                state.discarded = true;
                self.apply(&mut state, Phase::Draining);
                Decided::Discard(state.intent)
            }
            Decision::KeepOpen => {
                state.intent = Intent::Window;
                self.apply(&mut state, Phase::Ready);
                Decided::KeepOpen
            }
        })
    }
    /// Forced close, without the save gate: a destroyed window, a joined or
    /// dropped worker. Idempotent; never revives or downgrades an ended phase.
    pub fn close(&self) {
        let mut state = self.state();
        if !state.phase.ended() {
            self.apply(&mut state, Phase::Draining);
        }
    }
    /// A fault ends the session: sticky, never downgraded.
    pub fn fail(&self) {
        let mut state = self.state();
        self.apply(&mut state, Phase::Failed);
    }
    /// The device has closed; storage writes its last records.
    pub fn flushing(&self) -> bool {
        let mut state = self.state();
        self.apply(&mut state, Phase::Flushing)
    }
    pub fn closed(&self) -> bool {
        let mut state = self.state();
        self.apply(&mut state, Phase::Closed)
    }
    /// The user chose to close without saving.
    pub fn discarded(&self) -> bool {
        self.state().discarded
    }
    /// Close without saving, from wherever the answer comes: the shell's
    /// close dialog ([`Self::decide`]) or a window's own save dialog after
    /// its device closed (the native window). One flag, here, read by every
    /// storage owner. An open session closes without saving; an ended one
    /// stops saving what is left. Nothing once it is closed or failed.
    pub fn discard_unsaved(&self) -> bool {
        let mut state = self.state();
        match state.phase {
            Phase::Closed | Phase::Failed => false,
            Phase::Draining | Phase::Flushing => {
                state.discarded = true;
                true
            }
            _ => {
                state.discarded = true;
                self.apply(&mut state, Phase::Draining)
            }
        }
    }
    /// The token the page acknowledges while a close is pending.
    pub fn close_request(&self) -> Option<u32> {
        let state = self.state();
        state.phase.close_pending().then_some(state.generation)
    }
    pub fn intent(&self) -> Intent {
        self.state().intent
    }
    /// Waits while the page has not acknowledged `token`; true when the wait
    /// timed out with the request still unanswered.
    pub fn frontend_timed_out(&self, token: u32, timeout: Duration) -> bool {
        let (state, wait) = self
            .0
            .changed
            .wait_timeout_while(self.state(), timeout, |s| {
                s.generation == token && s.phase == Phase::Preparing && s.acknowledged != token
            })
            .unwrap_or_else(|e| e.into_inner());
        wait.timed_out()
            && state.generation == token
            && state.phase == Phase::Preparing
            && state.acknowledged != token
    }
    /// An output change or test tone may start now; its epoch must still be
    /// current when it commits.
    pub fn admit(&self) -> Result<u64, String> {
        let state = self.state();
        if state.phase.plays() {
            Ok(state.epoch)
        } else {
            Err(match state.phase {
                Phase::Starting => "The native session is still starting.",
                _ => "The native session is closing.",
            }
            .into())
        }
    }
    pub fn commit(&self, epoch: u64) -> Result<Commit<'_>, String> {
        let state = self.state();
        if state.phase.plays() && state.epoch == epoch {
            Ok(Commit(state))
        } else {
            Err("This output change was cancelled. Your output is unchanged.".into())
        }
    }
    /// A close request answered with Keep open (tests of cancelled work).
    #[cfg(test)]
    pub(crate) fn keep_open_cycle(&self) {
        if let Request::Begun(token) = self.request_close(Intent::Window) {
            self.save_failed(token, Phase::Preparing);
            let _ = self.decide(Decision::KeepOpen);
        }
    }
    /// Lock-free: the epoch while the session plays, else `None`.
    pub fn render_epoch(&self) -> Option<u64> {
        let word = self.0.word.load(Ordering::Acquire);
        (Phase::from_code(word & 0xf).plays()).then_some(word >> 4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The native window's own "Close without saving" (after its device
    /// closed) is the session lifecycle's discard, as the shell's dialog is.
    #[test]
    fn discarding_unsaved_is_one_flag_whoever_asks() {
        let life = Lifecycle::default();
        life.close();
        assert!(life.flushing());
        assert!(!life.discarded());
        assert!(life.discard_unsaved());
        assert!(life.discarded());
        assert_eq!(life.phase(), Phase::Flushing);
        // An open session closes without saving.
        let open = Lifecycle::default();
        assert!(open.discard_unsaved());
        assert!(open.discarded() && open.phase() == Phase::Draining);
        // A closed one has nothing left to discard.
        assert!(life.closed());
        let failed = Lifecycle::default();
        failed.fail();
        assert!(!failed.discard_unsaved());
        // The page's acknowledgment ends its watchdog; the close may still
        // wait (a song open) before it saves.
        let close = Lifecycle::default();
        let Request::Begun(token) = close.request_close(Intent::Window) else {
            panic!("a close begins")
        };
        assert!(!close.frontend_acknowledged(token + 1));
        assert!(close.frontend_acknowledged(token));
        assert!(!close.frontend_timed_out(token, std::time::Duration::from_millis(5)));
        assert_eq!(close.phase(), Phase::Preparing);
        assert!(close.frontend_flushed(token));
        // `finished` is the one answer to "is the session over".
        assert!(failed.phase().finished() && life.phase().finished());
        assert!(!open.phase().finished() && open.phase().ended());
    }
    #[test]
    fn duplicate_requests_do_not_race_and_keep_open_restores_input() {
        let life = Lifecycle::default();
        let Request::Begun(first) = life.request_close(Intent::Window) else {
            panic!()
        };
        assert!(life.phase().admits_commands());
        assert_eq!(life.close_request(), Some(first));
        assert_eq!(life.request_close(Intent::Window), Request::Pending);
        assert_eq!(life.request_close(Intent::Quit), Request::Pending);
        assert_eq!(life.intent(), Intent::Quit);
        assert!(life.frontend_flushed(first));
        assert!(!life.phase().admits_commands());
        assert!(!life.frontend_flushed(first));
        assert!(
            !life.save_failed(first, Phase::Preparing),
            "A late prepare timeout cannot interrupt a fenced save"
        );
        assert!(life.save_failed(first, Phase::Saving));
        assert_eq!(life.decide(Decision::KeepOpen), Ok(Decided::KeepOpen));
        assert_eq!(life.phase(), Phase::Ready);
        assert_eq!(life.intent(), Intent::Window);
        let Request::Begun(next) = life.request_close(Intent::Window) else {
            panic!()
        };
        assert_ne!(first, next);
        assert!(
            !life.frontend_flushed(first),
            "An old frontend receipt cannot save a new close request"
        );
        assert!(life.allow(first).is_none());
        assert_eq!(life.allow(next), Some(Intent::Window));
        assert!(life.phase().ended());
        assert_eq!(
            life.request_close(Intent::Quit),
            Request::Ended(Intent::Quit)
        );
    }
    #[test]
    fn an_unresponsive_frontend_keeps_the_window_and_rejects_its_late_receipt() {
        let life = Lifecycle::default();
        let Request::Begun(token) = life.request_close(Intent::Window) else {
            panic!()
        };
        assert!(life.frontend_timed_out(token, Duration::ZERO));
        assert!(life.save_failed(token, Phase::Preparing));
        assert_eq!(life.phase(), Phase::Decision);
        assert!(!life.frontend_flushed(token));
        assert!(!life.frontend_timed_out(token, Duration::ZERO));
        assert!(!life.phase().admits_commands());
        life.decide(Decision::KeepOpen).unwrap();
        assert_eq!(life.phase(), Phase::Ready);
        assert_eq!(life.close_request(), None);
        assert!(life.allow(token).is_none());
    }
    /// Discard after a failed save used to send a command that could be
    /// refused, leaving the gate in Decision with no dialog: close and
    /// Cmd-Q were then swallowed for good. Every decision now lands.
    #[test]
    fn every_close_decision_lands_and_is_consumed_once() {
        let life = Lifecycle::default();
        let Request::Begun(token) = life.request_close(Intent::Quit) else {
            panic!()
        };
        life.frontend_flushed(token);
        life.save_failed(token, Phase::Saving);
        assert_eq!(
            life.decide(Decision::Discard),
            Ok(Decided::Discard(Intent::Quit))
        );
        assert!(life.discarded());
        assert_eq!(life.phase(), Phase::Draining);
        assert!(life.decide(Decision::KeepOpen).is_err());
        assert_eq!(
            life.request_close(Intent::Window),
            Request::Ended(Intent::Quit),
            "Cmd-Q after Discard goes ahead"
        );
        let retry = Lifecycle::default();
        let Request::Begun(token) = retry.request_close(Intent::Window) else {
            panic!()
        };
        retry.save_failed(token, Phase::Preparing);
        let Ok(Decided::Retry(again)) = retry.decide(Decision::Retry) else {
            panic!()
        };
        assert_ne!(again, token);
        assert_eq!(retry.close_request(), Some(again));
        assert!(!retry.discarded());
    }
    /// A forced close (a destroyed window, a restart, a join) goes through
    /// the same table: the gate sees it, and nothing can revive the session.
    #[test]
    fn a_forced_close_is_the_same_phase_and_cannot_be_revived() {
        let life = Lifecycle::default();
        let Request::Begun(token) = life.request_close(Intent::Window) else {
            panic!()
        };
        life.save_failed(token, Phase::Preparing);
        life.close();
        assert_eq!(life.phase(), Phase::Draining);
        assert!(life.decide(Decision::KeepOpen).is_err());
        assert_eq!(life.render_epoch(), None);
        assert!(life.admit().is_err());
        assert!(!life.opened());
        assert!(life.flushing());
        life.close();
        assert_eq!(life.phase(), Phase::Flushing);
        assert!(life.closed());
        life.fail();
        assert_eq!(life.phase(), Phase::Failed);
        assert!(!life.closed(), "Failed is sticky");
    }
    #[test]
    fn every_transition_cancels_admitted_output_work() {
        let life = Lifecycle::starting();
        assert!(life.admit().is_err());
        assert_eq!(life.render_epoch(), None);
        assert!(life.phase().admits_commands());
        assert!(!life.phase().plays());
        assert!(life.opened());
        let epoch = life.admit().unwrap();
        assert_eq!(life.render_epoch(), Some(epoch));
        assert!(life.commit(epoch).is_ok());
        let Request::Begun(token) = life.request_close(Intent::Window) else {
            panic!()
        };
        assert_eq!(life.render_epoch(), None);
        life.save_failed(token, Phase::Preparing);
        life.decide(Decision::KeepOpen).unwrap();
        assert!(life.commit(epoch).is_err(), "Keep open cannot revive it");
        assert!(life.commit(life.admit().unwrap()).is_ok());
    }
    #[test]
    fn the_table_never_leaves_an_ended_phase_for_a_live_one() {
        for from in Phase::ALL {
            for to in Phase::ALL {
                if from.ended() && allowed(from, to) {
                    assert!(to.ended(), "{from:?} -> {to:?}");
                }
            }
            assert_eq!(Phase::from_code(from.code()), from);
        }
    }
}
