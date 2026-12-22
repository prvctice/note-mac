//! Stable host indices and C strings available before the host creates a player.
//! The suite-metadata test guards against drift from the instrument JSON.
use note_instrument::CONTROL_NAMES;
use std::ffi::CStr;

/// The pad's two axes, the three knobs and a synth's Glide.
pub const CONTROLS: usize = CONTROL_NAMES.len();

pub struct Patch {
    pub id: &'static str,
    pub name: &'static CStr,
    /// Empty where the instrument has no such control.
    pub labels: [&'static CStr; CONTROLS],
    pub defaults: [f32; CONTROLS],
}

// Persisted DAW indices are append-only. The editor starts at STUDIO
// and wraps to index zero for the original Piano.
pub const STUDIO: usize = 11;
/// The seat of an instrument loaded from a file or the person's library.
pub const LOADED: usize = 15;
pub static PATCHES: [Patch; LOADED] = [
    Patch {
        id: "note-piano",
        name: c"Piano",
        labels: [
            c"Muffled to open",
            c"Small room to big room",
            c"Hammer",
            c"Pedal",
            c"Tape",
            c"",
        ],
        defaults: [0.5, 0.5, 0.45, 0.4, 0.4, 0.0],
    },
    Patch {
        id: "note-phase-77",
        name: c"Phase 77",
        labels: [c"Worn", c"Pushed", c"Far", c"Vast", c"Release", c""],
        defaults: [0.35, 0.4, 0.3, 0.35, 0.5, 0.0],
    },
    Patch {
        id: "note-electric-piano",
        name: c"Electric piano",
        labels: [
            c"Mellow to bite",
            c"Dry to tremolo",
            c"Tone",
            c"Pedal",
            c"Amp",
            c"",
        ],
        defaults: [0.3, 0.35, 0.55, 0.3, 0.35, 0.0],
    },
    Patch {
        id: "note-organ",
        name: c"Organ",
        labels: [
            c"Drawbars",
            c"Rotary",
            c"Percussion",
            c"Drive",
            c"Room",
            c"",
        ],
        defaults: [0.5, 0.25, 0.45, 0.4, 0.4, 0.0],
    },
    Patch {
        id: "note-clav",
        name: c"Clav",
        labels: [
            c"Thump to quack",
            c"Clean to grit",
            c"Wah",
            c"Mute",
            c"Room",
            c"",
        ],
        defaults: [0.5, 0.3, 0.3, 0.3, 0.35, 0.0],
    },
    Patch {
        id: "note-bells",
        name: c"Bells",
        labels: [
            c"Struck to bloom",
            c"Close to shimmer",
            c"Mallet",
            c"Decay",
            c"Space",
            c"",
        ],
        defaults: [0.12, 0.15, 0.25, 0.5, 0.35, 0.0],
    },
    Patch {
        id: "note-waves",
        name: c"Waves",
        labels: [
            c"Glow",
            c"Motion",
            c"Swell",
            c"Drift",
            c"Space",
            c"Glide (one note at a time)",
        ],
        defaults: [0.25, 0.4, 0.45, 0.2, 0.45, 0.0],
    },
    Patch {
        id: "note-bass",
        name: c"Bass",
        labels: [
            c"Flats to rounds",
            c"Neck to bridge",
            c"Tone",
            c"Mute",
            c"Drive",
            c"",
        ],
        defaults: [0.2, 0.25, 0.5, 0.15, 0.25, 0.0],
    },
    Patch {
        id: "note-synth",
        name: c"Analog synth",
        labels: [
            c"Dark to bright",
            c"Pluck to brass",
            c"Resonance",
            c"Glide (one note at a time)",
            c"Drive",
            c"",
        ],
        defaults: [0.35, 0.35, 0.4, 0.0, 0.25, 0.0],
    },
    Patch {
        id: "note-strings",
        name: c"Strings",
        labels: [
            c"Fingerboard to bridge",
            c"Light to heavy bow",
            c"Vibrato",
            c"Section",
            c"Attack",
            c"",
        ],
        defaults: [0.3, 0.45, 0.5, 0.67, 0.3, 0.0],
    },
    Patch {
        id: "note-star-saw",
        name: c"Star Saw",
        labels: [
            c"Dark to bright",
            c"Stab to swell",
            c"Resonance",
            c"Phase speed",
            c"Drive",
            c"Glide (one note at a time)",
        ],
        defaults: [0.42, 0.22, 0.45, 0.3, 0.3, 0.0],
    },
    Patch {
        id: "note-overtone",
        name: c"Studio Piano",
        labels: [
            c"Muted to open",
            c"Small room to big room",
            c"Hammer",
            c"Pedal",
            c"Wood",
            c"",
        ],
        defaults: [0.754_653_5, 0.373_208_14, 0.255, 0.590_551_2, 0.335, 0.0],
    },
    Patch {
        id: "note-reed-71",
        name: c"Reed 71",
        labels: [
            c"Round to rasp",
            c"Still to pulse",
            c"Ring",
            c"Pedal",
            c"Amp",
            c"",
        ],
        defaults: [0.44, 0.27, 0.47, 0.34, 0.31, 0.0],
    },
    Patch {
        id: "note-pocket-bass",
        name: c"Pocket Bass",
        labels: [
            c"Thumb to pick",
            c"Muted to ringing",
            c"Pickup",
            c"Body",
            c"Drive",
            c"",
        ],
        defaults: [0.34, 0.38, 0.3, 0.59, 0.39, 0.0],
    },
    Patch {
        id: "note-parlor-poly",
        name: c"Parlor Poly",
        labels: [
            c"Round to brassy",
            c"Tight to swell",
            c"Motion",
            c"Resonance",
            c"Drive",
            c"Glide (one note at a time)",
        ],
        defaults: [0.55, 0.48, 0.53, 0.32, 0.32, 0.0],
    },
];
