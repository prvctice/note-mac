//! The dampers (M5, `docs/piano/M5.md`): what the key up does, as laws
//! over the keyboard.
//!
//! **No answer key.** The Salamander reference used in this study had 120
//! sustained notes (layers 3, 7, 11 and 15, every minor third), without
//! release or pedal samples. The
//! laws below are physical priors with published anchors, not fits, and
//! the owner's ears judge them.
//!
//! **The felt as a dashpot.** A damper's felt presses on a short length
//! of string; a viscous contact at `x` (a share of the speaking length)
//! damps mode `n` in proportion to the mode's shape there squared,
//! `sin^2(n pi x)`, averaged over the felt's length (the felt is not a
//! point). Near the string's end that is small for the low modes and about
//! a half for the high ones, which is why a bass string's fundamental
//! lingers under its damper while its upper partials stop at once. A
//! share of the felt's grip does not follow the mode shape (`LEAK`: the
//! felt is pressed onto the string over a patch, deforms, and touches
//! both the string's polarisations), so no partial escapes it at a node.
//! Felt's losses also rise with frequency (it is viscoelastic): the rate
//! grows by `1 + f / CORNER_HZ`. No partial is damped more slowly than
//! the fundamental (a partial left ringing at a node of the felt is
//! something a technician regulates away).
//!
//! **Anchors.** The rate's scale on each key puts the fundamental's damped
//! T60 on a curve over the keyboard: 0.9 s at A0, 0.45 s at A2, 0.22 s at
//! C5, 0.15 s at F6, the stated values of the waveguide model on
//! `suite/piano-model` (its `data::damper_t60`, after Askenfelt and Jansson
//! 1990 and NOTE's earlier measured release), which pinned them within 25
//! %. The felt lands over 25 ms in the bass to 8 ms at the top damper
//! (`data::damper_landing` there: heavier bass dampers, longer wire), a
//! few milliseconds after the key up (Askenfelt's timing measurements: the
//! damper falls back on the string and brings it to rest "after some
//! bouncing"). Keys from F#6 (MIDI 90) up have no dampers, as on that
//! model and on most grands (the top octave and a half). Where the felt
//! sits (just past the strike point, which follows Hall 1987 and Chaigne
//! and Askenfelt 1994: about 1/8 of the length, nearer the end at the
//! top), the strings' speaking lengths (a 2 m grand) and the felt's length
//! along the string are estimates, said so in M5.md.
//!
//! **Buzz and thump.** While the felt lands on a wound bass string swinging
//! millimetres, it meets the string each cycle before it grips: the voice
//! clips the strings' signal at the felt's falling height and adds the
//! contact's first difference, scaled by `buzz` (A0-G#2, fading with the
//! wound strings' swing). Every key thumps when it comes up (felt, key and
//! hammer coming to rest): the key's own knock (its board modes, bands and
//! image) driven by a softer, longer pulse. Both are set by level: the
//! voice renders each key at the reference velocity, held 1 s and
//! released, and the thump's and the buzz's peaks are put at a target
//! against the note's peak (the first 0.5 s, its knock included): the
//! thump 34 dB under it on damped keys (the sampled Piano's damper landing
//! sat 28-42 dB under the note, judged by ear,
//! `docs/rust/STOCK-PIANO.md`), 46 dB on the undamped keys, which have no
//! felt to land; the buzz 34 dB under at A0 to 46 dB at G#2. A thump
//! read off the knock's own levels instead swung 50 dB from key to key
//! (each key's knock fit is its own spectrum, most of it above what the
//! thump's soft pulse reaches).
use super::fit::Role;
use note_dsp::resonator_piano::{Damper, Key};
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::fmt::Write as _;

/// The first key without a damper (F#6).
pub const UNDAMPED_FROM: u8 = 90;
/// The share of the felt's grip that does not follow the mode's shape.
pub const LEAK: f64 = 0.1;
/// Where the felt's losses have doubled against its low-frequency rate, Hz.
pub const CORNER_HZ: f64 = 2000.0;

/// Piecewise-linear through `(key, value)` anchors, flat beyond the ends.
fn linear(key: f64, anchors: &[(f64, f64)]) -> f64 {
    if key <= anchors[0].0 {
        return anchors[0].1;
    }
    for w in anchors.windows(2) {
        let ((k0, v0), (k1, v1)) = (w[0], w[1]);
        if key <= k1 {
            return v0 + (v1 - v0) * (key - k0) / (k1 - k0);
        }
    }
    anchors[anchors.len() - 1].1
}

/// [`linear`] in the logarithm of the value.
fn geometric(key: f64, anchors: &[(f64, f64)]) -> f64 {
    let logs: Vec<(f64, f64)> = anchors.iter().map(|&(k, v)| (k, v.ln())).collect();
    linear(key, &logs).exp()
}

/// The fundamental's T60 under the damper, seconds.
pub fn fundamental_t60(midi: u8) -> f64 {
    geometric(
        f64::from(midi),
        &[(21.0, 0.9), (45.0, 0.45), (72.0, 0.22), (89.0, 0.15)],
    )
}

/// How long the felt takes to land and grip, seconds.
pub fn landing(midi: u8) -> f64 {
    linear(
        f64::from(midi),
        &[(21.0, 0.025), (60.0, 0.014), (89.0, 0.008)],
    )
}

/// From the key up to the felt's contact, seconds (the heavier bass
/// dampers fall from further).
pub fn delay(midi: u8) -> f64 {
    linear(
        f64::from(midi),
        &[(21.0, 0.008), (60.0, 0.005), (89.0, 0.003)],
    )
}

/// Where the hammer strikes, a share of the speaking length.
pub fn strike_position(midi: u8) -> f64 {
    linear(
        f64::from(midi),
        &[(21.0, 0.122), (64.0, 0.12), (91.0, 0.0625), (108.0, 0.055)],
    )
}

/// Where the felt's centre sits: just past the strike point.
pub fn felt_position(midi: u8) -> f64 {
    strike_position(midi) + 0.02
}

/// The speaking length of a 2 m grand's strings, metres.
pub fn speaking_length(midi: u8) -> f64 {
    geometric(
        f64::from(midi),
        &[
            (21.0, 1.28),
            (33.0, 1.15),
            (45.0, 0.95),
            (60.0, 0.62),
            (72.0, 0.34),
            (84.0, 0.18),
            (96.0, 0.095),
            (108.0, 0.05),
        ],
    )
}

/// The felt's length along the string, metres (wedges in the bass, flat
/// felts above).
pub fn felt_length(midi: u8) -> f64 {
    linear(
        f64::from(midi),
        &[(21.0, 0.025), (60.0, 0.018), (89.0, 0.012)],
    )
}

/// How much of the felt's grip mode `n` (fractional: a partial's frequency
/// over the fundamental's) feels: the mode's shape squared over the felt,
/// plus the leak.
pub fn shape(n: f64, position: f64, width: f64) -> f64 {
    let (a, b) = (position - 0.5 * width, position + 0.5 * width);
    let mean = if n * width < 1e-9 {
        (n * PI * position).sin().powi(2)
    } else {
        0.5 - ((2.0 * PI * n * b).sin() - (2.0 * PI * n * a).sin()) / (4.0 * PI * n * (b - a))
    };
    LEAK + (1.0 - LEAK) * mean.clamp(0.0, 1.0)
}

/// The felt's damping rate (1/s) on key `midi` for a mode at `hz`, with the
/// key's fundamental at `f0`.
pub fn felt_rate(midi: u8, f0: f64, hz: f64) -> f64 {
    let x = felt_position(midi);
    let w = felt_length(midi) / speaking_length(midi);
    let at = |f: f64| shape(f / f0, x, w) * (1.0 + f / CORNER_HZ);
    let fundamental = 3.0 * std::f64::consts::LN_10 / fundamental_t60(midi);
    // No partial outlasts the fundamental: a felt that left one ringing
    // at a node would be regulated away.
    (fundamental / at(f0) * at(hz)).max(fundamental)
}

/// The landing's starting buzz gain (the calibration then sets it by
/// level): the wound bass strings, A0 to G#2.
pub fn buzz(midi: u8) -> f64 {
    if midi < 45 {
        1.0
    } else {
        0.0
    }
}

/// The peak (mid channel) of what the key up adds with the damper `with`
/// over the damper `without`, against the note's first 0.5 s, dB; `None`
/// when it adds nothing.
fn added_db(key: &Key, v_ref: f32, with: &Damper, without: &Damper) -> Option<f64> {
    use super::release::{render_phrase, KeyUp, Strike};
    use note_dsp::resonator_piano::Tables;
    let rate = 48000.0;
    let strike = [Strike {
        midi: key.midi,
        velocity: f64::from(v_ref),
        on: 0.0,
        off: 1.0,
    }];
    let render = |d: &Damper| {
        let mut k = key.clone();
        k.damper = d.clone();
        let t = Tables::new(v_ref, vec![k]).ok()?;
        let s = render_phrase(&t, &strike, 1.6, rate, KeyUp::Modelled);
        Some(
            s.left
                .iter()
                .zip(&s.right)
                .map(|(l, r)| 0.5 * (l + r))
                .collect::<Vec<f64>>(),
        )
    };
    let (a, b) = (render(with)?, render(without)?);
    let peak = |x: &[f64]| x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let note = peak(&a[..(0.5 * rate) as usize]);
    let from = rate as usize;
    let extra: Vec<f64> = a[from..]
        .iter()
        .zip(&b[from..])
        .map(|(x, y)| x - y)
        .collect();
    let p = peak(&extra);
    (p > 0.0 && note > 0.0).then(|| 20.0 * (p / note).log10())
}

/// Put the key's thump and buzz at their target levels (the voice's own
/// renders: both are linear in their gains).
pub fn calibrate(key: &Key, v_ref: f32) -> Damper {
    let mut d = key.damper.clone();
    if d.thump_pulse_seconds > 0.0 {
        let quiet = Damper {
            thump_pulse_seconds: 0.0,
            buzz: 0.0,
            ..d.clone()
        };
        let thump_only = Damper {
            buzz: 0.0,
            ..d.clone()
        };
        if let Some(db) = added_db(key, v_ref, &thump_only, &quiet) {
            d.thump_db =
                (f64::from(d.thump_db) + thump_target_db(key.midi) - db).clamp(-120.0, 40.0) as f32;
        }
    }
    if d.buzz > 0.0 {
        let quiet = Damper {
            thump_pulse_seconds: 0.0,
            buzz: 0.0,
            ..d.clone()
        };
        let buzz_only = Damper {
            thump_pulse_seconds: 0.0,
            ..d.clone()
        };
        match (
            added_db(key, v_ref, &buzz_only, &quiet),
            buzz_target_db(key.midi),
        ) {
            (Some(db), Some(target)) => {
                d.buzz =
                    (f64::from(d.buzz) * 10f64.powf((target - db) / 20.0)).clamp(0.0, 100.0) as f32;
            }
            _ => d.buzz = 0.0,
        }
    }
    d
}

/// The thump's peak against the note's at the reference velocity, dB.
pub fn thump_target_db(midi: u8) -> f64 {
    if midi >= UNDAMPED_FROM {
        -46.0
    } else {
        -34.0
    }
}

/// The buzz's peak against the note's at the reference velocity, dB
/// (`None`: no buzz).
pub fn buzz_target_db(midi: u8) -> Option<f64> {
    (midi < 45).then(|| linear(f64::from(midi), &[(21.0, -34.0), (44.0, -46.0)]))
}

/// The thump's starting offset against the strike's knock, dB (the
/// calibration then sets it by level).
pub fn thump_db(midi: u8) -> f64 {
    if midi >= UNDAMPED_FROM {
        -34.0
    } else {
        -22.0
    }
}

/// The thump's pulse, seconds: felt and cloth, softer in the bass.
pub fn thump_pulse(midi: u8) -> f64 {
    linear(f64::from(midi), &[(21.0, 0.008), (108.0, 0.004)])
}

/// The key's fundamental: its arrival's, or its first partial when that
/// sits within a semitone of the key's nominal pitch, else the nominal.
pub fn fundamental(key: &Key) -> f64 {
    if key.arrival.f0 > 0.0 {
        return f64::from(key.arrival.f0);
    }
    let nominal = 440.0 * 2f64.powf((f64::from(key.midi) - 69.0) / 12.0);
    match key.partials.first() {
        Some(p) if (f64::from(p.hz) / nominal - 1.0).abs() < 0.06 => f64::from(p.hz),
        _ => nominal,
    }
}

/// The key's damper from the laws.
pub fn bake_key(key: &Key) -> Damper {
    let midi = key.midi;
    let damped = midi < UNDAMPED_FROM;
    let f0 = fundamental(key);
    let rates = |ps: &[note_dsp::resonator_piano::Partial], ring: bool| -> Vec<f32> {
        if !damped {
            return Vec::new();
        }
        ps.iter()
            .map(|p| {
                // The body ring is the strings' energy in the bands between
                // their partials: it dies with them, no slower than the
                // fundamental.
                let hz = if ring {
                    f64::from(p.hz).max(f0)
                } else {
                    f64::from(p.hz)
                };
                felt_rate(midi, f0, hz) as f32
            })
            .collect()
    };
    Damper {
        damped,
        delay_seconds: delay(midi) as f32,
        landing_seconds: if damped { landing(midi) as f32 } else { 0.0 },
        partials: rates(&key.partials, false),
        body: rates(&key.body, true),
        buzz: if damped { buzz(midi) as f32 } else { 0.0 },
        thump_db: thump_db(midi) as f32,
        thump_pulse_seconds: if key.knock.is_empty() {
            0.0
        } else {
            thump_pulse(midi) as f32
        },
    }
}

/// Give every key its damper (`v_ref` the tables' reference velocity, for
/// the thump's and buzz's levels); returns the report and the laws as
/// JSON.
pub fn apply(keys: &mut [(Key, Role)], v_ref: f32) -> (String, Value) {
    let baked = crate::piano_study::study::parallel(
        keys,
        crate::piano_study::study::threads(),
        |(k, _)| {
            let mut k = k.clone();
            k.damper = bake_key(&k);
            calibrate(&k, v_ref)
        },
    );
    for ((k, _), d) in keys.iter_mut().zip(baked) {
        k.damper = d;
    }
    let mut report = String::from(
        "\n## Dampers (M5)\n\nLaws, not fits: the recordings have no key ups. Damped T60 (s) of partials 1, 2, 4, 8 and 16 (free losses not included), landing and delay (ms), buzz, thump.\n\n| key | f0 | T60 n=1 | n=2 | n=4 | n=8 | n=16 | landing | delay | buzz | thump dB |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for (key, _) in keys.iter() {
        if key.midi % 6 == 3 || key.midi == 21 || key.midi == 89 || key.midi == 90 {
            let f0 = fundamental(key);
            let t60 = |n: f64| {
                if key.damper.damped {
                    format!(
                        "{:.3}",
                        3.0 * std::f64::consts::LN_10 / felt_rate(key.midi, f0, n * f0)
                    )
                } else {
                    "-".to_owned()
                }
            };
            let _ = writeln!(
                report,
                "| {} | {:.1} | {} | {} | {} | {} | {} | {:.1} | {:.1} | {:.2} | {:.0} |",
                crate::piano_study::note_name(key.midi),
                f0,
                t60(1.0),
                t60(2.0),
                t60(4.0),
                t60(8.0),
                t60(16.0),
                1000.0 * f64::from(key.damper.landing_seconds),
                1000.0 * f64::from(key.damper.delay_seconds),
                key.damper.buzz,
                key.damper.thump_db,
            );
        }
    }
    let json = json!({
        "undamped_from": UNDAMPED_FROM,
        "leak": LEAK,
        "corner_hz": CORNER_HZ,
        "fundamental_t60": [[21, 0.9], [45, 0.45], [72, 0.22], [89, 0.15]],
        "landing_s": [[21, 0.025], [60, 0.014], [89, 0.008]],
        "delay_s": [[21, 0.008], [60, 0.005], [89, 0.003]],
        "felt_length_m": [[21, 0.025], [60, 0.018], [89, 0.012]],
        "felt_position": "strike position + 0.02",
                "thump_target_db": { "damped": -34.0, "undamped": -46.0 },
        "buzz_target_db": [[21, -34.0], [44, -46.0]],
        "thump_pulse_s": [[21, 0.008], [108, 0.004]],
    });
    (report, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fundamental_meets_its_anchor_and_high_partials_die_faster() {
        for (midi, t60) in [(21u8, 0.9), (45, 0.45), (72, 0.22), (89, 0.15)] {
            let f0 = 440.0 * 2f64.powf((f64::from(midi) - 69.0) / 12.0);
            let got = 3.0 * std::f64::consts::LN_10 / felt_rate(midi, f0, f0);
            assert!((got / t60 - 1.0).abs() < 1e-9, "{midi}: {got}");
            // The fourth partial and the 3 kHz region die well within the
            // fundamental's time; nothing outlasts the fundamental.
            assert!(felt_rate(midi, f0, 4.0 * f0) > 1.5 * felt_rate(midi, f0, f0));
            let mut n = 1.0;
            while n * f0 < 8000.0 {
                assert!(felt_rate(midi, f0, n * f0) >= felt_rate(midi, f0, f0) * 0.999);
                n += 1.0;
            }
        }
        // The bass's low partials linger: A0's fundamental takes over three
        // times as long as its partials around 1-3 kHz.
        let f0 = 27.5;
        assert!(felt_rate(21, f0, 2000.0) > 3.0 * felt_rate(21, f0, f0));
    }

    #[test]
    fn the_shape_is_its_mean_over_the_felt() {
        // A point felt: sin^2 plus the leak.
        let x = 0.13;
        let s = shape(3.0, x, 0.0);
        let want = LEAK + (1.0 - LEAK) * (3.0 * PI * x).sin().powi(2);
        assert!((s - want).abs() < 1e-12);
        // A wide one: the numerical mean.
        let w = 0.05;
        let mean: f64 = (0..1000)
            .map(|i| {
                let y = x - 0.5 * w + w * (f64::from(i) + 0.5) / 1000.0;
                (7.0 * PI * y).sin().powi(2)
            })
            .sum::<f64>()
            / 1000.0;
        assert!((shape(7.0, x, w) - (LEAK + (1.0 - LEAK) * mean)).abs() < 1e-5);
    }

    #[test]
    fn keys_above_the_dampers_have_none_and_still_thump() {
        assert_eq!(UNDAMPED_FROM, 90);
        assert!(thump_db(96) < thump_db(60));
        assert!(buzz(21) > 0.0 && buzz(48) == 0.0);
        assert!(thump_target_db(96) < thump_target_db(60));
        assert!(buzz_target_db(21) > buzz_target_db(44) && buzz_target_db(45).is_none());
        assert!(landing(21) > landing(89) && delay(21) > delay(89));
    }
}
