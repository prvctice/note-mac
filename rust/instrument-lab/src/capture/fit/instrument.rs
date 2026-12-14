//! The instrument fit: a sampled-family definition with file zones cut
//! from the recording's clean notes.
//!
//! - Each clean note becomes a zone at its measured root key and cents
//!   (the zone plays in tune: its cents are corrected at playback).
//! - Notes on one key at clearly different velocities become velocity
//!   layers (split at the midpoints of their velocities on 1..127); notes
//!   on one key at about the same velocity keep the cleanest (round robins
//!   are not played).
//! - Key ranges split at the midpoints between captured roots (ties go up,
//!   as the bank's nearest-root rule) and reach an octave past the outer
//!   roots; a key stretched more than [`STRETCH_WARNING`] semitones from
//!   its root is flagged.
//! - Each zone's level is normalized under the envelope `4 * pow(10, 2 *
//!   (v - 1))`, the analysis's own velocity law (velocity 1 is the loudest
//!   note, 0.1 is 36 dB under it: 40 dB per unit of velocity), so a note
//!   played at its captured velocity plays at its captured level.
//! - The release follows the measured decay: with the room baked in, one
//!   RT60 (a key-up fades the room with the note, so it needs that long);
//!   dry, a short damper while the environment rings on.
//! - Room: `baked` keeps the room in the samples and gives the definition
//!   an empty environment (it skips the song's room, so the room never
//!   doubles); `dry` suppresses the late reverberation in each sample
//!   ([`dereverb`]) and gives the definition the fitted environment.
use super::super::dsp::Fft;
use super::super::{notes, CaptureReport, Issue};
use super::attitude::Floor;
use super::report::{Entry, Status};
use super::{clampf, fmt};
use crate::capture::dsp::note_name;
use crate::phrase::{Controls, Note, Phrase};
use serde_json::{json, Value};

/// Semitones the outer zones reach past their roots.
pub const STRETCH: i32 = 12;
/// A key further than this from its zone's root is flagged.
pub const STRETCH_WARNING: i32 = 5;
/// Notes on one key closer than this in velocity (0-1) are one layer.
pub const LAYER_SPACING: f64 = 0.12;
/// The analysis's velocity law: 40 dB per unit of velocity (1 the loudest
/// note, 0.1 at -36 dB).
pub const DB_PER_VELOCITY: f64 = 40.0;
/// The envelope's level at velocity 1 (+12 dB, its range's top), so zone
/// trims stay within the format's -40..+24 dB.
pub const LEVEL_BOOST_DB: f64 = 12.0;
/// A zone's trim for a note captured at velocity `v`.
pub fn zone_gain_db(v: f64) -> f64 {
    DB_PER_VELOCITY * (1.0 - v) - LEVEL_BOOST_DB
}
/// The bus head's gain: the preset compressor the format requires sits
/// this far under its threshold (-14 dBFS, 12 dB knee) for a full-scale
/// note, so it never acts on the recording; the trim restores the level.
pub const HEAD_GAIN: f64 = 0.1;

/// One zone: its recording and where it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    /// The report's note index it was cut from.
    pub note: usize,
    pub file: String,
    pub root_key: u8,
    pub cents: f64,
    pub keys: (u8, u8),
    pub velocities: (u8, u8),
    pub gain_db: f64,
    /// Loop (start, end, crossfade) in seconds into the file.
    pub loop_points: Option<(f64, f64, f64)>,
    /// Captured velocity (0-1) and peak (dBFS).
    pub velocity: f64,
    pub peak_db: f64,
    /// The recording, one channel per source channel, at the source rate.
    pub audio: Vec<Vec<f32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instrument {
    pub zones: Vec<Zone>,
    /// Release seconds at the app's default release setting.
    pub release: f64,
    /// The bus trim (dB) that restores the level after the head gain.
    pub trim_db: f64,
    /// The source rate (the zones' rate).
    pub rate: u32,
}

/// Late-reverberation suppression (Lebart, Boucher and Denbigh 2001):
/// short-time spectra (2048-point Hann frames at 48 kHz, scaled with the
/// rate, 75 % overlap); the late reverberation's power at frame t is the
/// smoothed power 50 ms earlier times exp(-2 delta 0.05), delta = 3 ln 10
/// / RT60 at each bin's frequency (the band RT60s interpolated in log
/// frequency); each bin is scaled by sqrt(1 - late / power), at most
/// `max_db` down. Early reflections and the direct sound stay.
pub fn dereverb(channels: &[Vec<f32>], rate: f64, rt60: &[f64; 7], max_db: f64) -> Vec<Vec<f32>> {
    let n = (2048.0 * rate / 48000.0).log2().round().exp2() as usize;
    let n = n.clamp(512, 8192);
    let hop = n / 4;
    let fft = Fft::new(n);
    let w: Vec<f64> = (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos())
        .collect();
    // Hann analysis and synthesis at 75 % overlap sum to 1.5.
    let norm = 1.0 / 1.5;
    let late = 0.05;
    let d = ((late * rate) / hop as f64).round().max(1.0) as usize;
    let gmin = 10f64.powf(-max_db / 20.0);
    let bins = n / 2 + 1;
    let decay: Vec<f64> = (0..bins)
        .map(|k| {
            let f = (k as f64 * rate / n as f64).max(1.0);
            let rt = band_rt60(rt60, f);
            let delta = 3.0 * 10f64.ln() / rt;
            (-2.0 * delta * d as f64 * hop as f64 / rate).exp()
        })
        .collect();
    channels
        .iter()
        .map(|x| {
            let len = x.len();
            let frames = len / hop + 4;
            let mut out = vec![0.0f64; (frames + 4) * hop + n];
            let mut history: Vec<Vec<f64>> = Vec::with_capacity(frames);
            let mut smooth = vec![0.0f64; bins];
            for t in 0..frames {
                let start = t as isize * hop as isize - n as isize + hop as isize;
                let mut re = vec![0.0; n];
                let mut im = vec![0.0; n];
                for i in 0..n {
                    let j = start + i as isize;
                    if j >= 0 && (j as usize) < len {
                        re[i] = f64::from(x[j as usize]) * w[i];
                    }
                }
                fft.forward(&mut re, &mut im);
                let power: Vec<f64> = (0..bins).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
                for k in 0..bins {
                    smooth[k] = 0.5 * smooth[k] + 0.5 * power[k];
                }
                history.push(smooth.clone());
                if t >= d {
                    let past = &history[t - d];
                    for k in 0..bins {
                        let late_power = decay[k] * past[k];
                        let g = if power[k] > 1e-30 {
                            (1.0 - late_power / power[k]).max(0.0).sqrt().max(gmin)
                        } else {
                            gmin
                        };
                        re[k] *= g;
                        im[k] *= g;
                        if k > 0 && k < n - k {
                            re[n - k] *= g;
                            im[n - k] *= g;
                        }
                    }
                }
                fft.inverse(&mut re, &mut im);
                for i in 0..n {
                    let j = start + i as isize + n as isize;
                    if j >= 0 && (j as usize) < out.len() {
                        out[j as usize] += re[i] * w[i] * norm;
                    }
                }
            }
            (0..len).map(|i| out[i + n] as f32).collect()
        })
        .collect()
}
/// A band RT60 at `f`, interpolated in log frequency (flat past the ends).
pub fn band_rt60(rt60: &[f64; 7], f: f64) -> f64 {
    let bands = super::environment::BANDS;
    if f <= bands[0] {
        return rt60[0];
    }
    for b in 0..6 {
        if f <= bands[b + 1] {
            let t = (f / bands[b]).ln() / (bands[b + 1] / bands[b]).ln();
            return rt60[b] + t * (rt60[b + 1] - rt60[b]);
        }
    }
    rt60[6]
}

/// Choose and lay out the zones (no audio yet).
pub fn layout(
    report: &CaptureReport,
    warnings: &mut Vec<String>,
    issues: &mut Vec<Issue>,
) -> Vec<Zone> {
    let names: std::collections::HashMap<usize, String> =
        super::super::sample_names(report).into_iter().collect();
    let mut candidates: Vec<&notes::Note> = report
        .instrument
        .notes
        .iter()
        .filter(|n| n.region.is_some())
        .collect();
    candidates.sort_by(|a, b| {
        let ra = a.region.as_ref().unwrap().root_key;
        let rb = b.region.as_ref().unwrap().root_key;
        ra.cmp(&rb).then(a.velocity.total_cmp(&b.velocity))
    });
    // The cleaner of two notes on one key at about one velocity: less bleed,
    // then deeper decay, then the earlier.
    let score = |n: &notes::Note| {
        let r = n.region.as_ref().unwrap();
        -r.bleed_db.map_or(0.0, |b| 60.0 - b.abs().min(60.0)) + r.decayed_db
    };
    let mut kept: Vec<&notes::Note> = Vec::new();
    for n in candidates {
        let key = n.region.as_ref().unwrap().root_key;
        if let Some(last) = kept.last_mut() {
            if last.region.as_ref().unwrap().root_key == key
                && (n.velocity - last.velocity).abs() < LAYER_SPACING
            {
                let (keep, drop) = if score(n) > score(last) {
                    (n, *last)
                } else {
                    (*last, n)
                };
                issues.push(Issue::new(
                    format!("instrument.note.{}", drop.index),
                    format!(
                        "a second {} at about the same velocity: kept the cleaner take (round robins are not played)",
                        note_name(key)
                    ),
                ));
                *last = keep;
                continue;
            }
        }
        kept.push(n);
    }
    for n in &report.instrument.notes {
        if let Some(why) = &n.why_no_sample {
            issues.push(Issue::new(
                format!("instrument.note.{}", n.index),
                format!("no sample: {why}"),
            ));
        }
    }
    // Roots and their key ranges.
    let mut roots: Vec<i32> = kept
        .iter()
        .map(|n| n.region.as_ref().unwrap().root_key.clamp(0, 127))
        .collect();
    roots.dedup();
    let range = |i: usize| -> (u8, u8) {
        let r = roots[i];
        let lo = if i == 0 {
            (r - STRETCH).max(0)
        } else {
            let d = r - roots[i - 1];
            roots[i - 1] + (d - 1) / 2 + 1
        };
        let hi = if i + 1 == roots.len() {
            (r + STRETCH).min(127)
        } else {
            r + (roots[i + 1] - r - 1) / 2
        };
        (lo as u8, hi as u8)
    };
    let mut zones = Vec::new();
    for (i, &root) in roots.iter().enumerate() {
        let keys = range(i);
        let below = root - i32::from(keys.0);
        let above = i32::from(keys.1) - root;
        if below > STRETCH_WARNING || above > STRETCH_WARNING {
            warnings.push(format!(
                "{}-{} play the {} sample stretched up to {} semitones (down {below}, up {above}); a note recorded nearer would sound truer",
                note_name(i32::from(keys.0)),
                note_name(i32::from(keys.1)),
                note_name(root),
                below.max(above)
            ));
        }
        let layer: Vec<&&notes::Note> = kept
            .iter()
            .filter(|n| n.region.as_ref().unwrap().root_key.clamp(0, 127) == root)
            .collect();
        let v127: Vec<f64> = layer
            .iter()
            .map(|n| clampf(n.velocity * 127.0, 1.0, 127.0))
            .collect();
        for (j, n) in layer.iter().enumerate() {
            let r = n.region.as_ref().unwrap();
            let lo = if j == 0 {
                1
            } else {
                (0.5 * (v127[j - 1] + v127[j])).floor() as u8 + 1
            };
            let hi = if j + 1 == layer.len() {
                127
            } else {
                (0.5 * (v127[j] + v127[j + 1])).floor() as u8
            };
            let file = format!(
                "samples/{}.wav",
                names
                    .get(&n.index)
                    .cloned()
                    .unwrap_or_else(|| format!("{}-{}", r.root_key, j + 1))
            );
            zones.push(Zone {
                note: n.index,
                file,
                root_key: root as u8,
                cents: clampf(r.cents, -100.0, 100.0),
                keys,
                velocities: (lo, hi.max(lo)),
                gain_db: clampf(zone_gain_db(n.velocity), -40.0, 24.0),
                loop_points: r.loop_points.as_ref().map(|l| {
                    (
                        (l.start - r.start).max(0.0),
                        (l.end - r.start).max(0.0),
                        l.crossfade,
                    )
                }),
                velocity: n.velocity,
                peak_db: n.event.peak_db,
                audio: Vec::new(),
            });
        }
    }
    for z in &zones {
        let wanted = zone_gain_db(z.velocity);
        if wanted > 24.0 {
            warnings.push(format!(
                "the {} sample at velocity {:.2} needs +{wanted:.0} dB to reach full velocity; it is capped at +24 dB",
                note_name(i32::from(z.root_key)),
                z.velocity
            ));
        }
    }
    zones
}

/// Release seconds from the measured decay: with the room baked in, one
/// RT60 within 0.2-4 s (a key-up fades the sample, direct sound and room
/// together, so the room needs that long to ring out); otherwise a 0.15 s
/// damper, and the environment rings on.
pub fn release_for(rt60: Option<f64>, baked: bool) -> f64 {
    match (baked, rt60) {
        (true, Some(rt)) => clampf(rt, 0.2, 4.0),
        _ => 0.15,
    }
}

/// The trim split into the trim block's balance (at most 24 dB) and gain
/// (at most 4, +12 dB).
fn trim_block(trim_db: f64) -> Value {
    let t = clampf(trim_db, -24.0, 36.0);
    if t <= 24.0 {
        json!({"type": "trim", "balance_db": num(t)})
    } else {
        json!({"type": "trim", "balance_db": 24, "gain": num(10f64.powf((t - 24.0) / 20.0))})
    }
}
fn num(x: f64) -> Value {
    json!(fmt(x).parse::<f64>().unwrap())
}

/// The definition: zones, envelope and release, the transparent bus head,
/// and the fields: `floor` (the recording's own hiss, hum and crackle, so
/// the gaps between notes are not digitally silent; `follow` 1 lets it
/// fade away 2 s after the music, 0 keeps it on) as the attitude, and
/// the environment (`Some(chain)`; an empty chain keeps the room baked in
/// and skips the song's room; `None` plays into the song's room).
#[allow(clippy::too_many_arguments)]
pub fn definition(
    inst: &Instrument,
    id: &str,
    name: &str,
    description: &str,
    floor: Option<&Floor>,
    follow: f64,
    environment: Option<Value>,
    attitude_info: (&str, &[String]),
) -> Value {
    let zones: Vec<Value> = inst
        .zones
        .iter()
        .map(|z| {
            let mut v = json!({
                "file": z.file,
                "root_key": z.root_key,
                "cents": num(z.cents),
                "keys": {"lowest": z.keys.0, "highest": z.keys.1},
                "velocities": {"lowest": z.velocities.0, "highest": z.velocities.1},
                "gain_db": num(z.gain_db),
            });
            if let Some((s, e, c)) = z.loop_points {
                v["loop"] =
                    json!({"start": num(s), "end": num(e), "crossfade": num(c.min(0.5 * (e - s)))});
            }
            v
        })
        .collect();
    let mut def = json!({
        "format": "note.instrument/1",
        "id": id,
        "version": 1,
        "name": name,
        "gm_program": 0,
        "tags": ["captured", "sampled"],
        "license": "captured by the owner",
        "description": description,
        "voice": {
            "velocity": {"min": 0.01, "max": 1},
            "sources": [{"type": "samples", "zones": zones, "crossfade": "neighbors"}],
            "chain": [],
            "envelope": {"curve": "linear", "level": format!("{} * pow(10, (v - 1) * {})", fmt(10f64.powf(LEVEL_BOOST_DB / 20.0)), fmt(DB_PER_VELOCITY / 20.0))},
            "ends": "samples",
        },
        "controls": {
            "shown": ["release"],
            "attack": {"seconds": 0.001},
            "release": {
                "seconds": format!("{} + release * 0.2", fmt(inst.release)),
                "inverse": format!("(heard - {}) / 0.2", fmt(inst.release)),
            },
        },
        "bus": [
            {"type": "gain", "value": HEAD_GAIN},
            {"type": "compressor", "preset": "suite"},
            trim_block(inst.trim_db),
        ],
    });
    if let Some(f) = floor {
        def["attitude"] = json!({
            "name": "Recorded floor",
            "description": attitude_info.0,
            "words": attitude_info.1,
            "chain": [{
                "type": "noise_floor", "id": "floor",
                "hiss_db": num(f.hiss_db), "hiss_tone": num(f.hiss_tone),
                "hum_db": num(f.hum_db), "hum_hz": num(f.hum_hz), "hum_harmonics": num(f.hum_harmonics),
                "crackle": num(f.crackle), "crackle_db": num(f.crackle_db),
                "follow": num(follow),
            }],
        });
    }
    if let Some(chain) = environment {
        def["environment"] = chain;
    }
    def
}

/// The recording's notes played again on the fitted definition: each clean
/// note's key at its root plus cents (so the replay sounds at the recorded
/// pitch), its captured velocity, from its sample's start. With the room
/// baked in (`whole`), each key is held to its sample's end, so the
/// recorded stop and the room after it play as recorded; otherwise it is
/// released where the recording stopped it (else at its sample's end) and
/// the environment rings on.
pub fn replay(report: &CaptureReport, rate: u32, tail: f64, whole: bool) -> Phrase {
    let notes_with_regions: Vec<&notes::Note> = report
        .instrument
        .notes
        .iter()
        .filter(|n| n.region.is_some())
        .collect();
    let releases = &report.environment.room.release_times;
    let notes = notes_with_regions
        .iter()
        .map(|n| {
            let r = n.region.as_ref().unwrap();
            let stop = releases
                .iter()
                .copied()
                .filter(|t| *t > n.event.onset + 0.05 && *t <= n.end + 0.05)
                .fold(f64::INFINITY, f64::min);
            let end = if stop.is_finite() && !whole {
                stop
            } else {
                r.end
            };
            Note {
                key: f64::from(r.root_key) + r.cents / 100.0,
                velocity: clampf(n.velocity, 0.01, 1.0),
                start: r.start,
                duration: (end - r.start).max(0.05),
            }
        })
        .collect();
    Phrase {
        rate,
        tail,
        notes,
        pedal: Vec::new(),
        controls: Controls::default(),
        beat: None,
        automation: Vec::new(),
    }
}

/// Replay notes matched to the recording's (onsets within 40 ms): (zone
/// index, recording note, replay note).
pub fn matched<'a>(
    zones: &[Zone],
    original: &'a CaptureReport,
    replay: &'a CaptureReport,
) -> Vec<(Option<usize>, &'a notes::Note, &'a notes::Note)> {
    original
        .instrument
        .notes
        .iter()
        .filter(|n| n.region.is_some())
        .filter_map(|n| {
            let m = replay
                .instrument
                .notes
                .iter()
                .min_by(|a, b| {
                    (a.event.onset - n.event.onset)
                        .abs()
                        .total_cmp(&(b.event.onset - n.event.onset).abs())
                })
                .filter(|m| (m.event.onset - n.event.onset).abs() < 0.04)?;
            let key = n.region.as_ref().unwrap().root_key;
            let zone = zones.iter().position(|z| z.note == n.index).or_else(|| {
                zones.iter().position(|z| {
                    i32::from(z.keys.0) <= key
                        && key <= i32::from(z.keys.1)
                        && (f64::from(z.velocities.0)..=f64::from(z.velocities.1) + 1.0)
                            .contains(&(n.velocity * 127.0))
                })
            });
            Some((zone, n, m))
        })
        .collect()
}

/// The instrument's entries: per note, peak, pitch and decay of the replay
/// against the recording.
pub fn entries(zones: &[Zone], original: &CaptureReport, replay: &CaptureReport) -> Vec<Entry> {
    let mut out = Vec::new();
    for (zone, n, m) in matched(zones, original, replay) {
        let label = n
            .pitch
            .as_ref()
            .map_or(format!("note {}", n.index), |p| note_name(p.key));
        let zone_id = zone.map(|z| format!("zones[{z}]"));
        let mut push = |what: &str,
                        unit: &'static str,
                        t: Option<f64>,
                        r: Option<f64>,
                        tol: f64,
                        ratio: bool,
                        param: Option<(String, f64)>| {
            let error = match (t, r) {
                (Some(t), Some(r)) if ratio => Some(100.0 * (r / t - 1.0)),
                (Some(t), Some(r)) => Some(r - t),
                _ => None,
            };
            out.push(Entry {
                field: "instrument",
                quantity: format!("note.{}.{what}", n.index),
                unit,
                target: t,
                parameter: param.as_ref().map(|p| p.0.clone()),
                fitted: param.map(|p| p.1),
                remeasured: r,
                error,
                tolerance: Some(tol),
                confidence: n.pitch.as_ref().map_or(0.3, |p| p.confidence),
                status: match error {
                    Some(e) if e.abs() <= tol => Status::Reproduced,
                    _ => Status::Approximate,
                },
                note: label.clone(),
            });
        };
        push(
            "peak_db",
            "dBFS",
            Some(n.event.peak_db),
            Some(m.event.peak_db),
            1.0,
            false,
            zone.map(|z| {
                (
                    format!("{}.gain_db", zone_id.clone().unwrap()),
                    zones[z].gain_db,
                )
            }),
        );
        let cents = |x: &notes::Note| x.pitch.as_ref().map(|p| 1200.0 * (p.hz / 440.0).log2());
        push(
            "pitch_cents_re_a4",
            "cents",
            cents(n),
            cents(m),
            3.0,
            false,
            zone.map(|z| {
                (
                    format!("{}.cents", zone_id.clone().unwrap()),
                    zones[z].cents,
                )
            }),
        );
        let t60 = |x: &notes::Note| x.timbre.as_ref().and_then(|t| t.t60);
        push("t60_s", "s", t60(n), t60(m), 15.0, true, None);
    }
    out
}

/// A plain description of the zones for the definition.
pub fn describe(report: &CaptureReport, inst: &Instrument) -> String {
    let mut d = report.instrument.description.clone();
    let layers = inst
        .zones
        .iter()
        .filter(|z| z.velocities != (1, 127))
        .count();
    d.push_str(&format!(
        " Captured as {} sample{}{}.",
        inst.zones.len(),
        if inst.zones.len() == 1 { "" } else { "s" },
        if layers > 0 {
            format!(", {layers} of them velocity layers")
        } else {
            String::new()
        }
    ));
    d
}
