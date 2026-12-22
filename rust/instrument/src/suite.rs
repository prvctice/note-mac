//! NOTE's stock suite. All but Phase 77 share the same player controls
//! (the pad's `pad_x` and `pad_y`, the knobs `k1`, `k2`, `k3`, a synth's `glide`;
//! see [`crate::CONTROL_NAMES`]).
//!
//! The suite ships with the desktop app as a read-only bundled library, as
//! the signature instruments did. Its ids are new (`note-piano`, ...), so the
//! nine old built-ins keep their ids, stay compiled and play whenever
//! anything still names them (the website, an MCP render, a test). Old
//! songs open on the suite through [`migrate`]: the old id becomes a suite
//! instrument at a pad position near the old sound.
//!
//! Each definition lives at `rust/instrument/suite/<id>.json`.

/// The suite, in the Sound panel's order: id and JSON source.
pub const SUITE: [(&str, &str); 15] = [
    ("note-overtone", include_str!("../suite/note-overtone.json")),
    ("note-piano", include_str!("../suite/note-piano.json")),
    // Phase 77 Touch Study under the stable stock id. Its Sound square
    // moves the fields directly, without a separate pad or knobs.
    ("note-phase-77", include_str!("../suite/note-phase-77.json")),
    (
        "note-electric-piano",
        include_str!("../suite/note-electric-piano.json"),
    ),
    ("note-organ", include_str!("../suite/note-organ.json")),
    ("note-clav", include_str!("../suite/note-clav.json")),
    ("note-bells", include_str!("../suite/note-bells.json")),
    ("note-waves", include_str!("../suite/note-waves.json")),
    ("note-bass", include_str!("../suite/note-bass.json")),
    ("note-synth", include_str!("../suite/note-synth.json")),
    ("note-strings", include_str!("../suite/note-strings.json")),
    (
        "note-star-saw",
        include_str!("../suite/note-star-saw.json"),
    ),
    ("note-reed-71", include_str!("../suite/note-reed-71.json")),
    ("note-pocket-bass", include_str!("../suite/note-pocket-bass.json")),
    ("note-parlor-poly", include_str!("../suite/note-parlor-poly.json")),
];

/// Where suite instrument `id` sits in [`SUITE`], the one order every list
/// of the suite follows (the Sound panel, the Tracks menu, the library's
/// listing).
pub fn suite_position(id: &str) -> Option<usize> {
    SUITE.iter().position(|(i, _)| *i == id)
}

/// A suite instrument's JSON source.
pub fn suite(id: &str) -> Option<&'static str> {
    SUITE.iter().find(|(i, _)| *i == id).map(|(_, s)| *s)
}

/// Where an old instrument id opens in the suite: the new id and the
/// player controls it starts at (others stay at the definition's
/// defaults, the resting position).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Migration {
    pub from: &'static str,
    pub to: &'static str,
    pub controls: &'static [(&'static str, f64)],
}

/// The two Studio preview rows shared one control layout. Saved tracks
/// with the temporary id keep their controls when adopting the final id.
pub const STUDIO_PREVIEW: Migration = Migration {
    from: "note-overtone-ii",
    to: "note-overtone",
    controls: &[],
};

/// Resolve a preview name without changing any other instrument's behavior.
pub fn canonical_id(id: &str) -> &str {
    if id == STUDIO_PREVIEW.from { STUDIO_PREVIEW.to } else { id }
}

/// The old-id table (owned by `suite/contract`; the instrument builders
/// say where each old sound sits on their pad). Electric piano: the old
/// tremolos are converted to the linear-law `tremolo` block (an
/// equal-power pan of depth p swings a channel as far as a linear depth
/// of about 1 - cos(pi/4 (1 + p)) / cos(pi/4 (1 - p))): Rhodes 0.62 at
/// 3.9 Hz, Soul Suitcase 0.85 at 4.4 Hz, Wurlitzer's mono 1.9 dB swing at
/// 4.7 Hz. Their speeds were the third knob (`k2`, Tremolo speed) until the
/// Pedal took its place (the tremolo reaches 3.8 Hz at full depth): the old
/// speed is not a Pedal, so they open with the Pedal at rest. The nine old
/// built-ins and the four signature instruments of capture/main.
pub const MIGRATIONS: [Migration; 14] = [
    STUDIO_PREVIEW,
    Migration {
        from: "lofi",
        to: "note-piano",
        // The Felt's own tone sits under the middle of Muffled to open; its
        // deep room is the upper half. Version 3 (the resonator piano) put
        // the Felt's cutoff (2.64 kHz at velocity 0.6) at pad_x 0.15; since
        // then that is 70 % of the felt strip (no lowpass).
        controls: &[
            ("pad_x", 0.15),
            ("pad_y", 0.55),
            ("k1", 0.5),
            ("k2", 0.3),
            ("k3", 0.1),
        ],
    },
    Migration {
        from: "bedroom-felt",
        to: "note-piano",
        // Darker felt (its cutoff, 2.8 kHz at velocity 0.6: pad_x 0.14 on
        // version 3; 72 % of the strip now), a small room and more
        // cassette.
        controls: &[
            ("pad_x", 0.14),
            ("pad_y", 0.3),
            ("k1", 0.5),
            ("k2", 0.35),
            ("k3", 0.6),
        ],
    },
    // The old Piano opens on the stock Piano at rest. Songs that already
    // store controls keep them. The bare fitted hammer is at pad_x 0.75.
    Migration {
        from: "piano",
        to: "note-piano",
        controls: &[],
    },
    Migration {
        from: "rhodes",
        to: "note-electric-piano",
        controls: &[("pad_x", 0.3), ("pad_y", 0.69)],
    },
    Migration {
        from: "soul-suitcase",
        to: "note-electric-piano",
        controls: &[("pad_x", 0.45), ("pad_y", 0.88)],
    },
    Migration {
        from: "wurlitzer",
        to: "note-electric-piano",
        controls: &[("pad_x", 0.85), ("pad_y", 0.2)],
    },
    // The old Original registration (16' and 4' under a full 8', a little
    // top) sits between the soft trio and the classic three; its cabinet
    // was slow, its percussion a short tick, its amp clean.
    Migration {
        from: "organ",
        to: "note-organ",
        controls: &[("pad_x", 0.3), ("pad_y", 0.1), ("k1", 0.2), ("k2", 0.15)],
    },
    Migration {
        from: "funk-clav",
        to: "note-clav",
        // Its wah (attitude y 0.5), amp (x 0.4) and tight room.
        controls: &[
            ("pad_x", 0.72),
            ("pad_y", 0.3),
            ("k1", 0.75),
            ("k2", 0.0),
            ("k3", 0.3),
        ],
    },
    Migration {
        from: "vibraphone",
        to: "note-bells",
        controls: &[
            ("pad_x", 0.0),
            ("pad_y", 0.35),
            ("k1", 0.45),
            ("k2", 0.45),
            ("k3", 0.3),
        ],
    },
    Migration {
        from: "glass",
        to: "note-bells",
        controls: &[
            ("pad_x", 0.36),
            ("pad_y", 0.2),
            ("k1", 0.6),
            ("k2", 0.4),
            ("k3", 0.35),
        ],
    },
    Migration {
        from: "ice",
        to: "note-bells",
        controls: &[
            ("pad_x", 0.9),
            ("pad_y", 0.15),
            ("k1", 0.2),
            ("k2", 0.7),
            ("k3", 0.5),
        ],
    },
    Migration {
        from: "dream-glass",
        to: "note-bells",
        controls: &[
            ("pad_x", 0.85),
            ("pad_y", 0.75),
            ("k1", 0.45),
            ("k2", 0.75),
            ("k3", 0.8),
        ],
    },
    // The old pad is the new one at rest without its motion layers,
    // swell, tape drift or hall: warm, still, dry-ish.
    Migration {
        from: "waves",
        to: "note-waves",
        controls: &[
            ("pad_x", 0.35),
            ("pad_y", 0.0),
            ("k1", 0.0),
            ("k2", 0.0),
            ("k3", 0.25),
        ],
    },
];

/// The suite instrument (and pad position) an old id opens on, if any.
pub fn migrate(old: &str) -> Option<&'static Migration> {
    MIGRATIONS.iter().find(|m| m.from == old)
}

/// Whether `id` is a suite instrument's (reserved in the user's library).
pub fn is_suite_id(id: &str) -> bool {
    suite(id).is_some()
}
