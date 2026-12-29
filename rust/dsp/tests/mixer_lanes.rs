//! Lanes that move pan, low cut, sends and effects: on time, on the loop's
//! seam, without a click, the same wherever the song's origin falls, and
//! gone again without a trace.
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::chain::*;
use note_dsp::compressor::Parameters as Comp;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{input_bus, BusProfile, Instrument, COUNT};
use note_dsp::mixer::{
    Configuration, Lane, LaneScale, LaneTarget, Mix, Mixer, Monitor, Options, RackPlace,
    SharedChannel, SharedStrip, VolumeProgram, DRUM_SEND,
};
use note_dsp::strip::{Band, Field as StripField, Parameters};

const RATE: f64 = 48000.0;
const DRUMS: usize = COUNT + 2;
/// 120 beats a minute.
const BEAT: usize = 24000;
const PAN: LaneScale = LaneScale::Linear { from: -1.0, to: 1.0 };
const WHOLE: LaneScale = LaneScale::Linear { from: 0.0, to: 1.0 };

/// One track on its slot and the drums, no room.
fn graph() -> Mixer {
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let bands = [
        (FilterKind::Lowshelf, 120.0),
        (FilterKind::Peaking, 1000.0),
        (FilterKind::Highshelf, 6000.0),
    ]
    .map(|(kind, frequency)| Band { kind, frequency, q: 1.0 });
    let profiles: [BusProfile; COUNT] =
        std::array::from_fn(|i| Instrument::from_code(i as u32).unwrap().bus_profile());
    let unity = BusProfile {
        input_gain: 1.0,
        lowpass: None,
        compressor: Comp { threshold: 0.0, knee: 0.0, ratio: 1.0, attack: 0.003, release: 0.25 },
        output_gain: 1.0,
    };
    let mut m = Mixer::with_mix(
        Configuration {
            rate: RATE,
            frame: 0,
            bands,
            tracks: &[Parameters::default()],
            master: Parameters::default(),
            reverb: 0.0,
            monitor: Monitor { volume: 1.0, muted: false },
        },
        room,
        &profiles,
        Options { aligned: true, limiter: true },
        Mix::FULL,
    )
    .unwrap();
    m.configure_bus(input_bus(0), unity, None).unwrap();
    m.activate(0, input_bus(0)).unwrap();
    m.configure_bus(DRUMS, unity, None).unwrap();
    m.activate(1, DRUMS).unwrap();
    m.set_bus_fader(Some(DRUMS), 1.0, 0.0, 0.01).unwrap();
    m
}
fn lane(target: LaneTarget, scale: LaneScale, points: &[[f64; 2]]) -> Lane {
    Lane { target, scale, points: points.to_vec(), rest: 0.0 }
}
fn play(m: &mut Mixer, origin: i64, repeat: f64, lanes: Vec<Lane>) {
    m.set_volume_program(Some(Box::new(VolumeProgram {
        origin,
        beats_per_frame: 1.0 / BEAT as f64,
        repeat,
        glide_beats: 0.016,
        lanes,
        ..Default::default()
    })));
}
/// The mix before the master, `x` on the track and `d` on the drums.
fn step(m: &mut Mixer, x: [f32; 2], d: [f32; 2]) -> [f32; 2] {
    m.add(0, input_bus(0), x).unwrap();
    m.add(1, DRUMS, d).unwrap();
    m.process([0.0; 2], [0.0; 2]).unwrap().master_strip
}
fn sine(n: usize) -> f32 {
    0.3 * (std::f32::consts::TAU * 200.0 * n as f32 / RATE as f32).sin()
}
fn kink(x: &[f32]) -> f32 {
    x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max)
}

/// A ramp is where its curve says on every frame, not a glide behind it.
#[test]
fn a_pan_lane_is_followed_on_time() {
    for drums in [false, true] {
        let mut m = graph();
        let strip = if drums { DRUM_SEND } else { 0 };
        // Every path waits for the slowest: the mix is this much later.
        let late = m.monitor_latency() as usize - m.output_latency();
        play(&mut m, 0, 0.0, vec![lane(LaneTarget::Pan(strip), PAN, &[[0.0, 0.5], [2.0, 1.0]])]);
        for n in 0..2 * BEAT {
            // Only the left: panned to the right it leaves by the cosine.
            let x = [0.5, 0.0];
            let y = if drums { step(&mut m, [0.0; 2], x) } else { step(&mut m, x, [0.0; 2]) };
            if n > 2000 && n < 2 * BEAT - 2000 {
                let pan = (n - late) as f64 / (2 * BEAT) as f64;
                let left = 0.5 * (pan * std::f64::consts::FRAC_PI_2).cos();
                assert!((f64::from(y[0]) - left).abs() < 4e-4, "drums {drums}, frame {n}: {} {left}", y[0]);
            }
        }
    }
}

/// A send and an effect move where their curves are.
#[test]
fn sends_and_effects_follow_their_lanes() {
    let mut m = graph();
    m.add_shared(Box::new(SharedChannel::new(RATE, SharedStrip::new(3)).unwrap()), Mixer::shared_room(1));
    let gain = BlockSpec::new(Kind::Gain, Field::Attitude);
    let spec = ChainSpec { blocks: vec![gain], seed: 1 };
    let (index, param) = spec.params().into_iter().map(|(_, p)| p).enumerate().find(|(_, p)| p.param.name == "gain_db").unwrap();
    let (from, to) = (param.param.min, param.param.max);
    m.set_rack(RackPlace::Shared(3), Some(Box::new(Chain::prepare(&spec, RATE).unwrap()))).unwrap();
    m.set_rack_layout(RackPlace::Shared(3), 9);
    let at = |db: f64| (db - from) / (to - from);
    play(&mut m, 0, 0.0, vec![
        lane(LaneTarget::Send { slot: 0, key: 3 }, WHOLE, &[[1.0, 0.0], [1.001, 1.0]]),
        lane(LaneTarget::Effect { place: RackPlace::Shared(3), layout: 9, index }, LaneScale::Linear { from, to },
            &[[2.0, at(0.0)], [2.001, at(-6.0)]]),
        // For a rack that is not in: nothing.
        lane(LaneTarget::Effect { place: RackPlace::Shared(3), layout: 8, index }, LaneScale::Linear { from, to },
            &[[0.0, 0.0]]),
    ]);
    let mut out = Vec::new();
    for _ in 0..3 * BEAT {
        out.push(step(&mut m, [0.25, 0.25], [0.0; 2])[0]);
    }
    assert!((out[BEAT - 1000] - 0.25).abs() < 1e-5);
    assert!((out[2 * BEAT - 1000] - 0.5).abs() < 1e-4, "{}", out[2 * BEAT - 1000]);
    let halved = 0.25 + 0.25 * 10f32.powf(-6.0 / 20.0);
    assert!((out[3 * BEAT - 10] - halved).abs() < 1e-3, "{} {halved}", out[3 * BEAT - 10]);
    assert!(kink(&out[400..]) < 2e-3, "{}", kink(&out[400..]));
}

/// The seam of a loop, an edit and a lane that goes: each a short glide.
/// Without the lane the strip is back at its own setting, the one asked for
/// meanwhile.
#[test]
fn seams_edits_and_release_do_not_click() {
    let mut m = graph();
    let pans = |a: f64, b: f64| vec![
        lane(LaneTarget::Pan(0), PAN, &[[0.0, a], [1.0, b]]),
        lane(LaneTarget::LowCut(0), LaneScale::LowCut, &[[0.0, 0.0], [1.0, 1.0]]),
    ];
    play(&mut m, 0, 1.0, pans(0.0, 1.0));
    let mut out = Vec::new();
    for n in 0..5 * BEAT {
        match n {
            61_007 => play(&mut m, 0, 1.0, pans(1.0, 0.2)),
            // Heard once the lane lets go.
            70_000 => m.set_strip(0, StripField::Pan, -1.0, 0.01).unwrap(),
            90_011 => play(&mut m, 0, 1.0, Vec::new()),
            _ => {}
        }
        let x = sine(n);
        out.push(step(&mut m, [x, x], [0.0; 2]));
    }
    let end = &out[4 * BEAT..];
    assert!(end.iter().all(|y| y[1].abs() < 1e-6), "all on the left again");
    assert!(end.iter().any(|y| y[0].abs() > 0.5));
    for side in 0..2 {
        let heard: Vec<f32> = out[400..].iter().map(|y| y[side]).collect();
        // The tone's own bend is 4e-4 at 0.6.
        let at = heard.windows(3).enumerate().max_by(|a, b| kink(a.1).total_cmp(&kink(b.1))).unwrap().0;
        assert!(kink(&heard) < 6e-3, "side {side}: {} at {at}", kink(&heard));
    }
}

/// A passage sounds the same wherever its origin falls on the frame clock,
/// from its first loop on, and looped or not.
#[test]
fn a_passage_is_the_same_at_any_origin() {
    let render = |late: usize, repeat: f64| {
        let mut m = graph();
        let mut out = Vec::new();
        let lanes = vec![lane(LaneTarget::Pan(0), PAN, &[[0.0, 0.2], [1.0, 0.9], [2.0, 0.4]])];
        for _ in 0..late {
            step(&mut m, [0.0; 2], [0.0; 2]);
        }
        play(&mut m, late as i64, repeat, lanes);
        for n in 0..2 * BEAT - 300 {
            let x = sine(n);
            out.push(step(&mut m, [x, x], [0.0; 2]));
        }
        out
    };
    let straight = render(0, 0.0);
    for (late, repeat) in [(0, 2.0), (37, 0.0), (1291, 2.0)] {
        let other = render(late, repeat);
        for (n, (a, b)) in straight.iter().zip(&other).enumerate().skip(2000) {
            assert!((a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4, "{late} {repeat} {n}: {a:?} {b:?}");
        }
    }
}

/// A shared channel's volume lane is a gain like any strip's.
#[test]
fn a_shared_channel_has_a_volume_lane() {
    let mut m = graph();
    let mut strip = SharedStrip::new(5);
    strip.sends[0] = 1.0;
    m.add_shared(Box::new(SharedChannel::new(RATE, strip).unwrap()), Mixer::shared_room(1));
    m.set_volume_program(Some(Box::new(VolumeProgram {
        beats_per_frame: 1.0 / BEAT as f64,
        shared: vec![(5, vec![[0.0, 1.0], [2.0, 0.0]])],
        ..Default::default()
    })));
    for n in 0..2 * BEAT {
        let y = step(&mut m, [0.25, 0.25], [0.0; 2])[0];
        if n > 3000 {
            let gain = 1.0 - n as f32 / (2 * BEAT) as f32;
            assert!((y - 0.25 - 0.25 * gain).abs() < 1e-4, "frame {n}: {y}");
        }
    }
}
