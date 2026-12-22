//! Finding the hits in a recording and the tempo they keep, at
//! [`ANALYSIS_RATE`]. [`attacks`] and [`estimate_tempo`] are shared with the
//! MCP server's drum transcription; [`guess_tempo`] is for a file brought
//! onto a track, whose downbeat nobody knows.
//!
//! The guess would rather say nothing than be wrong. It needs both a pulse
//! that repeats through the recording (autocorrelation of the onsets) and
//! hits that sit on one steady grid; held pads, speech, rubato playing and
//! very short files have neither.
use std::f64::consts::{PI, TAU};

/// The sample rate both analyses read.
pub const ANALYSIS_RATE: u32 = 22_050;
/// How much of a file the guess reads.
pub const ANALYSIS_SECONDS: f64 = 90.0;

const RATE: usize = ANALYSIS_RATE as usize;
const WINDOW: usize = 512;
const HOP: usize = 110; // about 5 ms
const FRAMES_PER_SECOND: f64 = RATE as f64 / HOP as f64;

/// One hit: its band (0 bass, 1 middle, 2 treble), time in seconds and
/// strength.
#[derive(Clone, Copy, Debug)]
pub struct Attack {
    pub band: usize,
    pub time: f64,
    pub strength: f64,
}

/// A radix-2 forward transform of one size.
struct Fft {
    cos: Vec<f64>,
    sin: Vec<f64>,
    reversed: Vec<u32>,
}
impl Fft {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let (cos, sin) = (0..n / 2)
            .map(|k| {
                let a = -2.0 * PI * k as f64 / n as f64;
                (a.cos(), a.sin())
            })
            .unzip();
        let reversed = (0..n as u32)
            .map(|i| i.reverse_bits() >> (32 - bits))
            .collect();
        Self { cos, sin, reversed }
    }
    fn forward(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.reversed.len();
        for i in 0..n {
            let j = self.reversed[i] as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * c - im[b] * s;
                    let ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len <<= 1;
        }
    }
}

/// How much each band grew in each hop, and each band's largest growth.
fn flux(samples: &[[f32; 2]]) -> (Vec<[f64; 3]>, [f64; 3]) {
    let fft = Fft::new(WINDOW);
    let window: Vec<f64> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / WINDOW as f64).cos())
        .collect();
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
    (frames, peaks)
}

/// The hits in `samples` (at [`ANALYSIS_RATE`]), in time order.
pub fn attacks(samples: &[[f32; 2]]) -> Vec<Attack> {
    let (frames, peaks) = flux(samples);
    pick(&frames, peaks)
}

fn pick(frames: &[[f64; 3]], peaks: [f64; 3]) -> Vec<Attack> {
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

/// The tempo (60 to 180 BPM) of hits counted from a downbeat at time 0.
pub fn estimate_tempo(events: &[Attack]) -> Result<f64, String> {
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

/// A file's tempo, how sure the guess is (0 to 1) and where its first bar
/// seems to begin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoGuess {
    pub bpm: f64,
    pub confidence: f64,
    pub downbeat_seconds: f64,
}

/// Guesses below this are not given.
const SURE: f64 = 0.4;
/// The tempo half and double times are folded toward when the song has none.
const USUAL_BPM: f64 = 110.0;
/// A flux peak comes this long before the hit it marks (the window reaches
/// the hit before its centre does).
const EARLY: f64 = 0.006;

/// A hit for the grid: its time and weight.
#[derive(Clone, Copy)]
struct Hit {
    time: f64,
    weight: f64,
}

/// A grid fitted to the hits: seconds between lines, the time of one line,
/// and how much better than chance the hits sit on the lines (0 to 1).
#[derive(Clone, Copy)]
struct Grid {
    spacing: f64,
    origin: f64,
    fit: f64,
}

/// The tempo of `samples` (at [`ANALYSIS_RATE`]), folded toward `song_bpm`.
/// `None` when the recording does not clearly keep one.
pub fn guess_tempo(samples: &[[f32; 2]], song_bpm: Option<f64>) -> Option<TempoGuess> {
    let seconds = samples.len() as f64 / RATE as f64;
    if seconds < 3.5 {
        return None;
    }
    let (frames, peaks) = flux(samples);
    let events = pick(&frames, peaks);
    let hits = merged(&events);
    if hits.len() < 8 || hits[hits.len() - 1].time - hits[0].time < 3.0 {
        return None;
    }
    let onsets = onset_envelope(&frames, peaks);
    let correlation = autocorrelation(&onsets);
    // Every tempo of one octave and a half; the fold below sets the octave.
    let pulses: Vec<(f64, f64)> = (0..=600)
        .map(|i| 60.0 + f64::from(i) * 0.2)
        .map(|bpm| (bpm, pulse_strength(&correlation, bpm)))
        .collect();
    let mut peaked: Vec<(f64, f64)> = pulses
        .windows(3)
        .filter(|w| w[1].1 >= w[0].1 && w[1].1 > w[2].1)
        .map(|w| w[1])
        .collect();
    peaked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (bpm, grid, confidence) = peaked
        .iter()
        .take(6)
        .filter_map(|&(bpm, pulse)| {
            let (bpm, grid) = fitted(&hits, bpm)?;
            let confidence = (grid.fit * pulse.clamp(0.0, 1.0).sqrt()).clamp(0.0, 1.0);
            // Choose by both, the pulse first among near-equals.
            Some((bpm, grid, confidence))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))?;
    if confidence < SURE || !steady(&hits, grid) {
        return None;
    }
    let reference = song_bpm
        .filter(|b| b.is_finite() && *b > 0.0)
        .unwrap_or(USUAL_BPM);
    let mut folded = bpm;
    while folded < reference / std::f64::consts::SQRT_2 {
        folded *= 2.0;
    }
    while folded > reference * std::f64::consts::SQRT_2 {
        folded /= 2.0;
    }
    // Loops are made at whole tempos.
    if (folded - folded.round()).abs() < 0.12 {
        folded = folded.round();
    }
    Some(TempoGuess {
        bpm: folded,
        confidence,
        downbeat_seconds: downbeat(&events, &hits, grid, 60.0 / folded),
    })
}

/// Hits of the bands that land together, as one.
fn merged(events: &[Attack]) -> Vec<Hit> {
    let mut top = [0.0f64; 3];
    for e in events {
        top[e.band] = top[e.band].max(e.strength);
    }
    let mut hits: Vec<Hit> = Vec::new();
    for e in events {
        let weight = (e.strength / top[e.band]).sqrt();
        match hits.last_mut() {
            Some(last) if e.time - last.time < 0.03 => last.weight += weight,
            _ => hits.push(Hit {
                time: e.time + EARLY,
                weight,
            }),
        }
    }
    hits
}

/// One onset strength a hop: the bands, each against its own peak, above the
/// local average.
fn onset_envelope(frames: &[[f64; 3]], peaks: [f64; 3]) -> Vec<f64> {
    let top = peaks.into_iter().fold(0.0, f64::max);
    let raw: Vec<f64> = frames
        .iter()
        .map(|f| {
            (0..3)
                .filter(|&b| peaks[b] > top * 0.02)
                .map(|b| f[b] / peaks[b])
                .sum()
        })
        .collect();
    const AROUND: usize = 40;
    let mut sums = vec![0.0; raw.len() + 1];
    for (i, v) in raw.iter().enumerate() {
        sums[i + 1] = sums[i] + v;
    }
    let mut out: Vec<f64> = (0..raw.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(AROUND), (i + AROUND + 1).min(raw.len()));
            (raw[i] - (sums[hi] - sums[lo]) / (hi - lo) as f64).max(0.0)
        })
        .collect();
    // A little width, so a hit a hop late still lines up.
    let narrow = out.clone();
    for i in 1..out.len().saturating_sub(1) {
        out[i] = 0.25 * narrow[i - 1] + 0.5 * narrow[i] + 0.25 * narrow[i + 1];
    }
    let mean = out.iter().sum::<f64>() / out.len().max(1) as f64;
    out.iter_mut().for_each(|v| *v -= mean);
    out
}

/// The envelope against itself at every lag up to eight beats at 60 BPM,
/// as a share of its power.
fn autocorrelation(onsets: &[f64]) -> Vec<f64> {
    let n = onsets.len();
    let power = onsets.iter().map(|v| v * v).sum::<f64>() / n.max(1) as f64;
    let longest = ((8.0 * FRAMES_PER_SECOND) as usize + 4).min(n * 2 / 3);
    (0..longest)
        .map(|lag| {
            let sum: f64 = onsets[lag..].iter().zip(onsets).map(|(a, b)| a * b).sum();
            sum / (n - lag) as f64 / power.max(f64::MIN_POSITIVE)
        })
        .collect()
}

/// How strongly the recording repeats every 1, 2, 4 and 8 beats of `bpm`.
fn pulse_strength(correlation: &[f64], bpm: f64) -> f64 {
    let beat = 60.0 / bpm * FRAMES_PER_SECOND;
    let (mut sum, mut count) = (0.0, 0.0);
    for multiple in [1.0, 2.0, 3.0, 4.0, 8.0] {
        let lag = beat * multiple;
        let reach = (lag * 0.006).max(1.0);
        let (lo, hi) = ((lag - reach) as usize, (lag + reach).ceil() as usize);
        if hi >= correlation.len() {
            continue;
        }
        sum += correlation[lo..=hi].iter().fold(f64::MIN, |m, &v| m.max(v));
        count += 1.0;
    }
    if count < 2.0 {
        0.0
    } else {
        sum / count
    }
}

/// How far a hit may sit from a line and still count as on it.
const ON_GRID: f64 = 0.022;

/// The best of the straight and swung grids near `bpm`, with the tempo they
/// settle on.
fn fitted(hits: &[Hit], bpm: f64) -> Option<(f64, Grid)> {
    let mut best: Option<(f64, Grid, f64)> = None;
    // Lines per beat: eighths, sixteenths, then the two swung grids.
    for (divisions, cost) in [(2.0, 0.0), (4.0, 0.03), (3.0, 0.05), (6.0, 0.10)] {
        let mut spacing = 60.0 / bpm / divisions;
        // Search around the autocorrelation's tempo for the grid the hits
        // agree on best, then settle it by least squares.
        let mut coherent = (0.0, spacing, 0.0);
        for step in -20..=20 {
            let trial = spacing * (1.0 + f64::from(step) * 0.0006);
            let (re, im) = hits.iter().fold((0.0, 0.0), |(re, im), h| {
                let a = TAU * h.time / trial;
                (re + h.weight * a.cos(), im + h.weight * a.sin())
            });
            let length = f64::hypot(re, im);
            if length > coherent.0 {
                coherent = (length, trial, im.atan2(re) / TAU * trial);
            }
        }
        spacing = coherent.1;
        let mut origin = coherent.2;
        for reach in [3.0 * ON_GRID, 2.0 * ON_GRID, ON_GRID, ON_GRID] {
            let (mut w, mut x, mut y, mut xx, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for h in hits {
                let line = ((h.time - origin) / spacing).round();
                if (h.time - origin - line * spacing).abs() > reach.min(spacing * 0.3) {
                    continue;
                }
                w += h.weight;
                x += h.weight * line;
                y += h.weight * h.time;
                xx += h.weight * line * line;
                xy += h.weight * line * h.time;
            }
            let spread = w * xx - x * x;
            if spread <= 1e-9 {
                break;
            }
            let slope = (w * xy - x * y) / spread;
            if (slope / spacing - 1.0).abs() < 0.03 {
                spacing = slope;
                origin = (y - slope * x) / w;
            }
        }
        let total: f64 = hits.iter().map(|h| h.weight).sum();
        let near: f64 = hits
            .iter()
            .filter(|h| {
                let lines = (h.time - origin) / spacing;
                (lines - lines.round()).abs() * spacing <= ON_GRID.min(spacing * 0.25)
            })
            .map(|h| h.weight)
            .sum();
        // Swing uses two of the three places in a triplet. Hits spread over
        // all three are straight notes read at the wrong tempo.
        if divisions % 3.0 == 0.0 {
            let mut places = [0.0f64; 3];
            for h in hits {
                let line = ((h.time - origin) / spacing).round();
                if (h.time - origin - line * spacing).abs() <= ON_GRID {
                    places[line.rem_euclid(3.0) as usize % 3] += h.weight;
                }
            }
            if places.iter().copied().fold(f64::MAX, f64::min) > 0.15 * near {
                continue;
            }
        }
        let chance = (2.0 * ON_GRID.min(spacing * 0.25) / spacing).min(0.9);
        let fit = ((near / total - chance) / (1.0 - chance)).clamp(0.0, 1.0);
        let grid = Grid {
            spacing,
            origin,
            fit,
        };
        if best.is_none_or(|(_, _, score)| fit - cost > score) {
            best = Some((60.0 / (spacing * divisions), grid, fit - cost));
        }
    }
    best.map(|(bpm, grid, _)| (bpm, grid))
}

/// A tempo that drifts fits one grid in one part of a recording and not in
/// another: each half must keep the whole's grid.
fn steady(hits: &[Hit], grid: Grid) -> bool {
    let middle = (hits[0].time + hits[hits.len() - 1].time) / 2.0;
    [true, false].into_iter().all(|early| {
        let (mut near, mut total) = (0.0, 0.0);
        for h in hits.iter().filter(|h| (h.time < middle) == early) {
            let lines = (h.time - grid.origin) / grid.spacing;
            total += h.weight;
            if (lines - lines.round()).abs() * grid.spacing <= ON_GRID.min(grid.spacing * 0.25) {
                near += h.weight;
            }
        }
        total == 0.0 || near / total >= 0.5
    })
}

const FIRST_SOUND: f64 = 1.2;

/// The first bar line: of the grid lines in a bar, the one where the bass
/// and the changes of harmony fall most, with the backbeat on 2 and 4.
fn downbeat(events: &[Attack], hits: &[Hit], grid: Grid, beat: f64) -> f64 {
    let bar = 4.0 * beat;
    let places = (bar / grid.spacing).round().max(1.0) as usize;
    let mut top = [0.0f64; 3];
    for e in events {
        top[e.band] = top[e.band].max(e.strength);
    }
    let near = |time: f64, origin: f64, period: f64| {
        let off = (time - origin).rem_euclid(period);
        off.min(period - off) < 0.035
    };
    let first_hit = hits[0].time;
    let mut best = (f64::MIN, 0.0);
    for place in 0..places {
        let origin = grid.origin + place as f64 * grid.spacing;
        let mut score = 0.0;
        for e in events {
            let time = e.time + EARLY;
            let strength = (e.strength / top[e.band]).sqrt();
            if near(time, origin, bar) {
                score += strength * [1.0, 0.25, 0.1][e.band];
            } else if near(time, origin + 2.0 * beat, bar) {
                score += strength * [0.6, 0.0, 0.0][e.band];
            } else if e.band == 1 && near(time, origin + beat, 2.0 * beat) {
                score += strength * 0.5;
            }
        }
        // Most files start on a bar line: the first sound counts for it, and
        // decides between beats that sound alike.
        if near(first_hit, origin, bar) {
            score *= FIRST_SOUND;
        }
        if score > best.0 {
            best = (score, origin);
        }
    }
    // The first such line at or just before the first sound.
    let first = (best.1 - first_hit + 0.035).rem_euclid(bar) + first_hit - 0.035;
    let earlier = first - bar;
    if earlier > -0.035 && first - first_hit > bar - 0.07 {
        earlier.max(0.0)
    } else {
        first.max(0.0)
    }
}
