//! `make-room-for-the-voice` in the mixer: a "piano" on track 0 carries
//! the attitude, a synthetic voice sings on track 1. While the voice is
//! present the piano's presence band dips by the dynamic EQ and the whole
//! piano by the light duck; when it rests both recover. The piano's own
//! contribution is isolated by rendering the voice alone and subtracting
//! (everything after the buses is linear at these levels).
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::COUNT;
use note_dsp::mixer::{Configuration, Mixer, Monitor};
use note_dsp::strip::{Band, Parameters};
use note_instrument::chain::{character, compile_character, NoFiles};
use std::f64::consts::TAU;

const RATE: f64 = 48000.0;

fn mixer() -> Mixer {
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
    let buses = std::array::from_fn(|code| {
        note_dsp::instrument::Instrument::from_code(code as u32)
            .unwrap()
            .bus_profile()
    });
    Mixer::with_buses(
        Configuration {
            rate: RATE,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.0,
            monitor: Monitor {
                volume: 1.0,
                muted: true,
            },
        },
        room,
        &buses,
    )
    .unwrap()
}
/// The voice sings 0.5-1.5 s and 2.5-3.0 s.
fn singing(t: f64) -> bool {
    (0.5..1.5).contains(&t) || (2.5..3.0).contains(&t)
}
fn voice(t: f64) -> f32 {
    if !singing(t) {
        return 0.0;
    }
    // A vowel-ish tone: 220 Hz with formants near 700 Hz and 2.4 kHz.
    let f0 = 220.0 * (1.0 + 0.004 * (TAU * 5.5 * t).sin());
    let mut v = 0.0;
    for k in 1..=14 {
        let f = f0 * k as f64;
        let formant = (-((f - 700.0) / 300.0).powi(2)).exp()
            + 0.6 * (-((f - 2400.0) / 500.0).powi(2)).exp()
            + 0.05;
        v += formant * (TAU * f * t).sin() / k as f64;
    }
    (0.08 * v) as f32
}
fn piano(t: f64) -> f32 {
    (0.05 * (TAU * 200.0 * t).sin()
        + 0.03 * (TAU * 2500.0 * t).sin()
        + 0.02 * (TAU * 8000.0 * t).sin()) as f32
}
fn amplitude(x: &[f64], hz: f64) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for (n, v) in x.iter().enumerate() {
        let (a, b) = (TAU * hz * n as f64 / RATE).sin_cos();
        s += v * a;
        c += v * b;
    }
    2.0 * s.hypot(c) / x.len() as f64
}

#[test]
fn the_piano_makes_room_while_the_voice_sings_and_recovers_after() {
    let room = compile_character(character("make-room-for-the-voice").unwrap()).unwrap();
    let profile = note_dsp::instrument::Instrument::Piano.bus_profile();
    let (piano_bus, voice_bus) = (COUNT, COUNT + 1);
    let n = (4.2 * RATE) as usize;
    let render = |with_piano: bool| -> (Vec<f64>, Vec<(f64, f64)>) {
        let mut m = mixer();
        let chain = room.prepare(RATE, room.info().axes, &NoFiles).unwrap();
        m.configure_bus(piano_bus, profile, Some(chain)).unwrap();
        m.configure_bus(
            voice_bus,
            note_dsp::instrument::Instrument::Glass.bus_profile(),
            None,
        )
        .unwrap();
        m.activate(0, piano_bus).unwrap();
        m.activate(1, voice_bus).unwrap();
        let mut out = Vec::with_capacity(n);
        let mut meters = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f64 / RATE;
            if with_piano {
                let p = piano(t);
                m.add(0, piano_bus, [p, p]).unwrap();
            }
            let v = voice(t);
            m.add(1, voice_bus, [v, v]).unwrap();
            let taps = m.process([0.0; 2], [0.0; 2]).unwrap();
            out.push(f64::from(taps.master_strip[0]));
            let chain = m.chain(piano_bus).unwrap();
            meters.push((
                chain.reduction(0, Some(0)).unwrap(),
                chain.reduction(1, None).unwrap(),
            ));
        }
        assert_eq!(m.key_cycles(), 0);
        (out, meters)
    };
    let (both, meters) = render(true);
    let (alone, _) = render(false);
    let piano_out: Vec<f64> = both.iter().zip(&alone).map(|(a, b)| a - b).collect();
    let window = |t0: f64, t1: f64| &piano_out[(t0 * RATE) as usize..(t1 * RATE) as usize];
    let level = |t0: f64, t1: f64, hz: f64| 20.0 * amplitude(window(t0, t1), hz).log10();
    let quiet = (0.2, 0.45);
    let sung = (0.9, 1.4);
    let rested = (2.3, 2.48);
    let dip = |hz: f64, w: (f64, f64)| level(w.0, w.1, hz) - level(quiet.0, quiet.1, hz);
    let (low, presence, air) = (dip(200.0, sung), dip(2500.0, sung), dip(8000.0, sung));
    let at = |t: f64| meters[(t * RATE) as usize];
    println!(
        "voice present: 200 Hz {low:.2} dB, 2.5 kHz {presence:.2} dB, 8 kHz {air:.2} dB; meters band {:.2} duck {:.2}",
        at(1.2).0, at(1.2).1
    );
    // The presence band dips more than the rest; the rest dips only by
    // the light duck, the same at 200 Hz and 8 kHz.
    assert!(
        presence < low - 1.5,
        "presence band dips: {presence} vs {low}"
    );
    assert!((-4.0..-0.5).contains(&low), "a light overall duck: {low}");
    assert!(
        (low - air).abs() < 0.5,
        "outside the band only the duck: {low} vs {air}"
    );
    // Recovered when the voice rests.
    for hz in [200.0, 2500.0, 8000.0] {
        assert!(
            dip(hz, rested).abs() < 0.3,
            "{hz} Hz recovers: {}",
            dip(hz, rested)
        );
    }
    // The meters follow the voice's envelope: on while it sings (after the
    // attack), back to rest within a second of it stopping, on again.
    let on = |t: f64| at(t).0 < -1.0 && at(t).1 < -0.5;
    let off = |t: f64| at(t).0 > -0.2 && at(t).1 > -0.2;
    for t in [0.45, 0.7, 1.45, 2.48, 2.9, 4.1] {
        println!("  {t}: band {:.2} duck {:.2}", at(t).0, at(t).1);
    }
    assert!(off(0.45) && on(0.7) && on(1.45) && off(2.48) && on(2.9) && off(4.1));
    let onset = (0.5 * RATE) as usize;
    let attack = meters[onset..]
        .iter()
        .position(|m| m.0 < 0.5 * at(1.2).0)
        .unwrap() as f64
        / RATE;
    assert!(
        attack < 0.08,
        "the band follows within its attack: {attack} s"
    );
}
