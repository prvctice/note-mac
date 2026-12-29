//! The native music owner is the only writer of Link timing. No network,
//! locking, IPC, or SDK work occurs on the device callback or browser timer.
#[cfg(target_os = "macos")]
mod audio;
#[cfg(target_os = "macos")]
mod sdk;
#[cfg(target_os = "macos")]
use rusty_link as _; // Link the pinned crate’s C library, including its audio API.

use note_core::looper::Command;
use note_native_audio::{control::Host, lifecycle::Lifecycle};
use serde_json::{json, Value};

/// Link's quantum: the song's bar in beats, from its time signature.
#[cfg(target_os = "macos")]
fn bar(host: &Host) -> f64 {
    host.loop_snapshot().map_or(4., |s| s.state.meter.unwrap_or_default().bar())
}
pub(crate) fn tempo(host: &Host) -> f64 {
    host.loop_snapshot().map_or(120., |s| s.tempo)
}

#[derive(Default)]
pub(crate) struct Link {
    #[cfg(target_os = "macos")]
    connected: Option<mac::Session>,
}

#[cfg(not(target_os = "macos"))]
impl Link {
    pub fn enabled(&self) -> bool {
        false
    }
    pub fn audio_enabled(&self) -> bool {
        false
    }
    pub fn set_audio(&mut self, _: &mut Host, enabled: bool) -> Result<(), String> {
        if enabled {
            return Err("Link Audio requires the Mac desktop app.".into());
        }
        Ok(())
    }
    pub fn settings(
        &mut self,
        host: &mut Host,
        _life: &Lifecycle,
        config: Option<(bool, bool)>,
    ) -> Result<Value, String> {
        if matches!(config, Some((true, _))) {
            return Err("Link requires the Mac desktop app.".into());
        }
        Ok(
            json!({"enabled":false,"syncStartStop":false,"peers":0,"tempo":tempo(host),"waiting":false, "audioEnabled":false, "audioSending":false, "audioFrames":0, "audioDropped":0}),
        )
    }
    pub fn local(&mut self, _: &mut Host, _: Command, _: u64) -> Result<(), String> {
        unreachable!()
    }
    pub fn local_tempo(&mut self, _: f64) {}
    pub fn pump(&mut self, _: &mut Host, _: &Lifecycle, _: bool) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use super::{
        audio::SendMix,
        sdk::{AblLink, SessionState},
    };
    use note_core::{
        looper::Phase,
        transport::{TEMPO_MAX, TEMPO_MIN},
    };
    use note_native_audio::audio_input::mono_ns;
    use std::sync::Arc;

    const POLL_US: i64 = 5_000;

    // Link keeps running even when every participant is stopped. Fold out-of-
    // range tempos by octaves and use the same ratio for the phase grid.
    fn grid(raw: f64) -> Option<(f64, f64)> {
        if !raw.is_finite() || !(1.0..=10_000.).contains(&raw) {
            return None;
        }
        let mut ratio = 1.;
        // The wire period is rounded to a whole microsecond. In particular,
        // 220 BPM comes back as 220.00022 and must not be halved.
        while raw * ratio < TEMPO_MIN - 0.001 {
            ratio *= 2.;
        }
        while raw * ratio > TEMPO_MAX + 0.001 {
            ratio /= 2.;
        }
        Some(((raw * ratio).clamp(TEMPO_MIN, TEMPO_MAX), ratio))
    }
    fn delta(beats: f64, bar: f64) -> f64 {
        (beats + bar / 2.).rem_euclid(bar) - bar / 2.
    }
    fn phase(host: &Host) -> Phase {
        host.loop_snapshot().map_or(Phase::Empty, |s| s.state.phase)
    }
    fn fresh_edge(previous: (bool, i64), event: (bool, i64), armed_at: i64, now: i64) -> bool {
        // A Stop while sync was off does not reach the SDK's client
        // state. Its first fresh Play can therefore have the same value
        // as the Play from before opt-in. Later re-timings are not edges.
        (previous.0 != event.0 || previous.1 < armed_at)
            && event.1 > armed_at
            && event.1 <= now.saturating_add(6_500_000)
    }
    fn via_clock(ns: u64, delta_us: i64) -> u64 {
        ns.saturating_add_signed(delta_us.saturating_mul(1000))
    }

    pub(super) struct Session {
        sdk: Arc<AblLink>,
        audio: Option<SendMix>,
        state: SessionState,
        peers: u64,
        sync: bool,
        // Only consume fresh transport changes. Joining or changing the
        // switch must never start a song because of an old Play message.
        transport: (bool, i64),
        armed_at: i64,
        remote_launch: bool,
        last_poll: i64,
        offset: f64,
    }
    impl Session {
        fn new(host: &Host) -> Self {
            let sdk = Arc::new(AblLink::new(tempo(host)));
            let mut state = SessionState::new();
            sdk.capture_app_session_state(&mut state);
            if let Some(beat) = host.link_playing_beat(mono_ns()) {
                state.request_beat_at_time(beat, sdk.clock_micros(), bar(host));
                sdk.commit_app_session_state(&state);
            }
            sdk.enable(true);
            Self {
                sdk,
                audio: None,
                state,
                peers: 0,
                sync: false,
                transport: (false, 0),
                armed_at: 0,
                remote_launch: false,
                last_poll: 0,
                offset: 0.,
            }
        }
        fn read(&mut self) {
            self.sdk.capture_app_session_state(&mut self.state);
        }
        fn current(&self) -> (bool, i64) {
            (self.state.is_playing(), self.state.time_for_is_playing())
        }
        fn set_sync(&mut self, on: bool) {
            if self.sync != on {
                self.sdk.enable_start_stop_sync(on);
                self.sync = on;
                self.armed_at = self.sdk.clock_micros();
                self.read();
                self.transport = self.current();
            }
        }
        fn publish(&mut self, playing: bool) {
            if !self.sync {
                return;
            }
            self.read();
            self.armed_at = self.sdk.clock_micros();
            self.state.set_is_playing(playing, self.armed_at);
            self.transport = self.current();
            self.sdk.commit_app_session_state(&self.state);
        }
        fn start(&mut self, host: &mut Host, no_earlier_than: i64) -> Result<(), String> {
            let Some((_, ratio)) = grid(self.state.tempo()) else {
                return Ok(());
            };
            let quantum = bar(host) / ratio;
            // Measure the two clock epochs together. Ask for the next bar
            // after the renderer's safe lead, never rewrite a peer's timeline.
            let now = self.sdk.clock_micros();
            let ns = mono_ns();
            let earliest = now + ((host.link_start_lead() + 0.005) * 1e6).ceil() as i64;
            let earliest = earliest.max(no_earlier_than);
            let next = (self.state.beat_at_time(earliest, quantum) / quantum).ceil() * quantum;
            let target = self.state.time_at_beat(next, quantum);
            if !(0..=6_500_000).contains(&(target - now)) {
                return Ok(());
            }
            let at = via_clock(ns, target - now);
            host.link_play(at)?;
            self.offset = host.link_playing_beat(at).unwrap_or_default();
            Ok(())
        }
        fn align(&mut self, host: &mut Host, ratio: f64) {
            if host.link_waiting() {
                return;
            }
            let now = self.sdk.clock_micros();
            if let Some(local) = host.link_playing_beat(mono_ns()) {
                let bar = bar(host);
                let shared = self.state.beat_at_time(now, bar / ratio) * ratio;
                host.link_adjust_phase(delta(shared + self.offset - local, bar));
            }
        }
    }
    impl Link {
        pub(crate) fn enabled(&self) -> bool {
            self.connected.is_some()
        }
        pub(crate) fn audio_enabled(&self) -> bool {
            self.connected.as_ref().is_some_and(|s| s.audio.is_some())
        }
        pub(crate) fn set_audio(&mut self, host: &mut Host, enabled: bool) -> Result<(), String> {
            let Some(s) = self.connected.as_mut() else {
                if enabled {
                    return Err("Turn on Link before sharing audio.".into());
                }
                return Ok(());
            };
            if enabled && s.audio.is_none() {
                let tap = host.enable_audio_tap()?;
                match SendMix::start(s.sdk.clone(), tap, bar(host)) {
                    Ok(send) => s.audio = Some(send),
                    Err(e) => {
                        host.disable_audio_tap();
                        return Err(e);
                    }
                }
            } else if !enabled && s.audio.take().is_some() {
                host.disable_audio_tap();
            }
            Ok(())
        }
        pub(crate) fn settings(
            &mut self,
            host: &mut Host,
            life: &Lifecycle,
            config: Option<(bool, bool)>,
        ) -> Result<Value, String> {
            if let Some((enable, sync)) = config {
                // Revoke sharing even if stopping a queued launch fails.
                if !enable {
                    self.set_audio(host, false)?;
                }
                // Revoking transport control also revokes an unheard remote
                // launch. Never stop a running song or cancel a local Play.
                if !(enable && sync)
                    && host.link_waiting()
                    && self.connected.as_ref().is_some_and(|s| s.remote_launch)
                {
                    life.cut_output();
                    host.loop_command(Command::Stop(String::new()))?;
                }
                if enable {
                    self.connected
                        .get_or_insert_with(|| Session::new(host))
                        .set_sync(sync);
                } else if let Some(session) = self.connected.take() {
                    host.link_adjust_phase(0.);
                    session.sdk.enable_audio(false);
                    session.sdk.enable(false);
                    // Don't join network worker threads from the music pump.
                    let _ = std::thread::Builder::new()
                        .name("note-link-close".into())
                        .spawn(move || drop(session));
                }
            }
            let c = self.connected.as_ref();
            // Read the transport and clock together. A display snapshot may
            // arrive a frame late, so it cannot measure inter-app phase.
            let mix = c.and_then(|s| s.audio.as_ref());
            let clock = c.map(|s| s.sdk.clock_micros());
            let beat = clock.and_then(|_| host.link_playing_beat(mono_ns()));
            Ok(
                json!({"enabled":c.is_some(),"syncStartStop":c.is_some_and(|s|s.sync),
                "peers":c.map_or(0,|s|s.peers),"tempo":tempo(host),"waiting":host.link_waiting(),
                "audioEnabled":mix.is_some(), "audioSending":mix.is_some_and(SendMix::sending),
                "audioFrames":mix.map_or(0,SendMix::frames), "audioDropped":mix.map_or(0,SendMix::dropped),
                "clockMicros":clock, "beat":beat}),
            )
        }
        pub(crate) fn local_tempo(&mut self, bpm: f64) {
            if let Some(s) = self.connected.as_mut() {
                s.read();
                s.state.set_tempo(bpm, s.sdk.clock_micros());
                s.sdk.commit_app_session_state(&s.state);
            }
        }
        pub(crate) fn local(
            &mut self,
            host: &mut Host,
            cmd: Command,
            at: u64,
        ) -> Result<(), String> {
            let s = self.connected.as_mut().expect("Link enabled");
            let play = matches!(cmd, Command::Play);
            let stop = matches!(cmd, Command::Stop(_));
            let before = phase(host);
            if play || stop {
                s.remote_launch = false;
                s.armed_at = s.sdk.clock_micros();
            }
            if play && before == Phase::Paused && s.sdk.num_peers() > 0 {
                s.read();
                s.start(host, 0)?;
            } else {
                host.struck(Some(at), |h| h.hand_loop(cmd))?;
                if play && phase(host) == Phase::Playing && s.sdk.num_peers() == 0 {
                    s.read();
                    s.state.request_beat_at_time(
                        host.link_playing_beat(mono_ns()).unwrap_or_default(),
                        s.sdk.clock_micros(),
                        bar(host),
                    );
                    s.sdk.commit_app_session_state(&s.state);
                    s.offset = 0.;
                }
            }
            if play && before != Phase::Playing && phase(host) == Phase::Playing {
                s.publish(true);
            }
            if stop && before == Phase::Playing && phase(host) != Phase::Playing {
                s.publish(false);
            }
            Ok(())
        }
        pub(crate) fn pump(
            &mut self,
            host: &mut Host,
            life: &Lifecycle,
            ready: bool,
        ) -> Result<(), String> {
            let Some(s) = self.connected.as_mut() else {
                return Ok(());
            };
            let now = s.sdk.clock_micros();
            if now - s.last_poll < POLL_US {
                return Ok(());
            }
            s.last_poll = now;
            let had_peers = s.peers > 0;
            s.peers = s.sdk.num_peers();
            if s.peers == 0 {
                if had_peers {
                    host.link_adjust_phase(0.);
                }
                return Ok(());
            }
            s.read();
            let previous = s.transport;
            s.transport = s.current();
            if !had_peers || !ready {
                s.armed_at = now;
            }
            if !ready {
                return Ok(());
            }
            let Some((bpm, ratio)) = grid(s.state.tempo()) else {
                return Ok(());
            };
            if (tempo(host) - bpm).abs() > 0.000_1 {
                host.set_loop_tempo(bpm)?;
            }
            // Link can move the event timestamp on a tempo change. Only a
            // fresh edge can start/stop, never a re-timed or replayed event.
            if s.sync && had_peers && fresh_edge(previous, s.transport, s.armed_at, now) {
                match (s.transport.0, phase(host)) {
                    (true, Phase::Paused) => {
                        let at = via_clock(
                            mono_ns(),
                            s.transport.1.saturating_sub(s.sdk.clock_micros()).min(0),
                        );
                        s.start(host, s.transport.1)?;
                        s.remote_launch = host.link_waiting();
                        if phase(host) == Phase::Playing {
                            life.resume_output_after(at);
                        }
                    }
                    (false, Phase::Playing) => {
                        life.cut_output();
                        host.loop_command(Command::Stop(String::new()))?;
                    }
                    _ => {} // never close a take or launch an empty document
                }
            }
            if let Some(mix) = &s.audio {
                mix.set_quantum(bar(host));
            }
            if phase(host) == Phase::Playing {
                s.align(host, ratio);
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn no_transport_replay_after_join_tempo_edit_or_local_stop() {
            assert!(!fresh_edge((false, 100), (true, 99), 100, 110));
            assert!(!fresh_edge((true, 100), (true, 105), 100, 110));
            assert!(!fresh_edge((false, 100), (true, i64::MAX), 100, 110));
            assert!(fresh_edge((false, 100), (true, 101), 100, 110));
            assert!(fresh_edge((true, 10), (true, 104), 100, 110));
            assert!(!fresh_edge((true, 104), (true, 105), 100, 110));
            assert!(fresh_edge((true, 100), (false, 105), 100, 110));
        }
        #[test]
        fn keeps_related_beats_at_the_limits() {
            assert_eq!(grid(60_000_000. / 272_727.), Some((220., 1.)));
            assert_eq!(grid(20.), Some((40., 2.)));
            assert_eq!(grid(999.), Some((124.875, 0.125)));
            assert_eq!(grid(123.45), Some((123.45, 1.)));
            for x in [0., -8., f64::NAN, f64::INFINITY] {
                assert!(grid(x).is_none());
            }
        }
        #[test]
        fn phase_crosses_bar_and_clock_epochs() {
            assert!((delta(3.999, 4.) + 0.001).abs() < 1e-9);
            assert!((delta(-7.99, 4.) - 0.01).abs() < 1e-9);
            // 7/8.
            assert!((delta(3.49, 3.5) + 0.01).abs() < 1e-9);
            assert_eq!(via_clock(50_000, -10), 40_000);
            assert_eq!(via_clock(500, -10), 0);
        }
    }
}
