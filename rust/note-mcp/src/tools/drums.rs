use super::{object, Ctx, Output, Tool};
use crate::error::{ToolError, ToolResult};
use serde_json::{json, Map, Value};

pub(super) fn guard_properties() -> Map<String, Value> {
    json!({
        "session":{"type":"string","minLength":1,"maxLength":48,"description":"Running NOTE session from the last live song read."},
        "song_id":{"type":"string","minLength":1,"maxLength":128,"description":"The open song id returned by that read."},
        "revision":{"type":"integer","minimum":0,"description":"The exact song revision returned by that read."}
    }).as_object().unwrap().clone()
}
pub(super) fn call(tool: &str, args: &Value) -> ToolResult<Value> {
    #[cfg(unix)]
    return note_core::agent_socket::call(&super::song::support_dir()?, tool, args)
        .map_err(ToolError::new);
    #[cfg(not(unix))]
    {
        let _ = (tool, args);
        Err(ToolError::new("Live song editing requires NOTE on macOS."))
    }
}
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name:"get_song_drums", title:"Read the open song’s drums",
            description:"Read the live song id and revision, tempo, kit, voice order, active pattern, drum arrangement and the full editable lanes of the selected or requested slot. Use the returned session, song_id and revision for a guarded put_song_drums.",
            schema:|| object(json!({"slot":{"type":"integer","minimum":0,"maximum":127,"description":"Optional zero-based pattern slot, A1=0."}}),&[]),
            read_only:true, destructive:false, idempotent:true, long:false,
            run:|_:&mut Ctx, args| Ok(Output::new("The open song’s editable drums.", call("get_song_drums", args)?)),
        },
        Tool {
            name:"put_song_drums", title:"Place an editable drum pattern in the open song",
            description:"Place the given hits in a fresh editable drum pattern and save the open song. Pattern mode selects it; Song mode appends it to the chain. Optional start_bar places it across the specified bars and switches to Song mode. Prior patterns remain available, song tempo and kit stay as set, and one Undo reverses the placement. Read the song again after a stale revision or an uncertain receipt.",
            schema:|| {
                let mut properties = guard_properties();
                let hit = object(json!({
                    "voice":{"type":"integer","minimum":0,"maximum":11,"description":"Index in get_song_drums voices: kick 0, snare 2, closed hat 4."},
                    "step":{"type":"integer","minimum":0,"maximum":63,"description":"Zero-based sixteenth in the pattern."},
                    "velocity":{"type":"number","minimum":0,"maximum":1},
                    "nudge":{"type":"integer","minimum":-230,"maximum":230,"description":"Timing offset in 1/240 of a sixteenth."}
                }), &["voice","step"]);
                properties.insert("pattern".into(), object(json!({
                    "length":{"type":"integer","minimum":1,"maximum":64},
                    "name":{"type":"string","minLength":1,"maxLength":24},
                    "hits":{"type":"array","minItems":1,"maxItems":768,"items":hit}
                }), &["length","hits"]));
                properties.insert("start_bar".into(), json!({"type":"integer","minimum":1,"maximum":1024,"description":"One-based first bar. Existing assignments in the placed range are replaced."}));
                object(Value::Object(properties), &["session","song_id","revision","pattern"])
            },
            read_only:false, destructive:true, idempotent:false, long:false,
            run:|_:&mut Ctx, args| Ok(Output::new("Placed and saved the editable drum pattern.", call("put_song_drums", args)?)),
        },
        Tool {
            name: "edit_song_drum_steps",
            title: "Edit hits in an existing drum pattern",
            description: "Move, remove, insert or change hits in an existing pattern of the live song. Get its hits with get_song_drums first. A move retains every untouched property of the hit and requires an empty destination. Changes are applied in order, committed together and saved as one undo step. Slot is zero-based and defaults to the selected pattern; each change names zero-based voice and step. Editing a pattern updates every bar that uses it.",
            schema: step_edit_schema,
            read_only: false,
            destructive: true,
            idempotent: false,
            long: false,
            run: |_, args| Ok(Output::new("The drum step edits were processed and saved.", call("edit_song_drum_steps", args)?)),
        },
    ]
}

fn step_edit_schema() -> Value {
    let change = object(
        json!({
            "voice": {"type":"integer","minimum":0,"maximum":11},
            "step": {"type":"integer","minimum":0,"maximum":63},
            "move_to": {"type":"integer","minimum":0,"maximum":63},
            "velocity": {"type":"number","minimum":0,"maximum":1},
            "nudge": {"type":"integer","minimum":-230,"maximum":230},
            "probability": {"type":"integer","minimum":0,"maximum":100},
            "ratchet": {"type":"integer","minimum":1,"maximum":8},
            "remove": {"type":"boolean"}
        }),
        &["voice", "step"],
    );
    let mut properties = guard_properties();
    properties.insert(
        "slot".into(),
        json!({"type":"integer","minimum":0,"maximum":127}),
    );
    properties.insert(
        "changes".into(),
        json!({"type":"array","minItems":1,"maxItems":768,"items":change}),
    );
    object(
        Value::Object(properties),
        &["session", "song_id", "revision", "changes"],
    )
}
