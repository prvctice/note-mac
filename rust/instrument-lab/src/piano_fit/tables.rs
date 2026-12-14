//! The table file the resonator voice reads: `note.piano-tables/2`
//! (documented in `docs/piano/TABLES.md`). Version 1 files still read:
//! their modes start in sine phase and their keys have no excitation law,
//! so they play exactly as they did.
//!
//! ```text
//! { "format": "note.piano-tables/1", "name": ..., "reference_velocity": 0.5625,
//!   "source": { ... how it was fitted ... },
//!   "keys": [ { "midi": 21, "role": "fitted", "rise_s": 0.024, "velocity_curve_db": -9.1,
//!               "decay_velocity_oct": -0.4, "excitation": [slope_db, bright_db, bright_power],
//!               "partials": [ [hz, level_db, velocity_db, [detune_hz, t60_s, gain, phase], ...], ... ],
//!               "body": [ [hz, level_db, velocity_db, [0, t60_s, 1]], ... ],
//!               "knock": { "pulse_s": 0.0021, "pulse_exponent": 0.45, "slope_db": 12.0,
//!                          "modes": [ [hz, level_db, t60_s], ... ],
//!                          "noise": [ [hz, level_db, t60_s], ... ] } }, ... ] }
//! ```
//!
//! `knock` (version 2, optional, added in M3) is the attack: absent reads
//! as none, so earlier version 2 files play as they did. `image` (version
//! 2, optional, added in M4) is the spaced pair's image: absent reads as
//! mono, the same signal in both channels. `longitudinal` (version 2,
//! optional, BASS.md) is the strings' longitudinal motion. `arrival`
//! (version 2, optional, ATTACK.md), `{ "f0": hz, "b": B, "board": share }`,
//! is how the strings arrive: absent, every mode starts together.
//! `damper` (version 2, optional, M5), `{ "damped": bool, "delay_s",
//! "landing_s", "partials": [felt rate per partial, 1/s], "body": [...],
//! "buzz", "thump_db", "thump_pulse_s" }`, is what the key up does:
//! absent, the plain damper, as before.
use super::fit::Role;
#[cfg(test)]
use note_dsp::resonator_piano::{
    Arrival, BandPan, Excitation, Image, Knock, Longitudinal, LongitudinalMode, Mode,
};
use note_dsp::resonator_piano::{Damper, Key, KnockMode, Pan, Partial, PartialPan, Tables, FORMAT};
use serde_json::{json, Value};

fn r(v: f32, digits: i32) -> f64 {
    crate::piano_study::r(f64::from(v), digits)
}

/// A key's damper (M5) as JSON.
pub fn damper_json(d: &Damper) -> Value {
    let rates = |v: &[f32]| v.iter().map(|x| json!(r(*x, 3))).collect::<Vec<_>>();
    json!({
        "damped": d.damped,
        "delay_s": r(d.delay_seconds, 5),
        "landing_s": r(d.landing_seconds, 5),
        "partials": rates(&d.partials),
        "body": rates(&d.body),
        "buzz": r(d.buzz, 5),
        "thump_db": r(d.thump_db, 2),
        "thump_pulse_s": r(d.thump_pulse_seconds, 6),
    })
}

/// Write tables (with each key's role) as JSON.
pub fn to_json(name: &str, reference_velocity: f64, keys: &[(Key, Role)], source: Value) -> Value {
    let keys: Vec<Value> = keys
        .iter()
        .map(|(k, role)| {
            let list = |ps: &[Partial]| -> Vec<Value> {
                ps.iter()
                    .map(|p| {
                        let mut a = vec![
                            json!(r(p.hz, 4)),
                            json!(r(p.level_db, 2)),
                            json!(r(p.velocity_db, 2)),
                        ];
                        for m in &p.modes[..usize::from(p.mode_count)] {
                            a.push(json!([r(m.detune_hz, 4), r(m.t60, 4), r(m.gain, 5), r(m.phase, 4)]));
                        }
                        Value::Array(a)
                    })
                    .collect()
            };
            let mut out = json!({
                "midi": k.midi, "role": role.name(), "rise_s": r(k.rise_seconds, 5),
                "delay_s": r(k.string_delay_seconds, 5),
                "velocity_curve_db": r(k.velocity_curve_db, 2),
                "decay_velocity_oct": r(k.decay_velocity_oct, 3),
                "excitation": if k.excitation.has_contact() {
                    json!([r(k.excitation.slope_db, 3), r(k.excitation.bright_db, 3), r(k.excitation.bright_power, 3),
                        k.excitation.contact_s, r(k.excitation.contact_exponent, 4), r(k.excitation.rolloff, 3)])
                } else {
                    json!([r(k.excitation.slope_db, 3), r(k.excitation.bright_db, 3), r(k.excitation.bright_power, 3)])
                },
                "partials": list(&k.partials),
                "body": list(&k.body),
            });
            if !k.knock.is_empty() {
                let modes = |ms: &[KnockMode]| -> Vec<Value> {
                    ms.iter()
                        .map(|m| {
                            json!([r(m.hz, 3), r(m.level_db, 2), r(m.t60, 4), r(m.polarity, 0)])
                        })
                        .collect()
                };
                let bands = |ms: &[KnockMode]| -> Vec<Value> {
                    ms.iter()
                        .map(|m| json!([r(m.hz, 3), r(m.level_db, 2), r(m.t60, 4)]))
                        .collect()
                };
                out["knock"] = json!({
                    "pulse_s": r(k.knock.pulse_seconds, 6),
                    "pulse_exponent": r(k.knock.pulse_exponent, 4),
                    "slope_db": r(k.knock.slope_db, 3),
                    "modes": modes(&k.knock.modes),
                    "noise": bands(&k.knock.noise),
                });
                if !k.knock.law_modes.is_empty() || !k.knock.law_noise.is_empty() {
                    let law = |l: &[[f32; 2]]| -> Vec<Value> { l.iter().map(|p| json!([r(p[0], 2), r(p[1], 2)])).collect() };
                    out["knock"]["velocity_law"] = json!({"modes": law(&k.knock.law_modes), "noise": law(&k.knock.law_noise)});
                }
            }
            if !k.image.is_empty() {
                let pan = |p: &Pan| {
                    json!([
                        r(p.left_db, 2),
                        r(p.left_phase, 4),
                        r(p.right_db, 2),
                        r(p.right_phase, 4)
                    ])
                };
                let partial_pans = |ps: &[PartialPan]| -> Vec<Value> {
                    ps.iter()
                        .map(|pp| {
                            Value::Array(pp.pans[..usize::from(pp.count)].iter().map(pan).collect())
                        })
                        .collect()
                };
                let im = &k.image;
                out["image"] = json!({
                    "partials": partial_pans(&im.partials),
                    "body": partial_pans(&im.body),
                    "knock_modes": im.knock_modes.iter().map(pan).collect::<Vec<_>>(),
                    "knock_noise": im.knock_noise.iter()
                        .map(|b| json!([r(b.left_db, 2), r(b.right_db, 2), r(b.coherence, 3)]))
                        .collect::<Vec<_>>(),
                    "knock_lag_s": r(im.knock_lag_seconds, 6),
                });
            }
            if !k.longitudinal.is_empty() {
                let lg = &k.longitudinal;
                out["longitudinal"] = json!({
                    "modes": lg.modes.iter()
                        .map(|m| json!([r(m.hz, 3), r(m.level_db, 2), r(m.t60, 5)]))
                        .collect::<Vec<_>>(),
                    "spread_hz": r(lg.spread_hz, 3),
                    "left_db": r(lg.left_db, 2),
                    "right_db": r(lg.right_db, 2),
                });
            }
            if !k.arrival.is_empty() {
                let a = &k.arrival;
                out["arrival"] = json!({
                    "f0": r(a.f0, 4),
                    "b": crate::piano_study::r(f64::from(a.b), 9),
                    "board": r(a.board, 3),
                });
            }
            if !k.damper.is_empty() {
                out["damper"] = damper_json(&k.damper);
            }
            if !k.voicing.is_empty() {
                out["voicing"] = Value::Array(k.voicing.iter().map(|v| json!([r(v[0], 2), r(v[1], 2)])).collect());
            }
            if !k.strip.is_empty() {
                out["strip"] = Value::Array(
                    k.strip
                        .chunks(note_dsp::resonator_piano::STRIP_NODES)
                        .map(|c| Value::Array(c.iter().map(|g| json!(r(*g, 2))).collect()))
                        .collect(),
                );
            }
            if !k.voicing_contact.is_empty() {
                out["voicing_contact"] = Value::Array(k.voicing_contact.iter().map(|g| json!(r(*g, 3))).collect());
            }
            if !k.strip_contact.is_empty() {
                out["strip_contact"] = Value::Array(k.strip_contact.iter().map(|g| json!(r(*g, 3))).collect());
            }
            if !k.hammer.is_empty() {
                // LIVE.md pass 6: per partial, its gain at the 16 nodes.
                out["hammer"] = Value::Array(
                    k.hammer
                        .gains_db
                        .chunks(note_dsp::resonator_piano::HAMMER_NODES)
                        .map(|c| Value::Array(c.iter().map(|g| json!(r(*g, 2))).collect()))
                        .collect(),
                );
            }
            out
        })
        .collect();
    json!({
        "format": FORMAT,
        "name": name,
        "reference_velocity": reference_velocity,
        "source": source,
        "keys": keys,
    })
}

/// Read tables JSON: the validated tables and each key's role. The one
/// reader is `note_instrument::piano_tables` (the app reads the bundled
/// tables through it); the lab keeps the writer.
pub use note_instrument::piano_tables::from_json;

pub fn read(path: &std::path::Path) -> Result<(Tables, Vec<(u8, String)>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    from_json(&v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_round_trip_through_json() {
        let key = Key {
            midi: 60,
            rise_seconds: 0.015,
            string_delay_seconds: 0.004,
            velocity_curve_db: -8.5,
            decay_velocity_oct: -0.375,
            hammer: Default::default(),
            voicing: Vec::new(),
            strip: Vec::new(),
            strip_contact: Vec::new(),
            voicing_contact: Vec::new(),
            excitation: Excitation {
                slope_db: 5.5,
                bright_db: 2.25,
                bright_power: 0.75,
                ..Excitation::default()
            },
            partials: vec![Partial {
                hz: 261.9,
                level_db: -18.25,
                velocity_db: 30.5,
                modes: [
                    Mode {
                        detune_hz: 0.0,
                        t60: 3.5,
                        gain: 0.9,
                        phase: 0.0,
                    },
                    Mode {
                        detune_hz: 0.0,
                        t60: 20.0,
                        gain: 0.1,
                        phase: 1.25,
                    },
                    Mode {
                        detune_hz: 0.75,
                        t60: 20.0,
                        gain: 0.03,
                        phase: -2.5,
                    },
                ],
                mode_count: 3,
            }],
            body: vec![Partial {
                hz: 80.0,
                level_db: -60.5,
                velocity_db: 25.0,
                modes: [
                    Mode {
                        detune_hz: 0.0,
                        t60: 0.35,
                        gain: 1.0,
                        phase: 0.0,
                    },
                    Mode::default(),
                    Mode::default(),
                ],
                mode_count: 1,
            }],
            knock: Knock {
                pulse_seconds: 0.0025,
                pulse_exponent: 0.4375,
                law_modes: Vec::new(),
                law_noise: Vec::new(),
                slope_db: 12.5,
                modes: vec![KnockMode {
                    hz: 63.5,
                    level_db: -31.25,
                    t60: 0.125,
                    polarity: -1.0,
                }],
                noise: vec![KnockMode {
                    hz: 800.0,
                    level_db: -40.5,
                    t60: 0.25,
                    polarity: 1.0,
                }],
            },
            image: Image {
                partials: vec![PartialPan::all(Pan {
                    left_db: 1.5,
                    left_phase: 0.25,
                    right_db: -2.25,
                    right_phase: -0.5,
                })],
                body: Vec::new(),
                knock_modes: vec![Pan {
                    left_db: -0.75,
                    left_phase: 0.0,
                    right_db: 0.5,
                    right_phase: 0.0,
                }],
                knock_noise: vec![BandPan {
                    left_db: 0.25,
                    right_db: -0.25,
                    coherence: 0.375,
                }],
                knock_lag_seconds: -0.00125,
            },
            longitudinal: Longitudinal {
                modes: vec![LongitudinalMode {
                    hz: 1600.5,
                    level_db: 31.25,
                    t60: 0.0425,
                }],
                spread_hz: 61.5,
                left_db: 0.5,
                right_db: -0.75,
            },
            arrival: Arrival {
                f0: 261.5,
                b: 0.000375,
                board: 1.0,
            },
            damper: Damper {
                damped: true,
                delay_seconds: 0.004,
                landing_seconds: 0.0125,
                partials: vec![12.5],
                body: vec![3.25],
                buzz: 0.25,
                thump_db: -24.0,
                thump_pulse_seconds: 0.006,
            },
        };
        let v = to_json("test", 0.5625, &[(key.clone(), Role::Fitted)], json!({}));
        let (t, roles) = from_json(&v).unwrap();
        assert_eq!(t.key(60).unwrap(), &key);
        assert_eq!(roles, vec![(60, "fitted".to_owned())]);
        let mut bad = v.clone();
        bad["format"] = json!("note.piano-tables/0");
        assert!(from_json(&bad).is_err());
        // Version 1 files read, with no phase and no excitation; a version 1
        // file carrying version 2 fields is refused.
        let v1 = json!({"format": "note.piano-tables/1", "reference_velocity": 0.5625, "keys": [
            {"midi": 60, "rise_s": 0.015, "velocity_curve_db": -8.5,
             "partials": [[261.9, -18.25, 30.5, [0.0, 3.5, 0.9], [0.0, 20.0, 0.1]]]}]});
        let (t, _) = from_json(&v1).unwrap();
        let k = t.key(60).unwrap();
        assert_eq!(k.excitation, Excitation::default());
        assert_eq!(k.decay_velocity_oct, 0.0);
        assert_eq!(k.partials[0].modes[1].phase, 0.0);
        let mut mixed = v1.clone();
        mixed["keys"][0]["partials"][0][3] = json!([0.0, 3.5, 0.9, 0.5]);
        assert!(from_json(&mixed).is_err());
        let mut mixed = v1.clone();
        mixed["keys"][0]["excitation"] = json!([1.0, 0.0, 1.0]);
        assert!(from_json(&mixed).is_err());
        let mut mixed = v1.clone();
        mixed["keys"][0]["knock"] = v["keys"][0]["knock"].clone();
        assert!(from_json(&mixed).is_err());
        let mut mixed = v1.clone();
        mixed["keys"][0]["image"] = v["keys"][0]["image"].clone();
        assert!(from_json(&mixed).is_err());
        // A version 2 file without a knock (M2's) has none; without an
        // image (M3's), the key is mono.
        let mut m2 = v.clone();
        m2["keys"][0].as_object_mut().unwrap().remove("knock");
        m2["keys"][0].as_object_mut().unwrap().remove("image");
        let m2 = from_json(&m2).unwrap().0;
        assert!(m2.key(60).unwrap().knock.is_empty());
        assert!(m2.key(60).unwrap().image.is_empty());
        // Per-mode pans round-trip too.
        let mut per_mode = key.clone();
        per_mode.partials[0].mode_count = 2;
        per_mode.partials[0].modes[1] = per_mode.partials[0].modes[0];
        per_mode.partials[0].modes[2] = Mode::default();
        let mut pp = PartialPan {
            count: 2,
            ..Default::default()
        };
        pp.pans[0].left_db = 2.5;
        pp.pans[1].right_phase = -1.25;
        per_mode.image.partials = vec![pp];
        let v = to_json(
            "test",
            0.5625,
            &[(per_mode.clone(), Role::Fitted)],
            json!({}),
        );
        assert_eq!(from_json(&v).unwrap().0.key(60).unwrap(), &per_mode);
    }
}
