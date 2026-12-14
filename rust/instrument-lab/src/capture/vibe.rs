//! The "vibes of truth": positions on the app's two conceptual axes per
//! field, plain words and a one-sentence description, each derived from the
//! measurements by the stated rules below. The raw measurements stay in the
//! report; these sit on top.
//!
//! **Attitude, clean (0) - worn (1).** Each sign of wear gives a score in
//! 0..1, and they combine as independent chances (1 - product of (1 - s)):
//! hiss (-85 dBFS = 0 to -55 = 1), hum (-85 to -50), crackle (0.4 plus
//! clicks per second / 10), a high band edge (16 kHz = 0 to 4 kHz = 1, a
//! 0.15 weight unless the hiss shares it), wow (12 cents = 1), flutter (4 cents
//! = 1) and detected saturation (THD -40 dB = 0 to -10 dB = 1); wow, flutter
//! and saturation each times its confidence, so a weak reading moves the
//! axis little.
//!
//! **Attitude, gentle (0) - pushed (1).** Detected compression (ratio on a
//! log scale, 1:1 = 0 to 10:1 = 1, times its confidence), a low crest factor
//! (18 dB = 0 to 8 dB = 1, at 0.6 weight; only for decaying sources, as a
//! sustained tone is low-crest by nature), saturation drive (g / 3, times
//! its confidence), and a
//! loudness range under 4 LU over 10 s or more (0.3), combined the same way.
//!
//! **Environment, close (0) - far (1).** Direct-to-reverb ratio (+8 dB = 0
//! to -8 dB = 1) at 0.75 weight and predelay (30 ms or more = 0, none = 1)
//! at 0.25: near a source the direct sound is strong and the first
//! reflections come well after it.
//!
//! **Environment, small (0) - vast (1).** RT60 on a log scale (0.25 s = 0 to
//! 3 s = 1) at 0.8 weight and predelay (60 ms = 1) at 0.2.
use super::dynamics::Dynamics;
use super::modulation::Modulation;
use super::noise::NoiseFloor;
use super::room::Room;
use super::saturation::Saturation;
use super::stereo::Stereo;
use super::tone::Tone;

#[derive(Clone, Debug)]
pub struct Axis {
    pub value: f64,
    pub confidence: f64,
    /// What moved it, most first.
    pub basis: Vec<String>,
}

fn clamp01(x: f64) -> f64 {
    if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
fn combine(parts: &[(f64, String)]) -> (f64, Vec<String>) {
    let value = 1.0
        - parts
            .iter()
            .map(|(s, _)| 1.0 - clamp01(*s))
            .product::<f64>();
    let mut sorted: Vec<&(f64, String)> = parts.iter().filter(|(s, _)| *s > 0.02).collect();
    sorted.sort_by(|a, b| b.0.total_cmp(&a.0));
    (value, sorted.iter().map(|(_, b)| b.clone()).collect())
}

pub struct AttitudeInputs<'a> {
    pub noise: &'a NoiseFloor,
    pub tone: &'a Tone,
    pub dynamics: &'a Dynamics,
    pub saturation: &'a Saturation,
    pub modulation: &'a Modulation,
    pub stereo: &'a Stereo,
    /// The source decays (plucked, struck) rather than sustains.
    pub decaying: bool,
    pub seconds: f64,
}

pub fn clean_worn(a: &AttitudeInputs) -> Axis {
    let mut parts = Vec::new();
    // Only a noise floor measured on true quiet counts (not a note's tail).
    if a.noise.measured && a.noise.clean {
        if a.noise.hiss.present {
            parts.push((
                (a.noise.hiss.level_db + 85.0) / 30.0,
                format!("hiss at {:.0} dBFS", a.noise.hiss.level_db),
            ));
        }
        if let Some(h) = &a.noise.hum {
            parts.push((
                (h.level_db + 85.0) / 35.0,
                format!("{:.0} Hz hum at {:.0} dBFS", h.mains_hz, h.level_db),
            ));
        }
    }
    if a.noise.crackle.present {
        parts.push((
            0.4 + a.noise.crackle.per_second / 10.0,
            format!("crackle ({:.1} per second)", a.noise.crackle.per_second),
        ));
    }
    if let Some(h) = a.tone.high_3db {
        // An edge only the music shows may be the instrument's own
        // darkness; the hiss sharing it makes it the chain's.
        let w = if a.tone.edge_in_noise { 1.0 } else { 0.15 };
        parts.push((
            w * clamp01((16000.0 / h).log2() / 2.0),
            format!("top rolls off from {:.1} kHz", h / 1000.0),
        ));
    }
    // Each reading moves the axis by its strength times its confidence: a
    // weak reading moves it little.
    if let Some(w) = &a.modulation.wow {
        parts.push((
            w.depth_cents / 12.0 * w.confidence,
            format!("wow {:.1} Hz, ±{:.1} cents", w.rate_hz, w.depth_cents),
        ));
    }
    if let Some(f) = &a.modulation.flutter {
        parts.push((
            f.depth_cents / 4.0 * f.confidence,
            format!("flutter {:.1} Hz, ±{:.1} cents", f.rate_hz, f.depth_cents),
        ));
    }
    if a.saturation.verdict == "detected" {
        if let Some(t) = a.saturation.thd_db {
            parts.push((
                (t + 40.0) / 30.0 * a.saturation.confidence,
                format!("saturation (THD {t:.0} dB)"),
            ));
        }
    }
    let (value, basis) = combine(&parts);
    let confidence = 0.4 * a.noise.confidence
        + 0.25 * a.tone.confidence
        + 0.2 * a.modulation.confidence
        + 0.15 * a.saturation.confidence;
    Axis {
        value,
        confidence: confidence.min(0.95),
        basis,
    }
}

pub fn gentle_pushed(a: &AttitudeInputs) -> Axis {
    let mut parts = Vec::new();
    let c = &a.dynamics.compression;
    if c.verdict == "detected" {
        if let Some(r) = c.ratio {
            parts.push((
                r.max(1.0).ln() / 10f64.ln() * c.confidence,
                format!("compressed about {r:.1}:1"),
            ));
        }
    }
    if a.decaying && a.dynamics.crest_db.is_finite() {
        parts.push((
            0.6 * (18.0 - a.dynamics.crest_db) / 10.0,
            format!("crest factor {:.1} dB", a.dynamics.crest_db),
        ));
    }
    if a.saturation.verdict == "detected" {
        if let Some(g) = a.saturation.drive {
            parts.push((
                g / 3.0 * a.saturation.confidence,
                format!("saturation drive {g:.1}"),
            ));
        }
    }
    if let Some(l) = a.dynamics.loudness_range {
        if l < 4.0 && a.seconds >= 10.0 {
            parts.push((0.3, format!("loudness range {l:.1} LU")));
        }
    }
    let (value, basis) = combine(&parts);
    let confidence = 0.5 * a.dynamics.compression.confidence
        + 0.3 * a.dynamics.confidence
        + 0.2 * a.saturation.confidence;
    Axis {
        value,
        confidence: confidence.min(0.95),
        basis,
    }
}

pub fn attitude_words(a: &AttitudeInputs, worn: &Axis, pushed: &Axis) -> Vec<&'static str> {
    let mut w = Vec::new();
    let t = a.tone.tilt_db_per_octave;
    if t.is_finite() {
        if t <= -7.0 {
            w.push("dark");
        } else if t <= -5.0 {
            w.push("warm");
        } else if t >= -2.5 && a.tone.high_3db.is_none_or(|h| h > 8000.0) {
            w.push("bright");
        }
    }
    // Band-limit words only when the hiss shares the edge (the chain's,
    // not the instrument's own darkness).
    match a.tone.high_3db {
        Some(h) if h < 5000.0 && a.tone.edge_in_noise => w.push("lo-fi"),
        Some(h) if h < 10000.0 && a.tone.edge_in_noise => w.push("soft top"),
        None if t.is_finite() && t >= -4.0 && !a.tone.limited_by_rate => w.push("airy"),
        _ => {}
    }
    if a.tone.low_3db.is_some_and(|l| l > 200.0) {
        w.push("thin");
    }
    if a.tone.resonances.iter().any(|r| r.kind == "head_bump") {
        w.push("round");
    }
    if a.noise.clean && a.noise.hiss.present && a.noise.hiss.level_db > -65.0 {
        w.push("hissy");
    }
    if a.noise.clean && a.noise.hum.is_some() {
        w.push("humming");
    }
    if a.noise.crackle.present {
        w.push("dusty");
    }
    if a.modulation
        .wow
        .as_ref()
        .is_some_and(|m| m.depth_cents >= 3.0)
    {
        w.push("wobbly");
    }
    if a.modulation
        .flutter
        .as_ref()
        .is_some_and(|m| m.depth_cents >= 1.0)
    {
        w.push("fluttery");
    }
    if a.saturation.verdict == "detected" {
        w.push(match a.saturation.character {
            Some("odd") => "gritty",
            Some("even") => "tube-warm",
            _ => "driven",
        });
    }
    match (a.dynamics.compression.verdict, a.dynamics.compression.ratio) {
        ("detected", Some(r)) if r >= 4.0 => w.push("squashed"),
        ("detected", _) => w.push("glued"),
        ("none", _) if a.decaying && a.dynamics.crest_db > 15.0 => w.push("open"),
        _ => {}
    }
    if !a.stereo.is_stereo {
        w.push("mono");
    } else if a.stereo.width > 0.7 {
        w.push("wide");
    } else if a.stereo.width < 0.2 {
        w.push("narrow");
    }
    if worn.value <= 0.2 && worn.confidence >= 0.3 {
        w.insert(0, "clean");
    } else if worn.value >= 0.6 {
        w.insert(0, "worn");
    }
    if pushed.value >= 0.6 {
        w.push("pushed");
    }
    w.dedup();
    w
}

fn grade(v: f64, words: [&'static str; 4]) -> &'static str {
    words[((v * 4.0).floor() as usize).min(3)]
}

pub fn attitude_description(a: &AttitudeInputs, worn: &Axis, pushed: &Axis) -> String {
    let wear = grade(worn.value, ["Clean", "Slightly worn", "Worn", "Very worn"]);
    let push = grade(
        pushed.value,
        ["gentle", "lightly pushed", "pushed", "pushed hard"],
    );
    let mut details: Vec<String> = worn
        .basis
        .iter()
        .chain(&pushed.basis)
        .take(3)
        .cloned()
        .collect();
    if details.is_empty() {
        let t = a.tone.tilt_db_per_octave;
        if t.is_finite() {
            details.push(format!("a tilt of {t:.1} dB per octave"));
        }
    }
    if details.is_empty() {
        format!("{wear} and {push}.")
    } else {
        format!("{wear} and {push}: {}.", details.join(", "))
    }
}

pub fn close_far(room: &Room) -> Axis {
    if room.rt60_upper_bound {
        return Axis {
            value: 0.5,
            confidence: 0.0,
            basis: vec!["the room's decay is not measured".into()],
        };
    }
    let mut basis = Vec::new();
    let (mut value, mut weight) = (0.0, 0.0);
    if let Some(d) = room.drr_db {
        value += 0.75 * clamp01((8.0 - d) / 16.0);
        weight += 0.75;
        basis.push(format!("direct-to-reverb {d:+.1} dB"));
    }
    if let Some(p) = room.predelay {
        value += 0.25 * clamp01((0.03 - p) / 0.03);
        weight += 0.25;
        basis.push(format!("first reflections after {:.0} ms", p * 1000.0));
    }
    if weight == 0.0 {
        return Axis {
            value: 0.5,
            confidence: 0.0,
            basis: vec!["no release to measure distance from".into()],
        };
    }
    Axis {
        value: value / weight,
        confidence: room.confidence * weight,
        basis,
    }
}

pub fn small_vast(room: &Room) -> Axis {
    let Some(rt) = room.rt60 else {
        return Axis {
            value: 0.5,
            confidence: 0.0,
            basis: vec!["no decay measured".into()],
        };
    };
    let mut value = 0.8 * clamp01((rt / 0.25).ln() / (3.0f64 / 0.25).ln());
    let mut weight = 0.8;
    let mut basis = vec![format!(
        "RT60 {rt:.2} s{}",
        if room.rt60_upper_bound {
            " (upper bound)"
        } else {
            ""
        }
    )];
    if let Some(p) = room.predelay {
        value += 0.2 * clamp01(p / 0.06);
        weight += 0.2;
        basis.push(format!("predelay {:.0} ms", p * 1000.0));
    }
    let conf = if room.rt60_upper_bound {
        0.2
    } else {
        room.confidence
    };
    Axis {
        value: value / weight,
        confidence: conf,
        basis,
    }
}

fn band_ratio(room: &Room, num: &[usize], den: &[usize]) -> Option<f64> {
    let get = |bs: &[usize]| -> Option<f64> {
        let v: Vec<f64> = bs.iter().filter_map(|&b| room.bands[b].rt60).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    Some(get(num)? / get(den)?)
}

pub fn environment_words(room: &Room, far: &Axis, vast: &Axis) -> Vec<&'static str> {
    let mut w = Vec::new();
    let Some(rt) = room.rt60 else {
        return vec!["unknown room"];
    };
    if room.rt60_upper_bound {
        return vec!["unmeasured"];
    }
    if rt < 0.3 && !room.rt60_upper_bound {
        w.push("dry");
    }
    if far.confidence > 0.0 {
        w.push(grade(far.value, ["close", "near", "set back", "distant"]));
    }
    w.push(grade(
        vast.value,
        ["small", "medium-sized", "large", "vast"],
    ));
    if let Some(br) = band_ratio(room, &[0, 1], &[2, 3]) {
        if br > 1.25 {
            w.push("boomy");
        } else if br < 0.85 {
            w.push("tight");
        }
    }
    if let Some(tr) = band_ratio(room, &[4, 5], &[2, 3]) {
        if tr < 0.65 {
            w.push("soft");
        } else if tr <= 0.85 && (0.3..=1.2).contains(&rt) {
            w.push("wooden");
        } else if tr > 0.9 {
            w.push(if rt >= 1.2 { "airy" } else { "hard" });
        }
    }
    if room.rt60_upper_bound {
        w.push("unmeasured");
    }
    w
}

pub fn environment_description(room: &Room, far: &Axis, vast: &Axis, words: &[&str]) -> String {
    let Some(rt) = room.rt60 else {
        return "The room could not be heard: no note rings out into silence.".into();
    };
    if room.rt60_upper_bound {
        return format!(
            "The room is not measured: no note stops sharply, so it rings at most {rt:.1} s."
        );
    }
    let size = grade(vast.value, ["small", "medium-sized", "large", "very large"]);
    let kind = if rt < 0.3 {
        "dry space"
    } else if rt < 1.0 {
        "room"
    } else if rt < 2.0 {
        "hall"
    } else {
        "space"
    };
    let material = ["wooden", "hard", "soft", "boomy", "airy"]
        .iter()
        .find(|m| words.contains(m))
        .map(|m| format!(", {m}"))
        .unwrap_or_default();
    let distance = if far.confidence > 0.0 {
        format!(
            ", {}",
            grade(far.value, ["close", "fairly close", "set back", "far away"])
        )
    } else {
        String::new()
    };
    let article = if size.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "An"
    } else {
        "A"
    };
    let bound = if room.rt60_upper_bound {
        "at most "
    } else {
        "about "
    };
    format!("{article} {size}{material} {kind}{distance}, with {bound}{rt:.1} s of decay.")
}
