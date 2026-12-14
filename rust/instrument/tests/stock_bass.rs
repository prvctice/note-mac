//! The stock Bass (`note-bass`): a fingered string played as its partials
//! (docs/instruments/bass.md).
mod common;
use note_dsp::{Command, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{compile, CompiledInstrument};
use std::f64::consts::TAU;

const BASS: &str = include_str!("../suite/note-bass.json");
const RATE: f64 = 48000.0;

fn bass() -> CompiledInstrument {
    compile(BASS).unwrap()
}
/// Mono render of one note held `hold` s, `len` s long, at the controls.
fn note(def: &CompiledInstrument, set: &[(&str, f64)], midi: f64, hold: f64, len: f64) -> Vec<f64> {
    note_at(def, set, midi, 0.7, hold, len)
}
/// The same at a velocity.
fn note_at(
    def: &CompiledInstrument,
    set: &[(&str, f64)],
    midi: f64,
    velocity: f64,
    hold: f64,
    len: f64,
) -> Vec<f64> {
    let mut controls = def.default_controls();
    for (n, v) in set {
        def.set_macro(&mut controls, n, *v).unwrap();
    }
    let mut engine = InstrumentEngine::<4>::new(RATE).unwrap();
    def.prepare(&mut engine, &[]).unwrap();
    let p = VoiceParams {
        midi,
        velocity,
        start_time: 0.0,
        ..VoiceParams::default()
    };
    def.start(&mut engine, VoiceId(1), p, &controls, common::on(def))
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    let mut released = false;
    while (x.len() as f64) < len * RATE {
        if !released && x.len() as f64 >= hold * RATE {
            engine
                .command(Command::Release {
                    id: VoiceId(1),
                    at: None,
                })
                .unwrap();
            released = true;
        }
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    x
}
fn partial(x: &[f64], f: f64, t: f64) -> f64 {
    let n = (0.06 * RATE) as usize;
    let a = (t * RATE) as usize - n / 2;
    let (mut re, mut im) = (0.0, 0.0);
    for i in 0..n {
        let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let ph = TAU * f * (a + i) as f64 / RATE;
        re += x[a + i] * w * ph.cos();
        im += x[a + i] * w * ph.sin();
    }
    20.0 * (re.hypot(im) + 1e-12).log10()
}
/// A partial of E2 (82.4 Hz, string stiffness included).
fn hz(k: f64) -> f64 {
    82.4069 * k * (1.0 + 0.00025f64.min(0.0002) * k * k).sqrt()
}
/// How far a partial falls (dB) from the pluck (a 60 ms window at the
/// start) to 0.35 s: on flats the upper ones are at the floor within
/// 50 ms, so a slope fitted later reads the floor.
fn drop(x: &[f64], f: f64) -> f64 {
    sharp(x, f, 0.35) - sharp(x, f, 0.03)
}
/// A partial's level at `t`, wherever it is from on pitch to 80 cents
/// sharp (a plucked string starts sharp: tension modulation).
fn sharp(x: &[f64], f: f64, t: f64) -> f64 {
    (0..=16)
        .map(|c| partial(x, f * (f64::from(c) * 5.0 / 1200.0).exp2(), t))
        .fold(f64::MIN, f64::max)
}

/// The string's own loss: upper partials die first, far faster on worn
/// flats than on rounds (measured on CC0 DI recordings: two-year-old
/// rounds b1 0.8 /s, b3 4.5e-8 s; old flats lose their upper partials in
/// tens of milliseconds). What each partial loses from the pluck to
/// 0.35 s.
#[test]
fn upper_partials_die_first_and_flats_thump() {
    let def = bass();
    let flats = note(&def, &[("pad_x", 0.0)], 40.0, 2.0, 2.0);
    let rounds = note(&def, &[("pad_x", 1.0)], 40.0, 2.0, 2.0);
    for x in [&flats, &rounds] {
        let (h1, h16) = (drop(x, hz(1.0)), drop(x, hz(16.0)));
        assert!(h16 < h1 - 3.0, "h1 {h1:.1} dB, h16 {h16:.1}");
    }
    let (df, dr) = (drop(&flats, hz(9.0)), drop(&rounds, hz(9.0)));
    assert!(df < dr - 15.0, "h9: flats {df:.1} dB, rounds {dr:.1}");
}

/// The key up lifts the fretting finger: the note darkens as it stops (the
/// upper partials go first), not a fade of everything together.
#[test]
fn the_key_up_damps_the_string_from_the_top() {
    let x = note(&bass(), &[], 40.0, 0.6, 1.0);
    let drop = |k: f64| partial(&x, hz(k), 0.7) - partial(&x, hz(k), 0.6);
    assert!(
        drop(6.0) < drop(1.0) - 2.0,
        "h1 {:.1}, h6 {:.1}",
        drop(1.0),
        drop(6.0)
    );
    assert!(drop(1.0) < -1.5, "the note is damped: h1 {:.1}", drop(1.0));
}

/// Neck to bridge moves the pickup and the plucking hand toward the
/// bridge: the upper partials rise against the fundamental.
#[test]
fn neck_to_bridge_brightens() {
    let def = bass();
    let tilt = |y: f64| {
        let x = note(&def, &[("pad_y", y)], 40.0, 1.0, 1.0);
        partial(&x, hz(6.0), 0.3) - partial(&x, hz(1.0), 0.3)
    };
    assert!(
        tilt(1.0) > tilt(0.0) + 6.0,
        "{:.1} vs {:.1}",
        tilt(0.0),
        tilt(1.0)
    );
}

/// The pluck is bright at once and brighter the harder it is: a fingertip
/// about a centimetre wide (0.006-0.035 of the string, narrower as it
/// snaps off faster) leaves the corner's harmonics up past 2 kHz (on CC0
/// DI roundwounds, 0-30 ms after the strike, the 2-4 kHz octave sits
/// 20-28 dB under the note's total at f, 27-45 at p). Here the 2-4 kHz
/// octave of rounds' D2 in the first 30 ms: within 30 dB of the 125-250 Hz
/// octave at a firm pluck, and at least 6 dB up from a soft one.
#[test]
fn the_pluck_is_bright_and_brighter_when_firm() {
    let def = bass();
    let band = |x: &[f64], lo: f64| {
        let n = (0.03 * RATE) as usize;
        let mut sum = 0.0;
        let mut f = lo;
        while f < 2.0 * lo {
            let (mut re, mut im) = (0.0, 0.0);
            for i in 0..n {
                let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
                let ph = TAU * f * i as f64 / RATE;
                re += x[i] * w * ph.cos();
                im += x[i] * w * ph.sin();
            }
            sum += re * re + im * im;
            f += 1.0 / 0.03;
        }
        10.0 * sum.log10()
    };
    let at = |v: f64| {
        let x = note_at(&def, &[("pad_x", 1.0), ("pad_y", 0.0)], 38.0, v, 1.0, 1.0);
        band(&x, 2000.0) - band(&x, 125.0)
    };
    let (soft, firm) = (at(0.35), at(0.85));
    assert!(firm > -30.0, "firm: 2-4 kHz {firm:.1} dB re 125-250 Hz");
    assert!(firm > soft + 6.0, "soft {soft:.1}, firm {firm:.1}");
}

/// Soft flats are a thumb's pluck: slow to let go and dark (on CC0
/// Swagbass, p rises to 90 % in 24.5 ms against 13 at f, and its
/// 2-4 kHz octave sits 28 dB lower against the note in the first 30
/// ms); a firm pluck brings the frets in. Here, flats at D2: the soft
/// note reaches 90 % of its first-80-ms peak at least 10 ms later than
/// the firm one, and its 2-4 kHz octave is at least 20 dB lower against
/// the 125-250 Hz octave.
#[test]
fn soft_flats_are_slow_and_dark() {
    let def = bass();
    let octave = |x: &[f64], lo: f64| {
        let n = (0.03 * RATE) as usize;
        let mut sum = 0.0;
        let mut f = lo;
        while f < 2.0 * lo {
            let (mut re, mut im) = (0.0, 0.0);
            for i in 0..n {
                let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
                let ph = TAU * f * i as f64 / RATE;
                re += x[i] * w * ph.cos();
                im += x[i] * w * ph.sin();
            }
            sum += re * re + im * im;
            f += 1.0 / 0.03;
        }
        10.0 * sum.log10()
    };
    let rise = |x: &[f64]| {
        let w = (0.001 * RATE) as usize;
        let e: Vec<f64> = (0..80)
            .map(|i| x[i * w..(i + 1) * w].iter().map(|v| v * v).sum::<f64>())
            .collect();
        let peak = e.iter().cloned().fold(0.0, f64::max);
        e.iter().position(|v| *v > 0.81 * peak).unwrap_or(80) as f64
    };
    let at = |v: f64| note_at(&def, &[("pad_x", 0.0), ("pad_y", 0.0)], 38.0, v, 1.0, 1.0);
    let (soft, firm) = (at(0.35), at(0.85));
    let (rs, rf) = (rise(&soft), rise(&firm));
    assert!(rs > rf + 10.0, "rise to 90 %: soft {rs} ms, firm {rf} ms");
    let tilt = |x: &[f64]| octave(x, 2000.0) - octave(x, 125.0);
    let (ts, tf) = (tilt(&soft), tilt(&firm));
    assert!(
        ts < tf - 20.0,
        "2-4 kHz re 125-250 Hz: soft {ts:.1} dB, firm {tf:.1}"
    );
}
