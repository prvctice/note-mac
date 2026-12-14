//! Known-answer tests for the effect blocks a 1970s studio rack holds
//! (`phaser`, `flanger`, `spring`, `amp`, `crush`), at 44.1, 48 and
//! 96 kHz (192 where the block is cheap enough to test there): each
//! measures the effect itself (where the notches sit and move, the comb's
//! spacing, the chirp, the harmonics, the images) against the math it
//! implements, and holds each block to the chain's rules (mix 0 is the
//! input bit for bit, silence stays silence, every extreme stays bounded,
//! moving a control never clicks).
use note_dsp::chain::*;
use std::f64::consts::TAU;

const RATES: [f64; 4] = [44100.0, 48000.0, 96000.0, 192000.0];

fn block(kind: Kind, field: Field, values: &[(&str, f64)]) -> BlockSpec {
    let mut b = BlockSpec::new(kind, field);
    for (name, value) in values {
        b = b.with(name, None, *value).unwrap();
    }
    b
}
fn chain(blocks: Vec<BlockSpec>, rate: f64) -> Chain {
    Chain::prepare(&ChainSpec { blocks, seed: 7 }, rate).unwrap()
}
fn run(chain: &mut Chain, input: impl Fn(usize) -> [f32; 2], frames: usize) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|n| chain.process(input(n), &Keys::NONE))
        .collect()
}
fn left(y: &[[f32; 2]]) -> Vec<f64> {
    y.iter().map(|s| f64::from(s[0])).collect()
}
fn right(y: &[[f32; 2]]) -> Vec<f64> {
    y.iter().map(|s| f64::from(s[1])).collect()
}
fn db(x: f64) -> f64 {
    20.0 * x.max(1e-30).log10()
}
fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
fn sine(hz: f64, rate: f64, a: f64) -> impl Fn(usize) -> [f32; 2] {
    move |n| {
        let v = (a * (TAU * hz * n as f64 / rate).sin()) as f32;
        [v, v]
    }
}
/// Least-squares amplitude of a sinusoid at `hz` over `x`.
fn amplitude(x: &[f64], hz: f64, rate: f64) -> f64 {
    let (mut ss, mut sc, mut cc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (n, y) in x.iter().enumerate() {
        let (s, c) = (TAU * hz * n as f64 / rate).sin_cos();
        ss += s * s;
        sc += s * c;
        cc += c * c;
        ys += y * s;
        yc += y * c;
    }
    let det = ss * cc - sc * sc;
    let a = (ys * cc - yc * sc) / det;
    let b = (yc * ss - ys * sc) / det;
    a.hypot(b)
}
/// |DFT| of `x` at `hz` (the frequency response, for an impulse response).
fn response(x: &[f64], hz: f64, rate: f64) -> f64 {
    let w = TAU * hz / rate;
    let (mut re, mut im) = (0.0, 0.0);
    for (n, v) in x.iter().enumerate() {
        let (s, c) = (w * n as f64).sin_cos();
        re += v * c;
        im -= v * s;
    }
    re.hypot(im)
}
/// Deterministic white noise in -a..a.
fn noise(seed: u64, a: f64) -> impl Fn(usize) -> [f32; 2] {
    move |n| {
        let mut s = (n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seed;
        s ^= s >> 31;
        s = s.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        s ^= s >> 29;
        let l = (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        s = s.wrapping_mul(0x94D0_49BB_1331_11EB);
        s ^= s >> 32;
        let r = (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        [(a * l) as f32, (a * r) as f32]
    }
}
/// Local minima of `db` along `hz` deeper than `floor` dB, refined.
fn notches(hz: &[f64], level: &[f64], floor: f64) -> Vec<f64> {
    (1..hz.len() - 1)
        .filter(|&i| level[i] < level[i - 1] && level[i] <= level[i + 1] && level[i] < floor)
        .map(|i| hz[i])
        .collect()
}
/// A log-spaced grid from `low` to `high`, `per_octave` points an octave.
fn grid(low: f64, high: f64, per_octave: f64) -> Vec<f64> {
    let n = ((high / low).log2() * per_octave) as usize;
    (0..=n)
        .map(|i| low * (i as f64 / per_octave).exp2())
        .collect()
}
/// The largest second difference (a click's mark) over `x`.
fn kink(x: &[f64]) -> f64 {
    x.windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0, f64::max)
}
/// The chain's output for an impulse (the left channel).
fn impulse_response(c: &mut Chain, frames: usize) -> Vec<f64> {
    left(&run(
        c,
        |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
        frames,
    ))
}

// ---------------------------------------------------------------- phaser

fn phaser(rate: f64, stages: u8, values: &[(&str, f64)]) -> Chain {
    chain(
        vec![block(Kind::Phaser { stages }, Field::Attitude, values)],
        rate,
    )
}

#[test]
fn phaser_has_stages_over_two_notches_where_the_all_pass_math_puts_them() {
    for rate in RATES {
        for stages in PHASER_STAGES {
            for centre in [300.0, 1000.0] {
                let mut c = phaser(rate, stages, &[("depth", 0.0), ("centre", centre)]);
                let ir = impulse_response(&mut c, (rate * 0.1) as usize);
                let hz = grid(20.0, 0.45 * rate, 96.0);
                let level: Vec<f64> = hz.iter().map(|f| db(response(&ir, *f, rate))).collect();
                let found = notches(&hz, &level, -30.0);
                let expected = phaser_notches(stages, centre, rate);
                assert_eq!(
                    found.len(),
                    usize::from(stages / 2),
                    "{rate} {stages} {centre}: {found:?} vs {expected:?}"
                );
                for (f, e) in found.iter().zip(&expected) {
                    // The grid is 1/96 octave: within 0.8 %.
                    assert!((f / e - 1.0).abs() < 0.008, "{rate} {stages}: {f} vs {e}");
                }
                // Between the notches the sum is whole (at most 0.1 dB off),
                // and nowhere louder than the input.
                let peak = level.iter().copied().fold(f64::MIN, f64::max);
                assert!(peak < 0.01 && peak > -0.1, "{rate} {stages}: peak {peak}");
            }
        }
    }
}

#[test]
fn phaser_corner_sweeps_its_octaves_exponentially_and_the_notch_follows() {
    for rate in RATES {
        let (centre, depth, hz) = (800.0, 2.0, 0.5);
        let mut c = phaser(
            rate,
            4,
            &[("centre", centre), ("depth", depth), ("rate", hz)],
        );
        // The meter over two cycles, every 16 frames.
        let mut corners = Vec::new();
        let mut y = Vec::new();
        let probe_hz = phaser_notches(4, centre / 2.0, rate)[0];
        let probe = sine(probe_hz, rate, 0.5);
        for k in 0..(4.0 * rate / 16.0) as usize {
            for i in 0..16 {
                y.push(c.process(probe(k * 16 + i), &Keys::NONE));
            }
            corners.push(c.phaser_frequency(0).unwrap());
        }
        let low = corners.iter().copied().fold(f64::MAX, f64::min);
        let high = corners.iter().copied().fold(f64::MIN, f64::max);
        assert!(
            (low / (centre / 2.0) - 1.0).abs() < 0.002,
            "{rate}: low {low}"
        );
        assert!(
            (high / (centre * 2.0) - 1.0).abs() < 0.002,
            "{rate}: high {high}"
        );
        // Exponential: log2 of the corner follows the rounded triangle, so
        // at a quarter cycle from the bottom it is at the centre.
        let per_cycle = rate / hz / 16.0;
        let bottom = corners.iter().position(|v| *v < low * 1.0001).unwrap();
        let quarter = corners[bottom + (per_cycle / 4.0).round() as usize];
        assert!((quarter / centre - 1.0).abs() < 0.03, "{rate}: {quarter}");
        // The probe sits on the lowest notch at the bottom of the sweep:
        // the output there falls 30 dB under the input, and the probe is
        // back to within 3 dB of whole away from it.
        let l = left(&y);
        let window = (rate * 0.02) as usize;
        let levels: Vec<f64> = l
            .chunks(window)
            .map(|w| db(rms(w) * 2f64.sqrt() / 0.5))
            .collect();
        let floor = levels[5..].iter().copied().fold(f64::MAX, f64::min);
        let top = levels[5..].iter().copied().fold(f64::MIN, f64::max);
        assert!(floor < -30.0, "{rate}: deepest {floor:.1} dB");
        assert!(top > -3.0, "{rate}: loudest {top:.1} dB");
    }
}

#[test]
fn phaser_spread_moves_the_right_side_half_a_cycle_behind() {
    let rate = 48000.0;
    let (centre, depth, hz) = (800.0, 2.0, 1.0);
    let probe_hz = phaser_notches(4, centre / 2.0, rate)[0];
    let mut c = phaser(
        rate,
        4,
        &[
            ("centre", centre),
            ("depth", depth),
            ("rate", hz),
            ("spread", 1.0),
        ],
    );
    let y = run(&mut c, sine(probe_hz, rate, 0.5), (rate * 2.0) as usize);
    let window = (rate * 0.01) as usize;
    let quietest = |x: Vec<f64>| -> f64 {
        let levels: Vec<f64> = x[(rate * 1.0) as usize..].chunks(window).map(rms).collect();
        let i = levels
            .iter()
            .enumerate()
            .fold(
                (0, f64::MAX),
                |b, (i, v)| if *v < b.1 { (i, *v) } else { b },
            )
            .0;
        (i * window) as f64 / rate
    };
    let (l, r) = (quietest(left(&y)), quietest(right(&y)));
    let apart = ((r - l).rem_euclid(1.0 / hz) * hz - 0.5).abs();
    assert!(apart < 0.03, "left dips at {l:.3} s, right at {r:.3} s");
}

#[test]
fn phaser_at_mix_zero_is_the_input_and_silence_stays_silent() {
    for rate in RATES {
        let mut c = phaser(rate, 8, &[("mix", 0.0), ("feedback", 0.9)]);
        let input = noise(3, 0.5);
        let y = run(&mut c, &input, (rate * 0.2) as usize);
        for (n, s) in y.iter().enumerate() {
            assert_eq!(*s, input(n), "{rate} {n}");
        }
        let mut c = phaser(rate, 8, &[("feedback", -0.9), ("depth", 6.0)]);
        let y = run(&mut c, |_| [0.0, 0.0], (rate * 0.5) as usize);
        assert!(y.iter().all(|s| *s == [0.0, 0.0]), "{rate}");
        // After sound, the tail ends in exact zeros (no denormal crawl).
        let mut c = phaser(rate, 8, &[("feedback", 0.9)]);
        run(&mut c, noise(5, 0.5), (rate * 0.2) as usize);
        let tail = c.tail_frames() as usize;
        assert!(tail < (rate * 8.0) as usize, "{rate}: tail {tail}");
        let y = run(&mut c, |_| [0.0, 0.0], tail + 64);
        let last = y.iter().rposition(|s| *s != [0.0, 0.0]).unwrap_or(0);
        assert!(
            last < tail,
            "{rate}: sounds at {last} of a {tail}-frame tail"
        );
    }
}

#[test]
fn phaser_stays_bounded_at_every_extreme() {
    for rate in RATES {
        for stages in PHASER_STAGES {
            for (fb, depth, centre, hz) in [
                (0.9, 6.0, 4000.0, 10.0),
                (-0.9, 6.0, 100.0, 10.0),
                (0.9, 0.0, 4000.0, 0.02),
                (-0.9, 3.0, 2000.0, 3.0),
            ] {
                let mut c = phaser(
                    rate,
                    stages,
                    &[
                        ("feedback", fb),
                        ("depth", depth),
                        ("centre", centre),
                        ("rate", hz),
                    ],
                );
                let y = run(&mut c, noise(9, 1.0), (rate * 0.5) as usize);
                let peak = y
                    .iter()
                    .flat_map(|s| s.iter())
                    .fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(
                    peak.is_finite() && peak < 4.0,
                    "{rate} {stages} {fb}: {peak}"
                );
            }
        }
    }
}

#[test]
fn phaser_controls_glide_without_clicks() {
    for rate in RATES {
        let mut c = phaser(rate, 4, &[("feedback", 0.5), ("rate", 0.3)]);
        let tone = sine(220.0, rate, 0.4);
        let settle = (rate * 0.5) as usize;
        let before = run(&mut c, &tone, settle);
        let steady = kink(&left(&before[settle / 2..]));
        for (i, v) in [(0, 8.0), (1, 6.0), (2, 3000.0), (3, -0.9), (4, 1.0)] {
            c.set(i, v).unwrap();
        }
        let after = run(&mut c, |n| tone(n + settle), (rate * 0.3) as usize);
        let moved = kink(&left(&after));
        // The new setting's own movement is fast (8 Hz over 6 octaves); a
        // step would be far larger than either.
        assert!(
            moved < 8.0 * steady.max(1e-3),
            "{rate}: {moved} vs {steady}"
        );
    }
}

// --------------------------------------------------------------- flanger

fn flanger(rate: f64, through_zero: bool, values: &[(&str, f64)]) -> Chain {
    chain(
        vec![block(
            Kind::Flanger { through_zero },
            Field::Attitude,
            values,
        )],
        rate,
    )
}

#[test]
fn flanger_combs_at_odd_multiples_of_half_over_the_delay() {
    for rate in RATES {
        for ms in [1.0, 2.5] {
            let mut c = flanger(rate, false, &[("depth", 0.0), ("delay", ms)]);
            let ir = impulse_response(&mut c, (rate * 0.05) as usize);
            // Notches exactly at odd multiples of 1 / (2 d), whole
            // between them, up to 6 kHz.
            let spacing = 1000.0 / ms;
            for k in 0..(6000.0 / spacing) as usize {
                let notch = db(response(&ir, (k as f64 + 0.5) * spacing, rate));
                let peak = db(response(&ir, k as f64 * spacing, rate));
                let between = db(response(&ir, (k as f64 + 0.25) * spacing, rate));
                assert!(notch < -30.0, "{rate} {ms} notch {k}: {notch:.1} dB");
                assert!(peak.abs() < 0.2, "{rate} {ms} peak {k}: {peak:.2} dB");
                // |cos(pi / 4)|: -3.01 dB a quarter of the way.
                assert!((between + 3.01).abs() < 0.2, "{rate} {ms}: {between:.2} dB");
            }
        }
    }
}

#[test]
fn flanger_through_zero_passes_through_a_null() {
    for rate in RATES {
        let (ms, hz) = (2.0, 0.5);
        let mut c = flanger(rate, true, &[("delay", ms), ("depth", 0.5), ("rate", hz)]);
        let probe = sine(200.0, rate, 0.5);
        let frames = (rate * 2.5) as usize;
        let mut y = Vec::with_capacity(frames);
        let mut swept = Vec::with_capacity(frames);
        for n in 0..frames {
            y.push(c.process(probe(n), &Keys::NONE));
            swept.push(c.flanger_delay_ms(0).unwrap());
        }
        let l = left(&y);
        let window = (rate * 0.005) as usize;
        let levels: Vec<(usize, f64)> = l
            .chunks_exact(window)
            .enumerate()
            .skip(20)
            .map(|(i, w)| (i, db(rms(w) * 2f64.sqrt() / 0.5)))
            .collect();
        let (at, floor) = levels
            .iter()
            .copied()
            .fold((0, f64::MAX), |b, v| if v.1 < b.1 { v } else { b });
        let top = levels.iter().map(|v| v.1).fold(f64::MIN, f64::max);
        assert!(floor < -40.0, "{rate}: the null is only {floor:.1} dB");
        assert!(top > -12.0, "{rate}: away from it {top:.1} dB");
        // The null is where the swept deck meets the reference deck.
        let meets = swept[at * window + window / 2];
        assert!((meets - ms).abs() < 0.05, "{rate}: null at {meets:.3} ms");
    }
}

#[test]
fn flanger_sweep_reads_without_zipper_or_aliasing() {
    // The swept read alone (2 y - x, the deck the delay line plays, x as
    // late as the block runs) of a
    // sine is the sine bent by the sweep's Doppler shift and nothing else:
    // its energy outside that band is the interpolator's error.
    for rate in [44100.0, 48000.0, 96000.0] {
        for hz in [1000.0, 5000.0, 10000.0] {
            let (ms, depth, sweep) = (5.0, 1.0, 0.5);
            let mut c = flanger(
                rate,
                false,
                &[("delay", ms), ("depth", depth), ("rate", sweep)],
            );
            let probe = sine(hz, rate, 0.5);
            let n = (rate * 1.0) as usize;
            let skip = (rate * 0.05) as usize;
            let y = run(&mut c, &probe, n + skip);
            // Blackman-Harris (sidelobes under -92 dB), so the window's own
            // leakage does not count as error.
            let read: Vec<f64> = (skip..n + skip)
                .map(|i| {
                    let t = TAU * (i - skip) as f64 / n as f64;
                    let w = 0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos()
                        - 0.01168 * (3.0 * t).cos();
                    w * (2.0 * f64::from(y[i][0]) - f64::from(probe(i - FLANGER_LATENCY)[0]))
                })
                .collect();
            // The steepest the delay moves: delay depth (pi / 2) 4 rate.
            let bend = ms / 1000.0 * depth * std::f64::consts::PI * 2.0 * sweep;
            let band = hz * bend + 10.0;
            let total = rms(&read).powi(2);
            // A 1 s window: DFT bins every 1 Hz; Parseval over the band's
            // bins.
            let inside: f64 = ((hz - band).floor() as i64..=(hz + band).ceil() as i64)
                .map(|f| {
                    let a = response(&read, f as f64, rate) / read.len() as f64;
                    2.0 * a * a
                })
                .sum();
            let outside = (total - inside).max(1e-30);
            let spurious = 10.0 * (outside / total).log10();
            println!("{rate} Hz, {hz} Hz probe: outside the Doppler band {spurious:.1} dB");
            let limit = if hz <= 1000.0 {
                -85.0
            } else if hz <= 5000.0 {
                -75.0
            } else {
                -65.0
            };
            assert!(spurious < limit, "{rate} {hz}: {spurious:.1} dB");
        }
    }
}

#[test]
fn flanger_feedback_rings_to_its_limit_and_no_further() {
    for rate in RATES {
        for through_zero in [false, true] {
            for fb in [0.95, -0.95] {
                for ms in [0.1, 10.0] {
                    let mut c = flanger(
                        rate,
                        through_zero,
                        &[
                            ("feedback", fb),
                            ("delay", ms),
                            ("depth", 1.0),
                            ("rate", 5.0),
                        ],
                    );
                    let y = run(&mut c, noise(11, 1.0), (rate * 0.5) as usize);
                    let peak = y
                        .iter()
                        .flat_map(|s| s.iter())
                        .fold(0.0f32, |m, v| m.max(v.abs()));
                    assert!(peak.is_finite() && peak < 4.0, "{rate} {fb} {ms}: {peak}");
                    let tail = c.tail_frames() as usize;
                    let y = run(&mut c, |_| [0.0, 0.0], tail + 64);
                    let last = y.iter().rposition(|s| *s != [0.0, 0.0]).unwrap_or(0);
                    assert!(last < tail, "{rate} {fb} {ms}: sounds at {last} of {tail}");
                }
            }
        }
    }
}

#[test]
fn flanger_at_mix_zero_is_the_input_and_glides_without_clicks() {
    for rate in RATES {
        for through_zero in [false, true] {
            let mut c = flanger(rate, through_zero, &[("mix", 0.0), ("feedback", 0.9)]);
            let input = noise(4, 0.5);
            let y = run(&mut c, &input, (rate * 0.2) as usize);
            // The input bit for bit, as late as the block runs.
            assert_eq!(c.latency(), FLANGER_LATENCY);
            for (n, s) in y.iter().enumerate().skip(FLANGER_LATENCY) {
                assert_eq!(*s, input(n - FLANGER_LATENCY), "{rate} {n}");
            }
            let mut c = flanger(rate, through_zero, &[("feedback", 0.5)]);
            let y = run(&mut c, |_| [0.0, 0.0], (rate * 0.2) as usize);
            assert!(y.iter().all(|s| *s == [0.0, 0.0]), "{rate}");
            let tone = sine(220.0, rate, 0.4);
            let settle = (rate * 0.5) as usize;
            let before = run(&mut c, &tone, settle);
            let steady = kink(&left(&before[settle / 2..]));
            for (i, v) in [
                (0, 9.0),
                (1, 1.0),
                (2, 4.0),
                (3, -0.9),
                (4, 1.0),
                (5, 2000.0),
            ] {
                c.set(i, v).unwrap();
            }
            let after = run(&mut c, |n| tone(n + settle), (rate * 0.3) as usize);
            let moved = kink(&left(&after));
            assert!(
                moved < 8.0 * steady.max(1e-3),
                "{rate}: {moved} vs {steady}"
            );
        }
    }
}

// ---------------------------------------------------------------- spring

fn spring(rate: f64, springs: u8, field: Field, values: &[(&str, f64)]) -> Chain {
    chain(vec![block(Kind::Spring { springs }, field, values)], rate)
}
/// The tank's wet impulse response (left), `seconds` long.
fn spring_ir(rate: f64, springs: u8, values: &[(&str, f64)], seconds: f64) -> Vec<f64> {
    let mut v = vec![("mix", 1.0), ("drive_db", 0.0)];
    v.extend_from_slice(values);
    let mut c = spring(rate, springs, Field::Environment, &v);
    // A small impulse: the drive's tanh stays linear.
    left(&run(
        &mut c,
        |n| if n == 0 { [0.001, 0.001] } else { [0.0, 0.0] },
        (rate * seconds) as usize,
    ))
    .into_iter()
    .map(|v| v * 1000.0)
    .collect()
}
/// `x` band-passed around `hz` (a constant-Q biquad run both directions:
/// no delay of its own).
fn band(x: &[f64], hz: f64, rate: f64, q: f64) -> Vec<f64> {
    let k = note_dsp::biquad::Coefficients::rbj(note_dsp::biquad::Kind::Bandpass, rate, hz, q, 0.0)
        .unwrap();
    let mut f = note_dsp::biquad::Biquad::new(k);
    let mut y: Vec<f64> = x.iter().map(|v| f64::from(f.process(*v as f32))).collect();
    let mut f = note_dsp::biquad::Biquad::new(k);
    y.reverse();
    let mut y: Vec<f64> = y.iter().map(|v| f64::from(f.process(*v as f32))).collect();
    y.reverse();
    y
}
/// The energy centroid (seconds) of `x` between `from` and `to` seconds.
fn arrival(x: &[f64], rate: f64, from: f64, to: f64) -> f64 {
    let (a, b) = ((from * rate) as usize, (to * rate) as usize);
    let (mut e, mut t) = (0.0, 0.0);
    for (i, v) in x[a..b].iter().enumerate() {
        e += v * v;
        t += v * v * (a + i) as f64;
    }
    t / e / rate
}
/// RT60 from the Schroeder backward integral, fitted from -5 to -25 dB.
fn rt60(x: &[f64], rate: f64) -> f64 {
    let mut s: Vec<f64> = x.iter().map(|v| v * v).collect();
    for i in (0..s.len() - 1).rev() {
        s[i] += s[i + 1];
    }
    let level: Vec<f64> = s.iter().map(|v| 10.0 * (v / s[0]).log10()).collect();
    let a = level.iter().position(|v| *v < -5.0).unwrap();
    let b = level.iter().position(|v| *v < -25.0).unwrap();
    60.0 * (b - a) as f64 / rate / 20.0
}

/// Every transient comes back as a chirp: within one trip along the
/// spring the highs of the band arrive after its lows, by the dispersion
/// the stretched all-passes are built to give.
#[test]
fn spring_chirps_its_highs_after_its_lows() {
    for rate in RATES {
        let ir = spring_ir(rate, 2, &[("decay", 0.5)], 0.3);
        // The first trip of the left spring: from the start to just
        // before its lows come round again.
        let trip = SPRING_TRIP_MS[0] / 1000.0;
        let to = 1.6 * trip;
        let low = arrival(&band(&ir, 500.0, rate, 4.0), rate, 0.0, to);
        let high = arrival(&band(&ir, 3000.0, rate, 4.0), rate, 0.0, to);
        let law = spring_group_delay(3000.0, rate) - spring_group_delay(500.0, rate);
        println!(
            "{rate}: 3 kHz arrives {:.2} ms after 500 Hz (the all-passes' law {:.2} ms)",
            (high - low) * 1e3,
            law * 1e3
        );
        assert!((law - SPRING_CHIRP_SECONDS).abs() < 1e-4, "{rate}: {law}");
        assert!(
            (high - low) > 0.75 * law && (high - low) < 1.25 * law,
            "{rate}: {low} {high} {law}"
        );
    }
}

/// The transducers' band: 100 Hz to 4.5 kHz. Per hertz, 50 Hz is 12 dB
/// and 8 kHz 30 dB under 1 kHz in the tank's response.
#[test]
fn spring_is_band_limited() {
    for rate in RATES {
        for springs in SPRINGS {
            let ir = spring_ir(rate, springs, &[("decay", 2.0)], 2.0);
            // Narrow bands (Q 6, both directions): the tank's long ring at
            // the top of its band does not leak into 8 kHz.
            let per_hz = |hz: f64| {
                let e = rms(&band(&ir, hz, rate, 6.0)).powi(2);
                10.0 * (e / hz).log10()
            };
            let mid = per_hz(1000.0);
            let (low, high) = (per_hz(50.0) - mid, per_hz(8000.0) - mid);
            println!("{rate} {springs}: 50 Hz {low:.1} dB, 8 kHz {high:.1} dB against 1 kHz");
            assert!(low < -12.0, "{rate} {springs}: {low}");
            assert!(high < -30.0, "{rate} {springs}: {high}");
            // `tone` darkens within the band.
            let dark = spring_ir(rate, springs, &[("decay", 2.0), ("tone", 1500.0)], 2.0);
            let top = |x: &[f64]| rms(&band(x, 3500.0, rate, 2.0));
            assert!(db(top(&dark) / top(&ir)) < -12.0, "{rate} {springs}");
        }
    }
}

/// `decay` is the RT60 at 1 kHz; the level sits within 2 dB of the fdn
/// reverb's at the same decay and mix.
#[test]
fn spring_decays_as_set_and_matches_the_room() {
    for rate in RATES {
        for springs in SPRINGS {
            for decay in [1.0, 3.0] {
                let ir = spring_ir(rate, springs, &[("decay", decay)], decay * 1.6);
                let t = rt60(&band(&ir, 1000.0, rate, 2.0), rate);
                assert!(
                    (t / decay - 1.0).abs() < 0.15,
                    "{rate} {springs} {decay}: {t}"
                );
            }
            let ir = spring_ir(rate, springs, &[("decay", 2.0)], 3.0);
            let mut room = chain(
                vec![block(
                    Kind::Reverb,
                    Field::Environment,
                    &[
                        ("mix", 1.0),
                        ("decay", 2.0),
                        ("predelay", 0.0),
                        ("low_cut", 20.0),
                        ("early", 0.0),
                    ],
                )],
                rate,
            );
            let rir = impulse_response(&mut room, (rate * 3.0) as usize);
            let e = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>();
            let diff = 10.0 * (e(&ir) / e(&rir)).log10();
            println!("{rate} {springs}: spring against room {diff:+.2} dB");
            assert!(diff.abs() < 2.0, "{rate} {springs}: {diff}");
        }
    }
}

/// `drive` saturates loud notes into the tank and leaves quiet ones alone.
#[test]
fn spring_drive_thickens_loud_notes_only() {
    let rate = 48000.0;
    let wet = |drive: f64, a: f64| {
        let mut c = spring(
            rate,
            2,
            Field::Environment,
            &[("mix", 1.0), ("drive_db", drive), ("decay", 0.5)],
        );
        // Dry decay 0.5 s: the wet's harmonics are the drive's.
        left(&run(&mut c, sine(300.0, rate, a), (rate * 1.0) as usize))[(rate * 0.5) as usize..]
            .to_vec()
    };
    let third = |y: &[f64]| db(amplitude(y, 900.0, rate) / amplitude(y, 300.0, rate));
    let (clean, driven) = (third(&wet(0.0, 0.5)), third(&wet(24.0, 0.5)));
    println!("third harmonic: drive 0 {clean:.1} dB, drive 24 {driven:.1} dB");
    assert!(driven > clean + 20.0, "{clean} {driven}");
    let quiet = db(rms(&wet(24.0, 0.001)) / rms(&wet(0.0, 0.001)));
    assert!(quiet.abs() < 0.2, "{quiet}");
}

#[test]
fn spring_mix_zero_silence_extremes_and_glides() {
    for rate in RATES {
        for springs in SPRINGS {
            for field in [Field::Attitude, Field::Environment] {
                let mut c = spring(rate, springs, field, &[("mix", 0.0), ("decay", 6.0)]);
                let input = noise(6, 0.5);
                let y = run(&mut c, &input, (rate * 0.2) as usize);
                for (n, s) in y.iter().enumerate() {
                    assert_eq!(*s, input(n), "{rate} {n}");
                }
            }
            let mut c = spring(rate, springs, Field::Environment, &[("decay", 6.0)]);
            let y = run(&mut c, |_| [0.0, 0.0], (rate * 0.3) as usize);
            assert!(y.iter().all(|s| *s == [0.0, 0.0]), "{rate}");
            // The loudest, longest, most driven tank stays bounded and
            // ends in exact zeros after its tail.
            let mut c = spring(
                rate,
                springs,
                Field::Environment,
                &[
                    ("mix", 1.0),
                    ("decay", 6.0),
                    ("drive_db", 24.0),
                    ("tone", 4500.0),
                ],
            );
            let y = run(&mut c, noise(8, 1.0), (rate * 0.5) as usize);
            let peak = y
                .iter()
                .flat_map(|s| s.iter())
                .fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak.is_finite() && peak < 4.0, "{rate} {springs}: {peak}");
            let tail = c.tail_frames() as usize;
            let y = run(&mut c, |_| [0.0, 0.0], tail + 64);
            let last = y.iter().rposition(|s| *s != [0.0, 0.0]).unwrap_or(0);
            assert!(last < tail, "{rate} {springs}: sounds at {last} of {tail}");
            // Every control moves without a click.
            let mut c = spring(rate, springs, Field::Environment, &[("mix", 0.5)]);
            let tone = sine(220.0, rate, 0.4);
            let settle = (rate * 0.5) as usize;
            let before = run(&mut c, &tone, settle);
            let steady = kink(&left(&before[settle / 2..]));
            for (i, v) in [(0, 6.0), (1, 1000.0), (2, 24.0), (3, 0.0), (4, 1.0)] {
                c.set(i, v).unwrap();
            }
            let after = run(&mut c, |n| tone(n + settle), (rate * 0.3) as usize);
            let moved = kink(&left(&after));
            assert!(
                moved < 4.0 * steady.max(1e-3),
                "{rate}: {moved} vs {steady}"
            );
        }
    }
}

// ------------------------------------------------------------------- amp

fn amp(rate: f64, cabinet: Cabinet, values: &[(&str, f64)]) -> Chain {
    chain(
        vec![block(Kind::Amp { cabinet }, Field::Attitude, values)],
        rate,
    )
}
/// The amp's small-signal gain (dB) at `hz`: a -60 dBFS sine's amplitude
/// over its input's, after the block's latency has passed.
fn amp_gain(rate: f64, cabinet: Cabinet, values: &[(&str, f64)], hz: f64) -> f64 {
    let mut c = amp(rate, cabinet, values);
    let n = (rate * 0.5) as usize;
    let y = run(&mut c, sine(hz, rate, 0.001), n);
    db(amplitude(&left(&y[n / 2..]), hz, rate) / 0.001)
}
/// Harmonic levels (dB against the fundamental) of `hz` through `c`,
/// 2..=count, over the last half second of a 1 s note.
fn harmonics(c: &mut Chain, rate: f64, hz: f64, a: f64, count: usize) -> Vec<f64> {
    let y = run(c, sine(hz, rate, a), rate as usize);
    let tail = left(&y[(rate * 0.5) as usize..]);
    let one = amplitude(&tail, hz, rate);
    (2..=count)
        .map(|k| db(amplitude(&tail, hz * k as f64, rate) / one))
        .collect()
}

#[test]
fn amp_tone_stack_is_the_fmv_network() {
    for rate in [44100.0, 48000.0, 96000.0] {
        for (bass, mid, treble) in [
            (0.5, 0.5, 0.5),
            (1.0, 0.0, 1.0),
            (0.0, 1.0, 0.0),
            (0.8, 0.3, 0.6),
        ] {
            let knobs = [
                ("drive_db", 0.0),
                ("sag", 0.0),
                ("bass", bass),
                ("mid", mid),
                ("treble", treble),
            ];
            let at = |hz: f64| amp_gain(rate, Cabinet::None, &knobs, hz);
            let reference = at(1000.0);
            // The network, and the anti-aliased curves' averaging.
            let analog = |hz: f64| db(tone_stack_gain(bass, mid, treble, hz) * amp_droop(hz, rate));
            for hz in [60.0, 150.0, 400.0, 2500.0, 5000.0] {
                let got = at(hz) - reference;
                let want = analog(hz) - analog(1000.0);
                assert!(
                    (got - want).abs() < 0.3,
                    "{rate} {bass}/{mid}/{treble} at {hz}: {got:.2} vs {want:.2}"
                );
            }
        }
    }
}

#[test]
fn amp_harmonics_rise_with_drive_from_a_clean_edge() {
    let rate = 48000.0;
    let mut previous = f64::NEG_INFINITY;
    for drive in [0.0, 12.0, 24.0, 36.0] {
        let mut c = amp(rate, Cabinet::None, &[("drive_db", drive), ("sag", 0.0)]);
        let h = harmonics(&mut c, rate, 220.0, 0.25, 10);
        let total = 10.0 * h.iter().map(|v| 10f64.powf(v / 10.0)).sum::<f64>().log10();
        println!(
            "drive {drive}: harmonics {total:.1} dB (2nd {:.1}, 3rd {:.1})",
            h[0], h[1]
        );
        assert!(total > previous + 3.0, "{drive}: {total} after {previous}");
        if drive == 0.0 {
            assert!(total < -35.0, "the clean edge: {total}");
            // The preamp's bias: even harmonics before odd.
            assert!(h[0] > h[1], "2nd {} 3rd {}", h[0], h[1]);
        }
        if drive == 36.0 {
            assert!(total > -15.0, "overdrive: {total}");
        }
        previous = total;
    }
}

#[test]
fn amp_cabinets_are_voiced_as_specified() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let flat = [("drive_db", 0.0), ("sag", 0.0)];
        let relative = |cabinet: Cabinet, hz: f64| {
            amp_gain(rate, cabinet, &flat, hz) - amp_gain(rate, Cabinet::None, &flat, hz)
        };
        let mut at5k = Vec::new();
        let mut at60 = Vec::new();
        for cabinet in [Cabinet::Combo, Cabinet::Suitcase, Cabinet::Bass] {
            // The block's response is the filters' (0 dB at 1 kHz).
            for hz in [60.0, 105.0, 1000.0, 2400.0, 5000.0] {
                let got = relative(cabinet, hz);
                let want =
                    db(cabinet_gain(cabinet, rate, hz) / cabinet_gain(cabinet, rate, 1000.0));
                assert!(
                    (got - want).abs() < 0.2,
                    "{rate} {cabinet:?} {hz}: {got} {want}"
                );
            }
            at5k.push(relative(cabinet, 5000.0));
            at60.push(relative(cabinet, 60.0));
        }
        let (combo, suitcase, bass) = (0, 1, 2);
        assert!(
            relative(Cabinet::Combo, 2400.0) > 2.0,
            "{rate}: the combo's cone peak"
        );
        assert!(
            relative(Cabinet::Suitcase, 105.0) > 1.5,
            "{rate}: the suitcase's box"
        );
        assert!(
            relative(Cabinet::Bass, 75.0) > 2.0,
            "{rate}: the bass cabinet's resonance"
        );
        // The bass cabinet is the darkest and deepest, the combo the
        // thinnest; the suitcase reaches highest.
        assert!(
            at5k[bass] < -15.0 && at5k[bass] < at5k[combo].min(at5k[suitcase]),
            "{rate}: {at5k:?}"
        );
        assert!(
            relative(Cabinet::Combo, 8000.0) < relative(Cabinet::Suitcase, 8000.0) - 3.0,
            "{rate}"
        );
        assert!(
            at60[combo] < at60[suitcase] && at60[suitcase] < at60[bass],
            "{rate}: {at60:?}"
        );
    }
}

#[test]
fn amp_keeps_its_aliases_down() {
    // A high, hard-driven note: everything off its harmonics' lines is
    // folded back (or noise).
    for rate in [44100.0, 48000.0] {
        for hz in [1500.0, 3100.0] {
            let mut c = amp(rate, Cabinet::None, &[("drive_db", 36.0), ("sag", 0.0)]);
            let n = rate as usize;
            let skip = (rate * 0.2) as usize;
            let y = run(&mut c, sine(hz, rate, 0.5), n + skip);
            let x: Vec<f64> = (0..n)
                .map(|i| {
                    let t = TAU * i as f64 / n as f64;
                    let w = 0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos()
                        - 0.01168 * (3.0 * t).cos();
                    w * f64::from(y[skip + i][0])
                })
                .collect();
            let total = rms(&x).powi(2);
            let mut lines = 0.0;
            let mut k = 1.0;
            while k * hz < 0.5 * rate - 8.0 {
                let f0 = (k * hz).round() as i64;
                for f in f0 - 6..=f0 + 6 {
                    let a = response(&x, f as f64, rate) / x.len() as f64;
                    lines += 2.0 * a * a;
                }
                k += 1.0;
            }
            let aliases = 10.0 * ((total - lines).max(1e-30) / total).log10();
            println!("{rate} Hz, {hz} Hz at 36 dB of drive: off the harmonics {aliases:.1} dB");
            // The stated floor: 42 dB under the harmonics at the hardest
            // drive on a high note, at the line out (a cabinet takes the
            // aliases above its top off as well).
            assert!(aliases < -42.0, "{rate} {hz}: {aliases}");
        }
    }
}

#[test]
fn amp_sags_under_hard_playing() {
    let rate = 48000.0;
    let squash = |sag: f64| {
        let mut c = amp(rate, Cabinet::None, &[("drive_db", 12.0), ("sag", sag)]);
        let y = left(&run(&mut c, sine(110.0, rate, 0.8), (rate * 0.6) as usize));
        let early = rms(&y[(rate * 0.004) as usize..(rate * 0.014) as usize]);
        let late = rms(&y[(rate * 0.4) as usize..(rate * 0.6) as usize]);
        db(late / early)
    };
    let (none, full) = (squash(0.0), squash(1.0));
    println!("level after 0.4 s against the attack: sag 0 {none:.2} dB, sag 1 {full:.2} dB");
    assert!(full < none - 2.0, "{none} {full}");
}

#[test]
fn amp_mix_zero_silence_extremes_and_glides() {
    for rate in RATES {
        for cabinet in [
            Cabinet::Combo,
            Cabinet::Suitcase,
            Cabinet::Bass,
            Cabinet::None,
        ] {
            let mut c = amp(rate, cabinet, &[("mix", 0.0), ("drive_db", 36.0)]);
            let input = noise(12, 0.5);
            let y = run(&mut c, &input, (rate * 0.1) as usize);
            let late = c.latency();
            for (n, s) in y.iter().enumerate().skip(late) {
                assert_eq!(*s, input(n - late), "{rate} {n}");
            }
            let mut c = amp(rate, cabinet, &[("drive_db", 36.0), ("sag", 1.0)]);
            let y = run(&mut c, |_| [0.0, 0.0], (rate * 0.1) as usize);
            assert!(y.iter().all(|s| *s == [0.0, 0.0]), "{rate} {cabinet:?}");
            for (bass, mid, treble) in [(0.0, 0.0, 0.0), (1.0, 1.0, 1.0)] {
                let mut c = amp(
                    rate,
                    cabinet,
                    &[
                        ("drive_db", 36.0),
                        ("bass", bass),
                        ("mid", mid),
                        ("treble", treble),
                        ("sag", 1.0),
                        ("output_db", 12.0),
                    ],
                );
                let y = run(&mut c, noise(13, 1.0), (rate * 0.3) as usize);
                let peak = y
                    .iter()
                    .flat_map(|s| s.iter())
                    .fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(
                    peak.is_finite() && peak < 16.0,
                    "{rate} {cabinet:?}: {peak}"
                );
            }
            let mut c = amp(rate, cabinet, &[("drive_db", 6.0)]);
            let tone = sine(220.0, rate, 0.3);
            let settle = (rate * 0.4) as usize;
            let before = run(&mut c, &tone, settle);
            let steady = kink(&left(&before[settle / 2..]));
            for (i, v) in [(0, 30.0), (1, 1.0), (2, 0.0), (3, 1.0), (4, 1.0), (5, -6.0)] {
                c.set(i, v).unwrap();
            }
            let after = run(&mut c, |n| tone(n + settle), (rate * 0.6) as usize);
            // The glide's worst is no sharper than either setting's own
            // (30 dB of drive squares the tone off).
            let half = after.len() / 2;
            let moved = kink(&left(&after[..half]));
            let settled = kink(&left(&after[half..]));
            let limit = 1.5 * steady.max(settled).max(1e-4);
            assert!(
                moved < limit,
                "{rate} {cabinet:?}: {moved} vs {steady} {settled}"
            );
        }
    }
}

// ----------------------------------------------------------------- crush

fn crush(rate: f64, filter: bool, values: &[(&str, f64)]) -> Chain {
    chain(
        vec![block(Kind::Crush { filter }, Field::Attitude, values)],
        rate,
    )
}

/// A held tone's images sit where the sample-and-hold puts them, at the
/// level its hold weights them by.
#[test]
fn crush_holds_and_folds_as_a_sample_and_hold() {
    for rate in [44100.0, 48000.0, 96000.0] {
        // A clock dividing the rate exactly: every sample held 6 frames
        // (below 48 kHz, the clock's top), or 2 at 96 kHz.
        let hold = if rate > 48000.0 { 2.0 } else { 6.0 };
        let clock = rate / hold;
        let tone = clock / 8.0;
        let mut c = crush(rate, false, &[("rate", clock), ("bits", 24.0)]);
        let n = rate as usize;
        let y = left(&run(&mut c, sine(tone, rate, 0.5), n));
        let base = amplitude(&y, tone, rate);
        assert!(
            (db(base / 0.5) - db(hold_gain(tone, hold, rate))).abs() < 0.05,
            "{rate}: {base}"
        );
        for k in [1.0, 2.0] {
            for image in [k * clock - tone, k * clock + tone] {
                if image >= 0.5 * rate {
                    continue;
                }
                let got = db(amplitude(&y, image, rate) / base);
                let want = db(hold_gain(image, hold, rate) / hold_gain(tone, hold, rate));
                println!("{rate}: image at {image} Hz {got:.2} dB (hold law {want:.2})");
                assert!((got - want).abs() < 0.2, "{rate} {image}: {got} {want}");
            }
        }
    }
}

/// The grid's grain: a loud tone sits 6.02 bits + 1.76 dB over it.
#[test]
fn crush_bits_set_the_grain() {
    for rate in [44100.0, 48000.0] {
        for bits in [6.0, 8.0, 12.0] {
            let mut c = crush(rate, false, &[("rate", 48000.0), ("bits", bits)]);
            let a = 0.9;
            let hz = 997.0;
            let n = rate as usize;
            let y = left(&run(&mut c, sine(hz, rate, a), n));
            let x: Vec<f64> = (0..n).map(|i| f64::from(sine(hz, rate, a)(i)[0])).collect();
            let error: Vec<f64> = y.iter().zip(&x).map(|(y, x)| y - x).collect();
            let snr = db(a / 2f64.sqrt() / rms(&error));
            let law = 6.02 * bits + 1.76 + db(a);
            println!("{rate} {bits} bits: {snr:.2} dB over the grain (law {law:.2})");
            assert!((snr - law).abs() < 1.0, "{rate} {bits}: {snr} {law}");
        }
    }
}

/// The sampler's input filter keeps what is above half the clock from
/// folding back; jitter smears the images.
#[test]
fn crush_filter_stops_the_fold_and_jitter_smears_the_images() {
    let rate = 48000.0;
    let clock = 8000.0;
    let n = rate as usize;
    // 7 kHz folds to 1 kHz around an 8 kHz clock.
    let fold = |filter: bool| {
        let mut c = crush(rate, filter, &[("rate", clock), ("bits", 24.0)]);
        let y = left(&run(&mut c, sine(7000.0, rate, 0.5), n));
        db(amplitude(&y[n / 4..], 1000.0, rate) / 0.5)
    };
    let (open, filtered) = (fold(false), fold(true));
    println!("7 kHz folded to 1 kHz: {open:.1} dB open, {filtered:.1} dB through the filter");
    assert!(filtered < open - 20.0, "{open} {filtered}");
    let image = |jitter: f64| {
        let mut c = crush(
            rate,
            false,
            &[("rate", clock), ("bits", 24.0), ("jitter", jitter)],
        );
        let y = left(&run(&mut c, sine(1000.0, rate, 0.5), n));
        (amplitude(&y, 1000.0, rate), amplitude(&y, 7000.0, rate))
    };
    let (steady, smeared) = (image(0.0), image(0.6));
    println!(
        "jitter 0.6: tone {:+.2} dB, 7 kHz image {:+.1} dB",
        db(smeared.0 / steady.0),
        db(smeared.1 / steady.1)
    );
    assert!(db(smeared.0 / steady.0).abs() < 1.0);
    assert!(db(smeared.1 / steady.1) < -3.0);
}

#[test]
fn crush_mix_zero_silence_and_moves() {
    for rate in RATES {
        for filter in [false, true] {
            let mut c = crush(
                rate,
                filter,
                &[("mix", 0.0), ("bits", 1.0), ("rate", 1000.0)],
            );
            let input = noise(14, 0.5);
            let y = run(&mut c, &input, (rate * 0.1) as usize);
            for (n, s) in y.iter().enumerate() {
                assert_eq!(*s, input(n), "{rate} {n}");
            }
            let mut c = crush(rate, filter, &[("bits", 4.0), ("jitter", 1.0)]);
            let y = run(&mut c, |_| [0.0, 0.0], (rate * 0.1) as usize);
            assert!(y.iter().all(|s| *s == [0.0, 0.0]), "{rate}");
            // Every control moving at once: the output stays a held,
            // rounded copy of the input, never beyond it by more than half
            // the coarsest step it passes.
            let mut c = crush(rate, filter, &[("bits", 16.0), ("rate", 44100.0)]);
            let tone = sine(330.0, rate, 0.4);
            let mut y = run(&mut c, &tone, (rate * 0.2) as usize);
            for (i, v) in [(0, 1000.0), (1, 2.0), (2, 1.0)] {
                c.set(i, v).unwrap();
            }
            let start = y.len();
            y.extend(run(&mut c, |n| tone(n + start), (rate * 0.5) as usize));
            let peak = y
                .iter()
                .flat_map(|s| s.iter())
                .fold(0.0f32, |m, v| m.max(v.abs()));
            let limit = 0.4 + 0.5 * crush_step(2.0) + 1e-6;
            assert!(f64::from(peak) <= limit, "{rate} {filter}: {peak}");
        }
    }
}
