//! Notes: each onset event becomes a segment (to the next event's rise)
//! with a pitch, a polyphony flag from a multi-pitch search, a velocity
//! proxy, the source's timbre (partials, inharmonicity, decay, brightness)
//! and, for clean single notes, a sample region for a sampled instrument.
//!
//! Pitch: a YIN contour over the settled part, cleaned of octave slips and
//! stray frames against its own running median (so a vibrato of a semitone
//! or more is one continuous contour, not an unstable pitch). Its centre is
//! the constant of a least-squares sinusoid-plus-line fit when the contour
//! swings periodically (a vibrato's centre over its cycles), else its mean;
//! a steady note's pitch is refined on a long spectrum. A note whose contour
//! moves is resampled along it before its spectrum is read ("de-vibrato"),
//! so its harmonics stand still: the multi-pitch search and the partials
//! then see one harmonic series, not a smear of sidebands.
//!
//! Multi-pitch search: spectral peaks are explained by harmonic series of
//! candidate fundamentals (each strong peak divided by 1-4). A candidate
//! counts only if its own fundamental is present, or its second harmonic is
//! and most of harmonics 2-8 are (so a chord's common sub-harmonic is not
//! mistaken for one low note). The best candidate (the highest among those
//! explaining nearly as much) is taken, its peaks removed, and the search
//! repeats on what is left.
use super::dsp::{db, hz_to_key, line_fit, median, smooth};
use super::onsets::Event;
use super::pitch::{partials, Partial, Spectrum, Yin};
use super::{Options, Signal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polyphony {
    Single,
    MonophonicVoice,
    Chord,
    Strum,
    Unclear,
}
impl Polyphony {
    pub fn name(self) -> &'static str {
        match self {
            Polyphony::Single => "single",
            Polyphony::MonophonicVoice => "monophonic_voice",
            Polyphony::Chord => "chord",
            Polyphony::Strum => "strum",
            Polyphony::Unclear => "unclear",
        }
    }
    pub fn monophonic(self) -> bool {
        matches!(self, Polyphony::Single | Polyphony::MonophonicVoice)
    }
}

#[derive(Clone, Debug)]
pub struct Pitch {
    pub hz: f64,
    pub key: i32,
    pub cents: f64,
    pub confidence: f64,
    /// Standard deviation of the pitch track over the note (cents).
    pub spread_cents: f64,
}
impl Pitch {
    pub fn from_hz(hz: f64, confidence: f64, spread_cents: f64) -> Self {
        let k = hz_to_key(hz);
        let key = k.round() as i32;
        Self {
            hz,
            key,
            cents: 100.0 * (k - key as f64),
            confidence,
            spread_cents,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Loop {
    pub start: f64,
    pub end: f64,
    pub correlation: f64,
    pub crossfade: f64,
}
#[derive(Clone, Debug)]
pub struct Region {
    /// Start and end in the recording (seconds).
    pub start: f64,
    pub end: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub root_key: i32,
    pub cents: f64,
    /// "noise_floor", "next_note" or "end_of_file".
    pub ends_in: &'static str,
    /// How far (dB) the note had fallen from its peak at the region's end.
    pub decayed_db: f64,
    pub loop_points: Option<Loop>,
    pub not_loopable: Option<String>,
    /// The previous note is still audible at the start (dB below this
    /// note's peak), when it is within 40 dB.
    pub bleed_db: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Timbre {
    /// Partials relative to the note's strongest (dB), by harmonic number.
    pub partials: Vec<Partial>,
    pub inharmonicity: f64,
    /// Spectral centroid over the first 50 ms and over the settled part.
    pub attack_centroid_hz: f64,
    pub centroid_hz: f64,
    /// Decay rate of the settled part (dB per second; 0 = sustained) and
    /// the T60 it implies.
    pub decay_db_per_s: f64,
    pub t60: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Note {
    pub index: usize,
    pub event: Event,
    /// Segment end: the next event's rise, or the end of the recording.
    pub end: f64,
    pub polyphony: Polyphony,
    pub pitch: Option<Pitch>,
    /// Every pitch the multi-pitch search found (Hz), strongest first.
    pub pitches: Vec<f64>,
    /// Share of the segment's spectral peak power the first pitch explains.
    pub explained: f64,
    /// The stretch (seconds) the pitch was read over, and whether it came
    /// from the fundamental's spectrum (a weighted average over it).
    pub pitch_window: Option<(f64, f64)>,
    pub velocity: f64,
    pub timbre: Option<Timbre>,
    pub region: Option<Region>,
    pub why_no_sample: Option<String>,
}

/// `noise_db` is the noise floor when it was measured on true quiet (not
/// on a note's tail); sample regions end there.
pub fn analyze(sig: &Signal, events: &[Event], noise_db: f64, options: &Options) -> Vec<Note> {
    let rate = sig.rate;
    let yin = Yin::new(rate, options.min_hz, options.max_hz);
    let seconds = sig.seconds();
    let env = sig.power_envelope(0.01, 0.02); // 10 ms hop
    let env_db: Vec<f64> = env.iter().map(|p| db(*p)).collect();
    let loudest = events.iter().map(|e| e.peak_db).fold(f64::MIN, f64::max);
    let bright = bright_envelope(sig);
    let mut notes = Vec::new();
    for (i, e) in events.iter().enumerate() {
        let end = events.get(i + 1).map_or(seconds, |n| n.rise);
        let settled = (e.peak + 0.03).max(e.attacks.last().copied().unwrap_or(e.peak) + 0.03);
        let track_end = end.min(settled + 1.5);
        let frames: Vec<_> = yin
            .track(&sig.mono, settled, track_end - 0.022, 0.01)
            .into_iter()
            .filter(|f| f.hz.is_finite() && f.aperiodicity <= 0.3)
            .collect();
        let velocity = (0.1 + 0.9 * (1.0 + (e.peak_db - loudest) / 36.0)).clamp(0.05, 1.0);
        let mut note = Note {
            index: i,
            event: e.clone(),
            end,
            polyphony: Polyphony::Unclear,
            pitch: None,
            pitches: Vec::new(),
            explained: 0.0,
            pitch_window: None,
            velocity,
            timbre: None,
            region: None,
            why_no_sample: None,
        };
        // Long spectrum of the settled part, resampled along the pitch
        // contour when it moves (so a vibrato's harmonics stand still).
        let a = (settled * rate) as usize;
        let b = ((end - 0.005) * rate).max(0.0) as usize;
        let shape = contour(&frames);
        let warped = b > a && shape.as_ref().is_some_and(Contour::moves);
        let segment: Vec<f64> = match &shape {
            Some(c) if warped => {
                let window = (b - a).min(65536) as f64 / rate;
                let reference = c.weighted_mean(settled, settled + window);
                devibrato(&sig.mono[a..b], rate, settled, c, reference)
            }
            _ if b > a => sig.mono[a..b].to_vec(),
            _ => Vec::new(),
        };
        let spectrum = (segment.len() > 2048).then(|| Spectrum::new(&segment, rate, 16384, 2));
        let Some(spectrum) = spectrum else {
            note.why_no_sample = Some("the note is too short to analyze (under 45 ms)".into());
            notes.push(note);
            continue;
        };
        let search = multi_pitch(&spectrum, options, sig.nyquist);
        note.pitches = search.pitches.clone();
        note.explained = search.explained;
        // The main pitch: the contour's centre, refined on the long
        // spectrum when the note holds still or was resampled to hold still
        // (the resampled fundamental sits at the true centre even where
        // YIN's contour is a few cents off: the resampling takes the
        // contour's own swing out, its offset cancels in the mean).
        if let Some(c) = &shape {
            let hz = c.centre_hz();
            let (confidence, spread) = (c.confidence(), c.spread);
            let (_, inh, parts) = partials(&spectrum, hz, 24, sig.nyquist);
            // The fundamental's own frequency over up to 1.4 s, so slow
            // pitch wobble averages out.
            let long = Spectrum::new(&segment, rate, 65536, 2);
            let (refined, _, _) = partials(&long, hz, 6, sig.nyquist);
            let off = 1200.0 * (refined / hz).log2();
            let f0 = if off.abs() < 50.0 && (spread <= 8.0 || warped) {
                note.pitch_window = Some((settled, settled + (b - a).min(65536) as f64 / rate));
                refined
            } else {
                hz
            };
            note.pitch = Some(Pitch::from_hz(f0, confidence.clamp(0.0, 1.0), spread));
            let strongest = parts.iter().map(|p| p.db).fold(f64::MIN, f64::max);
            let centroid = |x: &[f64]| {
                let s = Spectrum::new(x, rate, 4096, 1);
                let (mut num, mut den) = (0.0, 0.0);
                for (k, v) in s.db.iter().enumerate() {
                    let p = 10f64.powf(v / 10.0);
                    num += p * k as f64 * s.bin_hz;
                    den += p;
                }
                if den > 0.0 {
                    num / den
                } else {
                    f64::NAN
                }
            };
            let att_a = (e.onset * rate) as usize;
            let att_b = ((e.onset + 0.05) * rate) as usize;
            let (slope, t60) = decay_rate(&env_db, settled, end, noise_db);
            note.timbre = Some(Timbre {
                partials: parts
                    .iter()
                    .map(|p| Partial {
                        k: p.k,
                        hz: p.hz,
                        db: p.db - strongest,
                    })
                    .collect(),
                inharmonicity: inh,
                attack_centroid_hz: centroid(
                    &sig.mono[att_a.min(sig.mono.len())..att_b.min(sig.mono.len())],
                ),
                centroid_hz: centroid(&sig.mono[a..b]),
                decay_db_per_s: slope,
                t60,
            });
        }
        // Polyphony. The bright envelope's separate rises are a strum's
        // strings only when the note holds several pitches (a single note's
        // level swings, a vibrato sweeping formants, are not new attacks).
        let rises = rises(&bright, e.rise - 0.01, (e.peak + 0.2).min(end));
        let spread_s = rises.last().unwrap_or(&e.onset) - rises.first().unwrap_or(&e.onset);
        let polyphonic = search.pitches.len() >= 2;
        if polyphonic && rises.len() > e.attacks.len() {
            note.event.attacks = rises.clone();
        }
        note.polyphony = match (&note.pitch, polyphonic) {
            (_, true) if rises.len() >= 3 && spread_s >= 0.02 => Polyphony::Strum,
            (_, true) => Polyphony::Chord,
            (Some(p), false) if p.confidence >= 0.4 && search.explained >= 0.5 => {
                let sustained = note
                    .timbre
                    .as_ref()
                    .is_some_and(|t| t.decay_db_per_s > -6.0);
                if p.spread_cents >= 8.0 && sustained {
                    Polyphony::MonophonicVoice
                } else {
                    Polyphony::Single
                }
            }
            _ => Polyphony::Unclear,
        };
        if polyphonic {
            // A chord's main pitch is its lowest found note.
            if let Some(low) = search.pitches.iter().copied().reduce(f64::min) {
                let conf = note.pitch.as_ref().map_or(0.3, |p| p.confidence * 0.5);
                note.pitch = Some(Pitch::from_hz(low, conf, f64::NAN));
            }
        }
        // Sample region.
        match (&note.pitch, note.polyphony.monophonic()) {
            (Some(p), true) if p.confidence >= 0.5 => {
                note.region = Some(region(
                    sig, &env_db, e, end, i, events, noise_db, p, options,
                ));
                if let Some(r) = &note.region {
                    if r.decayed_db < 20.0 && r.ends_in == "next_note" {
                        note.why_no_sample = Some(format!(
                            "the next note starts {:.0} dB after this one's peak; the sample is short",
                            r.decayed_db
                        ));
                    }
                }
            }
            (_, true) => {
                note.why_no_sample = Some("the pitch is not clear enough for a sample".into())
            }
            _ => {
                note.why_no_sample = Some(format!(
                    "{}: the notes overlap, so there is no clean sample",
                    note.polyphony.name()
                ))
            }
        }
        notes.push(note);
    }
    notes
}

/// A note's pitch contour (YIN frames, cents re A4) cleaned of octave
/// slips and stray frames, and the model it follows: a constant, or a
/// constant, a line and a sinusoid when it swings periodically (vibrato).
struct Contour {
    t: Vec<f64>,
    cents: Vec<f64>,
    /// The centre (cents re A4): a vibrato's over its cycles, else the mean
    /// of the frames within 25 cents of the median.
    centre: f64,
    /// Standard deviation about the mean (cents).
    spread: f64,
    /// Share of all the frames within 25 cents of the model.
    stability: f64,
    /// The contour swings periodically (a vibrato fit explains it).
    periodic: bool,
    /// Median YIN aperiodicity of the kept frames.
    aperiodicity: f64,
    /// RMS step between neighbouring frames over the spread.
    roughness: f64,
}
impl Contour {
    fn centre_hz(&self) -> f64 {
        440.0 * 2f64.powf(self.centre / 1200.0)
    }
    /// How sure the pitch is: periodic frames that follow the model.
    fn confidence(&self) -> f64 {
        ((1.0 - self.aperiodicity) * self.stability).clamp(0.0, 1.0)
    }
    /// A vibrato wider than the long spectrum resolves (8 cents, where the
    /// note's partials start to smear into sidebands), followed closely and
    /// smoothly: frame-to-frame steps well under the spread (about 0.35 of
    /// it for a 5.5 Hz vibrato, 1.4 for frames that scatter at random).
    fn moves(&self) -> bool {
        self.periodic
            && self.spread > 8.0
            && self.stability >= 0.8
            && self.t.len() >= 8
            && self.roughness < 0.8
    }
    /// The Blackman-Harris-weighted mean (cents) over `[from, to]`: the
    /// weighting the long spectrum gives a note's pitch.
    fn weighted_mean(&self, from: f64, to: f64) -> f64 {
        let k = 200;
        let (mut num, mut den) = (0.0, 0.0);
        for i in 0..k {
            let x = i as f64 / (k - 1) as f64;
            let ph = 2.0 * std::f64::consts::PI * x;
            let w = 0.35875 - 0.48829 * ph.cos() + 0.14128 * (2.0 * ph).cos()
                - 0.01168 * (3.0 * ph).cos();
            num += w * self.at(from + x * (to - from));
            den += w;
        }
        num / den
    }
    /// Cents at `t` (linear between frames, held beyond the ends).
    fn at(&self, t: f64) -> f64 {
        let n = self.t.len();
        if t <= self.t[0] {
            return self.cents[0];
        }
        if t >= self.t[n - 1] {
            return self.cents[n - 1];
        }
        let j = self.t.partition_point(|&x| x <= t).max(1);
        let (t0, t1) = (self.t[j - 1], self.t[j]);
        let u = (t - t0) / (t1 - t0).max(1e-12);
        self.cents[j - 1] + u * (self.cents[j] - self.cents[j - 1])
    }
}

/// The contour of `frames`: frames more than 300 cents from the note's
/// median are another branch (an octave or a fifth slip, which can last
/// several frames) and are dropped; each remaining frame is then held
/// against the running median of seven (70 ms) and dropped more than 60
/// cents off it, a stray (a vibrato of ±150 cents at 8 Hz moves under 45
/// cents off its running median).
fn contour(frames: &[super::pitch::Frame]) -> Option<Contour> {
    if frames.len() < 3 {
        return None;
    }
    let all: Vec<f64> = frames
        .iter()
        .map(|f| 1200.0 * (f.hz / 440.0).log2())
        .collect();
    let n = all.len();
    let m = median(&all);
    let branch: Vec<usize> = (0..n).filter(|&i| (all[i] - m).abs() < 300.0).collect();
    let on: Vec<f64> = branch.iter().map(|&i| all[i]).collect();
    let keep: Vec<usize> = (0..branch.len())
        .filter(|&j| {
            let local = median(&on[j.saturating_sub(3)..(j + 4).min(on.len())]);
            (on[j] - local).abs() < 60.0
        })
        .map(|j| branch[j])
        .collect();
    if keep.len() < 3 {
        return None;
    }
    let t: Vec<f64> = keep.iter().map(|&i| frames[i].t).collect();
    let cents: Vec<f64> = keep.iter().map(|&i| all[i]).collect();
    let mean = cents.iter().sum::<f64>() / cents.len() as f64;
    let spread =
        (cents.iter().map(|c| (c - mean).powi(2)).sum::<f64>() / cents.len() as f64).sqrt();
    let aperiodicity = median(
        &keep
            .iter()
            .map(|&i| frames[i].aperiodicity)
            .collect::<Vec<_>>(),
    );
    let steps: Vec<f64> = (1..t.len())
        .filter(|&j| t[j] - t[j - 1] < 0.015)
        .map(|j| (cents[j] - cents[j - 1]).powi(2))
        .collect();
    let roughness = if steps.is_empty() || spread <= 0.0 {
        f64::INFINITY
    } else {
        (steps.iter().sum::<f64>() / steps.len() as f64).sqrt() / spread
    };
    let periodic = periodic_fit(&t, &cents);
    let (centre, model): (f64, Box<dyn Fn(f64) -> f64>) = match periodic {
        Some(p) => (p.centre, Box::new(move |x| p.at(x))),
        None => {
            let mk = median(&cents);
            let near: Vec<f64> = cents
                .iter()
                .copied()
                .filter(|c| (c - mk).abs() < 25.0)
                .collect();
            let c = if near.is_empty() {
                mk
            } else {
                near.iter().sum::<f64>() / near.len() as f64
            };
            (c, Box::new(move |_| c))
        }
    };
    let close = (0..n)
        .filter(|&i| (all[i] - model(frames[i].t)).abs() < 25.0)
        .count();
    if std::env::var_os("NOTE_CAPTURE_DEBUG").is_some() {
        eprintln!(
            "contour {:.2}-{:.2} s: {} of {n} frames, {close} on the model, centre {centre:.2} spread {spread:.1} roughness {roughness:.2} periodic {}",
            t[0],
            t[t.len() - 1],
            t.len(),
            periodic.is_some()
        );
    }
    Some(Contour {
        t,
        cents,
        centre,
        spread,
        stability: close as f64 / n as f64,
        periodic: periodic.is_some(),
        aperiodicity,
        roughness,
    })
}

/// A periodic swing: `c = m + s (t - tm) + a sin(2 pi f t) + b cos(2 pi f
/// t)` at the best f in 3-9 Hz.
#[derive(Clone, Copy)]
struct Swing {
    centre: f64,
    slope: f64,
    tm: f64,
    f: f64,
    a: f64,
    b: f64,
}
impl Swing {
    fn at(&self, t: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * self.f * t;
        self.centre + self.slope * (t - self.tm) + self.a * w.sin() + self.b * w.cos()
    }
}

/// The swing, when its sinusoid is at least 3 cents and explains at least
/// half of what a line leaves. Its constant is the centre: a mean over a
/// fraction of a cycle leans toward the extreme the note happens to dwell
/// on; the fitted constant does not.
fn periodic_fit(t: &[f64], c: &[f64]) -> Option<Swing> {
    if t.len() < 12 {
        return None;
    }
    let tm = t.iter().sum::<f64>() / t.len() as f64;
    let x: Vec<f64> = t.iter().map(|v| v - tm).collect();
    let rss = |basis: &[Vec<f64>]| -> Option<(Vec<f64>, f64)> {
        let p = super::dsp::least_squares(basis, c)?;
        let r = (0..c.len())
            .map(|i| {
                let fit: f64 = basis.iter().zip(&p).map(|(b, q)| b[i] * q).sum();
                (c[i] - fit).powi(2)
            })
            .sum();
        Some((p, r))
    };
    let line = vec![vec![1.0; t.len()], x.clone()];
    let (_, r0) = rss(&line)?;
    let mut best: Option<(f64, Vec<f64>, f64)> = None;
    let mut f = 3.0;
    while f <= 9.0 + 1e-9 {
        let w = 2.0 * std::f64::consts::PI * f;
        let mut basis = line.clone();
        basis.push(t.iter().map(|v| (w * v).sin()).collect());
        basis.push(t.iter().map(|v| (w * v).cos()).collect());
        if let Some((p, r)) = rss(&basis) {
            if best.as_ref().is_none_or(|b| r < b.2) {
                best = Some((f, p, r));
            }
        }
        f += 0.05;
    }
    let (f, p, r) = best?;
    let amplitude = (p[2] * p[2] + p[3] * p[3]).sqrt();
    (amplitude >= 3.0 && r < 0.5 * r0).then_some(Swing {
        centre: p[0],
        slope: p[1],
        tm,
        f,
        a: p[2],
        b: p[3],
    })
}

/// `x` (starting at `start` seconds) resampled along the contour so the
/// pitch holds still: output sample n reads the input at s_n with
/// s_(n+1) = s_n + 1 / r(s_n), r the contour's ratio to `reference` cents
/// (four-point cubic interpolation). The output's pitch is then the
/// reference plus the contour's error; with the reference the contour's
/// own weighted mean, the error's mean cancels and the long spectrum reads
/// the true pitch's weighted mean, as it does on a note left alone.
fn devibrato(x: &[f64], rate: f64, start: f64, c: &Contour, reference: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(x.len());
    let mut s = 0.0f64;
    while s < (x.len() - 3) as f64 {
        let k = s.floor() as usize;
        let f = s - k as f64;
        let p0 = if k == 0 { x[0] } else { x[k - 1] };
        let (p1, p2, p3) = (x[k], x[k + 1], x[k + 2]);
        out.push(
            p1 + 0.5
                * f
                * (p2 - p0
                    + f * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + f * (3.0 * (p1 - p2) + p3 - p0))),
        );
        let r = 2f64.powf((c.at(start + s / rate) - reference) / 1200.0);
        s += 1.0 / r;
    }
    out
}

/// The 1-6 kHz level (dB) every millisecond, smoothed over 4 ms: each
/// string of a strum brings its own bright pick transient.
fn bright_envelope(sig: &Signal) -> Vec<f64> {
    let rate = sig.rate;
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let hp = super::dsp::Biquad::highpass(rate, 1000.0, q).run(&sig.mono);
    let band = super::dsp::Biquad::lowpass(rate, 6000.0, q).run(&hp);
    let hop = (rate / 1000.0) as usize;
    let e: Vec<f64> = band
        .chunks(hop)
        .map(|c| c.iter().map(|v| v * v).sum::<f64>() / c.len() as f64)
        .collect();
    smooth(&e, 4).iter().map(|v| db(*v)).collect()
}
/// Separate attacks (seconds) on the bright envelope within [from, to]:
/// local maxima rising at least 3 dB above the lowest level since the last
/// and reaching within 2 dB of the loudest so far (a new pick, not the
/// beating of strings already sounding).
fn rises(env: &[f64], from: f64, to: f64) -> Vec<f64> {
    let a = (from.max(0.0) * 1000.0) as usize;
    let b = ((to * 1000.0) as usize).min(env.len());
    let mut out = Vec::new();
    if b <= a + 8 {
        return out;
    }
    let mut low = env[a];
    let mut last = 0usize;
    let mut high = f64::MIN;
    for i in a + 3..b.saturating_sub(3) {
        low = low.min(env[i]);
        let peak = (i - 3..=i + 3).all(|j| env[j] <= env[i]);
        if peak && env[i] - low >= 3.0 && env[i] >= high - 2.0 && (out.is_empty() || i >= last + 10)
        {
            out.push(i as f64 / 1000.0);
            last = i;
            low = env[i];
            high = high.max(env[i]);
        }
    }
    out
}

/// The decay rate (dB/s) of the envelope between `from` and `to` (its
/// first 10 dB, and no closer than 10 dB to the noise), and the T60 it
/// implies when it decays.
fn decay_rate(env_db: &[f64], from: f64, to: f64, noise_db: f64) -> (f64, Option<f64>) {
    let a = (from * 100.0) as usize;
    let b = ((to * 100.0) as usize).min(env_db.len());
    if b < a + 5 {
        return (f64::NAN, None);
    }
    let s = smooth(&env_db[a..b], 3);
    let peak = s.iter().copied().fold(f64::MIN, f64::max);
    let (xs, ys): (Vec<f64>, Vec<f64>) = s
        .iter()
        .enumerate()
        .take_while(|(_, v)| **v > noise_db + 10.0 && **v > peak - 10.0)
        .map(|(i, v)| (i as f64 / 100.0, *v))
        .unzip();
    if xs.len() < 5 {
        return (f64::NAN, None);
    }
    let slope = line_fit(&xs, &ys).0;
    (slope, (slope < -1.0).then(|| -60.0 / slope))
}

pub struct MultiPitch {
    pub pitches: Vec<f64>,
    /// The first pitch's share of the peak power.
    pub explained: f64,
}

/// Spectral peaks of a segment: (Hz, power).
fn peaks(s: &Spectrum, nyquist: f64) -> Vec<(f64, f64)> {
    let lo = (30.0 / s.bin_hz) as usize;
    let hi = ((nyquist.min(10000.0)) / s.bin_hz) as usize;
    let hi = hi.min(s.db.len() - 3);
    let max = s.db[lo..hi].iter().copied().fold(f64::MIN, f64::max);
    let reach = ((25.0 / s.bin_hz) as usize).max(4);
    let mut out = Vec::new();
    for k in lo.max(2)..hi {
        let v = s.db[k];
        if v < max - 50.0
            || v <= s.db[k - 1]
            || v < s.db[k + 1]
            || v < s.db[k - 2]
            || v < s.db[k + 2]
        {
            continue;
        }
        let a = k.saturating_sub(reach);
        let b = (k + reach + 1).min(s.db.len());
        if v < median(&s.db[a..b]) + 10.0 {
            continue;
        }
        let (p, level) = super::dsp::parabolic(&s.db, k);
        out.push(((k as f64 + p) * s.bin_hz, 10f64.powf(level / 10.0)));
    }
    out
}

/// Which `peaks` a harmonic series on `g` explains (indices), the
/// harmonic numbers matched and the stiffness used: the stiff-string series
/// (B from 0 to 8e-4) that explains the most power. Each harmonic takes the
/// strongest peak within its tolerance (a partial's sidebands or a split
/// peak beside it are not the partial).
fn series(peaks: &[(f64, f64)], g: f64) -> (Vec<usize>, Vec<usize>, f64) {
    let mut best = (Vec::new(), Vec::new(), 0.0, -1.0);
    for b in [-2e-4, -5e-5, 0.0, 1e-4, 3e-4, 8e-4] {
        // (k, peak index, power)
        let mut by_k: Vec<(usize, usize, f64)> = Vec::new();
        for (i, (f, p)) in peaks.iter().enumerate() {
            let Some(k) = harmonic(*f, g, b) else {
                continue;
            };
            match by_k.iter_mut().find(|e| e.0 == k) {
                Some(e) if *p > e.2 => *e = (k, i, *p),
                Some(_) => {}
                None => by_k.push((k, i, *p)),
            }
        }
        let power: f64 = by_k.iter().map(|e| e.2).sum();
        if power > best.3 * 1.02 {
            best = (
                by_k.iter().map(|e| e.1).collect(),
                by_k.iter().map(|e| e.0).collect(),
                b,
                power,
            );
        }
    }
    (best.0, best.1, best.2)
}

/// The harmonic number of the series on `g` (stiffness `b`) whose stretched
/// frequency lies within tolerance of `f`, if any (at most 30).
fn harmonic(f: f64, g: f64, b: f64) -> Option<usize> {
    let mut k = (f / g).round().max(1.0);
    for _ in 0..3 {
        k = (f / (g * (1.0 + b * k * k).sqrt())).round().max(1.0);
    }
    if k > 30.0 {
        return None;
    }
    let predicted = k * g * (1.0 + b * k * k).sqrt();
    let tol = (0.03 * g + 0.006 * f).min(0.35 * g);
    ((f - predicted).abs() <= tol).then_some(k as usize)
}

pub fn multi_pitch(s: &Spectrum, options: &Options, nyquist: f64) -> MultiPitch {
    let mut left = peaks(s, nyquist);
    let total: f64 = left.iter().map(|p| p.1).sum();
    let mut pitches = Vec::new();
    let mut explained = 0.0;
    for round in 0..6 {
        if left.is_empty() {
            break;
        }
        let mut order: Vec<usize> = (0..left.len()).collect();
        order.sort_by(|&a, &b| left[b].1.total_cmp(&left[a].1));
        let mut best: Vec<(f64, f64, usize)> = Vec::new(); // (g, power, matches)
        for &i in order.iter().take(10) {
            for d in 1..=4 {
                let g = left[i].0 / d as f64;
                if g < options.min_hz * 0.97 || g > options.max_hz * 1.03 {
                    continue;
                }
                let (idx, ks, _) = series(&left, g);
                let has = |k: usize| ks.contains(&k);
                let middle = (2..=8).filter(|k| has(*k)).count();
                let reachable = (2..=8)
                    .filter(|k| (*k as f64) * g < nyquist.min(10000.0))
                    .count();
                let valid =
                    has(1) || (has(2) && reachable > 0 && middle as f64 >= 0.6 * reachable as f64);
                if !valid {
                    continue;
                }
                let power: f64 = idx.iter().map(|&j| left[j].1).sum();
                // Refine g from the matched peaks.
                let g = {
                    let (num, den) = idx.iter().zip(&ks).fold((0.0, 0.0), |acc, (&j, &k)| {
                        (acc.0 + left[j].0 / k as f64 * left[j].1, acc.1 + left[j].1)
                    });
                    if den > 0.0 && ks.contains(&1) {
                        left[idx[ks.iter().position(|k| *k == 1).unwrap()]].0
                    } else if den > 0.0 {
                        num / den
                    } else {
                        g
                    }
                };
                best.push((g, power, idx.len()));
            }
        }
        let Some(max) = best.iter().map(|b| b.1).reduce(f64::max) else {
            break;
        };
        let (g, power, count) = best
            .iter()
            .filter(|b| b.1 >= 0.97 * max)
            .copied()
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
            .unwrap();
        let share = power / total.max(1e-300);
        let (_, matched, b) = series(&left, g);
        let own_fundamental = matched.contains(&1);
        if round == 0 {
            explained = share;
        } else if share < 0.1 || (share < 0.25 && (count < 2 || !own_fundamental)) {
            break;
        }
        if pitches
            .iter()
            .any(|p: &f64| (1200.0 * (g / p).log2()).abs() < 50.0)
        {
            break;
        }
        pitches.push(g);
        // Every peak at a matched harmonic goes, the partial's own
        // sidebands and split peaks with it.
        left.retain(|(f, _)| harmonic(*f, g, b).is_none_or(|k| !matched.contains(&k)));
    }
    MultiPitch { pitches, explained }
}

#[allow(clippy::too_many_arguments)]
fn region(
    sig: &Signal,
    env_db: &[f64],
    e: &Event,
    end: f64,
    i: usize,
    events: &[Event],
    noise_db: f64,
    pitch: &Pitch,
    options: &Options,
) -> Region {
    let seconds = sig.seconds();
    let start = (e.rise - 0.005)
        .max(if i > 0 { events[i - 1].peak } else { 0.0 })
        .max(0.0);
    let fade_in = (e.rise - start).clamp(0.0, 0.004);
    let floor = if noise_db.is_finite() {
        noise_db + 6.0
    } else {
        e.peak_db - 70.0
    };
    let s = smooth(env_db, 3);
    let at = |t: f64| ((t * 100.0) as usize).min(s.len().saturating_sub(1));
    let peak_db = s[at(e.peak)..=at((e.peak + 0.1).min(end))]
        .iter()
        .copied()
        .fold(f64::MIN, f64::max);
    // The search starts past the smoothing window: a note right after
    // digital silence would otherwise find the silence averaged into its
    // first frames and end at its own peak.
    let quiet = (at(e.peak) + 2..at(end)).find(|&k| s[k] <= floor);
    let (stop, ends_in) = match quiet {
        Some(k) => (((k as f64) / 100.0 + 0.05).min(end - 0.005), "noise_floor"),
        None if i + 1 < events.len() => (end - 0.005, "next_note"),
        None => (seconds, "end_of_file"),
    };
    let decayed_db = peak_db - s[at(stop.min(seconds - 0.001))];
    let duration = stop - start;
    let fade_out = match ends_in {
        "noise_floor" => (0.15 * duration).min(0.2),
        _ => (0.1 * duration).min(0.03),
    };
    let bleed = i
        .checked_sub(1)
        .map(|_| peak_db - s[at(start)])
        .filter(|d| *d < 40.0 && s[at(start)] > floor);
    let (loop_points, not_loopable) = find_loop(sig, env_db, e, stop - fade_out, pitch, options);
    Region {
        start,
        end: stop,
        fade_in,
        fade_out,
        root_key: pitch.key,
        cents: pitch.cents,
        ends_in,
        decayed_db,
        loop_points,
        not_loopable,
        bleed_db: bleed,
    }
}

/// A loop for a sustained note: a steady stretch (level within 3 dB/s, pitch
/// spread under 15 cents) where a whole number of periods matches itself.
fn find_loop(
    sig: &Signal,
    env_db: &[f64],
    e: &Event,
    stop: f64,
    pitch: &Pitch,
    _options: &Options,
) -> (Option<Loop>, Option<String>) {
    let a = e.peak + 0.15;
    if stop - a < 0.5 {
        return (None, Some("the note is too short to loop".into()));
    }
    let i = (a * 100.0) as usize;
    let j = ((stop * 100.0) as usize).min(env_db.len());
    let xs: Vec<f64> = (i..j).map(|k| k as f64 / 100.0).collect();
    let slope = line_fit(&xs, &env_db[i..j]).0;
    if slope.abs() > 3.0 {
        return (
            None,
            Some(format!(
                "it decays ({:.0} dB/s), so it is played whole, not looped",
                slope
            )),
        );
    }
    if pitch.spread_cents > 15.0 {
        return (
            None,
            Some(format!(
                "its pitch moves ({:.0} cents), so a loop would stick",
                pitch.spread_cents
            )),
        );
    }
    let rate = sig.source_rate;
    let x = &sig.source_mono;
    let period = rate / pitch.hz;
    let s0 = ((a + 0.3 * (stop - a)) * rate) as usize;
    // An upward zero crossing near s0.
    let s = (s0..s0 + period.ceil() as usize + 1)
        .find(|&k| k + 1 < x.len() && x[k] <= 0.0 && x[k + 1] > 0.0)
        .unwrap_or(s0);
    let n = (0.3 * pitch.hz).round().max(1.0);
    let e0 = s as f64 + n * period;
    let win = (2.0 * period).max(0.005 * rate) as usize;
    let half = win / 2;
    if (e0 + period) as usize + half >= (stop * rate) as usize || s < half {
        return (None, Some("the steady part is too short to loop".into()));
    }
    let corr = |p: usize, q: usize| -> (f64, f64) {
        let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
        for k in 0..win {
            let u = x[p - half + k];
            let v = x[q - half + k];
            xy += u * v;
            xx += u * u;
            yy += v * v;
        }
        (
            xy / (xx * yy).sqrt().max(1e-300),
            10.0 * (yy / xx.max(1e-300)).log10(),
        )
    };
    let (mut best, mut best_q, mut best_ratio) = (f64::MIN, 0usize, 0.0);
    let lo = (e0 - period / 2.0).floor() as usize;
    let hi = (e0 + period / 2.0).ceil() as usize;
    for q in lo..=hi {
        let (c, ratio) = corr(s, q);
        if c > best {
            (best, best_q, best_ratio) = (c, q, ratio);
        }
    }
    if best >= 0.98 && f64::abs(best_ratio) < 1.0 {
        (
            Some(Loop {
                start: s as f64 / rate,
                end: best_q as f64 / rate,
                correlation: best,
                crossfade: 0.02,
            }),
            None,
        )
    } else {
        (
            None,
            Some(format!(
                "no seamless loop (best match {:.2}, level change {:.1} dB)",
                best, best_ratio
            )),
        )
    }
}
