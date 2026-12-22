//! Sound fields on the wire (desktop only, protocol v18: v17 plus the player controls): the attitude and
//! environment characters, each track's choices and the song's environment
//! (published state, with each track's instrument's own fields, v32), and actions whose reply describes every parameter of
//! the addressed chain. `track: null` addresses the song's environment.
use serde::{Deserialize, Serialize};

/// A sound field below the instrument.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum SoundField {
    /// How it is treated: compression, saturation, tape, noise, pump, EQ.
    Attitude,
    /// Where it lives: the room, plate or hall, and how far away.
    Environment,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SoundAction {
    /// Choose a field's character (`null`: untouched attitude, the song's
    /// environment for a track, the room for the song).
    Choose {
        track: Option<u8>,
        field: SoundField,
        character: Option<String>,
    },
    /// Give a track's field back to its instrument: the instrument's own
    /// attitude or environment (its definition's section, at the
    /// definition's axes) becomes the track's, moved by the square. Refused
    /// when the instrument has no such field of its own.
    Own { track: u8, field: SoundField },
    /// Move a field's 2D control (x, y in 0..1).
    Axes {
        track: Option<u8>,
        field: SoundField,
        x: f64,
        y: f64,
    },
    /// Turn one knob: it leaves its field until reset.
    Set {
        track: Option<u8>,
        id: String,
        value: f64,
    },
    /// Give a knob back to its field (`id`), or every knob of `field`, or
    /// every knob of the chain.
    Reset {
        track: Option<u8>,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        id: Option<String>,
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        field: Option<SoundField>,
    },
    Describe {
        track: Option<u8>,
    },
    /// Move a track's player controls (the pad's `pad_x`, `pad_y`, the
    /// knobs `k1`, `k2`, `k3`, `glide`; each 0..1) for the instrument it plays. The
    /// reply describes the track's chain, as for every sound action; the
    /// values come back in the published state (`tracks[t].controls`).
    Controls {
        track: u8,
        #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
        values: std::collections::BTreeMap<String, f64>,
        /// The drag it belongs to, when the hand is still on (`letGo`
        /// follows).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional, type = "number"))]
        gesture: Option<u64>,
    },
    /// The drag `gesture` on track `track`'s pad or knobs let go.
    LetGo {
        track: u8,
        #[cfg_attr(feature = "typescript", ts(type = "number"))]
        gesture: u64,
    },
}
/// A character document in the list.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SoundCharacter {
    pub id: String,
    pub field: SoundField,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    /// Where its 2D control starts.
    pub axes: [f64; 2],
    /// Shipped with NOTE (else from the library).
    pub builtin: bool,
}
/// The published sound state: small; descriptions come in replies.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SoundState {
    pub revision: u64,
    pub characters: Vec<SoundCharacter>,
    /// The song's shared environment (`null`: the room).
    pub song: Option<note_core::loop_format::FieldSound>,
    pub tracks: Vec<note_core::loop_format::TrackSound>,
    /// Per track, the running chain's layout (0: none); a reply's
    /// `layout` names the same chain.
    pub layouts: Vec<u64>,
    pub song_layout: u64,
    /// What could not be applied when a song opened.
    pub notice: Option<String>,
    /// Per track, the pad and knob values heard in place of `tracks`'
    /// (recorded movement playing, or a hand holding it). Absent when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(
        feature = "typescript",
        ts(as = "Option<Vec<std::collections::BTreeMap<String, f64>>>", optional)
    )]
    pub moving: Vec<std::collections::BTreeMap<String, f64>>,
    /// Each field's axis words: x low, x high, y low, y high.
    pub poles: SoundPoles,
    /// Per track: the fields its instrument has of its own (a library
    /// definition's `attitude` / `environment`) and where they start.
    pub instrument_fields: Vec<InstrumentFields>,
}
/// The fields a track's instrument has of its own, each at its
/// definition's axes (`null`: none; a built-in has none).
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct InstrumentFields {
    /// The instrument they belong to (`null`: a built-in, or no track).
    pub instrument: Option<String>,
    pub attitude: Option<[f64; 2]>,
    pub environment: Option<[f64; 2]>,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SoundPoles {
    pub attitude: [String; 4],
    pub environment: [String; 4],
}
/// A field of the addressed chain, in its own voice.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SoundFieldView {
    pub field: SoundField,
    pub character: Option<String>,
    pub name: Option<String>,
    pub description: String,
    pub words: Vec<String>,
    pub axes: [f64; 2],
    /// The character's own position.
    pub home: [f64; 2],
}
/// One knob: everything a real control needs.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SoundParameter {
    /// `field.block.name` (`attitude.deck.wow`).
    pub id: String,
    pub field: SoundField,
    pub block: String,
    pub block_type: String,
    pub band: Option<usize>,
    pub name: String,
    pub unit: String,
    pub min: f64,
    pub max: f64,
    /// At the character's own position.
    pub default: f64,
    /// What the chain runs at now.
    pub value: f64,
    /// Where the field puts it now (a reset's target).
    pub field_value: f64,
    /// Follows the axes.
    pub mapped: bool,
    /// Turned directly: ignores the axes until reset.
    pub overridden: bool,
}
/// The reply to every sound action: the addressed chain afterwards.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SoundDescription {
    pub track: Option<u8>,
    pub revision: u64,
    pub layout: u64,
    pub fields: Vec<SoundFieldView>,
    pub parameters: Vec<SoundParameter>,
}
