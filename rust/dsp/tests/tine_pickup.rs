//! Known answers for the tine family's electric-piano parts: the pickup
//! curve (unit slope at rest, the second-harmonic coefficient its Taylor
//! series predicts, folding over the pole), the damper (silent until the
//! key up, a thump after it, none on a stop) and the tonebar (a second sine
//! near the tone that beats with it at their difference). A profile without
//! them renders the hand-written Rhodes bit for bit (pinned in
//! `rhodes_ice_render_golden.rs`).
#[path = "golden/rhodes_ice.rs"]
mod golden;
use golden::*;
use note_dsp::blocks::{Filter, Stages};
use note_dsp::rhodes::{Damper, Pickup, Tonebar, REED_OFFSET};
use std::f64::consts::TAU;

/// Harmonic `h` amplitude of `x` (a whole number of periods of `f0`).
fn harmonic(x: &[f64], f0: f64, h: f64, rate: f64) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for (n, v) in x.iter().enumerate() {
        let (a, b) = (TAU * f0 * h * n as f64 / rate).sin_cos();
        s += v * a;
        c += v * b;
    }
    2.0 * s.hypot(c) / x.len() as f64
}

#[test]
fn the_pickup_has_unit_slope_at_rest_and_its_taylor_second_harmonic() {
    for offset in [0.2f32, 0.4, 1.0 / 3f32.sqrt(), 0.8, 1.5, 3.0] {
        for reed in [0.0f32, 0.5, 1.0] {
            let p = Pickup { offset, reed, emf: false };
            assert!(p.valid());
            assert!(p.shape(0.0).abs() < 1e-6, "{}", p.shape(0.0));
            let e = 1e-3f32;
            let slope = (p.shape(e) - p.shape(-e)) / (2.0 * e);
            assert!(
                (slope - 1.0).abs() < 2e-3,
                "offset {offset} reed {reed}: {slope}"
            );
            // u + c2 u^2: magnetic c2 = (6 o^2 - 2) / (4 o (1 + o^2)), the
            // reed's (20 r^4 - 12) / (8 r (1 + r^4)) at r = max(o, 0.4). A
            // small swing a sin(wt) has h2 / h1 = |c2| a / 2.
            let o = f64::from(offset);
            let c2m = (6.0 * o * o - 2.0) / (4.0 * o * (1.0 + o * o));
            let r = o.max(f64::from(REED_OFFSET));
            let c2r = (20.0 * r.powi(4) - 12.0) / (8.0 * r * (1.0 + r.powi(4)));
            let c2 = (1.0 - f64::from(reed)) * c2m + f64::from(reed) * c2r;
            let a = 0.01;
            let x: Vec<f64> = (0..4800)
                .map(|n| f64::from(p.shape((a * (TAU * n as f64 / 480.0).sin()) as f32)))
                .collect();
            let (h1, h2) = (
                harmonic(&x, 100.0, 1.0, 48000.0),
                harmonic(&x, 100.0, 2.0, 48000.0),
            );
            assert!((h1 / a - 1.0).abs() < 2e-3, "{h1}");
            assert!(
                (h2 / h1 - (c2 * a / 2.0).abs()).abs() < 2e-5 + 0.02 * (c2 * a / 2.0).abs(),
                "offset {offset} reed {reed}: h2/h1 {} vs {}",
                h2 / h1,
                (c2 * a / 2.0).abs()
            );
        }
    }
    // The magnetic curve peaks where the tine is over the pole (u = offset)
    // and folds past it.
    let p = Pickup {
        offset: 0.5,
        reed: 0.0,
        emf: false,
    };
    let top = p.shape(0.5);
    assert!(p.shape(0.45) < top && p.shape(0.55) < top);
    assert!((top - (1.0 - 1.0 / 1.25) / (2.0 * 0.5 / (1.25 * 1.25))).abs() < 1e-5);
    // The reed folds over its slot sooner and harder: past its offset the
    // output turns back down.
    let r = Pickup {
        offset: 0.6,
        reed: 1.0,
        emf: false,
    };
    assert!(r.shape(0.6) > r.shape(0.9));
    assert!(!Pickup {
        offset: 0.1,
        reed: 0.0,
        emf: false,
    }
    .valid());
    assert!(!Pickup {
        offset: 0.5,
        reed: 1.5,
        emf: false,
    }
    .valid());
}

/// Bark grows with the swing: harmonics 2-5 rise against the fundamental
/// as the drive into the pickup rises, more for the reed.
#[test]
fn the_pickup_barks_more_as_the_swing_grows() {
    let ladder = |p: Pickup, a: f64| -> f64 {
        let x: Vec<f64> = (0..4800)
            .map(|n| f64::from(p.shape((a * (TAU * n as f64 / 480.0).sin()) as f32)))
            .collect();
        let h1 = harmonic(&x, 100.0, 1.0, 48000.0);
        let upper: f64 = (2..=5)
            .map(|h| harmonic(&x, 100.0, h as f64, 48000.0).powi(2))
            .sum();
        10.0 * (upper / (h1 * h1)).log10()
    };
    for reed in [0.0f32, 1.0] {
        let p = Pickup { offset: 0.7, reed, emf: false };
        let (soft, mid, hard) = (ladder(p, 0.05), ladder(p, 0.2), ladder(p, 0.6));
        assert!(
            soft < mid - 8.0 && mid < hard - 6.0,
            "reed {reed}: {soft} {mid} {hard}"
        );
    }
    let em = ladder(
        Pickup {
            offset: 0.7,
            reed: 0.0,
        emf: false,
        },
        0.2,
    );
    let reed = ladder(
        Pickup {
            offset: 0.7,
            reed: 1.0,
        emf: false,
        },
        0.2,
    );
    assert!(reed > em + 3.0, "{reed} vs {em}");
}

fn engine(rate: f64) -> InstrumentEngine<4> {
    let mut e = InstrumentEngine::<4>::new(rate).unwrap();
    e.prepare_rhodes(&uniforms(rate)).unwrap();
    e
}
fn render(
    profile: TineProfile,
    rate: f64,
    release: Option<f64>,
    stop: Option<f64>,
) -> Vec<[f32; 2]> {
    let params = VoiceParams {
        midi: 60.0,
        velocity: 0.7,
        start_time: 0.01,
        ..VoiceParams::default()
    };
    let mut e = engine(rate);
    e.start_tine(VoiceId(1), params, profile, on(Instrument::Rhodes))
        .unwrap();
    let mut out = Vec::new();
    let frames = (1.2 * rate) as usize;
    let mut l = [0.0f32; 1];
    let mut r = [0.0f32; 1];
    for n in 0..frames {
        let t = n as f64 / rate;
        if release.is_some_and(|at| (at * rate) as usize == n) {
            e.command(Command::Release {
                id: VoiceId(1),
                at: Some(t),
            })
            .unwrap();
        }
        if stop.is_some_and(|at| (at * rate) as usize == n) {
            e.command(Command::Stop { id: VoiceId(1) }).unwrap();
        }
        e.process(&mut l, &mut r).unwrap();
        out.push([l[0], r[0]]);
    }
    out
}
fn rms(x: &[[f32; 2]]) -> f64 {
    (x.iter()
        .map(|s| f64::from(s[0]).powi(2) + f64::from(s[1]).powi(2))
        .sum::<f64>()
        / (2 * x.len().max(1)) as f64)
        .sqrt()
}

#[test]
fn the_damper_lands_at_the_key_up_and_not_on_a_stop() {
    let rate = 48000.0;
    let params = VoiceParams {
        midi: 60.0,
        velocity: 0.7,
        start_time: 0.01,
        ..VoiceParams::default()
    };
    let plain = TineProfile::new(params);
    let damped = TineProfile {
        damper: Some(Damper {
            filter: Filter::new(400.0, 0.9, 0.0),
            gain: 0.5,
        }),
        ..plain
    };
    assert!(damped.valid());
    let up = 0.6;
    let a = render(plain, rate, Some(up), None);
    let b = render(damped, rate, Some(up), None);
    let at = (up * rate) as usize;
    // Identical until the key up.
    assert_eq!(&a[..at], &b[..at]);
    // A thump after it: the difference is the damper alone.
    let thump: Vec<[f32; 2]> = a[at..at + 2400]
        .iter()
        .zip(&b[at..at + 2400])
        .map(|(x, y)| [y[0] - x[0], y[1] - x[1]])
        .collect();
    assert!(rms(&thump) > 1e-3, "{}", rms(&thump));
    // It ends with the burst (60 ms) and leaves nothing.
    let late: Vec<[f32; 2]> = a[at + 3000..]
        .iter()
        .zip(&b[at + 3000..])
        .map(|(x, y)| [y[0] - x[0], y[1] - x[1]])
        .collect();
    assert!(rms(&late) < 1e-6, "{}", rms(&late));
    // A stop (a stolen voice) does not drop the damper.
    let c = render(plain, rate, None, Some(up));
    let d = render(damped, rate, None, Some(up));
    assert_eq!(c, d);
}

#[test]
fn the_tonebar_beats_with_the_tone() {
    let rate = 48000.0;
    let params = VoiceParams {
        midi: 57.0,
        velocity: 0.5,
        start_time: 0.01,
        ..VoiceParams::default()
    };
    let flat = Stages {
        levels: [0.6, 0.6, 0.0, 0.0, 0.0],
        ends: [0.001, 0.0, 0.0, 0.0],
        spans: [0.001, 0.0, 0.0, 0.0],
        count: 1,
    };
    // A 220 Hz note and a bar 2 Hz above it.
    let base = TineProfile {
        pan_mod: None,
        delay_mix: 0.0,
        ..TineProfile::new(params)
    };
    let barred = TineProfile {
        tonebar: Some(Tonebar {
            ratio: 222.0 / 220.0,
            level: flat,
        }),
        ..base
    };
    assert!(barred.valid());
    let a = render(base, rate, None, None);
    let b = render(barred, rate, None, None);
    // The level in 10 ms frames over 0.2-1.2 s, the tone's decay removed
    // by the ratio to the plain voice: it swings at 2 Hz.
    let frame = 480;
    let ratio: Vec<f64> = (0..((1.0 * rate) as usize / frame) - 1)
        .map(|k| {
            let from = (0.2 * rate) as usize + k * frame;
            rms(&b[from..from + frame]) / rms(&a[from..from + frame])
        })
        .collect();
    let mean = ratio.iter().sum::<f64>() / ratio.len() as f64;
    let crossings = ratio
        .windows(2)
        .filter(|w| w[0] < mean && w[1] >= mean)
        .count();
    assert!((1..=3).contains(&crossings), "{crossings} beats in 1 s");
    let (lo, hi) = ratio
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    assert!(20.0 * (hi / lo).log10() > 3.0, "{lo} {hi}");
}
