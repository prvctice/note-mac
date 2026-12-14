//! The key up, rendered and measured (M5, `docs/piano/M5.md`): short
//! phrases with key ups in them, the release scorecard (what the voice's
//! dampers do on the real tables, against the laws they were baked from),
//! and the listening set that compares the modelled dampers with the plain
//! one. Offline and silent.
use super::damper;
use crate::piano_study::study::{parallel, threads};
use crate::piano_study::{note_name, register, Signal};
use note_dsp::resonator_piano::{Damper, Tables, Voice};
use serde_json::json;
use std::fmt::Write as _;
use std::path::Path;

/// One note of a phrase: key, velocity (0-1), and when it goes down and
/// comes up, seconds from the phrase's start.
#[derive(Clone, Copy, Debug)]
pub struct Strike {
    pub midi: u8,
    pub velocity: f64,
    pub on: f64,
    pub off: f64,
}

/// How a key up is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyUp {
    /// `Voice::release` on tables with dampers (M5).
    Modelled,
    /// The plain damper (tables without dampers): every mode damped to the
    /// key's fundamental T60 under its damper, the same curve the laws
    /// anchor to; keys above the dampers never damped.
    Plain,
}

/// The tables without their dampers.
pub fn without_dampers(tables: &Tables) -> Tables {
    let keys = tables
        .keys()
        .iter()
        .map(|k| {
            let mut k = k.clone();
            k.damper = Damper::default();
            k
        })
        .collect();
    Tables::new(tables.reference_velocity(), keys).expect("the same tables, less")
}

const BLOCK: usize = 128;

/// Render `strikes` for `seconds` at `rate`, both channels. Each strike
/// has a voice of its own (a restruck key's earlier voice rings on under
/// its damper, as the string's motion adds), started and released on its
/// sample.
pub fn render_phrase(
    tables: &Tables,
    strikes: &[Strike],
    seconds: f64,
    rate: f64,
    key_up: KeyUp,
) -> Signal {
    let len = (seconds * rate) as usize;
    let mut left = vec![0.0f32; len];
    let mut right = vec![0.0f32; len];
    for s in strikes {
        let mut voice = Voice::new(rate as f32).expect("rate");
        let on = (s.on * rate).round() as usize;
        let off = (s.off * rate).round() as usize;
        if on >= len || !voice.start(tables, s.midi, s.velocity as f32) {
            continue;
        }
        let mut at = on;
        let mut released = false;
        while at < len {
            let end = if !released && off > at {
                (at + BLOCK).min(off).min(len)
            } else {
                (at + BLOCK).min(len)
            };
            if !released && at >= off {
                released = true;
                match key_up {
                    KeyUp::Modelled => voice.release(1.0),
                    KeyUp::Plain => {
                        if s.midi < damper::UNDAMPED_FROM {
                            voice.release(damper::fundamental_t60(s.midi) as f32);
                        }
                    }
                }
                continue;
            }
            voice.render_add_stereo(&mut left[at..end], &mut right[at..end]);
            at = end;
            if !voice.is_active() {
                break;
            }
        }
    }
    Signal {
        rate,
        left: left.iter().map(|&v| f64::from(v)).collect(),
        right: right.iter().map(|&v| f64::from(v)).collect(),
    }
}

fn write_wav(path: &Path, sig: &Signal) -> Result<(), String> {
    let l: Vec<f32> = sig.left.iter().map(|&v| v as f32).collect();
    let r: Vec<f32> = sig.right.iter().map(|&v| v as f32).collect();
    std::fs::write(path, crate::wav::encode_f32(sig.rate as u32, &l, &r)).map_err(|e| e.to_string())
}

/// A phrase of the listening set.
pub struct Phrase {
    pub id: &'static str,
    pub label: &'static str,
    pub register: &'static str,
    pub dynamic: &'static str,
    pub strikes: Vec<Strike>,
}

fn notes(keys: &[u8], v: f64, start: f64, step: f64, hold: f64) -> Vec<Strike> {
    keys.iter()
        .enumerate()
        .map(|(i, &midi)| Strike {
            midi,
            velocity: v,
            on: start + step * i as f64,
            off: start + step * i as f64 + hold,
        })
        .collect()
}

fn chord(keys: &[u8], v: f64, on: f64, off: f64) -> Vec<Strike> {
    keys.iter()
        .enumerate()
        // A hand's spread: a few milliseconds between the fingers.
        .map(|(i, &midi)| Strike {
            midi,
            velocity: v * (1.0 - 0.04 * i as f64),
            on: on + 0.004 * i as f64,
            off: off + 0.006 * i as f64,
        })
        .collect()
}

/// The listening set's phrases: staccato and legato lines, repeated notes,
/// chords and single held notes, in every register at every dynamic. MIDI
/// 60 is C4; F#6 (90) and up have no dampers.
pub fn phrases() -> Vec<Phrase> {
    let (soft, medium, loud) = (0.35, 0.6, 0.85);
    let mut out = vec![
        Phrase {
            id: "bass-staccato-soft",
            label: "C2 to C3 and back, staccato",
            register: "bass",
            dynamic: "soft",
            strikes: notes(&[36, 40, 43, 48, 43, 40, 36], soft, 0.1, 0.4, 0.13),
        },
        Phrase {
            id: "bass-staccato-loud",
            label: "D1 A1 D2, staccato",
            register: "bass",
            dynamic: "loud",
            strikes: notes(&[26, 33, 38, 33, 26], loud, 0.1, 0.5, 0.15),
        },
        Phrase {
            id: "bass-legato-medium",
            label: "G2 down to A1, legato, the last held",
            register: "bass",
            dynamic: "medium",
            strikes: {
                let mut s = notes(&[43, 41, 40, 38, 36, 35], medium, 0.1, 0.5, 0.53);
                s.push(Strike {
                    midi: 33,
                    velocity: medium,
                    on: 3.1,
                    off: 4.3,
                });
                s
            },
        },
        Phrase {
            id: "bass-repeat-medium",
            label: "F#1 repeated",
            register: "bass",
            dynamic: "medium",
            strikes: notes(&[30; 6], medium, 0.1, 0.5, 0.33),
        },
        Phrase {
            id: "bass-held-loud",
            label: "A0 held, then C1 held",
            register: "bass",
            dynamic: "loud",
            strikes: vec![
                Strike {
                    midi: 21,
                    velocity: loud,
                    on: 0.1,
                    off: 1.6,
                },
                Strike {
                    midi: 24,
                    velocity: loud,
                    on: 2.6,
                    off: 3.6,
                },
            ],
        },
        Phrase {
            id: "bass-chord-soft",
            label: "C2-G2-C3 chord held, then staccato",
            register: "bass",
            dynamic: "soft",
            strikes: {
                let mut s = chord(&[36, 43, 48], soft, 0.1, 1.3);
                s.extend(chord(&[36, 43, 48], soft, 2.3, 2.45));
                s
            },
        },
        Phrase {
            id: "middle-staccato-medium",
            label: "C4 scale up, staccato",
            register: "middle",
            dynamic: "medium",
            strikes: notes(&[60, 62, 64, 65, 67, 69, 71, 72], medium, 0.1, 0.25, 0.1),
        },
        Phrase {
            id: "middle-legato-soft",
            label: "E4 D4 C4 D4 E4 E4 E4, legato",
            register: "middle",
            dynamic: "soft",
            strikes: {
                let keys = [64u8, 62, 60, 62, 64, 64, 64];
                let mut s = Vec::new();
                for (i, &k) in keys.iter().enumerate() {
                    let on = 0.1 + 0.45 * i as f64;
                    // Legato, but a repeated key must come up to go down.
                    let off = if keys.get(i + 1) == Some(&k) {
                        on + 0.38
                    } else {
                        on + 0.48
                    };
                    let off = if i + 1 == keys.len() { on + 0.9 } else { off };
                    s.push(Strike {
                        midi: k,
                        velocity: soft,
                        on,
                        off,
                    });
                }
                s
            },
        },
        Phrase {
            id: "middle-repeat-loud",
            label: "G4 repeated fast",
            register: "middle",
            dynamic: "loud",
            strikes: notes(&[67; 8], loud, 0.1, 0.23, 0.15),
        },
        Phrase {
            id: "middle-chords-medium",
            label: "C major chord held, F staccato, G held",
            register: "middle",
            dynamic: "medium",
            strikes: {
                let mut s = chord(&[60, 64, 67], medium, 0.1, 1.1);
                s.extend(chord(&[53, 57, 60], medium, 1.6, 1.75));
                s.extend(chord(&[55, 59, 62], medium, 2.3, 3.1));
                s
            },
        },
        Phrase {
            id: "middle-mixed-loud",
            label: "A3 arpeggio, staccato up, legato down",
            register: "middle",
            dynamic: "loud",
            strikes: {
                let mut s = notes(&[57, 60, 64, 69], loud, 0.1, 0.3, 0.12);
                s.extend(notes(&[64, 60, 57], loud, 1.4, 0.4, 0.43));
                s.last_mut().unwrap().off = 3.2;
                s
            },
        },
        Phrase {
            id: "middle-held-soft",
            label: "C4 held, then E3 held",
            register: "middle",
            dynamic: "soft",
            strikes: vec![
                Strike {
                    midi: 60,
                    velocity: soft,
                    on: 0.1,
                    off: 1.4,
                },
                Strike {
                    midi: 52,
                    velocity: soft,
                    on: 2.3,
                    off: 3.3,
                },
            ],
        },
        Phrase {
            id: "treble-staccato-medium",
            label: "C6 scale up to C7, staccato (G6 up has no dampers)",
            register: "treble",
            dynamic: "medium",
            strikes: notes(&[84, 86, 88, 89, 91, 93, 95, 96], medium, 0.1, 0.25, 0.1),
        },
        Phrase {
            id: "treble-legato-soft",
            label: "E5 G5 C6 G5 E5, legato",
            register: "treble",
            dynamic: "soft",
            strikes: {
                let mut s = notes(&[76, 79, 84, 79, 76], soft, 0.1, 0.45, 0.48);
                s.last_mut().unwrap().off = 2.8;
                s
            },
        },
        Phrase {
            id: "treble-repeat-loud",
            label: "E6 repeated, then A6 (no damper) repeated",
            register: "treble",
            dynamic: "loud",
            strikes: {
                let mut s = notes(&[88; 6], loud, 0.1, 0.22, 0.12);
                s.extend(notes(&[93; 6], loud, 1.6, 0.22, 0.12));
                s
            },
        },
        Phrase {
            id: "treble-chords-medium",
            label: "C6 chord held, D6 chord staccato",
            register: "treble",
            dynamic: "medium",
            strikes: {
                let mut s = chord(&[84, 88, 91], medium, 0.1, 1.0);
                s.extend(chord(&[86, 89, 93], medium, 1.6, 1.72));
                s
            },
        },
    ];
    for p in &mut out {
        p.strikes.sort_by(|a, b| a.on.total_cmp(&b.on));
    }
    out
}

/// A phrase's length: its last key up plus 2.5 s, at least 4 s.
pub fn phrase_seconds(p: &Phrase) -> f64 {
    let last = p.strikes.iter().map(|s| s.off).fold(0.0, f64::max);
    (last + 2.5).max(4.0)
}

/// Write the listening set: each phrase with the modelled dampers and with
/// the plain one, the same gain on both (each pair's modelled render at
/// about -20 dBFS RMS, neither clipping), and `manifest.js` for
/// `tools/piano-listen/index.html` in its preference mode: "engine" is the
/// modelled dampers, "recording" the plain damper (there is no recording
/// of a key up to compare with).
pub fn listening_set(tables: &Tables, out: &Path) -> Result<usize, String> {
    let audio = out.join("audio");
    std::fs::create_dir_all(&audio).map_err(|e| e.to_string())?;
    let plain_tables = without_dampers(tables);
    let rate = 48000.0;
    let list = phrases();
    let items = parallel(&list, threads(), |p| -> Result<serde_json::Value, String> {
        let seconds = phrase_seconds(p);
        let a = render_phrase(tables, &p.strikes, seconds, rate, KeyUp::Modelled);
        let b = render_phrase(&plain_tables, &p.strikes, seconds, rate, KeyUp::Plain);
        let rms = (a.power(0, a.len())).sqrt();
        let mut gain = 0.1 / rms.max(1e-12);
        let peak = a
            .left
            .iter()
            .chain(&a.right)
            .chain(&b.left)
            .chain(&b.right)
            .fold(0.0f64, |m, v| m.max(v.abs()));
        if peak * gain > 0.98 {
            gain = 0.98 / peak;
        }
        let fade = |s: Signal| -> Signal {
            let mut s = s.scaled(gain);
            let n = s.len();
            let f = (0.3 * rate) as usize;
            for i in 0..f.min(n) {
                let g = i as f64 / f as f64;
                s.left[n - 1 - i] *= g;
                s.right[n - 1 - i] *= g;
            }
            s
        };
        write_wav(&audio.join(format!("{}-modelled.wav", p.id)), &fade(a))?;
        write_wav(&audio.join(format!("{}-plain.wav", p.id)), &fade(b))?;
        Ok(json!({
            "id": p.id, "key": p.label, "register": p.register, "dynamic": p.dynamic,
            "recording": format!("audio/{}-plain.wav", p.id),
            "engine": format!("audio/{}-modelled.wav", p.id),
            "seconds": crate::piano_study::r(seconds, 2),
        }))
    });
    let items: Vec<serde_json::Value> = items.into_iter().collect::<Result<_, _>>()?;
    let lengths: Vec<f64> = list.iter().map(phrase_seconds).collect();
    let (short, long) = lengths
        .iter()
        .fold((f64::INFINITY, 0.0f64), |(a, b), &x| (a.min(x), b.max(x)));
    let manifest = json!({
        "format": "note.piano-listen/1",
        "kind": "prefer",
        "question": "Which one sounds more like a real piano when the notes end?",
        "intro": "Each trial plays the same short phrase twice: once with one way of ending notes, once with another. Everything up to each key coming up is identical. The order is random. Listen to both, as often as you like, and pick the one that sounds more like a real grand piano as its notes stop. There is no recording to compare with here; your ear is the judge.",
        "pick": "sounds more real",
        "engine_label": "modelled dampers (M5)",
        "recording_label": "plain damper",
        "seconds": format!("{short:.1}-{long:.1}"),
        "items": items,
    });
    std::fs::write(
        out.join("manifest.js"),
        format!(
            "window.PIANO_LISTEN = {};\n",
            serde_json::to_string_pretty(&manifest).unwrap()
        ),
    )
    .map_err(|e| e.to_string())?;
    Ok(items.len())
}

/// A partial's amplitude in the mid channel over a Hann window of `n`
/// samples from `from`: one bin of the DFT at `hz`.
fn bin(sig: &[f64], rate: f64, from: usize, n: usize, hz: f64) -> f64 {
    let (mut re, mut im, mut wsum) = (0.0, 0.0, 0.0);
    let w0 = std::f64::consts::TAU * hz / rate;
    for i in 0..n {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * (i as f64 + 0.5) / n as f64).cos();
        let x = sig[from + i] * w;
        re += x * (w0 * i as f64).cos();
        im -= x * (w0 * i as f64).sin();
        wsum += w;
    }
    2.0 * (re * re + im * im).sqrt() / wsum
}

/// The slope (dB/s) of a partial's level from `t0` to `t1` seconds,
/// least squares over windows every 5 ms, stopping where it falls 50 dB
/// under its first window or into the floor.
fn slope(mid: &[f64], rate: f64, hz: f64, t0: f64, t1: f64) -> Option<f64> {
    let n = ((0.04 * rate) as usize).max((8.0 * rate / hz) as usize);
    let hop = (0.005 * rate) as usize;
    let mut pts = Vec::new();
    let mut at = (t0 * rate) as usize;
    let end = ((t1 * rate) as usize).min(mid.len().saturating_sub(n));
    let mut first = None;
    while at < end {
        let db = 20.0 * bin(mid, rate, at, n, hz).max(1e-30).log10();
        let f = *first.get_or_insert(db);
        if db < f - 50.0 || db < -160.0 {
            break;
        }
        pts.push(((at + n / 2) as f64 / rate, db));
        at += hop;
    }
    if pts.len() < 4 {
        return None;
    }
    let m = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |(a, b), p| (a + p.0, b + p.1));
    let (mx, my) = (sx / m, sy / m);
    let (num, den) = pts.iter().fold((0.0, 0.0), |(a, b), p| {
        (a + (p.0 - mx) * (p.1 - my), b + (p.0 - mx) * (p.0 - mx))
    });
    Some(num / den)
}

/// The release scorecard: on each listed key, a note at 0.6 held 1 s and
/// released, measured against the laws its damper was baked from.
pub fn scorecard(tables: &Tables, keys: &[u8]) -> String {
    let rate = 48000.0;
    let hold = 1.0;
    let plain_tables = without_dampers(tables);
    let rows = parallel(keys, threads(), |&midi| -> Option<String> {
        let key = tables.key(midi)?;
        let d = &key.damper;
        let strike = [Strike {
            midi,
            velocity: 0.6,
            on: 0.0,
            off: hold,
        }];
        let held = render_phrase(
            tables,
            &[Strike {
                off: 9.0,
                ..strike[0]
            }],
            2.5,
            rate,
            KeyUp::Modelled,
        );
        let up = render_phrase(tables, &strike, 2.5, rate, KeyUp::Modelled);
        let plain = render_phrase(&plain_tables, &strike, 2.5, rate, KeyUp::Plain);
        let mid = |s: &Signal| -> Vec<f64> {
            s.left
                .iter()
                .zip(&s.right)
                .map(|(l, r)| 0.5 * (l + r))
                .collect()
        };
        let (h, u, p) = (mid(&held), mid(&up), mid(&plain));
        // Each partial: the damped T60 the render shows (its free rate
        // from the held note over the same span taken out) against the
        // law's.
        let landed = hold + f64::from(d.delay_seconds + d.landing_seconds) + 0.01;
        let mut cells = Vec::new();
        let mut errs = Vec::new();
        for n in [1usize, 2, 4, 8] {
            let Some(part) = key.partials.get(n - 1) else {
                cells.push("-".to_owned());
                continue;
            };
            let hz = f64::from(part.hz);
            if !d.damped {
                cells.push("free".to_owned());
                continue;
            }
            let law = f64::from(d.partials[n - 1]);
            let span = (6.0 * 3.0 * std::f64::consts::LN_10 / law).clamp(0.1, 0.8);
            match (
                slope(&u, rate, hz, landed, landed + span),
                slope(&h, rate, hz, landed, landed + span),
            ) {
                (Some(su), Some(sh)) => {
                    // dB/s to an amplitude rate.
                    let felt = -(su - sh) * std::f64::consts::LN_10 / 20.0;
                    let t_law = 3.0 * std::f64::consts::LN_10 / law;
                    let t_got = 3.0 * std::f64::consts::LN_10 / felt.max(1e-6);
                    if t_got > 3.0 * t_law {
                        // Gone within the window: what the bin reads is
                        // the thump and the other sources there.
                        cells.push("masked".to_owned());
                    } else {
                        errs.push((t_got / t_law).ln().abs());
                        cells.push(format!("{t_got:.3} / {t_law:.3}"));
                    }
                }
                _ => cells.push("floor".to_owned()),
            }
        }
        // The fall 250-350 ms after the key up against the 50 ms before it.
        let pow = |x: &[f64], a: f64, b: f64| {
            let (a, b) = ((a * rate) as usize, (b * rate) as usize);
            x[a..b].iter().map(|v| v * v).sum::<f64>() / (b - a) as f64
        };
        let fall = |x: &[f64]| {
            10.0 * (pow(x, hold + 0.25, hold + 0.35) / pow(x, hold - 0.05, hold))
                .max(1e-30)
                .log10()
        };
        // The thump and the buzz: what each adds to the modelled key up
        // over the same tables without it, peak against the note's peak
        // (its first 0.5 s, the knock included).
        let without = |buzz: bool, thump: bool| -> Option<Vec<f64>> {
            let mut k = key.clone();
            if !buzz {
                k.damper.buzz = 0.0;
            }
            if !thump {
                k.damper.thump_pulse_seconds = 0.0;
            }
            let t = Tables::new(tables.reference_velocity(), vec![k]).ok()?;
            Some(mid(&render_phrase(&t, &strike, 2.5, rate, KeyUp::Modelled)))
        };
        let peak = |x: &[f64]| x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let note = peak(&h[..(0.5 * rate) as usize]);
        let from = (hold * rate) as usize;
        let added = |other: &[f64]| -> String {
            let extra: Vec<f64> = u[from..]
                .iter()
                .zip(&other[from..])
                .map(|(a, b)| a - b)
                .collect();
            let p = peak(&extra);
            if p == 0.0 {
                "-".to_owned()
            } else {
                format!("{:.1}", 20.0 * (p / note).log10())
            }
        };
        let thump = added(&without(true, false)?);
        let buzz = added(&without(false, true)?);
        let err = if errs.is_empty() {
            "-".to_owned()
        } else {
            format!(
                "{:.0} %",
                100.0 * ((errs.iter().sum::<f64>() / errs.len() as f64).exp() - 1.0)
            )
        };
        Some(format!(
            "| {} | {} | {} | {} | {} | {} | {} | {:.1} | {:.1} | {} | {} |",
            note_name(midi),
            register(midi),
            cells[0],
            cells[1],
            cells[2],
            cells[3],
            err,
            fall(&u),
            fall(&p),
            thump,
            buzz
        ))
    });
    let mut out = String::from(
        "| key | register | T60 n=1, render / law (s) | n=2 | n=4 | n=8 | mean error | fall 250-350 ms (dB), modelled | plain | thump peak vs note (dB) | buzz |\n|---|---|---|---|---|---|---:|---:|---:|---:|---:|\n",
    );
    for r in rows.into_iter().flatten() {
        let _ = writeln!(out, "{r}");
    }
    out
}
