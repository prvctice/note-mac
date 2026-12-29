//! The bass on a fake clock: what each mode plays, where it lands, and that
//! nothing sounds past its chord.
use super::super::{Button, Key, Performance, Performer, Rate, Settings};
use super::*;

const LEAD: f64 = 0.01;
const TICK: f64 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Played {
    midi: u8,
    velocity: f64,
    from: f64,
    to: f64,
}
/// A host for the performer and its bass: a clock, a transport, and the notes
/// run as the desktop runs them.
struct Sim {
    performer: Performer,
    now: f64,
    bpm: f64,
    beat: Option<f64>,
    meter: Meter<'static>,
    pending: Vec<Out>,
    sounding: Option<Played>,
    played: Vec<Played>,
    /// Every note as the performer gave it.
    given: Vec<Out>,
}
impl Sim {
    fn new(mode: Mode, bpm: f64, bar: f64) -> Self {
        let mut sim = Self {
            performer: Performer::new(),
            now: 10.0,
            bpm,
            beat: Some(0.0),
            meter: Meter { bar, unit: 1.0, cycle: None, recorded: &[] },
            pending: Vec::new(),
            sounding: None,
            played: Vec::new(),
            given: Vec::new(),
        };
        sim.set(Settings { shown: true, bass: mode, ..Settings::default() });
        sim
    }
    fn clock(&self) -> Clock {
        Clock { now: self.now, lead: LEAD, bpm: self.bpm, beat: self.beat, strike: None }
    }
    fn set(&mut self, settings: Settings) {
        let clock = self.clock();
        self.performer.configure(settings, &clock);
        self.bass();
    }
    fn mode(&mut self, mode: Mode) {
        self.set(Settings { bass: mode, ..self.performer.settings().clone() });
    }
    fn plate(&mut self, button: Button, down: bool) {
        let clock = self.clock();
        self.performer.plate(button, down, false, &clock);
        self.bass();
    }
    fn press(&mut self, key: u8, velocity: f64) {
        let clock = self.clock();
        self.performer.press(key, velocity, &clock);
        self.bass();
    }
    fn release(&mut self, key: u8) {
        let clock = self.clock();
        self.performer.release(key, &clock);
        self.bass();
    }
    fn bass(&mut self) {
        let clock = self.clock();
        let out = self.performer.bass(&clock, &self.meter);
        for o in out {
            self.given.push(o);
            match o {
                Out::Withdraw => self.pending.clear(),
                // Due with the call itself: it starts now, a lead ahead.
                Out::On { at, .. } | Out::Off { at, .. } if at <= self.now + LEAD + 1e-6 => self.play(o),
                o => self.pending.push(o),
            }
        }
    }
    fn due(&mut self) {
        while let Some(o) = self.pending.first().copied() {
            match o {
                Out::On { at, .. } | Out::Off { at, .. } if at > self.now => break,
                o => self.play(o),
            }
            self.pending.remove(0);
        }
    }
    fn play(&mut self, o: Out) {
        match o {
            Out::On { midi, velocity, at, .. } => {
                self.end(at);
                self.sounding = Some(Played { midi, velocity, from: at, to: f64::NAN });
            }
            Out::Off { at, .. } => self.end(at),
            Out::Withdraw => {}
        }
    }
    fn end(&mut self, at: f64) {
        if let Some(note) = self.sounding.take() {
            assert!(at >= note.from, "{note:?} ends before it starts, at {at}");
            self.played.push(Played { to: at, ..note });
        }
    }
    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now + 1e-9 < end {
            let step = TICK.min(end - self.now);
            self.now += step;
            if let Some(beat) = &mut self.beat {
                *beat += step * self.bpm / 60.0;
            }
            self.due();
            if self.performer.bass_follows() {
                self.bass();
            }
        }
    }
    /// Run on until the transport is at `beat`.
    fn until(&mut self, beat: f64) {
        self.run((beat - self.beat.unwrap()) * 60.0 / self.bpm);
    }
    /// A chord: its type and its key, one replacing the last without a gap.
    fn chord(&mut self, kind: Button, key: u8, last: Option<(Button, u8)>) {
        self.plate(kind, true);
        self.press(key, 0.8);
        if let Some((kind, key)) = last {
            self.release(key);
            self.plate(kind, false);
        }
    }
    /// What has been played, as (note, beat, length in beats) from 10 s on.
    fn line(&self) -> Vec<(u8, f64, f64)> {
        let beats = |t: f64| ((t * self.bpm / 60.0) * 100.0).round() / 100.0;
        self.played.iter().map(|p| (p.midi, beats(p.from - 10.0), beats(p.to - p.from))).collect()
    }
    fn midis(&self) -> Vec<u8> {
        self.played.iter().map(|p| p.midi).collect()
    }
}
fn name(midi: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[usize::from(midi % 12)], i32::from(midi) / 12 - 1)
}
/// C Am F G, a bar each, two rounds, each chord struck a hand's few
/// milliseconds early and held into the next.
fn progression(mode: Mode, bar: f64, key: bool) -> Sim {
    let mut sim = Sim::new(mode, 100.0, bar);
    if key {
        sim.set(Settings { key_mode: true, scale: "major".into(), bass: mode, ..Settings::default() });
    }
    let mut last = None;
    for round in 0..2 {
        for (i, (kind, midi)) in [(Button::Maj, 60), (Button::Min, 57), (Button::Maj, 53), (Button::Maj, 55)].into_iter().enumerate() {
            let at = f64::from(round * 4 + i as i32) * bar;
            if at > 0.0 {
                sim.until(at - 0.02);
            }
            if key {
                sim.press(midi, 0.8);
                if let Some((_, old)) = last {
                    sim.release(old);
                }
            } else {
                sim.chord(kind, midi, last.filter(|l: &(Button, u8)| l.0 != kind));
                if let Some((_, old)) = last.filter(|l| l.0 == kind) {
                    sim.release(old);
                }
            }
            last = Some((kind, midi));
        }
    }
    sim.until(8.0 * bar - 0.02);
    let (kind, midi) = last.unwrap();
    sim.release(midi);
    sim.plate(kind, false);
    sim.run(1.0);
    sim
}

#[test]
fn the_lines_over_c_am_f_g() {
    for (title, mode, key) in [
        ("Root", Mode::Root, false),
        ("Fifth", Mode::Fifth, false),
        ("Walking", Mode::Walking, false),
        ("Walking, in C major", Mode::Walking, true),
    ] {
        let sim = progression(mode, 4.0, key);
        println!("{title}");
        for (i, bar) in sim.line().chunks(match mode { Mode::Root => 1, Mode::Fifth => 2, _ => 4 }).enumerate() {
            let notes: Vec<String> = bar.iter().map(|(m, at, len)| format!("{} @{at:.2} len {len:.2}", name(*m))).collect();
            println!("  bar {}: {}", i + 1, notes.join(", "));
        }
    }
    let round = |mode, key| {
        let midis = progression(mode, 4.0, key).midis();
        assert_eq!(midis.len() % 2, 0);
        let (a, b) = midis.split_at(midis.len() / 2);
        assert_eq!(a, b, "the second round is the first again");
        a.to_vec()
    };
    assert_eq!(round(Mode::Root, false), [36, 33, 29, 31]);
    assert_eq!(round(Mode::Fifth, false), [36, 31, 33, 40, 29, 36, 31, 38]);
    assert_eq!(round(Mode::Walking, false), [36, 28, 31, 35, 33, 40, 36, 32, 29, 36, 33, 28, 31, 38, 35, 30]);
    assert_eq!(round(Mode::Walking, true), [36, 31, 33, 35, 33, 40, 36, 35, 29, 36, 33, 31, 31, 38, 35, 33]);
}
#[test]
fn notes_connect_stay_in_range_and_follow_the_touch() {
    for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
        for bar in [2.0, 3.0, 4.0, 5.0, 6.0, 3.5] {
            let sim = progression(mode, bar, false);
            assert!(sim.sounding.is_none());
            for pair in sim.played.windows(2) {
                assert!((pair[0].to - pair[1].from).abs() < 1e-9, "{mode:?} {bar}: {pair:?}");
            }
            for note in &sim.played {
                assert!((LOWEST..=HIGHEST).contains(&i32::from(note.midi)));
                let hands = 0.8 * SUPPORT;
                assert!(note.velocity <= hands + 1e-9 && note.velocity >= hands * 0.85);
                assert!(note.to - note.from > 0.2, "{mode:?} {bar}: {note:?}");
            }
        }
    }
}
#[test]
fn every_chord_of_every_key_stays_in_the_key_and_the_range() {
    for root in 0..12u8 {
        for scale in ["major", "naturalMinor"] {
            for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
                for bar in [3.0, 4.0] {
                    let mut sim = Sim::new(mode, 160.0, bar);
                    sim.set(Settings { key_mode: true, root, scale: scale.into(), bass: mode, ..Settings::default() });
                    let key = Key { root, minor: scale != "major" };
                    for (i, midi) in (48..72).enumerate() {
                        sim.press(midi, 0.7);
                        sim.until((i + 1) as f64 * bar);
                        sim.release(midi);
                    }
                    assert!(sim.played.len() >= 24);
                    for note in &sim.played {
                        let step = (i32::from(note.midi) - i32::from(root)).rem_euclid(12);
                        assert!(key.steps().contains(&step), "{root} {scale} {mode:?}: {note:?}");
                        assert!((LOWEST..=HIGHEST).contains(&i32::from(note.midi)));
                    }
                }
            }
        }
    }
}
#[test]
fn every_note_after_the_first_is_on_a_beat_and_walking_leads_in_by_step() {
    for (kind, key) in [(Button::Maj, 60), (Button::Min, 57), (Button::Sus, 53), (Button::Dim, 59), (Button::Min, 64), (Button::Maj, 70)] {
        let mut sim = Sim::new(Mode::Walking, 100.0, 4.0);
        sim.until(1.4);
        sim.chord(kind, key, None);
        sim.until(16.5);
        let line = sim.line();
        assert_eq!((line[0].1 * 100.0).round(), 142.0, "the first comes with its chord");
        for note in &line[1..] {
            assert_eq!(note.1.fract(), 0.0, "{line:?}");
        }
        for pair in line.windows(2).filter(|p| p[1].1 % 4.0 == 0.0) {
            let step = (i32::from(pair[1].0) - i32::from(pair[0].0)).abs();
            assert!((1..=2).contains(&step), "{pair:?} of {line:?}");
        }
    }
}
#[test]
fn a_slash_chord_gives_the_bass_its_lowest_note() {
    for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
        let mut sim = Sim::new(mode, 120.0, 4.0);
        sim.plate(Button::Maj, true);
        sim.plate(Button::Up, true);
        sim.press(60, 0.8);
        sim.until(4.5);
        assert_eq!(sim.midis()[0], 28, "C/E in {mode:?}");
        assert_eq!(sim.sounding.unwrap().midi, 28);
    }
}
#[test]
fn a_stopped_transport_holds_the_root_in_every_mode() {
    for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
        let mut sim = Sim::new(mode, 100.0, 4.0);
        sim.beat = None;
        sim.plate(Button::Min, true);
        sim.press(57, 0.6);
        sim.run(5.0);
        assert_eq!(sim.given.iter().filter(|o| matches!(o, Out::On { .. })).count(), 1);
        assert_eq!(sim.sounding.unwrap().midi, 33);
        // A new chord lands at once.
        sim.press(62, 0.6);
        sim.release(57);
        sim.run(1.0);
        assert_eq!(sim.sounding.unwrap().midi, 38);
        sim.release(62);
        assert_eq!(sim.sounding, None);
        assert_eq!(sim.midis(), [33, 38]);
    }
}
#[test]
fn starting_and_stopping_the_transport_moves_between_the_line_and_the_root() {
    let mut sim = Sim::new(Mode::Walking, 120.0, 4.0);
    sim.beat = None;
    sim.plate(Button::Maj, true);
    sim.press(60, 0.8);
    sim.run(1.0);
    // The transport starts a little ahead of its first beat.
    sim.beat = Some(-0.1);
    sim.until(2.5);
    assert_eq!(sim.midis(), [36, 36, 28]);
    assert_eq!(sim.sounding.unwrap().midi, 31);
    sim.beat = None;
    sim.run(2.0);
    assert_eq!(sim.midis(), [36, 36, 28, 31]);
    assert_eq!(sim.sounding.unwrap().midi, 36);
}
#[test]
fn nothing_is_left_on_after_the_chord_ends() {
    for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
        for tenths in 0..45 {
            let mut sim = Sim::new(mode, 130.0, 4.0);
            sim.plate(Button::Maj, true);
            sim.press(60, 0.8);
            sim.until(0.05 + f64::from(tenths) * 0.1);
            sim.release(60);
            let end = sim.now;
            assert_eq!(sim.sounding, None, "{mode:?} let go at {tenths}");
            assert!(sim.pending.is_empty());
            sim.run(2.0);
            assert!(sim.played.iter().all(|n| n.to <= end + LEAD + 1e-9));
        }
    }
    // The player's release, the bass switched off, the plate hidden.
    let mut sim = Sim::new(Mode::Walking, 130.0, 4.0);
    sim.plate(Button::Maj, true);
    sim.press(60, 0.8);
    sim.run(1.0);
    sim.performer.release_all();
    sim.bass();
    assert!(sim.sounding.is_none() && sim.pending.is_empty());
    sim.plate(Button::Maj, true);
    sim.press(60, 0.8);
    sim.run(1.0);
    sim.mode(Mode::Off);
    assert!(sim.sounding.is_none() && sim.pending.is_empty() && !sim.performer.bass_follows());
}
#[test]
fn a_change_on_a_strong_beat_lands_at_once_and_any_other_on_the_next_beat() {
    // (the change's beat, where the new root lands): 100 BPM, 0.05 beats is
    // 30 ms. The chord's own lead is a further 10 ms (0.017 beats).
    for (change, lands) in [
        (3.95, 3.97),
        (4.0, 4.02),
        (4.08, 4.10),
        (6.0, 6.02),
        (4.5, 5.0),
        (4.9, 5.0),
        (5.0, 5.02),
        (5.2, 6.0),
        (6.3, 7.0),
        (7.5, 8.0),
    ] {
        for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
            let mut sim = Sim::new(mode, 100.0, 4.0);
            sim.chord(Button::Maj, 60, None);
            sim.until(change);
            sim.press(65, 0.8);
            sim.release(60);
            sim.until(12.5);
            let mut line = sim.line();
            // A chord a moment late finds the last one's root just struck.
            line.retain(|n| n.2 > NEAR * 100.0 / 60.0 || n.1 >= lands);
            // F is no note of the bass's under C.
            let first = line.iter().find(|n| n.0 == 29).unwrap();
            assert!((first.1 - lands).abs() < 0.011, "{mode:?} {change}: {line:?}");
            assert!(line.iter().take_while(|n| n.0 != 29).all(|n| n.1 < lands));
            assert!(line.iter().filter(|n| n.1 > lands).all(|n| n.1.fract() == 0.0), "{line:?}");
            assert_eq!(line.iter().filter(|n| (n.1 - lands).abs() < 0.1).count(), 1, "{mode:?} {change}: {line:?}");
        }
    }
}
#[test]
fn a_chord_from_silence_brings_its_root_with_it() {
    let mut sim = Sim::new(Mode::Root, 100.0, 4.0);
    sim.until(1.5);
    sim.chord(Button::Maj, 60, None);
    sim.until(2.5);
    sim.release(60);
    // Struck just before a beat, it is that beat.
    sim.until(3.9);
    sim.press(65, 0.8);
    sim.until(7.0);
    sim.release(65);
    assert_eq!(sim.line().iter().map(|n| (n.0, n.1)).collect::<Vec<_>>(), [(36, 1.52), (29, 3.92)]);
}
#[test]
fn a_new_type_on_the_same_root_changes_the_line_without_striking_again() {
    let mut sim = Sim::new(Mode::Walking, 100.0, 4.0);
    sim.chord(Button::Maj, 60, None);
    sim.until(4.5);
    sim.plate(Button::Dim, true);
    sim.until(8.5);
    assert_eq!(sim.midis(), [36, 28, 31, 35, 36, 30, 30, 35]);
}
#[test]
fn the_bar_holds_through_the_loop_coming_round() {
    // Two bars of three, from bar 2: beats 3 to 9, going round.
    let mut sim = Sim::new(Mode::Walking, 120.0, 3.0);
    sim.meter.cycle = Some((3.0, 6.0));
    sim.chord(Button::Maj, 60, None);
    sim.until(18.5);
    let line = sim.line();
    assert_eq!(line.iter().map(|n| n.0).collect::<Vec<_>>(), [36, 31, 35].repeat(6));
    // A loop that is not whole bars starts its bar again as it comes round.
    let mut sim = Sim::new(Mode::Walking, 120.0, 4.0);
    sim.meter.cycle = Some((0.0, 6.0));
    sim.chord(Button::Maj, 60, None);
    sim.until(12.5);
    assert_eq!(sim.midis(), [36, 28, 31, 35, 36, 28, 36, 28, 31, 35, 36, 28]);
    // And one that ends between beats.
    let mut sim = Sim::new(Mode::Walking, 120.0, 4.0);
    sim.meter.cycle = Some((0.0, 2.5));
    sim.chord(Button::Maj, 60, None);
    sim.until(5.2);
    assert_eq!(sim.line().iter().map(|n| (n.0, n.1)).collect::<Vec<_>>(), [(36, 0.02), (28, 1.0), (31, 2.0), (36, 2.5), (28, 3.5), (31, 4.5)]);
}
#[test]
fn a_tempo_change_keeps_every_note_on_its_beat() {
    let mut sim = Sim::new(Mode::Walking, 90.0, 4.0);
    sim.chord(Button::Maj, 60, None);
    let mut starts = Vec::new();
    for bpm in [90.0, 140.0, 60.0, 200.0] {
        sim.bpm = bpm;
        for _ in 0..400 {
            let before = sim.played.len();
            sim.run(TICK);
            if sim.played.len() > before {
                starts.push(sim.beat.unwrap());
            }
        }
    }
    assert!(starts.len() > 10);
    for (i, beat) in starts.iter().enumerate() {
        assert!((beat - (i + 1) as f64).abs() < 0.12, "note {i} at {beat}");
    }
    assert_eq!(&sim.midis()[..8], [36, 28, 31, 35, 36, 28, 31, 35]);
}
#[test]
fn moving_the_transport_goes_on_from_the_new_place() {
    let mut sim = Sim::new(Mode::Walking, 120.0, 4.0);
    sim.chord(Button::Maj, 60, None);
    sim.until(2.5);
    sim.beat = Some(8.0);
    sim.until(10.5);
    assert_eq!(sim.midis(), [36, 28, 31, 36, 28]);
    assert_eq!(sim.sounding.unwrap().midi, 31);
}
#[test]
fn a_key_tapped_while_its_strike_waits_gets_a_short_bass_note() {
    let mut sim = Sim::new(Mode::Root, 100.0, 4.0);
    sim.beat = None;
    sim.chord(Button::Maj, 60, None);
    sim.run(0.5);
    sim.release(60);
    sim.plate(Button::Maj, false);
    sim.run(0.1);
    // On the remembered type, the strike waits for a new one.
    sim.press(65, 0.8);
    sim.run(0.01);
    sim.release(65);
    sim.run(1.0);
    assert_eq!(sim.midis(), [36, 29]);
    let tap = sim.played[1];
    assert!((tap.to - tap.from - super::super::TAP).abs() < 1e-9, "{tap:?}");
    assert!(sim.sounding.is_none());
}
#[test]
fn the_bass_changes_nothing_of_what_the_performer_plays() {
    let run = |mode: Mode, performance: Performance| {
        let mut performer = Performer::new();
        let mut clock = Clock { now: 5.0, lead: LEAD, bpm: 110.0, beat: Some(0.0), strike: None };
        let meter = Meter { bar: 4.0, unit: 1.0, cycle: None, recorded: &[] };
        performer.configure(Settings { shown: true, performance, rate: Rate::Eighth, bass: mode, ..Settings::default() }, &clock);
        let mut out = Vec::new();
        for step in 0..2000 {
            match step {
                10 => out.extend(performer.plate(Button::Maj, true, false, &clock)),
                20 => out.extend(performer.press(60, 0.7, &clock).unwrap()),
                300 => out.extend(performer.press(65, 0.9, &clock).unwrap()),
                301 => out.extend(performer.release(60, &clock).unwrap()),
                700 => out.extend(performer.plate(Button::Seven, true, false, &clock)),
                1500 => out.extend(performer.release(65, &clock).unwrap()),
                _ => out.extend(performer.tick(&clock)),
            }
            performer.bass(&clock, &meter);
            clock.now += TICK;
            clock.beat = clock.beat.map(|b| b + TICK * clock.bpm / 60.0);
        }
        out
    };
    for performance in [Performance::Chord, Performance::Strum, Performance::Slop, Performance::Arp, Performance::Pattern, Performance::Harp] {
        let without = run(Mode::Off, performance);
        assert!(!without.is_empty());
        assert_eq!(without, run(Mode::Walking, performance));
    }
}
#[test]
fn settings_kept_before_the_bass_open_with_it_off() {
    let settings: Settings = serde_json::from_str(r#"{"shown":true,"performance":"strum"}"#).unwrap();
    assert_eq!((settings.bass, settings.bass_sound), (Mode::Off, Sound::Bass));
    let text = serde_json::to_string(&Settings { bass: Mode::Walking, bass_sound: Sound::PocketBass, ..settings }).unwrap();
    assert!(text.contains(r#""bass":"walking""#) && text.contains(r#""bassSound":"pocketBass""#), "{text}");
}
#[test]
fn a_recorded_bass_has_the_line_to_itself_while_it_plays() {
    // An eight-beat loop with a bass in its second bar.
    let recorded = |notes: &'static [(f64, f64)]| Meter { bar: 4.0, unit: 1.0, cycle: Some((0.0, 8.0)), recorded: notes };
    for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
        let mut sim = Sim::new(mode, 120.0, 4.0);
        sim.meter = recorded(&[(4.0, 5.9), (6.0, 8.0)]);
        sim.chord(Button::Maj, 60, None);
        sim.until(15.9);
        for note in sim.line() {
            assert!(note.1 % 8.0 < 4.0, "{mode:?}: {note:?}");
            assert!(note.1 % 8.0 + note.2 < 4.03, "{mode:?}: {note:?}");
        }
        assert_eq!(sim.sounding, None);
        // Back with the root as the loop comes round, and its own again once
        // the recorded one is gone.
        assert_eq!(sim.line().iter().find(|n| n.1 >= 8.0).map(|n| (n.0, n.1)), Some((36, 8.0)));
        sim.meter = recorded(&[]);
        sim.until(21.5);
        assert!(sim.line().last().unwrap().1 >= 20.0 || mode != Mode::Walking);
        assert!(sim.sounding.is_some());
    }
    // It comes in between beats: the note held stops there.
    let mut sim = Sim::new(Mode::Root, 120.0, 4.0);
    sim.meter = recorded(&[(2.5, 4.0)]);
    sim.chord(Button::Maj, 60, None);
    sim.until(3.0);
    assert_eq!(sim.sounding, None);
    assert!((sim.line()[0].1 + sim.line()[0].2 - 2.5).abs() < 0.03, "{:?}", sim.line());
    // A chord struck under it is silent, and stopping holds the root again.
    sim.release(60);
    sim.press(65, 0.8);
    sim.until(3.4);
    assert_eq!(sim.sounding, None);
    sim.beat = None;
    sim.run(0.1);
    assert_eq!(sim.sounding.unwrap().midi, 29);
}
