use super::{file_path, object, Ctx, Output, Tool};
use crate::error::ToolResult;
use serde_json::{json, Value};

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "analyze_drum_reference",
        title: "Transcribe drums from a reference",
        description: "Estimate editable kick, snare and hi-hat hits from a local recording, including MP3 on macOS. Omit the start to find a rhythmic passage near the beginning, or specify a downbeat. Provide the reference tempo if known. Returns an approximate one- to four-bar pattern for put_song_drums, without importing audio or editing the song.",
        schema: || object(json!({
            "path": file_path("Local path to the reference audio on the computer running NOTE MCP."),
            "start_seconds": {"type":"number","minimum":0,"description":"Downbeat of the desired passage in seconds. Omit to search for a rhythmic passage in the first minute, subject to the configured analysis limit."},
            "bars": {"type":"integer","minimum":1,"maximum":4,"description":"Number of 4/4 bars to transcribe on the sixteenth-note grid (default 1)."},
            "bpm": {"type":"number","minimum":40,"maximum":240,"description":"Reference tempo; omit to estimate it from the recording. Applying a pattern plays it at the song tempo."}
        }), &["path"]),
        read_only: true,
        destructive: false,
        idempotent: true,
        long: true,
        run: analyze,
    }]
}

fn analyze(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let file = super::render::input_file(args, "path")?;
    let job = json!({
        "job": "drum_reference", "path": file, "limits": super::render::limits(ctx),
        "start_seconds": args["start_seconds"],
        "bars": args["bars"].as_u64().unwrap_or(1), "bpm": args["bpm"],
    });
    let result = crate::worker::run(&job, ctx.config.limits.analyze_timeout, ctx.cancel, ctx.progress)?;
    let pattern = &result["pattern"];
    let hits = pattern["hits"].as_array().map_or(0, Vec::len);
    let bpm = result["bpm"].as_f64().unwrap_or_default();
    Ok(Output::new(format!("Estimated {hits} drum hits at {bpm:.1} BPM. Review the pattern and its limitations before applying it to the open song."), result))
}
