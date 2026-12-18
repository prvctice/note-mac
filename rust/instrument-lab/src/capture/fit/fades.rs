//! Choose the fades on a playable sample by comparing each affected end
//! with the corresponding *unfaded* recording. The release of the voice
//! and the recorded room are separate. Keep the original cut, loop points,
//! gain, velocity map, tuning and both channels' relative levels.
//!
//! Only clean, quiet boundaries qualify. The comparison alone would prefer
//! no fade at all, including on a cut through loud audio. Preserve a raised
//! cosine, reject bleed, and require a quiet end preceded by a clear decay.
//! Try at most two shorter fades, always preferring the longer fade on ties.
//! Work is bounded even for a long take: only the affected edge plus nearby
//! context enters the comparison.
use super::super::{notes::Region, slice_sample};
use super::report::SampleFade;
use crate::{hearing, Audio};

pub(super) fn refine(
    audio: &Audio,
    region: &Region,
    stereo: bool,
    zone: usize,
    log: &mut Vec<SampleFade>,
) -> Vec<Vec<f32>> {
    let mut chosen = region.clone();
    if region.bleed_db.is_some() || region.end - region.start < 0.12 {
        return slice_sample(audio, region, stereo);
    }
    let rate = audio.rate as f64;
    let from = (region.start * rate) as usize;
    let to = ((region.end * rate) as usize).min(audio.left.len());
    if from >= to || ((to - from) as f64) < rate * region.fade_out.max(0.12) {
        return slice_sample(audio, region, stereo);
    }
    let peak = |a: usize, b: usize| {
        audio.left[a..b]
            .iter()
            .chain(&audio.right[a..b])
            .fold(0.0_f32, |m, x| m.max(x.abs()))
    };
    let top = peak(from, to);
    if top < 0.001 {
        return slice_sample(audio, region, stereo);
    }
    for attack in [true, false] {
        let (seconds, minimum, start, end) = if attack {
            // An isolated note with a quiet lead-in, no impulse at the cut.
            if peak(from, from + (0.0005 * rate) as usize) > 0.01 * top {
                continue;
            }
            (
                region.fade_in,
                0.002,
                from,
                (from + (0.15 * rate) as usize).min(to),
            )
        } else {
            if region.ends_in == "next_note" || region.fade_out < 0.024 {
                continue;
            }
            // Do not trade a premature fade for audible hiss or a hard stop.
            // A loud file-edge truncation keeps its standard safety fade.
            let last = peak(to - (0.008 * rate) as usize, to);
            let before = peak(to - (region.fade_out * rate) as usize, to);
            if last > 0.025 * top || before < 0.005 * top || last > 0.16 * before {
                continue;
            }
            // Compare just the affected tail and at least 70 ms of
            // unmodified context. A short final fade disappears into
            // the average over a long sustain otherwise.
            let context_s = (2.0 * region.fade_out).max(0.1);
            (
                region.fade_out,
                0.012,
                to.saturating_sub((context_s * rate) as usize).max(from),
                to,
            )
        };
        if seconds <= minimum {
            continue;
        }
        let excerpt = Audio {
            rate: audio.rate,
            left: audio.left[start..end].to_vec(),
            right: if stereo { &audio.right } else { &audio.left }[start..end].to_vec(),
        };
        // The other fade is fixed and excluded here to isolate the decision.
        let score = |duration: f64| {
            let mut edge = region.clone();
            edge.start = 0.0;
            edge.end = (excerpt.left.len() as f64 + 0.5) / rate;
            edge.fade_in = if attack { duration } else { 0.0 };
            edge.fade_out = if attack { 0.0 } else { duration };
            let mut channels = slice_sample(&excerpt, &edge, true);
            let faded = Audio {
                rate: audio.rate,
                right: channels.pop().unwrap(),
                left: channels.pop().unwrap(),
            };
            hearing::compare(&faded, &excerpt)
        };
        let baseline = score(seconds);
        // Small changes can be an alignment or FFT-window effect. Don't
        // retune edges already close to the recording.
        if !baseline.valid || baseline.distance < 0.005 {
            continue;
        }
        let mut best = seconds;
        let mut error = baseline.distance;
        for fraction in [0.5, 0.25] {
            let candidate = (seconds * fraction).max(minimum);
            let trial = score(candidate);
            if trial.valid
                && trial.distance < error * 0.9
                && error - trial.distance >= 0.002
                && trial.level_db.abs() <= baseline.level_db.abs() + 0.1
                && trial.missing_share <= baseline.missing_share + 0.005
            {
                best = candidate;
                error = trial.distance;
            }
            if candidate == minimum {
                break;
            }
        }
        if attack {
            chosen.fade_in = best;
        } else {
            chosen.fade_out = best;
        }
        log.push(SampleFade {
            zone,
            edge: if attack { "attack" } else { "tail" },
            original_ms: seconds * 1000.0,
            selected_ms: best * 1000.0,
            before: baseline.distance,
            after: error,
        });
    }
    slice_sample(audio, &chosen, stereo)
}
