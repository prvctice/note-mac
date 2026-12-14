//! When the click lane and each music path reach the monitor. An impulse
//! goes into one lane at frame `AT` (the click lane, an instrument bus, an
//! audio-input bus with its unity profile, the same input bus with a vocal
//! chain) and the monitor output is searched for it.
//!
//! Two measures: the peak (the frame of the largest sample, where a
//! linear-phase filter puts the impulse) and the onset (the first sample
//! above 1e-3, which the output guard's filter ringing pulls a little early).
//!
//! Baseline before alignment (rec/mixer step 1, peak / onset in frames after
//! `AT`; the click is +0 / +0 at every rate):
//!
//! | rate  | instrument bus | input bus    | input bus + vocal chain |
//! |-------|----------------|--------------|-------------------------|
//! | 44.1k | +456 / +419    | +456 / +419  | +730 / +689 (chain 274) |
//! | 48k   | +480 / +444    | +480 / +444  | +759 / +719 (chain 279) |
//! | 96k   | +768 / +735    | +768 / +740  | +1119 / +1084 (chain 351) |
//!
//! That is the bus look-ahead (6 ms) plus the output guard (192 frames),
//! plus the vocal chain's own latency: the click is 9.3 to 10.3 ms ahead of
//! the music, and a vocal chain puts its track further behind.
use note_dsp::{
    biquad::Kind as FilterKind,
    chain::{BlockSpec, Chain, ChainSpec, Field, Kind, SaturationCurve},
    convolver::{Convolver, Impulse, Prepared},
    instrument::{input_bus, BusProfile, Instrument},
    mixer::{Configuration, Mixer, Monitor, Options},
    strip::{Band, Parameters},
    waveshaper::Shaper4x,
};

const AT: usize = 4000;
const FRAMES: usize = 20000;
const RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];

/// The audio-input buses' processing on both hosts
/// (`note_audio_render::input_profile`): unity, no filter, a 1:1 compressor.
fn input_profile() -> BusProfile {
    BusProfile {
        input_gain: 1.0,
        lowpass: None,
        compressor: note_dsp::compressor::Parameters {
            threshold: 0.0,
            knee: 0.0,
            ratio: 1.0,
            attack: 0.003,
            release: 0.25,
        },
        output_gain: 1.0,
    }
}

fn mixer(rate: f64) -> Mixer {
    built(rate, false)
}
fn aligned(rate: f64) -> Mixer {
    built(rate, true)
}
fn built(rate: f64, aligned: bool) -> Mixer {
    let bands = [
        Band {
            kind: FilterKind::Lowshelf,
            frequency: 120.0,
            q: 1.0,
        },
        Band {
            kind: FilterKind::Peaking,
            frequency: 1000.0,
            q: 1.0,
        },
        Band {
            kind: FilterKind::Highshelf,
            frequency: 6000.0,
            q: 1.0,
        },
    ];
    let tracks = [Parameters::default(), Parameters::default()];
    let room = Convolver::new(Prepared::new(Impulse::room(rate, true).unwrap()).unwrap()).unwrap();
    let mut m = Mixer::new_with(
        Configuration {
            rate,
            frame: 0,
            bands,
            tracks: &tracks,
            master: Parameters::default(),
            reverb: 0.0,
            monitor: Monitor {
                volume: 1.0,
                muted: false,
            },
        },
        room,
        // Aligned is the desktop's graph: its output limiter too.
        Options { aligned, limiter: aligned },
    )
    .unwrap();
    for track in 0..2 {
        m.configure_bus(input_bus(track), input_profile(), None)
            .unwrap();
    }
    m
}

/// A vocal-style attitude chain with latency: 2x-oversampled tape
/// saturation (the guard's 4x filters, 192 frames) into a look-ahead
/// limiter (1.5 ms plus its detector). About 5.8 ms at 48 kHz.
fn vocal_chain(rate: f64) -> Box<Chain> {
    let blocks = vec![
        BlockSpec::new(
            Kind::Saturation {
                curve: SaturationCurve::Tape,
                oversampling: 2,
            },
            Field::Attitude,
        )
        .with("drive_db", None, 0.0)
        .unwrap(),
        BlockSpec::new(Kind::Limiter, Field::Attitude),
    ];
    Box::new(Chain::prepare(&ChainSpec { blocks, seed: 1 }, rate).unwrap())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Arrival {
    peak: usize,
    onset: usize,
}

fn arrival(out: &[f32]) -> Arrival {
    let onset = out.iter().position(|x| x.abs() > 1e-3).expect("an onset");
    let peak = out
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap()
        .0;
    Arrival {
        peak: peak - AT,
        onset: onset - AT,
    }
}

/// The lanes the impulse can go into.
#[derive(Clone, Copy, Debug)]
enum Lane {
    Click,
    Instrument,
    Input,
    VocalInput,
}

fn render(mut m: Mixer, lane: Lane) -> Vec<f32> {
    let bus = match lane {
        Lane::Click => None,
        Lane::Instrument => Some(usize::from(Instrument::Glass)),
        Lane::Input | Lane::VocalInput => Some(input_bus(0)),
    };
    if let Some(bus) = bus {
        m.activate(0, bus).unwrap();
    }
    (0..FRAMES)
        .map(|f| {
            let hit = f == AT;
            if hit {
                if let Some(bus) = bus {
                    m.add(0, bus, [0.5, 0.5]).unwrap();
                }
            }
            let click = if hit && bus.is_none() { 0.5 } else { 0.0 };
            m.process([0.0; 2], [click; 2]).unwrap().monitor[0]
        })
        .collect()
}

fn lane_mixer(rate: f64, lane: Lane) -> Mixer {
    let mut m = mixer(rate);
    if let Lane::VocalInput = lane {
        let old = m
            .configure_bus(input_bus(0), input_profile(), Some(vocal_chain(rate)))
            .unwrap();
        assert!(old.is_none());
    }
    m
}

fn measure(rate: f64, lane: Lane) -> Arrival {
    arrival(&render(lane_mixer(rate, lane), lane))
}

#[test]
fn unaligned_mixer_puts_the_click_ahead_of_every_music_path() {
    for rate in RATES {
        let look_ahead = ((0.006_f32 * rate as f32) as usize) + Shaper4x::latency_frames();
        let chain = vocal_chain(rate).latency();
        let click = measure(rate, Lane::Click);
        let instrument = measure(rate, Lane::Instrument);
        let input = measure(rate, Lane::Input);
        let vocal = measure(rate, Lane::VocalInput);
        println!(
            "unaligned {rate}: click {click:?}, instrument {instrument:?}, input {input:?}, \
             vocal input {vocal:?} (chain {chain} frames)"
        );
        assert_eq!(click, Arrival { peak: 0, onset: 0 });
        assert_eq!(instrument.peak, look_ahead);
        assert_eq!(input.peak, look_ahead);
        assert_eq!(vocal.peak, look_ahead + chain);
    }
}

/// A chain with an environment (its bus skips the song environment).
fn environment_chain(rate: f64, decay: f64) -> Box<Chain> {
    let blocks = vec![BlockSpec::new(Kind::Reverb, Field::Environment)
        .with("decay", None, decay)
        .unwrap()
        .with("mix", None, 0.4)
        .unwrap()];
    Box::new(Chain::prepare(&ChainSpec { blocks, seed: 7 }, rate).unwrap())
}

/// A deterministic busy session: two instrument buses, a custom bus with a
/// latency chain, both input buses (one with a vocal chain), external
/// music, input monitoring and clicks, with live swaps of a track's sound
/// (chain, profile and look-ahead), of the song environment and of a
/// custom bus. Every tap of every frame goes into an FNV-1a hash.
fn session_hash(mut m: Mixer, rate: f64) -> u64 {
    let custom = note_dsp::instrument::COUNT;
    let glass = usize::from(Instrument::Glass);
    let rhodes = usize::from(Instrument::Rhodes);
    m.configure_bus(
        custom,
        Instrument::Glass.bus_profile(),
        Some(vocal_chain(rate)),
    )
    .unwrap();
    m.configure_bus(input_bus(0), input_profile(), Some(vocal_chain(rate)))
        .unwrap();
    m.activate(0, glass).unwrap();
    m.activate(1, rhodes).unwrap();
    m.activate(1, custom).unwrap();
    m.activate(0, input_bus(0)).unwrap();
    m.activate(1, input_bus(1)).unwrap();
    m.activate(2, glass).unwrap();
    let mut hash = 0xcbf29ce484222325_u64;
    let mut mix = |x: f32| {
        hash ^= u64::from(x.to_bits());
        hash = hash.wrapping_mul(0x100000001b3);
    };
    let mut seed = 0x2545f491_u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32 / u32::MAX as f32 - 0.5) * 0.4
    };
    let mut retired = Vec::new();
    for f in 0..48_000usize {
        match f {
            9_000 => retired.push(
                m.set_sound(input_bus(0), Instrument::Rhodes.bus_profile(), None)
                    .unwrap(),
            ),
            15_000 => retired.push(
                m.set_environment(Some(environment_chain(rate, 1.5)))
                    .unwrap(),
            ),
            21_000 => retired.push(
                m.set_sound(
                    input_bus(1),
                    input_profile(),
                    Some(environment_chain(rate, 0.8)),
                )
                .unwrap(),
            ),
            27_000 => retired.push(
                m.set_sound(input_bus(0), input_profile(), Some(vocal_chain(rate)))
                    .unwrap(),
            ),
            33_000 => retired.push(m.set_environment(None).unwrap()),
            _ => {}
        }
        while let Some(chain) = m.take_drained() {
            retired.push(Some(chain));
        }
        let burst = (f / 3000) % 2 == 0;
        if burst {
            m.add(0, glass, [noise(), noise()]).unwrap();
            m.add(1, rhodes, [noise(), noise()]).unwrap();
            m.add(2, glass, [noise(), noise()]).unwrap();
        }
        if f % 5 != 0 {
            m.add(1, custom, [noise(), noise()]).unwrap();
            m.add(0, input_bus(0), [noise(), noise()]).unwrap();
            m.add(1, input_bus(1), [noise() * 2.0, noise()]).unwrap();
        }
        let click = if f % 6000 < 40 { 0.5 } else { 0.0 };
        let external = if f % 7 == 0 {
            [noise(), noise()]
        } else {
            [0.0; 2]
        };
        let taps = m
            .process_with_monitor(external, [click; 2], [noise() * 0.1, 0.0])
            .unwrap();
        for x in taps
            .pre_master
            .iter()
            .chain(&taps.monitor)
            .chain(&taps.master_strip)
        {
            mix(*x);
        }
    }
    mix(m.pending_tail_frames() as f32);
    hash
}

/// The flag off is the website's graph: the same session hashes as it did
/// before alignment existed (pinned from rec/mixer step 1, 7cd7bd00). The
/// 96 kHz pin moved once, on purpose: the room reverb's early-reflection
/// cross-feed became 3/48000 s (6 frames at 96 kHz, it was 3), so the room
/// sounds at 96 kHz as it does at 44.1 and 48 (rust/instrument rack_rates).
#[test]
fn unaligned_mixer_is_byte_identical_to_before_alignment() {
    let hashes: Vec<u64> = RATES
        .iter()
        .map(|&rate| session_hash(mixer(rate), rate))
        .collect();
    println!("unaligned session hashes: {hashes:#018x?}");
    assert_eq!(hashes, PINNED_UNALIGNED);
}
const PINNED_UNALIGNED: [u64; 3] = [0x22c03af296353fda, 0x9ce3882818b705ae, 0x32650c138fc8adef];

/// Lanes of one aligned session: Glass on track 0, the unity input bus of
/// track 0, track 1's input bus with the vocal chain and (`over`) a custom
/// instrument bus whose chain adds its latency to the look-ahead.
#[derive(Clone, Copy, Debug)]
enum Path {
    Click,
    Instrument,
    Input,
    VocalInput,
    OverBudget,
}
const PATHS: [Path; 5] = [
    Path::Click,
    Path::Instrument,
    Path::Input,
    Path::VocalInput,
    Path::OverBudget,
];
const CUSTOM: usize = note_dsp::instrument::COUNT;

fn session(rate: f64, over: bool) -> Mixer {
    let mut m = aligned(rate);
    m.configure_bus(input_bus(1), input_profile(), Some(vocal_chain(rate)))
        .unwrap();
    m.activate(0, usize::from(Instrument::Glass)).unwrap();
    m.activate(0, input_bus(0)).unwrap();
    m.activate(1, input_bus(1)).unwrap();
    if over {
        m.configure_bus(
            CUSTOM,
            Instrument::Glass.bus_profile(),
            Some(vocal_chain(rate)),
        )
        .unwrap();
        m.activate(1, CUSTOM).unwrap();
    }
    m
}

fn path_bus(path: Path) -> Option<(usize, usize)> {
    match path {
        Path::Click => None,
        Path::Instrument => Some((0, usize::from(Instrument::Glass))),
        Path::Input => Some((0, input_bus(0))),
        Path::VocalInput => Some((1, input_bus(1))),
        Path::OverBudget => Some((1, CUSTOM)),
    }
}

/// The impulse into `path` of `m`, from frame `AT` on.
fn hit(mut m: Mixer, path: Path) -> (Arrival, Mixer) {
    let out: Vec<f32> = (0..FRAMES)
        .map(|f| {
            let now = f == AT;
            if now {
                if let Some((track, bus)) = path_bus(path) {
                    m.add(track, bus, [0.5, 0.5]).unwrap();
                }
            }
            let click = if now && path_bus(path).is_none() {
                0.5
            } else {
                0.0
            };
            m.process([0.0; 2], [click; 2]).unwrap().monitor[0]
        })
        .collect();
    (arrival(&out), m)
}

#[test]
fn aligned_click_instrument_input_and_vocal_chain_meet_at_the_monitor() {
    for rate in RATES {
        for over in [false, true] {
            let reference = session(rate, over);
            let expected = reference.monitor_latency() as usize;
            let look_ahead = (0.006_f32 * rate as f32) as usize;
            let vocal = vocal_chain(rate).latency();
            // The input buses have no look-ahead, so the vocal chain fits
            // in the instrument look-ahead unless it is longer; a custom
            // bus's chain comes on top of its look-ahead.
            let through = if over {
                look_ahead + vocal
            } else {
                look_ahead.max(vocal)
            };
            // The desktop's output limiter, not the guard.
            let output = note_dsp::mixer::output_latency_frames(
                rate,
                Options {
                    aligned: true,
                    limiter: true,
                },
            );
            assert!(output < Shaper4x::latency_frames());
            assert_eq!(expected, through + output);
            let mut arrivals = Vec::new();
            for path in PATHS {
                if matches!(path, Path::OverBudget) && !over {
                    continue;
                }
                let (arrival, m) = hit(session(rate, over), path);
                if let Some((_, bus)) = path_bus(path) {
                    assert_eq!(m.bus_latency(bus) as usize, expected, "{path:?}");
                }
                arrivals.push((path, arrival));
            }
            println!(
                "aligned {rate} (over budget: {over}), monitor latency {expected}: {arrivals:?}"
            );
            for (path, arrival) in &arrivals {
                assert_eq!(arrival.peak, expected, "{rate} {path:?} peak");
            }
        }
    }
}

/// What a live change does to a steady sine on the monitor.
#[derive(Debug)]
struct Disturbance {
    /// The largest sample-to-sample step over the change, relative to the
    /// larger of the steady sine's before and after.
    step: f32,
    /// The lowest one-period RMS over the change, relative to the lower of
    /// the steady levels before and after (a new sound may be quieter).
    floor: f32,
}

/// A 440 Hz sine into the unity input bus of track 0 and a quieter one into
/// Glass on track 0 (aligned, 48 kHz). `change` runs at frame 12000; the
/// monitor is judged over the 4000 frames after it against the 6000
/// before and the 2000 after those.
fn disturbance(setup: impl FnOnce(&mut Mixer), change: impl FnOnce(&mut Mixer)) -> Disturbance {
    disturbance_in(session(48000.0, false), setup, change)
}
fn disturbance_in(
    mut m: Mixer,
    setup: impl FnOnce(&mut Mixer),
    change: impl FnOnce(&mut Mixer),
) -> Disturbance {
    let rate = 48000.0;
    setup(&mut m);
    let period = rate / 440.0;
    let mut out = Vec::with_capacity(18_000);
    let mut change = Some(change);
    for f in 0..18_000usize {
        if f == 12_000 {
            (change.take().unwrap())(&mut m);
        }
        while m.take_drained().is_some() {}
        let phase = (f as f64 / period * std::f64::consts::TAU).sin() as f32;
        m.add(0, input_bus(0), [0.25 * phase; 2]).unwrap();
        m.add(0, usize::from(Instrument::Glass), [0.02 * phase; 2])
            .unwrap();
        out.push(m.process([0.0; 2], [0.0; 2]).unwrap().monitor[0]);
    }
    let window = period.round() as usize;
    let measure = |range: std::ops::Range<usize>| {
        let step = out[range.clone()]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        let floor = out[range]
            .windows(window)
            .step_by(8)
            .map(|w| (w.iter().map(|x| x * x).sum::<f32>() / window as f32).sqrt())
            .fold(f32::INFINITY, f32::min);
        (step, floor)
    };
    let (step, floor) = measure(6_000..12_000);
    let (changed_step, changed_floor) = measure(12_000..16_000);
    let (after_step, after_floor) = measure(16_000..18_000);
    Disturbance {
        step: changed_step / step.max(after_step),
        floor: changed_floor / floor.min(after_floor),
    }
}

#[test]
fn aligned_live_swaps_re_pad_without_cutting() {
    let rate = 48000.0;
    // The track's sound takes the vocal chain: its path changes, the
    // target does not, and the old path plays out through its own pad.
    let chain = disturbance(
        |_| {},
        |m| {
            assert!(m
                .set_sound(input_bus(0), input_profile(), Some(vocal_chain(rate)))
                .unwrap()
                .is_none());
        },
    );
    // The track's sound starts compressing (it gains the look-ahead).
    let look_ahead = disturbance(
        |_| {},
        |m| {
            m.set_sound(input_bus(0), Instrument::Rhodes.bus_profile(), None)
                .unwrap();
        },
    );
    // A custom bus whose chain is longer than the look-ahead starts: every
    // other path glides to the new target.
    let raised = disturbance(
        |m| {
            m.configure_bus(
                CUSTOM,
                Instrument::Glass.bus_profile(),
                Some(vocal_chain(rate)),
            )
            .unwrap();
        },
        |m| m.warm(CUSTOM),
    );
    // And it stops: they glide back.
    let lowered = disturbance(
        |m| {
            m.configure_bus(
                CUSTOM,
                Instrument::Glass.bus_profile(),
                Some(vocal_chain(rate)),
            )
            .unwrap();
            m.warm(CUSTOM);
        },
        |m| m.deactivate(CUSTOM).unwrap(),
    );
    println!("chain {chain:?}\nlook-ahead {look_ahead:?}\nraised {raised:?}\nlowered {lowered:?}");
    for (name, d) in [("chain", &chain), ("look-ahead", &look_ahead)] {
        // Same-time crossfades: no dip, no step much beyond the sine's (the
        // new profile's gains reach both paths at once, as they do
        // unaligned, where the same look-ahead change steps 7.7x).
        assert!(d.step < 1.25, "{name}: {d:?}");
        assert!(d.floor > 0.9, "{name}: {d:?}");
    }
    for (name, d) in [("raised", &raised), ("lowered", &lowered)] {
        // A glide between two taps: no step (a cut would be about 15x the
        // sine's), a short comb where the taps' phases differ.
        assert!(d.step < 1.5, "{name}: {d:?}");
        assert!(d.floor > 0.05, "{name}: {d:?}");
    }
}
