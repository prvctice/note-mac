//! A recording's tone without its notes: what `compare_tone` measures on a
//! finished record and a render, and what `compare_to_reference`'s summary
//! and `analyze_audio`'s yardstick share. No transcription: everything is
//! read from 85 ms frames (4096 at 48 kHz, hop 1024) of the sounding parts
//! (frames within 40 dB of the loudest and 10 dB above the noise floor).
//!
//! - **Spectrum**: ten octave bands (31.5 Hz to 16 kHz), each band's power
//!   against the whole sounding power (dB), so a level difference does not
//!   read as a tone difference; the level is its own number.
//! - **Brightness after the attack against the sustain**: the spectral
//!   centroid in the 120 ms after each onset (an energy rise of 6 dB) and
//!   from 300 ms after it to the next onset.
//! - **Decay while held**: the slope of the level (dB/s) from 100 ms after
//!   each onset's peak to the next onset, where a stretch lasts 0.8 s or
//!   more; the median.
//! - **Movement**: periodic swings of the level (tremolo-like, depth in dB
//!   peak to peak) and of the centroid (phaser-, wah- or filter-like, depth
//!   in cents peak to peak) over the sustained stretches (each detrended),
//!   0.2 to 12 Hz; reported only when the peak stands 8 dB above the
//!   spectrum's median.
//! - **Stereo**: correlation and width (side to mid, 0 mono) over the
//!   sounding frames. Identical channels read correlation 1, width 0; a
//!   recording with no sounding frames reads as silent (no image at all),
//!   never as correlation 0.
//! - **Noise floor**: the capture analysis's (`capture::noise`), reported
//!   only when its quiet stretch is a real silence (noise, not music: no
//!   tonal peaks and a steady level); otherwise none was found, and the
//!   quietest music is never called a floor.
//! - **Feel** (the words the person uses):
//!   - *roughness* ("distorted", "gritty" on chords): how much the level in
//!     four octave bands (500 Hz - 4 kHz) beats at 20-150 Hz over the
//!     sustained stretches, as a modulation depth (0 steady, 1 fully
//!     beating). Intermodulation from drive on a chord shows here, where a
//!     single note's THD does not;
//!   - *bell* ("bellish"): after each onset, how fast the upper partials
//!     (3.5 to 16 times the lowest strong partial) fall against that
//!     fundamental, and how loud they sit under it from 0.3 s on;
//!   - *pluck* ("plucked", "soft"): each onset's attack time (10 % to 90 %
//!     of its rise, on a 1 ms peak envelope) and how far the fundamental and the
//!     upper partials fall in the first 200 ms;
//!   - *level spread*: the sounding frames' level from the 10th to the
//!     90th percentile (dB), what a compressor holds in.
//!   On a chord the "fundamental" is the lowest note's; medians over at
//!   most 40 onsets.
use note_instrument_lab::capture::dsp::{hann, line_fit, median, quantile, Biquad, Fft};
use note_instrument_lab::capture::{noise, Signal};
use note_instrument_lab::Audio;
use serde_json::{json, Value};

const N: usize = 4096;
const HOP: usize = 1024;
/// Octave band centres (Hz).
pub const BANDS: [f64; 10] = [
    31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Movement {
    pub rate_hz: f64,
    /// Peak to peak: dB for the level, cents for the centroid.
    pub depth: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub seconds: f64,
    pub sounding_seconds: f64,
    /// Mean power of the sounding frames (dBFS).
    pub level_db: f64,
    /// Each octave band's share of the sounding power (dB).
    pub bands: [f64; 10],
    pub centroid_hz: f64,
    pub attack_centroid_hz: Option<f64>,
    pub sustain_centroid_hz: Option<f64>,
    pub decay_db_per_s: Option<f64>,
    pub amplitude: Option<Movement>,
    pub spectral: Option<Movement>,
    /// No sounding frames at all (digital silence, or nothing above it).
    pub silent: bool,
    pub stereo: bool,
    /// `None` when silent.
    pub correlation: Option<f64>,
    pub width: Option<f64>,
    /// The noise floor, only when a real silence was found.
    pub noise_db: Option<f64>,
    /// Why there is no floor (when `noise_db` is `None`).
    pub noise_note: &'static str,
    pub hiss: bool,
    pub onsets: usize,
    pub roughness: Option<f64>,
    /// Held-stretch power in partials no note's harmonic series explains
    /// (dB against the partials' whole): intermodulation, what drive does
    /// to a chord.
    pub inharmonic_db: Option<f64>,
    pub bell: Option<Bell>,
    pub pluck: Option<Pluck>,
    pub spread_db: Option<f64>,
}

/// Upper partials against the fundamental after the onsets (medians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bell {
    pub fundamental_db_per_s: f64,
    pub upper_db_per_s: f64,
    /// The upper partials' level under the fundamental from 0.3 s (dB).
    pub upper_vs_fundamental_db: f64,
}
/// The attacks (medians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pluck {
    pub attack_ms: Option<f64>,
    /// How far each falls in the first 200 ms (dB, positive is a fall).
    pub fundamental_fall_db: Option<f64>,
    pub upper_fall_db: Option<f64>,
}

fn db(p: f64) -> f64 {
    10.0 * p.max(1e-30).log10()
}

/// Measure `audio` (at most the capture analysis's 180 s).
pub fn profile(audio: &Audio) -> Profile {
    let sig = Signal::new(audio);
    let rate = sig.rate;
    let floor = noise::measure(&sig);
    // A floor is a real silence: noise, not the quietest music.
    let fft = Fft::new(N);
    let w = hann(N);
    let bin = rate / N as f64;
    let frames = if sig.mono.len() >= N {
        (sig.mono.len() - N) / HOP + 1
    } else {
        0
    };
    let mut energy = Vec::with_capacity(frames);
    let mut spectra: Vec<Vec<f64>> = Vec::with_capacity(frames);
    for i in 0..frames {
        let x = &sig.mono[i * HOP..i * HOP + N];
        energy.push(x.iter().map(|v| v * v).sum::<f64>() / N as f64);
        spectra.push(fft.power(x, &w));
    }
    let e_db: Vec<f64> = energy.iter().map(|e| db(*e)).collect();
    let loudest = e_db.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // A floor is a real silence: noise (no tonal peaks, a steady level)
    // at least 35 dB under the loudest moment, not the quietest music.
    let real = floor.measured && floor.clean && floor.level_db <= loudest - 35.0;
    let noise_db = real.then_some(floor.level_db);
    let noise_note = if real {
        ""
    } else if floor.measured {
        "none found: the quietest stretch is still music (no real silence)"
    } else {
        "none found: no quiet stretch (digital silence between sounds, or too short)"
    };
    // 10 dB over the noise floor, at most 20 dB under the loudest frame (a
    // record with no quiet reads its floor in the music's own dips).
    let gate = (loudest - 40.0)
        .max(noise_db.map_or(-200.0, |n| n + 10.0))
        .min(loudest - 20.0);
    // Digital silence never sounds.
    let sounding: Vec<bool> = e_db.iter().map(|e| *e > gate && *e > -110.0).collect();
    let k = |hz: f64| ((hz / bin).round() as usize).min(N / 2);
    let (lo, hi) = (k(20.0), k(20000.0f64.min(sig.nyquist)));
    let centroid: Vec<f64> = spectra
        .iter()
        .map(|p| {
            let (mut num, mut den) = (0.0, 0.0);
            for (j, v) in p.iter().enumerate().take(hi + 1).skip(lo.max(1)) {
                num += j as f64 * bin * v;
                den += v;
            }
            if den > 0.0 {
                num / den
            } else {
                0.0
            }
        })
        .collect();
    let mut band_power = [0.0f64; 10];
    let mut total = 0.0;
    let mut level = 0.0;
    let mut count = 0usize;
    for (i, p) in spectra.iter().enumerate() {
        if !sounding[i] {
            continue;
        }
        count += 1;
        level += energy[i];
        for (j, v) in p.iter().enumerate().take(hi + 1).skip(lo.max(1)) {
            let f = j as f64 * bin;
            total += v;
            if let Some(b) = BANDS
                .iter()
                .position(|c| f >= c / 2f64.sqrt() && f < c * 2f64.sqrt())
            {
                band_power[b] += v;
            }
        }
    }
    let bands = band_power.map(|p| if total > 0.0 { db(p / total) } else { f64::NEG_INFINITY });
    let hop_s = HOP as f64 / rate;
    let mean_centroid = {
        let c: Vec<f64> = (0..frames).filter(|i| sounding[*i]).map(|i| centroid[i]).collect();
        if c.is_empty() {
            0.0
        } else {
            median(&c)
        }
    };
    // Onsets: a rise of 6 dB over the lowest of the last 4 frames, 150 ms apart.
    let mut onsets: Vec<usize> = Vec::new();
    for i in 4..frames {
        let low = e_db[i - 4..i].iter().copied().fold(f64::INFINITY, f64::min);
        if sounding[i]
            && e_db[i] - low > 6.0
            && onsets
                .last()
                .is_none_or(|l| (i - l) as f64 * hop_s > 0.15)
        {
            onsets.push(i);
        }
    }
    let mut attack = Vec::new();
    let mut sustain = Vec::new();
    let mut slopes = Vec::new();
    // The sustained stretches: (frames) for the movement.
    let mut stretches: Vec<(usize, usize)> = Vec::new();
    for (n, &on) in onsets.iter().enumerate() {
        let end = onsets.get(n + 1).copied().unwrap_or(frames);
        let a_end = (on + (0.12 / hop_s).ceil() as usize).min(end);
        attack.extend((on..a_end).filter(|i| sounding[*i]).map(|i| centroid[i]));
        let s_start = on + (0.3 / hop_s).ceil() as usize;
        if s_start < end {
            sustain.extend((s_start..end).filter(|i| sounding[*i]).map(|i| centroid[i]));
        }
        // Decay while held: from 100 ms after the peak of the first 150 ms.
        if (end - on) as f64 * hop_s >= 0.8 {
            let peak_end = (on + (0.15 / hop_s).ceil() as usize).min(end);
            let peak = (on..peak_end)
                .max_by(|a, b| e_db[*a].total_cmp(&e_db[*b]))
                .unwrap_or(on);
            let from = peak + (0.1 / hop_s).ceil() as usize;
            let idx: Vec<usize> = (from..end).take_while(|i| sounding[*i]).collect();
            if idx.len() as f64 * hop_s >= 0.5 {
                let t: Vec<f64> = idx.iter().map(|i| *i as f64 * hop_s).collect();
                let y: Vec<f64> = idx.iter().map(|i| e_db[*i]).collect();
                slopes.push(line_fit(&t, &y).0);
            }
        }
        // A stretch long enough to show a slow swing.
        let run: Vec<usize> = (s_start..end).take_while(|i| sounding[*i]).collect();
        if run.len() as f64 * hop_s >= 1.5 {
            stretches.push((run[0], run[run.len() - 1] + 1));
        }
    }
    // A record with no clear onsets (a held pad, one long chord): its
    // sounding runs are the stretches.
    if stretches.is_empty() {
        let mut i = 0;
        while i < frames {
            if !sounding[i] {
                i += 1;
                continue;
            }
            let s = i;
            while i < frames && sounding[i] {
                i += 1;
            }
            if (i - s) as f64 * hop_s >= 1.5 {
                stretches.push((s, i));
            }
        }
    }
    let amplitude = movement(&stretches, &e_db, hop_s, 1.0, 0.5);
    let log_centroid: Vec<f64> = centroid
        .iter()
        .map(|c| if *c > 0.0 { c.log2() } else { 0.0 })
        .collect();
    let spectral = movement(&stretches, &log_centroid, hop_s, 1200.0, 10.0);
    let silent = count == 0;
    let (correlation, width) = image(&sig, &sounding);
    let levels: Vec<f64> = (0..frames).filter(|i| sounding[*i]).map(|i| e_db[i]).collect();
    let spread_db = (levels.len() >= 8).then(|| quantile(&levels, 0.9) - quantile(&levels, 0.1));
    let starts: Vec<usize> = onsets.iter().map(|i| (i * HOP + N).saturating_sub(2 * HOP)).collect();
    let (bell, pluck) = attacks(&sig, &starts);
    let roughness = roughness(&sig, &stretches);
    let inharmonic_db = inharmonic(&sig, &stretches);
    Profile {
        seconds: audio.seconds(),
        sounding_seconds: count as f64 * hop_s,
        level_db: if count > 0 {
            db(level / count as f64)
        } else {
            f64::NEG_INFINITY
        },
        bands,
        centroid_hz: mean_centroid,
        attack_centroid_hz: (attack.len() >= 3).then(|| median(&attack)),
        sustain_centroid_hz: (sustain.len() >= 3).then(|| median(&sustain)),
        decay_db_per_s: (!slopes.is_empty()).then(|| median(&slopes)),
        amplitude,
        spectral,
        silent,
        stereo: sig.stereo,
        correlation,
        width,
        noise_db,
        noise_note,
        hiss: real && floor.hiss.present,
        onsets: onsets.len(),
        roughness,
        inharmonic_db,
        bell,
        pluck,
        spread_db,
    }
}

/// Correlation and width over the sounding frames (each frame's first
/// hop): identical channels are mono (1, 0); nothing sounding is `None`.
fn image(sig: &Signal, sounding: &[bool]) -> (Option<f64>, Option<f64>) {
    if !sounding.iter().any(|s| *s) {
        return (None, None);
    }
    if !sig.stereo {
        return (Some(1.0), Some(0.0));
    }
    let (mut ll, mut rr, mut lr) = (0.0, 0.0, 0.0);
    for (i, _) in sounding.iter().enumerate().filter(|(_, s)| **s) {
        for j in i * HOP..((i + 1) * HOP).min(sig.left.len()) {
            ll += sig.left[j] * sig.left[j];
            rr += sig.right[j] * sig.right[j];
            lr += sig.left[j] * sig.right[j];
        }
    }
    if ll + rr <= 1e-20 {
        return (None, None);
    }
    // One channel silent: no shared signal at all.
    let correlation = if ll.min(rr) <= 1e-12 * ll.max(rr) {
        0.0
    } else {
        (lr / (ll * rr).sqrt()).clamp(-1.0, 1.0)
    };
    let mid = 0.25 * (ll + rr + 2.0 * lr);
    let side = (0.25 * (ll + rr - 2.0 * lr)).max(0.0);
    let width = if mid > 1e-20 { (side / mid).sqrt().min(10.0) } else { 10.0 };
    (Some(correlation), Some(width))
}

/// Each onset's attack, and its fundamental against its upper partials
/// (`starts`: the sample where each onset's search begins).
fn attacks(sig: &Signal, starts: &[usize]) -> (Option<Bell>, Option<Pluck>) {
    const F: usize = 4096;
    let rate = sig.rate;
    let x = &sig.mono;
    let n = x.len();
    // A peak envelope: each 1 ms block's largest magnitude, held over the
    // last 10 ms (a low note's period), so its rise is the attack's.
    let block = ((0.001 * rate).round() as usize).max(1);
    let peaks: Vec<f64> = x
        .chunks(block)
        .map(|c| c.iter().fold(0.0f64, |m, v| m.max(v.abs())))
        .collect();
    let env: Vec<f64> = (0..peaks.len())
        .map(|i| peaks[i.saturating_sub(9)..=i].iter().copied().fold(0.0, f64::max))
        .collect();
    let fft = Fft::new(F);
    let w = hann(F);
    let bin = rate / F as f64;
    let step = ((0.01 * rate).round() as usize).max(1);
    let (mut attack, mut f_fall, mut u_fall) = (Vec::new(), Vec::new(), Vec::new());
    let (mut f_slope, mut u_slope, mut u_vs_f) = (Vec::new(), Vec::new(), Vec::new());
    let picked: Vec<usize> = if starts.len() > 40 {
        (0..40).map(|k| starts[k * starts.len() / 40]).collect()
    } else {
        starts.to_vec()
    };
    for (k, &a) in picked.iter().enumerate() {
        let next = picked.get(k + 1).copied().unwrap_or(n).min(n);
        let b = (a + (0.3 * rate) as usize).min(next);
        if b <= a + block {
            continue;
        }
        let (ba, bb) = (a / block, (b / block).min(env.len()));
        let Some(peak_b) = (ba..bb).max_by(|p, q| env[*p].total_cmp(&env[*q])) else {
            continue;
        };
        let peak = env[peak_b];
        if peak <= 1e-9 {
            continue;
        }
        // Back from the peak to 10 %, no further than 200 ms before the
        // search began (or the previous onset).
        let floor_b = (a.saturating_sub((0.2 * rate) as usize) / block)
            .max(if k > 0 { picked[k - 1] / block } else { 0 });
        // The rise from the lowest point before the peak (a note over a
        // ringing one starts from that ring, not from silence).
        if let Some(low_b) = (floor_b.min(peak_b)..=peak_b).min_by(|p, q| env[*p].total_cmp(&env[*q])) {
            let pre = env[low_b];
            if pre <= 0.5 * peak {
                let at = |f: f64| (low_b..=peak_b).find(|j| env[*j] >= pre + f * (peak - pre));
                if let (Some(t10), Some(t90)) = (at(0.1), at(0.9)) {
                    attack.push((t90 - t10) as f64 * block as f64 / rate * 1000.0);
                }
            }
        }
        // Spectra every 10 ms, centred from the peak until the next onset
        // (at most 1.6 s).
        let centre0 = peak_b * block + block / 2;
        let hold_end = next.min(centre0 + (1.6 * rate) as usize);
        let frame_at = |c: usize| -> Option<Vec<f64>> {
            let s = c.checked_sub(F / 2)?;
            (s + F <= n).then(|| fft.power(&x[s..s + F], &w))
        };
        let mut frames: Vec<Vec<f64>> = Vec::new();
        let mut c = centre0;
        while c + F / 2 <= hold_end {
            match frame_at(c) {
                Some(p) => frames.push(p),
                None => break,
            }
            c += step;
        }
        if frames.len() < 6 {
            continue;
        }
        // The lowest strong partial 40 ms in: within 25 dB of the
        // strongest, a local peak above 40 Hz.
        let p = &frames[4.min(frames.len() - 1)];
        let (lo_k, hi_k) = ((40.0 / bin).ceil() as usize, ((5000.0 / bin) as usize).min(p.len() - 3));
        if hi_k <= lo_k + 2 {
            continue;
        }
        let strongest = p[lo_k..=hi_k].iter().copied().fold(0.0, f64::max);
        if strongest <= 0.0 {
            continue;
        }
        let Some(k0) = (lo_k.max(2)..=hi_k).find(|&j| {
            p[j] >= strongest * 10f64.powf(-2.5)
                && p[j] > p[j - 1]
                && p[j] >= p[j + 1]
                && p[j] >= p[j - 2]
                && p[j] >= p[j + 2]
        }) else {
            continue;
        };
        let f0 = k0 as f64 * bin;
        let band = |p: &[f64], lo: f64, hi: f64| -> f64 {
            let (a, b) = ((lo / bin).floor() as usize, ((hi / bin).ceil() as usize).min(p.len() - 1));
            db(p[a..=b.max(a)].iter().sum())
        };
        let top = (16.0 * f0).min(12000.0).min(0.45 * rate);
        if 3.5 * f0 >= top {
            continue;
        }
        let semi = 2f64.powf(1.5 / 12.0);
        let low: Vec<f64> = frames.iter().map(|p| band(p, (f0 / semi).min(f0 - bin), (f0 * semi).max(f0 + bin))).collect();
        let up: Vec<f64> = frames.iter().map(|p| band(p, 3.5 * f0, top)).collect();
        let first = |s: &[f64]| s[..4.min(s.len())].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let (lp, upk) = (first(&low), first(&up));
        if frames.len() > 20 {
            f_fall.push(lp - low[20]);
            u_fall.push(upk - up[20]);
        }
        // Held at least 0.6 s: both slopes from 100 ms, each until it is
        // 40 dB under its start (or the hold ends).
        if frames.len() >= 60 {
            let t: Vec<f64> = (0..frames.len()).map(|i| i as f64 * step as f64 / rate).collect();
            let fit = |s: &[f64], peak: f64| -> Option<f64> {
                let end = (10..s.len()).find(|i| s[*i] < peak - 40.0).unwrap_or(s.len());
                if end >= 18 {
                    Some(line_fit(&t[10..end], &s[10..end]).0)
                } else {
                    // Gone within 180 ms: its fall over that time.
                    Some(-(peak - s[end.min(s.len() - 1)]) / t[end.min(s.len() - 1)].max(0.01))
                }
            };
            if let (Some(a), Some(b)) = (fit(&low, lp), fit(&up, upk)) {
                f_slope.push(a);
                u_slope.push(b);
                let sustain: Vec<f64> = (30..frames.len().min(100))
                    .map(|i| up[i].max(upk - 40.0) - low[i])
                    .collect();
                u_vs_f.push(median(&sustain));
            }
        }
    }
    let m = |v: &[f64]| (!v.is_empty()).then(|| median(v));
    let bell = match (m(&f_slope), m(&u_slope), m(&u_vs_f)) {
        (Some(a), Some(b), Some(c)) => Some(Bell {
            fundamental_db_per_s: a,
            upper_db_per_s: b,
            upper_vs_fundamental_db: c,
        }),
        _ => None,
    };
    let pluck = Pluck {
        attack_ms: m(&attack),
        fundamental_fall_db: m(&f_fall),
        upper_fall_db: m(&u_fall),
    };
    let any = pluck.attack_ms.is_some() || pluck.upper_fall_db.is_some();
    (bell, any.then_some(pluck))
}

/// Intermodulation on held stretches. The averaged spectrum (Blackman-
/// Harris, 8192 points) gives its partials (local peaks within 50 dB of
/// the strongest, 25 Hz - 5 kHz). The notes are found by a harmonic sieve:
/// the peak whose harmonics 1-8 (each within 25 + 0.6 k^2 cents, for
/// stretched strings) hold the most power is a note; its partials are
/// explained; repeat while a note explains 5 % of the power (at most 6).
/// What no note explains, from 0.7 of the lowest note up to 8 times it,
/// is the reading (dB against the partials' whole; median over the
/// stretches). A clean chord reads very low; drive's sum and difference
/// tones raise it.
fn inharmonic(sig: &Signal, stretches: &[(usize, usize)]) -> Option<f64> {
    use note_instrument_lab::capture::dsp::blackman_harris;
    const M: usize = 8192;
    let rate = sig.rate;
    let fft = Fft::new(M);
    let w = blackman_harris(M);
    let bin = rate / M as f64;
    let mut readings = Vec::new();
    for &(a, b) in stretches {
        let (s, e) = ((a * HOP).min(sig.mono.len()), (b * HOP + N).min(sig.mono.len()));
        if e < s + M {
            continue;
        }
        let mut avg = vec![0.0; M / 2 + 1];
        let mut count = 0;
        let mut at = s;
        while at + M <= e && count < 16 {
            for (x, p) in avg.iter_mut().zip(fft.power(&sig.mono[at..at + M], &w)) {
                *x += p;
            }
            count += 1;
            at += M / 2;
        }
        let (lo, hi) = ((25.0 / bin).ceil() as usize, ((5000.0 / bin) as usize).min(M / 2 - 3));
        let strongest = avg[lo..=hi].iter().copied().fold(0.0, f64::max);
        if strongest <= 1e-30 {
            continue;
        }
        // Peaks: (Hz, power of the peak's main lobe).
        let peaks: Vec<(f64, f64)> = (lo.max(2)..=hi)
            .filter(|&j| avg[j] >= strongest * 1e-5 && avg[j] > avg[j - 1] && avg[j] >= avg[j + 1] && avg[j] >= avg[j - 2] && avg[j] >= avg[j + 2])
            .map(|j| {
                let (l, r) = (avg[j - 1].max(1e-300).ln(), avg[j + 1].max(1e-300).ln());
                let c = avg[j].max(1e-300).ln();
                let den = l - 2.0 * c + r;
                let off = if den.abs() > 1e-12 { (0.5 * (l - r) / den).clamp(-0.5, 0.5) } else { 0.0 };
                ((j as f64 + off) * bin, avg[j - 3..=j + 3].iter().sum())
            })
            .collect();
        if peaks.len() < 2 {
            continue;
        }
        let total: f64 = peaks.iter().map(|p| p.1).sum();
        let matches = |f0: f64, f: f64| -> bool {
            let k = (f / f0).round();
            (1.0..=8.0).contains(&k) && (1200.0 * (f / (k * f0)).log2()).abs() <= 25.0 + 0.6 * k * k
        };
        let mut explained = vec![false; peaks.len()];
        let mut notes: Vec<f64> = Vec::new();
        while notes.len() < 6 {
            let best = peaks
                .iter()
                .filter(|(f, _)| (40.0..=2000.0).contains(f))
                .map(|(f0, _)| {
                    let score: f64 = peaks.iter().zip(&explained).filter(|((f, _), e)| !**e && matches(*f0, *f)).map(|((_, p), _)| p).sum();
                    (*f0, score)
                })
                .max_by(|x, y| x.1.total_cmp(&y.1));
            match best {
                Some((f0, score)) if score >= 0.05 * total => {
                    for (i, (f, _)) in peaks.iter().enumerate() {
                        if matches(f0, *f) {
                            explained[i] = true;
                        }
                    }
                    notes.push(f0);
                }
                _ => break,
            }
        }
        let Some(lowest) = notes.iter().copied().reduce(f64::min) else {
            continue;
        };
        let (from, to) = (0.7 * lowest, 8.0 * lowest);
        let in_range = |f: f64| f >= from && f <= to;
        let whole: f64 = peaks.iter().filter(|(f, _)| in_range(*f)).map(|p| p.1).sum();
        let stray: f64 = peaks.iter().zip(&explained).filter(|((f, _), e)| !**e && in_range(*f)).map(|((_, p), _)| p).sum();
        if whole > 0.0 {
            readings.push(db(stray / whole).max(-80.0));
        }
    }
    (!readings.is_empty()).then(|| median(&readings))
}

/// How much four octave bands' levels beat at 20-150 Hz over the
/// sustained stretches: each band's envelope (rectified, 300 Hz low-pass,
/// 1 kHz) in 512 ms pieces, its modulation depth (the 20-150 Hz part's
/// amplitude against the mean), averaged over the bands within 30 dB of
/// the strongest and over the pieces.
fn roughness(sig: &Signal, stretches: &[(usize, usize)]) -> Option<f64> {
    const PIECE: usize = 512;
    let rate = sig.rate;
    let dec = ((rate / 1000.0).round() as usize).max(1);
    let er = rate / dec as f64;
    let fft = Fft::new(PIECE);
    let w = hann(PIECE);
    let wsum2: f64 = w.iter().map(|v| v * v).sum();
    let (k_lo, k_hi) = ((20.0 * PIECE as f64 / er).ceil() as usize, ((150.0 * PIECE as f64 / er) as usize).min(PIECE / 2));
    let mut total = 0.0;
    let mut pieces = 0usize;
    for &(a, b) in stretches {
        let (s, e) = ((a * HOP + N / 2).min(sig.mono.len()), (b * HOP + N / 2).min(sig.mono.len()));
        if e <= s || ((e - s) / dec) < PIECE {
            continue;
        }
        let x = &sig.mono[s..e];
        let mut bands: Vec<(f64, Vec<f64>)> = Vec::new();
        for c in [500.0, 1000.0, 2000.0, 4000.0] {
            if c * 1.42 >= 0.45 * rate {
                continue;
            }
            let mut f = [
                Biquad::highpass(rate, c / 2f64.sqrt(), 0.7071),
                Biquad::highpass(rate, c / 2f64.sqrt(), 0.7071),
                Biquad::lowpass(rate, c * 2f64.sqrt(), 0.7071),
                Biquad::lowpass(rate, c * 2f64.sqrt(), 0.7071),
            ];
            let mut smooth = [Biquad::lowpass(rate, 300.0, 0.7071), Biquad::lowpass(rate, 300.0, 0.7071)];
            let mut env = Vec::with_capacity(x.len() / dec + 1);
            for (i, v) in x.iter().enumerate() {
                let mut y = *v;
                for q in f.iter_mut() {
                    y = q.process(y);
                }
                let mut r = y.abs();
                for q in smooth.iter_mut() {
                    r = q.process(r);
                }
                if i % dec == 0 {
                    env.push(r);
                }
            }
            // The filters' first 50 ms settle.
            let skip = (0.05 * er) as usize;
            let env = env.split_off(skip.min(env.len()));
            let level = env.iter().map(|v| v * v).sum::<f64>() / env.len().max(1) as f64;
            bands.push((level, env));
        }
        let loudest = bands.iter().map(|b| b.0).fold(0.0, f64::max);
        if loudest <= 1e-20 {
            continue;
        }
        let used: Vec<&Vec<f64>> = bands.iter().filter(|b| b.0 >= loudest * 1e-3).map(|b| &b.1).collect();
        let len = used.iter().map(|e| e.len()).min().unwrap_or(0);
        let mut at = 0;
        while at + PIECE <= len {
            let mut depth = 0.0;
            for env in &used {
                let seg = &env[at..at + PIECE];
                let mean = seg.iter().sum::<f64>() / PIECE as f64;
                if mean <= 1e-12 {
                    continue;
                }
                let centred: Vec<f64> = seg.iter().map(|v| v - mean).collect();
                let p = fft.power(&centred, &w);
                // Mean square of the 20-150 Hz part (one-sided, Parseval).
                let ms = 2.0 * p[k_lo..=k_hi].iter().sum::<f64>() / (PIECE as f64 * wsum2);
                depth += (2.0 * ms).sqrt() / mean;
            }
            total += depth / used.len() as f64;
            pieces += 1;
            at += PIECE;
        }
    }
    (pieces > 0).then(|| total / pieces as f64)
}

/// The strongest periodic swing (0.2 to 12 Hz) of `series` over the
/// stretches, each detrended; `None` unless it stands out. `scale` turns
/// the series' unit into the depth's (1 for dB, 1200 for octaves to cents);
/// a swing shallower than `least` (peak to peak) is none.
fn movement(
    stretches: &[(usize, usize)],
    series: &[f64],
    hop_s: f64,
    scale: f64,
    least: f64,
) -> Option<Movement> {
    if stretches.is_empty() {
        return None;
    }
    let pieces: Vec<Vec<f64>> = stretches
        .iter()
        .map(|&(a, b)| {
            let t: Vec<f64> = (a..b).map(|i| i as f64 * hop_s).collect();
            let y = &series[a..b];
            let (slope, intercept, _) = line_fit(&t, y);
            t.iter().zip(y).map(|(t, y)| y - (slope * t + intercept)).collect()
        })
        .collect();
    let samples: usize = pieces.iter().map(Vec::len).sum();
    let longest = pieces.iter().map(Vec::len).max().unwrap_or(0) as f64 * hop_s;
    let mut spectrum = Vec::new();
    let mut rate = 0.2;
    while rate <= 12.0 {
        // A swing needs two periods in the longest stretch.
        if 2.0 / rate <= longest {
            let (mut power, mut amp) = (0.0, 0.0);
            for p in &pieces {
                let (mut re, mut im) = (0.0, 0.0);
                for (n, y) in p.iter().enumerate() {
                    let ph = 2.0 * std::f64::consts::PI * rate * n as f64 * hop_s;
                    re += y * ph.cos();
                    im -= y * ph.sin();
                }
                let m2 = re * re + im * im;
                power += m2;
                // The sinusoid's amplitude in this stretch, weighted by its length.
                amp += 2.0 * m2.sqrt();
            }
            spectrum.push((rate, power / samples as f64, amp / samples as f64));
        }
        rate += 0.05;
    }
    if spectrum.len() < 8 {
        return None;
    }
    let powers: Vec<f64> = spectrum.iter().map(|s| s.1).collect();
    let floor = median(&powers);
    let best = spectrum.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    (best.1 > floor * 6.3 && 2.0 * best.2 * scale >= least).then(|| Movement {
        rate_hz: best.0,
        depth: 2.0 * best.2 * scale,
    })
}

pub fn round(x: f64, digits: i32) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    let s = 10f64.powi(digits);
    json!((x * s).round() / s)
}
fn opt(x: Option<f64>, digits: i32) -> Value {
    x.map_or(Value::Null, |x| round(x, digits))
}
fn moved(m: Option<Movement>, unit: &str, digits: i32) -> Value {
    m.map_or(Value::Null, |m| {
        json!({"rate_hz": round(m.rate_hz, 2), format!("depth_{unit}"): round(m.depth, digits)})
    })
}

/// The bands' differences (render minus reference, each against its own
/// total): `[(hz, difference dB)]`, finite only.
pub fn band_differences(reference: &Profile, render: &Profile) -> Vec<(f64, f64)> {
    BANDS
        .iter()
        .zip(reference.bands.iter().zip(&render.bands))
        .filter(|(_, (a, b))| a.is_finite() && b.is_finite() && **a > -60.0 && **b > -60.0)
        .map(|(hz, (a, b))| (*hz, b - a))
        .collect()
}

fn hz_name(hz: f64) -> String {
    if hz >= 1000.0 {
        format!("{} kHz", hz / 1000.0)
    } else {
        format!("{hz} Hz")
    }
}

/// Render against reference, bounded: the differences and a few plain
/// findings, biggest first.
pub fn compare(reference: &Profile, render: &Profile) -> (Value, Vec<String>) {
    let bands = band_differences(reference, render);
    let mut findings: Vec<(f64, String)> = Vec::new();
    let level = render.level_db - reference.level_db;
    for (hz, d) in &bands {
        if d.abs() >= 3.0 {
            findings.push((
                d.abs(),
                format!(
                    "{} {:.1} dB {} than the reference (relative to the whole)",
                    hz_name(*hz),
                    d.abs(),
                    if *d > 0.0 { "more" } else { "less" }
                ),
            ));
        }
    }
    let octaves = |a: f64, b: f64| (b / a).log2();
    let centroid = (reference.centroid_hz > 0.0 && render.centroid_hz > 0.0)
        .then(|| octaves(reference.centroid_hz, render.centroid_hz));
    if let Some(c) = centroid.filter(|c| c.abs() >= 0.25) {
        findings.push((
            c.abs() * 8.0,
            format!(
                "the render is {:.2} octave {} (centroid {:.0} Hz against {:.0} Hz)",
                c.abs(),
                if c > 0.0 { "brighter" } else { "darker" },
                render.centroid_hz,
                reference.centroid_hz
            ),
        ));
    }
    let drop = |p: &Profile| Some(octaves(p.attack_centroid_hz?, p.sustain_centroid_hz?));
    let (ref_drop, ren_drop) = (drop(reference), drop(render));
    if let (Some(a), Some(b)) = (ref_drop, ren_drop) {
        if (a - b).abs() >= 0.3 {
            findings.push((
                (a - b).abs() * 6.0,
                format!(
                    "after the attack the reference's brightness changes by {a:+.2} octave into the sustain, the render's by {b:+.2}"
                ),
            ));
        }
    }
    if let (Some(a), Some(b)) = (reference.decay_db_per_s, render.decay_db_per_s) {
        if (a - b).abs() >= 2.0 {
            findings.push((
                (a - b).abs() / 2.0,
                format!(
                    "held notes fall {:.1} dB/s in the reference, {:.1} dB/s in the render",
                    -a, -b
                ),
            ));
        }
    }
    for (name, r, m, unit) in [
        ("level", reference.amplitude, render.amplitude, "dB"),
        ("tone", reference.spectral, render.spectral, "cents"),
    ] {
        match (r, m) {
            (Some(r), None) => findings.push((
                6.0,
                format!(
                    "the reference's {name} moves at {:.2} Hz ({:.1} {unit} peak to peak); the render's does not",
                    r.rate_hz, r.depth
                ),
            )),
            (None, Some(m)) => findings.push((
                4.0,
                format!(
                    "the render's {name} moves at {:.2} Hz ({:.1} {unit}); the reference's does not",
                    m.rate_hz, m.depth
                ),
            )),
            (Some(r), Some(m)) if (r.rate_hz / m.rate_hz).log2().abs() > 0.4 || (r.depth - m.depth).abs() > r.depth.max(m.depth) * 0.5 => findings.push((
                4.0,
                format!(
                    "{name} movement: reference {:.2} Hz, {:.1} {unit}; render {:.2} Hz, {:.1} {unit}",
                    r.rate_hz, r.depth, m.rate_hz, m.depth
                ),
            )),
            _ => {}
        }
    }
    for (who, p) in [("reference", reference), ("render", render)] {
        if p.silent {
            findings.push((20.0, format!("the {who} is silent: nothing sounds above digital silence")));
        }
    }
    if let (Some(a), Some(b)) = (reference.width, render.width) {
        if (a - b).abs() >= 0.15 {
            findings.push((
                3.0,
                format!(
                    "stereo width {a:.2} in the reference, {b:.2} in the render (0 is mono)"
                ),
            ));
        }
    }
    match (reference.noise_db, render.noise_db) {
        (Some(a), Some(b)) if b - a >= 6.0 => findings.push((
            5.0,
            format!("the render's noise floor is {:.0} dB higher ({b:.0} against {a:.0} dBFS, both measured in a real silence)", b - a),
        )),
        (None, Some(b)) if render.hiss => findings.push((
            5.0,
            format!("the render hisses at {b:.0} dBFS in its silences; the reference has no real silence to compare"),
        )),
        _ => {}
    }
    feel_findings(reference, render, &mut findings);
    findings.sort_by(|a, b| b.0.total_cmp(&a.0));
    let words: Vec<String> = findings.into_iter().take(6).map(|f| f.1).collect();
    let side = |p: &Profile| {
        json!({
            "attack_hz": opt(p.attack_centroid_hz, 0), "sustain_hz": opt(p.sustain_centroid_hz, 0),
            "change_octaves": opt(drop(p), 2),
        })
    };
    let data = json!({
        "sign": "render minus reference",
        "level_db": round(level, 1),
        "bands": BANDS.iter().zip(reference.bands.iter().zip(&render.bands)).map(|(hz, (a, b))| json!({
            "hz": hz, "reference_db": round(*a, 1), "render_db": round(*b, 1),
            "difference_db": if a.is_finite() && b.is_finite() && *a > -60.0 && *b > -60.0 { round(b - a, 1) } else { Value::Null },
        })).collect::<Vec<_>>(),
        "bands_note": "each band's share of the sounding power (dB), so level is not tone; level_db is the level",
        "centroid": {"reference_hz": round(reference.centroid_hz, 0), "render_hz": round(render.centroid_hz, 0), "difference_octaves": opt(centroid, 2)},
        "brightness_after_attack": {"reference": side(reference), "render": side(render)},
        "decay_while_held_db_per_s": {"reference": opt(reference.decay_db_per_s, 1), "render": opt(render.decay_db_per_s, 1)},
        "level_movement": {"reference": moved(reference.amplitude, "db", 1), "render": moved(render.amplitude, "db", 1)},
        "spectral_movement": {"reference": moved(reference.spectral, "cents", 0), "render": moved(render.spectral, "cents", 0)},
        "stereo": {"reference": stereo_json(reference), "render": stereo_json(render),
                   "note": "correlation 1 and width 0 is mono; silent means nothing sounded"},
        "noise_floor": {"reference": noise_json(reference), "render": noise_json(render)},
        "feel": {
            "reference": feel_json(reference), "render": feel_json(render),
            "note": "stray_partials_db: held power in partials no note's harmonics explain (intermodulation; drive on chords raises it; under -40 clean, over -25 distorted); roughness: 20-150 Hz beating of the level on held notes and chords (0 steady; drive and intermodulation raise it); bell: upper partials (3.5-16 x the lowest strong partial) against it after each onset; pluck: attack 10-90 % and the fall in the first 200 ms; level_spread_db: 10th to 90th percentile of the sounding level (smaller is more held in)",
        },
        "findings": words,
    });
    (data, words)
}

fn stereo_json(p: &Profile) -> Value {
    match (p.correlation, p.width) {
        (Some(c), Some(w)) => json!({"correlation": round(c, 2), "width": round(w, 2),
            "words": if w < 0.1 { "mono or nearly" } else if w < 0.4 { "narrow" } else if w < 0.9 { "wide" } else { "very wide" }}),
        _ => json!({"silent": true}),
    }
}
fn noise_json(p: &Profile) -> Value {
    match p.noise_db {
        Some(n) => json!({"found": true, "dbfs": round(n, 1), "hiss": p.hiss}),
        None => json!({"found": false, "why": p.noise_note}),
    }
}

/// The feel readings of one side in plain words.
pub fn feel_words(p: &Profile) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(i) = p.inharmonic_db {
        out.push(if i < CLEAN_DB {
            format!("clean on held notes and chords: every strong partial belongs to a note ({i:.0} dB stray)")
        } else if i < DISTORTED_DB {
            format!("a little dirty on held notes and chords: some partials belong to no note, the intermodulation of light drive ({i:.0} dB stray)")
        } else {
            format!("distorted on held notes and chords: strong partials that belong to no note, the intermodulation of drive ({i:.0} dB stray)")
        });
    }
    if let Some(r) = p.roughness {
        out.push(if r < 0.15 {
            format!("steady: its level hardly beats ({r:.2})")
        } else {
            format!("its level beats audibly at 20-150 Hz ({r:.2}; close intervals and drive both do this)")
        });
    }
    if let Some(b) = p.bell {
        let d = b.upper_db_per_s - b.fundamental_db_per_s;
        out.push(if d >= -4.0 && b.upper_vs_fundamental_db >= -15.0 {
            format!("bell-like: the upper partials ring on as long as the fundamental ({:.0} against {:.0} dB/s) and sit {:.0} dB under it", b.upper_db_per_s, b.fundamental_db_per_s, -b.upper_vs_fundamental_db)
        } else if d <= -15.0 {
            format!("not bell-like: the upper partials die away quickly ({:.0} dB/s against the fundamental's {:.0}), leaving a pure tone", b.upper_db_per_s, b.fundamental_db_per_s)
        } else {
            format!("the upper partials fade somewhat faster than the fundamental ({:.0} against {:.0} dB/s)", b.upper_db_per_s, b.fundamental_db_per_s)
        });
    }
    if let Some(k) = p.pluck {
        let fall = k.upper_fall_db.map_or(String::new(), |f| format!("; the upper partials fall {f:.0} dB in the first 200 ms"));
        out.push(match k.attack_ms {
            Some(a) if a < 10.0 && k.upper_fall_db.is_some_and(|f| f >= 12.0) => format!("plucked: a sharp attack ({a:.0} ms){fall}"),
            Some(a) if a > 40.0 => format!("soft: it swells in over {a:.0} ms{fall}"),
            Some(a) => format!("struck: a {a:.0} ms attack{fall}"),
            None => format!("attack not measurable (the notes overlap){fall}"),
        });
    }
    out
}

/// Stray (intermodulation) power under which held sound reads clean, and
/// over which it reads distorted (dB): a clean triad of harmonic tones
/// reads about -80, driven into tanh at 1, 2, 4 and 8 times about -62,
/// -51, -30 and -17 (tests below).
pub const CLEAN_DB: f64 = -40.0;
pub const DISTORTED_DB: f64 = -25.0;

fn feel_json(p: &Profile) -> Value {
    json!({
        "stray_partials_db": opt(p.inharmonic_db, 1),
        "roughness": opt(p.roughness, 3),
        "bell": p.bell.map_or(Value::Null, |b| json!({
            "fundamental_db_per_s": round(b.fundamental_db_per_s, 1),
            "upper_db_per_s": round(b.upper_db_per_s, 1),
            "upper_vs_fundamental_db": round(b.upper_vs_fundamental_db, 1),
        })),
        "pluck": p.pluck.map_or(Value::Null, |k| json!({
            "attack_ms": opt(k.attack_ms, 0),
            "fundamental_fall_200ms_db": opt(k.fundamental_fall_db, 1),
            "upper_fall_200ms_db": opt(k.upper_fall_db, 1),
        })),
        "level_spread_db": opt(p.spread_db, 1),
        "onsets": p.onsets,
        "words": feel_words(p),
    })
}

/// The feel differences worth saying, in the person's words.
fn feel_findings(reference: &Profile, render: &Profile, findings: &mut Vec<(f64, String)>) {
    if let (Some(a), Some(b)) = (reference.inharmonic_db, render.inharmonic_db) {
        if (b - a).abs() >= 10.0 && a.max(b) >= CLEAN_DB {
            findings.push((
                7.0,
                if b > a {
                    format!("the render is more distorted on held notes and chords: {b:.0} dB of stray partials (intermodulation) against {a:.0}; lower the drive or saturation, or the voice's own shaper")
                } else {
                    format!("the reference is more distorted on held notes and chords: {a:.0} dB of stray partials (intermodulation) against the render's {b:.0}")
                },
            ));
        }
    }
    if let (Some(a), Some(b)) = (reference.bell, render.bell) {
        let (da, db_) = (a.upper_db_per_s - a.fundamental_db_per_s, b.upper_db_per_s - b.fundamental_db_per_s);
        let level = b.upper_vs_fundamental_db - a.upper_vs_fundamental_db;
        if db_ - da >= 6.0 || level >= 6.0 {
            findings.push((
                6.0,
                format!("the render is more bell-like: its upper partials ring on longer or louder against the fundamental ({:+.0} dB/s against {:+.0} relative to the fundamental; {:.0} against {:.0} dB under it)", db_, da, -b.upper_vs_fundamental_db, -a.upper_vs_fundamental_db),
            ));
        } else if da - db_ >= 6.0 || level <= -6.0 {
            findings.push((
                5.0,
                format!("the reference is more bell-like: its upper partials ring on longer or louder against the fundamental ({:+.0} dB/s against the render's {:+.0}; {:.0} against {:.0} dB under it)", da, db_, -a.upper_vs_fundamental_db, -b.upper_vs_fundamental_db),
            ));
        }
    }
    if let (Some(a), Some(b)) = (reference.pluck, render.pluck) {
        if let (Some(x), Some(y)) = (a.attack_ms, b.attack_ms) {
            if (y - x).abs() >= 5.0 && (y.max(1.0) / x.max(1.0)).log2().abs() >= 1.0 {
                findings.push((
                    5.0,
                    format!("the render's attack is {} ({y:.0} ms against {x:.0} ms)", if y < x { "sharper, more plucked" } else { "softer" }),
                ));
            }
        }
        if let (Some(x), Some(y)) = (a.upper_fall_db, b.upper_fall_db) {
            if (y - x).abs() >= 6.0 {
                findings.push((
                    4.0,
                    format!("in the first 200 ms the render's upper partials fall {y:.0} dB, the reference's {x:.0} dB ({})", if y > x { "the render is more plucked" } else { "the render holds its brightness longer" }),
                ));
            }
        }
    }
}

/// `audio` from `from` to `to` seconds (either may be absent).
pub fn excerpt(audio: &Audio, from: Option<f64>, to: Option<f64>) -> Audio {
    let rate = f64::from(audio.rate);
    let n = audio.left.len();
    let a = from.map_or(0, |s| ((s.max(0.0) * rate) as usize).min(n));
    let b = to.map_or(n, |s| ((s.max(0.0) * rate) as usize).min(n)).max(a);
    Audio {
        rate: audio.rate,
        left: audio.left[a..b].to_vec(),
        right: audio.right[a..b].to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, seconds: f64, mut f: impl FnMut(f64) -> f64) -> Audio {
        let n = (seconds * f64::from(rate)) as usize;
        let x: Vec<f32> = (0..n).map(|i| f(i as f64 / f64::from(rate)) as f32).collect();
        Audio { rate, left: x.clone(), right: x }
    }
    fn rich(t: f64, hz: f64, tilt: f64) -> f64 {
        (1..12).map(|h| (2.0 * std::f64::consts::PI * hz * h as f64 * t).sin() * (h as f64).powf(tilt)).sum::<f64>() * 0.05
    }

    #[test]
    fn a_darker_render_reads_darker_band_by_band_and_a_tremolo_is_found() {
        let reference = tone(48000, 6.0, |t| rich(t, 220.0, -0.5) * (1.0 + 0.4 * (2.0 * std::f64::consts::PI * 0.8 * t).sin()));
        let render = tone(48000, 6.0, |t| rich(t, 220.0, -1.5));
        let (a, b) = (profile(&reference), profile(&render));
        let mv = a.amplitude.expect("the reference's tremolo");
        assert!((mv.rate_hz - 0.8).abs() < 0.1, "{mv:?}");
        assert!(mv.depth > 3.0, "{mv:?}");
        assert!(b.amplitude.is_none(), "{:?}", b.amplitude);
        let (data, words) = compare(&a, &b);
        let k2 = data["bands"][6]["difference_db"].as_f64().unwrap();
        assert!(k2 < -6.0, "2 kHz darker: {k2}");
        assert!(data["centroid"]["difference_octaves"].as_f64().unwrap() < 0.0);
        assert!(words.iter().any(|w| w.contains("moves at")), "{words:?}");
        assert!(serde_json::to_string(&data).unwrap().len() < 4000);
    }

    const PI2: f64 = 2.0 * std::f64::consts::PI;

    /// A held chord (C, E, G, B flat at 220 Hz up) of eight harmonics each,
    /// 4 s, optionally driven into tanh.
    fn chord(drive: f64) -> Audio {
        tone(48000, 4.0, |t| {
            let x: f64 = [1.0, 1.2599, 1.4983]
                .iter()
                .map(|r| (1..9).map(|h| (PI2 * 220.0 * r * h as f64 * t).sin() / h as f64).sum::<f64>())
                .sum::<f64>()
                * 0.08;
            if drive > 0.0 { (x * drive).tanh() / drive.tanh().max(1e-9) * 0.3 } else { x }
        })
    }

    #[test]
    fn a_driven_chord_reads_more_distorted_than_a_clean_one() {
        let (clean, driven) = (profile(&chord(0.0)), profile(&chord(4.0)));
        let (a, b) = (clean.inharmonic_db.unwrap(), driven.inharmonic_db.unwrap());
        assert!(a < CLEAN_DB - 20.0, "clean {a}");
        assert!(b > CLEAN_DB, "driven {b}");
        assert!(feel_words(&clean)[0].starts_with("clean"), "{:?}", feel_words(&clean));
        let (_, words) = compare(&clean, &driven);
        assert!(words.iter().any(|w| w.contains("render is more distorted")), "{words:?}");
    }

    /// Notes every 1.5 s at 220 Hz: harmonics 1-10, the upper ones decaying
    /// at `upper` 1/s against the fundamental's 1/s, the attack `attack` s.
    fn notes(upper: f64, attack: f64) -> Audio {
        tone(48000, 6.5, |t| {
            let at = t % 1.5;
            if t > 6.0 { return 0.0; }
            let a = (at / attack.max(1e-4)).min(1.0);
            let mut x = (PI2 * 220.0 * t).sin() * (-1.0 * at).exp();
            for h in 2..11 {
                let rate = if h >= 4 { upper } else { 1.0 };
                x += (PI2 * 220.0 * h as f64 * t).sin() * 0.5 / h as f64 * (-rate * at).exp();
            }
            x * a * 0.2
        })
    }

    #[test]
    fn bell_and_pluck_read_the_upper_partials_and_the_attack() {
        let bell = profile(&notes(1.0, 0.002));
        let pluck = profile(&notes(25.0, 0.002));
        let soft = profile(&notes(1.0, 0.08));
        let b = bell.bell.expect("bell reading");
        let p = pluck.bell.expect("pluck's bell reading");
        eprintln!("bell {b:?} pluck {p:?} {:?} soft {:?}", pluck.pluck, soft.pluck);
        assert!(b.upper_db_per_s - b.fundamental_db_per_s > -4.0, "{b:?}");
        assert!(p.upper_db_per_s - p.fundamental_db_per_s < -15.0, "{p:?}");
        assert!(feel_words(&bell).iter().any(|w| w.starts_with("bell-like")), "{:?}", feel_words(&bell));
        let k = pluck.pluck.unwrap();
        assert!(k.attack_ms.unwrap() < 10.0 && k.upper_fall_db.unwrap() > 12.0, "{k:?}");
        assert!(feel_words(&pluck).iter().any(|w| w.starts_with("plucked")), "{:?}", feel_words(&pluck));
        assert!(soft.pluck.unwrap().attack_ms.unwrap() > 40.0, "{:?}", soft.pluck);
        let (_, words) = compare(&pluck, &bell);
        assert!(words.iter().any(|w| w.contains("more bell-like")), "{words:?}");
    }

    #[test]
    fn a_near_mono_render_reads_correlation_one_and_width_zero() {
        let n = 48000 * 3;
        let left: Vec<f32> = (0..n).map(|i| (rich(i as f64 / 48000.0, 220.0, -1.0) * 0.5) as f32).collect();
        let right: Vec<f32> = left.iter().enumerate().map(|(i, v)| v * 0.97 + 1e-4 * ((i * 7919 % 101) as f32 / 101.0 - 0.5)).collect();
        // Quiet: the old reading gated it all away and said 0 and 0.
        let quiet = |x: &[f32]| x.iter().map(|v| v * 0.05).collect::<Vec<_>>();
        for (l, r) in [(left.clone(), right.clone()), (quiet(&left), quiet(&right))] {
            let p = profile(&Audio { rate: 48000, left: l, right: r });
            assert!(p.stereo);
            assert!(p.correlation.unwrap() > 0.99, "{:?}", p.correlation);
            assert!(p.width.unwrap() < 0.05, "{:?}", p.width);
        }
        let silent = profile(&Audio { rate: 48000, left: vec![0.0; n], right: vec![0.0; n] });
        assert!(silent.silent && silent.correlation.is_none() && silent.width.is_none());
        let (data, words) = compare(&profile(&Audio { rate: 48000, left, right }), &silent);
        assert_eq!(data["stereo"]["render"]["silent"], true);
        assert!(words.iter().any(|w| w.contains("render is silent")), "{words:?}");
    }

    #[test]
    fn music_with_no_silence_reports_no_noise_floor() {
        // A held pad that never stops, swelling between loud and quiet.
        let pad = tone(48000, 8.0, |t| rich(t, 196.0, -1.0) * (0.55 + 0.45 * (PI2 * 0.25 * t).sin()));
        let p = profile(&pad);
        assert!(p.noise_db.is_none(), "{:?}", p.noise_db);
        assert!(p.noise_note.starts_with("none found"), "{}", p.noise_note);
        let (data, words) = compare(&p, &p);
        assert_eq!(data["noise_floor"]["render"]["found"], false);
        assert!(!words.iter().any(|w| w.contains("noise")), "{words:?}");
        // With real silence (hiss alone) between notes, a floor is found.
        let mut seed = 1u64;
        let mut hiss = move || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 2e-3 };
        let gaps = tone(48000, 8.0, |t| if t % 2.0 < 1.0 { rich(t, 196.0, -1.0) } else { 0.0 } + hiss());
        let g = profile(&gaps);
        assert!(g.noise_db.is_some_and(|n| n < -40.0), "{:?} {}", g.noise_db, g.noise_note);
    }
}
