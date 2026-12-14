//! Signature instruments: measurements and listening demos.
//!
//! Claude cannot listen, so every signature instrument is checked by
//! numbers measured on renders through the app's own engine path
//! ([`render_phrase`]), against published measurements of the real
//! instruments (see `docs/rust/SIGNATURE-SOUNDS.md`) and against the
//! built-in it is closest to:
//!
//! - per note, across the range and three velocities: the first eight
//!   harmonics (an FFT peak search around n·f0, so stretched partials are
//!   found), attack time, attack-to-body ratio, spectral centroid early
//!   and late (velocity must change the timbre, not just the level), the
//!   level after release (dampers and key-off sounds), a release-click
//!   index and the partials' motion (frame-to-frame level change once the
//!   decay is removed: beating, tremolo and chorus move partials, a static
//!   additive tone does not);
//! - loudness across the range, aliasing (the same hard high note at 48
//!   and 96 kHz, compared band by band below 16 kHz: an alias folds to a
//!   different place at each rate), true peak and the stereo image.
//!
//! `run` renders a musical phrase per instrument (and the same phrase on
//! the nearest built-in), matched to -16 LUFS, into a folder with
//! `index.md`, `index.json` and `measurements.json`. Nothing is played.
use crate::analysis::{fft, integrated_loudness, true_peak_db};
use crate::render::Definition;
use crate::{render_phrase, wav, Audio, Options, Phrase};
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::Path;

/// The loudness every demo is matched to.
pub const TARGET_LUFS: f64 = -16.0;
/// The highest true peak a normalized demo may reach.
pub const CEILING_DBTP: f64 = -1.0;

/// One signature instrument and how it is checked.
pub struct Signature {
    pub id: &'static str,
    /// The built-in it is compared with (A/B).
    pub peer: Option<&'static str>,
    /// The keys its range measurement plays (lowest to highest).
    pub keys: &'static [u8],
    /// The demo phrase (JSON) and its title.
    pub phrase: fn() -> Value,
    pub title: &'static str,
}

/// The four signature instruments.
pub fn signatures() -> [Signature; 4] {
    [
        Signature {
            id: "funk-clav",
            peer: None,
            // A Clavinet D6 spans F1-E6.
            keys: &[29, 41, 53, 65, 77, 88],
            phrase: clav_riff,
            title:
                "A sixteenth-note funk riff with ghost notes, gently, then pushed so the wah digs in",
        },
        Signature {
            id: "soul-suitcase",
            peer: Some("rhodes"),
            keys: &[28, 40, 52, 64, 76, 88],
            phrase: soul_chords,
            title: "Slow soul chords, rolled, with a bass note under each",
        },
        Signature {
            id: "bedroom-felt",
            peer: Some("lofi"),
            keys: &[33, 45, 57, 69, 81, 93],
            phrase: felt_melody,
            title: "A sparse late-night melody over soft left-hand chords, pedalled",
        },
        Signature {
            id: "dream-glass",
            peer: Some("glass"),
            keys: &[48, 60, 72, 84, 96],
            phrase: glass_arpeggio,
            title: "A rising and falling arpeggio over two chords, pedalled",
        },
    ]
}

/// The signature definition `id` as a render definition.
pub fn definition(id: &str) -> Result<Definition, String> {
    note_instrument::signature(id)
        .map(|json| Definition::Json(json.to_owned()))
        .ok_or_else(|| format!("no signature instrument '{id}'"))
}

/// `json` with its attitude and environment removed (the instrument field
/// alone, for voice measurements).
pub fn dry(json: &str) -> String {
    let mut value: Value = serde_json::from_str(json).expect("a signature definition");
    let object = value.as_object_mut().unwrap();
    object.remove("attitude");
    object.remove("environment");
    value.to_string()
}

// ---------------------------------------------------------------------------
// Measurements

/// What one note measures.
#[derive(Clone, Debug)]
pub struct NoteMeasure {
    pub key: f64,
    pub velocity: f64,
    /// Peak of the 1 ms RMS envelope (both channels' power), dBFS.
    pub peak_db: f64,
    /// From the first sound (40 dB under the peak) to 90 % of the peak.
    pub attack_ms: f64,
    /// Peak envelope against the RMS 300-400 ms after the onset.
    pub attack_to_body_db: f64,
    /// Spectral centroid 0-60 ms and 300-500 ms after the onset.
    pub centroid_early_hz: f64,
    pub centroid_late_hz: f64,
    /// Harmonics 1-8 in dB relative to the strongest of them (40-210 ms).
    pub harmonics_db: [f64; 8],
    /// The measured frequency of each harmonic divided by n·f0.
    pub harmonic_stretch: [f64; 8],
    /// Loudness of the note's first 0.5 s (BS.1770, LUFS).
    pub note_lufs: Option<f64>,
    /// RMS 30-80 ms after the key up against the 50 ms before it.
    pub after_release_db: f64,
    /// RMS 0-30 ms after the key up against the 50 ms before it (a key-off
    /// sound lifts it).
    pub at_release_db: f64,
    /// A release click: how far the energy above 8 kHz jumps in the 5 ms
    /// after the key up over the 20 ms before it, counted only when that
    /// band is within 40 dB of the music (else at most 0). A clean release
    /// does not jump.
    pub release_click_db: f64,
    /// The partials' motion: the standard deviation (dB) of harmonics 1-4,
    /// frame to frame over 0.15-1.0 s, after removing each one's linear
    /// decay, averaged.
    pub partial_motion_db: f64,
}
impl NoteMeasure {
    pub fn to_json(&self) -> Value {
        let r = |x: f64| (x * 10.0).round() / 10.0;
        json!({
            "key": self.key, "velocity": self.velocity,
            "peak_dbfs": r(self.peak_db), "attack_ms": r(self.attack_ms),
            "attack_to_body_db": r(self.attack_to_body_db),
            "centroid_early_hz": self.centroid_early_hz.round(),
            "centroid_late_hz": self.centroid_late_hz.round(),
            "harmonics_db": self.harmonics_db.iter().map(|v| r(*v)).collect::<Vec<_>>(),
            "harmonic_stretch": self.harmonic_stretch.iter().map(|v| (v * 1e4).round() / 1e4).collect::<Vec<_>>(),
            "note_lufs": self.note_lufs.map(r),
            "at_release_db": r(self.at_release_db),
            "after_release_db": r(self.after_release_db),
            "release_click_db": r(self.release_click_db),
            "partial_motion_db": r(self.partial_motion_db),
        })
    }
}

fn mono(audio: &Audio) -> Vec<f64> {
    audio
        .left
        .iter()
        .zip(&audio.right)
        .map(|(l, r)| 0.5 * (f64::from(*l) + f64::from(*r)))
        .collect()
}
fn rms_db(x: &[f64], from: usize, to: usize) -> f64 {
    let to = to.min(x.len());
    if to <= from {
        return -200.0;
    }
    let p = x[from..to].iter().map(|v| v * v).sum::<f64>() / (to - from) as f64;
    10.0 * (p + 1e-20).log10()
}
/// Hann-windowed power spectrum of `x[from..from + n]` (zero-padded).
fn spectrum(x: &[f64], from: usize, n: usize) -> Vec<f64> {
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (i, v) in re.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
        *v = x.get(from + i).copied().unwrap_or(0.0) * w;
    }
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}
fn centroid(x: &[f64], from: usize, to: usize, rate: f64) -> f64 {
    let n = (to - from).next_power_of_two();
    let p = spectrum(x, from, n);
    let bin = rate / n as f64;
    let (mut num, mut den) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate().skip(1) {
        num += k as f64 * bin * v;
        den += v;
    }
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}
fn band_power(p: &[f64], rate: f64, n: usize, lo: f64, hi: f64) -> f64 {
    let bin = rate / n as f64;
    p.iter()
        .enumerate()
        .filter(|(k, _)| {
            let f = *k as f64 * bin;
            f >= lo && f < hi
        })
        .map(|(_, v)| v)
        .sum()
}
/// The strongest bin near `hz` (± 3 % and two bins), interpolated: (dB, Hz).
fn peak_near(p: &[f64], rate: f64, n: usize, hz: f64) -> (f64, f64) {
    let bin = rate / n as f64;
    let width = (0.03 * hz / bin).max(2.0);
    let centre = hz / bin;
    let lo = ((centre - width).floor().max(1.0)) as usize;
    let hi = ((centre + width).ceil() as usize).min(p.len() - 2);
    let mut best = lo;
    for k in lo..=hi.max(lo) {
        if p[k] > p[best] {
            best = k;
        }
    }
    let db = |k: usize| 10.0 * (p[k] + 1e-30).log10();
    let (a, b, c) = (db(best - 1), db(best), db(best + 1));
    let d = a - 2.0 * b + c;
    let shift = if d.abs() > 1e-12 {
        (0.5 * (a - c) / d).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    (b - 0.25 * (a - c) * shift, (best as f64 + shift) * bin)
}
fn harmonics(x: &[f64], from: usize, rate: f64, f0: f64) -> ([f64; 8], [f64; 8]) {
    let n = 8192.max((rate * 0.17) as usize).next_power_of_two();
    let p = spectrum(x, from, n);
    let mut levels = [0.0; 8];
    let mut stretch = [0.0; 8];
    for h in 0..8 {
        let target = f0 * (h + 1) as f64;
        if target > 0.45 * rate {
            levels[h] = -200.0;
            stretch[h] = f64::NAN;
            continue;
        }
        let (db, hz) = peak_near(&p, rate, n, target);
        levels[h] = db;
        stretch[h] = hz / target;
    }
    let top = levels.iter().cloned().fold(f64::MIN, f64::max);
    for l in levels.iter_mut() {
        *l -= top;
    }
    (levels, stretch)
}
/// Standard deviation of the detrended harmonic levels over 0.15-1.0 s.
fn partial_motion(x: &[f64], onset: usize, rate: f64, f0: f64, until: usize) -> f64 {
    let n = 4096.max((rate * 0.085) as usize).next_power_of_two();
    let hop = n / 4;
    let start = onset + (0.15 * rate) as usize;
    let end = (onset + (1.0 * rate) as usize).min(until);
    let mut tracks: Vec<Vec<f64>> = vec![Vec::new(); 4];
    let mut at = start;
    while at + n <= end {
        let p = spectrum(x, at, n);
        for (h, track) in tracks.iter_mut().enumerate() {
            track.push(peak_near(&p, rate, n, f0 * (h + 1) as f64).0);
        }
        at += hop;
    }
    let mut total = 0.0;
    let mut count = 0;
    for track in tracks.iter().filter(|t| t.len() >= 4) {
        let m = track.len() as f64;
        let xs: Vec<f64> = (0..track.len()).map(|i| i as f64).collect();
        let (mx, my) = (xs.iter().sum::<f64>() / m, track.iter().sum::<f64>() / m);
        let sxy: f64 = xs.iter().zip(track).map(|(x, y)| (x - mx) * (y - my)).sum();
        let sxx: f64 = xs.iter().map(|x| (x - mx) * (x - mx)).sum();
        let slope = sxy / sxx;
        let var = xs
            .iter()
            .zip(track)
            .map(|(x, y)| {
                let e = y - (my + slope * (x - mx));
                e * e
            })
            .sum::<f64>()
            / m;
        total += var.sqrt();
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        total / count as f64
    }
}

/// Measure every note of a phrase rendered alone (notes far enough apart
/// that each one's segment holds only it). `audio` starts at phrase time 0.
pub fn measure_notes(audio: &Audio, phrase: &Phrase) -> Vec<NoteMeasure> {
    let rate = f64::from(audio.rate);
    let x = mono(audio);
    // Levels from both channels' power, so a panning tremolo does not read
    // as a level change; spectra from the mono sum.
    let level: Vec<f64> = audio
        .left
        .iter()
        .zip(&audio.right)
        .map(|(l, r)| (0.5 * (f64::from(*l).powi(2) + f64::from(*r).powi(2))).sqrt())
        .collect();
    let mut out = Vec::new();
    for (i, note) in phrase.notes.iter().enumerate() {
        // The envelope: every 1 ms over a window of 1 ms, or a period of
        // a low note.
        let env_hop = (rate * 0.001) as usize;
        let window = (rate * 0.001).max(rate / note.hz()) as usize;
        let nominal = (note.start * rate) as usize;
        let next = phrase
            .notes
            .get(i + 1)
            .map_or(x.len(), |n| (n.start * rate) as usize);
        // The note's 1 ms envelope over its first 150 ms.
        let steps = (0.15 * rate) as usize / env_hop;
        let step_ms = env_hop as f64 * 1000.0 / rate;
        let envelope: Vec<f64> = (0..steps)
            .map(|k| {
                rms_db(
                    &level,
                    nominal + k * env_hop,
                    nominal + k * env_hop + window,
                )
            })
            .collect();
        let peak = envelope.iter().cloned().fold(f64::MIN, f64::max);
        let first = envelope.iter().position(|v| *v > peak - 40.0).unwrap_or(0);
        let ninety = envelope
            .iter()
            .position(|v| *v > peak + 20.0 * 0.9f64.log10())
            .unwrap_or(first);
        let onset = nominal + first * env_hop;
        let ms = |s: f64| (s * rate) as usize;
        let body = rms_db(&level, onset + ms(0.3), onset + ms(0.4));
        let f0 = note.hz();
        let (harmonics_db, harmonic_stretch) = harmonics(&x, onset + ms(0.04), rate, f0);
        // The key up, from the measured onset (the render starts each note a
        // few milliseconds after its phrase time).
        let release = onset + ((phrase.release_time(note) - note.start) * rate) as usize;
        let before = rms_db(&level, release - ms(0.05), release);
        let hf = |from: usize, to: usize| {
            let n = (to - from).next_power_of_two().max(256);
            let p = spectrum(&x, from, n);
            10.0 * (band_power(&p, rate, n, 8000.0, 0.48 * rate) / (to - from) as f64 + 1e-30)
                .log10()
        };
        let segment_end = (nominal + ms(0.5)).min(x.len());
        let note_lufs = {
            let l: Vec<f32> = audio.left[nominal..segment_end].to_vec();
            let r: Vec<f32> = audio.right[nominal..segment_end].to_vec();
            integrated_loudness(&l, &r, rate)
        };
        out.push(NoteMeasure {
            key: note.key,
            velocity: note.velocity,
            peak_db: peak,
            attack_ms: ninety.saturating_sub(first) as f64 * step_ms,
            attack_to_body_db: peak - body,
            centroid_early_hz: centroid(&x, onset, onset + ms(0.06), rate),
            centroid_late_hz: centroid(&x, onset + ms(0.3), onset + ms(0.5), rate),
            harmonics_db,
            harmonic_stretch,
            note_lufs,
            at_release_db: rms_db(&level, release, release + ms(0.03)) - before,
            after_release_db: rms_db(&level, release + ms(0.03), release + ms(0.08)) - before,
            release_click_db: {
                // A click is a broadband jump: the band above 8 kHz rises
                // over its own level just before, and comes within 40 dB
                // of the music. The jump counts only past that floor.
                // Windows of at least one and two periods, so a low note's
                // own waveform edges fall in both.
                let period = (rate / f0) as usize;
                let after = hf(release, release + ms(0.005).max(period));
                let jump = after - hf(release - ms(0.02).max(2 * period), release);
                if after - before > -40.0 {
                    jump
                } else {
                    jump.min(0.0)
                }
            },
            partial_motion_db: partial_motion(&x, onset, rate, f0, next.min(release)),
        });
    }
    out
}

/// The range phrase: every key at three velocities, each held `hold`
/// seconds and alone.
pub fn range_phrase(keys: &[u8], velocities: &[f64], hold: f64) -> Phrase {
    let mut notes = Vec::new();
    let mut t = 0.0;
    for k in keys {
        for v in velocities {
            notes.push(json!({"key": k, "velocity": v, "start": t, "duration": hold}));
            t += hold + 1.6;
        }
    }
    Phrase::from_value(&json!({"notes": notes, "tail": 1.0})).expect("a range phrase")
}

/// Spectral peaks of `x` between 1 and 16 kHz (where a 48 kHz render's
/// folded partials land) within 90 dB of its strongest, in
/// dB relative to it: (Hz, dB), through a Blackman-Harris window.
fn peaks(x: &[f64], rate: f64) -> Vec<(f64, f64)> {
    let n = (x.len() * 4).next_power_of_two().min(1 << 19);
    let window = crate::capture::dsp::blackman_harris(x.len());
    let mut re: Vec<f64> = (0..n)
        .map(|i| x.get(i).copied().unwrap_or(0.0) * window.get(i).copied().unwrap_or(0.0))
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let db: Vec<f64> = (0..n / 2)
        .map(|k| 10.0 * (re[k] * re[k] + im[k] * im[k] + 1e-40).log10())
        .collect();
    let bin = rate / n as f64;
    let top = db.iter().cloned().fold(f64::MIN, f64::max);
    let reach = 8;
    (reach..db.len() - reach)
        .filter(|&k| {
            let f = k as f64 * bin;
            f > 1000.0
                && f < 16000.0
                && db[k] > top - 90.0
                && (k - reach..=k + reach).all(|j| db[j] <= db[k])
        })
        .map(|k| (k as f64 * bin, db[k] - top))
        .collect()
}

/// Aliasing: the same hard high note (and its octave) rendered at 48 and
/// 96 kHz. A real partial sits at the same frequency at both rates; an
/// alias folds back under the Nyquist frequency, so it lands somewhere
/// else at each rate. Returns the strongest 48 kHz peak (1-16 kHz) with
/// no 96 kHz peak within 0.5 % (or 4 Hz), in dB relative to the loudest
/// partial (-90 when there is none). A clean voice has none above -60 dB.
pub fn aliasing(definition: &Definition, key: u8, options: &Options) -> Result<f64, String> {
    let mut spectra = Vec::new();
    for rate in [48000, 96000] {
        let phrase = Phrase::from_value(&json!({
            "rate": rate, "tail": 0.2,
            "notes": [{"key": key, "velocity": 1.0, "start": 0.0, "duration": 0.6},
                      {"key": key + 12, "velocity": 1.0, "start": 0.0, "duration": 0.6}]
        }))?;
        let audio = render_phrase(definition, &phrase, options)?.audio;
        let x = mono(&audio);
        // 40-540 ms: after the attack's transient.
        let (from, to) = (
            (0.04 * f64::from(rate)) as usize,
            (0.54 * f64::from(rate)) as usize,
        );
        spectra.push(peaks(&x[from..to.min(x.len())], f64::from(rate)));
    }
    let mut worst = -90.0f64;
    for &(hz, db) in &spectra[0] {
        let matched = spectra[1]
            .iter()
            .any(|&(other, _)| (other - hz).abs() <= (0.005 * hz).max(4.0));
        if !matched {
            worst = worst.max(db);
            if std::env::var_os("NOTE_SIGNATURE_DEBUG").is_some() {
                eprintln!("48 kHz only: {hz:8.1} Hz at {db:6.1} dB");
            }
        }
    }
    Ok(worst)
}

/// Stereo image: (L/R correlation, side-to-mid ratio in dB).
pub fn stereo(audio: &Audio) -> (f64, f64) {
    let (mut lr, mut ll, mut rr, mut mid, mut side) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (l, r) in audio.left.iter().zip(&audio.right) {
        let (l, r) = (f64::from(*l), f64::from(*r));
        lr += l * r;
        ll += l * l;
        rr += r * r;
        mid += 0.25 * (l + r) * (l + r);
        side += 0.25 * (l - r) * (l - r);
    }
    (
        lr / (ll * rr).sqrt().max(1e-30),
        10.0 * (side / mid.max(1e-30)).log10(),
    )
}

/// Normalize to [`TARGET_LUFS`] (quieter when a peak would pass
/// [`CEILING_DBTP`]); returns the audio and the gain.
pub fn normalize(audio: &Audio) -> Result<(Audio, f64), String> {
    let rate = f64::from(audio.rate);
    let lufs = integrated_loudness(&audio.left, &audio.right, rate).ok_or("silent render")?;
    let peak = true_peak_db(&audio.left, &audio.right);
    let gain_db = (TARGET_LUFS - lufs).min(CEILING_DBTP - peak);
    let g = 10f64.powf(gain_db / 20.0) as f32;
    Ok((
        Audio {
            rate: audio.rate,
            left: audio.left.iter().map(|v| v * g).collect(),
            right: audio.right.iter().map(|v| v * g).collect(),
        },
        gain_db,
    ))
}

// ---------------------------------------------------------------------------
// Demo phrases (times in seconds)

fn note(key: i32, velocity: f64, start: f64, duration: f64) -> Value {
    json!({"key": key, "velocity": velocity, "start": (start * 1e4).round() / 1e4, "duration": duration})
}

/// Two bars of sixteenth-note funk in E minor at 98 bpm, played twice
/// gently (the wah light), then twice pushed (the wah digging in).
fn clav_riff() -> Value {
    let s = 60.0 / 98.0 / 4.0;
    // (sixteenth, key, velocity, length in sixteenths)
    let bar: [(u32, i32, f64, f64); 22] = [
        (0, 40, 0.95, 0.7),
        (2, 52, 0.45, 0.4),
        (3, 52, 0.8, 0.6),
        (4, 55, 0.3, 0.3),
        (5, 57, 0.85, 0.8),
        (6, 55, 0.35, 0.3),
        (7, 52, 0.75, 0.6),
        (8, 50, 0.9, 1.5),
        (10, 52, 0.4, 0.4),
        (11, 52, 0.85, 0.6),
        (12, 59, 0.3, 0.3),
        (13, 62, 0.9, 0.6),
        (14, 59, 0.5, 0.4),
        (15, 57, 0.7, 0.5),
        (16, 40, 0.95, 0.7),
        (18, 64, 0.75, 0.5),
        (19, 62, 0.4, 0.3),
        (20, 64, 0.85, 1.2),
        (23, 67, 0.6, 0.4),
        (24, 69, 0.9, 1.6),
        (28, 67, 0.5, 0.4),
        (30, 64, 0.8, 0.8),
    ];
    let mut notes = Vec::new();
    for pass in 0..4 {
        let offset = pass as f64 * 32.0 * s;
        for (i, k, v, l) in bar {
            notes.push(note(k, v, offset + i as f64 * s, l * s));
            // The right hand doubles the upbeat stabs a fourth above.
            if matches!(i, 5 | 13 | 20 | 24) {
                notes.push(note(k + 5, v * 0.85, offset + i as f64 * s + 0.004, l * s));
            }
        }
    }
    json!({
        "notes": notes, "tail": 1.5,
        "controls": {"attitude": {"x": 0.4, "y": 0.25}},
        "automation": [{"at": 64.0 * s - 0.05, "attitude": {"x": 0.4, "y": 0.95}}]
    })
}

/// Slow soul chords at 66 bpm: Fmaj9, Em7, Dm9, G13 then Cmaj9, each
/// rolled up from a left-hand root, held, with a little melody on top.
fn soul_chords() -> Value {
    let beat = 60.0 / 66.0;
    let chords: [(i32, &[i32]); 5] = [
        (41, &[57, 60, 64, 67]),
        (40, &[55, 59, 62, 67]),
        (38, &[57, 60, 64, 65]),
        (43, &[53, 57, 59, 64]),
        (36, &[55, 59, 62, 64]),
    ];
    let mut notes = Vec::new();
    for (c, (root, upper)) in chords.iter().enumerate() {
        let at = c as f64 * 2.0 * beat;
        let length = if c == 4 {
            4.0 * beat
        } else {
            2.0 * beat - 0.05
        };
        notes.push(note(*root, 0.7, at, length));
        notes.push(note(root + 12, 0.45, at + 0.01, length));
        for (i, k) in upper.iter().enumerate() {
            notes.push(note(
                *k,
                0.5 + 0.05 * i as f64,
                at + 0.03 + 0.025 * i as f64,
                length - 0.03,
            ));
        }
        // A fill on beat two.
        if c < 4 {
            notes.push(note(upper[3] + 5, 0.62, at + beat, 0.4));
            notes.push(note(upper[3] + 2, 0.55, at + beat + 0.33, 0.5));
        }
    }
    json!({"notes": notes, "tail": 3.0})
}

/// A sparse melody in A minor at 60 bpm over soft left-hand chords, with
/// the pedal held through each chord.
fn felt_melody() -> Value {
    let chords: [(&[i32], f64); 4] = [
        (&[45, 52, 57, 60], 0.0),
        (&[41, 48, 53, 57], 4.0),
        (&[36, 43, 52, 55], 8.0),
        (&[43, 50, 55, 59], 12.0),
    ];
    let melody: [(i32, f64, f64, f64); 12] = [
        (76, 0.5, 0.42, 1.4),
        (72, 2.0, 0.32, 0.9),
        (71, 3.0, 0.28, 0.9),
        (72, 4.5, 0.4, 1.2),
        (69, 6.0, 0.3, 1.8),
        (67, 8.5, 0.36, 0.9),
        (69, 9.5, 0.3, 0.9),
        (72, 10.5, 0.42, 1.4),
        (74, 12.5, 0.38, 0.9),
        (71, 13.5, 0.3, 0.9),
        (67, 14.5, 0.26, 1.3),
        (69, 16.0, 0.35, 3.0),
    ];
    let mut notes = Vec::new();
    let mut pedal = Vec::new();
    for (keys, at) in chords {
        for (i, k) in keys.iter().enumerate() {
            notes.push(note(*k, 0.26 + 0.03 * i as f64, at + 0.04 * i as f64, 1.0));
        }
        pedal.push(json!({"down": at + 0.02, "up": at + 3.9}));
    }
    notes.push(note(45, 0.24, 16.0, 3.0));
    notes.push(note(52, 0.22, 16.05, 3.0));
    for (k, at, v, l) in melody {
        notes.push(note(k, v, at, l));
    }
    json!({"notes": notes, "pedal": pedal, "tail": 3.0})
}

/// A sixteenth-note arpeggio at 84 bpm over Cmaj9 and Am9, rising and
/// falling, pedal down through each chord.
fn glass_arpeggio() -> Value {
    let s = 60.0 / 84.0 / 4.0;
    let shapes: [&[i32]; 2] = [
        &[60, 64, 67, 71, 74, 79, 83, 86],
        &[57, 60, 64, 67, 71, 76, 79, 83],
    ];
    let mut notes = Vec::new();
    let mut pedal = Vec::new();
    for bar in 0..4 {
        let shape = shapes[bar % 2];
        let at = bar as f64 * 16.0 * s;
        notes.push(note(shape[0] - 24, 0.5, at, 16.0 * s));
        let order: Vec<usize> = (0..8).chain((1..7).rev()).chain([0, 1]).collect();
        for (i, k) in order.iter().enumerate() {
            let v = 0.45 + 0.3 * (1.0 - (i as f64 - 7.0).abs() / 7.0);
            notes.push(note(shape[*k], v, at + i as f64 * s, 2.0 * s));
        }
        pedal.push(json!({"down": at + 0.01, "up": at + 16.0 * s - 0.03}));
    }
    notes.push(note(48, 0.6, 64.0 * s, 4.0));
    notes.push(note(64, 0.5, 64.0 * s + 0.02, 4.0));
    notes.push(note(71, 0.5, 64.0 * s + 0.04, 4.0));
    notes.push(note(74, 0.55, 64.0 * s + 0.06, 4.0));
    json!({"notes": notes, "pedal": pedal, "tail": 5.0})
}

// ---------------------------------------------------------------------------
// The report

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Everything measured for one signature instrument (and its peer).
pub fn measure(signature: &Signature, options: &Options) -> Result<Value, String> {
    let json = note_instrument::signature(signature.id).ok_or("unknown signature")?;
    let full = Definition::Json(json.to_owned());
    let voice = Definition::Json(dry(json));
    let compiled = full.compile().map_err(|e| e.to_string())?;
    let velocities = [0.3, 0.65, 1.0];
    let range = range_phrase(signature.keys, &velocities, 1.0);
    let rendered = render_phrase(&voice, &range, options)?;
    let notes = measure_notes(&rendered.audio, &range);
    let summary = summarize(&notes);
    let alias_key = *signature.keys.last().unwrap() - 12;
    let alias = aliasing(&voice, alias_key, options)?;
    let mut out = json!({
        "id": signature.id,
        "name": compiled.metadata().name,
        "family": format!("{:?}", compiled.family()).to_lowercase(),
        "voice_cost_units": compiled.cost(),
        "voice_budget_units": note_instrument::cost::MAX_VOICE,
        "bus_cost_units": compiled.chain().map(|c| c.cost()),
        "bus_budget_units": note_instrument::chain::bus_cost::MAX_BUS,
        "aliasing_db": round1(alias),
        "summary": summary,
        "notes": notes.iter().map(NoteMeasure::to_json).collect::<Vec<_>>(),
    });
    out["square"] = square(signature, &full, options)?;
    if let Some(peer) = signature.peer {
        let builtin = Definition::from_arg(peer)?;
        let peer_notes = measure_notes(&render_phrase(&builtin, &range, options)?.audio, &range);
        out["peer"] = json!({
            "id": peer,
            "summary": summarize(&peer_notes),
            "aliasing_db": round1(aliasing(&builtin, alias_key, options)?),
        });
    }
    Ok(out)
}

/// What the Sound panel's square does to the instrument: its demo phrase
/// with the attitude's x (clean to worn) and then the environment's x
/// (close to far) at 0 and 1, the other axes at their defaults. Reported:
/// loudness, the energy above 3 kHz against the whole (brightness), the
/// energy above 8 kHz (wear and hiss darken or lift it), and the tail: the
/// level of the 0.8 s after the music stops against the music (the room).
pub fn square(
    signature: &Signature,
    full: &Definition,
    options: &Options,
) -> Result<Value, String> {
    let mut phrase = (signature.phrase)();
    // The axes held for the whole phrase.
    if let Some(object) = phrase.as_object_mut() {
        object.remove("automation");
    }
    let json = note_instrument::signature(signature.id).ok_or("unknown signature")?;
    let doc: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let axes = |field: &str| -> [f64; 2] {
        let a = &doc[field]["axes"];
        [
            a["x"].as_f64().unwrap_or(0.5),
            a["y"].as_f64().unwrap_or(0.5),
        ]
    };
    let mut out = serde_json::Map::new();
    for (field, other) in [("attitude", "environment"), ("environment", "attitude")] {
        let mut points = Vec::new();
        for pos in [0.0, 1.0] {
            let own = axes(field);
            phrase["controls"][field] = json!({"x": pos, "y": own[1]});
            let o = axes(other);
            phrase["controls"][other] = json!({"x": o[0], "y": o[1]});
            let p = Phrase::from_value(&phrase)?;
            let audio = render_phrase(full, &p, options)?.audio;
            let rate = f64::from(audio.rate);
            let x = mono(&audio);
            let end = ((p.last_release() + 0.05) * rate) as usize;
            let music = &x[..end.min(x.len())];
            let n = 1 << 16;
            let mut bright = (0.0, 0.0, 0.0);
            let mut at = 0;
            while at + n <= music.len() {
                let sp = spectrum(music, at, n);
                bright.0 += band_power(&sp, rate, n, 3000.0, 0.48 * rate);
                bright.1 += band_power(&sp, rate, n, 8000.0, 0.48 * rate);
                bright.2 += band_power(&sp, rate, n, 20.0, 0.48 * rate);
                at += n / 2;
            }
            let tail = rms_db(&x, end, end + (0.8 * rate) as usize)
                - rms_db(&x, end.saturating_sub((2.0 * rate) as usize), end);
            let lufs = integrated_loudness(&audio.left, &audio.right, rate).unwrap_or(f64::NAN);
            points.push(json!({
                "x": pos,
                "lufs": round1(lufs),
                "above_3k_db": round1(10.0 * (bright.0 / bright.2).log10()),
                "above_8k_db": round1(10.0 * (bright.1 / bright.2).log10()),
                "tail_db": round1(tail),
            }));
        }
        out.insert(field.to_owned(), Value::Array(points));
    }
    Ok(Value::Object(out))
}
/// Range-wide figures from a set of note measurements.
pub fn summarize(notes: &[NoteMeasure]) -> Value {
    let by_velocity = |v: f64| -> Vec<&NoteMeasure> {
        notes
            .iter()
            .filter(|n| (n.velocity - v).abs() < 1e-9)
            .collect()
    };
    let soft = by_velocity(0.3);
    let hard = by_velocity(1.0);
    let mid = by_velocity(0.65);
    let ratio: Vec<f64> = soft
        .iter()
        .zip(&hard)
        .map(|(s, h)| h.centroid_early_hz / s.centroid_early_hz.max(1.0))
        .collect();
    let level: Vec<f64> = soft
        .iter()
        .zip(&hard)
        .map(|(s, h)| h.peak_db - s.peak_db)
        .collect();
    let mean = |x: &[f64]| x.iter().sum::<f64>() / x.len().max(1) as f64;
    // Harmonic richness: harmonics 3-8 against the fundamental.
    let upper = |n: &NoteMeasure| {
        let p: f64 = n.harmonics_db[2..]
            .iter()
            .map(|h| 10f64.powf(h / 10.0))
            .sum();
        10.0 * p.max(1e-20).log10() - n.harmonics_db[0]
    };
    let timbre: Vec<f64> = soft
        .iter()
        .zip(&hard)
        .map(|(s, h)| upper(h) - upper(s))
        .collect();
    let loud: Vec<f64> = mid.iter().filter_map(|n| n.note_lufs).collect();
    let spread = loud.iter().cloned().fold(f64::MIN, f64::max)
        - loud.iter().cloned().fold(f64::MAX, f64::min);
    json!({
        "velocity_brightness_ratio": (mean(&ratio) * 100.0).round() / 100.0,
        "velocity_brightness_ratio_by_key": ratio.iter().map(|r| (r * 100.0).round() / 100.0).collect::<Vec<_>>(),
        "velocity_level_range_db": round1(mean(&level)),
        "velocity_harmonics_db": round1(mean(&timbre)),
        "velocity_harmonics_db_by_key": timbre.iter().map(|t| round1(*t)).collect::<Vec<_>>(),
        "loudness_spread_across_range_db": round1(spread),
        "attack_ms_median": round1(median(notes.iter().map(|n| n.attack_ms).collect())),
        "attack_to_body_db_mean": round1(mean(&notes.iter().map(|n| n.attack_to_body_db).collect::<Vec<_>>())),
        "partial_motion_db_mean": round1(mean(&notes.iter().map(|n| n.partial_motion_db).collect::<Vec<_>>())),
        "release_click_db_max": round1(notes.iter().map(|n| n.release_click_db).fold(f64::MIN, f64::max)),
        "after_release_db_mean": round1(mean(&notes.iter().map(|n| n.after_release_db).collect::<Vec<_>>())),
    })
}
fn median(mut x: Vec<f64>) -> f64 {
    x.sort_by(|a, b| a.partial_cmp(b).unwrap());
    x.get(x.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Energy above `hz` against the whole, over `x` (dB).
fn above_db(x: &[f64], rate: f64, hz: f64) -> f64 {
    let n = 1 << 16;
    let (mut high, mut all) = (0.0, 0.0);
    let mut at = 0;
    while at + n <= x.len() {
        let p = spectrum(x, at, n);
        high += band_power(&p, rate, n, hz, 0.48 * rate);
        all += band_power(&p, rate, n, 20.0, 0.48 * rate);
        at += n / 2;
    }
    10.0 * (high / all.max(1e-30)).max(1e-30).log10()
}

/// One rendered demo, as listed.
struct Demo {
    file: String,
    title: String,
    rendered_lufs: f64,
    gain_db: f64,
    true_peak_db: f64,
    correlation: f64,
    side_to_mid_db: f64,
    above_3k_db: f64,
}

fn render_demo(
    out: &Path,
    name: &str,
    title: &str,
    definition: &Definition,
    phrase: &Value,
    options: &Options,
) -> Result<Demo, String> {
    let phrase = Phrase::from_value(phrase)?;
    let audio = render_phrase(definition, &phrase, options)?.audio;
    let rate = f64::from(audio.rate);
    let rendered_lufs = integrated_loudness(&audio.left, &audio.right, rate).ok_or("silent")?;
    let (audio, gain_db) = normalize(&audio)?;
    let file = format!("{name}.wav");
    std::fs::write(
        out.join(&file),
        wav::encode_pcm24(audio.rate, &audio.left, &audio.right),
    )
    .map_err(|e| format!("{file}: {e}"))?;
    let (correlation, side_to_mid_db) = stereo(&audio);
    let above_3k_db = above_db(&mono(&audio), rate, 3000.0);
    Ok(Demo {
        above_3k_db,
        file,
        title: title.to_owned(),
        rendered_lufs,
        gain_db,
        true_peak_db: true_peak_db(&audio.left, &audio.right),
        correlation,
        side_to_mid_db,
    })
}

/// Render every signature demo (and the same phrase on its peer
/// built-in), measure every instrument, and write `index.md`,
/// `index.json` and `measurements.json` into `out`.
pub fn run(out: &Path, options: &Options, progress: impl Fn(&str)) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut demos = Vec::new();
    let mut measurements = Vec::new();
    for (i, signature) in signatures().iter().enumerate() {
        if signature.id == "bedroom-felt" && options.samples.as_os_str().is_empty() {
            progress("skipping the retired sampled bedroom-felt A/B (supply --samples to include it)");
            continue;
        }
        let phrase = (signature.phrase)();
        let definition = definition(signature.id)?;
        let name = format!("{:02}-{}", i + 1, signature.id);
        let demo = render_demo(out, &name, signature.title, &definition, &phrase, options)?;
        progress(&demo.file);
        demos.push((signature.id, demo));
        if let Some(peer) = signature.peer {
            let builtin = Definition::from_arg(peer)?;
            // The built-in with the same phrase (its own sound, no reverb
            // send: the renderer's room is the only environment it has).
            let name = format!("{:02}-{}-built-in-{peer}", i + 1, signature.id);
            let demo = render_demo(
                out,
                &name,
                &format!("The same phrase on the built-in {peer}, for comparison"),
                &builtin,
                &phrase,
                options,
            )?;
            progress(&demo.file);
            demos.push((signature.id, demo));
        }
        let measured = measure(signature, options)?;
        progress(&format!("measured {}", signature.id));
        measurements.push(measured);
    }
    let index = json!({
        "target_lufs": TARGET_LUFS,
        "ceiling_dbtp": CEILING_DBTP,
        "format": "24-bit PCM stereo WAV, 48 kHz",
        "demos": demos.iter().map(|(id, d)| json!({
            "instrument": id, "file": d.file, "title": d.title,
            "rendered_lufs": round1(d.rendered_lufs), "gain_db": round1(d.gain_db),
            "true_peak_dbtp": round1(d.true_peak_db),
            "stereo_correlation": (d.correlation * 100.0).round() / 100.0,
            "side_to_mid_db": round1(d.side_to_mid_db),
            "above_3k_db": round1(d.above_3k_db),
        })).collect::<Vec<_>>(),
    });
    let write = |name: &str, text: String| {
        std::fs::write(out.join(name), text).map_err(|e| format!("{name}: {e}"))
    };
    write("index.json", serde_json::to_string_pretty(&index).unwrap())?;
    write(
        "measurements.json",
        serde_json::to_string_pretty(&Value::Array(measurements.clone())).unwrap(),
    )?;
    let mut md = String::from(
        "# NOTE signature instruments: demos\n\nEach file is matched to -16 LUFS (quieter only \
         where a peak would pass -1 dBTP), rendered offline and silently through the app's own \
         renderer at 48 kHz. Files ending in `built-in-...` play the same phrase on the nearest \
         built-in, for an A/B.\n\n| file | what plays | true peak | L/R correlation | side/mid | energy above 3 kHz |\n\
         | --- | --- | ---: | ---: | ---: | ---: |\n",
    );
    for (_, d) in &demos {
        md += &format!(
            "| `{}` | {} | {:.1} dBTP | {:.2} | {:.1} dB | {:.1} dB |\n",
            d.file, d.title, d.true_peak_db, d.correlation, d.side_to_mid_db, d.above_3k_db
        );
    }
    md += "\n## Measured (the voice alone, across the range at velocities 0.3, 0.65 and 1)\n\n\
           | instrument | voice cost | bus cost | brightness, hard vs soft | harmonics 3-8, hard vs soft | level, hard vs soft | \
           loudness spread | attack | attack to body | partial motion | release click | strongest alias |\n\
           | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n";
    for m in &measurements {
        let row = |s: &Value, cost: String, bus: String, alias: &Value, name: String| {
            format!(
                "| {name} | {cost} | {bus} | x{} | {:+} dB | {} dB | {} dB | {} ms | {} dB | {} dB | {} dB | {} dB |\n",
                s["velocity_brightness_ratio"],
                s["velocity_harmonics_db"].as_f64().unwrap_or(f64::NAN),
                s["velocity_level_range_db"],
                s["loudness_spread_across_range_db"],
                s["attack_ms_median"],
                s["attack_to_body_db_mean"],
                s["partial_motion_db_mean"],
                s["release_click_db_max"],
                alias
            )
        };
        md += &row(
            &m["summary"],
            format!("{}/{}", m["voice_cost_units"], m["voice_budget_units"]),
            format!("{}/{}", m["bus_cost_units"], m["bus_budget_units"]),
            &m["aliasing_db"],
            m["name"].as_str().unwrap_or_default().to_string(),
        );
        if let Some(peer) = m.get("peer") {
            md += &row(
                &peer["summary"],
                "-".into(),
                "-".into(),
                &peer["aliasing_db"],
                format!("built-in {}", peer["id"].as_str().unwrap_or_default()),
            );
        }
    }
    md += "\n## The square (each demo phrase with one axis at 0 and at 1)\n\n\
           | instrument | axis | loudness | energy above 3 kHz | above 8 kHz | tail after the music |\n\
           | --- | --- | ---: | ---: | ---: | ---: |\n";
    for m in &measurements {
        for (field, label) in [("attitude", "clean → worn"), ("environment", "close → far")] {
            let p = &m["square"][field];
            let d = |k: &str| {
                p[1][k].as_f64().unwrap_or(f64::NAN) - p[0][k].as_f64().unwrap_or(f64::NAN)
            };
            md += &format!(
                "| {} | {label} | {:+.1} dB | {:+.1} dB | {:+.1} dB | {:+.1} dB |\n",
                m["name"].as_str().unwrap_or_default(),
                d("lufs"),
                d("above_3k_db"),
                d("above_8k_db"),
                d("tail_db")
            );
        }
    }
    md += "\nSee `docs/rust/SIGNATURE-SOUNDS.md` for the reference measurements of the real \
           instruments these are checked against. `measurements.json` has every note.\n";
    write("index.md", md)
}
