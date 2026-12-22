//! A bounded, local transcription into NOTE's sixteenth-note drum grid. The
//! downbeat can be supplied or estimated. This estimates attacks, not isolated stems.
#[cfg(test)]
mod tests;
use note_core::drum_machine::{MAX_NUDGE, STEP_TICKS};
// The decoder, hit detector and tempo estimate the desktop app's audio import
// uses too.
use note_native_audio::audio_import::{
    excerpt,
    tempo::{attacks, estimate_tempo, Attack, ANALYSIS_RATE},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

const RATE: usize = ANALYSIS_RATE as usize;
const VOICES: [usize; 3] = [0, 2, 4]; // NOTE drum lanes: kick, snare, closed hat

pub fn analyze(
    path: &Path,
    start_seconds: Option<f64>,
    bars: u8,
    bpm: Option<f64>,
    limit_seconds: f64,
) -> Result<Value, String> {
    if start_seconds.is_some_and(|s| !s.is_finite() || s < 0.0) {
        return Err(
            "start_seconds must be a finite, nonnegative downbeat in the reference.".into(),
        );
    }
    if !(1..=4).contains(&bars) {
        return Err("Choose one to four 4/4 bars (16 to 64 steps).".into());
    }
    if bpm.is_some_and(|b| !(40.0..=240.0).contains(&b)) {
        return Err("Reference bpm must be between 40 and 240.".into());
    }
    if !limit_seconds.is_finite() || limit_seconds <= 0.0 {
        return Err("Reference analysis requires a positive input duration limit.".into());
    }
    let beats = 4.0 * f64::from(bars);
    // Tempo estimation uses a few extra bars if available. An explicit tempo
    // reads exactly the pattern duration, even when the reference is a full song.
    let seconds = bpm.map_or((beats * 60.0 / 60.0).max(8.0), |b| beats * 60.0 / b);
    if bpm.is_some() && seconds > limit_seconds {
        return Err("Requested bars exceed the configured input duration limit.".into());
    }
    let scan_seconds = if start_seconds.is_some() {
        seconds
    } else {
        60.0
    };
    let samples = excerpt(
        path,
        start_seconds.unwrap_or(0.0),
        scan_seconds.min(limit_seconds),
        ANALYSIS_RATE,
    )?;
    if samples.is_empty() {
        return Err("No audio at this start time. Choose a downbeat inside the file.".into());
    }
    if samples.iter().flatten().any(|v| !v.is_finite()) {
        return Err("The selected audio contains non-finite samples.".into());
    }
    let available = samples.len() as f64 / RATE as f64;
    let (start, offset, passage_bpm) = match start_seconds {
        Some(start) => (start, 0.0, bpm),
        None => {
            let (start, tempo) = select_passage(&attacks(&samples), beats, bpm, available)?;
            (start, start, Some(tempo))
        }
    };
    let start_frame = (offset * RATE as f64).round() as usize;
    let end_frame = samples
        .len()
        .min(start_frame + (seconds * RATE as f64).ceil() as usize);
    let events = attacks(&samples[start_frame..end_frame]);
    if events.is_empty() {
        return Err(
            "No clear drum attacks in this excerpt. Choose a different passage or a drum stem."
                .into(),
        );
    }
    let tempo = match passage_bpm {
        Some(b) => b,
        None => estimate_tempo(&events)?,
    };
    let duration = beats * 60.0 / tempo;
    let available = available - offset;
    // Allow codec padding and the small uncertainty in an estimated tempo.
    if available + 0.04 < duration * 0.99 {
        return Err(format!("Only {available:.2}s of reference audio available for {bars} bars at {tempo:.1} BPM ({duration:.2}s needed); choose fewer bars, an earlier downbeat, or set bpm."));
    }
    let step_seconds = 15.0 / tempo;
    let length = usize::from(bars) * 16;
    let mut cells = BTreeMap::new();
    let mut peaks = [0.0f64; 3];
    for hit in events.iter().filter(|h| h.time < duration) {
        // An attack nearest the next bar's downbeat belongs there. Clamping
        // it onto the last step adds a spurious flam when the pattern loops.
        let step = (hit.time / step_seconds).round() as usize;
        if step >= length {
            continue;
        }
        let cell = cells.entry((step, hit.band)).or_insert(hit);
        if hit.strength > cell.strength {
            *cell = hit;
        }
        peaks[hit.band] = peaks[hit.band].max(hit.strength);
    }
    if cells.is_empty() {
        return Err("No clear drum attacks inside the requested bars.".into());
    }
    let mut hits = Vec::with_capacity(cells.len());
    let mut error_total = 0.0;
    for ((step, band), hit) in cells {
        let delta = hit.time / step_seconds - step as f64;
        error_total += delta.abs();
        let nudge = (delta * f64::from(STEP_TICKS))
            .round()
            .clamp(-f64::from(MAX_NUDGE), f64::from(MAX_NUDGE)) as i16;
        let velocity =
            (1000.0 * (hit.strength / peaks[band]).sqrt().clamp(0.12, 1.0)).round() / 1000.0;
        hits.push(
            json!({"step": step, "voice": VOICES[band], "velocity": velocity, "nudge": nudge}),
        );
    }
    let grid_error_ms = error_total * step_seconds * 1000.0 / hits.len() as f64;
    Ok(json!({
        "startSeconds": start, "startSource": if start_seconds.is_some() { "provided" } else { "estimated" },
        "bars": bars, "meter": "4/4", "bpm": tempo,
        "bpmSource": if bpm.is_some() { "provided" } else { "estimated" },
        "stepBeats": 0.25, "pattern": { "length": length, "hits": hits },
        "meanGridOffsetMs": (grid_error_ms * 10.0).round() / 10.0,
        "limitations": "Kick, snare and closed-hat candidates inferred from bass, midrange and treble attacks. Other instruments, ghost notes and overlapping drums can be missed or misclassified. Automatic passage and downbeat selection are estimates; override start_seconds to choose an exact bar. Tempo estimates can differ by a factor of two. Velocity is relative within each lane."
    }))
}

/// Try strong bass attacks first. A candidate needs a pulse that persists
/// through the bar, with multiple matching beats and activity in another band.
/// This avoids anchoring the grid on silence or an isolated intro transient.
fn select_passage(
    events: &[Attack],
    beats: f64,
    bpm: Option<f64>,
    available: f64,
) -> Result<(f64, f64), String> {
    for prefer_kick in [true, false] {
        let mut previous_trial = -1.0;
        for candidate in events.iter().filter(|h| (h.band == 0) == prefer_kick) {
            if candidate.time - previous_trial < 0.18 {
                continue;
            }
            previous_trial = candidate.time;
            // The spectral flux peak is normally a few milliseconds into the
            // attack. Give coincident hat and snare transients room in step 0.
            let origin = if candidate.time < 0.04 {
                0.0
            } else {
                candidate.time - 0.012
            };
            let minimum_duration = beats * 60.0 / bpm.unwrap_or(180.0);
            if origin + minimum_duration > available + 0.04 {
                break;
            }
            let lo = events.partition_point(|e| e.time < origin);
            let hi = events.partition_point(|e| e.time < origin + 6.0);
            let local: Vec<_> = events[lo..hi]
                .iter()
                .map(|e| Attack {
                    time: e.time - origin,
                    ..*e
                })
                .collect();
            if local.len() < 4 {
                continue;
            }
            let tempo = match bpm {
                Some(b) => b,
                None => match estimate_tempo(&local) {
                    Ok(b) => b,
                    Err(_) => continue,
                },
            };
            if available - origin + 0.04 < 0.99 * beats * 60.0 / tempo {
                continue;
            }
            let mut beat_positions = [false; 4];
            let mut lanes = [false; 3];
            let mut on_grid = 0;
            let mut attack_count = 0;
            let mut recurring = false;
            for h in local.iter().take_while(|e| e.time < 4.0 * 60.0 / tempo) {
                attack_count += 1;
                let beat = h.time * tempo / 60.0;
                let quarter = beat.round();
                let sixteenth = (beat * 4.0).round() * 0.25;
                if (beat - sixteenth).abs() < 0.090 {
                    on_grid += 1;
                    lanes[h.band] = true;
                    // A syncopated kick can recur between quarter notes.
                    recurring |= sixteenth >= 0.5 && h.band == candidate.band;
                }
                if (beat - quarter).abs() < 0.105 && quarter < 4.0 {
                    beat_positions[quarter as usize] = true;
                }
            }
            if beat_positions.into_iter().filter(|v| *v).count() >= 3
                && lanes.into_iter().filter(|v| *v).count() >= 2
                && on_grid * 4 >= attack_count * 3
                && recurring
            {
                return Ok((origin, tempo));
            }
        }
    }
    Err(format!("No recurring drum passage for the requested bars within the first {available:.1}s. Supply start_seconds at a downbeat and bpm, choose fewer bars, or use a drum stem."))
}
