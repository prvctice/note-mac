//! Chains in the mixer: bus chains after the preset processing, the song
//! environment and per-bus environments, and keys from notes, the beat
//! grid and other tracks (processed first; cycles cut and reported).
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::chain::*;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{Instrument, COUNT};
use note_dsp::mixer::{BeatGrid, Configuration, Mixer, Monitor};
use note_dsp::strip::{Band, Parameters};

const RATE: f64 = 48000.0;

fn mixer(reverb: f64) -> Mixer {
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let bands = [
        Band {
            kind: FilterKind::Lowshelf,
            frequency: 120.0,
            q: 1.0,
        },
        Band {
            kind: FilterKind::Peaking,
            frequency: 1000.0,
            q: 0.8,
        },
        Band {
            kind: FilterKind::Highshelf,
            frequency: 6000.0,
            q: 1.0,
        },
    ];
    Mixer::new(
        Configuration {
            rate: RATE,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb,
            monitor: Monitor {
                volume: 1.0,
                muted: false,
            },
        },
        room,
    )
    .unwrap()
}
fn prepared(blocks: Vec<BlockSpec>) -> Option<Box<Chain>> {
    Some(Box::new(
        Chain::prepare(&ChainSpec { blocks, seed: 1 }, RATE).unwrap(),
    ))
}
fn gain(field: Field, db: f64) -> BlockSpec {
    BlockSpec::new(Kind::Gain, field)
        .with("gain_db", None, db)
        .unwrap()
}
fn ducker(key: KeySource) -> BlockSpec {
    let mut b = BlockSpec::new(
        Kind::Compressor {
            key,
            detector: Detector::Peak,
        },
        Field::Attitude,
    );
    for (name, value) in [
        ("threshold_db", -40.0),
        ("ratio", 10.0),
        ("knee_db", 0.0),
        ("attack", 0.001),
        ("release", 0.05),
        ("key_decay", 0.05),
    ] {
        b = b.with(name, None, value).unwrap();
    }
    b
}
fn profile() -> note_dsp::instrument::BusProfile {
    Instrument::Glass.bus_profile()
}
fn tone(n: usize, hz: f64, a: f32) -> [f32; 2] {
    let v = a * (std::f64::consts::TAU * hz * n as f64 / RATE).sin() as f32;
    [v, v]
}

#[test]
fn an_unused_chain_changes_nothing_and_a_chain_processes_after_the_preset() {
    let mut a = mixer(0.2);
    let mut b = mixer(0.2);
    a.configure_bus(
        COUNT,
        profile(),
        prepared(vec![gain(Field::Attitude, -6.0)]),
    )
    .unwrap();
    for m in [&mut a, &mut b] {
        m.activate(0, Instrument::Glass).unwrap();
        m.activate(1, Instrument::Rhodes).unwrap();
    }
    a.warm(COUNT);
    for n in 0..20000 {
        for m in [&mut a, &mut b] {
            m.add(0, Instrument::Glass, tone(n, 440.0, 0.3)).unwrap();
            m.add(1, Instrument::Rhodes, tone(n, 220.0, 0.2)).unwrap();
        }
        let (x, y) = (
            a.process([0.0; 2], [0.0; 2]).unwrap(),
            b.process([0.0; 2], [0.0; 2]).unwrap(),
        );
        assert_eq!(
            x.pre_master.map(f32::to_bits),
            y.pre_master.map(f32::to_bits),
            "frame {n}"
        );
    }
    // A bus with a -6 dB chain equals the same bus fed half the signal
    // (the preset compressor is linear well below its threshold).
    let mut c = mixer(0.0);
    let mut d = mixer(0.0);
    c.configure_bus(
        COUNT,
        profile(),
        prepared(vec![gain(Field::Attitude, -6.0206)]),
    )
    .unwrap();
    d.configure_bus(COUNT, profile(), None).unwrap();
    c.activate(0, COUNT).unwrap();
    d.activate(0, COUNT).unwrap();
    let mut worst = 0.0f32;
    for n in 0..20000 {
        c.add(0, COUNT, tone(n, 330.0, 0.02)).unwrap();
        d.add(0, COUNT, tone(n, 330.0, 0.01)).unwrap();
        let (x, y) = (
            c.process([0.0; 2], [0.0; 2]).unwrap(),
            d.process([0.0; 2], [0.0; 2]).unwrap(),
        );
        worst = worst.max((x.master_strip[0] - y.master_strip[0]).abs());
    }
    assert!(worst < 1e-6, "{worst}");
}

#[test]
fn an_own_environment_skips_the_room_and_the_song_environment_replaces_it() {
    // Room fully wet: a bus without its own environment is all room; a bus
    // whose chain has an environment block arrives directly.
    let mut wet = mixer(1.0);
    let mut dry = mixer(0.0);
    wet.configure_bus(
        COUNT,
        profile(),
        prepared(vec![gain(Field::Environment, 0.0)]),
    )
    .unwrap();
    dry.configure_bus(COUNT, profile(), None).unwrap();
    wet.activate(0, COUNT).unwrap();
    dry.activate(0, COUNT).unwrap();
    for n in 0..10000 {
        wet.add(0, COUNT, tone(n, 500.0, 0.05)).unwrap();
        dry.add(0, COUNT, tone(n, 500.0, 0.05)).unwrap();
        let (x, y) = (
            wet.process([0.0; 2], [0.0; 2]).unwrap(),
            dry.process([0.0; 2], [0.0; 2]).unwrap(),
        );
        assert!(
            (x.master_strip[0] - y.master_strip[0]).abs() < 1e-6,
            "frame {n}"
        );
    }
    // The song environment takes the room's place for shared buses.
    let mut song = mixer(1.0);
    let mut plain = mixer(0.0);
    assert!(song
        .set_environment(prepared(vec![gain(Field::Environment, -6.0206)]))
        .unwrap()
        .is_none());
    for m in [&mut song, &mut plain] {
        m.activate(0, Instrument::Glass).unwrap();
    }
    for n in 0..10000 {
        song.add(0, Instrument::Glass, tone(n, 500.0, 0.02))
            .unwrap();
        plain
            .add(0, Instrument::Glass, tone(n, 500.0, 0.01))
            .unwrap();
        let (x, y) = (
            song.process([0.0; 2], [0.0; 2]).unwrap(),
            plain.process([0.0; 2], [0.0; 2]).unwrap(),
        );
        assert!(
            (x.master_strip[0] - y.master_strip[0]).abs() < 1e-6,
            "frame {n}"
        );
    }
    // Removing it brings the room back; the old one rings out, then is
    // handed back.
    assert!(song.set_environment(None).unwrap().is_none());
    let mut back = None;
    for _ in 0..48000 {
        song.process([0.0; 2], [0.0; 2]).unwrap();
        back = back.or_else(|| song.take_drained());
    }
    assert!(back.is_some());
    // A chain at another rate is refused and handed back.
    let other = Some(Box::new(
        Chain::prepare(&ChainSpec::default(), 44100.0).unwrap(),
    ));
    assert!(matches!(song.set_environment(other), Err((_, Some(_)))));
}

#[test]
fn a_track_key_ducks_after_its_source_runs_in_the_same_frame() {
    // Bus A (piano, track 0) is keyed by track 1 (the voice, bus B).
    let (a, b) = (COUNT, COUNT + 1);
    let run = |a_first: bool| -> Vec<f64> {
        let mut m = mixer(0.0);
        m.configure_bus(a, profile(), prepared(vec![ducker(KeySource::Track(1))]))
            .unwrap();
        m.configure_bus(b, profile(), prepared(vec![gain(Field::Attitude, 0.0)]))
            .unwrap();
        if a_first {
            m.activate(0, a).unwrap();
            m.activate(1, b).unwrap();
        } else {
            m.activate(1, b).unwrap();
            m.activate(0, a).unwrap();
        }
        let mut reduction = Vec::new();
        for n in 0..48000 {
            m.add(0, a, tone(n, 200.0, 0.05)).unwrap();
            // The voice sings from 0.25 to 0.5 s.
            let t = n as f64 / RATE;
            if (0.25..0.5).contains(&t) {
                m.add(1, b, tone(n, 1000.0, 0.3)).unwrap();
            }
            m.process([0.0; 2], [0.0; 2]).unwrap();
            reduction.push(m.chain(a).unwrap().reduction(0, None).unwrap());
        }
        assert_eq!(m.key_cycles(), 0);
        assert!(m.check_keys().is_ok());
        reduction
    };
    let reduction = run(true);
    // Whatever the activation order, the source runs first: the traces
    // are identical (no frame of lag from processing order).
    assert_eq!(reduction, run(false));
    let onset = (0.25 * RATE) as usize;
    assert_eq!(reduction[onset - 1], 0.0);
    // The voice reaches the key after its own bus's 6 ms preset look-ahead.
    let first = reduction.iter().position(|r| *r < 0.0).unwrap();
    assert!(
        first > onset && first < onset + (0.008 * RATE) as usize,
        "key at {first}"
    );
    assert!(reduction[(0.4 * RATE) as usize] < -15.0);
    assert!(reduction[47999] > -0.01, "recovers after the voice");
}

#[test]
fn a_track_key_cycle_is_cut_and_reported() {
    let mut m = mixer(0.0);
    let a = COUNT;
    m.configure_bus(a, profile(), prepared(vec![ducker(KeySource::Track(0))]))
        .unwrap();
    m.activate(0, a).unwrap();
    // Track 0 plays through the bus its own key listens to.
    for n in 0..4800 {
        m.add(0, a, tone(n, 200.0, 0.3)).unwrap();
        m.process([0.0; 2], [0.0; 2]).unwrap();
    }
    assert_eq!(m.key_cycles(), 1 << a);
    let error = m.check_keys().unwrap_err();
    assert!(matches!(error, ChainError::KeyCycle { bus, track: 0 } if bus == a));
    assert!(error.to_string().contains("sidechain cycle"));
    // The cut key hears silence: no reduction.
    assert_eq!(m.chain(a).unwrap().reduction(0, None).unwrap(), 0.0);
    // Reconfiguring the bus forgets its routing: no cycle until track 0
    // sounds through it again.
    let old = m
        .configure_bus(a, profile(), prepared(vec![ducker(KeySource::Track(0))]))
        .unwrap();
    assert!(old.is_some());
    m.process([0.0; 2], [0.0; 2]).unwrap();
    assert_eq!(m.key_cycles(), 0);
}

#[test]
fn notes_and_beat_keys_pump_on_time() {
    let mut m = mixer(0.0);
    let (a, b) = (COUNT, COUNT + 1);
    m.configure_bus(a, profile(), prepared(vec![ducker(KeySource::Notes)]))
        .unwrap();
    m.configure_bus(b, profile(), prepared(vec![ducker(KeySource::Beat)]))
        .unwrap();
    m.activate(0, a).unwrap();
    m.activate(1, b).unwrap();
    // Notes at 0.1 and 0.6 s; beats at 120 bpm from 0.05 s.
    m.note_on(a, (0.1 * RATE) as u64, 0.9);
    m.note_on(a, (0.6 * RATE) as u64, 0.9);
    m.set_beat(BeatGrid::new(RATE, 120.0, 0.05 * RATE)).unwrap();
    let mut notes = Vec::new();
    let mut beats = Vec::new();
    for n in 0..(1.2 * RATE) as usize {
        m.add(0, a, tone(n, 200.0, 0.01)).unwrap();
        m.add(1, b, tone(n, 300.0, 0.01)).unwrap();
        m.process([0.0; 2], [0.0; 2]).unwrap();
        notes.push(m.chain(a).unwrap().reduction(0, None).unwrap());
        beats.push(m.chain(b).unwrap().reduction(0, None).unwrap());
    }
    let onsets = |trace: &[f64]| -> Vec<usize> {
        (1..trace.len())
            .filter(|&i| trace[i] < -1.0 && trace[i - 1] >= -1.0)
            .collect()
    };
    let n = onsets(&notes);
    assert_eq!(n.len(), 2, "{n:?}");
    assert!(n[0] >= (0.1 * RATE) as usize && n[0] < (0.1 * RATE) as usize + 48);
    assert!(n[1] >= (0.6 * RATE) as usize && n[1] < (0.6 * RATE) as usize + 48);
    let pulses = onsets(&beats);
    // Beats at 0.05, 0.55, 1.05 s.
    assert_eq!(pulses.len(), 3, "{pulses:?}");
    for (k, at) in pulses.iter().enumerate() {
        let beat = ((0.05 + 0.5 * k as f64) * RATE) as usize;
        assert!(*at >= beat && *at < beat + 48, "beat {k} at {at}");
    }
    // Stopping the transport stops the pump.
    m.set_beat(None).unwrap();
    for _ in 0..RATE as usize {
        m.process([0.0; 2], [0.0; 2]).unwrap();
    }
    assert!(m.chain(b).unwrap().reduction(0, None).unwrap() > -0.01);
}

#[test]
fn chain_parameters_change_live_and_tails_are_kept() {
    let mut m = mixer(0.0);
    let reverb = BlockSpec::new(Kind::Reverb, Field::Environment)
        .with("decay", None, 3.0)
        .unwrap()
        .with("mix", None, 0.5)
        .unwrap();
    m.configure_bus(
        COUNT,
        profile(),
        prepared(vec![gain(Field::Attitude, 0.0), reverb]),
    )
    .unwrap();
    m.activate(0, COUNT).unwrap();
    m.add(0, COUNT, [0.5, 0.5]).unwrap();
    m.process([0.0; 2], [0.0; 2]).unwrap();
    // The reverb's tail (twice its 3 s RT60) keeps the music history open.
    assert!(
        m.pending_tail_frames() as f64 > 5.9 * RATE,
        "{}",
        m.pending_tail_frames()
    );
    let mut set = ParamSet::default();
    set.push(0, -12.0);
    m.set_chain_params(COUNT, &set).unwrap();
    assert_eq!(m.chain(COUNT).unwrap().value(0), Some(-12.0));
    let mut bad = ParamSet::default();
    bad.push(999, 1.0);
    assert!(m.set_chain_params(COUNT, &bad).is_err());
    assert!(m.set_chain_params(COUNT + 1, &set).is_err());
    assert!(m.take_chain(COUNT).is_some());
    assert!(m.chain(COUNT).is_none());
}
