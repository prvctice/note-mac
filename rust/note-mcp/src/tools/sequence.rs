//! Build a new MIDI/drum arrangement from a read-only desktop snapshot.
//! No live edits. A failed recipe leaves the original and previous exports alone.
use super::{drums, object, Ctx, Output, Tool};
use crate::error::{ToolError, ToolResult};
use note_core::{config::TRACK_COUNT, loop_format, signature::TimeSignature};
use note_file::{pack_song, About, DataDir};
use note_native_audio::bounce;
use serde_json::{json, Value};
use std::{fs::File, io, path::Path, sync::atomic::Ordering};

pub fn tool() -> Tool {
    Tool{
        name:"sequence_song_copy", title:"Arrange a new editable song copy",
        description:"Build a complete MIDI arrangement from source layers and new phrases. Read get_song_arrangement first. Place parts at one-based bars, assign a drum pattern per bar, and write a new .notesong without changing the session. Only listed MIDI parts are included. Optional automation applies editable volume keyframes, fades and ducking in order on the new timeline. Unmentioned curves are inherited at their original beats.",
        schema, read_only:false, destructive:false, idempotent:false, long:false, run:export,
    }
}
fn schema() -> Value {
    let mut fields = drums::guard_properties();
    let bars = json!({"type":"integer","minimum":1,"maximum":1024});
    let track = json!({"type":"integer","minimum":0,"maximum":TRACK_COUNT-1});
    let beat = json!({"type":"number","minimum":0,"maximum":4096});
    let note = object(
        json!({"beat":beat,"midi":{"type":"integer","minimum":0,"maximum":127},
        "duration":{"type":"number","minimum":0.02,"maximum":4096},
        "velocity":{"type":"number","minimum":0.001,"maximum":1}}),
        &["beat", "midi", "duration", "velocity"],
    );
    let part = object(
        json!({"track":track,"start_bar":bars,"bars":bars,
            "source_layer":{"type":"integer","minimum":0,"maximum":65535,"description":"Copy the stored MIDI notes of this zero-based layer with its knob movement and wheel moves, or supply notes instead. A layer in a take group brings the group's other takes, with this one playing."},
            "source_beat":{"type":"number","minimum":0,"maximum":4096,"description":"Absolute first beat to copy. Defaults to the source span start."},
            "velocity_scale":{"type":"number","minimum":0.01,"maximum":2},
            "notes":{"type":"array","minItems":1,"maxItems":65536,"items":note,"description":"Notes relative to this part, in beats."}
        }),
        &["track", "start_bar", "bars"],
    );
    fields.insert(
        "parts".into(),
        json!({"type":"array","minItems":1,"maxItems":1024,"items":part}),
    );
    fields.insert("bars".into(), bars);
    fields.insert("automation".into(), json!({
        "type":"array","minItems":1,"maxItems":512,
        "description":"Ordered volume edits on the copy. Use absolute beats from zero, four per bar. A lane holds up to 512 points. Use clear_volume first to discard a source curve.",
        "items":{"type":"object","oneOf":super::arrangement::automation_actions()}
    }));
    fields.insert(
        "name".into(),
        json!({"type":"string","minLength":1,"maxLength":96}),
    );
    fields.insert(
        "output_directory".into(),
        super::file_path("Existing absolute folder for the new .notesong."),
    );
    fields.insert("patterns".into(),json!({"type":"array","maxItems":128,"description":"New, unused slots only. Use the get_song_drums pattern format with 12 lanes and steps sorted by at. Supports swing, nudge, ratchet, flam and parameter locks.",
        "items":object(json!({"slot":{"type":"integer","minimum":0,"maximum":127},
        "name":{"type":"string","minLength":1,"maxLength":24},"length":{"type":"integer","minimum":1,"maximum":64},
        "swing":{"type":"number","minimum":50,"maximum":75},"lanes":{"type":"array","minItems":12,"maxItems":12,"items":{"type":"object"}}}),&["slot","length","swing","lanes"])}));
    fields.insert("chain".into(),json!({"type":"array","maxItems":1024,"description":"One zero-based slot per bar. Use null for silence. Consecutive identical slots continue a multi-bar pattern.","items":{"type":["integer","null"],"minimum":0,"maximum":127}}));
    fields.insert("levels_db".into(),json!({"type":"array","maxItems":TRACK_COUNT,"description":"Optional absolute levels in track order.","items":{"type":"number","minimum":-60,"maximum":6}}));
    fields.insert(
        "drums_db".into(),
        json!({"type":"number","minimum":-60,"maximum":6}),
    );
    fields.insert("clear_solos".into(), json!({"type":"boolean"}));
    fields.insert("track_names".into(),json!({"type":"array","maxItems":TRACK_COUNT,"items":{"type":"string","minLength":1,"maxLength":24}}));
    object(
        Value::Object(fields),
        &[
            "session",
            "song_id",
            "revision",
            "parts",
            "bars",
            "name",
            "output_directory",
        ],
    )
}

fn number(v: &Value) -> usize {
    v.as_f64().unwrap_or_default() as usize
}
/// The wheel moves and knob movement of the stored layer `source`, on `part`,
/// which plays it `delta` beats later. Points before the part stay, as when
/// the app moves a trimmed part: the last of them is the value it starts at.
fn carry_movement(source: &Value, delta: f64, part: &mut Value) -> Result<(), String> {
    let list = |key: &str| match &source[key] {
        Value::Null => json!([]),
        v => v.clone(),
    };
    let wrong = |e: serde_json::Error| format!("Invalid source movement: {e}");
    let layer = loop_format::Layer {
        wheels: serde_json::from_value(list("wheels")).map_err(wrong)?,
        moves: serde_json::from_value(list("moves")).map_err(wrong)?,
        ..Default::default()
    };
    if !layer.wheels.is_empty() {
        part["wheels"] = json!(layer.shifted_wheels(delta, true));
    }
    if !layer.moves.is_empty() {
        part["moves"] = json!(layer.shifted_moves(delta, true));
    }
    Ok(())
}
fn compose(snapshot: &Value, args: &Value) -> ToolResult<Value> {
    let mut doc = snapshot["document"].clone();
    let original = doc["layers"]
        .as_array()
        .ok_or_else(|| ToolError::new("No song layers."))?;
    if original.iter().any(|l| l["audio"].is_object()) {
        return Err(ToolError::new(
            "This tool supports MIDI and drum songs only.",
        ));
    }
    let tracks = doc["instruments"].as_array().map_or(0, Vec::len);
    let bars = number(&args["bars"]);
    let bar = doc["meter"]
        .as_str()
        .and_then(|m| serde_json::from_value::<TimeSignature>(json!(m)).ok())
        .unwrap_or_default()
        .bar();
    let length = bars as f64 * bar;
    let mut layers = vec![];
    let mut groups = 0;
    let mut id = 0;
    for (i, p) in args["parts"].as_array().unwrap().iter().enumerate() {
        let invalid = |s: &str| ToolError::arg(&format!("parts[{i}]"), s);
        let track = number(&p["track"]);
        let start = (number(&p["start_bar"]) - 1) as f64 * bar;
        let width = number(&p["bars"]) as f64 * bar;
        if track >= tracks || start + width > length {
            return Err(invalid("Part outside the selected tracks or song length."));
        }
        let source = p.get("source_layer");
        if source.is_some() == p.get("notes").is_some()
            || source.is_none() && p.get("source_beat").is_some()
        {
            return Err(invalid("Specify notes or a source layer."));
        }
        let scale = p["velocity_scale"].as_f64().unwrap_or(1.);
        // The part made of `notes`, whose beat `from` lands on its start
        // (none: no note starts in it).
        let mut place = |notes: &Value, from: f64| -> ToolResult<Option<Value>> {
            let mut placed = vec![];
            for n in notes.as_array().ok_or_else(|| invalid("Missing notes."))? {
                let t = n["beat"].as_f64().unwrap() - from;
                if !(0.0..width).contains(&t) {
                    if source.is_some() {
                        continue;
                    }
                    return Err(invalid("Note starts outside its part."));
                }
                id += 1;
                if id > loop_format::MAX_NOTES {
                    return Err(invalid("Too many stored notes."));
                }
                let mut note = n.clone();
                note["id"] = json!(id);
                note["beat"] = json!(start + t);
                note["duration"] = json!(n["duration"].as_f64().unwrap().min(width - t));
                note["velocity"] = json!((n["velocity"].as_f64().unwrap() * scale).min(1.));
                if let Some(raw) = n["raw"].as_f64() {
                    note["raw"] = json!((raw + start - from).clamp(0., loop_format::MAX_BEATS - 0.02))
                }
                placed.push(note);
            }
            Ok((!placed.is_empty()).then(
                || json!({"track":track,"span":[start,start+width],"trimmed":true,"notes":placed}),
            ))
        };
        let nothing = || invalid("No notes start in this source range.");
        let Some(index) = source.map(number) else {
            layers.push(place(&p["notes"], 0.)?.ok_or_else(nothing)?);
            continue;
        };
        let chosen = original
            .get(index)
            .ok_or_else(|| invalid("Unknown source layer."))?;
        let from = p["source_beat"]
            .as_f64()
            .or_else(|| chosen["span"][0].as_f64())
            .unwrap_or(0.);
        // Every take of the chosen layer's group, or the layer alone. A take
        // with no note in this range is left out.
        // The takes of each placed part are a group of their own.
        let grouped = chosen["group"].is_number();
        groups += 1;
        let mut takes = vec![];
        for (at, l) in original.iter().enumerate() {
            if at != index && !(grouped && l["group"] == chosen["group"]) {
                continue;
            }
            let Some(mut part) = place(&l["notes"], from)? else {
                if at == index {
                    return Err(nothing());
                }
                continue;
            };
            carry_movement(l, start - from, &mut part).map_err(|e| invalid(&e))?;
            if grouped {
                part["group"] = json!(groups);
                part["take"] = l["take"].clone();
                part["active"] = json!(at == index);
            }
            takes.push(part);
        }
        layers.append(&mut takes);
    }
    doc["layers"] = Value::Array(layers);
    doc["length"] = json!(length);
    doc["endSet"] = json!(true);
    doc["cycle"] = json!([0., length]);
    doc["mix"] = snapshot["song_mix"].clone();
    doc["bpm"] = snapshot["tempo"].clone();
    if let Some(names) = args["track_names"].as_array() {
        if names.len() != tracks {
            return Err(ToolError::arg("track_names", "Give one name per track."));
        }
        doc["names"] = json!(names);
    }
    if args["clear_solos"] == true {
        doc["soloed"] = json!(vec![false; tracks]);
        if doc["drums"]["strip"].is_object() {
            doc["drums"]["strip"]["solo"] = json!(false)
        }
        for channel in doc.pointer_mut("/racks/shared").and_then(Value::as_array_mut).into_iter().flatten() {
            channel["solo"] = json!(false);
        }
    }
    for (i, v) in args["levels_db"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if i >= tracks {
            return Err(ToolError::arg("levels_db", "Missing track."));
        }
        doc["mix"]["mixer"][format!("track{i}")]["level"] = v.clone();
    }
    if args.get("chain").is_some()
        || args.get("patterns").is_some()
        || args.get("drums_db").is_some()
    {
        let d = &mut doc["drums"];
        if !d.is_object() {
            return Err(ToolError::new("Start from a song with a drum machine."));
        }
        if let Some(level) = args.get("drums_db") {
            d["strip"]["level"] = level.clone()
        }
        if let Some(chain) = args["chain"].as_array() {
            if chain.len() != bars {
                return Err(ToolError::arg("chain", "Supply one slot per bar."));
            }
            let patterns = d["patterns"]
                .as_array_mut()
                .ok_or_else(|| ToolError::new("Missing patterns."))?;
            for pat in args["patterns"].as_array().into_iter().flatten() {
                if patterns
                    .iter()
                    .any(|v| number(&v["slot"]) == number(&pat["slot"]))
                {
                    return Err(ToolError::arg("patterns", "Use a free pattern slot."));
                }
                let clean = note_core::drum_machine::Pattern::read(pat)
                    .ok_or_else(|| ToolError::new("Invalid drum pattern."))?;
                if json!(clean) != *pat {
                    return Err(ToolError::arg(
                        "patterns",
                        "Use canonical NOTE drum lanes without invalid or redundant fields.",
                    ));
                }
                patterns.push(pat.clone());
            }
            if chain
                .iter()
                .any(|s| !s.is_null() && !patterns.iter().any(|p| number(&p["slot"]) == number(s)))
            {
                return Err(ToolError::arg("chain", "Unknown pattern slot."));
            }
            d["mode"] = json!("song");
            d["chain"] = json!(chain);
            if let Some(s) = chain.iter().find(|s| !s.is_null()) {
                d["selected"] = s.clone()
            }
        } else if args.get("patterns").is_some() {
            return Err(ToolError::arg("chain", "New patterns require a bar chain."));
        }
    }
    if let Some(actions) = args["automation"].as_array() {
        let mut racks = match doc.get("racks") {
            Some(value) => serde_json::from_value::<loop_format::SongRacks>(value.clone())
                .map_err(|e| ToolError::new(format!("Invalid source racks: {e}")))?,
            None => loop_format::SongRacks::default(),
        };
        for (i, action) in actions.iter().enumerate() {
            let path = format!("automation[{i}]");
            let edit: note_native_audio::automation::Edit = serde_json::from_value(action.clone())
                .map_err(|e| ToolError::arg(&path, e.to_string()))?;
            let (strip, points) = edit.prepare(Some(&racks), tracks, length)
                .map_err(|e| ToolError::arg(&path, e))?;
            if points.is_empty() {
                racks.volume.remove(&strip.volume_key());
            } else {
                racks.volume.insert(strip.volume_key(), points);
            }
        }
        if racks.is_empty() {
            doc.as_object_mut().unwrap().remove("racks");
        } else {
            doc["version"] = json!(loop_format::with_racks(number(&doc["version"]) as u8, Some(&racks)));
            doc["racks"] = json!(racks);
        }
    }
    let clean = loop_format::sanitize_audio(&doc, TRACK_COUNT)
        .ok_or_else(|| ToolError::new("The arrangement is not a valid NOTE song."))?;
    if clean.layers.iter().map(|l| l.notes.len()).sum::<usize>() != id {
        return Err(ToolError::new(
            "The editor could not preserve all the notes.",
        ));
    }
    let saved = clean.racks.as_ref().map(|r| &r.volume).cloned().unwrap_or_default();
    if doc["racks"]["volume"].is_object() && doc["racks"]["volume"] != json!(saved) {
        return Err(ToolError::new("Could not preserve the volume automation."));
    }
    Ok(doc)
}
fn export(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let folder = Path::new(args["output_directory"].as_str().unwrap());
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(ToolError::arg(
            "output_directory",
            "Choose an existing absolute folder.",
        ));
    }
    // This existing desktop command only captures a guarded immutable snapshot.
    let snapshot = drums::call(
        "master_song_export",
        &json!({"session":args["session"],"song_id":args["song_id"],"revision":args["revision"]}),
    )?;
    let doc = compose(&snapshot, args)?;
    let name = args["name"].as_str().unwrap();
    let stem = bounce::file_stem(name);
    let data = super::song::support_dir()?;
    let check = || {
        if ctx.cancel.load(Ordering::Acquire) {
            Err(io::Error::new(io::ErrorKind::Interrupted, "Canceled."))
        } else {
            Ok(())
        }
    };
    let dir = super::mastering::Staged::new(folder)?;
    let temp = dir.0.join("song.notesong");
    let about = About {
        title: name.into(),
        app_version: format!("note-mcp {}", env!("CARGO_PKG_VERSION")),
    };
    let mut file = File::create_new(&temp)?;
    let packed = pack_song(&doc, &DataDir::new(data), &about, &mut file)
        .map_err(|e| ToolError::new(e.to_string()))?;
    file.sync_all()?;
    drop(file);
    note_file::inspect(File::open(&temp)?)
        .and_then(|mut s| s.verify())
        .map_err(|e| ToolError::new(e.to_string()))?;
    for version in 1u32.. {
        let path = folder.join(if version == 1 {
            format!("{stem}.notesong")
        } else {
            format!("{stem} {version}.notesong")
        });
        check()?;
        match bounce::publish_new(&temp, &path, check) {
            Ok(()) => {
                return Ok(Output::new(
                    format!("Created {}. The open song is unchanged.", path.display()),
                    json!({"path":path,"automation":doc["racks"].get("volume").cloned().unwrap_or_else(||json!({})),"bars":args["bars"],"parts":args["parts"].as_array().unwrap().len(),"left_out":packed.left_out,"revision":args["revision"],"song_id":args["song_id"]}),
                ))
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(ToolError::new("No available song name."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_copy_places_source_and_new_notes_without_modifying_snapshot() {
        let source = json!({"tempo":106,"song_mix":{},"document":{"version":2,"length":8,
            "instruments":["glass","glass"],"layers":[{"track":0,"span":[4,8],
            "notes":[{"id":5,"beat":5,"duration":0.5,"midi":60,"velocity":0.7}]}]}});
        let mut args = json!({"name":"Example","bars":2,"parts":[
            {"start_bar":1,"bars":1,"track":1,"source_layer":0},
            {"start_bar":2,"bars":1,"track":0,"notes":[{"beat":1,"duration":1,"midi":62,"velocity":0.8}]}]});
        let a = compose(&source, &args).unwrap();
        assert_eq!(a["layers"][0]["notes"][0]["beat"], 1.);
        assert_eq!(a["layers"][1]["notes"][0]["beat"], 5.);
        assert_eq!(source["document"]["layers"][0]["notes"][0]["beat"], 5);
        args["parts"][0]["source_layer"] = json!(8);
        assert!(compose(&source, &args).is_err());
        args["parts"][0]["source_layer"] = json!(0);
        args["parts"][1]["start_bar"] = json!(3);
        assert!(compose(&source, &args).is_err());
    }

    #[test]
    fn bars_are_as_long_as_the_songs_time_signature() {
        for (meter, bar) in [("3/4", 3.0), ("7/8", 3.5)] {
            let source = json!({"tempo":106,"song_mix":{},"document":{"version":10,"length":bar,"meter":meter,
                "instruments":["glass"],"layers":[]}});
            let args = json!({"name":"Example","bars":3,"parts":[
                {"start_bar":3,"bars":1,"track":0,"notes":[{"beat":1,"duration":9,"midi":62,"velocity":0.8}]}]});
            let doc = compose(&source, &args).unwrap();
            assert_eq!(doc["length"], bar * 3.0);
            assert_eq!(doc["layers"][0]["notes"][0]["beat"], bar * 2.0 + 1.0);
            assert_eq!(doc["layers"][0]["notes"][0]["duration"], bar - 1.0);
        }
    }

    #[test]
    fn a_copied_part_keeps_its_movement_wheels_and_takes() {
        let note = |id: u32, beat: f64, midi: u32| json!({"id":id,"beat":beat,"duration":0.5,"midi":midi,"velocity":0.5});
        let source = json!({"tempo":100,"song_mix":{},"document":{"version":9,"length":16,
            "instruments":["glass","glass"],"layers":[
            {"track":0,"span":[4,12],"notes":[note(1,5.,60),note(2,9.,62)],
                "wheels":[{"beat":4.0,"bend":9000},{"beat":9.0,"bend":8192,"pad_y":64}],
                "moves":[{"to":"pad_x","points":[[4.0,0.1],[10.0,0.9]]},{"to":"fx:u1.mix","points":[[5.0,0.5]]}]},
            {"track":1,"span":[0,8],"group":3,"take":1,"active":false,"notes":[note(3,1.,50)]},
            {"track":1,"span":[0,8],"group":3,"take":2,"active":true,"notes":[note(4,1.,51),note(5,5.,52)],
                "moves":[{"to":"k1","points":[[0.0,0.2]]}]}]}});
        let args = json!({"name":"Test","bars":6,"parts":[
            {"start_bar":3,"bars":2,"track":0,"source_layer":0},
            {"start_bar":1,"bars":2,"track":1,"source_layer":2},
            {"start_bar":3,"bars":2,"track":1,"source_layer":1},
            {"start_bar":5,"bars":1,"track":1,"source_layer":2,"source_beat":4},
            {"start_bar":6,"bars":1,"track":0,"source_layer":0,"source_beat":8,"velocity_scale":0.5}]});
        let copy = loop_format::sanitize_audio(&compose(&source, &args).unwrap(), TRACK_COUNT).unwrap();
        let l = &copy.layers;
        // Movement and wheels land with the part, four beats later.
        assert_eq!(l[0].span, Some([8., 16.]));
        assert_eq!(json!(l[0].wheels), json!([{"beat":8.0,"bend":9000},{"beat":13.0,"bend":8192,"pad_y":64}]));
        assert_eq!(json!(l[0].moves), json!([{"to":"pad_x","points":[[8.0,0.1],[14.0,0.9]]},{"to":"fx:u1.mix","points":[[9.0,0.5]]}]));
        // Both takes come, the one named plays, and each placed part has a group of its own.
        let takes = |at: std::ops::Range<usize>| l[at].iter().map(|l| (l.take, l.active, l.notes.len())).collect::<Vec<_>>();
        assert_eq!(takes(1..3), [(Some(1.), Some(false), 1), (Some(2.), Some(true), 2)]);
        assert_eq!(takes(3..5), [(Some(1.), Some(true), 1), (Some(2.), Some(false), 2)]);
        assert!(l[1].group.is_some() && l[1].group == l[2].group && l[3].group == l[4].group && l[1].group != l[3].group);
        assert_eq!(l[2].moves[0].points, [[0., 0.2]]);
        // A take with no note in the range stays behind; one alone is a plain part.
        assert_eq!((l[5].group, l[5].take, l[5].notes.len()), (None, None, 1));
        // Copied from its middle, a part starts at the value it had there.
        assert_eq!(l[6].span, Some([20., 24.]));
        assert_eq!(l[6].wheel_at(20.).unwrap().bend, 9000);
        assert!((l[6].moves[0].at(20.).unwrap() - (0.1 + 0.8 * 4. / 6.)).abs() < 1e-9);
        assert_eq!(l[6].notes[0].velocity, 0.25);
        assert_eq!(l.len(), 7);
    }

    #[test]
    fn automation_in_a_copy_is_ordered_validated_and_independent() {
        let source = json!({"tempo":100,"song_mix":{},"document":{"version":2,"length":8,
            "instruments":["glass","glass"],"layers":[{"track":0,"span":[0,8],
            "notes":[{"id":1,"beat":0,"duration":1,"midi":60,"velocity":0.7}]}]}});
        let mut args = json!({"name":"Test","bars":4,"parts":[{"start_bar":1,"bars":2,"track":0,"source_layer":0}],
            "automation":[
                {"kind":"fade_in","strip":"master","start":0,"end":4},
                {"kind":"fade_out","strip":"master","start":12,"end":16},
                {"kind":"duck","strip":"track0","start":4,"end":8},
                {"kind":"volume","strip":"drums","points":[[0,0],[4,1]]}
            ]});
        let result = compose(&source,&args).unwrap();
        assert_eq!(result["version"],8);
        let lanes = &result["racks"]["volume"];
        assert_eq!(lanes["master"], json!([[0.,0.],[4.,1.],[12.,1.],[16.,0.]]));
        assert_eq!(lanes["drums"],json!([[0.,0.],[4.,1.]]));
        assert_eq!(lanes["track0"][1][0],4.5);
        assert!(source["document"].get("racks").is_none());
        args["automation"][2]["strip"] = json!("track5");
        assert!(compose(&source,&args).is_err());
        args["automation"][2] = json!({"kind":"duck","strip":"track1","start":15,"end":17});
        assert!(compose(&source,&args).is_err());
    }
}
