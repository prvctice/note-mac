//! A yardstick for `analyze_audio`'s tone words: "dark" with a tilt of
//! -18 dB/octave is true of almost every sustained electric piano, so the
//! record is also measured against the built-ins rendered on the same notes
//! (the notes the analysis found; a reference phrase when it found none),
//! through the app's engine (`render_phrase`), each measured the same way
//! (`tone::profile`): the nearest built-in, the record's level against it
//! in five bands, both tilts, and a plain reading of whether the tilt is
//! the instrument's nature or a treatment.
use crate::tone::{self, round, BANDS};
use note_instrument_lab::capture::CaptureReport;
use note_instrument_lab::{render_phrase, Audio, Definition, Options, Phrase};
use serde_json::{json, Value};
use std::path::Path;

/// The built-ins a record is held against, in order of preference on a tie.
const CANDIDATES: [&str; 5] = ["rhodes", "wurlitzer", "note-piano", "vibraphone", "organ"];
/// The notes rendered at most, and the seconds.
const MOST_NOTES: usize = 40;
const MOST_SECONDS: f64 = 30.0;
/// The bands read out (Hz) and the tilt's span.
const READ: [f64; 5] = [250.0, 500.0, 1000.0, 2000.0, 4000.0];

/// A tilt over 250 Hz to 4 kHz (dB/octave) from a profile's bands.
fn tilt(p: &tone::Profile) -> Option<f64> {
    let (x, y): (Vec<f64>, Vec<f64>) = BANDS
        .iter()
        .zip(p.bands)
        .filter(|(hz, db)| (250.0..=4000.0).contains(*hz) && db.is_finite() && *db > -80.0)
        .map(|(hz, db)| (hz.log2(), db))
        .unzip();
    (x.len() >= 3).then(|| note_instrument_lab::capture::dsp::line_fit(&x, &y).0)
}

/// The phrase to render: the record's notes (start, length, key, velocity)
/// in its first 30 s, else three plain chords.
pub(crate) fn phrase(report: &CaptureReport) -> (Phrase, &'static str) {
    // Each event's pitches: a chord's every pitch the analysis heard.
    let key = |hz: f64| (69.0 + 12.0 * (hz / 440.0).log2()).round() as i32;
    let mut notes: Vec<Value> = report
        .instrument
        .notes
        .iter()
        .filter(|n| n.event.onset < MOST_SECONDS)
        .flat_map(|n| {
            let keys: Vec<i32> = if n.pitches.len() > 1 {
                n.pitches.iter().take(4).map(|hz| key(*hz)).collect()
            } else {
                n.pitch.as_ref().map(|p| p.key).into_iter().collect()
            };
            let start = n.event.onset.max(0.0);
            let duration = (n.end - n.event.onset).clamp(0.1, 4.0);
            let velocity = n.velocity.clamp(0.2, 1.0);
            keys.into_iter()
                .filter(|k| (21..=108).contains(k))
                .map(move |k| json!({"key": k, "velocity": velocity, "start": start, "duration": duration}))
        })
        .take(MOST_NOTES)
        .collect();
    let basis = if notes.len() >= 2 {
        "the notes the analysis found in the record"
    } else {
        notes = [[48, 52, 55, 60], [53, 57, 60, 65], [55, 59, 62, 67]]
            .iter()
            .enumerate()
            .flat_map(|(i, chord)| chord.iter().map(move |k| json!({"key": k, "velocity": 0.7, "start": i as f64 * 2.0, "duration": 1.8})))
            .collect();
        "three plain chords (the analysis found no clear notes)"
    };
    let p = Phrase::from_value(&json!({"notes": notes, "tail": 1.5})).expect("a plain phrase");
    (p, basis)
}

fn notes_fallback(basis: &str) -> bool {
    basis.starts_with("three")
}

/// The record against the built-ins; `Value::Null` when nothing rendered.
pub fn measure(audio: &Audio, report: &CaptureReport, samples: &Path) -> (Value, Option<String>) {
    let (phrase, basis) = phrase(report);
    let span = phrase.notes.iter().map(|n| n.start + n.duration).fold(0.0, f64::max) + 1.0;
    let record = tone::profile(&tone::excerpt(audio, Some(0.0), Some(span)));
    let options = Options { samples: samples.to_path_buf(), folder: None };
    let mut rendered: Vec<(&str, tone::Profile)> = Vec::new();
    for id in CANDIDATES {
        let Ok(definition) = Definition::from_arg(id) else { continue };
        if let Ok(r) = render_phrase(&definition, &phrase, &options) {
            rendered.push((id, tone::profile(&r.audio)));
        }
    }
    // Nearest: the least mean |difference| of the bands 125 Hz - 8 kHz,
    // the mean taken out (so loudness does not choose).
    let distance = |p: &tone::Profile| {
        let d: Vec<f64> = tone::band_differences(p, &record)
            .into_iter()
            .filter(|(hz, _)| (125.0..=8000.0).contains(hz))
            .map(|(_, d)| d)
            .collect();
        if d.is_empty() {
            return f64::INFINITY;
        }
        let m = d.iter().sum::<f64>() / d.len() as f64;
        d.iter().map(|v| (v - m).abs()).sum::<f64>() / d.len() as f64
    };
    let Some((id, nearest)) = rendered
        .iter()
        .min_by(|a, b| distance(&a.1).total_cmp(&distance(&b.1)))
    else {
        return (Value::Null, None);
    };
    let diffs = tone::band_differences(nearest, &record);
    let at = |hz: f64| diffs.iter().find(|(b, _)| *b == hz).map(|(_, d)| *d);
    let (rt, nt) = (tilt(&record), tilt(nearest));
    let mut lines = Vec::new();
    let named: Vec<String> = READ
        .iter()
        .filter_map(|hz| {
            let d = at(*hz)?;
            (d.abs() >= 1.5).then(|| {
                format!(
                    "{:.0} dB {} at {}",
                    d.abs(),
                    if d > 0.0 { "more" } else { "less" },
                    if *hz >= 1000.0 { format!("{} kHz", hz / 1000.0) } else { format!("{hz} Hz") }
                )
            })
        })
        .collect();
    lines.push(if named.is_empty() {
        format!("Against {id} on the same notes, the record's tone is within 1.5 dB from 250 Hz to 4 kHz")
    } else {
        format!("Against {id} on the same notes, the record has {} (relative to the whole)", named.join(", "))
    });
    let caution = match (rt, nt) {
        (Some(r), Some(n)) if r - n >= -3.0 => Some(format!(
            "Its tilt ({r:.1} dB/octave over 250 Hz-4 kHz) is within 3 dB/octave of {id}'s ({n:.1}) or brighter: that darkness is the instrument's nature, not a treatment. Do not low-pass to match it; keep the top open and shape it with the voice"
        )),
        (Some(r), Some(n)) => Some(format!(
            "Its tilt ({r:.1} dB/octave) is {:.1} dB/octave darker than {id}'s ({n:.1}): part of that may be a treatment (tape, a dull EQ, a small speaker). Close the gap in the attitude a little at a time and compare again; a voice's own lowpass is rarely the answer",
            n - r
        )),
        _ => None,
    };
    if let Some(c) = &caution {
        lines.push(c.clone());
    }
    if notes_fallback(basis) {
        lines.push("The built-ins played three plain chords, not the record's notes: a rough guide only".into());
    }
    let data = json!({
        "basis": basis,
        "nearest_builtin": id,
        "rendered": rendered.iter().map(|(id, p)| json!({"id": id, "tilt_db_per_octave": tilt(p).map_or(Value::Null, |t| round(t, 1)), "distance_db": round(distance(p), 1)})).collect::<Vec<_>>(),
        "record_minus_nearest_db": READ.iter().map(|hz| json!({"hz": hz, "db": at(*hz).map_or(Value::Null, |d| round(d, 1))})).collect::<Vec<_>>(),
        "record_tilt_db_per_octave": rt.map_or(Value::Null, |t| round(t, 1)),
        "nearest_tilt_db_per_octave": nt.map_or(Value::Null, |t| round(t, 1)),
        "note": "band levels are each against the whole sounding power, so loudness is not tone; a record is a mix, so other parts in it count too",
        "reading": lines,
    });
    (data, Some(lines.join(". ") + "."))
}
