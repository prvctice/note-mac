//! The stock suite's Electric piano and Clav: measurements and demos.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example suite_keys -- \
//!   measure <built-in id | definition.json> [name=value ...]
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example suite_keys -- \
//!   demos --out <dir>
//! ```
//!
//! `measure` prints the range summary (`signature::summarize`), the
//! harmonic ladder (harmonics 2-5 against the fundamental by key and
//! velocity), the key-off and the tremolo of a held chord. Macro values
//! (`pad_x=0.8`) apply to every render. Nothing is played.
use note_instrument_lab::analysis::{fft, integrated_loudness, true_peak_db};
use note_instrument_lab::signature::{
    measure_notes, normalize, range_phrase, stereo, summarize, NoteMeasure,
};
use note_instrument_lab::{render_phrase, wav, Audio, Definition, Options, Phrase};
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("measure") => measure(&args[1..]),
        Some("demos") => demos(&args[1..]),
        _ => Err(
            "usage: suite_keys (measure <id|file> [macro=value ...] | demos --out <dir>)".into(),
        ),
    };
    if let Err(e) = result {
        eprintln!("suite_keys: {e}");
        std::process::exit(1);
    }
}

fn definition(arg: &str) -> Result<Definition, String> {
    Definition::from_arg(arg)
}

/// The definition with its attitude and environment removed (the voice).
fn dry(definition: &Definition) -> Definition {
    match definition {
        Definition::Json(json) => Definition::Json(note_instrument_lab::signature::dry(json)),
        other => other.clone(),
    }
}

fn macros(args: &[String]) -> Result<Value, String> {
    let mut m = serde_json::Map::new();
    for a in args {
        let (k, v) = a
            .split_once('=')
            .ok_or(format!("{a}: expected name=value"))?;
        m.insert(
            k.into(),
            json!(v.parse::<f64>().map_err(|e| format!("{a}: {e}"))?),
        );
    }
    Ok(Value::Object(m))
}

fn with_macros(mut phrase: Value, macros: &Value) -> Value {
    if macros.as_object().is_some_and(|m| !m.is_empty()) {
        phrase["controls"]["macros"] = macros.clone();
    }
    phrase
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

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Harmonics 2-5 against the fundamental (dB) from a note's measure.
fn ladder(n: &NoteMeasure) -> [f64; 4] {
    std::array::from_fn(|i| r1(n.harmonics_db[i + 1] - n.harmonics_db[0]))
}

/// The held-chord tremolo: L and R envelopes in 10 ms frames over 1-3 s.
/// Returns (L depth dB, R depth dB, mono-sum depth dB, L/R envelope
/// correlation, rate Hz).
fn tremolo(audio: &Audio, from: f64, to: f64) -> (f64, f64, f64, f64, f64) {
    let rate = f64::from(audio.rate);
    let hop = (0.01 * rate) as usize;
    let (a, b) = ((from * rate) as usize, (to * rate) as usize);
    let frames = |f: &dyn Fn(usize) -> f64| -> Vec<f64> {
        (a..b)
            .step_by(hop)
            .map(|i| {
                let p: f64 = (i..i + hop).map(|j| f(j).powi(2)).sum::<f64>() / hop as f64;
                10.0 * (p + 1e-20).log10()
            })
            .collect()
    };
    let l = frames(&|j| f64::from(audio.left[j]));
    let r = frames(&|j| f64::from(audio.right[j]));
    let m = frames(&|j| 0.5 * (f64::from(audio.left[j]) + f64::from(audio.right[j])));
    // Remove the decay: a linear fit per track.
    let detrend = |t: &[f64]| -> Vec<f64> {
        let n = t.len() as f64;
        let mx = (n - 1.0) / 2.0;
        let my = t.iter().sum::<f64>() / n;
        let sxy: f64 = t
            .iter()
            .enumerate()
            .map(|(i, y)| (i as f64 - mx) * (y - my))
            .sum();
        let sxx: f64 = (0..t.len()).map(|i| (i as f64 - mx).powi(2)).sum();
        let s = sxy / sxx;
        t.iter()
            .enumerate()
            .map(|(i, y)| y - (my + s * (i as f64 - mx)))
            .collect()
    };
    let (l, r, m) = (detrend(&l), detrend(&r), detrend(&m));
    let depth = |t: &[f64]| {
        let mut s = t.to_vec();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // 5th to 95th percentile.
        s[s.len() * 95 / 100] - s[s.len() * 5 / 100]
    };
    let corr = {
        let (ml, mr) = (
            l.iter().sum::<f64>() / l.len() as f64,
            r.iter().sum::<f64>() / r.len() as f64,
        );
        let (mut c, mut vl, mut vr) = (0.0, 0.0, 0.0);
        for (x, y) in l.iter().zip(&r) {
            c += (x - ml) * (y - mr);
            vl += (x - ml).powi(2);
            vr += (y - mr).powi(2);
        }
        c / (vl * vr).sqrt().max(1e-30)
    };
    // The rate: the strongest component of L's envelope between 0.5 and
    // 15 Hz (a DFT of the 100 Hz frame track, 0.05 Hz steps).
    let mut best = (0.0, 0.0);
    let mut f = 0.5;
    while f <= 15.0 {
        let (mut sr, mut si) = (0.0, 0.0);
        for (i, v) in l.iter().enumerate() {
            let a = 2.0 * PI * f * i as f64 * 0.01;
            sr += v * a.cos();
            si += v * a.sin();
        }
        let p = sr * sr + si * si;
        if p > best.1 {
            best = (f, p);
        }
        f += 0.05;
    }
    let _ = depth;
    // Each track's swing at that rate: the peak-to-peak (dB) of its
    // component there, so the notes' own beating does not count.
    let swing = |t: &[f64]| {
        let (mut sr, mut si) = (0.0, 0.0);
        for (i, v) in t.iter().enumerate() {
            let a = 2.0 * PI * best.0 * i as f64 * 0.01;
            sr += v * a.cos();
            si += v * a.sin();
        }
        4.0 * (sr * sr + si * si).sqrt() / t.len() as f64
    };
    (
        r1(swing(&l)),
        r1(swing(&r)),
        r1(swing(&m)),
        (corr * 100.0).round() / 100.0,
        (best.0 * 100.0_f64).round() / 100.0,
    )
}

fn measure(args: &[String]) -> Result<(), String> {
    let arg = args.first().ok_or("measure <id|file>")?;
    let full = definition(arg)?;
    let voice = dry(&full);
    let macros = macros(&args[1..])?;
    let options = Options::default();
    let compiled = full.compile().map_err(|e| e.to_string())?;
    let keys: [u8; 6] = [29, 40, 52, 64, 76, 88];
    let velocities = [0.3, 0.65, 1.0];
    let mut range = serde_json::to_value(phrase_value(&range_phrase(&keys, &velocities, 1.0)))
        .map_err(|e| e.to_string())?;
    range = with_macros(range, &macros);
    let range = Phrase::from_value(&range)?;
    let audio = render_phrase(&voice, &range, &options)?.audio;
    let notes = measure_notes(&audio, &range);
    let mut out = json!({
        "id": compiled.id(),
        "voice_cost_units": compiled.cost(),
        "bus_cost_units": compiled.chain().map(|c| c.cost()),
        "summary": summarize(&notes),
    });
    out["ladder"] = Value::Array(
        notes
            .iter()
            .map(|n| {
                json!({"key": n.key, "v": n.velocity, "h2_h5_db": ladder(n),
                       "peak_db": r1(n.peak_db), "lufs": n.note_lufs.map(r1),
                       "centroid": [n.centroid_early_hz.round(), n.centroid_late_hz.round()],
                       "at_release_db": r1(n.at_release_db), "after_release_db": r1(n.after_release_db),
                       "click": r1(n.release_click_db), "motion": r1(n.partial_motion_db)})
            })
            .collect(),
    );
    // Key-off: a mezzo-forte C4 held 1 s; the level 10-60 ms and 100-200 ms
    // after the key up, and the energy 150-1500 Hz in the 40 ms after it
    // (a damper's thump) against the note's band there before.
    let koff = with_macros(
        json!({"notes": [{"key": 60, "velocity": 0.65, "start": 0.0, "duration": 1.0}], "tail": 1.0}),
        &macros,
    );
    let koff = Phrase::from_value(&koff)?;
    let a = render_phrase(&voice, &koff, &options)?.audio;
    let x = mono(&a);
    let rate = f64::from(a.rate);
    let at = |s: f64| (s * rate) as usize;
    let lead = 0.0;
    let before = rms_db(&x, at(lead + 0.95), at(lead + 1.0));
    // Inharmonic energy 100-2000 Hz (bins farther than f0/4 from every
    // harmonic of C4) in the 40 ms after the key up, against the 40 ms
    // before it and against the note's peak: a damper's thump is noise
    // between the partials.
    let f0 = 261.6256;
    let between = |from: f64| {
        let n = 2048;
        let p = spectrum(&x, at(from), n);
        let bin = rate / n as f64;
        let e: f64 = p
            .iter()
            .enumerate()
            .filter(|(k, _)| {
                let f = *k as f64 * bin;
                let h = (f / f0).round();
                (100.0..2000.0).contains(&f) && (f - h * f0).abs() > f0 / 4.0
            })
            .map(|(_, v)| v)
            .sum();
        10.0 * (e + 1e-30).log10()
    };
    let total = |from: f64| {
        let n = 2048;
        let p = spectrum(&x, at(from), n);
        10.0 * (band_power(&p, rate, n, 20.0, 0.48 * rate) + 1e-30).log10()
    };
    out["key_off"] = json!({
        "10_60ms_db": r1(rms_db(&x, at(1.01), at(1.06)) - before),
        "100_200ms_db": r1(rms_db(&x, at(1.1), at(1.2)) - before),
        "noise_rise_db": r1(between(1.0) - between(0.955)),
        "noise_vs_note_db": r1(between(1.0) - total(0.955)),
    });
    // Tremolo: a held mezzo-forte chord, the full sound.
    let chord = with_macros(
        json!({"notes": [
            {"key": 53, "velocity": 0.6, "start": 0.0, "duration": 3.5},
            {"key": 57, "velocity": 0.6, "start": 0.0, "duration": 3.5},
            {"key": 60, "velocity": 0.6, "start": 0.0, "duration": 3.5},
            {"key": 64, "velocity": 0.6, "start": 0.0, "duration": 3.5}], "tail": 0.5}),
        &macros,
    );
    let chord = Phrase::from_value(&chord)?;
    let a = render_phrase(&full, &chord, &options)?.audio;
    let (l, r, m, c, hz) = tremolo(&a, 1.0, 3.0);
    let (corr, side) = stereo(&a);
    out["tremolo"] = json!({"left_depth_db": l, "right_depth_db": r, "mono_depth_db": m,
                            "lr_envelope_correlation": c, "rate_hz": hz,
                            "stereo_correlation": (corr * 100.0).round() / 100.0, "side_to_mid_db": r1(side)});
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    Ok(())
}

/// A phrase back to JSON (the range phrase is built as a `Phrase`).
fn phrase_value(p: &Phrase) -> Value {
    json!({
        "rate": p.rate, "tail": p.tail,
        "notes": p.notes.iter().map(|n| json!({"key": n.key, "velocity": n.velocity, "start": n.start, "duration": n.duration})).collect::<Vec<_>>(),
    })
}

// ---------------------------------------------------------------------------
// Demos

#[allow(dead_code)]
fn write_demo(
    out: &Path,
    name: &str,
    definition: &Definition,
    phrase: &Value,
) -> Result<Value, String> {
    let options = Options::default();
    let phrase = Phrase::from_value(phrase)?;
    let audio = render_phrase(definition, &phrase, &options)?.audio;
    let rate = f64::from(audio.rate);
    let lufs = integrated_loudness(&audio.left, &audio.right, rate).ok_or("silent render")?;
    let (audio, gain) = normalize(&audio)?;
    let file = format!("{name}.wav");
    std::fs::write(
        out.join(&file),
        wav::encode_pcm24(audio.rate, &audio.left, &audio.right),
    )
    .map_err(|e| format!("{file}: {e}"))?;
    let (corr, side) = stereo(&audio);
    Ok(
        json!({"file": file, "rendered_lufs": r1(lufs), "gain_db": r1(gain),
              "true_peak_dbtp": r1(true_peak_db(&audio.left, &audio.right)),
              "stereo_correlation": (corr * 100.0).round() / 100.0, "side_to_mid_db": r1(side)}),
    )
}

fn note(key: i32, velocity: f64, start: f64, duration: f64) -> Value {
    json!({"key": key, "velocity": velocity, "start": (start * 1e4).round() / 1e4, "duration": duration})
}

/// Slow gospel-soul changes at 72 bpm, Billy Preston style: rolled
/// left-hand voicings, a right-hand line with grace notes, a few hard
/// stabs (so the bark shows) and one long held chord at the end (so the
/// tremolo and the tonebar's bloom show).
fn ep_phrase() -> Value {
    let beat = 60.0 / 72.0;
    // (root, upper voicing)
    let chords: [(i32, &[i32]); 6] = [
        (41, &[57, 60, 64, 67]),
        (38, &[57, 60, 62, 65]),
        (43, &[53, 57, 59, 64]),
        (36, &[52, 55, 59, 62]),
        (45, &[55, 60, 64, 67]),
        (38, &[54, 57, 60, 64]),
    ];
    let mut notes = Vec::new();
    for (c, (root, upper)) in chords.iter().enumerate() {
        let at = c as f64 * 2.0 * beat;
        let length = 2.0 * beat - 0.06;
        notes.push(note(*root, 0.62, at, length));
        notes.push(note(root + 12, 0.42, at + 0.012, length));
        for (i, k) in upper.iter().enumerate() {
            notes.push(note(
                *k,
                0.42 + 0.06 * i as f64,
                at + 0.03 + 0.022 * i as f64,
                length - 0.04,
            ));
        }
        // A right-hand fill on beat two: a grace note into a melody note,
        // the third chord's fill dug in hard.
        let hard = if c == 2 || c == 5 { 0.95 } else { 0.62 };
        let top = upper[3] + 5;
        notes.push(note(top - 1, hard * 0.7, at + beat - 0.06, 0.07));
        notes.push(note(top, hard, at + beat, 0.38));
        notes.push(note(top - 3, hard * 0.85, at + beat + 0.42, 0.36));
    }
    let end = 12.0 * beat;
    notes.push(note(41, 0.6, end, 4.5));
    for (i, k) in [57, 60, 64, 67, 72].iter().enumerate() {
        notes.push(note(*k, 0.5, end + 0.03 * i as f64, 4.5));
    }
    json!({"notes": notes, "tail": 2.5})
}

/// Two bars of sixteenth-note funk in E minor at 100 bpm, played four
/// times: ghost notes, staccato stabs (so the key-off shows) and two
/// dug-in passes.
fn clav_phrase() -> Value {
    let s = 60.0 / 100.0 / 4.0;
    let bar: [(u32, i32, f64, f64); 20] = [
        (0, 40, 0.95, 0.7),
        (2, 52, 0.4, 0.4),
        (3, 52, 0.8, 0.5),
        (4, 55, 0.3, 0.3),
        (5, 57, 0.85, 0.8),
        (6, 55, 0.35, 0.3),
        (7, 52, 0.75, 0.5),
        (8, 50, 0.9, 1.5),
        (10, 52, 0.4, 0.4),
        (11, 52, 0.85, 0.5),
        (12, 59, 0.3, 0.3),
        (13, 62, 0.9, 0.5),
        (14, 59, 0.5, 0.4),
        (15, 57, 0.7, 0.4),
        (16, 40, 0.95, 0.7),
        (18, 64, 0.75, 0.4),
        (20, 64, 0.85, 1.2),
        (23, 67, 0.6, 0.4),
        (24, 69, 0.9, 1.6),
        (28, 67, 0.5, 0.4),
    ];
    let mut notes = Vec::new();
    for pass in 0..4 {
        let offset = pass as f64 * 32.0 * s;
        let push = if pass >= 2 { 1.08 } else { 0.92 };
        for (i, k, v, l) in bar {
            let v = (v * push).min(1.0);
            notes.push(note(k, v, offset + i as f64 * s, l * s));
            if matches!(i, 5 | 13 | 20 | 24) {
                notes.push(note(k + 5, v * 0.85, offset + i as f64 * s + 0.004, l * s));
            }
        }
    }
    json!({"notes": notes, "tail": 1.5})
}

/// `phrase` with the player controls at `set` (held for the whole phrase).
fn at(phrase: &Value, set: &[(&str, f64)]) -> Value {
    let mut p = phrase.clone();
    let m: serde_json::Map<String, Value> = set
        .iter()
        .map(|(k, v)| ((*k).to_owned(), json!(v)))
        .collect();
    p["controls"]["macros"] = Value::Object(m);
    p
}

/// `phrase` with one control swept from 0 to 1 across it (steps every
/// 0.25 s; chain parameters glide between them, voices take the value at
/// each note's start).
fn sweep(phrase: &Value, name: &str) -> Value {
    let mut p = at(phrase, &[(name, 0.0)]);
    let last = p["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["start"].as_f64().unwrap())
        .fold(0.0, f64::max);
    let steps = (last / 0.25).ceil() as usize;
    p["automation"] = Value::Array(
        (1..=steps)
            .map(|i| json!({"at": i as f64 * 0.25, "macros": {name: (i as f64 / steps as f64).min(1.0)}}))
            .collect(),
    );
    p
}

fn above_db(audio: &Audio, hz: f64) -> f64 {
    let x = mono(audio);
    let rate = f64::from(audio.rate);
    let n = 1 << 15;
    let (mut high, mut all) = (0.0, 0.0);
    let mut at = 0;
    while at + n <= x.len() {
        let p = spectrum(&x, at, n);
        high += band_power(&p, rate, n, hz, 0.48 * rate);
        all += band_power(&p, rate, n, 20.0, 0.48 * rate);
        at += n / 2;
    }
    10.0 * (high / all.max(1e-30)).max(1e-30).log10()
}

fn demos(args: &[String]) -> Result<(), String> {
    let (out, only) = match args {
        [flag, dir] if flag == "--out" => (PathBuf::from(dir), None),
        [flag, dir, only] if flag == "--out" => (PathBuf::from(dir), Some(only.clone())),
        _ => return Err("demos --out <dir> [name prefix]".into()),
    };
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let suite = |id: &str| -> Result<Definition, String> {
        note_instrument::suite(id)
            .map(|j| Definition::Json(j.to_owned()))
            .ok_or(format!("no suite instrument {id}"))
    };
    let signature = |id: &str| -> Result<Definition, String> {
        note_instrument::signature(id)
            .map(|j| Definition::Json(j.to_owned()))
            .ok_or(format!("no signature instrument {id}"))
    };
    let migrated = |old: &str| -> Vec<(&'static str, f64)> {
        note_instrument::migrate(old).map_or(Vec::new(), |m| m.controls.to_vec())
    };
    struct Job {
        name: String,
        title: String,
        definition: Definition,
        phrase: Value,
    }
    let mut jobs: Vec<Job> = Vec::new();
    for (tag, id, phrase, olds, labels) in [
        (
            "ep",
            "note-electric-piano",
            ep_phrase(),
            vec![
                ("rhodes", Definition::from_arg("rhodes")?),
                ("wurlitzer", Definition::from_arg("wurlitzer")?),
                ("soul-suitcase", signature("soul-suitcase")?),
            ],
            [("pad_x", "mellow", "bite"), ("pad_y", "dry", "tremolo")],
        ),
        (
            "clav",
            "note-clav",
            clav_phrase(),
            vec![("funk-clav", signature("funk-clav")?)],
            [("pad_x", "thump", "quack"), ("pad_y", "clean", "grit")],
        ),
    ] {
        let def = suite(id)?;
        let compiled = def.compile().map_err(|e| e.to_string())?;
        let job = |name: String, title: String, phrase: Value| Job {
            name,
            title,
            definition: def.clone(),
            phrase,
        };
        jobs.push(job(
            format!("{tag}-01-default"),
            format!("{} at its resting position", compiled.metadata().name),
            phrase.clone(),
        ));
        let mut n = 2;
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let words = format!(
                "{} and {}",
                if x == 0.0 { labels[0].1 } else { labels[0].2 },
                if y == 0.0 { labels[1].1 } else { labels[1].2 }
            );
            jobs.push(job(
                format!("{tag}-{n:02}-corner-x{}-y{}", x as u8, y as u8),
                format!("pad corner: {words} (knobs at rest)"),
                at(&phrase, &[("pad_x", x), ("pad_y", y)]),
            ));
            n += 1;
        }
        for m in compiled.macros() {
            jobs.push(job(
                format!("{tag}-{n:02}-sweep-{}", m.name),
                format!("{} swept 0 to 1 across the phrase", m.label),
                sweep(&phrase, &m.name),
            ));
            n += 1;
        }
        for (old, old_def) in olds {
            jobs.push(Job {
                name: format!("{tag}-{n:02}-old-{old}"),
                title: format!("the old {old}, for A/B"),
                definition: old_def,
                phrase: phrase.clone(),
            });
            n += 1;
            let set = migrated(old);
            jobs.push(job(
                format!("{tag}-{n:02}-new-as-{old}"),
                format!(
                    "{} where the old {old} opens ({set:?})",
                    compiled.metadata().name
                ),
                at(&phrase, &set),
            ));
            n += 1;
        }
    }
    let mut index = Vec::new();
    for j in jobs
        .iter()
        .filter(|j| only.as_ref().is_none_or(|o| j.name.starts_with(o.as_str())))
    {
        let options = Options::default();
        let phrase = Phrase::from_value(&j.phrase)?;
        let audio = render_phrase(&j.definition, &phrase, &options)?.audio;
        let rate = f64::from(audio.rate);
        let lufs = integrated_loudness(&audio.left, &audio.right, rate).ok_or("silent render")?;
        let (audio, gain) = normalize(&audio)?;
        let file = format!("{}.wav", j.name);
        std::fs::write(
            out.join(&file),
            wav::encode_pcm24(audio.rate, &audio.left, &audio.right),
        )
        .map_err(|e| format!("{file}: {e}"))?;
        let (corr, side) = stereo(&audio);
        eprintln!("{file}");
        index.push(json!({"file": file, "title": j.title, "rendered_lufs": r1(lufs), "gain_db": r1(gain),
            "true_peak_dbtp": r1(true_peak_db(&audio.left, &audio.right)),
            "stereo_correlation": (corr * 100.0).round() / 100.0, "side_to_mid_db": r1(side),
            "above_3k_db": r1(above_db(&audio, 3000.0)), "above_8k_db": r1(above_db(&audio, 8000.0))}));
    }
    let mut md = String::from(
        "# NOTE stock suite: Electric piano and Clav demos\n\nRendered offline and silently through the \
         app's renderer at 48 kHz, each matched to -16 LUFS (quieter only where a true peak would pass \
         -1 dBTP). `rendered` is the loudness before matching (how loud the instrument plays at that \
         setting); energy above 3 and 8 kHz is against the whole.\n\n| file | what plays | rendered | true peak | L/R corr. | side/mid | above 3 kHz | above 8 kHz |\n| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for d in &index {
        md += &format!(
            "| `{}` | {} | {} LUFS | {} dBTP | {} | {} dB | {} dB | {} dB |\n",
            d["file"].as_str().unwrap(),
            d["title"].as_str().unwrap(),
            d["rendered_lufs"],
            d["true_peak_dbtp"],
            d["stereo_correlation"],
            d["side_to_mid_db"],
            d["above_3k_db"],
            d["above_8k_db"]
        );
    }
    std::fs::write(out.join("index.md"), md).map_err(|e| e.to_string())?;
    std::fs::write(
        out.join("index.json"),
        serde_json::to_string_pretty(&Value::Array(index)).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
