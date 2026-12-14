//! Piano study: measure a recorded grand note by note, and score a
//! synthesized note against its recording.
//!
//! The original research measured Salamander Grand V3 at every third key
//! from A0 to C8, velocity layers 3, 7, 11 and 15 of 16. Studies that need
//! the recordings take an external directory via `--samples` or
//! `NOTE_PIANO_ASSETS`. The stock synthesized piano reads its fitted tables.
//!
//! - [`analyze`] measures one take: the partial series and its
//!   inharmonicity, every partial's envelope (initial level, one- or
//!   two-stage decay, beating), the attack spectrum, the knock (what is left
//!   when the partials are taken out), the stereo image and the noise floor.
//! - [`compare`] scores a render against a recording of the same key and
//!   velocity: multi-resolution STFT distances, third-octave band
//!   envelopes, per-partial frequency, level and decay errors, the attack,
//!   loudness and stereo.
//! - [`study`] runs both over the whole set and writes the tables.
//!
//! Everything is offline and deterministic; nothing is played.
pub mod analyze;
pub mod arrival;
pub mod bass;
pub mod compare;
pub mod hearing;
pub mod partials;
pub mod residual;
pub mod study;

use crate::{audio_file, Audio};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One recording of the reference set.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    /// File stem, e.g. `Eb3v11`.
    pub name: String,
    pub midi: u8,
    /// Salamander velocity layer (1-16).
    pub layer: u8,
    pub path: PathBuf,
}
impl Take {
    /// The velocity the engine is asked for to play this layer (0..1).
    pub fn velocity(&self) -> f64 {
        f64::from(self.layer) / 16.0
    }
}

/// `A0v11` -> (21, 11). Note names A-G with an optional `b` or `#`.
pub fn parse_name(stem: &str) -> Option<(u8, u8)> {
    let (note, layer) = stem.split_once('v')?;
    let layer: u8 = layer.parse().ok()?;
    let mut chars = note.chars();
    let letter = chars.next()?;
    let base: i32 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = chars.collect();
    let (accidental, octave) = if let Some(o) = rest.strip_prefix('b') {
        (-1, o)
    } else if let Some(o) = rest.strip_prefix('#') {
        (1, o)
    } else {
        (0, rest.as_str())
    };
    let octave: i32 = octave.parse().ok()?;
    let midi = 12 * (octave + 1) + base + accidental;
    (0..=127).contains(&midi).then_some((midi as u8, layer))
}

/// Every `<note>v<layer>.flac` in `dir`, by key then layer.
pub fn reference_set(dir: &Path) -> Result<Vec<Take>, String> {
    if dir.as_os_str().is_empty() {
        return Err("this study requires external reference recordings; use --samples <dir> or NOTE_PIANO_ASSETS".into());
    }
    let mut takes = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("flac") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.starts_with("._") {
            continue;
        }
        if let Some((midi, layer)) = parse_name(stem) {
            takes.push(Take {
                name: stem.to_owned(),
                midi,
                layer,
                path,
            });
        }
    }
    takes.sort_by_key(|t| (t.midi, t.layer));
    Ok(takes)
}

/// Equal-tempered frequency (A4 = 440 Hz).
pub fn nominal_hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}

/// A note name for tables (`Eb3`).
pub fn note_name(midi: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(midi % 12)],
        i32::from(midi) / 12 - 1
    )
}

/// Register used by the summaries: bass A0-B2, middle C3-B5, treble C6-C8.
pub fn register(midi: u8) -> &'static str {
    match midi {
        0..=47 => "bass",
        48..=83 => "middle",
        _ => "treble",
    }
}

/// Stereo audio in f64 for analysis.
#[derive(Clone, Debug)]
pub struct Signal {
    pub rate: f64,
    pub left: Vec<f64>,
    pub right: Vec<f64>,
}
impl Signal {
    pub fn from_audio(audio: &Audio) -> Self {
        Self {
            rate: f64::from(audio.rate),
            left: audio.left.iter().map(|&v| f64::from(v)).collect(),
            right: audio.right.iter().map(|&v| f64::from(v)).collect(),
        }
    }
    pub fn read(path: &Path) -> Result<Self, String> {
        let audio = audio_file::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self::from_audio(&audio))
    }
    pub fn len(&self) -> usize {
        self.left.len()
    }
    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }
    pub fn seconds(&self) -> f64 {
        self.len() as f64 / self.rate
    }
    /// The same audio scaled by `gain`.
    pub fn scaled(&self, gain: f64) -> Self {
        Self {
            rate: self.rate,
            left: self.left.iter().map(|v| v * gain).collect(),
            right: self.right.iter().map(|v| v * gain).collect(),
        }
    }
    /// Frames `from..to` (clamped).
    pub fn slice(&self, from: usize, to: usize) -> Self {
        let to = to.min(self.len());
        let from = from.min(to);
        Self {
            rate: self.rate,
            left: self.left[from..to].to_vec(),
            right: self.right[from..to].to_vec(),
        }
    }
    /// Mean power of both channels over `from..to`.
    pub fn power(&self, from: usize, to: usize) -> f64 {
        let to = to.min(self.len());
        if to <= from {
            return 0.0;
        }
        let mut sum = 0.0;
        for i in from..to {
            sum += self.left[i] * self.left[i] + self.right[i] * self.right[i];
        }
        sum / (2 * (to - from)) as f64
    }
}

pub fn db(power: f64) -> f64 {
    10.0 * power.max(1e-20).log10()
}

/// The note's start: the first frame where either channel reaches 30 dB
/// under the take's peak. Renders and recordings are aligned by it.
pub fn onset(sig: &Signal) -> usize {
    let peak = sig
        .left
        .iter()
        .chain(&sig.right)
        .fold(0.0f64, |m, v| m.max(v.abs()));
    if peak == 0.0 {
        return 0;
    }
    let threshold = peak * 10f64.powf(-30.0 / 20.0);
    (0..sig.len())
        .find(|&i| sig.left[i].abs() >= threshold || sig.right[i].abs() >= threshold)
        .unwrap_or(0)
}

/// The last frame worth analysing. The shipped bank bounds tails at 18 s
/// (below C3), 12 s (below C5) and 8 s, with a 2 s fade at the end; a take
/// that long has its fade left out. A shorter take is the original sample's
/// own end; its last 10 % is left out.
pub fn usable_end(sig: &Signal) -> usize {
    let len = sig.len();
    let seconds = sig.seconds();
    let bounded = [8.0, 12.0, 18.0]
        .iter()
        .any(|&s| (seconds - s).abs() < 0.01);
    if bounded {
        len - (2.0 * sig.rate) as usize
    } else {
        len - len / 10
    }
}

/// A Hann-windowed STFT of one size, with its planner kept.
pub struct Stft {
    pub n: usize,
    pub window: Vec<f64>,
    /// Sum of the window: a sinusoid of amplitude A peaks at A * sum / 2.
    pub sum: f64,
    fft: Arc<dyn Fft<f64>>,
    pub fft_len: usize,
}
impl Stft {
    /// Window `n`, transform `fft_len >= n` (zero padding).
    pub fn new(n: usize, fft_len: usize) -> Self {
        assert!(fft_len >= n);
        let window: Vec<f64> = (0..n)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * (i as f64 + 0.5) / n as f64).cos())
            .collect();
        let sum = window.iter().sum();
        let fft = FftPlanner::new().plan_fft_forward(fft_len);
        Self {
            n,
            window,
            sum,
            fft,
            fft_len,
        }
    }
    /// The windowed spectrum of `x` with the window starting at `start`
    /// (frames outside `x` are zeros).
    #[allow(clippy::needless_range_loop)] // window and signal by one index
    pub fn spectrum(&self, x: &[f64], start: isize, buf: &mut Vec<Complex<f64>>) {
        buf.clear();
        buf.resize(self.fft_len, Complex::new(0.0, 0.0));
        for i in 0..self.n {
            let j = start + i as isize;
            if j >= 0 && (j as usize) < x.len() {
                buf[i].re = x[j as usize] * self.window[i];
            }
        }
        self.fft.process(buf);
    }
    /// Power spectrum of both channels (bins 0..=fft_len/2), scaled so a
    /// sinusoid of amplitude A in both channels reads A^2 at its peak.
    pub fn power(
        &self,
        sig: &Signal,
        start: isize,
        a: &mut Vec<Complex<f64>>,
        b: &mut Vec<Complex<f64>>,
    ) -> Vec<f64> {
        self.spectrum(&sig.left, start, a);
        self.spectrum(&sig.right, start, b);
        let scale = (2.0 / self.sum).powi(2) * 0.5;
        (0..=self.fft_len / 2)
            .map(|k| (a[k].norm_sqr() + b[k].norm_sqr()) * scale)
            .collect()
    }
    pub fn bin_hz(&self, rate: f64) -> f64 {
        rate / self.fft_len as f64
    }
}

/// The largest bin of `p` (a power spectrum) within `lo..=hi`, refined by a
/// parabola through the log powers: (frequency in bins, power).
pub fn peak(p: &[f64], lo: usize, hi: usize) -> Option<(f64, f64)> {
    let hi = hi.min(p.len().saturating_sub(2));
    let lo = lo.max(1);
    if hi < lo {
        return None;
    }
    let mut best = lo;
    for k in lo..=hi {
        if p[k] > p[best] {
            best = k;
        }
    }
    let (a, b, c) = (db(p[best - 1]), db(p[best]), db(p[best + 1]));
    let denom = a - 2.0 * b + c;
    let offset = if denom.abs() > 1e-12 {
        (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let level = b - 0.25 * (a - c) * offset;
    Some((best as f64 + offset, 10f64.powf(level / 10.0)))
}

/// Median of a slice (copied).
pub fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        0.5 * (v[m - 1] + v[m])
    }
}

/// Percentile (0-100) of a slice (copied), nearest rank.
pub fn percentile(values: &[f64], pct: f64) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let i = ((pct / 100.0) * (v.len() - 1) as f64).round() as usize;
    v[i.min(v.len() - 1)]
}

/// Third-octave band centres 25 Hz - 16 kHz.
pub fn third_octave_centres() -> Vec<f64> {
    (-16..=12)
        .map(|i| 1000.0 * 2f64.powf(f64::from(i) / 3.0))
        .collect()
}

/// Octave band centres 31.5 Hz - 16 kHz.
pub fn octave_centres() -> Vec<f64> {
    (-5..=4).map(|i| 1000.0 * 2f64.powf(f64::from(i))).collect()
}

/// Sum a power spectrum (bins of `bin_hz`) into bands with centres
/// `centres` and edges at `centre * 2^(+-width/2)` octaves.
pub fn band_powers(p: &[f64], bin_hz: f64, centres: &[f64], width: f64) -> Vec<f64> {
    centres
        .iter()
        .map(|&c| {
            let lo = (c * 2f64.powf(-width / 2.0) / bin_hz).ceil() as usize;
            let hi = ((c * 2f64.powf(width / 2.0) / bin_hz).floor() as usize).min(p.len() - 1);
            if hi < lo {
                0.0
            } else {
                p[lo..=hi].iter().sum()
            }
        })
        .collect()
}

/// Power-weighted spectral centroid between 20 Hz and 20 kHz.
pub fn centroid(p: &[f64], bin_hz: f64) -> f64 {
    let lo = (20.0 / bin_hz).ceil() as usize;
    let hi = ((20000.0 / bin_hz) as usize).min(p.len() - 1);
    let (mut num, mut den) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate().take(hi + 1).skip(lo) {
        num += k as f64 * bin_hz * v;
        den += v;
    }
    if den > 0.0 {
        num / den
    } else {
        f64::NAN
    }
}

/// Round a float for JSON tables.
pub fn r(v: f64, digits: i32) -> f64 {
    if !v.is_finite() {
        return v;
    }
    let s = 10f64.powi(digits);
    (v * s).round() / s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_parse() {
        assert_eq!(parse_name("A0v11"), Some((21, 11)));
        assert_eq!(parse_name("C4v3"), Some((60, 3)));
        assert_eq!(parse_name("Eb1v15"), Some((27, 15)));
        assert_eq!(parse_name("Gb7v7"), Some((102, 7)));
        assert_eq!(parse_name("C8v15"), Some((108, 15)));
        assert_eq!(parse_name("LICENSE"), None);
        assert_eq!(note_name(63), "Eb4");
    }
}
