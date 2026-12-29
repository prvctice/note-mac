//! Native effects for the shared click controller and metronome cursor.
//! All musical choices remain in note-core; this owner supplies clocks, timers,
//! bounded DSP commands and acknowledged click lifetimes.
use super::*;
use crate::render::{ClickAck, CLICK_VOICES};
use note_core::{click_controller as click, looper, metronome};
use note_dsp::{click::ClickParams, click_route as route, live_timing::LeasePool};

#[derive(Clone, Copy, Debug)]
pub struct ClickSnapshot {
    pub enabled: bool,
    pub state: click::ClickState,
    pub count_in: u8,
    pub volume: u8,
    pub beat: Option<f64>,
    pub pending: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Loop,
    Metronome,
}
struct PendingClick {
    token: VoiceToken,
    at: f64,
    scope: Scope,
    cancelled: bool,
}
pub(super) struct ClickHost {
    controller: click::Controller,
    metro: metronome::Metronome,
    /// The free (or score-grid) metronome's wake-up timer while it runs. It and
    /// `metro.running()` are one fact, written together
    /// by [`ClickHost::metro_ran`] only.
    metro_timer: Option<u32>,
    enabled: bool,
    count_in: u8,
    state: click::ClickState,
    beat: Option<f64>,
    leases: LeasePool<CLICK_VOICES>,
    pending: BTreeMap<u32, PendingClick>,
    sent: u64,
    acknowledged: u64,
    retired: u64,
    forced: usize,
}
impl ClickHost {
    pub(super) fn new() -> Self {
        Self {
            controller: click::Controller::new(),
            metro: metronome::Metronome::default(),
            metro_timer: None,
            enabled: false,
            count_in: 0,
            state: click::ClickState::Off,
            beat: None,
            leases: LeasePool::default(),
            pending: BTreeMap::new(),
            sent: 0,
            acknowledged: 0,
            retired: 0,
            forced: 0,
        }
    }
    pub(super) fn snapshot(&self, volume: u8) -> ClickSnapshot {
        ClickSnapshot {
            enabled: self.enabled,
            state: self.state,
            count_in: self.count_in,
            volume,
            beat: self.beat,
            pending: self.leases.active(),
        }
    }
    pub(super) fn tap_run(&self) -> u64 {
        self.controller.tap_run()
    }
    pub(super) fn drained(&self) -> bool {
        self.leases.active() == 0 && self.pending.is_empty() && self.sent == self.acknowledged
    }
    pub(super) fn after_device_drop(&mut self) {
        self.forced = self.leases.active();
        self.leases = LeasePool::default();
        self.pending.clear();
        // The host's timers are gone with the device: so is the metronome's
        // (before, it stayed "running" with a stale timer id, and a later
        // stop cancelled whatever timer reused that id).
        self.metro_ran(None);
    }
    /// The one transition of "the metronome runs": its timer and the shared
    /// metronome's running flag, together.
    fn metro_ran(&mut self, timer: Option<u32>) {
        match timer {
            Some(_) => self.metro.set_running(true),
            None => self.metro.stop(),
        }
        self.metro_timer = timer;
    }
    pub(super) fn cleanup(&self) -> Value {
        json!({"leases":self.leases.active(),"pending":self.pending.len(),"sent":self.sent,
            "acknowledged":self.acknowledged,"retired":self.retired,"forced":self.forced})
    }
}
impl Host {
    pub fn set_click_volume(&mut self, percent: u8) -> Result<()> {
        if self.stopped() {
            return Err("Native click is closed.".into());
        }
        if percent > 100 {
            return Err("Metronome volume must be between 0 and 100 percent.".into());
        }
        if self.port.click.volume() != percent {
            self.port.click.set_volume(percent);
            self.settings_changed()?;
        }
        Ok(())
    }
    pub fn set_count_in(&mut self, bars: u8) -> Result<()> {
        if self.stopped() {
            return Err("Native click is closed.".into());
        }
        if !note_core::settings::valid_count_in(bars as f64) {
            return Err("Count-in must be 0, 1 or 2 bars.".into());
        }
        if self.click.count_in != bars {
            self.click.count_in = bars;
            self.settings_changed()?;
        }
        Ok(())
    }
    pub fn click_command(&mut self, command: click::Command) -> Result<click::Outcome> {
        if self.stopped()
            && !matches!(command, click::Command::State | click::Command::Beat)
        {
            return Err("Native click is closed.".into());
        }
        let controller = self.click.controller.clone();
        let outcome = controller
            .run(command, self)
            .map_err(|e| format!("Native click: {e:?}"))?;
        self.refresh_click()?;
        Ok(outcome)
    }
    pub(super) fn refresh_click(&mut self) -> Result<()> {
        if self.stopped() {
            self.click.state = click::ClickState::Off;
            self.click.beat = None;
            return Ok(());
        }
        let controller = self.click.controller.clone();
        if let click::Outcome::State(state) = controller
            .run(click::Command::State, self)
            .map_err(|e| format!("Native click state: {e:?}"))?
        {
            self.click.state = state;
        }
        self.click.beat = match controller
            .run(click::Command::Beat, self)
            .map_err(|e| format!("Native click beat: {e:?}"))?
        {
            click::Outcome::Number(beat) => Some(beat),
            _ => None,
        };
        Ok(())
    }
    fn click_send(&mut self, token: VoiceToken, operation: route::Operation) -> Result<()> {
        let sequence = self
            .click
            .sent
            .checked_add(1)
            .ok_or("Native click sequence exhausted.")?;
        self.port
            .click
            .commands
            .push(route::Command {
                sequence,
                token,
                call_frame: self.port.shared.frame.load(Ordering::Acquire),
                operation,
            })
            .map_err(|_| "Native click command queue full.")?;
        self.click.sent = sequence;
        Ok(())
    }
    fn click_at(&mut self, at: f64, accent: bool, scope: Scope) -> Result<()> {
        let token = self
            .click
            .leases
            .reserve()
            .ok_or("Native click capacity exceeded.")?;
        if let Err(error) =
            self.click_send(token, route::Operation::Start(ClickParams { at, accent }))
        {
            self.click.leases.retire(token);
            return Err(error);
        }
        self.click.pending.insert(
            token.slot,
            PendingClick {
                token,
                at,
                scope,
                cancelled: false,
            },
        );
        self.event(json!({"kind":"click","when":at,"accent":accent,"scope":if scope==Scope::Loop{"loop"}else{"metronome"}}));
        Ok(())
    }
    pub(super) fn cancel_clicks(&mut self, scope: Option<Scope>, from: Option<f64>) -> Result<()> {
        let tokens: Vec<_> = self
            .click
            .pending
            .values()
            .filter(|p| {
                !p.cancelled && scope.is_none_or(|s| s == p.scope) && from.is_none_or(|t| p.at >= t)
            })
            .map(|p| p.token)
            .collect();
        for token in tokens {
            self.click_send(token, route::Operation::Cancel)?;
            self.click.pending.get_mut(&token.slot).unwrap().cancelled = true;
        }
        Ok(())
    }
    fn metro_stop(&mut self) -> Result<()> {
        if let Some(id) = self.click.metro_timer {
            self.timers.cancel(id);
        }
        self.click.metro_ran(None);
        self.cancel_clicks(Some(Scope::Metronome), Some(self.now()))
    }
    fn metro_start(&mut self, free: bool) -> Result<()> {
        let grid = self.sequencer.beat_grid();
        if !self.click.metro.can_start(grid.is_some(), free) {
            return Ok(());
        }
        self.click.metro.select_mode(grid.is_some());
        let unit = self.song_meter().filter(|_| grid.is_none()).map_or(1.0, |m| m.click());
        self.click.metro.position_start_by(
            self.now(),
            grid.map(|g| metronome::GridOrigin {
                start: g.start,
                bpm: g.bpm,
            }),
            unit,
        );
        let interval = transport::TIMING[1] / 1000.0;
        let timer = self.timer(interval, TimerKind::MetroTick(interval))?;
        if let Some(previous) = self.click.metro_timer {
            self.timers.cancel(previous);
        }
        self.click.metro_ran(Some(timer));
        self.metro_tick()
    }
    pub(super) fn song_meter(&self) -> Option<note_core::signature::TimeSignature> {
        self.looping.as_ref().and_then(|l| l.core().meter())
    }
    pub(super) fn metro_tick(&mut self) -> Result<()> {
        let grid = self.sequencer.beat_grid();
        let until = metronome::horizon(self.now(), transport::TIMING[6]);
        while self.click.metro.running() && self.click.metro.due(until) {
            let cursor = self.click.metro.cursor();
            let running = self.loop_beat()?.is_some();
            // A playing piece's own grid, else the song's time signature.
            let song = self.song_meter().filter(|_| grid.is_none());
            if !running {
                let meter = grid.map_or(4.0, |g| g.meter);
                let accent = song.map_or_else(|| metronome::accent(cursor.beat, meter, grid.is_some()), |m| m.accented(cursor.beat));
                self.click_at(cursor.next, accent, Scope::Metronome)?;
            }
            let unit = song.map_or(1.0, |m| m.click());
            self.click
                .metro
                .advance_by(cursor.next, grid.map_or(self.click_tempo(), |g| g.bpm), unit);
        }
        Ok(())
    }
    /// The metronome's next beat (seconds) and tempo while it runs.
    pub(super) fn metronome_grid(&self) -> Option<(f64, f64)> {
        if !self.click.metro.running() {
            return None;
        }
        let bpm = self
            .sequencer
            .beat_grid()
            .map_or(self.click_tempo(), |g| g.bpm);
        Some((self.click.metro.cursor().next, bpm))
    }
    pub(super) fn click_tempo(&self) -> f64 {
        self.looping.as_ref().map_or(100.0, |s| s.tempo)
    }
    /// The loop transport's beat now, while it runs.
    pub(super) fn loop_beat(&mut self) -> Result<Option<f64>> {
        if self.looping.as_ref().is_none_or(|s| s.disposed) {
            return Ok(None);
        }
        Ok(
            match self.run_loop(looper::Command::Query(looper::Query::Beat))? {
                looper::Response::OptionalNumber(beat) => beat,
                _ => return Err("Unexpected native loop beat reply.".into()),
            },
        )
    }
    pub(super) fn collect_clicks(&mut self) -> Result<()> {
        let mut failure = None;
        while let Ok(ack) = self.port.click.reports.pop() {
            match ack {
                ClickAck::Report(route::Report::Applied { .. }) => self.click.acknowledged += 1,
                ClickAck::Report(route::Report::Retired { token, .. }) => {
                    if self.click.leases.retire(token) {
                        self.click.pending.remove(&token.slot);
                        self.click.retired += 1;
                    }
                }
                // A click that reached the renderer late was skipped and
                // counted there (`Shared::late_starts`); it retires as usual.
                ClickAck::Report(route::Report::Rejected {
                    error:
                        route::Rejection::Dsp(note_dsp::click::Error::MissedRenderDeadline),
                    ..
                }) => self.click.acknowledged += 1,
                ClickAck::Report(route::Report::Rejected { error, .. }) => {
                    self.click.acknowledged += 1;
                    failure = Some(format!("Native click render refused: {error:?}"));
                }
                ClickAck::Refused { command, error } => {
                    self.click.acknowledged += 1;
                    if !(command.operation == route::Operation::Cancel
                        && error == route::IngressError::StaleToken)
                    {
                        failure = Some(format!("Native click ingress refused: {error:?}"));
                    }
                }
                ClickAck::Report(route::Report::Started { .. }) => {}
                ClickAck::Report(route::Report::Resumed { .. }) => {
                    failure = Some("Native device click clock unexpectedly resumed.".into());
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }
}
impl click::Host for Host {
    type Error = String;
    fn apply(&mut self, effect: click::Effect) -> Result<click::Reply> {
        use click::{Effect as E, Field as F, Reply as R};
        Ok(match effect {
            E::Get(object) => R::Reference(click::HostRef(match object {
                click::Object::Settings => 1,
                click::Object::Context => 2,
                click::Object::Looper => {
                    if self.looping.is_some() {
                        3
                    } else {
                        0
                    }
                }
                click::Object::TransportGrid => {
                    if self.sequencer.beat_grid().is_some() {
                        4
                    } else {
                        0
                    }
                }
            })),
            E::Read { field, .. } => match field {
                F::Enabled => R::Boolean(self.click.enabled),
                F::Bpm => R::Number(self.click_tempo()),
                F::CountIn => R::Number(self.click.count_in as f64),
                F::CurrentTime => R::Number(self.now()),
                F::LoopBeat => self.loop_beat()?.map_or(R::Null, R::Number),
                F::GridMeter => R::Number(
                    self.sequencer
                        .beat_grid()
                        .ok_or("Native score grid disappeared.")?
                        .meter,
                ),
                F::TickAccent => return Err("No native DOM tick reference.".into()),
            },
            E::SetEnabled { on, .. } => {
                self.click.enabled = on;
                R::None
            }
            E::SetBpm { bpm, .. } => {
                if self.looping.is_some() {
                    self.change_loop_tempo(bpm)?;
                }
                R::None
            }
            E::EnsureAudio | E::Save | E::PublishEnabled(_) | E::LoopBeat { .. } => R::None,
            E::MetroStart { free } => {
                self.metro_start(free)?;
                R::None
            }
            E::MetroStop => {
                self.metro_stop()?;
                R::None
            }
            E::MetroQuiet => {
                self.metro_stop()?;
                self.cancel_clicks(None, None)?;
                R::None
            }
            E::MetroRead(field) => match field {
                click::MetroField::Running => R::Boolean(self.click.metro.running()),
                click::MetroField::Free => R::Boolean(self.click.metro.free()),
                click::MetroField::Beat => R::Number(self.click.metro.cursor().beat),
                click::MetroField::Next => R::Number(self.click.metro.cursor().next),
            },
            E::MetroAt { when, accent } => {
                self.click_at(when, accent, Scope::Loop)?;
                R::None
            }
            E::Find(_) => R::Reference(click::HostRef(0)),
            E::Capture(method) => {
                R::Reference(click::HostRef(if method == click::Method::ClampTempo {
                    5
                } else {
                    6
                }))
            }
            E::Invoke {
                call,
                args: click::Invocation::Number(value),
            } if call.0 == 5 => R::Number(transport::clamp_tempo(value)),
            E::Invoke { call, .. } if call.0 == 6 => R::None,
            E::Now => R::Number(self.wall * 1000.0),
            E::Timing(index) => R::Number(match index {
                0 => transport::TIMING[0],
                1 => self.start_lead(),
                _ => transport::TIMING[1],
            }),
            E::CaptureLoopCancel => R::Reference(click::HostRef(7)),
            _ => return Err(format!("Unexpected native click DOM effect: {effect:?}")),
        })
    }
}

#[cfg(test)]
mod tests;
