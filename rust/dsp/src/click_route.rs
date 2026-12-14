//! Staged bounded click command/report controller. Not wired to any website.
//!
//! A single owning thread calls ingress/process/control methods. `process` never
//! allocates, deallocates, invokes callbacks or discards ownership on failure.
//! Its fixed reports are drained by a separate platform control poll.
use crate::click::{ClickEngine, ClickId, ClickParams, Error as ClickError};
use crate::live_timing::VoiceToken;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operation {
    Start(ClickParams),
    /// The source was accepted at its original host call; graph pulling may
    /// begin later. Never substitutes for a missed strict Start delivery.
    StartAtFirstPull(ClickParams),
    Cancel,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Command {
    pub sequence: u64,
    pub token: VoiceToken,
    pub call_frame: u64,
    pub operation: Operation,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IngressError {
    Configuration,
    Disposed,
    Faulted,
    Sequence,
    Token,
    StaleOrOccupied,
    StaleToken,
    CommandCapacity,
    ReportCapacity,
    Parameters,
}
/// Host observation, not permission to seek. The frame must be the actual
/// context suspension clock; only a matching subsequent pull can consume it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedSuspension {
    pub epoch: u64,
    pub frame: u64,
    pub maximum_gap_frames: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuspensionError {
    Disposed,
    Faulted,
    Epoch,
    Frame,
    Budget,
    ReportCapacity,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    StaleToken,
    Dsp(ClickError),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retirement {
    Ended,
    Cancelled,
    StartRejected,
    Quiet,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Report {
    Resumed {
        epoch: u64,
        expected_frame: u64,
        applied_frame: u64,
    },
    Started {
        frame: u64,
    },
    Applied {
        command: Command,
        frame: u64,
    },
    Rejected {
        command: Command,
        frame: u64,
        error: Rejection,
    },
    Retired {
        token: VoiceToken,
        frame: u64,
        reason: Retirement,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Clock { expected: u64, actual: u64 },
    Channels,
    FrameOverflow,
    Dsp(ClickError),
    ReportInvariant,
    Platform,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderStatus {
    Running,
    Disposed,
    Faulted(Fault),
}
#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    generation: u32,
    owned: bool,
}

/// The route's bulk (its engine, slots and rings, 87 KiB for the monitor's
/// click lane) lives on the heap, allocated once in [`Route::new`] on the
/// control thread: a route travels by value through its host's preparation,
/// and each move would otherwise cost its whole size in stack.
pub struct Route<const V: usize, const C: usize, const R: usize> {
    engine: Box<ClickEngine<V>>,
    slots: Box<[Slot; V]>,
    commands: Box<[Option<Command>; C]>,
    command_read: usize,
    command_count: usize,
    reports: Box<[Option<Report>; R]>,
    report_read: usize,
    report_count: usize,
    // Credits cover every report an accepted command or owned click can still
    // produce. Moving a credit into the ring keeps count+credits unchanged.
    reserved_reports: usize,
    last_sequence: u64,
    started: bool,
    start_frame: Option<u64>,
    disposed: bool,
    fault: Option<Fault>,
    blocks: u64,
    late_starts: u64,
    suspension_epoch: u64,
    suspension: Option<ObservedSuspension>,
}
/// `[value; N]` built on the heap (never on the stack, even unoptimized).
fn heap_array<T: Clone, const N: usize>(value: T) -> Box<[T; N]> {
    match vec![value; N].into_boxed_slice().try_into() {
        Ok(array) => array,
        Err(_) => unreachable!("a vector of N items"),
    }
}
impl<const V: usize, const C: usize, const R: usize> Route<V, C, R> {
    pub fn new(rate: f64, frame: u64) -> Result<Self, IngressError> {
        if V == 0 || V > u32::MAX as usize || C == 0 || R == 0 {
            return Err(IngressError::Configuration);
        }
        let engine =
            Box::new(ClickEngine::at_frame(rate, frame).map_err(|_| IngressError::Configuration)?);
        Ok(Self {
            engine,
            slots: heap_array(Slot::default()),
            commands: heap_array(None),
            command_read: 0,
            command_count: 0,
            reports: heap_array(None),
            report_read: 0,
            report_count: 0,
            reserved_reports: 1,
            last_sequence: 0,
            started: false,
            start_frame: None,
            disposed: false,
            fault: None,
            blocks: 0,
            late_starts: 0,
            suspension_epoch: 0,
            suspension: None,
        })
    }
    pub fn frame(&self) -> u64 {
        self.engine.frame()
    }
    pub fn started(&self) -> bool {
        self.started
    }
    pub fn start_frame(&self) -> Option<u64> {
        self.start_frame
    }
    pub fn disposed(&self) -> bool {
        self.disposed
    }
    pub fn fault(&self) -> Option<Fault> {
        self.fault
    }
    pub fn queued(&self) -> usize {
        self.command_count
    }
    pub fn pending_reports(&self) -> usize {
        self.report_count
    }
    pub fn reserved_reports(&self) -> usize {
        self.reserved_reports
    }
    pub fn occupied(&self) -> usize {
        self.slots.iter().filter(|slot| slot.owned).count()
    }
    pub fn active(&self) -> usize {
        self.engine.active()
    }
    pub fn retained(&self) -> usize {
        self.engine.retained()
    }
    pub fn blocks(&self) -> u64 {
        self.blocks
    }
    pub fn late_starts(&self) -> u64 {
        self.late_starts
    }
    /// Control task only. One pending marker has one reserved report credit.
    /// A newer observation can replace an unconsumed one without inventing a
    /// graph pull between suspensions. Rejected markers mutate nothing.
    pub fn observe_suspension(
        &mut self,
        marker: ObservedSuspension,
    ) -> Result<(), SuspensionError> {
        if self.disposed {
            return Err(SuspensionError::Disposed);
        }
        if self.fault.is_some() {
            return Err(SuspensionError::Faulted);
        }
        if marker.epoch == 0 || marker.epoch <= self.suspension_epoch {
            return Err(SuspensionError::Epoch);
        }
        if !marker.frame.is_multiple_of(128)
            || marker.frame < self.frame()
            || self
                .suspension
                .is_some_and(|previous| marker.frame < previous.frame)
        {
            return Err(SuspensionError::Frame);
        }
        if marker.maximum_gap_frames == 0
            || marker.maximum_gap_frames > 16_384
            || !marker.maximum_gap_frames.is_multiple_of(128)
        {
            return Err(SuspensionError::Budget);
        }
        if self.suspension.is_none() {
            if self.report_count + self.reserved_reports >= R {
                return Err(SuspensionError::ReportCapacity);
            }
            self.reserved_reports += 1;
        }
        self.suspension_epoch = marker.epoch;
        self.suspension = Some(marker);
        Ok(())
    }
    pub fn submit(&mut self, command: Command) -> Result<(), IngressError> {
        if self.disposed {
            return Err(IngressError::Disposed);
        }
        if self.fault.is_some() {
            return Err(IngressError::Faulted);
        }
        if command.sequence == 0 || command.sequence <= self.last_sequence {
            return Err(IngressError::Sequence);
        }
        let slot = command
            .token
            .slot
            .checked_sub(1)
            .and_then(|slot| self.slots.get(slot as usize))
            .ok_or(IngressError::Token)?;
        if command.token.generation == 0 {
            return Err(IngressError::Token);
        }
        // A structurally valid received sequence is consumed even on refusal.
        self.last_sequence = command.sequence;
        if self.command_count == C {
            return Err(IngressError::CommandCapacity);
        }
        let credits = match command.operation {
            Operation::Start(params) | Operation::StartAtFirstPull(params) => {
                if !params.at.is_finite()
                    || params.at < 0.0
                    || !(params.at + crate::click::SOURCE_END).is_finite()
                {
                    return Err(IngressError::Parameters);
                }
                if slot.owned || command.token.generation <= slot.generation {
                    return Err(IngressError::StaleOrOccupied);
                }
                2 // command result + eventual render retirement
            }
            Operation::Cancel => {
                if !slot.owned || command.token.generation != slot.generation {
                    return Err(IngressError::StaleToken);
                }
                1 // source retirement already has its own lifetime credit
            }
        };
        if credits
            > R.saturating_sub(self.report_count)
                .saturating_sub(self.reserved_reports)
        {
            return Err(IngressError::ReportCapacity);
        }
        if matches!(
            command.operation,
            Operation::Start(_) | Operation::StartAtFirstPull(_)
        ) {
            self.slots[(command.token.slot - 1) as usize] = Slot {
                generation: command.token.generation,
                owned: true,
            };
        }
        self.reserved_reports += credits;
        self.commands[(self.command_read + self.command_count) % C] = Some(command);
        self.command_count += 1;
        Ok(())
    }
    fn push(&mut self, report: Report) -> Result<(), Fault> {
        if self.reserved_reports == 0 || self.report_count == R {
            return Err(Fault::ReportInvariant);
        }
        self.reserved_reports -= 1;
        self.reports[(self.report_read + self.report_count) % R] = Some(report);
        self.report_count += 1;
        Ok(())
    }
    pub fn pop_report(&mut self) -> Option<Report> {
        if self.report_count == 0 {
            return None;
        }
        let report = self.reports[self.report_read].take();
        self.report_read = (self.report_read + 1) % R;
        self.report_count -= 1;
        report
    }
    fn retire(&mut self, token: VoiceToken, frame: u64, reason: Retirement) -> Result<(), Fault> {
        let slot = self.slots[(token.slot - 1) as usize];
        if slot.owned && slot.generation == token.generation {
            // Reserved credit is verified before releasing the ownership bit.
            self.push(Report::Retired {
                token,
                frame,
                reason,
            })?;
            self.slots[(token.slot - 1) as usize].owned = false;
        }
        Ok(())
    }
    fn completions(&mut self) -> Result<(), Fault> {
        while let Some(ended) = self.engine.pop_ended() {
            let slot = self.slots[(ended.id.0 - 1) as usize];
            self.retire(
                VoiceToken {
                    slot: ended.id.0,
                    generation: slot.generation,
                },
                ended.frame,
                if ended.cancelled {
                    Retirement::Cancelled
                } else {
                    Retirement::Ended
                },
            )?;
        }
        Ok(())
    }
    fn apply(&mut self) -> Result<(), Fault> {
        while self.command_count != 0 {
            let command = self.commands[self.command_read]
                .take()
                .ok_or(Fault::ReportInvariant)?;
            self.command_read = (self.command_read + 1) % C;
            self.command_count -= 1;
            let slot = self.slots[(command.token.slot - 1) as usize];
            let result = if !slot.owned || slot.generation != command.token.generation {
                Err(Rejection::StaleToken)
            } else {
                match command.operation {
                    Operation::Start(params) => self.engine.start_prepared(
                        ClickId(command.token.slot),
                        params,
                        command.call_frame,
                    ),
                    Operation::StartAtFirstPull(params) => self.engine.start_from_original_call(
                        ClickId(command.token.slot),
                        params,
                        command.call_frame,
                    ),
                    Operation::Cancel => self.engine.cancel(ClickId(command.token.slot)),
                }
                .map_err(Rejection::Dsp)
            };
            match result {
                Ok(()) => self.push(Report::Applied {
                    command,
                    frame: self.frame(),
                })?,
                Err(error) => {
                    if error == Rejection::Dsp(ClickError::MissedRenderDeadline) {
                        self.late_starts = self.late_starts.saturating_add(1);
                    }
                    self.push(Report::Rejected {
                        command,
                        frame: self.frame(),
                        error,
                    })?;
                    if matches!(
                        command.operation,
                        Operation::Start(_) | Operation::StartAtFirstPull(_)
                    ) {
                        self.retire(command.token, self.frame(), Retirement::StartRejected)?;
                    }
                }
            }
            self.completions()?;
        }
        Ok(())
    }
    pub fn mark_platform_fault(&mut self) {
        self.fault.get_or_insert(Fault::Platform);
    }
    pub fn process(&mut self, frame: u64, left: &mut [f32], right: &mut [f32]) -> RenderStatus {
        left.fill(0.0);
        right.fill(0.0);
        if self.disposed {
            return RenderStatus::Disposed;
        }
        if let Some(fault) = self.fault {
            return RenderStatus::Faulted(fault);
        }
        let result = self.process_inner(frame, left, right);
        match result {
            Ok(()) => RenderStatus::Running,
            Err(fault) => {
                self.fault = Some(fault);
                left.fill(0.0);
                right.fill(0.0);
                // No drops, bulk resets or deallocation here. Control poll must
                // explicitly dispose before claiming renderer ownership is gone.
                RenderStatus::Faulted(fault)
            }
        }
    }
    fn process_inner(
        &mut self,
        frame: u64,
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<(), Fault> {
        if left.len() != right.len() {
            return Err(Fault::Channels);
        }
        frame
            .checked_add(left.len() as u64)
            .ok_or(Fault::FrameOverflow)?;
        if !self.started {
            self.engine.advance_empty_to(frame).map_err(Fault::Dsp)?;
            self.started = true;
            self.start_frame = Some(frame);
            self.push(Report::Started { frame })?;
        }
        let expected = self.frame();
        if expected != frame {
            let valid = self.suspension.is_some_and(|marker| {
                marker.frame == frame
                    && frame > expected
                    && frame - expected <= marker.maximum_gap_frames
                    && (frame - expected).is_multiple_of(128)
            });
            if !valid {
                return Err(Fault::Clock {
                    expected,
                    actual: frame,
                });
            }
        }
        if let Some(marker) = self.suspension.filter(|marker| marker.frame <= frame) {
            // The reserved report is secured before any clock/state mutation.
            self.push(Report::Resumed {
                epoch: marker.epoch,
                expected_frame: expected,
                applied_frame: frame,
            })?;
            self.suspension = None;
            if frame != expected {
                self.engine.resume_observed_frame(frame);
            }
        }
        self.apply()?;
        self.engine.process(left, right).map_err(Fault::Dsp)?;
        self.completions()?;
        self.blocks = self.blocks.saturating_add(1);
        Ok(())
    }
    /// Control task only: queued commands are explicitly withdrawn; each owned
    /// source keeps its pre-reserved retirement report. Original report order is
    /// retained, and the browser acknowledges quiet only after draining reports.
    pub fn quiet_control(&mut self) -> Result<(), Fault> {
        if self.disposed {
            return Ok(());
        }
        while self.command_count != 0 {
            self.commands[self.command_read] = None;
            self.command_read = (self.command_read + 1) % C;
            self.command_count -= 1;
            self.reserved_reports = self
                .reserved_reports
                .checked_sub(1)
                .ok_or(Fault::ReportInvariant)?;
        }
        self.engine.cancel_all();
        while self.engine.pop_ended().is_some() {}
        for index in 0..V {
            let slot = self.slots[index];
            if slot.owned {
                self.retire(
                    VoiceToken {
                        slot: index as u32 + 1,
                        generation: slot.generation,
                    },
                    self.frame(),
                    Retirement::Quiet,
                )?;
            }
        }
        Ok(())
    }
    /// Control task only, including after terminal fault. Dropping a platform
    /// handle is allowed only after this returns and the caller has stopped pulls.
    pub fn dispose_control(&mut self) {
        if self.disposed {
            return;
        }
        self.engine.cancel_all();
        while self.engine.pop_ended().is_some() {}
        for slot in self.slots.iter_mut() {
            slot.owned = false;
        }
        self.command_count = 0;
        self.report_count = 0;
        self.reserved_reports = 0;
        self.suspension = None;
        self.disposed = true;
    }
}

/// Numeric encoding is confined to the no-import WASM bridge. Native hosts use
/// Route/Command/Report directly, retaining full u64 identities and clocks.
#[cfg(any(target_arch = "wasm32", test))]
pub mod boundary {
    use super::*;
    use crate::live_timing::LeasePool;
    pub const VOICES: usize = 64;
    pub const COMMANDS: usize = 256;
    pub const REPORTS: usize = 512;
    const FRAMES: usize = 2048;
    pub struct Host {
        core: Route<VOICES, COMMANDS, REPORTS>,
        left: [f32; FRAMES],
        right: [f32; FRAMES],
        last: Option<Report>,
    }
    fn integer(value: f64) -> Option<u64> {
        (value.is_finite()
            && (0.0..=9_007_199_254_740_991.0).contains(&value)
            && value.fract() == 0.0)
            .then_some(value as u64)
    }
    fn word(value: f64) -> Option<u32> {
        integer(value).and_then(|value| u32::try_from(value).ok())
    }
    fn ingress(error: IngressError) -> u32 {
        match error {
            IngressError::Configuration => 1,
            IngressError::Disposed => 2,
            IngressError::Faulted => 3,
            IngressError::Sequence => 4,
            IngressError::Token => 5,
            IngressError::StaleOrOccupied => 6,
            IngressError::StaleToken => 7,
            IngressError::CommandCapacity => 8,
            IngressError::ReportCapacity => 9,
            IngressError::Parameters => 10,
        }
    }
    fn dsp(error: ClickError) -> u32 {
        match error {
            ClickError::InvalidRate => 1,
            ClickError::InvalidTime => 2,
            ClickError::DuplicateId => 3,
            ClickError::Capacity => 4,
            ClickError::UnknownId => 5,
            ClickError::UnequalChannels => 6,
            ClickError::MissedRenderDeadline => 8,
            ClickError::FutureCallFrame => 9,
            ClickError::OwnedClockChange => 10,
        }
    }
    fn fault(error: Fault) -> u32 {
        match error {
            Fault::Clock { .. } => 1,
            Fault::Channels => 2,
            Fault::FrameOverflow => 3,
            Fault::Dsp(_) => 4,
            Fault::ReportInvariant => 5,
            Fault::Platform => 6,
        }
    }
    #[no_mangle]
    pub extern "C" fn note_click_route_abi_version() -> u32 {
        1
    }
    /// Optional capability; existing strict route ABI remains unchanged.
    #[no_mangle]
    pub extern "C" fn note_click_route_original_call_version() -> u32 {
        1
    }
    #[no_mangle]
    pub extern "C" fn note_click_route_new(rate: f64, frame: f64) -> *mut Host {
        let Some(frame) = integer(frame) else {
            return std::ptr::null_mut();
        };
        let Ok(core) = Route::new(rate, frame) else {
            return std::ptr::null_mut();
        };
        Box::into_raw(Box::new(Host {
            core,
            left: [0.0; FRAMES],
            right: [0.0; FRAMES],
            last: None,
        }))
    }
    /// # Safety
    /// Live exclusive handle; call on a control task, never from process. Frees once.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_free(host: *mut Host) {
        if !host.is_null() {
            (*host).core.dispose_control();
            drop(Box::from_raw(host));
        }
    }
    /// # Safety
    /// Live exclusive handle, no overlapping render/control calls.
    #[no_mangle]
    #[allow(clippy::too_many_arguments)] // Scalar WASM boundary only.
    pub unsafe extern "C" fn note_click_route_submit(
        host: *mut Host,
        sequence: f64,
        slot: f64,
        generation: f64,
        operation: u32,
        call_frame: f64,
        at: f64,
        accent: u32,
    ) -> u32 {
        let Some(sequence) = integer(sequence) else {
            return 4;
        };
        let (Some(slot), Some(generation)) = (word(slot), word(generation)) else {
            return 5;
        };
        let Some(call_frame) = integer(call_frame) else {
            return 12;
        };
        let operation = match operation {
            0 if accent <= 1 => Operation::Start(ClickParams {
                at,
                accent: accent != 0,
            }),
            1 => Operation::Cancel,
            3 if accent <= 1 => Operation::StartAtFirstPull(ClickParams {
                at,
                accent: accent != 0,
            }),
            _ => return 11,
        };
        (*host)
            .core
            .submit(Command {
                sequence,
                token: VoiceToken { slot, generation },
                call_frame,
                operation,
            })
            .map_or_else(ingress, |()| 0)
    }
    #[no_mangle]
    pub extern "C" fn note_click_route_suspend_version() -> u32 {
        1
    }
    /// # Safety
    /// Live exclusive handle; host control observation, no concurrent render.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_observe_suspension(
        host: *mut Host,
        epoch: f64,
        frame: f64,
        maximum_gap_frames: f64,
    ) -> u32 {
        let Some(epoch) = integer(epoch) else {
            return 3;
        };
        let Some(frame) = integer(frame) else {
            return 4;
        };
        let Some(maximum_gap_frames) = integer(maximum_gap_frames) else {
            return 5;
        };
        (*host)
            .core
            .observe_suspension(ObservedSuspension {
                epoch,
                frame,
                maximum_gap_frames,
            })
            .map_or_else(
                |error| match error {
                    SuspensionError::Disposed => 1,
                    SuspensionError::Faulted => 2,
                    SuspensionError::Epoch => 3,
                    SuspensionError::Frame => 4,
                    SuspensionError::Budget => 5,
                    SuspensionError::ReportCapacity => 6,
                },
                |()| 0,
            )
    }
    /// # Safety
    /// Live exclusive handle. Fixed storage only; returns 0 running, 1 disposed,
    /// 2 terminal fault. Fault ownership stays held until a control-task free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_process(
        host: *mut Host,
        frame: f64,
        count: u32,
    ) -> u32 {
        let host = &mut *host;
        let Some(frame) = integer(frame) else {
            host.core.mark_platform_fault();
            return 2;
        };
        if count as usize > FRAMES {
            host.core.mark_platform_fault();
            return 2;
        }
        match host.core.process(
            frame,
            &mut host.left[..count as usize],
            &mut host.right[..count as usize],
        ) {
            RenderStatus::Running => 0,
            RenderStatus::Disposed => 1,
            RenderStatus::Faulted(_) => 2,
        }
    }
    /// # Safety
    /// Live exclusive handle; merely records fault, retains resources.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_platform_fault(host: *mut Host) {
        (*host).core.mark_platform_fault();
    }
    /// # Safety
    /// Live exclusive handle. Control task only; drains pending/active click ownership.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_quiet(host: *mut Host) -> u32 {
        if let Err(error) = (*host).core.quiet_control() {
            (*host).core.fault = Some(error);
            return fault(error);
        }
        0
    }
    /// # Safety
    /// Live exclusive handle. Control poll only.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_pop(host: *mut Host) -> u32 {
        (*host).last = (*host).core.pop_report();
        u32::from((*host).last.is_some())
    }
    /// # Safety
    /// Live handle. Read immediately after successful pop, before the next pop.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_report(host: *const Host, field: u32) -> f64 {
        let Some(report) = (*host).last else {
            return f64::NAN;
        };
        let (kind, command, token, frame, error, reason) = match report {
            Report::Resumed { applied_frame, .. } => (4, None, None, applied_frame, 0, 0),
            Report::Started { frame } => (0, None, None, frame, 0, 0),
            Report::Applied { command, frame } => {
                (1, Some(command), Some(command.token), frame, 0, 0)
            }
            Report::Rejected {
                command,
                frame,
                error,
            } => (
                2,
                Some(command),
                Some(command.token),
                frame,
                match error {
                    Rejection::StaleToken => 100,
                    Rejection::Dsp(error) => dsp(error),
                },
                0,
            ),
            Report::Retired {
                token,
                frame,
                reason,
            } => (
                3,
                None,
                Some(token),
                frame,
                0,
                match reason {
                    Retirement::Ended => 0,
                    Retirement::Cancelled => 1,
                    Retirement::StartRejected => 2,
                    Retirement::Quiet => 3,
                },
            ),
        };
        match field {
            0 => kind as f64,
            1 => command.map_or(f64::NAN, |command| command.sequence as f64),
            2 => token.map_or(f64::NAN, |token| token.slot as f64),
            3 => token.map_or(f64::NAN, |token| token.generation as f64),
            4 => command.map_or(f64::NAN, |command| match command.operation {
                Operation::Start(_) => 0.0,
                Operation::Cancel => 1.0,
                Operation::StartAtFirstPull(_) => 3.0,
            }),
            5 => command.map_or(f64::NAN, |command| command.call_frame as f64),
            6 => command.map_or(f64::NAN, |command| {
                if let Operation::Start(params) | Operation::StartAtFirstPull(params) =
                    command.operation
                {
                    params.at
                } else {
                    f64::NAN
                }
            }),
            7 => frame as f64,
            8 => error as f64,
            9 => reason as f64,
            10 => {
                if let Report::Resumed { epoch, .. } = report {
                    epoch as f64
                } else {
                    f64::NAN
                }
            }
            11 => {
                if let Report::Resumed { expected_frame, .. } = report {
                    expected_frame as f64
                } else {
                    f64::NAN
                }
            }
            _ => f64::NAN,
        }
    }
    /// # Safety
    /// Live handle, no concurrent mutation.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_state(host: *const Host, field: u32) -> f64 {
        let core = &(*host).core;
        match field {
            0 => u32::from(core.disposed()) as f64,
            1 => u32::from(core.started()) as f64,
            2 => core.frame() as f64,
            3 => core.start_frame().map_or(f64::NAN, |frame| frame as f64),
            4 => core.queued() as f64,
            5 => core.occupied() as f64,
            6 => core.active() as f64,
            7 => core.retained() as f64,
            8 => core.blocks() as f64,
            9 => core.late_starts() as f64,
            10 => core.pending_reports() as f64,
            11 => core.reserved_reports() as f64,
            12 => core.fault().map_or(0, fault) as f64,
            13 => {
                if let Some(Fault::Clock { expected, .. }) = core.fault() {
                    expected as f64
                } else {
                    f64::NAN
                }
            }
            14 => {
                if let Some(Fault::Clock { actual, .. }) = core.fault() {
                    actual as f64
                } else {
                    f64::NAN
                }
            }
            15 => core.suspension_epoch as f64,
            16 => core
                .suspension
                .map_or(f64::NAN, |marker| marker.epoch as f64),
            17 => core
                .suspension
                .map_or(f64::NAN, |marker| marker.frame as f64),
            18 => core
                .suspension
                .map_or(f64::NAN, |marker| marker.maximum_gap_frames as f64),
            _ => f64::NAN,
        }
    }
    /// # Safety
    /// Live handle; fixed view is invalid after free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_left(host: *const Host) -> *const f32 {
        (*host).left.as_ptr()
    }
    /// # Safety
    /// Live handle; fixed view is invalid after free.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_route_right(host: *const Host) -> *const f32 {
        (*host).right.as_ptr()
    }

    pub type Control = LeasePool<VOICES>;
    #[no_mangle]
    pub extern "C" fn note_click_control_new() -> *mut Control {
        Box::into_raw(Box::new(Control::default()))
    }
    /// # Safety
    /// Live exclusive pool, freed once. Refuses to discard ambiguous owners.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_control_free(pool: *mut Control) -> u32 {
        if pool.is_null() {
            return 0;
        }
        if (*pool).active() != 0 {
            return 1;
        }
        drop(Box::from_raw(pool));
        0
    }
    /// # Safety
    /// Live exclusive pool. Read generation immediately after successful reserve.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_control_reserve(pool: *mut Control) -> u32 {
        (*pool).reserve().map_or(0, |token| token.slot)
    }
    /// # Safety
    /// Live pool.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_control_generation(pool: *const Control, slot: u32) -> u32 {
        (*pool).generation(slot).unwrap_or(0)
    }
    /// # Safety
    /// Live exclusive pool. Call only on matching renderer release proof.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_control_retire(
        pool: *mut Control,
        slot: u32,
        generation: u32,
    ) -> u32 {
        u32::from((*pool).retire(VoiceToken { slot, generation }))
    }
    /// # Safety
    /// Live pool.
    #[no_mangle]
    pub unsafe extern "C" fn note_click_control_active(pool: *const Control) -> u32 {
        (*pool).active() as u32
    }
}
