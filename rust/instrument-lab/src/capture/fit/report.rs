//! The fit report: per measured quantity, what the recording measured, the
//! parameter the fit chose, what the fitted sound measures when rendered
//! and analyzed the same way, the error, the confidence and a status; and
//! everything the fit could not reproduce, with the reason.
use super::super::Issue;
use serde_json::{json, Value};

/// How well a quantity came back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Re-measured within its tolerance.
    Reproduced,
    /// Fitted, but outside its tolerance or not re-measurable.
    Approximate,
    /// Not measured: a stated default stands in.
    Default,
    /// Measured, but nothing in the fit reproduces it.
    NotReproduced,
}
impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Reproduced => "reproduced",
            Self::Approximate => "approximate",
            Self::Default => "default",
            Self::NotReproduced => "not_reproduced",
        }
    }
}

/// One measured quantity.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// "instrument", "attitude" or "environment".
    pub field: &'static str,
    /// What was measured (`tape.hiss_db`, `room.rt60_s`, `note.3.peak_db`).
    pub quantity: String,
    pub unit: &'static str,
    /// The recording's measurement.
    pub target: Option<f64>,
    /// The chain parameter (id) the fit set for it, and its value.
    pub parameter: Option<String>,
    pub fitted: Option<f64>,
    /// The fitted sound's measurement (render, then the same analysis).
    pub remeasured: Option<f64>,
    /// `remeasured - target` (a ratio's error is in percent).
    pub error: Option<f64>,
    /// The error the status allows.
    pub tolerance: Option<f64>,
    /// The recording measurement's confidence (0-1).
    pub confidence: f64,
    pub status: Status,
    pub note: String,
}

/// One round of the closed loop.
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    /// "instrument", "attitude" or "environment".
    pub stage: &'static str,
    pub round: usize,
    /// (quantity, error) after this round's render.
    pub errors: Vec<(String, f64)>,
}

/// Masking-weighted distance from a clean edge of the original recording,
/// measured before and after fitting that edge's sample fade.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleFade {
    pub zone: usize,
    pub edge: &'static str,
    pub original_ms: f64,
    pub selected_ms: f64,
    pub before: f64,
    pub after: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitReport {
    pub entries: Vec<Entry>,
    pub could_not: Vec<Issue>,
    pub rounds: Vec<Round>,
    pub sample_fades: Vec<SampleFade>,
    /// Plain warnings for the musician (stretched keys, clipped levels).
    pub warnings: Vec<String>,
    /// How the room was handled: "baked", "dry" or "song".
    pub room: &'static str,
    /// What the closed loop rendered the characters on.
    pub probe: String,
}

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

impl FitReport {
    pub fn entry(&self, quantity: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.quantity == quantity)
    }
    pub fn to_json(&self) -> Value {
        json!({
            "format": "note-capture-fit",
            "version": 1,
            "room": self.room,
            "probe": self.probe,
            "sample_fades": self.sample_fades.iter().map(|s| json!({
                "zone": s.zone, "edge": s.edge,
                "original_ms": num(s.original_ms, 3), "selected_ms": num(s.selected_ms, 3),
                "distance_before": num(s.before, 6), "distance_after": num(s.after, 6),
            })).collect::<Vec<_>>(),
            "entries": self.entries.iter().map(|e| json!({
                "field": e.field,
                "quantity": e.quantity,
                "unit": e.unit,
                "target": opt(e.target, 4),
                "parameter": e.parameter,
                "fitted": opt(e.fitted, 4),
                "remeasured": opt(e.remeasured, 4),
                "error": opt(e.error, 4),
                "tolerance": opt(e.tolerance, 4),
                "confidence": num(e.confidence, 2),
                "status": e.status.name(),
                "note": e.note,
            })).collect::<Vec<_>>(),
            "could_not": self.could_not.iter().map(|i| json!({"what": i.what, "why": i.why})).collect::<Vec<_>>(),
            "rounds": self.rounds.iter().map(|r| json!({
                "stage": r.stage,
                "round": r.round,
                "errors": r.errors.iter().map(|(q, e)| json!({"quantity": q, "error": num(*e, 4)})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "warnings": self.warnings,
        })
    }
    /// Plain words: what came back, what is approximate and what could not.
    pub fn summary(&self) -> String {
        let mut out = format!("Fit (room {}, probe {}):\n", self.room, self.probe);
        for s in &self.sample_fades {
            out.push_str(&format!(
                "  Zone {} {} fade {:.1} → {:.1} ms, distance from the recorded edge {:.4} → {:.4}\n",
                s.zone + 1, s.edge, s.original_ms, s.selected_ms, s.before, s.after
            ));
        }
        for e in &self.entries {
            let show = |x: Option<f64>| x.map_or("-".to_string(), |v| format!("{v:.3}"));
            out.push_str(&format!(
                "  {:<11} {:<28} target {:>9} fitted {:>9} re-measured {:>9}  {}{}\n",
                e.field,
                e.quantity,
                show(e.target),
                show(e.fitted),
                show(e.remeasured),
                e.status.name(),
                if e.note.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", e.note)
                }
            ));
        }
        if !self.could_not.is_empty() {
            out.push_str("Not reproduced:\n");
            for i in &self.could_not {
                out.push_str(&format!("  - {}: {}\n", i.what, i.why));
            }
        }
        if !self.warnings.is_empty() {
            out.push_str("Warnings:\n");
            for w in &self.warnings {
                out.push_str(&format!("  - {w}\n"));
            }
        }
        out
    }
}
