//! Stable host indices and C strings available before the host creates a player.
//! The suite-metadata test guards against drift from the instrument JSON.
use std::ffi::CStr;

pub struct Patch {
    pub id: &'static str,
    pub name: &'static CStr,
    pub labels: [&'static CStr; 5],
    pub defaults: [f32; 5],
}

// Persisted DAW indices are append-only. The editor starts at STUDIO
// and wraps to index zero for the original Piano.
pub const STUDIO: usize = 11;
pub static PATCHES: [Patch; 12] = [
    Patch {
        id: "note-piano",
        name: c"Piano",
        labels: [
            c"Muffled to open",
            c"Small room to big room",
            c"Hammer",
            c"Pedal",
            c"Tape",
        ],
        defaults: [0.5, 0.5, 0.45, 0.4, 0.4],
    },
    Patch {
        id: "note-phase-77",
        name: c"Phase 77",
        labels: [c"Worn", c"Pushed", c"Far", c"Vast", c"Release"],
        defaults: [0.35, 0.4, 0.3, 0.35, 0.5],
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
        ],
        defaults: [0.3, 0.35, 0.55, 0.3, 0.35],
    },
    Patch {
        id: "note-organ",
        name: c"Organ",
        labels: [c"Drawbars", c"Leslie", c"Percussion", c"Drive", c"Room"],
        defaults: [0.5, 0.25, 0.45, 0.4, 0.4],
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
        ],
        defaults: [0.5, 0.3, 0.3, 0.3, 0.35],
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
        ],
        defaults: [0.12, 0.15, 0.25, 0.5, 0.35],
    },
    Patch {
        id: "note-waves",
        name: c"Waves",
        labels: [c"Glow", c"Motion", c"Swell", c"Drift", c"Space"],
        defaults: [0.25, 0.4, 0.45, 0.2, 0.45],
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
        ],
        defaults: [0.2, 0.25, 0.5, 0.15, 0.25],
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
        ],
        defaults: [0.35, 0.35, 0.4, 0.0, 0.25],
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
        ],
        defaults: [0.3, 0.45, 0.5, 0.67, 0.3],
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
        ],
        defaults: [0.42, 0.22, 0.45, 0.3, 0.3],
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
        ],
        defaults: [0.754_653_5, 0.373_208_14, 0.255, 0.590_551_2, 0.335],
    },
];
