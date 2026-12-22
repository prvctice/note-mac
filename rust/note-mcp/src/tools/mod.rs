//! The tools: each has a name, a JSON Schema for its arguments (checked
//! before it runs), MCP annotations and a handler that calls the format
//! (`note-instrument`) or the lab (`note-instrument-lab`).
mod capture;
mod arrangement;
mod sequence;
mod drums;
mod reference_drums;
mod chains;
mod characters;
mod instruments;
pub(crate) mod mastering;
mod patch;
mod render;
pub(crate) mod skills;
mod song;

use crate::config::Config;
use crate::error::{ToolError, ToolResult};
use crate::library::Library;
use crate::scratch::Scratch;
use note_instrument::{apply_character, compile, ApplyMode};
use note_instrument_lab::render::{migrated_piano, Definition};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// What a handler has to work with.
pub struct Ctx<'a> {
    pub config: &'a Config,
    pub library: &'a Library,
    pub scratch: &'a Scratch,
    /// The negotiated MCP protocol version.
    pub protocol: &'a str,
    pub cancel: &'a AtomicBool,
    /// Progress for long calls (a no-op without a progress token).
    pub progress: &'a mut dyn FnMut(&str),
}

/// A handler's answer: plain words first, then the data.
pub struct Output {
    pub summary: String,
    pub data: Value,
    /// A WAV to return as MCP audio content.
    pub audio: Option<PathBuf>,
}
impl Output {
    pub fn new(summary: impl Into<String>, data: Value) -> Self {
        Self {
            summary: summary.into(),
            data,
            audio: None,
        }
    }
}

pub type Handler = fn(&mut Ctx, &Value) -> ToolResult<Output>;

pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    /// Runs in a worker process (renders, analysis, fits).
    pub long: bool,
    pub run: Handler,
}
impl Tool {
    pub fn input_schema(&self) -> Value {
        (self.schema)()
    }
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": self.input_schema(),
            "annotations": {
                "title": self.title,
                "readOnlyHint": self.read_only,
                "destructiveHint": self.destructive,
                "idempotentHint": self.idempotent,
                "openWorldHint": false,
            },
        })
    }
}

/// Every tool, in the order `tools/list` gives them.
pub fn all() -> Vec<Tool> {
    let mut tools = Vec::new();
    tools.extend(skills::tools());
    tools.extend(instruments::tools());
    tools.extend(characters::tools());
    tools.extend(render::tools());
    tools.extend(song::tools());
    tools.extend(capture::tools());
    tools.extend(chains::tools());
    tools.extend(drums::tools());
    tools.extend(reference_drums::tools());
    tools.extend(arrangement::tools());
    tools.push(sequence::tool());
    tools.push(mastering::tool());
    tools
}

// ------------------------------------------------------- shared schemas

pub fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": properties, "required": required})
}
pub fn instrument_id(description: &str) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 64, "description": description})
}
pub fn file_path(description: &str) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 4096, "description": description})
}
pub fn axes(description: &str) -> Value {
    json!({"type": "object", "additionalProperties": false, "description": description,
           "properties": {"x": {"type": "number", "minimum": 0, "maximum": 1},
                          "y": {"type": "number", "minimum": 0, "maximum": 1}}})
}
pub fn definition_schema() -> Value {
    json!({"type": ["object", "string"], "description": "A note.instrument/1 definition, as a JSON object or JSON text (see list_blocks for the schema and the built-ins for worked examples)."})
}
pub fn character_ref() -> Value {
    json!({"type": ["string", "object"], "description": "A character: the id of a shipped or library character (list_characters), or a note.character/1 document inline."})
}
/// The controls a render or a parameter listing plays at.
pub fn controls_schema() -> Value {
    json!({"type": "object", "additionalProperties": false,
    "description": "The sound's controls. They override the phrase's own controls.",
    "properties": {
        "attitude": axes("The attitude's 2D control: x clean (0) to worn (1), y gentle (0) to pushed (1)."),
        "environment": axes("The environment's 2D control: x close (0) to far (1), y small (0) to vast (1)."),
        "macros": {"type": "object", "additionalProperties": {"type": "number"}, "description": "Macro values by name (describe_parameters lists them)."},
        "parameters": {"type": "object", "additionalProperties": {"type": "number"}, "description": "Chain parameters set directly by id (attitude.deck.wow ...); each overrides its axis mapping."},
        "variation": {"type": "string", "maxLength": 64, "description": "A named variation of the definition."},
        "attack": {"type": "number", "minimum": 0, "maximum": 10},
        "release": {"type": "number", "minimum": 0, "maximum": 30},
        "brightness": {"type": "number", "minimum": 0, "maximum": 4},
        "reverb": {"type": "number", "minimum": 0, "maximum": 1, "description": "The song room's send (0 by default); instruments with their own environment skip the song room."}
    }})
}
pub fn try_characters_schema() -> Value {
    json!({"type": "array", "maxItems": 4,
        "description": "Characters to try on for this call only, applied in order (nothing is written).",
        "items": {"type": "object", "additionalProperties": false, "required": ["character"],
                  "properties": {"character": character_ref(),
                                 "mode": {"enum": ["replace", "append"], "description": "replace (default) makes the character the field; append adds its blocks after the field's own."}}}})
}
/// The definition sources a render, a comparison or a parameter listing
/// takes: a library or built-in id, or an inline definition.
pub fn source_properties() -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert(
        "instrument".into(),
        instrument_id(
            "A built-in or library instrument id (list_instruments). Give this or definition.",
        ),
    );
    m.insert("definition".into(), definition_schema());
    m.insert(
        "files_from".into(),
        instrument_id("With an inline definition: the library instrument whose folder its sample and impulse files resolve in."),
    );
    m.insert("characters".into(), try_characters_schema());
    m
}

// ------------------------------------------------------ shared helpers

pub fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}
pub fn req_str<'a>(args: &'a Value, key: &str) -> ToolResult<&'a str> {
    opt_str(args, key).ok_or_else(|| ToolError::arg(key, "is required"))
}
pub fn bool_or(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// A JSON document argument (object, or text) as pretty JSON text, within
/// the size limit.
pub fn document_text(ctx: &Ctx, value: &Value, argument: &str) -> ToolResult<String> {
    let parsed = match value {
        Value::String(text) => serde_json::from_str::<Value>(text)
            .map_err(|e| ToolError::at(argument, "$", format!("not valid JSON: {e}")))?,
        v => v.clone(),
    };
    let mut text = serde_json::to_string_pretty(&parsed).expect("JSON value");
    text.push('\n');
    if text.len() > ctx.config.limits.json_bytes {
        return Err(ToolError::arg(
            argument,
            format!(
                "is {} bytes; documents are taken up to {} bytes",
                text.len(),
                ctx.config.limits.json_bytes
            ),
        ));
    }
    Ok(text)
}

/// A definition the builder writes, marked as the builder's (`origin`:
/// the Sound panel lists it under Builder), in `document_text`'s form.
pub fn as_builders(text: &str) -> String {
    let Ok(mut doc) = serde_json::from_str::<Value>(text) else {
        return text.to_owned();
    };
    if let Some(root) = doc.as_object_mut() {
        root.insert("origin".into(), Value::String("builder".into()));
    }
    let mut out = serde_json::to_string_pretty(&doc).expect("JSON value");
    out.push('\n');
    out
}

/// A character argument (id or inline document) as JSON text, and where
/// it came from.
pub fn character_text(ctx: &Ctx, value: &Value, argument: &str) -> ToolResult<(String, String)> {
    match value {
        Value::String(id) => ctx
            .library
            .character(id, argument)
            .map(|(t, o)| (t, o.to_owned())),
        v => {
            let text = document_text(ctx, v, argument)?;
            note_instrument::compile_character(&text)
                .map_err(|e| ToolError::definition(argument, &e))?;
            Ok((text, "inline".into()))
        }
    }
}

pub fn mode(value: Option<&str>) -> ApplyMode {
    match value {
        Some("append") => ApplyMode::Append,
        _ => ApplyMode::Replace,
    }
}

/// What a render, comparison or listing plays.
pub struct Source {
    /// The instrument id (as the definition names it).
    pub id: String,
    /// The definition text, characters applied.
    pub text: String,
    /// A built-in played unmodified (its own built-in voice and bus).
    pub builtin: Option<String>,
    /// Where file zones and impulse paths resolve.
    pub folder: Option<PathBuf>,
    pub tried: Vec<Value>,
}

pub fn source(ctx: &Ctx, args: &Value) -> ToolResult<Source> {
    let (mut text, mut builtin, mut folder, id) =
        match (args.get("instrument"), args.get("definition")) {
            (Some(_), Some(_)) => {
                return Err(ToolError::arg(
                    "definition",
                    "give instrument or definition, not both",
                ))
            }
            (Some(Value::String(id)), None) => {
                let migrated = if ctx.config.samples.as_os_str().is_empty() {
                    migrated_piano(id)
                } else {
                    None
                };
                if let Some(Definition::Json(text)) = migrated {
                    (text, None, None, id.clone())
                } else {
                    let r = ctx.library.resolve(id, "instrument")?;
                    let builtin = matches!(r, crate::library::Resolved::Builtin { stock: false, .. })
                        .then(|| id.clone());
                    (
                        r.effective().to_owned(),
                        builtin,
                        r.folder().map(PathBuf::from),
                        id.clone(),
                    )
                }
            }
            (None, Some(def)) => {
                let text = document_text(ctx, def, "definition")?;
                let compiled =
                    compile(&text).map_err(|e| ToolError::definition("definition", &e))?;
                (text, None, None, compiled.id().to_owned())
            }
            _ => {
                return Err(ToolError::arg(
                    "instrument",
                    "give an instrument id or an inline definition",
                ))
            }
        };
    if let Some(from) = opt_str(args, "files_from") {
        if args.get("definition").is_none() {
            return Err(ToolError::arg(
                "files_from",
                "only goes with an inline definition (a library instrument uses its own folder)",
            ));
        }
        match ctx.library.resolve(from, "files_from")? {
            crate::library::Resolved::Library { folder: f, .. } => folder = Some(f),
            _ => {
                return Err(ToolError::arg(
                    "files_from",
                    "names a built-in, which has no folder",
                ))
            }
        }
    }
    let mut tried = Vec::new();
    if let Some(list) = args.get("characters").and_then(Value::as_array) {
        for (i, item) in list.iter().enumerate() {
            let argument = format!("characters[{i}].character");
            let (character, origin) = character_text(ctx, &item["character"], &argument)?;
            let m = mode(item.get("mode").and_then(Value::as_str));
            text = apply_character(&text, &character, m)
                .map_err(|e| ToolError::definition(&argument, &e))?;
            let c = note_instrument::compile_character(&character).expect("checked");
            tried.push(
                json!({"character": c.id, "field": c.field.name(), "origin": origin,
                              "mode": if m == ApplyMode::Append { "append" } else { "replace" }}),
            );
            builtin = None;
        }
    }
    Ok(Source {
        id,
        text,
        builtin,
        folder,
        tried,
    })
}

/// A lab message `phrase.notes[0].key: ...` as a phrase path error.
pub fn phrase_error(message: String) -> ToolError {
    match message.split_once(": ") {
        Some((at, rest)) if at.starts_with("phrase") => {
            ToolError::at("phrase", format!("${}", &at["phrase".len()..]), rest)
        }
        _ => ToolError::at("phrase", "$", message),
    }
}

/// Where named test phrases live: `<library>/phrases/<name>.json`, beside
/// `chains/` (the app does not read this folder; it only holds what an assistant measures with,
/// kept across sessions).
pub fn phrases_dir(ctx: &Ctx) -> PathBuf {
    ctx.library.root.join("phrases")
}
/// The saved phrases' names, sorted.
pub fn phrase_names(ctx: &Ctx) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(phrases_dir(ctx))
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let stem = n.strip_suffix(".json")?;
                    (!crate::library::hidden(&n)).then(|| stem.to_owned())
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}
fn check_phrase_name(name: &str, argument: &str) -> ToolResult<()> {
    if note_instrument::set::valid_id(name) && name.len() <= 64 {
        Ok(())
    } else {
        Err(ToolError::arg(argument, "a phrase name is 1-64 characters of a-z, 0-9, _ and -, starting with a letter"))
    }
}
/// A saved phrase by name.
fn named_phrase(ctx: &Ctx, name: &str) -> ToolResult<Value> {
    check_phrase_name(name, "phrase")?;
    let path = phrases_dir(ctx).join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).map_err(|_| {
        let names = phrase_names(ctx);
        ToolError::arg(
            "phrase",
            format!(
                "no saved phrase '{name}' ({}); save one with save_phrase on render_phrase",
                if names.is_empty() { "none saved yet".to_owned() } else { format!("saved: {}", names.join(", ")) }
            ),
        )
    })?;
    serde_json::from_str(&text).map_err(|e| ToolError::at("phrase", "$", format!("{}: {e}", path.display())))
}

/// The phrase a call plays: `phrase` (the lab's phrase format, or the
/// name of a saved one) or the `notes` shorthand (one C4 when neither is
/// given), with the call's `controls`, `rate` and `tail` laid over it.
/// With `save_phrase` the phrase (before those overlays) is saved under
/// that name once it parses. Returns the phrase and its parse.
pub fn phrase(ctx: &Ctx, args: &Value) -> ToolResult<(Value, note_instrument_lab::Phrase)> {
    let mut p = match (args.get("phrase"), args.get("notes")) {
        (Some(_), Some(_)) => {
            return Err(ToolError::arg("notes", "give phrase or notes, not both"))
        }
        (Some(Value::String(name)), None) => named_phrase(ctx, name)?,
        (Some(p), None) => p.clone(),
        (None, Some(n)) => {
            // The shorthand fills what a note leaves out.
            let notes: Vec<Value> = n
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|note| {
                            let mut note = note.clone();
                            for (k, v) in [("velocity", 0.8), ("start", 0.0), ("duration", 1.0)] {
                                if note.get(k).is_none() {
                                    note[k] = json!(v);
                                }
                            }
                            note
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({"notes": notes})
        }
        (None, None) => json!({"notes": [{"key": 60, "velocity": 0.8, "start": 0, "duration": 1}]}),
    };
    if !p.is_object() {
        return Err(ToolError::at("phrase", "$", "the phrase is an object"));
    }
    let as_given = p.clone();
    for key in ["rate", "tail"] {
        if let Some(v) = args.get(key) {
            p[key] = v.clone();
        }
    }
    if let Some(Value::Object(c)) = args.get("controls") {
        if !p["controls"].is_object() {
            p["controls"] = json!({});
        }
        for (k, v) in c {
            p["controls"][k] = v.clone();
        }
    }
    let parsed = note_instrument_lab::Phrase::from_value(&p).map_err(phrase_error)?;
    let seconds = parsed.last_release() + parsed.tail;
    if seconds > ctx.config.limits.render_seconds {
        return Err(ToolError::at(
            "phrase",
            "$",
            format!(
                "plays {seconds:.1} s (last release plus tail); renders are capped at {:.0} s",
                ctx.config.limits.render_seconds
            ),
        ));
    }
    if let Some(name) = opt_str(args, "save_phrase") {
        check_phrase_name(name, "save_phrase")?;
        note_instrument_lab::Phrase::from_value(&as_given).map_err(phrase_error)?;
        let mut text = serde_json::to_string_pretty(&as_given).expect("JSON value");
        text.push('\n');
        ctx.library.write_atomic(&phrases_dir(ctx), &format!("{name}.json"), text.as_bytes())?;
    }
    Ok((p, parsed))
}

pub fn round(x: f64, digits: i32) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    let s = 10f64.powi(digits);
    json!((x * s).round() / s)
}
