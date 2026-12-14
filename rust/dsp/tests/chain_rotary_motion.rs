//! Known answers for the `rotary` cabinet and the `motion` block, at 44.1,
//! 48, 96 and 192 kHz: the rotors' inertia, the Doppler shift and the
//! beaming the radii and patterns imply, the microphones' spread, the
//! cabinet's level at every speed; the moving filter's response, its path
//! and its constant-power image drift.
use note_dsp::chain::*;
use std::f64::consts::TAU;

const RATES: [f64; 4] = [44100.0, 48000.0, 96000.0, 192000.0];

fn block(kind: Kind, values: &[(&str, f64)]) -> BlockSpec {
    let mut b = BlockSpec::new(kind, Field::Attitude);
    for (name, value) in values {
        b = b.with(name, None, *value).unwrap();
    }
    b
}
fn chain(b: BlockSpec, rate: f64) -> Chain {
    Chain::prepare(
        &ChainSpec {
            blocks: vec![b],
            seed: 11,
        },
        rate,
    )
    .unwrap()
}
fn sine(hz: f64, rate: f64, a: f64) -> impl Fn(usize) -> [f32; 2] {
    move |n| {
        let v = (a * (TAU * hz * n as f64 / rate).sin()) as f32;
        [v, v]
    }
}
fn run(c: &mut Chain, input: impl Fn(usize) -> [f32; 2], frames: usize) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|n| c.process(input(n), &Keys::NONE))
        .collect()
}
fn db(x: f64) -> f64 {
    20.0 * x.log10()
}
/// RMS of channel `ch` in consecutive windows of `window` frames.
fn envelope(y: &[[f32; 2]], ch: usize, window: usize) -> Vec<f64> {
    y.chunks_exact(window)
        .map(|w| (w.iter().map(|s| f64::from(s[ch]).powi(2)).sum::<f64>() / window as f64).sqrt())
        .collect()
}
/// Instantaneous frequency by interpolated rising zero crossings.
fn crossing_frequencies(x: &[f64], rate: f64) -> Vec<f64> {
    let mut crossings = Vec::new();
    for n in 1..x.len() {
        if x[n - 1] < 0.0 && x[n] >= 0.0 {
            crossings.push(n as f64 - 1.0 + x[n - 1] / (x[n - 1] - x[n]));
        }
    }
    crossings.windows(2).map(|w| rate / (w[1] - w[0])).collect()
}
/// A deterministic white noise source.
fn noise(seed: u64) -> impl Fn(usize) -> [f32; 2] {
    move |n| {
        let mut x = (n as u64 ^ seed)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(0x632B_E59B_D9B4_E019);
        x ^= x >> 29;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x ^= x >> 32;
        let v = ((x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32 * 0.3;
        [v, v]
    }
}

#[test]
fn rotary_rotors_follow_their_own_inertia_up_and_down() {
    for rate in RATES {
        let (horn_rise, horn_fall, drum_rise, drum_fall) = (0.3, 0.6, 1.7, 2.2);
        let mut c = chain(
            block(
                Kind::Rotary,
                &[
                    ("speed", 0.0),
                    ("horn_rise", horn_rise),
                    ("horn_fall", horn_fall),
                    ("drum_rise", drum_rise),
                    ("drum_fall", drum_fall),
                ],
            ),
            rate,
        );
        let [drum_slow, horn_slow] = c.rotor_rates(0).unwrap().0;
        assert_eq!((drum_slow, horn_slow), (0.67, 0.8), "starts at slow");
        // Up: the rates rise toward fast from the frame the switch flips.
        c.set(0, 1.0).unwrap();
        let mut flipped = None;
        let mut trace = Vec::new();
        for n in 0..(rate * 12.0) as usize {
            c.process([0.0; 2], &Keys::NONE);
            let (rates, fast) = c.rotor_rates(0).unwrap();
            if fast && flipped.is_none() {
                flipped = Some(n);
            }
            trace.push(rates);
        }
        let at = flipped.unwrap();
        // The speed glides 20 ms; the switch flips once it passes 0.55.
        assert!((at as f64 / rate) < 0.03, "{rate}: flipped at {at}");
        for (rotor, tau, from, to) in [(1, horn_rise, 0.8, 6.75), (0, drum_rise, 0.67, 5.7)] {
            let i = at + (tau * rate) as usize;
            let expected = to - (to - from) * (-1.0f64).exp();
            let got = trace[i][rotor];
            assert!(
                (got - expected).abs() < 0.01 * (to - from),
                "{rate}: rotor {rotor} one time constant up: {got} vs {expected}"
            );
        }
        // The horn is at speed (95 %) long before the drum.
        let reach = |rotor: usize, from: f64, to: f64| {
            trace
                .iter()
                .position(|r| r[rotor] >= from + 0.95 * (to - from))
                .unwrap() as f64
                / rate
        };
        let (horn_at, drum_at) = (reach(1, 0.8, 6.75), reach(0, 0.67, 5.7));
        assert!(horn_at < 1.0 && drum_at > 4.5, "{horn_at} {drum_at}");
        // Down: the fall time constants.
        c.set(0, 0.0).unwrap();
        let mut trace = Vec::new();
        let mut flipped = None;
        for n in 0..(rate * 3.0) as usize {
            c.process([0.0; 2], &Keys::NONE);
            let (rates, fast) = c.rotor_rates(0).unwrap();
            if !fast && flipped.is_none() {
                flipped = Some(n);
            }
            trace.push(rates);
        }
        let at = flipped.unwrap();
        let start = trace[at];
        for (rotor, tau, to) in [(1, horn_fall, 0.8), (0, drum_fall, 0.67)] {
            let i = at + (tau * rate) as usize;
            let expected = to + (start[rotor] - to) * (-1.0f64).exp();
            let got = trace[i][rotor];
            assert!(
                (got - expected).abs() < 0.01 * (start[rotor] - to),
                "{rate}: rotor {rotor} one time constant down: {got} vs {expected}"
            );
        }
    }
}

#[test]
fn rotary_speed_switch_holds_between_its_thresholds() {
    let mut c = chain(block(Kind::Rotary, &[("speed", 0.5)]), 48000.0);
    run(&mut c, |_| [0.0; 2], 4800);
    assert!(!c.rotor_rates(0).unwrap().1, "0.5 from slow stays slow");
    c.set(0, 0.6).unwrap();
    run(&mut c, |_| [0.0; 2], 4800);
    assert!(c.rotor_rates(0).unwrap().1, "0.6 is fast");
    c.set(0, 0.5).unwrap();
    run(&mut c, |_| [0.0; 2], 4800);
    assert!(c.rotor_rates(0).unwrap().1, "0.5 from fast stays fast");
    c.set(0, 0.4).unwrap();
    run(&mut c, |_| [0.0; 2], 4800);
    assert!(!c.rotor_rates(0).unwrap().1, "0.4 is slow");
}

#[test]
fn rotary_doppler_is_the_horn_mouths_speed_over_the_speed_of_sound() {
    for rate in RATES {
        let horn = 6.75;
        let mut c = chain(
            block(
                Kind::Rotary,
                &[
                    ("speed", 1.0),
                    ("reflection", 0.0),
                    ("width", 0.0),
                    ("horn_fast", horn),
                ],
            ),
            rate,
        );
        let hz = 3000.0;
        let y = run(&mut c, sine(hz, rate, 0.5), (rate * 2.0) as usize);
        let x: Vec<f64> = y[(rate * 0.2) as usize..]
            .iter()
            .map(|s| f64::from(s[0]))
            .collect();
        let f = crossing_frequencies(&x, rate);
        let max = f.iter().cloned().fold(f64::MIN, f64::max);
        let min = f.iter().cloned().fold(f64::MAX, f64::min);
        let expected = 0.15 * TAU * horn / 343.0;
        let measured = (max - min) / 2.0 / hz;
        assert!(
            (measured - expected).abs() < 0.12 * expected,
            "{rate}: ±{:.3} % vs ±{:.3} %",
            measured * 100.0,
            expected * 100.0
        );
        let mean = f.iter().sum::<f64>() / f.len() as f64;
        assert!((mean - hz).abs() < 1.0, "{rate}: no net shift {mean}");
    }
}

#[test]
fn rotary_drum_scoop_beats_six_db_and_horn_beams_deeper() {
    for rate in RATES {
        let turn = 0.5; // Hz, slow and exact
        let mut c = chain(
            block(
                Kind::Rotary,
                &[
                    ("speed", 0.0),
                    ("drum_slow", turn),
                    ("horn_slow", turn),
                    ("doppler", 0.0),
                    ("width", 0.0),
                    ("reflection", 0.0),
                ],
            ),
            rate,
        );
        let window = (rate * 0.02) as usize;
        // 100 Hz plays through the drum alone (the crossover's horn side
        // is 72 dB down there).
        let y = run(&mut c, sine(100.0, rate, 0.5), (rate * 4.5) as usize);
        let e = envelope(&y[(rate * 0.5) as usize..], 0, window);
        let max = e.iter().cloned().fold(f64::MIN, f64::max);
        let min = e.iter().cloned().fold(f64::MAX, f64::min);
        let depth = db(max / min);
        assert!((depth - 6.02).abs() < 0.3, "{rate}: drum {depth:.2} dB");
        // 3 kHz plays through the horn (the drum's side is 46 dB down):
        // 1 at the front; at the back 0.25 through the 2 kHz one-pole
        // (-12 dB, plus its dulling).
        let mut c = chain(
            block(
                Kind::Rotary,
                &[
                    ("speed", 0.0),
                    ("horn_slow", turn),
                    ("drum_slow", turn),
                    ("doppler", 0.0),
                    ("width", 0.0),
                    ("reflection", 0.0),
                ],
            ),
            rate,
        );
        let y = run(&mut c, sine(3000.0, rate, 0.5), (rate * 4.5) as usize);
        let e = envelope(&y[(rate * 0.5) as usize..], 0, window);
        let max = e.iter().cloned().fold(f64::MIN, f64::max);
        let min = e.iter().cloned().fold(f64::MAX, f64::min);
        let a = (-TAU * 2000.0 / rate).exp();
        let w = TAU * 3000.0 / rate;
        let pole = (1.0 - a) / (1.0 + a * a - 2.0 * a * w.cos()).sqrt();
        let expected = db(1.0 / (0.25 * pole));
        let depth = db(max / min);
        assert!(
            (depth - expected).abs() < 0.5,
            "{rate}: horn {depth:.2} dB vs {expected:.2}"
        );
        // The cabinet's walls fill the back in.
        let mut c = chain(
            block(
                Kind::Rotary,
                &[
                    ("speed", 0.0),
                    ("horn_slow", turn),
                    ("drum_slow", turn),
                    ("doppler", 0.0),
                    ("width", 0.0),
                    ("reflection", 1.0),
                ],
            ),
            rate,
        );
        let y = run(&mut c, sine(3000.0, rate, 0.5), (rate * 4.5) as usize);
        let e = envelope(&y[(rate * 0.5) as usize..], 0, window);
        let max = e.iter().cloned().fold(f64::MIN, f64::max);
        let min = e.iter().cloned().fold(f64::MAX, f64::min);
        assert!(db(max / min) < depth - 4.0, "{rate}: reflection fills");
    }
}

#[test]
fn rotary_microphones_spread_and_level_holds_at_every_speed() {
    for rate in RATES {
        let level = |speed: f64, reflection: f64, width: f64| {
            let mut c = chain(
                block(
                    Kind::Rotary,
                    &[
                        ("speed", speed),
                        ("reflection", reflection),
                        ("width", width),
                    ],
                ),
                rate,
            );
            let y = run(&mut c, noise(3), (rate * 3.0) as usize);
            let y = &y[(rate * 0.2) as usize..];
            let l: Vec<f64> = y.iter().map(|s| f64::from(s[0])).collect();
            let r: Vec<f64> = y.iter().map(|s| f64::from(s[1])).collect();
            let power = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64;
            let cross = l.iter().zip(&r).map(|(a, b)| a * b).sum::<f64>() / l.len() as f64;
            let correlation = cross / (power(&l) * power(&r)).sqrt();
            let input = 0.3f64.powi(2) / 3.0;
            (10.0 * (power(&l) / input).log10(), correlation, l == r)
        };
        let (mono, _, same) = level(1.0, 0.4, 0.0);
        assert!(same, "{rate}: width 0 is mono");
        for (speed, reflection) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
            let (db, correlation, _) = level(speed, reflection, 1.0);
            assert!(
                (db - mono).abs() < 1.0,
                "{rate}: speed {speed} reflection {reflection}: {db:.2} dB (mono {mono:.2})"
            );
            if speed > 0.5 {
                assert!(correlation < 0.8, "{rate}: spread {correlation}");
            }
        }
    }
}

#[test]
fn motion_at_rest_is_the_state_variable_lowpass() {
    for rate in RATES {
        for (probe, expected) in [(1000.0, -3.01), (500.0, -0.26), (4000.0, -24.1)] {
            let mut c = chain(
                block(
                    Kind::Motion,
                    &[
                        ("frequency", 1000.0),
                        ("depth", 0.0),
                        ("q", std::f64::consts::FRAC_1_SQRT_2),
                        ("pan", 0.0),
                    ],
                ),
                rate,
            );
            let y = run(&mut c, sine(probe, rate, 0.5), (rate * 0.5) as usize);
            let e = envelope(&y[(rate * 0.25) as usize..], 0, (rate * 0.25) as usize - 1);
            let gain = db(e[0] / (0.5 / 2f64.sqrt()));
            // The bilinear transform's warping pulls the stopband a little
            // further down at 44.1 kHz.
            assert!(
                (gain - expected).abs() < 0.15 + 0.4 * f64::from(probe > 2000.0),
                "{rate}: {probe} Hz {gain:.2} dB vs {expected}"
            );
        }
    }
}

#[test]
fn motion_cutoff_follows_its_sine_and_spread_mirrors_the_right_channel() {
    for rate in RATES {
        let (f0, depth, hz) = (1500.0, 1.5, 0.5);
        let mut c = chain(
            block(
                Kind::Motion,
                &[
                    ("frequency", f0),
                    ("depth", depth),
                    ("rate", hz),
                    ("drift", 0.0),
                    ("spread", 1.0),
                ],
            ),
            rate,
        );
        let mut l = Vec::new();
        for _ in 0..(rate * 4.0) as usize {
            c.process([0.0; 2], &Keys::NONE);
            let [a, b] = c.motion_cutoffs(0).unwrap();
            l.push(a);
            // Half a cycle apart: log-symmetric about f0.
            assert!(((a * b).sqrt() / f0 - 1.0).abs() < 1e-9, "{rate}: {a} {b}");
        }
        let max = l.iter().cloned().fold(f64::MIN, f64::max);
        let min = l.iter().cloned().fold(f64::MAX, f64::min);
        assert!((max / f0 / 2f64.powf(depth) - 1.0).abs() < 1e-3, "{max}");
        assert!((min * 2f64.powf(depth) / f0 - 1.0).abs() < 1e-3, "{min}");
        // One cycle every 1 / rate seconds: the maxima are 2 s apart.
        // The path moves at control points: compare distinct steps.
        let mut steps: Vec<(usize, f64)> = Vec::new();
        for (i, v) in l.iter().enumerate() {
            if steps.last().is_none_or(|s| s.1 != *v) {
                steps.push((i, *v));
            }
        }
        let peaks: Vec<usize> = (1..steps.len() - 1)
            .filter(|&i| steps[i].1 > steps[i - 1].1 && steps[i].1 > steps[i + 1].1)
            .map(|i| steps[i].0)
            .collect();
        assert!(peaks.len() >= 2, "{rate}: {}", peaks.len());
        for w in peaks.windows(2) {
            let period = (w[1] - w[0]) as f64 / rate;
            assert!((period - 1.0 / hz).abs() < 0.01, "{rate}: {period}");
        }
    }
}

#[test]
fn motion_drift_wanders_inside_its_depth_and_the_image_keeps_its_power() {
    for rate in RATES {
        let (f0, depth) = (2000.0, 1.0);
        let mut c = chain(
            block(
                Kind::Motion,
                &[
                    ("frequency", f0),
                    ("depth", depth),
                    ("rate", 0.3),
                    ("drift", 1.0),
                    ("pan", 1.0),
                ],
            ),
            rate,
        );
        let mut path = Vec::new();
        for _ in 0..(rate * 20.0) as usize {
            c.process([0.0; 2], &Keys::NONE);
            path.push(c.motion_cutoffs(0).unwrap()[0]);
        }
        let max = path.iter().cloned().fold(f64::MIN, f64::max);
        let min = path.iter().cloned().fold(f64::MAX, f64::min);
        assert!(
            max <= f0 * 2.0 + 1e-6 && min >= f0 / 2.0 - 1e-6,
            "{min} {max}"
        );
        assert!(max / min > 1.3, "{rate}: it moves ({min:.0}..{max:.0})");
        // A wide-open filter: the image drifts at constant power.
        let mut c = chain(
            block(
                Kind::Motion,
                &[
                    ("frequency", 12000.0),
                    ("depth", 0.0),
                    ("rate", 2.0),
                    ("pan", 1.0),
                ],
            ),
            rate,
        );
        let y = run(&mut c, sine(100.0, rate, 0.5), (rate * 3.0) as usize);
        let window = (rate * 0.05) as usize;
        let (l, r) = (envelope(&y, 0, window), envelope(&y, 1, window));
        let balance: Vec<f64> = l.iter().zip(&r).map(|(a, b)| db(a / b)).collect();
        let swing = balance.iter().cloned().fold(f64::MIN, f64::max)
            - balance.iter().cloned().fold(f64::MAX, f64::min);
        assert!(swing > 6.0, "{rate}: the image moves {swing:.1} dB");
        for (a, b) in l.iter().zip(&r).skip(2) {
            let power = (a * a + b * b) / (2.0 * (0.5f64 / 2f64.sqrt()).powi(2));
            assert!((db(power) / 2.0).abs() < 0.1, "{rate}: power {power}");
        }
    }
}
