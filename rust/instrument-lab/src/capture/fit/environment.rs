//! The environment fit: the room a recording was made in as a
//! `note.character/1` environment chain, an algorithmic (FDN) reverb or a
//! convolution with the analysis's room response (the reverberation alone,
//! mixed under the dry signal by the direct-to-reverb ratio).
//!
//! Only bands the analysis measured from a stopped note (`kind ==
//! "release"`) give an RT60; a note's own decay (`note_decay`) is an upper
//! bound and only caps the fit. Predelay and the direct-to-reverb ratio are
//! blended with defaults by their confidence. The closed loop renders a
//! probe through the chain, measures it with the same analysis, and
//! corrects decay, damping, mix and predelay.
use super::super::room::IrSpec;
use super::super::{CaptureReport, Issue};
use super::report::{Entry, Status};
use super::{clampf, fmt, Correction, STEP};
use serde_json::{json, Value};

/// Octave band centres of the room analysis.
pub const BANDS: [f64; 7] = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
/// Defaults where a quantity is not measured: a small, close room.
pub const DEFAULT_DECAY: f64 = 0.4;
pub const DEFAULT_PREDELAY: f64 = 0.01;
pub const DEFAULT_DRR_DB: f64 = 8.0;
/// The FDN's damping shelf corner.
pub const DAMPING_HZ: f64 = 3000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measure {
    /// RT60 per band from stopped notes only.
    pub bands: [Option<f64>; 7],
    /// Upper bounds per band (a note's own decay).
    pub caps: [Option<f64>; 7],
    /// Mid RT60 (500 Hz-1 kHz) from stopped notes, else `None`.
    pub rt60: Option<f64>,
    /// The mid upper bound when the room was not measured.
    pub rt60_cap: Option<f64>,
    pub predelay: Option<f64>,
    pub predelay_confidence: f64,
    pub drr_db: Option<f64>,
    pub drr_confidence: f64,
    pub tail_correlation: Option<f64>,
    pub releases: usize,
    pub confidence: f64,
}

pub fn measure(report: &CaptureReport) -> Measure {
    let room = &report.environment.room;
    let mut m = Measure {
        releases: room.releases,
        confidence: room.confidence,
        tail_correlation: room.tail_correlation,
        ..Measure::default()
    };
    for (b, band) in room.bands.iter().enumerate().take(7) {
        match band.kind {
            "release" => m.bands[b] = band.rt60,
            "note_decay" => m.caps[b] = band.rt60,
            _ => {}
        }
    }
    let mid: Vec<f64> = [2, 3].iter().filter_map(|&b| m.bands[b]).collect();
    if !mid.is_empty() {
        m.rt60 = Some(mid.iter().sum::<f64>() / mid.len() as f64);
    } else if let Some(r) = room.rt60.filter(|_| !room.rt60_upper_bound) {
        m.rt60 = Some(r);
    } else {
        m.rt60_cap = room.rt60;
    }
    // Predelay: confidence from how many transitions timed it and how much
    // they agree (spread under 20 ms).
    if let Some(p) = room.predelay {
        let spread = room.predelay_spread.unwrap_or(0.02);
        m.predelay = Some(p);
        m.predelay_confidence = clampf(room.transitions as f64 / 4.0, 0.0, 1.0)
            * clampf(1.0 - spread / 0.02, 0.0, 1.0)
            * room.confidence.max(0.2);
    }
    if let Some(d) = room.drr_db {
        m.drr_db = Some(d);
        m.drr_confidence =
            clampf(room.transitions as f64 / 3.0, 0.0, 1.0) * room.confidence.max(0.2);
    }
    m
}

/// The fitted environment's parameters at the captured axes position.
#[derive(Clone, Debug)]
pub enum Params {
    Fdn(Fdn),
    /// The analysis's room response (the reverberation alone) from
    /// `room-ir.wav`, mixed under the dry path at the equal-power mix for
    /// its direct-to-reverb ratio ([`IrSpec::drr`]): the dry path is the
    /// direct sound, so moving the mix never doubles it.
    Impulse(IrSpec),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Fdn {
    pub size: f64,
    pub decay: f64,
    pub predelay: f64,
    pub damping: f64,
    pub width: f64,
    pub mix: f64,
}

/// Equal-power mix for a direct-to-reverb ratio: the dry path is cos(m
/// pi/2), the wet sin(m pi/2), so a DRR of D dB starts the mix at
/// atan(10^(-D/20)) 2/pi (the loop corrects the reverb's own level).
pub fn mix_for_drr(drr_db: f64) -> f64 {
    clampf(
        10f64.powf(-drr_db / 20.0).atan() * 2.0 / std::f64::consts::PI,
        0.0,
        1.0,
    )
}
/// The FDN size for an RT60: 0.15 at 0.4 s, 0.75 at 3.2 s (line lengths
/// grow with the room).
pub fn size_for(rt60: f64) -> f64 {
    clampf(0.15 + 0.2 * (rt60 / 0.4).log2(), 0.05, 1.0)
}

/// The targets the fit aims at: measured values, else defaults, with
/// predelay and DRR blended toward their defaults by confidence.
#[derive(Clone, Debug, PartialEq)]
pub struct Targets {
    pub rt60: f64,
    pub measured: bool,
    /// RT60 of the 4 kHz band over the mid, when measured.
    pub high_ratio: Option<f64>,
    pub predelay: f64,
    pub drr_db: f64,
}
pub fn targets(m: &Measure, issues: &mut Vec<Issue>) -> Targets {
    let (rt60, measured) = match (m.rt60, m.rt60_cap) {
        (Some(r), _) => (clampf(r, 0.1, 20.0), true),
        (None, Some(cap)) => {
            issues.push(Issue::new(
                "environment.rt60",
                format!(
                    "the room is not measured (no note stops sharply); it rings at most {cap:.2} s, so a small close room of {:.2} s stands in",
                    DEFAULT_DECAY.min(cap)
                ),
            ));
            (clampf(DEFAULT_DECAY.min(cap), 0.1, 20.0), false)
        }
        _ => {
            issues.push(Issue::new(
                "environment.rt60",
                format!("no decay was measured; a small close room of {DEFAULT_DECAY} s stands in"),
            ));
            (DEFAULT_DECAY, false)
        }
    };
    let high = [5usize, 4]
        .iter()
        .find_map(|&b| m.bands[b])
        .filter(|_| m.rt60.is_some());
    let w = m.predelay_confidence;
    let predelay = m
        .predelay
        .map_or(DEFAULT_PREDELAY, |p| w * p + (1.0 - w) * DEFAULT_PREDELAY);
    if w < 0.5 {
        issues.push(Issue::new(
            "environment.predelay",
            format!(
                "the predelay is weakly measured (confidence {w:.2}); it leans toward {:.0} ms",
                DEFAULT_PREDELAY * 1000.0
            ),
        ));
    }
    let w = m.drr_confidence;
    let drr_db = m
        .drr_db
        .map_or(DEFAULT_DRR_DB, |d| w * d + (1.0 - w) * DEFAULT_DRR_DB);
    if w < 0.5 {
        issues.push(Issue::new(
            "environment.drr",
            format!(
                "the direct-to-reverb ratio is weakly measured (confidence {w:.2}); it leans toward {DEFAULT_DRR_DB} dB, and on tonal music the analysis reads distance short"
            ),
        ));
    }
    Targets {
        rt60,
        measured,
        high_ratio: high.zip(m.rt60).map(|(h, r)| h / r),
        predelay,
        drr_db,
    }
}

pub fn initial_fdn(t: &Targets, m: &Measure) -> Fdn {
    Fdn {
        size: size_for(t.rt60),
        decay: t.rt60,
        predelay: clampf(t.predelay, 0.0, 0.3),
        // Above damping_hz the tail decays (1 - 0.9 damping) times as long.
        damping: t
            .high_ratio
            .map_or(0.3, |q| clampf((1.0 - q) / 0.9, 0.0, 0.95)),
        width: m
            .tail_correlation
            .map_or(1.0, |c| clampf(1.0 - c, 0.0, 1.0)),
        mix: mix_for_drr(t.drr_db),
    }
}

/// The chain: far (x) moves the mix and predelay, vast (y) the decay and
/// size, around the captured position; at (x0, y0) each is the fitted
/// value.
pub fn chain(p: &Params, x0: f64, y0: f64, ir_path: &str) -> Value {
    match p {
        Params::Fdn(f) => json!([{
            "type": "reverb", "id": "room", "algorithm": "fdn",
            "size": format!("clamp({} + 0.4 * (y - {}), 0, 1)", fmt(f.size), fmt(y0)),
            "decay": format!("clamp({} * pow(2, 1.5 * (y - {})), 0.1, 20)", fmt(f.decay), fmt(y0)),
            "predelay": format!("clamp({} * pow(2, 1.5 * (x - {})), 0, 0.3)", fmt(f.predelay), fmt(x0)),
            "damping": num(f.damping), "damping_hz": DAMPING_HZ,
            "diffusion": 0.75, "modulation": 0.15, "width": num(f.width), "early": 0.3,
            "low_cut": 40, "high_cut": 16000,
            "mix": format!("clamp({} + 0.4 * (x - {}), 0, 1)", fmt(f.mix), fmt(x0)),
        }]),
        Params::Impulse(spec) => json!([{
            "type": "reverb", "id": "room", "algorithm": "impulse",
            "impulse": {"path": ir_path},
            "mix": format!("clamp({} + 0.4 * (x - {}), 0, 1)", fmt(mix_for_drr(spec.drr())), fmt(x0)),
        }]),
    }
}
fn num(x: f64) -> Value {
    json!(fmt(x).parse::<f64>().unwrap())
}

/// One round's corrections of `p` from the probe's room measurement.
pub fn update(p: &mut Params, t: &Targets, m: &Measure) -> Vec<Correction> {
    let mut out = Vec::new();
    let rt = m.rt60.or(m.rt60_cap);
    match p {
        Params::Fdn(f) => {
            if let Some(r) = rt {
                out.push(Correction::ratio("rt60_s", r / t.rt60));
                f.decay = clampf(f.decay * clampf(t.rt60 / r, 0.6, 1.6).powf(STEP), 0.1, 20.0);
                f.size = size_for(f.decay);
            }
            if let (Some(q), Some(h), Some(r)) = (
                t.high_ratio,
                [5usize, 4].iter().find_map(|&b| m.bands[b]),
                m.rt60,
            ) {
                let e = h / r - q;
                out.push(Correction::plain("rt60_high_ratio", e));
                f.damping = clampf(f.damping + STEP * clampf(e / 0.9, -0.3, 0.3), 0.0, 0.95);
            }
            // The mix is set from the target ratio by the equal-power law
            // and not iterated: the analysis's direct-to-reverb ratio reads
            // differently on different material (a sustained note against
            // a chime differ by 15 dB at one mix), so the probe's reading
            // is reported, not chased.
            if let Some(pd) = m.predelay {
                let e = pd - t.predelay;
                out.push(Correction::plain("predelay_s", e));
                f.predelay = clampf(f.predelay - STEP * clampf(e, -0.02, 0.02), 0.0, 0.3);
            }
        }
        Params::Impulse(spec) => {
            if let Some(r) = rt {
                out.push(Correction::ratio("rt60_s", r / t.rt60));
                let k = clampf(t.rt60 / r, 0.6, 1.6).powf(STEP);
                for v in spec.rt60.iter_mut() {
                    *v = clampf(*v * k, 0.05, 20.0);
                }
            }
            if let Some(pd) = m.predelay {
                let e = pd - t.predelay;
                out.push(Correction::plain("predelay_s", e));
                spec.predelay = clampf(spec.predelay - STEP * clampf(e, -0.02, 0.02), 0.0, 0.3);
            }
        }
    }
    out
}

/// The fit report's environment entries.
pub fn entries(
    p: &Params,
    t: &Targets,
    target: &Measure,
    m: Option<&Measure>,
    probe: &str,
) -> Vec<Entry> {
    let mut out = Vec::new();
    let fdn = match p {
        Params::Fdn(f) => Some(f),
        Params::Impulse(_) => None,
    };
    let entry = |quantity: &str,
                 unit: &'static str,
                 target: Option<f64>,
                 parameter: Option<(&str, f64)>,
                 remeasured: Option<f64>,
                 ratio: bool,
                 tolerance: f64,
                 confidence: f64,
                 default: bool,
                 note: String| {
        let error = match (target, remeasured) {
            (Some(t), Some(r)) if ratio => Some(100.0 * (r / t - 1.0)),
            (Some(t), Some(r)) => Some(r - t),
            _ => None,
        };
        Entry {
            field: "environment",
            quantity: quantity.into(),
            unit,
            target,
            parameter: parameter.map(|(id, _)| id.to_string()),
            fitted: parameter.map(|(_, v)| v),
            remeasured,
            error,
            tolerance: Some(tolerance),
            confidence,
            status: if default {
                Status::Default
            } else {
                match error {
                    Some(e) if e.abs() <= tolerance => Status::Reproduced,
                    _ => Status::Approximate,
                }
            },
            note,
        }
    };
    let measured_on = format!("re-measured on {probe} through the fitted environment");
    out.push(entry(
        "rt60_s",
        "s",
        Some(t.rt60),
        fdn.map(|f| ("environment.room.decay", f.decay)),
        m.and_then(|m| m.rt60.or(m.rt60_cap)),
        true,
        12.0,
        target.confidence,
        !t.measured,
        if t.measured {
            format!("500 Hz-1 kHz from stopped notes; {measured_on}")
        } else {
            "not measured: a default".into()
        },
    ));
    for (b, hz) in BANDS.iter().enumerate() {
        if let Some(rt) = target.bands[b] {
            out.push(entry(
                &format!("rt60_{hz:.0}hz_s"),
                "s",
                Some(rt),
                None,
                m.and_then(|m| m.bands[b]),
                true,
                20.0,
                target.confidence,
                false,
                "per band: the reverb has one decay and a high damping shelf".into(),
            ));
        } else if let Some(cap) = target.caps[b] {
            out.push(Entry {
                field: "environment",
                quantity: format!("rt60_{hz:.0}hz_cap_s"),
                unit: "s",
                target: Some(cap),
                parameter: None,
                fitted: None,
                remeasured: m.and_then(|m| m.bands[b].or(m.caps[b])),
                error: None,
                tolerance: None,
                confidence: 0.2,
                status: Status::Default,
                note: "an upper bound (a note's own decay), used only as a cap".into(),
            });
        }
    }
    out.push(entry(
        "predelay_s",
        "s",
        Some(t.predelay),
        match p {
            Params::Fdn(f) => Some(("environment.room.predelay", f.predelay)),
            Params::Impulse(s) => Some(("room-ir.wav predelay", s.predelay)),
        },
        m.and_then(|m| m.predelay),
        false,
        0.008,
        target.predelay_confidence,
        target.predelay.is_none(),
        "blended with 10 ms by its confidence".into(),
    ));
    out.push(entry(
        "drr_db",
        "dB",
        Some(t.drr_db),
        Some((
            "environment.room.mix",
            match p {
                Params::Fdn(f) => f.mix,
                Params::Impulse(s) => mix_for_drr(s.drr()),
            },
        )),
        m.and_then(|m| m.drr_db),
        false,
        2.0,
        target.drr_confidence,
        target.drr_db.is_none(),
        "direct-to-reverb ratio, blended with 8 dB by its confidence; the mix is fitted to it"
            .into(),
    ));
    out
}
