//! Onset detection: SuperFlux-style log spectral flux (each bin against the
//! maximum of its neighbours two frames back, so vibrato and wow do not read
//! as onsets) plus a magnitude-weighted phase deviation, over a per-bin noise
//! floor; an adaptive median threshold; and a persistence check (the level or
//! the spectrum must stay changed 20-70 ms later) that rejects clicks and
//! crackle. Attacks closer than [`GROUP_SECONDS`] form one event (a strum's
//! strings), and each event keeps its sub-attacks.
use super::dsp::{db, hann, median, Fft};
use super::Signal;
use std::f64::consts::PI;

/// STFT frame and hop at the analysis rate.
const FRAME: usize = 2048;
const HOP: usize = 240;
/// Attacks within this many seconds of each other are one event.
pub const GROUP_SECONDS: f64 = 0.06;

#[derive(Clone, Debug)]
pub struct Event {
    /// The first attack's start (seconds): 10 % of the amplitude rise.
    pub onset: f64,
    /// Start of the level rise (where the envelope leaves the level before).
    pub rise: f64,
    /// The attack peak (seconds) and its RMS level (dBFS, 2 ms window).
    pub peak: f64,
    pub peak_db: f64,
    /// 10-90 % amplitude rise time (seconds).
    pub attack: f64,
    /// Every attack (onset function peak) grouped into this event.
    pub attacks: Vec<f64>,
    /// The onset function's peak height (dB per bin).
    pub strength: f64,
}

pub struct Onsets {
    pub events: Vec<Event>,
    /// The onset function, one value per [`HOP`] samples (for strums).
    pub odf: Vec<f64>,
    pub hop_seconds: f64,
}

fn princarg(p: f64) -> f64 {
    p - 2.0 * PI * ((p + PI) / (2.0 * PI)).floor()
}

/// `noise_db`: the noise floor (dBFS), when measured; an event must peak
/// 12 dB above it.
pub fn detect(sig: &Signal, noise_db: f64) -> Onsets {
    let rate = sig.rate;
    let x = &sig.mono;
    let frames = x.len() / HOP + 1;
    let fft = Fft::new(FRAME);
    let window = hann(FRAME);
    let bins = ((16000.0 / rate * FRAME as f64) as usize).min(FRAME / 2);
    let first = ((30.0 / rate * FRAME as f64) as usize).max(1);
    // One frame's dB magnitudes and phases (bins first..bins).
    let frame = |n: usize| -> (Vec<f64>, Vec<f64>) {
        let mut re = vec![0.0; FRAME];
        let mut im = vec![0.0; FRAME];
        let centre = n * HOP;
        for i in 0..FRAME {
            let j = centre as isize + i as isize - (FRAME / 2) as isize;
            if j >= 0 && (j as usize) < x.len() {
                re[i] = x[j as usize] * window[i];
            }
        }
        fft.forward(&mut re, &mut im);
        let mut m = vec![-300.0; bins];
        let mut p = vec![0.0; bins];
        for k in first..bins {
            m[k] = db(re[k] * re[k] + im[k] * im[k]);
            p[k] = im[k].atan2(re[k]);
        }
        (m, p)
    };
    // Pass 1, per-bin floor: the 10th percentile over time (1 dB histogram),
    // and never more than 90 dB below the loudest bin.
    const LOW: f64 = -250.0;
    const BUCKETS: usize = 300;
    let mut hist = vec![0u32; bins * BUCKETS];
    let mut loudest = f64::MIN;
    for n in 0..frames {
        let (m, _) = frame(n);
        for k in first..bins {
            loudest = loudest.max(m[k]);
            let b = ((m[k] - LOW).max(0.0) as usize).min(BUCKETS - 1);
            hist[k * BUCKETS + b] += 1;
        }
    }
    let floor: Vec<f64> = (0..bins)
        .map(|k| {
            let target = (frames as f64 * 0.1).ceil() as u32;
            let mut count = 0;
            let mut level = LOW;
            for b in 0..BUCKETS {
                count += hist[k * BUCKETS + b];
                if count >= target {
                    level = LOW + b as f64 + 0.5;
                    break;
                }
            }
            (level + 10.0).max(loudest - 90.0)
        })
        .collect();
    // Pass 2: flux and phase deviation, streaming three frames.
    let used = (bins - first) as f64;
    let mut odf = vec![0.0; frames];
    let mut ring: Vec<(Vec<f64>, Vec<f64>)> = Vec::with_capacity(3);
    for (n, out) in odf.iter_mut().enumerate() {
        let cur = frame(n);
        if ring.len() == 2 {
            let (m2, p2) = &ring[0];
            let (_, p1) = &ring[1];
            let (m0, p0) = &cur;
            let (mut flux, mut dev) = (0.0, 0.0);
            for k in first..bins {
                let y = m0[k].max(floor[k]);
                let lo = k.saturating_sub(1).max(first);
                let hi = (k + 1).min(bins - 1);
                let back = (lo..=hi)
                    .map(|j| m2[j].max(floor[j]))
                    .fold(f64::MIN, f64::max);
                flux += (y - back).max(0.0);
                if y > floor[k] {
                    let d = princarg(p0[k] - 2.0 * p1[k] + p2[k]);
                    dev += (y - floor[k]) * d.abs() / PI;
                }
            }
            *out = (flux + 0.05 * dev) / used;
            ring.remove(0);
        }
        ring.push(cur);
    }
    let odf = super::dsp::smooth(&odf, 3);
    let peak = odf.iter().copied().fold(0.0, f64::max);
    let mad = {
        let m = median(&odf);
        let dev: Vec<f64> = odf.iter().map(|v| (v - m).abs()).collect();
        median(&dev) * 1.4826
    };
    let delta = (0.12f64).max(0.06 * peak).max(3.0 * mad);
    let reach = (0.15 * rate / HOP as f64) as usize;
    let local = (0.012 * rate / HOP as f64) as usize;
    let mut picks = Vec::new();
    for n in 2..frames {
        let a = n.saturating_sub(local);
        let b = (n + local + 1).min(frames);
        if odf[n] < odf[a..b].iter().copied().fold(f64::MIN, f64::max) {
            continue;
        }
        let ta = n.saturating_sub(reach);
        let tb = (n + reach + 1).min(frames);
        let theta = median(&odf[ta..tb]) + delta;
        if odf[n] > theta {
            picks.push(n);
        }
    }
    // Persistence: the level or the spectrum stays changed after the attack.
    let env = sig.power_envelope(0.001, 0.002);
    let level = |a: f64, b: f64| -> f64 {
        let i = ((a * 1000.0).max(0.0) as usize).min(env.len());
        let j = ((b * 1000.0).max(0.0) as usize).min(env.len());
        if j <= i {
            return 0.0;
        }
        env[i..j].iter().sum::<f64>() / (j - i) as f64
    };
    let hop_s = HOP as f64 / rate;
    let mut attacks: Vec<(f64, f64)> = Vec::new();
    for &n in &picks {
        let t = n as f64 * hop_s;
        let before = level(t - 0.06, t - 0.01);
        let after = level(t + 0.02, t + 0.07);
        let louder = after > 2.0 * before.max(1e-14);
        // The spectrum rises and stays risen: two frames after (50 and
        // 80 ms) against one before, so a click in one frame does not count.
        let rose = |at: f64| -> bool {
            let fa = ((t - 0.04) / hop_s).round().max(0.0) as usize;
            let fb = (((t + at) / hop_s).round() as usize).min(frames - 1);
            let (ma, _) = frame(fa);
            let (mb, _) = frame(fb);
            let mut rising = 0usize;
            let mut live = 0usize;
            for k in first..bins {
                let a = ma[k].max(floor[k]);
                let b = mb[k].max(floor[k]);
                if b > floor[k] {
                    live += 1;
                    if b - a >= 9.0 {
                        rising += 1;
                    }
                }
            }
            live > 0 && rising * 20 >= live && rising >= 3
        };
        let changed = rose(0.05) && rose(0.08);
        // A stop broadens the spectrum too; an onset never leaves it quieter.
        let not_quieter = after >= 0.8 * before;
        if louder || (changed && not_quieter) {
            attacks.push((t, odf[n]));
        }
    }
    // Group attacks into events and place each event's onset on the envelope.
    let mut events: Vec<Event> = Vec::new();
    let mut group: Vec<(f64, f64)> = Vec::new();
    let flush = |group: &mut Vec<(f64, f64)>, events: &mut Vec<Event>| {
        if group.is_empty() {
            return;
        }
        let t = group[0].0;
        let strength = group.iter().map(|g| g.1).fold(0.0, f64::max);
        events.push(place(
            &env,
            t,
            group.iter().map(|g| g.0).collect(),
            strength,
        ));
        group.clear();
    };
    for a in attacks {
        if let Some(last) = group.last() {
            if a.0 - last.0 > GROUP_SECONDS {
                flush(&mut group, &mut events);
            }
        }
        group.push(a);
    }
    flush(&mut group, &mut events);
    if noise_db.is_finite() {
        events.retain(|e| e.peak_db >= noise_db + 12.0);
    }
    Onsets {
        events,
        odf,
        hop_seconds: hop_s,
    }
}

/// Place an event's onset, rise, peak and attack time on the 1 ms power
/// envelope around the onset-function peak at `t`.
fn place(env: &[f64], t: f64, attacks: Vec<f64>, strength: f64) -> Event {
    let ms = |s: f64| ((s * 1000.0).round().max(0.0) as usize).min(env.len().saturating_sub(1));
    let last = *attacks.last().unwrap_or(&t);
    let (a, b) = (ms(t - 0.05), ms(last + 0.06));
    let amp: Vec<f64> = env.iter().map(|p| p.sqrt()).collect();
    let mut p = a;
    for i in ms(t - 0.02)..=b {
        if amp[i] > amp[p] {
            p = i;
        }
    }
    let pre_i = (a..=p)
        .min_by(|&i, &j| amp[i].total_cmp(&amp[j]))
        .unwrap_or(a);
    let pre = amp[pre_i];
    let peak = amp[p];
    let at = |frac: f64| -> usize {
        let target = pre + frac * (peak - pre);
        (pre_i..=p).find(|&i| amp[i] >= target).unwrap_or(p)
    };
    let i10 = at(0.1);
    let i90 = at(0.9);
    // The level before the attack: the median over 40-5 ms before it.
    let b0 = i10.saturating_sub(40);
    let b1 = i10.saturating_sub(5).max(b0 + 1);
    let base = super::dsp::median(&amp[b0..b1]);
    let rise = (b0..=i10)
        .rev()
        .find(|&i| amp[i] <= base * 1.5)
        .unwrap_or(pre_i);
    Event {
        onset: i10 as f64 / 1000.0,
        rise: rise as f64 / 1000.0,
        peak: p as f64 / 1000.0,
        peak_db: db(peak * peak),
        attack: (i90 as f64 - i10 as f64) / 1000.0,
        attacks,
        strength,
    }
}
