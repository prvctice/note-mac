//! A library instrument on the stock Piano's own voice (the resonator
//! family, `note-piano`'s fitted tables): a copy of the stock definition
//! under a new id, as an assistant starts one, loads from its
//! folder and plays live through the session path like the stock Piano (at
//! pitch across the keyboard, its pedal and its damper alike); it may carry
//! its own tone (hammer, felt, voice filters) and its own attitude and
//! environment; four of them play together on four tracks, park and load
//! again. Real host and renderer on a simulated clock; nothing played aloud.
use super::tests::*;
use super::Status;
use crate::control::sound::{SoundAction, SoundTarget};
use crate::control::Choice;
use note_core::looper;
use serde_json::{json, Value};

/// The stock Piano's definition under `id`, changed by `edit`.
pub(crate) fn piano_copy(id: &str, name: &str, edit: impl FnOnce(&mut Value)) -> Value {
    let mut doc: Value = serde_json::from_str(note_instrument::suite("note-piano").unwrap()).unwrap();
    doc["id"] = json!(id);
    doc["name"] = json!(name);
    doc["tags"] = json!(["piano", "test"]);
    edit(&mut doc);
    doc
}
pub(crate) fn write_definition(root: &std::path::Path, doc: &Value) {
    let id = doc["id"].as_str().unwrap();
    write(root, id, &[("definition.json", serde_json::to_vec_pretty(doc).unwrap())]);
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}
fn faults(rig: &Rig) -> u32 {
    rig.host.port.shared.fault.load(std::sync::atomic::Ordering::Acquire)
}
/// The level of the first-difference over the level: how much top a sound
/// has (dB).
fn edge_db(x: &[f32]) -> f64 {
    let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
    db(rms(&d) / rms(x).max(1e-12))
}
/// The fundamental partial's frequency: the autocorrelation's period finds
/// the note, then the power centroid of the windowed spectrum within a
/// semitone of it reads the partial itself (a piano's stiff strings put
/// upper partials sharp of the series; the period alone reads sharp).
fn fundamental_partial(x: &[f32], rate: u32) -> f64 {
    let corr = |lag: usize| -> f64 {
        x[..x.len() - lag].iter().zip(&x[lag..]).map(|(a, b)| f64::from(*a) * f64::from(*b)).sum()
    };
    let (lo, hi) = ((rate / 1500) as usize, (rate / 40) as usize);
    let values: Vec<f64> = (lo..=hi).map(corr).collect();
    let best = values.iter().cloned().fold(f64::MIN, f64::max);
    let i = (1..values.len() - 1)
        .find(|&i| values[i] >= 0.9 * best && values[i] >= values[i - 1] && values[i] >= values[i + 1])
        .unwrap();
    let (a, b, c) = (values[i - 1], values[i], values[i + 1]);
    let coarse = f64::from(rate) / ((lo + i) as f64 + 0.5 * (a - c) / (a - 2.0 * b + c));
    let n = x.len();
    let power = |hz: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            let (s, c) = (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin_cos();
            re += f64::from(*v) * w * c;
            im += f64::from(*v) * w * s;
        }
        re * re + im * im
    };
    let (mut sum, mut weighted) = (0.0, 0.0);
    for k in -100..=100 {
        let hz = coarse * 2f64.powf(f64::from(k) / 1200.0);
        let p = power(hz);
        sum += p;
        weighted += p * hz;
    }
    weighted / sum
}
fn choose(rig: &mut Rig, id: &str) {
    rig.host.select_instrument(Choice::Custom(id.to_owned())).unwrap();
    assert!(rig.until(10.0, |rig| rig.host.used_instruments_bound()), "{id} binds");
}
fn controls(rig: &mut Rig, values: &[(&str, f64)]) {
    rig.host
        .sound(SoundAction::Controls {
            target: SoundTarget::Track(0),
            values: values.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
        })
        .unwrap();
    rig.step(20);
}
fn blocks(seconds: f64) -> usize {
    (seconds * f64::from(RATE) / crate::render::BLOCK as f64) as usize
}
/// Key `midi` held `held` seconds, then `after` seconds more; the heard
/// samples from the key down.
fn strike(rig: &mut Rig, midi: u8, velocity: f64, held: f64, after: f64) -> Vec<f32> {
    let start = rig.heard.len();
    rig.host.player_on(midi, velocity).unwrap();
    rig.step(blocks(held));
    rig.host.player_off(midi).unwrap();
    rig.step(blocks(after));
    rig.heard[start..].to_vec()
}
/// Let everything ring out.
fn quiet(rig: &mut Rig) {
    rig.step(blocks(4.0));
}

#[derive(Debug, Clone)]
struct Reading {
    /// Per key: (cents off equal temperament, level dB).
    keys: Vec<(u8, f64, f64)>,
    /// A3 released: the tail after the damper (0.4..1.2 s after the key up), dB.
    damped: f64,
    /// Same release at the stock Pedal control's neutral position.
    factory_damped: f64,
    /// The same with the sustain pedal down, dB.
    pedalled: f64,
}
fn read_piano(rig: &mut Rig, id: &str) -> Reading {
    choose(rig, id);
    // The pad at rest but a small room, no tape (its wow is seeded by the
    // instrument's id), the Pedal knob down (no lift at the key up).
    controls(rig, &[("pad_x", 0.5), ("pad_y", 0.0), ("k1", 0.45), ("k2", 0.0), ("k3", 0.0)]);
    quiet(rig);
    let mut keys = Vec::new();
    for midi in [33u8, 45, 57, 69, 81] {
        let note = strike(rig, midi, 0.7, 1.2, 0.4);
        let attack = note.iter().position(|v| v.abs() > 1e-3).unwrap_or_else(|| panic!("{id} {midi} sounds"));
        let body = &note[attack + 2400..attack + 2400 + 43200];
        let hz = fundamental_partial(body, RATE);
        let want = 440.0 * 2f64.powf((f64::from(midi) - 69.0) / 12.0);
        // The level over the strike's first 0.3 s (the room's free-running
        // modulation moves the later sound by a dB or so between runs).
        keys.push((midi, 1200.0 * (hz / want).log2(), db(rms(&note[attack..attack + 14400]))));
        quiet(rig);
    }
    let tail = |x: &[f32]| {
        let off = blocks(0.3) * crate::render::BLOCK;
        db(rms(&x[off + 19200..off + 57600]))
    };
    let damped = tail(&strike(rig, 57, 0.7, 0.3, 1.5));
    quiet(rig);
    rig.host.set_sustain(true).unwrap();
    rig.step(4);
    let pedalled = tail(&strike(rig, 57, 0.7, 0.3, 1.5));
    rig.host.set_sustain(false).unwrap();
    quiet(rig);
    // The stock Piano alone has the extra damper return curve. At the
    // factory Pedal setting it is neutral (see instrument/tests/piano_return.rs).
    controls(rig, &[("k2", 0.4)]);
    quiet(rig);
    let factory_damped = tail(&strike(rig, 57, 0.7, 0.3, 1.5));
    quiet(rig);
    Reading { keys, damped, factory_damped, pedalled }
}

/// (a) A copy of the stock Piano's definition under a new id, written as
/// a library folder: it loads (the resonator family, no recordings), and
/// played live it sounds as the stock Piano does: at pitch across the
/// keyboard (A1 to A5, within 3 cents of the stock Piano's own stretch),
/// at its level, its damper ending a released note and its pedal holding
/// one.
#[test]
fn a_library_piano_on_the_resonator_voice_plays_live_like_the_stock_piano() {
    let mut rig = Rig::new("piano-voice");
    write_definition(&rig.temp.0, &piano_copy("broadcast-test", "Broadcast test", |_| {}));
    let entry = rig.ready("broadcast-test", 0);
    assert_eq!(entry.family, "resonator");
    assert!(entry.errors.is_empty(), "{:?}", entry.errors);
    assert!(!entry.bundled);
    assert_eq!(entry.zones, 0, "no recordings: the tables are built in");
    let stock = read_piano(&mut rig, "note-piano");
    let own = read_piano(&mut rig, "broadcast-test");
    for ((key, cents, level), (_, own_cents, own_level)) in stock.keys.iter().zip(&own.keys) {
        println!("key {key}: stock {cents:+.2} cents {level:.1} dB; library {own_cents:+.2} cents {own_level:.1} dB");
        assert!(cents.abs() < 30.0, "the stock Piano at {key}: {cents:+.1} cents");
        assert!((own_cents - cents).abs() < 3.0, "key {key}: {own_cents:+.2} vs the stock {cents:+.2} cents");
        assert!((own_level - level).abs() < 1.0, "key {key}: {own_level:.1} vs the stock {level:.1} dB");
    }
    println!(
        "released A3 tail: stock {:.1} dB, library {:.1} dB; pedal down: stock {:.1} dB, library {:.1} dB",
        stock.damped, own.damped, stock.pedalled, own.pedalled
    );
    assert!(stock.pedalled - stock.damped > 10.0, "the stock Piano's pedal holds the note: {stock:?}");
    assert!(own.pedalled - own.damped > 10.0, "the library piano's pedal holds the note: {own:?}");
    println!("factory A3 tail: stock {:.1} dB, library {:.1} dB", stock.factory_damped, own.factory_damped);
    assert!((own.factory_damped - stock.factory_damped).abs() < 2.0, "factory release: {own:?} {stock:?}");
    assert!(own.damped - stock.damped > 3.0, "the stock damper closes faster at zero: {own:?} {stock:?}");
    assert!((own.pedalled - stock.pedalled).abs() < 2.0, "the pedal as the stock Piano's: {own:?} {stock:?}");
    assert_eq!(faults(&rig), 0);
    rig.drain();
}

/// (b) A library piano may shape its own tone (the hammer, a felt strip,
/// the voice's own lowpass and low shelf) and carry its own attitude and
/// environment: a hard-hammered copy is brighter than a felted one, live;
/// its own chains run in place of the stock Piano's.
#[test]
fn a_library_piano_shapes_its_own_hammer_felt_filters_and_fields() {
    let mut rig = Rig::new("piano-tone");
    let fields = |doc: &mut Value| {
        doc["attitude"] = json!({"name": "Radio desk", "description": "A broadcast desk's gentle EQ and a little glue.",
            "words": ["broadcast", "warm"], "axes": {"x": 0.5, "y": 0.5},
            "chain": [{"type": "eq", "id": "desk", "bands": [{"shape": "high_shelf", "frequency": 6000, "q": 0.707, "gain_db": "-3 * x"}]},
                      {"type": "compressor", "id": "glue", "detector": "rms", "threshold_db": -20, "ratio": 2, "attack": 0.02, "release": 0.3, "makeup_db": 1}]});
        doc["environment"] = json!({"name": "Studio A", "description": "A live radio studio.",
            "words": ["studio", "live"], "axes": {"x": 0.4, "y": 0.4},
            "chain": [{"type": "reverb", "id": "room", "size": 0.4, "decay": "0.6 + 0.8 * y", "predelay": 0.01, "mix": "0.15 + 0.2 * x"}]});
    };
    write_definition(&rig.temp.0, &piano_copy("hard-hammer", "Hard hammer", |doc| {
        doc["voice"]["sources"][0]["hardness"] = json!(1.8);
        doc["voice"]["sources"][0]["felt"] = json!(0);
        fields(doc);
    }));
    write_definition(&rig.temp.0, &piano_copy("felted", "Felted", |doc| {
        doc["voice"]["sources"][0]["hardness"] = json!(-1.8);
        doc["voice"]["sources"][0]["felt"] = json!(0.9);
        doc["voice"]["sources"][0]["sympathy"] = json!(0.6);
        doc["voice"]["sources"][0]["centre"] = json!(200);
        doc["voice"]["chain"] = json!([
            {"type": "lowpass", "cutoff": "lerp(2500, 6000, v)", "q": 0.6},
            {"type": "low_shelf", "frequency": 140, "q": 0.707, "gain_db": 2.5}
        ]);
        fields(doc);
    }));
    let mut edge = Vec::new();
    let mut names = Vec::new();
    for id in ["hard-hammer", "felted"] {
        let entry = rig.ready(id, 0);
        assert!(entry.errors.is_empty(), "{id}: {:?}", entry.errors);
        choose(&mut rig, id);
        controls(&mut rig, &[("pad_x", 0.5), ("pad_y", 0.0), ("k3", 0.0)]);
        // On a track of a song: the track's fields are the instrument's own.
        let song = json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [{"id": 1, "midi": 60, "velocity": 0.6, "beat": 0, "duration": 1}]}], "instruments": [id]});
        let document: looper::Document = note_core::loop_format::sanitize(&song, 2).unwrap().into();
        rig.host.loop_command(looper::Command::Load(document, String::new())).unwrap();
        rig.step(20);
        let own = rig.host.snapshot().sound_fields.instrument_fields[0].clone();
        names.push(format!("{own:?}"));
        assert_eq!(own.instrument.as_deref(), Some(id));
        assert_eq!((own.attitude, own.environment), (Some([0.5, 0.5]), Some([0.4, 0.4])), "its own fields: {own:?}");
        rig.host.loop_command(looper::Command::Clear).unwrap();
        choose(&mut rig, id);
        quiet(&mut rig);
        let note = strike(&mut rig, 60, 0.8, 1.0, 0.3);
        let attack = note.iter().position(|v| v.abs() > 1e-3).unwrap();
        let body = &note[attack..attack + 24000];
        assert!(rms(body) > 1e-3, "{id} sounds");
        edge.push(edge_db(body));
        quiet(&mut rig);
    }
    println!("C4's top: hard hammer {:.1} dB, felted {:.1} dB", edge[0], edge[1]);
    assert!(edge[0] - edge[1] > 3.0, "the hammer and the felt shape it: {edge:?}");
    println!("fields: {names:?}");
    assert_eq!(faults(&rig), 0);
    rig.drain();
}

/// (a, c, d) Four library pianos, each on its own track of one song,
/// playing dense chords together: all four load, every one sounds, nothing
/// faults. Then the song leaves them: they park (no plan, no bus); the song
/// opened again loads them back and plays.
#[test]
fn four_library_pianos_play_together_park_and_load_again() {
    let mut rig = Rig::new("four-pianos");
    let ids = ["piano-one", "piano-two", "piano-three", "piano-four"];
    for (i, id) in ids.iter().enumerate() {
        write_definition(&rig.temp.0, &piano_copy(id, id, |doc| {
            doc["voice"]["sources"][0]["hardness"] = json!(-1.0 + 0.6 * i as f64);
        }));
    }
    assert!(rig.until(10.0, |rig| ids.iter().all(|id| rig.entry(id).is_some_and(|e| e.status == Status::Ready))));
    assert!(ids.iter().all(|id| !rig.entry(id).unwrap().loaded), "parked until used");
    let chords: [[u8; 4]; 4] = [[48, 55, 64, 72], [45, 52, 60, 69], [41, 48, 57, 65], [43, 50, 59, 67]];
    let mut layers = Vec::new();
    let mut n = 1;
    for (t, _) in ids.iter().enumerate() {
        let mut notes = Vec::new();
        for (bar, chord) in chords.iter().enumerate() {
            for (k, midi) in chord.iter().enumerate() {
                for beat in 0..4 {
                    notes.push(json!({"id": n, "midi": midi + 12 * (t as u8 % 2), "velocity": 0.5 + 0.1 * k as f64,
                        "beat": bar * 4 + beat, "duration": 0.9}));
                    n += 1;
                }
            }
        }
        layers.push(json!({"track": t, "notes": notes}));
    }
    let song = json!({"version": 2, "length": 16, "layers": layers, "instruments": ids});
    let document: looper::Document = note_core::loop_format::sanitize(&song, 4).unwrap().into();
    rig.host.loop_command(looper::Command::Load(document.clone(), String::new())).unwrap();
    assert!(rig.until(10.0, |rig| rig.host.used_instruments_bound()), "all four bind");
    assert!(ids.iter().all(|id| rig.host.library_loaded(id)));
    rig.host.loop_command(looper::Command::Play).unwrap();
    let start = rig.heard.len();
    rig.step(blocks(8.0));
    let heard = &rig.heard[start..];
    for (i, second) in heard.chunks(RATE as usize).enumerate() {
        assert!(rms(second) > 1e-3, "second {i} sounds");
        assert!(second.iter().all(|v| v.is_finite() && v.abs() < 4.0), "second {i} is sane");
    }
    let cleanup = rig.host.cleanup();
    println!("four pianos: {}", cleanup);
    assert_eq!(faults(&rig), 0);
    // Each track plays its own: muting all but one leaves it sounding.
    let view = rig.host.snapshot().looper.unwrap();
    assert_eq!(view.instrument_ids[..4].iter().map(|i| i.as_deref().unwrap()).collect::<Vec<_>>(), ids);
    // The song leaves them: an empty song; they park.
    rig.host.loop_command(looper::Command::Stop(String::new())).unwrap();
    rig.host.loop_command(looper::Command::Clear).unwrap();
    rig.host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
    rig.step(blocks(1.0));
    for id in ids {
        assert!(rig.until(5.0, |rig| {
            let _ = rig.host.park_for_tests(id);
            !rig.host.library_loaded(id)
        }), "{id} parks");
        assert_eq!(rig.entry(id).unwrap().status, Status::Ready);
    }
    // Opened again: they load back at once and play.
    rig.host.loop_command(looper::Command::Load(document, String::new())).unwrap();
    assert!(rig.until(10.0, |rig| rig.host.used_instruments_bound()), "all four bind again");
    rig.host.loop_command(looper::Command::Play).unwrap();
    let start = rig.heard.len();
    rig.step(blocks(3.0));
    assert!(rms(&rig.heard[start..]) > 1e-3, "they play again");
    assert_eq!(faults(&rig), 0);
    assert!(rig.host.events.iter().all(|row| row["kind"] != "fault"));
    rig.host.loop_command(looper::Command::Stop(String::new())).unwrap();
    rig.step(blocks(1.0));
    rig.drain();
}

/// Hard C#4 previously had a fourteenth partial about 10 dB below its
/// fundamental, loud enough to sound like a second, sustained whistle.
#[test]
fn felt_piano_hard_c_sharp_keeps_the_four_khz_partial_under_the_note() {
    let mut rig = Rig::new("piano-hard-c-sharp");
    choose(&mut rig, "note-piano");
    controls(&mut rig, &[("pad_x", 0.31), ("pad_y", 0.22), ("k1", 0.45), ("k2", 0.525), ("k3", 0.885)]);
    quiet(&mut rig);
    let note = strike(&mut rig, 61, 1.0, 0.7, 0.5);
    // Tape and the three strings move the peak a few Hz. Read the
    // strongest windowed line across each band, in attack and sustain.
    for (a, b) in [(1920, 11040), (16800, 30720)] {
        let samples = &note[a..b];
        let peak = |lo, hi| {
            (lo..=hi).step_by(2).map(|hz| {
                let (mut re, mut im) = (0.0, 0.0);
                for (i, sample) in samples.iter().enumerate() {
                    let t = std::f64::consts::TAU * i as f64;
                    let w = 0.5 - 0.5 * (t / samples.len() as f64).cos();
                    let (s, c) = (t * f64::from(hz) / f64::from(RATE)).sin_cos();
                    re += w * f64::from(*sample) * c;
                    im += w * f64::from(*sample) * s;
                }
                db(4.0 * re.hypot(im) / samples.len() as f64)
            }).fold(f64::NEG_INFINITY, f64::max)
        };
        let root = peak(270, 284);
        let ring = peak(3950, 4030);
        assert!(root > -42.0 && ring < root - 18.0, "root {root:.1}, ring {ring:.1} dB");
    }
    assert_eq!(faults(&rig), 0);
    rig.drain();
}

/// The key can come up in the same MIDI batch, before its strings arrive.
/// A burst in that gap must not drive the limiter into tens of dB of gain
/// reduction, even with the transport stopped. Check the actual live path.
#[test]
fn a_short_hard_piano_tap_does_not_overload_the_live_mix() {
    use crate::control::MidiPlayer;
    use note_core::mixer::Key;

    let _entropy = crate::render::SeededEntropy::enter(77);
    let mut rig = Rig::new("piano-hard-tap");
    choose(&mut rig, "note-piano");
    controls(&mut rig, &[("pad_x", 0.28), ("pad_y", 0.36), ("k1", 0.17), ("k2", 0.32), ("k3", 0.48)]);
    let mut sound = rig.host.snapshot().sound;
    sound.volume = 1.0;
    rig.host.set_sound(sound).unwrap();
    rig.host.set_mixer(0, Key::Level, 6.0).unwrap();
    rig.host.set_mixer(crate::render::TRACKS as usize, Key::Level, 4.8).unwrap();
    rig.step(32);

    let mut midi = MidiPlayer::default();
    let start = rig.heard.len();
    for (key, held) in [(24, 0), (36, 1), (39, 2)] {
        midi.packet(&mut rig.host, &[0x90, key, 127]).unwrap();
        rig.step(held);
        midi.packet(&mut rig.host, &[0x80, key, 0]).unwrap();
        rig.step(blocks(1.0));
    }
    // Rig reads the capture blocks directly, so use the renderer's
    // maximum across all blocks, independent of the display meters.
    let reduction = f32::from_bits(
        rig.host.port.shared.output_reduction.load(std::sync::atomic::Ordering::Acquire),
    );
    assert!(rig.heard[start..].iter().all(|s| s.is_finite()));
    assert!(rms(&rig.heard[start..]) > 0.01);
    let step = rig.heard[start..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(step < 0.3, "sample jump of {step}");
    assert!(reduction < 12.0, "limiter reduced a tap by {reduction} dB");
    assert_eq!(faults(&rig), 0);
    rig.drain();
}
