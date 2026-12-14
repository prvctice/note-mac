//! Capture analysis, instrument field: pitches, polyphony, velocity and
//! sample regions on synthetic notes with known answers, at 44.1, 48 and
//! 96 kHz, mono and stereo.
mod support;
use note_instrument_lab::capture::{analyze, notes::Polyphony, Options};
use support::*;

/// Three muted plucks (A2, E3, A4) with quiet hiss: the onsets, the
/// pitches within 2 cents, single notes, and sample regions that start just
/// before each attack and end in the noise after the mute.
fn plucks(rate: f64, stereo: bool) {
    let total = samples(rate, 7.5);
    let mut x = hiss(total, 10f64.powf(-80.0 / 20.0), 7);
    let notes = [
        (110.0, 1.0, 0.9),
        (164.81377845643496, 3.0, 0.5),
        (440.0, 5.0, 0.7),
    ];
    for (i, (hz, at, gain)) in notes.iter().enumerate() {
        let p = pluck(rate, *hz, 2.0, 0.998, Some(1.5), 11 + i as u64);
        mix(&mut x, &p, rate, *at, *gain);
    }
    let a = if stereo {
        let r: Vec<f64> = x
            .iter()
            .zip(hiss(total, 1e-4, 99))
            .map(|(a, b)| 0.8 * a + b)
            .collect();
        audio(rate, &x, &r)
    } else {
        mono(rate, &x)
    };
    let report = analyze(&a, &Options::default());
    let found = &report.instrument.notes;
    for n in found {
        println!(
            "{:.3} {:?} {:?} explained {:.2} attacks {}",
            n.event.onset,
            n.polyphony,
            n.pitches,
            n.explained,
            n.event.attacks.len()
        );
    }
    assert_eq!(
        found.len(),
        3,
        "{:#?}",
        found.iter().map(|n| n.event.onset).collect::<Vec<_>>()
    );
    let loud = found
        .iter()
        .map(|n| n.event.peak_db)
        .fold(f64::MIN, f64::max);
    for (n, (hz, at, gain)) in found.iter().zip(notes) {
        close("onset s", n.event.onset, at, 0.006);
        let p = n.pitch.as_ref().expect("pitch");
        close(&format!("{hz} Hz pitch cents"), cents(p.hz, hz), 0.0, 2.0);
        assert_eq!(n.polyphony, Polyphony::Single, "{hz}");
        let r = n.region.as_ref().expect("sample region");
        assert!(
            r.start <= at && r.start >= at - 0.012,
            "start {} vs {at}",
            r.start
        );
        assert!(r.fade_in > 0.0 && r.fade_in <= 0.004);
        assert_eq!(r.ends_in, "noise_floor");
        assert!(
            r.end > at + 1.5 && r.end < at + 2.0,
            "end {} for {at}",
            r.end
        );
        assert!(r.decayed_db > 40.0, "decayed {}", r.decayed_db);
        assert!(r.loop_points.is_none(), "a decaying pluck does not loop");
        let key = (69.0 + 12.0 * (hz / 440.0f64).log2()).round() as i32;
        assert_eq!(r.root_key, key);
        close(
            "root cents",
            r.cents,
            100.0 * (69.0 + 12.0 * (hz / 440.0f64).log2() - key as f64),
            2.0,
        );
        let expected_db = 20.0 * gain.log10();
        let _ = expected_db;
        assert!(n.velocity > 0.0 && n.velocity <= 1.0);
        if n.event.peak_db == loud {
            close("loudest velocity", n.velocity, 1.0, 1e-9);
        }
    }
    // The soft note reads softer than the loud one.
    assert!(found[1].velocity < found[0].velocity);
    assert_eq!(report.instrument.kind, "single_notes");
}

#[test]
fn plucks_48k_mono() {
    plucks(48000.0, false);
}
#[test]
fn plucks_44k_stereo() {
    plucks(44100.0, true);
}
#[test]
fn plucks_96k_mono() {
    plucks(96000.0, false);
}

#[test]
fn a_sustained_organ_tone_loops_and_a_chord_and_a_strum_are_flagged() {
    let rate = 48000.0;
    let total = samples(rate, 9.0);
    let mut x = hiss(total, 1e-4, 3);
    mix(&mut x, &organ(rate, 220.0, 2.0), rate, 0.5, 0.5);
    // C major triad, all at once.
    for (i, hz) in [130.8128, 164.8138, 195.9977].iter().enumerate() {
        mix(
            &mut x,
            &pluck(rate, *hz, 2.0, 0.998, Some(1.6), 30 + i as u64),
            rate,
            3.5,
            0.3,
        );
    }
    // A strum: six strings 25 ms apart (E major).
    for (i, hz) in [82.4069, 123.4708, 164.8138, 207.6523, 246.9417, 329.6276]
        .iter()
        .enumerate()
    {
        mix(
            &mut x,
            &pluck(rate, *hz, 2.0, 0.998, Some(1.6), 40 + i as u64),
            rate,
            6.5 + 0.025 * i as f64,
            0.25,
        );
    }
    let report = analyze(&mono(rate, &x), &Options::default());
    let n = &report.instrument.notes;
    println!(
        "{:?}",
        n.iter()
            .map(|n| (
                n.event.onset,
                n.polyphony,
                n.pitches.clone(),
                n.event.attacks.clone()
            ))
            .collect::<Vec<_>>()
    );
    assert_eq!(n.len(), 3);
    assert_eq!(n[0].polyphony, Polyphony::Single);
    let lp = n[0]
        .region
        .as_ref()
        .unwrap()
        .loop_points
        .as_ref()
        .expect("the organ loops");
    assert!(lp.correlation > 0.99 && lp.end - lp.start > 0.2);
    close(
        "organ pitch cents",
        cents(n[0].pitch.as_ref().unwrap().hz, 220.0),
        0.0,
        1.0,
    );
    assert_eq!(n[1].polyphony, Polyphony::Chord);
    assert!(n[1].pitches.len() >= 3, "{:?}", n[1].pitches);
    for hz in [130.8128, 164.8138, 195.9977] {
        assert!(
            n[1].pitches.iter().any(|p| cents(*p, hz).abs() < 15.0),
            "{hz} in {:?}",
            n[1].pitches
        );
    }
    assert!(n[1].region.is_none() && n[1].why_no_sample.as_ref().unwrap().contains("overlap"));
    assert_eq!(n[2].polyphony, Polyphony::Strum);
    assert!(n[2].region.is_none());
    assert!(
        report.instrument.could_not_measure.is_empty()
            || report.instrument.notes.iter().any(|n| n.region.is_some())
    );
}

/// A note right after digital silence keeps its ring-out: the silence the
/// envelope smoothing pulls into the first frames is not its end.
#[test]
fn a_first_note_after_digital_silence_keeps_its_ring_out() {
    let rate = 48000.0;
    let total = samples(rate, 4.0);
    let mut x = vec![0.0; total];
    let p = pluck(rate, 110.0, 2.5, 0.999, None, 5);
    mix(&mut x, &p, rate, 0.5, 0.5);
    // Hiss only from the note on, as a tape's hiss that follows the music.
    let n0 = samples(rate, 0.5);
    for (i, h) in hiss(total - n0, 10f64.powf(-70.0 / 20.0), 3)
        .iter()
        .enumerate()
    {
        x[n0 + i] += h;
    }
    let report = analyze(&mono(rate, &x), &Options::default());
    let n = &report.instrument.notes[0];
    let r = n.region.as_ref().expect("a sample");
    println!(
        "region {:.3}-{:.3} {} {:.1} dB",
        r.start, r.end, r.ends_in, r.decayed_db
    );
    assert!(
        r.end > n.event.onset + 1.0,
        "the sample rings past 1 s: {r:?}"
    );
    assert!(r.decayed_db > 20.0);
}
