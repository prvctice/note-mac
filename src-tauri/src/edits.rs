//! Wire validation only. Shared NoteAction/Looper implement every music edit.
//! The validation itself is note-core's (`timeline_notes::wire::note_action`),
//! shared with the web host; this shell keeps the receipt's wire shape.
use note_desktop_protocol::{EditReceipt, EditRefusal};
use note_native_audio::control::NoteActionResult;
#[cfg(test)]
use note_core::timeline_notes::NoteAction;
#[cfg(test)]
use note_desktop_protocol::TimelineAction as Action;
#[cfg(test)]
const LIMIT: usize = note_core::timeline_notes::wire::LIMIT;
pub use note_core::timeline_notes::wire::note_action as action;
pub fn receipt(value: NoteActionResult) -> Result<EditReceipt, String> {
    use note_native_audio::control::EditRefusal as Why;
    Ok(EditReceipt {
        revision: value.revision,
        accepted: value.accepted,
        refusal: value.refusal.map(|why| match why {
            Why::Revision => EditRefusal::Revision,
            Why::Pass => EditRefusal::Pass,
            Why::Engine => EditRefusal::Engine,
        }),
        selection: value.selection,
        region: value.region,
        clipboard: value
            .clipboard
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| e.to_string())?,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unbounded_or_nonfinite_edits_before_music_admission() {
        assert!(action(Action::Delete {
            ids: vec![1.0; LIMIT + 1]
        })
        .is_err());
        assert!(action(Action::Edit {
            edits: vec![note_desktop_protocol::EditNote {
                id: 1.0,
                beat: Some(f64::NAN),
                midi: None,
                duration: None,
                velocity: None
            }]
        })
        .is_err());
        assert!(action(Action::Edit {
            edits: vec![note_desktop_protocol::EditNote {
                id: 1.0,
                beat: None,
                midi: None,
                duration: None,
                velocity: Some(1.5)
            }]
        })
        .is_err());
        assert!(matches!(
            action(Action::Edit {
                edits: vec![note_desktop_protocol::EditNote {
                    id: 1.0,
                    beat: None,
                    midi: None,
                    duration: None,
                    velocity: Some(0.75)
                }]
            }),
            Ok(NoteAction::Edit(edits)) if edits[0].change.velocity == Some(0.75)
        ));
        assert!(action(Action::DeleteTake {
            group: f64::NAN,
            take: 1.0
        })
        .is_err());
        assert!(action(Action::ClearTrack {
            track: note_core::config::TRACK_COUNT
        })
        .is_err());
        assert!(action(Action::RegionPaste {
            clip: serde_json::Value::Null,
            track: 0,
            at: 0.0
        })
        .is_err());
        assert!(action(Action::Cycle {
            start: 4.0,
            end: 1.0
        })
        .is_err());
    }
}
