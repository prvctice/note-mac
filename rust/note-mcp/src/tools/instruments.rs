//! Blocks, instruments in the library and the built-ins, and their
//! parameters.
use super::{
    as_builders, bool_or, document_text, file_path, instrument_id, object, opt_str, req_str, Ctx, Output, Tool,
};
use crate::error::{ToolError, ToolResult};
use crate::library::{self, field_file, Library, Resolved, CAPTURE, DEFINITION, REPLACE};
use crate::util::base64_decode;
use note_instrument::library::Candidate;
use note_instrument::{compile, Family, Field};
use note_instrument_lab::{render as lab_render, Phrase};
use serde_json::{json, Value};

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_blocks",
            title: "List blocks",
            description: "The building blocks of an instrument and its chains. Gives the voice families (each one's allowed sources, source-slot limit, chain blocks and their required order, read from the engine itself, and every source type's fields, partials and bowed included; for the resonator family, the piano, what it is for, how to start one from note-piano and every parameter a definition may shape with its range and default), the chain block catalog (every attitude and environment block with its options and each parameter's unit, range, default and glide), the three fields and their axes, the voice and bus budgets, the shipped characters and the built-in instruments. With include_schemas, also the full JSON Schemas of note.instrument/1 (voice sources, processors, envelopes, modulators, controls) and note.character/1. Read this before writing a definition or a chain.",
            schema: || {
                object(
                    json!({"include_schemas": {"type": "boolean", "description": "Include the full instrument and character JSON Schemas (large; default false)."}}),
                    &[],
                )
            },
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: list_blocks,
        },
        Tool {
            name: "list_instruments",
            title: "List instruments",
            description: "Every instrument, each with app: the exact name the desktop app's Sound panel shows it under and whether it shows it at all (and for an older built-in, the stock instrument it opens as). The stock instruments the Sound panel lists under System (note-piano 'Piano', note-electric-piano ...: read-only; render, compare and copy them by id), the nine older read-only built-ins and the library's instruments (the folder the desktop app watches), each with its name, family, description, words and the three fields (what it is; its attitude and environment with their words, description and axes), macros, variations and cost. Library folders that do not load are listed with the problem and its JSON path.",
            schema: || object(json!({}), &[]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: list_instruments,
        },
        Tool {
            name: "get_instrument",
            title: "Get an instrument",
            description: "One instrument's definition (note.instrument/1 JSON). For a library instrument also the effective definition the app plays (definition.json with the folder's attitude.json / environment.json applied), the folder characters, its files and the capture fit report when it was captured. Built-ins are read-only examples: copy one, change it and put it under a new id.",
            schema: || object(json!({"id": instrument_id("A built-in or library instrument id.")}), &["id"]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: get_instrument,
        },
        Tool {
            name: "put_instrument",
            title: "Put an instrument",
            description: "Write an instrument into the library as instruments/<id>/definition.json, where the running app picks it up and swaps it in live. The definition is validated first (errors name the JSON path), then written atomically: sample WAVs first, each through a temporary file and a rename, then definition.json last, so the app never sees a half-written file. Samples are WAVs the definition names (file zones, impulse paths), copied from a local path or given as base64. Built-in ids are reserved, and an id the library already has is refused unless overwrite is true. A folder's attitude.json / environment.json replace those fields when the app loads it; drop_folder_characters removes them so the definition's own fields play.",
            schema: || {
                object(
                    json!({
                        "definition": super::definition_schema(),
                        "id": instrument_id("Optional; must equal the definition's id."),
                        "samples": {"type": "array", "maxItems": 256,
                            "description": "Recordings the definition names, written into its folder before the definition.",
                            "items": {"type": "object", "additionalProperties": false, "required": ["file"],
                                "properties": {
                                    "file": {"type": "string", "minLength": 1, "maxLength": 200, "description": "The relative name the definition uses (samples/c4.wav)."},
                                    "from": file_path("A local WAV file to copy."),
                                    "wav_base64": {"type": "string", "description": "The WAV's bytes in base64 (small files)."}
                                }}},
                        "drop_folder_characters": {"type": "array", "maxItems": 2, "items": {"enum": ["attitude", "environment"]},
                            "description": "Remove the folder's attitude.json / environment.json so this definition's own fields play."},
                        "overwrite": {"type": "boolean", "description": "Replace the library instrument that has this id; the old one goes to the Mac's Trash (default false)."},
                        "prune_samples": {"type": "boolean", "description": "Remove files under samples/ the definition no longer names (default false)."}
                    }),
                    &["definition"],
                )
            },
            read_only: false,
            destructive: true,
            idempotent: true,
            long: false,
            run: put_instrument,
        },
        Tool {
            name: "validate_instrument",
            title: "Validate an instrument",
            description: "Check a definition exactly as put_instrument does (the format, the id, the app's own library check against the folder it would go in) and write nothing. Errors name the JSON path, as put_instrument's do. Use it while iterating instead of writing files on disk.",
            schema: || {
                object(
                    json!({
                        "definition": super::definition_schema(),
                        "id": instrument_id("Optional; must equal the definition's id."),
                    }),
                    &["definition"],
                )
            },
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: validate_instrument,
        },
        Tool {
            name: "patch_instrument",
            title: "Patch an instrument",
            description: "Change a library instrument without resending it: a JSON Patch (RFC 6902, an array of {op, path, value}: add, remove, replace, move, copy, test; paths like /attitude/chain/1/hiss_db) or a merge patch (RFC 7396, an object merged into the definition; null removes a key). The result is checked as put_instrument checks it and only then written, atomically, so the running app never sees a broken definition; a refused patch changes nothing and names the JSON path. Before the first change to an instrument, a copy of it goes to the Mac's Trash. validate_only checks without writing.",
            schema: || {
                object(
                    json!({
                        "id": instrument_id("A library instrument id."),
                        "patch": {"type": ["array", "object"], "description": "A JSON Patch (array of operations) or a merge patch (object)."},
                        "validate_only": {"type": "boolean", "description": "Check the patched definition and return it; write nothing (default false)."}
                    }),
                    &["id", "patch"],
                )
            },
            read_only: false,
            destructive: true,
            idempotent: false,
            long: false,
            run: patch_instrument,
        },
        Tool {
            name: "remove_instrument",
            title: "Remove an instrument",
            description: "Remove a library instrument: its folder moves to the Mac's Trash, so the app drops it at once and the person can still put it back. Built-ins cannot be removed.",
            schema: || object(json!({"id": instrument_id("A library instrument id.")}), &["id"]),
            read_only: false,
            destructive: true,
            idempotent: false,
            long: false,
            run: remove_instrument,
        },
        Tool {
            name: "describe_parameters",
            title: "Describe parameters",
            description: "Every addressable chain parameter of an instrument (ChainControls::describe): stable id (field.block.name), block, unit, range, default (the mapping at the default axes), the value at the given axes, macros and overrides, whether the axes or macros map it, and whether it is overridden; plus the fields' words, descriptions and axes, the macros and the variations. Use the ids in controls.parameters to set a knob directly.",
            schema: || {
                let mut p = super::source_properties();
                p.insert("controls".into(), super::controls_schema());
                json!({"type": "object", "additionalProperties": false, "properties": p})
            },
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: describe_parameters,
        },
    ]
}

fn list_blocks(_ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let mut v = note_instrument_lab::list_blocks();
    let catalog = v["chain_block_catalog"].clone();
    v["voice_families"] = crate::families::voice_families();
    let families: Vec<String> = v["voice_families"]["families"]
        .as_array()
        .map(|f| {
            f.iter()
                .map(|f| {
                    let list = |k: &str| {
                        f[k].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                    };
                    let mut parts = vec![format!(
                        "{} (e.g. {})",
                        f["family"].as_str().unwrap_or("?"),
                        list("examples").unwrap_or_default()
                    )];
                    if let Some(s) = list("sources") {
                        parts.push(format!("sources {s}"));
                    }
                    if let Some(n) = f["source_slots"].as_u64() {
                        parts.push(format!("{n} source slots in all"));
                    }
                    if let Some(c) = list("chain_blocks") {
                        parts.push(format!("chain blocks {c}"));
                    }
                    if let Some(r) = f["rules"].as_array().filter(|r| !r.is_empty()) {
                        parts.push(r.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; "));
                    }
                    if let Some(u) = f["use"].as_str() {
                        parts.push(format!("for {u}"));
                    }
                    if let Some(start) = f["start_from"].as_str() {
                        parts.push(format!("start one: {start}"));
                    }
                    if let Some(ps) = f["parameters"].as_array() {
                        parts.push(format!(
                            "it shapes {}",
                            ps.iter()
                                .map(|p| format!("{} {}", p["name"].as_str().unwrap_or("?"), p["range"].as_str().unwrap_or("")))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    if let Some(fixed) = f["fixed"].as_str() {
                        parts.push(format!("fixed: {fixed}"));
                    }
                    parts.join(": ")
                })
                .collect()
        })
        .unwrap_or_default();
    if !bool_or(args, "include_schemas", false) {
        let o = v.as_object_mut().expect("object");
        o.remove("schema");
        o.remove("character_schema");
    }
    let blocks: Vec<String> = catalog["blocks"]
        .as_array()
        .map(|b| {
            b.iter()
                .map(|b| {
                    format!(
                        "{} [{}] ({})",
                        b["block"].as_str().unwrap_or_default(),
                        b["types"].as_array().map_or(String::new(), |t| t
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("/")),
                        b["fields"].as_array().map_or(String::new(), |f| f
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", "))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Output::new(
        format!(
            "Format {}. Voice families (a voice's first source picks one; voice_families has every source's fields, partials and bowed included): {}. Chain blocks: {}. A voice costs at most {} units, a bus chain at most {}.",
            v["format"].as_str().unwrap_or_default(),
            families.join(" | "),
            blocks.join("; "),
            v["budget_units"],
            v["bus_budget_units"],
        ),
        v,
    ))
}

fn list_instruments(ctx: &mut Ctx, _args: &Value) -> ToolResult<Output> {
    let listed = |id: &str, source: &str| {
        let mut v = library::info(&compile(source).expect("bundled definition"), true);
        v["app"] = library::app_listing(id);
        v
    };
    let builtins: Vec<Value> = note_instrument::BUNDLED.iter().map(|(id, s)| listed(id, s)).collect();
    let stock: Vec<Value> = note_instrument::SUITE.iter().map(|(id, s)| listed(id, s)).collect();
    let lib = ctx.library.list_instruments();
    let names = |list: &[Value]| -> String {
        list.iter()
            .map(|v| {
                let id = v["id"].as_str().unwrap_or("?");
                if v["status"] == "invalid" {
                    format!("{id} (does not load)")
                } else {
                    id.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let shown = |list: &[Value]| -> String {
        list.iter()
            .map(|v| format!("{} ({})", v["app"]["name"].as_str().unwrap_or("?"), v["id"].as_str().unwrap_or("?")))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let opens: Vec<String> = builtins
        .iter()
        .map(|v| match v["app"]["opens_as"]["name"].as_str() {
            Some(n) => format!("{} opens as {n}", v["id"].as_str().unwrap_or("?")),
            None => format!("{} is not shown", v["id"].as_str().unwrap_or("?")),
        })
        .collect();
    Ok(Output::new(
        format!(
            "What the person sees in the desktop app's Sound panel (System folder), by the names it shows: {}. \
             The older built-ins are not shown there ({}); use the names above with the person. \
             Built-ins (read-only): {}. Library ({}, Builder and Custom folders): {}.",
            shown(&stock),
            opens.join(", "),
            names(&builtins),
            ctx.library.instruments.display(),
            if lib.is_empty() {
                "empty".to_owned()
            } else {
                names(&lib)
            }
        ),
        json!({
            "library": ctx.library.instruments.display().to_string(),
            "characters_folder": ctx.library.characters.display().to_string(),
            "stock": stock,
            "builtins": builtins,
            "instruments": lib,
            "names_note": "each entry's app.name is the exact name the app shows (null and app.shown false when the app does not show it; app.opens_as says what it opens on). Stock instruments (note-piano ...) are read-only like the built-ins: render, compare and copy them by id",
        }),
    ))
}

fn get_instrument(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let id = req_str(args, "id")?;
    let resolved = ctx.library.resolve(id, "id")?;
    let compiled = compile(resolved.effective()).expect("resolved definitions compile");
    let mut info = library::info(&compiled, matches!(resolved, Resolved::Builtin { .. }));
    match &resolved {
        Resolved::Builtin { .. } => info["app"] = library::app_listing(id),
        Resolved::Library { .. } => {
            info["app"] = library::library_listing(&compiled);
            info["live"] = library::live_status(&ctx.library.root, id);
        }
    }
    let parse = |t: &str| serde_json::from_str::<Value>(t).unwrap_or(Value::Null);
    match &resolved {
        Resolved::Builtin { source, stock } => Ok(Output::new(
            format!(
                "{} ({}): a read-only {}. In the app: {}. {}",
                info["name"].as_str().unwrap_or(id),
                info["family"].as_str().unwrap_or_default(),
                if *stock { "stock instrument" } else { "built-in" },
                if info["app"]["shown"] == true {
                    format!("'{}' in {}", info["app"]["name"].as_str().unwrap_or_default(), info["app"]["where"].as_str().unwrap_or_default())
                } else {
                    info["app"]["note"].as_str().unwrap_or("not shown").to_owned()
                },
                copy_advice(&compiled)
            ),
            json!({"id": id, "builtin": true, "info": info, "definition": parse(source)}),
        )),
        Resolved::Library {
            folder,
            source,
            effective,
            ..
        } => {
            let mut folder_characters = serde_json::Map::new();
            for field in [Field::Attitude, Field::Environment] {
                if let Some(t) = ctx.library.read_text(&folder.join(field_file(field)))? {
                    folder_characters.insert(field.name().into(), parse(&t));
                }
            }
            let capture = ctx
                .library
                .read_text(&folder.join(CAPTURE))
                .ok()
                .flatten()
                .map(|t| parse(&t)["fit"].clone());
            let files = Library::files(folder);
            Ok(Output::new(
                format!(
                    "{} ({}), library instrument in {}: {} file{}{}.",
                    info["name"].as_str().unwrap_or(id),
                    info["family"].as_str().unwrap_or_default(),
                    folder.display(),
                    files.len(),
                    if files.len() == 1 { "" } else { "s" },
                    if folder_characters.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "; the folder's {} replace the definition's fields",
                            folder_characters
                                .keys()
                                .map(|k| format!("{k}.json"))
                                .collect::<Vec<_>>()
                                .join(" and ")
                        )
                    }
                ),
                json!({
                    "id": id,
                    "builtin": false,
                    "folder": folder.display().to_string(),
                    "info": info,
                    "definition": parse(source),
                    "effective": if effective == source { Value::Null } else { parse(effective) },
                    "folder_characters": folder_characters,
                    "files": files.iter().map(|(f, b)| json!({"file": f, "bytes": b})).collect::<Vec<_>>(),
                    "capture_fit": capture,
                }),
            ))
        }
    }
}

/// What copying a built-in can give the library: the app plays a library
/// instrument only from its own recordings, and no custom organ.
fn copy_advice(compiled: &note_instrument::CompiledInstrument) -> &'static str {
    if compiled.family() == Family::Tonewheel && compiled.cabinet_profile().is_some() {
        "A library copy of it cannot play as it is: the scanner_chorus and rotary_cabinet bus \
         blocks are the built-in Organ's own. Drop them and put a rotary block in the attitude \
         (as the stock Organ, note-organ, does); then it plays live."
    } else if compiled
        .sample_set()
        .is_some_and(|s| s != note_instrument::FILE_SET)
    {
        "This legacy definition names an external piano bank. A \
         library copy must name its own file zones (samples it carries, e.g. from \
         capture_instrument), or it will not play."
    } else {
        "Copy it, change it and put it under a new id."
    }
}

fn put_instrument(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let text = as_builders(&document_text(ctx, &args["definition"], "definition")?);
    put_checked(ctx, args, text, Write::Put)
}

/// `validate_instrument`: put_instrument's every check, nothing written.
fn validate_instrument(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let text = as_builders(&document_text(ctx, &args["definition"], "definition")?);
    put_checked(ctx, args, text, Write::Nothing)
}

/// `patch_instrument`: the library definition with a JSON Patch (RFC 6902,
/// an array) or a merge patch (RFC 7396, an object) applied, checked as
/// put_instrument checks it, and only then written (atomically).
fn patch_instrument(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let id = req_str(args, "id")?;
    let source = match ctx.library.resolve(id, "id")? {
        Resolved::Library { source, .. } => source,
        Resolved::Builtin { .. } => {
            return Err(ToolError::arg(
                "id",
                format!("'{id}' is a built-in, which is read-only: copy it under a new id with put_instrument"),
            ))
        }
    };
    let mut doc: Value = serde_json::from_str(&source)
        .map_err(|e| ToolError::new(format!("{id}'s definition.json is not JSON: {e}")))?;
    let patch = &args["patch"];
    let operations = super::patch::apply(&mut doc, patch)?;
    if doc["id"].as_str() != Some(id) {
        return Err(ToolError::at("patch", "$", format!("the patch changes the definition's id; it must stay '{id}'")));
    }
    let text = document_text(ctx, &doc, "patch")?;
    let validate = bool_or(args, "validate_only", false);
    let write = if validate { Write::Nothing } else { Write::Change };
    let mut out = put_checked(ctx, &json!({"id": id}), text, write)?;
    out.summary = format!(
        "{} {operations} {} to '{id}'. {}",
        if validate { "Checked" } else { "Applied" },
        if operations == 1 { "change" } else { "changes" },
        out.summary
    );
    out.data["patched"] = json!(operations);
    if validate {
        out.data["definition"] = doc;
    }
    Ok(out)
}

/// What `put_checked` does once the definition has passed.
#[derive(Clone, Copy, PartialEq)]
enum Write {
    Nothing,
    /// A new instrument, or with `overwrite` one in place of another.
    Put,
    /// The instrument that has the id, changed.
    Change,
}
/// put_instrument's checks on `text`, then its writes.
fn put_checked(ctx: &mut Ctx, args: &Value, text: String, write: Write) -> ToolResult<Output> {
    let compiled = compile(&text).map_err(|e| ToolError::definition("definition", &e))?;
    let id = compiled.id().to_owned();
    if let Some(given) = opt_str(args, "id") {
        if given != id {
            return Err(ToolError::arg(
                "id",
                format!("is '{given}' but the definition's id is '{id}'; they must match"),
            ));
        }
    }
    Library::check_instrument_id(&id, "definition.id")
        .map_err(|e| ToolError::at("definition", "$.id", e.message))?;
    let folder = ctx.library.instrument_dir(&id);
    let existed = folder.join(DEFINITION).is_file();
    if write == Write::Put && existed && !bool_or(args, "overwrite", false) {
        return Err(ToolError::arg("overwrite", format!("the library already has '{id}': {REPLACE}")));
    }
    let dropped: Vec<Field> = args
        .get("drop_folder_characters")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|f| {
                    if f == "attitude" {
                        Field::Attitude
                    } else {
                        Field::Environment
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    // What the app will play: the folder's remaining characters over the
    // new definition, with the uploads over the folder's recordings.
    let (attitude, environment) = Library::folder_characters(&folder)?;
    let keep = |field: Field, text: Option<String>| text.filter(|_| !dropped.contains(&field));
    let attitude = keep(Field::Attitude, attitude);
    let environment = keep(Field::Environment, environment);
    let kept: Vec<Field> = [
        (Field::Attitude, attitude.is_some()),
        (Field::Environment, environment.is_some()),
    ]
    .into_iter()
    .filter_map(|(f, k)| k.then_some(f))
    .collect();
    let needed = |compiled: &note_instrument::CompiledInstrument| -> Vec<String> {
        let mut files: Vec<String> = compiled
            .sample_zones()
            .map(|z| z.iter().map(|z| z.file.clone()).collect())
            .unwrap_or_default();
        if let Some(chain) = compiled.chain() {
            files.extend(chain.impulse_paths().into_iter().map(String::from));
        }
        files
    };

    // Uploads: only files the definition names (so their names passed the
    // format's path rule); the check below reads them as the app will.
    let mut uploads: Vec<(String, Vec<u8>)> = Vec::new();
    if let Some(list) = args.get("samples").and_then(Value::as_array) {
        let mut names = needed(&compiled);
        if let Ok(e) = compile(&{
            let mut effective = text.clone();
            for c in attitude.iter().chain(environment.iter()) {
                if let Ok(applied) = note_instrument::apply_character(
                    &effective,
                    c,
                    note_instrument::ApplyMode::Replace,
                ) {
                    effective = applied;
                }
            }
            effective
        }) {
            names.extend(needed(&e));
        }
        for (i, s) in list.iter().enumerate() {
            let file = s["file"].as_str().unwrap_or_default().to_owned();
            if !names.contains(&file) {
                names.sort();
                names.dedup();
                return Err(ToolError::arg(
                    &format!("samples[{i}].file"),
                    format!(
                        "the definition names no zone or impulse file '{file}' (it names: {})",
                        names.join(", ")
                    ),
                ));
            }
            let bytes = match (
                s.get("from").and_then(Value::as_str),
                s.get("wav_base64").and_then(Value::as_str),
            ) {
                (Some(from), None) => {
                    let meta = std::fs::metadata(from).map_err(|e| {
                        ToolError::arg(&format!("samples[{i}].from"), format!("{from}: {e}"))
                    })?;
                    if !meta.is_file() || meta.len() > ctx.config.limits.sample_bytes {
                        return Err(ToolError::arg(
                            &format!("samples[{i}].from"),
                            format!(
                                "{from} is not a file of at most {} MiB",
                                ctx.config.limits.sample_bytes >> 20
                            ),
                        ));
                    }
                    std::fs::read(from).map_err(|e| {
                        ToolError::arg(&format!("samples[{i}].from"), format!("{from}: {e}"))
                    })?
                }
                (None, Some(b64)) => base64_decode(b64)
                    .map_err(|e| ToolError::arg(&format!("samples[{i}].wav_base64"), e))?,
                _ => {
                    return Err(ToolError::arg(
                        &format!("samples[{i}]"),
                        "give from (a local file) or wav_base64, one of them",
                    ))
                }
            };
            uploads.push((file, bytes));
        }
    }
    // The app's own check, on exactly what the folder will hold.
    let candidate = Candidate {
        id: &id,
        definition: Some(&text),
        attitude: attitude.as_deref(),
        environment: environment.as_deref(),
    };
    let views: Vec<(&str, &[u8])> = uploads
        .iter()
        .map(|(f, b)| (f.as_str(), b.as_slice()))
        .collect();
    let playable = Library::check_candidate(&folder, &candidate, &views)?;
    let effective_compiled = playable.compiled;
    let needed: Vec<String> = needed(&effective_compiled);
    if write == Write::Nothing {
        let info = library::info(&effective_compiled, false);
        let replaces: Vec<String> = kept
            .iter()
            .filter(|f| compiled.chain().is_some_and(|c| c.field(**f).is_some()))
            .map(|f| format!("the folder's {} would replace this definition's {}", field_file(*f), f.name()))
            .collect();
        return Ok(Output::new(
            format!(
                "Valid: '{id}' ({}) plays as the app checks it; nothing was written.{}",
                info["family"].as_str().unwrap_or_default(),
                if replaces.is_empty() { String::new() } else { format!(" Note: {}.", replaces.join("; ")) }
            ),
            json!({"valid": true, "id": id, "would_replace": existed, "warnings": replaces, "info": info}),
        ));
    }

    match write {
        Write::Change => ctx.library.keep_instrument_once(&id)?,
        _ => ctx.library.keep_instrument(&id)?,
    }
    let mut written = Vec::new();
    for (file, bytes) in &uploads {
        ctx.library.write_atomic(&folder, file, bytes)?;
        written.push(file.clone());
    }
    // Dropped folder characters go before the definition, which is last.
    for field in &dropped {
        let path = folder.join(field_file(*field));
        if path.is_file() {
            std::fs::remove_file(&path)
                .map_err(|e| ToolError::new(format!("{}: {e}", path.display())))?;
        }
    }
    ctx.library
        .write_atomic(&folder, DEFINITION, text.as_bytes())?;
    written.push(DEFINITION.into());
    let mut pruned = Vec::new();
    if bool_or(args, "prune_samples", false) {
        for (rel, _) in Library::files(&folder) {
            if rel.starts_with("samples/") && !needed.contains(&rel) {
                let _ = std::fs::remove_file(folder.join(&rel));
                pruned.push(rel);
            }
        }
    }
    let mut warnings = Vec::new();
    for field in &kept {
        let defined = compiled.chain().is_some_and(|c| c.field(*field).is_some());
        if defined {
            warnings.push(format!(
                "the folder's {} replaces this definition's {} when the app loads it \
                 (drop_folder_characters removes it)",
                field_file(*field),
                field.name()
            ));
        }
    }
    let info = library::info(&effective_compiled, false);
    let app = library::library_listing(&effective_compiled);
    Ok(Output::new(
        format!(
            "{} '{id}' ({}) in {}: wrote {}.{}{} The person finds it as '{}' in {}. The running app reads it within a second or two (its live state reads pending until then: ask get_instrument again); ask them to pick it there (a refused one is grayed out with its reason).",
            if existed { "Replaced" } else { "Added" },
            info["family"].as_str().unwrap_or_default(),
            folder.display(),
            written.join(", "),
            if existed && write == Write::Put { " The old one is in the Mac's Trash." } else { "" },
            if warnings.is_empty() {
                String::new()
            } else {
                format!(" Note: {}.", warnings.join("; "))
            },
            app["name"].as_str().unwrap_or_default(),
            app["where"].as_str().unwrap_or_default(),
        ),
        json!({
            "id": id,
            "folder": folder.display().to_string(),
            "replaced": existed,
            "written": written,
            "pruned": pruned,
            "folder_characters": kept.iter().map(|f| field_file(*f)).collect::<Vec<_>>(),
            "warnings": warnings,
            "info": info,
            "app": app,
            "live": library::live_after_write(&ctx.library.root, &id),
        }),
    ))
}

fn remove_instrument(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let id = req_str(args, "id")?;
    ctx.library.remove_instrument(id)?;
    Ok(Output::new(
        format!("Removed '{id}' from the library; its folder is in the Mac's Trash."),
        json!({"id": id, "removed": true}),
    ))
}

fn describe_parameters(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let src = super::source(ctx, args)?;
    let compiled = compile(&src.text).map_err(|e| ToolError::definition("definition", &e))?;
    let controls = args.get("controls").cloned().unwrap_or_else(|| json!({}));
    let phrase = Phrase::from_value(&json!({
        "notes": [{"key": 60, "velocity": 0.8, "start": 0, "duration": 1}],
        "controls": controls,
    }))
    .map_err(|m| {
        // `phrase.controls.attitude: ...` is the argument `$.controls.attitude`.
        let e = super::phrase_error(m);
        ToolError::at("arguments", e.path.unwrap_or_default(), e.message)
    })?;
    let values = lab_render::control_values(&compiled, &phrase)
        .map_err(|m| ToolError::arg("controls", m))?;
    let macros: Vec<Value> = compiled
        .macros()
        .iter()
        .map(|m| {
            let mut d = m.describe();
            d["value"] = json!(compiled.macro_value(&values, &m.name).unwrap_or(m.default));
            d
        })
        .collect();
    let info = library::info(&compiled, src.builtin.is_some());
    let (parameters, summary) = match compiled.chain() {
        Some(chain) => {
            let c = lab_render::chain_controls(&compiled, chain, &values, &phrase, 48000.0)
                .map_err(|m| ToolError::arg("controls", m))?;
            let states = c.describe(chain);
            let mapped = states.iter().filter(|p| p.mapped).count();
            let fields: Vec<String> = chain
                .fields()
                .iter()
                .map(|f| {
                    format!(
                        "{} '{}' ({}; axes x {:.2}, y {:.2})",
                        f.field.name(),
                        f.name.as_deref().unwrap_or(""),
                        f.words.join(", "),
                        c.inputs().axes(f.field)[0],
                        c.inputs().axes(f.field)[1]
                    )
                })
                .collect();
            (
                states
                    .iter()
                    .map(|p| {
                        json!({
                            "id": p.id,
                            "field": p.field.name(),
                            "block": p.block_id,
                            "type": p.block_type,
                            "band": p.band,
                            "name": p.name,
                            "unit": p.unit,
                            "min": p.min,
                            "max": p.max,
                            "default": super::round(p.default, 6),
                            "value": super::round(p.value, 6),
                            "glide_seconds": p.smoothing,
                            "mapped": p.mapped,
                            "overridden": p.overridden,
                        })
                    })
                    .collect::<Vec<_>>(),
                format!(
                    "{}: {} chain parameters ({} follow the axes or macros). {}.{}",
                    src.id,
                    states.len(),
                    mapped,
                    fields.join("; "),
                    if chain.has_environment() {
                        ""
                    } else {
                        " No own environment: it plays into the song's shared room."
                    }
                ),
            )
        }
        None => (
            Vec::new(),
            format!(
                "{}: no attitude or environment chain (it plays into the song's shared room).",
                src.id
            ),
        ),
    };
    let macro_names: Vec<String> = macros
        .iter()
        .filter_map(|m| m["name"].as_str().map(String::from))
        .collect();
    Ok(Output::new(
        if macro_names.is_empty() {
            summary
        } else {
            format!("{summary} Macros: {}.", macro_names.join(", "))
        },
        json!({
            "id": src.id,
            "tried_characters": src.tried,
            "fields": info["fields"],
            "macros": macros,
            "variations": info["variations"],
            "standard_controls": compiled.shown_controls().iter().map(|c| format!("{c:?}").to_lowercase()).collect::<Vec<_>>(),
            "cost": info["cost"],
            "parameters": parameters,
        }),
    ))
}
