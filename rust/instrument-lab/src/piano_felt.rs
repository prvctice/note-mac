//! M10: the stock Piano's muted side and its room against the website's
//! piano (`docs/piano/M10.md`). prvctice.com plays the Salamander
//! recordings through Web Audio (its Felt and Grand piano voices, a 2.4 s
//! convolution room); `tools/site-piano` renders them offline in headless
//! Chrome from [`score`], and this module measures those renders beside
//! the app's (the same phrases through the app's engine path): tone over
//! time, the attack, roughness, loudness, clarity and the room. Also the
//! listening set that puts them side by side. Offline and silent.
use crate::analysis::{integrated_loudness, true_peak_db};
use crate::piano_app::{self, app, change, clarity, measure, Music, RATE};
use crate::piano_study::hearing::{hear, Heard};
use crate::piano_study::study::{parallel, threads};
use crate::piano_study::Signal;
use crate::Options;
use serde_json::{json, Value};
use std::path::Path;

/// A slow melody over a held left hand, as the computer keyboard plays it
/// (every note 0.7, no pedal): fixed keyboard dynamics.
fn slow_melody() -> Music {
    let beat = 60.0 / 66.0;
    let mut n = vec![
        (48.0, 0.7, 0.1, 4.0 * beat),
        (55.0, 0.7, 0.112, 4.0 * beat),
        (64.0, 0.7, 0.124, 4.0 * beat),
        (45.0, 0.7, 0.1 + 4.0 * beat, 4.0 * beat),
        (52.0, 0.7, 0.112 + 4.0 * beat, 4.0 * beat),
        (60.0, 0.7, 0.124 + 4.0 * beat, 4.0 * beat),
    ];
    for (k, at, d) in [
        (72, 0.0, 1.0),
        (74, 1.0, 0.5),
        (76, 1.5, 1.5),
        (79, 3.0, 1.0),
        (77, 4.0, 1.0),
        (76, 5.0, 0.5),
        (74, 5.5, 0.5),
        (72, 6.0, 2.0),
    ] {
        n.push((f64::from(k), 0.7, 0.1 + at * beat, d * beat - 0.04));
    }
    Music {
        id: "slow-melody",
        label: "A slow melody at the computer keyboard",
        dynamic: "medium",
        notes: n,
        pedal: Vec::new(),
        tail: 2.0,
    }
}

/// Chords and a line with a MIDI keyboard's varied touch (0.25-0.95),
/// pedalled: Am, F, C, G.
fn midi_touch() -> Music {
    let beat = 60.0 / 80.0;
    let mut n = Vec::new();
    let mut pedal = Vec::new();
    let bars: [(&[i32], i32, [f64; 4]); 4] = [
        (&[45, 52, 57], 72, [0.62, 0.38, 0.5, 0.3]),
        (&[41, 48, 57], 69, [0.7, 0.42, 0.55, 0.28]),
        (&[36, 48, 55], 67, [0.85, 0.47, 0.6, 0.35]),
        (&[43, 50, 55], 71, [0.95, 0.52, 0.66, 0.25]),
    ];
    for (b, (left, top, vel)) in bars.iter().enumerate() {
        let at = 0.1 + b as f64 * 4.0 * beat;
        for (i, k) in left.iter().enumerate() {
            n.push((
                f64::from(*k),
                vel[0] * (1.0 - 0.06 * i as f64),
                at + 0.008 * i as f64,
                3.8 * beat,
            ));
        }
        // A broken figure over the chord, soft to firm.
        for (i, d) in [0.0, 1.0, 1.5, 2.5].iter().enumerate() {
            let k = [*top, top - 3, top - 5, *top][i];
            n.push((f64::from(k), vel[1 + i % 3], at + d * beat, 0.9 * beat));
        }
        pedal.push((at + 0.02, at + 4.0 * beat - 0.05));
    }
    Music {
        id: "midi-touch",
        label: "Chords and a line with a MIDI keyboard's touch",
        dynamic: "varied",
        notes: n,
        pedal,
        tail: 2.0,
    }
}

/// The phrases M10 measures and plays: the ten listening phrases, the
/// slow melody and the MIDI touch, and the staccato C4 probe.
pub fn phrases() -> Vec<Music> {
    let mut out = piano_app::phrases();
    out.push(slow_melody());
    out.push(midi_touch());
    out.push(piano_app::probe());
    out
}

/// Synthetic low-register exercise (`data/m10/low-register-study.json`): one piano
/// part, a 16-beat region looped to beat 80 at 90 bpm, as the app plays it
/// (the notes that start in the region, again every pass, cut at the loop's
/// end), with fixed controls. `passes` limits the passes
/// (the whole song is 5).
pub fn song(passes: usize) -> (Music, Vec<(&'static str, f64)>) {
    let v: Value =
        serde_json::from_str(include_str!("../data/m10/low-register-study.json")).expect("the song's data");
    let spb = 60.0 / v["bpm"].as_f64().unwrap();
    let (start, end) = (
        v["region"][0].as_f64().unwrap(),
        v["region"][1].as_f64().unwrap(),
    );
    let width = end - start;
    let stop = v["loop_end"]
        .as_f64()
        .unwrap()
        .min(start + width * passes as f64);
    let mut notes = Vec::new();
    for n in v["notes"].as_array().unwrap() {
        let (key, vel, beat, beats) = (
            n[0].as_f64().unwrap(),
            n[1].as_f64().unwrap(),
            n[2].as_f64().unwrap(),
            n[3].as_f64().unwrap(),
        );
        let mut k = 0.0;
        while beat + k * width < stop - 1e-9 {
            let at = beat + k * width;
            notes.push((key, vel, at * spb, beats.min(stop - at) * spb));
            k += 1.0;
        }
    }
    notes.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
    let macros = ["pad_x", "pad_y", "k1", "k2", "k3"]
        .iter()
        .map(|k| (*k, v["macros"][*k].as_f64().unwrap()))
        .collect();
    let whole = passes >= 5;
    (
        Music {
            id: if whole { "low-register-study" } else { "low-register-study-pass" },
            label: if whole {
                "Low-register study"
            } else {
                "Low-register study, one pass"
            },
            dynamic: "medium",
            notes,
            pedal: Vec::new(),
            tail: 2.0,
        },
        macros,
    )
}

/// Single notes for the attack and the tone over time: C2, C4 and C6 at
/// the computer keyboard's 0.7, and C4 soft and hard, each held 1.6 s.
pub fn notes() -> Vec<Music> {
    let one = |id: &'static str, key: f64, v: f64| Music {
        id,
        label: id,
        dynamic: "note",
        notes: vec![(key, v, 0.1, 1.6)],
        pedal: Vec::new(),
        tail: 1.5,
    };
    vec![
        one("note-c2", 36.0, 0.7),
        one("note-c4", 60.0, 0.7),
        one("note-c6", 84.0, 0.7),
        one("note-c4-soft", 60.0, 0.35),
        one("note-c4-hard", 60.0, 0.95),
    ]
}

/// Every phrase and note as the site renderer reads them: each note's key,
/// velocity, key down and its key up (under the pedal, when the pedal
/// lifts: the site's sustain policy and the app's).
pub fn score(music: &[Music]) -> Value {
    json!({
        "format": "note.piano-score/1",
        "rate": RATE,
        "music": music.iter().map(|m| json!({
            "id": m.id,
            "seconds": m.seconds(),
            "end": m.end(),
            "notes": m.strikes().iter().map(|s| json!({
                "key": s.midi, "velocity": s.velocity, "on": s.on, "off": s.off,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn db(p: f64) -> f64 {
    10.0 * p.max(1e-30).log10()
}
fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
fn f32s(x: &[f64]) -> Vec<f32> {
    x.iter().map(|&v| v as f32).collect()
}

/// The spectral centroid (Hz) of both channels over `from..to` seconds
/// (Hann frames of 2048, half overlap; 0 when silent).
fn centroid(s: &Signal, from: f64, to: f64) -> f64 {
    const N: usize = 2048;
    let (a, b) = (
        (from * s.rate) as usize,
        ((to * s.rate) as usize).min(s.len()),
    );
    let (mut num, mut den) = (0.0, 0.0);
    let mut at = a;
    while at + N <= b.max(a + N).min(s.len()) {
        for ch in [&s.left, &s.right] {
            let mut re = vec![0.0; N];
            let mut im = vec![0.0; N];
            for i in 0..N {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos();
                re[i] = ch[at + i] * w;
            }
            crate::analysis::fft(&mut re, &mut im);
            for k in 1..N / 2 {
                let p = re[k] * re[k] + im[k] * im[k];
                num += k as f64 * s.rate / N as f64 * p;
                den += p;
            }
        }
        at += N / 2;
        if at >= b {
            break;
        }
    }
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}

/// The signal's own hearing (the lab's auditory model against itself):
/// its buzz (the bands over 500 Hz swinging about their 30 ms mean, main
/// +20..+300 ms) and how fast its loudness rises (ms to 5, 25 and 50 % of
/// its loudest, from main).
fn heard_alone(s: &Signal) -> Heard {
    let on = crate::piano_study::onset(s);
    hear(s, s, on, on, 1.0)
}

/// The tail after the last key up: how far under the music it starts
/// (0.05-0.25 s after), and how long it then takes to fall 20 dB more
/// (10 ms frames; the tail's decay, a third of its T60).
fn tail(s: &Signal, end: f64) -> (f64, f64) {
    let pw = |a: f64, b: f64| s.power((a * s.rate) as usize, (b * s.rate) as usize);
    let music = pw(0.0, end);
    let start = pw(end + 0.05, end + 0.25);
    let hop = 0.01;
    let mut t = end + 0.05;
    let reference = pw(end + 0.05, end + 0.06);
    let mut fall = f64::NAN;
    while t + hop < s.seconds() {
        if pw(t, t + hop) < reference * 0.01 {
            fall = t - (end + 0.05);
            break;
        }
        t += hop;
    }
    (db(start / music.max(1e-30)), fall)
}

/// What M10 measures of one render of `music`: loudness and peaks (the
/// sample peak shows clipping), tone (centroid over the whole and, for a
/// single note, over the attack, the early sound and the body; the tilt),
/// the attack's rise and the buzz, the tail after the last key up, and for
/// the probe its clarity.
pub fn felt(s: &Signal, music: &Music) -> Value {
    let end = music.end();
    let base = measure(s, end);
    let (l, r) = (f32s(&s.left), f32s(&s.right));
    let sample_peak = s
        .left
        .iter()
        .chain(&s.right)
        .fold(0.0f64, |m, v| m.max(v.abs()));
    let heard = heard_alone(s);
    let on = crate::piano_study::onset(s) as f64 / s.rate;
    let (tail_db, tail_fall) = tail(s, end);
    let mut v = json!({
        "lufs": integrated_loudness(&l, &r, s.rate).map(r1),
        "true_peak_db": r1(true_peak_db(&l, &r)),
        "sample_peak_db": r1(20.0 * sample_peak.max(1e-12).log10()),
        "centroid_hz": base["centroid_hz"],
        "tilt_db_per_octave": base["tilt_db_per_octave"],
        "octaves_db": base["octaves_db"],
        "correlation": base["correlation"],
        "buzz": r2(heard.buzz.0),
        "rise_ms": heard.rise.0.iter().map(|x| r1(*x)).collect::<Vec<_>>(),
        "tail_db": r1(tail_db),
        "tail_fall_20db_s": r2(tail_fall),
        "dynamics_p95_p20_db": base["dynamics_p95_p20_db"],
    });
    if music.notes.len() == 1 {
        v["centroid_over_time_hz"] = json!({
            "attack_0_60ms": centroid(s, on, on + 0.06).round(),
            "early_60_300ms": centroid(s, on + 0.06, on + 0.3).round(),
            "body_0.3_1.5s": centroid(s, on + 0.3, on + 1.5).round(),
        });
        v["clarity"] = clarity(s);
    }
    v
}

/// `render` heard against `reference` (both level-matched to -20 LUFS):
/// the auditory model's distance per window (sone), the band groups'
/// signed difference in the early sound and the sustain (render louder is
/// positive), the buzz of each and their rises.
pub fn against(render: &Signal, reference: &Signal) -> Value {
    let lufs =
        |s: &Signal| integrated_loudness(&f32s(&s.left), &f32s(&s.right), s.rate).unwrap_or(-70.0);
    let gain_r = 10f64.powf((-20.0 - lufs(render)) / 20.0);
    let gain_x = 10f64.powf((-20.0 - lufs(reference)) / 20.0);
    let x = reference.scaled(gain_x);
    let (or, ox) = (
        crate::piano_study::onset(render),
        crate::piano_study::onset(&x),
    );
    let h = hear(render, &x, or, ox, gain_r);
    let groups = |w: usize| -> Vec<f64> { h.signed[w].iter().map(|v| r2(*v)).collect() };
    json!({
        "distance_sone": h.abs.iter().map(|w| r2(w.iter().sum())).collect::<Vec<_>>(),
        "early_signed_by_group": groups(2),
        "sustain_signed_by_group": groups(3),
        "buzz": [r2(h.buzz.0), r2(h.buzz.1)],
        "rise_ms": [h.rise.0.iter().map(|x| r1(*x)).collect::<Vec<_>>(), h.rise.1.iter().map(|x| r1(*x)).collect::<Vec<_>>()],
    })
}

/// The site's render of `id` under `site/<voice>/`, if there is one.
pub fn site_render(site: &Path, voice: &str, id: &str) -> Option<Signal> {
    Signal::read(&site.join(voice).join(format!("{id}.wav"))).ok()
}

/// The definition without its environment (the voice, its chain, the bus
/// and the attitude: the app's sound with no room).
pub fn dry(definition: &str) -> String {
    let mut v: Value = serde_json::from_str(definition).expect("a definition");
    v.as_object_mut().unwrap().remove("environment");
    v.to_string()
}

/// The site's voices as `tools/site-piano` renders them.
pub const SITE_VOICES: [&str; 4] = ["felt", "grand", "felt-dry", "grand-dry"];

/// The room's share: `wet` against `dry` (the same music without the
/// room), as [`change`] reads a block: `added_db` is the reverberant
/// energy against the direct (lag-aligned, an 85 ms linear filter of the
/// dry sound counts as direct).
pub fn room(dry: &Signal, wet: &Signal, music: &Music) -> Value {
    change(dry, wet, music.end())
}

/// The M10 report: every phrase and note on `definition` at each of
/// `positions` (pad x, pad y), measured with and without its room, beside
/// the site's renders under `site` ([`SITE_VOICES`], measured, and heard
/// against the app's).
pub fn report(
    definition: &str,
    positions: &[(f64, f64)],
    site: &Path,
    options: &Options,
) -> Result<Value, String> {
    let mut music = phrases();
    music.extend(notes());
    let without = dry(definition);
    let jobs: Vec<(usize, usize, bool)> = (0..positions.len())
        .flat_map(|p| (0..music.len()).flat_map(move |m| [(p, m, false), (p, m, true)]))
        .collect();
    let rendered = parallel(&jobs, threads(), |&(p, m, d)| -> Result<Signal, String> {
        let (x, y) = positions[p];
        let def = if d { &without } else { definition };
        app(def, &music[m], &[("pad_x", x), ("pad_y", y)], options)
    });
    let rendered: Vec<Signal> = rendered.into_iter().collect::<Result<_, _>>()?;
    let mut site_rows = serde_json::Map::new();
    for voice in SITE_VOICES {
        let mut per = serde_json::Map::new();
        for m in &music {
            if let Some(s) = site_render(site, voice, m.id) {
                let mut v = felt(&s, m);
                if !voice.ends_with("-dry") {
                    if let Some(d) = site_render(site, &format!("{voice}-dry"), m.id) {
                        v["room"] = room(&d, &s, m);
                    }
                }
                per.insert(m.id.to_owned(), v);
            }
        }
        site_rows.insert(voice.to_owned(), Value::Object(per));
    }
    let mut rows = Vec::new();
    for (p, &(x, y)) in positions.iter().enumerate() {
        let mut per = serde_json::Map::new();
        for (m, mu) in music.iter().enumerate() {
            let at = (p * music.len() + m) * 2;
            let (s, d) = (&rendered[at], &rendered[at + 1]);
            let mut v = felt(s, mu);
            v["room"] = room(d, s, mu);
            v["dry"] = felt(d, mu);
            for voice in ["felt", "grand"] {
                if let Some(reference) = site_render(site, voice, mu.id) {
                    v[format!("against_{voice}")] = against(s, &reference);
                }
            }
            per.insert(mu.id.to_owned(), v);
        }
        rows.push(json!({"pad_x": x, "pad_y": y, "music": Value::Object(per)}));
    }
    Ok(json!({"site": Value::Object(site_rows), "app": rows}))
}

// ---------------------------------------------------------------------------
// The song

/// Band edges for the song's balance, Hz.
pub const SONG_BANDS: [(f64, f64); 5] = [
    (20.0, 60.0),
    (60.0, 150.0),
    (150.0, 400.0),
    (400.0, 2000.0),
    (2000.0, 20000.0),
];

/// Frame-averaged powers of left, right and their cross term per FFT bin
/// (Hann, 8192, half overlap).
fn bins(s: &Signal) -> (Vec<f64>, Vec<f64>, Vec<f64>, f64) {
    const N: usize = 8192;
    let (mut ll, mut rr, mut lr) = (vec![0.0; N / 2], vec![0.0; N / 2], vec![0.0; N / 2]);
    let mut at = 0;
    while at + N <= s.len() {
        let (mut a, mut ai, mut b, mut bi) =
            (vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N]);
        for i in 0..N {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos();
            a[i] = s.left[at + i] * w;
            b[i] = s.right[at + i] * w;
        }
        crate::analysis::fft(&mut a, &mut ai);
        crate::analysis::fft(&mut b, &mut bi);
        for k in 0..N / 2 {
            ll[k] += a[k] * a[k] + ai[k] * ai[k];
            rr[k] += b[k] * b[k] + bi[k] * bi[k];
            lr[k] += a[k] * b[k] + ai[k] * bi[k];
        }
        at += N / 2;
    }
    (ll, rr, lr, s.rate / N as f64)
}

/// The study's master (level +2.5 dB; EQ low +1.5, mid
/// -4.5, high -1, the mixer's bands), then the app's output guard
/// (`Curve::output_guard`, 4x oversampled): how hard the guard works, as
/// the worst 50 ms of what it changes against what it is given (dB).
pub fn guard_on_master(s: &Signal) -> (f64, f64) {
    use note_dsp::biquad::{Biquad, Coefficients, Kind};
    use note_dsp::waveshaper::{Curve, Kernel2x, Shaper4x};
    let rate = s.rate;
    let bands = [
        (Kind::Lowshelf, 120.0, 0.707, 1.5),
        (Kind::Peaking, 1000.0, 0.8, -4.5),
        (Kind::Highshelf, 6000.0, 0.707, -1.0),
    ];
    let curve = Curve::output_guard();
    let kernel = Kernel2x::new();
    let level = 10f64.powf(2.5 / 20.0);
    let lat = Shaper4x::latency_frames();
    let mut worst = -300.0f64;
    let mut peak = 0.0f64;
    let mut ins: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    let mut outs: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for (ch, x) in [&s.left, &s.right].into_iter().enumerate() {
        let mut eq: Vec<Biquad> = bands
            .iter()
            .map(|&(k, hz, q, g)| Biquad::new(Coefficients::new(k, rate, hz, q, g).unwrap()))
            .collect();
        let mut shaper = Shaper4x::new();
        for i in 0..x.len() + lat {
            let mut v = if i < x.len() { x[i] as f32 } else { 0.0 };
            for f in &mut eq {
                v = f.process(v);
            }
            v *= level as f32;
            if i < x.len() {
                ins[ch].push(f64::from(v));
                peak = peak.max(f64::from(v.abs()));
            }
            let o = shaper.process(v, &curve, &kernel);
            if i >= lat {
                outs[ch].push(f64::from(o));
            }
        }
    }
    let hop = (0.05 * rate) as usize;
    let n = ins[0].len();
    let mut at = 0;
    while at + hop <= n {
        let (mut e, mut d) = (0.0, 0.0);
        for ch in 0..2 {
            for i in at..at + hop {
                e += ins[ch][i] * ins[ch][i];
                let r = outs[ch][i] - ins[ch][i];
                d += r * r;
            }
        }
        if e > 1e-12 {
            worst = worst.max(db(d / e));
        }
        at += hop / 2;
    }
    (r1(20.0 * peak.max(1e-12).log10()), r1(worst))
}

/// The loudness range (LU): the spread (10th to 95th percentile) of 3 s
/// loudness every second, gated 20 LU under the mean, as EBU R128's LRA
/// reads it, roughly.
fn loudness_range(s: &Signal) -> f64 {
    let (w, hop) = ((3.0 * s.rate) as usize, s.rate as usize);
    let mut st = Vec::new();
    let mut at = 0;
    while at + w <= s.len() {
        let l = f32s(&s.left[at..at + w]);
        let r = f32s(&s.right[at..at + w]);
        if let Some(v) = integrated_loudness(&l, &r, s.rate) {
            st.push(v);
        }
        at += hop;
    }
    if st.is_empty() {
        return 0.0;
    }
    let mean =
        10.0 * (st.iter().map(|v| 10f64.powf(v / 10.0)).sum::<f64>() / st.len() as f64).log10();
    let mut g: Vec<f64> = st.into_iter().filter(|&v| v > mean - 20.0).collect();
    g.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |p: f64| g[((g.len() - 1) as f64 * p).round() as usize];
    pct(0.95) - pct(0.1)
}

/// What a song render measures: loudness, its range and the peak; the
/// balance (each of [`SONG_BANDS`] against the whole, dB); the low end's
/// image (side against mid, and the channels' correlation, under 150 Hz
/// and 150-400 Hz); the tilt and centroid; and the reference master into the
/// output guard.
pub fn song_measure(s: &Signal) -> Value {
    let (ll, rr, lr, bin) = bins(s);
    let range = |lo: f64, hi: f64| {
        ((lo / bin).ceil() as usize).max(1)..((hi / bin).floor() as usize).min(ll.len())
    };
    let total: f64 = ll.iter().zip(&rr).map(|(a, b)| a + b).sum();
    let band = |lo: f64, hi: f64| -> f64 {
        let r = range(lo, hi);
        db(ll[r.clone()]
            .iter()
            .zip(&rr[r])
            .map(|(a, b)| a + b)
            .sum::<f64>()
            / total)
    };
    let image = |lo: f64, hi: f64| -> (f64, f64) {
        let r = range(lo, hi);
        let (a, b, c): (f64, f64, f64) = (
            ll[r.clone()].iter().sum(),
            rr[r.clone()].iter().sum(),
            lr[r].iter().sum(),
        );
        // mid = (L + R) / 2, side = (L - R) / 2.
        (
            r1(db((a + b - 2.0 * c) / (a + b + 2.0 * c).max(1e-30))),
            r2(c / (a * b).sqrt().max(1e-30)),
        )
    };
    let (l, r) = (f32s(&s.left), f32s(&s.right));
    let base = measure(s, s.seconds());
    let (lo_side, lo_corr) = image(20.0, 150.0);
    let (mid_side, mid_corr) = image(150.0, 400.0);
    let (master_peak, guard) = guard_on_master(s);
    json!({
        "lufs": integrated_loudness(&l, &r, s.rate).map(r1),
        "lra_lu": r1(loudness_range(s)),
        "true_peak_db": r1(true_peak_db(&l, &r)),
        "bands_db": SONG_BANDS.iter().map(|&(a, b)| r1(band(a, b))).collect::<Vec<_>>(),
        "centroid_hz": base["centroid_hz"],
        "tilt_db_per_octave": base["tilt_db_per_octave"],
        "side_vs_mid_under_150_db": lo_side,
        "correlation_under_150": lo_corr,
        "side_vs_mid_150_400_db": mid_side,
        "correlation_150_400": mid_corr,
        "master_peak_db": master_peak,
        "guard_worst_50ms_db": guard,
    })
}

/// The song on each definition at its own controls, with and without the
/// room, and the site's renders of it, measured.
pub fn song_report(
    definitions: &[(&str, &str)],
    site: &Path,
    options: &Options,
) -> Result<Value, String> {
    let (music, macros) = song(5);
    let jobs: Vec<(usize, bool)> = (0..definitions.len())
        .flat_map(|i| [(i, false), (i, true)])
        .collect();
    let rendered = parallel(&jobs, threads(), |&(i, d)| -> Result<Signal, String> {
        let def = if d {
            dry(definitions[i].1)
        } else {
            definitions[i].1.to_owned()
        };
        app(&def, &music, &macros, options)
    });
    let rendered: Vec<Signal> = rendered.into_iter().collect::<Result<_, _>>()?;
    let mut out = serde_json::Map::new();
    for (i, (name, _)) in definitions.iter().enumerate() {
        let (s, d) = (&rendered[2 * i], &rendered[2 * i + 1]);
        let mut v = song_measure(s);
        v["room"] = room(d, s, &music);
        v["dry"] = song_measure(d);
        out.insert((*name).to_owned(), v);
    }
    for voice in SITE_VOICES {
        if let Some(s) = site_render(site, voice, music.id) {
            out.insert(format!("site {voice}"), song_measure(&s));
        }
    }
    Ok(
        json!({"macros": macros.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(), "song": Value::Object(out)}),
    )
}

// ---------------------------------------------------------------------------
// The listening set

/// The groups of pairs in M10's listening set.
pub const AB_GROUPS: [&str; 2] = ["the website's piano vs new", "the app before vs new"];

/// What a pair plays against the new Piano.
#[derive(Clone, Copy, Debug)]
pub enum Other {
    /// The site's render (`tools/site-piano`) of this voice.
    Site(&'static str),
    /// The app before (the `before` definition), at the same controls.
    Before,
}

/// One pair: its group, the music, the new Piano's controls (`None`: the
/// song's own), and what it plays against.
pub struct Pair {
    pub group: usize,
    pub music: &'static str,
    pub macros: Option<&'static [(&'static str, f64)]>,
    pub other: Other,
    pub label: &'static str,
}

/// The twelve pairs: mostly at the felt end, at two positions (pad x
/// 0.14 and 0.22), with the study, chords and a slow melody at the
/// computer keyboard's 0.7, and a MIDI keyboard's varied touch; one at
/// rest and one at the open end each.
pub fn pairs() -> Vec<Pair> {
    use Other::*;
    let felt: &'static [(&'static str, f64)] = &[("pad_x", 0.14), ("pad_y", 0.5)];
    let felt2: &'static [(&'static str, f64)] = &[("pad_x", 0.22), ("pad_y", 0.5)];
    let rest: &'static [(&'static str, f64)] = &[];
    let open: &'static [(&'static str, f64)] = &[("pad_x", 1.0), ("pad_y", 0.5)];
    let saved: &'static [(&'static str, f64)] = &[("pad_x", 0.14), ("pad_y", 0.16)];
    let saved2: &'static [(&'static str, f64)] = &[("pad_x", 0.22), ("pad_y", 0.27)];
    let p = |group, music, macros, other, label| Pair {
        group,
        music,
        macros,
        other,
        label,
    };
    vec![
        p(
            0,
            "low-register-study-pass",
            None,
            Site("felt"),
            "Low-register study (felt end, big room) / the site's Felt",
        ),
        p(
            0,
            "keyboard-chords",
            Some(felt),
            Site("felt"),
            "Your chords, felt end / the site's Felt",
        ),
        p(
            0,
            "slow-melody",
            Some(felt2),
            Site("felt"),
            "A slow melody, felt side / the site's Felt",
        ),
        p(
            0,
            "midi-touch",
            Some(felt),
            Site("felt"),
            "MIDI touch, felt end / the site's Felt",
        ),
        p(
            0,
            "ballad",
            Some(rest),
            Site("grand"),
            "Ballad chords, at rest / the site's Grand piano",
        ),
        p(
            0,
            "jazz",
            Some(open),
            Site("grand"),
            "Jazz voicings, open end / the site's Grand piano",
        ),
        p(
            1,
            "low-register-study-pass",
            None,
            Before,
            "Low-register study (felt end, big room)",
        ),
        p(
            1,
            "keyboard-chords",
            Some(saved),
            Before,
            "Your chords, felt end, small room",
        ),
        p(
            1,
            "slow-melody",
            Some(saved2),
            Before,
            "A slow melody, felt side",
        ),
        p(1, "midi-touch", Some(felt), Before, "MIDI touch, felt end"),
        p(1, "ballad", Some(rest), Before, "Ballad chords, at rest"),
        p(1, "melody", Some(open), Before, "A melody, open end"),
    ]
}

/// Write M10's listening set (`tools/piano-listen`, preference mode) to
/// `out`: [`pairs`], each level-matched to -20 LUFS (both lowered
/// together if a peak would pass -1 dBTP). Returns the manifest.
pub fn listening_set(
    before: &str,
    after: &str,
    site: &Path,
    options: &Options,
    out: &Path,
) -> Result<Value, String> {
    let audio = out.join("audio");
    std::fs::create_dir_all(&audio).map_err(|e| e.to_string())?;
    let mut music = phrases();
    music.push(song(1).0);
    let (_, song_macros) = song(1);
    let pairs = pairs();
    let rendered = parallel(&pairs, threads(), |pair| -> Result<Value, String> {
        let m = music
            .iter()
            .find(|m| m.id == pair.music)
            .ok_or("a pair's music")?;
        let macros: Vec<(&str, f64)> = match pair.macros {
            Some(m) => m.to_vec(),
            None => song_macros.clone(),
        };
        let new = app(after, m, &macros, options)?;
        let other = match pair.other {
            Other::Site(voice) => site_render(site, voice, m.id)
                .ok_or_else(|| format!("no site render {voice}/{}", m.id))?,
            Other::Before => app(before, m, &macros, options)?,
        };
        let (other, new, l_other, l_new) = piano_app::matched(&other, &new);
        let tag = match pair.other {
            Other::Site(v) => v,
            Other::Before => "before",
        };
        let id = format!("{}-{tag}-{}", m.id, pair.group);
        piano_app::write(&audio.join(format!("{id}-other.wav")), &other)?;
        piano_app::write(&audio.join(format!("{id}-new.wav")), &new)?;
        Ok(json!({
            "id": id, "key": pair.label, "register": AB_GROUPS[pair.group], "dynamic": m.dynamic,
            "recording": format!("audio/{id}-other.wav"),
            "engine": format!("audio/{id}-new.wav"),
            "seconds": r2(m.seconds()),
            "macros": macros.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "lufs_before_match": [r1(l_other), r1(l_new)],
        }))
    });
    let items: Vec<Value> = rendered.into_iter().collect::<Result<_, _>>()?;
    let lengths: Vec<f64> = items
        .iter()
        .map(|i| i["seconds"].as_f64().unwrap())
        .collect();
    let (short, long) = lengths
        .iter()
        .fold((f64::INFINITY, 0.0f64), |(a, b), &x| (a.min(x), b.max(x)));
    let manifest = json!({
        "format": "note.piano-listen/1",
        "kind": "prefer",
        "question": "Which one sounds better?",
        "intro": "Each trial plays the same short piano phrase twice, in a random order, at the same loudness. Listen to both as often as you like (headphones too) and pick the one that sounds better.",
        "pick": "sounds better",
        "engine_label": "new Piano",
        "recording_label": "other one",
        "registers": AB_GROUPS,
        "register_label": "Comparison",
        "seconds": format!("{short:.1}-{long:.1}"),
        "items": items,
    });
    std::fs::write(
        out.join("manifest.js"),
        format!(
            "window.PIANO_LISTEN = {};\n",
            serde_json::to_string_pretty(&manifest).unwrap()
        ),
    )
    .map_err(|e| e.to_string())?;
    Ok(manifest)
}
