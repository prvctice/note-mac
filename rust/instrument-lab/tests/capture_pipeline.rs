//! Capture analysis end to end: three plucked notes in a reverberant room
//! with hiss and tape wow, the samples and impulse response it writes
//! measured back, the vibes axes on contrasting captures, and independently
//! synthesized piano notes.
mod support;
use note_instrument_lab::capture::room::{impulse_decays, with_direct};
use note_instrument_lab::capture::{
    analyze, impulse_response, sample_names, slice_sample, Options,
};
use note_instrument_lab::Audio;
use support::*;

fn key_of(hz: f64) -> f64 {
    69.0 + 12.0 * (hz / 440.0f64).log2()
}

/// Three muted plucks (A2, E3, C#4) in the room, hiss at -70 dBFS, and a
/// tape with 0.8 Hz wow at ±6 cents after it all.
fn mix_case(rate: f64, stereo: bool) {
    let notes = [110.0, 164.81377845643496, 277.1826309768721];
    let total = samples(rate, 10.5);
    let mut dry = vec![0.0; total];
    for (i, hz) in notes.iter().enumerate() {
        let p = pluck(rate, *hz, 2.0, 0.999, Some(1.5), 90 + i as u64);
        mix(&mut dry, &p, rate, 1.0 + 3.0 * i as f64, 0.5);
    }
    let ir = room_ir(
        rate,
        &RoomSpec {
            rt60: ROOM,
            predelay: 0.02,
            drr_db: 3.0,
            seed: 21,
            correlation: stereo.then_some(0.4),
        },
    );
    let actual: Vec<f64> = impulse_decays(&ir.0, &ir.1, rate)
        .iter()
        .map(|d| d.1)
        .collect();
    let (l, r) = in_room(&dry, &ir);
    let hiss_rms = 10f64.powf(-70.0 / 20.0);
    let add = |x: &[f64], seed| -> Vec<f64> {
        let y: Vec<f64> = x
            .iter()
            .zip(hiss(total, hiss_rms, seed))
            .map(|(a, b)| a + b)
            .collect();
        tape(&y, rate, (0.8, 6.0), (0.0, 0.0))
    };
    let (l, r) = (add(&l, 1), add(&r, 2));
    let a = if stereo {
        audio(rate, &l, &r)
    } else {
        mono(rate, &l)
    };
    let report = analyze(&a, &Options::default());
    let found = &report.instrument.notes;
    println!("{}", report.summary());
    assert_eq!(found.len(), 3);
    for (n, hz) in found.iter().zip(notes) {
        let p = n.pitch.as_ref().unwrap();
        close(&format!("{hz:.1} Hz cents"), cents(p.hz, hz), 0.0, 3.0);
        assert!(n.polyphony.monophonic());
        let r = n.region.as_ref().expect("sample");
        assert_eq!(r.root_key, key_of(hz).round() as i32);
        assert!(r.start < n.event.onset && n.event.onset - r.start < 0.012);
        assert!(r.end > n.event.onset + 1.5, "the sample keeps the ring-out");
    }
    within(
        "mid RT60",
        report.environment.room.rt60.unwrap(),
        0.5 * (actual[2] + actual[3]),
        0.15,
    );
    assert!(!report.environment.room.rt60_upper_bound);
    let band = (20000.0f64.min(rate / 2.0) - 20.0) / (rate / 2.0);
    close(
        "hiss dBFS",
        report.attitude.noise_floor.hiss.level_db,
        -70.0 + 10.0 * band.log10(),
        1.5,
    );
    let wow = report.attitude.modulation.wow.as_ref().expect("wow");
    close("wow Hz", wow.rate_hz, 0.8, 0.1);
    within("wow cents", wow.depth_cents, 6.0, 0.25);
    assert!(report.instrument.vibrato.is_none());
    assert_eq!(report.instrument.kind, "single_notes");
    assert!(!report.environment.words.is_empty() && !report.attitude.words.is_empty());

    // The samples it would write: each slice is the same note, and starts
    // and ends silently.
    let names = sample_names(&report);
    assert_eq!(names.len(), 3);
    for (i, name) in &names {
        let n = &found[*i];
        let channels = slice_sample(&a, n.region.as_ref().unwrap(), stereo);
        assert_eq!(channels.len(), if stereo { 2 } else { 1 });
        let x = &channels[0];
        assert!(
            x[0].abs() < 1e-3 && x.last().unwrap().abs() < 1e-3,
            "{name} fades"
        );
        let back = analyze(
            &Audio {
                rate: a.rate,
                left: x.clone(),
                right: channels.last().unwrap().clone(),
            },
            &Options::default(),
        );
        let bn = &back.instrument.notes;
        assert!(!bn.is_empty(), "{name} has its note");
        close(
            &format!("{name} round-trip cents"),
            cents(
                bn[0].pitch.as_ref().unwrap().hz,
                n.pitch.as_ref().unwrap().hz,
            ),
            0.0,
            3.0,
        );
        assert!(name.starts_with(&format!("{}-", n.region.as_ref().unwrap().root_key)));
    }
    // The impulse response decays as reported.
    let spec = report.environment.impulse_response.as_ref().unwrap();
    let ir = impulse_response(spec, a.rate);
    let f = |x: &[f32]| x.iter().map(|v| f64::from(*v)).collect::<Vec<f64>>();
    // On the full response: the unit direct sound the dry path supplies,
    // then the room.
    let (l, r) = with_direct(&f(&ir[0]), &f(ir.last().unwrap()));
    let decays = impulse_decays(&l, &r, rate);
    // The top band's crossover leans on its slower neighbour (most at
    // 96 kHz, where the band runs to 48 kHz), so it is held to 35 %, the
    // rest to 8 %.
    for (b, (hz, t30, _)) in decays.iter().enumerate() {
        within(
            &format!("IR {hz} Hz"),
            *t30,
            spec.rt60[b],
            if b == 6 { 0.35 } else { 0.08 },
        );
    }
    let json = report.to_json();
    for field in ["instrument", "attitude", "environment", "guidance"] {
        assert!(json.get(field).is_some(), "{field}");
    }
}

#[test]
fn three_notes_in_a_room_48k_mono() {
    mix_case(48000.0, false);
}
#[test]
fn three_notes_in_a_room_44k_stereo() {
    mix_case(44100.0, true);
}
#[test]
fn three_notes_in_a_room_96k_mono() {
    mix_case(96000.0, false);
}

#[test]
fn the_axes_tell_a_clean_close_take_from_a_worn_distant_one() {
    use note_instrument_lab::capture::dsp::Biquad;
    let rate = 48000.0;
    let total = samples(rate, 10.5);
    let mut dry = vec![0.0; total];
    for (i, hz) in [146.8324, 220.0, 293.6648].iter().enumerate() {
        mix(
            &mut dry,
            &piano(rate, *hz, 2.5, 5.0, 20, 0.0, Some(1.5), 3 + i as u64),
            rate,
            1.0 + 3.0 * i as f64,
            0.4,
        );
    }
    // Clean and close: dry, quiet hiss.
    let clean: Vec<f64> = dry
        .iter()
        .zip(hiss(total, 1e-5, 1))
        .map(|(a, b)| a + b)
        .collect();
    // Worn and far: a big room with weak direct sound, band limited, hissy,
    // with wow.
    let big = [3.0, 2.8, 2.6, 2.4, 2.2, 1.9, 1.5];
    let ir = room_ir(
        rate,
        &RoomSpec {
            rt60: big,
            predelay: 0.012,
            drr_db: -8.0,
            seed: 4,
            correlation: None,
        },
    );
    let (wet, _) = in_room(&dry, &ir);
    let wet = Biquad::lowpass(rate, 4500.0, std::f64::consts::FRAC_1_SQRT_2).run(&wet);
    let wet: Vec<f64> = wet
        .iter()
        .zip(hiss(total, 10f64.powf(-52.0 / 20.0), 2))
        .map(|(a, b)| a + b)
        .collect();
    let worn = tape(&wet, rate, (0.6, 8.0), (7.0, 2.5));
    let a = analyze(&mono(rate, &clean), &Options::default());
    let b = analyze(&mono(rate, &worn), &Options::default());
    println!("{}\n----\n{}", a.summary(), b.summary());
    assert!(
        a.attitude.clean_worn.value < 0.25,
        "{:?}",
        a.attitude.clean_worn
    );
    assert!(
        b.attitude.clean_worn.value > 0.6,
        "{:?}",
        b.attitude.clean_worn
    );
    assert!(
        b.environment.small_vast.value > a.environment.small_vast.value + 0.3
            || a.environment.room.rt60.is_none()
    );
    // Distance leans on the direct-to-reverb ratio, the loosest room
    // measurement on tonal music (here about -3.5 dB read for -8): it must
    // still place the distant take past the middle.
    assert!(
        b.environment.close_far.value > 0.5,
        "{:?}",
        b.environment.close_far
    );
    assert!(a.attitude.words.contains(&"clean"));
    assert!(b.attitude.words.contains(&"worn"));
}

#[test]
fn piano_notes_slice_at_their_pitch() {
    let cases = [(33, 0.7), (48, 0.7), (66, 0.45), (69, 0.7), (84, 0.95), (93, 0.7)];
    for (key, velocity) in cases {
        let note = piano_take(key as u8, velocity, 6.0);
        // Include silence before the first strike so onset detection observes it.
        let pre_roll = samples(f64::from(note.rate), 0.2);
        let mut a = Audio {
            rate: note.rate,
            left: vec![0.0; pre_roll],
            right: vec![0.0; pre_roll],
        };
        a.left.extend(note.left);
        a.right.extend(note.right);
        let report = analyze(&a, &Options::default());
        let notes = &report.instrument.notes;
        println!(
            "key {key}: {} notes; {:?}; region {:?}; room {:?} upper {}; sat {}; wow {:?}",
            notes.len(),
            notes
                .iter()
                .map(|n| (
                    n.event.onset,
                    n.polyphony.name(),
                    n.pitch.as_ref().map(|p| (
                        p.key,
                        (p.cents * 10.0).round() / 10.0,
                        (p.confidence * 100.0).round() / 100.0
                    ))
                ))
                .collect::<Vec<_>>(),
            notes.first().and_then(|n| n.region.as_ref()).map(|r| (
                r.start,
                r.end,
                r.ends_in,
                (r.decayed_db * 10.0).round() / 10.0
            )),
            report.environment.room.rt60,
            report.environment.room.rt60_upper_bound,
            report.attitude.saturation.verdict,
            report
                .attitude
                .modulation
                .wow
                .as_ref()
                .map(|w| (w.rate_hz, w.depth_cents)),
        );
        assert_eq!(notes.len(), 1, "key {key}");
        let n = &notes[0];
        let p = n.pitch.as_ref().unwrap();
        assert_eq!(p.key, key, "key {key}");
        assert!(p.cents.abs() < 35.0, "key {key}: {} cents", p.cents);
        assert!(n.polyphony.monophonic(), "key {key}");
        let r = n.region.as_ref().expect("a sample");
        assert!(
            r.start <= n.event.onset && n.event.onset - r.start < 0.03,
            "key {key}"
        );
        assert!(r.end > n.event.onset + 1.0, "key {key}");
        assert_eq!(r.root_key, key);
        assert!(r.loop_points.is_none(), "a piano note decays");
        assert!(
            report.environment.room.rt60.is_none() || report.environment.room.rt60_upper_bound,
            "no stop, no room"
        );
    }
}

#[test]
fn piano_phrase_of_three_notes() {
    // C3, A4 and C6 one after another, each cut to 2.5 s with a 50 ms fade.
    let parts = [48, 69, 84];
    let rate = 48000.0;
    let mut l = vec![0.0f32; samples(rate, 0.5)];
    let mut r = l.clone();
    for p in parts {
        let a = piano_take(p, 0.7, 2.5);
        let n = a.left.len();
        let fade = samples(rate, 0.05);
        for i in 0..n {
            let g = ((n - i) as f32 / fade as f32).min(1.0);
            l.push(a.left[i] * g);
            r.push(a.right[i] * g);
        }
    }
    let report = analyze(
        &Audio {
            rate: 48000,
            left: l,
            right: r,
        },
        &Options::default(),
    );
    println!("{}", report.summary());
    let keys: Vec<i32> = report
        .instrument
        .notes
        .iter()
        .filter_map(|n| n.pitch.as_ref().map(|p| p.key))
        .collect();
    assert_eq!(keys, [48, 69, 84]);
    assert_eq!(report.instrument.kind, "single_notes");
    assert_eq!(sample_names(&report).len(), 3);
    println!("saturation {:?}", report.attitude.saturation);
    assert_ne!(
        report.attitude.saturation.verdict, "detected",
        "a clean piano is not saturated"
    );
}
