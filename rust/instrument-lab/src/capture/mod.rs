//! Capture analysis: measure a recording so that it can be copied into a
//! playable instrument and a character chain.
//!
//! [`analyze`] reads a recording (any rate, mono or stereo) and returns a
//! [`CaptureReport`] in three fields, the shared language between the user,
//! Claude and the app:
//!
//! - **instrument**, what it is: notes, pitches, polyphony, velocity, the
//!   source's timbre (partials, inharmonicity, decay), vibrato, and sample
//!   regions for a sampled instrument.
//! - **attitude**, how it is treated: tone and tilt, bandwidth, resonances,
//!   dynamics and compression, saturation, wow and flutter, the noise floor
//!   (hiss, hum, crackle) and stereo width.
//! - **environment**, where it lives: the room's RT60 per octave band, EDT,
//!   predelay, direct-to-reverb ratio, a distance estimate and an impulse
//!   response specification ([`room::synthesize`]).
//!
//! Each field has a confidence, its own `could_not_measure` list, positions
//! on two conceptual axes (attitude: clean-worn and gentle-pushed;
//! environment: close-far and small-vast), plain `words` and a one-sentence
//! `description` derived from the measurements by the rules in [`vibe`].
//! The report ends with guidance for a better capture.
//!
//! Analysis runs on a 48 kHz copy (windowed-sinc resampled), so results do
//! not depend on the file's rate; sample regions are cut from the original.
//! Everything is a pure function of the samples. At most the first
//! [`MAX_SECONDS`] are analyzed.
pub mod dsp;
pub mod dynamics;
pub mod fit;
pub mod modulation;
pub mod noise;
pub mod notes;
pub mod onsets;
pub mod pitch;
pub mod room;
pub mod saturation;
pub mod stereo;
pub mod tone;
pub mod vibe;

use crate::Audio;
use dsp::{note_name, resample};
use serde_json::{json, Value};

/// The analysis rate.
pub const RATE: f64 = 48000.0;
/// Longest stretch analyzed (seconds).
pub const MAX_SECONDS: f64 = 180.0;

#[derive(Clone, Debug)]
pub struct Options {
    /// Fundamental search range (Hz).
    pub min_hz: f64,
    pub max_hz: f64,
    /// Seed of the impulse response's noise.
    pub ir_seed: u64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            min_hz: 40.0,
            max_hz: 2000.0,
            ir_seed: 0x5EED_1A11,
        }
    }
}

/// Something the analysis could not measure, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub what: String,
    pub why: String,
}
impl Issue {
    pub fn new(what: impl Into<String>, why: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            why: why.into(),
        }
    }
}

/// The recording at the analysis rate.
pub struct Signal {
    pub rate: f64,
    pub left: Vec<f64>,
    pub right: Vec<f64>,
    pub mono: Vec<f64>,
    pub stereo: bool,
    /// The original recording's rate and mono mix (for loops).
    pub source_rate: f64,
    pub source_mono: Vec<f64>,
    /// The highest frequency the original can hold (Hz).
    pub nyquist: f64,
}
impl Signal {
    pub fn new(audio: &Audio) -> Self {
        let source_rate = f64::from(audio.rate);
        let max = (MAX_SECONDS * source_rate) as usize;
        let n = audio.left.len().min(max);
        let l: Vec<f64> = audio.left[..n].iter().map(|v| f64::from(*v)).collect();
        let r: Vec<f64> = audio.right[..n].iter().map(|v| f64::from(*v)).collect();
        let stereo = l != r;
        let source_mono: Vec<f64> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
        let left = resample(&l, source_rate, RATE);
        let right = if stereo {
            resample(&r, source_rate, RATE)
        } else {
            left.clone()
        };
        let mono = left
            .iter()
            .zip(&right)
            .map(|(a, b)| 0.5 * (a + b))
            .collect();
        Self {
            rate: RATE,
            left,
            right,
            mono,
            stereo,
            source_rate,
            source_mono,
            nyquist: (source_rate / 2.0).min(RATE / 2.0),
        }
    }
    pub fn seconds(&self) -> f64 {
        self.mono.len() as f64 / self.rate
    }
    /// Mean-square over both channels, one value per `hop` seconds over a
    /// centred `window` (seconds).
    pub fn power_envelope(&self, hop: f64, window: f64) -> Vec<f64> {
        let mut prefix = Vec::with_capacity(self.mono.len() + 1);
        prefix.push(0.0);
        for (a, b) in self.left.iter().zip(&self.right) {
            prefix.push(prefix.last().unwrap() + 0.5 * (a * a + b * b));
        }
        let h = (hop * self.rate).round() as usize;
        let w = ((window * self.rate).round() as usize).max(1);
        let n = self.mono.len() / h.max(1);
        (0..n)
            .map(|i| {
                let c = i * h;
                let a = c.saturating_sub(w / 2);
                let b = (c + w - w / 2).min(self.mono.len());
                (prefix[b] - prefix[a]) / (b - a).max(1) as f64
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Source {
    pub rate: u32,
    pub stereo: bool,
    pub seconds: f64,
    pub analyzed_seconds: f64,
    pub peak_db: f64,
    pub clipped_samples: usize,
}

#[derive(Clone, Debug)]
pub struct Instrument {
    pub notes: Vec<notes::Note>,
    /// The recording as a whole: "single_notes", "monophonic_voice",
    /// "chords", "strum", "mixed" or "none".
    pub kind: &'static str,
    pub vibrato: Option<modulation::Mod>,
    pub description: String,
    pub confidence: f64,
    pub could_not_measure: Vec<Issue>,
}
#[derive(Clone, Debug)]
pub struct Attitude {
    pub tone: tone::Tone,
    pub dynamics: dynamics::Dynamics,
    pub saturation: saturation::Saturation,
    pub modulation: modulation::Modulation,
    pub noise_floor: noise::NoiseFloor,
    pub stereo: stereo::Stereo,
    pub clean_worn: vibe::Axis,
    pub gentle_pushed: vibe::Axis,
    pub words: Vec<&'static str>,
    pub description: String,
    pub confidence: f64,
    pub could_not_measure: Vec<Issue>,
}
#[derive(Clone, Debug)]
pub struct Environment {
    pub room: room::Room,
    /// "close", "middle", "far" or "unknown".
    pub distance: &'static str,
    pub close_far: vibe::Axis,
    pub small_vast: vibe::Axis,
    pub impulse_response: Option<room::IrSpec>,
    pub words: Vec<&'static str>,
    pub description: String,
    pub confidence: f64,
    pub could_not_measure: Vec<Issue>,
}
#[derive(Clone, Debug)]
pub struct CaptureReport {
    pub source: Source,
    pub instrument: Instrument,
    pub attitude: Attitude,
    pub environment: Environment,
    pub guidance: Vec<String>,
}

/// Analyze a recording.
pub fn analyze(audio: &Audio, options: &Options) -> CaptureReport {
    let sig = Signal::new(audio);
    let peak = audio
        .left
        .iter()
        .chain(&audio.right)
        .fold(0.0f32, |m, v| m.max(v.abs()));
    let clipped = audio
        .left
        .iter()
        .chain(&audio.right)
        .filter(|v| v.abs() >= 0.999)
        .count();
    let source = Source {
        rate: audio.rate,
        stereo: sig.stereo,
        seconds: audio.seconds(),
        analyzed_seconds: sig.seconds(),
        peak_db: 20.0 * f64::from(peak).max(1e-15).log10(),
        clipped_samples: clipped,
    };
    let mut noise_floor = noise::measure(&sig);
    let noise_db = if noise_floor.measured {
        noise_floor.level_db
    } else {
        f64::NEG_INFINITY
    };
    let found = onsets::detect(&sig, noise_db);
    noise_floor.crackle = noise::crackle(&sig, &found.events);
    // A noise floor measured on a tail is no place to end a sample.
    let clean_noise_db = if noise_floor.clean {
        noise_db
    } else {
        f64::NEG_INFINITY
    };
    let notes = notes::analyze(&sig, &found.events, clean_noise_db, options);
    let room = room::analyze(&sig, &found.events, &noise_floor.quiet);
    // Every partial the notes play (measured, and the first eight
    // harmonics of every pitch found), so the tone's resonances are not
    // the notes' own partials, and the lowest fundamental, under which the
    // music has nothing to show a low cut with.
    let partial_hz: Vec<f64> = notes
        .iter()
        .flat_map(|n| {
            let measured = n
                .timbre
                .iter()
                .flat_map(|t| t.partials.iter().map(|p| p.hz));
            let pitches = n
                .pitch
                .iter()
                .map(|p| p.hz)
                .chain(n.pitches.iter().copied());
            measured
                .chain(pitches.flat_map(|f| (1..=8).map(move |k| f * k as f64)))
                .collect::<Vec<_>>()
        })
        .collect();
    let lowest_hz = notes
        .iter()
        .flat_map(|n| {
            n.pitch
                .iter()
                .map(|p| p.hz)
                .chain(n.pitches.iter().copied())
        })
        .fold(f64::INFINITY, f64::min);
    let tone = tone::analyze(&sig, &noise_floor, &partial_hz, lowest_hz);
    let dynamics = dynamics::analyze(&sig, &notes, noise_db, &room.release_times);
    let saturation = saturation::analyze(&sig, &notes, &room.release_times);
    let modulation = modulation::analyze(&sig, &notes, &room.release_times, &noise_floor.psd);
    let stereo = stereo::analyze(&sig, noise_db);
    let mut notes = notes;
    // Tape wow and flutter bend every pitch read over a stretch shorter than
    // their cycle: take their Blackman-Harris-weighted mean back out.
    for n in notes.iter_mut() {
        let (Some((a, b)), Some(p)) = (n.pitch_window, n.pitch.as_mut()) else {
            continue;
        };
        let k = 200;
        let (mut num, mut den) = (0.0, 0.0);
        for i in 0..k {
            let x = i as f64 / (k - 1) as f64;
            let ph = 2.0 * std::f64::consts::PI * x;
            let w = 0.35875 - 0.48829 * ph.cos() + 0.14128 * (2.0 * ph).cos()
                - 0.01168 * (3.0 * ph).cos();
            let t = a + x * (b - a);
            let m = modulation.wow.as_ref().map_or(0.0, |m| m.at(t))
                + modulation.flutter.as_ref().map_or(0.0, |m| m.at(t));
            num += w * m;
            den += w;
        }
        let shift = num / den;
        *p = notes::Pitch::from_hz(
            p.hz * 2f64.powf(-shift / 1200.0),
            p.confidence,
            p.spread_cents,
        );
        if let Some(r) = n.region.as_mut() {
            r.root_key = p.key;
            r.cents = p.cents;
        }
    }
    for n in notes.iter_mut() {
        if modulation.vibrato_notes.contains(&n.index) && n.polyphony == notes::Polyphony::Single {
            n.polyphony = notes::Polyphony::MonophonicVoice;
        }
    }

    // Instrument.
    let mut inst_issues = Vec::new();
    let singles = notes.iter().filter(|n| n.polyphony.monophonic()).count();
    let voices = notes
        .iter()
        .filter(|n| n.polyphony == notes::Polyphony::MonophonicVoice)
        .count();
    let poly = notes
        .iter()
        .filter(|n| {
            matches!(
                n.polyphony,
                notes::Polyphony::Chord | notes::Polyphony::Strum
            )
        })
        .count();
    let strums = notes
        .iter()
        .filter(|n| n.polyphony == notes::Polyphony::Strum)
        .count();
    let kind = if notes.is_empty() {
        "none"
    } else if voices * 2 > notes.len() {
        "monophonic_voice"
    } else if singles * 2 > notes.len() && poly == 0 {
        "single_notes"
    } else if strums * 2 >= poly && poly * 2 > notes.len() {
        "strum"
    } else if poly * 2 > notes.len() {
        "chords"
    } else {
        "mixed"
    };
    let samples = notes.iter().filter(|n| n.region.is_some()).count();
    if notes.is_empty() {
        inst_issues.push(Issue::new("instrument.notes", "no note onsets were found"));
    } else if samples == 0 {
        inst_issues.push(Issue::new(
            "instrument.samples",
            if poly > 0 {
                "the notes overlap (chords or strums), so there are no clean samples"
            } else {
                "no note has a clear enough pitch for a sample"
            },
        ));
    }
    let mut keys: Vec<i32> = notes
        .iter()
        .filter(|n| n.region.is_some())
        .filter_map(|n| n.pitch.as_ref().map(|p| p.key))
        .collect();
    keys.sort();
    let decays: Vec<f64> = notes
        .iter()
        .filter_map(|n| n.timbre.as_ref()?.t60)
        .collect();
    let sustained = notes
        .iter()
        .filter(|n| n.timbre.as_ref().is_some_and(|t| t.decay_db_per_s > -6.0))
        .count();
    let decaying = sustained * 2 < notes.len().max(1);
    let instrument_description = {
        let what = match kind {
            "single_notes" => "single notes",
            "monophonic_voice" => "a sung or held monophonic line",
            "strum" => "strummed chords",
            "chords" => "chords",
            "mixed" => "a mix of single notes and chords",
            _ => "no clear notes",
        };
        let range = match (keys.first(), keys.last()) {
            (Some(a), Some(b)) if a != b => format!(" from {} to {}", note_name(*a), note_name(*b)),
            (Some(a), _) => format!(" on {}", note_name(*a)),
            _ => String::new(),
        };
        let life = if !decaying {
            ", sustained".to_string()
        } else if !decays.is_empty() {
            format!(", dying away in about {:.1} s", dsp::median(&decays))
        } else {
            String::new()
        };
        let vib = modulation
            .vibrato
            .as_ref()
            .map(|v| {
                format!(
                    ", with vibrato ({:.1} Hz, ±{:.0} cents)",
                    v.rate_hz, v.depth_cents
                )
            })
            .unwrap_or_default();
        let count = notes.len();
        format!(
            "{count} {} of {what}{range}{life}{vib}.",
            if count == 1 { "event" } else { "events" }
        )
    };
    let inst_conf = if notes.is_empty() {
        0.0
    } else {
        let p: Vec<f64> = notes
            .iter()
            .filter_map(|n| n.pitch.as_ref().map(|p| p.confidence))
            .collect();
        (if p.is_empty() { 0.2 } else { dsp::mean(&p) }).clamp(0.0, 0.95)
    };

    // Attitude.
    let inputs = vibe::AttitudeInputs {
        noise: &noise_floor,
        tone: &tone,
        dynamics: &dynamics,
        saturation: &saturation,
        modulation: &modulation,
        stereo: &stereo,
        decaying,
        seconds: sig.seconds(),
    };
    let worn = vibe::clean_worn(&inputs);
    let pushed = vibe::gentle_pushed(&inputs);
    let words = vibe::attitude_words(&inputs, &worn, &pushed);
    let att_description = vibe::attitude_description(&inputs, &worn, &pushed);
    let mut att_issues: Vec<Issue> = Vec::new();
    for list in [
        &noise_floor.issues,
        &tone.issues,
        &dynamics.issues,
        &saturation.issues,
        &modulation.issues,
    ] {
        for i in list.iter() {
            let what = if i.what.starts_with("attitude.") {
                i.what.clone()
            } else {
                format!("attitude.{}", i.what)
            };
            att_issues.push(Issue::new(what, i.why.clone()));
        }
    }
    let att_conf = 0.25 * noise_floor.confidence
        + 0.2 * tone.confidence
        + 0.2 * dynamics.confidence
        + 0.1 * saturation.confidence
        + 0.15 * modulation.confidence
        + 0.1 * stereo.confidence;

    // Environment.
    let far = vibe::close_far(&room);
    let vast = vibe::small_vast(&room);
    let env_words = vibe::environment_words(&room, &far, &vast);
    let env_description = vibe::environment_description(&room, &far, &vast, &env_words);
    let distance = if far.confidence <= 0.0 || room.rt60_upper_bound {
        "unknown"
    } else if far.value < 0.33 {
        "close"
    } else if far.value < 0.66 {
        "middle"
    } else {
        "far"
    };
    let impulse_response = ir_spec(&room, &sig, options);
    let mut env_issues = room.issues.clone();
    if impulse_response.is_none() {
        env_issues.push(Issue::new(
            "environment.impulse_response",
            "no decay was measured, so no impulse response",
        ));
    } else if room.rt60_upper_bound {
        env_issues.push(Issue::new(
            "environment.impulse_response",
            "the impulse response is built from upper bounds: it may ring longer than the real room",
        ));
    }

    // Guidance.
    let mut guidance = Vec::new();
    if samples == 0 {
        guidance.push(
            "Play single notes low, middle and high, and let each ring until it fades.".to_string(),
        );
    } else if keys.len() < 3 || keys.last().unwrap_or(&0) - keys.first().unwrap_or(&0) < 12 {
        guidance.push("Add single notes across the range (low, middle and high) so every key has a sample close by.".to_string());
    }
    if room.releases == 0 {
        guidance.push("Stop a note sharply (mute the strings or lift the key) and leave a second of silence: the room is measured from what rings after.".to_string());
    }
    if !noise_floor.measured || !noise_floor.clean {
        guidance.push(
            "Leave two seconds of silence before you play: the noise floor is measured there."
                .to_string(),
        );
    }
    if noise_floor.digital_silence_seconds > 0.5 {
        guidance.push("Part of the recording is digital silence (a noise gate?): record without a gate to keep the room tail and the noise.".to_string());
    }
    if clipped > 0 {
        guidance.push(format!("Turn the input down: {clipped} samples clip."));
    }
    if modulation.notes_used == 0 {
        guidance.push(
            "Hold one note for three seconds or more to measure wow and flutter.".to_string(),
        );
    }
    let levels: Vec<f64> = notes
        .iter()
        .filter(|n| n.region.is_some())
        .map(|n| n.event.peak_db)
        .collect();
    if levels.len() >= 2 {
        let span = levels.iter().copied().fold(f64::MIN, f64::max)
            - levels.iter().copied().fold(f64::MAX, f64::min);
        if span < 10.0 {
            guidance.push("Play some notes soft and some hard, so the velocity layers come from the real instrument.".to_string());
        }
    }

    CaptureReport {
        source,
        instrument: Instrument {
            notes,
            kind,
            vibrato: modulation.vibrato.clone(),
            description: instrument_description,
            confidence: inst_conf,
            could_not_measure: inst_issues,
        },
        attitude: Attitude {
            tone,
            dynamics,
            saturation,
            modulation,
            noise_floor,
            stereo,
            clean_worn: worn,
            gentle_pushed: pushed,
            words,
            description: att_description,
            confidence: att_conf,
            could_not_measure: att_issues,
        },
        environment: Environment {
            confidence: room.confidence,
            room,
            distance,
            close_far: far,
            small_vast: vast,
            impulse_response,
            words: env_words,
            description: env_description,
            could_not_measure: env_issues,
        },
        guidance,
    }
}

fn ir_spec(room: &room::Room, sig: &Signal, options: &Options) -> Option<room::IrSpec> {
    let rts: [Option<f64>; 7] = std::array::from_fn(|b| room.bands[b].rt60);
    let rt60 = room::fill_bands(&rts)?;
    // The tail's level per band: a diffuse field with an even initial
    // spectrum holds energy in proportion to each band's RT60, so the
    // DRR measured over 1.4-11.3 kHz sets every band's.
    let drr = room.drr_db.unwrap_or(0.0);
    let weights = [1.0, 2.0, 4.0];
    let mean_rt = (4..=6).map(|b| weights[b - 4] * rt60[b]).sum::<f64>() / 7.0;
    let drr_db: [f64; 7] = std::array::from_fn(|b| drr - 10.0 * (rt60[b] / mean_rt).log10());
    Some(room::IrSpec {
        rt60,
        drr_db,
        predelay: room.predelay.unwrap_or(0.01),
        stereo_correlation: sig
            .stereo
            .then(|| room.tail_correlation.unwrap_or(0.2).clamp(0.0, 0.95)),
        seed: options.ir_seed,
    })
}

/// A note's sample cut from the original recording, with its fades: one
/// channel for a mono source, two for stereo.
pub fn slice_sample(audio: &Audio, region: &notes::Region, stereo: bool) -> Vec<Vec<f32>> {
    let rate = f64::from(audio.rate);
    let a = ((region.start * rate) as usize).min(audio.left.len());
    let b = ((region.end * rate) as usize).min(audio.left.len()).max(a);
    let fi = (region.fade_in * rate) as usize;
    let fo = (region.fade_out * rate) as usize;
    let len = b - a;
    let gain = |i: usize| -> f32 {
        let mut g = 1.0;
        if i < fi {
            g *= 0.5 - 0.5 * (std::f64::consts::PI * i as f64 / fi as f64).cos();
        }
        if i + fo >= len && fo > 0 {
            let j = len - i;
            g *= 0.5 - 0.5 * (std::f64::consts::PI * j as f64 / fo as f64).cos();
        }
        g as f32
    };
    let cut = |x: &[f32]| (a..b).map(|i| x[i] * gain(i - a)).collect::<Vec<f32>>();
    if stereo {
        vec![cut(&audio.left), cut(&audio.right)]
    } else {
        vec![cut(&audio.left)]
    }
}

/// The estimated room response at `rate` (one channel for a mono source,
/// two for stereo): the reverberation alone, scaled against a unit direct
/// sound it does not include (see [`room::synthesize`]).
pub fn impulse_response(spec: &room::IrSpec, rate: u32) -> Vec<Vec<f32>> {
    // Neighbouring bands share their crossovers, so a band's measured decay
    // leans toward its neighbours': three corrections of the per-band RT60
    // make the room measure as specified, measured as ISO 3382 measures a
    // room, on its full response (the unit direct sound the dry path
    // supplies, then this reverberation).
    let mut tuned = spec.clone();
    for _ in 0..3 {
        let (l, r) = room::synthesize(&tuned, f64::from(rate));
        let (l, r) = room::with_direct(&l, &r);
        for (b, (_, t30, _)) in room::impulse_decays(&l, &r, f64::from(rate))
            .iter()
            .enumerate()
        {
            if t30.is_finite() && *t30 > 0.0 {
                tuned.rt60[b] = (tuned.rt60[b] * spec.rt60[b] / t30)
                    .clamp(0.5 * spec.rt60[b], 2.0 * spec.rt60[b]);
            }
        }
    }
    let (l, r) = room::synthesize(&tuned, f64::from(rate));
    let f = |x: &[f64]| x.iter().map(|v| *v as f32).collect::<Vec<f32>>();
    if spec.stereo_correlation.is_some() {
        vec![f(&l), f(&r)]
    } else {
        vec![f(&l)]
    }
}

// ----------------------------------------------------------------- JSON

fn num(x: f64, digits: i32) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    let s = 10f64.powi(digits);
    json!((x * s).round() / s)
}
fn opt(x: Option<f64>, digits: i32) -> Value {
    x.map_or(Value::Null, |x| num(x, digits))
}
fn issues(list: &[Issue]) -> Value {
    json!(list
        .iter()
        .map(|i| json!({"what": i.what, "why": i.why}))
        .collect::<Vec<_>>())
}
fn axis(a: &vibe::Axis) -> Value {
    json!({"value": num(a.value, 2), "confidence": num(a.confidence, 2), "basis": a.basis})
}
fn modulation_json(m: &Option<modulation::Mod>) -> Value {
    m.as_ref().map_or(Value::Null, |m| {
        json!({"rate_hz": num(m.rate_hz, 2), "depth_cents": num(m.depth_cents, 2), "confidence": num(m.confidence, 2)})
    })
}

impl CaptureReport {
    pub fn to_json(&self) -> Value {
        let s = &self.source;
        let i = &self.instrument;
        let a = &self.attitude;
        let e = &self.environment;
        let notes: Vec<Value> = i
            .notes
            .iter()
            .map(|n| {
                json!({
                    "index": n.index,
                    "onset_s": num(n.event.onset, 4),
                    "end_s": num(n.end, 3),
                    "attack_ms": num(n.event.attack * 1000.0, 1),
                    "attacks": n.event.attacks.len(),
                    "peak_dbfs": num(n.event.peak_db, 1),
                    "velocity": num(n.velocity, 2),
                    "polyphony": n.polyphony.name(),
                    "pitch": n.pitch.as_ref().map_or(Value::Null, |p| json!({
                        "hz": num(p.hz, 3), "key": p.key, "name": note_name(p.key),
                        "cents": num(p.cents, 1), "confidence": num(p.confidence, 2),
                        "spread_cents": num(p.spread_cents, 1),
                    })),
                    "pitches_hz": n.pitches.iter().map(|h| num(*h, 2)).collect::<Vec<_>>(),
                    "harmonic_share": num(n.explained, 2),
                    "timbre": n.timbre.as_ref().map_or(Value::Null, |t| json!({
                        "partials": t.partials.iter().map(|p| json!({"k": p.k, "hz": num(p.hz, 2), "relative_db": num(p.db, 1)})).collect::<Vec<_>>(),
                        "inharmonicity": num(t.inharmonicity, 6),
                        "attack_centroid_hz": num(t.attack_centroid_hz, 0),
                        "centroid_hz": num(t.centroid_hz, 0),
                        "decay_db_per_s": num(t.decay_db_per_s, 1),
                        "t60_s": opt(t.t60, 2),
                    })),
                    "sample": n.region.as_ref().map_or(Value::Null, |r| json!({
                        "start_s": num(r.start, 4), "end_s": num(r.end, 4),
                        "fade_in_ms": num(r.fade_in * 1000.0, 1), "fade_out_ms": num(r.fade_out * 1000.0, 1),
                        "root_key": r.root_key, "cents": num(r.cents, 1),
                        "ends_in": r.ends_in, "decayed_db": num(r.decayed_db, 1),
                        "bleed_db": opt(r.bleed_db, 1),
                        "loopable": r.loop_points.is_some(),
                        "loop": r.loop_points.as_ref().map_or(Value::Null, |l| json!({
                            "start_s": num(l.start, 5), "end_s": num(l.end, 5),
                            "correlation": num(l.correlation, 4), "crossfade_ms": num(l.crossfade * 1000.0, 0)})),
                        "not_loopable": r.not_loopable,
                    })),
                    "why_no_sample": n.why_no_sample,
                })
            })
            .collect();
        let nf = &a.noise_floor;
        let room = &e.room;
        json!({
            "format": "note-capture-analysis",
            "version": 1,
            "source": {
                "rate": s.rate, "stereo": s.stereo, "seconds": num(s.seconds, 3),
                "analyzed_seconds": num(s.analyzed_seconds, 3), "analysis_rate": RATE,
                "peak_dbfs": num(s.peak_db, 2), "clipped_samples": s.clipped_samples,
            },
            "instrument": {
                "kind": i.kind,
                "description": i.description,
                "confidence": num(i.confidence, 2),
                "vibrato": modulation_json(&i.vibrato),
                "notes": notes,
                "could_not_measure": issues(&i.could_not_measure),
            },
            "attitude": {
                "words": a.words,
                "description": a.description,
                "axes": { "clean_worn": axis(&a.clean_worn), "gentle_pushed": axis(&a.gentle_pushed) },
                "confidence": num(a.confidence, 2),
                "tone": {
                    "ltas": a.tone.ltas.iter().map(|(f, v)| json!([num(*f, 1), num(*v, 1)])).collect::<Vec<_>>(),
                    "tilt_db_per_octave": num(a.tone.tilt_db_per_octave, 2),
                    "centroid_hz": num(a.tone.centroid_hz, 0),
                    "bandwidth": {
                        "low_3db_hz": opt(a.tone.low_3db, 0), "low_12db_hz": opt(a.tone.low_12db, 0),
                        "high_3db_hz": opt(a.tone.high_3db, 0), "high_12db_hz": opt(a.tone.high_12db, 0),
                        "limited_by_sample_rate": a.tone.limited_by_rate,
                        "edge_in_noise_floor": a.tone.edge_in_noise,
                    },
                    "resonances": a.tone.resonances.iter().map(|r| json!({"hz": num(r.hz, 0), "gain_db": num(r.gain_db, 1), "q": num(r.q, 2), "kind": r.kind})).collect::<Vec<_>>(),
                    "confidence": num(a.tone.confidence, 2),
                },
                "dynamics": {
                    "peak_dbfs": num(a.dynamics.peak_db, 2), "rms_dbfs": num(a.dynamics.rms_db, 2),
                    "crest_db": num(a.dynamics.crest_db, 2),
                    "integrated_lufs": opt(a.dynamics.integrated_lufs, 2),
                    "loudness_range_lu": opt(a.dynamics.loudness_range, 2),
                    "compression": {
                        "verdict": a.dynamics.compression.verdict,
                        "threshold_dbfs_at_output": opt(a.dynamics.compression.threshold_db, 1),
                        "ratio": opt(a.dynamics.compression.ratio, 2),
                        "release_ms": opt(a.dynamics.compression.release_ms, 0),
                        "release_range_ms": a.dynamics.compression.release_range_ms.map(|(x, y)| json!([num(x, 0), num(y, 0)])),
                        "decays_used": a.dynamics.compression.decays_used,
                        "evidence": a.dynamics.compression.evidence,
                        "confidence": num(a.dynamics.compression.confidence, 2),
                    },
                    "confidence": num(a.dynamics.confidence, 2),
                },
                "saturation": {
                    "verdict": a.saturation.verdict, "character": a.saturation.character,
                    "thd_db": opt(a.saturation.thd_db, 1), "even_odd_db": opt(a.saturation.even_odd_db, 1),
                    "harmonics_db": opt(a.saturation.harmonics_db, 1),
                    "drive": opt(a.saturation.drive, 2),
                    "slopes": a.saturation.slopes.iter().map(|(k, s)| json!({"k": k, "slope": num(*s, 2)})).collect::<Vec<_>>(),
                    "notes_used": a.saturation.notes_used,
                    "notes_with_evidence": a.saturation.notes_with_evidence,
                    "confidence": num(a.saturation.confidence, 2),
                },
                "wow_flutter": {
                    "wow": modulation_json(&a.modulation.wow),
                    "flutter": modulation_json(&a.modulation.flutter),
                    "wow_limit_cents": num(a.modulation.wow_limit_cents, 2),
                    "flutter_limit_cents": num(a.modulation.flutter_limit_cents, 2),
                    "residual_cents": num(a.modulation.residual_cents, 2),
                    "notes_used": a.modulation.notes_used,
                    "seconds_used": num(a.modulation.seconds_used, 2),
                    "confidence": num(a.modulation.confidence, 2),
                },
                "noise_floor": {
                    "measured": nf.measured, "clean": nf.clean,
                    "level_dbfs": num(nf.level_db, 1), "measured_seconds": num(nf.seconds, 2),
                    "digital_silence_seconds": num(nf.digital_silence_seconds, 2),
                    "bands": nf.bands.iter().map(|(f, v)| json!([num(*f, 1), num(*v, 1)])).collect::<Vec<_>>(),
                    "hiss": {"present": nf.hiss.present, "level_dbfs": num(nf.hiss.level_db, 1),
                             "psd_tilt_db_per_octave": num(nf.hiss.tilt_db_per_octave, 2), "color": nf.hiss.color},
                    "hum": nf.hum.as_ref().map_or(Value::Null, |h| json!({
                        "mains_hz": h.mains_hz, "fundamental_hz": num(h.fundamental_hz, 2), "level_dbfs": num(h.level_db, 1),
                        "harmonics": h.harmonics.iter().map(|(k, f, v)| json!({"k": k, "hz": num(*f, 2), "level_dbfs": num(*v, 1)})).collect::<Vec<_>>()})),
                    "crackle": {"present": nf.crackle.present, "count": nf.crackle.count,
                                "per_second": num(nf.crackle.per_second, 2), "level_dbfs": num(nf.crackle.level_db, 1)},
                    "confidence": num(nf.confidence, 2),
                },
                "stereo": {
                    "is_stereo": a.stereo.is_stereo, "correlation": num(a.stereo.correlation, 3),
                    "width": num(a.stereo.width, 3), "side_to_mid_db": num(a.stereo.side_to_mid_db, 1),
                    "balance_db": num(a.stereo.balance_db, 2),
                    "band_correlation": a.stereo.band_correlation.iter().map(|v| num(*v, 3)).collect::<Vec<_>>(),
                    "confidence": num(a.stereo.confidence, 2),
                },
                "could_not_measure": issues(&a.could_not_measure),
            },
            "environment": {
                "words": e.words,
                "description": e.description,
                "axes": { "close_far": axis(&e.close_far), "small_vast": axis(&e.small_vast) },
                "distance": e.distance,
                "confidence": num(e.confidence, 2),
                "rt60_s": opt(room.rt60, 3),
                "rt60_upper_bound": room.rt60_upper_bound,
                "edt_s": opt(room.edt, 3),
                "predelay_ms": opt(room.predelay.map(|p| p * 1000.0), 1),
                "predelay_spread_ms": opt(room.predelay_spread.map(|p| p * 1000.0), 1),
                "drr_db": opt(room.drr_db, 1),
                "releases": room.releases,
                "tail_correlation": opt(room.tail_correlation, 3),
                "bands": room.bands.iter().map(|b| json!({
                    "hz": b.hz, "rt60_s": opt(b.rt60, 3), "t20_s": opt(b.t20, 3), "t30_s": opt(b.t30, 3),
                    "edt_s": opt(b.edt, 3), "fit_r": num(b.fit_r, 4), "xi_permille": num(b.xi, 1),
                    "decays": b.decays, "kind": b.kind, "drr_db": opt(b.drr_db, 1), "confidence": num(b.confidence, 2),
                })).collect::<Vec<_>>(),
                "impulse_response": e.impulse_response.as_ref().map_or(Value::Null, |ir| json!({
                    "file": "room-ir.wav",
                    "rt60_s": ir.rt60.iter().map(|v| num(*v, 3)).collect::<Vec<_>>(),
                    "drr_db": ir.drr_db.iter().map(|v| num(*v, 1)).collect::<Vec<_>>(),
                    "predelay_ms": num(ir.predelay * 1000.0, 1),
                    "stereo_correlation": opt(ir.stereo_correlation, 2),
                    "seed": ir.seed,
                })),
                "could_not_measure": issues(&e.could_not_measure),
            },
            "guidance": self.guidance,
        })
    }

    /// A plain-words summary in the three fields, for musicians.
    pub fn summary(&self) -> String {
        let mut out = String::new();
        let i = &self.instrument;
        let a = &self.attitude;
        let e = &self.environment;
        out.push_str(&format!(
            "Capture: {:.1} s, {} Hz, {}.\n\n",
            self.source.seconds,
            self.source.rate,
            if self.source.stereo { "stereo" } else { "mono" }
        ));
        out.push_str(&format!("Instrument: {}\n", i.description));
        for n in &i.notes {
            let pitch = n.pitch.as_ref().map_or("no clear pitch".to_string(), |p| {
                format!("{} {:+.0} cents", note_name(p.key), p.cents)
            });
            let sample = match (&n.region, &n.why_no_sample) {
                (Some(r), _) => format!(
                    "sample {:.2}-{:.2} s{}",
                    r.start,
                    r.end,
                    if r.loop_points.is_some() {
                        ", loops"
                    } else {
                        ""
                    }
                ),
                (None, Some(w)) => w.clone(),
                _ => String::new(),
            };
            out.push_str(&format!(
                "  {:>6.2} s  {:<18} {:<16} velocity {:.2}  {}\n",
                n.event.onset,
                pitch,
                n.polyphony.name().replace('_', " "),
                n.velocity,
                sample
            ));
        }
        out.push_str(&format!(
            "\nAttitude: {}\n  In a word: {}.\n  Clean {:.2} worn, gentle {:.2} pushed.\n",
            a.description,
            a.words.join(", "),
            a.clean_worn.value,
            a.gentle_pushed.value
        ));
        let nf = &a.noise_floor;
        if nf.measured {
            out.push_str(&format!(
                "  Noise floor {:.0} dBFS ({} hiss){}",
                nf.level_db,
                nf.hiss.color,
                if nf.clean {
                    ""
                } else {
                    ", an upper bound: no quiet stretch"
                }
            ));
            if let Some(h) = &nf.hum {
                out.push_str(&format!(
                    ", {:.0} Hz hum at {:.0} dBFS",
                    h.mains_hz, h.level_db
                ));
            }
            if nf.crackle.present {
                out.push_str(&format!(", crackle {:.1}/s", nf.crackle.per_second));
            }
            out.push_str(".\n");
        }
        if a.tone.tilt_db_per_octave.is_finite() {
            out.push_str(&format!(
                "  Tilt {:.1} dB/octave",
                a.tone.tilt_db_per_octave
            ));
            if let Some(h) = a.tone.high_3db {
                out.push_str(&format!(", top from {:.1} kHz", h / 1000.0));
            }
            if let Some(l) = a.tone.low_3db {
                out.push_str(&format!(", bottom from {:.0} Hz", l));
            }
            out.push_str(".\n");
        }
        out.push_str(&format!(
            "  Dynamics: crest {:.1} dB; {}.\n",
            a.dynamics.crest_db, a.dynamics.compression.evidence
        ));
        if let Some(w) = &a.modulation.wow {
            out.push_str(&format!(
                "  Wow {:.2} Hz ±{:.1} cents.\n",
                w.rate_hz, w.depth_cents
            ));
        }
        if let Some(f) = &a.modulation.flutter {
            out.push_str(&format!(
                "  Flutter {:.1} Hz ±{:.1} cents.\n",
                f.rate_hz, f.depth_cents
            ));
        }
        out.push_str(&format!(
            "\nEnvironment: {}\n  In a word: {}.\n",
            e.description,
            e.words.join(", ")
        ));
        if let Some(rt) = e.room.rt60 {
            out.push_str(&format!(
                "  RT60 {:.2} s{}",
                rt,
                if e.room.rt60_upper_bound {
                    " (upper bound)"
                } else {
                    ""
                }
            ));
            if let Some(p) = e.room.predelay {
                out.push_str(&format!(", predelay {:.0} ms", p * 1000.0));
            }
            if let Some(d) = e.room.drr_db {
                out.push_str(&format!(", direct-to-reverb {:+.1} dB", d));
            }
            out.push_str(&format!(
                ". Close {:.2} far, small {:.2} vast.\n",
                e.close_far.value, e.small_vast.value
            ));
            let bands: Vec<String> = e
                .room
                .bands
                .iter()
                .filter_map(|b| b.rt60.map(|t| format!("{} Hz {:.2} s", b.hz, t)))
                .collect();
            out.push_str(&format!("  Per band: {}.\n", bands.join(", ")));
        }
        let all: Vec<&Issue> = i
            .could_not_measure
            .iter()
            .chain(&a.could_not_measure)
            .chain(&e.could_not_measure)
            .collect();
        if !all.is_empty() {
            out.push_str("\nCould not measure:\n");
            for x in all {
                out.push_str(&format!("  - {}: {}\n", x.what, x.why));
            }
        }
        if !self.guidance.is_empty() {
            out.push_str("\nFor a better capture:\n");
            for g in &self.guidance {
                out.push_str(&format!("  - {g}\n"));
            }
        }
        out
    }
}

/// Sample file name for a note: `<key>-<n>` (n counts that key's samples
/// from 1).
pub fn sample_names(report: &CaptureReport) -> Vec<(usize, String)> {
    let mut counts = std::collections::HashMap::new();
    report
        .instrument
        .notes
        .iter()
        .filter_map(|n| n.region.as_ref().map(|r| (n.index, r.root_key)))
        .map(|(i, key)| {
            let c = counts.entry(key).or_insert(0);
            *c += 1;
            (i, format!("{key}-{c}"))
        })
        .collect()
}
