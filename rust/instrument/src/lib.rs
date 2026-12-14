//! NOTE's instrument definition format (`note.instrument/1`).
//!
//! An instrument is inert JSON data that wires `note-dsp` blocks together.
//! This crate parses it, validates it against ranges and a per-voice cost
//! budget, compiles its expressions, and turns each note into the same
//! construction data the hand-written instruments build: an
//! `InstrumentProfile` for the modal family (rendered by `ModalVoice`), a
//! `piano::SampledProfile` for the sampled family (the Piano/Felt voice), an
//! `InstrumentProfile` with Organ voice data for the tonewheel family, a
//! `rhodes::TineProfile` for the tine family (the Rhodes voice), or an
//! `InstrumentProfile` plus `ice::StringProfile` for the string family (the
//! Ice voice).
//! `note-dsp` itself stays free of JSON.
//!
//! See `docs/rust/INSTRUMENT-FORMAT.md` and `schema/note.instrument-1.schema.json`.
pub mod builtins;
pub mod chain;
pub mod compile;
pub mod error;
pub mod expr;
mod json;
pub mod kits;
pub mod library;
pub mod live;
pub mod piano_tables;
pub mod rack;
#[cfg(test)]
mod rack_rates;
pub mod set;
mod sound;
pub mod suite;

pub use builtins::Builtins;
pub use chain::{
    apply_character, compile_character, ApplyMode, ChainControls, ChainInputs, CompiledChain,
    CompiledCharacter, Field, CHARACTER_FORMAT,
};
pub use compile::{
    compile, compile_value, compile_with_budget, cost, key_hash, note_uniforms, CompiledInstrument,
    ControlError, ControlValues, Family, KeyContext, MacroSpec, Metadata, Origin, PadAdjust, PadInfo,
    Readout, SampleZone, SoundDefaults, StandardControl, ValueSpec, Variation, FILE_SET, FORMAT,
    HEADROOM_DB, LFO_SHAPES, MAX_FILE_ZONES, MAX_VARIATIONS, READOUT_CURVES, SAMPLE_SETS,
    SHAPER_CURVES,
};
pub use error::{DefinitionError, ErrorKind};
pub use expr::{CONTROL_NAMES, MAX_MACROS};
pub use kits::{kit, DEFAULT_KIT, KITS};
pub use live::{Plan, Plans};
pub use set::{InstrumentSet, SetError, Staged};
pub use sound::{voice_params, SoundOverrides, BRIGHTNESS_HZ};
pub use suite::{is_suite_id, migrate, suite, suite_position, Migration, MIGRATIONS, SUITE};

/// The JSON Schema for format version 1.
pub const SCHEMA: &str = include_str!("../schema/note.instrument-1.schema.json");

/// Bundled built-in definitions, by id.
pub const BUNDLED: [(&str, &str); 9] = [
    ("glass", include_str!("../definitions/glass.json")),
    ("waves", include_str!("../definitions/waves.json")),
    ("wurlitzer", include_str!("../definitions/wurlitzer.json")),
    ("vibraphone", include_str!("../definitions/vibraphone.json")),
    ("piano", include_str!("../definitions/piano.json")),
    ("lofi", include_str!("../definitions/lofi.json")),
    ("organ", include_str!("../definitions/organ.json")),
    ("rhodes", include_str!("../definitions/rhodes.json")),
    ("ice", include_str!("../definitions/ice.json")),
];

/// A bundled definition's JSON source.
pub fn bundled(id: &str) -> Option<&'static str> {
    BUNDLED.iter().find(|(i, _)| *i == id).map(|(_, s)| *s)
}

/// NOTE's signature instruments: crafted definitions (a voice plus its own
/// attitude and environment) that ship with the desktop app as a read-only
/// library. They are not built-ins (the website and saved settings know
/// only the nine); the desktop library lists and plays them next to the
/// user's own instruments, and their ids are reserved there.
pub const SIGNATURE: [(&str, &str); 4] = [
    ("funk-clav", include_str!("../signature/funk-clav.json")),
    (
        "soul-suitcase",
        include_str!("../signature/soul-suitcase.json"),
    ),
    (
        "bedroom-felt",
        include_str!("../signature/bedroom-felt.json"),
    ),
    ("dream-glass", include_str!("../signature/dream-glass.json")),
];

/// A signature instrument's JSON source.
pub fn signature(id: &str) -> Option<&'static str> {
    SIGNATURE.iter().find(|(i, _)| *i == id).map(|(_, s)| *s)
}

/// The signature instruments' own fields as `note.character/1` documents
/// (not the suite's: its fields read the player controls, which a character
/// cannot),
/// named as a capture names its fields (`<id>-attitude`,
/// `<id>-environment`), so the sound fields and the Sound panel's square
/// can choose a signature instrument's own attitude and environment for a
/// track. Their expressions read only the axes and `sr`.
pub fn signature_characters() -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for (id, json) in SIGNATURE {
        let definition: serde_json::Value =
            serde_json::from_str(json).expect("signature definition JSON");
        for field in chain::FIELDS {
            let Some(section) = definition.get(field.name()) else {
                continue;
            };
            let mut document = serde_json::json!({
                "format": CHARACTER_FORMAT,
                "field": field.name(),
                "id": library::character_id(id, field),
                "name": section["name"],
                "description": section["description"],
                "words": section["words"],
                "chain": section["chain"],
                "author": "NOTE",
                "license": "NOTE signature instrument",
            });
            if let Some(axes) = section.get("axes") {
                document["axes"] = axes.clone();
            }
            out.push(document);
        }
    }
    out
}

/// Whether `id` names a signature or suite instrument or one of its fields'
/// characters (reserved in the user's library: the signature one plays).
pub fn is_signature_id(id: &str) -> bool {
    signature(id).is_some()
        || suite(id).is_some()
        || SIGNATURE.iter().chain(SUITE.iter()).any(|(s, _)| {
            chain::FIELDS
                .iter()
                .any(|f| library::character_id(s, *f) == id)
        })
}
