//! Measurements of one phrase render (48 kHz stereo).
use serde_json::{json, Value};

const RATE: f64 = 48000.0;
pub const BANDS: [f64; 8] = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];

fn biquad(x: &[f64], b: [f64; 3], a: [f64; 3]) -> Vec<f64> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let y = b[0] * v + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}
fn chan(frames: &[[f32; 2]], c: usize) -> Vec<f64> {
    frames.iter().map(|f| f64::from(f[c])).collect()
}
fn db(e: f64) -> f64 {
    10.0 * (e + 1e-20).log10()
}
/// Octave band energies (dB, mean square over both channels).
pub fn bands(frames: &[[f32; 2]]) -> Vec<f64> {
    BANDS
        .iter()
        .map(|&hz| {
            let w = std::f64::consts::TAU * hz / RATE;
            let alpha = w.sin() * (std::f64::consts::LN_2 / 2.0 * w / w.sin()).sinh();
            let a0 = 1.0 + alpha;
            let b = [alpha / a0, 0.0, -alpha / a0];
            let a = [1.0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0];
            let mut sum = 0.0;
            for c in 0..2 {
                sum += biquad(&chan(frames, c), b, a)
                    .iter()
                    .map(|y| y * y)
                    .sum::<f64>();
            }
            db(sum / (2 * frames.len().max(1)) as f64)
        })
        .collect()
}
/// Integrated loudness (BS.1770-4, gated), LUFS.
pub fn lufs(frames: &[[f32; 2]]) -> f64 {
    let s1b = [1.53512485958697, -2.69169618940638, 1.19839281085285];
    let s1a = [1.0, -1.69065929318241, 0.73248077421585];
    let s2b = [1.0, -2.0, 1.0];
    let s2a = [1.0, -1.99004745483398, 0.99007225036621];
    let k: Vec<Vec<f64>> = (0..2)
        .map(|c| biquad(&biquad(&chan(frames, c), s1b, s1a), s2b, s2a))
        .collect();
    let block = (0.4 * RATE) as usize;
    let hop = block / 4;
    let mut zs = Vec::new();
    let mut i = 0;
    while i + block <= frames.len() {
        let z: f64 = (0..2)
            .map(|c| k[c][i..i + block].iter().map(|y| y * y).sum::<f64>() / block as f64)
            .sum();
        zs.push(z);
        i += hop;
    }
    let l = |z: f64| -0.691 + 10.0 * (z + 1e-30).log10();
    let abs: Vec<f64> = zs.iter().copied().filter(|&z| l(z) > -70.0).collect();
    if abs.is_empty() {
        return -99.0;
    }
    let rel = l(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
    let gated: Vec<f64> = abs.into_iter().filter(|&z| l(z) > rel).collect();
    l(gated.iter().sum::<f64>() / gated.len().max(1) as f64)
}
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (ur, ui) = (re[i + k], im[i + k]);
                let (vr, vi) = (
                    re[i + k + len / 2] * c - im[i + k + len / 2] * s,
                    re[i + k + len / 2] * s + im[i + k + len / 2] * c,
                );
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + len / 2] = ur - vr;
                im[i + k + len / 2] = ui - vi;
            }
        }
        len <<= 1;
    }
}
/// Power-weighted spectral centroid (Hz) of the mid signal, 4096 Hann frames.
pub fn centroid(frames: &[[f32; 2]]) -> f64 {
    let n = 4096;
    let mut num = 0.0;
    let mut den = 0.0;
    let mut i = 0;
    while i + n <= frames.len() {
        let mut re: Vec<f64> = (0..n)
            .map(|k| {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / n as f64).cos();
                w * 0.5 * f64::from(frames[i + k][0] + frames[i + k][1])
            })
            .collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        for b in 1..n / 2 {
            let p = re[b] * re[b] + im[b] * im[b];
            num += p * b as f64 * RATE / n as f64;
            den += p;
        }
        i += n / 2;
    }
    num / den.max(1e-30)
}
/// Side/mid energy (dB) and inter-channel correlation.
pub fn width(frames: &[[f32; 2]]) -> (f64, f64) {
    let (mut m, mut s, mut lr, mut ll, mut rr) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for f in frames {
        let (l, r) = (f64::from(f[0]), f64::from(f[1]));
        m += (l + r) * (l + r) / 4.0;
        s += (l - r) * (l - r) / 4.0;
        lr += l * r;
        ll += l * l;
        rr += r * r;
    }
    (db(s) - db(m), lr / (ll * rr).sqrt().max(1e-30))
}
/// Schroeder decay of the tail from `from` seconds (after the onset) to the
/// end: EDT and T20 (as RT60, seconds), and the tail's energy over the
/// last held moment's (dB).
pub fn tail(frames: &[[f32; 2]], from: usize) -> Value {
    let e: Vec<f64> = frames[from..]
        .iter()
        .map(|f| f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2))
        .collect();
    let mut edc = vec![0.0; e.len()];
    let mut acc = 0.0;
    for i in (0..e.len()).rev() {
        acc += e[i];
        edc[i] = acc;
    }
    let total = edc[0].max(1e-30);
    let at = |level: f64| {
        edc.iter()
            .position(|&v| db(v / total) <= level)
            .map(|i| i as f64 / RATE)
    };
    let edt = at(-10.0).map(|t| t * 6.0);
    let t20 = match (at(-5.0), at(-25.0)) {
        (Some(a), Some(b)) => Some((b - a) * 3.0),
        _ => None,
    };
    let t30 = match (at(-5.0), at(-35.0)) {
        (Some(a), Some(b)) => Some((b - a) * 2.0),
        _ => None,
    };
    json!({"edt": edt, "rt60_t20": t20, "rt60_t30": t30})
}
fn round(v: f64, places: i32) -> f64 {
    let p = 10f64.powi(places);
    (v * p).round() / p
}
/// All the measurements; `staccato_off` is the staccato chord's key up
/// (seconds after the phrase's first frame).
pub fn measure(frames: &[[f32; 2]], staccato_off: f64) -> Value {
    // The first sounding frame (the keys' latency).
    let onset = frames
        .iter()
        .position(|f| f[0].abs().max(f[1].abs()) > 1e-4)
        .unwrap_or(0);
    let s = |t: f64| (onset + (t * RATE) as usize).min(frames.len());
    let phrase = &frames[onset..s(6.9)];
    let b = bands(phrase);
    let e = |i: usize| 10f64.powf(b[i] / 10.0);
    let lowmid = db(e(1) + e(2) + e(3));
    let high = db(e(5) + e(6) + e(7));
    let (side, corr) = width(phrase);
    let (tail_side, tail_corr) = width(&frames[s(staccato_off + 0.1)..s(staccato_off + 2.0)]);
    let peak = frames
        .iter()
        .fold(0f32, |p, f| p.max(f[0].abs()).max(f[1].abs()));
    // Energy 0.1-1.5 s after the staccato chord's key up, over the 0.15 s
    // the chord was held: how much of it is left ringing (room + damper).
    let energy = |a: usize, z: usize| {
        frames[a..z]
            .iter()
            .map(|f| f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2))
            .sum::<f64>()
            / (z - a).max(1) as f64
    };
    let held = energy(s(7.0), s(staccato_off));
    let after = energy(s(staccato_off + 0.1), s(staccato_off + 1.5));
    json!({
        "onset_ms": round(onset as f64 / RATE * 1000.0, 1),
        "lufs": round(lufs(phrase), 2),
        "lufs_whole": round(lufs(frames), 2),
        "peak_dbfs": round(20.0 * f64::from(peak).max(1e-10).log10(), 2),
        "bands_db": b.iter().map(|v| round(*v, 1)).collect::<Vec<_>>(),
        "lowmid_minus_high_db": round(lowmid - high, 2),
        "centroid_hz": round(centroid(phrase), 0),
        "side_minus_mid_db": round(side, 2),
        "correlation": round(corr, 3),
        "tail_side_minus_mid_db": round(tail_side, 2),
        "tail_correlation": round(tail_corr, 3),
        "tail_over_held_db": round(db(after) - db(held), 2),
        "tail": tail(frames, s(staccato_off)),
    })
}
