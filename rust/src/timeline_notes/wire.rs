//! A timeline edit as the page sends it (`Message::Edit`'s `action`, the
//! desktop protocol's `TimelineAction` and `EditNote`, re-exported there),
//! and its wire validation: every value bounded and finite before the
//! music's own admission (`song_control::admit_note_action`) sees it. Both
//! hosts call [`note_action`]: the desktop shell (`src-tauri`, moved from
//! its `edits.rs`) and the web control (`web_control`).
use crate::{config, loop_format, looper};
use super::NoteAction;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditNote {
    pub id: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub beat: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub midi: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub duration: Option<f64>,
    /// 0–1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub velocity: Option<f64>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum TimelineAction {
    Edit {
        #[cfg_attr(feature = "typescript", ts(type = "ReadonlyArray<EditNote>"))]
        edits: Vec<EditNote>,
    },
    Delete {
        #[cfg_attr(feature = "typescript", ts(type = "ReadonlyArray<number>"))]
        ids: Vec<f64>,
    },
    Place {
        track: usize,
        at: f64,
        #[cfg_attr(feature = "typescript", ts(type = "ReadonlyArray<ClipNote>"))]
        notes: Vec<crate::looper::ClipNote>,
        initialize_length: Option<f64>,
    },
    Cycle {
        start: f64,
        end: f64,
    },
    Length {
        length: f64,
    },
    Locate {
        at: f64,
    },
    ChooseTake {
        group: f64,
        take: f64,
    },
    /// Remove one take of a take group (the takes menu).
    DeleteTake {
        group: f64,
        take: f64,
    },
    RegionMove {
        layer: usize,
        delta: f64,
        track: Option<usize>,
    },
    RegionLoop {
        layer: usize,
        times: f64,
    },
    RegionCopy {
        layer: usize,
    },
    RegionDuplicate {
        layer: usize,
    },
    /// Copy a whole part directly to a drag destination in one undo step.
    RegionDuplicateAt {
        layer: usize,
        track: usize,
        at: f64,
    },
    RegionDelete {
        layer: usize,
    },
    RegionSplit {
        layer: usize,
        at: f64,
    },
    RegionPaste {
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        clip: Value,
        track: usize,
        at: f64,
    },
    ClearTrack {
        track: usize,
    },
    /// An audio part's volume (dB) and fade lengths (beats); what is absent
    /// stays. A run's changes (`gesture`) are one undo step.
    AudioShape {
        layer: usize,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        gain: Option<f64>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        fade_in: Option<f64>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        fade_out: Option<f64>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional, type = "number"))]
        gesture: Option<u64>,
    },
    /// Trim or extend a part (audio or MIDI) to `[start, end]` song beats.
    /// The cycle range on every track: moved (`to`), duplicated, opened as
    /// empty bars, or deleted.
    Section {
        op: crate::looper::SectionOp,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        to: Option<f64>,
    },
    RegionTrim {
        layer: usize,
        start: f64,
        end: f64,
    },
}

/// The most edits, ids or notes one action may carry.
pub const LIMIT: usize = 65_536;
fn track(value: usize) -> bool {
    value < config::TRACK_COUNT
}
fn beat(value: f64) -> bool {
    value.is_finite() && value.abs() <= loop_format::MAX_BEATS
}
fn identity(value: f64) -> bool {
    value.is_finite() && (0.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0
}
/// The page's timeline edit as the looper's action, or refused (a value out
/// of bounds or not a number) before any music rule sees it.
pub fn note_action(value: TimelineAction) -> Result<NoteAction, String> {
    use TimelineAction as Action;
    Ok(match value {
        Action::Edit { edits }
            if edits.len() <= LIMIT
                && edits.iter().all(|e| {
                    identity(e.id)
                        && e.beat.is_none_or(beat)
                        && e.midi
                            .is_none_or(|m| m.is_finite() && (0.0..=127.0).contains(&m))
                        && e.duration.is_none_or(|d| beat(d) && d > 0.0)
                        && e.velocity
                            .is_none_or(|v| v.is_finite() && (0.0..=1.0).contains(&v))
                }) =>
        {
            NoteAction::Edit(
                edits
                    .into_iter()
                    .map(|e| looper::NoteEdit {
                        id: Some(e.id),
                        change: looper::NoteChange {
                            beat: e.beat,
                            midi: e.midi,
                            duration: e.duration,
                            velocity: e.velocity,
                        },
                    })
                    .collect(),
            )
        }
        Action::Delete { ids } if ids.len() <= LIMIT && ids.iter().all(|id| identity(*id)) => {
            NoteAction::Delete(ids)
        }
        Action::Place {
            track: t,
            at,
            notes,
            initialize_length,
        } if track(t)
            && beat(at)
            && at >= 0.0
            && notes.len() <= LIMIT
            && notes.iter().all(|n| {
                beat(n.beat)
                    && beat(n.duration)
                    && n.duration > 0.0
                    && n.midi.is_finite()
                    && (0.0..=127.0).contains(&n.midi)
                    && n.velocity.is_finite()
                    && (0.0..=1.0).contains(&n.velocity)
            })
            && initialize_length.is_none_or(|n| beat(n) && n > 0.0) =>
        {
            NoteAction::Place {
                track: t,
                at,
                notes,
                initialize_length,
            }
        }
        Action::Cycle { start, end } if beat(start) && beat(end) && start >= 0.0 && end > start => {
            NoteAction::Cycle { start, end }
        }
        Action::Length { length } if beat(length) && length >= 0.0 => NoteAction::Length { length },
        Action::Locate { at } if beat(at) && at >= 0.0 => NoteAction::Locate { at },
        Action::ChooseTake { group, take } if identity(group) && identity(take) => {
            NoteAction::ChooseTake { group, take }
        }
        Action::DeleteTake { group, take } if identity(group) && identity(take) => {
            NoteAction::DeleteTake { group, take }
        }
        Action::RegionMove {
            layer,
            delta,
            track: t,
        } if layer <= LIMIT && beat(delta) && t.is_none_or(track) => NoteAction::RegionMove {
            layer,
            delta,
            track: t,
        },
        Action::RegionLoop { layer, times }
            if layer <= LIMIT
                && times.is_finite()
                && (0.0..=looper::MAX_REGION_REPEATS as f64).contains(&times) =>
        {
            NoteAction::RegionLoop { layer, times }
        }
        Action::RegionCopy { layer } if layer <= LIMIT => NoteAction::RegionCopy { layer },
        Action::RegionDuplicate { layer } if layer <= LIMIT => {
            NoteAction::RegionDuplicate { layer }
        }
        Action::RegionDuplicateAt { layer, track: t, at }
            if layer <= LIMIT && track(t) && beat(at) && at >= 0.0 =>
        {
            NoteAction::RegionDuplicateAt { layer, track: t, at }
        }
        Action::RegionDelete { layer } if layer <= LIMIT => NoteAction::RegionDelete { layer },
        Action::RegionSplit { layer, at } if layer <= LIMIT && beat(at) && at >= 0.0 => {
            NoteAction::RegionSplit { layer, at }
        }
        Action::RegionPaste { clip, track: t, at } if track(t) && beat(at) && at >= 0.0 => {
            NoteAction::RegionPaste {
                clip: looper::Clip::from_value(&clip, config::TRACK_COUNT)
                    .ok_or("The copied region is invalid.")?,
                track: t,
                at,
            }
        }
        Action::AudioShape { layer, gain, fade_in, fade_out, gesture }
            if layer <= LIMIT
                && gain.is_none_or(f64::is_finite)
                && [fade_in, fade_out].iter().all(|f| f.is_none_or(|b| beat(b) && b >= 0.0)) =>
        {
            NoteAction::AudioShape { layer, gain, fade_in, fade_out, gesture }
        }
        Action::Section { op, to } if to.is_none_or(|b| beat(b) && b >= 0.0) => {
            NoteAction::Section { op, to }
        }
        Action::ClearTrack { track: t } if track(t) => NoteAction::ClearTrack { track: t },
        Action::RegionTrim { layer, start, end }
            if layer <= LIMIT && beat(start) && beat(end) && start >= 0.0 && end > start =>
        {
            NoteAction::RegionTrim { layer, start, end }
        }
        _ => return Err("The timeline edit has invalid values.".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unbounded_or_nonfinite_edits_before_music_admission() {
        assert!(note_action(TimelineAction::Delete {
            ids: vec![1.0; LIMIT + 1]
        })
        .is_err());
        let note = |beat: Option<f64>, velocity: Option<f64>| EditNote {
            id: 1.0,
            beat,
            midi: None,
            duration: None,
            velocity,
        };
        assert!(note_action(TimelineAction::Edit {
            edits: vec![note(Some(f64::NAN), None)]
        })
        .is_err());
        assert!(note_action(TimelineAction::Edit {
            edits: vec![note(None, Some(1.5))]
        })
        .is_err());
        assert!(matches!(
            note_action(TimelineAction::Edit {
                edits: vec![note(None, Some(0.75))]
            }),
            Ok(NoteAction::Edit(edits)) if edits[0].change.velocity == Some(0.75)
        ));
        assert!(note_action(TimelineAction::DeleteTake {
            group: f64::NAN,
            take: 1.0
        })
        .is_err());
        assert!(note_action(TimelineAction::ClearTrack {
            track: config::TRACK_COUNT
        })
        .is_err());
        assert!(note_action(TimelineAction::RegionPaste {
            clip: Value::Null,
            track: 0,
            at: 0.0
        })
        .is_err());
        assert!(note_action(TimelineAction::Cycle {
            start: 4.0,
            end: 1.0
        })
        .is_err());
        for (layer, track, at) in [
            (LIMIT + 1, 0, 0.0),
            (0, config::TRACK_COUNT, 1.0),
            (0, 1, -0.1),
            (0, 1, f64::NAN),
        ] {
            assert!(note_action(TimelineAction::RegionDuplicateAt { layer, track, at }).is_err());
        }
        let parsed: TimelineAction = serde_json::from_value(serde_json::json!({
            "kind": "regionDuplicateAt", "layer": 0, "track": 1, "at": 8.5
        }))
        .unwrap();
        assert!(matches!(
            note_action(parsed),
            Ok(NoteAction::RegionDuplicateAt { layer: 0, track: 1, at: 8.5 })
        ));
        // The wire shape (the page's JSON) parses here.
        let parsed: TimelineAction =
            serde_json::from_value(serde_json::json!({"kind": "regionMove", "layer": 0, "delta": 1.5, "track": 1}))
                .unwrap();
        assert!(matches!(note_action(parsed), Ok(NoteAction::RegionMove { layer: 0, track: Some(1), .. })));
    }
}
