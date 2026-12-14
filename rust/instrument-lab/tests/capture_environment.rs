//! Capture analysis, environment field: damped piano-like notes in a
//! synthetic room with known per-band RT60, predelay and direct-to-reverb
//! ratio; the synthesized IR measured back; a sung voice in the same room.
mod support;
use note_instrument_lab::capture::dsp::{filter_bands, octave_weight, OCTAVES};
use note_instrument_lab::capture::room::{impulse_decays, with_direct};
use note_instrument_lab::capture::{analyze, impulse_response, notes::Polyphony, Options};
use support::*;

/// The direct-to-reverb ratio of `ir` in each analysis band (dB).
/// The direct impulse and the tail of `ir`, each padded with 0.1 s of
/// silence first so the zero-phase band filters keep all their energy.
fn split(rate: f64, ir: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let pad = samples(rate, 0.1);
    let mut direct = vec![0.0; pad + ir.len()];
    direct[pad] = 1.0;
    let mut tail = vec![0.0; pad];
    tail.extend(
        ir.iter()
            .enumerate()
            .map(|(i, v)| if i == 0 { v - 1.0 } else { *v }),
    );
    (direct, tail)
}
fn band_drr(rate: f64, ir: &(Vec<f64>, Vec<f64>)) -> Vec<f64> {
    let (direct, tail_l) = split(rate, &ir.0);
    let (_, tail_r) = split(rate, &ir.1);
    let weights: Vec<Box<dyn Fn(f64) -> f64>> = (0..7)
        .map(|b| {
            Box::new(move |f: f64| octave_weight(f, b, false).sqrt()) as Box<dyn Fn(f64) -> f64>
        })
        .collect();
    let refs: Vec<&dyn Fn(f64) -> f64> = weights.iter().map(|w| w.as_ref()).collect();
    let mut d = [0.0; 7];
    let mut t = [0.0; 7];
    filter_bands(&direct, &direct, rate, &refs, |b, l, _| {
        d[b] = l.iter().map(|v| v * v).sum()
    });
    filter_bands(&tail_l, &tail_r, rate, &refs, |b, l, r| {
        t[b] = 0.5 * (l.iter().map(|v| v * v).sum::<f64>() + r.iter().map(|v| v * v).sum::<f64>())
    });
    (0..7).map(|b| 10.0 * (d[b] / t[b]).log10()).collect()
}

fn room_case(rate: f64, stereo: bool) {
    let spec = RoomSpec {
        rt60: ROOM,
        predelay: 0.025,
        drr_db: 0.0,
        seed: 5,
        correlation: stereo.then_some(0.3),
    };
    let ir = room_ir(rate, &spec);
    // The test IR has the RT60s it was built with (to its noise's luck);
    // the analysis is held to the IR's own measured decays.
    let actual: Vec<f64> = impulse_decays(&ir.0, &ir.1, rate)
        .iter()
        .map(|d| d.1)
        .collect();
    for (b, t30) in actual.iter().enumerate() {
        within(
            &format!("test IR {} Hz T30", OCTAVES[b]),
            *t30,
            ROOM[b],
            0.06,
        );
    }
    let total = samples(rate, 19.5);
    let mut dry = vec![0.0; total];
    for (i, hz) in [
        110.0, 130.8128, 164.8138, 261.6256, 391.9954, 523.2511, 1046.502,
    ]
    .iter()
    .enumerate()
    {
        let p = piano(rate, *hz, 2.0, 6.0, 24, 0.0, Some(1.0), 50 + i as u64);
        mix(&mut dry, &p, rate, 1.0 + 2.6 * i as f64, 0.4);
    }
    let (mut l, mut r) = in_room(&dry, &ir);
    for (x, seed) in [(&mut l, 1), (&mut r, 2)] {
        let h = hiss(total, 10f64.powf(-85.0 / 20.0), seed);
        for (a, b) in x.iter_mut().zip(h) {
            *a += b;
        }
    }
    let a = if stereo {
        audio(rate, &l, &r)
    } else {
        mono(rate, &l)
    };
    let report = analyze(&a, &Options::default());
    let room = &report.environment.room;
    let nf = &report.attitude.noise_floor;
    println!(
        "noise {:.1} dBFS over {:.2} s: {:?}",
        nf.level_db, nf.seconds, nf.quiet
    );
    let expected_drr = band_drr(rate, &ir);
    for (b, band) in room.bands.iter().enumerate() {
        println!(
            "{} Hz: rt60 {:?} kind {} decays {} t20 {:?} t30 {:?} edt {:?} drr {:?} (expected {:.1}) conf {:.2}",
            band.hz, band.rt60, band.kind, band.decays, band.t20, band.t30, band.edt, band.drr_db, expected_drr[b], band.confidence
        );
    }
    println!(
        "predelay {:?} spread {:?} drr {:?} releases {}",
        room.predelay, room.predelay_spread, room.drr_db, room.releases
    );
    println!("{}", report.environment.description);
    // Tonal decays sample the room at a few partials per band, whose
    // reverberant tails fluctuate: the bands are looser than the claps'.
    for (b, band) in room.bands.iter().enumerate() {
        assert_eq!(band.kind, "release", "{} Hz", OCTAVES[b]);
        within(
            &format!("{} Hz RT60", band.hz),
            band.rt60.unwrap(),
            actual[b],
            0.25,
        );
    }
    within(
        "mid RT60",
        room.rt60.unwrap(),
        0.5 * (actual[2] + actual[3]),
        0.10,
    );
    close("predelay ms", room.predelay.unwrap() * 1000.0, 25.0, 10.0);
    close(
        "DRR 1.4-11 kHz",
        room.drr_db.unwrap(),
        high_drr(rate, &ir),
        5.0,
    );
    // The synthesized room response has the measured decays, measured on
    // the full response (its unit direct sound, which the response itself
    // leaves to the dry path, put back), and carries no direct sound of its
    // own: its first sample is the silence before the predelay.
    let spec = report.environment.impulse_response.as_ref().unwrap();
    let ir = impulse_response(spec, rate as u32);
    assert!(
        ir.iter().all(|ch| ch[0].abs() < 1e-6),
        "no direct sound in the room response"
    );
    let (il, ir_r) = with_direct(
        &ir[0].iter().map(|v| f64::from(*v)).collect::<Vec<_>>(),
        &ir.last()
            .unwrap()
            .iter()
            .map(|v| f64::from(*v))
            .collect::<Vec<_>>(),
    );
    assert_eq!(ir.len(), if stereo { 2 } else { 1 });
    for (b, (hz, t30, _)) in impulse_decays(&il, &ir_r, rate).iter().enumerate() {
        within(
            &format!("synthesized IR {hz} Hz T30"),
            *t30,
            spec.rt60[b],
            0.06,
        );
    }
}

#[test]
fn room_48k_mono() {
    room_case(48000.0, false);
}
#[test]
fn room_44k_stereo() {
    room_case(44100.0, true);
}
#[test]
fn room_96k_stereo() {
    room_case(96000.0, true);
}

/// A sung vowel (glottal pulses through formants, 5.5 Hz vibrato at ±30
/// cents) in the same room: the room comes back, vibrato is vibrato and
/// not tape wow, and the notes read as a monophonic voice.
#[test]
fn a_voice_in_a_room() {
    let rate = 48000.0;
    let total = samples(rate, 11.0);
    let mut dry = vec![0.0; total];
    for (i, hz) in [196.0, 246.9417, 293.6648].iter().enumerate() {
        let v = voice(rate, *hz, 1.6, 5.5, 30.0, 70 + i as u64);
        mix(&mut dry, &v, rate, 1.0 + 3.2 * i as f64, 0.4);
    }
    let ir = room_ir(
        rate,
        &RoomSpec {
            rt60: ROOM,
            predelay: 0.02,
            drr_db: 2.0,
            seed: 9,
            correlation: None,
        },
    );
    let (mut l, _) = in_room(&dry, &ir);
    for (a, b) in l.iter_mut().zip(hiss(total, 10f64.powf(-85.0 / 20.0), 4)) {
        *a += b;
    }
    let report = analyze(&mono(rate, &l), &Options::default());
    let room = &report.environment.room;
    for band in &room.bands {
        println!(
            "{} Hz: rt60 {:?} kind {} decays {}",
            band.hz, band.rt60, band.kind, band.decays
        );
    }
    println!("predelay {:?} drr {:?}", room.predelay, room.drr_db);
    let m = &report.attitude.modulation;
    println!(
        "vibrato {:?} wow {:?} flutter {:?}",
        report.instrument.vibrato, m.wow, m.flutter
    );
    for n in &report.instrument.notes {
        println!(
            "{:.3} {:?} {:?} decay {:?} explained {:.2}",
            n.event.onset,
            n.polyphony,
            n.pitch
                .as_ref()
                .map(|p| (p.hz, p.spread_cents, p.confidence)),
            n.timbre.as_ref().map(|t| t.decay_db_per_s),
            n.explained
        );
    }
    assert_eq!(report.instrument.notes.len(), 3);
    for n in &report.instrument.notes {
        assert_eq!(n.polyphony, Polyphony::MonophonicVoice);
    }
    assert_eq!(report.instrument.kind, "monophonic_voice");
    let v = report.instrument.vibrato.as_ref().expect("vibrato");
    close("vibrato rate", v.rate_hz, 5.5, 0.2);
    // The room's delayed copies average the deviation down a little.
    within("vibrato depth", v.depth_cents, 30.0, 0.35);
    assert!(
        m.wow.as_ref().is_none_or(|w| w.depth_cents < 2.0),
        "{:?}",
        m.wow
    );
    assert!(
        m.flutter.as_ref().is_none_or(|f| f.depth_cents < 2.0),
        "{:?}",
        m.flutter
    );
    for b in 2..=4 {
        within(
            &format!("{} Hz RT60", OCTAVES[b]),
            room.bands[b].rt60.unwrap(),
            ROOM[b],
            0.12,
        );
    }
    // A vibrato voice's level swings as its harmonics sweep the formants,
    // which hides a 20 ms gap from the transition fits: the predelay is
    // either measured or explicitly reported as not measured, never guessed.
    match room.predelay {
        Some(p) => close("voice predelay ms", p * 1000.0, 20.0, 8.0),
        None => assert!(report
            .environment
            .could_not_measure
            .iter()
            .any(|i| i.what == "environment.predelay")),
    }
}

/// Claps (short noise bursts with sharp starts and stops) in the room: the
/// classic interrupted-noise measurement, so every band, the predelay and
/// the direct-to-reverb ratio come back tightly.
#[test]
fn claps_in_a_room() {
    let rate = 48000.0;
    let total = samples(rate, 12.0);
    let mut dry = vec![0.0; total];
    for i in 0..4 {
        let mut b = hiss(samples(rate, 1.0), 0.1, 200 + i);
        let n = b.len();
        for (j, v) in b.iter_mut().enumerate() {
            *v *= (j as f64 / 480.0).min(1.0).min((n - j) as f64 / 96.0);
        }
        mix(&mut dry, &b, rate, 1.0 + 2.7 * i as f64, 1.0);
    }
    let ir = room_ir(
        rate,
        &RoomSpec {
            rt60: ROOM,
            predelay: 0.025,
            drr_db: 0.0,
            seed: 5,
            correlation: None,
        },
    );
    let actual: Vec<f64> = impulse_decays(&ir.0, &ir.1, rate)
        .iter()
        .map(|d| d.1)
        .collect();
    let (mut l, _) = in_room(&dry, &ir);
    for (a, b) in l.iter_mut().zip(hiss(total, 10f64.powf(-85.0 / 20.0), 4)) {
        *a += b;
    }
    let report = analyze(&mono(rate, &l), &Options::default());
    let room = &report.environment.room;
    let expected_drr = band_drr(rate, &ir);
    for (b, band) in room.bands.iter().enumerate() {
        assert_eq!(band.kind, "release");
        within(
            &format!("claps {} Hz RT60", band.hz),
            band.rt60.unwrap(),
            actual[b],
            0.05,
        );
        if let Some(d) = band.drr_db {
            close(
                &format!("claps {} Hz DRR", band.hz),
                d,
                expected_drr[b],
                2.5,
            );
        }
    }
    close(
        "claps predelay ms",
        room.predelay.unwrap() * 1000.0,
        25.0,
        4.0,
    );
    close(
        "claps DRR 1.4-11 kHz",
        room.drr_db.unwrap(),
        high_drr(rate, &ir),
        2.5,
    );
}

/// The IR's DRR over the bands the analysis fits it on (1.4-11.3 kHz).
fn high_drr(rate: f64, ir: &(Vec<f64>, Vec<f64>)) -> f64 {
    let w = |f: f64| {
        (4..=6)
            .map(|b| octave_weight(f, b, false))
            .sum::<f64>()
            .sqrt()
    };
    let (direct, tail) = split(rate, &ir.0);
    let (mut d, mut t) = (0.0, 0.0);
    filter_bands(&direct, &tail, rate, &[&w], |_, a, b| {
        d = a.iter().map(|v| v * v).sum();
        t = b.iter().map(|v| v * v).sum();
    });
    10.0 * (d / t).log10()
}
