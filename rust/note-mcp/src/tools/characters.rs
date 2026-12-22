//! Characters (`note.character/1`): one field, attitude or environment,
//! with its words, description, axes and chain; shipped ones and the
//! library's `characters/<id>.json`; and applying one to an instrument.
use super::{
    bool_or, character_ref, character_text, document_text, instrument_id, mode, object, opt_str,
    req_str, Ctx, Output, Tool,
};
use crate::error::{ToolError, ToolResult};
use crate::library::{self, field_file, Library, Resolved, DEFINITION, REPLACE};
use note_instrument::library::Candidate;
use note_instrument::{apply_character, compile, compile_character, ApplyMode, Field};
use serde_json::{json, Value};

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_characters",
            title: "List characters",
            description: "Every character: the shipped presets (attitudes worn-cassette, dusty-vinyl, warm-tube-studio, lofi-sampler-pump, clean-studio, make-room-for-the-voice; environments seventies-plate, small-wood-room, big-hall, close-and-dry, cathedral) and the library's own, each with its field, name, description, words, default axes and bus cost.",
            schema: || object(json!({"field": {"enum": ["attitude", "environment"], "description": "Only this field."}}), &[]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: list_characters,
        },
        Tool {
            name: "get_character",
            title: "Get a character",
            description: "One character document (note.character/1): its field, words, description, axes and full chain, with every block parameter as written (numbers or expressions over x, y and sr).",
            schema: || object(json!({"id": instrument_id("A shipped or library character id.")}), &["id"]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: get_character,
        },
        Tool {
            name: "put_character",
            title: "Put a character",
            description: "Validate a note.character/1 document and write it atomically to the library as characters/<id>.json. The app offers characters only on a track's sound page, which only the desktop app launched with the hidden pro flag shows; for something the person can pick in the Sound panel, apply it to an instrument with save_as instead. A character needs a field (attitude or environment), a name, a short description, a few words and a chain whose expressions read only x, y and sr. Shipped ids are reserved, and an id the library already has is refused unless overwrite is true. A standalone character cannot name impulse files (it has no folder to read them from): give the response inline, or apply it to an instrument whose folder holds the file.",
            schema: || {
                object(
                    json!({"character": {"type": ["object", "string"], "description": "The note.character/1 document (object or JSON text)."},
                           "overwrite": {"type": "boolean", "description": "Replace the library character that has this id; the old one goes to the Mac's Trash (default false)."}}),
                    &["character"],
                )
            },
            read_only: false,
            destructive: true,
            idempotent: true,
            long: false,
            run: put_character,
        },
        Tool {
            name: "apply_character",
            title: "Apply a character",
            description: "Put a character into one field of an instrument (its attitude or its environment; the other field and the instrument itself stay exactly as they were). mode replace (default) makes the character the field; append adds its blocks after the field's own. A library instrument is rewritten in place (definition.json, atomically; a folder character file for that field is removed, since the definition now carries the field). A built-in is read-only: give save_as to make a new library instrument from it. write false returns the result without writing.",
            schema: || {
                object(
                    json!({
                        "instrument": instrument_id("The built-in or library instrument."),
                        "character": character_ref(),
                        "mode": {"enum": ["replace", "append"]},
                        "save_as": instrument_id("Write the result as a new library instrument with this id (required for a built-in). A library instrument's files are copied."),
                        "name": {"type": "string", "minLength": 1, "maxLength": 48, "description": "With save_as: the new instrument's name (default: the original's)."},
                        "overwrite": {"type": "boolean", "description": "With save_as: replace the library instrument that has this id; the old one goes to the Mac's Trash (default false)."},
                        "write": {"type": "boolean", "description": "Write the result (default true); false previews it."}
                    }),
                    &["instrument", "character"],
                )
            },
            read_only: false,
            destructive: true,
            idempotent: false,
            long: false,
            run: apply_character_tool,
        },
    ]
}

fn list_characters(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let mut list = ctx.library.list_characters();
    if let Some(field) = opt_str(args, "field") {
        list.retain(|c| c["field"] == field);
    }
    let names = |origin: &str| -> String {
        list.iter()
            .filter(|c| c["origin"] == origin)
            .map(|c| {
                format!(
                    "{} ({})",
                    c["id"].as_str().unwrap_or("?"),
                    c["field"].as_str().unwrap_or("invalid")
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let lib = names("library");
    Ok(Output::new(
        format!(
            "Shipped: {}. Library ({}): {}.",
            names("shipped"),
            ctx.library.characters.display(),
            if lib.is_empty() { "none".into() } else { lib }
        ),
        json!({"characters_folder": ctx.library.characters.display().to_string(), "characters": list}),
    ))
}

fn get_character(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let id = req_str(args, "id")?;
    let (text, origin) = ctx.library.character(id, "id")?;
    let c = compile_character(&text).map_err(|e| ToolError::definition("character", &e))?;
    let doc: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    Ok(Output::new(
        format!(
            "{} ({}, {origin}): {} Words: {}.",
            c.info().name.as_deref().unwrap_or(id),
            c.field.name(),
            c.info().description,
            c.info().words.join(", ")
        ),
        json!({"id": id, "origin": origin, "field": c.field.name(), "cost": c.chain().cost(), "character": doc}),
    ))
}

pub(super) fn write_character(
    ctx: &Ctx,
    text: &str,
    argument: &str,
    overwrite: bool,
) -> ToolResult<(String, Field, std::path::PathBuf)> {
    let c = compile_character(text).map_err(|e| ToolError::definition(argument, &e))?;
    if !note_instrument::set::valid_id(&c.id) {
        return Err(ToolError::at(argument, "$.id", "not a plain id"));
    }
    // The app's rule for characters/<id>.json (named for its id, not a
    // shipped id, no impulse files), so what is written is offered.
    note_instrument::library::check_character(&format!("{}.json", c.id), text).map_err(
        |issue| ToolError::at(argument, issue.path.unwrap_or("$".into()), issue.message),
    )?;
    let path = ctx.library.character_path(&c.id);
    if !overwrite && path.exists() {
        return Err(ToolError::at(
            argument,
            "$.id",
            format!("the library already has the character '{}': {REPLACE}", c.id),
        ));
    }
    ctx.library.write_replacing(
        &ctx.library.characters,
        &format!("{}.json", c.id),
        text.as_bytes(),
    )?;
    Ok((c.id, c.field, path))
}

fn put_character(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let text = document_text(ctx, &args["character"], "character")?;
    let (id, field, path) =
        write_character(ctx, &text, "character", bool_or(args, "overwrite", false))?;
    let name = note_instrument::compile_character(&text)
        .ok()
        .and_then(|c| c.info().name.clone())
        .unwrap_or_else(|| id.clone());
    let place = where_characters_appear(field.name(), &name);
    Ok(Output::new(
        format!(
            "Wrote the {} character '{id}' to {}. {place}",
            field.name(),
            path.display(),
        ),
        json!({"id": id, "field": field.name(), "path": path.display().to_string(), "in_app": place, "warnings": []}),
    ))
}

/// Where a saved character shows in the app, in its own words (the sound
/// page, src/ui/sound-fields.ts): only the desktop app launched with the
/// hidden pro flag builds that page; a normal launch shows no characters.
pub(super) fn where_characters_appear(field: &str, name: &str) -> String {
    let title = if field == "attitude" { "Attitude" } else { "Environment" };
    format!(
        "In the app it is the word '{name}' under {title} on a track's sound page, which only the desktop app \
         launched with the hidden pro flag (NOTE_PRO=1) shows; in a normal launch characters appear nowhere, \
         and the Sound panel lists instruments only. To give the person something to pick, build it into an \
         instrument: apply_character with save_as writes a new library instrument, which the Sound panel lists \
         in its Builder folder."
    )
}

/// Apply `character` to `instrument`'s field and write the result: in
/// place for a library instrument, or as `save_as`. `extra` files (an
/// impulse response the character names) are written into the target
/// folder after any copy and before the definition. `write` false only
/// returns the result.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_to(
    ctx: &Ctx,
    instrument: &str,
    character: &str,
    m: ApplyMode,
    save_as: Option<&str>,
    name: Option<&str>,
    overwrite: bool,
    write: bool,
    extra: &[(&str, &[u8])],
) -> ToolResult<Value> {
    let resolved = ctx.library.resolve(instrument, "instrument")?;
    let c = compile_character(character).map_err(|e| ToolError::definition("character", &e))?;
    let field = c.field;
    // Applied to what plays (the folder's characters included), so append
    // adds to the field as heard.
    let result = apply_character(resolved.effective(), character, m)
        .map_err(|e| ToolError::definition("definition with the character", &e))?;
    let mut result: Value = serde_json::from_str(&result).expect("apply_character returns JSON");
    let section = result[field.name()].clone();
    let applied = json!({
        "field": field.name(),
        "character": c.id,
        "mode": if m == ApplyMode::Append { "append" } else { "replace" },
        "section": {"name": section["name"], "description": section["description"],
                    "words": section["words"], "axes": section["axes"]},
    });
    if !write {
        return Ok(json!({"written": false, "applied": applied, "definition": result}));
    }
    let pretty = |v: &Value| {
        let mut s = serde_json::to_string_pretty(v).expect("JSON value");
        s.push('\n');
        s
    };
    let (target, folder, copied) = match (save_as, &resolved) {
        (Some(new_id), _) => {
            Library::check_instrument_id(new_id, "save_as")?;
            let folder = ctx.library.instrument_dir(new_id);
            if folder.join(DEFINITION).exists() && !overwrite {
                return Err(ToolError::arg(
                    "save_as",
                    format!("the library already has '{new_id}': {REPLACE}"),
                ));
            }
            result["id"] = json!(new_id);
            result["origin"] = json!("builder");
            if let Some(n) = name {
                result["name"] = json!(n);
            }
            let text = pretty(&result);
            // The folder's characters are already in the result, so the new
            // folder has none: what the app will play is exactly `text`,
            // with the source's recordings and the extra files.
            let from = resolved.folder();
            let source = from.map(note_instrument::library::Disk);
            let files = note_instrument::library::Memory {
                files: extra.to_vec(),
                base: source
                    .as_ref()
                    .map(|d| d as &dyn note_instrument::library::Files),
            };
            note_instrument::library::check(
                &Candidate {
                    id: new_id,
                    definition: Some(&text),
                    attitude: None,
                    environment: None,
                },
                &files,
                note_instrument::library::Limits::DEFAULT,
            )
            .map_err(|r| library::refusal(&r))?;
            ctx.library.keep_instrument(new_id)?;
            let copied = match from {
                Some(from) => ctx.library.copy_files(
                    from,
                    &folder,
                    &[DEFINITION, library::ATTITUDE, library::ENVIRONMENT],
                )?,
                None => Vec::new(),
            };
            for (file, bytes) in extra {
                ctx.library.write_atomic(&folder, file, bytes)?;
            }
            // An instrument it replaces may have folder characters; they
            // would play over the new definition, so they go (before the
            // definition, which is last).
            for stale in [library::ATTITUDE, library::ENVIRONMENT] {
                let path = folder.join(stale);
                if path.is_file() {
                    std::fs::remove_file(&path)
                        .map_err(|e| ToolError::new(format!("{}: {e}", path.display())))?;
                }
            }
            ctx.library
                .write_atomic(&folder, DEFINITION, text.as_bytes())?;
            (new_id.to_owned(), folder, copied)
        }
        (None, Resolved::Library { folder, source, .. }) => {
            let mut def: Value = serde_json::from_str(source).expect("resolved definitions parse");
            def[field.name()] = section;
            let text = pretty(&def);
            // The field's own folder file goes (the definition carries the
            // field now); what plays is the definition plus the other
            // field's file, checked as the app checks it before anything
            // is written.
            let file = folder.join(field_file(field));
            let (attitude, environment) = Library::folder_characters(folder)?;
            let (attitude, environment) = match field {
                Field::Attitude => (None, environment),
                Field::Environment => (attitude, None),
            };
            Library::check_candidate(
                folder,
                &Candidate {
                    id: instrument,
                    definition: Some(&text),
                    attitude: attitude.as_deref(),
                    environment: environment.as_deref(),
                },
                extra,
            )?;
            ctx.library.keep_instrument_once(instrument)?;
            for (file, bytes) in extra {
                ctx.library.write_atomic(folder, file, bytes)?;
            }
            if file.is_file() {
                std::fs::remove_file(&file)
                    .map_err(|e| ToolError::new(format!("{}: {e}", file.display())))?;
            }
            ctx.library
                .write_atomic(folder, DEFINITION, text.as_bytes())?;
            (instrument.to_owned(), folder.clone(), Vec::new())
        }
        (None, Resolved::Builtin { .. }) => {
            return Err(ToolError::arg(
                "save_as",
                format!("'{instrument}' is a read-only built-in; give save_as, a new library id"),
            ))
        }
    };
    let now = ctx.library.resolve(&target, "instrument")?;
    let info = library::info(
        &compile(now.effective()).expect("written definitions compile"),
        false,
    );
    Ok(json!({
        "written": true,
        "instrument": target,
        "folder": folder.display().to_string(),
        "copied": copied,
        "applied": applied,
        "info": info,
    }))
}

fn apply_character_tool(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let instrument = req_str(args, "instrument")?;
    let (character, origin) = character_text(ctx, &args["character"], "character")?;
    let data = apply_to(
        ctx,
        instrument,
        &character,
        mode(opt_str(args, "mode")),
        opt_str(args, "save_as"),
        opt_str(args, "name"),
        bool_or(args, "overwrite", false),
        bool_or(args, "write", true),
        &[],
    )?;
    let a = &data["applied"];
    let words = a["section"]["words"]
        .as_array()
        .map(|w| {
            w.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let summary = format!(
        "{} the {} '{}' ({origin}) {} {}'s {}{}{}.",
        if data["written"] == true {
            "Applied"
        } else {
            "Previewed"
        },
        a["field"].as_str().unwrap_or_default(),
        a["character"].as_str().unwrap_or_default(),
        if a["mode"] == "append" { "after" } else { "as" },
        instrument,
        a["field"].as_str().unwrap_or_default(),
        if words.is_empty() {
            String::new()
        } else {
            format!(" (now: {words})")
        },
        match data["instrument"].as_str() {
            Some(t) if t != instrument => format!("; saved as '{t}'"),
            _ => String::new(),
        }
    );
    Ok(Output::new(summary, data))
}
