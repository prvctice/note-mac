//! The Mixer's racks as the desktop page and the host speak of them: the
//! actions a page sends (`RackAction`) and the state it draws
//! (`RackState`). The song keeps the racks themselves
//! (`loop_format::SongRacks`); `note_instrument::rack` knows the blocks.
pub use crate::loop_format::{Rack, RackStrip, RackUnit, SharedChannel, SharedControl, SharedEdit, SongRacks};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One edit of a strip's rack. Units are named by their id (stable while
/// they move); `at`/`from`/`to` are positions from the top (0).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RackAction {
    /// Replace a whole automation lane on release, guarded by song revision.
    Volume {
        strip: RackStrip,
        points: Vec<[f64; 2]>,
        #[cfg_attr(feature = "typescript", ts(type = "number"))]
        revision: u64,
    },
    /// Replace the lane that moves another control, as `Volume` does: `to`
    /// is `pan`, `reverb`, `lowCut`, `send<id>` or `fx:<unit>.<param>`, its
    /// points 0 to 1 along the control's travel.
    Lane {
        strip: RackStrip,
        to: String,
        points: Vec<[f64; 2]>,
        #[cfg_attr(feature = "typescript", ts(type = "number"))]
        revision: u64,
    },
    /// Add the menu's unit of `type` at `at` (absent: the end).
    Add {
        strip: RackStrip,
        #[serde(rename = "type")]
        unit_type: String,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional))]
        at: Option<usize>,
    },
    Remove {
        strip: RackStrip,
        unit: String,
    },
    /// Move the unit at `from` to `to`.
    Move {
        strip: RackStrip,
        from: usize,
        to: usize,
    },
    /// Switch a unit on or off (off: bypassed, its tail rings out).
    SetOn {
        strip: RackStrip,
        unit: String,
        on: bool,
    },
    /// Set one parameter (`param`: its key, `rate` or `bands.0.gain_db`),
    /// clamped to its range.
    Set {
        strip: RackStrip,
        unit: String,
        param: String,
        value: f64,
    },
    /// Set one option (`stages`, `cabinet` ...) to one of its choices.
    SetOption {
        strip: RackStrip,
        unit: String,
        option: String,
        #[cfg_attr(feature = "typescript", ts(type = "number | string | boolean"))]
        value: Value,
    },
    /// Fill the rack with a saved chain's units.
    Load {
        strip: RackStrip,
        chain: String,
    },
    /// Save the rack as a chain of the player's own, named `name`.
    SaveAs {
        strip: RackStrip,
        name: String,
    },
    /// Remove every unit.
    Clear {
        strip: RackStrip,
    },
    /// Read the player's saved chains again (after one was imported,
    /// renamed or deleted: `src-tauri/src/library_files.rs`). No strip
    /// changes: a strip that loaded a chain holds its own copy of the units.
    ReadChains,
    /// Add, remove or set one of the song's shared channels, or what a strip
    /// sends it.
    Shared {
        edit: SharedEdit,
    },
    /// The drag of the message's `gesture` let go: recorded movement it was
    /// held over plays again from the next cycle. No strip changes.
    LetGo,
}
impl RackAction {
    /// The strip it edits (`None`: it edits none).
    pub fn strip(&self) -> Option<RackStrip> {
        match self {
            Self::Volume { strip, .. }
            | Self::Lane { strip, .. }
            | Self::Add { strip, .. }
            | Self::Remove { strip, .. }
            | Self::Move { strip, .. }
            | Self::SetOn { strip, .. }
            | Self::Set { strip, .. }
            | Self::SetOption { strip, .. }
            | Self::Load { strip, .. }
            | Self::SaveAs { strip, .. }
            | Self::Clear { strip } => Some(*strip),
            Self::ReadChains | Self::LetGo | Self::Shared { .. } => None,
        }
    }
}
/// How a value shows (no DSP knowledge needed): see `text` for the value
/// already shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RackDisplay {
    /// "0.4 Hz", "4.5 kHz".
    Hz,
    /// "2.1 s".
    Seconds,
    /// "20 ms": the value times `scale`.
    Ms { scale: f64 },
    /// "+2.5", "−1.0".
    Db,
    /// "3:1".
    Ratio,
    /// 0–100 from `from` to `to`.
    Percent { from: f64, to: f64 },
    /// The number and `suffix`.
    Plain { suffix: String },
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackParam {
    /// What `RackAction::Set` names: `rate`, `bands.0.gain_db`.
    pub key: String,
    /// `rack.<unit>.<key>`.
    pub id: String,
    pub label: String,
    /// The engine's unit (`Hz`, `s`, `dB` ...).
    pub unit: String,
    pub min: f64,
    pub max: f64,
    /// The menu's value (a double-click goes back to it).
    pub default: f64,
    pub value: f64,
    /// The value as the unit shows it ("0.4 Hz").
    pub text: String,
    pub display: RackDisplay,
    /// Shown on the unit (its place among the knobs); else behind ⋯.
    pub front: Option<usize>,
    /// How long a change glides (seconds).
    pub glide: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackOption {
    pub name: String,
    #[cfg_attr(feature = "typescript", ts(type = "number | string | boolean"))]
    pub value: Value,
    #[cfg_attr(feature = "typescript", ts(type = "(number | string | boolean)[]"))]
    pub choices: Vec<Value>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackUnitView {
    pub id: String,
    #[serde(rename = "type")]
    pub unit_type: String,
    /// Its name on the Mixer ("Room reverb").
    pub name: String,
    pub on: bool,
    /// What it costs (bus chain units; the strip's budget is
    /// `RackState::strip_budget`).
    pub cost: u32,
    pub options: Vec<RackOption>,
    /// Every parameter: the front ones (`front`) first in their order.
    pub params: Vec<RackParam>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackStripView {
    pub strip: RackStrip,
    /// The saved chain it was loaded from (its id and name), if any.
    pub chain: Option<String>,
    pub name: Option<String>,
    /// Edited since it was loaded.
    pub changed: bool,
    pub cost: u32,
    pub units: Vec<RackUnitView>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackMenuItem {
    #[serde(rename = "type")]
    pub unit_type: String,
    pub name: String,
    pub cost: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackMenuGroup {
    pub name: String,
    pub units: Vec<RackMenuItem>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackChainInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Shipped with NOTE (else the player's own, in the library).
    pub builtin: bool,
    pub units: usize,
    pub cost: u32,
}
/// Every strip's rack, the Add menu and the saved chains.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RackState {
    /// Moves with every change.
    pub revision: u64,
    /// The tracks, the drums, the master (a page shows the strips in use),
    /// then the song's shared channels.
    pub strips: Vec<RackStripView>,
    /// The song's shared channels: their names, controls and what each strip
    /// sends them. Their racks are among `strips`.
    pub shared: Vec<SharedChannel>,
    pub menu: Vec<RackMenuGroup>,
    pub chains: Vec<RackChainInfo>,
    pub max_units: usize,
    pub strip_budget: u32,
    pub session_budget: u32,
    /// What every rack costs now.
    pub session_cost: u32,
    /// A rack a song brought that could not play, in plain words.
    pub notice: Option<String>,
}
impl RackState {
    pub fn strip(&self, strip: RackStrip) -> Option<&RackStripView> {
        self.strips.iter().find(|s| s.strip == strip)
    }
}
