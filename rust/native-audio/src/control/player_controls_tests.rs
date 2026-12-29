//! The pad and knobs through the real host and renderer on a simulated
//! clock (nothing reaches a device): every player control of every suite
//! instrument changes what is heard; they live per track and per
//! instrument, save with the song, and an old song opens on the suite.
use super::*;
use crate::render::{Renderer, BLOCK};
use note_core::looper;

const RATE: u32 = 48000;

#[test]
fn wheel_take_records_both_wheels_and_replays_without_the_device() {
    use looper::Command;
    let mut r = Rig::new(&["note-synth"]);
    r.host.select_instrument(Choice::Custom("note-synth".into())).unwrap();
    r.host.set_loop_tempo(120.).unwrap();
    let mut midi = crate::control::MidiPlayer::default();
    midi.set_minilab(true);
    r.until(0.25);
    // The wheel lifts pad Y from the player's own setting toward the top.
    let base = r.host.track_player_controls(0).unwrap().into_iter().find(|c| c.name == "pad_y").unwrap().value;
    let step = |v: f64| (v * 127.).round() as u8;
    let lifted = |wheel: f64| step(base + (1. - base) * wheel / 127.);
    r.host.loop_command(Command::Record).unwrap();
    midi.packet(&mut r.host, &[0x90, 48, 98, 55, 88, 60, 79]).unwrap();
    r.until(0.5);
    midi.packet(&mut r.host, &[0xe0, 127, 127, 0xb0, 1, 127]).unwrap();
    r.until(0.75);
    midi.packet(&mut r.host, &[0xe0, 0, 0, 0xb0, 1, 40]).unwrap();
    r.until(1.);
    midi.packet(&mut r.host, &[0xe0, 0, 64, 0xb0, 1, 0]).unwrap();
    r.until(1.25);
    midi.packet(&mut r.host, &[0x80, 48, 0, 55, 0, 60, 0]).unwrap();
    r.host.loop_command(Command::Stop(String::new())).unwrap();
    midi.release(&mut r.host).unwrap();
    let view = r.host.snapshot().looper.unwrap();
    let smf = crate::bounce::song_midi(&view, r.host.instruments(), "Both wheels").unwrap();
    for packet in [[0xe0, 127, 127], [0xe0, 0, 0], [0xe0, 0, 64], [0xb0, 1, 127], [0xb0, 1, lifted(40.)], [0xb0, 1, step(base)]] {
        assert!(smf.windows(3).any(|w| w == packet), "Missing {packet:?}");
    }
    let doc = view.document.as_ref().as_ref().unwrap();
    let bytes = serde_json::to_vec(doc).unwrap();
    let take: looper::Document = serde_json::from_slice(&bytes).unwrap();
    let points = &take.layers[0].wheels;
    assert_eq!(take.layers[0].notes.len(), 3);
    assert_eq!(points.iter().map(|p| p.bend).collect::<Vec<_>>(), [8192, 16383, 0, 8192]);
    assert_eq!(points[1].pad_y, Some(127));
    assert_eq!(points[2].pad_y, Some(lifted(40.)));
    assert_eq!(points[3].pad_y, Some(step(base)), "at rest, the setting");
    assert!((points[1].beat - 0.5).abs() < 0.02, "{points:?}");
    r.host.loop_command(Command::Undo).unwrap();
    assert!(r.host.snapshot().looper.unwrap().notes.is_empty());
    r.host.loop_command(Command::Redo).unwrap();
    let again = r.host.snapshot().looper.unwrap();
    assert_eq!(&again.document.as_ref().as_ref().unwrap().layers[0].wheels, points);
    let mut fresh = Rig::new(&["note-synth"]);
    fresh.host.set_loop_tempo(120.).unwrap();
    fresh.host.loop_command(Command::Load(take, String::new())).unwrap();
    fresh.host.loop_command(Command::Play).unwrap();
    let start = fresh.host.now() + note_core::transport::TIMING[2];
    fresh.until(start + 0.35);
    assert_eq!(fresh.host.wheels[0].unwrap().bend, 16383);
    assert_eq!(fresh.host.wheels[0].unwrap().pad_y, Some(127));
    assert!(fresh.host.wheels[1].is_none());
    fresh.until(start + 0.6);
    assert_eq!(fresh.host.wheels[0].unwrap().bend, 0);
    fresh.until(start + 0.85);
    assert_eq!(fresh.host.wheels[0].unwrap().bend, 8192);
    fresh.host.loop_command(Command::Stop(String::new())).unwrap();
    fresh.until(start + 0.95);
    assert!(fresh.host.wheels[0].is_none());
    fresh.host.loop_command(Command::Locate(1.1)).unwrap();
    fresh.host.loop_command(Command::Play).unwrap();
    fresh.until(fresh.host.now() + note_core::transport::TIMING[2] + 0.03);
    assert_eq!(fresh.host.wheels[0].unwrap().bend, 0);
    fresh.host.loop_command(Command::Stop(String::new())).unwrap();
}

#[test]
fn aftertouch_is_recorded_as_the_pad_height_it_reached() {
    use looper::Command;
    let mut r = Rig::new(&["note-synth"]);
    r.host.select_instrument(Choice::Custom("note-synth".into())).unwrap();
    r.host.set_loop_tempo(120.).unwrap();
    let base = r.host.track_player_controls(0).unwrap().into_iter().find(|c| c.name == "pad_y").unwrap().value;
    let step = |v: f64| (v * 127.).round() as u8;
    let mut midi = crate::control::MidiPlayer::default();
    r.until(0.25);
    r.host.loop_command(Command::Record).unwrap();
    midi.packet(&mut r.host, &[0x90, 48, 98]).unwrap();
    r.until(0.5);
    midi.packet(&mut r.host, &[0xd0, 127]).unwrap();
    r.until(0.75);
    midi.packet(&mut r.host, &[0xd0, 0]).unwrap();
    r.until(1.);
    midi.packet(&mut r.host, &[0x80, 48, 0]).unwrap();
    r.host.loop_command(Command::Stop(String::new())).unwrap();
    let view = r.host.snapshot().looper.unwrap();
    let points = &view.document.as_ref().as_ref().unwrap().layers[0].wheels;
    assert_eq!(
        points.iter().map(|p| p.pad_y).collect::<Vec<_>>(),
        [Some(step(base)), Some(step(base + (1. - base) * 0.5)), Some(step(base))]
    );
}

struct Rig {
    host: Host,
    renderer: Renderer,
}
impl Rig {
    /// Install the full catalog as parked definitions, like the desktop library.
    /// Small test sets can bind all their plans before the first pull.
    fn new(ids: &[&str]) -> Self {
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, Some(30.0)).unwrap();
        host.set_sound(SoundSettings {
            reverb: 0.0,
            ..host.snapshot().sound
        })
        .unwrap();
        let mut rig = Self { host, renderer };
        for id in ids {
            let json = note_instrument::suite(id).unwrap();
            if ids.len() > note_instrument::live::SLOTS {
                let mut prepared = crate::library::load_bundled(id, json, RATE).unwrap();
                prepared.parked = true;
                rig.host.put_library(prepared).unwrap();
            } else {
                rig.host.put_instrument(id, json).unwrap();
            }
        }
        rig.until(0.05);
        rig
    }
    fn until(&mut self, time: f64) {
        while self.host.now() < time {
            let mut output = [0.0f32; BLOCK * 2];
            // Rendered into this buffer only: nothing plays aloud.
            self.renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now()).unwrap();
            assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    fn mono(&self, from: f64, to: f64) -> Vec<f64> {
        let frames = self.host.capture.frames();
        let (a, b) = (
            (from * f64::from(RATE)) as usize,
            (to * f64::from(RATE)) as usize,
        );
        frames[a..b.min(frames.len())]
            .iter()
            .map(|f| f64::from(f[0] + f[1]) * 0.5)
            .collect()
    }
    fn controls(&mut self, track: usize, values: &[(&str, f64)]) -> Result<()> {
        self.host
            .sound(sound::SoundAction::Controls {
                target: sound::SoundTarget::Track(track),
                values: values.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect(),
            })
            .map(|_| ())
    }
}

/// A short note held into the measured one, then the measured one, of suite instrument `id` on a fresh host (so modulators start
/// in the same phase), its controls set first and given time to glide.
fn render(id: &str, values: &[(&str, f64)]) -> Vec<f64> {
    let mut r = Rig::new(&[id]);
    r.host
        .select_instrument(Choice::Custom(id.to_owned()))
        .unwrap();
    if !values.is_empty() {
        r.controls(0, values).unwrap();
    }
    r.until(0.4);
    // A note before it, still held when the measured one starts: what
    // follows from a held note (the Analog synth's legato glide) is heard
    // on the measured one.
    let lead = r.host.now();
    r.host.player_on(50, 0.8).unwrap();
    r.until(lead + 0.2);
    let start = r.host.now();
    r.host.player_on(57, 0.8).unwrap();
    r.until(start + 0.05);
    r.host.player_off(50).unwrap();
    r.until(start + 0.7);
    r.host.player_off(57).unwrap();
    r.until(start + 1.3);
    let out = r.mono(start, start + 1.3);
    r.host.stop("test").unwrap();
    out
}
/// A held chord followed by fresh hits during a knob drag on the second track.
/// Compare the same part at rest so the room, previous releases and velocity match.
#[test]
fn piano_tape_preserves_chords_during_a_turn_and_on_return() {
    fn play(notes: &[u8], velocity: f64, room: bool, turn: bool) -> Vec<f64> {
        let mut r = Rig::new(&["note-phase-77", "note-piano"]);
        r.host.select_instrument(Choice::Custom("note-phase-77".into())).unwrap();
        r.host.loop_command(looper::Command::Arm(1.0)).unwrap();
        r.host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
        if room {
            r.controls(1, &[("pad_x", 0.287), ("pad_y", 0.888)]).unwrap();
        }
        r.until(0.5);
        let mut levels = Vec::new();
        let mut from = 0.4;
        for setting in [0.4, 0.4, 0.7, 0.89, 0.89, 1.0, 1.0, 0.4, 0.4] {
            let to = if turn { setting } else { 0.4 };
            let at = r.host.now();
            for &m in notes {
                r.host.player_on_normalized(m, velocity).unwrap();
            }
            for i in 1..=24 {
                r.until(at + f64::from(i) * 0.014);
                if to != from {
                    r.controls(1, &[("k3", from + (to - from) * f64::from(i) / 24.0)]).unwrap();
                }
            }
            r.until(at + 0.6);
            for &m in notes {
                r.host.player_off(m).unwrap();
            }
            r.until(at + 0.9);
            // Stereo power through the body of each chord, excluding the initial hammer transient.
            let sample = |offset: f64| ((at + offset) * f64::from(RATE)) as usize;
            let frames = &r.host.capture.frames()[sample(0.15)..sample(0.32)];
            let power: f64 = frames.iter().flatten().map(|x| f64::from(*x).powi(2)).sum();
            levels.push(10.0 * (power / (2 * frames.len()) as f64).log10());
            from = to;
        }
        r.host.stop("test").unwrap();
        levels
    }

    let notes = [60, 64, 55, 48, 72, 76];
    for (n, velocity, room) in [(6, 1.0, false), (4, 0.72, true), (1, 0.32, false)] {
        let flat = play(&notes[..n], velocity, room, false);
        let tape = play(&notes[..n], velocity, room, true);
        for (hit, (a, b)) in flat.iter().zip(&tape).enumerate() {
            let delta = b - a;
            eprintln!("{n} keys hit {hit}: Tape {delta:.2} dB");
            assert!(a.is_finite() && delta.abs() < 2.0, "{n} keys hit {hit}: {delta} dB");
        }
    }
}

/// How far apart two renders are, relative to their energy.
fn distance(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let diff: f64 = (0..n).map(|i| (a[i] - b[i]).powi(2)).sum();
    let energy: f64 = (0..n).map(|i| a[i] * a[i] + b[i] * b[i]).sum();
    diff / energy.max(1e-12)
}

#[test]
fn every_pad_axis_and_knob_of_the_suite_changes_the_render() {
    for id in [
        "note-overtone",
        "note-piano",
        "note-electric-piano",
        "note-organ",
        "note-clav",
        "note-bells",
        "note-waves",
        "note-bass",
        "note-synth",
        "note-strings",
        "note-star-saw",
    ] {
        let base = render(id, &[]);
        assert!(base.iter().any(|v| v.abs() > 1e-3), "{id} sounds");
        let again = render(id, &[]);
        let noise = distance(&base, &again);
        // One note alone never glides: that knob has its own tests.
        for name in &note_instrument::CONTROL_NAMES[..5] {
            let low = render(id, &[(name, 0.0)]);
            let high = render(id, &[(name, 1.0)]);
            let d = distance(&low, &high);
            assert!(
                d > (20.0 * noise).max(1e-4),
                "{id} {name}: 0 against 1 differ by {d:.2e} (run to run {noise:.2e})"
            );
        }
    }
}

/// One note of `id` held 1.6 s from 0.4 s, `name` at `from`, moved to `to`
/// at `move_at` s into the note (or not, `None`).
fn held(id: &str, name: &str, key: u8, from: f64, to: f64, move_at: Option<f64>) -> Vec<f64> {
    let mut r = Rig::new(&[id]);
    r.host
        .select_instrument(Choice::Custom(id.to_owned()))
        .unwrap();
    r.controls(0, &[(name, from)]).unwrap();
    r.until(0.4);
    let start = r.host.now();
    r.host.player_on(key, 0.8).unwrap();
    if let Some(at) = move_at {
        r.until(start + at);
        r.controls(0, &[(name, to)]).unwrap();
    }
    r.until(start + 1.6);
    r.host.player_off(key).unwrap();
    r.until(start + 1.8);
    let out = r.mono(start, start + 1.6);
    r.host.stop("test").unwrap();
    out
}

/// Live voice fields through the host: a held Analog synth note follows
/// Dark to bright and a held Strings note follows Light to heavy bow
/// (the renders part after the move and not before it), and a control
/// moved while nothing is held plays the next note as if it had been set
/// there (as before live fields).
#[test]
fn a_held_note_follows_its_tracks_pad() {
    for (id, name, key) in [
        ("note-synth", "pad_x", 48u8),
        ("note-strings", "pad_y", 55u8),
    ] {
        let still = held(id, name, key, 0.1, 0.1, None);
        let moved = held(id, name, key, 0.1, 0.9, Some(0.6));
        let again = held(id, name, key, 0.1, 0.1, None);
        let noise = distance(&still, &again);
        let n = RATE as usize;
        let before = distance(&still[..n / 2], &moved[..n / 2]);
        let after = distance(&still[n..], &moved[n..]);
        assert!(
            before <= (4.0 * noise).max(1e-9),
            "{id} {name}: parted before the move ({before:.2e}, run to run {noise:.2e})"
        );
        assert!(
            after > (100.0 * noise).max(1e-3),
            "{id} {name}: the held note did not follow ({after:.2e})"
        );
        // Moved with nothing held: the next note is the note played there.
        let there = render(id, &[(name, 0.9)]);
        let mut r = Rig::new(&[id]);
        r.host
            .select_instrument(Choice::Custom(id.to_owned()))
            .unwrap();
        r.controls(0, &[(name, 0.1)]).unwrap();
        r.until(0.2);
        r.controls(0, &[(name, 0.9)]).unwrap();
        r.until(0.4);
        let lead = r.host.now();
        r.host.player_on(50, 0.8).unwrap();
        r.until(lead + 0.2);
        let start = r.host.now();
        r.host.player_on(57, 0.8).unwrap();
        r.until(start + 0.05);
        r.host.player_off(50).unwrap();
        r.until(start + 0.7);
        r.host.player_off(57).unwrap();
        r.until(start + 1.3);
        let later = r.mono(start, start + 1.3);
        r.host.stop("test").unwrap();
        let d = distance(&there, &later);
        assert!(
            d <= (20.0 * noise).max(1e-4),
            "{id} {name}: moved before the note {d:.2e}"
        );
    }
}

/// Mono and legato on a synth's Glide: at 0 a note played over a
/// held one sounds beside it (both keys heard); above 0 it takes the held
/// voice over (the old key gone, the new one heard), the voice sounding on
/// while either key is held; and turning Glide up while a chord rings does
/// not cut it.
#[test]
fn glide_makes_the_synth_one_note_at_a_time() {
    glide_plays_one_note("note-synth", "k2");
}
#[test]
fn glide_makes_star_saw_one_note_at_a_time() {
    glide_plays_one_note("note-star-saw", "glide");
}
#[test]
fn glide_makes_parlor_poly_one_note_at_a_time() {
    glide_plays_one_note("note-parlor-poly", "glide");
}
#[test]
fn glide_makes_waves_one_note_at_a_time() {
    glide_plays_one_note("note-waves", "glide");
}
fn glide_plays_one_note(id: &str, knob: &str) {
    let c3 = 130.8128;
    let level = |x: &[f64], f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let ph = std::f64::consts::TAU * f * i as f64 / f64::from(RATE);
            re += v * ph.cos();
            im += v * ph.sin();
        }
        20.0 * (re.hypot(im) / x.len() as f64 + 1e-12).log10()
    };
    let play = |glide: f64| {
        let mut r = Rig::new(&[id]);
        r.host
            .select_instrument(Choice::Custom(id.into()))
            .unwrap();
        r.controls(0, &[(knob, glide), ("pad_y", 1.0)]).unwrap();
        r.until(0.4);
        let start = r.host.now();
        r.host.player_on(48, 0.8).unwrap();
        r.until(start + 0.5);
        r.host.player_on(60, 0.8).unwrap();
        r.until(start + 1.0);
        // The first key up: a mono voice plays on (the second key holds it).
        r.host.player_off(48).unwrap();
        r.until(start + 1.5);
        let out = r.mono(start, start + 1.5);
        r.host.player_off(60).unwrap();
        r.until(start + 2.0);
        r.host.stop("test").unwrap();
        out
    };
    let n = RATE as usize;
    let (poly, mono) = (play(0.0), play(1.0));
    let window =
        |x: &[f64], a: f64| x[(a * n as f64) as usize..((a + 0.3) * n as f64) as usize].to_vec();
    // Both keys held, 0.7-1.0 s.
    let (p3, p4) = (
        level(&window(&poly, 0.7), c3),
        level(&window(&poly, 0.7), 2.0 * c3),
    );
    let (m3, m4) = (
        level(&window(&mono, 0.7), c3),
        level(&window(&mono, 0.7), 2.0 * c3),
    );
    assert!(
        m3 < p3 - 15.0,
        "{id}: C3 with both held: mono {m3:.1} dB, poly {p3:.1}"
    );
    assert!(m4 > -60.0, "{id}: mono plays C4: {m4:.1} dB");
    assert!(p4 > -60.0, "{id}: poly plays C4: {p4:.1} dB");
    // After the first key up, the mono voice still sounds its new key.
    let after = level(&window(&mono, 1.15), 2.0 * c3);
    assert!(
        after > m4 - 6.0,
        "{id}: after the first key up: {after:.1} dB against {m4:.1}"
    );
    // Turning Glide up while a chord rings does not cut it.
    let mut r = Rig::new(&[id]);
    r.host
        .select_instrument(Choice::Custom(id.into()))
        .unwrap();
    r.controls(0, &[(knob, 0.0), ("pad_y", 1.0)]).unwrap();
    r.until(0.4);
    let start = r.host.now();
    for key in [48u8, 52, 55] {
        r.host.player_on(key, 0.8).unwrap();
    }
    r.until(start + 0.6);
    r.controls(0, &[(knob, 1.0)]).unwrap();
    r.until(start + 1.2);
    let chord = r.mono(start, start + 1.2);
    for key in [48u8, 52, 55] {
        r.host.player_off(key).unwrap();
    }
    r.host.stop("test").unwrap();
    let rms = |a: f64| {
        let s = &chord[(a * n as f64) as usize..((a + 0.1) * n as f64) as usize];
        10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64).log10()
    };
    assert!(
        (rms(0.9) - rms(0.45)).abs() < 3.0,
        "{id}: the chord across the switch: {:.1} then {:.1} dB",
        rms(0.45),
        rms(0.9)
    );
}

/// Mono plays the most recent key still down: hold C3, add E3, let E3 go,
/// and C3 sounds again from the same voice (no new attack: the level
/// never drops as a released note's would and rises as a new one's);
/// the reverse order (let C3 go first) keeps E3; the voice ends with the
/// last key.
#[test]
fn mono_returns_to_the_key_still_held() {
    let c3 = 130.8128;
    let e3 = 164.8138;
    let level = |x: &[f64], f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let ph = std::f64::consts::TAU * f * i as f64 / f64::from(RATE);
            re += v * ph.cos();
            im += v * ph.sin();
        }
        20.0 * (re.hypot(im) / x.len() as f64 + 1e-12).log10()
    };
    // A key's first four harmonics together (the pulse's width wanders
    // with the oscillators' drift, so a single harmonic can dip).
    let level = |x: &[f64], f: f64| {
        let p: f64 = (1..=4)
            .map(|k| 10f64.powf(level(x, k as f64 * f) / 10.0))
            .sum();
        10.0 * p.log10()
    };
    let n = RATE as usize;
    let play = |first_up: u8| {
        let mut r = Rig::new(&["note-synth"]);
        r.host
            .select_instrument(Choice::Custom("note-synth".into()))
            .unwrap();
        r.controls(0, &[("k2", 0.3), ("pad_y", 1.0)]).unwrap();
        r.until(0.4);
        let start = r.host.now();
        r.host.player_on(48, 0.8).unwrap();
        r.until(start + 0.5);
        r.host.player_on(52, 0.8).unwrap();
        r.until(start + 1.0);
        r.host.player_off(first_up).unwrap();
        r.until(start + 1.6);
        let other = if first_up == 52 { 48 } else { 52 };
        r.host.player_off(other).unwrap();
        r.until(start + 2.4);
        let out = r.mono(start, start + 2.4);
        r.host.stop("test").unwrap();
        out
    };
    let at =
        |x: &[f64], a: f64| x[(a * n as f64) as usize..((a + 0.25) * n as f64) as usize].to_vec();
    let rms = |x: &[f64], a: f64| {
        let s = &x[(a * n as f64) as usize..((a + 0.02) * n as f64) as usize];
        10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64 + 1e-20).log10()
    };
    // E3 up first: back to C3.
    let back = play(52);
    let (c3_before, c3_back) = (level(&at(&back, 0.7), c3), level(&at(&back, 1.3), c3));
    let c4_back = level(&at(&back, 1.3), e3);
    assert!(
        c3_back > c3_before + 15.0,
        "C3 after E3 is let go: {c3_back:.1} dB (under E3 {c3_before:.1})"
    );
    assert!(
        c3_back > c4_back + 15.0,
        "C3 {c3_back:.1} dB against E3 {c4_back:.1} after the return"
    );
    // No new attack: the level through the return (1.0-1.3 s, 20 ms frames)
    // never falls more than 6 dB under the held note's.
    let held = rms(&back, 0.9);
    let worst = (0..15)
        .map(|i| rms(&back, 1.0 + i as f64 * 0.02))
        .fold(f64::MAX, f64::min);
    assert!(
        worst > held - 6.0,
        "through the return: {worst:.1} dB against {held:.1}"
    );
    // And it ends with the last key.
    assert!(
        rms(&back, 2.3) < held - 40.0,
        "after both keys: {:.1} dB",
        rms(&back, 2.3)
    );
    // C3 up first: E3 plays on.
    let on = play(48);
    let (c4_on, c3_on) = (level(&at(&on, 1.3), e3), level(&at(&on, 1.3), c3));
    assert!(
        c4_on > c3_on + 15.0,
        "E3 after C3 is let go: {c4_on:.1} dB, C3 {c3_on:.1}"
    );
}

#[test]
fn empty_tuning_survives_a_header_switch_and_one_more_knob_move() {
    let mut r = Rig::new(&["note-piano", "note-bells"]);
    let piano = Choice::Custom("note-piano".into());
    let bells = Choice::Custom("note-bells".into());
    r.host.select_instrument(piano.clone()).unwrap();
    r.controls(0, &[("pad_x", 0.13), ("pad_y", 0.81), ("k1", 0.22)]).unwrap();
    let mut tuned = r.host.track_player_controls(0).unwrap();
    r.host.select_instrument(bells.clone()).unwrap();
    r.controls(0, &[("pad_x", 0.91)]).unwrap();
    let struck = r.host.track_player_controls(0).unwrap();
    r.until(0.4);

    // The armed header and the Sound panel must play the same tuning.
    r.host.set_track_instrument(0, piano.clone()).unwrap();
    r.host.settle_selection().unwrap();
    assert_eq!(r.host.selected_choice(), piano);
    let header = r.host.track_player_controls(0).unwrap();
    r.controls(0, &[("k2", 0.37)]).unwrap();
    let positions = r.host.empty_positions().cloned().collect::<Vec<_>>();
    let saved = positions.iter().find(|c| c.instrument == piano.id()).unwrap();
    assert_eq!(saved.values.len(), 4, "a single knob replaced the rest of the tuning: {saved:?}");
    assert_eq!(header, tuned);
    tuned.iter_mut().find(|c| c.name == "k2").unwrap().value = 0.37;
    r.host.select_instrument(bells).unwrap();
    assert_eq!(r.host.track_player_controls(0).unwrap(), struck);
    assert!(r.host.loop_snapshot().unwrap().document.is_none());
    r.host.stop("test").unwrap();

    let mut reopened = Rig::new(&["note-piano"]);
    reopened.host.restore_empty_positions(positions.into_iter(), None);
    reopened.host.select_instrument(piano).unwrap();
    assert_eq!(reopened.host.track_player_controls(0).unwrap(), tuned);
    reopened.host.stop("test").unwrap();
}

#[test]
fn empty_tuning_follows_a_new_track_even_with_the_same_instrument() {
    let mut r = Rig::new(&["note-overtone"]);
    r.host.select_instrument(Choice::Custom("note-overtone".into())).unwrap();
    r.controls(0, &[("pad_x", 0.17), ("k3", 0.94)]).unwrap();
    let first = r.host.track_player_controls(0).unwrap();
    r.host.loop_command(looper::Command::AddTrack).unwrap();
    r.host.loop_command(looper::Command::Arm(1.0)).unwrap();
    r.host.settle_selection().unwrap();
    assert_eq!(r.host.track_player_controls(1).unwrap(), first);
    r.controls(1, &[("pad_x", 0.74)]).unwrap();
    let second = r.host.track_player_controls(1).unwrap();
    r.until(0.4);
    assert_ne!(first, second);
    for (track, own) in [(0, first), (1, second)] {
        r.host.loop_command(looper::Command::Arm(track as f64)).unwrap();
        r.host.settle_selection().unwrap();
        assert_eq!(r.host.track_player_controls(track).unwrap(), own);
    }
    assert!(r.host.loop_snapshot().unwrap().document.is_none());
    r.host.stop("test").unwrap();
}

#[test]
fn empty_tuning_reaches_an_unarmed_header_without_moving_the_player() {
    let mut r = Rig::new(&["note-bells", "note-clav"]);
    let bells = Choice::Custom("note-bells".into());
    let clav = Choice::Custom("note-clav".into());
    r.host.select_instrument(bells.clone()).unwrap();
    r.controls(0, &[("pad_x", 0.89), ("k1", 0.13)]).unwrap();
    let tuned = r.host.track_player_controls(0).unwrap();
    r.host.select_instrument(clav.clone()).unwrap();
    r.controls(0, &[("pad_x", 0.28)]).unwrap();
    let own = r.host.track_player_controls(0).unwrap();
    r.host.loop_command(looper::Command::AddTrack).unwrap();
    r.host.set_track_instrument(1, bells.clone()).unwrap();
    r.host.settle_selection().unwrap();
    assert_eq!(r.host.selected_choice(), clav);
    assert_eq!(r.host.track_player_controls(0).unwrap(), own);
    assert_eq!(r.host.track_player_controls(1).unwrap(), tuned);
    r.host.loop_command(looper::Command::Arm(1.0)).unwrap();
    r.host.settle_selection().unwrap();
    assert_eq!(r.host.selected_choice(), bells);
    assert_eq!(r.host.track_player_controls(1).unwrap(), tuned);
    r.host.stop("test").unwrap();
}

#[test]
fn empty_tuning_never_seeds_an_active_pass_or_a_recorded_song() {
    use note_core::loop_format::{SongSound, TrackControls};
    let mut r = Rig::new(&["note-bells", "note-piano"]);
    let bells = Choice::Custom("note-bells".into());
    let piano = Choice::Custom("note-piano".into());
    r.host.select_instrument(bells.clone()).unwrap();
    r.controls(0, &[("pad_x", 0.88)]).unwrap();
    r.host.select_instrument(piano.clone()).unwrap();
    r.controls(0, &[("k1", 0.19)]).unwrap();
    r.until(0.4);
    let saved = r.host.empty_positions().cloned().collect::<Vec<_>>();

    r.host.loop_command(looper::Command::Record).unwrap();
    assert!(r.host.loop_snapshot().unwrap().state.phase.in_pass());
    r.host.set_track_instrument(0, bells.clone()).unwrap();
    r.host.settle_selection().unwrap();
    assert!(r.host.track_player_controls(0).unwrap().iter().all(|c| c.value == c.default));
    r.controls(0, &[("pad_x", 0.55)]).unwrap();
    r.host.loop_command(looper::Command::Stop(String::new())).unwrap();

    let mut song = felt_song();
    song.version = 3;
    song.instruments = vec![Some("note-piano".into()), Some("note-bells".into())];
    let mut sound = SongSound::default();
    sound.tracks.resize(2, Default::default());
    sound.tracks[0].controls = Some(TrackControls {
        instrument: piano.id().into(),
        values: [("pad_x".into(), 0.62)].into_iter().collect(),
    });
    song.sound = Some(Box::new(sound));
    assert!(matches!(
        r.host.loop_command(looper::Command::Load(song, String::new())).unwrap(),
        looper::Response::Bool(true)
    ));
    let track = |r: &Rig| {
        r.host.loop_snapshot().unwrap().document.as_ref().as_ref().unwrap()
            .sound.as_ref().unwrap().tracks[0].controls.clone().unwrap()
    };
    assert_eq!(track(&r).values["pad_x"], 0.62);
    r.until(0.8);
    assert_eq!(track(&r).values["pad_x"], 0.62);
    assert_eq!(r.host.sound_snapshot().song.tracks[0].controls.as_ref(), Some(&track(&r)));
    r.host.select_instrument(piano).unwrap();
    let own = r.host.track_player_controls(0).unwrap();
    assert_eq!(own[0].value, 0.62);
    assert!(own[1..].iter().all(|c| c.value == c.default));
    r.host.loop_command(looper::Command::Arm(1.0)).unwrap();
    r.host.settle_selection().unwrap();
    r.host.set_track_instrument(1, bells).unwrap();
    assert!(r.host.track_player_controls(1).unwrap().iter().all(|c| c.value == c.default));
    r.controls(1, &[("pad_y", 0.72)]).unwrap();
    assert_eq!(r.host.empty_positions().cloned().collect::<Vec<_>>(), saved);
    r.host.stop("test").unwrap();
}

#[test]
fn controls_live_per_track_and_instrument_and_save_with_the_song() {
    let mut r = Rig::new(&["note-bells", "note-clav"]);
    r.host
        .select_instrument(Choice::Custom("note-bells".into()))
        .unwrap();
    let shown = r.host.track_player_controls(0).unwrap();
    let names: Vec<&str> = shown.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, note_instrument::CONTROL_NAMES[..5]);
    assert_eq!(shown[0].poles.as_ref().unwrap()[0], "struck");
    assert_eq!(shown[0].value, shown[0].default);
    r.controls(0, &[("pad_x", 0.9), ("k3", 0.1)]).unwrap();
    let moved = r.host.track_player_controls(0).unwrap();
    assert_eq!((moved[0].value, moved[4].value), (0.9, 0.1));
    // Clamped, and only the instrument's own names.
    r.controls(0, &[("pad_y", 7.0)]).unwrap();
    assert_eq!(r.host.track_player_controls(0).unwrap()[1].value, 1.0);
    assert!(r.controls(0, &[("tone", 0.5)]).is_err());
    // The song keeps them, for the instrument they were set on.
    r.until(r.host.now() + 0.4);
    let stored = r.host.sound_snapshot().song.tracks[0]
        .controls
        .clone()
        .unwrap();
    assert_eq!(stored.instrument, "note-bells");
    assert_eq!(stored.values["pad_x"], 0.9);
    // Another instrument starts at its resting position; Bells comes back
    // where it was.
    r.host
        .select_instrument(Choice::Custom("note-clav".into()))
        .unwrap();
    let clav = r.host.track_player_controls(0).unwrap();
    assert!(clav.iter().all(|c| c.value == c.default));
    r.host
        .select_instrument(Choice::Custom("note-bells".into()))
        .unwrap();
    assert_eq!(r.host.track_player_controls(0).unwrap()[0].value, 0.9);
    // A built-in has none (the square moves its fields instead).
    r.host.select_instrument(Instrument::Glass).unwrap();
    assert!(r.host.track_player_controls(0).unwrap().is_empty());
    assert!(r.controls(0, &[("pad_x", 0.5)]).is_err());
    r.host.stop("test").unwrap();
}

#[test]
fn a_definition_without_player_controls_has_no_pad() {
    let mut r = Rig::new(&[]);
    let mut doc: serde_json::Value =
        serde_json::from_str(note_instrument::bundled("glass").unwrap()).unwrap();
    doc["id"] = "porch-pluck".into();
    r.host
        .put_instrument("porch-pluck", &doc.to_string())
        .unwrap();
    r.until(0.1);
    r.host
        .select_instrument(Choice::Custom("porch-pluck".into()))
        .unwrap();
    assert!(r.host.track_player_controls(0).unwrap().is_empty());
    let error = r.controls(0, &[("pad_x", 0.5)]).unwrap_err();
    assert!(error.contains("no pad or knobs"), "{error}");
    r.host.stop("test").unwrap();
}

fn felt_song() -> looper::Document {
    let notes = vec![note_core::loop_format::LoopNote {
        id: 1.0,
        beat: 0.0,
        duration: 1.0,
        midi: 60.0,
        velocity: 0.7,
        raw: None,
    }];
    looper::Document::from(note_core::loop_format::LoopData {
        version: 2,
        length: 4.0,
        end_set: false,
        meter: None,
        layers: vec![note_core::loop_format::Layer {
            track: 0.0,
            notes,
            span: Some([0.0, 4.0]),
            ..Default::default()
        }],
        muted: vec![false, false],
        soloed: vec![false, false],
        quantize: vec![0.0, 0.0],
        strength: vec![],
        instruments: vec![Some("lofi".into()), Some("organ".into())],
        cycle: None,
        kinds: Vec::new(),
        sound: None,
        drums: None,
        tracks: None,
        names: None,
        racks: None,
    })
}

/// An old song opens on the suite: each old id plays its suite instrument
/// at the pad position the table gives the old sound (the Felt on the suite
/// Piano where the Felt's own tone lands, the Organ where the old one sat),
/// every control as `note_instrument::MIGRATIONS` says.
#[test]
fn a_saved_felt_song_opens_on_the_suite_piano_at_the_felts_position() {
    let suite: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    let mut r = Rig::new(&suite);
    r.host
        .loop_command(looper::Command::Load(felt_song(), String::new()))
        .unwrap();
    r.until(r.host.now() + 0.1);
    let ids = r
        .host
        .looping
        .as_ref()
        .unwrap()
        .snapshot
        .as_ref()
        .unwrap()
        .instrument_ids
        .clone();
    assert_eq!(ids[0].as_deref(), Some("note-piano"));
    assert_eq!(ids[1].as_deref(), Some("note-organ"));
    let felt = note_instrument::migrate("lofi").unwrap();
    assert_eq!(felt.to, "note-piano");
    let controls = r.host.sound_snapshot().song.tracks[0]
        .controls
        .clone()
        .unwrap();
    assert_eq!(controls.instrument, "note-piano");
    let piano = r.host.track_player_controls(0).unwrap();
    for (name, value) in felt.controls {
        assert_eq!(controls.values[*name], *value, "{name}");
        // The Piano plays there: the Sound panel shows the pad at it.
        let shown = piano.iter().find(|c| c.name == *name).unwrap();
        assert_eq!(shown.value, *value, "{name}");
    }
    // The Organ opens where the old one sat on its pad.
    let organ = r.host.sound_snapshot().song.tracks[1]
        .controls
        .clone()
        .unwrap();
    assert_eq!(organ.instrument, "note-organ");
    for (name, value) in note_instrument::migrate("organ").unwrap().controls {
        assert_eq!(organ.values[*name], *value, "{name}");
    }
    // The old built-ins stay compiled: anything that still names one plays it.
    r.host.select_instrument(Instrument::Felt).unwrap();
    assert_eq!(r.host.selected_choice(), Choice::Builtin(Instrument::Felt));
    r.host.stop("test").unwrap();
}

#[test]
fn without_the_suite_an_old_song_plays_its_old_instruments() {
    let mut r = Rig::new(&[]);
    r.host
        .loop_command(looper::Command::Load(felt_song(), String::new()))
        .unwrap();
    r.until(r.host.now() + 0.1);
    let ids = r
        .host
        .looping
        .as_ref()
        .unwrap()
        .snapshot
        .as_ref()
        .unwrap()
        .instrument_ids
        .clone();
    assert_eq!(ids[0].as_deref(), Some("lofi"));
    r.host.stop("test").unwrap();
}

#[test]
fn the_suite_respects_an_explicit_piano_selection_before_takeover() {
    let suite: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    let mut r = Rig::new(&suite);
    r.host.select_instrument(Instrument::Piano).unwrap();
    // Off unless the app enables it (tools and tests keep old ids).
    r.host.adopt_suite().unwrap();
    assert_eq!(r.host.selected_choice(), Choice::Builtin(Instrument::Piano));
    r.host.enable_suite_adoption();
    r.host.adopt_suite().unwrap();
    assert_eq!(
        r.host.selected_choice(),
        Choice::Custom("note-piano".into())
    );
    // An explicitly chosen Piano still gets its own resting position.
    assert!(r.host.sound_snapshot().song.tracks[0].controls.is_none());
    // Once: a built-in chosen later on purpose plays as it is.
    r.host.select_instrument(Instrument::Rhodes).unwrap();
    r.host.adopt_suite().unwrap();
    assert_eq!(
        r.host.selected_choice(),
        Choice::Builtin(Instrument::Rhodes)
    );
    r.host.stop("test").unwrap();
}

/// A fresh song on the app's default sound: once the suite takes over the
/// selection, the tracks the player has not touched play (and so save) a
/// suite instrument at its resting position, never the old default's id
/// (which would play the old built-in this session and reopen elsewhere).
#[test]
fn a_fresh_songs_untouched_tracks_take_the_suite_at_rest() {
    let suite: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    let mut r = Rig::new(&suite);
    assert_eq!(r.host.selected_choice(), Choice::Builtin(FALLBACK));
    r.host.enable_suite_adoption();
    r.host.adopt_suite().unwrap();
    r.until(r.host.now() + 0.05);
    let to = "note-overtone";
    assert_eq!(r.host.selected_choice(), Choice::Custom(to.into()));
    let ids = r
        .host
        .looping
        .as_ref()
        .unwrap()
        .snapshot
        .as_ref()
        .unwrap()
        .instrument_ids
        .clone();
    for (track, id) in ids.iter().enumerate() {
        assert!(
            id.as_deref().is_none_or(note_instrument::is_suite_id),
            "track {track} names {id:?}"
        );
        assert_eq!(
            r.host
                .instrument_for(bus::Owner::Loop(Some(track as u32)))
                .unwrap(),
            Choice::Custom(to.into()),
            "track {track}"
        );
        let song = r.host.sound_snapshot().song;
        assert!(song.tracks.get(track).is_none_or(|t| t.controls.is_none()));
    }
    // Choosing another sound for the armed track leaves the others on the
    // suite instrument they were playing.
    r.host
        .select_instrument(Choice::Custom("note-piano".into()))
        .unwrap();
    let ids = r.host.snapshot().looper.unwrap().instrument_ids;
    assert_eq!(ids[0].as_deref(), Some("note-piano"));
    assert!(
        ids[1..].iter().all(|id| id.as_deref() == Some(to)),
        "{ids:?}"
    );
    r.host.stop("test").unwrap();
}

/// The keys a load of `document` prepares (`Host::loop_load_sample_keys`)
/// against `set`, with the migrated document.
fn load_keys(
    mut document: looper::Document,
    set: &Instruments,
) -> (Vec<PianoKey>, looper::Document) {
    let keys =
        Host::loop_load_sample_keys(&mut document, &Choice::Builtin(FALLBACK), RATE, set).unwrap();
    (keys, document)
}

/// Opening an old song prepares what its migrated instruments play: a Felt
/// song opens on the suite Piano at the Felt's pad position. The suite
/// Piano (version 3) is synthesized, so the load warms no recordings for
/// it, whether the song names it, the old Felt or an old signature felt;
/// without the suite the old Felt plays and prepares its own keys.
#[test]
fn an_old_song_load_migrates_first_and_warms_what_the_suite_plays() {
    let suite: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    let mut r = Rig::new(&suite);
    let set = r.host.instruments().clone();
    let (keys, migrated) = load_keys(felt_song(), &set);
    assert_eq!(
        migrated.instruments[0],
        Some(looper::InstrumentId::from("note-piano"))
    );
    assert!(keys.is_empty(), "the synthesized Piano needs no recordings");
    // Without the suite the old Felt plays, and prepares its own keys.
    let (old, unmigrated) = load_keys(felt_song(), &Instruments::new());
    assert_eq!(unmigrated.instruments[0], Some("lofi".into()));
    let felt_plan = note_audio_render::instruments()
        .unwrap()
        .sample_plan(
            Instrument::Felt,
            f64::from(RATE),
            GlassParams {
                midi: 60.0,
                velocity: pitch::note_velocity(7, 0.7),
                ..GlassParams::default()
            },
        )
        .unwrap();
    let felt_keys: Vec<PianoKey> = felt_plan.layers[..felt_plan.required]
        .iter()
        .map(|layer| PianoKey {
            root: felt_plan.root,
            layer: layer.velocity,
        })
        .collect();
    assert_eq!(old, felt_keys);
    // Nor does a song saved on the suite Piano, or an old signature felt,
    // which opens on it.
    let mut saved = felt_song();
    saved.instruments[0] = Some("note-piano".into());
    let (keys, _) = load_keys(saved, &set);
    assert!(keys.is_empty());
    let mut bedroom = felt_song();
    bedroom.instruments[0] = Some("bedroom-felt".into());
    let (keys, migrated_bedroom) = load_keys(bedroom, &set);
    assert_eq!(migrated_bedroom.instruments[0], Some("note-piano".into()));
    assert!(keys.is_empty());
    // An instrument off the bank prepares nothing.
    let mut bells = felt_song();
    bells.instruments[0] = Some("glass".into());
    assert!(load_keys(bells, &set).0.is_empty());
    // The host's Load leaves the migrated song as it is.
    r.host
        .loop_command(looper::Command::Load(migrated.clone(), String::new()))
        .unwrap();
    r.until(r.host.now() + 0.05);
    let loaded = r.host.snapshot().looper.unwrap().instrument_ids;
    assert_eq!(loaded[0].as_deref(), Some("note-piano"));
    assert_eq!(loaded[1].as_deref(), Some("note-organ"));
    r.host.stop("test").unwrap();
}

/// One process: restore `saved` (the player's preferences), let the suite
/// take over as the app does, and return the preferences it would save.
fn reopened(
    saved: &note_core::music_settings::MusicSettings,
) -> note_core::music_settings::MusicSettings {
    let suite: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    let mut r = Rig::new(&suite);
    r.host.restore_music_settings(saved.clone()).unwrap();
    r.host.enable_suite_adoption();
    r.host.adopt_suite().unwrap();
    assert_eq!(
        r.host.selected_choice(),
        Choice::Custom(
            note_instrument::migrate(&saved.instrument)
                .unwrap()
                .to
                .into()
        )
    );
    let now = r.host.music_settings();
    r.host.stop("test").unwrap();
    now
}

/// The preferences keep built-ins only, so the suite's takeover must not
/// rewrite them: the current sound (an old built-in's, or the suite
/// instrument's from a session on the suite) becomes the suite
/// instrument's, and the old built-in keeps its own. Every reopen after
/// the first is exact.
#[test]
fn preferences_reopen_exactly_through_the_suite_takeover() {
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut saved = Host::interactive(port, RATE, None)
        .unwrap()
        .music_settings();
    saved.instrument = "piano".into();
    let player = note_core::music_settings::Sound {
        attack: 0.016,
        release: 0.7,
        brightness: 1.0,
        reverb: 0.35,
        ..saved.sound
    };
    let own = note_core::music_settings::Sound {
        release: 1.9,
        reverb: 0.05,
        ..player
    };
    saved.sound = player;
    saved.sounds.insert("piano".into(), own);
    let first = reopened(&saved);
    assert_eq!(
        first.sound, player,
        "the player's sound carries onto the suite"
    );
    assert_eq!(first.sounds.get("piano"), Some(&own));
    assert_eq!(first.instrument, "piano");
    // Saved on the suite (the stash of a built-in never chosen stays absent).
    let second = reopened(&first);
    assert_eq!(second, first);
    let mut fresh = saved.clone();
    fresh.sounds.clear();
    let first = reopened(&fresh);
    assert!(first.sounds.is_empty(), "{:?}", first.sounds);
    assert_eq!(reopened(&first), first);
}

/// Each suite instrument, selected, leaves preferences the app can save:
/// its starting sound is an admitted setting (the Organ's 12 ms release is
/// a fixed key-off, its setting the nearest admitted one).
#[test]
fn every_suite_instrument_keeps_the_preferences_saveable() {
    let suite: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    let mut r = Rig::new(&suite);
    for id in &suite {
        r.host
            .select_instrument(Choice::Custom((*id).into()))
            .unwrap();
        let music = r.host.music_settings();
        assert!(music.valid(), "{id}: {:?}", music.sound);
        assert!(music.merge(serde_json::json!({})).is_ok(), "{id}");
    }
    r.host.stop("test").unwrap();
}

/// The stock Organ's shared percussion through the real host: chords whose
/// keys repeat, released and struck again, and fast repeated notes. The
/// host's logical voices must agree with the renderer about which sources
/// a note has (the shared controller does not know the percussion's
/// envelope, so it must not stop a percussion source the renderer did not
/// build): a disagreement is a rejected command and stops the session.
#[test]
fn the_organ_plays_chords_and_repeats_through_the_host() {
    let mut r = Rig::new(&["note-organ"]);
    r.host
        .select_instrument(Choice::Custom("note-organ".into()))
        .unwrap();
    r.until(0.3);
    let chords: [&[u8]; 4] = [
        &[48, 55, 64, 71],
        &[45, 55, 60, 64, 71],
        &[50, 57, 60, 65],
        &[43, 53, 60, 65, 69],
    ];
    let mut t = r.host.now();
    for chord in chords {
        for &k in chord {
            r.host.player_on(k, 0.7).unwrap();
        }
        r.until(t + 0.95);
        for &k in chord {
            r.host.player_off(k).unwrap();
        }
        t += 1.0;
        r.until(t);
    }
    for _ in 0..16 {
        r.host.player_on(72, 0.7).unwrap();
        r.until(t + 0.1);
        r.host.player_off(72).unwrap();
        t += 0.125;
        r.until(t);
    }
    r.until(t + 1.0);
    let out = r.mono(0.3, t);
    assert!(out.iter().any(|v| v.abs() > 1e-3), "it sounds");
    r.host.stop("test").unwrap();
}

#[test]
fn studio_preview_tracks_keep_distinct_controls_when_the_two_rows_merge() {
    use note_core::loop_format::{SongSound, TrackControls};
    let mut doc = felt_song();
    doc.version = 3;
    let ids = ["note-overtone", "note-overtone-ii"];
    doc.instruments = ids.iter().map(|&id| Some(id.into())).collect();
    let mut sound = SongSound::default();
    sound.tracks.resize(2, Default::default());
    for (i, id) in ids.into_iter().enumerate() {
        sound.tracks[i].controls = Some(TrackControls {
            instrument: id.into(),
            values: [("pad_x".to_owned(), [0.27, 0.81][i])].into_iter().collect(),
        });
    }
    doc.sound = Some(Box::new(sound));
    assert!(!migrate_document(&mut doc, |_| false));
    assert!(migrate_document(&mut doc, |_| true));
    assert!(!migrate_document(&mut doc, |_| true));
    for (i, t) in doc.sound.as_ref().unwrap().tracks.iter().enumerate() {
        assert_eq!(doc.instruments[i], Some("note-overtone".into()));
        let controls = t.controls.as_ref().unwrap();
        assert_eq!(controls.instrument, "note-overtone");
        assert_eq!(controls.values.len(), 1);
        assert_eq!(controls.values["pad_x"], [0.27, 0.81][i]);
    }
}
