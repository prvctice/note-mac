//! NOTE's stock drum kits: `percussion`-family definitions (one
//! `drum_kit` source mapping the General MIDI drum notes to synthesized
//! pads), each with its drum bus in its attitude and environment.
//!
//! Each kit lives at `rust/instrument/kits/<id>.json`. "Basement" is the
//! default: the house's warm, worn, taped kit. "Boom" is deep and long,
//! "Tight" punchy and crisp, "Dust" soft, brushed and lo-fi.

/// The stock kits, in the drum machine's order: id and JSON source.
pub const KITS: [(&str, &str); 4] = [
    (
        "note-kit-basement",
        include_str!("../kits/note-kit-basement.json"),
    ),
    ("note-kit-boom", include_str!("../kits/note-kit-boom.json")),
    (
        "note-kit-tight",
        include_str!("../kits/note-kit-tight.json"),
    ),
    ("note-kit-dust", include_str!("../kits/note-kit-dust.json")),
];

/// The kit a new drum machine starts on.
pub const DEFAULT_KIT: &str = "note-kit-basement";

/// A stock kit's JSON source.
pub fn kit(id: &str) -> Option<&'static str> {
    KITS.iter().find(|(i, _)| *i == id).map(|(_, s)| *s)
}
