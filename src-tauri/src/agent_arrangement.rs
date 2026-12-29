//! External timeline edits enter through the same checked action and receipt as the editor.
use note_desktop_protocol::TimelineAction;
use note_native_audio::control::LoopSnapshot;
use note_native_window::session::Handle;
use serde_json::{json, Value};
use std::time::Duration;

pub fn dispatch(tool: &str, args: &Value, handle: &Handle, song: &LoopSnapshot, meter: f64) -> Result<Value, String> {
    match tool {
        "get_song_arrangement" => arrangement(args, song),
        "edit_song_arrangement" => {
            let raw = &args["action"];
            if matches!(raw["kind"].as_str(), Some("volume" | "fade_in" | "fade_out" | "duck" | "clear_volume")) {
                return volume_edit(raw, handle, song);
            }
            let mut action: TimelineAction = serde_json::from_value(args["action"].clone())
                .map_err(|e| format!("Invalid timeline action: {e}"))?;
            if let TimelineAction::Place { notes, at, initialize_length, .. } = &mut action {
                if song.state.state == note_core::looper::Mode::Empty && initialize_length.is_none() {
                    let end = notes.iter().map(|n| *at + n.beat + n.duration).fold(0.0_f64, f64::max);
                    *initialize_length = Some(note_core::loop_format::bar_length(end, meter));
                }
            }
            match &action {
                TimelineAction::Place { track, .. } if *track >= song.state.tracks_in_use.unwrap_or(song.state.tracks.len())
                    || song.state.tracks[*track].kind.is_audio() => return Err("Choose a MIDI track in the open song.".into()),
                TimelineAction::Edit { .. } | TimelineAction::Delete { .. } | TimelineAction::Place { .. }
                    | TimelineAction::Length { .. } | TimelineAction::Cycle { .. }
                    | TimelineAction::ChooseTake { .. } | TimelineAction::RegionMove { .. }
                    | TimelineAction::RegionLoop { .. } | TimelineAction::RegionDuplicate { .. }
                    | TimelineAction::RegionSplit { .. } | TimelineAction::RegionTrim { .. } => {}
                _ => return Err("Unsupported external timeline action.".into()),
            }
            let reply = handle.request_note_action(song.revision, crate::edits::action(action)?)?;
            let result = reply.recv_timeout(Duration::from_secs(5))
                .map_err(|_| "Timeline edit was not acknowledged. Read the current arrangement before retrying.".to_string())??;
            let receipt = crate::edits::receipt(result)?;
            if !receipt.accepted {
                return Err(format!("Timeline edit declined ({:?}). Read the arrangement again.", receipt.refusal));
            }
            serde_json::to_value(receipt).map_err(|e| e.to_string())
        }
        _ => Err(format!("Unknown song tool '{tool}'.")),
    }
}

// Use the same undoable command as a drag in Tracks. The host checks
// the captured revision again on the control thread before applying it.
fn volume_edit(raw: &Value, handle: &Handle, song: &LoopSnapshot) -> Result<Value, String> {
    use note_core::rack::RackAction;
    use note_native_audio::automation::Edit;
    let edit: Edit = serde_json::from_value(raw.clone()).map_err(|e| format!("Invalid volume edit: {e}"))?;
    if note_native_audio::bounce::recording(song) || song.document.as_ref().is_none() {
        return Err("Use a song with content and finish recording before editing volume.".into());
    }
    let count = song.state.tracks_in_use.unwrap_or(song.state.tracks.len());
    let racks = song.state.racks.as_ref();
    let (strip, points) = edit.prepare(racks, count, song.state.beats)?;
    let key = strip.volume_key();
    let current = racks.and_then(|r| r.volume.get(&key)).map_or(&[][..], Vec::as_slice);
    let changed = current != points;
    if changed {
        let action = RackAction::Volume { strip, points: points.clone(), revision: song.revision };
        handle.request_rack(action, None)?.recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Volume edit was not acknowledged. Read the song before retrying.".to_owned())??;
    }
    // Each accepted lane replacement publishes one document revision. Do
    // not claim any concurrent user's later revision for this operation.
    Ok(json!({"revision":song.revision + u64::from(changed), "accepted":true,
        "changed":changed, "strip":key, "points":points}))
}

fn arrangement(args: &Value, song: &LoopSnapshot) -> Result<Value, String> {
    let count = song.state.tracks_in_use.unwrap_or(song.state.tracks.len());
    let track = args["track"].as_u64().map(|v| v as usize);
    if track.is_some_and(|t| t >= count) {
        return Err("The song does not have that track.".into());
    }
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    let limit = args["limit"].as_u64().unwrap_or(128).clamp(1, 512) as usize;
    let tracks: Vec<_> = song.state.tracks.iter().take(count).enumerate().map(|(index, info)| {
        json!({"index":index, "instrument":song.instrument_ids.get(index), "info":info})
    }).collect();
    let notes = song.notes.iter().filter(|n| track.is_none_or(|t| t == n.track));
    let regions = song.regions.iter().filter(|r| track.is_none_or(|t| t == r.track));
    let signature = song.state.meter.unwrap_or_default();
    Ok(json!({
        "time_signature":signature, "beats_per_bar":signature.bar(),
        "automation":song.state.racks.as_ref().map(|r| &r.volume).cloned().unwrap_or_default(),
        "lanes":song.state.racks.as_ref().map(|r| &r.lanes).cloned().unwrap_or_default(),
        "shared":song.state.racks.as_ref().map(|r| r.shared.as_slice()).unwrap_or_default(),
        "bpm":song.tempo, "beats":song.state.beats, "cycle":song.state.cycle, "transport":song.state.state,
        "tracks":tracks, "note_count":notes.clone().count(), "region_count":regions.clone().count(),
        "notes":notes.skip(offset).take(limit).collect::<Vec<_>>(),
        "regions":regions.skip(offset).take(limit).collect::<Vec<_>>()
    }))
}
