//! Offline measurement of a single note, chord or short matched phrase.
//!
//! The survey uses stereo power spectra. For comparisons, bin powers are
//! shared between adjacent ERBs and passed through the piano study's
//! specific-loudness, spreading and hearing-threshold model. This trades
//! that study's full time-domain filterbank for the much faster STFT so
//! new definitions can be auditioned across the keyboard. No audio device,
//! codec, model downloads or playback-thread work.
//!
//! Use [analyze] for a survey and [compare] on the *same performance*.
//! A difference can be intentional. Distance is relative to this reference
//! at a fixed listening level, never a grade of the instrument.

use crate::analysis::{db_amplitude, db_power, SILENCE_DB};
use crate::piano_study::{hearing, Stft};
use crate::{round, Audio};
use serde_json::{json, Value};

const HOP_MS: usize = 10;
const LIMIT_MS: usize = 2000;
const FOCUS_HZ: f64 = 16000.0;
const GROUPS: usize = hearing::GROUPS.len();
const WINDOWS: [&str; 3] = [
    "during the attack",
    "50–300 ms after onset",
    "during the sustain",
];

/// A descriptive survey of the first two seconds from onset. Values for
/// silent clips are placeholders. Check `silent` before comparing keys.
#[derive(Clone, Debug)]
pub struct Profile {
    pub silent: bool,
    /// dBFS RMS, gating away frames 40 dB below the loudest.
    pub level_db: f64,
    /// Sample peak in dBFS, not intersample true peak.
    pub peak_db: f64,
    pub onset_ms: f64,
    /// 10 to 90% rise to the first strong crest within the first 150 ms.
    pub attack_ms: f64,
    /// Stereo power centroid.
    pub brightness_hz: f64,
    /// Fraction of stereo power in (L-R)/2. Mono reads 0, anti-phase reads 1.
    pub width: f64,
    /// Relative power above 4 kHz up to the analysis limit.
    pub high_db: f64,
    /// Mean short-term band envelope deviation after the attack, in dB.
    /// Includes intended changes such as tremolo or rearticulation.
    pub flutter_db: f64,
    /// Power relative to the whole, split at 60, 250, 1000 and 4000 Hz.
    pub bands_db: [f64; GROUPS],
    /// Side fraction within each group, absent for negligible energy.
    pub widths: [Option<f64>; GROUPS],
}

impl Profile {
    pub fn to_json(&self) -> Value {
        if self.silent {
            return json!({"silent": true});
        }
        json!({
            "silent": false, "level_db": round(self.level_db, 2), "peak_db": round(self.peak_db, 2),
            "onset_ms": round(self.onset_ms, 2), "attack_ms": round(self.attack_ms, 2),
            "brightness_hz": round(self.brightness_hz, 1), "width": round(self.width, 4),
            "high_db": round(self.high_db, 2), "flutter_db": round(self.flutter_db, 2),
            "band_hz": hearing::GROUP_NAMES, "bands_db": self.bands_db.map(|v| round(v, 2)),
            "widths": self.widths.map(|v| crate::opt(v, 4)),
        })
    }
}

/// One window every 10 ms. Power is mean square per channel, added with
/// equal weight. Side power retains phase information that mono folds lose.
struct Frame {
    bands: Vec<f64>,
    groups: [f64; GROUPS],
    side: [f64; GROUPS],
    power: f64,
    moment: f64,
}

struct Survey {
    profile: Profile,
    frames: Vec<Frame>,
}

fn silent() -> Survey {
    Survey {
        profile: Profile {
            silent: true,
            level_db: -200.0,
            peak_db: -200.0,
            onset_ms: 0.0,
            attack_ms: 0.0,
            brightness_hz: 0.0,
            width: 0.0,
            high_db: -200.0,
            flutter_db: 0.0,
            bands_db: [-200.0; GROUPS],
            widths: [None; GROUPS],
        },
        frames: Vec::new(),
    }
}

/// Stereo STFT, fixed 40 ms Hann windows across sample rates. Integrate
/// each bin once, splitting its power linearly on the ERB-number scale.
fn frames(left: &[f64], right: &[f64], rate: usize, limit_hz: f64) -> Vec<Frame> {
    let n = rate * 40 / 1000;
    let fft = Stft::new(n, n.next_power_of_two());
    let bin = fft.bin_hz(rate as f64);
    let scale = 1.0 / (fft.fft_len as f64 * fft.window.iter().map(|v| v * v).sum::<f64>());
    let centres = hearing::centres();
    let bins: Vec<_> = (0..=(limit_hz / bin).floor() as usize)
        .map(|k| {
            let hz = k as f64 * bin;
            let erb = (hearing::cam(hz) - hearing::cam(centres[0]))
                .clamp(0.0, (centres.len() - 1) as f64);
            let i = (erb as usize).min(centres.len() - 2);
            let g = hearing::GROUPS
                .iter()
                .position(|&(_, upper)| hz < upper)
                .unwrap();
            let weight = if k == 0 || 2 * k == fft.fft_len {
                0.5
            } else {
                1.0
            };
            (hz, i, erb - i as f64, g, weight * scale)
        })
        .collect();
    let mut a = Vec::new();
    let mut b = Vec::new();
    let count = (left.len() * 1000).div_ceil(rate * HOP_MS);
    (0..count)
        .map(|t| {
            let offset = (t * HOP_MS * rate / 1000) as isize - (n / 2) as isize;
            fft.spectrum(left, offset, &mut a);
            fft.spectrum(right, offset, &mut b);
            let mut f = Frame {
                bands: vec![0.0; centres.len()],
                groups: [0.0; GROUPS],
                side: [0.0; GROUPS],
                power: 0.0,
                moment: 0.0,
            };
            for (k, &(hz, i, mix, g, norm)) in bins.iter().enumerate() {
                let p = norm * (a[k].norm_sqr() + b[k].norm_sqr());
                f.bands[i] += (1.0 - mix) * p;
                f.bands[i + 1] += mix * p;
                f.groups[g] += p;
                f.side[g] += norm * 0.5 * (a[k] - b[k]).norm_sqr();
                f.power += p;
                f.moment += hz * p;
            }
            f
        })
        .collect()
}

// Compare each band against its log-linear envelope 20 ms either side.
// Ignore the onset, release into silence and very weak bands. A steady
// decay contributes little. A band switching off and back on contributes
// even if its middle frame is empty.
fn variation(frames: &[Frame], floor: f64) -> f64 {
    let (mut total, mut weight) = (0.0, 0.0);
    for w in frames.windows(5).skip(8) {
        if w[0].power.min(w[4].power) < floor {
            continue;
        }
        for i in 0..w[0].bands.len() {
            let p = (w[0].bands[i] * w[4].bands[i]).sqrt();
            if p > floor {
                let delta = (db_power(w[2].bands[i]) - db_power(p)).abs();
                total += p * delta.min(30.0);
                weight += p;
            }
        }
    }
    total / weight.max(1e-20)
}

fn survey(audio: &Audio, limit_hz: f64) -> Survey {
    let rate = audio.rate as usize;
    if !(8000..=384000).contains(&rate) || audio.left.len() != audio.right.len() {
        return silent();
    }
    let peak_at = |i: usize| f64::from(audio.left[i].abs().max(audio.right[i].abs()));
    let len = audio.left.len();
    let gate = 10f64.powf(SILENCE_DB / 20.0);
    let Some(first) = (0..len).find(|&i| peak_at(i) > gate) else {
        return silent();
    };
    let span = rate * LIMIT_MS / 1000;
    let max = |from, to| (from..to).map(peak_at).fold(0.0, f64::max);
    let peak = max(first, (first + span).min(len));
    let start = (first..len)
        .find(|&i| peak_at(i) >= peak * 0.03162278)
        .unwrap_or(first);
    let end = (start + span).min(len);
    // Match attack::measure's 150 ms front. For a modulated instrument a
    // later swell can easily exceed its first attack. Pick the first peak
    // within 9 dB of the strongest that holds to within 1 dB for 20 ms.
    // Include the full local plateau when setting the 90% threshold.
    let rise_end = (start + rate * 150 / 1000).min(end);
    let front = max(start, rise_end);
    let mut top = front;
    for t in (start..rise_end).step_by(rate / 1000) {
        let crest = max(t, (t + rate / 1000).min(rise_end));
        if crest > 0.355 * front {
            let plateau = max(t, (t + rate / 50).min(rise_end));
            if plateau < crest * 1.122 {
                top = plateau;
                break;
            }
        }
    }
    let rise = |part: f64| {
        (start..rise_end)
            .find(|&i| peak_at(i) >= top * part)
            .unwrap_or(start)
    };
    let samples = |channel: &[f32]| {
        channel[start..end]
            .iter()
            .copied()
            .map(f64::from)
            .collect::<Vec<_>>()
    };
    let (left, right) = (samples(&audio.left), samples(&audio.right));
    if left.iter().chain(&right).any(|v| !v.is_finite()) {
        return silent();
    }
    let frames = frames(&left, &right, rate, limit_hz.min(rate as f64 / 2.0));
    let max_p = frames.iter().map(|f| f.power).fold(0.0, f64::max);
    if db_power(max_p) < SILENCE_DB {
        return silent();
    }
    let floor = max_p * 1e-4;
    let mut groups = [0.0; GROUPS];
    let mut side = [0.0; GROUPS];
    let (mut count, mut power, mut moment) = (0, 0.0, 0.0);
    for f in frames.iter().filter(|f| f.power >= floor) {
        count += 1;
        power += f.power;
        moment += f.moment;
        for g in 0..GROUPS {
            groups[g] += f.groups[g];
            side[g] += f.side[g];
        }
    }
    let bands_db = groups.map(|p| db_power(p / power));
    let profile = Profile {
        silent: false,
        level_db: db_power(power / count as f64),
        peak_db: db_amplitude(max(start, end)),
        onset_ms: 1000.0 * start as f64 / rate as f64,
        attack_ms: 1000.0 * (rise(0.9) - rise(0.1)) as f64 / rate as f64,
        brightness_hz: moment / power,
        width: (side.iter().sum::<f64>() / power).clamp(0.0, 1.0),
        high_db: bands_db[4],
        flutter_db: variation(&frames, floor),
        bands_db,
        widths: std::array::from_fn(|i| {
            (bands_db[i] > -40.0).then(|| (side[i] / groups[i]).clamp(0.0, 1.0))
        }),
    };
    Survey { profile, frames }
}

/// Characterize the attack, active level, distribution of energy, stereo
/// image and short-term variation. Does not require a reference.
pub fn analyze(audio: &Audio) -> Profile {
    survey(audio, FOCUS_HZ).profile
}

/// A difference between two performances of the same short gesture. The
/// level and timing deltas are measured *before* alignment and matching.
/// All signed differences are render minus reference.
#[derive(Clone, Debug)]
pub struct Comparison {
    pub valid: bool,
    /// Sum of absolute differences in specific loudness divided by the
    /// reference sum, across ERBs and time. Zero is equal, no upper bound.
    pub distance: f64,
    pub level_db: f64,
    pub onset_ms: f64,
    pub findings: Vec<String>,
    pub render: Profile,
    pub reference: Profile,
    pub windows: [Option<f64>; 3],
    /// Share of reference specific loudness in cells with >6 dB loss and
    /// a corresponding reduction of at least 20% after masking.
    pub missing_share: f64,
    pub limit_hz: f64,
}

impl Comparison {
    pub fn to_json(&self) -> Value {
        let mut out = json!({
            "valid": self.valid, "findings": self.findings,
            "render": self.render.to_json(), "reference": self.reference.to_json(),
            "limit_ms": LIMIT_MS, "limit_hz": self.limit_hz,
        });
        if self.valid {
            out["distance"] = round(self.distance, 5);
            out["level_db"] = round(self.level_db, 2);
            out["onset_ms"] = round(self.onset_ms, 2);
            out["missing_share"] = round(self.missing_share, 5);
            out["windows"] = json!({
                "attack_0_50_ms": crate::opt(self.windows[0], 5),
                "early_50_300_ms": crate::opt(self.windows[1], 5),
                "sustain_300_2000_ms": crate::opt(self.windows[2], 5),
            });
        }
        out
    }
}

impl Survey {
    /// Match both to -22 dBFS active RMS. Playback level affects the
    /// hearing model, so keep it fixed across repeated tuning trials.
    fn bands(&self, frame: usize, count: usize) -> Vec<f64> {
        let gain = 10f64.powf((-22.0 - self.profile.level_db) / 10.0);
        match self.frames.get(frame) {
            Some(f) => f.bands.iter().map(|&v| v * gain).collect(),
            None => vec![0.0; count],
        }
    }
}

/// Align by the first crossing 30 dB below peak. No time stretching or
/// pitch correction. Include a disappearing tail by padding the shorter
/// signal with silence. Use only the bandwidth common to both clips.
pub fn compare(render: &Audio, reference: &Audio) -> Comparison {
    let limit_hz = FOCUS_HZ.min(f64::from(render.rate.min(reference.rate)) / 2.0);
    let a = survey(render, limit_hz);
    let b = survey(reference, limit_hz);
    let mut out = Comparison {
        valid: !a.profile.silent && !b.profile.silent,
        distance: 0.0,
        level_db: 0.0,
        onset_ms: 0.0,
        render: a.profile.clone(),
        reference: b.profile.clone(),
        windows: [None; 3],
        missing_share: 0.0,
        findings: Vec::new(),
        limit_hz,
    };
    if !out.valid {
        out.findings.push(
            match (a.profile.silent, b.profile.silent) {
                (true, true) => "Neither clip has a measurable signal.",
                (true, false) => "The render has no measurable signal.",
                _ => "The reference has no measurable signal.",
            }
            .to_string(),
        );
        return out;
    }
    let (r, x) = (&a.profile, &b.profile);
    out.level_db = r.level_db - x.level_db;
    out.onset_ms = r.onset_ms - x.onset_ms;
    let cs = hearing::centres();
    let mut error = [0.0; 3];
    let mut base = [0.0; 3];
    // Per stage and ERB, rank coherent changes by their specific loudness
    // contribution. Avoid calling a masked partial a missing frequency.
    let mut changes = vec![vec![0.0; cs.len()]; 3];
    for t in 0..a.frames.len().max(b.frames.len()) {
        let w = match t * HOP_MS {
            0..50 => 0,
            50..300 => 1,
            _ => 2,
        };
        let p = a.bands(t, cs.len());
        let q = b.bands(t, cs.len());
        let l = hearing::loudness(&p);
        let m = hearing::loudness(&q);
        for i in 0..cs.len() {
            let d = l[i] - m[i];
            error[w] += d.abs();
            base[w] += m[i];
            if p[i] < q[i] * 0.25 && l[i] < m[i] * 0.8 {
                out.missing_share += m[i];
                changes[w][i] += d;
            } else if p[i] > q[i] * 4.0 && m[i] < l[i] * 0.8 {
                changes[w][i] += d;
            }
        }
    }
    let weight = base.iter().sum::<f64>();
    if weight <= 1e-8 {
        out.valid = false;
        out.findings
            .push("The reference is below the hearing model's threshold.".into());
        return out;
    }
    out.distance = error.iter().sum::<f64>() / weight;
    out.missing_share /= weight;
    out.windows = std::array::from_fn(|i| (base[i] > weight * 1e-4).then(|| error[i] / base[i]));
    let mut ranked = Vec::new();
    for (w, delta) in changes.iter().enumerate() {
        if let Some((i, &d)) = delta
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        {
            if d.abs() > (weight * 0.002).max(base[w] * 0.01) {
                ranked.push((
                    d.abs(),
                    format!(
                        "{} energy near {:.0} Hz {}.",
                        if d < 0.0 { "Less" } else { "More" },
                        cs[i],
                        WINDOWS[w]
                    ),
                ));
            }
        }
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.findings
        .extend(ranked.into_iter().take(2).map(|(_, s)| s));
    let rise = r.attack_ms - x.attack_ms;
    if rise.abs() >= 8.0 {
        out.findings.push(format!(
            "The attack takes {:.0} ms {}.",
            rise.abs(),
            if rise > 0.0 { "longer" } else { "less" }
        ));
    }
    if let Some((i, diff)) = (0..GROUPS)
        .filter(|&i| r.bands_db[i].min(x.bands_db[i]) > -25.0)
        .filter_map(|i| Some((i, r.widths[i]? - x.widths[i]?)))
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    {
        if diff.abs() > 0.12 {
            out.findings.push(format!(
                "{} side energy in the {} Hz band.",
                if diff > 0.0 { "More" } else { "Less" },
                hearing::GROUP_NAMES[i]
            ));
        }
    }
    if (r.flutter_db - x.flutter_db).abs() > 1.5 {
        out.findings.push(format!(
            "{} rapid changes in band level after the attack.",
            if r.flutter_db > x.flutter_db {
                "Stronger"
            } else {
                "Weaker"
            }
        ));
    }
    if out.level_db.abs() >= 1.0 {
        out.findings.push(format!(
            "Active level {:+.1} dB before matching.",
            out.level_db
        ));
    }
    out
}
