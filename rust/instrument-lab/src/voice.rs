//! A synthetic singer: a deterministic sung line for silent tests and the
//! demo renders, so vocal chains are measured without a microphone.
//!
//! The voiced sound is additive and band-limited: every harmonic of the
//! glottal source below 0.45 of the rate, with the source's spectral slope
//! (brighter when sung louder), shaped by parallel formant resonances that
//! glide between vowels, plus a little breath. The pitch carries jitter,
//! glides between legato notes and a vibrato that blooms on held notes.
//! Consonants are shaped noise: sibilants ("s" near 7 kHz, "sh" near
//! 3.5 kHz), stops ("t", "k") and soft fricatives ("f", "h"). The line has
//! three phrases, soft, full and belted, so its loudness moves as a real
//! take's does. Every segment is labelled, so a test knows where the
//! vowels and the sibilants are.
use crate::Audio;
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use std::f64::consts::{PI, TAU};

/// What a stretch of the take is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// The steady part of a sung vowel (transitions excluded).
    Vowel,
    /// "s" and "sh".
    Sibilant,
    /// "t", "k", "f", "h".
    Consonant,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub sound: Sound,
    pub start: f64,
    pub end: f64,
}
/// A sung take and where its sounds are (seconds from its start).
#[derive(Clone, Debug)]
pub struct Take {
    pub audio: Audio,
    pub segments: Vec<Segment>,
}
impl Take {
    /// The spans of one kind of sound.
    pub fn spans(&self, sound: Sound) -> Vec<(f64, f64)> {
        self.segments
            .iter()
            .filter(|s| s.sound == sound)
            .map(|s| (s.start, s.end))
            .collect()
    }
    /// When the singing stops (the end of the last segment).
    pub fn last_sound(&self) -> f64 {
        self.segments.iter().map(|s| s.end).fold(0.0, f64::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vowel {
    Ah,
    Eh,
    Ee,
    Oh,
    Oo,
    Ay,
}
impl Vowel {
    /// Formant frequencies (F1-F4) and relative levels.
    fn formants(self) -> ([f64; 4], [f64; 4]) {
        match self {
            Self::Ah => ([730.0, 1090.0, 2440.0, 3400.0], [1.0, 0.55, 0.3, 0.18]),
            Self::Eh => ([530.0, 1840.0, 2480.0, 3500.0], [1.0, 0.5, 0.35, 0.2]),
            Self::Ee => ([300.0, 2290.0, 3010.0, 3700.0], [1.0, 0.35, 0.35, 0.22]),
            Self::Oh => ([570.0, 840.0, 2410.0, 3400.0], [1.0, 0.6, 0.2, 0.14]),
            Self::Oo => ([320.0, 870.0, 2240.0, 3400.0], [1.0, 0.35, 0.14, 0.1]),
            Self::Ay => ([660.0, 1720.0, 2410.0, 3400.0], [1.0, 0.5, 0.3, 0.18]),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Consonant {
    S,
    Sh,
    T,
    K,
    F,
    H,
}
impl Consonant {
    fn seconds(self) -> f64 {
        match self {
            Self::S => 0.15,
            Self::Sh => 0.14,
            Self::T => 0.03,
            Self::K => 0.035,
            Self::F => 0.09,
            Self::H => 0.06,
        }
    }
    fn sound(self) -> Sound {
        match self {
            Self::S | Self::Sh => Sound::Sibilant,
            _ => Sound::Consonant,
        }
    }
}
struct Syllable {
    onset: Option<Consonant>,
    vowel: Vowel,
    coda: Option<Consonant>,
    /// MIDI key of the sung note.
    key: f64,
    /// When the vowel starts (the onset consonant comes before it).
    start: f64,
    /// The vowel's length.
    length: f64,
    /// Vocal effort, dB (0 belted, -12 soft).
    level_db: f64,
}
const fn syl(
    onset: Option<Consonant>,
    vowel: Vowel,
    coda: Option<Consonant>,
    key: f64,
    start: f64,
    length: f64,
    level_db: f64,
) -> Syllable {
    Syllable {
        onset,
        vowel,
        coda,
        key,
        start,
        length,
        level_db,
    }
}

/// The line: "so soft and slow, this / she sings to me softly / stay close
/// to us", soft, then full, then belted.
fn line() -> Vec<Syllable> {
    use Consonant::*;
    use Vowel::*;
    let (soft, full, belt) = (-11.0, -5.0, 0.0);
    // Accents within a phrase, as a singer leans on some syllables and
    // throws others away.
    vec![
        syl(Some(S), Oh, None, 57.0, 0.35, 0.5, soft + 1.5),
        syl(Some(S), Oh, Some(F), 59.0, 1.0, 0.4, soft - 3.0),
        syl(None, Eh, None, 60.0, 1.55, 0.3, soft - 1.5),
        syl(Some(S), Oh, None, 62.0, 2.05, 0.95, soft + 3.0),
        syl(Some(F), Ee, Some(S), 60.0, 3.15, 0.45, soft - 2.0),
        syl(Some(Sh), Ee, None, 64.0, 4.45, 0.45, full + 1.0),
        syl(Some(S), Ee, Some(S), 65.0, 5.1, 0.5, full + 3.0),
        syl(Some(T), Oo, None, 64.0, 5.85, 0.3, full - 3.5),
        syl(None, Ee, None, 62.0, 6.2, 0.35, full - 2.0),
        syl(Some(S), Oh, Some(F), 64.0, 6.75, 1.1, full + 2.0),
        syl(Some(S), Ay, None, 67.0, 8.6, 0.55, belt - 2.0),
        syl(Some(K), Oh, Some(S), 69.0, 9.3, 0.65, belt),
        syl(Some(T), Oo, None, 67.0, 10.25, 0.28, belt - 4.0),
        syl(Some(H), Ah, Some(S), 64.0, 10.65, 1.05, belt - 1.0),
    ]
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}
fn biquad(kind: Kind, rate: f64, hz: f64, q: f64) -> Biquad {
    Biquad::new(Coefficients::rbj(kind, rate, hz.min(0.45 * rate), q, 0.0).unwrap())
}
/// A bandpass resonance's magnitude (1 at its centre, -6 dB/octave away).
fn resonance(f: f64, centre: f64, bandwidth: f64) -> f64 {
    let d = (f * f - centre * centre) / (bandwidth * f);
    1.0 / (1.0 + d * d).sqrt()
}

/// The Fourier series (complex c_k, k = 0..=count) of one period of the
/// glottal flow's derivative: a Rosenberg pulse, opening over 40 % of the
/// period, closing over the next 16 % and abruptly shut (the closure's step
/// is what gives a voice its bright, peaky edge).
fn glottal_spectrum(count: usize) -> Vec<(f64, f64)> {
    let n = 8192;
    let flow = |p: f64| {
        if p < 0.4 {
            0.5 * (1.0 - (PI * p / 0.4).cos())
        } else if p < 0.56 {
            (0.5 * PI * (p - 0.4) / 0.16).cos()
        } else {
            0.0
        }
    };
    let d: Vec<f64> = (0..n)
        .map(|i| (flow((i + 1) as f64 / n as f64) - flow(i as f64 / n as f64)) * n as f64)
        .collect();
    (0..=count)
        .map(|k| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in d.iter().enumerate() {
                let (s, c) = (TAU * k as f64 * i as f64 / n as f64).sin_cos();
                re += v * c;
                im -= v * s;
            }
            (re / n as f64, im / n as f64)
        })
        .collect()
}

/// The sung line at `rate`, scaled so its sample peak is `peak_db` dBFS.
/// Deterministic: the same arguments give the same samples.
pub fn sung_line(rate: u32, peak_db: f64) -> Take {
    let sr = f64::from(rate);
    let syllables = line();
    let seconds = 12.0;
    let n = (seconds * sr) as usize;
    let mut out = vec![0.0f64; n];
    let mut segments = Vec::new();
    let mut rng = Rng(0x5eed_1e55_cafe_f00d);

    // ---- Voiced sound: per-sample pitch, effort and formant targets.
    let at = |t: f64| (t * sr) as usize;
    // Envelope, pitch (Hz), effort (dB) and the vowel per sample, built from
    // the syllables with attack/release ramps and legato glides.
    let mut env = vec![0.0f64; n];
    let mut pitch = vec![0.0f64; n];
    let mut effort = vec![-60.0f64; n];
    let mut vowel_of = vec![Vowel::Ah; n];
    for (i, s) in syllables.iter().enumerate() {
        let hz = 440.0 * 2f64.powf((s.key - 69.0) / 12.0);
        let previous = i.checked_sub(1).map(|j| &syllables[j]);
        let legato =
            previous.is_some_and(|p| s.start - (p.start + p.length) < 0.25 && s.onset.is_none());
        let from_hz = match previous {
            Some(p) if legato => 440.0 * 2f64.powf((p.key - 69.0) / 12.0),
            _ => hz,
        };
        let (a, r) = (0.03, 0.07);
        let begin = at(s.start - 0.01);
        let end = at(s.start + s.length + r).min(n);
        for j in begin..end {
            let t = j as f64 / sr - s.start;
            let g = if t < a {
                0.5 - 0.5 * (PI * (t / a).max(0.0)).cos()
            } else if t > s.length {
                0.5 + 0.5 * (PI * ((t - s.length) / r).min(1.0)).cos()
            } else {
                1.0
            };
            // Each note leans in at its start (an accent that settles over
            // 80 ms), then swells a little into its held part.
            let accent = 1.0 + 0.45 * (-(t.max(0.0)) / 0.08).exp();
            let swell = accent * (1.0 + 0.12 * (t / s.length.max(0.1)).clamp(0.0, 1.0));
            if g * swell > env[j] {
                env[j] = g * swell;
                vowel_of[j] = s.vowel;
                effort[j] = s.level_db;
                let glide = (t / 0.06).clamp(0.0, 1.0);
                let f = from_hz * (hz / from_hz).powf(0.5 - 0.5 * (PI * glide).cos());
                // Vibrato blooms on notes held past 0.3 s.
                let depth = 35.0 * ((t - 0.3) / 0.35).clamp(0.0, 1.0);
                let vibrato = depth * (TAU * 5.6 * t + i as f64).sin();
                pitch[j] = f * 2f64.powf(vibrato / 1200.0);
            }
        }
        let steady = (s.start + 0.06, s.start + s.length - 0.04);
        if steady.1 > steady.0 {
            segments.push(Segment {
                sound: Sound::Vowel,
                start: steady.0,
                end: steady.1,
            });
        }
    }
    // Formant tracks glide between vowels (25 ms).
    let glide = (-1.0 / (0.025 * sr)).exp();
    let mut formant = Vowel::Ah.formants();
    let mut phase = 0.0f64;
    let mut jitter = 0.0f64;
    let max_harmonics = 120;
    let mut amps = vec![0.0f64; max_harmonics + 1];
    let pulse = glottal_spectrum(max_harmonics);
    let mut breath = biquad(Kind::Bandpass, sr, 4500.0, 0.5);
    let mut last_hz = 220.0;
    for j in 0..n {
        let target = vowel_of[j].formants();
        for k in 0..4 {
            formant.0[k] = target.0[k] + (formant.0[k] - target.0[k]) * glide;
            formant.1[k] = target.1[k] + (formant.1[k] - target.1[k]) * glide;
        }
        if env[j] <= 0.0 {
            continue;
        }
        if j % 16 == 0 {
            jitter = 0.95 * jitter + 0.05 * rng.next();
        }
        let hz = pitch[j].max(60.0) * (1.0 + 0.002 * jitter);
        // Effort: louder is brighter (a shallower extra tilt on the
        // source) and more ring in the singer's formant near 3 kHz.
        let e = ((effort[j] + 12.0) / 12.0).clamp(0.0, 1.0);
        let slope = 0.45 - 0.4 * e;
        // Harmonic amplitudes, refreshed every 32 samples or on a big move.
        if j % 32 == 0 || (hz / last_hz - 1.0).abs() > 0.01 {
            last_hz = hz;
            let count = ((0.45 * sr / hz) as usize).min(max_harmonics);
            for (k, amp) in amps.iter_mut().enumerate().skip(1) {
                if k > count {
                    *amp = 0.0;
                    continue;
                }
                let f = hz * k as f64;
                let mut shape = 0.015;
                for m in 0..4 {
                    let bw = [80.0, 100.0, 140.0, 200.0][m] + 0.04 * formant.0[m];
                    shape += formant.1[m] * resonance(f, formant.0[m], bw);
                }
                shape += (0.06 + 0.18 * e) * resonance(f, 3000.0, 600.0);
                *amp = 2.0 * shape / (k as f64).powf(slope);
            }
        }
        phase += hz / sr;
        phase -= phase.floor();
        // Each harmonic with the glottal pulse's own phase (so the
        // waveform keeps the pulse's sharp closure): Re(c_k e^{ikx}), with
        // e^{ikx} by repeated rotation.
        let x = TAU * phase;
        let (step_im, step_re) = x.sin_cos();
        let (mut re, mut im) = (step_re, step_im);
        let mut v = 0.0;
        for (amp, c) in amps.iter().zip(&pulse).skip(1) {
            if *amp == 0.0 {
                break;
            }
            v += amp * (c.0 * re - c.1 * im);
            let r = re * step_re - im * step_im;
            im = re * step_im + im * step_re;
            re = r;
        }
        let air = f64::from(breath.process(rng.next() as f32)) * (0.22 + 0.1 * (1.0 - e));
        let level = 10f64.powf(effort[j] / 20.0);
        out[j] += env[j] * level * (v + air);
    }

    // ---- Consonants: shaped noise before the vowel (onset) or after it
    // (coda).
    for s in &syllables {
        let level = 10f64.powf(s.level_db / 20.0);
        let mut place = |c: Consonant, start: f64| {
            let len = c.seconds();
            let (from, to) = (at(start).min(n), at(start + len).min(n));
            let mut filters: Vec<(Biquad, f64)> = match c {
                Consonant::S => vec![
                    (biquad(Kind::Bandpass, sr, 6800.0, 1.6), 1.0),
                    (biquad(Kind::Bandpass, sr, 8800.0, 2.0), 0.55),
                ],
                Consonant::Sh => vec![
                    (biquad(Kind::Bandpass, sr, 3300.0, 1.4), 1.0),
                    (biquad(Kind::Bandpass, sr, 5200.0, 2.0), 0.35),
                ],
                Consonant::T => vec![(biquad(Kind::Highpass, sr, 3500.0, 0.7), 1.0)],
                Consonant::K => vec![(biquad(Kind::Bandpass, sr, 2100.0, 1.5), 1.0)],
                Consonant::F => vec![(biquad(Kind::Highpass, sr, 1800.0, 0.7), 1.0)],
                Consonant::H => vec![(biquad(Kind::Bandpass, sr, 1500.0, 0.8), 1.0)],
            };
            let gain = level
                * match c {
                    Consonant::S => 1.3,
                    Consonant::Sh => 1.0,
                    Consonant::T => 0.5,
                    Consonant::K => 0.45,
                    Consonant::F => 0.07,
                    Consonant::H => 0.05,
                };
            let (rise, fall) = match c {
                Consonant::T | Consonant::K => (0.002, 0.02),
                _ => (0.025, 0.04),
            };
            for (j, o) in out[from..to].iter_mut().enumerate() {
                let t = j as f64 / sr;
                let g = if t < rise {
                    t / rise
                } else if t > len - fall {
                    ((len - t) / fall).max(0.0)
                } else {
                    1.0
                };
                let w = rng.next() as f32;
                let mut y = 0.0;
                for (f, mix) in filters.iter_mut() {
                    y += f64::from(f.process(w)) * *mix;
                }
                *o += gain * g * y;
            }
            segments.push(Segment {
                sound: c.sound(),
                start: start + rise,
                end: start + len - fall,
            });
        };
        if let Some(c) = s.onset {
            let gap = if matches!(c, Consonant::T | Consonant::K) {
                0.0
            } else {
                0.01
            };
            place(c, s.start - c.seconds() - gap);
        }
        if let Some(c) = s.coda {
            place(c, s.start + s.length + 0.02);
        }
    }
    segments.sort_by(|a, b| a.start.total_cmp(&b.start));

    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let scale = 10f64.powf(peak_db / 20.0) / peak;
    let samples: Vec<f32> = out.iter().map(|v| (v * scale) as f32).collect();
    Take {
        audio: Audio {
            rate,
            left: samples.clone(),
            right: samples,
        },
        segments,
    }
}
