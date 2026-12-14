//! Known-answer tests for every effect-chain block, at 44.1, 48, 96 and
//! 192 kHz: measured responses against the math they implement.
use note_dsp::chain::*;
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

const RATES: [f64; 4] = [44100.0, 48000.0, 96000.0, 192000.0];

fn block(kind: Kind, field: Field, values: &[(&str, Option<usize>, f64)]) -> BlockSpec {
    let mut b = BlockSpec::new(kind, field);
    for (name, band, value) in values {
        b = b.with(name, *band, *value).unwrap();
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
/// Least-squares amplitude of a sinusoid at `hz` over `x` (one channel).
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
fn left(y: &[[f32; 2]]) -> Vec<f64> {
    y.iter().map(|s| f64::from(s[0])).collect()
}
fn right(y: &[[f32; 2]]) -> Vec<f64> {
    y.iter().map(|s| f64::from(s[1])).collect()
}
fn db(x: f64) -> f64 {
    20.0 * x.log10()
}
fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt()
}
fn sine(hz: f64, rate: f64, a: f64) -> impl Fn(usize) -> [f32; 2] {
    move |n| {
        let v = (a * (TAU * hz * n as f64 / rate).sin()) as f32;
        [v, v]
    }
}

#[test]
fn eq_magnitude_matches_the_cookbook_response_at_test_frequencies() {
    for rate in RATES {
        let shapes = vec![
            EqBand {
                shape: EqShape::Highpass,
                slope: 24,
            },
            EqBand {
                shape: EqShape::Peak,
                slope: 12,
            },
            EqBand {
                shape: EqShape::HighShelf,
                slope: 12,
            },
        ];
        let spec = block(
            Kind::Eq {
                bands: shapes.clone(),
            },
            Field::Attitude,
            &[
                ("frequency", Some(0), 80.0),
                ("frequency", Some(1), 1000.0),
                ("q", Some(1), 1.4),
                ("gain_db", Some(1), 6.0),
                ("frequency", Some(2), 8000.0),
                ("gain_db", Some(2), -4.0),
            ],
        );
        for hz in [40.0, 160.0, 1000.0, 3000.0, 12000.0] {
            let mut c = chain(vec![spec.clone()], rate);
            let n = rate as usize;
            let y = run(&mut c, sine(hz, rate, 0.25), n);
            let measured = db(amplitude(&left(&y[n / 2..]), hz, rate) / 0.25);
            // Expected: the product of the bands' analytic responses.
            let hp = [
                note_dsp::biquad::Coefficients::rbj(
                    note_dsp::biquad::Kind::Highpass,
                    rate,
                    80.0,
                    0.5412,
                    0.0,
                )
                .unwrap(),
                note_dsp::biquad::Coefficients::rbj(
                    note_dsp::biquad::Kind::Highpass,
                    rate,
                    80.0,
                    1.3066,
                    0.0,
                )
                .unwrap(),
            ];
            let peak = note_dsp::biquad::Coefficients::rbj(
                note_dsp::biquad::Kind::Peaking,
                rate,
                1000.0,
                1.4,
                6.0,
            )
            .unwrap();
            let shelf = note_dsp::biquad::Coefficients::rbj(
                note_dsp::biquad::Kind::Highshelf,
                rate,
                8000.0,
                std::f64::consts::FRAC_1_SQRT_2,
                -4.0,
            )
            .unwrap();
            let expected = db(hp[0].magnitude(hz, rate)
                * hp[1].magnitude(hz, rate)
                * peak.magnitude(hz, rate)
                * shelf.magnitude(hz, rate));
            assert!(
                (measured - expected).abs() < 0.02,
                "{rate} Hz rate, {hz} Hz: measured {measured:.3} dB, expected {expected:.3} dB"
            );
        }
        // The peak itself is +6 dB, the 24 dB/oct high-pass falls ~24 dB
        // per octave below its corner.
        let peak = note_dsp::biquad::Coefficients::rbj(
            note_dsp::biquad::Kind::Peaking,
            rate,
            1000.0,
            1.4,
            6.0,
        )
        .unwrap();
        assert!((db(peak.magnitude(1000.0, rate)) - 6.0).abs() < 1e-9);
    }
}

#[test]
fn eq_moves_without_zipper_noise() {
    // A 300 Hz tone while a peak sweeps 200 Hz -> 4 kHz and back: the
    // output's sample-to-sample change never exceeds what the tone itself
    // produces (no clicks from coefficient steps).
    let rate = 48000.0;
    let spec = block(
        Kind::Eq {
            bands: vec![EqBand {
                shape: EqShape::Peak,
                slope: 12,
            }],
        },
        Field::Attitude,
        &[("frequency", Some(0), 200.0), ("gain_db", Some(0), 12.0)],
    );
    let mut c = chain(vec![spec], rate);
    let mut worst = 0.0f64;
    let mut previous = 0.0;
    for n in 0..96000 {
        if n == 10000 {
            c.set(0, 4000.0).unwrap();
        }
        if n == 50000 {
            c.set(0, 200.0).unwrap();
        }
        let x = (0.2 * (TAU * 300.0 * n as f64 / rate).sin()) as f32;
        let y = f64::from(c.process([x, x], &Keys::NONE)[0]);
        if n > 100 {
            worst = worst.max((y - previous).abs());
        }
        previous = y;
    }
    // A 300 Hz sine of amplitude 0.2 * 4 (+12 dB) moves at most 0.8 * 2π *
    // 300 / 48000 = 0.031 per sample.
    assert!(worst < 0.035, "largest step {worst}");
}

fn compressor(rate: f64, key: KeySource, values: &[(&str, Option<usize>, f64)]) -> Chain {
    chain(
        vec![block(
            Kind::Compressor {
                key,
                detector: Detector::Peak,
            },
            Field::Attitude,
            values,
        )],
        rate,
    )
}

#[test]
fn compressor_static_curve_matches_the_soft_knee_law() {
    for rate in RATES {
        for (threshold, ratio, knee) in [(-20.0, 4.0, 0.0), (-24.0, 2.0, 12.0), (-10.0, 10.0, 6.0)]
        {
            for level_db in [-40.0, -26.0, -20.0, -16.0, -6.0, 0.0] {
                let mut c = compressor(
                    rate,
                    KeySource::Own,
                    &[
                        ("threshold_db", None, threshold),
                        ("ratio", None, ratio),
                        ("knee_db", None, knee),
                        ("attack", None, 0.002),
                        ("release", None, 0.01),
                    ],
                );
                let a = 10f64.powf(level_db / 20.0) as f32;
                let y = run(&mut c, |_| [a, a], (rate * 0.3) as usize);
                let gain = db(f64::from(y.last().unwrap()[0]) / f64::from(a));
                let expected = static_gain(level_db, threshold, ratio, knee, DynamicMode::Compress);
                assert!(
                    (gain - expected).abs() < 1e-3,
                    "{rate}: T{threshold} R{ratio} K{knee} at {level_db} dB: {gain} vs {expected}"
                );
                assert!((c.reduction(0, None).unwrap() - expected).abs() < 1e-3);
            }
        }
    }
    // The law itself: hard knee 4:1 at 10 dB over is -7.5 dB.
    assert!((static_gain(-10.0, -20.0, 4.0, 0.0, DynamicMode::Compress) + 7.5).abs() < 1e-12);
    // Soft knee is continuous at both edges.
    let k = |x: f64| static_gain(x, -20.0, 4.0, 10.0, DynamicMode::Compress);
    assert!(k(-25.0001).abs() < 1e-3 && (k(-14.9999) - (-0.75 * 5.0)).abs() < 1e-3);
}

#[test]
fn compressor_attack_and_release_are_time_constants() {
    for rate in RATES {
        let (attack, release) = (0.01, 0.2);
        let mut c = compressor(
            rate,
            KeySource::Own,
            &[
                ("threshold_db", None, -20.0),
                ("ratio", None, 4.0),
                ("knee_db", None, 0.0),
                ("attack", None, attack),
                ("release", None, release),
            ],
        );
        let quiet = 0.001f32;
        let loud = 0.5f32;
        let final_gr = static_gain(db(0.5), -20.0, 4.0, 0.0, DynamicMode::Compress);
        let step = (rate * 0.1) as usize;
        for _ in 0..step {
            c.process([quiet; 2], &Keys::NONE);
        }
        let tau = (attack * rate).round() as usize;
        for _ in 0..tau {
            c.process([loud; 2], &Keys::NONE);
        }
        let gr = c.reduction(0, None).unwrap();
        let expected = final_gr * (1.0 - (-1.0f64).exp());
        assert!(
            (gr - expected).abs() < 0.05,
            "{rate} attack: {gr} vs {expected}"
        );
        for _ in 0..(rate * 0.5) as usize {
            c.process([loud; 2], &Keys::NONE);
        }
        let held = c.reduction(0, None).unwrap();
        assert!((held - final_gr).abs() < 1e-3);
        let tau = (release * rate).round() as usize;
        for _ in 0..tau {
            c.process([quiet; 2], &Keys::NONE);
        }
        let gr = c.reduction(0, None).unwrap();
        let expected = final_gr * (-1.0f64).exp();
        assert!(
            (gr - expected).abs() < 0.05,
            "{rate} release: {gr} vs {expected}"
        );
    }
}

#[test]
fn compressor_keys_listen_where_they_are_told() {
    let rate = 48000.0;
    let values = [
        ("threshold_db", None, -30.0),
        ("ratio", None, 8.0),
        ("knee_db", None, 0.0),
        ("attack", None, 0.001),
        ("release", None, 0.1),
        ("key_decay", None, 0.05),
    ];
    // A track key: the quiet input is ducked only while track 1 is loud.
    let mut c = compressor(rate, KeySource::Track(1), &values);
    let tracks_loud = [[0.0f32; 2], [0.5, 0.5]];
    let tracks_quiet = [[0.0f32; 2]; 2];
    let x = [0.01f32; 2];
    for _ in 0..4800 {
        c.process(
            x,
            &Keys {
                notes: 0.0,
                beat: 0.0,
                tracks: &tracks_quiet,
            },
        );
    }
    assert_eq!(
        c.reduction(0, None).unwrap(),
        0.0,
        "quiet key, own signal is below threshold"
    );
    for _ in 0..4800 {
        c.process(
            x,
            &Keys {
                notes: 0.0,
                beat: 0.0,
                tracks: &tracks_loud,
            },
        );
    }
    let expected = static_gain(db(0.5), -30.0, 8.0, 0.0, DynamicMode::Compress);
    assert!((c.reduction(0, None).unwrap() - expected).abs() < 0.01);
    // Notes: a pulse at the note-on decays with key_decay, so the
    // reduction peaks just after the note and recovers.
    for source in [KeySource::Notes, KeySource::Beat] {
        let mut c = compressor(rate, source, &values);
        let mut trace = Vec::new();
        for n in 0..48000 {
            let trigger = if n == 1000 { 1.0 } else { 0.0 };
            let keys = Keys {
                notes: if source == KeySource::Notes {
                    trigger
                } else {
                    0.0
                },
                beat: if source == KeySource::Beat {
                    trigger
                } else {
                    0.0
                },
                tracks: &[],
            };
            c.process(x, &keys);
            trace.push(c.reduction(0, None).unwrap());
        }
        assert_eq!(trace[999], 0.0);
        let (peak_at, peak) = trace
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert!(*peak < -15.0, "{source:?} pumps: {peak}");
        assert!(
            peak_at > 1000 && peak_at < 1000 + 480,
            "{source:?} peak at {peak_at}"
        );
        // Above threshold until the pulse has fallen 30 dB (0.17 s), then
        // the 0.1 s release.
        assert!(
            trace[47999] > -0.05,
            "{source:?} recovers: {}",
            trace[47999]
        );
        // The other key kind does not trigger it.
        let mut other = compressor(rate, source, &values);
        for n in 0..4000 {
            let keys = Keys {
                notes: if source == KeySource::Beat && n == 100 {
                    1.0
                } else {
                    0.0
                },
                beat: if source == KeySource::Notes && n == 100 {
                    1.0
                } else {
                    0.0
                },
                tracks: &[],
            };
            other.process(x, &keys);
        }
        assert_eq!(other.reduction(0, None).unwrap(), 0.0);
    }
}

#[test]
fn compressor_mix_gives_parallel_compression_and_makeup_applies() {
    let rate = 48000.0;
    let mut c = compressor(
        rate,
        KeySource::Own,
        &[
            ("threshold_db", None, -20.0),
            ("ratio", None, 4.0),
            ("knee_db", None, 0.0),
            ("makeup_db", None, 3.0),
            ("mix", None, 0.5),
        ],
    );
    let y = run(&mut c, |_| [0.5, 0.5], 48000);
    let wet = 0.5
        * 10f64.powf((static_gain(db(0.5), -20.0, 4.0, 0.0, DynamicMode::Compress) + 3.0) / 20.0);
    let expected = 0.5 * 0.5 + 0.5 * wet;
    assert!((f64::from(y.last().unwrap()[0]) - expected).abs() < 1e-4);
}

#[test]
fn dynamic_eq_band_follows_the_key_and_leaves_other_bands_alone() {
    for rate in RATES {
        let bands = vec![
            DynamicBand {
                shape: DynamicShape::Peak,
                mode: DynamicMode::Compress,
            },
            DynamicBand {
                shape: DynamicShape::Peak,
                mode: DynamicMode::Compress,
            },
        ];
        let spec = block(
            Kind::DynamicEq {
                key: KeySource::Track(1),
                bands,
            },
            Field::Attitude,
            &[
                ("frequency", Some(0), 2500.0),
                ("q", Some(0), 1.0),
                ("threshold_db", Some(0), -40.0),
                ("ratio", Some(0), 4.0),
                ("range_db", Some(0), 6.0),
                ("attack", Some(0), 0.01),
                ("release", Some(0), 0.1),
                ("frequency", Some(1), 9000.0),
                ("threshold_db", Some(1), -10.0),
            ],
        );
        let mut c = chain(vec![spec], rate);
        // A synthetic voice: 2.5 kHz-centred tone bursts at -12 dBFS from
        // 0.5 to 1.5 s and 2.5 to 3.0 s.
        let voice = |n: usize| -> f32 {
            let t = n as f64 / rate;
            let on = (0.5..1.5).contains(&t) || (2.5..3.0).contains(&t);
            if on {
                (0.25 * (TAU * 2400.0 * t).sin() + 0.1 * (TAU * 3100.0 * t).sin()) as f32
            } else {
                0.0
            }
        };
        let n = (3.6 * rate) as usize;
        let mut gr = Vec::with_capacity(n);
        let mut other = Vec::with_capacity(n);
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f64 / rate;
            let x = (0.2 * (TAU * 200.0 * t).sin() + 0.1 * (TAU * 2500.0 * t).sin()) as f32;
            let v = voice(i);
            let tracks = [[0.0f32; 2], [v, v]];
            let y = c.process(
                [x, x],
                &Keys {
                    notes: 0.0,
                    beat: 0.0,
                    tracks: &tracks,
                },
            );
            gr.push(c.reduction(0, Some(0)).unwrap());
            other.push(c.reduction(0, Some(1)).unwrap());
            out.push(f64::from(y[0]));
        }
        let at = |t: f64| gr[(t * rate) as usize];
        assert!(
            at(0.45) > -0.01,
            "{rate}: quiet before the voice: {}",
            at(0.45)
        );
        assert!(
            at(1.0) < -5.9,
            "{rate}: dips while the voice sings: {}",
            at(1.0)
        );
        assert!(
            at(2.2) > -0.05,
            "{rate}: recovers between phrases: {}",
            at(2.2)
        );
        assert!(at(2.9) < -5.9, "{rate}: dips again: {}", at(2.9));
        assert!(at(3.55) > -0.05);
        // Gain reduction follows the key's envelope: attack ~10 ms.
        let onset = (0.5 * rate) as usize;
        let reached = gr[onset..].iter().position(|g| *g < -6.0 * 0.632).unwrap() as f64 / rate;
        assert!(reached < 0.03, "{rate}: attack {reached}");
        assert!(
            other.iter().all(|g| *g == 0.0),
            "{rate}: the other band never moves"
        );
        // The 200 Hz content is untouched; the 2.5 kHz content dips 6 dB.
        let window = |t0: f64, t1: f64| out[(t0 * rate) as usize..(t1 * rate) as usize].to_vec();
        let low_quiet = amplitude(&window(0.2, 0.45), 200.0, rate);
        let low_voice = amplitude(&window(0.8, 1.3), 200.0, rate);
        assert!(
            (db(low_voice / low_quiet)).abs() < 0.1,
            "{rate}: 200 Hz moved {}",
            db(low_voice / low_quiet)
        );
        let band_quiet = amplitude(&window(0.2, 0.45), 2500.0, rate);
        let band_voice = amplitude(&window(0.8, 1.3), 2500.0, rate);
        assert!(
            (db(band_voice / band_quiet) + 6.0).abs() < 0.3,
            "{rate}: band {}",
            db(band_voice / band_quiet)
        );
    }
}

/// Fourier sine coefficient of harmonic `k` of `f(sin θ)` over one cycle.
fn harmonic(f: impl Fn(f64) -> f64, k: usize) -> f64 {
    let n = 1 << 14;
    let (mut s, mut c) = (0.0, 0.0);
    for i in 0..n {
        let theta = TAU * i as f64 / n as f64;
        let y = f(theta.sin());
        s += y * (k as f64 * theta).sin();
        c += y * (k as f64 * theta).cos();
    }
    (2.0 / n as f64) * s.hypot(c)
}

#[test]
fn saturation_harmonics_match_the_curve() {
    for rate in RATES {
        for (curve, bias, oversampling) in [
            (SaturationCurve::Tape, 0.0, 4),
            (SaturationCurve::Tape, 0.0, 1),
            (SaturationCurve::Tube, 0.2, 2),
            (SaturationCurve::Tube, 0.0, 4),
        ] {
            let (a, drive_db) = (0.5, 12.0);
            let d = 10f64.powf(drive_db / 20.0);
            let b = bias
                + if curve == SaturationCurve::Tube {
                    0.12
                } else {
                    0.0
                };
            let h = 1e-5;
            let slope =
                (saturation_curve(curve, b + h) - saturation_curve(curve, b - h)) / (2.0 * h);
            let f = |x: f64| {
                (saturation_curve(curve, d * a * x + b) - saturation_curve(curve, b)) / (d * slope)
            };
            let spec = block(
                Kind::Saturation {
                    curve,
                    oversampling,
                },
                Field::Attitude,
                &[("drive_db", None, drive_db), ("bias", None, bias)],
            );
            let mut c = chain(vec![spec], rate);
            let hz = 500.0;
            let n = (rate * 0.6) as usize;
            let y = left(&run(&mut c, sine(hz, rate, a), n));
            let tail = &y[n / 2..];
            // The loudness tracking scales the whole wet signal, so the
            // harmonics are measured against the fundamental.
            let (expected_1, measured_1) = (harmonic(f, 1), amplitude(tail, hz, rate));
            for k in 2..=5 {
                let expected = harmonic(f, k) / expected_1;
                let measured = amplitude(tail, hz * k as f64, rate) / measured_1;
                if expected > 2e-4 {
                    let error = db(measured / expected).abs();
                    let tolerance = if oversampling == 1 && k > 3 { 0.6 } else { 0.1 };
                    assert!(
                        error < tolerance,
                        "{rate} {curve:?} x{oversampling} H{k}: {measured} vs {expected}"
                    );
                } else {
                    assert!(
                        measured < 6e-4,
                        "{rate} {curve:?} H{k} should be absent: {measured}"
                    );
                }
            }
            // Symmetric tape has no even harmonics; biased tube does.
            let h2 = amplitude(tail, 2.0 * hz, rate) / amplitude(tail, hz, rate);
            if curve == SaturationCurve::Tape {
                assert!(h2 < 1e-3);
            } else {
                assert!(h2 > 0.01, "{curve:?} second harmonic {h2}");
            }
        }
    }
}

#[test]
fn saturation_small_signal_gain_is_unity_at_every_drive() {
    for drive in [0.0, 12.0, 30.0] {
        let spec = block(
            Kind::Saturation {
                curve: SaturationCurve::Tube,
                oversampling: 2,
            },
            Field::Attitude,
            &[("drive_db", None, drive)],
        );
        let mut c = chain(vec![spec], 48000.0);
        let y = left(&run(&mut c, sine(1000.0, 48000.0, 0.0005), 48000));
        let gain = amplitude(&y[24000..], 1000.0, 48000.0) / 0.0005;
        assert!((db(gain)).abs() < 0.05, "drive {drive}: {gain}");
    }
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

#[test]
fn tape_wow_and_flutter_deviate_pitch_by_the_set_percent() {
    for rate in RATES {
        for (wow, wow_rate, flutter, flutter_rate) in [(0.5, 1.0, 0.0, 7.0), (0.0, 0.5, 0.2, 6.0)] {
            let spec = block(
                Kind::Tape,
                Field::Attitude,
                &[
                    ("wow", None, wow),
                    ("wow_rate", None, wow_rate),
                    ("flutter", None, flutter),
                    ("flutter_rate", None, flutter_rate),
                    ("drift", None, 0.0),
                    ("bump_db", None, 0.0),
                    ("hf_loss", None, 22000.0),
                    ("hiss_db", None, -120.0),
                ],
            );
            let mut c = chain(vec![spec], rate);
            let y = left(&run(&mut c, sine(1000.0, rate, 0.5), (rate * 4.0) as usize));
            let f = crossing_frequencies(&y[(rate * 0.5) as usize..], rate);
            let max = f.iter().cloned().fold(f64::MIN, f64::max);
            let min = f.iter().cloned().fold(f64::MAX, f64::min);
            let deviation = (max - min) / 2.0 / 1000.0 * 100.0;
            let expected = wow + flutter;
            // Zero-crossing periods average over one 1 ms cycle; at 6-7 Hz
            // flutter that trims the peak by under 1 %.
            assert!(
                (deviation - expected).abs() < 0.03 * expected + 0.005,
                "{rate}: wow {wow} flutter {flutter}: measured ±{deviation:.4} %"
            );
            let mean = f.iter().sum::<f64>() / f.len() as f64;
            assert!(
                (mean - 1000.0).abs() < 0.5,
                "{rate}: no net pitch shift {mean}"
            );
        }
    }
}

#[test]
fn tape_hiss_level_and_high_frequency_loss() {
    for rate in RATES {
        let spec = block(
            Kind::Tape,
            Field::Attitude,
            &[
                ("wow", None, 0.0),
                ("flutter", None, 0.0),
                ("hiss_db", None, -50.0),
                ("bump_db", None, 0.0),
                ("hf_loss", None, 22000.0),
            ],
        );
        let mut c = chain(vec![spec], rate);
        // A DC trickle keeps the "follows the music" gate open.
        let y = left(&run(&mut c, |_| [1e-4, 1e-4], (rate * 1.5) as usize));
        let tail = &y[(rate * 0.5) as usize..];
        let mean = tail.iter().sum::<f64>() / tail.len() as f64;
        let hiss: Vec<f64> = tail.iter().map(|v| v - mean).collect();
        // The hiss sits on the tape at -50 dBFS; the playback loss (here
        // a 22 kHz Butterworth, clamped below Nyquist) shapes it slightly.
        let loss = note_dsp::biquad::Coefficients::rbj(
            note_dsp::biquad::Kind::Lowpass,
            rate,
            22000.0,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        let low = note_dsp::biquad::Coefficients::rbj(
            note_dsp::biquad::Kind::Lowpass,
            rate,
            9000.0,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap();
        let a = (-TAU * 400.0 / rate).exp();
        let (mut with, mut without) = (0.0, 0.0);
        for k in 1..4000 {
            let f = k as f64 / 4000.0 * rate / 2.0;
            let w = TAU * f / rate;
            let lp = (1.0 - a) / ((1.0 - a * w.cos()).hypot(a * w.sin()));
            let hp = {
                // 1 - (1 - a) / (1 - a e^{-jw})
                let (re, im) = (1.0 - a * w.cos(), a * w.sin());
                let d = re * re + im * im;
                let (qr, qi) = ((1.0 - a) * re / d, -(1.0 - a) * im / d);
                (1.0 - qr).hypot(-qi)
            };
            let _ = lp;
            let shape = (hp * low.magnitude(f, rate)).powi(2);
            without += shape;
            with += shape * loss.magnitude(f, rate).powi(2);
        }
        let expected = -50.0 + 10.0 * (with / without).log10();
        assert!(
            (db(rms(&hiss)) - expected).abs() < 0.3,
            "{rate}: hiss {} vs {expected}",
            db(rms(&hiss))
        );
        // Silence closes the gate: no hiss after the music stops.
        let quiet = left(&run(&mut c, |_| [0.0, 0.0], (rate * 4.0) as usize));
        assert!(
            quiet[(rate * 3.9) as usize..].iter().all(|v| *v == 0.0),
            "{rate}: idle tape is silent"
        );
        // HF loss: `hf_loss` is the -3 dB point of a Butterworth low-pass;
        // a 10 kHz tone falls by its response. Age lowers the corner by a
        // quarter at full age.
        for (age, corner) in [(0.0, 5000.0), (1.0, 5000.0 * 0.75)] {
            let gain_at = |hz: f64| {
                let spec = block(
                    Kind::Tape,
                    Field::Attitude,
                    &[
                        ("wow", None, 0.0),
                        ("flutter", None, 0.0),
                        ("drift", None, 0.0),
                        ("bump_db", None, 0.0),
                        ("hf_loss", None, 5000.0),
                        ("age", None, age),
                    ],
                );
                let mut c = chain(vec![spec], rate);
                let y = left(&run(&mut c, sine(hz, rate, 0.25), (rate * 0.5) as usize));
                db(amplitude(&y[(rate * 0.25) as usize..], hz, rate) / 0.25)
            };
            let lp = note_dsp::biquad::Coefficients::rbj(
                note_dsp::biquad::Kind::Lowpass,
                rate,
                corner,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
            )
            .unwrap();
            // Age adds random dropouts; allow for one landing in the window.
            let tolerance = if age > 0.0 { 1.5 } else { 0.05 };
            let gain = gain_at(10000.0);
            let expected = db(lp.magnitude(10000.0, rate));
            assert!(
                (gain - expected).abs() < tolerance,
                "{rate} age {age}: {gain} vs {expected}"
            );
            if age == 0.0 {
                let edge = gain_at(corner);
                assert!(
                    (edge + 3.0103).abs() < 0.05,
                    "{rate}: hf_loss is the -3 dB point: {edge:.3} dB"
                );
            }
        }
    }
}

#[test]
fn noise_floor_hum_frequency_and_levels() {
    for rate in RATES {
        for hz in [50.0, 60.0] {
            let spec = block(
                Kind::NoiseFloor,
                Field::Attitude,
                &[
                    ("hum_db", None, -40.0),
                    ("hum_hz", None, hz),
                    ("hum_harmonics", None, 0.0),
                    ("follow", None, 0.0),
                ],
            );
            let mut c = chain(vec![spec], rate);
            let y = left(&run(&mut c, |_| [0.0, 0.0], rate as usize));
            let tail = &y[(rate * 0.2) as usize..];
            assert!(
                (db(rms(tail)) + 40.0).abs() < 0.05,
                "{rate} {hz}: hum {}",
                db(rms(tail))
            );
            let a = amplitude(tail, hz, rate);
            assert!(
                (a - 0.01 * 2f64.sqrt()).abs() < 1e-4,
                "{rate}: a pure {hz} Hz tone ({a})"
            );
            // A neighbouring frequency is absent.
            assert!(amplitude(tail, hz * 1.5, rate) < 1e-5);
        }
        // Harmonics: total stays at the set RMS; the second sits at
        // 0.5 * 0.7 of the fundamental.
        let spec = block(
            Kind::NoiseFloor,
            Field::Attitude,
            &[
                ("hum_db", None, -40.0),
                ("hum_hz", None, 50.0),
                ("hum_harmonics", None, 0.5),
                ("follow", None, 0.0),
            ],
        );
        let mut c = chain(vec![spec], rate);
        let y = left(&run(&mut c, |_| [0.0, 0.0], rate as usize));
        let tail = &y[(rate * 0.2) as usize..];
        assert!((db(rms(tail)) + 40.0).abs() < 0.05);
        let ratio = amplitude(tail, 100.0, rate) / amplitude(tail, 50.0, rate);
        assert!(
            (ratio - 0.35).abs() < 1e-3,
            "{rate}: second harmonic {ratio}"
        );
        // Hiss level, always on.
        let spec = block(
            Kind::NoiseFloor,
            Field::Attitude,
            &[("hiss_db", None, -60.0), ("follow", None, 0.0)],
        );
        let mut c = chain(vec![spec], rate);
        let y = left(&run(&mut c, |_| [0.0, 0.0], rate as usize));
        assert!(
            (db(rms(&y[(rate * 0.2) as usize..])) + 60.0).abs() < 0.3,
            "{rate}: hiss"
        );
        // Crackle: clicks at roughly the set density.
        let spec = block(
            Kind::NoiseFloor,
            Field::Attitude,
            &[
                ("crackle", None, 20.0),
                ("crackle_db", None, -20.0),
                ("follow", None, 0.0),
            ],
        );
        let mut c = chain(vec![spec], rate);
        let y = left(&run(&mut c, |_| [0.0, 0.0], (rate * 10.0) as usize));
        let mut clicks = 0;
        let mut quiet = true;
        for v in &y {
            if v.abs() > 1e-3 && quiet {
                clicks += 1;
                quiet = false;
            } else if v.abs() < 1e-5 {
                quiet = true;
            }
        }
        assert!(
            (120..=280).contains(&clicks),
            "{rate}: {clicks} clicks in 10 s at 20/s"
        );
        assert!(
            y.iter().all(|v| v.abs() < 0.2),
            "{rate}: crackle peaks stay near -20 dBFS"
        );
    }
}

#[test]
fn noise_follows_the_music() {
    let rate = 48000.0;
    let spec = block(
        Kind::NoiseFloor,
        Field::Attitude,
        &[("hiss_db", None, -50.0), ("follow", None, 1.0)],
    );
    let mut c = chain(vec![spec], rate);
    let silent = left(&run(&mut c, |_| [0.0, 0.0], 48000));
    assert!(silent.iter().all(|v| *v == 0.0), "no music, no noise");
    let playing = left(&run(&mut c, sine(440.0, rate, 0.1), 48000));
    let hiss: Vec<f64> = playing
        .iter()
        .enumerate()
        .map(|(n, v)| v - 0.1 * (TAU * 440.0 * (n + 48000) as f64 / rate).sin())
        .collect();
    assert!(
        (db(rms(&hiss[4800..])) + 50.0).abs() < 1.0,
        "hiss under the music {}",
        db(rms(&hiss[4800..]))
    );
    let after = left(&run(&mut c, |_| [0.0, 0.0], (rate * 6.0) as usize));
    assert!(
        after[(rate * 5.5) as usize..].iter().all(|v| *v == 0.0),
        "fades away after"
    );
}

/// Schroeder energy decay: T60 from the -5..-35 dB slope.
fn rt60(y: &[[f32; 2]], rate: f64) -> f64 {
    let energy: Vec<f64> = y
        .iter()
        .map(|s| f64::from(s[0]).powi(2) + f64::from(s[1]).powi(2))
        .collect();
    let mut edc = vec![0.0; energy.len()];
    let mut sum = 0.0;
    for i in (0..energy.len()).rev() {
        sum += energy[i];
        edc[i] = sum;
    }
    let total = edc[0];
    let level: Vec<f64> = edc.iter().map(|e| 10.0 * (e / total).log10()).collect();
    let (start, end) = (
        level.iter().position(|l| *l < -5.0).unwrap(),
        level.iter().position(|l| *l < -35.0).unwrap(),
    );
    // Least-squares slope in dB per second.
    let n = (end - start) as f64;
    let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
    for (i, l) in level[start..end].iter().enumerate() {
        let x = i as f64 / rate;
        sx += x;
        sy += l;
        sxx += x * x;
        sxy += x * l;
    }
    let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    -60.0 / slope
}

fn fdn(rate: f64, values: &[(&str, Option<usize>, f64)]) -> Chain {
    let mut v = vec![
        ("mix", None, 1.0),
        ("damping", None, 0.0),
        ("modulation", None, 0.0),
        ("early", None, 0.0),
        ("low_cut", None, 20.0),
        ("high_cut", None, 20000.0),
        ("predelay", None, 0.0),
    ];
    v.extend_from_slice(values);
    chain(vec![block(Kind::Reverb, Field::Environment, &v)], rate)
}

#[test]
fn reverb_rt60_matches_decay() {
    for rate in RATES {
        for (decay, size) in [(0.6, 0.3), (2.0, 0.6), (5.0, 0.9)] {
            let mut c = fdn(rate, &[("decay", None, decay), ("size", None, size)]);
            let y = run(
                &mut c,
                |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
                (rate * decay * 1.6) as usize,
            );
            let measured = rt60(&y, rate);
            assert!(
                (measured / decay - 1.0).abs() < 0.08,
                "{rate}: decay {decay} size {size}: RT60 {measured:.3} s"
            );
        }
    }
}

#[test]
fn reverb_damping_shortens_the_high_end_and_modulation_keeps_rt60() {
    let rate = 48000.0;
    let band = |y: &[[f32; 2]], hz: f64| -> f64 {
        // Band-filter the response, then measure its RT60.
        let mut f = [note_dsp::biquad::Biquad::new(
            note_dsp::biquad::Coefficients::rbj(
                note_dsp::biquad::Kind::Bandpass,
                rate,
                hz,
                2.0,
                0.0,
            )
            .unwrap(),
        ); 2];
        let filtered: Vec<[f32; 2]> = y
            .iter()
            .map(|s| [f[0].process(s[0]), f[1].process(s[1])])
            .collect();
        rt60(&filtered, rate)
    };
    let mut c = fdn(
        rate,
        &[
            ("decay", None, 3.0),
            ("damping", None, 0.6),
            ("damping_hz", None, 2000.0),
            ("size", None, 0.7),
        ],
    );
    let y = run(
        &mut c,
        |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
        (rate * 5.0) as usize,
    );
    let low = band(&y, 300.0);
    let high = band(&y, 8000.0);
    assert!((low / 3.0 - 1.0).abs() < 0.12, "low band {low}");
    // Above the corner the decay approaches 1 - 0.9 * 0.6 = 0.46 of it.
    assert!(
        high / low < 0.6 && high / low > 0.35,
        "high band {high} vs {low}"
    );
    let mut m = fdn(rate, &[("decay", None, 2.0), ("modulation", None, 1.0)]);
    let y = run(
        &mut m,
        |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
        (rate * 3.2) as usize,
    );
    assert!((rt60(&y, rate) / 2.0 - 1.0).abs() < 0.08);
}

#[test]
fn reverb_predelay_and_stereo_decorrelation() {
    for rate in RATES {
        let onset = |predelay: f64| -> f64 {
            let mut c = fdn(
                rate,
                &[
                    ("predelay", None, predelay),
                    ("early", None, 1.0),
                    ("diffusion", None, 0.0),
                ],
            );
            let y = run(
                &mut c,
                |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
                (rate * 0.5) as usize,
            );
            y.iter()
                .position(|s| s[0].abs().max(s[1].abs()) > 1e-3)
                .unwrap() as f64
                / rate
        };
        let gap = onset(0.1) - onset(0.0);
        assert!(
            (gap - 0.1).abs() < 2.0 / rate + 1e-9,
            "{rate}: predelay {gap}"
        );
        let correlation = |width: f64| -> f64 {
            let mut c = fdn(rate, &[("width", None, width), ("decay", None, 2.0)]);
            let y = run(
                &mut c,
                |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
                (rate * 1.0) as usize,
            );
            let tail = &y[(rate * 0.1) as usize..];
            let (l, r) = (left(tail), right(tail));
            let lr: f64 = l.iter().zip(&r).map(|(a, b)| a * b).sum();
            lr / (l.iter().map(|a| a * a).sum::<f64>() * r.iter().map(|b| b * b).sum::<f64>())
                .sqrt()
        };
        assert!(
            correlation(1.0).abs() < 0.2,
            "{rate}: decorrelated {}",
            correlation(1.0)
        );
        assert!(correlation(0.0) > 0.999, "{rate}: mono at width 0");
    }
}

#[test]
fn impulse_reverb_convolves_a_resampled_normalized_response() {
    // A two-tap response at 48 kHz: 1 at 10 ms, -0.5 at 30 ms.
    let mut left_ir = vec![0.0f32; 2400];
    left_ir[480] = 1.0;
    left_ir[1440] = -0.5;
    let data = Arc::new(ImpulseData {
        rate: 48000.0,
        left: left_ir,
        right: None,
    });
    let norm = 1.0 / (1.0f64 + 0.25).sqrt();
    for rate in RATES {
        let spec = block(
            Kind::Impulse {
                impulse: data.clone(),
            },
            Field::Environment,
            &[("mix", None, 1.0)],
        );
        let mut c = chain(vec![spec], rate);
        let y = left(&run(
            &mut c,
            |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
            (rate * 0.05) as usize,
        ));
        let peak_near = |t: f64| -> (f64, f64) {
            let centre = (t * rate) as usize;
            let w = (rate * 0.002) as usize;
            let (i, v) = y[centre - w..centre + w]
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap();
            ((centre - w + i) as f64 / rate, *v)
        };
        let (t1, a1) = peak_near(0.010);
        let (t2, a2) = peak_near(0.030);
        assert!(
            (t1 - 0.010).abs() < 1.5 / rate && (t2 - 0.030).abs() < 1.5 / rate,
            "{rate}: taps at {t1}, {t2}"
        );
        // Unit energy at 48 kHz; resampling keeps the response's shape, so
        // the tap ratio holds and the level scales with the rate.
        assert!(
            (a2 / a1 + 0.5).abs() < 0.03,
            "{rate}: tap ratio {}",
            a2 / a1
        );
        if rate == 48000.0 {
            assert!((a1 - norm).abs() < 1e-4, "unit energy: {a1}");
        }
    }
}

#[test]
fn mix_cross_fades_linearly_for_dynamics_and_at_equal_power_for_spaces() {
    // A reverb at mix 0.3: the dry impulse arrives at cos(0.3 · π/2) (the
    // network's first output is later).
    for (kind, field) in [
        (Kind::Reverb, Field::Environment),
        (Kind::Delay, Field::Environment),
    ] {
        let mut c = chain(
            vec![block(
                kind.clone(),
                field,
                &[("mix", None, 0.3), ("predelay", None, 0.0)]
                    .iter()
                    .filter(|(n, _, _)| *n == "mix" || kind == Kind::Reverb)
                    .copied()
                    .collect::<Vec<_>>(),
            )],
            48000.0,
        );
        let y = c.process([1.0, 1.0], &Keys::NONE);
        assert!(
            (f64::from(y[0]) - (0.3 * PI / 2.0).cos()).abs() < 1e-6,
            "{kind:?}: {}",
            y[0]
        );
    }
    // A gain at mix 0.3 is linear: 0.7 dry + 0.3 wet.
    let mut c = chain(
        vec![block(
            Kind::Gain,
            Field::Attitude,
            &[("gain_db", None, -60.0), ("mix", None, 0.3)],
        )],
        48000.0,
    );
    let y = c.process([1.0, 1.0], &Keys::NONE);
    assert!((f64::from(y[0]) - (0.7 + 0.3 * 0.001)).abs() < 1e-6);
}

#[test]
fn delay_time_and_feedback_decay() {
    for rate in RATES {
        let (time, feedback) = (0.25, 0.5);
        let spec = block(
            Kind::Delay,
            Field::Environment,
            &[
                ("time", None, time),
                ("feedback", None, feedback),
                ("tone", None, 20000.0),
                ("low_cut", None, 20.0),
                ("wobble", None, 0.0),
                ("spread", None, 0.0),
                ("drive", None, 0.0),
                ("mix", None, 1.0),
            ],
        );
        let mut c = chain(vec![spec], rate);
        // A short zero-mean burst: 4 ms of 2 kHz under a Hann window.
        let burst = (rate * 0.004) as usize;
        let y = left(&run(
            &mut c,
            |n| {
                if n < burst {
                    let w = 0.5 - 0.5 * (TAU * n as f64 / burst as f64).cos();
                    let v = (w * (TAU * 2000.0 * n as f64 / rate).sin()) as f32;
                    [v, v]
                } else {
                    [0.0, 0.0]
                }
            },
            (rate * 1.3) as usize,
        ));
        // Each echo's energy centroid and energy.
        let mut echoes = Vec::new();
        for k in 1..=4 {
            let centre = k as f64 * time * rate;
            let w = (rate * 0.01) as usize;
            let range = centre as usize - w..centre as usize + w + burst;
            let energy: f64 = y[range.clone()].iter().map(|v| v * v).sum();
            let moment: f64 = y[range.clone()]
                .iter()
                .enumerate()
                .map(|(i, v)| (range.start + i) as f64 * v * v)
                .sum();
            echoes.push((moment / energy / rate, energy));
        }
        let own = (burst as f64 - 1.0) / 2.0 / rate;
        for (k, (t, _)) in echoes.iter().enumerate() {
            let expected = (k + 1) as f64 * time + own;
            // Two samples, or the open tone filter's own group delay
            // (about 8 µs per pass) where that is more.
            let tolerance = (2.0 / rate).max(k as f64 * 10e-6);
            assert!(
                (t - expected).abs() < tolerance,
                "{rate}: echo {k} at {t}, expected {expected}"
            );
        }
        for w in echoes.windows(2) {
            let ratio = (w[1].1 / w[0].1).sqrt();
            assert!(
                (ratio - feedback).abs() < 0.01,
                "{rate}: echo ratio {ratio}"
            );
        }
    }
}

#[test]
fn chorus_ensemble_width_and_gain() {
    let rate = 48000.0;
    for mode in [ChorusMode::Chorus, ChorusMode::Ensemble] {
        let spec = block(
            Kind::Chorus { mode },
            Field::Attitude,
            &[
                ("mix", None, 1.0),
                ("depth", None, 3.0),
                ("rate", None, 1.0),
            ],
        );
        let mut c = chain(vec![spec], rate);
        let y = run(&mut c, sine(1000.0, rate, 0.3), 96000);
        // Pitch moves (modulated delay), stereo differs.
        let f = crossing_frequencies(&left(&y[4800..]), rate);
        let spread =
            f.iter().cloned().fold(f64::MIN, f64::max) - f.iter().cloned().fold(f64::MAX, f64::min);
        assert!(spread > 2.0, "{mode:?}: pitch modulation {spread}");
        let difference: f64 = y[4800..].iter().map(|s| f64::from(s[0] - s[1]).abs()).sum();
        assert!(difference > 100.0, "{mode:?}: stereo");
    }
    // Width 0 folds to mono; 2 doubles the side.
    let x = |_| [0.5f32, -0.1f32];
    let mut mono = chain(
        vec![block(
            Kind::Width,
            Field::Environment,
            &[("width", None, 0.0)],
        )],
        rate,
    );
    let y = run(&mut mono, x, 4800);
    assert!((y[4799][0] - 0.2).abs() < 1e-6 && (y[4799][1] - 0.2).abs() < 1e-6);
    let mut wide = chain(
        vec![block(
            Kind::Width,
            Field::Environment,
            &[("width", None, 2.0)],
        )],
        rate,
    );
    let y = run(&mut wide, x, 4800);
    assert!((y[4799][0] - 0.8).abs() < 1e-6 && (y[4799][1] + 0.4).abs() < 1e-6);
    // Bass mono: a 40 Hz side signal is removed, a 2 kHz one kept.
    let mut bass = chain(
        vec![block(
            Kind::Width,
            Field::Environment,
            &[("bass_mono", None, 150.0)],
        )],
        rate,
    );
    let side = |hz: f64| {
        move |n: usize| {
            let v = (0.3 * (TAU * hz * n as f64 / rate).sin()) as f32;
            [v, -v]
        }
    };
    let y = run(&mut bass, side(40.0), 48000);
    let l = left(&y[24000..]);
    assert!(amplitude(&l, 40.0, rate) < 0.3 * 0.02);
    let mut bass = chain(
        vec![block(
            Kind::Width,
            Field::Environment,
            &[("bass_mono", None, 150.0)],
        )],
        rate,
    );
    let y = run(&mut bass, side(2000.0), 48000);
    assert!((amplitude(&left(&y[24000..]), 2000.0, rate) / 0.3 - 1.0).abs() < 0.01);
    // Gain.
    let mut g = chain(
        vec![block(
            Kind::Gain,
            Field::Attitude,
            &[("gain_db", None, -6.0)],
        )],
        rate,
    );
    let y = run(&mut g, |_| [0.5, 0.5], 4800);
    assert!((f64::from(y[4799][0]) - 0.5 * 10f64.powf(-6.0 / 20.0)).abs() < 1e-6);
}

#[test]
fn renders_repeat_and_seeds_decide_the_noise() {
    let rate = 48000.0;
    let spec = |seed| ChainSpec {
        blocks: vec![
            block(
                Kind::Tape,
                Field::Attitude,
                &[("hiss_db", None, -60.0), ("age", None, 0.7)],
            ),
            block(
                Kind::NoiseFloor,
                Field::Attitude,
                &[
                    ("crackle", None, 10.0),
                    ("hiss_db", None, -70.0),
                    ("follow", None, 0.0),
                ],
            ),
            block(
                Kind::Reverb,
                Field::Environment,
                &[("modulation", None, 1.0)],
            ),
            block(Kind::Delay, Field::Environment, &[("wobble", None, 1.0)]),
        ],
        seed,
    };
    let render = |seed| {
        let mut c = Chain::prepare(&spec(seed), rate).unwrap();
        run(&mut c, sine(220.0, rate, 0.2), 96000)
    };
    let (a, b, c) = (render(1), render(1), render(2));
    assert!(a
        .iter()
        .zip(&b)
        .all(|(x, y)| x[0].to_bits() == y[0].to_bits() && x[1].to_bits() == y[1].to_bits()));
    assert!(a.iter().zip(&c).any(|(x, y)| x != y));
}

#[test]
fn spec_validation_and_field_rules() {
    assert_eq!(Kind::Reverb.fields(), &[Field::Environment]);
    assert_eq!(Kind::Tape.fields(), &[Field::Attitude]);
    assert_eq!(Kind::Delay.fields().len(), 2);
    assert_eq!(Kind::Limiter.fields().len(), 2);
    let mut bad = BlockSpec::new(Kind::Tape, Field::Attitude);
    bad.values[0] = 99.0;
    assert!(matches!(
        Chain::prepare(
            &ChainSpec {
                blocks: vec![bad],
                seed: 0
            },
            48000.0
        ),
        Err(ChainError::Range { .. })
    ));
    assert!(Chain::prepare(&ChainSpec::default(), 1000.0).is_err());
    let keyed = |n| {
        BlockSpec::new(
            Kind::Compressor {
                key: KeySource::Track(n),
                detector: Detector::Peak,
            },
            Field::Attitude,
        )
    };
    assert!(matches!(
        Chain::prepare(
            &ChainSpec {
                blocks: vec![keyed(0), keyed(1)],
                seed: 0
            },
            48000.0
        ),
        Err(ChainError::KeyTracks)
    ));
    // Every table ends in mix and has sane defaults.
    for kind in [
        Kind::Eq {
            bands: vec![EqBand {
                shape: EqShape::Peak,
                slope: 12,
            }],
        },
        Kind::Tape,
        Kind::NoiseFloor,
        Kind::Reverb,
        Kind::Delay,
        Kind::Width,
        Kind::Gain,
        Kind::Limiter,
        Kind::Chorus {
            mode: ChorusMode::Ensemble,
        },
        Kind::Saturation {
            curve: SaturationCurve::Tape,
            oversampling: 2,
        },
        Kind::Compressor {
            key: KeySource::Own,
            detector: Detector::Rms,
        },
        Kind::DynamicEq {
            key: KeySource::Notes,
            bands: vec![DynamicBand {
                shape: DynamicShape::LowShelf,
                mode: DynamicMode::Expand,
            }],
        },
    ] {
        let params = kind.params();
        assert_eq!(params.last().unwrap().param.name, "mix", "{kind:?}");
        for p in &params {
            assert!(
                p.param.min <= p.param.default && p.param.default <= p.param.max,
                "{kind:?} {p:?}"
            );
        }
        // Prepares and runs at every rate.
        for rate in RATES {
            let mut c = Chain::prepare(
                &ChainSpec {
                    blocks: vec![BlockSpec::new(kind.clone(), kind.fields()[0])],
                    seed: 3,
                },
                rate,
            )
            .unwrap();
            for n in 0..2000 {
                let y = c.process(sine(440.0, rate, 0.3)(n), &Keys::NONE);
                assert!(y[0].is_finite() && y[1].is_finite());
            }
        }
    }
    let _ = PI;
}

#[test]
fn key_order_runs_sources_first_and_refuses_cycles() {
    // Bus 3 is keyed by track 0, which plays through bus 5.
    let mut routes = [0u32; 2];
    routes[0] = 1 << 5;
    routes[1] = 1 << 3;
    let mut keys = [None; 8];
    keys[3] = Some(0);
    let mut out = [0usize; 8];
    let n = key_order(&[3, 5, 1], &routes, &keys, &mut out).unwrap();
    assert_eq!(&out[..n], &[5, 1, 3]);
    // Track 0 also plays through bus 3: a cycle.
    routes[0] |= 1 << 3;
    assert!(matches!(
        key_order(&[3, 5], &routes, &keys, &mut out),
        Err(ChainError::KeyCycle { bus: 3, track: 0 })
    ));
    // Two buses keyed by each other's tracks.
    let routes = [1u32 << 2, 1u32 << 4];
    let mut keys = [None; 8];
    keys[2] = Some(1);
    keys[4] = Some(0);
    assert!(key_order(&[2, 4], &routes, &keys, &mut out).is_err());
}

/// An independent true-peak reading as BS.1770 defines it (4x
/// oversampling), through a 64-tap Hann-windowed sinc per phase (four
/// times the limiter's own detector).
fn true_peak(x: &[f64]) -> f64 {
    true_peak_at(x, 4)
}
fn true_peak_at(x: &[f64], phases: usize) -> f64 {
    let phases_ = phases;
    const TAPS: usize = 64;
    let half = TAPS as f64 / 2.0;
    let kernels: Vec<Vec<f64>> = (1..phases_)
        .map(|p| {
            (0..TAPS)
                .map(|t| {
                    let d = t as f64 - (half - 1.0) - p as f64 / phases_ as f64;
                    let sinc = (PI * d).sin() / (PI * d);
                    sinc * (0.5 + 0.5 * (PI * d / (half + 1.0)).cos())
                })
                .collect()
        })
        .collect();
    let mut peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for i in TAPS / 2 - 1..x.len().saturating_sub(TAPS / 2) {
        let w = &x[i + 1 - TAPS / 2..=i + TAPS / 2];
        for k in &kernels {
            let v: f64 = w.iter().zip(k).map(|(a, b)| a * b).sum();
            peak = peak.max(v.abs());
        }
    }
    peak
}
/// A stereo test signal by frame.
type Signal = Box<dyn Fn(usize) -> [f32; 2]>;
fn limiter(rate: f64, ceiling_db: f64, release: f64) -> Chain {
    chain(
        vec![block(
            Kind::Limiter,
            Field::Attitude,
            &[("ceiling_db", None, ceiling_db), ("release", None, release)],
        )],
        rate,
    )
}

#[test]
fn limiter_is_a_pure_delay_below_its_ceiling() {
    for rate in RATES {
        let mut c = limiter(rate, -1.0, 0.08);
        let latency = c.latency();
        assert_eq!(
            latency,
            (LIMITER_LOOKAHEAD_SECONDS * rate).ceil() as usize + 15,
            "look-ahead plus the detector"
        );
        let x = sine(997.0, rate, 0.5);
        let frames = (0.2 * rate) as usize;
        let y = run(&mut c, &x, frames);
        for (n, out) in y.iter().enumerate().skip(latency) {
            assert_eq!(*out, x(n - latency), "{rate}: frame {n}");
        }
        assert_eq!(c.reduction(0, None), Some(0.0));
    }
}

#[test]
fn limiter_holds_the_true_peak_ceiling() {
    for rate in RATES {
        for ceiling in [-1.0, -6.0] {
            let frames = (0.6 * rate) as usize;
            let mut noise = 0x2545_f491_4f6c_dd1d_u64;
            let mut white = move || {
                noise ^= noise << 13;
                noise ^= noise >> 7;
                noise ^= noise << 17;
                (noise >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
            };
            let noise: Vec<f64> = (0..frames).map(|_| white()).collect();
            let low = note_dsp::biquad::Coefficients::rbj(
                note_dsp::biquad::Kind::Lowpass,
                rate,
                16000.0,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
            )
            .unwrap();
            let (mut lp0, mut lp1) = (
                note_dsp::biquad::Biquad::new(low),
                note_dsp::biquad::Biquad::new(low),
            );
            let banded: Vec<f64> = noise
                .iter()
                .map(|v| f64::from(lp1.process(lp0.process(*v as f32))) * 1.6)
                .collect();
            let signals: Vec<(&str, Signal)> = vec![
                // A +12 dB tone that starts on a full-scale sample.
                (
                    "loud tone",
                    Box::new(move |n| {
                        let v = (4.0 * (TAU * 1000.0 * n as f64 / rate + 0.5 * PI).sin()) as f32;
                        [v, -v]
                    }),
                ),
                // A quarter-rate tone sampled 45° off its crests: every
                // sample reads 3 dB under the true peak.
                (
                    "inter-sample",
                    Box::new(move |n| {
                        let v = (1.2 * (0.5 * PI * n as f64 + 0.25 * PI).sin()) as f32;
                        [v, v]
                    }),
                ),
                // Loud bursts of music-band noise (below 16 kHz) with
                // silence between.
                (
                    "noise bursts",
                    Box::new(move |n| {
                        let on = ((n as f64 / rate * 8.0) as usize).is_multiple_of(2);
                        let v = if on { (2.5 * banded[n]) as f32 } else { 0.0 };
                        [v, 0.5 * v]
                    }),
                ),
                // A kick: a decaying low thump with a click on top.
                (
                    "kick",
                    Box::new(move |n| {
                        let t = (n as f64 / rate) % 0.25;
                        let v = 3.0 * (-t / 0.08).exp() * (TAU * 55.0 * t).sin()
                            + if t * rate < 3.0 { 1.5 } else { 0.0 };
                        [v as f32, v as f32]
                    }),
                ),
            ];
            // Full-band white noise is the detector's hardest case: its
            // 32-tap interpolator truncates content near Nyquist.
            let full: Box<dyn Fn(usize) -> [f32; 2]> = Box::new(move |n| {
                let v = (2.5 * noise[n]) as f32;
                [v, v]
            });
            let mut c = limiter(rate, ceiling, 0.05);
            let y = run(&mut c, &*full, frames);
            let worst = db(true_peak(&left(&y)));
            println!("{rate} Hz, ceiling {ceiling} dB, full-band white noise: {worst:.3} dBTP");
            assert!(
                worst <= ceiling + 0.75,
                "{rate} {ceiling} white noise: {worst}"
            );
            for (name, x) in signals {
                let mut c = limiter(rate, ceiling, 0.05);
                let y = run(&mut c, &*x, frames);
                let input_peak = db(true_peak(&left(&(0..frames).map(&*x).collect::<Vec<_>>())));
                let (l, r) = (db(true_peak(&left(&y))), db(true_peak(&right(&y))));
                let peak = l.max(r);
                let fine = db(true_peak_at(&left(&y), 8).max(true_peak_at(&right(&y), 8)));
                println!("{rate} Hz, ceiling {ceiling} dB, {name}: input {input_peak:.2} dBTP -> {peak:.3} dBTP (8x {fine:.3})");
                assert!(peak <= ceiling + 0.1, "{rate} {ceiling} {name}: {peak}");
                assert!(
                    peak > ceiling - 1.5,
                    "{rate} {ceiling} {name}: it limits to the ceiling, not under: {peak}"
                );
            }
        }
    }
}

#[test]
fn limiter_releases_with_its_time_constant() {
    for rate in RATES {
        for release in [0.03, 0.2] {
            let mut c = limiter(rate, -6.0, release);
            let stop = (0.3 * rate) as usize;
            let frames = stop + (9.0 * release * rate) as usize;
            let mut gains = Vec::with_capacity(frames);
            for n in 0..frames {
                let a = if n < stop { 2.0 } else { 0.05 };
                let v = (a * (TAU * 500.0 * n as f64 / rate).sin()) as f32;
                c.process([v, v], &Keys::NONE);
                gains.push(10f64.powf(c.reduction(0, None).unwrap() / 20.0));
            }
            let low = gains[stop - 1];
            assert!(
                (db(low) - (-6.0 - 6.02)).abs() < 0.3,
                "{rate}: held at {}",
                db(low)
            );
            // From the request's end (the loud tone has left the detector
            // and the hold), the gain climbs 1 - 1/e of the way in about
            // `release` (plus half the box's ramp).
            let lookahead = (LIMITER_LOOKAHEAD_SECONDS * rate).ceil() as usize;
            let start = stop + 16 + lookahead + 1;
            let target = low + (1.0 - low) * (1.0 - (-1.0f64).exp());
            let reached = gains[start..].iter().position(|g| *g >= target).unwrap() as f64 / rate;
            let expected = release + 0.5 * LIMITER_LOOKAHEAD_SECONDS;
            println!(
                "{rate} Hz release {release}: 63 % after {:.2} ms (expected {:.2})",
                reached * 1e3,
                expected * 1e3
            );
            assert!(
                (reached - expected).abs() < 0.1 * release + 0.5e-3,
                "{rate} {release}: {reached}"
            );
            assert!(gains.last().unwrap() > &0.999);
        }
    }
}

#[test]
fn a_biased_oversampled_saturation_is_silent_from_its_first_frame() {
    // A curve with a bias (the tube's built-in one, or a set bias) works
    // around an operating point; the oversampler starts there, so a chain
    // installed on a live bus does not thump.
    for rate in RATES {
        for curve in [
            SaturationCurve::Tape,
            SaturationCurve::Tube,
            SaturationCurve::Transformer,
        ] {
            for oversampling in [1, 2, 4] {
                for bias in [0.0, 0.3, -0.25] {
                    let mut c = chain(
                        vec![block(
                            Kind::Saturation {
                                curve,
                                oversampling,
                            },
                            Field::Attitude,
                            &[("drive_db", None, 12.0), ("bias", None, bias)],
                        )],
                        rate,
                    );
                    let y = run(&mut c, |_| [0.0; 2], (0.2 * rate) as usize);
                    let peak = y
                        .iter()
                        .fold(0.0f32, |m, s| m.max(s[0].abs()).max(s[1].abs()));
                    assert!(
                        peak < 1e-4,
                        "{rate} {curve:?} {oversampling}x bias {bias}: {peak}"
                    );
                }
            }
        }
    }
}

/// Seeded approximately-Gaussian noise at `rms`, the same on both channels.
fn noise(rms: f64, seed: u64) -> impl FnMut(usize) -> [f32; 2] {
    let mut s = seed | 1;
    move |_| {
        let mut g = 0.0;
        for _ in 0..4 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            g += (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        }
        let v = (g * 0.866_025 * rms) as f32;
        [v, v]
    }
}
fn run_mut(
    chain: &mut Chain,
    mut input: impl FnMut(usize) -> [f32; 2],
    frames: usize,
) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|n| chain.process(input(n), &Keys::NONE))
        .collect()
}
const AUDIBLE_RATES: [f64; 3] = [44100.0, 48000.0, 96000.0];

#[test]
fn ensemble_and_chorus_feedback_are_stable_at_their_maximum() {
    for rate in AUDIBLE_RATES {
        for mode in [ChorusMode::Chorus, ChorusMode::Ensemble] {
            for feedback in [0.6, -0.6] {
                let spec = block(
                    Kind::Chorus { mode },
                    Field::Attitude,
                    &[
                        ("mix", None, 1.0),
                        ("depth", None, 3.0),
                        ("feedback", None, feedback),
                    ],
                );
                let mut c = chain(vec![spec], rate);
                let y = run_mut(&mut c, noise(0.25, 3), (rate * 3.0) as usize);
                let l = left(&y);
                let peak = l.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                let level = db(rms(&l[(rate * 2.5) as usize..]) / 0.25);
                println!(
                    "{rate} {mode:?} feedback {feedback}: peak {peak:.2}, level {level:.1} dB"
                );
                assert!(
                    l.iter().all(|v| v.is_finite()) && peak < 2.0,
                    "{rate} {mode:?} feedback {feedback}: peak {peak}"
                );
                assert!(
                    level > -12.0 && level < 6.0,
                    "{rate} {mode:?} feedback {feedback}: level {level:.1} dB"
                );
            }
        }
    }
}

#[test]
fn chorus_and_ensemble_leave_the_bass_whole() {
    // Half wet at equal power: the dry carries the bass at cos(pi/4), the
    // high-passed wet adds nothing that combs it.
    let rate = 48000.0;
    for mode in [ChorusMode::Chorus, ChorusMode::Ensemble] {
        for hz in [40.0, 50.0, 70.0, 100.0] {
            let spec = block(
                Kind::Chorus { mode },
                Field::Attitude,
                &[("mix", None, 0.5)],
            );
            let mut c = chain(vec![spec], rate);
            let y = left(&run(&mut c, sine(hz, rate, 0.3), (rate * 2.0) as usize));
            let gain = db(amplitude(&y[(rate * 1.0) as usize..], hz, rate) / 0.3);
            let dry = db(std::f64::consts::FRAC_1_SQRT_2);
            println!("{mode:?} {hz} Hz at mix 0.5: {gain:.2} dB (dry alone {dry:.2})");
            assert!(
                (gain - dry).abs() < 1.0,
                "{mode:?} {hz} Hz: {gain:.2} dB (dry {dry:.2})"
            );
        }
    }
}

#[test]
fn chorus_spread_is_live() {
    let rate = 48000.0;
    for mode in [ChorusMode::Chorus, ChorusMode::Ensemble] {
        let spec = block(
            Kind::Chorus { mode },
            Field::Attitude,
            &[
                ("mix", None, 1.0),
                ("spread", None, 0.0),
                ("depth", None, 3.0),
            ],
        );
        let mut c = chain(vec![spec], rate);
        let difference = |y: &[[f32; 2]]| -> f64 {
            y.iter().map(|s| f64::from(s[0] - s[1]).abs()).sum::<f64>() / y.len() as f64
        };
        let before = run(&mut c, sine(700.0, rate, 0.3), 48000);
        assert!(difference(&before) < 1e-6, "{mode:?}: spread 0 is mono");
        c.set(3, 1.0).unwrap();
        let after = run(&mut c, sine(700.0, rate, 0.3), 48000);
        assert!(
            difference(&after[24000..]) > 0.01,
            "{mode:?}: spread 1 set live widens: {}",
            difference(&after[24000..])
        );
    }
}

/// RT60 of `y` band-filtered around `hz`.
fn band_rt60(y: &[[f32; 2]], hz: f64, rate: f64) -> f64 {
    let mut f = [note_dsp::biquad::Biquad::new(
        note_dsp::biquad::Coefficients::rbj(note_dsp::biquad::Kind::Bandpass, rate, hz, 2.0, 0.0)
            .unwrap(),
    ); 2];
    let filtered: Vec<[f32; 2]> = y
        .iter()
        .map(|s| [f[0].process(s[0]), f[1].process(s[1])])
        .collect();
    rt60(&filtered, rate)
}

#[test]
fn reverb_high_frequency_decay_is_the_set_decay_at_every_rate_and_size() {
    // With no damping every frequency decays in `decay`: the reads lose no
    // top end (whole samples, or all-pass interpolation when modulated).
    let decay = 3.0;
    for rate in AUDIBLE_RATES {
        for (size, modulation) in [(0.3, 0.0), (0.8, 0.0), (0.6, 0.5)] {
            let mut c = fdn(
                rate,
                &[
                    ("decay", None, decay),
                    ("size", None, size),
                    ("modulation", None, modulation),
                ],
            );
            let y = run(
                &mut c,
                |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
                (rate * decay * 1.4) as usize,
            );
            let (low, high) = (band_rt60(&y, 500.0, rate), band_rt60(&y, 10000.0, rate));
            println!("{rate} size {size} modulation {modulation}: RT60 500 Hz {low:.2} s, 10 kHz {high:.2} s");
            assert!(
                (high / decay - 1.0).abs() < 0.06 && (low / decay - 1.0).abs() < 0.06,
                "{rate} size {size} modulation {modulation}: 500 Hz {low:.2} s, 10 kHz {high:.2} s"
            );
        }
    }
}

/// The strongest frequency (700-1300 Hz, 1 Hz steps) of each `seconds`
/// window of `x`; the one furthest from `hz`.
fn worst_dominant(x: &[f64], hz: f64, rate: f64, seconds: f64) -> f64 {
    x.chunks((rate * seconds) as usize)
        .filter(|w| w.len() as f64 >= rate * seconds * 0.99)
        .map(|w| {
            (700..=1300)
                .map(|f| (f as f64, amplitude(w, f as f64, rate)))
                .fold((0.0, 0.0), |best, c| if c.1 > best.1 { c } else { best })
                .0
        })
        .fold(hz, |worst, f| {
            if (f - hz).abs() > (worst - hz).abs() {
                f
            } else {
                worst
            }
        })
}

#[test]
fn reverb_size_and_predelay_moves_keep_the_pitch() {
    for rate in AUDIBLE_RATES {
        for (param, from, to) in [
            ("size", 0.3, 0.7),
            ("size", 0.9, 0.1),
            ("predelay", 0.02, 0.12),
        ] {
            let mut c = fdn(
                rate,
                &[
                    ("decay", None, 2.0),
                    (param, None, from),
                    ("early", None, 0.3),
                ],
            );
            let index = PARAMS_REVERB.iter().position(|p| *p == param).unwrap();
            run(&mut c, sine(1000.0, rate, 0.2), rate as usize);
            c.set(index, to).unwrap();
            let y = left(&run(&mut c, sine(1000.0, rate, 0.2), (rate * 0.8) as usize));
            let f = worst_dominant(&y, 1000.0, rate, 0.1);
            println!("{rate}: {param} {from} -> {to}: dominant {f} Hz");
            assert!(
                (f - 1000.0).abs() <= 8.0,
                "{rate}: {param} {from} -> {to}: the tail stays at 1 kHz ({f} Hz)"
            );
        }
    }
}
const PARAMS_REVERB: [&str; 14] = [
    "size",
    "decay",
    "predelay",
    "damping",
    "damping_hz",
    "diffusion",
    "modulation",
    "width",
    "early",
    "low_cut",
    "high_cut",
    "mono_below",
    "bass_ratio",
    "mix",
];

/// Peak pitch deviation (%) of a 1 kHz tone, from its zero crossings.
fn deviation(y: &[f64], rate: f64) -> f64 {
    let f = crossing_frequencies(y, rate);
    f.iter().fold(0.0f64, |m, v| m.max((v - 1000.0).abs())) / 1000.0 * 100.0
}
fn tape(values: &[(&str, Option<usize>, f64)], rate: f64) -> Chain {
    let mut v = vec![
        ("bump_db", None, 0.0),
        ("hf_loss", None, 22000.0),
        ("hiss_db", None, -120.0),
        ("flutter", None, 0.0),
    ];
    v.extend_from_slice(values);
    chain(vec![block(Kind::Tape, Field::Attitude, &v)], rate)
}
const TAPE_PARAMS: [&str; 11] = [
    "wow",
    "wow_rate",
    "flutter",
    "flutter_rate",
    "drift",
    "bump_db",
    "bump_hz",
    "hf_loss",
    "hiss_db",
    "age",
    "mix",
];

#[test]
fn tape_wow_is_the_stated_peak_with_drift_and_age() {
    for rate in [44100.0, 96000.0] {
        for (wow, wow_rate, drift, age) in [
            (0.3, 0.1, 0.5, 0.0),
            (0.3, 0.55, 1.0, 0.0),
            (0.4, 0.55, 0.5, 0.75),
            (0.5, 2.0, 0.0, 1.0),
            (2.0, 0.1, 1.0, 1.0),
        ] {
            let mut c = tape(
                &[
                    ("wow", None, wow),
                    ("wow_rate", None, wow_rate),
                    ("drift", None, drift),
                    ("age", None, age),
                ],
                rate,
            );
            let y = left(&run(
                &mut c,
                sine(1000.0, rate, 0.5),
                (rate * 24.0) as usize,
            ));
            let d = deviation(&y[(rate * 0.5) as usize..], rate);
            println!("{rate}: wow {wow} at {wow_rate} Hz, drift {drift}, age {age}: ±{d:.3} %");
            assert!(
                d < wow * 1.04 && d > wow * 0.3,
                "{rate}: wow {wow} at {wow_rate} Hz, drift {drift}, age {age}: ±{d:.3} %"
            );
        }
    }
}

#[test]
fn tape_setting_moves_do_not_bend_the_pitch() {
    // Worn cassette's worn axis from 0 to 1: wow 0.1 -> 0.4 %, flutter
    // 0.04 -> 0.12 %, age 0.15 -> 0.75. The pitch never strays past the
    // new setting (plus the slew's 0.1 %).
    for rate in AUDIBLE_RATES {
        let mut c = tape(
            &[
                ("wow", None, 0.1),
                ("wow_rate", None, 0.55),
                ("flutter", None, 0.04),
                ("flutter_rate", None, 8.5),
                ("drift", None, 0.5),
                ("age", None, 0.15),
            ],
            rate,
        );
        run(&mut c, sine(1000.0, rate, 0.5), rate as usize);
        for (name, value) in [("wow", 0.4), ("flutter", 0.12), ("age", 0.75)] {
            let i = TAPE_PARAMS.iter().position(|p| *p == name).unwrap();
            c.set(i, value).unwrap();
        }
        let y = left(&run(&mut c, sine(1000.0, rate, 0.5), (rate * 6.0) as usize));
        let early = deviation(&y[..(rate * 0.6) as usize], rate);
        let all = deviation(&y, rate);
        println!("{rate}: worn 0 -> 1: first 0.6 s ±{early:.3} %, 6 s ±{all:.3} %");
        assert!(
            early < 0.62 && all < 0.62,
            "{rate}: first 0.6 s ±{early:.3} %, all ±{all:.3} %"
        );
    }
}

#[test]
fn tape_reaches_its_deepest_settings() {
    // 2 % wow at 0.1 Hz and 0.5 % flutter at 2 Hz: the line holds the
    // whole excursion, so the deviation is the sum.
    let rate = 48000.0;
    let mut c = tape(
        &[
            ("wow", None, 2.0),
            ("wow_rate", None, 0.1),
            ("flutter", None, 0.5),
            ("flutter_rate", None, 2.0),
            ("drift", None, 0.0),
        ],
        rate,
    );
    let y = left(&run(
        &mut c,
        sine(1000.0, rate, 0.5),
        (rate * 11.0) as usize,
    ));
    let d = deviation(&y[(rate * 0.5) as usize..], rate);
    println!("deepest: ±{d:.3} % (2.5 % set)");
    assert!((d / 2.5 - 1.0).abs() < 0.04, "±{d:.3} % (2.5 % set)");
}

#[test]
fn saturation_keeps_its_loudness_against_drive() {
    for rate in [44100.0, 96000.0] {
        for curve in [
            SaturationCurve::Tape,
            SaturationCurve::Tube,
            SaturationCurve::Transformer,
        ] {
            for oversampling in [1, 2, 4] {
                for drive in [0.0, 6.0, 12.0, 24.0, 36.0] {
                    let spec = block(
                        Kind::Saturation {
                            curve,
                            oversampling,
                        },
                        Field::Attitude,
                        &[("drive_db", None, drive)],
                    );
                    let mut c = chain(vec![spec], rate);
                    // -13 dBFS RMS noise.
                    let y = left(&run_mut(&mut c, noise(0.224, 5), (rate * 2.0) as usize));
                    let x: Vec<f64> = {
                        let mut n = noise(0.224, 5);
                        (0..y.len()).map(|i| f64::from(n(i)[0])).collect()
                    };
                    let half = y.len() / 2;
                    let change = db(rms(&y[half..]) / rms(&x[half..]));
                    if rate == 44100.0 && oversampling == 2 {
                        println!("{curve:?} drive {drive}: {change:+.2} dB");
                    }
                    assert!(
                        change.abs() < 0.5,
                        "{rate} {curve:?} x{oversampling} drive {drive}: {change:+.2} dB"
                    );
                }
            }
        }
    }
}

/// Energy (dBc) of everything but the harmonics of `hz` in `y`.
fn aliases_dbc(y: &[f64], hz: f64, rate: f64) -> f64 {
    let total = rms(y).powi(2);
    let mut harmonics = 0.0;
    let mut k = 1.0;
    while hz * k < rate / 2.0 {
        harmonics += amplitude(y, hz * k, rate).powi(2) / 2.0;
        k += 1.0;
    }
    let fundamental = amplitude(y, hz, rate).powi(2) / 2.0;
    10.0 * ((total - harmonics).max(1e-20) / fundamental).log10()
}

#[test]
fn saturation_oversampling_two_runs_four_at_high_drive() {
    // A 7 kHz tone at 44.1 kHz: its 4th harmonic and up fold back. Past
    // 12 dB of drive `oversampling: 2` runs at 4x.
    let rate = 44100.0;
    for (drive, limit) in [(18.0, -60.0), (24.0, -50.0)] {
        let spec = block(
            Kind::Saturation {
                curve: SaturationCurve::Tape,
                oversampling: 2,
            },
            Field::Attitude,
            &[("drive_db", None, drive)],
        );
        let mut c = chain(vec![spec], rate);
        let y = left(&run(
            &mut c,
            sine(7000.0, rate, 0.25),
            (rate * 2.0) as usize,
        ));
        let a = aliases_dbc(&y[(rate * 1.5) as usize..], 7000.0, rate);
        println!("drive {drive}: aliases {a:.1} dBc");
        assert!(a < limit, "drive {drive}: aliases {a:.1} dBc");
    }
    // It switches on the fly, without a step: moving the drive across the
    // threshold and back stays continuous.
    let spec = block(
        Kind::Saturation {
            curve: SaturationCurve::Tube,
            oversampling: 2,
        },
        Field::Attitude,
        &[("drive_db", None, 6.0)],
    );
    let mut c = chain(vec![spec], 48000.0);
    let mut y = run(&mut c, sine(440.0, 48000.0, 0.3), 24000);
    c.set(0, 20.0).unwrap();
    y.extend(run(&mut c, sine(440.0, 48000.0, 0.3), 24000));
    c.set(0, 6.0).unwrap();
    y.extend(run(&mut c, sine(440.0, 48000.0, 0.3), 24000));
    let l = left(&y);
    let jump = l
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f64::max);
    // A 0.3 sine at 440 Hz moves at most 0.017 per frame; the drive glide
    // and the switch add little.
    assert!(jump < 0.05, "largest step {jump}");
}

#[test]
fn a_leaving_tape_stops_hissing_at_once() {
    // A chain released from the mix (`release_sources`) and fed silence:
    // the tape's hiss no longer holds on for 1.5 s, it is gone in 0.3 s,
    // and the chain's tail says so.
    let rate = 48000.0;
    let spec = block(
        Kind::Tape,
        Field::Attitude,
        &[
            ("hiss_db", None, -50.0),
            ("wow", None, 0.0),
            ("flutter", None, 0.0),
        ],
    );
    let mut held = chain(vec![spec.clone()], rate);
    let mut leaving = chain(vec![spec], rate);
    let tone = sine(440.0, rate, 0.3);
    run(&mut held, &tone, rate as usize);
    run(&mut leaving, &tone, rate as usize);
    let held_tail = held.tail_frames();
    leaving.release_sources();
    assert!(leaving.tail_frames() < held_tail);
    let quiet = |c: &mut Chain| {
        let y = left(&run(c, |_| [0.0, 0.0], (rate * 0.6) as usize));
        db(rms(&y[(rate * 0.3) as usize..]).max(1e-15))
    };
    let (h, l) = (quiet(&mut held), quiet(&mut leaving));
    println!("hiss 0.3-0.6 s after the music: held {h:.1} dBFS, leaving {l:.1} dBFS");
    assert!(h > -60.0, "a playing tape holds its hiss: {h}");
    assert!(l < -100.0, "a leaving tape stops: {l}");
}

#[test]
fn saturation_leaves_no_tail_after_the_music() {
    // A loud, strongly biased tone that stops dead: 30 ms later the DC
    // blocker's tail is gone.
    let rate = 48000.0;
    for (curve, bias, drive) in [
        (SaturationCurve::Tube, 0.5, 24.0),
        (SaturationCurve::Tube, 0.1, 22.0),
        (SaturationCurve::Transformer, 0.1, 16.0),
    ] {
        let spec = block(
            Kind::Saturation {
                curve,
                oversampling: 2,
            },
            Field::Attitude,
            &[("drive_db", None, drive), ("bias", None, bias)],
        );
        let mut c = chain(vec![spec], rate);
        let tone = sine(220.0, rate, 0.3);
        let y = left(&run(
            &mut c,
            |n| {
                if n < (rate * 0.5) as usize {
                    tone(n)
                } else {
                    [0.0, 0.0]
                }
            },
            (rate * 1.0) as usize,
        ));
        let tail = y[(rate * 0.53) as usize..]
            .iter()
            .fold(0.0f64, |m, v| m.max(v.abs()));
        println!(
            "{curve:?} bias {bias} drive {drive}: tail {:.1} dBFS",
            db(tail.max(1e-12))
        );
        assert!(
            db(tail.max(1e-12)) < -70.0,
            "{curve:?} bias {bias}: {:.1} dBFS",
            db(tail)
        );
    }
}

fn envelope_filter(
    rate: f64,
    shape: EnvelopeShape,
    values: &[(&str, Option<usize>, f64)],
) -> Chain {
    chain(
        vec![block(
            Kind::EnvelopeFilter { shape },
            Field::Attitude,
            values,
        )],
        rate,
    )
}

/// At rest (an envelope too small to move it) the filter is a fixed
/// trapezoidal state-variable filter: a low-pass with gain q at its
/// frequency and 12 dB/octave above, a band-pass with unity gain at its
/// centre, at every rate.
#[test]
fn envelope_filter_at_rest_is_the_state_variable_response() {
    for rate in RATES {
        for (q, hz) in [(std::f64::consts::FRAC_1_SQRT_2, 400.0), (4.0, 1000.0)] {
            let values = [
                ("frequency", None, hz),
                ("range", None, 3.0),
                ("sensitivity_db", None, -24.0),
                ("q", None, q),
            ];
            // A -60 dBFS probe: the envelope moves the filter by 0.006 octaves.
            let probe = |f: f64, shape| {
                let mut c = envelope_filter(rate, shape, &values);
                let n = (rate * 0.6) as usize;
                let y = run(&mut c, sine(f, rate, 0.001), n);
                amplitude(&left(&y)[n / 2..], f, rate) / 0.001
            };
            let at = db(probe(hz, EnvelopeShape::Lowpass));
            assert!(
                (at - db(q)).abs() < 0.15,
                "{rate} q {q}: lowpass at f {at:.2} dB"
            );
            // Two octaves above: 24 dB down plus the bilinear warp's extra.
            let above = db(probe(hz * 4.0, EnvelopeShape::Lowpass));
            assert!(above < -23.0, "{rate} q {q}: two octaves up {above:.2} dB");
            let centre = db(probe(hz, EnvelopeShape::Bandpass));
            assert!(
                centre.abs() < 0.15,
                "{rate} q {q}: bandpass centre {centre:.2} dB"
            );
        }
    }
}

/// A loud note opens the filter by `range` octaves and it closes again
/// with the release time constant: the meter reads the frequency, and a
/// probe tone at the top of the sweep passes only while it is open.
#[test]
fn envelope_filter_follows_the_playing() {
    for rate in RATES {
        let values = [
            ("frequency", None, 300.0),
            ("range", None, 3.0),
            ("sensitivity_db", None, 12.0),
            ("attack", None, 0.004),
            ("release", None, 0.15),
            ("q", None, std::f64::consts::FRAC_1_SQRT_2),
        ];
        let mut c = envelope_filter(rate, EnvelopeShape::Lowpass, &values);
        assert!((c.filter_frequency(0).unwrap() - 300.0).abs() < 1e-9);
        // A 0.5-peak tone: 0.5 * 4 saturates the envelope: 300 * 2^3 Hz.
        let loud = (rate * 0.3) as usize;
        let tone = 2400.0;
        let mut open = Vec::new();
        for n in 0..loud {
            let v = (0.5 * (TAU * tone * n as f64 / rate).sin()) as f32;
            open.push(c.process([v, v], &Keys::NONE));
        }
        let top = c.filter_frequency(0).unwrap();
        assert!((top - 2400.0).abs() < 5.0, "{rate}: open at {top:.1} Hz");
        // Open, the tone sits at the corner: -3 dB.
        let passed = db(amplitude(&left(&open)[loud / 2..], tone, rate) / 0.5);
        assert!(
            (passed + 3.01).abs() < 0.3,
            "{rate}: open passes {passed:.2} dB"
        );
        // Held at a steady 0.5 (a DC level, so the detector has no ripple)
        // the envelope settles at exactly 0.5. After it stops the envelope
        // falls with the release: it starts from position 2 = 0.5 * 4, so
        // it leaves the top after ln 2 time constants and one constant
        // later the position is 1/e.
        for _ in 0..loud {
            c.process([0.5, 0.5], &Keys::NONE);
        }
        let mut silent = |seconds: f64| {
            for _ in 0..(seconds * rate) as usize {
                c.process([0.0, 0.0], &Keys::NONE);
            }
            c.filter_frequency(0).unwrap()
        };
        let after = silent(0.15 * (2.0f64.ln() + 1.0));
        let expected = 300.0 * (3.0 / std::f64::consts::E).exp2();
        assert!(
            (after / expected).log2().abs() < 0.03,
            "{rate}: one release constant after leaving the top {after:.1} Hz, expected {expected:.1}"
        );
        let rest = silent(2.0);
        assert!((rest - 300.0).abs() < 1.0, "{rate}: back to {rest:.1} Hz");
    }
}

/// The attack is a time constant too, and a negative range sweeps down.
#[test]
fn envelope_filter_attack_and_downward_sweep() {
    for rate in RATES {
        let values = [
            ("frequency", None, 2000.0),
            ("range", None, -2.0),
            ("sensitivity_db", None, 0.0),
            ("attack", None, 0.02),
            ("release", None, 0.5),
        ];
        let mut c = envelope_filter(rate, EnvelopeShape::Bandpass, &values);
        // A DC step of 0.5: after one attack constant the envelope is
        // 0.5 * (1 - 1/e), so the filter sits 2 * 0.316 octaves down.
        for _ in 0..(0.02 * rate) as usize {
            c.process([0.5, 0.5], &Keys::NONE);
        }
        let hz = c.filter_frequency(0).unwrap();
        let octaves = (hz / 2000.0).log2();
        let expected = -2.0 * 0.5 * (1.0 - (-1.0f64).exp());
        assert!(
            (octaves - expected).abs() < 0.02,
            "{rate}: {octaves:.3} octaves after one attack constant, expected {expected:.3}"
        );
    }
}

/// Moving the frequency fast on a steady tone never clicks: the output's
/// sample-to-sample step stays near the tone's own.
#[test]
fn envelope_filter_moves_without_zipper_noise() {
    let rate = 48000.0;
    let values = [
        ("frequency", None, 200.0),
        ("range", None, 4.0),
        ("sensitivity_db", None, 6.0),
        ("attack", None, 0.0005),
        ("release", None, 0.005),
        ("q", None, 6.0),
    ];
    let mut c = envelope_filter(rate, EnvelopeShape::Bandpass, &values);
    // A 300 Hz tone gated on and off every 20 ms: the filter sweeps four
    // octaves in a millisecond each way.
    let y: Vec<f64> = (0..(rate as usize))
        .map(|n| {
            let gate = if (n / 960) % 2 == 0 { 0.5 } else { 0.0 };
            let v = (gate * (TAU * 300.0 * n as f64 / rate).sin()) as f32;
            f64::from(c.process([v, v], &Keys::NONE)[0])
        })
        .collect();
    let peak = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let step = y.windows(2).fold(0.0f64, |m, w| m.max((w[1] - w[0]).abs()));
    // A 300 Hz sine of amplitude a steps at most a * 2 pi 300 / 48000.
    assert!(
        step < 3.0 * peak * TAU * 300.0 / rate + 0.02,
        "step {step:.4}, peak {peak:.3}"
    );
    assert!(y.iter().all(|v| v.is_finite()));
}

fn motor(rate: f64, values: &[(&str, Option<usize>, f64)]) -> Chain {
    chain(vec![block(Kind::Motor, Field::Attitude, values)], rate)
}
/// Amplitude envelope of a steady sine through the motor, in windows of
/// 2.5 ms (a 400th of a second): (window centre in seconds, amplitude).
fn windowed(y: &[f64], hz: f64, rate: f64) -> Vec<(f64, f64)> {
    let period = (rate / 400.0).round() as usize;
    y.chunks_exact(period)
        .enumerate()
        .map(|(i, w)| {
            (
                (i as f64 + 0.5) * period as f64 / rate,
                amplitude(w, hz, rate),
            )
        })
        .collect()
}

#[test]
fn motor_at_rest_or_without_depth_passes_the_input_through() {
    for rate in RATES {
        // depth 0: the two bands sum back to the input exactly.
        let mut c = motor(rate, &[("depth", None, 0.0)]);
        let input = |n: usize| {
            let t = n as f64 / rate;
            let v = (0.4 * (TAU * 220.0 * t).sin() + 0.3 * (TAU * 5300.0 * t).sin()) as f32;
            [v, -v]
        };
        let y = run(&mut c, input, (rate * 0.5) as usize);
        let worst = y
            .iter()
            .enumerate()
            .map(|(n, s)| {
                let x = input(n);
                (s[0] - x[0]).abs().max((s[1] - x[1]).abs())
            })
            .fold(0.0f32, f32::max);
        assert!(worst < 1e-6, "{rate}: depth 0 differs by {worst}");
        // rate 0: the shaft stands open (phase 0 = disc open), no tremolo.
        let mut c = motor(rate, &[("rate", None, 0.0), ("depth", None, 1.0)]);
        let y = run(&mut c, sine(300.0, rate, 0.5), (rate * 0.5) as usize);
        let tail = &left(&y)[(rate * 0.25) as usize..];
        assert!(
            (db(amplitude(tail, 300.0, rate) / 0.5)).abs() < 0.01,
            "{rate}"
        );
    }
}

#[test]
fn motor_modulates_the_fundamental_band_deeply_and_the_upper_band_lightly() {
    for rate in RATES {
        let values = [
            ("rate", None, 5.0),
            ("depth", None, 0.6),
            ("crossover", None, 1400.0),
            ("upper", None, 0.2),
            ("spread", None, 0.0),
        ];
        // A fundamental-band partial: gain swings 1 -> 1 - 0.6 = -8 dB.
        let mut c = motor(rate, &values);
        let y = left(&run(&mut c, sine(200.0, rate, 0.5), (rate * 2.0) as usize));
        let env = windowed(&y[(rate * 0.2) as usize..], 200.0, rate);
        let (lo, hi) = env
            .iter()
            .fold((f64::MAX, 0.0f64), |(l, h), (_, a)| (l.min(*a), h.max(*a)));
        let swing = db(hi / lo);
        assert!(
            (swing - db(1.0 / 0.4)).abs() < 0.6,
            "{rate}: low swing {swing:.2} dB"
        );
        // An upper partial (four times the crossover): about 1 -> 1 - 0.12.
        let mut c = motor(rate, &values);
        let y = left(&run(&mut c, sine(5600.0, rate, 0.5), (rate * 2.0) as usize));
        let env = windowed(&y[(rate * 0.2) as usize..], 5600.0, rate);
        let (lo, hi) = env
            .iter()
            .fold((f64::MAX, 0.0f64), |(l, h), (_, a)| (l.min(*a), h.max(*a)));
        let swing = db(hi / lo);
        assert!(
            (swing - db(1.0 / 0.88)).abs() < 0.4,
            "{rate}: high swing {swing:.2} dB"
        );
        // The swing repeats at the motor's rate: count the minima.
        let mut c = motor(rate, &values);
        let y = left(&run(&mut c, sine(200.0, rate, 0.5), (rate * 2.0) as usize));
        let env = windowed(&y, 200.0, rate);
        let minima = (1..env.len() - 1)
            .filter(|&i| env[i].1 < env[i - 1].1 && env[i].1 <= env[i + 1].1 && env[i].1 < 0.35)
            .count();
        assert_eq!(minima, 10, "{rate}: 5 Hz over 2 s");
    }
}

#[test]
fn motor_shares_one_rotation_whenever_notes_start() {
    // A bus block: two notes entering at different times see the same
    // phase of the shaft, unlike a voice tremolo that restarts per note.
    let rate = 48000.0;
    let values = [
        ("rate", None, 4.0),
        ("depth", None, 0.8),
        ("spread", None, 0.0),
    ];
    let gain_at = |onset: f64, t: f64| {
        let mut c = motor(rate, &values);
        let y = left(&run(
            &mut c,
            move |n| {
                let s = n as f64 / rate;
                let v = if s >= onset {
                    (0.5 * (TAU * 200.0 * s).sin()) as f32
                } else {
                    0.0
                };
                [v, v]
            },
            (rate * (t + 0.1)) as usize,
        ));
        let from = (rate * t) as usize;
        amplitude(&y[from..from + 960], 200.0, rate)
    };
    for t in [0.9, 1.0, 1.1, 1.2] {
        let a = gain_at(0.1, t);
        let b = gain_at(0.55, t);
        assert!((db(a / b)).abs() < 0.05, "at {t}: {a} vs {b}");
    }
}

#[test]
fn motor_speed_changes_glide_like_a_motor_without_clicks() {
    let rate = 48000.0;
    let mut c = motor(
        rate,
        &[
            ("rate", None, 1.0),
            ("depth", None, 1.0),
            ("spread", None, 0.5),
        ],
    );
    let index = 0; // rate
    let mut phases = Vec::new();
    let mut worst_step = 0.0f64;
    let mut last = [0.0f32; 2];
    for n in 0..(rate * 3.0) as usize {
        if n == (rate * 1.0) as usize {
            c.set(index, 8.0).unwrap();
        }
        let y = c.process(sine(150.0, rate, 0.5)(n), &Keys::NONE);
        if n > 0 {
            worst_step = worst_step.max(f64::from((y[0] - last[0]).abs()));
        }
        last = y;
        if n % 480 == 0 {
            phases.push(c.motor_phase(0).unwrap());
        }
    }
    // A 150 Hz sine at 0.5 moves at most 2 pi 150 / 48000 * 0.5 per frame.
    let bound = TAU * 150.0 / rate * 0.5 * 1.05;
    assert!(worst_step < bound, "step {worst_step} over {bound}");
    // Speed per 10 ms window: 1 Hz before, about 8 Hz well after, and in
    // between at 0.35 s it has covered 1 - 1/e of the way.
    let speed = |i: usize| {
        let d = phases[i + 1] - phases[i];
        (if d < 0.0 { d + 1.0 } else { d }) / 0.01
    };
    assert!((speed(50) - 1.0).abs() < 0.01);
    assert!((speed(280) - 8.0).abs() < 0.05);
    let mid = speed(135);
    assert!(
        (mid - (1.0 + 7.0 * (1.0 - (-0.35f64 / 0.35).exp()))).abs() < 0.3,
        "{mid}"
    );
}

#[test]
fn motor_spread_offsets_the_right_side_by_up_to_a_quarter_turn() {
    let rate = 48000.0;
    let mut c = motor(
        rate,
        &[
            ("rate", None, 2.0),
            ("depth", None, 1.0),
            ("upper", None, 1.0),
            ("spread", None, 1.0),
        ],
    );
    let y = run(&mut c, sine(250.0, rate, 0.5), (rate * 2.0) as usize);
    let l = windowed(&left(&y), 250.0, rate);
    let r = windowed(&right(&y), 250.0, rate);
    let argmin = |e: &[(f64, f64)]| {
        e.iter()
            .skip(e.len() / 2)
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .unwrap()
            .0
    };
    // Closed at phase 0.5 (left) and 0.25 (right): right leads by 1/8 s at 2 Hz.
    let lead = (argmin(&l) - argmin(&r)).rem_euclid(0.5);
    assert!((lead - 0.125).abs() < 0.02, "lead {lead}");
    let _ = PI;
}

fn strings(keys: (u8, u8, u8), rate: f64, values: &[(&str, Option<usize>, f64)]) -> Chain {
    let (lowest, highest, step) = keys;
    chain(
        vec![block(
            Kind::StringResonance {
                lowest,
                highest,
                step,
            },
            Field::Environment,
            values,
        )],
        rate,
    )
}
fn key_hz(key: u8) -> f64 {
    440.0 * ((f64::from(key) - 69.0) / 12.0).exp2()
}
fn impulse(n: usize) -> [f32; 2] {
    if n == 0 {
        [1.0, 1.0]
    } else {
        [0.0, 0.0]
    }
}
/// Seeded uniform noise in [-scale, scale), independent per channel.
fn uniform_noise(scale: f32) -> impl FnMut(usize) -> [f32; 2] {
    let mut state = 0x2545_F491u32;
    move |_| {
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * scale
        };
        [next(), next()]
    }
}
/// The T60 (s) of the partial at `hz` in `y` from `from` to `to` seconds:
/// a straight-line fit of its level in windows of whole periods about
/// `seconds` long.
fn partial_t60(y: &[f64], hz: f64, rate: f64, (from, to): (f64, f64), seconds: f64) -> f64 {
    let window = ((seconds * hz).round() / hz * rate).round() as usize;
    let (start, end) = ((from * rate) as usize, (to * rate) as usize);
    let points: Vec<(f64, f64)> = (start..end - window)
        .step_by(window)
        .map(|s| {
            (
                (s + window / 2) as f64 / rate,
                db(amplitude(&y[s..s + window], hz, rate)),
            )
        })
        .collect();
    let n = points.len() as f64;
    let (mt, ml) = points
        .iter()
        .fold((0.0, 0.0), |(a, b), (t, l)| (a + t / n, b + l / n));
    let (mut num, mut den) = (0.0, 0.0);
    for (t, l) in &points {
        num += (t - mt) * (l - ml);
        den += (t - mt) * (t - mt);
    }
    -60.0 / (num / den)
}

#[test]
fn string_resonance_rings_at_its_strings_harmonics_not_between_them() {
    // One A2 string (110 Hz): a steady 220 Hz sine (its second harmonic)
    // builds it up; 233 Hz, between its harmonics, barely moves it.
    for rate in RATES {
        let values = [
            ("amount", None, 0.0),
            ("decay", None, 2.0),
            ("damping", None, 20000.0),
            ("mix", None, 1.0),
        ];
        let level = |hz: f64| {
            let mut c = strings((45, 45, 1), rate, &values);
            let y = left(&run(&mut c, sine(hz, rate, 0.25), (rate * 3.0) as usize));
            amplitude(&y[(rate * 2.5) as usize..], hz, rate)
        };
        let (on, off) = (level(220.0), level(233.0));
        assert!(
            db(on / off) >= 15.0,
            "{rate}: 220 Hz {:.1} dB, 233 Hz {:.1} dB",
            db(on),
            db(off)
        );
    }
}

#[test]
fn string_resonance_strings_sit_on_equal_tempered_pitches() {
    // A string's ring after an impulse: the phase drift of its fundamental
    // against the equal-tempered pitch over 0.25 s gives its tuning, with
    // the loop low-pass dark and bright (its phase delay is compensated).
    for rate in RATES {
        for key in [28u8, 45, 69, 75, 96] {
            for damping in [3000.0, 20000.0] {
                let mut c = strings(
                    (key, key, 1),
                    rate,
                    &[
                        ("amount", None, 0.0),
                        ("decay", None, 8.0),
                        ("damping", None, damping),
                        ("mix", None, 1.0),
                    ],
                );
                let hz = key_hz(key);
                let y = left(&run(&mut c, impulse, (rate * 0.7) as usize));
                let window = ((0.1 * hz).round() / hz * rate).round() as usize;
                let phase = |from: usize| {
                    let (mut re, mut im) = (0.0, 0.0);
                    for (n, v) in y[from..from + window].iter().enumerate() {
                        let (s, c) = (TAU * hz * (from + n) as f64 / rate).sin_cos();
                        re += v * c;
                        im -= v * s;
                    }
                    im.atan2(re)
                };
                let (a, b) = ((rate * 0.2) as usize, (rate * 0.45) as usize);
                let drift = (phase(b) - phase(a) + PI).rem_euclid(TAU) - PI;
                let offset = drift / TAU / ((b - a) as f64 / rate);
                let cents = 1200.0 * ((hz + offset) / hz).log2();
                assert!(
                    cents.abs() < 0.5,
                    "{rate}: key {key} damping {damping}: {cents:.3} cents"
                );
            }
        }
    }
}

#[test]
fn string_resonance_rings_for_its_decay_shorter_up_the_keyboard() {
    for rate in RATES {
        for decay in [1.0, 3.0] {
            let mut c = strings(
                (45, 45, 1),
                rate,
                &[
                    ("amount", None, 0.0),
                    ("decay", None, decay),
                    ("damping", None, 20000.0),
                    ("mix", None, 1.0),
                ],
            );
            let y = left(&run(&mut c, impulse, (rate * decay) as usize));
            let t60 = partial_t60(&y, 110.0, rate, (0.05, 0.9 * decay), 0.05);
            assert!(
                (t60 / decay - 1.0).abs() < 0.05,
                "{rate}: decay {decay}, measured {t60:.3}"
            );
        }
    }
    // Eleven semitones up from the bank's lowest string (A#5 to A6) the
    // T60 is 0.4^(11/48) of `decay` (no string of this bank has a harmonic
    // on another's pitch).
    let rate = 48000.0;
    let mut c = strings(
        (82, 93, 1),
        rate,
        &[
            ("amount", None, 0.0),
            ("decay", None, 2.0),
            ("damping", None, 20000.0),
            ("mix", None, 1.0),
        ],
    );
    let y = left(&run(&mut c, impulse, (rate * 2.0) as usize));
    let low = partial_t60(&y, key_hz(82), rate, (0.05, 1.8), 0.2);
    let high = partial_t60(&y, key_hz(93), rate, (0.05, 1.8), 0.2);
    assert!((low / 2.0 - 1.0).abs() < 0.05, "lowest {low:.3}");
    let expected = 2.0 * 0.4f64.powf(11.0 / 48.0);
    assert!(
        (high / expected - 1.0).abs() < 0.05,
        "highest {high:.3}, expected {expected:.3}"
    );
}

#[test]
fn string_resonance_at_mix_zero_is_the_dry_signal_bit_for_bit() {
    for rate in RATES {
        let mut c = strings(
            (28, 75, 1),
            rate,
            &[
                ("amount", None, 0.0),
                ("decay", None, 20.0),
                ("mix", None, 0.0),
            ],
        );
        let mut input = uniform_noise(0.8);
        let x: Vec<[f32; 2]> = (0..(rate * 0.5) as usize).map(&mut input).collect();
        let y = run(&mut c, |n| x[n], x.len());
        for (n, (a, b)) in x.iter().zip(&y).enumerate() {
            assert_eq!(
                [a[0].to_bits(), a[1].to_bits()],
                [b[0].to_bits(), b[1].to_bits()],
                "{rate}: frame {n}"
            );
        }
    }
}

#[test]
fn string_resonance_is_silent_after_its_tail_and_bounded_at_full_scale() {
    let rate = 48000.0;
    let loud = [
        ("amount", None, 0.0),
        ("decay", None, 20.0),
        ("damping", None, 20000.0),
        ("mix", None, 1.0),
    ];
    // Silence in, silence out.
    let mut c = strings((28, 75, 1), rate, &loud);
    let y = run(&mut c, |_| [0.0, 0.0], (rate * 0.5) as usize);
    assert!(y.iter().all(|s| s[0] == 0.0 && s[1] == 0.0));
    // A burst at the longest decay rings out within the reported tail.
    let mut c = strings((28, 75, 1), rate, &loud);
    let tail = c.tail_frames() as usize;
    assert!(tail >= (rate * 2.0 * 20.0) as usize, "tail {tail}");
    let mut burst = uniform_noise(0.5);
    let burst_frames = (rate * 0.1) as usize;
    let mut peak = 0.0f32;
    let mut last = 0.0f32;
    for n in 0..burst_frames + tail {
        let x = if n < burst_frames {
            burst(n)
        } else {
            [0.0, 0.0]
        };
        let y = c.process(x, &Keys::NONE);
        assert!(y[0].is_finite() && y[1].is_finite(), "frame {n}");
        peak = peak.max(y[0].abs()).max(y[1].abs());
        if n + (rate as usize) >= burst_frames + tail {
            last = last.max(y[0].abs()).max(y[1].abs());
        }
    }
    assert!(peak > 0.01, "peak {peak}");
    assert!(last < peak * 1e-6, "last second {last} against peak {peak}");
    // Full-scale noise at every extreme stays bounded (it peaks at 1.7).
    for damping in [500.0, 20000.0] {
        for decay in [0.2, 20.0] {
            let mut c = strings(
                (21, 108, 2),
                rate,
                &[
                    ("amount", None, 0.0),
                    ("decay", None, decay),
                    ("damping", None, damping),
                    ("spread", None, 1.0),
                    ("mix", None, 1.0),
                ],
            );
            let y = run_mut(&mut c, uniform_noise(1.0), (rate * 3.0) as usize);
            let peak = y
                .iter()
                .map(|s| s[0].abs().max(s[1].abs()))
                .fold(0.0f32, f32::max);
            assert!(
                peak.is_finite() && peak < 3.0,
                "damping {damping} decay {decay}: peak {peak}"
            );
        }
    }
}

#[test]
fn string_resonance_spreads_low_strings_left_and_high_strings_right() {
    // A bank under an octave and a half wide: a sine on a string's pitch
    // rings that string alone (no other string has a harmonic there).
    let rate = 48000.0;
    let balance = |spread: f64, key: u8| {
        let mut c = strings(
            (50, 61, 1),
            rate,
            &[
                ("amount", None, 0.0),
                ("decay", None, 2.0),
                ("spread", None, spread),
                ("mix", None, 1.0),
            ],
        );
        let y = run(&mut c, sine(key_hz(key), rate, 0.25), (rate * 2.0) as usize);
        let tail = &y[(rate * 1.5) as usize..];
        let l = rms(&left(tail));
        let r = rms(&right(tail));
        (l * l - r * r) / (l * l + r * r)
    };
    let (low, high) = (balance(1.0, 50), balance(1.0, 61));
    assert!(low > 0.9, "low string balance {low:.3}");
    assert!(high < -0.9, "high string balance {high:.3}");
    let (low, high) = (balance(0.0, 50), balance(0.0, 61));
    assert!(low.abs() < 1e-3 && high.abs() < 1e-3, "{low} {high}");
}

fn tremolo(rate: f64, values: &[(&str, Option<usize>, f64)]) -> Chain {
    chain(vec![block(Kind::Tremolo, Field::Attitude, values)], rate)
}

/// The tremolo's gains are the linear-law formula: at spread 1 the two
/// channels move in antiphase and their sum is constant (the mono sum does
/// not pulse); the oscillator runs at its rate; each channel's average
/// power equals the dry signal's (the makeup); at spread 0 both channels
/// move together; at depth 0 it passes the input exactly. At every rate.
#[test]
fn tremolo_is_the_linear_law_suitcase_tremolo() {
    for rate in RATES {
        let one = |_: usize| [1.0f32, 1.0];
        // Depth 0: exactly the input.
        let mut c = tremolo(rate, &[("depth", None, 0.0)]);
        assert!(run(&mut c, sine(440.0, rate, 0.5), 4096)
            .iter()
            .enumerate()
            .all(|(n, y)| y == &sine(440.0, rate, 0.5)(n)));
        for (depth, hz) in [(0.6, 4.5), (1.0, 7.0)] {
            let mut c = tremolo(rate, &[("depth", None, depth), ("rate", None, hz)]);
            let y = run(&mut c, one, (2.0 * rate) as usize);
            let (l, r) = (left(&y), right(&y));
            let e2 = tremolo_mean_square(0.0);
            assert!((e2 - 0.5).abs() < 1e-12);
            let makeup = 1.0 / ((1.0 - depth / 2.0).powi(2) + depth * depth / 4.0 * e2).sqrt();
            // The sum is constant (2 - depth) * makeup.
            for (a, b) in l.iter().zip(&r) {
                assert!(
                    ((a + b) - (2.0 - depth) * makeup).abs() < 2e-5,
                    "{rate} Hz depth {depth}: sum {}",
                    a + b
                );
            }
            // Each channel swings between (1 - depth) * makeup and makeup.
            let (lo, hi) = l
                .iter()
                .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            assert!((lo - (1.0 - depth) * makeup).abs() < 1e-3, "{lo}");
            assert!((hi - makeup).abs() < 1e-3, "{hi}");
            // The gain follows the formula at the oscillator's phase (frame
            // n plays the gain one frame on, on a 16-frame line through the
            // curve).
            for n in (0..l.len()).step_by(97) {
                let t = (n + 1) as f64 / rate;
                let g = tremolo_gains(TAU * hz * t, depth, 1.0, 0.0, 0.5);
                assert!(
                    (l[n] - g[0]).abs() < 1e-4 * makeup,
                    "{rate} n {n}: {} vs {}",
                    l[n],
                    g[0]
                );
            }
            // The rate: upward zero crossings of L - mean over 2 s.
            let mean = l.iter().sum::<f64>() / l.len() as f64;
            let crossings = l.windows(2).filter(|w| w[0] < mean && w[1] >= mean).count();
            assert!(
                (crossings as f64 - 2.0 * hz).abs() <= 1.0,
                "{crossings} crossings at {hz} Hz"
            );
            // A tone keeps its average power in each channel.
            let mut c = tremolo(rate, &[("depth", None, depth), ("rate", None, hz)]);
            let y = run(&mut c, sine(440.0, rate, 0.5), (2.0 * rate) as usize);
            let dry = 0.5 / 2f64.sqrt();
            for x in [left(&y), right(&y)] {
                assert!(db(rms(&x) / dry).abs() < 0.1, "{}", db(rms(&x) / dry));
            }
        }
        // Spread 0: both channels move together (one-speaker tremolo).
        let mut c = tremolo(rate, &[("depth", None, 0.8), ("spread", None, 0.0)]);
        let y = run(&mut c, one, rate as usize);
        assert!(y.iter().all(|s| s[0] == s[1]));
        // Shape 1: squarer, and the makeup still keeps the power.
        let e2 = tremolo_mean_square(1.0);
        let exact = {
            let n = 100_000;
            (0..n)
                .map(|i| {
                    let m = (4.0 * (TAU * (i as f64 + 0.5) / n as f64).sin()).tanh() / 4f64.tanh();
                    m * m
                })
                .sum::<f64>()
                / n as f64
        };
        assert!((e2 - exact).abs() < 0.01, "{e2} vs {exact}");
        let mut c = tremolo(rate, &[("depth", None, 1.0), ("shape", None, 1.0)]);
        let y = run(&mut c, sine(440.0, rate, 0.5), (2.0 * rate) as usize);
        let dry = 0.5 / 2f64.sqrt();
        assert!(db(rms(&left(&y)) / dry).abs() < 0.2);
    }
}

/// Turning the speed knob glides the rate without a jump in the gain, and
/// moving the depth glides too.
#[test]
fn tremolo_speed_and_depth_glide_without_steps() {
    for rate in RATES {
        let mut c = tremolo(rate, &[("depth", None, 0.9), ("rate", None, 2.0)]);
        let one = |_: usize| [1.0f32, 1.0];
        let mut y = run(&mut c, one, rate as usize);
        c.set(0, 9.0).unwrap();
        c.set(1, 0.3).unwrap();
        y.extend(run(&mut c, one, rate as usize));
        let l = left(&y);
        // The steepest a 9 Hz, 0.9-deep swing moves per sample, with the
        // makeup: pi * 9 * 0.9 / rate * 1.6, and margin for the glide.
        let limit = PI * 9.0 * 0.9 / rate * 1.6 * 1.5;
        let step = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f64::max);
        assert!(step < limit, "{rate}: step {step:.6} over {limit:.6}");
        assert!(l.iter().all(|v| v.is_finite()));
    }
}

fn soundboard(rate: f64, values: &[(&str, Option<usize>, f64)]) -> Chain {
    chain(vec![block(Kind::Soundboard, Field::Attitude, values)], rate)
}

#[test]
fn soundboard_at_mix_zero_is_the_input_bit_for_bit() {
    for rate in RATES {
        let mut c = soundboard(rate, &[("mix", None, 0.0), ("body", None, 0.0)]);
        let input = |n: usize| {
            let t = n as f64 / rate;
            let v = (0.3 * (TAU * 190.0 * t).sin() + 0.2 * (TAU * 2300.0 * t).sin()) as f32;
            [v, -0.5 * v]
        };
        let y = run(&mut c, input, (rate * 0.2) as usize);
        for (n, s) in y.iter().enumerate() {
            assert_eq!(*s, input(n), "{rate} {n}");
        }
    }
}

#[test]
fn soundboard_body_rings_at_its_modes_and_its_reflections_arrive_late() {
    for rate in RATES {
        // The body alone (no reflections): a sine on a mode (215 Hz at
        // size 0.5) gains more than one between two modes (241 Hz).
        let body = [
            ("body", None, 0.0),
            ("early", None, -48.0),
            ("tone", None, 0.0),
        ];
        let gain = |hz: f64| {
            let mut c = soundboard(rate, &body);
            let y = left(&run(&mut c, sine(hz, rate, 0.25), (rate * 1.0) as usize));
            amplitude(&y[(rate * 0.6) as usize..], hz, rate) / 0.25
        };
        let (on, between) = (gain(215.0), gain(241.0));
        assert!(on > 1.2 && on < 3.0, "{rate}: on a mode x{on}");
        assert!(db(on / between) > 1.5, "{rate}: {on} vs {between}");
        // A bigger instrument rings lower: at size 1 the 215 Hz mode has
        // moved to 161 Hz.
        let mut c = soundboard(
            rate,
            &[
                ("body", None, 0.0),
                ("early", None, -48.0),
                ("size", None, 1.0),
            ],
        );
        let y = left(&run(&mut c, sine(161.0, rate, 0.25), (rate * 1.0) as usize));
        assert!(
            amplitude(&y[(rate * 0.6) as usize..], 161.0, rate) / 0.25 > 1.2,
            "{rate}"
        );
        // An impulse with the body silent: nothing before the first
        // reflection (1.5 ms at room 0), then its energy.
        let mut c = soundboard(
            rate,
            &[
                ("body", None, -48.0),
                ("early", None, 0.0),
                ("room", None, 0.0),
            ],
        );
        let y = left(&run(
            &mut c,
            |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
            (rate * 0.08) as usize,
        ));
        let first = (0.0014 * rate) as usize;
        let before: f64 = y[1..first].iter().map(|v| v * v).sum();
        let after: f64 = y[first..].iter().map(|v| v * v).sum();
        assert!(before < 1e-6 * after, "{rate}: {before} {after}");
        assert!(after > 0.01, "{rate}: {after}");
    }
}

#[test]
fn soundboard_stays_bounded_and_falls_silent() {
    let rate = 48000.0;
    let mut c = soundboard(
        rate,
        &[
            ("body", None, 0.0),
            ("decay", None, 0.8),
            ("early", None, 0.0),
            ("width", None, 1.0),
        ],
    );
    let mut state = 12345u32;
    let mut noise = move |_n: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let v = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
        [v, -v]
    };
    let mut peak = 0.0f32;
    for n in 0..(rate as usize) {
        let s = c.process(noise(n), &Keys::NONE);
        assert!(s[0].is_finite() && s[1].is_finite());
        peak = peak.max(s[0].abs()).max(s[1].abs());
    }
    assert!(peak < 6.0, "{peak}");
    let y = run(&mut c, |_| [0.0, 0.0], (rate * 2.0) as usize);
    let tail = &y[(rate * 1.9) as usize..];
    assert!(tail.iter().all(|s| s[0].abs() < 1e-6 && s[1].abs() < 1e-6));
}

fn scanner(rate: f64, values: &[(&str, Option<usize>, f64)]) -> Chain {
    chain(vec![block(Kind::Scanner, Field::Attitude, values)], rate)
}
/// The delay (seconds) a 300 Hz sine came through, every millisecond:
/// its phase against the input over windows of three periods.
fn scanner_delays(y: &[f64], rate: f64) -> Vec<f64> {
    let hz = 300.0;
    let w = TAU * hz / rate;
    let len = (3.0 * rate / hz).round() as usize;
    let hop = (rate / 1000.0) as usize;
    (0..(y.len() - len) / hop)
        .map(|i| {
            let start = i * hop;
            let (mut a, mut b) = (0.0, 0.0);
            for n in start..start + len {
                a += y[n] * (w * n as f64).sin();
                b += y[n] * (w * n as f64).cos();
            }
            (-b).atan2(a).rem_euclid(TAU) / (TAU * hz)
        })
        .collect()
}

/// The B3's scanner: the delay sweeps from the line's first tap to twice
/// the depth along it and back, about 7 times a second, as a rounded
/// triangle (its steepest slope, the peak pitch deviation, 0.85 of a
/// sine's of the same swing: 41 cents at 7 Hz and 0.65 ms).
#[test]
fn scanner_sweeps_the_line_as_a_rounded_triangle() {
    for rate in RATES {
        let depth = 0.65e-3;
        let mut c = scanner(rate, &[("rate", None, 7.0), ("depth", None, 0.65)]);
        let y = left(&run(&mut c, sine(300.0, rate, 0.5), (rate * 1.2) as usize));
        let d = &scanner_delays(&y, rate)[100..1100];
        let lo = d.iter().cloned().fold(f64::MAX, f64::min);
        let hi = d.iter().cloned().fold(f64::MIN, f64::max);
        assert!(
            (lo - SCANNER_MIN_SECONDS).abs() < 0.03e-3,
            "{rate}: lowest {lo}"
        );
        assert!(
            (hi - SCANNER_MIN_SECONDS - 2.0 * depth).abs() < 0.03e-3,
            "{rate}: highest {hi}"
        );
        // Steepest slope (s/s, over 5 ms) against the rounded triangle's,
        // 0.85 of a sine's of the same swing (0.849 at a quarter cycle).
        let slope = d
            .windows(6)
            .map(|p| ((p[5] - p[0]) * 200.0).abs())
            .fold(0.0, f64::max);
        let steepest = (0..1000)
            .map(|i| {
                let t = i as f64 / 1000.0 * TAU;
                (scanner_sweep(t + 1e-6) - scanner_sweep(t)) / 1e-6
            })
            .fold(0.0, f64::max);
        assert!((steepest - 0.849).abs() < 0.002, "{steepest}");
        let want = steepest * TAU * 7.0 * depth;
        assert!(
            (slope / want - 1.0).abs() < 0.05,
            "{rate}: slope {slope} want {want}"
        );
        // Seven sweeps a second: up-crossings of the middle.
        let mid = 0.5 * (lo + hi);
        let ups = d.windows(2).filter(|p| p[0] < mid && p[1] >= mid).count();
        assert_eq!(ups, 7, "{rate}");
        // The vibrato keeps the level (the line passes every frequency).
        let r = rms(&y[(0.2 * rate) as usize..]) * 2f64.sqrt();
        assert!((r - 0.5).abs() < 0.005, "{rate}: {r}");
        assert!(y.iter().all(|v| v.is_finite()));
    }
}

/// The chorus (mix 0.5) is the scanned signal and the line's input in
/// equal parts, the input not delayed: at depth 0 the sum is a fixed comb
/// of the first tap's delay, and at mix 0 the input passes bit for bit.
#[test]
fn scanner_chorus_mixes_the_undelayed_input() {
    for rate in RATES {
        let mut c = scanner(rate, &[("mix", None, 0.0)]);
        let input = sine(523.0, rate, 0.4);
        for (n, s) in run(&mut c, &input, (rate * 0.1) as usize)
            .iter()
            .enumerate()
        {
            assert_eq!(*s, input(n), "{rate} {n}");
        }
        let mut c = scanner(rate, &[("mix", None, 0.5), ("depth", None, 0.0)]);
        let y = left(&run(&mut c, sine(1000.0, rate, 1.0), (rate * 0.3) as usize));
        let a = amplitude(&y[(0.1 * rate) as usize..], 1000.0, rate);
        let want = (PI * 1000.0 * SCANNER_MIN_SECONDS).cos();
        assert!((a - want).abs() < 2e-3, "{rate}: {a} want {want}");
    }
}

/// Moving the depth moves the read point slowly enough not to bend the
/// pitch (at most `SCANNER_DEPTH_SLEW` seconds a second): from 0 to 1.5
/// ms the swing takes 3 s to arrive.
#[test]
fn scanner_depth_arrives_without_bending_the_pitch() {
    for rate in RATES {
        let mut c = scanner(rate, &[("rate", None, 7.0), ("depth", None, 0.0)]);
        let mut y = run(&mut c, sine(300.0, rate, 0.5), (rate * 0.2) as usize);
        c.set(1, 1.5).unwrap();
        let start = y.len();
        let more = run(
            &mut c,
            |n| sine(300.0, rate, 0.5)(n + start),
            (rate * 3.4) as usize,
        );
        y.extend(more);
        let d = scanner_delays(&left(&y), rate);
        let swing = |from: f64, to: f64| {
            let s = &d[(from * 1000.0) as usize..(to * 1000.0) as usize];
            s.iter().cloned().fold(f64::MIN, f64::max) - s.iter().cloned().fold(f64::MAX, f64::min)
        };
        // A sweep's swing is twice the depth it reached: about 1 ms (0.5
        // to 0.57 ms of depth) in the sweep from 1.2 s (1 s after the
        // change), all 3 ms only from 3.2 s.
        let cycle = 1.0 / 7.0;
        let one = swing(1.2, 1.2 + cycle);
        assert!(one > 0.95e-3 && one < 1.2e-3, "{rate}: {one}");
        let late = swing(3.0, 3.0 + cycle);
        assert!(late < 2.95e-3, "{rate}: {late}");
        let full = swing(3.4, 3.4 + cycle);
        assert!((full - 3.0e-3).abs() < 0.06e-3, "{rate}: {full}");
    }
}

fn quiet_tape(rate: f64, saturation: f64) -> Chain {
    chain(
        vec![block(
            Kind::Tape,
            Field::Attitude,
            &[
                ("wow", None, 0.0),
                ("flutter", None, 0.0),
                ("drift", None, 0.0),
                ("bump_db", None, 0.0),
                ("hf_loss", None, 22000.0),
                ("hiss_db", None, -120.0),
                ("saturation_db", None, saturation),
            ],
        )],
        rate,
    )
}
fn tape_gain_db(rate: f64, saturation: f64, hz: f64, peak_db: f64) -> f64 {
    let a = 10f64.powf(peak_db / 20.0);
    let mut c = quiet_tape(rate, saturation);
    let y = left(&run(&mut c, sine(hz, rate, a), (rate * 0.3) as usize));
    db(amplitude(&y[(rate * 0.1) as usize..], hz, rate) / a)
}

/// The tape's oxide saturates, and the record emphasis drives its top
/// nearer the curve: quiet signals pass as they did, loud ones lose their
/// highs first.
#[test]
fn tape_saturates_its_top_end_first() {
    for rate in RATES {
        for hz in [100.0, 1000.0, 10000.0] {
            // Far under saturation the stage is transparent.
            let off = tape_gain_db(rate, 30.0, hz, -40.0);
            let on = tape_gain_db(rate, -6.0, hz, -40.0);
            assert!((on - off).abs() < 0.02, "{rate} {hz}: {on} vs {off}");
        }
        // At the saturation level a 10 kHz tone is compressed far more than
        // a 1 kHz one.
        let off1 = tape_gain_db(rate, 30.0, 1000.0, -12.0);
        let off10 = tape_gain_db(rate, 30.0, 10000.0, -12.0);
        let c1 = off1 - tape_gain_db(rate, -12.0, 1000.0, -12.0);
        let c10 = off10 - tape_gain_db(rate, -12.0, 10000.0, -12.0);
        println!("{rate}: compression 1k {c1:.2} dB, 10k {c10:.2} dB");
        assert!(c1 > 0.5 && c1 < 3.0, "{rate}: 1k {c1}");
        assert!(c10 > c1 + 3.0, "{rate}: 10k {c10} vs 1k {c1}");
        // Its third harmonic is the oxide's (odd, the curve symmetric).
        let a = 10f64.powf(-12.0 / 20.0);
        let mut c = quiet_tape(rate, -12.0);
        let y = left(&run(&mut c, sine(1000.0, rate, a), (rate * 0.3) as usize));
        let y = &y[(rate * 0.1) as usize..];
        let h1 = amplitude(y, 1000.0, rate);
        let h2 = db(amplitude(y, 2000.0, rate) / h1);
        let h3 = db(amplitude(y, 3000.0, rate) / h1);
        println!("{rate}: 1k at saturation: h2 {h2:.1} dBc, h3 {h3:.1} dBc");
        assert!(h3 > -40.0 && h3 < -15.0, "{rate}: h3 {h3}");
        assert!(h2 < -90.0, "{rate}: h2 {h2}");
        // Aliases: 5 kHz 6 dB under saturation, its 7th harmonic folded.
        let a = 10f64.powf(-18.0 / 20.0);
        let mut c = quiet_tape(rate, -12.0);
        let y = left(&run(&mut c, sine(5000.0, rate, a), (rate * 0.3) as usize));
        let y = &y[(rate * 0.1) as usize..];
        let h1 = amplitude(y, 5000.0, rate);
        let folded = (35000.0f64 - rate).abs().min(35000.0);
        let alias = db(amplitude(y, folded, rate) / h1);
        println!("{rate}: 5 kHz 7th harmonic at {folded} Hz: {alias:.1} dBc");
        assert!(alias < -60.0, "{rate}: alias {alias}");
    }
}

fn plate(rate: f64, values: &[(&str, Option<usize>, f64)]) -> Chain {
    chain(vec![block(Kind::Plate, Field::Environment, values)], rate)
}
/// The wet impulse response (left), `seconds` long.
fn plate_ir(rate: f64, values: &[(&str, Option<usize>, f64)], seconds: f64) -> Vec<f64> {
    let mut v = vec![
        ("mix", None, 1.0),
        ("predelay", None, 0.0),
        ("low_cut", None, 20.0),
    ];
    v.extend_from_slice(values);
    let mut c = plate(rate, &v);
    left(&run(
        &mut c,
        |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
        (rate * seconds) as usize,
    ))
}
/// `x` band-passed around `hz` (a constant-Q biquad, both directions:
/// no phase delay of its own).
fn band(x: &[f64], hz: f64, rate: f64) -> Vec<f64> {
    let k =
        note_dsp::biquad::Coefficients::rbj(note_dsp::biquad::Kind::Bandpass, rate, hz, 2.0, 0.0)
            .unwrap();
    let mut f = note_dsp::biquad::Biquad::new(k);
    let mut y: Vec<f64> = x.iter().map(|v| f64::from(f.process(*v as f32))).collect();
    let mut f = note_dsp::biquad::Biquad::new(k);
    y.reverse();
    let mut y: Vec<f64> = y.iter().map(|v| f64::from(f.process(*v as f32))).collect();
    y.reverse();
    y
}
/// The energy centroid (seconds) of the first `window` seconds.
fn arrival(x: &[f64], rate: f64, window: f64) -> f64 {
    let n = (window * rate) as usize;
    let (mut e, mut t) = (0.0, 0.0);
    for (i, v) in x[..n].iter().enumerate() {
        e += v * v;
        t += v * v * i as f64;
    }
    t / e / rate
}
/// RT60 from the Schroeder backward integral, fitted from -5 to -25 dB.
fn plate_rt60(x: &[f64], rate: f64) -> f64 {
    let mut s: Vec<f64> = x.iter().map(|v| v * v).collect();
    for i in (0..s.len() - 1).rev() {
        s[i] += s[i + 1];
    }
    let db: Vec<f64> = s.iter().map(|v| 10.0 * (v / s[0]).log10()).collect();
    let a = db.iter().position(|v| *v < -5.0).unwrap();
    let b = db.iter().position(|v| *v < -25.0).unwrap();
    60.0 * (b - a) as f64 / rate / 20.0
}

/// A plate's bending waves disperse: the lows reach the pickups after the
/// highs. The drive's dispersion follows the plate's f^(-1/2) law (less its
/// value at 12 kHz) within 2 % from 150 Hz to 6 kHz, eight copies of it on
/// the way in; the response's low band arrives later than its high band by
/// about what that law says.
#[test]
fn plate_disperses_its_lows_after_its_highs() {
    let law = |hz: f64| 1.0 / hz.sqrt() - 1.0 / 12000f64.sqrt();
    let scale = group_delay_ratio();
    for hz in [150.0, 300.0, 600.0, 1000.0, 2000.0, 4000.0, 6000.0] {
        let got = plate_group_delay(&PLATE_CORNERS_HZ, hz);
        assert!((got / (scale * law(hz)) - 1.0).abs() < 0.025, "{hz}: {got}");
    }
    for rate in RATES {
        let ir = plate_ir(rate, &[("decay", None, 0.6)], 0.4);
        let low = arrival(&band(&ir, 250.0, rate), rate, 0.06);
        let high = arrival(&band(&ir, 4000.0, rate), rate, 0.06);
        let law = PLATE_INPUT_CASCADES as f64
            * (plate_group_delay(&PLATE_CORNERS_HZ, 250.0)
                - plate_group_delay(&PLATE_CORNERS_HZ, 4000.0));
        println!(
            "{rate}: 250 Hz arrives {:.1} ms after 4 kHz (drive law {:.1})",
            (low - high) * 1e3,
            law * 1e3
        );
        assert!(
            low - high > 0.6 * law && low - high < 1.6 * law,
            "{rate}: {low} {high} {law}"
        );
    }
}
fn group_delay_ratio() -> f64 {
    plate_group_delay(&PLATE_CORNERS_HZ, 1000.0) / (1.0 / 1000f64.sqrt() - 1.0 / 12000f64.sqrt())
}

/// The decay is the RT60 at 1 kHz; damping shortens the highs by its ratio.
#[test]
fn plate_decays_as_set_and_its_damping_shortens_the_top() {
    for rate in RATES {
        for decay in [1.0, 2.5, 5.0] {
            let ir = plate_ir(
                rate,
                &[("decay", None, decay), ("damping", None, 0.0)],
                decay * 1.6,
            );
            let t = plate_rt60(&band(&ir, 1000.0, rate), rate);
            assert!((t / decay - 1.0).abs() < 0.12, "{rate} {decay}: {t}");
        }
        let ir = plate_ir(
            rate,
            &[
                ("decay", None, 2.5),
                ("damping", None, 1.0),
                ("damping_hz", None, 2000.0),
            ],
            4.0,
        );
        let mid = plate_rt60(&band(&ir, 500.0, rate), rate);
        let top = plate_rt60(&band(&ir, 8000.0, rate), rate);
        println!("{rate}: damping 1 at 2 kHz: 500 Hz {mid:.2} s, 8 kHz {top:.2} s");
        assert!(top < 0.25 * mid, "{rate}: {mid} {top}");
        assert!(ir.iter().all(|v| v.is_finite()));
    }
}

/// At the same decay and mix the plate's wet energy is the room's to
/// within 2 dB, and the send's low cut keeps the plate's bottom out.
#[test]
fn plate_level_matches_the_room() {
    for rate in RATES {
        let ir = plate_ir(rate, &[("decay", None, 2.0)], 3.0);
        let mut room = chain(
            vec![block(
                Kind::Reverb,
                Field::Environment,
                &[
                    ("mix", None, 1.0),
                    ("decay", None, 2.0),
                    ("predelay", None, 0.0),
                    ("low_cut", None, 20.0),
                    ("early", None, 0.0),
                ],
            )],
            rate,
        );
        let rir = left(&run(
            &mut room,
            |n| if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] },
            (rate * 3.0) as usize,
        ));
        let e = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>();
        let diff = 10.0 * (e(&ir) / e(&rir)).log10();
        println!("{rate}: plate against room {diff:+.2} dB");
        assert!(diff.abs() < 2.0, "{rate}: {diff}");
        let cut = plate_ir(rate, &[("decay", None, 2.0), ("low_cut", None, 200.0)], 3.0);
        let low = |x: &[f64]| rms(&band(x, 60.0, rate));
        assert!(db(low(&cut) / low(&ir)) < -12.0, "{rate}");
    }
}

/// Moving every control under a held tone glides: no step larger than the
/// tone's own, nothing unbounded.
#[test]
fn plate_controls_move_without_clicks() {
    for rate in RATES {
        let mut c = plate(rate, &[("mix", None, 1.0)]);
        let tone = sine(440.0, rate, 0.3);
        let mut y = run(&mut c, &tone, (rate * 0.5) as usize);
        for (i, v) in [
            (0, 8.0),
            (1, 0.15),
            (2, 1.0),
            (3, 1000.0),
            (4, 1000.0),
            (5, 0.0),
        ] {
            c.set(i, v).unwrap();
        }
        let start = y.len();
        y.extend(run(&mut c, |n| tone(n + start), (rate * 1.0) as usize));
        let l = left(&y);
        let step = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f64::max);
        assert!(step < 0.2, "{rate}: {step}");
        assert!(l.iter().all(|v| v.is_finite() && v.abs() < 4.0));
    }
}
