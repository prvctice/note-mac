use super::*;
use crate::render::{Renderer, BLOCK};

struct Rig {
    host: Host,
    renderer: Renderer,
    audible_samples: usize,
}
impl Rig {
    fn new() -> Self {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_loop_tempo(120.0).unwrap();
        Self {
            host,
            renderer,
            audible_samples: 0,
        }
    }
    fn until(&mut self, time: f64) {
        while self.host.now() < time {
            let mut output = [0.0f32; BLOCK * 2];
            self.renderer.output(&mut output, 2, true);
            self.audible_samples += output.iter().filter(|s| **s != 0.0).count();
            self.host.pump(self.host.now()).unwrap();
            assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    fn close(mut self) {
        self.host.stop("test").unwrap();
        self.until(self.host.now() + crate::render::DRAIN_SECONDS);
        assert!(self.host.drained(), "{}", self.host.cleanup());
        assert_eq!(self.host.cleanup()["click"]["forced"], 0);
    }
}
#[test]
fn tap_tempo_uses_shared_averaging_and_reset_without_starting_sound() {
    let mut r=Rig::new();
    for (wall,bpm) in [(0.0,120.0),(0.5,120.0),(1.3,92.0),(1.8,100.0)] {
        r.host.wall=wall;r.host.click_command(click::Command::TapTempo).unwrap();
        assert_eq!(r.host.snapshot().looper.unwrap().tempo,bpm);
    }
    r.host.wall=4.301;r.host.click_command(click::Command::TapTempo).unwrap();
    assert_eq!(r.host.snapshot().looper.unwrap().tempo,100.0,"A long gap starts a new tap history");
    r.host.wall=4.801;r.host.click_command(click::Command::TapTempo).unwrap();
    assert_eq!(r.host.snapshot().looper.unwrap().tempo,120.0);
    assert_eq!(r.host.snapshot().click.state,click::ClickState::Off);
    assert_eq!(r.host.snapshot().held,0);r.close();
}
#[test]
fn disabled_click_still_counts_in_without_recording_audition_notes() {
    for bars in [1, 2] {
        let mut r = Rig::new();
        r.host.set_count_in(bars).unwrap();
        r.host.loop_command(looper::Command::Record).unwrap();
        assert!(r.host.snapshot().looper.unwrap().state.count_in);
        assert!(!r.host.snapshot().click.enabled);
        r.until(0.15);
        r.host.player_on(60, 0.8).unwrap();
        r.until(0.3);
        r.host.player_off(60).unwrap();
        let start = bars as f64 * 2.0 + 0.012;
        r.until(start - 0.1);
        assert!(r
            .host
            .snapshot()
            .looper
            .unwrap()
            .drawn_notes()
            .next()
            .is_none());
        r.until(start + 0.1);
        r.host.player_on(64, 0.8).unwrap();
        r.until(start + 0.3);
        r.host.player_off(64).unwrap();
        r.host
            .loop_command(looper::Command::Finish(String::new()))
            .unwrap();
        let view = r.host.snapshot().looper.unwrap();
        assert_eq!(view.notes.len(), 1);
        assert_eq!(view.notes[0].midi, 64.0);
        let clicks: Vec<_> = r
            .host
            .events
            .iter()
            .filter(|e| e["kind"] == "click")
            .collect();
        assert_eq!(clicks.len(), bars as usize * 4);
        for (i, event) in clicks.iter().enumerate() {
            assert!((event["when"].as_f64().unwrap() - (0.012 + i as f64 * 0.5)).abs() < 1e-8);
            assert_eq!(event["accent"], i % 4 == 0);
        }
        r.close();
    }
}
#[test]
fn clicks_monitor_only_and_stop_leaves_the_enabled_controller_armed() {
    let mut r = Rig::new();
    r.host.click_command(click::Command::Tap).unwrap();
    assert_eq!(r.host.snapshot().click.state, click::ClickState::Sounding);
    r.until(0.7);
    assert!(r.audible_samples > 100);
    assert_eq!(r.host.capture.stats()["peak"], 0.0);
    assert_eq!(r.host.snapshot().held, 0);
    assert!(r.host.snapshot().lit_notes.is_empty());
    r.host.click_command(click::Command::Stop).unwrap();
    assert_eq!(r.host.snapshot().click.state, click::ClickState::Armed);
    let before = r.audible_samples;
    r.until(1.2);
    assert_eq!(r.audible_samples, before);
    r.host.click_command(click::Command::Tap).unwrap();
    assert_eq!(r.host.snapshot().click.state, click::ClickState::Sounding);
    r.host.click_command(click::Command::Tap).unwrap();
    assert_eq!(r.host.snapshot().click.state, click::ClickState::Off);
    r.close();
}
#[test]
fn loop_takes_over_free_clock_and_cancellation_keeps_the_player_voice() {
    let mut r = Rig::new();
    r.host.click_command(click::Command::Tap).unwrap();
    assert!(r.host.click.metro.free());
    r.host.set_count_in(1).unwrap();
    r.host.loop_command(looper::Command::Record).unwrap();
    assert!(!r.host.click.metro.running());
    assert!(r
        .host
        .click
        .pending
        .values()
        .filter(|p| p.scope == Scope::Metronome)
        .all(|p| p.cancelled));
    r.until(0.15);
    r.host.player_on(67, 0.7).unwrap();
    r.host
        .loop_command(looper::Command::Stop(String::new()))
        .unwrap();
    assert_eq!(r.host.snapshot().click.state, click::ClickState::Armed);
    assert_eq!(r.host.snapshot().held, 1);
    assert!(r
        .host
        .click
        .pending
        .values()
        .filter(|p| p.scope == Scope::Loop && p.at >= r.host.now())
        .all(|p| p.cancelled));
    r.host.player_off(67).unwrap();
    r.close();
}

#[test]
fn delayed_cancel_after_render_retirement_is_acknowledged_without_a_fault() {
    let mut r = Rig::new();
    r.host.click_command(click::Command::Tap).unwrap();
    let mut output = [0.0f32; BLOCK * 2];
    for _ in 0..30 {
        r.renderer.output(&mut output, 2, false);
    }
    assert_eq!(r.host.click.leases.active(), 1);
    assert_eq!(r.host.port.shared.click_active.load(Ordering::Acquire), 0);
    r.host.click_command(click::Command::Set(false)).unwrap();
    r.renderer.output(&mut output, 2, false);
    r.host.collect().unwrap();
    assert_eq!(r.host.port.shared.fault.load(Ordering::Acquire), 0);
    assert!(r.host.click.drained());
    r.close();
}

#[test]
fn dropped_device_forces_owned_clicks_and_closed_host_cannot_restart() {
    let mut r = Rig::new();
    r.host.click_command(click::Command::Tap).unwrap();
    drop(r.renderer);
    r.host.stop("device-lost").unwrap();
    assert!(!r.host.drained());
    r.host.after_device_drop().unwrap();
    assert_eq!(r.host.cleanup()["click"]["forced"], 1);
    assert_eq!(r.host.cleanup()["click"]["leases"], 0);
    assert!(r.host.click_command(click::Command::Tap).is_err());
    assert!(r.host.set_count_in(1).is_err());
}
/// native-audio #20: the device's drop clears every host timer; the
/// metronome's timer and its running flag go with them, together.
#[test]
fn a_device_drop_stops_the_metronome_with_its_timer() {
    let mut click = super::ClickHost::new();
    click.metro_ran(Some(7));
    assert!(click.metro.running());
    click.after_device_drop();
    assert!(!click.metro.running());
    assert_eq!(click.metro_timer, None);
}
