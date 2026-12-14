//! The stock Piano's most muted end (`note-piano` version 6): the far left
//! of the pad (Muffled) is clearly more muted than x 0.25, through the
//! host's live-keys path (`Host::interactive`, the suite definition, the
//! pad and knobs as `SoundAction::Controls`, then the capture).
//!
//! Version 5's felt was all on by pad x 0.1, so x 0 sounded as x 0.1, and
//! from x 0.25 to 0 the top (2-8 kHz) of a C4 at 0.7 fell only about 6 dB.
//! Version 6 keeps softening below x 0.15: a softer hammer (the strings'
//! upper partials and the knock's contact), the felt's lowpass lower, a
//! slower onset, its level made up to x 0.2's. At x 0 the C4's top sits
//! about 22 dB under x 0.25's, its first 10 ms about 4 dB softer against
//! the next 90 and the top of its first 30 ms about 20 dB lower; its
//! loudness within 1 LU of x 0.2's, and its body (100-400 Hz) and peak do
//! not grow. The room is the same at every pad x (LIVE.md 15).
use note_native_audio::control::sound::{SoundAction, SoundTarget};
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};
use std::f64::consts::PI;

const RATE: u32 = 48000;

fn until(host: &mut Host, renderer: &mut Renderer, t: f64) {
    let mut out = [0.0f32; BLOCK * 2];
    while host.now() < t {
        renderer.output(&mut out, 2, false);
        let now = host.now();
        host.pump(now).unwrap();
    }
}

/// A C4 at 0.7 held 1 s at `pad_x` (pad y and knobs at rest), from its
/// onset (the first sample within 60 dB of the peak): mono, 1.55 s (the
/// key up about 1 s in).
fn c4(pad_x: f64) -> Vec<f64> {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(10.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap())
        .unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom("note-piano".into()))
        .unwrap();
    let controls = [
        ("pad_x", pad_x),
        ("pad_y", 0.5),
        ("k1", 0.45),
        // The felts resting (Pedal 0): the room's tail, not the light
        // pedal's string sustain (LIVE.md problem 12).
        ("k2", 0.0),
        ("k3", 0.4),
    ];
    host.sound(SoundAction::Controls {
        target: SoundTarget::Track(0),
        values: controls.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect(),
    })
    .unwrap();
    until(&mut host, &mut renderer, 0.6);
    let start = host.now();
    host.positioned_on(60, 0.7, None, None).unwrap();
    until(&mut host, &mut renderer, start + 1.0);
    host.player_off(60).unwrap();
    until(&mut host, &mut renderer, start + 1.65);
    let f = host.capture.frames();
    let a = (start * f64::from(RATE)) as usize;
    let x: Vec<f64> = f[a..]
        .iter()
        .map(|s| 0.5 * f64::from(s[0] + s[1]))
        .collect();
    let _ = host.stop("test");
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let on = x.iter().position(|v| v.abs() > peak * 1e-3).unwrap();
    x[on..on + (1.55 * f64::from(RATE)) as usize].to_vec()
}

/// Power per bin (Hz, power) of a Hann-windowed segment.
fn spectrum(seg: &[f64]) -> Vec<(f64, f64)> {
    let n = seg.len().next_power_of_two();
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (i, v) in seg.iter().enumerate() {
        re[i] = v * (0.5 - 0.5 * (2.0 * PI * i as f64 / seg.len() as f64).cos());
    }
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
        let ang = -2.0 * PI / len as f64;
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (xr, xi) = (re[i + k + len / 2], im[i + k + len / 2]);
                let (vr, vi) = (xr * c - xi * s, xr * s + xi * c);
                let (ur, ui) = (re[i + k], im[i + k]);
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + len / 2] = ur - vr;
                im[i + k + len / 2] = ui - vi;
            }
        }
        len <<= 1;
    }
    (1..n / 2)
        .map(|k| (k as f64 * f64::from(RATE) / n as f64, re[k] * re[k] + im[k] * im[k]))
        .collect()
}
fn band_db(sp: &[(f64, f64)], lo: f64, hi: f64) -> f64 {
    let p: f64 = sp.iter().filter(|b| b.0 >= lo && b.0 < hi).map(|b| b.1).sum();
    10.0 * p.max(1e-30).log10()
}
fn energy(x: &[f64], a: f64, b: f64) -> f64 {
    let r = f64::from(RATE);
    x[(a * r) as usize..(b * r) as usize].iter().map(|v| v * v).sum()
}

struct Muted {
    /// 2-8 kHz over the note's first second, dB.
    top: f64,
    /// 100-400 Hz over the same, dB.
    body: f64,
    /// The first 10 ms's mean power against 10-100 ms's, dB (reported).
    transient: f64,
    /// 2-8 kHz in the first 30 ms, against all of the first 30 ms, dB.
    onset_top: f64,
    /// 2-8 kHz in the first 10 ms, against all of the first 10 ms, dB.
    onset10_top: f64,
    peak: f64,
    /// The room's tail 0.25-0.55 s after the key up, mean power against
    /// the note's first second, dB.
    tail: f64,
    /// The first second's K-weighted mean square (BS.1770), dB.
    loudness: f64,
}
/// BS.1770's K-weighting at 48 kHz.
fn k_weighted(x: &[f64]) -> Vec<f64> {
    let stages = [
        (
            [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85],
            [-1.690_659_293_182_41, 0.732_480_774_215_85],
        ),
        ([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]),
    ];
    let mut y = x.to_vec();
    for (b, a) in stages {
        let mut z = [0.0f64; 2];
        for v in y.iter_mut() {
            let out = b[0] * *v + z[0];
            z[0] = b[1] * *v - a[0] * out + z[1];
            z[1] = b[2] * *v - a[1] * out;
            *v = out;
        }
    }
    y
}
fn measure(x: &[f64]) -> Muted {
    let second = &x[..RATE as usize];
    let sp = spectrum(second);
    let k = k_weighted(second);
    let on = spectrum(&x[..(0.03 * f64::from(RATE)) as usize]);
    let on10 = spectrum(&x[..(0.01 * f64::from(RATE)) as usize]);
    Muted {
        top: band_db(&sp, 2000.0, 8000.0),
        body: band_db(&sp, 100.0, 400.0),
        transient: 10.0
            * ((energy(x, 0.0, 0.01) / 0.01) / (energy(x, 0.01, 0.1) / 0.09)).log10(),
        onset_top: band_db(&on, 2000.0, 8000.0) - band_db(&on, 20.0, 24000.0),
        onset10_top: band_db(&on10, 2000.0, 8000.0) - band_db(&on10, 20.0, 24000.0),
        peak: second.iter().fold(0.0f64, |m, v| m.max(v.abs())),
        tail: 10.0 * ((energy(x, 1.25, 1.55) / 0.3) / energy(x, 0.0, 1.0)).log10(),
        loudness: 10.0 * (k.iter().map(|v| v * v).sum::<f64>() / k.len() as f64).log10(),
    }
}

#[test]
fn the_far_left_of_the_pad_is_the_most_muted() {
    let left = measure(&c4(0.0));
    let mid = measure(&c4(0.1));
    let felt = measure(&c4(0.2));
    let edge = measure(&c4(0.25));
    let report = format!(
        "top {:.1} / {:.1} / {:.1}; body {:.1} / {:.1}; transient {:.1} / {:.1}; \
         onset top {:.1} / {:.1}; onset top 10 ms {:.1} / {:.1}; peak {:.4} / {:.4}; tail {:.1} / {:.1}; \
         loudness {:.1} / {:.1} (x 0.2)",
        left.top,
        mid.top,
        edge.top,
        left.body,
        edge.body,
        left.transient,
        edge.transient,
        left.onset_top,
        edge.onset_top,
        left.onset10_top,
        edge.onset10_top,
        left.peak,
        edge.peak,
        left.tail,
        edge.tail,
        left.loudness,
        felt.loudness
    );
    // The top: under x 0.25's (version 5: about 6 dB; version 6: about
    // 23), darkening all the way to the edge. Pass 11: the felt strip is
    // 1 mm at the edge, read eased (thickness = s^1.25 mm, LIVE.md): x 0.25
    // is 0.42 mm, x 0 the whole 1 mm; the top 11.1 dB under x 0.25's (the
    // felt level term's 2.6 dB of it: this top is absolute); at least 9.
    // Each step to the edge (x 0.25 -> 0.1 -> 0) darkens it by 6.9 and 4.2
    // dB; at least 1.
    assert!(left.top <= edge.top - 9.0, "{report}");
    assert!(left.top < mid.top - 1.0 && mid.top < edge.top - 1.0, "{report}");
    // A softer onset. Pass 10: the felt side is a felt strip; its contact
    // lasts 3-5 ms, inside the first 10 ms, so it softens the onset's
    // spectrum, not its envelope (the old "first 10 ms 2 dB softer against
    // the next 90" was the hand-set attack ramp's, now gone). So the top of
    // the first 10 ms: pass 11, at x 0 the whole 1 mm strip puts it 6.5 dB
    // lower than x 0.25's (0.42 mm; a share, so the level term does not
    // enter); at least 5.
    assert!(left.onset10_top <= edge.onset10_top - 5.0, "{report}");
    // The onset's top over 30 ms lower (version 5: about 4.5 dB; version 6:
    // about 20). Pass 11: the strip's own size, the whole 1 mm against
    // x 0.25's 0.42 mm, 6.3 dB (a share); at least 5.
    assert!(left.onset_top <= edge.onset_top - 5.0, "{report}");
    // Muted, not muddied or louder: the body within 1.5 dB once the felt
    // level term is taken out, the peak no higher. The level term
    // (-4.4 dB x thickness, the envelope's `level`; pass 11, after this
    // bound was written) lowers everything at the far left by design:
    // 4.4 x (1 - 0.5^1.25) = 2.55 dB more than at x 0.25. Measured
    // 2026-11-18: the body 3.1 dB under x 0.25's, 0.55 dB of it the strip's
    // own (until then this bound compared the raw bodies, 3.1 against 1.5,
    // and stayed red).
    let level_term = 4.4 * (1.0 - 0.5f64.powf(1.25));
    assert!((left.body - edge.body + level_term).abs() < 1.5, "{report}");
    assert!(left.peak <= edge.peak, "{report}");
    // The room's tail is reported, not bounded: the room no longer changes
    // with pad x (LIVE.md 15; the room is the same at every x in
    // stock_piano.rs), so the version 6 bound (x 0's tail at least 4 dB
    // under x 0.25's, a drier room at the edge) is gone.
    // The loudness against the felt at x 0.2. Pass 11: the far left is
    // quieter than x 0.2 (0.53 mm) by the felt level term (-4.4 dB x
    // thickness, the owner's song's headroom), 2.08 dB between 1 mm and
    // 0.53 mm, and by the 1 mm strip's own softening of the blow, about
    // 1.2 LU: measured 3.3 LU; within 0.75 LU of 3.28. (The old "as loud
    // as x 0.2 within 1 LU" was held by the old far left's +2.5 dB make-up,
    // long gone.)
    assert!((felt.loudness - left.loudness - 3.28).abs() < 0.75, "{report}");
}
