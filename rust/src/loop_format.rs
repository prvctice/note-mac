//! Stored loop schema and take-group normalization. No clocks or host effects.
//! The native structures are independent of the browser's JSON byte-buffer ABI.
use crate::signature::TimeSignature;
use crate::config::LEGACY_TRACKS;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

mod lanes;
mod shared;
pub use lanes::{lane_key, LaneControl};
pub(crate) use shared::shift_keys;
pub use shared::{SharedChannel, SharedControl, SharedEdit, SHARED_VERSION};

pub const MAX_BEATS: f64 = 4096.0;
/// The newest song format this build reads and writes (editing, shared channels and automation: version 10).
pub const LATEST_VERSION: u8 = 10;
/// The version of a song that holds recorded movement, or an audio part that
/// says which tempo it counts at. Songs with neither are stored as they were
/// before (at most 8).
pub const MOVES_VERSION: u8 = 9;
pub const MAX_NOTES: usize = 65_536;
/// The grids a track can quantize to, in beats: off, 1/4, 1/8, 1/16 and the
/// triplets of each (three in the time of two).
pub const GRID: [f64; 7] = [0.0, 1.0, 0.5, 0.25, 2.0 / 3.0, 1.0 / 3.0, 1.0 / 6.0];
/// The first of [`GRID`]'s triplets; a song that uses one needs
/// [`EDITING_VERSION`].
pub const FIRST_TRIPLET: usize = 4;
/// The version of a song that uses anything of version 10: a triplet quantize
/// or a quantize strength under 100%.
pub const EDITING_VERSION: u8 = 10;

/// A track's quantize: the grid's step in beats (0: off) and how far a note
/// moves toward it (1: all the way).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quant {
    pub step: f64,
    pub strength: f64,
}
impl From<f64> for Quant {
    fn from(step: f64) -> Self {
        Self { step, strength: 1.0 }
    }
}
/// A strength as a song keeps it.
pub fn clean_strength(strength: f64) -> f64 {
    if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        1.0
    }
}
/// No track pulls its notes less than all the way.
pub fn full_strength(strength: &[f64]) -> bool {
    strength.iter().all(|&s| s == 1.0)
}
/// The version a song needs for its quantize: [`EDITING_VERSION`] with a
/// triplet grid, a strength under 100%, or an audio part with a volume or a
/// fade (an older build would sound it otherwise), else `version`.
pub fn with_editing(
    version: u8,
    quantize: &[f64],
    strength: &[f64],
    layers: &[Layer],
    meter: Option<TimeSignature>,
    drums: Option<&crate::drum_machine::DrumMachine>,
) -> u8 {
    let triplet = quantize.iter().any(|q| GRID[FIRST_TRIPLET..].contains(q));
    let partial = quantize.iter().enumerate().any(|(t, &q)| {
        q != 0.0 && strength.get(t).is_some_and(|&s| s != 1.0)
    });
    let shaped = layers.iter().any(|l| l.audio.as_ref().is_some_and(AudioClip::shaped));
    let timed = meter.is_some_and(|m| !m.is_common()) || drums.is_some_and(|d| d.refitted());
    if triplet || partial || shaped || timed {
        version.max(EDITING_VERSION)
    } else {
        version
    }
}
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Round a musical reach up to complete bars, with the Looper boundary tolerance.
pub fn bar_length(beats: f64, bar: f64) -> f64 {
    bar.max((beats / bar - 1e-6).ceil() * bar)
}

/// A first take stopped this soon after a barline ends at that barline: the
/// larger of a quarter beat or 150 ms.
pub const STOP_GRACE_BEATS: f64 = 0.25;
pub const STOP_GRACE_SECONDS: f64 = 0.150;
/// The stop-grace window in beats at `tempo` (beats per minute).
pub fn stop_grace(tempo: f64) -> f64 {
    let seconds = if tempo.is_finite() && tempo > 0.0 {
        STOP_GRACE_SECONDS * tempo / 60.0
    } else {
        0.0
    };
    STOP_GRACE_BEATS.max(seconds)
}
/// The length of a first take stopped at `beats`: whole bars, except that a
/// stop at most `grace` beats past a barline (after the first bar) ends at
/// that barline instead of adding a bar the player did not mean.
pub fn first_take_length(beats: f64, bar: f64, grace: f64) -> f64 {
    let lower = (beats / bar).floor() * bar;
    if lower >= bar && beats - lower <= grace + 1e-9 {
        lower
    } else {
        bar_length(beats, bar)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct LoopNote {
    pub id: f64,
    pub beat: f64,
    pub duration: f64,
    pub midi: f64,
    pub velocity: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub raw: Option<f64>,
}

/// What a track records and plays: notes (the default) or audio input.
/// Stored loops before version 3 have only MIDI tracks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    #[default]
    Midi,
    Audio,
}
impl TrackKind {
    pub fn is_audio(self) -> bool {
        self == Self::Audio
    }
}
/// The recording an audio layer plays. `id` names the take file in the
/// host's audio store (`<id>.wav`); `at` is the song beat where the file's
/// first sample sits. The layer's `span` is the part of it that sounds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct AudioClip {
    pub id: String,
    pub at: f64,
    /// The tempo the take's beats are counted at, so the part follows the
    /// song's tempo. Absent: the take's own, when that is known (what is
    /// recorded follows). 0: none, the part keeps its own speed at any
    /// tempo. A song that says needs version 9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub tempo: Option<f64>,
    /// The part's volume in dB ([`GAIN_DB`]; 0: the take as recorded). A
    /// song that uses it, or a fade, needs [`EDITING_VERSION`].
    #[serde(default, skip_serializing_if = "unity")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<f64>"))]
    pub gain: f64,
    /// The fade in and the fade out, each `[start, end]` in beats from `at`,
    /// so they stay with the audio when the part moves and both halves of a
    /// split sound as the whole did.
    #[serde(default, rename = "fadeIn", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub fade_in: Option<[f64; 2]>,
    #[serde(default, rename = "fadeOut", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub fade_out: Option<[f64; 2]>,
}
/// The range of an audio part's volume, in dB.
pub const GAIN_DB: [f64; 2] = [-60.0, 12.0];
fn unity(gain: &f64) -> bool {
    *gain == 0.0
}
pub fn clean_gain(db: f64) -> f64 {
    if db.is_finite() {
        db.clamp(GAIN_DB[0], GAIN_DB[1])
    } else {
        0.0
    }
}
fn valid_fade([from, to]: [f64; 2]) -> bool {
    from.is_finite() && to.is_finite() && from.abs() <= 2.0 * MAX_BEATS && to <= 2.0 * MAX_BEATS && to > from
}
impl AudioClip {
    /// It sounds other than the take itself does.
    pub fn shaped(&self) -> bool {
        self.gain != 0.0 || self.fade_in.is_some() || self.fade_out.is_some()
    }
    /// The fade in's length from the part's start, in beats.
    pub fn fade_in_beats(&self, [start, end]: [f64; 2]) -> f64 {
        self.fade_in.map_or(0.0, |r| (self.at + r[1] - start).clamp(0.0, (end - start).max(0.0)))
    }
    /// The fade out's length back from the part's end, in beats.
    pub fn fade_out_beats(&self, [start, end]: [f64; 2]) -> f64 {
        self.fade_out.map_or(0.0, |r| (end - self.at - r[0]).clamp(0.0, (end - start).max(0.0)))
    }
    /// A fade of `beats` from the part's start (0: none).
    pub fn set_fade_in(&mut self, start: f64, beats: f64) {
        self.fade_in = (beats > 1e-9).then(|| [start - self.at, start - self.at + beats]);
    }
    /// A fade of `beats` up to the part's end (0: none).
    pub fn set_fade_out(&mut self, end: f64, beats: f64) {
        self.fade_out = (beats > 1e-9).then(|| [end - beats - self.at, end - self.at]);
    }
    /// The part's span changed from `was` to `now` by a trim: a fade at an
    /// edge that moved follows it, keeping its length.
    pub fn refade(&mut self, was: [f64; 2], now: [f64; 2]) {
        let (head, tail) = (self.fade_in_beats(was), self.fade_out_beats(was));
        let room = now[1] - now[0];
        if was[0] != now[0] {
            self.set_fade_in(now[0], head.min(room));
        }
        if was[1] != now[1] {
            self.set_fade_out(now[1], tail.min(room));
        }
    }
    /// A split at song beat `at`: what the halves keep. A fade across the cut
    /// stays on both, so they sound as the whole did.
    pub fn halves(&self, at: f64) -> (Self, Self) {
        let cut = at - self.at;
        let (mut left, mut right) = (self.clone(), self.clone());
        left.fade_out = left.fade_out.filter(|r| r[0] < cut - 1e-9);
        right.fade_in = right.fade_in.filter(|r| r[1] > cut + 1e-9);
        (left, right)
    }
    /// The whole of take `id` from song beat `at`, following the song when
    /// the take's own tempo is known.
    pub fn new(id: impl Into<String>, at: f64) -> Self {
        Self {
            id: id.into(),
            at,
            tempo: None,
            gain: 0.0,
            fade_in: None,
            fade_out: None,
        }
    }
}
/// A tempo a part can be counted at, or 0 for none.
pub fn valid_audio_tempo(tempo: f64) -> bool {
    tempo.is_finite() && (0.0..=1000.0).contains(&tempo)
}
/// A stable take identifier: 1–64 ASCII letters, digits, `-` or `_`.
pub fn valid_audio_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
/// Audio may start before the song (count-in pre-roll) or after it.
pub fn valid_audio_at(at: f64) -> bool {
    at.is_finite() && (-MAX_BEATS..=MAX_BEATS).contains(&at)
}
/// One field's chosen character in a song (desktop sound controls, format
/// version 3): the character document's id, the field's 2D position
/// (`[x, y]`, each 0..1) and the parameters set directly, by parameter id
/// (`attitude.deck.wow`), which override their axis mapping until reset.
///
/// With `own` the field is not a character document: it is the track's
/// instrument's own field (its definition's `attitude` or `environment`
/// section, read from the definition each time it is built), and
/// `character` names that instrument. One source of truth: editing the
/// instrument edits what the track plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct FieldSound {
    pub character: String,
    pub axes: [f64; 2],
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "Record<string, number>"))]
    pub parameters: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "boolean"))]
    pub own: bool,
}
/// Most directly set parameters a field stores.
pub const MAX_SOUND_PARAMETERS: usize = 512;
/// A character id: 1–64 characters of a-z, 0-9, `_` and `-`, starting with a
/// letter (the `note.character/1` rule).
pub fn valid_character_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}
/// A chain parameter id (`field.block.name`, `field.block.bands.N.name`).
pub fn valid_parameter_id(id: &str) -> bool {
    (3..=160).contains(&id.len()) && parameter_characters(id)
}
/// A rack unit's parameter id: its name alone (`q`, `rate`, `bands.N.name`).
pub fn valid_unit_parameter_id(id: &str) -> bool {
    (1..=48).contains(&id.len()) && parameter_characters(id)
}
fn parameter_characters(id: &str) -> bool {
    id.bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}
impl FieldSound {
    pub fn valid(&self) -> bool {
        valid_character_id(&self.character)
            && self
                .axes
                .iter()
                .all(|a| a.is_finite() && (0.0..=1.0).contains(a))
            && self.parameters.len() <= MAX_SOUND_PARAMETERS
            && self
                .parameters
                .iter()
                .all(|(id, v)| valid_parameter_id(id) && v.is_finite())
    }
}
/// A track's sound beyond its instrument: its attitude and, when the track
/// does not play into the song's environment, its own environment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct TrackSound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub attitude: Option<FieldSound>,
    /// The track's own environment; absent: the song's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub environment: Option<FieldSound>,
    /// The player controls (the pad and three knobs) of the track's
    /// instrument; absent: its resting position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub controls: Option<TrackControls>,
}
impl TrackSound {
    pub fn is_empty(&self) -> bool {
        self.attitude.is_none() && self.environment.is_none() && self.controls.is_none()
    }
}
/// Where a track's instrument's player controls sit (`pad_x`, `pad_y`,
/// `k1`, `k2`, `k3`, `glide`, each 0..1), for the instrument they were set on: a
/// track that changes instrument starts the new one at its resting
/// position, and the old values return with the old instrument.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct TrackControls {
    pub instrument: String,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub values: BTreeMap<String, f64>,
}
/// Most controls a track stores (the format's macro limit).
pub const MAX_TRACK_CONTROLS: usize = 8;
impl TrackControls {
    pub fn valid(&self) -> bool {
        valid_character_id(&self.instrument)
            && self.values.len() <= MAX_TRACK_CONTROLS
            && self.values.iter().all(|(name, v)| {
                (1..=24).contains(&name.len())
                    && name.starts_with(|c: char| c.is_ascii_lowercase())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    && v.is_finite()
                    && (0.0..=1.0).contains(v)
            })
    }
}
/// A stock instrument's knob that changed meaning: songs saved before
/// `since` (their `savedAt`, ms since the epoch) hold a value for `control`
/// that meant something else, so it is not read as the new control: the
/// knob opens at its resting position ([`SongSound::retire_stale`]).
pub struct RetiredControl {
    pub instrument: &'static str,
    pub control: &'static str,
    pub since: f64,
}
/// The stock Electric piano's `k2` was Tremolo speed until the Pedal took
/// its place (2026-11-12 00:17:28 -05:00; the tremolo is fixed at
/// 3.8 Hz since). A song's save time is the only thing that tells the two
/// apart (its controls carry no revision), and no build with the Pedal
/// existed before that moment, so a song saved since is never touched.
/// Songs saved after it by an older build, or reopened and saved again by a
/// Pedal build before this rule existed, keep their value as the Pedal.
pub const RETIRED_CONTROLS: &[RetiredControl] = &[RetiredControl {
    instrument: "note-electric-piano",
    control: "k2",
    since: 1_794_460_648_000.0,
}];
/// A song's sound fields (format version 3, desktop): the environment the
/// whole song shares (absent: the room) and each track's attitude and
/// environment override.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SongSound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub environment: Option<FieldSound>,
    #[serde(default)]
    pub tracks: Vec<TrackSound>,
}
impl SongSound {
    /// Nothing chosen: the song plays as it always has.
    pub fn is_empty(&self) -> bool {
        self.environment.is_none() && self.tracks.iter().all(TrackSound::is_empty)
    }
    /// Read a stored `sound` value for `tracks` tracks. A malformed or
    /// invalid value is dropped (the song still opens, as it sounded before
    /// sound fields existed); a valid one is padded or cut to `tracks`.
    pub fn read(value: &Value, tracks: usize) -> Option<Self> {
        let mut sound: Self = serde_json::from_value(value.clone()).ok()?;
        let fields = sound
            .tracks
            .iter()
            .flat_map(|t| [&t.attitude, &t.environment])
            .chain([&sound.environment])
            .flatten();
        if sound.tracks.len() > 64
            || !fields.into_iter().all(FieldSound::valid)
            || !sound
                .tracks
                .iter()
                .filter_map(|t| t.controls.as_ref())
                .all(TrackControls::valid)
        {
            return None;
        }
        sound.tracks.resize(tracks, TrackSound::default());
        (!sound.is_empty()).then_some(sound)
    }
    /// A song saved at `saved_at` (`savedAt`, ms since the epoch; `None`: it
    /// does not say, and nothing is retired): each track's value for a
    /// [`RETIRED_CONTROLS`] knob saved before it changed meaning goes, so
    /// the knob opens at its resting position. Whether anything went.
    pub fn retire_stale(&mut self, saved_at: Option<f64>) -> bool {
        let Some(saved_at) = saved_at.filter(|t| t.is_finite()) else {
            return false;
        };
        let mut changed = false;
        for track in &mut self.tracks {
            let Some(controls) = track.controls.as_mut() else {
                continue;
            };
            let mut retired_here = false;
            for retired in RETIRED_CONTROLS {
                if controls.instrument == retired.instrument && saved_at < retired.since {
                    retired_here |= controls.values.remove(retired.control).is_some();
                }
            }
            if retired_here && controls.values.is_empty() {
                track.controls = None;
            }
            changed |= retired_here;
        }
        changed
    }
}
/// One effect unit of a strip's rack (desktop, format version 7): a chain
/// block of `kind` (`phaser`, `tape`, `plate` ...; `note_instrument::rack`
/// knows them), its id in the rack, whether it is on, its options (what is
/// not a parameter: a phaser's `stages`, an EQ's band shapes) and every
/// parameter's value (`name`, or `bands.N.name`). Plain numbers only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct RackUnit {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<bool>"))]
    pub on: bool,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "Record<string, unknown>"))]
    pub options: serde_json::Map<String, Value>,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub values: BTreeMap<String, f64>,
}
fn on() -> bool {
    true
}
fn is_on(on: &bool) -> bool {
    *on
}
pub(crate) fn is_false(b: &bool) -> bool {
    !*b
}
/// Most units a rack holds.
pub const MAX_RACK_UNITS: usize = 8;
/// A rack unit's or block's id: 1–24 of a-z, 0-9 and `_`, starting with a
/// letter.
pub fn valid_unit_id(id: &str) -> bool {
    (1..=24).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
impl RackUnit {
    pub fn valid(&self) -> bool {
        valid_unit_id(&self.kind)
            && valid_unit_id(&self.id)
            && self.options.len() <= 16
            && self.values.len() <= 96
            && self
                .values
                .iter()
                .all(|(k, v)| valid_unit_parameter_id(k) && v.is_finite())
    }
}
/// A strip's rack: its units in order, and the saved chain it was loaded
/// from (`chain`, its id; `name`, its name then) and whether it has been
/// edited since.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Rack {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub chain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<bool>"))]
    pub edited: bool,
    pub units: Vec<RackUnit>,
}
impl Rack {
    pub fn valid(&self) -> bool {
        self.units.len() <= MAX_RACK_UNITS
            && self.units.iter().all(RackUnit::valid)
            && self
                .units
                .iter()
                .enumerate()
                .all(|(i, u)| self.units[..i].iter().all(|o| o.id != u.id))
            && self.chain.as_ref().is_none_or(|c| valid_character_id(c))
            && self.name.as_ref().is_none_or(|n| n.chars().count() <= 48)
    }
}
/// Which strip a rack belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "kind", content = "track", rename_all = "camelCase")]
pub enum RackStrip {
    Track(usize),
    Drums,
    Master,
    /// A shared effect channel, by its id ([`SharedChannel::id`]).
    Shared(u32),
}
impl RackStrip {
    pub fn volume_key(self) -> String {
        match self {
            Self::Track(t) => format!("track{t}"),
            Self::Drums => "drums".into(),
            Self::Master => "master".into(),
            Self::Shared(id) => format!("shared{id}"),
        }
    }
}

/// [song beat, fraction of the strip's gain]. Linear interpolation can
/// reach silence exactly. No curve can amplify the underlying mix.
pub fn valid_volume(points: &[[f64; 2]]) -> bool {
    points.len() <= 512
        && points.iter().all(|[b, g]| (0.0..=MAX_BEATS).contains(b) && (0.0..=1.0).contains(g))
        && points.windows(2).all(|p| p[0][0] < p[1][0])
}

pub fn volume_at(points: &[[f64; 2]], beat: f64) -> f32 {
    let i = points.partition_point(|p| p[0] <= beat);
    if i == 0 {
        return points.first().map_or(1.0, |p| p[1] as f32);
    }
    let [a, x] = points[i - 1];
    let Some(&[b, y]) = points.get(i) else { return x as f32 };
    (x + (y - x) * ((beat - a) / (b - a))) as f32
}

/// The song's racks (desktop, format version 7): each track's, the drums'
/// and the master's. Absent (and a song saves as it did before racks)
/// while no strip has a unit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SongRacks {
    /// Independent from the effects list. Replacing a chain preserves the lane.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "Record<string, [number, number][]>"))]
    pub volume: BTreeMap<String, Vec<[f64; 2]>>,
    /// Automation of every other control, by [`lane_key`] (version 10).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "Record<string, [number, number][]>"))]
    pub lanes: BTreeMap<String, Vec<[f64; 2]>>,
    #[serde(default)]
    pub tracks: Vec<Option<Rack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub drums: Option<Rack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub master: Option<Rack>,
    /// The shared effect channels, in the order the Mixer shows them
    /// (version 10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<Vec<SharedChannel>>"))]
    pub shared: Vec<SharedChannel>,
}
impl SongRacks {
    /// No strip has a unit.
    pub fn is_empty(&self) -> bool {
        self.volume.is_empty()
            && self.lanes.is_empty()
            && self.shared.is_empty()
            && self.tracks.iter().flatten().all(|r| r.units.is_empty())
            && self.drums.as_ref().is_none_or(|r| r.units.is_empty())
            && self.master.as_ref().is_none_or(|r| r.units.is_empty())
    }
    pub fn get(&self, strip: RackStrip) -> Option<&Rack> {
        match strip {
            RackStrip::Track(t) => self.tracks.get(t)?.as_ref(),
            RackStrip::Drums => self.drums.as_ref(),
            RackStrip::Master => self.master.as_ref(),
            RackStrip::Shared(id) => self.channel(id)?.rack.as_ref(),
        }
    }
    /// Put `rack` on `strip` (`None`, or a rack without units: none);
    /// `tracks` long.
    pub fn set(&mut self, strip: RackStrip, rack: Option<Rack>, tracks: usize) {
        let rack = rack.filter(|r| !r.units.is_empty());
        let was = if self.lanes.is_empty() { None } else { self.get(strip).cloned() };
        match strip {
            RackStrip::Track(t) => {
                if self.tracks.len() < tracks {
                    self.tracks.resize(tracks, None);
                }
                if let Some(slot) = self.tracks.get_mut(t) {
                    *slot = rack;
                }
            }
            RackStrip::Drums => self.drums = rack,
            RackStrip::Master => self.master = rack,
            RackStrip::Shared(id) => {
                if let Some(c) = self.channel_mut(id) {
                    c.rack = rack;
                }
            }
        }
        self.drop_effect_lanes(strip, was.as_ref());
    }
    /// Decode each strip and each volume lane independently. A damaged
    /// strip in a local autosave must not erase any other mix data. Imports
    /// can additionally require a complete decode before accepting a file.
    fn decode(value: &Value, tracks: usize) -> (Option<Self>, bool) {
        if value.is_null() {
            return (None, true);
        }
        let mut intact = value.is_object();
        let mut strip = |value: &Value| {
            if value.is_null() {
                return None;
            }
            match Rack::deserialize(value) {
                Ok(r) if r.valid() => (!r.units.is_empty()).then_some(r),
                _ => {
                    intact = false;
                    None
                }
            }
        };
        let mut racks = Self {
            tracks: (0..tracks).map(|t| strip(&value["tracks"][t])).collect(),
            master: strip(&value["master"]),
            drums: strip(&value["drums"]),
            volume: BTreeMap::new(),
            lanes: BTreeMap::new(),
            shared: Vec::new(),
        };
        let (shared, whole) = Self::read_shared(value.get("shared"), tracks);
        racks.shared = shared;
        intact &= whole;
        if let Some(raw) = value.get("tracks") {
            intact &= raw.as_array().is_some_and(|list| list.iter().skip(tracks).all(Value::is_null));
        }
        if let Some(raw) = value.get("volume") {
            intact &= raw.is_object();
            for (key, lane) in raw.as_object().into_iter().flatten() {
                let known = matches!(key.as_str(), "master" | "drums")
                    || (0..tracks).any(|t| *key == RackStrip::Track(t).volume_key())
                    || racks.shared.iter().any(|c| *key == RackStrip::Shared(c.id).volume_key());
                if known && lane.as_array().is_some_and(|points| points.len() <= 512) {
                    if let Ok(points) = Vec::<[f64; 2]>::deserialize(lane) {
                        if valid_volume(&points) {
                            if !points.is_empty() {
                                racks.volume.insert(key.clone(), points);
                            }
                            continue;
                        }
                    }
                }
                intact = false;
            }
        }
        intact &= racks.read_lanes(value.get("lanes"), tracks);
        ((!racks.is_empty()).then_some(racks), intact)
    }

    pub fn read(value: &Value, tracks: usize) -> Option<Self> {
        Self::decode(value, tracks).0
    }

    /// A file import must not silently lose even one damaged automation lane.
    pub fn valid_for_import(value: &Value, tracks: usize) -> bool {
        Self::decode(value, tracks).1
    }
}
/// The version a song needs with its racks: at least 7 when a strip has a
/// unit (an older build refuses the song rather than play it without its
/// effects and drop them on its next save), 8 with a volume lane and
/// [`SHARED_VERSION`] with a shared channel or another lane, else `version`.
pub fn with_racks(version: u8, racks: Option<&SongRacks>) -> u8 {
    if racks.is_some_and(|r| !r.shared.is_empty() || !r.lanes.is_empty()) {
        version.max(SHARED_VERSION)
    } else if racks.is_some_and(|r| !r.volume.is_empty()) {
        version.max(8)
    } else if racks.is_some_and(|r| !r.is_empty()) {
        version.max(7)
    } else {
        version
    }
}
/// The stored format version a document needs: 9 when a part moves over time
/// or an audio part says which tempo it counts at (older builds refuse the
/// song rather than play that part at another speed), 6 when it uses more than
/// [`LEGACY_TRACKS`] tracks (older builds then refuse the song rather than
/// open it without its later tracks; a 6 still carries any drum samples),
/// 5 with drums that play user samples, 4 with drums (older builds then
/// refuse the song rather than open it without its drums or with the kit in
/// place of its samples), otherwise [`required_version`]. `tracks` is the
/// song's count of tracks in use.
pub fn version_for(
    kinds: &[TrackKind],
    layers: &[Layer],
    sound: Option<&SongSound>,
    drums: Option<&crate::drum_machine::DrumMachine>,
    tracks: usize,
) -> u8 {
    // (`tracks` is never fewer than the parts reach on the desktop; the
    // website's reader passes LEGACY_TRACKS and never writes a 6.)
    let counted = |l: &Layer| l.audio.as_ref().is_some_and(|a| a.tempo.is_some());
    if layers.iter().any(|l| !l.moves.is_empty() || counted(l)) {
        return MOVES_VERSION;
    }
    if tracks > LEGACY_TRACKS {
        return 6;
    }
    match drums {
        Some(drums) => drums_version(drums),
        None => required_version(kinds, layers, sound),
    }
}
/// The version a song with this drum machine is stored as: 5 when a voice
/// plays a user sample, else 4.
pub fn drums_version(drums: &crate::drum_machine::DrumMachine) -> u8 {
    if drums.uses_samples() {
        5
    } else {
        4
    }
}
/// The tracks a saved song uses when it does not say ([`LoopData::tracks`]
/// absent): [`LEGACY_TRACKS`], or as many as its parts, kinds and sound
/// fields reach.
pub fn inferred_tracks(kinds: &[TrackKind], layers: &[Layer], sound: Option<&SongSound>) -> usize {
    used_tracks(kinds, layers, sound).max(LEGACY_TRACKS)
}
/// One past the last track that holds a part, is an audio track or has its
/// own sound fields (an attitude or environment) (0 when none does). A
/// track's player controls do not count: like its instrument, a host gives
/// every track those, used or not.
pub fn used_tracks(kinds: &[TrackKind], layers: &[Layer], sound: Option<&SongSound>) -> usize {
    let layers = layers.iter().map(|l| l.track as usize + 1).max().unwrap_or(0);
    let kinds = kinds.iter().rposition(|k| k.is_audio()).map_or(0, |t| t + 1);
    let sound = sound
        .and_then(|s| {
            s.tracks
                .iter()
                .rposition(|t| t.attitude.is_some() || t.environment.is_some())
        })
        .map_or(0, |t| t + 1);
    layers.max(kinds).max(sound)
}
/// The stored format version a document needs: 3 when it uses audio tracks
/// or sound fields, otherwise the established version 2.
pub fn required_version(kinds: &[TrackKind], layers: &[Layer], sound: Option<&SongSound>) -> u8 {
    if kinds.iter().any(|k| k.is_audio())
        || layers.iter().any(|l| l.audio.is_some())
        || sound.is_some_and(|s| !s.is_empty())
    {
        3
    } else {
        2
    }
}
pub fn all_midi(kinds: &[TrackKind]) -> bool {
    kinds.iter().all(|k| !k.is_audio())
}

/// A sample of both wheels on the part's beat clock. Keep the original
/// 14-bit MIDI value. pad_y is CC1 routed to Sound Y, never a saved knob edit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct WheelPoint {
    pub beat: f64,
    pub bend: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub pad_y: Option<u8>,
}
pub const MAX_WHEEL_POINTS: usize = 65536;

/// Recorded movement of one control on the part's beat clock. `to` is a
/// sound control ([`MOVE_CONTROLS`], values 0 to 1) or a
/// parameter of a unit in the track's rack (`fx:<unit>.<param>`, the
/// parameter's own value). Points are `[beat, value]`, joined by straight
/// lines; the last one holds to the end of the part.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MoveLane {
    pub to: String,
    pub points: Vec<[f64; 2]>,
}
/// Most controls one part moves, and most points in all of them.
pub const MAX_MOVE_LANES: usize = 64;
pub const MAX_MOVE_POINTS: usize = 65536;
/// The sound controls movement can be recorded on.
pub const MOVE_CONTROLS: [&str; 6] = ["pad_x", "pad_y", "k1", "k2", "k3", "glide"];

/// The rack unit and parameter a movement target names, if it names one.
pub fn rack_target(to: &str) -> Option<(&str, &str)> {
    to.strip_prefix("fx:")?.split_once('.')
}
/// Whether `value` is one movement target `to` can hold.
pub fn valid_move(to: &str, value: f64) -> bool {
    if MOVE_CONTROLS.contains(&to) {
        return (0.0..=1.0).contains(&value);
    }
    value.is_finite()
        && rack_target(to)
            .is_some_and(|(unit, param)| valid_unit_id(unit) && valid_unit_parameter_id(param))
}
/// A part's movement as a file or clipboard may hold it, its beats no
/// earlier than `earliest`.
pub fn valid_moves(lanes: &[MoveLane], earliest: f64) -> bool {
    lanes.len() <= MAX_MOVE_LANES
        && lanes.iter().map(|l| l.points.len()).sum::<usize>() <= MAX_MOVE_POINTS
        && lanes.iter().enumerate().all(|(i, lane)| {
            !lane.points.is_empty()
                && lanes[..i].iter().all(|other| other.to != lane.to)
                && lane.points.iter().all(|&[beat, value]| {
                    (earliest..=MAX_BEATS).contains(&beat) && valid_move(&lane.to, value)
                })
                && lane.points.windows(2).all(|p| p[1][0] >= p[0][0])
        })
}
impl MoveLane {
    /// The value at `beat`: none before the first point.
    pub fn at(&self, beat: f64) -> Option<f64> {
        let next = self.points.partition_point(|p| p[0] <= beat + 1e-9);
        let [a, x] = self.points[next.checked_sub(1)?];
        let Some(&[b, y]) = self.points.get(next) else {
            return Some(x);
        };
        Some(x + (y - x) * ((beat - a) / (b - a)).clamp(0.0, 1.0))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Layer {
    pub track: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wheels: Vec<WheelPoint>,
    /// Recorded knob movement (format version 9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<Vec<MoveLane>>", optional))]
    pub moves: Vec<MoveLane>,
    pub notes: Vec<LoopNote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub group: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub take: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub active: Option<bool>,
    /// Authored part boundaries in absolute song beats. Absent in older loops.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub span: Option<[f64; 2]>,
    /// The span is a trim (MIDI parts): notes that start outside it are kept
    /// but silent until the part is trimmed back out. Readers without it
    /// sound every note, as before. Absent unless trimmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub trimmed: Option<bool>,
    /// An audio take (format version 3). Audio layers carry no notes and
    /// always have a `span`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub audio: Option<AudioClip>,
    /// A live loop (optional): the part repeats from the end of its span
    /// until this song beat, and every repeat plays the part as it is now.
    /// Readers without it play the part once.
    #[serde(default, rename = "loopEnd", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional, rename = "loopEnd"))]
    pub loop_end: Option<f64>,
    /// The Looper's name for this part while the song is open: it survives
    /// moves, trims, undo and the deletion of other parts, so a selection can
    /// follow it. Never stored, and not part of the layer's value.
    #[serde(skip)]
    #[cfg_attr(feature = "typescript", ts(skip))]
    pub key: u64,
}
impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        self.track == other.track
            && self.notes == other.notes
            && self.wheels == other.wheels
            && self.moves == other.moves
            && self.group == other.group
            && self.take == other.take
            && self.active == other.active
            && self.span == other.span
            && self.trimmed == other.trimmed
            && self.audio == other.audio
            && self.loop_end == other.loop_end
    }
}

/// Both the original timing and the snapped timing precede the cut.
pub(crate) fn before_trim(trimmed: Option<bool>, span: Option<[f64; 2]>, note: &LoopNote) -> bool {
    trimmed == Some(true) && span.is_some_and(|[start, _]| {
        note.beat < start - 1e-9 && note.raw.is_none_or(|raw| raw < start - 1e-9)
    })
}

impl Layer {
    pub fn before_trim(&self, note: &LoopNote) -> bool {
        before_trim(self.trimmed, self.span, note)
    }
    /// The recorded wheels moved by `delta` beats. `keep_prefix`: points a
    /// trim hides may lie before the song. Without it, one point at the
    /// song's start holds the state the wheels had there.
    pub fn shifted_wheels(&self, delta: f64, keep_prefix: bool) -> Vec<WheelPoint> {
        let mut points: Vec<_> = self.wheels.iter().map(|p| WheelPoint {
            beat: (p.beat + delta).clamp(-MAX_BEATS, MAX_BEATS), ..*p
        }).collect();
        if !keep_prefix {
            let first = points.partition_point(|p| p.beat < 0.0);
            let held = first.checked_sub(1).map(|i| WheelPoint { beat: 0.0, ..points[i] });
            let replaced = points.get(first).is_some_and(|p| p.beat <= 1e-9);
            points.splice(..first, held.filter(|_| !replaced));
        }
        points
    }
    /// The recorded knob movement moved by `delta` beats, as
    /// [`Layer::shifted_wheels`]: the point at the song's start holds the
    /// value the knob passed there.
    pub fn shifted_moves(&self, delta: f64, keep_prefix: bool) -> Vec<MoveLane> {
        let mut lanes = self.moves.clone();
        for lane in &mut lanes {
            let start = lane.at(-delta);
            for point in &mut lane.points {
                point[0] = (point[0] + delta).clamp(-MAX_BEATS, MAX_BEATS);
            }
            if !keep_prefix {
                let first = lane.points.partition_point(|p| p[0] < 0.0);
                let replaced = lane.points.get(first).is_some_and(|p| p[0] <= 1e-9);
                let held = start.filter(|_| first > 0 && !replaced);
                lane.points.splice(..first, held.map(|value| [0.0, value]));
            }
        }
        lanes
    }
    /// The beat of the part's own material that sounds at song beat `beat`
    /// (none outside the part and its live loop).
    pub fn local_beat(&self, beat: f64) -> Option<f64> {
        let [start, end] = self.span?;
        if beat < start || beat >= self.loop_end.unwrap_or(end) {
            return None;
        }
        Some(if beat < end {
            beat
        } else {
            start + (beat - start) % (end - start)
        })
    }
    pub fn wheel_at(&self, beat: f64) -> Option<WheelPoint> {
        let at = self.local_beat(beat)?;
        let next = self.wheels.partition_point(|p| p.beat <= at + 1e-9);
        next.checked_sub(1).map(|i| self.wheels[i])
    }

    /// The one way to change a part's span or its live loop. The loop end
    /// is kept only while it is a loop end for the new span
    /// ([`valid_loop`]); otherwise the part plays once, exactly as
    /// [`instances`] already plays it. A part without a span has no loop.
    /// So a part's stored loop end is always one that loads again.
    pub fn set_span_and_loop(&mut self, span: Option<[f64; 2]>, loop_end: Option<f64>) {
        // Expanding a cut may uncover just one of a quantized note's
        // two onsets. Keep both representable once the note is audible,
        // as for an audible note moved directly to the song boundary.
        if self.trimmed == Some(true) && span.map(|s| s[0]) < self.span.map(|s| s[0]) {
            for note in &mut self.notes {
                if !before_trim(self.trimmed, span, note) {
                    note.beat = note.beat.max(0.0);
                    note.raw = note.raw.map(|r| r.max(0.0));
                }
            }
        }
        self.span = span;
        self.loop_end = span.and_then(|span| loop_end.filter(|&e| valid_loop(span, e)));
    }
    /// A new span; the part's loop end stays only where it is still valid.
    pub fn set_span(&mut self, span: Option<[f64; 2]>) {
        self.set_span_and_loop(span, self.loop_end);
    }
    /// A new loop end (`None` ends the loop), kept only where it is valid
    /// for the part's span.
    pub fn set_loop_end(&mut self, loop_end: Option<f64>) {
        self.set_span_and_loop(self.span, loop_end);
    }
}

/// Most repeats a live loop plays after its part.
pub const MAX_REPEATS: usize = 256;

pub fn valid_span(span: [f64; 2]) -> bool {
    span.into_iter().all(f64::is_finite)
        && span[0] >= 0.0
        && span[1] > span[0]
        && span[1] <= MAX_BEATS
}

/// Whether a note of `layer` sounds: every note does, except that a trimmed
/// MIDI part sounds only the notes whose onset, as played or as quantized,
/// lies inside its span. The trim hides the others without deleting them.
pub fn sounds(layer: &Layer, note: &LoopNote) -> bool {
    let (Some(true), Some([start, end])) = (layer.trimmed, layer.span) else {
        return true;
    };
    let inside = |beat: f64| beat >= start - 1e-9 && beat < end - 1e-9;
    inside(note.beat) || note.raw.is_some_and(inside)
}

/// A loop end for a part spanning `span`: after the part, at most
/// [`MAX_REPEATS`] repeats (the last may be partial), inside the song limit.
pub fn valid_loop(span: [f64; 2], end: f64) -> bool {
    end.is_finite()
        && valid_span(span)
        && end > span[1] + 1e-9
        && end <= MAX_BEATS
        && repeat_count(span, end) <= MAX_REPEATS
}
/// A live loop's end this little past a barline (less than a sixteenth
/// note), with no note starting in between, is a sliver: see
/// [`settle_loop_end`].
pub const LOOP_SLIVER_BEATS: f64 = 0.25;
/// Where a live loop of a part spanning `span`, asked to end at `end`,
/// ends: at the barline before `end` when `end` overshoots it by less than
/// [`LOOP_SLIVER_BEATS`], no repeat starts a note in the overshoot and the
/// part still repeats past its end there; otherwise at `end`. `onsets`:
/// where the notes it repeats start, in beats from the part's start. A loop
/// dragged freely to a hair past bar 16 ends at bar 16, so the song (whole
/// bars) does not grow an almost silent 17th bar, in playback and export
/// alike. A loop end on the sixteenth grid is never moved. The Looper's loop
/// ([`settled_loop_end`]) and the timeline's loop drag preview share it.
pub fn settle_loop_end(
    span: [f64; 2],
    end: f64,
    bar: f64,
    onsets: impl IntoIterator<Item = f64>,
) -> f64 {
    if !(end.is_finite() && bar.is_finite() && bar > 0.0) {
        return end;
    }
    let barline = (end / bar).floor() * bar;
    let over = end - barline;
    if !(over > 1e-9 && over < LOOP_SLIVER_BEATS - 1e-9) || !valid_loop(span, barline) {
        return end;
    }
    let width = span[1] - span[0];
    // A note `o` beats into the part starts each repeat k (1, 2, …) at
    // span end + o + (k − 1) × width: the first at or after the barline.
    let starts = onsets.into_iter().any(|o| {
        let first = span[1] + o;
        let k = ((barline - 1e-9 - first) / width).ceil().max(0.0);
        let at = first + k * width;
        at < end - 1e-9
    });
    if starts {
        end
    } else {
        barline
    }
}
/// [`settle_loop_end`] for a part, or a take group's takes (`parts`, which
/// share one span): the notes its sounding takes repeat. An audio part's
/// repeat may hold sound anywhere: its loop end stays.
pub fn settled_loop_end(parts: &[&Layer], end: f64, bar: f64) -> f64 {
    let Some(span) = parts.first().and_then(|l| l.span) else {
        return end;
    };
    let sounding: Vec<&&Layer> = parts.iter().filter(|l| l.active != Some(false)).collect();
    if parts.iter().any(|l| l.span != Some(span)) || sounding.iter().any(|l| l.audio.is_some()) {
        return end;
    }
    let onsets = sounding.iter().flat_map(|layer| {
        layer
            .notes
            .iter()
            .filter(|n| repeats_note(layer, n))
            .map(|n| n.beat - span[0])
    });
    settle_loop_end(span, end, bar, onsets)
}
/// How many repeats (whole or partial) follow a part spanning `span` that
/// loops until `end`.
pub fn repeat_count(span: [f64; 2], end: f64) -> usize {
    let width = span[1] - span[0];
    if !(width > 0.0) || !(end > span[1] + 1e-9) {
        return 0;
    }
    ((end - span[1]) / width - 1e-9).ceil().max(0.0) as usize
}
/// Where a part sounds: its own span (offset 0), then each repeat of a live
/// loop (offset k × its width) up to its loop end, the last cut there. Each
/// is the offset from the part as stored and the song beats it covers. A
/// part without a span (an older song before it is opened) covers
/// everything once.
pub fn instances(layer: &Layer) -> impl Iterator<Item = (f64, [f64; 2])> {
    let (span, end) = match layer.span {
        Some(span) => (span, layer.loop_end.filter(|&e| valid_loop(span, e))),
        None => ([0.0, MAX_BEATS], None),
    };
    let width = span[1] - span[0];
    let repeats = end.map_or(0, |e| repeat_count(span, e));
    (0..=repeats).map(move |k| {
        let offset = k as f64 * width;
        let to = span[1] + offset;
        (offset, [span[0] + offset, end.map_or(to, |e| to.min(e))])
    })
}
/// Where a part's last repeat ends: its loop end, else its span's end.
pub fn visible_end(layer: &Layer) -> Option<f64> {
    layer.span?;
    instances(layer).last().map(|(_, w)| w[1])
}
/// Whether a note is part of what a live loop repeats: it sounds and starts
/// inside the part's span.
pub fn repeats_note(layer: &Layer, n: &LoopNote) -> bool {
    layer.span.is_some_and(|[start, end]| {
        sounds(layer, n) && n.beat >= start - 1e-9 && n.beat < end - 1e-9
    })
}
/// How many notes a part sounds, its repeats included (an upper bound: a
/// partial last repeat is counted whole).
pub fn expanded_len(layer: &Layer) -> usize {
    let repeated = layer
        .notes
        .iter()
        .filter(|n| repeats_note(layer, n))
        .count();
    layer.notes.len() + repeated * (instances(layer).count() - 1)
}
/// The notes a part sounds, as song notes: those of the part itself that
/// [`sounds`] keeps, then each repeat of a live loop: the notes that start
/// inside the part's span, moved by the repeat's offset, those starting in
/// the repeat's window and cut at the loop end. `budget` caps the repeated
/// notes (the expanded song stays within [`MAX_NOTES`]); the part's own are
/// always given. Each comes with its repeat number (0: the part itself).
pub fn sounding_notes<'a>(
    layer: &'a Layer,
    budget: &'a mut usize,
) -> impl Iterator<Item = (usize, LoopNote)> + 'a {
    instances(layer)
        .enumerate()
        .flat_map(move |(k, (offset, [from, to]))| {
            layer.notes.iter().filter_map(move |n| {
                if k == 0 {
                    return sounds(layer, n).then(|| (0, n.clone()));
                }
                if !repeats_note(layer, n) {
                    return None;
                }
                let beat = n.beat + offset;
                if beat < from - 1e-9 || beat >= to - 1e-9 {
                    return None;
                }
                let mut note = n.clone();
                note.beat = beat;
                note.raw = n.raw.map(|r| r + offset);
                note.duration = note.duration.min(to - beat);
                Some((k, note))
            })
        })
        .filter(move |(k, _)| {
            if *k == 0 {
                return true;
            }
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            true
        })
}
/// Every note the arrangement plays, mute and solo aside, with its track:
/// each note part's active take, what its trim keeps, and its live loop's
/// repeats (within the song's note limit), in part order. What a MIDI
/// export of the song holds.
pub fn song_notes(layers: &[Layer]) -> Vec<(usize, LoopNote)> {
    let mut budget = repeat_budget(layers);
    let mut out = Vec::new();
    for layer in layers {
        let playing = layer.group.is_none_or(|g| g == 0.0) || layer.active == Some(true);
        if layer.audio.is_some() || !playing {
            continue;
        }
        for (_, note) in sounding_notes(layer, &mut budget) {
            out.push((layer.track as usize, note));
        }
    }
    out
}
/// What the song's repeats may add: [`MAX_NOTES`] less every stored note.
pub fn repeat_budget(layers: &[Layer]) -> usize {
    MAX_NOTES.saturating_sub(layers.iter().map(|l| l.notes.len()).sum())
}

/// What sounds of each audio part. A track is one lane: a later layer
/// covers the span it overlaps of the earlier layers on its track, so a new
/// recording replaces what it was recorded over while the older parts are
/// kept (undo, or moving the new part away, uncovers them). Layer order is
/// the stacking order; recording, duplicate and paste add on top, and a live
/// loop's repeats stack with their part. Returns each `audible` audio
/// layer's instances (see [`instances`]) in order: the layer's index, the
/// instance's offset and its sounding spans.
pub fn audio_cover(
    layers: &[Layer],
    audible: impl Fn(&Layer) -> bool,
) -> Vec<(usize, f64, Vec<[f64; 2]>)> {
    let lane: Vec<(usize, f64, f64, [f64; 2])> = layers
        .iter()
        .enumerate()
        .filter(|(_, l)| l.audio.is_some() && l.span.is_some() && audible(l))
        .flat_map(|(i, l)| instances(l).map(move |(offset, w)| (i, offset, l.track, w)))
        .collect();
    lane.iter()
        .enumerate()
        .map(|(at, &(index, offset, track, span))| {
            let mut sounding = vec![span];
            for &(_, _, other, [a, b]) in &lane[at + 1..] {
                if other != track {
                    continue;
                }
                sounding = sounding
                    .into_iter()
                    .flat_map(|[s, e]| {
                        if b <= s || a >= e {
                            vec![[s, e]]
                        } else {
                            [[s, a], [b, e]]
                                .into_iter()
                                .filter(|[s, e]| e - s > 1e-9)
                                .collect()
                        }
                    })
                    .collect();
            }
            (index, offset, sounding)
        })
        .collect()
}

/// Translate a valid whole part while preserving its width at song boundaries.
pub fn span_delta(span: [f64; 2], delta: f64) -> f64 {
    (if delta.is_nan() { 0.0 } else { delta }).clamp(-span[0], MAX_BEATS - span[1])
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(rename = "LoopDocument"))]
pub struct LoopData {
    #[cfg_attr(feature = "typescript", ts(type = "2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10"))]
    pub version: u8,
    pub length: f64,
    pub layers: Vec<Layer>,
    pub muted: Vec<bool>,
    pub soloed: Vec<bool>,
    pub quantize: Vec<f64>,
    /// How far each track's quantize moves a note, 0–1 (version 10). Absent
    /// while every track moves them all the way.
    #[serde(
        default,
        rename = "quantizeStrength",
        skip_serializing_if = "full_strength_vec"
    )]
    #[cfg_attr(feature = "typescript", ts(as = "Option<Vec<f64>>", optional))]
    pub strength: Vec<f64>,
    pub instruments: Vec<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub cycle: Option<[f64; 2]>,
    /// The song's time signature; absent: 4/4. Another needs
    /// [`EDITING_VERSION`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub meter: Option<TimeSignature>,
    /// Per-track kinds (version 3). Absent when every track is MIDI.
    #[serde(default, skip_serializing_if = "all_midi_vec")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<Vec<TrackKind>>", optional))]
    pub kinds: Vec<TrackKind>,
    /// The song's sound fields (version 3). Absent when nothing is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub sound: Option<SongSound>,
    /// The song's drum machine (version 4). Absent without drums; a song
    /// with drums may have no layers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub drums: Option<crate::drum_machine::DrumMachine>,
    /// How many tracks the song uses (desktop: 1 up to the host's count).
    /// The per-track arrays above are the host's count long in memory, and
    /// their entries past this one are empty; the stored song
    /// ([`LoopData::stored`]) keeps this many of each. Stored only when it
    /// is not [`LEGACY_TRACKS`]: a song that does not say uses two tracks,
    /// or as many as its parts reach ([`inferred_tracks`]). More than two
    /// make the song version 6. `None` (the website's reader): the song uses
    /// every track it was read for, as before songs chose their count.
    #[serde(default, skip_serializing_if = "stores_no_count")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "number"))]
    pub tracks: Option<usize>,
    /// Each track's own name (desktop), `null` for a track that keeps its
    /// default ("Track N"). Absent unless some track has one, so every song
    /// without names saves exactly as before and older builds (which ignore
    /// fields they do not know) still open a named song. Not a version
    /// change. Read through [`track_name`]: a non-string, an empty name or
    /// one of only spaces is the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub names: Option<Vec<Option<String>>>,
    /// The strips' racks (version 7, desktop). Absent while no strip has
    /// a unit, so every song without effects saves exactly as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub racks: Option<SongRacks>,
    /// The song's end (`length`) was set by hand: an export ends there
    /// ([`crate::looper::Document::music_end`]), not with the music. Absent
    /// unless true, so every song whose end was never set saves exactly as
    /// before, and an older build (which ignores fields it does not know)
    /// still opens it and ends its exports with the music. Not a version
    /// change.
    #[serde(rename = "endSet", default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<bool>", optional))]
    pub end_set: bool,
}
/// The longest track name, in characters.
pub const TRACK_NAME_MAX: usize = 24;
/// A track's own name as a song keeps it: control characters (a line break,
/// a tab) gone, runs of spaces as one, trimmed, at most [`TRACK_NAME_MAX`]
/// characters. `None`: the default ("Track N").
pub fn track_name(text: &str) -> Option<String> {
    let mut out = String::new();
    for word in text.split(|c: char| c.is_whitespace() || c.is_control()) {
        let word: String = word.chars().filter(|c| !c.is_control()).collect();
        if word.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&word);
    }
    let name: String = out.chars().take(TRACK_NAME_MAX).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}
/// The names of `tracks` tracks from a song's `names` (absent, or none of
/// them a name: `None`).
fn read_names(value: &Value, tracks: usize) -> Option<Vec<Option<String>>> {
    let list = value.as_array()?;
    let names: Vec<Option<String>> = (0..tracks)
        .map(|t| list.get(t).and_then(Value::as_str).and_then(track_name))
        .collect();
    names.iter().any(Option::is_some).then_some(names)
}
fn stores_no_count(tracks: &Option<usize>) -> bool {
    tracks.is_none_or(|n| n == LEGACY_TRACKS)
}
fn full_strength_vec(strength: &[f64]) -> bool {
    full_strength(strength)
}
fn all_midi_vec(kinds: &[TrackKind]) -> bool {
    all_midi(kinds)
}

fn integer(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0
}
fn safe_positive(n: f64) -> bool {
    integer(n) && n > 0.0 && n <= MAX_SAFE_INTEGER
}
fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite())
}
fn truthy(n: f64) -> bool {
    n != 0.0 && !n.is_nan()
}

/// One surviving take becomes a plain layer. Otherwise the last flagged take,
/// or the last take when none is flagged, is the group's sole active take.
pub fn tidy(layers: &mut [Layer], skip: f64) {
    tidy_except(layers, &[skip]);
}
/// [`tidy`] leaving every group in `skip` as it is (groups still recording).
pub fn tidy_except(layers: &mut [Layer], skip: &[f64]) {
    let mut groups: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (index, layer) in layers.iter().enumerate() {
        if let Some(group) = layer.group.filter(|g| truthy(*g) && !skip.contains(g)) {
            groups.entry(group.to_bits()).or_default().push(index);
        }
    }
    for indexes in groups.values() {
        if indexes.len() == 1 {
            let layer = &mut layers[indexes[0]];
            layer.group = None;
            layer.take = None;
            layer.active = None;
        } else {
            let pick = indexes
                .iter()
                .rfind(|&&i| layers[i].active == Some(true))
                .copied()
                .unwrap_or(*indexes.last().unwrap());
            for &index in indexes {
                layers[index].active = Some(index == pick);
            }
        }
    }
}

fn header(data: &Value) -> Option<(bool, f64, &[Value])> {
    header_version(data).map(|(v2, length, source, _)| (v2, length, source))
}
/// The stored header: whether it is version 2 or later, its length, its
/// layers and its version. Only version 4 and later (drums) may have no
/// layers, and then only with a `drums` section.
fn header_version(data: &Value) -> Option<(bool, f64, &[Value], u8)> {
    if !data.is_object() {
        return None;
    }
    let version = number(&data["version"])?;
    if !integer(version) || !(1.0..=f64::from(LATEST_VERSION)).contains(&version) {
        return None;
    }
    let v2 = version >= 2.0;
    let length = number(&data["length"])?;
    let source = data["layers"].as_array()?;
    let drums_only = version >= 4.0 && data["drums"].is_object();
    // Whole beats, or halves: bars of 7/8 and 9/8.
    if !integer(length * 2.0)
        || !(1.0..=MAX_BEATS).contains(&length)
        || (source.is_empty() && !drums_only)
    {
        return None;
    }
    let v3 = version >= 3.0;
    for key in ["muted", "soloed", "quantize", "instruments"]
        .into_iter()
        .chain(v3.then_some("kinds"))
    {
        if v2 && data.get(key).is_some_and(|v| !v.is_array()) {
            return None;
        }
    }
    Some((v2, length, source, version as u8))
}

/// Validate the stored v1/v2/v3 format and return a detached value: version 3
/// when audio tracks are used, otherwise the established version 2. Version 3
/// adds per-track `kinds` and audio layers; v1/v2 documents load unchanged.
/// IDs use f64 because the persisted format uses JavaScript numbers, including
/// its repeated +1 behavior when an imported maximum-safe ID is repaired.
///
/// [`sanitize`] is the established v1/v2 reader (the website's, unchanged:
/// a version 3 document is foreign to it); [`sanitize_audio`] also reads
/// version 3, for hosts with audio tracks.
pub fn sanitize(data: &Value, tracks: usize) -> Option<LoopData> {
    sanitize_with(data, tracks, false)
}
/// [`sanitize`] for a host with audio tracks: also reads version 3, and
/// version 4 (a drum machine, which a song may hold without any layers).
pub fn sanitize_audio(data: &Value, tracks: usize) -> Option<LoopData> {
    sanitize_with(data, tracks, true)
}
fn sanitize_with(data: &Value, tracks: usize, audio: bool) -> Option<LoopData> {
    if tracks == 0 {
        return None;
    }
    let (v2, length, source, version) = header_version(data)?;
    let v3 = version >= 3;
    if v3 && !audio {
        return None;
    }
    let kinds: Vec<TrackKind> = (0..tracks)
        .map(|t| {
            if v3 && data["kinds"][t] == Value::String("audio".into()) {
                TrackKind::Audio
            } else {
                TrackKind::Midi
            }
        })
        .collect();
    let quantize: Vec<f64> = (0..tracks)
        .map(|t| {
            let grid = if v2 {
                number(&data["quantize"][t]).unwrap_or(0.0)
            } else {
                0.0
            };
            if GRID.contains(&grid) {
                grid
            } else {
                0.0
            }
        })
        .collect();
    let strength: Vec<f64> = (0..tracks)
        .map(|t| {
            number(&data["quantizeStrength"][t])
                .filter(|_| v2)
                .map_or(1.0, clean_strength)
        })
        .collect();
    let reach = if v2 { MAX_BEATS } else { length };
    let mut count = 0usize;
    let mut top: f64 = 0.0;
    let mut ids = BTreeSet::new();
    let mut layers = Vec::new();
    for source_layer in source {
        let (notes, track) = if v2 {
            if !source_layer.is_object() {
                return None;
            }
            let track = number(&source_layer["track"])?;
            if !integer(track) || track < 0.0 || track >= tracks as f64 {
                return None;
            }
            (source_layer["notes"].as_array()?, track)
        } else {
            (source_layer.as_array()?, 0.0)
        };
        let audio = if v3 {
            match source_layer.get("audio") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let id = value["id"].as_str().filter(|id| valid_audio_id(id))?;
                    let at = number(&value["at"]).filter(|at| valid_audio_at(*at))?;
                    if !kinds[track as usize].is_audio() || !notes.is_empty() {
                        return None;
                    }
                    let tempo = match value.get("tempo") {
                        None | Some(Value::Null) => None,
                        Some(tempo) => Some(number(tempo).filter(|t| valid_audio_tempo(*t))?),
                    };
                    let gain = match value.get("gain") {
                        None | Some(Value::Null) => 0.0,
                        Some(gain) => clean_gain(number(gain)?),
                    };
                    let fade = |name: &str| -> Option<Option<[f64; 2]>> {
                        match value.get(name) {
                            None | Some(Value::Null) => Some(None),
                            Some(v) => {
                                let r = [number(&v[0])?, number(&v[1])?];
                                valid_fade(r).then_some(Some(r))
                            }
                        }
                    };
                    Some(AudioClip {
                        id: id.to_owned(),
                        at,
                        tempo,
                        gain,
                        fade_in: fade("fadeIn")?,
                        fade_out: fade("fadeOut")?,
                    })
                }
            }
        } else {
            None
        };
        // An audio track holds only audio takes.
        if audio.is_none() && kinds[track as usize].is_audio() {
            return None;
        }
        count = count.checked_add(notes.len())?;
        if (notes.is_empty() && audio.is_none()) || count > MAX_NOTES {
            return None;
        }
        let span = if v2 {
            match source_layer.get("span") {
                None => None,
                Some(value) => {
                    let values = value.as_array()?;
                    if values.len() != 2 {
                        return None;
                    }
                    let span = [number(&values[0])?, number(&values[1])?];
                    if !valid_span(span) {
                        return None;
                    }
                    Some(span)
                }
            }
        } else {
            None
        };
        if audio.is_some() && span.is_none() {
            return None;
        }
        let trimmed = (span.is_some()
            && audio.is_none()
            && source_layer.get("trimmed") == Some(&Value::Bool(true)))
        .then_some(true);
        // Only a trimmed MIDI source may extend before the song. Even
        // then, its original material must fit in one full song's reach.
        let earliest = if trimmed == Some(true) { -MAX_BEATS } else { 0.0 };
        let mut clean = Vec::with_capacity(notes.len());
        for note in notes {
            if !note.is_object() {
                return None;
            }
            let beat = number(&note["beat"])?;
            let duration = number(&note["duration"])?;
            let midi = number(&note["midi"])?;
            let velocity = number(&note["velocity"])?;
            if !integer(midi)
                || !(0.0..=127.0).contains(&midi)
                || !(earliest..=reach).contains(&beat)
                || duration < 0.0
                || duration > reach + 1e-6
            {
                return None;
            }
            let raw = if v2 && quantize[track as usize] != 0.0 {
                match note.get("raw") {
                    Some(value) => {
                        let raw = number(value)?;
                        if !(earliest..=reach).contains(&raw) {
                            return None;
                        }
                        Some(raw)
                    }
                    None => None,
                }
            } else {
                None
            };
            let candidate = number(&note["id"]).unwrap_or(0.0);
            let id = if safe_positive(candidate) && ids.insert(candidate.to_bits()) {
                top = top.max(candidate);
                candidate
            } else {
                0.0
            };
            let note = LoopNote {
                id,
                beat,
                duration,
                midi,
                velocity: if velocity <= 0.0 {
                    0.0
                } else {
                    velocity.min(1.0)
                },
                raw,
            };
            if (beat < 0.0 || raw.is_some_and(|r| r < 0.0)) && !before_trim(trimmed, span, &note) {
                return None;
            }
            clean.push(note);
        }
        let group = if v2 {
            number(&source_layer["group"]).filter(|n| safe_positive(*n))
        } else {
            None
        };
        let take = group.map(|_| {
            number(&source_layer["take"])
                .filter(|n| safe_positive(*n))
                .unwrap_or(layers.len() as f64 + 1.0)
        });
        let active = group.map(|_| source_layer["active"] == Value::Bool(true));
        // A live loop needs the span it repeats. A loop end that is no
        // longer one for its span (an edit grew the part past it) is
        // dropped: the part plays once, as it already played, and the rest
        // of the song still opens.
        let loop_end = match (v2, source_layer.get("loopEnd")) {
            (false, _) | (_, None) => None,
            (true, Some(value)) => Some(number(value)?),
        };
        let wheels = match source_layer.get("wheels") {
            None => Vec::new(),
            Some(data) => {
                let values = data.as_array()?;
                if values.len() > MAX_WHEEL_POINTS || audio.is_some() || span.is_none() {
                    return None;
                }
                let points: Vec<WheelPoint> = serde_json::from_value(data.clone()).ok()?;
                if points.iter().any(|p| !(earliest..=MAX_BEATS).contains(&p.beat)
                    || p.bend > 16383 || p.pad_y.is_some_and(|v| v > 127))
                    || points.windows(2).any(|pair| pair[1].beat < pair[0].beat) {
                    return None;
                }
                points
            }
        };
        let moves = match source_layer.get("moves") {
            None => Vec::new(),
            Some(data) => {
                if audio.is_some() || span.is_none() {
                    return None;
                }
                let lanes: Vec<MoveLane> = serde_json::from_value(data.clone()).ok()?;
                if !valid_moves(&lanes, earliest) {
                    return None;
                }
                lanes
            }
        };
        let mut layer = Layer {
            track,
            wheels,
            moves,
            notes: clean,
            group,
            take,
            active,
            trimmed,
            audio,
            ..Layer::default()
        };
        layer.set_span_and_loop(span, loop_end);
        layers.push(layer);
    }
    tidy(&mut layers, 0.0);
    for layer in &mut layers {
        for note in &mut layer.notes {
            if note.id == 0.0 {
                top += 1.0;
                note.id = top;
            }
        }
    }
    let flags = |key: &str| {
        (0..tracks)
            .map(|t| v2 && data[key][t] == Value::Bool(true))
            .collect()
    };
    let instruments = (0..tracks)
        .map(|t| {
            if !v2 {
                return None;
            }
            data["instruments"][t]
                .as_str()
                .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
                .map(str::to_owned)
        })
        .collect();
    // The website's reader stays at v1/v2.
    let meter = if audio && v2 {
        serde_json::from_value::<TimeSignature>(data["meter"].clone()).ok().filter(|m| !m.is_common())
    } else {
        None
    };
    let cycle = if v2 {
        data["cycle"].as_array().and_then(|values| {
            let start = number(values.first()?)?;
            let end = number(values.get(1)?)?;
            // Whole beats, or halves in a time signature that may have them
            // (7/8, 9/8).
            let line = |beat: f64| integer(beat) || meter.is_some() && integer(beat * 2.0);
            (line(start) && line(end) && start >= 0.0 && start < end && end <= length)
                .then_some([start, end])
        })
    } else {
        None
    };
    let sound = if v3 {
        data.get("sound").and_then(|v| SongSound::read(v, tracks)).and_then(|mut sound| {
            // A knob that changed meaning since the song was saved opens at
            // its resting position, not at the old control's value.
            sound.retire_stale(number(&data["savedAt"]));
            (!sound.is_empty()).then_some(sound)
        })
    } else {
        None
    };
    // Drums are read leniently (bad parts fall back or drop); a song that
    // is only drums needs them.
    let drums = if version >= 4 {
        crate::drum_machine::DrumMachine::read(&data["drums"])
    } else {
        None
    };
    if layers.is_empty() && drums.is_none() {
        return None;
    }
    // The tracks in use: what the song says (version 2 and later), never
    // fewer than its parts, kinds and sound reach; absent, the two every
    // song had, or as many as it reaches. Never more than the host has.
    let used = used_tracks(&kinds, &layers, sound.as_ref());
    let stated = if v2 {
        number(&data["tracks"]).filter(|n| integer(*n) && *n >= 1.0 && *n <= tracks as f64)
    } else {
        None
    };
    let in_use = stated
        .map_or_else(|| used.max(LEGACY_TRACKS), |n| (n as usize).max(used))
        .min(tracks);
    // Version 6 is a desktop song's (the website's reader stays at v1/v2,
    // whatever count it was given).
    let versioned = if audio { in_use } else { LEGACY_TRACKS };
    let in_use = audio.then_some(in_use);
    // Track names are a desktop song's (the website's reader leaves them, as
    // an older build does).
    let names = if audio && v2 { read_names(&data["names"], tracks) } else { None };
    // Racks are a desktop song's, from version 7.
    let racks = if audio && version >= 7 {
        SongRacks::read(&data["racks"], tracks)
    } else {
        None
    };
    // The end set by hand (any version from 2).
    let end_set = v2 && data["endSet"].as_bool() == Some(true);
    let mut version = with_racks(
        version_for(&kinds, &layers, sound.as_ref(), drums.as_ref(), versioned),
        racks.as_ref(),
    );
    if audio {
        version = with_editing(version, &quantize[..used.max(in_use.unwrap_or(tracks))], &strength, &layers, meter, drums.as_ref());
    }
    let mut data = LoopData {
        end_set,
        names,
        version,
        racks,
        drums,
        sound,
        length,
        cycle,
        meter,
        kinds,
        layers,
        muted: flags("muted"),
        soloed: flags("soloed"),
        quantize,
        strength,
        instruments,
        tracks: in_use,
    };
    data.clear_unused_tracks();
    Some(data)
}
impl LoopData {
    /// The song as it is stored: each per-track array cut to the tracks in
    /// use (a two-track song stores exactly what it stored before songs
    /// chose their count).
    pub fn stored(mut self) -> Self {
        if let Some(n) = self.tracks {
            let n = n.max(1);
            self.muted.truncate(n);
            self.soloed.truncate(n);
            self.quantize.truncate(n);
            self.strength.truncate(n);
            self.instruments.truncate(n);
            self.kinds.truncate(n);
            if let Some(sound) = &mut self.sound {
                sound.tracks.truncate(n);
            }
            if let Some(names) = &mut self.names {
                names.truncate(n);
            }
            if let Some(racks) = &mut self.racks {
                racks.tracks.truncate(n);
            }
        }
        if self.names.as_ref().is_some_and(|names| names.iter().all(Option::is_none)) {
            self.names = None;
        }
        self
    }
    /// The per-track entries past the tracks in use go back to an empty
    /// track's (they are never stored, and a track added later starts
    /// empty).
    pub fn clear_unused_tracks(&mut self) {
        let Some(n) = self.tracks else {
            return;
        };
        for t in n..self.muted.len() {
            self.muted[t] = false;
        }
        for t in n..self.soloed.len() {
            self.soloed[t] = false;
        }
        for t in n..self.quantize.len() {
            self.quantize[t] = 0.0;
        }
        for t in n..self.strength.len() {
            self.strength[t] = 1.0;
        }
        for t in n..self.instruments.len() {
            self.instruments[t] = None;
        }
        for t in n..self.kinds.len() {
            self.kinds[t] = TrackKind::Midi;
        }
        if let Some(names) = &mut self.names {
            for t in n..names.len() {
                names[t] = None;
            }
            if names.iter().all(Option::is_none) {
                self.names = None;
            }
        }
        if let Some(sound) = &mut self.sound {
            for t in n..sound.tracks.len() {
                sound.tracks[t] = TrackSound::default();
            }
            if sound.is_empty() {
                self.sound = None;
            }
        }
        if let Some(racks) = &mut self.racks {
            for t in n..racks.tracks.len() {
                racks.tracks[t] = None;
            }
            if racks.is_empty() {
                self.racks = None;
            }
        }
    }
}

// Specialized WASM bridge. Every allocation is an initialized Vec owned by a
// handle. The host can write only its input region and must free the handle.
// Rust never reconstructs ownership from a caller-provided pointer or capacity.
#[derive(Default)]
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    buffers: BTreeMap<u32, Buffer>,
}
thread_local! { static BUFFERS: RefCell<Registry> = RefCell::new(Registry::default()); }
fn with_buffer<T: Default>(handle: u32, f: impl FnOnce(&mut Buffer) -> T) -> T {
    BUFFERS.with(|registry| {
        registry
            .borrow_mut()
            .buffers
            .get_mut(&handle)
            .map(f)
            .unwrap_or_default()
    })
}
fn wire_number(value: &Value) -> f64 {
    value
        .as_str()
        .and_then(|s| match s {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            _ => s.parse().ok(),
        })
        .unwrap_or(f64::NAN)
}
#[no_mangle]
pub extern "C" fn note_loop_format_version() -> u32 {
    2
}
#[no_mangle]
pub extern "C" fn note_loop_format_new(len: u32) -> u32 {
    BUFFERS.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.next = registry
            .next
            .checked_add(1)
            .expect("loop format ID exhausted");
        let id = registry.next;
        registry.buffers.insert(
            id,
            Buffer {
                input: vec![0; len as usize],
                output: Vec::new(),
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_loop_format_input(handle: u32) -> usize {
    with_buffer(handle, |b| b.input.as_mut_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn note_loop_format_output(handle: u32) -> usize {
    with_buffer(handle, |b| b.output.as_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn note_loop_format_output_len(handle: u32) -> usize {
    with_buffer(handle, |b| b.output.len())
}
#[no_mangle]
pub extern "C" fn note_loop_format_run(handle: u32, mode: u32) -> u32 {
    with_buffer(handle, |b| {
        let Ok(request) = serde_json::from_slice::<Value>(&b.input) else {
            return 0;
        };
        let result = if mode == 0 {
            let n = number(&request["tracks"])
                .filter(|n| integer(*n) && *n >= 1.0)
                .unwrap_or(2.0);
            if n >= 4_294_967_296.0 {
                // Header rejection precedes per-track array allocation in the
                // stored format. Valid headers then fail with JS's RangeError.
                if header(&request["data"]).is_some() {
                    return 2;
                }
                serde_json::to_vec(&Option::<LoopData>::None)
            } else {
                // Serialize the typed structure directly. Its declaration order
                // preserves the established JS object's JSON property order.
                // `audio`: a host with audio tracks reads version 3 (audio
                // parts and track kinds), as the desktop engine does.
                if request["audio"] == Value::Bool(true) {
                    serde_json::to_vec(&sanitize_audio(&request["data"], n as usize))
                } else {
                    serde_json::to_vec(&sanitize(&request["data"], n as usize))
                }
            }
        } else if mode == 1 {
            let Some(source) = request["layers"].as_array() else {
                return 0;
            };
            let skip = wire_number(&request["skip"]);
            let mut layers: Vec<Layer> = source
                .iter()
                .map(|v| Layer {
                    track: 0.0,
                    notes: Vec::new(),
                    group: Some(wire_number(&v["group"])),
                    take: None,
                    active: Some(v["active"] == Value::Bool(true)),
                    ..Layer::default()
                })
                .collect();
            let affected: Vec<bool> = layers
                .iter()
                .map(|l| l.group.is_some_and(|g| truthy(g) && g != skip))
                .collect();
            tidy(&mut layers, skip);
            let changes: Vec<u8> = layers
                .iter()
                .zip(affected)
                .map(|(l, affected)| {
                    if !affected {
                        0
                    } else if l.group.is_none() {
                        1
                    } else if l.active == Some(true) {
                        3
                    } else {
                        2
                    }
                })
                .collect();
            serde_json::to_vec(&changes)
        } else {
            return 0;
        };
        let Ok(output) = result else {
            return 0;
        };
        b.output = output;
        1
    })
}
#[no_mangle]
pub extern "C" fn note_loop_format_free(handle: u32) {
    BUFFERS.with(|registry| {
        registry.borrow_mut().buffers.remove(&handle);
    });
}
#[no_mangle]
pub extern "C" fn note_loop_format_live_buffers() -> usize {
    BUFFERS.with(|registry| registry.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_range_on_the_bar_lines_of_seven_eight_is_kept() {
        let mut song = json!({"version": 10, "length": 10.5, "meter": "7/8", "cycle": [3.5, 7],
            "layers": [{"track": 0, "span": [0, 7], "notes": [{"id": 1, "beat": 0, "midi": 60, "duration": 1, "velocity": 0.5}]}]});
        let read = |song: &Value| sanitize_audio(song, 2).unwrap().cycle;
        assert_eq!(read(&song), Some([3.5, 7.0]));
        for refused in [json!([3.25, 7]), json!([7, 3.5]), json!([7, 14])] {
            song["cycle"] = refused;
            assert_eq!(read(&song), None);
        }
        // In 4/4 a range is whole beats, as it always was.
        song["cycle"] = json!([3.5, 7]);
        song.as_object_mut().unwrap().remove("meter");
        assert_eq!(read(&song), None);
    }
    fn note() -> Value {
        json!({"beat":0,"duration":1,"midi":60,"velocity":0.5})
    }
    /// An Electric piano song saved while its third knob was Tremolo speed
    /// opens with the Pedal at rest (the old speed is not read as the
    /// Pedal); one saved since opens exactly as saved, as does one that
    /// does not say when it was saved and every other instrument's knob.
    #[test]
    fn an_electric_piano_song_from_the_tremolo_speed_era_opens_with_the_pedal_at_rest() {
        let pedal = RETIRED_CONTROLS[0].since;
        let song = |saved_at: Option<f64>, k2_only: bool| {
            let ep = if k2_only {
                json!({"instrument": "note-electric-piano", "values": {"k2": 0.9}})
            } else {
                json!({"instrument": "note-electric-piano", "values": {"pad_x": 0.2, "k1": 0.4, "k2": 0.9}})
            };
            let mut value = json!({"version": 3, "length": 4, "layers": [{"track": 0, "notes": [note()]}],
                "sound": {"tracks": [{"controls": ep},
                    {"controls": {"instrument": "note-organ", "values": {"k2": 0.8}}}]}});
            if let Some(t) = saved_at {
                value["savedAt"] = json!(t);
            }
            value
        };
        let controls = |value: &Value| {
            sanitize_audio(value, 2).unwrap().sound.map(|s| s.tracks.into_iter().map(|t| t.controls).collect::<Vec<_>>())
        };
        let values = |pairs: &[(&str, f64)]| pairs.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect::<BTreeMap<_, _>>();
        let organ = Some(TrackControls { instrument: "note-organ".into(), values: values(&[("k2", 0.8)]) });
        // Saved in the Tremolo speed era (the day before, and a moment before).
        for t in [pedal - 86_400_000.0, pedal - 1.0] {
            assert_eq!(
                controls(&song(Some(t), false)),
                Some(vec![
                    Some(TrackControls { instrument: "note-electric-piano".into(), values: values(&[("pad_x", 0.2), ("k1", 0.4)]) }),
                    organ.clone(),
                ]),
                "the old speed is not the Pedal; the other knobs and instruments stay"
            );
            // Its only stored knob gone, the track is at rest.
            assert_eq!(controls(&song(Some(t), true)), Some(vec![None, organ.clone()]));
        }
        // Saved since the Pedal, or not saying when: exactly as saved.
        for saved_at in [Some(pedal), Some(pedal + 3_600_000.0), None] {
            let value = song(saved_at, false);
            let clean = sanitize_audio(&value, 2).unwrap();
            assert_eq!(serde_json::to_value(&clean).unwrap()["sound"], value["sound"], "{saved_at:?}");
        }
    }
    #[test]
    fn movement_is_read_as_written_and_a_song_that_has_it_says_nine() {
        let song = |moves: Value| json!({"version": 9, "length": 4, "layers": [{"track": 0, "span": [0.0, 4.0], "notes": [note()], "moves": moves}]});
        let good = json!([{"to": "k1", "points": [[0.0, 0.2], [1.0, 0.2], [1.0, 0.9]]},
            {"to": "fx:eq.bands.0.gain_db", "points": [[0.5, -6.0]]}]);
        let clean = sanitize_audio(&song(good.clone()), 2).unwrap();
        assert_eq!(clean.version, MOVES_VERSION);
        assert_eq!(
            serde_json::to_value(&clean).unwrap()["layers"][0]["moves"],
            good
        );
        // Without movement it stays the version it needs.
        assert!(sanitize_audio(&song(json!([])), 2).unwrap().version < MOVES_VERSION);
        for bad in [
            json!([{"to": "volume", "points": [[0.0, 0.5]]}]),
            json!([{"to": "k1", "points": [[0.0, 1.5]]}]),
            json!([{"to": "k1", "points": [[2.0, 0.5], [1.0, 0.5]]}]),
            json!([{"to": "k1", "points": []}]),
            json!([{"to": "k1", "points": [[0.0, 0.1]]}, {"to": "k1", "points": [[0.0, 0.2]]}]),
        ] {
            // Refused whole: opening it would lose the movement.
            assert!(sanitize_audio(&song(bad.clone()), 2).is_none(), "{bad}");
        }
    }
    #[test]
    fn sound_fields_round_trip_in_version_three_and_never_refuse_a_song() {
        let sound = json!({
            "environment": {"character": "seventies-plate", "axes": [0.4, 0.6]},
            "tracks": [
                {"attitude": {"character": "worn-cassette", "axes": [0.8, 0.3],
                    "parameters": {"attitude.deck.wow": 0.9}}},
                {"environment": {"character": "small-wood-room", "axes": [0.2, 0.1]}}
            ]
        });
        let value =
            json!({"version":3,"length":4,"layers":[{"track":0,"notes":[note()]}],"sound":sound});
        let clean = sanitize_audio(&value, 2).unwrap();
        assert_eq!(clean.version, 3);
        let s = clean.sound.as_ref().unwrap();
        assert_eq!(s.environment.as_ref().unwrap().character, "seventies-plate");
        assert_eq!(
            s.tracks[0].attitude.as_ref().unwrap().parameters["attitude.deck.wow"],
            0.9
        );
        assert!(s.tracks[1].attitude.is_none());
        let stored = serde_json::to_value(&clean).unwrap();
        assert_eq!(stored["sound"], sound);
        assert_eq!(sanitize_audio(&stored, 2), Some(clean.clone()));
        // Padded to the host's tracks.
        assert_eq!(
            sanitize_audio(&value, 3)
                .unwrap()
                .sound
                .unwrap()
                .tracks
                .len(),
            3
        );
        // Version 2 never reads sound; a v2 song stays v2 without it.
        let mut old = value.clone();
        old["version"] = json!(2);
        let clean = sanitize_audio(&old, 2).unwrap();
        assert!(clean.sound.is_none() && clean.version == 2);
        assert!(serde_json::to_value(&clean).unwrap().get("sound").is_none());
        // The website's reader still refuses version 3.
        assert!(sanitize(&value, 2).is_none());
        // A malformed sound is dropped, never the song.
        for bad in [
            json!({"tracks": [{"attitude": {"character": "Worn", "axes": [0.5, 0.5]}}]}),
            json!({"tracks": [{"attitude": {"character": "worn", "axes": [1.5, 0.5]}}]}),
            json!({"tracks": [{"attitude": {"character": "worn", "axes": [0.5, 0.5], "parameters": {"../x": 1}}}]}),
            json!({"tracks": [{"mood": {}}]}),
            json!("loud"),
            json!({"tracks": []}),
        ] {
            let mut doc = value.clone();
            doc["sound"] = bad;
            let clean = sanitize_audio(&doc, 2).unwrap();
            assert!(clean.sound.is_none());
            assert_eq!(clean.layers.len(), 1);
        }
    }
    #[test]
    fn version_three_adds_audio_tracks_and_older_versions_load_unchanged() {
        let take = json!({"track":1,"notes":[],"span":[0,4],"audio":{"id":"take-12","at":-2}});
        let value = json!({"version":3,"length":4,"kinds":["midi","audio"],"layers":[{"track":0,"notes":[note()]},take]});
        let clean = sanitize_audio(&value, 2).unwrap();
        assert_eq!(clean.version, 3);
        assert_eq!(clean.kinds, [TrackKind::Midi, TrackKind::Audio]);
        assert_eq!(
            clean.layers[1].audio,
            Some(AudioClip::new("take-12", -2.0))
        );
        let stored = serde_json::to_value(&clean).unwrap();
        assert_eq!(stored["kinds"], json!(["midi", "audio"]));
        assert_eq!(sanitize_audio(&stored, 2), Some(clean));
        assert!(stored["layers"][1]["audio"].get("tempo").is_none());
        // A part that says which tempo it counts at (0: its own speed)
        // needs the version that has it, and keeps it.
        for tempo in [0.0, 92.5] {
            let mut counted = value.clone();
            counted["layers"][1]["audio"]["tempo"] = json!(tempo);
            let clean = sanitize_audio(&counted, 2).unwrap();
            assert_eq!(clean.version, MOVES_VERSION);
            assert_eq!(clean.layers[1].audio.as_ref().unwrap().tempo, Some(tempo));
            assert_eq!(sanitize_audio(&serde_json::to_value(&clean).unwrap(), 2), Some(clean));
            counted["layers"][1]["audio"]["tempo"] = json!(-1);
            assert!(sanitize_audio(&counted, 2).is_none());
        }
        // A v2 document stays v2, byte for byte: no kinds, no audio fields.
        let old = json!({"version":2,"length":4,"layers":[{"track":0,"notes":[note()]}]});
        let clean = sanitize_audio(&old, 2).unwrap();
        assert_eq!(clean.version, 2);
        let stored = serde_json::to_value(&clean).unwrap();
        assert!(stored.get("kinds").is_none() && stored["layers"][0].get("audio").is_none());
        // Version 2 never reads audio fields.
        let mut sneaky = old.clone();
        sneaky["kinds"] = json!(["audio", "audio"]);
        sneaky["layers"][0]["audio"] = json!({"id":"take-1","at":0});
        assert_eq!(sanitize_audio(&sneaky, 2).unwrap().version, 2);
        // Invalid audio layers refuse the document.
        for (kinds, layer) in [
            (json!(["midi", "midi"]), take.clone()),
            (
                json!(["midi", "audio"]),
                json!({"track":1,"notes":[note()]}),
            ),
            (
                json!(["midi", "audio"]),
                json!({"track":1,"notes":[],"audio":{"id":"take-1","at":0}}),
            ),
            (
                json!(["midi", "audio"]),
                json!({"track":1,"notes":[],"span":[0,4],"audio":{"id":"../x","at":0}}),
            ),
            (
                json!(["midi", "audio"]),
                json!({"track":1,"notes":[],"span":[0,4],"audio":{"id":"take-1","at":9000}}),
            ),
            (
                json!(["midi", "audio"]),
                json!({"track":1,"notes":[note()],"span":[0,4],"audio":{"id":"take-1","at":0}}),
            ),
            (json!("audio"), take.clone()),
        ] {
            let value = json!({"version":3,"length":4,"kinds":kinds,"layers":[layer]});
            assert!(sanitize_audio(&value, 2).is_none(), "{value}");
        }
        // Versions 4 and 5 are the drums', 6 more than two tracks', 7 the
        // strips' racks, 8 volume automation, 9 recorded movement, 10
        // editing (triplet grids, quantize strength, meters), shared channels
        // and automation of more than volume; the next is still foreign.
        assert!(sanitize_audio(
            &json!({"version":11,"length":4,"layers":[{"track":0,"notes":[note()]}]}),
            2
        )
        .is_none());
    }
    #[test]
    fn version_five_is_drums_with_user_samples_and_only_when_used() {
        let hash = "ab".repeat(32);
        let drums = json!({"kit":"note-kit-tight","voices":[{"level":0.8,"sample":0}],
            "samples":[{"hash":hash,"name":"Kick 01.wav"}],
            "patterns":[{"slot":0,"lanes":[{"steps":[{"at":0}]}]}]});
        // A sampled pad: version 5, and it round-trips as 5.
        let song = json!({"version":5,"length":4,"layers":[],"drums":drums});
        let read = sanitize_audio(&song, 2).unwrap();
        assert_eq!(read.version, 5);
        let machine = read.drums.clone().unwrap();
        assert_eq!(machine.voice_sample(0).unwrap().name, "Kick 01.wav");
        let value = serde_json::to_value(&read).unwrap();
        assert_eq!(value["version"], 5);
        assert_eq!(value["drums"]["samples"][0]["hash"], hash.as_str());
        assert_eq!(sanitize_audio(&value, 2), Some(read.clone()));
        // Stored as 5 but no voice uses its sample any more: 4 again.
        let mut unused = song.clone();
        unused["drums"]["voices"][0]["sample"] = json!(null);
        let read = sanitize_audio(&unused, 2).unwrap();
        assert_eq!(read.version, 4);
        assert!(serde_json::to_value(&read).unwrap()["drums"].get("samples").is_none());
        // An old version 4 song reads and writes back unchanged.
        let old = json!({"version":4,"length":4,"layers":[],"drums":{"kit":"note-kit-dust",
            "mode":"pattern","selected":0,"seed":7,"accent":0.25,
            "voices":(0..12).map(|i| serde_json::to_value(crate::drum_machine::Voice::new(i)).unwrap()).collect::<Vec<_>>(),
            "patterns":[{"slot":0,"length":16,"lanes":[{"steps":[{"at":0,"velocity":0.9}]}]}]}});
        let read = sanitize_audio(&old, 2).unwrap();
        assert_eq!(read.version, 4);
        let back = serde_json::to_value(&read).unwrap();
        assert_eq!(back["version"], 4);
        assert_eq!(back["drums"]["voices"], old["drums"]["voices"]);
        assert_eq!(sanitize_audio(&back, 2), Some(read));
        // The website's reader refuses it as it refuses version 4.
        assert!(sanitize(&song, 2).is_none());
    }

    #[test]
    fn damaged_volume_or_effect_keeps_unrelated_lanes_and_strips() {
        let strip = json!({"units":[{"type":"phaser","id":"p","values":{}}]});
        let song = json!({"version":8,"length":8,"layers":[{"track":0,"notes":[note()]}],
            "racks":{"tracks":[strip,{"units":"damaged"}],"master":strip,
                     "volume":{"master":[[0,0],[4,1]],"drums":[[4,0.5],[5]],"track0":[[0,0.25]]}}});
        assert!(!SongRacks::valid_for_import(&song["racks"], 2));
        let clean = sanitize_audio(&song, 2).unwrap();
        assert_eq!(clean.version, 8);
        let racks = clean.racks.as_ref().unwrap();
        assert_eq!(racks.master, racks.tracks[0]);
        assert!(racks.master.is_some() && racks.tracks[1].is_none());
        assert_eq!(racks.volume["master"], [[0.0, 0.0], [4.0, 1.0]]);
        assert_eq!(racks.volume["track0"], [[0.0, 0.25]]);
        assert!(!racks.volume.contains_key("drums"));
        let again = serde_json::to_value(&clean).unwrap();
        assert!(SongRacks::valid_for_import(&again["racks"], 2));
        assert_eq!(sanitize_audio(&again, 2), Some(clean));
    }

    #[test]
    fn version_four_adds_drums_and_a_song_of_drums_alone() {
        let drums = json!({"kit":"basement","mode":"pattern","selected":0,"seed":7,"accent":0.25,
            "voices":[],"patterns":[{"slot":0,"length":16,"swing":54,
                "lanes":[{"steps":[{"at":0,"velocity":0.9}]}]}]});
        // Drums alone: no layers needed.
        let alone = json!({"version":4,"length":4,"layers":[],"drums":drums});
        let read = sanitize_audio(&alone, 2).unwrap();
        assert_eq!(read.version, 4);
        assert!(read.layers.is_empty());
        let machine = read.drums.clone().unwrap();
        assert_eq!((machine.seed, machine.pattern(0).swing), (7, 54.0));
        // It round-trips, and reads back the same.
        let value = serde_json::to_value(&read).unwrap();
        assert_eq!(sanitize_audio(&value, 2), Some(read.clone()));
        // With layers too.
        let both =
            json!({"version":4,"length":8,"layers":[{"track":0,"notes":[note()]}],"drums":drums});
        let read = sanitize_audio(&both, 2).unwrap();
        assert_eq!((read.version, read.layers.len()), (4, 1));
        assert!(read.drums.is_some());
        // Only version 4 has drums: an older version's are not read, and
        // the website's reader (versions 1–2) refuses version 4.
        let old =
            json!({"version":3,"length":8,"layers":[{"track":0,"notes":[note()]}],"drums":drums});
        let read = sanitize_audio(&old, 2).unwrap();
        assert!(read.drums.is_none());
        assert_eq!(read.version, 2);
        assert!(sanitize(&both, 2).is_none());
        assert!(sanitize(&alone, 2).is_none());
        // No layers and no (valid) drums: not a song.
        for value in [
            json!({"version":4,"length":4,"layers":[]}),
            json!({"version":4,"length":4,"layers":[],"drums":7}),
            json!({"version":3,"length":4,"layers":[],"drums":drums}),
            json!({"version":4,"length":0,"layers":[],"drums":drums}),
        ] {
            assert!(sanitize_audio(&value, 2).is_none(), "{value}");
        }
        // Broken drums beside layers are dropped: the song opens without
        // them, as the version it then is.
        let broken =
            json!({"version":4,"length":8,"layers":[{"track":0,"notes":[note()]}],"drums":[1]});
        let read = sanitize_audio(&broken, 2).unwrap();
        assert!(read.drums.is_none());
        assert_eq!(read.version, 2);
        // Without drums nothing is written for them.
        let plain = sanitize_audio(
            &json!({"version":2,"length":4,"layers":[{"track":0,"notes":[note()]}]}),
            2,
        )
        .unwrap();
        assert!(serde_json::to_value(&plain).unwrap().get("drums").is_none());
        assert_eq!(version_for(&plain.kinds, &plain.layers, None, None, 2), 2);
        assert_eq!(
            version_for(
                &plain.kinds,
                &plain.layers,
                None,
                Some(&crate::drum_machine::DrumMachine::default()),
                2
            ),
            4
        );
    }
    #[test]
    fn legacy_upgrade_and_id_repair() {
        let data = sanitize(
            &json!({"version":1,"length":4,"layers":[[note()],[note()]]}),
            3,
        )
        .unwrap();
        assert_eq!(data.layers[1].notes[0].id, 2.0);
        assert_eq!(data.muted, [false; 3]);
        let data = sanitize(&json!({"version":2,"length":4,"layers":[{"track":0,"notes":[note(),{"id":7,"beat":0,"duration":1,"midi":60,"velocity":1}]}]}), 2).unwrap();
        assert_eq!(data.layers[0].notes[0].id, 8.0);
    }
    #[test]
    fn off_grid_notes_keep_their_exact_start_and_length_through_a_save() {
        // The editor's Snap off (and ⌥ with it on) lands notes anywhere: a song keeps them exactly as placed, on an
        // unquantized track and through a second save, with no grid applied on the way in or out.
        let value = json!({"version":2,"length":8,"layers":[{"track":0,"notes":[
            {"id":1,"beat":1.37,"duration":0.613,"midi":60,"velocity":0.7},
            {"id":2,"beat":2.0 + 1.0 / 96.0,"duration":1.0 / 7.0,"midi":64,"velocity":0.55}]}]});
        let once = sanitize(&value, 2).unwrap();
        let again = sanitize(&serde_json::to_value(&once).unwrap(), 2).unwrap();
        let text = serde_json::to_string(&again).unwrap();
        let reloaded = sanitize(&serde_json::from_str(&text).unwrap(), 2).unwrap();
        for data in [&once, &again, &reloaded] {
            let notes = &data.layers[0].notes;
            assert_eq!(notes[0].beat, 1.37);
            assert_eq!(notes[0].duration, 0.613);
            assert_eq!(notes[1].beat, 2.0 + 1.0 / 96.0);
            assert_eq!(notes[1].duration, 1.0 / 7.0);
            assert!(notes.iter().all(|n| n.raw.is_none()));
        }
    }
    #[test]
    fn authored_spans_are_optional_validated_and_round_trip_without_changing_notes() {
        let mut value = json!({"version":2,"length":4,"layers":[{"track":0,"notes":[note()]}]});
        let legacy = sanitize(&value, 2).unwrap();
        assert!(serde_json::to_value(&legacy).unwrap()["layers"][0]
            .get("span")
            .is_none());
        value["layers"][0]["span"] = json!([0.25, 4.25]);
        let authored = sanitize(&value, 2).unwrap();
        assert_eq!(authored.layers[0].span, Some([0.25, 4.25]));
        assert_eq!(authored.layers[0].notes, legacy.layers[0].notes);
        assert_eq!(
            sanitize(&serde_json::to_value(&authored).unwrap(), 2),
            Some(authored)
        );
        for invalid in [
            json!(null),
            json!([]),
            json!([0]),
            json!([0, 1, 2]),
            json!([-1, 4]),
            json!([4, 4]),
            json!([5, 4]),
            json!([0, 4097]),
            json!(["0", 4]),
        ] {
            value["layers"][0]["span"] = invalid;
            assert!(sanitize(&value, 2).is_none());
        }
    }
    #[test]
    fn groups_and_utf16_limits() {
        let mut data = json!({"version":2,"length":4,"layers":[{"track":0,"group":3,"active":true,"notes":[note()]},{"track":1,"group":3,"active":true,"notes":[note()]}],"instruments":["🦆".repeat(100),"🦆".repeat(101)]});
        let clean = sanitize(&data, 2).unwrap();
        assert_eq!(clean.layers[0].active, Some(false));
        assert_eq!(clean.layers[1].active, Some(true));
        assert!(clean.instruments[0].is_some());
        assert!(clean.instruments[1].is_none());
        data["layers"].as_array_mut().unwrap().pop();
        assert_eq!(sanitize(&data, 2).unwrap().layers[0].group, None);
    }
    #[test]
    fn dormant_notes_raw_and_cycles() {
        let data = json!({"version":2,"length":8,"cycle":[1,3],"layers":[{"track":0,"notes":[{"beat":4096,"duration":0,"midi":127,"velocity":2,"raw":"ignored"}]}]});
        let clean = sanitize(&data, 2).unwrap();
        assert_eq!(clean.cycle, Some([1.0, 3.0]));
        assert_eq!(clean.layers[0].notes[0].velocity, 1.0);
        let mut invalid = data;
        invalid["quantize"] = json!([1, 0]);
        assert!(sanitize(&invalid, 2).is_none());
    }
}
