//! Stems from the mixer (`Mixer::with_mix`): one strip alone, with or
//! without the master stage and the space, lined up with the whole mix.
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::chain::*;
use note_dsp::compressor::Parameters as Comp;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{input_bus, BusProfile, Instrument, COUNT};
use note_dsp::mixer::{Configuration, Mix, Mixer, Monitor, Options, RackPlace};
use note_dsp::strip::{Band, Parameters};

const RATE: f64 = 48000.0;
const DESKTOP: Options = Options {
    aligned: true,
    limiter: true,
};
/// The drums' bus (a custom bus with the drums' fader).
const DRUMS: usize = COUNT + 2;
/// The non-track destination: the drums.
const DRUM_STRIP: usize = 2;

fn unity() -> BusProfile {
    BusProfile {
        input_gain: 1.0,
        lowpass: None,
        compressor: Comp {
            threshold: 0.0,
            knee: 0.0,
            ratio: 1.0,
            attack: 0.003,
            release: 0.25,
        },
        output_gain: 1.0,
    }
}
fn chain(blocks: Vec<BlockSpec>) -> Box<Chain> {
    Box::new(Chain::prepare(&ChainSpec { blocks, seed: 7 }, RATE).unwrap())
}
fn gain(field: Field, db: f64) -> BlockSpec {
    BlockSpec::new(Kind::Gain, field)
        .with("gain_db", None, db)
        .unwrap()
}
fn reverb() -> BlockSpec {
    BlockSpec::new(Kind::Reverb, Field::Environment)
}
fn ducker(track: usize) -> BlockSpec {
    let mut b = BlockSpec::new(
        Kind::Compressor {
            key: KeySource::Track(track),
            detector: Detector::Peak,
        },
        Field::Attitude,
    );
    for (name, value) in [
        ("threshold_db", -30.0),
        ("ratio", 4.0),
        ("knee_db", 0.0),
        ("attack", 0.001),
        ("release", 0.05),
        ("key_decay", 0.05),
    ] {
        b = b.with(name, None, value).unwrap();
    }
    b
}
/// The desktop's graph: the song room at `reverb`, two tracks on their
/// slots and the drums on a bus of their own with the drums' fader.
fn graph(mix: Mix, reverb: f64) -> Mixer {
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
    let profiles: [BusProfile; COUNT] =
        std::array::from_fn(|i| Instrument::from_code(i as u32).unwrap().bus_profile());
    let mut m = Mixer::with_mix(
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
        &profiles,
        DESKTOP,
        mix,
    )
    .unwrap();
    m.configure_bus(DRUMS, unity(), None).unwrap();
    m.activate(DRUM_STRIP, DRUMS).unwrap();
    m.set_bus_fader(Some(DRUMS), 0.8, 0.3, 0.01).unwrap();
    m
}
/// Track 0 through its own reverb (attitude gain, then its environment),
/// track 1 ducked by track 0, both in the song room.
fn arranged(mix: Mix) -> Mixer {
    let mut m = graph(mix, 0.3);
    m.configure_bus(
        input_bus(0),
        unity(),
        Some(chain(vec![gain(Field::Attitude, -3.0), reverb()])),
    )
    .unwrap();
    m.configure_bus(input_bus(1), unity(), Some(chain(vec![ducker(0)])))
        .unwrap();
    for t in 0..2 {
        m.activate(t, input_bus(t)).unwrap();
    }
    m
}
fn tone(n: usize, hz: f32, level: f32) -> f32 {
    level * (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin()
}
/// Track 0 in bursts, track 1 held, the drums a decaying click per beat.
fn feed(m: &mut Mixer, n: usize) -> [f32; 2] {
    let burst = if n % 12000 < 6000 { 1.0 } else { 0.0 };
    let a = tone(n, 220.0, 0.2) * burst;
    let b = tone(n, 330.0, 0.15);
    let d = 0.3 * (-((n % 24000) as f32) / 400.0).exp() * tone(n, 90.0, 1.0);
    m.add(0, input_bus(0), [a, a]).unwrap();
    m.add(1, input_bus(1), [b, -b]).unwrap();
    m.add(DRUM_STRIP, DRUMS, [d, d]).unwrap();
    m.process([0.0; 2], [0.0; 2]).unwrap().pre_master
}
fn stem(strip: usize, space: bool) -> Mix {
    Mix {
        isolate: Some(strip),
        master: false,
        space,
        shared: None,
    }
}
fn run(mut m: Mixer, frames: usize) -> (Vec<[f32; 2]>, Mixer) {
    let out = (0..frames).map(|n| feed(&mut m, n)).collect();
    (out, m)
}

/// The stems with their space (each track, the drums), with the master
/// stage off, add up to the mix while its limiter is idle: the keys still
/// hear every track (track 1 is ducked by track 0 in its stem too), the
/// room is shared out by what goes into it.
#[test]
fn stems_with_their_space_add_up_to_the_mix() {
    const FRAMES: usize = 72000;
    let (mix, mut full) = run(arranged(Mix::FULL), FRAMES);
    assert_eq!(full.take_output_reduction(), 0.0, "the limiter is idle");
    let stems: Vec<Vec<[f32; 2]>> = (0..=DRUM_STRIP)
        .map(|strip| run(arranged(stem(strip, true)), FRAMES).0)
        .collect();
    let mut worst = 0.0f32;
    for (n, frame) in mix.iter().enumerate() {
        for ch in 0..2 {
            let sum: f32 = stems.iter().map(|s| s[n][ch]).sum();
            worst = worst.max((sum - frame[ch]).abs());
        }
    }
    assert!(worst < 1e-5, "{worst}");
    for (strip, s) in stems.iter().enumerate() {
        let peak = s
            .iter()
            .fold(0.0f32, |p, f| p.max(f[0].abs()).max(f[1].abs()));
        assert!(peak > 0.05, "strip {strip} sounds: {peak}");
    }
    // Track 1 alone, unducked, is louder than its stem: its key heard track 0.
    let mut alone = arranged(stem(1, true));
    let mut ducked = 0.0f64;
    let mut open = 0.0f64;
    let mut keyed = arranged(stem(1, true));
    for n in 0..FRAMES {
        let b = tone(n, 330.0, 0.15);
        alone.add(1, input_bus(1), [b, -b]).unwrap();
        open += f64::from(alone.process([0.0; 2], [0.0; 2]).unwrap().pre_master[0]).powi(2);
        ducked += f64::from(feed(&mut keyed, n)[0]).powi(2);
    }
    assert!(ducked < open * 0.9, "{ducked} vs {open}");
}

/// A stem lands on the same frames as the mix, with the master stage on in
/// the mix (a master rack with look-ahead, the limiter) and off in the stem.
#[test]
fn a_stem_lines_up_with_the_mastered_mix() {
    let rack = || {
        Some(chain(vec![BlockSpec::new(Kind::Limiter, Field::Attitude)
            .with("ceiling_db", None, 0.0)
            .unwrap()]))
    };
    let mut full = graph(Mix::FULL, 0.0);
    let mut alone = graph(stem(0, true), 0.0);
    for m in [&mut full, &mut alone] {
        m.configure_bus(input_bus(0), unity(), None).unwrap();
        m.activate(0, input_bus(0)).unwrap();
        m.set_rack(RackPlace::Master, rack()).unwrap();
    }
    assert_eq!(full.monitor_latency(), alone.monitor_latency());
    for n in 0..4800 {
        let x = if n == 1000 { [0.5, 0.25] } else { [0.0; 2] };
        full.add(0, input_bus(0), x).unwrap();
        alone.add(0, input_bus(0), x).unwrap();
        let a = full.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        let b = alone.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "frame {n}");
    }
    // Hot enough to limit: the mix is held under the ceiling, the stem is not.
    let mut hot = graph(stem(0, true), 0.0);
    hot.configure_bus(input_bus(0), unity(), None).unwrap();
    hot.activate(0, input_bus(0)).unwrap();
    hot.set_rack(RackPlace::Master, rack()).unwrap();
    hot.set_rack_enabled(RackPlace::Master, 0, true).unwrap();
    let mut peak = 0.0f32;
    for n in 0..4800 {
        let a = tone(n, 100.0, 1.5);
        hot.add(0, input_bus(0), [a, a]).unwrap();
        peak = peak.max(hot.process([0.0; 2], [0.0; 2]).unwrap().pre_master[0].abs());
    }
    assert!(peak > 1.05, "nothing limits a stem: {peak}");
    assert_eq!(hot.take_output_reduction(), 0.0);
}

/// Dry: no song room, no song environment, none of the chain's own
/// environment; its attitude stays. The dry stem of track 0 is track 0
/// through its attitude alone, in a mix without a room or anything else
/// playing; with its space, the same stem rings on.
#[test]
fn a_dry_stem_keeps_the_attitude_and_drops_every_space() {
    let own = || Some(chain(vec![gain(Field::Attitude, -6.0), reverb()]));
    let mut dry = graph(stem(0, false), 0.5);
    let mut spaced = graph(stem(0, true), 0.5);
    for m in [&mut dry, &mut spaced] {
        m.configure_bus(input_bus(0), unity(), own()).unwrap();
        m.set_environment(Some(chain(vec![reverb()]))).unwrap();
        m.activate(1, Instrument::Glass).unwrap();
    }
    let mut plain = graph(Mix::FULL, 0.0);
    plain
        .configure_bus(
            input_bus(0),
            unity(),
            Some(chain(vec![gain(Field::Attitude, -6.0)])),
        )
        .unwrap();
    for m in [&mut dry, &mut spaced, &mut plain] {
        m.activate(0, input_bus(0)).unwrap();
    }
    let mut ring = 0.0f32;
    let mut heard = 0.0f32;
    for n in 0..48000 {
        let x = if n == 1000 { [0.5, 0.5] } else { [0.0; 2] };
        let mut out = [[0.0f32; 2]; 3];
        for (m, y) in [&mut dry, &mut spaced, &mut plain]
            .into_iter()
            .zip(out.iter_mut())
        {
            m.add(0, input_bus(0), x).unwrap();
            *y = m.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        }
        // Track 1 plays on, in neither stem.
        for m in [&mut dry, &mut spaced] {
            m.add(1, Instrument::Glass, [0.1, 0.1]).unwrap();
        }
        assert_eq!(out[0], out[2], "frame {n}");
        heard = heard.max(out[0][0].abs());
        if n > 3000 {
            ring = ring.max(out[1][0].abs());
        }
    }
    assert!(heard > 0.1, "the dry stem sounds: {heard}");
    assert!(ring > 1e-4, "the stem with its space rings on: {ring}");
}

/// A bus two tracks share (a built-in instrument's) hears only the
/// isolated track in its stem: its compressor is not shared with the other.
#[test]
fn a_shared_bus_hears_only_the_isolated_track() {
    let mut shared = graph(stem(0, true), 0.2);
    let mut alone = graph(Mix::FULL, 0.2);
    shared.activate(0, Instrument::Glass).unwrap();
    shared.activate(1, Instrument::Glass).unwrap();
    alone.activate(0, Instrument::Glass).unwrap();
    for n in 0..24000 {
        let a = tone(n, 220.0, 0.6);
        let b = tone(n, 330.0, 0.6);
        shared.add(0, Instrument::Glass, [a, a]).unwrap();
        shared.add(1, Instrument::Glass, [b, b]).unwrap();
        alone.add(0, Instrument::Glass, [a, a]).unwrap();
        let x = shared.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        let y = alone.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        assert!(
            (x[0] - y[0]).abs() < 1e-6 && (x[1] - y[1]).abs() < 1e-6,
            "frame {n}"
        );
    }
}

/// The whole mix is the default; a strip that does not exist is refused.
#[test]
fn the_whole_mix_is_the_default_and_a_missing_strip_is_refused() {
    assert_eq!(Mix::default(), Mix::FULL);
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let profiles: [BusProfile; COUNT] =
        std::array::from_fn(|i| Instrument::from_code(i as u32).unwrap().bus_profile());
    let band = Band {
        kind: FilterKind::Peaking,
        frequency: 1000.0,
        q: 1.0,
    };
    let refused = Mixer::with_mix(
        Configuration {
            rate: RATE,
            frame: 0,
            bands: [band; 3],
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.2,
            monitor: Monitor {
                volume: 1.0,
                muted: false,
            },
        },
        room,
        &profiles,
        DESKTOP,
        stem(DRUM_STRIP + 1, true),
    );
    assert!(refused.is_err());
}
