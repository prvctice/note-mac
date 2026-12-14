//! The voice families as the engine itself states them, for `list_blocks`
//! (engineer feedback 2026-11-15, item 3): which sources each family
//! takes, how many source slots it has, and its chain's blocks and order.
//! Nothing here is written by hand: the family tables are private to the
//! compiler, so each family's worked example (a built-in or a stock
//! instrument) is compiled again with one deliberate fault at a time, and
//! the compiler's own refusal names the rule (its list of allowed types,
//! its order, its slot limit). The source descriptions come from the
//! format's JSON Schema. When the engine changes, this output follows.
use note_instrument::{compile, ErrorKind, Family};
use serde_json::{json, Value};

const PROBE: &str = "zzz-probe";

fn family_name(f: Family) -> String {
    format!("{f:?}").to_lowercase()
}

/// The compiler's refusal of `doc` (`None` if it compiles).
fn refusal(doc: &Value) -> Option<note_instrument::DefinitionError> {
    compile(&doc.to_string()).err()
}

/// `'x' is not one of: a, b, c (hint)` as the list and the hint; a list
/// the compiler says no family takes yet (a family with a fixed layout
/// checks its own way) is not the family's.
fn choices(message: &str) -> Option<(Vec<String>, String)> {
    let rest = message.split_once("is not one of: ")?.1;
    let (list, hint) = match rest.split_once(" (") {
        Some((l, h)) => (l, h.trim_end_matches(')')),
        None => (rest, ""),
    };
    let list: Vec<String> = list.split(", ").map(String::from).collect();
    // Every type any family takes: the compiler's shared list, not this
    // family's (its hint still is).
    let shared = |all: &[&str]| list.len() == all.len() && list.iter().all(|t| all.contains(&t.as_str()));
    if hint.contains("no renderer family")
        || shared(&note_instrument::compile::CHAIN_TYPES)
        || shared(&note_instrument::compile::SOURCE_TYPES)
    {
        return (!hint.contains("no renderer family") && !hint.is_empty()).then(|| (Vec::new(), hint.to_owned()));
    }
    Some((list, hint.to_owned()))
}

/// A rule in plain words: the message, the probe's own name left out.
fn rule(message: &str) -> Option<String> {
    (!message.contains(PROBE) || message.contains(" here: ")).then(|| {
        match message.split_once(" here: ") {
            Some((_, r)) => r.to_owned(),
            None => message.to_owned(),
        }
    })
}

fn modes_slots(example: &Value) -> Option<(usize, String)> {
    let sources = example["voice"]["sources"].as_array()?;
    let at = sources.iter().position(|s| s["modes"].is_array())?;
    let mode = sources[at]["modes"][0].clone();
    let mut doc = example.clone();
    for _ in 0..64 {
        doc["voice"]["sources"][at]["modes"].as_array_mut()?.push(mode.clone());
        if let Some(e) = refusal(&doc) {
            if e.kind == ErrorKind::TooManyModes {
                let held: usize = doc["voice"]["sources"]
                    .as_array()?
                    .iter()
                    .map(|s| s["modes"].as_array().map_or(0, Vec::len))
                    .sum::<usize>()
                    - 1;
                return Some((held, e.message));
            }
            return None;
        }
    }
    None
}

/// One family from its worked example.
fn probe(family: Family, examples: &[&str], example: &Value) -> Value {
    let mut rules: Vec<String> = Vec::new();
    let mut push = |r: Option<String>| {
        if let Some(r) = r {
            if !rules.contains(&r) {
                rules.push(r);
            }
        }
    };
    let mut doc = example.clone();
    doc["id"] = json!("probe");
    let sources = doc["voice"]["sources"].as_array().cloned().unwrap_or_default();
    let chain = doc["voice"]["chain"].as_array().cloned().unwrap_or_default();

    // A source of no type: the family's list of source types.
    let mut d = doc.clone();
    d["voice"]["sources"].as_array_mut().map(|s| s.push(json!({"type": PROBE})));
    let mut allowed_sources = None;
    if let Some(e) = refusal(&d) {
        match choices(&e.message) {
            Some((list, hint)) => {
                allowed_sources = (!list.is_empty()).then_some(list);
                push((!hint.is_empty()).then_some(hint));
            }
            None => push(rule(&e.message)),
        }
    }
    // The sources twice: the family's layout.
    let mut d = doc.clone();
    d["voice"]["sources"] = Value::Array(sources.iter().chain(sources.iter()).cloned().collect());
    if let Some(e) = refusal(&d) {
        push(rule(&e.message));
    }
    // A chain block of no type: the family's chain blocks.
    let mut d = doc.clone();
    let mut probe_chain = vec![json!({"type": PROBE})];
    probe_chain.extend(chain.iter().cloned());
    d["voice"]["chain"] = Value::Array(probe_chain);
    let mut chain_blocks = None;
    if let Some(e) = refusal(&d) {
        match choices(&e.message) {
            Some((list, hint)) => {
                chain_blocks = (!list.is_empty()).then_some(list);
                push((!hint.is_empty()).then_some(hint));
            }
            None => push(rule(&e.message)),
        }
    }
    // The chain backwards, and twice: its order.
    for c in [
        chain.iter().rev().cloned().collect::<Vec<_>>(),
        chain.iter().chain(chain.iter()).cloned().collect(),
    ] {
        if c.len() < 2 {
            continue;
        }
        let mut d = doc.clone();
        d["voice"]["chain"] = Value::Array(c);
        if let Some(e) = refusal(&d) {
            push(rule(&e.message));
        }
    }
    let slots = modes_slots(&doc);
    let mut out = json!({
        "family": family_name(family),
        "examples": examples,
        "sources": allowed_sources,
        "source_slots": slots.as_ref().map(|s| s.0),
        "source_slots_rule": slots.map(|s| s.1),
        "chain_blocks": chain_blocks,
        "rules": rules,
    });
    if family == Family::Resonator {
        out["use"] = json!(PIANO_USE);
        out["start_from"] = json!(PIANO_START);
        out["tables"] = json!(note_instrument::piano_tables::TABLE_SETS);
        out["parameters"] = resonator_parameters();
        out["fixed"] = json!(PIANO_FIXED);
    }
    out
}

/// What the resonator family is for, in plain words.
pub const PIANO_USE: &str = "the piano: the stock Piano's own voice (a grand synthesized from fitted tables: \
stiff strings with their own partials and decay, hammer, dampers, pedal, open strings ringing through the bridge, \
soundboard). Build every piano-like instrument (a grand, an upright, a felt or a radio-studio piano) on this family; \
modal, sampled or tine voices cannot make a piano";
/// How to start one.
pub const PIANO_START: &str = "get_instrument note-piano, give the copy a new id and name, change what it should \
change (the source's parameters, the voice's lowpass and low_shelf, the envelope level, the macros, its own \
attitude and environment), validate_instrument, render_phrase, then put_instrument; it loads live like any library \
instrument";
/// What a definition cannot change on it.
pub const PIANO_FIXED: &str = "the strings themselves are the table set's, fitted from a recorded grand: their \
partials and inharmonicity, each partial's decay, the detuning between a key's strings, the soundboard's ring and \
the stretch tuning are not open; shape the piano with the parameters, its envelope level and its attitude and \
environment";

/// The resonator family's parameters, from the engine's own table
/// (`note_instrument::compile::RESONATOR_PARAMETERS`, the ranges and
/// defaults its compiler applies).
pub fn resonator_parameters() -> Value {
    Value::Array(
        note_instrument::compile::RESONATOR_PARAMETERS
            .iter()
            .map(|p| {
                json!({
                    "in": if p.at == "source" { "sources[0] (resonator_piano)".to_owned() } else { format!("chain ({})", p.at) },
                    "name": p.name,
                    "min": p.range.map(|r| r.0),
                    "max": p.range.map(|r| r.1),
                    "range": match p.range { Some((lo, hi)) => format!("{lo}..={hi}"), None => "0 Hz..=sr/2".into() },
                    "default": p.default,
                    "unit": p.unit,
                    "meaning": p.meaning,
                })
            })
            .collect(),
    )
}

/// Every family a built-in or stock instrument uses, probed; then each
/// source type's description from the schema.
pub fn voice_families() -> Value {
    let mut families: Vec<(Family, Vec<&str>, Value)> = Vec::new();
    for (id, source) in note_instrument::BUNDLED.iter().chain(note_instrument::SUITE.iter()) {
        let Ok(compiled) = compile(source) else { continue };
        let f = compiled.family();
        match families.iter_mut().find(|e| e.0 == f) {
            Some(e) => e.1.push(id),
            None => families.push((f, vec![id], serde_json::from_str(source).expect("JSON"))),
        }
    }
    let list: Vec<Value> = families.iter().map(|(f, ids, example)| probe(*f, ids, example)).collect();
    let schema: Value = serde_json::from_str(note_instrument::SCHEMA).expect("bundled schema");
    let defs = &schema["$defs"];
    let sources: serde_json::Map<String, Value> = note_instrument::compile::SOURCE_TYPES
        .iter()
        .map(|t| {
            let d = &defs[*t];
            let fields: Vec<String> = d["properties"]
                .as_object()
                .map(|p| p.keys().filter(|k| *k != "type").cloned().collect())
                .unwrap_or_default();
            (
                t.to_string(),
                json!({"description": d["description"], "fields": fields, "required": d["required"]}),
            )
        })
        .collect();
    json!({
        "families": list,
        "sources": sources,
        "layout": {
            "sources": defs["source"]["description"],
            "chain": defs["voice"]["properties"]["chain"]["description"],
        },
        "note": "read from the engine: each family's worked example compiled with one fault at a time, the compiler's refusal giving its rule; a voice's first source picks its family",
    })
}
