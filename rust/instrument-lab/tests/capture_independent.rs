//! Capture analysis and fitting on signals the analyser's own code did not
//! make, so a pass is not the analysis agreeing with itself:
//!
//! - a singer synthesized here by additive synthesis (each harmonic's phase
//!   integrated from a vibrato with its own rate per note and a depth that
//!   blooms after the onset; levels from a fixed vowel envelope at each
//!   harmonic's moving frequency, so the vibrato also brings the natural
//!   amplitude swing of harmonics crossing formants), at ±10, ±30 and ±60
//!   cents and 44.1, 48 and 96 kHz: vibrato, never wow, flutter or a
//!   compressor;
//! - a dry, clean, dark pluck (a Karplus-Strong string through this file's
//!   own biquad low-pass): no tape, no saturation, no compressor, the
//!   darkness left to the instrument;
//! - independently synthesized piano notes through this file's own tape process (a
//!   modulated delay line for wow and flutter, hiss on the tape and a
//!   playback low-pass over both): the wow, the hiss and the playback edge
//!   must come back;
//! - plucks in a room made by this file's own feedback delay network
//!   (eight lines, a Householder matrix, per-line losses for one RT60 at
//!   every frequency), not the analyser's octave crossovers: the RT60 must
//!   come back.
mod support;
use note_instrument_lab::capture::fit::{self, attitude, FitOptions};
use note_instrument_lab::capture::{analyze, Options};
use note_instrument_lab::Audio;
use serde_json::Value;
use std::f64::consts::PI;
use support::{close, hiss, mono, pluck, samples, within};

// ------------------------------------------------------------ generators

/// A tiny deterministic generator, independent of the analyser's.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }
}

/// The vowel "ah" as a smooth spectral envelope (linear gain at `f` Hz).
fn vowel(f: f64) -> f64 {
    [
        (730.0, 90.0, 1.0),
        (1090.0, 110.0, 0.6),
        (2440.0, 170.0, 0.25),
    ]
    .iter()
    .map(|(fc, bw, g)| g / (1.0 + ((f - fc) / bw).powi(2)))
    .sum::<f64>()
        + 0.02
}

/// One sung note: harmonics up to 6 kHz with phases integrated from the
/// instantaneous frequency; vibrato at `vib_hz` and `cents` peak, phase
/// `phase`, blooming over its first 0.3 s; a 30 ms onset and a 15 ms stop.
fn sung(rate: f64, hz: f64, seconds: f64, vib_hz: f64, cents: f64, phase: f64) -> Vec<f64> {
    let n = samples(rate, seconds);
    let kmax = (6000.0 / hz) as usize;
    let mut phases = vec![0.0; kmax + 1];
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / rate;
        let bloom = (t / 0.3).min(1.0);
        let dev = cents * bloom * (2.0 * PI * vib_hz * t + phase).sin();
        let f = hz * 2f64.powf(dev / 1200.0);
        let mut v = 0.0;
        for (k, p) in phases.iter_mut().enumerate().skip(1) {
            let fk = k as f64 * f;
            *p += 2.0 * PI * fk / rate;
            v += vowel(fk) / k as f64 * p.sin();
        }
        let env = (t / 0.03).min(1.0) * ((seconds - t) / 0.015).clamp(0.0, 1.0);
        out.push(v * env);
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    out.iter().map(|v| v / peak).collect()
}

/// Three sung notes (G3, C4, E4), each with its own vibrato rate and
/// phase, on a -85 dBFS preamp hiss.
fn singer(rate: f64, cents: f64) -> Audio {
    let total = samples(rate, 11.0);
    let mut x: Vec<f64> = hiss(total, 10f64.powf(-85.0 / 20.0), 31);
    let notes = [
        (196.0, 5.3, 0.4),
        (261.6256, 5.9, 2.3),
        (329.6276, 5.6, 4.4),
    ];
    for (i, (hz, vib, phase)) in notes.iter().enumerate() {
        let v = sung(rate, *hz, 2.6, *vib, cents, *phase);
        let a = samples(rate, 0.6 + 3.3 * i as f64);
        for (j, s) in v.iter().enumerate() {
            x[a + j] += 0.5 * s;
        }
    }
    mono(rate, &x)
}

/// An RBJ low-pass biquad (Q 0.707), this file's own.
fn lowpass(x: &[f64], rate: f64, fc: f64) -> Vec<f64> {
    let w = 2.0 * PI * fc / rate;
    let (s, c) = w.sin_cos();
    let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = ((1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0);
    let (a1, a2) = (-2.0 * c / a0, (1.0 - alpha) / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}
/// Where two cascaded `lowpass` stages at `fc` fall 3 dB under their
/// 0.8-2.5 kHz level (the way the analysis reads an edge), from the
/// filter's own transfer function.
fn lowpass_edge(rate: f64, fc: f64) -> f64 {
    let mag2 = |f: f64| lowpass_power(rate, fc, f);
    let reference: f64 = (0..=100)
        .map(|i| mag2(800.0 * (2500.0f64 / 800.0).powf(i as f64 / 100.0)))
        .sum::<f64>()
        / 101.0;
    let mut f = 2000.0;
    while mag2(f) >= 0.5 * reference {
        f *= 1.001;
    }
    f
}
/// The power gain of two cascaded `lowpass` stages at `fc`, at `f` Hz.
fn lowpass_power(rate: f64, fc: f64, f: f64) -> f64 {
    let w0 = 2.0 * PI * fc / rate;
    let (s, c) = w0.sin_cos();
    let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
    let mag2 = |f: f64| {
        let w = 2.0 * PI * f / rate;
        // H = b0 (1 + 2 z^-1 + z^-2) / (a0 + a1 z^-1 + a2 z^-2), z = e^jw
        let num = (1.0 - c) / 2.0 * (2.0 + 2.0 * w.cos());
        let (re, im) = (
            1.0 + alpha - 2.0 * c * w.cos() + (1.0 - alpha) * (2.0 * w).cos(),
            2.0 * c * w.sin() - (1.0 - alpha) * (2.0 * w).sin(),
        );
        (num * num / (re * re + im * im)).powi(2)
    };
    mag2(f)
}

/// This file's tape: the signal read from a delay line whose delay swings
/// for wow and flutter (a moving read point is a speed change), hiss
/// added on the tape, then a playback low-pass (two `lowpass` stages at
/// `loss` Hz) over music and hiss alike.
fn tape(
    x: &[f64],
    rate: f64,
    wow: (f64, f64),
    flutter: (f64, f64),
    hiss_db: f64,
    loss: f64,
) -> Vec<f64> {
    // A delay D sin(2 pi f t) changes pitch by 2 pi f D (a ratio): D for a
    // peak deviation of c cents.
    let depth = |(f, c): (f64, f64)| (2f64.powf(c / 1200.0) - 1.0) / (2.0 * PI * f) * rate;
    let (dw, df) = (depth(wow), depth(flutter));
    let base = dw + df + 4.0;
    let mut rng = Lcg(77);
    let tape: Vec<f64> = (0..x.len())
        .map(|i| {
            let t = i as f64 / rate;
            let d = base
                + dw * (2.0 * PI * wow.0 * t).sin()
                + df * (2.0 * PI * flutter.0 * t + 1.3).sin();
            let pos = i as f64 - d;
            let v = if pos < 1.0 {
                0.0
            } else {
                let k = pos.floor() as usize;
                let u = pos - k as f64;
                x[k] * (1.0 - u) + x[(k + 1).min(x.len() - 1)] * u
            };
            v + 10f64.powf(hiss_db / 20.0) * 1.7320508 * rng.next()
        })
        .collect();
    lowpass(&lowpass(&tape, rate, loss), rate, loss)
}

/// This file's room: an eight-line feedback delay network (Householder
/// feedback, per-line gains 10^(-3 m / (rate T60)) so every mode decays
/// at `t60`), run on the dry signal, its wet output mixed `wet` against
/// the dry.
fn fdn_room(x: &[f64], rate: f64, t60: f64, wet: f64) -> Vec<f64> {
    let lengths: Vec<usize> = [
        1123.0, 1361.0, 1559.0, 1741.0, 1913.0, 2137.0, 2341.0, 2539.0,
    ]
    .iter()
    .map(|m| (m * rate / 48000.0) as usize)
    .collect();
    let gains: Vec<f64> = lengths
        .iter()
        .map(|&m| 10f64.powf(-3.0 * m as f64 / (rate * t60)))
        .collect();
    let mut lines: Vec<Vec<f64>> = lengths.iter().map(|&m| vec![0.0; m]).collect();
    let mut idx = [0usize; 8];
    let signs = [1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0];
    x.iter()
        .map(|&v| {
            let outs: Vec<f64> = (0..8).map(|i| lines[i][idx[i]] * gains[i]).collect();
            let sum: f64 = outs.iter().sum();
            let y: f64 = outs.iter().zip(&signs).map(|(o, s)| o * s).sum();
            for i in 0..8 {
                // Householder: A = I - 2/N 1 1^T.
                lines[i][idx[i]] = outs[i] - 0.25 * sum + signs[i] * v;
                idx[i] = (idx[i] + 1) % lengths[i];
            }
            v + wet * y
        })
        .collect()
}

fn has_block(doc: &Value, block: &str) -> bool {
    doc["chain"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["id"] == block)
}
fn block<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["chain"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == id)
        .unwrap()
}
/// A chain parameter's base value (a number, or the first number of an
/// expression around the captured position).
fn base(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| {
        let s = v.as_str().unwrap();
        let inner = s.trim_start_matches("clamp(");
        inner[..inner.find([' ', ',']).unwrap()].parse().unwrap()
    })
}
fn options(id: &str) -> FitOptions {
    FitOptions {
        id: id.into(),
        name: "Independent".into(),
        ..FitOptions::default()
    }
}

// ----------------------------------------------------------------- tests

/// The singer at one depth and rate: vibrato in every note, at its centre,
/// and nothing of a tape or a compressor.
fn singer_case(rate: f64, cents: f64, fit_it: bool) {
    let a = singer(rate, cents);
    let report = analyze(&a, &Options::default());
    let m = &report.attitude.modulation;
    println!(
        "singer {rate} ±{cents}: kind {} vibrato {:?} wow {:?} flutter {:?} compression {} saturation {}",
        report.instrument.kind,
        m.vibrato.as_ref().map(|v| (v.rate_hz, v.depth_cents, v.confidence)),
        m.wow.as_ref().map(|v| (v.rate_hz, v.depth_cents)),
        m.flutter.as_ref().map(|v| (v.rate_hz, v.depth_cents)),
        report.attitude.dynamics.compression.verdict,
        report.attitude.saturation.verdict
    );
    // One event per sung note, each one monophonic voice.
    assert_eq!(report.instrument.notes.len(), 3, "no false onsets");
    assert_eq!(report.instrument.kind, "monophonic_voice");
    let truth = [196.0, 261.6256, 329.6276];
    for (n, hz) in report.instrument.notes.iter().zip(truth) {
        assert_eq!(n.polyphony.name(), "monophonic_voice");
        let p = n.pitch.as_ref().unwrap();
        // The pitch is the vibrato's centre, within 3 cents.
        close(
            &format!("{rate} ±{cents} {hz} Hz centre cents"),
            1200.0 * (p.hz / hz).log2(),
            0.0,
            3.0,
        );
    }
    // Vibrato at the notes' own rates (5.3-5.9 Hz) and its depth within
    // 15 % (the depth blooms over 0.3 s, which the fit partly averages).
    let v = m.vibrato.as_ref().expect("vibrato");
    assert!((5.2..=6.0).contains(&v.rate_hz), "{v:?}");
    within(
        &format!("{rate} ±{cents} depth"),
        v.depth_cents,
        cents,
        0.15,
    );
    assert_eq!(m.vibrato_notes.len(), 3);
    assert!(m.wow.is_none(), "{:?}", m.wow);
    assert!(m.flutter.is_none(), "{:?}", m.flutter);
    assert_ne!(report.attitude.dynamics.compression.verdict, "detected");
    assert_ne!(report.attitude.saturation.verdict, "detected");
    assert!(!report.attitude.words.contains(&"wobbly"));
    assert!(!report.attitude.words.contains(&"fluttery"));
    if fit_it {
        let (att, _, fit) = fit::capture_character(&a, &options("singer")).unwrap();
        println!("{}", fit.summary());
        for b in ["deck", "glue", "drive"] {
            assert!(!has_block(&att, b), "no {b} for a sung voice: {att}");
        }
    }
}

#[test]
fn a_singer_with_narrow_vibrato_44k() {
    singer_case(44100.0, 10.0, true);
}
#[test]
fn a_singer_with_narrow_vibrato_48k() {
    singer_case(48000.0, 10.0, false);
}
#[test]
fn a_singer_with_narrow_vibrato_96k() {
    singer_case(96000.0, 10.0, false);
}
#[test]
fn a_singer_with_vibrato_44k() {
    singer_case(44100.0, 30.0, false);
}
#[test]
fn a_singer_with_vibrato_48k() {
    singer_case(48000.0, 30.0, true);
}
#[test]
fn a_singer_with_vibrato_96k() {
    singer_case(96000.0, 30.0, false);
}
#[test]
fn a_singer_with_wide_vibrato_44k() {
    singer_case(44100.0, 60.0, false);
}
#[test]
fn a_singer_with_wide_vibrato_48k() {
    singer_case(48000.0, 60.0, false);
}
#[test]
fn a_singer_with_wide_vibrato_96k() {
    singer_case(96000.0, 60.0, true);
}

/// A dry, clean, dark pluck: four muted Karplus-Strong notes through two
/// of this file's low-passes at 1.2 kHz, on a white -85 dBFS preamp hiss
/// (the hiss is not filtered: the darkness is the instrument's, not the
/// chain's). No tape, no saturation, no compressor, and the dark top left
/// in the samples, said so.
#[test]
fn a_dry_dark_pluck_is_not_a_tape() {
    let rate = 48000.0;
    let total = samples(rate, 12.0);
    let mut x = hiss(total, 10f64.powf(-85.0 / 20.0), 12);
    for (i, hz) in [110.0, 164.81, 220.0, 329.63].iter().enumerate() {
        let p = pluck(rate, *hz, 2.5, 0.997, Some(2.0), 3 + i as u64);
        let p = lowpass(&lowpass(&p, rate, 1200.0), rate, 1200.0);
        let a = samples(rate, 0.8 + 2.7 * i as f64);
        for (j, v) in p.iter().enumerate() {
            x[a + j] += 0.5 * v;
        }
    }
    let a = mono(rate, &x);
    let report = analyze(&a, &Options::default());
    let at = &report.attitude;
    println!("{}", report.summary());
    assert!(at.modulation.wow.is_none() && at.modulation.flutter.is_none());
    assert_ne!(at.saturation.verdict, "detected");
    assert_ne!(at.dynamics.compression.verdict, "detected");
    // The music's top falls (about 1.6 kHz) but the hiss's does not.
    assert!(at.tone.high_3db.is_some_and(|h| h < 2500.0));
    assert!(!at.tone.edge_in_noise);
    let result = fit::fit(&report, &a, &options("dark")).unwrap();
    println!("{}", result.fit.summary());
    for b in ["deck", "drive", "glue", "playback"] {
        assert!(
            !has_block(&result.attitude, b),
            "no {b}: {}",
            result.attitude
        );
    }
    assert!(result
        .fit
        .could_not
        .iter()
        .any(|i| i.what == "attitude.tone.high_edge"));
    assert!(
        result.definition.is_some(),
        "the dark tone lives in the samples"
    );
    // And no bottom is invented under the lowest note.
    assert!(at.tone.low_3db.is_none(), "{:?}", at.tone.low_3db);
}

/// Independent synthesized notes (C3, A3, Eb4, C5; 2.4 s each) through this file's
/// tape: wow 0.6 Hz at ±7 cents, flutter 8 Hz at ±2 cents, -62 dBFS hiss
/// on the tape and a 6 kHz playback low-pass over both. The analysis
/// finds the wow, the hiss and the hiss's edge; the fit makes a tape
/// whose measured edge matches this file's filter, and no compressor or
/// saturation.
#[test]
fn a_piano_through_a_tape_comes_back() {
    let rate = 48000.0;
    let mut dry = vec![0.0; samples(rate, 1.0)];
    for key in [48, 57, 63, 72] {
        let a = support::piano_take(key, 0.7, 2.4);
        assert_eq!(a.rate, 48000);
        let n = samples(rate, 2.4);
        let fade = samples(rate, 0.05);
        for i in 0..n.min(a.left.len()) {
            let g = ((n - i) as f64 / fade as f64).min(1.0);
            dry.push(0.5 * f64::from(a.left[i] + a.right[i]) * 0.7 * g);
        }
    }
    dry.extend(vec![0.0; samples(rate, 1.5)]);
    let wet = tape(&dry, rate, (0.6, 7.0), (8.0, 2.0), -62.0, 6000.0);
    let a = mono(rate, &wet);
    let report = analyze(&a, &Options::default());
    println!("{}", report.summary());
    let m = &report.attitude.modulation;
    let wow = m.wow.as_ref().expect("the tape's wow");
    close("piano wow Hz", wow.rate_hz, 0.6, 0.06);
    within("piano wow cents", wow.depth_cents, 7.0, 0.25);
    assert!(
        m.vibrato.is_none(),
        "a tape is not vibrato: {:?}",
        m.vibrato
    );
    let nf = &report.attitude.noise_floor;
    assert!(nf.hiss.present);
    // The hiss on the tape (-62 dBFS, white to Nyquist) through the
    // playback low-pass, as the analysis counts it (within 20 Hz-20 kHz):
    // this file's filter's power gain integrated over that band.
    let kept: f64 = (20..20000)
        .map(|f| lowpass_power(rate, 6000.0, f as f64))
        .sum::<f64>()
        / (rate / 2.0);
    let hiss_truth = -62.0 + 10.0 * kept.log10();
    close("piano hiss dBFS", nf.hiss.level_db, hiss_truth, 2.0);

    let result = fit::capture_character(&a, &options("piano-tape")).unwrap();
    let (att, _, fit) = &result;
    println!("{}", fit.summary());
    assert!(has_block(att, "deck"), "a tape: {att}");
    for b in ["glue", "drive"] {
        assert!(!has_block(att, b), "no {b}: {att}");
    }
    let deck = block(att, "deck");
    within(
        "piano fitted wow %",
        base(&deck["wow"]),
        attitude::percent(7.0),
        0.3,
    );
    // The playback edge: this file's filter's own -3 dB point (re its
    // 0.8-2.5 kHz level) against the fitted tape block's, measured on the
    // block.
    let truth = lowpass_edge(rate, 6000.0);
    let fitted = attitude::tape_edge(base(&deck["hf_loss"])).unwrap();
    println!("piano tape edge: filter {truth:.0} Hz, fitted block {fitted:.0} Hz");
    within("piano tape edge Hz", fitted, truth, 0.15);
    // Verify the output of the complete fitted chain, including its playback filter.
    let fitted_hiss = fit.entry("hiss_db").unwrap().remeasured.unwrap();
    close("piano fitted output hiss dBFS", fitted_hiss, hiss_truth, 2.0);
}

/// Muted plucks in this file's FDN room (RT60 1.2 s at every frequency):
/// the analysis reads the room's decay from the stops, with no octave
/// crossover of its own in the room.
#[test]
fn plucks_in_an_independent_room() {
    for rate in [44100.0, 48000.0] {
        let total = samples(rate, 13.0);
        let mut dry = vec![0.0; total];
        for (i, hz) in [110.0, 164.81, 246.94, 329.63, 440.0].iter().enumerate() {
            let p = pluck(rate, *hz, 1.2, 0.999, Some(0.7), 50 + i as u64);
            let a = samples(rate, 0.6 + 2.4 * i as f64);
            for (j, v) in p.iter().enumerate() {
                dry[a + j] += 0.4 * v;
            }
        }
        let mut x = fdn_room(&dry, rate, 1.2, 0.08);
        for (a, b) in x.iter_mut().zip(hiss(total, 10f64.powf(-85.0 / 20.0), 9)) {
            *a += b;
        }
        let report = analyze(&mono(rate, &x), &Options::default());
        let room = &report.environment.room;
        for b in &room.bands {
            println!("{rate} {} Hz: {:?} {}", b.hz, b.rt60, b.kind);
        }
        assert!(!room.rt60_upper_bound);
        within(&format!("{rate} room RT60"), room.rt60.unwrap(), 1.2, 0.10);
        for b in room
            .bands
            .iter()
            .filter(|b| b.kind == "release" && b.hz >= 250.0 && b.hz <= 4000.0)
        {
            within(
                &format!("{rate} {} Hz RT60", b.hz),
                b.rt60.unwrap(),
                1.2,
                0.15,
            );
        }
        assert_ne!(report.environment.distance, "unknown");
    }
}

/// Undamped piano-like notes in this file's room (no note stops: every
/// band is only an upper bound): no direct-to-reverb ratio, no predelay,
/// distance unknown, said so. (It read +4.5 dB and "close".)
#[test]
fn no_distance_without_a_measured_room() {
    let rate = 48000.0;
    let total = samples(rate, 14.0);
    let mut dry = vec![0.0; total];
    for (i, hz) in [220.0, 329.63, 440.0].iter().enumerate() {
        let p = support::piano(rate, *hz, 4.0, 3.0, 10, 0.0, None, 30 + i as u64);
        let a = samples(rate, 0.8 + 4.2 * i as f64);
        for (j, v) in p.iter().enumerate() {
            dry[a + j] += 0.4 * v;
        }
    }
    let mut x = fdn_room(&dry, rate, 1.2, 0.08);
    for (a, b) in x.iter_mut().zip(hiss(total, 10f64.powf(-80.0 / 20.0), 4)) {
        *a += b;
    }
    let report = analyze(&mono(rate, &x), &Options::default());
    let room = &report.environment.room;
    println!("{}", report.summary());
    assert!(room.rt60_upper_bound, "no note stops");
    assert!(room.drr_db.is_none() && room.predelay.is_none());
    assert_eq!(report.environment.distance, "unknown");
    assert_eq!(report.environment.close_far.confidence, 0.0);
    assert!(report
        .environment
        .could_not_measure
        .iter()
        .any(|i| i.what == "environment.drr"));
}
