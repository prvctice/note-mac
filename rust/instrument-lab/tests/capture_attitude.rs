//! Capture analysis, attitude field: wow and flutter, vibrato, saturation,
//! compression, tilt and band limits, a head bump, hiss, hum and crackle,
//! stereo width and balance, against known answers.
mod support;
use note_instrument_lab::capture::dynamics::loudness_range;
use note_instrument_lab::capture::{analyze, Options};
use support::*;

/// Two sustained piano-like notes through a tape with 0.8 Hz wow at ±6
/// cents and 9 Hz flutter at ±2 cents.
fn wow_case(rate: f64, stereo: bool) {
    let total = samples(rate, 10.0);
    let mut x = hiss(total, 1e-4, 8);
    for (i, hz) in [220.0, 329.6276].iter().enumerate() {
        let p = piano(rate, *hz, 4.0, 12.0, 10, 0.0, Some(3.8), 20 + i as u64);
        mix(&mut x, &p, rate, 0.8 + 4.5 * i as f64, 0.5);
    }
    let y = tape(&x, rate, (0.8, 6.0), (9.0, 2.0));
    let a = if stereo {
        let r: Vec<f64> = y.iter().map(|v| 0.9 * v).collect();
        audio(rate, &y, &r)
    } else {
        mono(rate, &y)
    };
    let report = analyze(&a, &Options::default());
    let m = &report.attitude.modulation;
    println!(
        "wow {:?}\nflutter {:?}\nvibrato {:?} residual {:.2}",
        m.wow, m.flutter, m.vibrato, m.residual_cents
    );
    let wow = m.wow.as_ref().expect("wow");
    close("wow rate Hz", wow.rate_hz, 0.8, 0.05);
    within("wow depth cents", wow.depth_cents, 6.0, 0.10);
    let flutter = m.flutter.as_ref().expect("flutter");
    close("flutter rate Hz", flutter.rate_hz, 9.0, 0.1);
    within("flutter depth cents", flutter.depth_cents, 2.0, 0.15);
    assert!(m.vibrato.is_none(), "tape wow is not vibrato");
    assert!(report.attitude.words.contains(&"wobbly"));
}

#[test]
fn wow_and_flutter_48k() {
    wow_case(48000.0, false);
}
#[test]
fn wow_and_flutter_44k_stereo() {
    wow_case(44100.0, true);
}
#[test]
fn wow_and_flutter_96k() {
    wow_case(96000.0, false);
}

#[test]
fn a_steady_recording_has_no_wow() {
    let rate = 48000.0;
    let total = samples(rate, 6.0);
    let mut x = hiss(total, 1e-4, 8);
    mix(
        &mut x,
        &piano(rate, 220.0, 4.0, 12.0, 10, 0.0, None, 3),
        rate,
        0.8,
        0.5,
    );
    let report = analyze(&mono(rate, &x), &Options::default());
    let m = &report.attitude.modulation;
    println!(
        "wow {:?} flutter {:?} limits {:.2} {:.2}",
        m.wow, m.flutter, m.wow_limit_cents, m.flutter_limit_cents
    );
    assert!(m.wow.as_ref().is_none_or(|w| w.depth_cents < 0.3));
    assert!(m.flutter.as_ref().is_none_or(|f| f.depth_cents < 0.3));
}

/// A dry sung vowel with 5.5 Hz vibrato at ±30 cents: vibrato, not wow.
#[test]
fn vibrato_is_vibrato() {
    let rate = 48000.0;
    let total = samples(rate, 7.0);
    let mut x = hiss(total, 1e-4, 1);
    for (i, hz) in [196.0, 261.6256].iter().enumerate() {
        mix(
            &mut x,
            &voice(rate, *hz, 2.0, 5.5, 30.0, 9 + i as u64),
            rate,
            0.8 + 3.0 * i as f64,
            0.5,
        );
    }
    let report = analyze(&mono(rate, &x), &Options::default());
    let m = &report.attitude.modulation;
    println!(
        "vibrato {:?} wow {:?} flutter {:?}",
        report.instrument.vibrato, m.wow, m.flutter
    );
    let v = report.instrument.vibrato.as_ref().expect("vibrato");
    close("vibrato rate", v.rate_hz, 5.5, 0.15);
    within("vibrato depth", v.depth_cents, 30.0, 0.12);
    assert!(m.wow.is_none() && m.flutter.as_ref().is_none_or(|f| f.depth_cents < 2.0));
    for n in &report.instrument.notes {
        assert_eq!(n.polyphony.name(), "monophonic_voice");
    }
}

#[test]
fn loudness_range_of_ebu_3342_case_1() {
    // 20 s at -20 dBFS then 20 s at -30 dBFS (1 kHz stereo): LRA 10 LU.
    let rate = 48000.0;
    let n = samples(rate, 40.0);
    let x: Vec<f64> = (0..n)
        .map(|i| {
            let a = if i < n / 2 { 0.1 } else { 0.0316227766 };
            a * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate).sin()
        })
        .collect();
    close("LRA", loudness_range(&x, &x, rate).unwrap(), 10.0, 0.5);
}

/// A decaying two-harmonic tone: constant for `hold` s, then exponential
/// decay (T60 `t60`), with a 5 ms attack.
fn held_tone(rate: f64, hz: f64, hold: f64, seconds: f64, t60: f64, amp: f64) -> Vec<f64> {
    let n = samples(rate, seconds);
    (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            let env = if t < hold {
                1.0
            } else {
                (-(t - hold) * 6.907755 / t60).exp()
            };
            let attack = (t / 0.005).min(1.0);
            let w = 2.0 * std::f64::consts::PI * hz * t;
            amp * attack * env * (w.sin() + 0.01 * (2.0 * w).sin())
        })
        .collect()
}

fn driven(rate: f64, drive: f64, bias: f64) -> note_instrument_lab::capture::CaptureReport {
    let total = samples(rate, 9.5);
    let mut x = vec![0.0; total];
    for (i, hz) in [220.0, 330.0].iter().enumerate() {
        mix(
            &mut x,
            &held_tone(rate, *hz, 1.0, 3.5, 2.0, 0.5),
            rate,
            0.8 + 4.2 * i as f64,
            1.0,
        );
    }
    let y: Vec<f64> = if drive > 0.0 {
        x.iter()
            .map(|v| ((drive * (v + bias)).tanh() - (drive * bias).tanh()) / drive.tanh())
            .collect()
    } else {
        x
    };
    let y: Vec<f64> = y
        .iter()
        .zip(hiss(total, 1e-5, 3))
        .map(|(a, b)| a + b)
        .collect();
    analyze(&mono(rate, &y), &Options::default())
}

#[test]
fn tanh_drive_reads_as_odd_saturation_with_its_drive() {
    let report = driven(48000.0, 3.0, 0.0);
    let s = &report.attitude.saturation;
    println!("{s:?}");
    assert_eq!(s.verdict, "detected");
    assert_eq!(s.character, Some("odd"));
    // The tone is held at 0.5, so tanh(3 x) sees a sine of peak 1.5.
    within("drive", s.drive.unwrap(), 1.5, 0.12);
    assert!(report.attitude.words.contains(&"gritty"));
}

#[test]
fn biased_tanh_adds_even_harmonics() {
    let report = driven(48000.0, 3.0, 0.15);
    let s = &report.attitude.saturation;
    println!("{s:?}");
    // Strong even-order drive compresses the second harmonic's slope toward
    // a natural partial's, so this may read as "possible" only.
    assert_ne!(s.verdict, "none");
    assert!(
        s.character.is_none_or(|c| c == "mixed" || c == "even"),
        "{:?}",
        s.character
    );
    assert!(s.even_odd_db.unwrap() > -20.0);
}

#[test]
fn clean_tones_show_no_saturation() {
    let report = driven(48000.0, 0.0, 0.0);
    let s = &report.attitude.saturation;
    println!("{s:?}");
    assert_eq!(s.verdict, "none");
}

/// Exponentially decaying tones at three levels through a compressor
/// (threshold -24 dBFS, 4:1, attack 5 ms, release 150 ms).
fn compressed(rate: f64, compress_it: bool) -> note_instrument_lab::capture::CaptureReport {
    let total = samples(rate, 11.0);
    let mut x = hiss(total, 1e-5, 2);
    for (i, peak_db) in [-6.0f64, -10.0, -14.0].iter().enumerate() {
        let amp = 10f64.powf(peak_db / 20.0);
        mix(
            &mut x,
            &held_tone(rate, 196.0 * (1.0 + 0.25 * i as f64), 0.0, 3.0, 2.5, amp),
            rate,
            0.8 + 3.3 * i as f64,
            1.0,
        );
    }
    let y = if compress_it {
        compress(&x, &x, rate, -24.0, 4.0, 0.005, 0.15).0
    } else {
        x
    };
    analyze(&mono(rate, &y), &Options::default())
}

#[test]
fn a_compressor_leaves_its_threshold_ratio_and_release() {
    let report = compressed(48000.0, true);
    let c = &report.attitude.dynamics.compression;
    println!("{c:?}");
    assert_eq!(c.verdict, "detected");
    close("threshold dBFS", c.threshold_db.unwrap(), -24.0, 3.0);
    within("ratio", c.ratio.unwrap(), 4.0, 0.25);
    if let Some(r) = c.release_ms {
        assert!((75.0..=300.0).contains(&r), "release {r}");
    }
    // The compressor moves the pushed axis by its ratio on a log scale
    // times its confidence (3:1 at about 0.7: 0.33), the decays' crest
    // nothing more: at least "lightly pushed" (0.25), with the compressor
    // first in its basis.
    let pushed = &report.attitude.gentle_pushed;
    println!("pushed {pushed:?}");
    assert!(pushed.value > 0.25, "{pushed:?}");
    assert!(pushed.basis[0].starts_with("compressed"), "{pushed:?}");
}

#[test]
fn uncompressed_decays_read_as_uncompressed() {
    let report = compressed(48000.0, false);
    let c = &report.attitude.dynamics.compression;
    println!("{c:?}");
    assert_eq!(c.verdict, "none");
}

/// Pink noise for 6 s between two seconds of quiet hiss, then `process`.
fn pink_case(
    rate: f64,
    process: impl Fn(Vec<f64>) -> Vec<f64>,
) -> note_instrument_lab::capture::CaptureReport {
    let total = samples(rate, 8.0);
    let mut x = vec![0.0; total];
    let mut p = pink(samples(rate, 6.0), 0.1, 4);
    let n = p.len();
    for (i, v) in p.iter_mut().enumerate() {
        *v *= (i as f64 / 480.0).min(1.0).min((n - i) as f64 / 480.0);
    }
    mix(&mut x, &p, rate, 1.0, 1.0);
    let y = process(x);
    let y: Vec<f64> = y
        .iter()
        .zip(hiss(total, 10f64.powf(-90.0 / 20.0), 6))
        .map(|(a, b)| a + b)
        .collect();
    analyze(&mono(rate, &y), &Options::default())
}

#[test]
fn tilt_comes_back() {
    for rate in [44100.0, 48000.0, 96000.0] {
        let report = pink_case(rate, |x| tilt(&x, rate, 2.0));
        // Pink is -3 dB per octave in power density; +2 dB tilt makes -1.
        close(
            &format!("{rate} tilt"),
            report.attitude.tone.tilt_db_per_octave,
            -1.0,
            0.3,
        );
        let report = pink_case(rate, |x| tilt(&x, rate, -2.5));
        close(
            &format!("{rate} dark tilt"),
            report.attitude.tone.tilt_db_per_octave,
            -5.5,
            0.3,
        );
    }
}

#[test]
fn a_band_limit_comes_back() {
    use note_instrument_lab::capture::dsp::Biquad;
    let rate = 48000.0;
    let report = pink_case(rate, |x| {
        let a = Biquad::highpass(rate, 150.0, std::f64::consts::FRAC_1_SQRT_2).run(&x);
        Biquad::lowpass(rate, 5000.0, std::f64::consts::FRAC_1_SQRT_2).run(&a)
    });
    let t = &report.attitude.tone;
    println!(
        "tilt {:.2} edges {:?} {:?} {:?} {:?}",
        t.tilt_db_per_octave, t.low_3db, t.low_12db, t.high_3db, t.high_12db
    );
    within("high -3 dB", t.high_3db.unwrap(), 5000.0, 0.10);
    within("high -12 dB", t.high_12db.unwrap(), 5000.0 * 1.963, 0.12);
    within("low -3 dB", t.low_3db.unwrap(), 150.0, 0.12);
    within("low -12 dB", t.low_12db.unwrap(), 150.0 / 1.963, 0.15);
    close("tilt inside the band", t.tilt_db_per_octave, -3.0, 0.4);
    // Pink noise has no hiss of its own to confirm the edge, so the words
    // stay quiet about it; the measurement stands.
    assert!(!t.edge_in_noise);
}

#[test]
fn a_head_bump_comes_back() {
    use note_instrument_lab::capture::dsp::Biquad;
    let rate = 48000.0;
    let report = pink_case(rate, |x| Biquad::peaking(rate, 100.0, 1.0, 6.0).run(&x));
    let r = &report.attitude.tone.resonances;
    println!("{r:?}");
    let bump = r.iter().find(|r| r.kind == "head_bump").expect("head bump");
    within("bump Hz", bump.hz, 100.0, 0.15);
    close("bump dB", bump.gain_db, 6.0, 2.0);
}

/// Hiss at a known level with a few plucks, and mains hum.
#[test]
fn hiss_hum_and_crackle_levels() {
    for (rate, mains) in [(48000.0, 60.0), (96000.0, 60.0), (44100.0, 50.0)] {
        let total = samples(rate, 8.0);
        let rms = 10f64.powf(-60.0 / 20.0);
        let mut x = hiss(total, rms, 12);
        let levels = [3e-3, 1.5e-3, 1e-3, 5e-4];
        for (a, b) in x.iter_mut().zip(hum(rate, total, mains, &levels)) {
            *a += b;
        }
        for (a, b) in x.iter_mut().zip(clicks(rate, total, 40, 0.05, 0.0, 77)) {
            *a += b;
        }
        for i in 0..3 {
            // Piano-like notes sound the same at every rate (a plucked
            // string's brightness depends on the rate it is simulated at).
            let note = piano(
                rate,
                220.0 * (1.0 + 0.5 * i as f64),
                1.5,
                3.0,
                12,
                0.0,
                Some(1.2),
                60 + i,
            );
            mix(&mut x, &note, rate, 1.5 + 2.0 * i as f64, 0.5);
        }
        let report = analyze(&mono(rate, &x), &Options::default());
        let nf = &report.attitude.noise_floor;
        println!(
            "{rate}: level {:.2} hiss {:?} hum {:?} crackle {:?}",
            nf.level_db, nf.hiss, nf.hum, nf.crackle
        );
        // White hiss within 20 Hz - 20 kHz of the file's band.
        let band = (20000.0f64.min(rate / 2.0) - 20.0) / (rate / 2.0);
        close(
            &format!("{rate} hiss dBFS"),
            nf.hiss.level_db,
            -60.0 + 10.0 * band.log10(),
            1.0,
        );
        assert_eq!(nf.hiss.color, "white");
        let h = nf.hum.as_ref().expect("hum");
        assert_eq!(h.mains_hz, mains);
        close(&format!("{rate} hum Hz"), h.fundamental_hz, mains, 0.2);
        let hum_db = 10.0 * levels.iter().map(|a| a * a / 2.0).sum::<f64>().log10();
        close(&format!("{rate} hum dBFS"), h.level_db, hum_db, 1.5);
        assert!(nf.crackle.present);
        within(
            &format!("{rate} crackle per second"),
            nf.crackle.per_second,
            5.0,
            0.25,
        );
        for w in ["hissy", "humming", "dusty"] {
            assert!(
                report.attitude.words.contains(&w),
                "{w} in {:?}",
                report.attitude.words
            );
        }
        assert_eq!(
            report.instrument.notes.len(),
            3,
            "clicks are not notes: {:?}",
            report
                .instrument
                .notes
                .iter()
                .map(|n| (n.event.onset, n.event.attack, n.event.peak_db))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn stereo_width_correlation_and_balance() {
    let rate = 48000.0;
    let total = samples(rate, 6.0);
    let mut x = vec![0.0; total];
    let mut y = vec![0.0; total];
    mix(&mut x, &hiss(samples(rate, 4.0), 0.1, 1), rate, 1.0, 1.0);
    mix(&mut y, &hiss(samples(rate, 4.0), 0.1, 2), rate, 1.0, 1.0);
    let c: f64 = 0.5;
    let g = 10f64.powf(-3.0 / 20.0);
    let r: Vec<f64> = x
        .iter()
        .zip(&y)
        .map(|(a, b)| g * (c * a + (1.0 - c * c).sqrt() * b))
        .collect();
    let (l, r): (Vec<f64>, Vec<f64>) = x
        .iter()
        .zip(&r)
        .zip(hiss(total, 1e-5, 3).iter().zip(hiss(total, 1e-5, 4)))
        .map(|((a, b), (n1, n2))| (a + n1, b + n2))
        .unzip();
    let report = analyze(&audio(rate, &l, &r), &Options::default());
    let s = &report.attitude.stereo;
    println!("{s:?}");
    close("correlation", s.correlation, c, 0.03);
    close("balance dB", s.balance_db, -3.0, 0.2);
    // Mid and side power for L = x, R = g (c x + s y): exact expectation.
    let mid = 0.25 * (1.0 + g * g + 2.0 * g * c);
    let side = 0.25 * (1.0 + g * g - 2.0 * g * c);
    close("width", s.width, (side / mid).sqrt(), 0.03);
    assert!(s.is_stereo);
}

/// Short notes that never decay far enough to test the k-power law do not
/// outvote the held ones that show it: two driven held tones, then three
/// short stopped notes, read as saturated.
#[test]
fn short_notes_do_not_outvote_driven_decays() {
    let rate = 48000.0;
    let total = samples(rate, 12.0);
    let mut x = vec![0.0; total];
    for (i, hz) in [220.0, 330.0].iter().enumerate() {
        mix(
            &mut x,
            &held_tone(rate, *hz, 1.0, 3.5, 2.0, 0.5),
            rate,
            0.8 + 4.2 * i as f64,
            1.0,
        );
    }
    // Held 0.75 s at one level, then stopped: long enough to track, but
    // with no decay to test.
    for (i, hz) in [262.0, 294.0, 349.0].iter().enumerate() {
        let mut t = held_tone(rate, *hz, 0.8, 0.75, 2.0, 0.5);
        let n = t.len();
        for (j, v) in t.iter_mut().enumerate() {
            *v *= ((n - j) as f64 / (0.01 * rate)).min(1.0);
        }
        mix(&mut x, &t, rate, 9.0 + 1.0 * i as f64, 1.0);
    }
    let drive = 3.0;
    let y: Vec<f64> = x
        .iter()
        .map(|v| (drive * v).tanh() / drive.tanh())
        .zip(hiss(total, 1e-5, 3))
        .map(|(a, b)| a + b)
        .collect();
    let report = analyze(&mono(rate, &y), &Options::default());
    let s = &report.attitude.saturation;
    println!("{s:?}");
    assert_eq!(s.verdict, "detected");
    assert_eq!(s.character, Some("odd"));
}
