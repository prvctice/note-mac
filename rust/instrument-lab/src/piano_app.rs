//! The stock Piano as the app plays it, stage by stage (`docs/piano/M9.md`):
//! musical phrases rendered through the app's engine path with the
//! definition built up block by block, beside the bare fitted voice the
//! owner blind-tested (`piano-study`'s render: no chain, no room), and the
//! measurements that say what each block does to it. Also the A/B
//! listening set (current app against a fixed definition, and the
//! blind-tested voice against it) and the image check (the voice's stereo
//! against the recordings'). Offline and silent.
use crate::analysis::{fft, integrated_loudness, true_peak_db};
use crate::piano_fit::release::{render_phrase as voice_phrase, KeyUp, Strike};
use crate::piano_study::study::{parallel, threads};
use crate::piano_study::Signal;
use crate::render::Definition;
use crate::{render_phrase, Options, Phrase};
use note_dsp::resonator_piano::{Tables, Voice};
use serde_json::{json, Value};
use std::path::Path;

/// The rate every render here runs at.
pub const RATE: u32 = 48000;

/// A phrase: notes as (MIDI key, velocity, start s, duration s), pedal
/// spans as (down, up), and the seconds rendered after the last release.
#[derive(Clone, Debug)]
pub struct Music {
    pub id: &'static str,
    pub label: &'static str,
    pub dynamic: &'static str,
    pub notes: Vec<(f64, f64, f64, f64)>,
    pub pedal: Vec<(f64, f64)>,
    pub tail: f64,
}

fn chord(out: &mut Vec<(f64, f64, f64, f64)>, keys: &[i32], v: f64, at: f64, dur: f64) {
    for (i, k) in keys.iter().enumerate() {
        // A hand's spread: a few milliseconds between the fingers.
        out.push((
            f64::from(*k),
            v * (1.0 - 0.03 * i as f64),
            at + 0.006 * i as f64,
            dur,
        ));
    }
}

/// The listening phrases: what a player does in a first minute with a
/// piano (ballad chords, a melody with staccato, bass octaves, repeated
/// notes, arpeggios, stabs, a held chord, a soft treble line, jazz
/// voicings, and the owner's own chords at the computer keyboard's 0.7).
pub fn phrases() -> Vec<Music> {
    let mut out = Vec::new();
    // 1. Ballad chords, pedalled: G, Em, C, D at 72 bpm.
    {
        let beat = 60.0 / 72.0;
        let mut n = Vec::new();
        let mut pedal = Vec::new();
        let bars: [(&[i32], &[i32], i32); 4] = [
            (&[43, 50, 55], &[59, 62, 67], 71),
            (&[40, 47, 52], &[59, 64, 67], 71),
            (&[36, 43, 48], &[60, 64, 67], 72),
            (&[38, 45, 50], &[57, 62, 66], 69),
        ];
        for (b, (left, right, top)) in bars.iter().enumerate() {
            let at = b as f64 * 2.0 * beat;
            for (i, k) in left.iter().enumerate() {
                n.push((f64::from(*k), 0.5, at + 0.5 * beat * i as f64, 1.9 * beat));
            }
            chord(&mut n, right, 0.55, at, 1.9 * beat);
            n.push((f64::from(*top), 0.65, at + beat, 0.9 * beat));
            pedal.push((at + 0.03, at + 2.0 * beat - 0.06));
        }
        out.push(Music {
            id: "ballad",
            label: "Ballad chords with the pedal",
            dynamic: "medium",
            notes: n,
            pedal,
            tail: 1.8,
        });
    }
    // 2. A melody with staccato and legato, no pedal.
    {
        let line: [(i32, f64, f64, f64); 12] = [
            (72, 0.0, 0.14, 0.6),
            (74, 0.25, 0.14, 0.62),
            (76, 0.5, 0.14, 0.66),
            (77, 0.75, 0.14, 0.6),
            (79, 1.0, 0.7, 0.72),
            (77, 1.75, 0.22, 0.6),
            (76, 2.0, 0.22, 0.58),
            (74, 2.25, 0.22, 0.56),
            (72, 2.5, 0.45, 0.62),
            (67, 3.0, 0.12, 0.55),
            (71, 3.25, 0.12, 0.6),
            (72, 3.5, 0.9, 0.7),
        ];
        out.push(Music {
            id: "melody",
            label: "A melody, staccato and legato",
            dynamic: "medium",
            notes: line
                .iter()
                .map(|&(k, t, d, v)| (f64::from(k), v, 0.1 + t, d))
                .collect(),
            pedal: Vec::new(),
            tail: 1.6,
        });
    }
    // 3. Bass octaves.
    {
        let mut n = Vec::new();
        for (i, k) in [36, 33, 29, 31].iter().enumerate() {
            let at = 0.1 + 1.0 * i as f64;
            n.push((f64::from(*k), 0.72, at, 0.85));
            n.push((f64::from(*k + 12), 0.68, at + 0.005, 0.85));
        }
        n.push((24.0, 0.75, 4.1, 1.6));
        n.push((36.0, 0.7, 4.105, 1.6));
        out.push(Music {
            id: "bass-octaves",
            label: "Bass octaves",
            dynamic: "loud",
            notes: n,
            pedal: Vec::new(),
            tail: 1.5,
        });
    }
    // 4. Repeated notes, then a chord.
    {
        let mut n = Vec::new();
        for i in 0..8 {
            n.push((
                67.0,
                0.6 + 0.02 * (i % 4) as f64,
                0.1 + 0.2 * i as f64,
                0.11,
            ));
        }
        for i in 0..6 {
            n.push((64.0, 0.62, 1.8 + 0.14 * i as f64, 0.08));
        }
        chord(&mut n, &[48, 55, 60, 64, 67], 0.62, 2.8, 1.5);
        out.push(Music {
            id: "repeated",
            label: "Repeated notes, then a chord",
            dynamic: "medium",
            notes: n,
            pedal: Vec::new(),
            tail: 1.5,
        });
    }
    // 5. A pedalled arpeggio up three octaves.
    {
        let keys = [48, 52, 55, 60, 64, 67, 72, 76, 79, 84];
        let n = keys
            .iter()
            .enumerate()
            .map(|(i, k)| {
                (
                    f64::from(*k),
                    0.55 + 0.012 * i as f64,
                    0.1 + 0.16 * i as f64,
                    0.15,
                )
            })
            .collect();
        out.push(Music {
            id: "arpeggio",
            label: "A pedalled arpeggio up three octaves",
            dynamic: "medium",
            notes: n,
            pedal: vec![(0.05, 3.6)],
            tail: 1.5,
        });
    }
    // 6. Staccato chord stabs, no pedal.
    {
        let mut n = Vec::new();
        let chords: [&[i32]; 3] = [&[50, 53, 57, 60], &[47, 53, 55, 59], &[48, 52, 55, 59]];
        for rep in 0..2 {
            for (i, c) in chords.iter().enumerate() {
                chord(&mut n, c, 0.7, 0.1 + 0.5 * (3 * rep + i) as f64, 0.16);
            }
        }
        chord(&mut n, &[48, 52, 55, 59], 0.68, 3.1, 1.2);
        out.push(Music {
            id: "stabs",
            label: "Staccato chord stabs",
            dynamic: "loud",
            notes: n,
            pedal: Vec::new(),
            tail: 1.5,
        });
    }
    // 7. One loud chord held, then let go.
    {
        let mut n = Vec::new();
        chord(&mut n, &[36, 48, 55, 64, 72], 0.82, 0.1, 3.4);
        out.push(Music {
            id: "held-chord",
            label: "A loud chord held, then let go",
            dynamic: "loud",
            notes: n,
            pedal: Vec::new(),
            tail: 1.6,
        });
    }
    // 8. A soft treble line over a held bass, pedalled.
    {
        let mut n = vec![(48.0, 0.35, 0.1, 4.0), (55.0, 0.32, 0.1, 4.0)];
        for (i, (k, d)) in [
            (88, 0.4),
            (86, 0.4),
            (84, 0.8),
            (79, 0.4),
            (81, 0.4),
            (84, 1.2),
        ]
        .iter()
        .enumerate()
        {
            let at = 0.5 + [0.0, 0.4, 0.8, 1.6, 2.0, 2.4][i];
            n.push((f64::from(*k), 0.38, at, *d));
        }
        out.push(Music {
            id: "soft-treble",
            label: "A soft treble line over a held bass",
            dynamic: "soft",
            notes: n,
            pedal: vec![(0.05, 4.2)],
            tail: 1.8,
        });
    }
    // 9. Jazz voicings, legato, no pedal.
    {
        let mut n = Vec::new();
        let chords: [&[i32]; 4] = [
            &[53, 57, 60, 64],
            &[52, 55, 59, 62],
            &[50, 53, 57, 60],
            &[53, 55, 59, 62],
        ];
        for (i, c) in chords.iter().enumerate() {
            chord(&mut n, c, 0.6, 0.1 + 0.9 * i as f64, 0.88);
        }
        n.push((41.0, 0.55, 0.1, 1.75));
        n.push((43.0, 0.55, 1.9, 1.75));
        out.push(Music {
            id: "jazz",
            label: "Jazz voicings",
            dynamic: "medium",
            notes: n,
            pedal: Vec::new(),
            tail: 1.5,
        });
    }
    // 10. The owner's chords, as the computer keyboard plays them (0.7).
    {
        let beat = 60.0 / 90.0;
        let mut n = Vec::new();
        for (b, keys, dur) in [
            (0.0, &[62, 67, 71, 74][..], 3.4),
            (4.0, &[64, 68, 71, 74][..], 3.6),
            (8.0, &[64, 69, 72, 76][..], 3.8),
        ] {
            for (i, k) in keys.iter().enumerate() {
                n.push((
                    f64::from(*k),
                    0.7,
                    0.1 + b * beat + 0.012 * i as f64,
                    dur * beat,
                ));
            }
        }
        out.push(Music {
            id: "keyboard-chords",
            label: "Your chords at the computer keyboard",
            dynamic: "medium",
            notes: n,
            pedal: Vec::new(),
            tail: 1.6,
        });
    }
    out
}

/// One staccato C4 alone with a long tail: the probe for clarity (C80)
/// and the tail.
pub fn probe() -> Music {
    Music {
        id: "probe-c4",
        label: "C4 staccato",
        dynamic: "medium",
        notes: vec![(60.0, 0.6, 0.1, 0.15)],
        pedal: Vec::new(),
        tail: 3.0,
    }
}

impl Music {
    /// When a note's key up lands (under the pedal, when it lifts).
    fn off(&self, start: f64, dur: f64) -> f64 {
        let up = start + dur;
        self.pedal
            .iter()
            .find(|(d, u)| *d <= up && up < *u)
            .map_or(up, |(_, u)| *u)
    }
    /// The last key up.
    pub fn end(&self) -> f64 {
        self.notes
            .iter()
            .map(|&(_, _, s, d)| self.off(s, d))
            .fold(0.0, f64::max)
    }
    /// The phrase's length with its tail.
    pub fn seconds(&self) -> f64 {
        self.end() + self.tail
    }
    /// The lab phrase (JSON) with `macros` set.
    pub fn phrase(&self, macros: &[(&str, f64)]) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in macros {
            m.insert((*k).to_owned(), json!(v));
        }
        json!({
            "rate": RATE,
            "tail": self.tail,
            "notes": self.notes.iter().map(|&(k, v, s, d)| json!({"key": k, "velocity": v, "start": s, "duration": d})).collect::<Vec<_>>(),
            "pedal": self.pedal.iter().map(|&(d, u)| json!({"down": d, "up": u})).collect::<Vec<_>>(),
            "controls": {"macros": Value::Object(m)},
        })
    }
    /// The strikes for the bare voice (the pedal holds a key up until it
    /// lifts, as the app's MIDI policy does).
    pub fn strikes(&self) -> Vec<Strike> {
        self.notes
            .iter()
            .map(|&(k, v, s, d)| Strike {
                midi: k as u8,
                velocity: v,
                on: s,
                off: self.off(s, d),
            })
            .collect()
    }
}

/// Render `music` through the app's engine path.
pub fn app(
    definition: &str,
    music: &Music,
    macros: &[(&str, f64)],
    options: &Options,
) -> Result<Signal, String> {
    let phrase = Phrase::from_value(&music.phrase(macros))?;
    let r = render_phrase(&Definition::Json(definition.to_owned()), &phrase, options)?;
    let mut s = Signal::from_audio(&r.audio);
    let n = (music.seconds() * f64::from(RATE)) as usize;
    s.left.resize(n, 0.0);
    s.right.resize(n, 0.0);
    Ok(s)
}

/// Render `music` on the bare fitted voice, as `piano-study` renders the
/// blind-tested clips: the tables, the voice's own stereo image and
/// dampers, no chain, no room.
pub fn voice(tables: &Tables, music: &Music) -> Signal {
    voice_phrase(
        tables,
        &music.strikes(),
        music.seconds(),
        f64::from(RATE),
        KeyUp::Modelled,
    )
}

/// The definition built up in signal order: the voice, its chain and the
/// bus head (gain, compressor, trim; every definition has the
/// compressor, so its riding shows against the bare voice), then each
/// attitude block, then the environment (the whole definition).
pub fn stages(json: &str) -> Vec<(String, String)> {
    let full: Value = serde_json::from_str(json).expect("a definition");
    let mut out = Vec::new();
    let mut with_bus = full.clone();
    let o = with_bus.as_object_mut().unwrap();
    o.remove("attitude");
    o.remove("environment");
    out.push((
        "voice, its chain and the bus".to_owned(),
        with_bus.to_string(),
    ));
    if let Some(blocks) = full["attitude"]["chain"].as_array() {
        for k in 1..=blocks.len() {
            let mut s = with_bus.clone();
            let mut attitude = full["attitude"].clone();
            attitude["chain"] = Value::Array(blocks[..k].to_vec());
            s["attitude"] = attitude;
            let name = blocks[k - 1]["id"]
                .as_str()
                .or(blocks[k - 1]["type"].as_str())
                .unwrap_or("block");
            out.push((
                format!(
                    "+ {} ({})",
                    name,
                    blocks[k - 1]["type"].as_str().unwrap_or("")
                ),
                s.to_string(),
            ));
        }
    }
    if full.get("environment").is_some() {
        out.push(("+ environment (the app)".to_owned(), json.to_owned()));
    }
    out
}

// ---------------------------------------------------------------------------
// Measurements

fn db(p: f64) -> f64 {
    10.0 * (p.max(1e-30)).log10()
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

const N: usize = 4096;

/// Frame-averaged auto and cross spectra of two signals (Hann, half
/// overlap), from `from` to `to` samples.
struct Spectra {
    xx: Vec<f64>,
    yy: Vec<f64>,
    xy_re: Vec<f64>,
    xy_im: Vec<f64>,
    bin: f64,
}
fn spectra(x: &[f64], y: &[f64], rate: f64, from: usize, to: usize) -> Spectra {
    let mut s = Spectra {
        xx: vec![0.0; N / 2],
        yy: vec![0.0; N / 2],
        xy_re: vec![0.0; N / 2],
        xy_im: vec![0.0; N / 2],
        bin: rate / N as f64,
    };
    let to = to.min(x.len()).min(y.len());
    let mut at = from;
    while at + N <= to {
        let (mut ar, mut ai, mut br, mut bi) =
            (vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N]);
        for i in 0..N {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos();
            ar[i] = x[at + i] * w;
            br[i] = y[at + i] * w;
        }
        fft(&mut ar, &mut ai);
        fft(&mut br, &mut bi);
        for k in 0..N / 2 {
            s.xx[k] += ar[k] * ar[k] + ai[k] * ai[k];
            s.yy[k] += br[k] * br[k] + bi[k] * bi[k];
            // X conj(Y)
            s.xy_re[k] += ar[k] * br[k] + ai[k] * bi[k];
            s.xy_im[k] += ai[k] * br[k] - ar[k] * bi[k];
        }
        at += N / 2;
    }
    s
}
impl Spectra {
    fn band(&self, lo: f64, hi: f64) -> std::ops::Range<usize> {
        let a = ((lo / self.bin).ceil() as usize).max(1);
        let b = ((hi / self.bin).floor() as usize).min(self.xx.len());
        a..b.max(a)
    }
    /// Correlation of the two channels in a band (the real part of the
    /// coherent cross spectrum over the geometric mean of their powers).
    fn correlation(&self, lo: f64, hi: f64) -> f64 {
        let r = self.band(lo, hi);
        let xy: f64 = self.xy_re[r.clone()].iter().sum();
        let xx: f64 = self.xx[r.clone()].iter().sum();
        let yy: f64 = self.yy[r].iter().sum();
        xy / (xx * yy).sqrt().max(1e-30)
    }
    /// The mono fold-down's power against the channels' mean power, dB: 0
    /// for one signal in both, -3 uncorrelated, very negative anti-phase.
    fn mono_loss(&self, lo: f64, hi: f64) -> f64 {
        let r = self.band(lo, hi);
        let xy: f64 = self.xy_re[r.clone()].iter().sum();
        let xx: f64 = self.xx[r.clone()].iter().sum();
        let yy: f64 = self.yy[r].iter().sum();
        db((xx + yy + 2.0 * xy) / (2.0 * (xx + yy)).max(1e-30))
    }
    fn power(&self, lo: f64, hi: f64) -> f64 {
        let r = self.band(lo, hi);
        self.xx[r.clone()].iter().sum::<f64>() + self.yy[r].iter().sum::<f64>()
    }
}

/// What a render measures: loudness, peak, tone (centroid, tilt, bands),
/// image (correlation and the mono fold-down's loss, overall and in
/// bands), the tail after the last key up and the music's macro-dynamics.
pub fn measure(s: &Signal, end: f64) -> Value {
    let rate = s.rate;
    let (l, r) = (f32s(&s.left), f32s(&s.right));
    let sp = spectra(&s.left, &s.right, rate, 0, s.len());
    let total = sp.power(20.0, 20000.0);
    let mut num = 0.0;
    for k in sp.band(20.0, 20000.0) {
        num += k as f64 * sp.bin * (sp.xx[k] + sp.yy[k]);
    }
    let centroid = num / total.max(1e-30);
    // Octave bands 125 Hz - 8 kHz: the tilt is the slope of their levels.
    let centres = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
    let levels: Vec<f64> = centres
        .iter()
        .map(|c| db(sp.power(c / 2f64.sqrt(), c * 2f64.sqrt()) / total))
        .collect();
    let n = levels.len() as f64;
    let mx = (n - 1.0) / 2.0;
    let my = levels.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, y) in levels.iter().enumerate() {
        sxy += (i as f64 - mx) * (y - my);
        sxx += (i as f64 - mx).powi(2);
    }
    let tilt = sxy / sxx;
    let pw = |a: f64, b: f64| -> f64 {
        let (a, b) = ((a * rate) as usize, ((b * rate) as usize).min(s.len()));
        if b <= a {
            return 1e-30;
        }
        (a..b)
            .map(|i| s.left[i] * s.left[i] + s.right[i] * s.right[i])
            .sum::<f64>()
            / (b - a) as f64
    };
    let tail = db(pw(end + 0.2, end + 1.2) / pw(0.0, end));
    // 50 ms RMS frames over the music: the loud frames' spread.
    let hop = (0.05 * rate) as usize;
    let mut frames: Vec<f64> = (0..((end * rate) as usize / hop))
        .map(|i| db(pw(i as f64 * 0.05, (i + 1) as f64 * 0.05)))
        .collect();
    frames.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |p: f64| frames[((frames.len() - 1) as f64 * p) as usize];
    json!({
        "lufs": integrated_loudness(&l, &r, rate).map(r1),
        "true_peak_db": r1(true_peak_db(&l, &r)),
        "centroid_hz": centroid.round(),
        "tilt_db_per_octave": r2(tilt),
        "octaves_db": centres.iter().zip(&levels).map(|(c, v)| json!([c, r1(*v)])).collect::<Vec<_>>(),
        "correlation": r2(sp.correlation(20.0, 20000.0)),
        "correlation_low": r2(sp.correlation(20.0, 250.0)),
        "correlation_mid": r2(sp.correlation(250.0, 2000.0)),
        "correlation_high": r2(sp.correlation(2000.0, 20000.0)),
        "mono_loss_db": r1(sp.mono_loss(20.0, 20000.0)),
        "mono_loss_low_db": r1(sp.mono_loss(20.0, 250.0)),
        "tail_db": r1(tail),
        "dynamics_p95_p20_db": r1(pct(0.95) - pct(0.2)),
    })
}

/// The channels' mono sum.
fn mono(s: &Signal) -> Vec<f64> {
    s.left
        .iter()
        .zip(&s.right)
        .map(|(l, r)| 0.5 * (l + r))
        .collect()
}

/// The lag (samples, -16..=1024) at which `next` best matches `prev`.
fn lag(prev: &[f64], next: &[f64]) -> isize {
    let n = prev.len().min(next.len()).min(5 * RATE as usize);
    let mut best = (0isize, f64::MIN);
    for d in -16isize..=1024 {
        let mut c = 0.0;
        let mut i = 1024usize;
        while i + 16 < n {
            let j = i as isize - d;
            c += next[i] * prev[j as usize];
            i += 3;
        }
        if c > best.1 {
            best = (d, c);
        }
    }
    best.0
}

/// What a block adds, `prev` (before it) against `next` (after it), on
/// the mono sum, lag-aligned:
/// - `gain_db`: the least-squares level change;
/// - `added_db`: the part of `next` no 85 ms linear filter of `prev`
///   explains (incoherent: reverberation and ringing beyond a frame,
///   distortion, noise, wow) against the part it does. For a reverb this
///   is about its reverberant-to-direct ratio; for saturation its
///   distortion and noise; for an EQ very low.
/// - `level_moves_db`: the spread (5th to 95th percentile) of the 50 ms
///   level difference over the loud frames: a compressor's gain riding,
///   0 for a fixed gain or a filter on a steady spectrum.
pub fn change(prev: &Signal, next: &Signal, end: f64) -> Value {
    let (p, q) = (mono(prev), mono(next));
    let d = lag(&p, &q);
    let shift = |x: &[f64]| -> Vec<f64> {
        (0..x.len())
            .map(|i| {
                let j = i as isize - d;
                if j >= 0 && (j as usize) < x.len() {
                    x[j as usize]
                } else {
                    0.0
                }
            })
            .collect()
    };
    let p = shift(&p);
    let len = ((end * f64::from(RATE)) as usize).min(p.len()).min(q.len());
    let pq: f64 = (0..len).map(|i| p[i] * q[i]).sum();
    let pp: f64 = (0..len).map(|i| p[i] * p[i]).sum();
    let gain = pq / pp.max(1e-30);
    let sp = spectra(&p, &q, f64::from(RATE), 0, len);
    let (mut coherent, mut incoherent) = (0.0, 0.0);
    for k in sp.band(20.0, 20000.0) {
        let g2 = (sp.xy_re[k].powi(2) + sp.xy_im[k].powi(2)) / (sp.xx[k] * sp.yy[k]).max(1e-60);
        coherent += g2.min(1.0) * sp.yy[k];
        incoherent += (1.0 - g2.min(1.0)) * sp.yy[k];
    }
    let hop = (0.05 * f64::from(RATE)) as usize;
    let frame = |x: &[f64], i: usize| -> f64 {
        x[i * hop..((i + 1) * hop).min(len)]
            .iter()
            .map(|v| v * v)
            .sum::<f64>()
            / hop as f64
    };
    let count = len / hop;
    let loud = (0..count).map(|i| frame(&p, i)).fold(0.0, f64::max);
    let mut moves: Vec<f64> = (0..count)
        .filter(|&i| frame(&p, i) > loud * 1e-3)
        .map(|i| db(frame(&q, i)) - db(frame(&p, i)))
        .collect();
    moves.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |x: f64| moves[((moves.len() - 1) as f64 * x) as usize];
    json!({
        "lag_samples": d,
        "gain_db": r1(db(gain * gain)),
        "added_db": r1(db(incoherent / coherent.max(1e-30))),
        "level_moves_db": r1(pct(0.95) - pct(0.05)),
    })
}

/// Clarity of a single strike: the energy in the first 80 ms after its
/// onset against the energy after (C80, dB), and how long the sound
/// takes to fall 40 dB from its peak (seconds, 10 ms frames).
pub fn clarity(s: &Signal) -> Value {
    let rate = s.rate;
    let p: Vec<f64> = s
        .left
        .iter()
        .zip(&s.right)
        .map(|(l, r)| l * l + r * r)
        .collect();
    let peak = p.iter().cloned().fold(0.0, f64::max);
    let onset = p.iter().position(|&v| v > peak * 1e-4).unwrap_or(0);
    let split = onset + (0.08 * rate) as usize;
    let early: f64 = p[onset..split.min(p.len())].iter().sum();
    let late: f64 = p[split.min(p.len())..].iter().sum();
    let hop = (0.01 * rate) as usize;
    let frames: Vec<f64> = p
        .chunks(hop)
        .map(|c| c.iter().sum::<f64>() / c.len() as f64)
        .collect();
    let top = frames.iter().cloned().fold(0.0, f64::max);
    let at_top = frames.iter().position(|&f| f == top).unwrap_or(0);
    let fall = frames[at_top..]
        .iter()
        .rposition(|&f| f > top * 1e-4)
        .map_or(0.0, |i| i as f64 * 0.01);
    json!({"c80_db": r1(db(early / late.max(1e-30))), "fall_40db_s": r2(fall)})
}

/// The voice's stereo image against the recordings', key by key: a 2 s
/// render of the bare voice at each take's velocity beside the take
/// itself, correlation and mono loss overall and below 250 Hz.
pub fn image(tables: &Tables, samples: &Path, takes: &[&str]) -> Result<Value, String> {
    if samples.as_os_str().is_empty() {
        return Err("this image study compares the model with recordings; use --samples <dir> or NOTE_PIANO_ASSETS".into());
    }
    let rows = parallel(takes, threads(), |name| -> Result<Value, String> {
        let (midi, layer) = crate::piano_study::parse_name(name).ok_or("a take name")?;
        let rec = Signal::read(&samples.join(format!("{name}.flac")))?;
        let mut v = Voice::new(rec.rate as f32).map_err(|e| format!("{e:?}"))?;
        let len = (2.0 * rec.rate) as usize;
        let (mut l, mut r) = (vec![0.0f32; len], vec![0.0f32; len]);
        if v.start(tables, midi, f32::from(layer) / 16.0) {
            v.render_add_stereo(&mut l, &mut r);
        }
        let voice = Signal {
            rate: rec.rate,
            left: l.iter().map(|&x| f64::from(x)).collect(),
            right: r.iter().map(|&x| f64::from(x)).collect(),
        };
        // The recording from its first sound (40 dB under its peak).
        let peak = rec
            .left
            .iter()
            .chain(&rec.right)
            .fold(0.0f64, |m, x| m.max(x.abs()));
        let on = rec
            .left
            .iter()
            .zip(&rec.right)
            .position(|(a, b)| a.abs().max(b.abs()) > peak * 0.01)
            .unwrap_or(0);
        let end = (on + len).min(rec.len());
        let rec = Signal {
            rate: rec.rate,
            left: rec.left[on..end].to_vec(),
            right: rec.right[on..end].to_vec(),
        };
        let row = |s: &Signal| {
            let sp = spectra(&s.left, &s.right, s.rate, 0, s.len());
            // Balance: left against right, dB.
            let lpow: f64 = sp.xx[sp.band(20.0, 20000.0)].iter().sum();
            let rr: f64 = sp.yy[sp.band(20.0, 20000.0)].iter().sum();
            json!({
                "correlation": r2(sp.correlation(20.0, 20000.0)),
                "correlation_low": r2(sp.correlation(20.0, 250.0)),
                "mono_loss_db": r1(sp.mono_loss(20.0, 20000.0)),
                "mono_loss_low_db": r1(sp.mono_loss(20.0, 250.0)),
                "balance_db": r1(db(lpow / rr.max(1e-30))),
            })
        };
        Ok(json!({"take": name, "recording": row(&rec), "voice": row(&voice)}))
    });
    Ok(Value::Array(rows.into_iter().collect::<Result<_, _>>()?))
}

// ---------------------------------------------------------------------------
// The stage report

/// Render every phrase and the probe at each stage of `json` at `macros`,
/// with the bare voice first, and measure each stage and each block's
/// change. With `wavs`, the renders go there too.
pub fn stage_report(
    json: &str,
    macros: &[(&str, f64)],
    tables: &Tables,
    options: &Options,
    wavs: Option<&Path>,
) -> Result<Value, String> {
    let mut music = phrases();
    music.push(probe());
    let stages = stages(json);
    let jobs: Vec<(usize, usize)> = (0..music.len())
        .flat_map(|m| (0..=stages.len()).map(move |s| (m, s)))
        .collect();
    let renders = parallel(&jobs, threads(), |&(m, s)| -> Result<Signal, String> {
        if s == 0 {
            Ok(voice(tables, &music[m]))
        } else {
            app(&stages[s - 1].1, &music[m], macros, options)
        }
    });
    let renders: Vec<Signal> = renders.into_iter().collect::<Result<_, _>>()?;
    let at = |m: usize, s: usize| &renders[m * (stages.len() + 1) + s];
    if let Some(dir) = wavs {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for (m, mu) in music.iter().enumerate() {
            for s in 0..=stages.len() {
                let x = at(m, s);
                std::fs::write(
                    dir.join(format!("{}-{s:02}.wav", mu.id)),
                    crate::wav::encode_f32(RATE, &f32s(&x.left), &f32s(&x.right)),
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }
    let names: Vec<String> = std::iter::once("bare voice (piano-study)".to_owned())
        .chain(stages.iter().map(|(n, _)| n.clone()))
        .collect();
    let mut rows = Vec::new();
    for (s, name) in names.iter().enumerate() {
        let mut per = serde_json::Map::new();
        for (m, mu) in music.iter().enumerate() {
            let mut v = measure(at(m, s), mu.end());
            if mu.id == "probe-c4" {
                v["clarity"] = clarity(at(m, s));
            }
            if s >= 2 {
                v["change"] = change(at(m, s - 1), at(m, s), mu.end());
            }
            if s == 1 {
                v["against_bare_voice"] = change(at(m, 0), at(m, 1), mu.end());
            }
            per.insert(mu.id.to_owned(), v);
        }
        rows.push(json!({"stage": name, "phrases": Value::Object(per)}));
    }
    Ok(Value::Array(rows))
}

// ---------------------------------------------------------------------------
// The A/B listening set

/// The groups of pairs in the listening set: the new definition against
/// the app as it was, and against the bare voice the owner blind-tested.
pub const GROUPS: [&str; 2] = ["the app before vs new", "the tested voice vs new"];
/// The phrases also played on the bare voice.
pub const VOICE_PAIRS: [&str; 3] = ["melody", "held-chord", "ballad"];
/// Every clip's integrated loudness (quieter where a peak would pass
/// -1 dBTP, both clips of a pair together).
pub const LUFS: f64 = -20.0;

pub fn write(path: &Path, s: &Signal) -> Result<(), String> {
    std::fs::write(
        path,
        crate::wav::encode_f32(RATE, &f32s(&s.left), &f32s(&s.right)),
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}

/// Two clips at [`LUFS`] each, lowered together if either would peak
/// over -1 dBTP, with a 0.3 s fade at the end.
pub fn matched(a: &Signal, b: &Signal) -> (Signal, Signal, f64, f64) {
    let lufs =
        |s: &Signal| integrated_loudness(&f32s(&s.left), &f32s(&s.right), s.rate).unwrap_or(-70.0);
    let (la, lb) = (lufs(a), lufs(b));
    let gain = |l: f64| 10f64.powf((LUFS - l) / 20.0);
    let (mut ga, mut gb) = (gain(la), gain(lb));
    let peak =
        |s: &Signal, g: f64| true_peak_db(&f32s(&s.left), &f32s(&s.right)) + 20.0 * g.log10();
    let over = peak(a, ga).max(peak(b, gb)) + 1.0;
    if over > 0.0 {
        let down = 10f64.powf(-over / 20.0);
        ga *= down;
        gb *= down;
    }
    let fade = |s: &Signal, g: f64| -> Signal {
        let mut s = s.scaled(g);
        let n = s.len();
        let f = (0.3 * s.rate) as usize;
        for i in 0..f.min(n) {
            let w = i as f64 / f as f64;
            s.left[n - 1 - i] *= w;
            s.right[n - 1 - i] *= w;
        }
        s
    };
    (fade(a, ga), fade(b, gb), la, lb)
}

/// Write the A/B listening set (`tools/piano-listen`, preference mode) to
/// `out`: every phrase at the resting position on `before` and on
/// `after`, and [`VOICE_PAIRS`] on the bare voice and on `after`, each
/// pair level-matched. Returns the manifest.
pub fn listening_set(
    before: &str,
    after: &str,
    tables: &Tables,
    options: &Options,
    out: &Path,
) -> Result<Value, String> {
    let audio = out.join("audio");
    std::fs::create_dir_all(&audio).map_err(|e| e.to_string())?;
    let music = phrases();
    let rendered = parallel(&music, threads(), |m| -> Result<Value, String> {
        let old = app(before, m, &[], options)?;
        let new = app(after, m, &[], options)?;
        let (old, new_a, l_old, l_new) = matched(&old, &new);
        write(&audio.join(format!("{}-before.wav", m.id)), &old)?;
        write(&audio.join(format!("{}-new.wav", m.id)), &new_a)?;
        let mut items = vec![json!({
            "id": m.id, "key": m.label, "register": GROUPS[0], "dynamic": m.dynamic,
            "recording": format!("audio/{}-before.wav", m.id),
            "engine": format!("audio/{}-new.wav", m.id),
            "seconds": r2(m.seconds()),
            "lufs_before_match": [r1(l_old), r1(l_new)],
        })];
        if VOICE_PAIRS.contains(&m.id) {
            let bare = voice(tables, m);
            let (bare, new_b, l_bare, l_new) = matched(&bare, &new);
            write(&audio.join(format!("{}-voice.wav", m.id)), &bare)?;
            write(&audio.join(format!("{}-new-vs-voice.wav", m.id)), &new_b)?;
            items.push(json!({
                "id": format!("{}-voice", m.id), "key": m.label, "register": GROUPS[1], "dynamic": m.dynamic,
                "recording": format!("audio/{}-voice.wav", m.id),
                "engine": format!("audio/{}-new-vs-voice.wav", m.id),
                "seconds": r2(m.seconds()),
                "lufs_before_match": [r1(l_bare), r1(l_new)],
            }));
        }
        Ok(Value::Array(items))
    });
    let mut items = Vec::new();
    for r in rendered {
        items.extend(r?.as_array().unwrap().iter().cloned());
    }
    let lengths: Vec<f64> = music.iter().map(Music::seconds).collect();
    let (short, long) = lengths
        .iter()
        .fold((f64::INFINITY, 0.0f64), |(a, b), &x| (a.min(x), b.max(x)));
    let manifest = json!({
        "format": "note.piano-listen/1",
        "kind": "prefer",
        "question": "Which one sounds better?",
        "intro": "Each trial plays the same short piano phrase twice, in a random order, at the same loudness. Listen to both as often as you like and pick the one that sounds better.",
        "pick": "sounds better",
        "engine_label": "new Piano",
        "recording_label": "other one",
        "registers": GROUPS,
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
