//! Saved rack chains (`note.chain/1`): the Mixer's strips load them by
//! name. The shipped ones and the library's `chains/<id>.json`. A chain is
//! a list of effect units (chain blocks with plain numbers, `"on": false`
//! for a switched-off one); `note_instrument::rack` checks them and knows
//! each type's front controls and defaults (`catalog`).
//!
//! Read only for songs: the racks a song holds are the app's; this server
//! writes only the library's chains (`get_song_sound` reads a song's racks
//! and `render_phrase {track}` plays them, `tools/song.rs`).
use super::{bool_or, document_text, instrument_id, object, Ctx, Output, Tool};
use crate::error::{ToolError, ToolResult};
use crate::library::REPLACE;
use note_instrument::rack;
use serde_json::{json, Value};

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_chains",
            title: "List rack chains",
            description: "Every saved effects chain a Mixer strip can load by name: the shipped ones (Phased seventies, Worn cassette, Warm tube studio, Seventies plate, Spring tank, Small wood room, Master: tape glue, Master: clean and loud) and the library's chains/<id>.json, each with its units and cost; and the rack catalog: the Add menu's groups, each block type's front controls and display, the strip and session budgets.",
            schema: || object(json!({}), &[]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: list_chains,
        },
        Tool {
            name: "get_chain",
            title: "Get a rack chain",
            description: "One saved chain (note.chain/1): its name, description and every unit with all its parameter values.",
            schema: || object(json!({"id": instrument_id("A shipped or library chain id.")}), &["id"]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: get_chain,
        },
        Tool {
            name: "put_chain",
            title: "Put a rack chain",
            description: "Validate a note.chain/1 document ({format, id, name, description?, units: [block with plain numbers, \"on\"?]}) and write it atomically to the library as chains/<id>.json, where the Mixer lists it. At most 8 units within one strip's budget; a unit's values are numbers (no expressions), compressors listen to their own input, reverbs are algorithmic. Shipped ids are reserved, and an id the library already has is refused unless overwrite is true.",
            schema: || {
                object(
                    json!({"chain": {"type": ["object", "string"], "description": "The note.chain/1 document (object or JSON text)."},
                           "overwrite": {"type": "boolean", "description": "Replace the library chain that has this id; the old one goes to the Mac's Trash (default false)."}}),
                    &["chain"],
                )
            },
            read_only: false,
            destructive: true,
            idempotent: true,
            long: false,
            run: put_chain,
        },
    ]
}

fn dir(ctx: &Ctx) -> std::path::PathBuf {
    ctx.library.root.join("chains")
}
/// The library's chains that read (and the problems of those that do not).
fn library_chains(ctx: &Ctx) -> (Vec<rack::ChainDocument>, Vec<Value>) {
    let mut good = Vec::new();
    let mut bad = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir(ctx)) else {
        return (good, bad);
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    for path in paths {
        let read = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
            .and_then(|v| rack::compile_chain_document(&v));
        match read {
            Ok(doc) => good.push(doc),
            Err(e) => bad.push(json!({"file": path.display().to_string(), "problem": e})),
        }
    }
    (good, bad)
}
fn summary(c: &rack::ChainDocument) -> Value {
    json!({"id": c.id, "name": c.name, "description": c.description,
           "origin": if c.builtin { "shipped" } else { "library" },
           "units": c.units.iter().map(|u| json!({"type": u.kind, "id": u.id, "on": u.on})).collect::<Vec<_>>(),
           "cost": rack::compile_rack(&c.units).map_or(0, |r| r.cost)})
}
fn list_chains(ctx: &mut Ctx, _args: &Value) -> ToolResult<Output> {
    let (own, problems) = library_chains(ctx);
    let shipped = rack::shipped_chains();
    let names = |list: &[rack::ChainDocument]| {
        list.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(", ")
    };
    Ok(Output::new(
        format!(
            "Shipped: {}. Library ({}): {}.",
            names(shipped),
            dir(ctx).display(),
            if own.is_empty() { "none".into() } else { names(&own) }
        ),
        json!({"chains_folder": dir(ctx).display().to_string(),
               "chains": shipped.iter().chain(own.iter()).map(summary).collect::<Vec<_>>(),
               "problems": problems,
               "catalog": rack::catalog()}),
    ))
}
fn get_chain(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let id = args["id"].as_str().unwrap_or_default();
    let (own, _) = library_chains(ctx);
    let chain = rack::shipped_chains()
        .iter()
        .chain(own.iter())
        .find(|c| c.id == id)
        .cloned()
        .ok_or_else(|| ToolError::arg("id", format!("there is no chain '{id}' (list_chains lists them)")))?;
    Ok(Output::new(
        format!("{} ({} units).", chain.name, chain.units.len()),
        json!({"chain": chain.json(), "origin": if chain.builtin { "shipped" } else { "library" }}),
    ))
}
fn put_chain(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let text = document_text(ctx, &args["chain"], "chain")?;
    let value: Value = serde_json::from_str(&text).map_err(|e| ToolError::arg("chain", e.to_string()))?;
    let doc = rack::compile_chain_document(&value).map_err(|e| ToolError::arg("chain", e))?;
    if rack::shipped_chains().iter().any(|c| c.id == doc.id) {
        return Err(ToolError::arg("chain", format!("'{}' is a shipped chain's id", doc.id)));
    }
    let file = format!("{}.json", doc.id);
    let taken = dir(ctx).join(&file).exists();
    if taken && !bool_or(args, "overwrite", false) {
        return Err(ToolError::arg("overwrite", format!("the library already has the chain '{}': {REPLACE}", doc.id)));
    }
    let mut pretty = serde_json::to_string_pretty(&doc.json()).expect("a chain document");
    pretty.push('\n');
    let path = ctx.library.write_replacing(&dir(ctx), &file, pretty.as_bytes())?;
    Ok(Output::new(
        format!(
            "Wrote the chain '{}' to {}.{}",
            doc.name,
            path.display(),
            if taken { " The one it replaces is in the Trash." } else { "" }
        ),
        json!({"id": doc.id, "path": path.display().to_string(), "replaced": taken}),
    ))
}
