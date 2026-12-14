//! A bounded, local transcription into NOTE's sixteenth-note drum grid. The
//! downbeat can be supplied or estimated. This estimates attacks, not isolated stems.
mod decode;
#[cfg(test)]
mod tests;
use decode::RATE;
use note_core::drum_machine::{MAX_NUDGE, STEP_TICKS};
use note_instrument_lab::capture::dsp::{hann, Fft};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

const WINDOW: usize = 512;
const HOP: usize = 110; // about 5 ms at the analysis rate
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
    let samples = decode::excerpt(
        path,
        start_seconds.unwrap_or(0.0),
        scan_seconds.min(limit_seconds),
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

#[derive(Clone, Copy)]
struct Attack {
    band: usize,
    time: f64,
    strength: f64,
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

fn attacks(samples: &[[f32; 2]]) -> Vec<Attack> {
    let fft = Fft::new(WINDOW);
    let window = hann(WINDOW);
    let mut re = vec![0.0; WINDOW];
    let mut im = vec![0.0; WINDOW];
    // Flux is computed in each FFT bin before it is pooled by voice. Sustained
    // bass or a long cymbal tail therefore contributes much less than an attack.
    let mut last_power = [0.0; WINDOW / 2 + 1];
    let mut frames = Vec::with_capacity(samples.len().div_ceil(HOP));
    let mut peaks = [0.0f64; 3];
    let bands: Vec<_> = (0..=WINDOW / 2)
        .map(|k| match k * RATE / WINDOW {
            35..=150 => Some(0),
            800..=3000 => Some(1),
            4500..=10_000 => Some(2),
            _ => None,
        })
        .collect();
    for center in (0..samples.len()).step_by(HOP) {
        let mut power = [0.0; WINDOW / 2 + 1];
        for channel in 0..2 {
            for i in 0..WINDOW {
                let sample = (center + i)
                    .checked_sub(WINDOW / 2)
                    .and_then(|j| samples.get(j));
                re[i] = sample.map_or(0.0, |frame| f64::from(frame[channel])) * window[i];
            }
            im.fill(0.0);
            fft.forward(&mut re, &mut im);
            for (k, p) in power.iter_mut().enumerate() {
                *p += re[k] * re[k] + im[k] * im[k];
            }
        }
        let mut flux = [0.0; 3];
        for (k, band) in bands.iter().enumerate() {
            if let Some(band) = band {
                let gain = (power[k] - last_power[k]).max(0.0);
                flux[*band] += gain;
                // A decaying spectral maximum suppresses oscillations in
                // sustained bass and keys that otherwise look like new hits.
                let release = if *band == 0 { 0.975 } else { 0.93 };
                last_power[k] = power[k].max(last_power[k] * release);
            }
        }
        for (band, value) in flux.iter_mut().enumerate() {
            *value = value.sqrt();
            peaks[band] = peaks[band].max(*value);
        }
        frames.push(flux);
    }
    let maximum = peaks.into_iter().fold(0.0, f64::max);
    if maximum < 0.003 {
        return vec![];
    }
    let mut out = vec![];
    for band in 0..3 {
        let mut last_time = -1.0;
        for (i, frame) in frames.iter().enumerate() {
            let strength = frame[band];
            if strength
                < (peaks[band] * [0.46, 0.19, 0.075][band])
                    .max(maximum * 0.0015)
                    .max(0.003)
            {
                continue;
            }
            let neighborhood = &frames[i.saturating_sub(3)..(i + 4).min(frames.len())];
            if neighborhood.iter().any(|f| f[band] > strength) {
                continue;
            }
            let history = &frames[i.saturating_sub(22)..i.saturating_sub(3)];
            let baseline =
                history.iter().map(|f| f[band]).sum::<f64>() / history.len().max(1) as f64;
            if strength < baseline * 2.15 {
                continue;
            }
            // Keep concurrent hits in separate bands. Suppress weak spill such
            // as a kick's little click appearing as a second snare.
            let mut nearby = [0.0f64; 3];
            // The high-frequency click of a kick precedes the peak of its
            // bass body. Consider both when distinguishing a snare from a kick.
            for other in &frames[i.saturating_sub(5)..(i + 8).min(frames.len())] {
                for b in 0..3 {
                    nearby[b] = nearby[b].max(other[b]);
                }
            }
            let relative_floor = match band {
                0 => 0.24 * nearby[1],
                1 => (0.12 * nearby[0]).max(0.28 * nearby[2]),
                _ => (0.005 * nearby[0]).max(0.035 * nearby[1]),
            };
            if strength < relative_floor {
                continue;
            }
            let time = (i * HOP) as f64 / RATE as f64;
            if time - last_time >= 0.055 {
                out.push(Attack {
                    band,
                    time,
                    strength,
                });
                last_time = time;
            }
        }
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

fn estimate_tempo(events: &[Attack]) -> Result<f64, String> {
    if events.len() < 4 || events.last().unwrap().time - events[0].time < 0.65 {
        return Err(
            "Too few distinct attacks to estimate tempo. Supply bpm or select a longer rhythm."
                .into(),
        );
    }
    let mut best = (0.0, 0.0);
    let mut strengths = [0.0f64; 3];
    for h in events {
        strengths[h.band] = strengths[h.band].max(h.strength);
    }
    for tenth in 600..=1800 {
        let bpm = f64::from(tenth) / 10.0;
        let mut score = 0.0;
        let mut weight_sum = 0.0;
        for h in events {
            let beat = h.time * bpm / 60.0;
            let divisions = if h.band == 2 { 4.0 } else { 2.0 };
            let phase = beat * divisions;
            let error = (phase - phase.round()).abs() / divisions;
            let weight = (h.strength / strengths[h.band]).sqrt();
            // Backbeat and downbeat agreement break the common half/double-time
            // tie. Half-time, swung or irregular meters can still need a cue.
            let backbeat = (beat - beat.round()).abs() < 0.11
                && (h.band == 0 && beat.round() as usize % 2 == 0
                    || h.band == 1 && beat.round() as usize % 2 == 1);
            score += weight
                * ((-0.5 * (error / 0.07).powi(2)).exp() + if backbeat { 0.20 } else { 0.0 });
            weight_sum += weight;
        }
        let score = score / weight_sum;
        if score > best.0 {
            best = (score, bpm);
        }
    }
    if best.0 < 0.62 {
        return Err("The attacks do not establish a steady tempo from this downbeat. Supply bpm or choose another excerpt.".into());
    }
    Ok(best.1)
}
