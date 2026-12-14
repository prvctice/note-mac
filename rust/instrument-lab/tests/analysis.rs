//! The analysis against synthetic signals with known answers: a pure sine's
//! partial, level and centroid; a two-partial tone's ratio; an exponential
//! decay's drop times and T60; a linear attack; calibrated BS.1770 test tones
//! (EBU Tech 3341 cases) for integrated loudness and gating; an inter-sample
//! peak for true peak.
use note_instrument_lab::analysis::{
    analyze_note, centroid_series, integrated_loudness, rms_series, sample_peak_db, true_peak_db,
};
use note_instrument_lab::{analyze, Audio, Note};
use std::f64::consts::PI;

fn tone(rate: f64, seconds: f64, f: impl Fn(f64) -> f64) -> Vec<f32> {
    (0..(rate * seconds).round() as usize)
        .map(|i| f(i as f64 / rate) as f32)
        .collect()
}
fn sine(hz: f64, amplitude: f64) -> impl Fn(f64) -> f64 {
    move |t| amplitude * (2.0 * PI * hz * t).sin()
}
fn key(hz: f64) -> f64 {
    69.0 + 12.0 * (hz / 440.0).log2()
}
fn close(name: &str, value: f64, expected: f64, tolerance: f64) {
    println!("{name}: {value:.4} (expected {expected:.4} ± {tolerance})");
    assert!(
        (value - expected).abs() <= tolerance,
        "{name}: {value} is not within {tolerance} of {expected}"
    );
}

#[test]
fn a_pure_sine_has_one_partial_at_its_frequency_level_and_centroid() {
    let rate = 48000.0;
    let x = tone(rate, 2.0, sine(1000.0, 0.5));
    let note = analyze_note(&x, &x, rate, 0.0, 2.0, 1000.0);
    assert_eq!(note.partials.len(), 1, "{:?}", note.partials);
    let p = note.partials[0];
    close("sine partial Hz", p.hz, 1000.0, 0.05);
    close("sine partial ratio", p.ratio, 1.0, 0.0001);
    close(
        "sine partial dBFS (A = 0.5)",
        p.level_db,
        20.0 * 0.5f64.log10(),
        0.05,
    );
    close(
        "sine fundamental cents",
        note.fundamental_cents.unwrap(),
        0.0,
        0.1,
    );
    let centroid = centroid_series(&x, &x, rate, 0.05);
    let inner: Vec<f64> = centroid[2..centroid.len() - 2]
        .iter()
        .map(|c| c.unwrap())
        .collect();
    let (low, high) = inner
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), c| (l.min(*c), h.max(*c)));
    close("sine centroid Hz, lowest frame", low, 1000.0, 2.0);
    close("sine centroid Hz, highest frame", high, 1000.0, 2.0);
    let rms = rms_series(&x, &x, rate, 0.05);
    close(
        "sine RMS dB (A = 0.5)",
        rms[3],
        20.0 * (0.5 / 2f64.sqrt()).log10(),
        0.01,
    );
    // Silence has no centroid.
    let quiet = vec![0.0f32; 48000];
    assert!(centroid_series(&quiet, &quiet, rate, 0.05)
        .iter()
        .all(Option::is_none));
}

#[test]
fn two_partials_report_their_ratio_and_relative_level() {
    let rate = 44100.0;
    let x = tone(rate, 1.0, |t| sine(440.0, 0.4)(t) + sine(1320.0, 0.1)(t));
    let note = analyze_note(&x, &x, rate, 0.0, 1.0, 440.0);
    assert_eq!(note.partials.len(), 2, "{:?}", note.partials);
    close("second partial ratio", note.partials[1].ratio, 3.0, 0.001);
    close(
        "second partial relative dB",
        note.partials[1].relative_db,
        20.0 * 0.25f64.log10(),
        0.1,
    );
    // The centroid of the magnitude spectrum: (440·0.4 + 1320·0.1) / 0.5.
    let centroid = centroid_series(&x, &x, rate, 0.05);
    close("two-partial centroid Hz", centroid[8].unwrap(), 616.0, 3.0);
}

#[test]
fn an_exponential_decay_reports_its_drop_times_and_t60() {
    let rate = 48000.0;
    let tau = 0.4;
    let x = tone(rate, 4.0, |t| (-t / tau).exp() * sine(500.0, 0.8)(t));
    let note = analyze_note(&x, &x, rate, 0.0, 4.0, 500.0);
    // 20·log10(e^(−t/τ)) reaches −D dB at t = D·τ / (20·log10 e).
    let at = |db: f64| db * tau / (20.0 * std::f64::consts::E.log10()) * 1000.0;
    close(
        "T60 (ms)",
        note.decay.t60_ms.unwrap(),
        at(60.0),
        at(60.0) * 0.01,
    );
    close(
        "drop to -20 dB (ms)",
        note.decay.drop_20_ms.unwrap(),
        at(20.0),
        12.0,
    );
    close(
        "drop to -40 dB (ms)",
        note.decay.drop_40_ms.unwrap(),
        at(40.0),
        12.0,
    );
    close(
        "drop to -60 dB (ms)",
        note.decay.drop_60_ms.unwrap(),
        at(60.0),
        12.0,
    );
    // A held tone never drops.
    let held = tone(rate, 1.0, sine(500.0, 0.5));
    let note = analyze_note(&held, &held, rate, 0.0, 1.0, 500.0);
    assert_eq!(note.decay.drop_20_ms, None);
    assert_eq!(note.decay.t60_ms, None);
}

#[test]
fn a_linear_attack_reports_its_onset_and_ten_to_ninety_percent_time() {
    let rate = 48000.0;
    let ramp = 0.1;
    // Silence, then a 100 ms linear ramp from 0.3 s, then steady.
    let x = tone(rate, 1.0, |t| {
        let gain = ((t - 0.3) / ramp).clamp(0.0, 1.0);
        gain * sine(2000.0, 0.5)(t)
    });
    let note = analyze_note(&x, &x, rate, 0.3, 1.0, 2000.0);
    let onset = note.onset.unwrap();
    close("attack 10-90 % (ms)", onset.attack_ms, 80.0, 2.0);
    close("onset to -20 dB (ms)", onset.delay_ms, 10.0, 1.5);
    close(
        "peak level dBFS",
        onset.peak_db,
        20.0 * (0.5 / 2f64.sqrt()).log10(),
        0.1,
    );
}

#[test]
fn calibrated_tones_read_their_bs1770_loudness() {
    // EBU Tech 3341 case 1: a 1 kHz stereo sine at −23 dBFS reads −23.0 LUFS
    // (±0.1); BS.1770: a 0 dBFS 997 Hz sine in both channels reads +0.0 LKFS
    // less 3.01 dB per channel.
    for rate in [48000.0, 44100.0, 96000.0] {
        let a = 10f64.powf(-23.0 / 20.0);
        let x = tone(rate, 20.0, sine(1000.0, a));
        close(
            &format!("-23 dBFS 1 kHz stereo at {rate} Hz (LUFS)"),
            integrated_loudness(&x, &x, rate).unwrap(),
            -23.0,
            0.1,
        );
    }
    let rate = 48000.0;
    let x = tone(rate, 10.0, sine(997.0, 1.0));
    let silent = vec![0.0f32; x.len()];
    close(
        "0 dBFS 997 Hz in one channel (LUFS)",
        integrated_loudness(&x, &silent, rate).unwrap(),
        -3.01,
        0.05,
    );
    // EBU Tech 3341 case 3: −36, −23, −36 dBFS (10, 60, 10 s); the relative
    // gate removes the quiet parts: −23.0 LUFS.
    let level = |t: f64| {
        if (10.0..70.0).contains(&t) {
            10f64.powf(-23.0 / 20.0)
        } else {
            10f64.powf(-36.0 / 20.0)
        }
    };
    let x = tone(rate, 80.0, |t| level(t) * (2.0 * PI * 1000.0 * t).sin());
    close(
        "-36/-23/-36 dBFS gated (LUFS)",
        integrated_loudness(&x, &x, rate).unwrap(),
        -23.0,
        0.1,
    );
    // Silence and clips shorter than one 400 ms block have no loudness.
    assert_eq!(integrated_loudness(&silent, &silent, rate), None);
    let short = tone(rate, 0.3, sine(1000.0, 0.5));
    assert_eq!(integrated_loudness(&short, &short, rate), None);
}

#[test]
fn an_inter_sample_peak_reads_as_true_peak() {
    // A sine at fs/4 sampled 45° off its peaks: every sample is ±0.7071, the
    // waveform peaks at 1.0 between samples.
    let rate = 48000.0;
    let x = tone(rate, 1.0, |t| (2.0 * PI * rate / 4.0 * t + PI / 4.0).sin());
    close("sample peak dBFS", sample_peak_db(&x, &x), -3.0103, 0.001);
    close("true peak dBTP", true_peak_db(&x, &x), 0.0, 0.05);
    // A low-frequency sine's true peak is its sample peak.
    let y = tone(rate, 1.0, sine(100.0, 0.5));
    close(
        "100 Hz true peak",
        true_peak_db(&y, &y),
        20.0 * 0.5f64.log10(),
        0.01,
    );
}

#[test]
fn analysis_is_deterministic_and_segments_notes_at_later_onsets() {
    let rate = 48000.0;
    // Two notes: 440 Hz from 0 s, 660 Hz from 1 s.
    let x = tone(rate, 2.0, |t| {
        if t < 1.0 {
            sine(440.0, 0.5)(t)
        } else {
            sine(660.0, 0.5)(t)
        }
    });
    let audio = Audio {
        rate: 48000,
        left: x.clone(),
        right: x,
    };
    let notes = [
        Note {
            key: key(440.0),
            velocity: 0.8,
            start: 0.0,
            duration: 1.0,
        },
        Note {
            key: key(660.0),
            velocity: 0.8,
            start: 1.0,
            duration: 1.0,
        },
    ];
    let a = analyze(&audio, &notes);
    assert_eq!(a, analyze(&audio, &notes));
    assert_eq!(a.to_json(), analyze(&audio, &notes).to_json());
    close(
        "first note fundamental",
        a.notes[0].1.fundamental_hz.unwrap(),
        440.0,
        0.1,
    );
    close(
        "second note fundamental",
        a.notes[1].1.fundamental_hz.unwrap(),
        660.0,
        0.1,
    );
    assert!(a.notes[0]
        .1
        .partials
        .iter()
        .all(|p| (p.hz - 660.0).abs() > 10.0));
}
