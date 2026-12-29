//! Song reads and edits use the same guarded local connection as drum edits.
use super::{drums, object, Output, Tool};
use crate::error::ToolResult;
use serde_json::{json, Value};

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "get_song_arrangement", title: "Read the open song's arrangement",
            description: "Read the running song's tempo, time signature, tracks, parts, MIDI notes and automation. A beat is a quarter note and `beats_per_bar` says how many make a bar (4 in 4/4, 3 in 6/8). The automation map lists all volume lanes as [absolute beat, linear gain] pairs from silence (0) to fader level (1). `lanes` lists every other automated control by `<strip>:<control>` (pan, reverb, lowCut, send<id>, fx:<effect>.<parameter>) as [absolute beat, place along the control from 0 to 1] pairs; read only. `shared` lists the song's shared effect channels: their strips, racks and what each track (`track0`…) and the drums send them, 0 to 1. Track and layer indices start at zero. Notes and parts (`regions`) are paged separately using the same offset and limit. Use the returned session, song_id and revision with edit_song_arrangement.",
            schema: || object(json!({
                "track": track(),
                "offset":{"type":"integer","minimum":0,"description":"Skip this many notes and parts after filtering (default 0)."},
                "limit":{"type":"integer","minimum":1,"maximum":512,"description":"Maximum of each to return (default 128)."}
            }), &[]),
            read_only: true, destructive: false, idempotent: true, long: false,
            run: |_, args| request("get_song_arrangement", args),
        },
        Tool {
            name: "edit_song_arrangement", title: "Edit the open song's arrangement",
            description: "Apply one native timeline edit to the song and revision you inspected. Place or edit MIDI notes, choose a take, or move, duplicate, split, loop or trim a part. Automate a track, drums or master with volume keyframes, fade_in, fade_out, duck or clear_volume. The saved edit appears in Tracks and uses ordinary Undo. Read back after editing.",
            schema: edit_schema,
            read_only: false, destructive: true, idempotent: false, long: false,
            run: |_, args| request("edit_song_arrangement", args),
        },
    ]
}

fn request(tool: &str, args: &Value) -> ToolResult<Output> {
    let result = drums::call(tool, args)?;
    let summary = if tool == "get_song_arrangement" {
        format!("Open song at {} BPM, {} tracks and {} MIDI notes in this selection.", result["bpm"], result["tracks"].as_array().map_or(0, Vec::len), result["note_count"])
    } else if let Some(strip) = result["strip"].as_str() {
        format!("{} volume on {strip} at revision {} ({} points).",
            if result["changed"] == true { "Updated" } else { "Unchanged" },
            result["revision"], result["points"].as_array().map_or(0, Vec::len))
    } else {
        format!("NOTE applied the timeline edit at revision {}.", result["revision"])
    };
    Ok(Output::new(summary, result))
}

fn track() -> Value {
    json!({"type":"integer","minimum":0,"maximum":note_core::config::TRACK_COUNT-1,"description":"Zero-based track index from get_song_arrangement."})
}

pub(super) fn automation_actions() -> Vec<Value> {
    let strips = (0..note_core::config::TRACK_COUNT).map(|i| format!("track{i}"))
        .chain(["drums".to_owned(), "master".to_owned()]).collect::<Vec<_>>();
    let beat = json!({"type":"number","minimum":0,"maximum":note_core::loop_format::MAX_BEATS});
    let variant = |kind: &str, description: &str, mut fields: Value, required: &[&str]| {
        fields["kind"] = json!({"enum":[kind]});
        fields["strip"] = json!({"type":"string","enum":strips});
        let mut keys = vec!["kind","strip"];
        keys.extend_from_slice(required);
        let mut schema = object(fields, &keys);
        schema["description"] = json!(description);
        schema
    };
    let range = json!({"start":beat,"end":beat});
    let span = &["start","end"];
    let mut duck = range.clone();
    duck["depth_db"] = json!({"type":"number","minimum":-96,"exclusiveMaximum":0,"description":"Negative dB relative to the existing curve, default -12."});
    duck["ramp_beats"] = json!({"type":"number","exclusiveMinimum":0,"description":"Each edge in beats, default one eighth of the interval, at most half."});
    vec![
        variant("volume", "Replace one whole lane with strictly increasing [absolute beat, gain] pairs. Gain is linear from 0 (silence) to 1 (mixer level).",
            json!({"points":{"type":"array","minItems":1,"maxItems":512,"items":{"type":"array","minItems":2,"maxItems":2,"items":beat}}}), &["points"]),
        variant("fade_in","Replace this span with a ramp from silence to the existing level at end.",range.clone(),span),
        variant("fade_out","Replace this span with a ramp from the existing level at start to silence.",range,span),
        variant("duck","Lower the existing curve and return to it during this span.",duck,span),
        variant("clear_volume","Remove the entire volume curve on this strip.",json!({}),&[]),
    ]
}

fn edit_schema() -> Value {
    let beat = json!({"type":"number","minimum":0,"maximum":note_core::loop_format::MAX_BEATS});
    let id = json!({"type":"integer","minimum":0});
    let mut note = json!({"beat":beat,"duration":beat,"midi":{"type":"integer","minimum":0,"maximum":127},"velocity":{"type":"number","minimum":0,"maximum":1}});
    let placed = object(note.clone(), &["beat","duration","midi","velocity"]);
    note["id"] = id.clone();
    let edited = object(note, &["id"]);
    let list = |items| json!({"type":"array","minItems":1,"maxItems":note_core::timeline_notes::wire::LIMIT,"items":items});
    let variant = |kind: &str, mut fields: Value, keys: &[&str]| {
        fields["kind"] = json!({"enum":[kind]});
        let mut required = keys.to_vec();
        required.push("kind");
        object(fields, &required)
    };
    let mut fields = drums::guard_properties();
    fields.insert("action".into(), json!({"type":"object","description":"Beats count from zero. For place, note beats are relative to at. For edit, return the note id and fields to change. A part's layer and take ids come from the current arrangement.","oneOf":[
        variant("place",json!({"track":track(),"at":beat,"notes":list(placed),"initializeLength":beat}), &["track","at","notes"]),
        variant("edit",json!({"edits":list(edited)}), &["edits"]),
        variant("delete",json!({"ids":list(id.clone())}), &["ids"]),
        variant("length",json!({"length":beat}), &["length"]),
        variant("cycle",json!({"start":beat,"end":beat}), &["start","end"]),
        variant("chooseTake",json!({"group":id,"take":id}), &["group","take"]),
        variant("regionMove",json!({"layer":id,"delta":{"type":"number"},"track":track()}), &["layer","delta"]),
        variant("regionDuplicate",json!({"layer":id}), &["layer"]),
        variant("regionSplit",json!({"layer":id,"at":beat}), &["layer","at"]),
        variant("regionLoop",json!({"layer":id,"times":{"type":"integer","minimum":0,"maximum":note_core::looper::MAX_REGION_REPEATS}}), &["layer","times"]),
        variant("regionTrim",json!({"layer":id,"start":beat,"end":beat}), &["layer","start","end"])
    ]}));
    fields.get_mut("action").unwrap()["oneOf"].as_array_mut().unwrap().extend(automation_actions());
    object(Value::Object(fields), &["session","song_id","revision","action"])
}
