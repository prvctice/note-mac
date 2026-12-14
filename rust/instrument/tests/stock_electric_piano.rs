//! The stock Electric piano (`note-electric-piano`) against what was
//! measured on a 1977 Rhodes Mark I (docs/instruments/electric-piano.md):
//! the voice alone (no bus, attitude or room), each law guarded at the
//! number that was wrong before.
mod common;
use common::host::{render, Played};
use note_dsp::instrument::Instrument;
use note_instrument::{compile, CompiledInstrument};
use serde_json::Value;
use std::f64::consts::TAU;

const EP: &str = include_str!("../suite/note-electric-piano.json");
const RATE: f64 = 48000.0;

fn ep() -> CompiledInstrument {
    compile(EP).unwrap()
}
fn with(pointer: &str, value: Value) -> CompiledInstrument {
    let mut d: Value = serde_json::from_str(EP).unwrap();
    *d.pointer_mut(pointer).unwrap() = value;
    note_instrument::compile_value(&d).unwrap()
}
fn hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}
/// Mono (both channels' mean) of one note at time 0.05 s, held `hold` s.
fn note(def: &CompiledInstrument, midi: f64, v: f64, hold: f64) -> Vec<f64> {
    let out = render(
        Instrument::Rhodes,
        def,
        &[Played::new(midi, v, 0.05, hold)],
        RATE,
        true,
    );
    out.chunks(2)
        .skip((0.05 * RATE) as usize)
        .map(|c| 0.5 * f64::from(c[0] + c[1]))
        .collect()
}
/// A partial's level (dB) at `t` s: complex demodulation over a Hann
/// window of `win` s.
fn partial(x: &[f64], f: f64, t: f64, win: f64) -> f64 {
    let n = (win * RATE) as usize;
    let a = ((t * RATE) as usize).saturating_sub(n / 2);
    let (mut re, mut im, mut ws) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let s = x.get(a + i).copied().unwrap_or(0.0) * w;
        let ph = TAU * f * (a + i) as f64 / RATE;
        re += s * ph.cos();
        im -= s * ph.sin();
        ws += w;
    }
    20.0 * (2.0 * (re * re + im * im).sqrt() / ws + 1e-12).log10()
}
fn rms_db(x: &[f64], a: f64, b: f64) -> f64 {
    let s = &x[(a * RATE) as usize..(b * RATE) as usize];
    10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64 + 1e-20).log10()
}

/// The bark grows with the strike. The Rhodes's second harmonic rises
/// 26.8 dB against its fundamental from the softest layer to the hardest
/// (D4, 0.12-0.25 s); before the pickup was set by the measurement the
/// voice's rose 7.7 dB.
#[test]
fn the_bark_grows_with_velocity() {
    let def = ep();
    let f = hz(62.0);
    let h2 = |v: f64| {
        let x = note(&def, 62.0, v, 1.0);
        let t = 0.2;
        partial(&x, 2.0 * f, t, 0.04) - partial(&x, f, t, 0.04)
    };
    let (soft, loud) = (h2(0.19), h2(0.94));
    assert!(loud - soft > 18.0, "h2 re h1: soft {soft:.1}, loud {loud:.1}");
}

/// The third harmonic is not nulled. The pickup had sat where its curve
/// makes no third harmonic (offset 1 at the resting pad): D4 h3 read -54 dB
/// re h1 at the keyboard's velocity. How much bark the rest has is the
/// owner's voicing ("smooth at rest", instrument-lab's suite_keys: mf h2
/// under -16 dB); here only the null: h3 within 35 dB of h1 at 0.7, and
/// within 15 dB on a hard strike.
#[test]
fn the_third_harmonic_sounds_at_rest() {
    let f = hz(62.0);
    let h3 = |v: f64| {
        let x = note(&ep(), 62.0, v, 1.0);
        partial(&x, 3.0 * f, 0.3, 0.04) - partial(&x, f, 0.3, 0.04)
    };
    let (rest, hard) = (h3(0.7), h3(1.0));
    assert!(rest > -35.0, "h3 re h1 at 0.7: {rest:.1}");
    assert!(hard > -15.0, "h3 re h1 at 1.0: {hard:.1}");
}

/// One tine, one decay: a Rhodes tine's fundamental falls as one
/// exponential (residual 0.0 dB on the measured notes), at 27.3 f0 / Q dB/s:
/// D4's Q is 1156 on Shear's 1974 Mark I (UCSB 2011, Table 5.1), 6.9 dB/s;
/// each key's rate is scattered +-16 % as adjacent keys' Q are. The voice's
/// stacked envelopes and its unison "tonebar" swung 1.9 dB.
#[test]
fn a_soft_note_decays_at_one_rate_without_beating() {
    let x = note(&ep(), 62.0, 0.35, 4.0);
    let f = hz(62.0);
    let ts: Vec<f64> = (0..28).map(|i| 0.3 + 0.1 * f64::from(i)).collect();
    let ls: Vec<f64> = ts.iter().map(|&t| partial(&x, f, t, 0.05)).collect();
    let n = ts.len() as f64;
    let (mt, ml) = (ts.iter().sum::<f64>() / n, ls.iter().sum::<f64>() / n);
    let slope = ts.iter().zip(&ls).map(|(t, l)| (t - mt) * (l - ml)).sum::<f64>()
        / ts.iter().map(|t| (t - mt).powi(2)).sum::<f64>();
    let resid = (ts
        .iter()
        .zip(&ls)
        .map(|(t, l)| (l - ml - slope * (t - mt)).powi(2))
        .sum::<f64>()
        / n)
        .sqrt();
    assert!((-8.5..=-4.8).contains(&slope), "slope {slope:.2} dB/s");
    assert!(resid < 0.5, "residual {resid:.2} dB");
}

/// The coil's voltage at the strike has no click: a bass note's energy
/// above 10 kHz in its first 30 ms. An exponential rise of the tine from
/// -80 dB made the EMF jump (-42 dB re the whole); the Rhodes's B1 -71.
#[test]
fn the_strike_does_not_click() {
    let x = note(&ep(), 35.0, 0.7, 1.0);
    // A 4-pole highpass at 10 kHz, as two biquads.
    let mut y = x[..(0.03 * RATE) as usize].to_vec();
    for _ in 0..2 {
        let w = TAU * 10000.0 / RATE;
        let alpha = w.sin() / (2.0 * 0.7071);
        let c = w.cos();
        let (b0, b1, b2) = ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0);
        let (a0, a1, a2) = (1.0 + alpha, -2.0 * c, 1.0 - alpha);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in y.iter_mut() {
            let o = (b0 * *v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2) / a0;
            x2 = x1;
            x1 = *v;
            y2 = y1;
            y1 = o;
            *v = o;
        }
    }
    let high = 10.0 * (y.iter().map(|v| v * v).sum::<f64>() / y.len() as f64).log10();
    let all = rms_db(&x, 0.0, 0.03);
    assert!(high - all < -55.0, "above 10 kHz {:.1} dB re all", high - all);
}

/// The damper stops the tine, not the speaker: 20 ms after the key up the
/// bark (h2) has fallen further than the fundamental. A fade after the
/// pickup takes every partial down together. Read with the Pedal at 0, the
/// felt landing fully (at rest it is a little raised and grazes).
#[test]
fn the_key_up_darkens_as_it_fades() {
    let damped = with("/macros/3/default", serde_json::json!(0.0));
    let x = note(&damped, 62.0, 0.9, 1.0);
    let f = hz(62.0);
    let drop = |k: f64| partial(&x, k * f, 1.025, 0.012) - partial(&x, k * f, 0.985, 0.012);
    let (h1, h2) = (drop(1.0), drop(2.0));
    assert!(h2 < h1 - 4.0, "h1 {h1:.1}, h2 {h2:.1} dB");
}

/// Even across the keyboard at the laptop's velocity: the first 300 ms
/// within 2.5 dB of the middle from F1 to G6.
#[test]
fn notes_are_even_from_key_to_key() {
    let def = ep();
    let mid = rms_db(&note(&def, 62.0, 0.7, 0.4), 0.0, 0.3);
    for k in [29.0, 35.0, 40.0, 45.0, 50.0, 55.0, 67.0, 71.0, 76.0, 81.0, 86.0, 91.0] {
        let l = rms_db(&note(&def, k, 0.7, 0.4), 0.0, 0.3);
        assert!((l - mid).abs() < 2.5, "key {k}: {:.1} dB re D4", l - mid);
    }
}

/// Mellow to bite does what it says over its whole travel: each step of
/// the pad's x raises the bark, about 10 dB from end to end (the old
/// pickup offset swept through the curve's nulls: the axis moved the
/// centroid 8 %).
#[test]
fn mellow_to_bite_raises_the_bark_over_its_whole_travel() {
    let f = hz(57.0);
    let mut last = f64::NEG_INFINITY;
    let mut first = 0.0;
    for i in 0..=5 {
        let x = 0.2 * f64::from(i);
        let def = with("/macros/0/default", Value::from(x));
        let s = note(&def, 57.0, 0.7, 1.0);
        let bark = (2..=5)
            .map(|k| 10f64.powf(partial(&s, f64::from(k) * f, 0.3, 0.04) / 10.0))
            .sum::<f64>();
        let bark = 10.0 * bark.log10() - partial(&s, f, 0.3, 0.04);
        assert!(bark > last + 0.5, "pad_x {x}: {bark:.1} after {last:.1}");
        if i == 0 {
            first = bark;
        }
        last = bark;
    }
    assert!(last - first > 10.0, "{first:.1} to {last:.1}");
}

/// One note at 0.7, held 1 s and let go, the voice alone on the engine with
/// the Pedal at `k2`, cleaned as the app cleans it: when it reports its own
/// end, else 60 s after the key up. Returns the 10 ms RMS levels (dB of the
/// loudest window) from the key up, and when the voice ended itself
/// (seconds after the key up).
fn released(midi: f64, k2: f64) -> (Vec<f64>, Option<f64>) {
    use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
    let def = ep();
    let mut controls = def.default_controls();
    def.set_macro(&mut controls, "k2", k2).unwrap();
    let mut engine = InstrumentEngine::<16>::new(RATE).unwrap();
    let noise = common::host::uniforms(def.noise_frames(RATE));
    def.prepare(&mut engine, &noise).unwrap();
    let id = VoiceId(1);
    let params = VoiceParams {
        midi,
        velocity: 0.7,
        start_time: 0.01,
        // The app's default release setting (400 ms).
        release: 0.4,
        ..VoiceParams::default()
    };
    def.start(&mut engine, id, params, &controls, common::on(&def))
        .unwrap();
    let up = 1.01;
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    let (mut x, mut released, mut ended) = (Vec::new(), false, None);
    while engine.current_time() < up + 60.0 {
        let now = engine.current_time();
        if !released && up < now + 128.0 / RATE {
            engine
                .command(Command::Release { id, at: Some(up) })
                .unwrap();
            released = true;
        }
        engine.process(&mut left, &mut right).unwrap();
        x.extend(left.iter().zip(&right).map(|(l, r)| 0.5 * f64::from(l + r)));
        if engine.state(id).is_some_and(|s| s.source_ended) {
            ended = Some(engine.current_time() - up);
            break;
        }
    }
    let win = (0.01 * RATE) as usize;
    let db: Vec<f64> = x
        .chunks(win)
        .map(|c| 10.0 * (c.iter().map(|v| v * v).sum::<f64>() / c.len() as f64 + 1e-30).log10())
        .collect();
    let peak = db.iter().cloned().fold(f64::MIN, f64::max);
    let from = (up * 100.0) as usize;
    (db[from..].iter().map(|d| d - peak).collect(), ended)
}

/// The Pedal never ends a note with a step (the owner: "a harsh cut off
/// ... more sustained with a harder cut off at around the same length of
/// time"). Released with the felt raised, the tine rings at its own decay
/// down to -70 dB of its strike, fades out from there and reports its own
/// end, far under -90 dB, for the host to clean; no 10 ms window falls more
/// than 6 dB below the one before while it is still above -70 dB. Before,
/// the voice never reported its end: the host's release timer (the key
/// up's fade, about 0.55 s) cut the ringing tine at -29 dB.
#[test]
fn a_released_note_rings_out_under_the_pedal_without_a_step() {
    for k2 in [0.5, 1.0] {
        let (db, ended) = released(62.0, k2);
        let ended = ended.unwrap_or_else(|| panic!("Pedal {k2}: the voice never ended itself"));
        // The last 10 ms before it ended, and 120 ms before (where its
        // closing fade begins).
        let n = db.len();
        let (before, at_end) = (db[n - 13], db[n - 2]);
        for (i, w) in db.windows(2).enumerate() {
            if w[0] > -70.0 {
                assert!(
                    w[0] - w[1] < 6.0,
                    "Pedal {k2}: a step of {:.1} dB at {:.2} s ({:.1} -> {:.1})",
                    w[0] - w[1],
                    0.01 * (i + 1) as f64,
                    w[0],
                    w[1]
                );
            }
        }
        // It rang: a second after the key up it is still above -40 dB.
        assert!(db[100] > -40.0, "Pedal {k2}: {:.1} dB 1 s after the key up", db[100]);
        assert!(before < -70.0, "Pedal {k2}: {before:.1} dB 120 ms before its end");
        assert!(at_end < -90.0, "Pedal {k2}: ended at {at_end:.1} dB");
        assert!(ended < 30.0, "Pedal {k2}: ended {ended:.1} s after the key up");
        eprintln!(
            "Pedal {k2}: 1 s after the key up {:.1} dB; ended after {ended:.2} s; {before:.1} dB 120 ms before, {at_end:.1} dB at the end",
            db[100]
        );
    }
    // At 0 the felt lands: the key up's quick damped fade, no step either.
    let (db, _) = released(62.0, 0.0);
    for w in db.windows(2).take_while(|w| w[0] > -70.0) {
        assert!(w[0] - w[1] < 6.0, "Pedal 0: {:.1} -> {:.1}", w[0], w[1]);
    }
    assert!(db[50] < -60.0, "Pedal 0: {:.1} dB 0.5 s after the key up", db[50]);
}

