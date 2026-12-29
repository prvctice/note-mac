//! Portable beat looper. Rust owns the document, recording/playback state and
//! edit history. An operation yields one typed host effect at a time. Reentrant
//! operations share state, but no state borrow is held across a host callback.
use crate::signature::TimeSignature;
use crate::drum_machine::{self, DrumEdit, DrumMachine, DrumView, HitSound, Playback};
use crate::loop_format::{
    self, AudioClip, Layer, LoopData, LoopNote, MoveLane, TrackKind, WheelPoint, MAX_BEATS,
    MAX_NOTES,
};
use crate::transport::TIMING;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

pub const HISTORY_STEPS: usize = 100;
pub const MAX_REGION_REPEATS: usize = loop_format::MAX_REPEATS;
pub const HISTORY_NOTES: usize = 200_000;
const MAX_SAFE_TAKE: f64 = 9_007_199_254_740_991.0;
/// Said when Record would run with nothing capturing.
pub const TAKE_REFUSED: &str = "The audio input didn\u{2019}t start, so nothing was recorded.";

#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Empty,
    Recording,
    Playing,
    Overdubbing,
    Paused,
}
/// The looper's edit batch: closed, or open with whether it took its one undo
/// step, whether it has changes to publish when it ends, and whether it took
/// the last of the music out (it may put some back before it ends).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Batch {
    Closed,
    Open {
        stepped: bool,
        dirty: bool,
        emptied: bool,
    },
}
/// The looper's phase as it publishes it: the one value
/// every host and the UI read to know what the transport is doing.
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "LoopPhase"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// No music, stopped.
    Empty,
    /// Stopped, with music.
    Paused,
    Playing,
    /// Counting in before a take (a first take or an overdub).
    CountIn,
    /// A first take waiting for the player's first note.
    Waiting,
    /// A first take recording.
    Recording,
    /// A later take recording over the song.
    Overdubbing,
}
impl Phase {
    /// A recording pass is under way: counting in, waiting for its first
    /// note, or recording. The one "pass in progress" rule.
    pub fn in_pass(self) -> bool {
        matches!(
            self,
            Self::CountIn | Self::Waiting | Self::Recording | Self::Overdubbing
        )
    }
    /// A pass takes what is played: recording or overdubbing, past its
    /// count-in and not waiting for a first note.
    pub fn records(self) -> bool {
        matches!(self, Self::Recording | Self::Overdubbing)
    }
}
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cycle {
    pub start: f64,
    pub end: f64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InstrumentId(pub Vec<u16>);
impl From<&str> for InstrumentId {
    fn from(value: &str) -> Self {
        Self(value.encode_utf16().collect())
    }
}
#[derive(Clone, Debug, Deserialize)]
pub struct Document {
    pub version: u8,
    pub length: f64,
    /// The song's end (`length`) was set by hand ([`LoopData::end_set`]):
    /// exports end there ([`Document::music_end`]).
    #[serde(rename = "endSet", default)]
    pub end_set: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle: Option<[f64; 2]>,
    /// [`LoopData::meter`](loop_format::LoopData::meter).
    #[serde(default)]
    pub meter: Option<TimeSignature>,
    pub layers: Vec<Layer>,
    pub muted: Vec<bool>,
    pub soloed: Vec<bool>,
    pub quantize: Vec<f64>,
    /// [`LoopData::strength`](loop_format::LoopData::strength).
    #[serde(default, rename = "quantizeStrength")]
    pub strength: Vec<f64>,
    pub instruments: Vec<Option<InstrumentId>>,
    #[serde(default)]
    pub kinds: Vec<TrackKind>,
    /// The song's sound fields (desktop): kept with the arrangement, never
    /// interpreted here. The host applies them.
    #[serde(default)]
    pub sound: Option<Box<loop_format::SongSound>>,
    /// The song's drum machine (file version 4). A song may be only drums.
    #[serde(default)]
    pub drums: Option<Box<DrumMachine>>,
    /// How many tracks the song uses ([`LoopData::tracks`]; `None`: every
    /// track, a host without `Config::variable_tracks`). The per-track
    /// arrays above are the host's count long; a save writes this many of
    /// each, and the count itself only when it is not
    /// [`LEGACY_TRACKS`](crate::config::LEGACY_TRACKS).
    #[serde(default)]
    pub tracks: Option<usize>,
    /// Each track's own name ([`LoopData::names`]), the host's count long
    /// (or empty); `None` keeps the default ("Track N").
    #[serde(default, deserialize_with = "lenient_names")]
    pub names: Vec<Option<String>>,
    /// The strips' racks ([`LoopData::racks`], version 7): kept with the
    /// arrangement and its history; the host plays them.
    #[serde(default)]
    pub racks: Option<Box<loop_format::SongRacks>>,
}
/// A document's names as any reader may find them: a name that is not a
/// string (or not a list at all) is the default, never a refused song; the
/// sanitizer cleans the rest ([`loop_format::track_name`]).
fn lenient_names<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Option<String>>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_array()
        .map(|list| list.iter().map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default())
}
impl Serialize for Document {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct SnapshotLayer<'a> {
            track: f64,
            #[serde(skip_serializing_if = "Option::is_none")]
            group: Option<f64>,
            #[serde(skip_serializing_if = "Option::is_none")]
            take: Option<f64>,
            #[serde(skip_serializing_if = "Option::is_none")]
            active: Option<bool>,
            notes: &'a [LoopNote],
            #[serde(skip_serializing_if = "<[WheelPoint]>::is_empty")]
            wheels: &'a [WheelPoint],
            #[serde(skip_serializing_if = "<[MoveLane]>::is_empty")]
            moves: &'a [MoveLane],
            #[serde(skip_serializing_if = "Option::is_none")]
            span: Option<[f64; 2]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            trimmed: Option<bool>,
            #[serde(skip_serializing_if = "Option::is_none")]
            audio: Option<&'a AudioClip>,
            #[serde(rename = "loopEnd", skip_serializing_if = "Option::is_none")]
            loop_end: Option<f64>,
        }
        #[derive(Serialize)]
        struct Snapshot<'a> {
            version: u8,
            length: f64,
            #[serde(rename = "endSet", skip_serializing_if = "loop_format::is_false")]
            end_set: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            cycle: Option<[f64; 2]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            meter: Option<TimeSignature>,
            layers: Vec<SnapshotLayer<'a>>,
            muted: &'a [bool],
            soloed: &'a [bool],
            quantize: &'a [f64],
            #[serde(rename = "quantizeStrength", skip_serializing_if = "loop_format::full_strength")]
            strength: &'a [f64],
            instruments: &'a [Option<InstrumentId>],
            #[serde(skip_serializing_if = "loop_format::all_midi")]
            kinds: &'a [TrackKind],
            #[serde(skip_serializing_if = "Option::is_none")]
            sound: Option<loop_format::SongSound>,
            #[serde(skip_serializing_if = "Option::is_none")]
            drums: Option<&'a DrumMachine>,
            #[serde(skip_serializing_if = "Option::is_none")]
            tracks: Option<usize>,
            #[serde(skip_serializing_if = "Option::is_none")]
            names: Option<&'a [Option<String>]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            racks: Option<loop_format::SongRacks>,
        }
        // The tracks in use, and no more, of each per-track array: a song
        // of two tracks writes exactly what it wrote before songs chose
        // their count.
        let n = self.tracks.map_or(usize::MAX, |n| n.max(1));
        let cut = |len: usize| n.min(len);
        Snapshot {
            version: self.version,
            length: self.length,
            end_set: self.end_set,
            cycle: self.cycle,
            meter: self.meter,
            layers: self
                .layers
                .iter()
                .map(|l| {
                    let group = l.group.filter(|g| *g != 0.0);
                    SnapshotLayer {
                        track: l.track,
                        group,
                        take: group.and(l.take),
                        active: group.map(|_| l.active == Some(true)),
                        notes: &l.notes,
                        wheels: &l.wheels,
                        moves: &l.moves,
                        span: l.span,
                        trimmed: l.trimmed,
                        audio: l.audio.as_ref(),
                        loop_end: l.loop_end,
                    }
                })
                .collect(),
            muted: &self.muted[..cut(self.muted.len())],
            soloed: &self.soloed[..cut(self.soloed.len())],
            quantize: &self.quantize[..cut(self.quantize.len())],
            strength: &self.strength[..cut(self.strength.len())],
            instruments: &self.instruments[..cut(self.instruments.len())],
            kinds: &self.kinds[..cut(self.kinds.len())],
            sound: self.sound.as_deref().map(|sound| {
                let mut sound = sound.clone();
                sound.tracks.truncate(n);
                sound
            }),
            drums: self.drums.as_deref(),
            tracks: self.tracks.filter(|&n| n != crate::config::LEGACY_TRACKS),
            // Only when a track in use has a name of its own.
            names: Some(&self.names[..cut(self.names.len())]).filter(|n| n.iter().any(Option::is_some)),
            racks: self
                .racks
                .as_deref()
                .map(|racks| {
                    let mut racks = racks.clone();
                    racks.tracks.truncate(n);
                    racks
                })
                .filter(|r| !r.is_empty()),
        }
        .serialize(serializer)
    }
}
impl From<LoopData> for Document {
    fn from(value: LoopData) -> Self {
        Self {
            version: value.version,
            length: value.length,
            end_set: value.end_set,
            cycle: value.cycle,
            meter: value.meter,
            kinds: value.kinds,
            sound: value.sound.map(Box::new),
            drums: value.drums.map(Box::new),
            layers: value.layers,
            muted: value.muted,
            soloed: value.soloed,
            quantize: value.quantize,
            strength: value.strength,
            instruments: value
                .instruments
                .into_iter()
                .map(|v| v.map(|s| InstrumentId::from(s.as_str())))
                .collect(),
            tracks: value.tracks,
            names: value.names.unwrap_or_default(),
            racks: value.racks.map(Box::new),
        }
    }
}
/// The one rule for "Play has something to play": notes or audio parts,
/// or drums with a beat ([`DrumMachine::has_beat`]). An empty song, or one
/// whose drums hold no step, refuses Play; the looper publishes the answer
/// (`Publication::playable`) and the pages read it, never working it out.
pub fn playable(layers: &[Layer], drums: Option<&DrumMachine>) -> bool {
    !layers.is_empty() || drums.is_some_and(DrumMachine::has_beat)
}
impl Document {
    /// The song has something to play ([`playable`]).
    pub fn playable(&self) -> bool {
        playable(&self.layers, self.drums.as_deref())
    }
    /// A song opens through the loop-end rule a loop drag follows
    /// ([`loop_format::settled_loop_end`]): a live loop saved a sliver past
    /// a barline ends on it. When the song's length is the whole bars that
    /// sliver alone added (its length is exactly what its content needed
    /// before, and less is needed now), the length comes back to what the
    /// song holds: its parts and notes, its drums, its cycle. A length set
    /// longer by hand (or set by hand at all: [`Self::end_set`]) stays.
    /// Whether anything changed.
    pub fn settle_loop_ends(&mut self, bar: f64) -> bool {
        let before = content_reach(&self.layers);
        let mut changed = false;
        for i in 0..self.layers.len() {
            let Some(end) = self.layers[i].loop_end else {
                continue;
            };
            // A take group settles once, as one part: its takes share a span.
            let group = self.layers[i].group.filter(|g| *g != 0.0);
            let members: Vec<usize> = match group {
                Some(g) => (0..self.layers.len())
                    .filter(|&j| self.layers[j].group == Some(g))
                    .collect(),
                None => vec![i],
            };
            if members[0] != i
                || members
                    .iter()
                    .any(|&j| self.layers[j].loop_end != Some(end) || self.layers[j].span != self.layers[i].span)
            {
                continue;
            }
            let parts: Vec<&Layer> = members.iter().map(|&j| &self.layers[j]).collect();
            let settled = loop_format::settled_loop_end(&parts, end, bar);
            if settled != end {
                for &j in &members {
                    self.layers[j].set_loop_end(Some(settled));
                }
                changed = true;
            }
        }
        if changed && !self.end_set && self.length == loop_format::bar_length(before, bar) {
            let floor = [
                loop_format::bar_length(content_reach(&self.layers), bar),
                self.drums.as_ref().map_or(0.0, |m| m.length_beats(bar)),
                self.cycle.map_or(0.0, |c| c[1]),
            ]
            .into_iter()
            .fold(0.0, max);
            if floor < self.length {
                self.length = floor;
            }
        }
        changed
    }
    /// A bar of this song in beats: its time signature's.
    pub fn bar(&self) -> f64 {
        self.meter.unwrap_or_default().bar()
    }

    /// Where the song ends for an export, in beats (at most its length).
    ///
    /// A song whose end was set by hand ([`Self::end_set`]) ends there, at
    /// its length, whatever its music does: the end set by hand is kept.
    ///
    /// Otherwise where its music ends: the furthest any part that plays
    /// reaches (its last repeat, the end of every note it sounds) and the
    /// drums' last sounding bar ([`DrumMachine::sounding_end`] in a
    /// `bar`-beat meter). The song's length (the timeline's end) may lie
    /// well past it: a take that ran on, a part moved back. Exports end
    /// here, not there. Drums in Pattern mode repeat their pattern to the
    /// song's end, which is the bar line after its parts (every part, as
    /// MIDI counts them: [`Self::pattern_end`]), not the timeline's end;
    /// drums alone in Pattern mode play the song's length (their own).
    ///
    /// `heard`: only what sounds, mute and solo as the mixer plays them (an
    /// audio bounce); otherwise every part, muted or not (a MIDI handoff
    /// keeps muted parts). A take that is not its group's active one never
    /// counts. A song whose every part is silenced ends where its parts
    /// would; one with nothing at all at its length.
    pub fn music_end(&self, bar: f64, heard: bool) -> f64 {
        if self.end_set && self.length > 0.0 {
            return self.length;
        }
        let pattern_end = self.pattern_end(bar);
        let flag = |list: &[bool], t: usize| list.get(t).copied().unwrap_or(false);
        let drums = self.drums.as_deref();
        // A soloed shared channel alone keeps every strip playing into it.
        let any_solo = ((0..self.soloed.len()).any(|t| flag(&self.soloed, t))
            || drums.is_some_and(|d| d.strip.solo))
            && !self.racks.as_ref().is_some_and(|r| r.shared_solo());
        let silent = |t: usize| flag(&self.muted, t) || (any_solo && !flag(&self.soloed, t));
        let end = |heard: bool| {
            let parts = self
                .layers
                .iter()
                .filter(|l| l.group.is_none_or(|g| g == 0.0) || l.active == Some(true))
                .filter(|l| !heard || !silent(l.track as usize))
                .fold(0.0, |reach, layer| max(reach, layer_reach(layer)));
            let drums = drums
                .filter(|d| !heard || !(d.strip.mute || (any_solo && !d.strip.solo)))
                .map_or(0.0, |d| match d.mode {
                    drum_machine::Mode::Pattern => d.sounding_end(bar, pattern_end),
                    drum_machine::Mode::Song => d.sounding_end(bar, self.length),
                });
            min(self.length, max(parts, drums))
        };
        match end(heard) {
            at if at > 0.0 => at,
            _ if heard && end(false) > 0.0 => end(false),
            _ => self.length,
        }
    }
    /// Where Pattern-mode drums stop repeating when the song's end was not
    /// set by hand: the bar line after the furthest any part reaches (every
    /// part that plays, muted or not, so muting a track never stretches
    /// the beat), and at least one whole pattern, within the song; the
    /// song's length when it has no parts (drums alone, whose length is
    /// their own).
    pub fn pattern_end(&self, bar: f64) -> f64 {
        if self.end_set && self.length > 0.0 {
            return self.length;
        }
        let parts = self
            .layers
            .iter()
            .filter(|l| l.group.is_none_or(|g| g == 0.0) || l.active == Some(true))
            .fold(0.0, |reach, layer| max(reach, layer_reach(layer)));
        if parts > 0.0 {
            let pattern = self
                .drums
                .as_ref()
                .filter(|d| d.mode == drum_machine::Mode::Pattern)
                .map_or(0.0, |d| d.length_beats(bar));
            min(self.length, max(loop_format::bar_length(parts, bar), pattern))
        } else {
            self.length
        }
    }
    /// [`Self::music_end`] (every part, muted or not) on the bar line after
    /// it, within the song: where a MIDI export of the song ends.
    pub fn midi_end(&self, bar: f64) -> f64 {
        min(
            self.length,
            loop_format::bar_length(self.music_end(bar, false), bar),
        )
    }
}
/// The furthest beat a song's parts reach: each part's last repeat and the
/// end of every note it sounds (what [`Worker::cover`] grows the song to).
fn content_reach(layers: &[Layer]) -> f64 {
    layers
        .iter()
        .fold(0.0, |reach, layer| max(reach, layer_reach(layer)))
}
/// [`content_reach`] of one part.
fn layer_reach(layer: &Layer) -> f64 {
    let mut budget = usize::MAX;
    loop_format::sounding_notes(layer, &mut budget).fold(
        loop_format::visible_end(layer).unwrap_or(0.0),
        |at, (_, n)| max(at, n.beat + n.duration),
    )
}
fn validate_document(doc: Document, tracks: usize, audio: bool) -> Option<Document> {
    let instruments = doc.instruments;
    let data = LoopData {
        // A document with drums is version 4 (5 with user samples)
        // whatever it was called; a later version (6, more than two
        // tracks), which also allows drums, stays as it is.
        version: match doc.drums.as_deref() {
            Some(drums) if doc.version < 6 => loop_format::drums_version(drums),
            _ => doc.version,
        },
        drums: doc.drums.map(|d| *d),
        length: doc.length,
        end_set: doc.end_set,
        layers: doc.layers,
        muted: doc.muted,
        soloed: doc.soloed,
        quantize: doc.quantize,
        strength: doc.strength,
        cycle: doc.cycle,
        meter: doc.meter,
        kinds: doc.kinds,
        sound: doc.sound.map(|s| *s),
        instruments: instruments
            .iter()
            .map(|id| id.as_ref().map(|id| String::from_utf16_lossy(&id.0)))
            .collect(),
        tracks: doc.tracks,
        names: Some(doc.names).filter(|n| n.iter().any(Option::is_some)),
        racks: doc.racks.map(|r| *r),
    };
    let value = serde_json::to_value(data).ok()?;
    let clean = if audio {
        loop_format::sanitize_audio(&value, tracks)
    } else {
        loop_format::sanitize(&value, tracks)
    }?;
    let mut clean = Document::from(clean);
    for (index, id) in clean.instruments.iter_mut().enumerate() {
        if id.is_some() {
            *id = instruments.get(index).cloned().flatten();
        }
    }
    Some(clean)
}
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub tracks: usize,
    pub lookahead: f64,
    pub lead: f64,
    pub looping: bool,
    pub interval: f64,
    pub click: bool,
    /// The host records and plays audio tracks (desktop). Without it audio
    /// layers are kept in the document but never scheduled, and an audio
    /// track records nothing.
    pub audio: bool,
    /// Keep MIDI cycle passes as selectable takes (default). Set to false
    /// to layer the notes into one region. Audio cycle passes are always takes.
    pub midi_cycle_takes: bool,
    /// The fewest bars of count-in before a take that records audio (with
    /// `audio`): the input's level shows, and the singer breathes, before
    /// the first sample. The count-in setting raises it, never lowers it.
    pub audio_count_in: f64,
    /// Each song uses its own number of tracks, 1 up to `tracks` (the
    /// desktop): a new song has one, `AddTrack` and `RemoveTrack` change it,
    /// and a saved song keeps it. Without it (the website) every song uses
    /// all `tracks`.
    pub variable_tracks: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            tracks: crate::config::TRACK_COUNT,
            lookahead: 0.0,
            lead: 0.0,
            looping: true,
            interval: 10.0,
            click: false,
            audio: false,
            midi_cycle_takes: true,
            audio_count_in: 1.0,
            variable_tracks: false,
        }
    }
}
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize)]
pub struct TrackInfo {
    pub notes: usize,
    pub layers: usize,
    pub muted: bool,
    pub soloed: bool,
    #[cfg_attr(feature = "typescript", ts(as = "Option<TrackKind>", optional))]
    #[serde(skip_serializing_if = "is_midi")]
    pub kind: TrackKind,
    /// The track's own name (desktop); absent: its default ("Track N").
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
fn is_midi(kind: &TrackKind) -> bool {
    !kind.is_audio()
}
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Publication {
    pub state: Mode,
    /// What the transport is doing, as one value: read this, never
    /// `state` with `waiting` and `count_in` (they are views of it, kept
    /// for older readers).
    pub phase: Phase,
    pub layers: usize,
    pub beats: f64,
    pub beat: f64,
    pub cycle: Cycle,
    pub waiting: bool,
    pub count_in: bool,
    /// While counting in: how many beats the count-in counts (the count-in
    /// setting, or an audio take's floor). The engine's one answer; the
    /// pages read it rather than working the floor out again.
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count_beats: Option<f64>,
    pub message: String,
    pub armed: usize,
    /// The audio track recording alongside the armed MIDI track (a
    /// two-target pass), if any.
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with_audio: Option<usize>,
    pub r#loop: bool,
    /// Every track the host has (`Config::tracks`), used or not: the ones
    /// past `tracks_in_use` are empty.
    pub tracks: Vec<TrackInfo>,
    /// How many tracks the song uses (1 up to `tracks.len()`): the tracks
    /// to show. Published by hosts with `Config::variable_tracks` (the
    /// desktop); absent on the website, whose songs use every track (its
    /// state is as it was; `Query::TracksInUse` answers there too).
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracks_in_use: Option<usize>,
    /// Each track place's identity (a host whose songs choose their count):
    /// when a track is removed from the middle, the later tracks' identities
    /// move up with them, so a host keeping settings per place (the mixer's
    /// strips, an input's settings) moves them too; an undo moves them back.
    #[cfg_attr(feature = "typescript", ts(optional, type = "number[]"))]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub track_ids: Vec<u64>,
    /// Play has something to play: notes, or drums with a beat. The one
    /// answer to "can it play" ([`playable`]); Play does nothing without it.
    pub playable: bool,
    /// The song's time signature, when it is not 4/4.
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meter: Option<TimeSignature>,
    /// The drum machine's playhead (songs with drums): the pattern playing,
    /// each voice's step, whether a fill plays and a queued pattern.
    /// Published with every state, as often as the beat (each sixteenth
    /// while playing).
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drums: Option<DrumView>,
    /// The strips' racks as the song holds them now (`None`: no strip has
    /// a unit), also before the song has a part. For the host (it plays
    /// them); the page reads them from the host's own state.
    #[cfg_attr(feature = "typescript", ts(skip))]
    #[serde(skip)]
    pub racks: Option<loop_format::SongRacks>,
}
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DrawnNote {
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<f64>,
    pub beat: f64,
    pub duration: f64,
    pub midi: f64,
    pub velocity: f64,
    pub track: usize,
    pub layer: usize,
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<bool>,
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<bool>,
}
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    pub track: usize,
    pub layer: usize,
    pub start: f64,
    pub end: f64,
    pub move_limits: [f64; 2],
    /// Move reach includes the tails of every take, not just the active notes
    /// supplied to the editor. Used before destination quantize.
    pub reach: f64,
    pub bar: f64,
    pub repeat_limit: usize,
    pub group: Option<f64>,
    pub take: Option<f64>,
    pub take_count: usize,
    pub active: bool,
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    /// The audio take this region plays (audio tracks).
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioClip>,
    /// The part's name while the song is open (see `Layer::key`): it keeps
    /// naming this part when other parts are deleted, split or undone, so a
    /// selection follows it. 0 for the part being recorded.
    pub key: f64,
    /// A live loop: the part repeats from `end` until this beat.
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_end: Option<f64>,
    /// The part has recorded knob movement (Clear movement takes it off).
    #[cfg_attr(feature = "typescript", ts(as = "Option<bool>", optional))]
    #[serde(skip_serializing_if = "loop_format::is_false")]
    pub movement: bool,
}
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct Take {
    #[cfg_attr(feature = "typescript", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take: Option<f64>,
    pub layer: usize,
    pub notes: usize,
    pub active: bool,
}
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct TakeGroup {
    pub group: f64,
    pub takes: Vec<Take>,
}
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct NoteChange {
    pub beat: Option<f64>,
    pub midi: Option<f64>,
    pub duration: Option<f64>,
    /// 0–1; absent keeps the note's velocity.
    #[serde(default)]
    pub velocity: Option<f64>,
}
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct AddedNote {
    pub beat: Option<f64>,
    pub midi: Option<f64>,
    pub duration: Option<f64>,
    pub velocity: Option<f64>,
}
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct NoteEdit {
    pub id: Option<f64>,
    #[serde(flatten)]
    pub change: NoteChange,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct ClipNote {
    pub beat: f64,
    pub duration: f64,
    pub midi: f64,
    pub velocity: f64,
}
#[cfg(test)]
mod arrange_tests;
#[cfg(test)]
mod drum_tests;
#[cfg(test)]
mod editing_tests;
#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod music_end_tests;
#[cfg(test)]
mod phase_tests;
#[cfg(test)]
mod recording_tests;
#[cfg(test)]
mod wrap_tests;
#[cfg(test)]
mod track_count_tests;
#[cfg(test)]
mod rack_tests;
#[cfg(test)]
mod shared_tests;
mod bass;
mod movement;
mod section;
#[cfg(test)]
mod section_tests;
#[cfg(test)]
mod meter_tests;
pub use section::SectionOp;
mod settings;
mod shared;
pub use shared::{SharedGate, SharedGates};
pub use settings::{Change, Setting};
mod pass_copy;
mod region_clip;
pub use region_clip::{Clip, ClipRegion, PastedClip, PastedRegion, RegionClipNote};
#[derive(Clone, Copy, Debug)]
pub enum Query {
    Cycle,
    Muted(f64),
    Soloed(f64),
    Quantized(f64),
    QuantizeStrength(f64),
    Instrument(f64),
    CanUndo,
    CanRedo,
    Loop,
    Position,
    State,
    Tracks,
    /// How many tracks the song uses ([`Publication::tracks_in_use`]).
    TracksInUse,
    LayerCount,
    Length,
    Armed,
    CountIn,
    Beat,
    /// The punch range, if one is set.
    Punch,
    /// The audio track recording alongside the armed MIDI track, if any.
    WithAudio,
    /// The published phase, now.
    Phase,
    /// Play has something to play ([`playable`]).
    Playable,
    /// The audio take the current recording writes, if any: the host stops
    /// any take of its own the looper does not name.
    AudioTake,
    /// The song's drum machine, if it has one.
    Drums,
    /// The song's sound fields, if it keeps any: with or without a document
    /// (an empty song keeps the fields chosen for it, and a cleared song's
    /// are what Clear left), so a host's live fields can follow them.
    Sound,
    /// The song holds nothing and no step of its history brings anything
    /// back.
    Untouched,
}
/// One file to bring onto a track (`Command::ImportAudio`): a take already
/// in the audio folder, `beats` long at the song's tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedPart {
    pub track: usize,
    pub take: String,
    pub beats: f64,
    /// The tempo it counts at (`AudioClip::tempo`).
    pub tempo: Option<f64>,
}
/// Audio part `index` of the song counts its take's beats at `tempo`
/// (`AudioClip::tempo`), which makes it `scale` times as long in beats
/// (`Command::RetimeAudio`). `beats`: how long the whole take then is, when
/// known; the part ends with it at the latest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Retime {
    pub index: usize,
    pub tempo: Option<f64>,
    pub scale: f64,
    pub beats: Option<f64>,
}
#[derive(Clone, Debug)]
pub enum Command {
    Tick,
    Record,
    /// Choose the tracks the next recording records into: played notes into
    /// the MIDI track `midi`, audio input into the audio track `audio`, or
    /// both in one pass (singing while playing). Their layers from one pass
    /// commit as one undo step. `Arm` returns to one target. Refused (false)
    /// while recording, with neither, with a track of the other kind, or
    /// with audio on a host without audio.
    RecordTargets {
        midi: Option<f64>,
        audio: Option<f64>,
    },
    Finish(String),
    Play,
    /// Native quantized launch. The time is on the renderer clock, in seconds.
    PlayAt(f64),
    Stop(String),
    Undo,
    Redo,
    /// Keep a hand's change of settings as an undo step (`gesture`: a drag
    /// still under way; `at`: seconds).
    RememberSettings {
        changes: Vec<Change>,
        gesture: Option<u64>,
        at: f64,
    },
    /// What the last Undo or Redo left to apply.
    TakeSettings,
    /// Take everything out of the song, as one undo step.
    Clear,
    /// An empty song in place of the one open, with a new history.
    NewSong,
    /// A played note starts (`on`) or ends. `at` is the renderer-clock
    /// seconds of the musical moment (a timestamped MIDI event): the note is
    /// placed at beat = current beat − (now − at) × tempo / 60 without moving
    /// the transport. `None` places it at the current beat.
    Capture {
        on: bool,
        midi: f64,
        velocity: f64,
        at: Option<f64>,
    },
    Snapshot,
    Load(Document, String),
    Arm(f64),
    Mute(f64, bool),
    Solo(f64, bool),
    ClearTrack(f64),
    /// The song uses one more track (`Config::variable_tracks` hosts, up to
    /// `Config::tracks`): an empty track after the last. One undo step.
    /// Answers `Bool`: false when refused (all tracks in use, recording, or
    /// a host whose songs all use every track).
    AddTrack,
    DuplicateTrack { track: usize, content: bool },
    /// The song uses one track fewer: the last track goes, and with it its
    /// parts (MIDI and audio), its kind, mute, solo, quantize, instrument
    /// and sound fields; when it was armed the new last track is armed. One
    /// undo step: undo brings the track back as it was. Answers `Bool`:
    /// false when refused (one track left, recording, or a host whose songs
    /// all use every track).
    RemoveTrack,
    /// Track `0` gets its own name `1` ([`loop_format::track_name`]: control
    /// characters out, trimmed, at most 24 characters; `None`, empty or only
    /// spaces: back to its default, "Track N"). A track in use only. One
    /// undo step. Answers `Bool`: whether the name changed.
    RenameTrack(f64, Option<String>),
    /// [`Command::RemoveTrack`] of any track the song uses: track `0` goes
    /// with all that is its, and the tracks after it move up one place
    /// with all that is theirs (parts, kind, mute, solo, quantize,
    /// instrument, sound, name). The armed track stays armed where it went;
    /// the removed one's place is armed when it was (the new last when it
    /// was the last). One undo step: undo puts every track back where it
    /// was, as it was. Answers `Bool`: false when refused (as
    /// `RemoveTrack`, or a track the song does not use).
    RemoveTrackAt(f64),
    Notes {
        all: bool,
        pass: bool,
    },
    Pass,
    Regions,
    Takes(f64),
    ChooseTake(f64, f64),
    SetInstrument(f64, Option<InstrumentId>),
    TrackInfo,
    SetLoop(bool),
    Quantize(f64, f64),
    /// How far the track's quantize moves a note, 0–1. The changes of one
    /// drag (`gesture`) are one undo step.
    /// An audio part's volume (dB) and fade lengths (beats), each left as it
    /// is when absent; a drag's or a typed run's changes (`gesture`) are one
    /// undo step. See `loop_format::AudioClip`.
    AudioShape {
        index: f64,
        gain: Option<f64>,
        fade_in: Option<f64>,
        fade_out: Option<f64>,
        gesture: Option<u64>,
    },
    QuantizeStrength {
        track: f64,
        strength: f64,
        gesture: Option<u64>,
    },
    SetLength(f64),
    Locate(f64),
    EditNote(f64, NoteChange),
    EditNotes(Vec<NoteEdit>),
    DeleteNote(f64),
    DeleteNotes(Vec<f64>),
    AddNote(f64, AddedNote),
    BatchBegin,
    BatchEnd,
    /// Files brought onto tracks, as one step: each part's take plays from
    /// song beat `at`. Replies how many parts were placed.
    ImportAudio {
        at: f64,
        parts: Vec<ImportedPart>,
    },
    /// Audio parts counted at another tempo, or at none. Each keeps its
    /// start and the sound it starts with. `step`: an undo step of its own.
    RetimeAudio {
        parts: Vec<Retime>,
        step: bool,
    },
    /// Audio may sound differently from here (the tempo changed, or the file
    /// a part plays did): ask again for what sounds now and what was asked
    /// for ahead. The song does not change. Replies whether it was running.
    Resync,
    SetCycle(Option<f64>, Option<f64>),
    /// The song's time signature. Every note and part stays where it is in
    /// time; bars are drawn, counted and clicked from it, and the drums'
    /// patterns are laid out in its bars. One undo step.
    Meter(TimeSignature),
    RegionMove {
        index: f64,
        delta: f64,
        track: Option<f64>,
    },
    RegionDelete(f64),
    RegionDuplicate {
        index: f64,
        to: Option<f64>,
        track: Option<f64>,
    },
    RegionSplit(f64, f64),
    /// Move, duplicate, insert or delete the cycle range on every track
    /// (`to`: where a moved range goes).
    Section {
        op: SectionOp,
        to: Option<f64>,
    },
    RegionLoop(f64, f64),
    /// Take the recorded knob movement off a part (every take of it). One
    /// undo step. Answers `Bool`: false when it had none.
    RegionClearMovement(f64),
    /// Set a region's sounding span (trim either edge). A MIDI region
    /// keeps the notes outside it, silent, until it is trimmed back out.
    RegionTrim {
        index: f64,
        start: f64,
        end: f64,
    },
    /// Remove one take of a take group (group, take). The take before it
    /// plays if it was the one playing. Refused for the group being
    /// recorded, an unknown take, or a group's last take.
    DeleteTake(f64, f64),
    /// Make a track record and play notes or audio. Refused while the track
    /// has material of the other kind or is recording.
    SetKind(f64, TrackKind),
    /// Record only between two song beats (`[in, out]`) while overdubbing;
    /// the transport plays through. `None` records everywhere. Refused
    /// (false) unless 0 ≤ in < out ≤ the beat limit. Not part of the
    /// document or its history.
    SetPunch(Option<[f64; 2]>),
    /// Keep the song's sound fields with the arrangement (the host owns
    /// what they mean). `None` or an empty value clears them.
    SetSound(Option<loop_format::SongSound>),
    /// One validated edit, including the destination if a new track is needed.
    KeepPhrase { region: ClipRegion, track: usize, at: f64, instrument: InstrumentId },
    /// Keep one performed phrase with its original voice and expression.
    /// An alternate never replaces the currently sounding take.
    KeepPerformance {
        region: ClipRegion,
        track: usize,
        at: f64,
        instrument: InstrumentId,
        alternative: bool,
        /// The track it was played on: a new track starts with a copy of
        /// that track's character and room.
        source: Option<usize>,
        controls: Option<loop_format::TrackControls>,
        wheels: Vec<WheelPoint>,
        /// Knob movement during the phrase, in beats from its start.
        moves: Vec<MoveLane>,
    },
    RegionsCopy(Vec<f64>),
    RegionsPaste {
        clip: Option<PastedClip>,
        track: Option<f64>,
        beat: Option<f64>,
    },
    /// Edit the drum machine (the first edit makes it). Edits that share a
    /// `gesture` id in a row are one undo step (a drag's paints, a pass of
    /// recorded pad hits). Answers `OptionalNumber`: none when nothing
    /// changed or it was refused; else the pattern slot it wrote or made,
    /// or −1 when the edit is not about a pattern (for `RecordHit`, the
    /// step it wrote). `RecordHit` records only while the transport runs,
    /// at the command's moment ([`Looper::begin_at`]).
    Drum {
        edit: DrumEdit,
        gesture: Option<u64>,
    },
    /// Hold (or let go of) Fill: a performance control, not part of the
    /// song or its history.
    DrumFill(bool),
    /// Put a rack on a strip (`None` or no units: none). The host builds
    /// and checks it (`note_instrument::rack`); here it is the song's and
    /// an undo step. Edits that share a `gesture` id in a row are one step
    /// (a knob's drag). Answers `Bool`: whether anything changed.
    Rack {
        strip: loop_format::RackStrip,
        rack: Option<loop_format::Rack>,
        gesture: Option<u64>,
    },
    Volume {
        strip: loop_format::RackStrip,
        points: Vec<[f64; 2]>,
    },
    /// Another control's lane (`loop_format::LaneControl`).
    Lane {
        strip: loop_format::RackStrip,
        to: String,
        points: Vec<[f64; 2]>,
    },
    /// An edit of the song's shared channels: an undo step, one for a
    /// gesture, as a rack's (mute and solo are none, as a track's).
    /// Answers `Bool`: whether anything changed.
    Shared {
        edit: loop_format::SharedEdit,
        gesture: Option<u64>,
    },
    Query(Query),
    Dispose,
}
#[derive(Clone, Debug, Serialize)]
pub struct NotesView {
    pub revision: u64,
    pub cached: bool,
    pub notes: Vec<DrawnNote>,
}
#[derive(Clone, Debug, Serialize)]
pub struct RegionsView {
    pub revision: u64,
    pub cached: bool,
    pub regions: Vec<Region>,
}
#[derive(Clone, Debug)]
pub enum Response {
    Unit,
    Bool(bool),
    Number(f64),
    OptionalNumber(Option<f64>),
    Mode(Mode),
    Cycle(Cycle),
    Document(Option<Document>),
    Notes(NotesView),
    Pass(Vec<DrawnNote>),
    Regions(RegionsView),
    Takes(Vec<TakeGroup>),
    Tracks(Vec<TrackInfo>),
    Instrument(Option<InstrumentId>),
    Clip(Option<Clip>),
    Indexes(Option<Vec<usize>>),
    Punch(Option<[f64; 2]>),
    Phase(Phase),
    Take(Option<String>),
    Drums(Option<Box<DrumMachine>>),
    Sound(Option<Box<loop_format::SongSound>>),
    Settings(Vec<(Option<usize>, Setting)>),
}
#[derive(Clone, Debug, Serialize)]
pub enum Effect {
    Clock,
    Tempo,
    Meter,
    CountIn,
    NoteOn {
        midi: f64,
        velocity: f64,
        when: Option<f64>,
        track: usize,
    },
    NoteOff {
        midi: f64,
        when: Option<f64>,
        track: usize,
    },
    Cancel(f64),
    /// Song tracks moved while notes sound (a track before them removed, or
    /// its undo): each `(from, to)` place's held notes are the `to` place's
    /// from now on, at once. A host that re-addresses them (its key-ups now
    /// name `to`) replies a positive number, and nothing is struck again;
    /// one that cannot replies 0, and the looper ends them on `from` and
    /// strikes them on `to`.
    MoveTracks {
        moves: Vec<(usize, usize)>,
    },
    Click {
        when: f64,
        accent: bool,
        beat: f64,
        count: bool,
    },
    SetTimer(f64),
    ClearTimer(u32),
    Publish(Publication),
    Changed,
    /// Begin an audio take on `track` (Config::audio hosts). The take file's
    /// first sample is the sound at audio-clock `when`, which is transport
    /// beat `beat`. The host replies with a positive take number that names
    /// the file (`take-<n>`), or 0 when no take could start.
    AudioRecord {
        track: usize,
        beat: f64,
        when: f64,
    },
    /// End the current audio take at audio-clock `when`.
    AudioStop {
        when: f64,
    },
    /// Play take `id` on `track` from audio-clock `when` until `until`,
    /// starting `offset` seconds into the file. Like note onsets, a later
    /// `Cancel(now)` withdraws clips not yet started and stops the sounding
    /// ones unless the same operation asks for them again.
    Clip {
        track: usize,
        id: String,
        when: f64,
        offset: f64,
        until: f64,
        #[serde(skip)]
        count: ClipCount,
    },
    /// A drum hit at audio-clock `when`: voice `voice` (0–11, pad order),
    /// General MIDI note `pad`, `velocity` 0–1 with the accent applied, at
    /// song beat `beat`. `sound` is the voice's controls with the step's
    /// locks (and its choke group). A one-shot: no off follows. Like note
    /// onsets, a later `Cancel(now)` withdraws hits not yet started (one
    /// already sounding rings on); the looper then asks for them again.
    /// Mute and solo are the drum machine's own and already applied.
    /// `step` is the step of its pattern's lane it came from (the UI's
    /// step animation).
    Hit {
        voice: usize,
        pad: u8,
        velocity: f64,
        when: f64,
        beat: f64,
        step: u8,
        sound: HitSound,
    },
}
#[derive(Clone, Debug)]
pub enum Reply {
    Unit,
    Number(f64),
    Timer(Option<u32>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostError {
    Thrown(u32),
    InvalidReply,
    Disposed,
}
type Result<T> = std::result::Result<T, HostError>;
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Result<Reply>>,
}
struct AwaitEffect {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for AwaitEffect {
    type Output = Result<Reply>;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(effect) = self.effect.take() {
            self.mailbox.borrow_mut().effect = Some(effect);
            return Poll::Pending;
        }
        self.mailbox
            .borrow_mut()
            .reply
            .take()
            .map(Poll::Ready)
            .unwrap_or(Poll::Pending)
    }
}
pub enum Advance {
    Effect(Effect),
    Complete(Response),
    Failed(HostError),
    Waiting,
}
pub struct Operation {
    future: Pin<Box<dyn Future<Output = Result<Response>>>>,
    mailbox: Rc<RefCell<Mailbox>>,
    complete: bool,
    state: Rc<RefCell<State>>,
    cleanup: bool,
    late_timer: bool,
}
impl Operation {
    pub fn advance(&mut self, reply: Option<Result<Reply>>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if self.state.borrow().disposed && !self.cleanup {
            // A timer can be returned after its synchronous host callback disposed
            // the looper. Reclaim that newly acquired handle before terminating.
            if !self.late_timer {
                if let Some(Ok(Reply::Timer(Some(token)))) = reply {
                    self.late_timer = true;
                    return Advance::Effect(Effect::ClearTimer(token));
                }
            }
            self.complete = true;
            return Advance::Failed(HostError::Disposed);
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply);
        }
        let mut cx = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut cx) {
            Poll::Ready(result) => {
                self.complete = true;
                match result {
                    Ok(value) => Advance::Complete(value),
                    Err(error) => Advance::Failed(error),
                }
            }
            Poll::Pending => self
                .mailbox
                .borrow_mut()
                .effect
                .take()
                .map(Advance::Effect)
                .unwrap_or(Advance::Waiting),
        }
    }
}

#[derive(Clone, Debug)]
struct Entry<V> {
    key: f64,
    value: V,
    order: u64,
}
#[derive(Clone, Debug)]
struct Ordered<V> {
    items: Vec<Entry<V>>,
    next: u64,
}
impl<V> Default for Ordered<V> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next: 0,
        }
    }
}
fn same(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}
impl<V: Clone> Ordered<V> {
    fn get(&self, key: f64) -> Option<V> {
        self.items
            .iter()
            .find(|e| same(e.key, key))
            .map(|e| e.value.clone())
    }
    fn has(&self, key: f64) -> bool {
        self.items.iter().any(|e| same(e.key, key))
    }
    fn set(&mut self, key: f64, value: V) {
        if let Some(e) = self.items.iter_mut().find(|e| same(e.key, key)) {
            e.value = value;
        } else {
            self.next += 1;
            self.items.push(Entry {
                key: if key == 0.0 { 0.0 } else { key },
                value,
                order: self.next,
            });
        }
    }
    fn delete(&mut self, key: f64) -> Option<V> {
        self.items
            .iter()
            .position(|e| same(e.key, key))
            .map(|i| self.items.remove(i).value)
    }
    fn clear(&mut self) {
        self.items.clear();
    }
    fn after(&self, order: u64) -> Option<Entry<V>> {
        self.items.iter().find(|e| e.order > order).cloned()
    }
    fn len(&self) -> usize {
        self.items.len()
    }
}
/// A key struck closer than this (beats) before the loop comes round, and
/// held over it, waits for its release to say which pass it belongs to.
const EARLY: f64 = 0.125;
#[derive(Clone, Copy, Debug)]
struct Input {
    beat: f64,
    velocity: f64,
}
#[derive(Clone, Copy, Debug)]
struct Event {
    beat: f64,
    on: bool,
    midi: f64,
    velocity: f64,
    track: usize,
    key: f64,
}
/// An onset skipped during a seek still owns its future release. Count
/// it without creating a voice so that the next real attack can play.
#[derive(Clone, Copy, Debug, Default)]
struct HeldKey {
    count: usize,
    sounding: bool,
}
#[derive(Clone, Copy, Debug)]
struct Pending {
    when: f64,
    key: f64,
    prev: HeldKey,
}
#[derive(Clone, Debug)]
struct Saved {
    layers: Vec<Layer>,
    length: f64,
    end_set: bool,
    quant: Vec<f64>,
    strength: Vec<f64>,
    cycle: Option<Cycle>,
    meter: Option<TimeSignature>,
    kinds: Vec<TrackKind>,
    drums: Option<Box<DrumMachine>>,
    /// The tracks in use.
    tracks: usize,
    /// Each track's mute, solo, instrument and sound: not history (undo
    /// never moves them on a track that stays), but a track that undo or
    /// redo brings back returns with its own.
    strips: Vec<Strip>,
    /// Each track's own name: history (a rename is one undo step).
    names: Vec<Option<String>>,
    /// The strips' racks: history (a rack edit is an undo step).
    racks: loop_format::SongRacks,
    /// Each track place's identity ([`Publication::track_ids`]).
    ids: Vec<u64>,
    /// A step that moved tracks (a track removed from the middle, from this
    /// place on): undo and redo put the tracks' own settings back from here
    /// on, and the record target with them.
    shifted: Option<usize>,
    recall_voice: Option<Box<region_clip::RecallVoice>>,
    armed: usize,
    with_audio: Option<usize>,
    /// The drums had yet to set the song's length (a take still recording,
    /// a pattern still waiting for its bar line).
    unfitted: bool,
}
impl Saved {
    /// What it weighs in the history, in notes: the notes, the drum
    /// machine's steps, and recorded movement (three of its points take the
    /// room of a note).
    fn size(&self) -> usize {
        let layers: usize = self
            .layers
            .iter()
            .map(|l| {
                let points: usize = l.moves.iter().map(|m| m.points.len()).sum();
                l.notes.len() + (l.wheels.len() + points).div_ceil(3)
            })
            .sum();
        layers + self.drums.as_ref().map_or(0, |d| d.step_count())
    }
}
/// A track's settings that are not its parts: what a removed track takes
/// with it and its undo brings back.
#[derive(Clone, Debug, Default)]
struct Strip {
    muted: bool,
    soloed: bool,
    inst: Option<InstrumentId>,
    sound: loop_format::TrackSound,
}
/// A drum hit's identity ([`drum_machine::Hit::id`]).
type HitId = (usize, u16, u8, u8, u64);
/// Pattern mode while playing: where the selected pattern stands against
/// the transport. Transport beats, so every move of the transport goes
/// through [`DrumSwitch::step`]: a locate or a stop ends a switch (the
/// selected pattern plays from song beat 0), a rebase that keeps playing
/// moves it with the transport.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DrumSwitch {
    /// The selected pattern plays from song beat 0, as saved.
    Saved,
    /// A pattern chosen while playing waits for a bar line: `from` (which
    /// itself took over at transport beat `from_at`, or plays from song
    /// beat 0) plays until transport beat `at`, then the selected pattern
    /// starts there from its first step. `resize`: the drums alone make
    /// the song, so it waits for the loop's end and the song takes the
    /// new pattern's length then (and the pattern plays from song beat 0).
    Queued {
        from: u16,
        from_at: Option<f64>,
        at: f64,
        resize: bool,
    },
    /// The selected pattern took over at transport beat `at`: it keeps
    /// that phase, and counts its passes from there, as the song loops.
    Took { at: f64 },
}
/// What happens to a [`DrumSwitch`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum SwitchEvent {
    /// Pattern `selected` was chosen at transport beat `at`'s bar line,
    /// while `before` was selected and the transport runs.
    Select {
        before: u16,
        selected: u16,
        at: f64,
        resize: bool,
    },
    /// The transport reached `beat`.
    Reached(f64),
    /// The transport's beats moved by `by` while the music plays on (a
    /// first take's beat 0, the loop starting again as a first take ends).
    Rebase(f64),
    /// The transport stopped or located, a pattern was chosen while it
    /// stands, the mode changed, or the song was replaced: the selected
    /// pattern takes over now.
    Settle,
}
impl DrumSwitch {
    /// The one transition. True when a pattern that makes the song alone
    /// took over (the song takes its length now).
    fn step(&mut self, event: SwitchEvent) -> bool {
        match event {
            SwitchEvent::Select {
                before,
                selected,
                at,
                resize,
            } => {
                // What plays until the bar line: a pattern still waiting
                // keeps its predecessor playing; one that took over keeps
                // its phase.
                let (from, from_at) = match *self {
                    Self::Queued { from, from_at, .. } => (from, from_at),
                    Self::Took { at } => (before, Some(at)),
                    Self::Saved => (before, None),
                };
                *self = if from != selected {
                    Self::Queued {
                        from,
                        from_at,
                        at,
                        resize,
                    }
                } else {
                    from_at.map_or(Self::Saved, |at| Self::Took { at })
                };
                false
            }
            SwitchEvent::Reached(beat) => match *self {
                Self::Queued { at, resize, .. } if beat >= at => {
                    // Beside layers the new pattern keeps the phase it took
                    // over at; making the song alone, it starts the song.
                    *self = if resize { Self::Saved } else { Self::Took { at } };
                    resize
                }
                _ => false,
            },
            SwitchEvent::Rebase(by) => {
                match self {
                    Self::Queued {
                        from_at,
                        at,
                        resize,
                        ..
                    } => {
                        *at += by;
                        if let Some(f) = from_at {
                            *f += by;
                        }
                        *resize = false;
                    }
                    Self::Took { at } => *at += by,
                    Self::Saved => {}
                }
                false
            }
            SwitchEvent::Settle => {
                *self = Self::Saved;
                false
            }
        }
    }
    /// The playback it makes, mapping transport beats to the song's with
    /// `song`.
    fn apply(&self, play: &mut Playback, song: impl Fn(f64) -> f64) {
        match *self {
            Self::Queued {
                from, from_at, at, ..
            } => {
                play.switch = Some(drum_machine::Switch {
                    from,
                    from_anchor: from_at.map(&song),
                    at: song(at),
                })
            }
            Self::Took { at } => play.anchor = Some(song(at)),
            Self::Saved => {}
        }
    }
}
/// A first take recorded over drums that were already playing: until it
/// starts (transport beat 0), the drums play on as the song looped them,
/// song beats `[lo, lo + len)`, transport beat −len being the start of
/// that loop's pass `cycle`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lead {
    lo: f64,
    len: f64,
    cycle: f64,
}
/// An audio take being recorded: its id and the unwrapped transport beat of
/// its first file sample.
#[derive(Clone, Debug)]
struct RecAudio {
    id: String,
    beat: f64,
    track: usize,
}
/// One track's run of cycle takes in the current recording.
#[derive(Clone, Copy, Debug, Default)]
struct Run {
    group: f64,
    takes: f64,
}
/// Where a clip starts in its take, in beats, for a host that plays the take
/// at another speed than its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipCount {
    /// The tempo the part counts at (`AudioClip::tempo`).
    pub tempo: Option<f64>,
    /// Beats from the take's first sample to this clip's start.
    pub beat: f64,
    /// Beats from the take's first sample to where the part starts.
    pub lead: f64,
    /// The part's volume and fades.
    pub envelope: Envelope,
}
/// A part's volume and fades as a host plays them. Each fade is `[from, to]`
/// in seconds from the `when` of the clip it comes with (before it when
/// negative), with a quarter-sine shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Envelope {
    /// Linear.
    pub gain: f64,
    pub fade_in: Option<[f64; 2]>,
    pub fade_out: Option<[f64; 2]>,
}
impl Default for Envelope {
    fn default() -> Self {
        Self {
            gain: 1.0,
            fade_in: None,
            fade_out: None,
        }
    }
}
/// One audio layer's sounding window inside the loop cycle.
#[derive(Clone, Debug)]
struct ClipEvent {
    beat: f64,
    end: f64,
    track: usize,
    id: String,
    /// The take's first sample, in cycle-relative beats.
    at: f64,
    tempo: Option<f64>,
    /// Beats of the take before the part starts.
    lead: f64,
    /// The part's volume in dB, and its fades in cycle-relative beats.
    gain: f64,
    fade_in: Option<[f64; 2]>,
    fade_out: Option<[f64; 2]>,
}
impl ClipEvent {
    fn count(&self, phase: f64, spb: f64) -> ClipCount {
        let seconds = |r: Option<[f64; 2]>| r.map(|r| r.map(|beat| (beat - phase) * spb));
        ClipCount {
            tempo: self.tempo,
            beat: phase - self.at,
            lead: self.lead,
            envelope: Envelope {
                gain: if self.gain == 0.0 { 1.0 } else { 10f64.powf(self.gain / 20.0) },
                fade_in: seconds(self.fade_in),
                fade_out: seconds(self.fade_out),
            },
        }
    }
    /// Takes in `next` when the two play on as one clip: the same take at the
    /// same place, the same volume, and fades that agree at the join. A split
    /// part then sounds exactly as it did whole.
    fn join(&mut self, next: &ClipEvent) -> bool {
        let at = next.beat;
        if self.track != next.track
            || (self.end - at).abs() > 1e-9
            || self.id != next.id
            || (self.at - next.at).abs() > 1e-9
            || self.tempo != next.tempo
            || self.gain != next.gain
        {
            return false;
        }
        let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
        let fade_in = match (self.fade_in, next.fade_in) {
            (None, None) => None,
            (Some(a), Some(b)) if same(a, b) => Some(a),
            (Some(a), None) if a[1] <= at + 1e-9 => Some(a),
            _ => return false,
        };
        let fade_out = match (self.fade_out, next.fade_out) {
            (None, None) => None,
            (Some(a), Some(b)) if same(a, b) => Some(a),
            (None, Some(b)) if b[0] >= at - 1e-9 => Some(b),
            _ => return false,
        };
        (self.end, self.fade_in, self.fade_out) = (next.end, fade_in, fade_out);
        true
    }
}
#[derive(Clone, Debug)]
struct History {
    kind: &'static str,
    /// The song to put back. `None`: a step of settings alone.
    state: Option<Saved>,
    size: usize,
    /// When [`State::remember`] made it (0: an undo or redo's own).
    serial: u64,
    /// The settings it changed, which the host puts back.
    setting: Option<Box<settings::Step>>,
}
impl History {
    fn new(kind: &'static str, state: Option<Saved>) -> Self {
        Self {
            kind,
            size: state.as_ref().map_or(0, Saved::size),
            state,
            serial: 0,
            setting: None,
        }
    }
}
/// How a recording's music begins.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cue {
    /// A first MIDI take waits for the player's first note (it is beat 0).
    FirstNote,
    /// Counted in: the take keeps nothing before song beat `at` (the count
    /// counts while the transport is short of it), `beats` beats of it (an
    /// audio target's floor included).
    CountIn { at: f64, beats: f64 },
    /// It records from where the transport is.
    Now,
}
/// Where the transport was before the song's shape changed
/// ([`Worker::leave_place`]).
struct Place {
    beat: f64,
    tape: bool,
}
/// A recording in progress: everything that lives exactly as long as it
/// does. It lives inside [`Transport::Recording`] or
/// [`Transport::Overdubbing`], so leaving the recording drops all of it at
/// once (the one reset list).
#[derive(Clone, Debug)]
struct Pass {
    /// The first history step this recording could make.
    mark: u64,
    wheels: Vec<WheelPoint>,
    /// Knob movement this pass has taken and no part holds yet.
    moves: Vec<movement::Captured>,
    /// Set once this recording wrote movement into a part.
    moves_before: Option<movement::Before>,
    /// Undo ends this recording: its notes and movement come off as one step.
    undone: bool,
    /// Controls whose movement no part has taken so far.
    left: Vec<movement::Left>,
    cue: Cue,
    /// The audio take this recording writes, once the host started it.
    audio: Option<RecAudio>,
    /// Each track's take group in this recording (0: none yet).
    runs: Vec<Run>,
    /// The note id that names this recording's merged MIDI layer (MIDI
    /// cycle passes merge into it); 0 before its first pass.
    merge: f64,
    /// A pass of this recording has been kept as its own undo step.
    stepped: bool,
    /// An earlier pass of this recording kept notes or audio.
    noted: bool,
    /// This recording has run through the cycle's wrap.
    cycled: bool,
    /// The cycle (loop repeat) the current pass is in.
    cycle: f64,
    /// Where the current pass began (a real song beat).
    start: f64,
    /// The notes this pass took on its downbeat that were struck just before
    /// it, as the pass before would have them: it gets them back when this
    /// one is dropped as a sliver.
    early: Vec<LoopNote>,
    /// The bar length when the recording began: a recorded MIDI part
    /// starts at the bar where recording started.
    bar: f64,
    /// A first take over drums that were playing: they play on into it.
    lead: Option<Lead>,
    /// What the bass under the chords has played.
    bass: bass::Take,
}
impl Pass {
    fn new(tracks: usize, cue: Cue, bar: f64) -> Self {
        Self {
            mark: 0,
            cue,
            wheels: vec![],
            moves: vec![],
            moves_before: None,
            undone: false,
            left: vec![],
            audio: None,
            runs: vec![Run::default(); tracks],
            merge: 0.0,
            stepped: false,
            noted: false,
            cycled: false,
            cycle: 0.0,
            start: 0.0,
            early: vec![],
            bar,
            lead: None,
            bass: bass::Take::default(),
        }
    }
}
/// What the transport is doing: the looper's one phase.
/// Every other reading (`recording()`, `counting()`, the published
/// [`Phase`], the host's input) derives from it. [`State::enter`] is its
/// only writer.
#[derive(Clone, Debug)]
enum Transport {
    Empty,
    Paused,
    Playing,
    /// The first take: it makes the song.
    Recording(Pass),
    /// A later take over the song (a loop pass, or tape when looping is off).
    Overdubbing(Pass),
}
impl Transport {
    fn mode(&self) -> Mode {
        match self {
            Self::Empty => Mode::Empty,
            Self::Paused => Mode::Paused,
            Self::Playing => Mode::Playing,
            Self::Recording(_) => Mode::Recording,
            Self::Overdubbing(_) => Mode::Overdubbing,
        }
    }
    fn pass(&self) -> Option<&Pass> {
        match self {
            Self::Recording(p) | Self::Overdubbing(p) => Some(p),
            _ => None,
        }
    }
    fn pass_mut(&mut self) -> Option<&mut Pass> {
        match self {
            Self::Recording(p) | Self::Overdubbing(p) => Some(p),
            _ => None,
        }
    }
}
/// The note scheduler's cursors and sounding-key counts (rust-recording
/// #6): which keys the host sounds, what is queued ahead and how far.
/// `rewind` and `sync_held` are the only writers of `held` and `queued`.
struct Schedule {
    held: Rc<RefCell<Ordered<HeldKey>>>,
    // Conservative host leases include note-ons yielded by a suspended resync.
    // Scheduled offs may be cancelled, so only immediate successful offs retire a lease.
    host_notes: Ordered<()>,
    /// Future note events already given to the host, with the count each
    /// key had before (undone by `rewind`).
    queued: Vec<Pending>,
    /// The track place identities ([`State::ids`]) the keys of `held` and
    /// `host_notes` name (a key is `place * 128 + midi`): when tracks move,
    /// [`Worker::follow_places`] moves the keys with them.
    places: Vec<u64>,
    /// How far (in transport beats) notes have been given to the host.
    ahead: f64,
    click_next: f64,
    click_last: f64,
    clip_until: f64,
    /// The latest audio-clock time of a drum hit given to the host.
    hit_last: f64,
    /// Drum hits given to the host and not withdrawn, as (identity, when)
    /// ([`drum_machine::Hit::id`]), for the last second: a restart never
    /// gives one twice, and two hits at one moment are both given.
    given: Vec<(HitId, f64)>,
}
impl Default for Schedule {
    fn default() -> Self {
        Self {
            held: Rc::new(RefCell::new(Ordered::default())),
            host_notes: Ordered::default(),
            queued: vec![],
            places: vec![],
            ahead: 0.0,
            click_next: 0.0,
            click_last: f64::NEG_INFINITY,
            clip_until: f64::NEG_INFINITY,
            hit_last: f64::NEG_INFINITY,
            given: vec![],
        }
    }
}
struct State {
    /// The song's time signature; `None`: 4/4 (the host's bar).
    meter: Option<TimeSignature>,
    config: Config,
    /// Only a synchronized launch has a countdown. Keep the resume point
    /// separate from the projected beat until the first sound is due.
    launch: Option<Launch>,
    /// Temporary rate trim applied to transport only, never to the song BPM.
    rate_trim: f64,
    // Native live playback keeps the schedule and envelopes running under
    // a silent strip. Other hosts and static renders omit silent parts.
    live_mixer: bool,
    layers: Vec<Layer>,
    draft: Vec<LoopNote>,
    input: Ordered<Input>,
    sched: Schedule,
    wheel_layers: Vec<usize>,
    move_layers: Vec<usize>,
    next_serial: u64,
    events: Vec<Event>,
    length: f64,
    /// The song's end was set by hand ([`Document::end_set`]): by
    /// `set_length`, or a cycle end dragged past the song's end. Cleared
    /// with the song (length 0).
    end_set: bool,
    /// The record target. With `with_audio` it is kept valid by its writers
    /// (`record_targets`, `arm`, `fix_targets`): `with_audio` names an audio
    /// track other than a MIDI `armed`, on an audio host, or nothing.
    armed: usize,
    /// The tracks the song was given (`Config::variable_tracks`): what
    /// [`State::tracks_in_use`] starts from.
    in_use: usize,
    muted: Vec<bool>,
    soloed: Vec<bool>,
    quant: Vec<f64>,
    /// How far each track's quantize moves a note, 0–1.
    strength: Vec<f64>,
    /// The gesture of the newest undo step, while it is a strength change's.
    strength_gesture: Option<u64>,
    /// And an audio part's volume or fade change's.
    shape_gesture: Option<u64>,
    inst: Vec<Option<InstrumentId>>,
    /// Each track's own name (`None`: "Track N"), [`loop_format::track_name`].
    names: Vec<Option<String>>,
    /// The strips' racks (`tracks` as long as the host's count).
    racks: loop_format::SongRacks,
    /// The gesture of the newest undo step, while it is a rack edit's.
    rack_gesture: Option<u64>,
    /// Each track place's identity ([`Publication::track_ids`]): it moves
    /// with its track when a track before it is removed; every place the
    /// song stops using takes a new one ([`State::use_tracks`]), so no
    /// identity ever names two tracks.
    ids: Vec<u64>,
    next_track_id: u64,
    kinds: Vec<TrackKind>,
    sound: Option<loop_format::SongSound>,
    clips: Vec<ClipEvent>,
    /// An audio track recording alongside the armed MIDI track (a
    /// two-target pass: singing while playing).
    with_audio: Option<usize>,
    /// Record only between these song beats while overdubbing (a setting:
    /// it applies to every overdub until changed).
    punch: Option<[f64; 2]>,
    next_group: f64,
    /// The next part key (`Layer::key`); 0 names no part.
    next_key: u64,
    next_id: f64,
    undos: Vec<History>,
    redos: Vec<History>,
    /// What the last Undo or Redo of a setting left for the host to apply.
    to_apply: Vec<(Option<usize>, Setting)>,
    batch: Batch,
    transport: Transport,
    beat: f64,
    last_time: f64,
    /// The renderer time the last running [`Query::Position`] read was for.
    position_time: f64,
    timer: Option<u32>,
    last_published: f64,
    looping: bool,
    cycle: Option<Cycle>,
    notes_revision: u64,
    regions_revision: u64,
    regions_bar: f64,
    regions_cache: Option<Vec<Region>>,
    disposed: bool,
    /// The song's drum machine: part of the document and its history.
    drums: Option<Box<DrumMachine>>,
    /// Pattern mode while playing: a pattern waiting for its bar line,
    /// where the selected one took over, or neither (changed only by
    /// [`DrumSwitch::step`]).
    drum_switch: DrumSwitch,
    /// The player holds Fill.
    drum_fill: bool,
    /// The gesture of the newest undo step, while it is a drum edit's.
    drum_gesture: Option<u64>,
    /// Pad hits just recorded, as (voice, pattern, step, transport beat):
    /// the player's pad already sounded them, so this pass does not play
    /// them again.
    drum_played: Vec<(usize, u16, u8, f64)>,
    /// Said with the next publication that says nothing itself.
    unsaid: Option<&'static str>,
}
#[derive(Clone, Copy)]
struct Launch {
    when: f64,
    resume: f64,
    queued: bool,
}

impl State {
    fn new(config: Config) -> Self {
        let tracks = config.tracks;
        Self {
            config,
            live_mixer: false,
            launch: None,
            rate_trim: 0.0,
            layers: vec![],
            draft: vec![],
            input: Ordered::default(),
            sched: Schedule::default(),
            wheel_layers: vec![],
            move_layers: vec![],
            next_serial: 1,
            events: vec![],
            length: 0.0,
            meter: None,
            end_set: false,
            armed: 0,
            in_use: if config.variable_tracks { 1 } else { tracks },
            muted: vec![false; tracks],
            soloed: vec![false; tracks],
            quant: vec![0.0; tracks],
            strength: vec![1.0; tracks],
            strength_gesture: None,
            shape_gesture: None,
            inst: vec![None; tracks],
            names: vec![None; tracks],
            racks: loop_format::SongRacks {
                tracks: vec![None; tracks],
                ..Default::default()
            },
            rack_gesture: None,
            ids: (1..=tracks as u64).collect(),
            next_track_id: tracks as u64 + 1,
            kinds: vec![TrackKind::Midi; tracks],
            sound: None,
            clips: vec![],
            with_audio: None,
            punch: None,
            next_group: 1.0,
            next_key: 1,
            next_id: 1.0,
            undos: vec![],
            redos: vec![],
            to_apply: vec![],
            batch: Batch::Closed,
            transport: Transport::Empty,
            beat: 0.0,
            last_time: 0.0,
            position_time: 0.0,
            timer: None,
            last_published: -1.0,
            looping: config.looping,
            cycle: None,
            notes_revision: 0,
            regions_revision: 0,
            regions_bar: 0.0,
            regions_cache: None,
            disposed: false,
            drums: None,
            drum_switch: DrumSwitch::Saved,
            drum_fill: false,
            drum_gesture: None,
            drum_played: vec![],
            unsaid: None,
        }
    }
    /// The song has music: layers, or a drum machine.
    fn has_content(&self) -> bool {
        !self.layers.is_empty() || self.drums.is_some()
    }
    /// Something was recorded, drawn or placed: a part, or a drum step in any
    /// pattern. Drums without one (a kit picked, every step taken out) are
    /// still the song's, but they give it no length: it is as an empty song.
    fn has_music(&self) -> bool {
        !self.layers.is_empty() || self.drums.as_ref().is_some_and(|d| !d.is_blank())
    }
    /// Play has something to play ([`playable`]).
    fn playable(&self) -> bool {
        playable(&self.layers, self.drums.as_deref())
    }
    /// The player set the song's end or drew a cycle on the ruler.
    fn has_ruler_range(&self) -> bool {
        self.end_set || self.cycle.is_some()
    }
    /// Record follows the displayed cycle when Repeat is on, including a
    /// drum pattern's own length. With Repeat off, a first take can grow
    /// over the pattern unless the song already has an end of its own.
    fn defines_length(&self) -> bool {
        (self.looping && self.loop_len() > 0.0)
            || self.has_ruler_range()
            || !self.layers.is_empty()
            || self
                .drums
                .as_ref()
                .is_some_and(|d| d.mode == drum_machine::Mode::Song)
    }
    /// Transport beat `t` as the drums play it: (song beat, the transport
    /// beat its loop pass began, that pass's number), as `consume` maps
    /// the song's events.
    fn drum_frame(&self, t: f64) -> (f64, f64, f64) {
        let len = self.loop_len();
        if self.length == 0.0 || len <= 0.0 {
            return (t, 0.0, 0.0);
        }
        let k = (t / len).floor();
        (self.loop_lo() + t - k * len, k * len, k)
    }
    /// How the drums play the loop pass that began at transport beat
    /// `base` (its number `cycle`).
    fn drum_playback(&self, bar: f64, base: f64, cycle: f64) -> Playback {
        let mut play = Playback::new(bar);
        play.fill = self.drum_fill;
        let len = self.loop_len();
        let looped = self.length != 0.0 && self.looping && len > 0.0;
        if looped {
            let lo = self.loop_lo();
            play.repeat = Some(drum_machine::Repeat {
                lo,
                hi: lo + len,
                cycle: cycle.max(0.0) as u64,
            });
        }
        {
            let switch = self.drum_switch;
            let mapped = self.length != 0.0 && len > 0.0;
            let lo = self.loop_lo();
            switch.apply(&mut play, |t| if mapped { lo + t - base } else { t });
        }
        play
    }
    /// A drum edit's undo step: one per gesture.
    /// A rack edit's undo step: edits sharing `gesture` in a row (a knob's
    /// drag) are one step.
    fn remember_rack(&mut self, gesture: Option<u64>) {
        let joins = gesture.is_some()
            && gesture == self.rack_gesture
            && self.redos.is_empty()
            && self.undos.last().is_some_and(|h| h.kind == "rack");
        if !joins {
            self.remember("rack", None);
        }
        self.rack_gesture = gesture;
    }
    fn remember_drum(&mut self, gesture: Option<u64>) {
        let joins = gesture.is_some()
            && gesture == self.drum_gesture
            && self.redos.is_empty()
            && self.undos.last().is_some_and(|h| h.kind == "drums");
        if !joins {
            self.remember("drums", None);
        }
        self.drum_gesture = gesture;
    }
    fn track(&self, t: f64) -> Option<usize> {
        (t.is_finite() && t.fract() == 0.0 && t >= 0.0 && t < self.config.tracks as f64)
            .then_some(t as usize)
    }
    fn loop_lo(&self) -> f64 {
        if self.looping {
            self.cycle.map(|c| c.start).unwrap_or(0.0)
        } else {
            0.0
        }
    }
    fn loop_len(&self) -> f64 {
        if self.looping {
            self.cycle.map(|c| c.end - c.start).unwrap_or(self.length)
        } else {
            self.length
        }
    }
    fn phase(&self, b: f64) -> f64 {
        let l = self.loop_len();
        if l != 0.0 {
            (b % l + l) % l
        } else {
            b
        }
    }
    fn real(&self, b: f64) -> f64 {
        if self.length == 0.0 || !self.looping {
            b
        } else {
            self.loop_lo() + self.phase(b)
        }
    }
    fn in_cycle(&self, b: f64) -> f64 {
        if !self.looping {
            return b;
        }
        let lo = self.loop_lo();
        if b >= lo && b < lo + self.loop_len() {
            b - lo
        } else {
            0.0
        }
    }
    fn mode(&self) -> Mode {
        self.transport.mode()
    }
    fn pass(&self) -> Option<&Pass> {
        self.transport.pass()
    }
    /// The one writer of the transport phase. Leaving a recording drops its
    /// [`Pass`] (every per-recording field at once) and the notes it was
    /// still holding; the transitions themselves are the looper's commands.
    fn enter(&mut self, to: Transport) {
        if self.transport.pass().is_some() && to.pass().is_none() {
            self.draft.clear();
            self.input.clear();
        }
        if !matches!(to, Transport::Playing) {
            self.launch = None;
            self.rate_trim = 0.0;
        }
        let mark = self.transport.pass().map_or(self.next_serial, |p| p.mark);
        self.transport = to;
        if let Some(pass) = self.transport.pass_mut() {
            pass.mark = mark;
        }
    }
    /// Stopped: Paused, or Empty without music.
    /// The transport's beats moved by `by` while the music plays on: the
    /// drums' switch and the pad hits just recorded move with them.
    fn rebase_drums(&mut self, by: f64) {
        self.drum_switch.step(SwitchEvent::Rebase(by));
        for (.., b) in &mut self.drum_played {
            *b += by;
        }
    }
    fn enter_stopped(&mut self) {
        // Stopped, the selected pattern is the one that plays.
        self.drum_switch.step(SwitchEvent::Settle);
        self.enter(if !self.has_content() {
            Transport::Empty
        } else {
            Transport::Paused
        });
    }
    /// Playing, or Empty without music.
    fn enter_playing(&mut self) {
        self.enter(if !self.has_content() {
            Transport::Empty
        } else {
            Transport::Playing
        });
    }
    /// An edit that adds music to an empty, stopped looper leaves it Paused.
    fn enter_paused_if_empty(&mut self) {
        if matches!(self.transport, Transport::Empty) {
            self.enter(Transport::Paused);
            self.beat = 0.0;
        }
    }
    /// The phase as the hosts read it (published with every state).
    fn published_phase(&self) -> Phase {
        match &self.transport {
            Transport::Empty => Phase::Empty,
            Transport::Paused => Phase::Paused,
            Transport::Playing => Phase::Playing,
            Transport::Recording(p) if p.cue == Cue::FirstNote => Phase::Waiting,
            Transport::Recording(_) | Transport::Overdubbing(_) if self.counting() => {
                Phase::CountIn
            }
            Transport::Recording(_) => Phase::Recording,
            Transport::Overdubbing(_) => Phase::Overdubbing,
        }
    }
    /// A first take waiting for its first note.
    fn waiting(&self) -> bool {
        self.pass().is_some_and(|p| p.cue == Cue::FirstNote)
    }
    /// The count-in's length (beats) while it counts.
    fn count_beats(&self) -> Option<f64> {
        match self.pass()?.cue {
            Cue::CountIn { beats, .. } if self.counting() => Some(beats),
            _ => None,
        }
    }
    /// The song beat a counted-in take records from.
    fn count_to(&self) -> Option<f64> {
        match self.pass()?.cue {
            Cue::CountIn { at, .. } => Some(at),
            _ => None,
        }
    }
    fn running(&self) -> bool {
        self.timer.is_some()
            && self.length > 0.0
            && matches!(self.mode(), Mode::Playing | Mode::Overdubbing)
    }
    fn linear(&self) -> bool {
        !self.looping && self.length > 0.0 && self.mode() == Mode::Overdubbing
    }
    fn span(&self, d: f64) -> f64 {
        if self.length == 0.0 || self.linear() {
            d
        } else {
            min(d, self.loop_len())
        }
    }
    fn recording(&self) -> bool {
        self.pass().is_some()
    }
    /// The track that records played notes: the armed track, unless it is
    /// an audio track.
    fn midi_target(&self) -> Option<usize> {
        (!self.kinds[self.armed].is_audio()).then_some(self.armed)
    }
    /// The track that records audio input: the armed audio track, or the
    /// audio track recording alongside the armed MIDI track.
    fn audio_target(&self) -> Option<usize> {
        if self.kinds[self.armed].is_audio() {
            return Some(self.armed);
        }
        self.with_audio
    }
    /// Recording captures audio input (Config::audio hosts).
    fn records_audio(&self) -> bool {
        self.config.audio && self.audio_target().is_some()
    }
    /// The audio track recording alongside the armed MIDI track.
    fn with_audio_target(&self) -> Option<usize> {
        self.with_audio
    }
    /// Keep the record targets valid after the track kinds change (a kind
    /// change, a load, an undo): an alongside audio track is dropped once it
    /// is no longer an audio track beside a MIDI one.
    fn fix_targets(&mut self) {
        if self.armed >= self.kinds.len() {
            self.armed = 0;
        }
        self.with_audio = self.with_audio.filter(|&t| {
            self.config.audio
                && t != self.armed
                && t < self.kinds.len()
                && self.kinds[t].is_audio()
                && !self.kinds[self.armed].is_audio()
        });
    }
    /// Whether `track` records in the current targets.
    fn targets(&self, track: usize) -> bool {
        self.midi_target() == Some(track) || self.audio_target() == Some(track)
    }
    /// A take of track `track`'s run in this recording: its group and number.
    fn run_take(&mut self, track: usize) -> (f64, f64) {
        let next = self.next_group;
        let Some(pass) = self.transport.pass_mut() else {
            // Not recording: a group of its own.
            self.next_group += 1.0;
            return (next, 1.0);
        };
        let run = &mut pass.runs[track];
        if run.group == 0.0 {
            run.group = next;
            self.next_group += 1.0;
        }
        run.takes += 1.0;
        (run.group, run.takes)
    }
    /// `group` is a take group still being recorded.
    fn recording_group(&self, group: f64) -> bool {
        group != 0.0
            && self
                .pass()
                .is_some_and(|p| p.runs.iter().any(|r| r.group == group))
    }
    fn run_groups(&self) -> Vec<f64> {
        self.pass().map_or_else(Vec::new, |p| {
            p.runs
                .iter()
                .filter(|r| r.group != 0.0)
                .map(|r| r.group)
                .collect()
        })
    }
    fn clear_runs(&mut self) {
        if let Some(pass) = self.transport.pass_mut() {
            pass.runs.iter_mut().for_each(|r| *r = Run::default());
        }
    }
    /// A recording with notes in the merging policy steps once per pass
    /// (each pass, both its notes and its audio take, is one undo step).
    /// Otherwise a recording's passes are one step.
    fn steps_per_pass(&self) -> bool {
        self.merges_passes() && self.midi_target().is_some()
    }
    fn counting(&self) -> bool {
        self.count_to()
            .is_some_and(|at| self.timer.is_some() && self.beat < at)
    }
    fn cycle_of(&self) -> Cycle {
        self.cycle.unwrap_or(Cycle {
            start: 0.0,
            end: self.length,
        })
    }
    /// Something is soloed: a track, or the drums' strip.
    fn any_solo(&self) -> bool {
        // (A soloed shared channel keeps every strip playing: they feed it.
        // The mixer closes their own sound: `Looper::shared_solos`.)
        !self.racks.shared_solo()
            && (self.soloed.iter().any(|x| *x) || self.drums.as_ref().is_some_and(|d| d.strip.solo))
    }
    fn silent(&self, t: usize) -> bool {
        self.muted[t] || (self.any_solo() && !self.soloed[t])
    }
    /// The drums are silent: their strip is muted, or something else is
    /// soloed and they are not.
    fn drums_silent(&self) -> bool {
        self.drums
            .as_ref()
            .is_none_or(|d| d.strip.mute || (self.any_solo() && !d.strip.solo))
    }
    fn audible(&self, l: &Layer) -> bool {
        (self.live_mixer || !self.silent(l.track as usize))
            && (l.group.is_none() || l.active == Some(true))
    }
    fn track_info(&self) -> Vec<TrackInfo> {
        let mut info: Vec<_> = (0..self.config.tracks)
            .map(|t| TrackInfo {
                muted: self.muted[t],
                soloed: self.soloed[t],
                kind: self.kinds[t],
                name: self.names[t].clone(),
                ..TrackInfo::default()
            })
            .collect();
        for l in &self.layers {
            info[l.track as usize].layers += 1;
            info[l.track as usize].notes += l.notes.len();
        }
        info
    }
    fn layer_bounds(&self, index: usize, bar: f64) -> Cycle {
        let layer = &self.layers[index];
        let [start, end] = layer
            .span
            .unwrap_or_else(|| Self::derived_bounds(layer, self.length, bar));
        Cycle { start, end }
    }
    /// The bounds a part without a stored span had before every part kept
    /// one: its notes rounded out to whole bars, inside the song. Older
    /// songs get these as their spans when they open, so they look and
    /// sound as they did.
    fn derived_bounds(layer: &Layer, length: f64, bar: f64) -> [f64; 2] {
        let lo = layer
            .notes
            .iter()
            .fold(f64::INFINITY, |lo, n| min(lo, n.beat));
        let hi = layer
            .notes
            .iter()
            .fold(0.0, |hi, n| max(hi, n.beat + n.duration));
        let start = min(length, (lo / bar).floor() * bar);
        [
            start,
            max(start, min(length, (hi / bar - 1e-9).ceil() * bar)),
        ]
    }
    /// A stored span for a part that has none: its derived bounds, or,
    /// when those are empty (notes past the song's end), its notes' own
    /// bars.
    fn backfill_spans(&mut self, bar: f64) {
        let length = self.length;
        let own = |layer: &Layer| {
            let span = Self::derived_bounds(layer, length, bar);
            if loop_format::valid_span(span) {
                span
            } else {
                Self::derived_bounds(layer, MAX_BEATS, bar)
            }
        };
        // A take group's takes share one part envelope: the union of theirs,
        // as its region was drawn.
        let mut spans: Vec<Option<[f64; 2]>> = self
            .layers
            .iter()
            .map(|l| (l.span.is_none() && !l.notes.is_empty()).then(|| own(l)))
            .collect();
        for i in 0..self.layers.len() {
            let Some(group) = self.layers[i].group.filter(|g| *g != 0.0) else {
                continue;
            };
            if spans[i].is_none() {
                continue;
            }
            let union = (0..self.layers.len())
                .filter(|&j| self.layers[j].group == Some(group))
                .filter_map(|j| spans[j].or(self.layers[j].span))
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], [c, d]| {
                    [min(a, c), max(b, d)]
                });
            spans[i] = Some(union);
        }
        for (layer, span) in self.layers.iter_mut().zip(spans) {
            if let Some(span) = span.filter(|s| loop_format::valid_span(*s)) {
                layer.set_span(Some(span));
            }
        }
    }
    /// A recorded MIDI part's span: from the bar where
    /// recording started to its last note's release rounded up to the next
    /// beat (at least a beat long), so the empty tail before the stop is
    /// clipped away. A pass that ran to the cycle's wrap (`cycle`: the
    /// cycle's end) keeps the cycle's whole span, so a loop stays its full
    /// length.
    /// Every note it took is inside.
    fn recorded_span(&self, notes: &[LoopNote], cycle: Option<f64>) -> Option<[f64; 2]> {
        let (bar, start) = self.pass().map_or((4.0, 0.0), |p| (p.bar, p.start));
        let mut from = max(0.0, start);
        if let Some([punch_in, _]) = self.punch_window() {
            from = max(from, punch_in);
        }
        let start = match cycle {
            Some(_) => self.loop_lo(),
            None => (from / bar + 1e-9).floor() * bar,
        };
        let release = notes
            .iter()
            .fold(f64::NEG_INFINITY, |end, n| max(end, n.beat + n.duration));
        // A knob turned after the last note is part of the take.
        let release = if notes.is_empty() {
            release
        } else {
            max(release, self.moves_reach())
        };
        let to = match cycle {
            Some(end) => min(MAX_BEATS, end),
            None => max(start + 1.0, (release - 1e-9).ceil()),
        };
        let mut span = [start, to];
        for n in notes {
            span[0] = min(span[0], n.beat);
            span[1] = max(span[1], n.beat + n.duration);
        }
        span = [max(0.0, span[0]), min(MAX_BEATS, span[1])];
        loop_format::valid_span(span).then_some(span)
    }
    /// Turn the live loop of a part (`members`: its takes, sharing one
    /// span) into parts of their own, one per repeat, each a copy of what
    /// that repeat sounds: a repeat's take group is a new group. Returns
    /// each instance's members and window, in order (the part itself
    /// first). A note part's repeat that sounds nothing is left out.
    fn materialize(&mut self, members: &[usize]) -> Vec<(Vec<usize>, [f64; 2])> {
        let Some(&lead) = members.first() else {
            return vec![];
        };
        let windows: Vec<_> = loop_format::instances(&self.layers[lead]).collect();
        let mut out = vec![(members.to_vec(), windows[0].1)];
        let mut copies: Vec<Vec<Layer>> = vec![];
        for (k, &(offset, window)) in windows.iter().enumerate().skip(1) {
            let group = self.layers[lead].group.map(|_| {
                let g = self.next_group;
                self.next_group += 1.0;
                g
            });
            let mut made = vec![];
            for &i in members {
                let source = &self.layers[i];
                let mut none = usize::MAX;
                let mut notes: Vec<LoopNote> = loop_format::sounding_notes(source, &mut none)
                    .filter(|(r, _)| *r == k)
                    .map(|(_, n)| n)
                    .collect();
                if source.audio.is_none() && notes.is_empty() {
                    continue;
                }
                for n in &mut notes {
                    n.id = self.next_id;
                    self.next_id += 1.0;
                }
                made.push(Layer {
                    track: source.track,
                    wheels: source.shifted_wheels(offset, false),
                    moves: source.shifted_moves(offset, false),
                    notes,
                    group,
                    take: group.and(source.take),
                    active: group.and(source.active),
                    span: Some(window),
                    audio: source.audio.clone().map(|mut a| {
                        a.at += offset;
                        a
                    }),
                    ..Layer::default()
                });
            }
            copies.push(made);
        }
        for &i in members {
            self.layers[i].set_loop_end(None);
        }
        let mut at = members.iter().max().copied().unwrap() + 1;
        for (made, &(_, window)) in copies.into_iter().zip(windows.iter().skip(1)) {
            let indexes: Vec<usize> = (at..at + made.len()).collect();
            for (j, layer) in made.into_iter().enumerate() {
                self.layers.insert(at + j, layer);
            }
            at += indexes.len();
            if !indexes.is_empty() {
                out.push((indexes, window));
            }
        }
        out
    }
    /// Give every part without one its key.
    fn adopt_keys(&mut self) {
        for layer in &mut self.layers {
            if layer.key == 0 {
                layer.key = self.next_key;
                self.next_key += 1;
            }
        }
    }
    /// Grow a part's span to hold one of its notes. A live loop keeps its
    /// end only while a repeat still follows the grown part.
    fn include_note_in_span(layer: &mut Layer, index: usize) {
        if let Some(span) = layer.span {
            let note = &layer.notes[index];
            if note.beat < 0.0 {
                return;
            }
            layer.set_span(Some([
                min(span[0], note.beat),
                min(MAX_BEATS, max(span[1], note.beat + note.duration)),
            ]));
        }
    }
    fn region_bounds(&self, index: usize, bar: f64) -> Cycle {
        let group = self.layers[index].group.filter(|g| *g != 0.0);
        let mut bounds = self.layer_bounds(index, bar);
        if let Some(group) = group {
            for (i, layer) in self.layers.iter().enumerate() {
                if layer.group == Some(group) {
                    let other = self.layer_bounds(i, bar);
                    bounds.start = min(bounds.start, other.start);
                    bounds.end = max(bounds.end, other.end);
                }
            }
        }
        bounds
    }
    fn region_move_limits(&self, index: usize, bounds: Cycle) -> [f64; 2] {
        self.region_metrics(index, bounds).0
    }
    /// The part's members (its take group, or itself).
    fn group_members(&self, index: usize) -> Vec<usize> {
        match self.layers[index].group.filter(|g| *g != 0.0) {
            Some(group) => (0..self.layers.len())
                .filter(|&i| self.layers[i].group == Some(group))
                .collect(),
            None => vec![index],
        }
    }
    /// Where a part's last repeat ends (its loop end), else its end.
    fn extent(&self, index: usize, bounds: Cycle) -> f64 {
        self.group_members(index)
            .into_iter()
            .filter_map(|i| self.layers[i].loop_end)
            .fold(bounds.end, max)
    }
    /// Keep the part and its repeats in the song. Notes before the left
    /// trim travel with the source and do not reserve space on the ruler.
    /// Reach: the furthest beat it sounds. Count: the notes each repeat
    /// adds (for the repeat limit).
    fn region_metrics(&self, index: usize, bounds: Cycle) -> ([f64; 2], f64, usize) {
        let group = self.layers[index].group.filter(|g| *g != 0.0);
        let extent = self.extent(index, bounds);
        let mut limits = [-bounds.start, max(0.0, MAX_BEATS - extent)];
        let mut reach = extent;
        let mut count = 0;
        let mut include = |layer: &Layer| {
            for note in &layer.notes {
                if layer.before_trim(note) {
                    let first = note.beat.min(note.raw.unwrap_or(note.beat));
                    limits[0] = max(limits[0], -MAX_BEATS - first);
                } else if layer.trimmed != Some(true) {
                    limits[0] = max(limits[0], -note.beat);
                }
                limits[1] = min(limits[1], max(0.0, MAX_BEATS - 0.02 - note.beat));
                if loop_format::sounds(layer, note) {
                    reach = max(reach, note.beat + note.duration);
                }
                count += usize::from(loop_format::repeats_note(layer, note));
            }
        };
        if let Some(group) = group {
            for layer in &self.layers {
                if layer.group == Some(group) {
                    include(layer);
                }
            }
        } else {
            include(&self.layers[index]);
        }
        (limits, reach, count)
    }
    fn invalidate(&mut self) {
        self.notes_revision += 1;
        self.regions_revision += 1;
        self.regions_cache = None;
    }
    fn save(&self) -> Saved {
        Saved {
            layers: self.layers.clone(),
            length: self.length,
            end_set: self.end_set,
            quant: self.quant.clone(),
            strength: self.strength.clone(),
            cycle: self.cycle,
            meter: self.meter,
            kinds: self.kinds.clone(),
            drums: self.drums.clone(),
            tracks: self.tracks_in_use(),
            strips: self.strips(),
            names: self.names.clone(),
            racks: self.racks.clone(),
            ids: self.ids.clone(),
            shifted: None,
            recall_voice: None,
            armed: self.armed,
            with_audio: self.with_audio,
            unfitted: self.recording() || matches!(self.drum_switch, DrumSwitch::Queued { .. }),
        }
    }
    /// Every track's [`Strip`] (only tracks in use have one to keep).
    fn strips(&self) -> Vec<Strip> {
        if !self.config.variable_tracks {
            return Vec::new();
        }
        (0..self.tracks_in_use())
            .map(|t| Strip {
                muted: self.muted[t],
                soloed: self.soloed[t],
                inst: self.inst[t].clone(),
                sound: self
                    .sound
                    .as_ref()
                    .and_then(|s| s.tracks.get(t).cloned())
                    .unwrap_or_default(),
            })
            .collect()
    }
    /// How many tracks the song uses: every track without
    /// `Config::variable_tracks`; otherwise the count the song was given,
    /// and never fewer than its parts, audio tracks, sound fields and record
    /// targets reach.
    fn tracks_in_use(&self) -> usize {
        if !self.config.variable_tracks {
            return self.config.tracks;
        }
        let used = loop_format::used_tracks(&self.kinds, &self.layers, self.sound.as_ref());
        let targets = (self.armed + 1).max(self.with_audio.map_or(0, |t| t + 1));
        self.in_use
            .max(used)
            .max(targets)
            .clamp(1, self.config.tracks)
    }
    /// A track a part, a kind, a sound or a record target reached is in use
    /// from now on, until it is removed: in the history too, so undoing a
    /// step from before it never takes it away (arming is not a step).
    fn keep_tracks_in_use(&mut self) {
        let n = self.tracks_in_use();
        self.reach(n);
    }
    /// The song uses at least `n` tracks from now on (and in its history,
    /// as [`State::keep_tracks_in_use`]): a mute, solo or quantize chosen
    /// for a track past the song's count puts that track in use, so the
    /// setting is never kept on a track the song does not save.
    fn reach(&mut self, n: usize) {
        let n = n.min(self.config.tracks);
        if self.config.variable_tracks && n > self.in_use {
            self.in_use = n;
            let steps = self.undos.iter_mut().chain(self.redos.iter_mut());
            for state in steps.filter_map(|h| h.state.as_mut()) {
                state.tracks = state.tracks.max(n);
            }
        }
    }
    /// `sound` keeps no player controls on a track the song does not use
    /// (with `sound`'s fields: an attitude or environment puts a track in
    /// use, its controls do not). A host gives every track its instrument's
    /// controls, used or not: they are no edit, and the song stores none.
    fn trim_controls(&self, sound: &mut loop_format::SongSound) {
        if !self.config.variable_tracks {
            return;
        }
        let reach = loop_format::used_tracks(&self.kinds, &self.layers, Some(sound))
            .max(self.tracks_in_use())
            .min(sound.tracks.len());
        for t in &mut sound.tracks[reach..] {
            t.controls = None;
        }
    }
    /// Track `t` back to an empty track's settings: MIDI, unmuted, unsoloed,
    /// unquantized, no instrument or sound fields of its own.
    fn reset_track(&mut self, t: usize) {
        self.muted[t] = false;
        self.soloed[t] = false;
        self.quant[t] = 0.0;
        self.strength[t] = 1.0;
        self.inst[t] = None;
        self.names[t] = None;
        self.racks.volume.remove(&loop_format::RackStrip::Track(t).volume_key());
        self.racks.clear_sends(t);
        self.racks.clear_lanes(loop_format::RackStrip::Track(t));
        if let Some(rack) = self.racks.tracks.get_mut(t) {
            *rack = None;
        }
        self.kinds[t] = TrackKind::Midi;
        if let Some(sound) = &mut self.sound {
            if let Some(track) = sound.tracks.get_mut(t) {
                *track = loop_format::TrackSound::default();
            }
            if sound.is_empty() {
                self.sound = None;
            }
        }
    }
    /// The song uses `n` tracks: those it used past `n` go back to empty,
    /// each with a new identity (the track that was there is gone; what a
    /// host kept for it stays with its old identity, for an undo), and the
    /// record targets stay inside it. (Tracks it did not use keep what
    /// their host gave them: their instrument.)
    fn use_tracks(&mut self, n: usize) {
        let n = n.clamp(1, self.config.tracks);
        let from = self.in_use.max(n);
        self.in_use = n;
        for t in n..from {
            self.reset_track(t);
            if let Some(id) = self.ids.get_mut(t) {
                *id = self.next_track_id;
                self.next_track_id += 1;
            }
        }
        if self.armed >= n {
            self.armed = n - 1;
        }
        self.with_audio = self.with_audio.filter(|&t| t < n);
        self.fix_targets();
    }
    fn trim(&mut self) {
        let mut kept: usize = self.undos.iter().chain(&self.redos).map(|e| e.size).sum();
        let mut recorded = self.undos.iter().filter(|h| h.state.is_some()).count();
        while self.undos.len() > 1 && (recorded > HISTORY_STEPS || kept > HISTORY_NOTES) {
            let oldest = self.undos.remove(0);
            kept -= oldest.size;
            recorded -= usize::from(oldest.state.is_some());
        }
    }
    /// The quarter-note beats between two clicks.
    fn click_unit(&self) -> f64 {
        self.meter.map_or(1.0, TimeSignature::click)
    }
    /// The next click is the first at or after `beat`.
    fn click_from(&mut self, beat: f64) {
        let unit = self.click_unit();
        self.sched.click_next = ((beat - 1e-9) / unit).ceil() * unit;
    }
    fn remember(&mut self, kind: &'static str, before: Option<Saved>) {
        // Any other step ends a drum gesture's (and a rack gesture's).
        self.strength_gesture = None;
        self.shape_gesture = None;
        self.drum_gesture = None;
        self.rack_gesture = None;
        let joins = self.joins_batch();
        if joins && self.undos.last().is_some_and(|h| h.state.is_some()) {
            return;
        }
        let saved = before.unwrap_or_else(|| self.save());
        let mut step = History::new(kind, Some(saved));
        if joins {
            // The batch began with a setting: one step holds both.
            step.setting = self.undos.pop().and_then(|h| h.setting);
        }
        self.push_step(step);
        self.trim();
    }
    /// Another song is here: nothing done before it can be undone.
    fn forget_history(&mut self) {
        self.undos.clear();
        self.redos.clear();
        self.to_apply.clear();
        self.unsaid = None;
    }
    /// Nothing is left for [`Worker::clear`] to take out.
    fn is_clear(&self) -> bool {
        !self.has_content()
            && self.length == 0.0
            && self.cycle.is_none()
            && (!self.config.variable_tracks || self.tracks_in_use() == 1)
            && !self.muted.iter().chain(&self.soloed).any(|&on| on)
            && self.quant.iter().all(|&q| q == 0.0)
            && self.meter.is_none()
            && loop_format::full_strength(&self.strength)
            && self.names.iter().all(Option::is_none)
            && self.racks.is_empty()
    }
    /// Whether the step on top is this batch's own, so what changes next is
    /// more of it. The batch has its step from here on.
    fn joins_batch(&mut self) -> bool {
        match &mut self.batch {
            Batch::Open { stepped, .. } => std::mem::replace(stepped, true),
            Batch::Closed => false,
        }
    }
    /// A new step: what was undone before it cannot come back.
    fn push_step(&mut self, mut step: History) {
        self.redos.clear();
        step.serial = self.next_serial;
        self.next_serial += 1;
        self.undos.push(step);
    }
    fn step_once(&mut self, before: Option<Saved>) {
        match self.transport.pass_mut() {
            Some(pass) if pass.stepped => {}
            Some(pass) => {
                pass.stepped = true;
                self.remember("pass", before);
            }
            None => self.remember("pass", before),
        }
    }
    fn rebuild(&mut self) {
        let recording = self.run_groups();
        loop_format::tidy_except(&mut self.layers, &recording);
        self.adopt_keys();
        self.wheel_layers = self
            .layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| (!l.wheels.is_empty()).then_some(i))
            .collect();
        self.move_layers = self
            .layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| (!l.moves.is_empty()).then_some(i))
            .collect();
        self.events.clear();
        self.invalidate();
        let lo = self.loop_lo();
        let len = self.loop_len();
        // A live loop's repeats sound as the part does now, within the
        // song's note limit.
        let mut budget = loop_format::repeat_budget(&self.layers);
        for l in &self.layers {
            if !self.audible(l) {
                continue;
            }
            for (_, n) in loop_format::sounding_notes(l, &mut budget) {
                let v = n.beat - lo;
                if v < 0.0 || v >= len {
                    continue;
                }
                let track = l.track as usize;
                let key = track as f64 * 128.0 + n.midi;
                self.events.push(Event {
                    beat: v,
                    on: true,
                    midi: n.midi,
                    velocity: n.velocity,
                    track,
                    key,
                });
                let end = v + min(n.duration, len);
                self.events.push(Event {
                    beat: if end > len { end - len } else { end },
                    on: false,
                    midi: n.midi,
                    velocity: 0.0,
                    track,
                    key,
                });
            }
        }
        self.events.sort_by(|a, b| {
            a.beat
                .partial_cmp(&b.beat)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.on.cmp(&b.on))
        });
        self.clips.clear();
        if self.config.audio {
            // Newer audio on a track covers what it overlaps of older audio.
            for (index, offset, sounding) in
                loop_format::audio_cover(&self.layers, |l| self.audible(l))
            {
                let l = &self.layers[index];
                let Some(audio) = &l.audio else {
                    continue;
                };
                // A repeat plays the take from the same place in the part.
                let at = audio.at + offset;
                let lead = l.span.map_or(0.0, |span| span[0] - audio.at);
                // The fades are of the whole part: in at its start, out at the
                // end of its last repeat.
                let repeats = l.span.map_or(0.0, |span| l.loop_end.unwrap_or(span[1]) - span[1]);
                let fade_in = audio.fade_in.map(|r| r.map(|b| audio.at + b - lo));
                let fade_out = audio.fade_out.map(|r| r.map(|b| audio.at + b + repeats - lo));
                for [start, end] in sounding {
                    let from = max(start, lo) - lo;
                    let to = min(end, lo + len) - lo;
                    if to - from < 1e-9 {
                        continue;
                    }
                    self.clips.push(ClipEvent {
                        beat: from,
                        end: to,
                        track: l.track as usize,
                        id: audio.id.clone(),
                        at: at - lo,
                        tempo: audio.tempo,
                        lead,
                        gain: audio.gain,
                        fade_in,
                        fade_out,
                    });
                }
            }
            self.clips.sort_by(|a, b| a.track.cmp(&b.track).then(a.beat.total_cmp(&b.beat)));
            self.clips.dedup_by(|next, kept| kept.join(next));
        }
    }
    /// Put track `t`'s notes where its quantize now says; whether it had any.
    fn requantize(&mut self, t: usize) -> bool {
        let quant = self.quant_of(t);
        let (length, looping) = (self.length, self.looping);
        let mut hit = false;
        for l in &mut self.layers {
            if l.track == t as f64 {
                Self::snap_list(&mut l.notes, quant, length, looping);
                hit = true;
            }
        }
        if hit {
            self.rebuild();
        }
        hit
    }
    /// Track `t`'s quantize.
    fn quant_of(&self, t: usize) -> loop_format::Quant {
        loop_format::Quant {
            step: self.quant[t],
            strength: self.strength[t],
        }
    }
    fn snap_list(list: &mut [LoopNote], quant: impl Into<loop_format::Quant>, length: f64, looping: bool) {
        let loop_format::Quant { step: d, strength } = quant.into();
        for n in list {
            if d == 0.0 {
                if let Some(raw) = n.raw.take() {
                    n.beat = raw;
                }
                continue;
            }
            let raw = *n.raw.get_or_insert(n.beat);
            // A hidden pickup just before zero must not round into the song.
            if raw < 0.0 {
                n.beat = raw;
                continue;
            }
            let mut target = round(raw / d) * d;
            // A note before the end stays before it: where it would land on
            // the end or past it, it goes to the top of a loop, or to the
            // last line before the end.
            if !looping && raw < length && target >= length {
                target = ((length - 1e-9) / d).floor() * d;
            }
            let mut b = if strength >= 1.0 {
                target
            } else {
                raw + strength * (target - raw)
            };
            if looping && raw < length && b >= length {
                b = 0.0;
            }
            n.beat = b;
        }
    }
    /// A recorded pass becomes a part (a take of the recording group when
    /// `take`): one that ran to the cycle's wrap keeps the cycle's span to
    /// `cycle`, else it ends at its last note (see `recorded_span`).
    fn take_wheels(&mut self) -> Vec<WheelPoint> {
        let Some(pass) = self.transport.pass_mut() else { return vec![] };
        let points = std::mem::take(&mut pass.wheels);
        if points.iter().all(|p| p.bend == 8192 && p.pad_y.is_none()) { vec![] } else { points }
    }
    fn add_layer(&mut self, mut notes: Vec<LoopNote>, take: bool, cycle: Option<f64>) {
        for n in &mut notes {
            n.id = self.next_id;
            self.next_id += 1.0;
        }
        let mut l = Layer {
            track: self.armed as f64,
            wheels: self.take_wheels(),
            notes,
            ..Layer::default()
        };
        if take {
            let (group, number) = self.run_take(self.armed);
            l.group = Some(group);
            l.take = Some(number);
            l.active = Some(false);
        }
        let quant = self.quant_of(self.armed);
        if quant.step != 0.0 {
            Self::snap_list(&mut l.notes, quant, self.length, self.looping);
        }
        l.set_span(self.recorded_span(&l.notes, cycle));
        let end = cycle.unwrap_or(MAX_BEATS);
        self.lay_moves(&mut l, end);
        self.layers.push(l);
    }
    /// Whether to merge MIDI cycle passes from one recording into a layer.
    fn merges_passes(&self) -> bool {
        !self.config.midi_cycle_takes
    }
    /// This recording's merged layer, while it is still on the armed track.
    fn merged_layer(&self) -> Option<usize> {
        let merge = self.pass().map_or(0.0, |p| p.merge);
        if merge == 0.0 {
            return None;
        }
        self.layers.iter().position(|l| {
            l.track == self.armed as f64
                && l.audio.is_none()
                && l.group.is_none()
                && l.notes.iter().any(|n| n.id == merge)
        })
    }
    /// Merge a completed pass into this recording's layer (its first pass
    /// makes the layer, spanning as `add_layer` says). Every pass sounds.
    fn merge_pass(&mut self, notes: Vec<LoopNote>, cycle: Option<f64>) {
        match self.merged_layer() {
            Some(index) => {
                let mut notes = notes;
                for n in &mut notes {
                    n.id = self.next_id;
                    self.next_id += 1.0;
                }
                let quant = self.quant_of(self.armed);
                if quant.step != 0.0 {
                    Self::snap_list(&mut notes, quant, self.length, self.looping);
                }
                let wheels = self.take_wheels();
                let layer = &mut self.layers[index];
                if !wheels.is_empty() { layer.wheels = wheels; }
                for n in notes {
                    layer.notes.push(n);
                    let at = layer.notes.len() - 1;
                    Self::include_note_in_span(layer, at);
                }
                let mut layer = std::mem::take(&mut self.layers[index]);
                self.lay_moves(&mut layer, cycle.unwrap_or(MAX_BEATS));
                self.layers[index] = layer;
            }
            None => {
                self.add_layer(notes, false, cycle);
                let first = self
                    .layers
                    .last()
                    .and_then(|l| l.notes.first())
                    .map(|n| n.id);
                if let (Some(first), Some(pass)) = (first, self.transport.pass_mut()) {
                    pass.merge = first;
                }
            }
        }
    }
    /// The current audio take's pass `cycle` ending at real beat `end`
    /// becomes a layer (a take of the recording group when `take`).
    fn add_audio_layer(&mut self, end: f64, cycle: f64, take: bool) -> bool {
        let Some((rec, start)) = self
            .pass()
            .and_then(|p| p.audio.clone().map(|rec| (rec, p.start)))
        else {
            return false;
        };
        let mut start = max(0.0, start);
        let mut end = min(MAX_BEATS, end);
        // The take records throughout; a punch range keeps its part.
        if let Some([punch_in, punch_out]) = self.punch_window() {
            start = max(start, punch_in);
            end = min(end, punch_out);
        }
        if end - start < 1.0 / 64.0 {
            return false;
        }
        // The pass shows unwrapped beats of cycle `pass_cycle` at real beats.
        let at = if self.length == 0.0 || !self.looping {
            rec.beat
        } else {
            rec.beat + self.loop_lo() - cycle * self.loop_len()
        };
        let mut l = Layer {
            track: rec.track as f64,
            span: Some([start, end]),
            audio: Some(AudioClip::new(rec.id, at)),
            ..Layer::default()
        };
        if take {
            let (group, number) = self.run_take(rec.track);
            l.group = Some(group);
            l.take = Some(number);
            l.active = Some(false);
        }
        self.layers.push(l);
        true
    }
    /// The punch range in force: only while overdubbing (a first take makes
    /// the song, so it records everything).
    fn punch_window(&self) -> Option<[f64; 2]> {
        self.punch
            .filter(|_| matches!(self.transport, Transport::Overdubbing(_)))
    }
    /// The transport beat the current pass began at, going round a loop.
    fn lap_start(&self) -> Option<f64> {
        let pass = self.pass().filter(|_| self.looping && self.length != 0.0)?;
        Some(pass.cycle * self.loop_len())
    }
    /// Transport beat `at` as a beat of the current pass. What was heard a
    /// moment before the loop came round and is handled after it is at the
    /// pass's start, not at its end.
    fn beat_in_pass(&self, at: f64) -> f64 {
        self.lap_start().map_or(at, |began| {
            self.loop_lo() + (at - began).clamp(0.0, self.loop_len())
        })
    }
    /// Where a played note over the start of its pass (`began`) goes: on the
    /// downbeat when it mostly sounds after it, unless the punch range
    /// starts later. Its length there.
    fn on_downbeat(&self, from: f64, to: f64, began: f64) -> Option<f64> {
        let lo = self.loop_lo();
        let open = self
            .punch_window()
            .is_none_or(|[start, end]| lo >= start - 1e-9 && lo < end - 1e-9);
        (open && to - began > began - from)
            .then(|| max(0.02, min(to - began, self.loop_len())))
    }
    /// Keep a note played `from`..`to` (transport beats) in the pass that
    /// began at `began` ([`Self::lap_start`]). One struck before that belongs
    /// to the side it mostly sounds on: this pass, on its downbeat, or the
    /// pass before, ending at the wrap. Never both, and never longer than
    /// the pass.
    fn keep_played(&mut self, midi: f64, input: Input, to: f64, began: Option<f64>) {
        let from = input.beat;
        let note = |beat: f64, duration: f64| LoopNote {
            id: 0.0,
            beat,
            duration: max(0.02, duration),
            midi,
            velocity: input.velocity,
            raw: None,
        };
        let Some(began) = began.filter(|began| from < began - 1e-9) else {
            return self.record_note(note(self.real(from), self.span(to - from)));
        };
        let before = note(self.real(from), min(to, began) - from);
        if let Some(duration) = self.on_downbeat(from, to, began) {
            if let Some(pass) = self.transport.pass_mut() {
                pass.early.push(before);
            }
            self.record_note(note(self.loop_lo(), duration));
        } else if !self.record_note_before_pass(before.clone()) {
            self.record_note(before);
        }
    }
    /// Put `note`, played before the current pass began, in the previous
    /// pass's take. False when there is none: merged passes are one part,
    /// and a pass that kept nothing made no take.
    fn record_note_before_pass(&mut self, mut note: LoopNote) -> bool {
        let group = self.pass().map_or(0.0, |p| p.runs[self.armed].group);
        if self.merges_passes() || group == 0.0 {
            return false;
        }
        let track = self.armed as f64;
        let Some(index) = self
            .layers
            .iter()
            .rposition(|l| l.group == Some(group) && l.track == track && l.audio.is_none())
        else {
            return false;
        };
        if let Some([punch_in, punch_out]) = self.punch_window() {
            if note.beat < punch_in - 1e-9 || note.beat >= punch_out - 1e-9 {
                return true;
            }
            note.duration = min(note.duration, punch_out - note.beat);
        }
        note.id = self.next_id;
        self.next_id += 1.0;
        let quant = self.quant_of(self.armed);
        let mut notes = vec![note];
        if quant.step != 0.0 {
            Self::snap_list(&mut notes, quant, self.length, self.looping);
        }
        let layer = &mut self.layers[index];
        layer.notes.extend(notes);
        let at = layer.notes.len() - 1;
        Self::include_note_in_span(layer, at);
        self.rebuild();
        true
    }
    /// Keep a played note in the pass: with a punch range, only a note that
    /// starts inside it, ending by its out point.
    fn record_note(&mut self, mut note: LoopNote) {
        if let Some([start, end]) = self.punch_window() {
            if note.beat < start - 1e-9 || note.beat >= end - 1e-9 {
                return;
            }
            note.duration = min(note.duration, end - note.beat);
        }
        self.draft.push(note);
    }
    /// The notes held now end at transport beat `beat`, in the pass that
    /// began at `began`.
    fn close_input_at(&mut self, beat: f64, began: Option<f64>) {
        let items = std::mem::take(&mut self.input.items);
        for entry in items {
            self.keep_played(entry.key, entry.value, beat, began);
        }
    }
    /// The recording ends: in each track's run of takes the newest is active.
    fn settle(&mut self) -> bool {
        let groups = self.run_groups();
        let had = !groups.is_empty();
        self.clear_runs();
        let mut settled = false;
        for group in groups {
            let indexes: Vec<_> = self
                .layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.group == Some(group))
                .map(|(i, _)| i)
                .collect();
            for (i, &at) in indexes.iter().enumerate() {
                self.layers[at].active = Some(i + 1 == indexes.len());
            }
            settled |= !indexes.is_empty();
        }
        if had {
            loop_format::tidy(&mut self.layers, 0.0);
        }
        settled
    }
    fn snapshot(&self) -> Option<Document> {
        let tracks = self.tracks_in_use();
        self.has_content().then(|| Document {
            tracks: self.config.variable_tracks.then_some(tracks),
            version: loop_format::version_for(
                &self.kinds,
                &self.layers,
                self.sound.as_ref(),
                self.drums.as_deref(),
                // A host whose songs use every track writes the versions it
                // always wrote (the website: v1/v2 readers).
                if self.config.variable_tracks {
                    tracks
                } else {
                    crate::config::LEGACY_TRACKS
                },
            ),
            drums: self.drums.clone(),
            kinds: self.kinds.clone(),
            sound: self.sound.clone().map(Box::new),
            length: self.stored_length(),
            end_set: self.end_set && self.length > 0.0,
            cycle: self.cycle.map(|c| [c.start, c.end]),
            meter: self.meter,
            layers: self.layers.clone(),
            muted: self.muted.clone(),
            soloed: self.soloed.clone(),
            quantize: self.quant.clone(),
            strength: self.strength.clone(),
            instruments: self.inst.clone(),
            names: self.names.clone(),
            racks: (!self.racks.is_empty()).then(|| Box::new(self.racks.clone())),
        })
        .map(|mut doc| {
            if self.recording() {
                // Completed laps are silent until the live pass ends. A saved
                // copy must reopen with the latest completed lap playable.
                loop_format::tidy(&mut doc.layers, 0.0);
            }
            doc.version = loop_format::with_racks(doc.version, doc.racks.as_deref());
            if self.config.variable_tracks {
                doc.version = loop_format::with_editing(
                    doc.version,
                    &doc.quantize[..tracks.min(doc.quantize.len())],
                    &doc.strength,
                    &doc.layers,
                    doc.meter,
                    doc.drums.as_deref(),
                );
            }
            doc
        })
    }
    /// The song's length as its document stores it. A first take over
    /// drums alone holds the transport's length at 0 until the take ends
    /// (the take makes the song: `record_over_drums`); until then the song
    /// is still its drums, at their own length (as `fit_drums_now` fits
    /// them), never a length the stored format refuses. An edit during
    /// that take (the Sound panel, a drum step) saves that song.
    fn stored_length(&self) -> f64 {
        if self.length > 0.0 {
            return self.length;
        }
        let bar = self.pass().map_or(4.0, |p| p.bar);
        self.drums
            .as_ref()
            .map_or(self.length, |m| m.length_beats(bar))
    }
}
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
fn round(n: f64) -> f64 {
    (n + 0.5).floor()
}
fn finite(v: Option<f64>) -> Option<f64> {
    v.filter(|n| n.is_finite())
}

pub struct Looper {
    state: Rc<RefCell<State>>,
}
/// Absolute renderer frame at beat zero, tempo and optional cycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeClock {
    pub origin: i64,
    pub beats_per_frame: f64,
    pub offset: f64,
    pub repeat: f64,
}

impl Looper {
    /// The song's time signature, when it says one: what a host's own clicks,
    /// count-in and bass read. `None`: 4/4.
    pub fn meter(&self) -> Option<TimeSignature> {
        self.state.borrow().meter
    }
    pub fn new(mut config: Config) -> Self {
        if config.tracks == 0 {
            config.tracks = crate::config::TRACK_COUNT;
        }
        Self {
            state: Rc::new(RefCell::new(State::new(config))),
        }
    }
    /// Choose the live strip path once, before loading the song. A bounce
    /// keeps the default so an inaudible take or patch need not be available.
    pub fn with_live_mixer(self) -> Self {
        self.state.borrow_mut().live_mixer = true;
        self
    }
    /// Transient mute gates, in track order followed by drums. Keep these
    /// separate from the saved faders and the editable automation curves.
    pub fn mixer_mutes(&self) -> ([bool; crate::config::TRACK_COUNT], bool) {
        let s = self.state.borrow();
        if !s.live_mixer {
            return ([false; crate::config::TRACK_COUNT], false);
        }
        let tracks = std::array::from_fn(|i| i < s.config.tracks && s.silent(i));
        let drums = s.drums.as_ref().is_some_and(|d| d.strip.mute || (s.any_solo() && !d.strip.solo));
        (tracks, drums)
    }
    /// The speaker's position in a continuously running transport, in beats
    /// from its cycle start. Unlike the display, this can precede beat zero.
    pub fn unwrapped_beat_at(&self, seconds: f64, bpm: f64) -> Option<f64> {
        let s = self.state.borrow();
        if s.mode() != Mode::Playing || s.timer.is_none() || !seconds.is_finite() {
            return None;
        }
        let (beat, at) = s.launch.map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        Some(beat + (seconds - at) * (bpm + s.rate_trim) / 60.0)
    }
    /// Re-time an unplayed boundary when the shared tempo changes. This
    /// preserves the number of beats left rather than a wall-clock delay.
    pub fn pending_launch(&self) -> Option<f64> {
        self.state.borrow().launch.map(|l| l.when)
    }
    /// Preserve phase at the change, then alter only future progression.
    /// No transport operation, note cancellation or seek occurs here.
    pub fn trim_playback_rate(&self, now: f64, bpm: f64, error_beats: f64) {
        let mut s = self.state.borrow_mut();
        if s.mode() != Mode::Playing || s.timer.is_none() || s.launch.is_some() {
            return;
        }
        // Decay a small phase error in about two seconds. Limit correction
        // to 1% and quantize it so clock jitter cannot churn gain programs.
        let next = if error_beats.is_finite() {
            let limit = bpm * 0.01;
            ((error_beats * 3000.0).round() * 0.01).clamp(-limit, limit)
        } else {
            0.0
        };
        if next == s.rate_trim {
            return;
        }
        let elapsed = now - s.last_time;
        if (0.0..=TIMING[4]).contains(&elapsed) {
            s.beat += elapsed * (bpm + s.rate_trim) / 60.0;
            s.last_time = now;
        }
        s.rate_trim = next;
    }
    /// Anchor the song's gain curves on the same clock as the scheduled
    /// notes. Between transport changes this is constant, including wraps.
    /// A paused export holds its last gain through the tail. Live audition
    /// at rest must be playable even with a fade starting at silence.
    pub fn volume_clock(&self, rate: u32, bpm: f64, audition: bool) -> Option<VolumeClock> {
        let s = self.state.borrow();
        if s.timer.is_none() || s.waiting() {
            if s.live_mixer && audition {
                return None;
            }
            return Some(VolumeClock {
                origin: 0,
                beats_per_frame: 0.,
                offset: s.real(s.beat.max(0.)).min(s.length),
                repeat: 0.,
            });
        }
        let bpm = bpm + s.rate_trim;
        let (beat, at) = s.launch.map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        Some(VolumeClock {
            origin: ((at - beat * 60. / bpm) * f64::from(rate)).round() as i64,
            beats_per_frame: bpm / (60. * f64::from(rate)),
            offset: s.loop_lo(),
            repeat: if s.looping { s.loop_len() } else { 0. },
        })
    }
    /// The same timestamp and beat origin as a played key, even when no
    /// keys are down. Use the starting position before the first movement.
    pub fn capture_wheel(&self, seconds: f64, tempo: f64, before: u16, bend: u16, pad: Option<(u8, u8)>) {
        let mut s = self.state.borrow_mut();
        if !s.recording() || s.midi_target().is_none() || !seconds.is_finite() { return; }
        let start = s.pass().unwrap().start.max(0.);
        let (origin, time) = s.launch.map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        let at = origin + (seconds - time) * tempo / 60.;
        let mut beat = if s.waiting() || s.counting() || at < 0. { start } else { s.beat_in_pass(at) };
        if let Some([lo, hi]) = s.punch_window() {
            if beat >= hi { return; }
            beat = beat.max(lo);
        }
        let points = &mut s.transport.pass_mut().unwrap().wheels;
        if points.is_empty() {
            points.push(WheelPoint { beat: start, bend: before, pad_y: None });
        }
        if let Some((initial, _)) = pad {
            if points[0].pad_y.is_none() {
                for p in points.iter_mut() { p.pad_y = Some(initial); }
            }
        }
        let last = *points.last().unwrap();
        let pad_y = pad.map(|(_, v)| v).or(last.pad_y);
        if last.bend == bend && last.pad_y == pad_y { return; }
        let beat = beat.clamp(last.beat, MAX_BEATS);
        let point = WheelPoint {beat, bend, pad_y};
        if beat == last.beat || points.len() >= loop_format::MAX_WHEEL_POINTS {
            *points.last_mut().unwrap() = point;
        } else { points.push(point); }
    }
    /// Resolve once per control pump. Index only expressive parts and
    /// chase their state on seeks, cycle wraps and changes of active take.
    pub fn wheels_at(&self, seconds: f64, tempo: f64, tracks: &mut [Option<WheelPoint>]) {
        tracks.fill(None);
        let s = self.state.borrow();
        if s.wheel_layers.is_empty() || s.timer.is_none() || s.waiting() { return; }
        let (origin, time) = s.launch.map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        let at = origin + (seconds - time) * (tempo + s.rate_trim) / 60.;
        if at < 0. || s.launch.is_some_and(|l| seconds < l.when) { return; }
        let beat = s.real(at);
        for &i in &s.wheel_layers {
            let Some(layer) = s.layers.get(i) else { continue };
            if !s.audible(layer) { continue; }
            if let Some(point) = layer.wheel_at(beat) {
                if let Some(track) = tracks.get_mut(layer.track as usize) { *track = Some(point); }
            }
        }
    }
    /// How the position last read by [`Query::Position`] moves: the renderer
    /// time it was for and beats a second from there, so a picture can place
    /// the playhead between reads. `(0, 0)` while it rests (stopped, waiting
    /// for a first note, counting in, before a synchronized launch).
    pub fn motion(&self, tempo: f64) -> (f64, f64) {
        let s = self.state.borrow();
        let resting = s.timer.is_none()
            || s.mode() == Mode::Paused
            || (s.mode() == Mode::Empty && s.length == 0.0)
            || s.waiting()
            || s.counting()
            || s.launch.is_some();
        if resting {
            (0.0, 0.0)
        } else {
            (s.position_time, (tempo + s.rate_trim) / 60.0)
        }
    }
    /// Where the player heard a key against the running song. A read at
    /// input frequency must not create an Operation or flush audio clips.
    pub fn playing_beat_at(&self, seconds: f64, tempo: f64) -> Option<f64> {
        let s = self.state.borrow();
        if s.mode() != Mode::Playing || s.timer.is_none() {
            return None;
        }
        // A timestamp may belong just before the last tick, including on
        // the far side of a loop boundary. Wrap after applying the offset.
        if s.launch.is_some_and(|l| seconds < l.when) {
            return None;
        }
        let (beat, at) = s.launch.map_or((s.beat, s.last_time), |l| (l.resume, l.when));
        let beat = beat + (seconds - at) * (tempo + s.rate_trim) / 60.;
        Some(if s.looping && s.length > 0. {
            s.real(beat)
        } else {
            beat.max(0.).min(s.length)
        })
    }
    /// The count-in floor for audio takes ([`Config::audio_count_in`]).
    pub fn set_audio_count_in(&self, bars: f64) {
        if bars.is_finite() && bars >= 0.0 {
            self.state.borrow_mut().config.audio_count_in = bars;
        }
    }
    pub fn begin(&self, command: Command) -> Operation {
        self.begin_at(command, None)
    }
    /// Begin `command`, which happened at `moment` (renderer-clock seconds,
    /// like [`Command::Capture`]'s `at`): the notes it ends while they are
    /// held end there, as a key's would, not wherever the transport has got
    /// to by the time it is handled. `None` is now (every page command).
    pub fn begin_at(&self, command: Command, moment: Option<f64>) -> Operation {
        let cleanup = matches!(command, Command::Dispose);
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            state: self.state.clone(),
            mailbox: mailbox.clone(),
            moment: moment.filter(|m| m.is_finite()),
        };
        Operation {
            future: Box::pin(async move { worker.dispatch(command).await }),
            mailbox,
            complete: false,
            state: self.state.clone(),
            cleanup,
            late_timer: false,
        }
    }
}
/// Normalize preview and committed note changes through the same musical rules.
/// Track quantize retains reversible raw timing.
pub fn fit_note(
    note: &mut LoopNote,
    change: NoteChange,
    quant: impl Into<loop_format::Quant>,
    length: f64,
    looping: bool,
) {
    let quant = quant.into();
    if let Some(midi) = finite(change.midi) {
        note.midi = min(127.0, max(0.0, round(midi)));
    }
    if let Some(duration) = finite(change.duration) {
        note.duration = min(MAX_BEATS, max(0.02, duration));
    }
    if let Some(velocity) = finite(change.velocity) {
        note.velocity = min(1.0, max(0.0, velocity));
    }
    if let Some(beat) = finite(change.beat) {
        let beat = min(MAX_BEATS - 0.02, max(0.0, beat));
        if quant.step != 0.0 {
            note.raw = Some(beat);
            State::snap_list(std::slice::from_mut(note), quant, length, looping);
        } else {
            note.beat = beat;
            note.raw = None;
        }
    }
}

/// Canonical ruler edits, shared with pointer previews in either host.
pub fn normalized_cycle(start: f64, end: f64, bar: f64) -> Option<Cycle> {
    if !start.is_finite() || !end.is_finite() || !bar.is_finite() || bar <= 0.0 {
        return None;
    }
    let top = (MAX_BEATS / bar).floor() * bar;
    let start = max(0.0, round(start / bar) * bar);
    (start < top).then(|| Cycle {
        start,
        end: min(top, max(start + bar, round(end / bar) * bar)),
    })
}
pub fn normalized_length(beats: f64, bar: f64) -> Option<f64> {
    (beats.is_finite() && bar.is_finite() && bar > 0.0).then(|| {
        min(
            (MAX_BEATS / bar).floor() * bar,
            max(bar, round(beats / bar) * bar),
        )
    })
}

/// Arrangement moves extend the song before applying destination quantize.
/// Share both steps with previews so loop-edge wrapping uses the final length.
pub fn covered_length(length: f64, reach: f64, bar: f64) -> f64 {
    if reach > length + 1e-9 {
        min(MAX_BEATS, loop_format::bar_length(reach, bar))
    } else {
        length
    }
}
/// Project an audible onset for both the move and its preview. A
/// quantized note can straddle the trim: its played or snapped onset
/// may precede zero, but the note itself still belongs to the part.
pub fn moved_note(note: &LoopNote, delta: f64) -> Option<LoopNote> {
    let beat = note.beat + delta;
    let raw = note.raw.map(|raw| raw + delta);
    if beat >= MAX_BEATS || (beat < -1e-9 && raw.is_none_or(|r| r < -1e-9)) {
        return None;
    }
    Some(LoopNote {
        beat: beat.max(0.0),
        raw: raw.map(|r| r.clamp(0.0, MAX_BEATS - 0.02)),
        ..note.clone()
    })
}

/// A left trim hides source material. Keep its timing, even before beat
/// zero, so moving the part back and expanding the edge restores it.
fn moved_part_note(layer: &Layer, note: &LoopNote, delta: f64) -> Option<LoopNote> {
    if layer.before_trim(note) {
        return Some(LoopNote {
            beat: note.beat + delta,
            raw: note.raw.map(|r| r + delta),
            ..note.clone()
        });
    }
    moved_note(note, delta)
}
pub fn retarget_note(
    note: &mut LoopNote,
    quant: impl Into<loop_format::Quant>,
    length: f64,
    looping: bool,
) {
    let quant = quant.into();
    if quant.step != 0.0 {
        State::snap_list(std::slice::from_mut(note), quant, length, looping);
    } else {
        note.raw = None;
    }
}
/// Additional copies admitted by the stored-note cap, including inactive takes.
pub fn repeat_capacity(total: usize, members: usize) -> usize {
    if members == 0 {
        return 0;
    }
    MAX_REGION_REPEATS.min(MAX_NOTES.saturating_sub(total) / members)
}

struct Worker {
    state: Rc<RefCell<State>>,
    mailbox: Rc<RefCell<Mailbox>>,
    /// When the command being handled happened ([`Looper::begin_at`]).
    moment: Option<f64>,
}
impl Worker {
    async fn effect(&self, effect: Effect) -> Result<Reply> {
        AwaitEffect {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await
    }
    async fn unit(&self, effect: Effect) -> Result<()> {
        if let Effect::NoteOn { midi, track, .. } = &effect {
            self.state
                .borrow_mut()
                .sched
                .host_notes
                .set(*track as f64 * 128.0 + *midi, ());
        }
        let release = match &effect {
            Effect::NoteOff {
                midi,
                track,
                when: None,
            } => Some(*track as f64 * 128.0 + *midi),
            _ => None,
        };
        self.effect(effect).await?;
        if let Some(key) = release {
            self.state.borrow_mut().sched.host_notes.delete(key);
        }
        Ok(())
    }
    async fn number(&self, effect: Effect) -> Result<f64> {
        match self.effect(effect).await? {
            Reply::Number(n) => Ok(n),
            _ => Err(HostError::InvalidReply),
        }
    }
    async fn clock(&self) -> Result<f64> {
        self.number(Effect::Clock).await
    }
    async fn tempo(&self) -> Result<f64> {
        let bpm = self.number(Effect::Tempo).await?;
        Ok(bpm + self.state.borrow().rate_trim)
    }
    /// The bar in beats: the song's time signature, else the host's (4).
    async fn bar(&self) -> Result<f64> {
        if let Some(meter) = self.state.borrow().meter {
            return Ok(meter.bar());
        }
        let value = self.number(Effect::Meter).await?;
        let value = if value == 0.0 || value.is_nan() {
            4.0
        } else {
            value
        };
        Ok(min(16.0, max(1.0, round(value))))
    }
    async fn bar_length(&self, beats: f64) -> Result<f64> {
        let bar = self.bar().await?;
        Ok(loop_format::bar_length(beats, bar))
    }
    /// The length of a first take stopped at `beats` (with stop grace), and
    /// whether the grace shortened it. Grace never empties a take: it
    /// applies only when notes (or the audio take) remain before the barline.
    async fn first_length(&self, beats: f64, audio: bool) -> Result<(f64, bool)> {
        let bar = self.bar().await?;
        let whole = loop_format::bar_length(beats, bar);
        let lower = (beats / bar).floor() * bar;
        if lower < bar || lower >= whole {
            return Ok((whole, false));
        }
        let grace = loop_format::stop_grace(self.tempo().await?);
        let length = loop_format::first_take_length(beats, bar, grace);
        if length >= whole {
            return Ok((whole, false));
        }
        let kept = audio
            || self
                .state
                .borrow()
                .draft
                .iter()
                .any(|n| n.beat < length - 1e-9);
        Ok(if kept { (length, true) } else { (whole, false) })
    }
    async fn live_beat(&self) -> Result<f64> {
        if let Some(launch) = self.state.borrow().launch {
            return Ok(launch.resume);
        }
        let beat = self.state.borrow().beat;
        let active = {
            let s = self.state.borrow();
            s.timer.is_some() && !s.waiting()
        };
        let delta = if active {
            let now = self.clock().await?;
            let last = self.state.borrow().last_time;
            // A start timed just ahead holds `beat` until then.
            self.state.borrow_mut().position_time = max(now, last);
            max(0.0, now - last) * self.tempo().await? / 60.0
        } else {
            0.0
        };
        Ok(beat + delta)
    }
    async fn position(&self) -> Result<f64> {
        let at_origin = {
            let s = self.state.borrow();
            (s.mode() == Mode::Empty && s.length == 0.0) || s.waiting()
        };
        if at_origin {
            return Ok(0.0);
        }
        let active = self.state.borrow().timer.is_some();
        let mut b = if active {
            self.live_beat().await?
        } else {
            self.state.borrow().beat
        };
        let s = self.state.borrow();
        if s.counting() {
            b = s.count_to().unwrap();
        }
        b = max(0.0, b);
        Ok(if s.length == 0.0 {
            b
        } else if s.looping {
            s.real(b)
        } else if s.mode() == Mode::Overdubbing {
            b
        } else {
            min(b, s.length)
        })
    }
    async fn publish(&self, message: String) -> Result<()> {
        let (state, layers, beats) = {
            let mut s = self.state.borrow_mut();
            s.keep_tracks_in_use();
            (s.mode(), s.layers.len(), s.length)
        };
        let message = if message.is_empty() {
            self.state.borrow_mut().unsaid.take().map_or(message, str::to_owned)
        } else {
            message
        };
        let position = self.position().await?;
        let bar = if self.state.borrow().drums.is_some() {
            Some(self.bar().await?)
        } else {
            None
        };
        let value = {
            let s = self.state.borrow();
            let drums = s.drums.as_ref().zip(bar).map(|(machine, bar)| {
                let (_, base, cycle) = s.drum_frame(max(0.0, s.beat));
                machine.view_at(position, &s.drum_playback(bar, base, cycle))
            });
            Publication {
                drums,
                state,
                layers,
                beats,
                beat: position,
                cycle: s.cycle_of(),
                phase: s.published_phase(),
                waiting: s.waiting(),
                count_in: s.counting(),
                count_beats: s.count_beats(),
                message,
                armed: s.armed,
                with_audio: s.with_audio_target(),
                r#loop: s.looping,
                tracks: s.track_info(),
                tracks_in_use: s.config.variable_tracks.then(|| s.tracks_in_use()),
                track_ids: if s.config.variable_tracks { s.ids.clone() } else { Vec::new() },
                playable: s.playable(),
                meter: s.meter,
                racks: (!s.racks.is_empty()).then(|| s.racks.clone()),
            }
        };
        self.unit(Effect::Publish(value)).await
    }
    async fn changed_notice(&self) -> Result<()> {
        self.unit(Effect::Changed).await
    }
    async fn off(&self, key: f64, when: Option<f64>) -> Result<()> {
        self.unit(Effect::NoteOff {
            midi: key % 128.0,
            when,
            track: (key / 128.0).floor() as usize,
        })
        .await
    }
    async fn rewind(&self) -> Result<()> {
        let now = self.clock().await?;
        let nothing_scheduled = {
            let s = self.state.borrow();
            s.sched.queued.is_empty()
                && s.sched.click_last.partial_cmp(&now) != Some(Ordering::Greater)
                && s.sched.clip_until.partial_cmp(&now) != Some(Ordering::Greater)
                && s.sched.hit_last.partial_cmp(&now) != Some(Ordering::Greater)
        };
        if nothing_scheduled {
            return Ok(());
        }
        let advance = {
            let s = self.state.borrow();
            s.timer.is_some() && s.launch.is_none() && now > s.last_time
        };
        if advance {
            let (beat, last) = {
                let s = self.state.borrow();
                (s.beat, s.last_time)
            };
            let tempo = self.tempo().await?;
            let mut s = self.state.borrow_mut();
            s.beat = beat + (now - last) * tempo / 60.0;
            s.last_time = now;
        }
        self.unit(Effect::Cancel(now)).await?;
        let mut s = self.state.borrow_mut();
        if let Some(l) = &mut s.launch {
            l.queued = false;
        }
        // Sounding clips stop here unless this operation asks for them again.
        s.sched.clip_until = s.sched.clip_until.min(now);
        // Drum hits not yet started are withdrawn; they are asked for again.
        s.sched.hit_last = s.sched.hit_last.min(now);
        s.sched.given.retain(|(_, when)| *when <= now);
        let rewind: Vec<_> = s
            .sched
            .queued
            .iter()
            .rev()
            .take_while(|q| q.when > now)
            .copied()
            .collect();
        for q in rewind {
            if q.prev.count != 0 {
                s.sched.held.borrow_mut().set(q.key, q.prev);
            } else {
                s.sched.held.borrow_mut().delete(q.key);
            }
        }
        s.sched.queued.clear();
        s.sched.ahead = max(0.0, min(s.sched.ahead, s.beat));
        if s.sched.click_last > now {
            let beat = s.beat;
            s.click_from(beat + 2e-9);
            s.sched.click_last = f64::NEG_INFINITY;
        }
        Ok(())
    }
    async fn release(&self) -> Result<()> {
        self.rewind().await?;
        let held = self.state.borrow().sched.held.clone();
        let mut cursor = 0;
        loop {
            let next = held.borrow().after(cursor);
            let Some(entry) = next else {
                break;
            };
            cursor = entry.order;
            if entry.value.sounding { self.off(entry.key, None).await?; }
            // Retire the key in the set it was counted in: a resync that
            // ran meanwhile (a re-entrant operation) owns a new set whose
            // counts this release must not clear.
            held.borrow_mut().delete(entry.key);
        }
        Ok(())
    }
    async fn clicks(&self) -> Result<()> {
        let disabled = {
            let s = self.state.borrow();
            !s.config.click
                || s.launch.is_some_and(|l| !l.queued)
                || s.timer.is_none()
                || s.waiting()
                || !matches!(
                    s.mode(),
                    Mode::Recording | Mode::Playing | Mode::Overdubbing
                )
        };
        if disabled {
            return Ok(());
        }
        let spb = 60.0 / self.tempo().await?;
        let meter = self.bar().await?;
        let to = {
            let s = self.state.borrow();
            let to = s.beat + s.config.lookahead / spb;
            if !s.looping && s.mode() == Mode::Playing && s.length != 0.0 {
                min(to, s.length - 1e-9)
            } else {
                to
            }
        };
        loop {
            let b = self.state.borrow().sched.click_next;
            if !matches!(b.partial_cmp(&to), Some(Ordering::Less | Ordering::Equal)) {
                break;
            }
            let effect = {
                let mut s = self.state.borrow_mut();
                let when = s.last_time + (b - s.beat) * spb;
                let count = s.count_to().is_some_and(|at| b < at);
                let at = if count {
                    let end = s.count_to().unwrap();
                    s.real(end) - (end - b)
                } else {
                    s.real(b)
                };
                s.sched.click_last = when;
                Effect::Click {
                    when,
                    accent: s.meter.map_or(((at % meter) + meter) % meter == 0.0, |m| m.accented(at)),
                    beat: at,
                    count,
                }
            };
            self.unit(effect).await?;
            {
                let mut s = self.state.borrow_mut();
                s.sched.click_next += s.click_unit();
            }
        }
        Ok(())
    }
    async fn clip(
        &self,
        track: usize,
        id: String,
        when: f64,
        offset: f64,
        until: f64,
        count: ClipCount,
    ) -> Result<()> {
        {
            let mut s = self.state.borrow_mut();
            s.sched.clip_until = max(s.sched.clip_until, until);
        }
        self.unit(Effect::Clip {
            track,
            id,
            when,
            offset,
            until,
            count,
        })
        .await
    }
    /// Clips sounding at transport beat `at`, started at audio-clock `when`.
    async fn sync_clips(&self, at: f64, when: f64) -> Result<()> {
        let (clips, ph) = {
            let s = self.state.borrow();
            if s.clips.is_empty() || (!s.looping && at >= s.length) {
                return Ok(());
            }
            (s.clips.clone(), s.phase(at))
        };
        let spb = 60.0 / self.tempo().await?;
        for c in clips {
            if ph >= c.beat && ph < c.end {
                let count = c.count(ph, spb);
                self.clip(
                    c.track,
                    c.id,
                    when,
                    (ph - c.at) * spb,
                    when + (c.end - ph) * spb,
                    count,
                )
                .await?;
            }
        }
        Ok(())
    }
    async fn emit(&self, e: Event, when: f64, now: f64) -> Result<()> {
        let effect = {
            let mut s = self.state.borrow_mut();
            let held = s.sched.held.borrow().get(e.key).unwrap_or_default();
            if when > now {
                s.sched.queued.push(Pending {
                    when,
                    key: e.key,
                    prev: held,
                });
            }
            if e.on {
                // The keys name the places as they are now.
                if s.sched.places.is_empty() {
                    s.sched.places = s.ids.clone();
                }
                s.sched.held.borrow_mut().set(e.key, HeldKey { count: held.count + 1, sounding: true });
                if !held.sounding {
                    Some(Effect::NoteOn {
                        midi: e.midi,
                        velocity: e.velocity,
                        when: Some(when),
                        track: e.track,
                    })
                } else {
                    None
                }
            } else if held.count <= 1 {
                s.sched.held.borrow_mut().delete(e.key);
                if held.sounding {
                    Some(Effect::NoteOff {
                        midi: e.midi,
                        when: Some(when),
                        track: e.track,
                    })
                } else {
                    None
                }
            } else {
                s.sched.held.borrow_mut().set(e.key, HeldKey { count: held.count - 1, ..held });
                None
            }
        };
        if let Some(effect) = effect {
            self.unit(effect).await?;
        }
        Ok(())
    }
    /// Tracks moved since the held keys were counted ([`Schedule::places`]):
    /// a removed track's held notes end on its place; the held notes of a
    /// track that only changed place keep sounding, re-addressed to its new
    /// place ([`Effect::MoveTracks`]), so they are not struck again. Runs
    /// after a rewind, with nothing queued ahead.
    async fn follow_places(&self) -> Result<()> {
        let (gone, moves) = {
            let mut s = self.state.borrow_mut();
            let ids = s.ids.clone();
            let was = std::mem::replace(&mut s.sched.places, ids.clone());
            if was.is_empty() || was == ids {
                return Ok(());
            }
            let place = |key: f64| (key / 128.0).floor() as usize;
            let to = |p: usize| was.get(p).and_then(|id| ids.iter().position(|i| i == id));
            // The keys the host may be sounding: those counted, and note-ons
            // a suspended resync gave it.
            let mut keys: Vec<f64> = s.sched.held.borrow().items.iter().map(|e| e.key).collect();
            for entry in &s.sched.host_notes.items {
                if !keys.iter().any(|k| same(*k, entry.key)) {
                    keys.push(entry.key);
                }
            }
            let mut gone = Vec::new();
            let mut moves: Vec<(usize, usize)> = Vec::new();
            for key in keys {
                let p = place(key);
                match to(p) {
                    None => gone.push(key),
                    Some(q) if q != p && !moves.contains(&(p, q)) => moves.push((p, q)),
                    _ => {}
                }
            }
            (gone, moves)
        };
        // A removed track's held notes end on its place first: the place
        // may be a moved track's next.
        for key in gone {
            self.off(key, None).await?;
            let mut s = self.state.borrow_mut();
            s.sched.held.borrow_mut().delete(key);
            s.sched.host_notes.delete(key);
        }
        if moves.is_empty() {
            return Ok(());
        }
        let moved = matches!(
            self.effect(Effect::MoveTracks { moves: moves.clone() }).await?,
            Reply::Number(n) if n > 0.0
        );
        if !moved {
            // The host cannot re-address them: `sync_held` ends them on
            // their old places and strikes them on their new ones.
            return Ok(());
        }
        let remap = |key: f64| {
            let p = (key / 128.0).floor() as usize;
            match moves.iter().find(|(from, _)| *from == p) {
                Some(&(_, q)) => q as f64 * 128.0 + key % 128.0,
                None => key,
            }
        };
        let mut s = self.state.borrow_mut();
        let mut held = Ordered::default();
        for entry in &s.sched.held.borrow().items {
            held.set(remap(entry.key), entry.value);
        }
        s.sched.held = Rc::new(RefCell::new(held));
        let mut host_notes = Ordered::default();
        for entry in &s.sched.host_notes.items {
            host_notes.set(remap(entry.key), ());
        }
        s.sched.host_notes = host_notes;
        Ok(())
    }
    async fn sync_held(&self, at: Option<f64>, when: Option<f64>) -> Result<()> {
        self.rewind().await?;
        self.follow_places().await?;
        // An edit during pre-roll cannot sound the part immediately.
        // Let the upcoming tick stage the edited notes on the boundary.
        if when.is_none() && self.state.borrow().launch.is_some() {
            return Ok(());
        }
        let at = at.unwrap_or(self.state.borrow().beat);
        let now = self.clock().await?;
        let mut desired: Ordered<(HeldKey, f64)> = Ordered::default();
        {
            let s = self.state.borrow();
            let lo = s.loop_lo();
            let len = s.loop_len();
            let ph = s.phase(at);
            let past = !s.looping && at >= s.length;
            // Seeking or changing a playing part must restore the same
            // repeated notes as the event schedule built by rebuild().
            let mut budget = loop_format::repeat_budget(&s.layers);
            for layer in &s.layers {
                if !s.audible(layer) || past {
                    continue;
                }
                for (_, note) in loop_format::sounding_notes(layer, &mut budget) {
                    let v = note.beat - lo;
                    if v < 0.0 || v >= len {
                        continue;
                    }
                    let end = v + note.duration;
                    let key = layer.track * 128.0 + note.midi;
                    if note.duration >= len
                        || (if end > len {
                            ph >= v || ph < end - len
                        } else {
                            ph >= v && ph < end
                        })
                    {
                        // A live seek or edit can land in the middle of many
                        // staggered notes. Keep existing voices and actual
                        // onsets, never strike every missed attack at once.
                        let (mut key_state, velocity) = desired.get(key).unwrap_or_default();
                        key_state.count += 1;
                        let attack = !s.live_mixer || (v - ph).abs() <= 1e-7;
                        key_state.sounding |= attack || s.sched.held.borrow().get(key).is_some_and(|h| h.sounding);
                        desired.set(key, (key_state, if attack { max(velocity, note.velocity) } else { velocity }));
                    }
                }
            }
        }
        let held = self.state.borrow().sched.held.clone();
        let mut cursor = 0;
        loop {
            let Some(entry) = held.borrow().after(cursor) else {
                break;
            };
            cursor = entry.order;
            if entry.value.sounding && !desired.has(entry.key) {
                self.off(entry.key, None).await?;
            }
        }
        for entry in &desired.items {
            let prior = self.state.borrow().sched.held.borrow().get(entry.key).unwrap_or_default();
            if entry.value.0.sounding && !prior.sounding {
                if when.is_some_and(|at| at > now) {
                    self.state.borrow_mut().sched.queued.push(Pending {
                        when: when.unwrap(),
                        key: entry.key,
                        prev: prior,
                    });
                }
                self.unit(Effect::NoteOn {
                    midi: entry.key % 128.0,
                    velocity: entry.value.1,
                    when,
                    track: (entry.key / 128.0).floor() as usize,
                })
                .await?;
            }
        }
        let mut held = Ordered::default();
        for entry in desired.items {
            held.set(entry.key, entry.value.0);
        }
        {
            let mut s = self.state.borrow_mut();
            s.sched.held = Rc::new(RefCell::new(held));
            s.sched.places = s.ids.clone();
            s.sched.ahead = at;
        }
        self.sync_clips(at, when.unwrap_or(now)).await?;
        // The scheduler takes the drums from just after `at`: a hit on `at`
        // itself (a bar's downbeat) starts here.
        self.drums_at(at, when.unwrap_or(now)).await
    }
    /// Drum hits exactly on transport beat `at`, sounding at `when`.
    async fn drums_at(&self, at: f64, when: f64) -> Result<()> {
        let skip = {
            let s = self.state.borrow();
            s.drums.is_none() || s.waiting() || (!s.looping && s.length != 0.0 && at >= s.length)
        };
        if skip {
            return Ok(());
        }
        let bar = self.bar().await?;
        let hits = {
            let s = self.state.borrow();
            let (song, base, cycle) = s.drum_frame(at);
            if s.length == 0.0 && song < 0.0 {
                return Ok(());
            }
            let play = s.drum_playback(bar, base, cycle);
            s.drums
                .as_ref()
                .map(|m| m.hits_between(song - 1e-9, song, &play))
                .unwrap_or_default()
        };
        for h in hits {
            self.hit(&h, at, when).await?;
        }
        Ok(())
    }
    /// Give one drum hit, at transport beat `at`, to the host for `when`
    /// (unless the player's pad just played it).
    async fn hit(&self, h: &drum_machine::Hit, at: f64, when: f64) -> Result<()> {
        {
            let mut s = self.state.borrow_mut();
            if !s.live_mixer && s.drums_silent() {
                return Ok(());
            }
            if let Some(i) = s.drum_played.iter().position(|(v, slot, step, b)| {
                (*v, *slot, *step) == (h.voice, h.slot, h.step) && (b - at).abs() < 1e-6
            }) {
                s.drum_played.remove(i);
                return Ok(());
            }
            // The same hit asked for again (a restart on a downbeat the
            // scheduler already gave) sounds once; another hit at the same
            // moment (a late step on the next pass's downbeat) sounds too.
            let id = h.id();
            if s.sched
                .given
                .iter()
                .any(|(g, w)| *g == id && (w - when).abs() < 1e-6)
            {
                return Ok(());
            }
            s.sched.given.retain(|(_, w)| *w > when - 1.0);
            s.sched.given.push((id, when));
            s.sched.hit_last = max(s.sched.hit_last, when);
        }
        self.unit(Effect::Hit {
            voice: h.voice,
            pad: h.pad,
            velocity: h.velocity,
            when,
            beat: h.beat,
            step: h.step,
            sound: h.sound,
        })
        .await
    }
    /// The drum hits of transport beats after `from` up to `to`, mapped
    /// to the song as `consume` maps its events. A first take (no length
    /// yet) plays the pattern from its beat 0, and before it, while the
    /// drums play on into it (its lead), the song they were looping.
    async fn consume_drums(&self, from: f64, to: f64, now: f64) -> Result<()> {
        if self.state.borrow().drums.is_none() || from.partial_cmp(&to) != Some(Ordering::Less) {
            return Ok(());
        }
        let bar = self.bar().await?;
        let spb = 60.0 / self.tempo().await?;
        // (transport offset to song, playback, song window)
        let mut windows: Vec<(f64, Playback, f64, f64)> = vec![];
        {
            let s = self.state.borrow();
            let len = s.loop_len();
            if s.length != 0.0 && len > 0.0 {
                let lo = s.loop_lo();
                // A looping song's passes reach into their neighbours' time
                // (a late last step, an early flam): ask every pass whose
                // hits can fall in this window, never one before the first.
                let reach = if s.looping { drum_machine::REACH } else { 0.0 };
                let mut cycle = ((from - reach) / len).floor();
                if from >= 0.0 {
                    cycle = cycle.max(0.0);
                }
                while cycle <= ((to + reach) / len).floor() {
                    let base = cycle * len;
                    let play = s.drum_playback(bar, base, cycle);
                    windows.push((base - lo, play, from - base + lo, to - base + lo));
                    cycle += 1.0;
                }
            } else {
                windows.push((0.0, s.drum_playback(bar, 0.0, 0.0), from, to));
                if let Some(lead) = s.pass().and_then(|p| p.lead).filter(|_| from < 0.0) {
                    let mut cycle = (from / lead.len).floor();
                    while cycle < 0.0 && cycle <= (to / lead.len).floor() {
                        let base = cycle * lead.len;
                        let mut play = s.drum_playback(bar, base, 0.0);
                        play.repeat = Some(drum_machine::Repeat {
                            lo: lead.lo,
                            hi: lead.lo + lead.len,
                            cycle: (lead.cycle + 1.0 + cycle).max(0.0) as u64,
                        });
                        // A queued pattern's transport beat, in that song.
                        s.drum_switch.apply(&mut play, |t| lead.lo + t - base);
                        let top = min(to, 0.0);
                        windows.push((
                            base - lead.lo,
                            play,
                            from - base + lead.lo,
                            top - base + lead.lo,
                        ));
                        cycle += 1.0;
                    }
                }
            }
        }
        for (offset, play, lo, hi) in windows {
            let hits = {
                let s = self.state.borrow();
                s.drums
                    .as_ref()
                    .map(|m| m.hits_between(lo, hi, &play))
                    .unwrap_or_default()
            };
            for h in hits {
                let at = h.beat + offset;
                let beat = self.state.borrow().beat;
                self.hit(&h, at, now + (at - beat) * spb).await?;
            }
        }
        Ok(())
    }
    async fn consume(&self, from: f64, to: f64, now: f64) -> Result<()> {
        let len = self.state.borrow().loop_len();
        if len == 0.0 {
            return Ok(());
        }
        let spb = 60.0 / self.tempo().await?;
        let mut cycle = (from / len).floor();
        let last = (to / len).floor();
        while cycle <= last {
            let base = cycle * len;
            let events = self.state.borrow().events.clone();
            for e in events {
                let at = base + e.beat;
                if at > from && at <= to {
                    let beat = self.state.borrow().beat;
                    self.emit(e, now + (at - beat) * spb, now).await?;
                }
            }
            let clips = self.state.borrow().clips.clone();
            for c in clips {
                let at = base + c.beat;
                if at > from && at <= to {
                    let beat = self.state.borrow().beat;
                    let when = now + (at - beat) * spb;
                    let count = c.count(c.beat, spb);
                    self.clip(
                        c.track,
                        c.id,
                        when,
                        (c.beat - c.at) * spb,
                        when + (c.end - c.beat) * spb,
                        count,
                    )
                    .await?;
                }
            }
            cycle += 1.0;
        }
        self.consume_drums(from, to, now).await
    }
    async fn advance(&self) -> Result<()> {
        let now = self.clock().await?;
        let dt = {
            let mut s = self.state.borrow_mut();
            let dt = now - s.last_time;
            s.last_time = now;
            dt
        };
        if dt > TIMING[4] || dt < 0.0 {
            self.stop("Loop paused after an interruption.".into())
                .await?;
            return Ok(());
        }
        {
            let mut s = self.state.borrow_mut();
            while s.sched.queued.first().is_some_and(|q| q.when <= now) {
                s.sched.queued.remove(0);
            }
            if s.waiting() {
                return Ok(());
            }
        }
        let launch = self.state.borrow().launch;
        if launch.is_some_and(|l| l.when > now + self.state.borrow().config.lookahead) {
            // Play is cancellable immediately, but do not reserve voices,
            // hits, clicks or clips for a boundary several seconds away.
            return Ok(());
        }
        let tempo = self.tempo().await?;
        if let Some(l) = launch {
            if !l.queued {
                self.sync_held(Some(l.resume), Some(l.when)).await?;
                let mut s = self.state.borrow_mut();
                s.click_from(l.resume);
                s.launch = Some(Launch { queued: true, ..l });
            }
            let mut s = self.state.borrow_mut();
            s.beat = l.resume + (now - l.when) * tempo / 60.0;
            if now >= l.when {
                s.launch = None;
            }
        } else {
            self.state.borrow_mut().beat += dt * tempo / 60.0;
        }
        let crossed_cycle = {
            let s = self.state.borrow();
            matches!(&s.transport, Transport::Overdubbing(p)
                if s.looping
                    && s.length != 0.0
                    && (s.beat / s.loop_len()).floor() > p.cycle)
        };
        if crossed_cycle {
            self.cut().await?;
        }
        let finished = {
            let s = self.state.borrow();
            !s.looping && s.mode() == Mode::Playing && s.length != 0.0 && s.beat >= s.length
        };
        if finished {
            let len = self.state.borrow().length;
            self.state.borrow_mut().beat = len;
            self.stop(String::new()).await?;
            return Ok(());
        }
        if matches!(
            self.state.borrow().mode(),
            Mode::Playing | Mode::Overdubbing
        ) {
            let beat = self.state.borrow().beat;
            let tempo = self.tempo().await?;
            let range = {
                let mut s = self.state.borrow_mut();
                let mut to = beat + s.config.lookahead * tempo / 60.0;
                if !s.looping {
                    to = min(to, s.length - 1e-9);
                }
                if to > s.sched.ahead {
                    let from = s.sched.ahead;
                    s.sched.ahead = to;
                    Some((from, to))
                } else {
                    None
                }
            };
            if let Some((from, to)) = range {
                self.consume(from, to, now).await?;
            }
        }
        // A first take over drums: they play while it records.
        let take_drums = {
            let s = self.state.borrow();
            s.mode() == Mode::Recording && s.drums.is_some() && !s.waiting()
        };
        if take_drums {
            let beat = self.state.borrow().beat;
            let tempo = self.tempo().await?;
            let range = {
                let mut s = self.state.borrow_mut();
                let to = beat + s.config.lookahead * tempo / 60.0;
                (to > s.sched.ahead).then(|| {
                    let from = s.sched.ahead;
                    s.sched.ahead = to;
                    (from, to)
                })
            };
            if let Some((from, to)) = range {
                self.consume_drums(from, to, now).await?;
            }
        }
        // A queued pattern whose bar line has passed has taken over (with
        // the drums alone, the song takes its length now).
        let resized = {
            let mut s = self.state.borrow_mut();
            let beat = s.beat;
            s.drum_played.retain(|(.., b)| *b > beat - 1.0);
            s.drum_switch.step(SwitchEvent::Reached(beat)) && !s.recording()
        };
        if resized {
            self.fit_drums().await?;
        }
        self.clicks().await?;
        let changed = {
            let mut s = self.state.borrow_mut();
            let position = (s.beat * 4.0).floor();
            if position != s.last_published {
                s.last_published = position;
                true
            } else {
                false
            }
        };
        if changed {
            self.publish(String::new()).await?;
        }
        Ok(())
    }
    async fn tick(&self) -> Result<()> {
        // A batch is one host operation and never spans a tick. One still
        // open was abandoned by its host: end it, so its edits publish and
        // later edits are not deferred and unrecorded forever (rust-recording #7).
        if self.state.borrow().batch != Batch::Closed {
            self.batch_end().await?;
        }
        self.advance().await?;
        let at_limit = {
            let s = self.state.borrow();
            s.linear() && s.beat >= MAX_BEATS
        };
        if at_limit {
            self.finish("Layer finished at the length limit.".into())
                .await?;
        }
        Ok(())
    }
    async fn restart(&self, at: f64, pre: f64) -> Result<()> {
        let now = self.clock().await?;
        let spb = 60.0 / self.tempo().await?;
        let lead = {
            let mut s = self.state.borrow_mut();
            s.last_time = now;
            s.beat = at - pre - s.config.lead / spb;
            if let Some(pass) = s.transport.pass_mut() {
                pass.cue = if pre != 0.0 {
                    Cue::CountIn { at, beats: pre }
                } else {
                    Cue::Now
                };
            }
            s.config.lead
        };
        self.sync_held(
            Some(at),
            (lead != 0.0 || pre != 0.0).then_some(now + lead + pre * spb),
        )
        .await?;
        self.state.borrow_mut().click_from(at - pre);
        self.clicks().await
    }
    fn resume_at(&self) -> f64 {
        let s = self.state.borrow();
        let from = max(0.0, s.beat);
        if s.looping {
            s.phase(from)
        } else if from < s.length - 1e-9 {
            from
        } else {
            0.0
        }
    }
    /// Where an overdub from paused starts: where the transport stopped,
    /// except that a stop at the loop's end (within a quarter beat of it)
    /// starts at the top of the cycle rather than just before it wraps.
    fn record_from(&self) -> f64 {
        let from = self.resume_at();
        let s = self.state.borrow();
        let end = if s.looping { s.loop_len() } else { s.length };
        if end - from <= loop_format::STOP_GRACE_BEATS + 1e-9 {
            0.0
        } else {
            from
        }
    }
    async fn start_timer(&self) -> Result<()> {
        let now = self.clock().await?;
        self.state.borrow_mut().last_time = now;
        let interval = {
            let s = self.state.borrow();
            s.timer.is_none().then_some(s.config.interval)
        };
        if let Some(interval) = interval {
            let reply = self.effect(Effect::SetTimer(interval)).await?;
            let Reply::Timer(timer) = reply else {
                return Err(HostError::InvalidReply);
            };
            self.state.borrow_mut().timer = timer;
        }
        Ok(())
    }
    async fn cancel_timer(&self) -> Result<()> {
        // Forget the timer before asking the host to clear it: a clear that
        // fails must not leave a stale token that stops every later
        // start_timer from making a new one (rust-recording #16).
        let timer = self.state.borrow_mut().timer.take();
        if let Some(timer) = timer {
            self.unit(Effect::ClearTimer(timer)).await?;
        }
        Ok(())
    }
    async fn catch_up(&self) -> Result<()> {
        self.rewind().await?;
        let running = {
            let s = self.state.borrow();
            s.timer.is_some() && s.launch.is_none() && !s.waiting()
        };
        if running {
            let now = self.clock().await?;
            let last = self.state.borrow().last_time;
            if now > last {
                let beat = self.state.borrow().beat;
                let tempo = self.tempo().await?;
                self.state.borrow_mut().beat = beat + (now - last) * tempo / 60.0;
            }
            self.state.borrow_mut().last_time = now;
        }
        Ok(())
    }
    async fn jump(&self, to: f64) -> Result<()> {
        {
            let mut s = self.state.borrow_mut();
            // The transport's beats start again here: a queued pattern takes
            // over now, and recorded pad hits are behind it.
            s.drum_switch.step(SwitchEvent::Settle);
            s.drum_played.clear();
            let shift = to - s.beat;
            s.beat = to;
            if let Some(l) = &mut s.launch {
                l.resume = to;
                l.queued = false;
            }
            // Not running, nothing is scheduled: the cursor is here (a
            // later restart reschedules from it).
            s.sched.ahead = to;
            let cycle = (s.length != 0.0).then(|| (to / s.loop_len()).floor());
            if let Some(pass) = s.transport.pass_mut() {
                // A jump ends a count-in: the take records from here.
                if matches!(pass.cue, Cue::CountIn { .. }) {
                    pass.cue = Cue::Now;
                }
                if let Some(cycle) = cycle {
                    pass.cycle = cycle;
                }
            }
            for entry in &mut s.input.items {
                entry.value.beat += shift;
            }
            s.click_from(to);
        }
        if self.state.borrow().running() {
            self.sync_held(None, None).await?;
            self.clicks().await?;
        }
        Ok(())
    }
    /// How far before the current beat the musical moment `at` (renderer
    /// clock seconds) lies, in beats; 0 without a timestamp. Read just after
    /// `advance`, when `last_time` is now. A moment in the future is now.
    async fn lateness(&self, at: Option<f64>) -> Result<f64> {
        let Some(at) = at.filter(|at| at.is_finite()) else {
            return Ok(0.0);
        };
        let now = self.state.borrow().last_time;
        if at >= now {
            return Ok(0.0);
        }
        Ok((now - at) * self.tempo().await? / 60.0)
    }
    /// The beat where notes held now end for the command being handled: the
    /// beat its moment falls on, never after now, or the current beat
    /// without a moment (or with nothing held, or the transport not
    /// running: no clock or tempo is asked for then). Read after the
    /// transport's beat and `last_time` were last set together (`advance`,
    /// `catch_up`, or the tick before a `stop`).
    async fn held_end(&self) -> Result<f64> {
        let (beat, last, placed) = {
            let s = self.state.borrow();
            let placed = s.timer.is_some() && !s.waiting() && !s.input.items.is_empty();
            (s.beat, s.last_time, placed)
        };
        let Some(at) = self.moment.filter(|_| placed) else {
            return Ok(beat);
        };
        if at == last {
            return Ok(beat);
        }
        // A moment after the last tick (a stop handled before the transport
        // caught up) is still never later than now.
        let at = if at > last {
            min(at, self.clock().await?)
        } else {
            at
        };
        Ok(beat + (at - last) * self.tempo().await? / 60.0)
    }
    async fn capture(&self, on: bool, midi: f64, velocity: f64, at: Option<f64>) -> Result<()> {
        if !self.state.borrow().recording() || self.state.borrow().midi_target().is_none() {
            return Ok(());
        }
        self.advance().await?;
        if !self.state.borrow().recording() {
            return Ok(());
        }
        if on {
            if self.state.borrow().waiting() {
                // The first note is beat 0: with a timestamp the transport
                // starts at that moment rather than at its late delivery.
                {
                    let mut s = self.state.borrow_mut();
                    if let Some(pass) = s.transport.pass_mut() {
                        pass.cue = Cue::Now;
                    }
                    s.beat = 0.0;
                }
                let now = self.clock().await?;
                self.state.borrow_mut().last_time = now;
                let late = self.lateness(at).await?;
                {
                    let mut s = self.state.borrow_mut();
                    s.beat = late;
                    s.sched.click_next = 0.0;
                }
                self.clicks().await?;
                self.publish(String::new()).await?;
            }
            if self.state.borrow().input.has(midi) {
                Box::pin(self.capture(false, midi, 0.7, at)).await?;
            }
            let late = self.lateness(at).await?;
            let mut s = self.state.borrow_mut();
            let beat = max(s.count_to().unwrap_or(0.0), s.beat - late);
            s.input.set(midi, Input { beat, velocity });
        } else {
            let late = self.lateness(at).await?;
            let mut s = self.state.borrow_mut();
            if let Some(start) = s.input.delete(midi) {
                if s.counting() {
                    return Ok(());
                }
                let (to, began) = (s.beat - late, s.lap_start());
                s.keep_played(midi, start, to, began);
            }
        }
        if self.state.borrow().draft.len() >= 4096 {
            self.finish("Layer finished at the note limit.".into())
                .await?;
        }
        Ok(())
    }
    async fn record(&self) -> Result<()> {
        // A take must never inherit a projected beat from a pending launch.
        if self.state.borrow().launch.is_some() {
            return Ok(());
        }
        if self.state.borrow().recording() {
            return self.finish(String::new()).await;
        }
        {
            let mut s = self.state.borrow_mut();
            s.draft.clear();
            s.input.clear();
        }
        let armed = self.state.borrow().armed;
        self.unmute(armed).await?;
        let with = self.state.borrow().audio_target().filter(|&t| t != armed);
        if let Some(with) = with {
            self.unmute(with).await?;
        }
        let count = self.number(Effect::CountIn).await?;
        let count = if count == 0.0 || count.is_nan() {
            0.0
        } else {
            count
        };
        // An audio record target always counts in at least its floor.
        let count = {
            let s = self.state.borrow();
            if s.records_audio() {
                max(count, s.config.audio_count_in)
            } else {
                count
            }
        };
        let bar = self.bar().await?;
        let pre = max(0.0, min(4.0, round(count))) * bar;
        // Where the transport was, to go back there if the take is refused.
        let before = {
            let s = self.state.borrow();
            (s.transport.clone(), s.beat)
        };
        let tracks = self.state.borrow().config.tracks;
        let over_drums = {
            let s = self.state.borrow();
            // Drums without a step play nothing to record over: the take
            // begins as in an empty song.
            !s.defines_length()
                && s.drums.is_some()
                && (s.has_music() || s.mode() == Mode::Playing)
        };
        if self.state.borrow().defines_length() {
            let from;
            if self.state.borrow().mode() != Mode::Playing {
                from = self.record_from();
                self.release().await?;
                self.state
                    .borrow_mut()
                    .enter(Transport::Overdubbing(Pass::new(tracks, Cue::Now, bar)));
                self.start_timer().await?;
                self.restart(from, pre).await?;
            } else {
                self.state
                    .borrow_mut()
                    .enter(Transport::Overdubbing(Pass::new(tracks, Cue::Now, bar)));
                from = max(0.0, self.live_beat().await?);
            }
            let mut s = self.state.borrow_mut();
            let start = s.real(from);
            let cycle = (from / s.loop_len()).floor();
            if let Some(pass) = s.transport.pass_mut() {
                pass.start = start;
                pass.cycle = cycle;
            }
        } else if over_drums {
            self.record_over_drums(pre, bar, tracks).await?;
        } else if pre != 0.0 {
            {
                let mut s = self.state.borrow_mut();
                s.length = 0.0;
                s.end_set = false;
                s.cycle = None;
                s.enter(Transport::Recording(Pass::new(
                    tracks,
                    Cue::CountIn {
                        at: 0.0,
                        beats: pre,
                    },
                    bar,
                )));
            }
            self.start_timer().await?;
            let tempo = self.tempo().await?;
            {
                let mut s = self.state.borrow_mut();
                s.beat = -pre - s.config.lead * tempo / 60.0;
                s.sched.click_next = -pre;
            }
            self.clicks().await?;
        } else {
            // Audio has no first note to wait for: the take starts now.
            let audio = self.state.borrow().records_audio();
            {
                let mut s = self.state.borrow_mut();
                s.length = 0.0;
                s.end_set = false;
                s.cycle = None;
                let cue = if audio { Cue::Now } else { Cue::FirstNote };
                s.enter(Transport::Recording(Pass::new(tracks, cue, bar)));
                s.beat = 0.0;
                if audio {
                    s.sched.click_next = 0.0;
                }
            }
            self.start_timer().await?;
            if audio {
                self.clicks().await?;
            }
        }
        if !self.begin_audio().await? && self.state.borrow().midi_target().is_none() {
            // Nothing would capture: an audio-only take whose input did not
            // start never runs. Back to where it was.
            return self.refuse_take(before.0, before.1).await;
        }
        self.publish(String::new()).await
    }
    /// A first take over drums alone (Pattern mode: they loop under it and
    /// the take makes the song). The clock never waits for a first note,
    /// since the player plays along. Begun while the drums play, the take
    /// starts where their loop ends (a drum bar line where the pattern
    /// starts again), counted in by the drums playing on until then; begun
    /// stopped, it counts in as set (the drums wait) or starts at once.
    async fn record_over_drums(&self, pre: f64, bar: f64, tracks: usize) -> Result<()> {
        let playing = {
            let s = self.state.borrow();
            s.mode() == Mode::Playing && s.timer.is_some() && s.length > 0.0 && s.loop_len() > 0.0
        };
        if playing {
            self.catch_up().await?;
            let mut s = self.state.borrow_mut();
            let len = s.loop_len();
            let k = (s.beat / len).floor();
            let wrap = (k + 1.0) * len;
            let remaining = wrap - s.beat;
            let lead = Lead {
                lo: s.loop_lo(),
                len,
                cycle: k,
            };
            s.length = 0.0;
            s.end_set = false;
            s.cycle = None;
            let cue = if remaining > 1e-9 {
                Cue::CountIn {
                    at: 0.0,
                    beats: remaining,
                }
            } else {
                Cue::Now
            };
            let mut pass = Pass::new(tracks, cue, bar);
            pass.lead = Some(lead);
            s.enter(Transport::Recording(pass));
            // The take's beat 0 is the loop's end: the transport counts
            // from there.
            s.beat -= wrap;
            s.sched.ahead -= wrap;
            s.sched.click_next -= wrap;
            s.rebase_drums(-wrap);
            return Ok(());
        }
        let tempo = self.tempo().await?;
        {
            let mut s = self.state.borrow_mut();
            s.length = 0.0;
            s.end_set = false;
            s.cycle = None;
            s.drum_switch.step(SwitchEvent::Settle);
            let cue = if pre != 0.0 {
                Cue::CountIn {
                    at: 0.0,
                    beats: pre,
                }
            } else {
                Cue::Now
            };
            s.enter(Transport::Recording(Pass::new(tracks, cue, bar)));
        }
        self.start_timer().await?;
        {
            let mut s = self.state.borrow_mut();
            s.beat = if pre != 0.0 {
                -pre - s.config.lead * tempo / 60.0
            } else {
                0.0
            };
            s.sched.click_next = -pre;
            // The drums start on beat 0, just after the scheduler's cursor.
            s.sched.ahead = min(s.beat, -1e-9);
        }
        self.clicks().await
    }
    /// The song length the drums set: with no layers, the drums' own (the
    /// selected pattern in bars, or the chain); with layers, a Song-mode
    /// chain longer than the song grows it. Moves the transport as
    /// `set_length` does when the length changes. Not while a take records
    /// (its geometry waits for it to end). True when the length changed.
    async fn fit_drums(&self) -> Result<bool> {
        if self.state.borrow().recording() {
            return Ok(false);
        }
        self.fit_drums_now().await
    }
    /// The shortest song a first take over drums alone makes: their loop
    /// (the selected pattern in whole bars) in Pattern mode when they have
    /// a beat; 0 otherwise (Song mode's chain is the song already).
    async fn drum_floor(&self) -> Result<f64> {
        let looped = {
            let s = self.state.borrow();
            s.layers.is_empty()
                && s.drums
                    .as_ref()
                    .is_some_and(|m| m.mode == drum_machine::Mode::Pattern && m.has_beat())
        };
        if !looped {
            return Ok(0.0);
        }
        let bar = self.bar().await?;
        let s = self.state.borrow();
        Ok(s.drums.as_ref().map_or(0.0, |m| m.length_beats(bar)))
    }
    /// [`Self::fit_drums`] as a take ends (its pass is still open).
    async fn fit_drums_now(&self) -> Result<bool> {
        if self.state.borrow().drums.is_none() {
            return Ok(false);
        }
        let bar = self.bar().await?;
        let target = {
            let s = self.state.borrow();
            let Some(m) = s.drums.as_ref() else {
                return Ok(false);
            };
            if s.layers.is_empty() && !s.end_set {
                let stopped = matches!(s.mode(), Mode::Empty | Mode::Paused);
                let drums = match s.drum_switch {
                    _ if stopped && m.is_blank() => 0.0,
                    // A pattern still playing until the loop's end keeps its length.
                    DrumSwitch::Queued {
                        from, resize: true, ..
                    } => {
                        let mut playing = (**m).clone();
                        playing.selected = from;
                        playing.length_beats(bar)
                    }
                    _ => m.length_beats(bar),
                };
                max(drums, s.cycle.map_or(0.0, |cycle| cycle.end))
            } else if m.mode == drum_machine::Mode::Song {
                max(s.length, m.length_beats(bar))
            } else {
                s.length
            }
        };
        if target == self.state.borrow().length {
            return Ok(false);
        }
        let place = self.leave_place().await?;
        self.state.borrow_mut().length = target;
        self.fix_cycle().await?;
        self.state.borrow_mut().rebuild();
        self.take_place(place).await?;
        self.state.borrow_mut().last_published = -1.0;
        Ok(true)
    }
    /// The next bar line after transport beat `t`, as a transport beat
    /// (the loop's end when that comes first, or with `wrap`, the loop's
    /// end itself).
    fn next_drum_bar(&self, t: f64, bar: f64, wrap: bool) -> f64 {
        let s = self.state.borrow();
        let len = s.loop_len();
        if s.length == 0.0 || len <= 0.0 {
            return ((t / bar + 1e-9).floor() + 1.0) * bar;
        }
        let k = (t / len).floor();
        let end = (k + 1.0) * len;
        if wrap && s.looping {
            return end;
        }
        let song = s.loop_lo() + t - k * len;
        let line = ((song / bar + 1e-9).floor() + 1.0) * bar;
        min(end, t + (line - song))
    }
    /// A drum edit (`Command::Drum`).
    async fn drum(&self, edit: DrumEdit, gesture: Option<u64>) -> Result<Option<f64>> {
        if let DrumEdit::RecordHit {
            pad,
            velocity,
            quantize,
            strength,
            erase,
        } = edit
        {
            return self
                .drum_record(pad, velocity, quantize, strength, erase, gesture)
                .await;
        }
        let (applied, before, fader_only) = {
            let mut s = self.state.borrow_mut();
            let fader_only = s.drums.is_some()
                && s.batch == Batch::Closed
                && matches!(&edit, DrumEdit::SetStrip { change } if s.live_mixer || (change.mute.is_none() && change.solo.is_none()));
            let mut machine = s.drums.as_deref().cloned().unwrap_or_default();
            machine.refit(s.meter.unwrap_or_default().steps());
            let before = machine.selected;
            // The drums' Mute and Solo are as a track's: not an undo step of their
            // own (a step's snapshot holds them, as it holds the tracks'). Level and
            // pan, and the strip's first edit (which makes the drums), are steps.
            let latch_only = s.drums.is_some()
                && (matches!(&edit, DrumEdit::SetStrip { change } if change.level.is_none() && change.pan.is_none())
                    || matches!(&edit, DrumEdit::KeepKit { .. }));
            let Some(applied) = machine.apply(&edit) else {
                return Ok(None);
            };
            if !latch_only {
                s.remember_drum(gesture);
            }
            s.drums = Some(Box::new(machine));
            s.enter_paused_if_empty();
            (applied, before, fader_only)
        };
        // Gain and pan glide on the drum bus. They never move a beat or
        // change note ownership. Rewinding here cuts held notes mid-drag.
        if fader_only {
            self.publish(String::new()).await?;
            self.changed_notice().await?;
            return Ok(Some(applied.slot.map_or(-1.0, f64::from)));
        }
        // Pattern mode: a pattern chosen while playing waits for its bar
        // line (with the drums alone, for the loop's end).
        let queue = {
            let s = self.state.borrow();
            let m = s.drums.as_ref().unwrap();
            let running = s.timer.is_some()
                && !s.waiting()
                && match s.mode() {
                    Mode::Playing | Mode::Overdubbing => s.length > 0.0,
                    Mode::Recording => true,
                    _ => false,
                };
            matches!(edit, DrumEdit::Select { .. } | DrumEdit::PlaceReference { .. })
                && m.mode == drum_machine::Mode::Pattern
                && running
                && m.selected != before
        };
        if queue {
            self.catch_up().await?;
            let bar = self.bar().await?;
            let resize = {
                let s = self.state.borrow();
                s.layers.is_empty() && !s.recording()
            };
            let beat = self.state.borrow().beat;
            let at = self.next_drum_bar(beat, bar, resize);
            let mut s = self.state.borrow_mut();
            let selected = s.drums.as_ref().unwrap().selected;
            s.drum_switch.step(SwitchEvent::Select {
                before,
                selected,
                at,
                resize,
            });
        } else if matches!(edit, DrumEdit::Select { .. } | DrumEdit::SetMode { .. } | DrumEdit::PlaceReference { .. }) {
            self.state.borrow_mut().drum_switch.step(SwitchEvent::Settle);
        }
        if !self.state.borrow().recording() {
            self.fit_drums().await?;
        }
        self.changed().await?;
        Ok(Some(applied.slot.map_or(-1.0, f64::from)))
    }
    /// A pad hit recorded live (`DrumEdit::RecordHit`), at the command's
    /// moment, into the pattern playing then.
    async fn drum_record(
        &self,
        pad: u8,
        velocity: f64,
        quantize: drum_machine::Quantize,
        strength: f64,
        erase: bool,
        gesture: Option<u64>,
    ) -> Result<Option<f64>> {
        let Some(voice) = drum_machine::voice_for_pad(pad) else {
            return Ok(None);
        };
        let running = |s: &State| {
            s.timer.is_some()
                && !s.waiting()
                && match s.mode() {
                    Mode::Playing | Mode::Overdubbing => s.length > 0.0,
                    Mode::Recording => true,
                    _ => false,
                }
        };
        if !running(&self.state.borrow()) {
            return Ok(None);
        }
        // Bring the transport to now (it may stop after an interruption).
        self.advance().await?;
        if !running(&self.state.borrow()) {
            return Ok(None);
        }
        let late = self.lateness(self.moment).await?;
        let bar = self.bar().await?;
        let recorded = {
            let mut s = self.state.borrow_mut();
            let t = s.beat - late;
            let (song, base, cycle) = s.drum_frame(t);
            if s.counting() || (s.length == 0.0 && song < 0.0) {
                return Ok(None);
            }
            let play = s.drum_playback(bar, base, cycle);
            let mut machine = s.drums.as_deref().cloned().unwrap_or_default();
            machine.refit(s.meter.unwrap_or_default().steps());
            let Some(rec) =
                machine.record_hit(voice, song, velocity, quantize, strength, erase, &play)
            else {
                return Ok(None);
            };
            if s.drums.as_deref() == Some(&machine) {
                return Ok(None);
            }
            s.remember_drum(gesture);
            s.drums = Some(Box::new(machine));
            if !erase {
                // The pad sounded it: this pass does not play it again.
                s.drum_played
                    .push((voice, rec.slot, rec.step, t + rec.beat - song));
            }
            rec
        };
        if erase {
            self.changed().await?;
        } else {
            // A new step changes nothing already scheduled: no resync.
            let batched = {
                let mut s = self.state.borrow_mut();
                match &mut s.batch {
                    Batch::Open { dirty, .. } => {
                        *dirty = true;
                        true
                    }
                    Batch::Closed => false,
                }
            };
            if !batched {
                self.publish(String::new()).await?;
                self.changed_notice().await?;
            }
        }
        Ok(Some(recorded.step as f64))
    }
    /// Hold or let go of Fill (`Command::DrumFill`).
    async fn drum_fill(&self, on: bool) -> Result<()> {
        if self.state.borrow().drum_fill == on {
            return Ok(());
        }
        self.state.borrow_mut().drum_fill = on;
        if self.state.borrow().drums.is_none() {
            return Ok(());
        }
        let running = {
            let s = self.state.borrow();
            s.running() || (s.mode() == Mode::Recording && s.timer.is_some() && !s.waiting())
        };
        if running {
            self.catch_up().await?;
            self.sync_held(None, None).await?;
        }
        self.publish(String::new()).await
    }
    /// A take that cannot record anything is refused: the transport goes
    /// back to the phase it was in before Record, and the player is told.
    async fn refuse_take(&self, before: Transport, beat: f64) -> Result<()> {
        if matches!(before, Transport::Playing) {
            // An overdub begun from Playing restarted nothing.
            self.state.borrow_mut().enter(Transport::Playing);
        } else {
            self.cancel_timer().await?;
            self.release().await?;
            let mut s = self.state.borrow_mut();
            s.beat = beat;
            s.enter(before);
        }
        self.state.borrow_mut().last_published = -1.0;
        self.publish(TAKE_REFUSED.into()).await
    }
    /// Start the record target's audio take at the current transport beat.
    /// False when the target records audio and the host could not start a
    /// take (0: its notice says why); true otherwise.
    async fn begin_audio(&self) -> Result<bool> {
        let needed = {
            let s = self.state.borrow();
            s.records_audio() && s.pass().is_some_and(|p| p.audio.is_none())
        };
        if !needed {
            return Ok(true);
        }
        let now = self.clock().await?;
        let (track, active, beat, last) = {
            let s = self.state.borrow();
            (
                s.audio_target().unwrap_or(s.armed),
                s.timer.is_some() && !s.waiting(),
                s.beat,
                s.last_time,
            )
        };
        let beat = if active && now > last {
            beat + (now - last) * self.tempo().await? / 60.0
        } else {
            beat
        };
        let number = self
            .number(Effect::AudioRecord {
                track,
                beat,
                when: now,
            })
            .await?;
        // 0: the host could not start a take (its notice says why). A
        // two-target recording carries on with its notes, so no layer
        // names a take that never started.
        if number == 0.0 {
            return Ok(false);
        }
        if !(number >= 1.0 && number.fract() == 0.0 && number <= MAX_SAFE_TAKE) {
            return Err(HostError::InvalidReply);
        }
        if let Some(pass) = self.state.borrow_mut().transport.pass_mut() {
            pass.audio = Some(RecAudio {
                id: format!("take-{}", number as u64),
                beat,
                track,
            });
        }
        Ok(true)
    }
    /// End the current audio take, if any, now.
    async fn end_audio(&self) -> Result<()> {
        let open = self
            .state
            .borrow_mut()
            .transport
            .pass_mut()
            .and_then(|p| p.audio.take());
        if open.is_none() {
            return Ok(());
        }
        let now = self.clock().await?;
        self.unit(Effect::AudioStop { when: now }).await
    }
    async fn cut(&self) -> Result<()> {
        let (changed, merged) = {
            let mut s = self.state.borrow_mut();
            let length = s.loop_len();
            let next = (s.beat / length).floor();
            let Some(pass) = s.transport.pass_mut() else {
                return Ok(());
            };
            let ended = pass.cycle;
            let boundary = (ended + 1.0) * length;
            pass.cycled = true;
            pass.cycle = next;
            let last_wheel = pass.wheels.last().copied();
            // A key struck a hair before the wrap and still down is most
            // likely the next pass's downbeat: its release says.
            let held = std::mem::take(&mut s.input.items);
            let (early, held): (Vec<_>, Vec<_>) =
                held.into_iter().partition(|e| boundary - e.value.beat < EARLY);
            s.input.items = held;
            s.close_input_at(boundary, Some(ended * length));
            s.input.items = early;
            let before = s.save();
            let end = s.loop_lo() + length;
            let held = s.held_moves(s.loop_lo());
            let mut moved = s.pass().is_some_and(|p| !p.moves.is_empty());
            // Audio always becomes a take. MIDI follows the cycle policy.
            let audio = s.add_audio_layer(end, ended, true);
            let draft = std::mem::take(&mut s.draft);
            let notes = !draft.is_empty();
            let merges = s.merges_passes();
            if notes {
                if merges {
                    s.merge_pass(draft, Some(end));
                } else {
                    s.add_layer(draft, true, Some(end));
                }
            } else {
                moved = s.lay_moves_on_parts(end);
            }
            s.keep_bass(boundary, notes, Some(end), !merges);
            let lo = s.loop_lo();
            if let Some(pass) = s.transport.pass_mut() {
                pass.early.clear();
                pass.wheels.clear();
                if let Some(p) = last_wheel { pass.wheels.push(WheelPoint {beat: lo, ..p}); }
                pass.moves = held;
                pass.noted |= audio || notes;
            }
            if audio || notes || moved {
                if s.steps_per_pass() {
                    s.remember("pass", Some(before));
                } else {
                    s.step_once(Some(before));
                }
                s.rebuild();
            }
            (audio || notes || moved, notes && merges)
        };
        // Merged notes sound from this pass on.
        if merged && self.state.borrow().running() {
            self.sync_held(None, None).await?;
        }
        if changed {
            self.changed_notice().await?;
        }
        let mut s = self.state.borrow_mut();
        let lo = s.loop_lo();
        if let Some(pass) = s.transport.pass_mut() {
            pass.start = lo;
        }
        Ok(())
    }
    async fn commit(&self) -> Result<bool> {
        if self.state.borrow().counting() {
            // The take has not begun. A negative count-in beat must not wrap
            // to the end of the cycle and create an audio part.
            self.end_audio().await?;
            return Ok(false);
        }
        let tape = self.state.borrow().linear();
        let held_end = self.held_end().await?;
        let (before, was, audio_end) = {
            let mut s = self.state.borrow_mut();
            let began = s.lap_start();
            s.close_input_at(held_end, began);
            let audio = s.pass().is_some_and(|p| p.audio.is_some());
            // Where the final audio pass ends, before a first recording sets
            // the length (and so the wrap).
            let end = if s.length == 0.0 || !s.looping {
                s.beat
            } else {
                s.real(s.beat)
            };
            let moved = s.pass().is_some_and(|p| !p.moves.is_empty());
            (
                (!s.draft.is_empty() || tape || audio || moved)
                    .then(|| (!s.pass().is_some_and(|p| p.stepped)).then(|| s.save()))
                    .flatten(),
                s.length,
                audio.then_some(end),
            )
        };
        let mut audio_end = audio_end;
        if self.state.borrow().length == 0.0 {
            let first_audio = audio_end.is_some_and(|end| end - 1.0 / 64.0 > 0.0);
            if !self.state.borrow().draft.is_empty() || first_audio {
                let beat = self.state.borrow().beat;
                let (mut length, mut graced) = self.first_length(beat, first_audio).await?;
                // Over drums alone (Pattern mode): the song is at least
                // their loop, the drums repeating to fill the bars past it.
                let floor = self.drum_floor().await?;
                if floor > length {
                    length = min(MAX_BEATS, max(floor, self.bar_length(beat).await?));
                    graced = false;
                }
                let mut s = self.state.borrow_mut();
                s.length = length;
                if graced {
                    // A stop just past a barline ends the take there: what
                    // was played after it is clipped away.
                    s.draft.retain(|note| note.beat < length - 1e-9);
                }
                for note in &mut s.draft {
                    note.duration = min(note.duration, length - note.beat);
                }
                audio_end = audio_end.map(|end| min(end, length));
            }
        } else if tape {
            let reach = {
                let s = self.state.borrow();
                s.draft
                    .iter()
                    .fold(s.beat, |at, n| max(at, n.beat + n.duration))
            };
            if reach > self.state.borrow().length + 1e-9 {
                let length = min(MAX_BEATS, self.bar_length(reach).await?);
                self.state.borrow_mut().length = length;
            }
        }
        // The grace window matters only after a pass was kept as a take
        // (asked of the host only then).
        let taken = {
            let s = self.state.borrow();
            matches!(&s.transport, Transport::Overdubbing(p)
                if s.looping && p.runs.iter().any(|r| r.group != 0.0))
        };
        let grace = if taken {
            loop_format::stop_grace(self.tempo().await?)
        } else {
            0.0
        };
        let (added, takes) = {
            let mut s = self.state.borrow_mut();
            // A stop just after the cycle wraps (within the grace window)
            // ends the recording at the wrap: the sliver pass would be a
            // take of near-silence that replaces the good one, so it is
            // dropped and the previous pass's take stays active. Merged
            // MIDI passes replace nothing, so their notes are kept.
            let pass_end = if s.length == 0.0 || !s.looping {
                s.beat
            } else {
                s.real(s.beat)
            };
            let (pass_start, cycled, pass_cycle) = s
                .pass()
                .map_or((0.0, false, 0.0), |p| (p.start, p.cycled, p.cycle));
            let sliver = taken && pass_end - max(0.0, pass_start) <= grace + 1e-9;
            // A recording that ran through the cycle's wrap keeps the
            // cycle's span; otherwise the part ends at its last note.
            let part_end = cycled.then(|| s.loop_lo() + s.loop_len());
            let mut added = !s.draft.is_empty();
            if added {
                let draft = std::mem::take(&mut s.draft);
                if s.merges_passes() {
                    s.merge_pass(draft, part_end);
                } else {
                    let take = s.pass().is_some_and(|p| p.runs[s.armed].group != 0.0);
                    if take && sliver {
                        added = false;
                        let early = s.transport.pass_mut().map(|p| std::mem::take(&mut p.early));
                        for note in early.into_iter().flatten() {
                            s.record_note_before_pass(note);
                        }
                    } else {
                        s.add_layer(draft, take, part_end);
                    }
                }
            }
            s.keep_bass(held_end, added, part_end, false);
            if let Some(end) = audio_end {
                let track = s
                    .pass()
                    .and_then(|p| p.audio.as_ref())
                    .map_or(s.armed, |rec| rec.track);
                let take = s.pass().is_some_and(|p| p.runs[track].group != 0.0);
                if !(take && sliver) {
                    added |= s.add_audio_layer(end, pass_cycle, take);
                }
            }
            let noted = added || s.pass().is_some_and(|p| p.noted);
            // A pass that only turned knobs (or one a part did not take
            // them from) moves the parts already there.
            if !sliver && s.lay_moves_on_parts(pass_end) {
                added = true;
            }
            if added || s.length != was {
                s.step_once(before);
            }
            let takes = s.settle();
            s.step_moves(noted);
            let left = s.leave_controls();
            s.draft.clear();
            (added || left, takes)
        };
        self.end_audio().await?;
        Ok(added || takes)
    }
    async fn finish(&self, message: String) -> Result<()> {
        if !self.state.borrow().recording() {
            return Ok(());
        }
        if self.state.borrow().waiting() {
            return self.stop(String::new()).await;
        }
        self.advance().await?;
        if !self.state.borrow().recording() {
            return Ok(());
        }
        let counting = {
            let s = self.state.borrow();
            s.mode() == Mode::Overdubbing && s.counting()
        };
        let was = self.state.borrow().length;
        let added = self.commit().await?;
        if !self.state.borrow().has_music() {
            return self.empty(message, true).await;
        }
        if counting {
            self.catch_up().await?;
            let at = self.state.borrow().count_to().unwrap();
            self.jump(at).await?;
        }
        // A first take over drums that kept nothing: the drums' song (and
        // a chain edited during the take grows the song now).
        self.fit_drums_now().await?;
        self.state.borrow_mut().rebuild();
        if self.state.borrow().mode() == Mode::Recording {
            self.release().await?;
            // The loop starts again at song beat 0, where the take's end
            // (transport beat `length`) is: the drums play on through it.
            {
                let mut s = self.state.borrow_mut();
                let by = -s.length;
                s.rebase_drums(by);
            }
            self.restart(0.0, 0.0).await?;
        } else {
            {
                let mut s = self.state.borrow_mut();
                if !s.looping {
                    s.beat = min(s.beat, s.length);
                }
            }
            self.sync_held(None, None).await?;
        }
        self.state.borrow_mut().enter_playing();
        self.publish(message).await?;
        if added || self.state.borrow().length != was {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn play(&self, when: Option<f64>) -> Result<()> {
        // Play while recording does nothing (Stop or Record ends a take):
        // it never drops a pass and its open audio take. A song with
        // nothing to play (no notes, drums without a step) stays put.
        if !self.state.borrow().playable() || self.state.borrow().recording() {
            return Ok(());
        }
        if self.state.borrow().length == 0.0 {
            self.fit_drums().await?;
        }
        let pending = self.state.borrow().launch;
        if let Some(time) = when {
            if !time.is_finite() || (self.state.borrow().mode() == Mode::Playing && pending.is_none()) {
                return Ok(());
            }
        }
        self.release().await?;
        let at = pending.map_or_else(|| self.resume_at(), |l| l.resume);
        {
            let mut s = self.state.borrow_mut();
            s.enter(Transport::Playing);
            s.launch = when.map(|when| Launch { when, resume: at, queued: false });
            if when.is_some() {
                s.beat = at;
                s.sched.ahead = at;
                s.rate_trim = 0.0;
            }
        }
        self.start_timer().await?;
        if when.is_some() {
            self.advance().await?;
        } else {
            self.restart(at, 0.0).await?;
        }
        self.publish(String::new()).await
    }
    async fn stop(&self, message: String) -> Result<()> {
        let mut changed = false;
        if self.state.borrow().recording() {
            let was = self.state.borrow().length;
            if self.commit().await? || self.state.borrow().length != was {
                self.state.borrow_mut().rebuild();
                changed = true;
            }
        }
        let empty = {
            let s = self.state.borrow();
            !s.has_content() && s.length != 0.0
        };
        if empty {
            return self.empty(message, true).await;
        }
        {
            let mut s = self.state.borrow_mut();
            if s.counting() {
                s.beat = s.count_to().unwrap();
            }
            if let Some(l) = s.launch {
                s.beat = l.resume;
            }
            s.enter_stopped();
        }
        self.cancel_timer().await?;
        self.release().await?;
        // A first take over drums that kept nothing leaves the drums' song.
        if self.state.borrow().layers.is_empty() && self.fit_drums().await? {
            changed = true;
        }
        self.publish(message).await?;
        if changed {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn restore(&self, saved: Saved, message: String) -> Result<()> {
        let resized = {
            let s = self.state.borrow();
            (saved.length, saved.cycle, saved.meter) != (s.length, s.cycle, s.meter)
        };
        let unfitted = saved.unfitted;
        let from = if resized {
            Some(self.leave_place().await?)
        } else {
            None
        };
        {
            let mut s = self.state.borrow_mut();
            s.layers = saved.layers;
            s.length = saved.length;
            s.end_set = saved.end_set;
            s.quant = saved.quant;
            s.strength = saved.strength;
            s.strength_gesture = None;
            s.shape_gesture = None;
            if saved.names.len() == s.names.len() {
                s.names = saved.names;
            }
            let now = std::mem::replace(&mut s.racks, saved.racks);
            s.racks.keep_shared_mutes(&now);
            s.rack_gesture = None;
            if saved.kinds.len() == s.kinds.len() {
                s.kinds = saved.kinds;
                s.fix_targets();
            }
            if s.config.variable_tracks {
                // A track this step brings back returns with its own
                // settings; one it takes away goes back to empty.
                // A step that moved tracks puts every moved track's own
                // settings back too, and the record target with them.
                let now = saved.shifted.map_or(s.in_use, |k| k.min(s.in_use));
                if saved.shifted.is_some() {
                    s.armed = saved.armed;
                    s.with_audio = saved.with_audio;
                }
                for (t, strip) in saved.strips.into_iter().enumerate().skip(now) {
                    s.muted[t] = strip.muted;
                    s.soloed[t] = strip.soloed;
                    s.inst[t] = strip.inst;
                    if !strip.sound.is_empty() || s.sound.is_some() {
                        let tracks = s.config.tracks;
                        let sound = s.sound.get_or_insert_with(Default::default);
                        sound.tracks.resize(tracks, loop_format::TrackSound::default());
                        sound.tracks[t] = strip.sound;
                    }
                }
                s.use_tracks(saved.tracks);
            }
            if let Some(voice) = saved.recall_voice {
                s.set_recall_voice(*voice);
            }
            // The step's identities, after use_tracks: an undo brings a
            // removed track back as itself, a redo its replacement.
            if saved.ids.len() == s.ids.len() {
                s.ids = saved.ids;
            }
            s.cycle = saved.cycle;
            s.meter = saved.meter;
            // The drums' Mute and Solo stay as they are, as a track's do (they are
            // no undo step: Command::Drum SetStrip).
            let latches = s.drums.as_ref().map(|m| (m.strip.mute, m.strip.solo));
            s.drums = saved.drums;
            if let (Some((mute, solo)), Some(m)) = (latches, s.drums.as_mut()) {
                m.strip.mute = mute;
                m.strip.solo = solo;
            }
            s.drum_switch.step(SwitchEvent::Settle);
            s.drum_gesture = None;
        }
        self.fix_cycle().await?;
        if !self.state.borrow().has_music() {
            return self.empty(message, true).await;
        }
        {
            let mut s = self.state.borrow_mut();
            s.enter_paused_if_empty();
            s.rebuild();
        }
        if let Some(place) = from {
            self.take_place(place).await?;
        }
        if unfitted {
            self.fit_drums().await?;
        }
        if self.state.borrow().running() {
            self.sync_held(None, None).await?;
        }
        self.state.borrow_mut().last_published = -1.0;
        self.publish(message).await?;
        self.changed_notice().await
    }
    /// Undo the step on top; without one, nothing changes. During a
    /// recording the pass ends as Stop would end it and what it kept is
    /// undone at once, so Redo brings the take back.
    async fn undo(&self) -> Result<()> {
        let recording = {
            let mut s = self.state.borrow_mut();
            let first = s.mode() == Mode::Recording;
            s.transport.pass_mut().map(|pass| {
                pass.undone = true;
                (first, pass.mark)
            })
        };
        let Some((first, mark)) = recording else {
            return self.step_history(false, None).await;
        };
        let said = if first {
            self.stop(String::new()).await?;
            "Take undone."
        } else {
            // The song plays on under an undone overdub.
            self.finish(String::new()).await?;
            "Overdub undone."
        };
        // The take's step, and whatever was changed after it as it recorded.
        let steps = {
            let s = self.state.borrow();
            let take = |h: &History| matches!(h.kind, "pass" | "turn") && h.serial >= mark;
            s.undos.iter().rev().position(take).map_or(0, |i| i + 1)
        };
        for _ in 0..steps {
            self.step_history(false, Some(said)).await?;
        }
        if steps == 0 {
            self.publish(said.into()).await?;
        }
        if first && !self.state.borrow().running() {
            self.state.borrow_mut().beat = 0.0;
            self.publish(said.into()).await?;
        }
        Ok(())
    }
    async fn redo(&self) -> Result<()> {
        if self.state.borrow().recording() {
            return Ok(());
        }
        self.step_history(true, None).await
    }
    /// Take the step on top of the history (`redo`: of what was undone) back:
    /// the song as the step holds it, the settings it changed left for the
    /// host to apply, and the step itself kept the other way round.
    async fn step_history(&self, redo: bool, said: Option<&str>) -> Result<()> {
        let (state, kind) = {
            let mut s = self.state.borrow_mut();
            // What was still to be said was about the song before this.
            s.unsaid = None;
            let from = if redo { &mut s.redos } else { &mut s.undos };
            let Some(step) = from.pop() else {
                return Ok(());
            };
            if let Some(setting) = &step.setting {
                let settings = s.settings_of(setting, redo);
                s.to_apply.extend(settings);
            }
            let now = step.state.as_ref().map(|state| {
                let mut now = s.save();
                now.shifted = state.shifted;
                now.recall_voice = state.recall_voice.as_ref().map(|v| s.recall_voice(v.track));
                now
            });
            let mut back = History::new(step.kind, now);
            back.setting = step.setting;
            let to = if redo { &mut s.undos } else { &mut s.redos };
            to.push(back);
            s.trim();
            (step.state, step.kind)
        };
        let said = said.unwrap_or(match (kind, redo) {
            ("pass", false) => "Last layer undone.",
            ("pass", true) => "Layer redone.",
            (_, false) => "Undone.",
            (_, true) => "Redone.",
        });
        match state {
            Some(state) => self.restore(state, said.into()).await,
            None => self.publish(said.into()).await,
        }
    }
    async fn wipe(&self, keep_ruler_range: bool) -> Result<()> {
        self.end_audio().await?;
        self.cancel_timer().await?;
        self.release().await?;
        let mut s = self.state.borrow_mut();
        s.layers.clear();
        s.draft.clear();
        s.input.clear();
        s.events.clear();
        s.invalidate();
        if !keep_ruler_range || !s.has_ruler_range() {
            s.length = 0.0;
            s.end_set = false;
            s.cycle = None;
        }
        s.beat = 0.0;
        // The drums stay (Clear takes them first): a song of drums alone.
        s.enter_stopped();
        s.drum_switch.step(SwitchEvent::Settle);
        s.drum_played.clear();
        Ok(())
    }
    /// The song has no music left: it stops at its start. Cancelling or
    /// undoing a take keeps the end or loop set on the ruler, ready for
    /// another pass (`keep_ruler_range`). Deleting the last of the music
    /// takes them with it (at a batch's end, when nothing came back by then);
    /// Undo brings both back.
    async fn empty(&self, message: String, keep_ruler_range: bool) -> Result<()> {
        let batched = match &mut self.state.borrow_mut().batch {
            Batch::Open { emptied, .. } => {
                *emptied |= !keep_ruler_range;
                true
            }
            Batch::Closed => false,
        };
        self.wipe(keep_ruler_range || batched).await?;
        self.fit_drums().await?;
        {
            let mut s = self.state.borrow_mut();
            if let Batch::Open { dirty, .. } = &mut s.batch {
                *dirty = true;
                return Ok(());
            }
        }
        self.publish(message).await?;
        self.changed_notice().await
    }
    /// Take everything out of the song, as one step: its parts and drums,
    /// its tracks but the first (which keeps its instrument and sound), their
    /// names, effects, Mute and Solo. A take still recording is kept first,
    /// so undo reaches it too.
    async fn clear(&self) -> Result<()> {
        if self.state.borrow().recording() {
            self.stop(String::new()).await?;
        }
        if self.state.borrow().is_clear() {
            return self.publish(String::new()).await;
        }
        {
            let mut s = self.state.borrow_mut();
            let mut before = s.save();
            // Every track comes back with its own settings.
            before.shifted = Some(0);
            s.remember("clear", Some(before));
        }
        self.clear_out().await?;
        self.publish("Song cleared.".into()).await?;
        self.changed_notice().await
    }
    /// An empty song with a history of its own: nothing before it can be
    /// undone.
    async fn new_song(&self) -> Result<()> {
        let had = self.state.borrow().has_content();
        self.clear_out().await?;
        {
            let mut s = self.state.borrow_mut();
            s.kinds[0] = TrackKind::Midi;
            s.fix_targets();
            s.forget_history();
        }
        self.publish(String::new()).await?;
        if had {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn clear_out(&self) -> Result<()> {
        {
            let mut s = self.state.borrow_mut();
            s.drums = None;
            s.drum_fill = false;
            s.drum_gesture = None;
        }
        self.wipe(false).await?;
        let mut s = self.state.borrow_mut();
        // One track is left, named by default.
        if s.config.variable_tracks {
            s.use_tracks(1);
        }
        let tracks = s.config.tracks;
        s.muted = vec![false; tracks];
        s.soloed = vec![false; tracks];
        s.quant = vec![0.0; tracks];
        s.strength = vec![1.0; tracks];
        s.meter = None;
        s.names.iter_mut().for_each(|n| *n = None);
        s.racks = loop_format::SongRacks {
            tracks: vec![None; tracks],
            ..Default::default()
        };
        s.rack_gesture = None;
        Ok(())
    }
    async fn record_targets(&self, midi: Option<f64>, audio: Option<f64>) -> Result<bool> {
        let targets = {
            let s = self.state.borrow();
            let midi = midi.map(|t| s.track(t).filter(|&t| !s.kinds[t].is_audio()));
            let audio = audio.map(|t| {
                s.track(t)
                    .filter(|&t| s.kinds[t].is_audio() && s.config.audio)
            });
            match (midi, audio) {
                (Some(None), _) | (_, Some(None)) | (None, None) => None,
                (midi, audio) => (!s.recording()).then_some((midi.flatten(), audio.flatten())),
            }
        };
        let Some((midi, audio)) = targets else {
            return Ok(false);
        };
        {
            let mut s = self.state.borrow_mut();
            s.armed = midi.or(audio).unwrap();
            s.with_audio = midi.and(audio);
        }
        for track in [midi, audio].into_iter().flatten() {
            self.unmute(track).await?;
        }
        self.publish(String::new()).await?;
        Ok(true)
    }
    async fn arm(&self, track: f64) -> Result<()> {
        let Some(track) = self.state.borrow().track(track) else {
            return Ok(());
        };
        // Leaving a two-target recording changes its targets too.
        let change = {
            let s = self.state.borrow();
            track != s.armed || s.with_audio_target().is_some()
        };
        // Arming another track while a first take counts in or waits for
        // its first note moves the input target with it:
        // when audio is recorded before or after, the lead-in starts again
        // on the new targets, so its take is the new track's, never left
        // open on the old one.
        let lead_in = {
            let s = self.state.borrow();
            let records_audio_on = |armed: usize| {
                s.config.audio
                    && (s.kinds[armed].is_audio() || (armed == s.armed && s.with_audio.is_some()))
            };
            change
                && s.mode() == Mode::Recording
                && (s.waiting() || s.counting())
                && (records_audio_on(s.armed) || records_audio_on(track))
        };
        if lead_in {
            self.stop(String::new()).await?;
            {
                let mut s = self.state.borrow_mut();
                s.armed = track;
                s.with_audio = None;
            }
            self.unmute(track).await?;
            return self.record().await;
        }
        let first_pass = {
            let s = self.state.borrow();
            change && s.mode() == Mode::Recording && !s.waiting() && !s.counting()
        };
        let committed = if first_pass {
            // A draft belongs to the track that received it. Establish that
            // first loop before changing target, keeping the running beat and
            // clock instead of finish()'s initial-recording rewind.
            self.catch_up().await?;
            let committed = self.commit().await?;
            let mut s = self.state.borrow_mut();
            if !s.layers.is_empty() {
                s.rebuild();
                // The first take is the song now: what follows is an
                // overdub, a new pass of the same recording session.
                let tracks = s.config.tracks;
                let bar = s.pass().map_or(4.0, |p| p.bar);
                let mut pass = Pass::new(tracks, Cue::Now, bar);
                pass.start = s.real(s.beat);
                pass.cycle = (s.beat / s.loop_len()).floor();
                s.enter(Transport::Overdubbing(pass));
            }
            committed
        } else {
            false
        };
        let flip = {
            let s = self.state.borrow();
            !first_pass && change && s.mode() == Mode::Overdubbing
        };
        if flip {
            self.finish(String::new()).await?;
        }
        {
            let mut s = self.state.borrow_mut();
            s.armed = track;
            s.with_audio = None;
        }
        self.unmute(track).await?;
        if first_pass && self.state.borrow().mode() == Mode::Overdubbing {
            self.begin_audio().await?;
        }
        if committed {
            self.sync_held(None, None).await?;
        }
        if flip && self.state.borrow().mode() == Mode::Playing {
            self.record().await
        } else {
            self.publish(String::new()).await?;
            if committed {
                self.changed_notice().await?;
            }
            Ok(())
        }
    }
    /// A track about to record is heard: an undo step, as a hand's own
    /// unmute is.
    async fn unmute(&self, track: usize) -> Result<()> {
        if !self.state.borrow().muted[track] {
            return Ok(());
        }
        let change = Change {
            track: Some(track),
            before: Setting::Mute(true),
            after: Setting::Mute(false),
        };
        let at = f64::NEG_INFINITY;
        self.state.borrow_mut().remember_settings(vec![change], None, at);
        self.mute(track as f64, false).await
    }
    async fn mute(&self, track: f64, on: bool) -> Result<()> {
        let Some(track) = self.state.borrow().track(track) else {
            return Ok(());
        };
        {
            let mut s = self.state.borrow_mut();
            if s.muted[track] == on {
                return Ok(());
            }
            s.muted[track] = on;
            s.reach(track + 1);
            if !s.live_mixer {
                s.rebuild();
            }
        }
        if !self.state.borrow().live_mixer && self.state.borrow().running() {
            self.sync_held(None, None).await?;
        }
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn solo(&self, track: f64, on: bool) -> Result<()> {
        let Some(track) = self.state.borrow().track(track) else {
            return Ok(());
        };
        {
            let mut s = self.state.borrow_mut();
            if s.soloed[track] == on {
                return Ok(());
            }
            s.soloed[track] = on;
            s.reach(track + 1);
            if !s.live_mixer {
                s.rebuild();
            }
        }
        if !self.state.borrow().live_mixer && self.state.borrow().running() {
            self.sync_held(None, None).await?;
        }
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn clear_track(&self, track: f64) -> Result<()> {
        if self.state.borrow().track(track).is_none() {
            return Ok(());
        }
        let keep: Vec<_> = self
            .state
            .borrow()
            .layers
            .iter()
            .filter(|l| l.track != track)
            .cloned()
            .collect();
        if keep.len() == self.state.borrow().layers.len() {
            return Ok(());
        }
        {
            let mut s = self.state.borrow_mut();
            s.remember("clearTrack", None);
            s.layers = keep;
        }
        self.parts_removed().await
    }
    /// Parts were deleted: the song plays on with what is left, its drums
    /// alone perhaps. With nothing left it is empty, and stops.
    async fn parts_removed(&self) -> Result<()> {
        let empty = {
            let s = self.state.borrow();
            !s.has_music() && s.mode() != Mode::Overdubbing
        };
        if empty {
            return self.empty(String::new(), false).await;
        }
        if self.state.borrow().layers.is_empty() {
            self.fit_drums().await?;
        }
        self.changed().await
    }
    async fn add_track(&self) -> Result<bool> {
        {
            let mut s = self.state.borrow_mut();
            let n = s.tracks_in_use();
            if !s.config.variable_tracks || s.recording() || n >= s.config.tracks {
                return Ok(false);
            }
            s.remember("addTrack", None);
            // The track comes in as an empty track: nothing it held while it
            // was out of the song (an instrument a host gave every track, say)
            // comes with it. The host gives it its instrument.
            s.reset_track(n);
            s.use_tracks(n + 1);
        }
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(true)
    }
    async fn duplicate_track(&self, track: usize, content: bool) -> Result<bool> {
        {
            let mut s = self.state.borrow_mut();
            let n = s.tracks_in_use();
            let tracks = s.config.tracks;
            if !s.config.variable_tracks || s.recording() || n >= tracks || track >= n {
                return Ok(false);
            }
            if content {
                let total: usize = s.layers.iter().map(|l| {
                    loop_format::expanded_len(l) * if l.track as usize == track { 2 } else { 1 }
                }).sum();
                if total > MAX_NOTES {
                    return Ok(false);
                }
            }
            // Give the new place its own identity so undo/redo can follow its
            // mixer and input settings separately from the source.
            let mut before = s.save();
            before.shifted = Some(n);
            s.remember("duplicateTrack", Some(before));
            s.reset_track(n);
            s.ids[n] = s.next_track_id;
            s.next_track_id += 1;
            s.kinds[n] = s.kinds[track];
            s.inst[n] = s.inst[track].clone();
            s.quant[n] = s.quant[track];
            s.strength[n] = s.strength[track];
            s.muted[n] = s.muted[track];
            s.soloed[n] = s.soloed[track];
            let name = s.names[track].clone().unwrap_or_else(|| format!("Track {}", track + 1));
            s.names[n] = loop_format::track_name(&format!("{} copy", name.chars().take(19).collect::<String>()));
            if let Some(sound) = &mut s.sound {
                if let Some(source) = sound.tracks.get(track).cloned() {
                    sound.tracks.resize(tracks, loop_format::TrackSound::default());
                    sound.tracks[n] = source;
                }
            }
            let src = loop_format::RackStrip::Track(track);
            let dst = loop_format::RackStrip::Track(n);
            if let Some(rack) = s.racks.get(src).cloned() {
                s.racks.set(dst, Some(rack), tracks);
            }
            s.racks.copy_sends(track, n);
            if content {
                if let Some(points) = s.racks.volume.get(&src.volume_key()).cloned() {
                    s.racks.volume.insert(dst.volume_key(), points);
                }
                s.racks.copy_lanes(track, n);
                // Keep takes grouped together within the copy. Audio regions
                // reference the same immutable take files, with their own trims.
                let mut groups = std::collections::BTreeMap::new();
                for i in 0..s.layers.len() {
                    if s.layers[i].track as usize != track {
                        continue;
                    }
                    let mut layer = s.layers[i].clone();
                    layer.track = n as f64;
                    layer.key = 0;
                    if let Some(group) = layer.group {
                        layer.group = Some(*groups.entry(group.to_bits()).or_insert_with(|| {
                            let id = s.next_group;
                            s.next_group += 1.0;
                            id
                        }));
                    }
                    for note in &mut layer.notes {
                        note.id = s.next_id;
                        s.next_id += 1.0;
                    }
                    s.layers.push(layer);
                }
            }
            s.use_tracks(n + 1);
        }
        if self.state.borrow().has_content() {
            self.changed().await?;
        } else {
            self.publish(String::new()).await?;
        }
        Ok(true)
    }
    async fn rename_track(&self, track: f64, name: Option<String>) -> Result<bool> {
        {
            let mut s = self.state.borrow_mut();
            let Some(t) = s.track(track).filter(|&t| t < s.tracks_in_use()) else {
                return Ok(false);
            };
            let name = name.as_deref().and_then(loop_format::track_name);
            if s.names[t] == name {
                return Ok(false);
            }
            s.remember("renameTrack", None);
            s.names[t] = name;
        }
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(true)
    }
    async fn remove_track_at(&self, track: f64) -> Result<bool> {
        let (had_parts, n) = {
            let mut s = self.state.borrow_mut();
            let n = s.tracks_in_use();
            if !s.config.variable_tracks || s.recording() || n <= 1 {
                return Ok(false);
            }
            let Some(k) = s.track(track).filter(|&t| t < n) else {
                return Ok(false);
            };
            if k == n - 1 {
                drop(s);
                return self.remove_track().await;
            }
            let mut before = s.save();
            before.shifted = Some(k);
            s.remember("removeTrack", Some(before));
            let had = s.layers.iter().any(|l| l.track as usize == k);
            s.layers.retain(|l| l.track as usize != k);
            for l in &mut s.layers {
                if l.track as usize > k {
                    l.track -= 1.0;
                }
            }
            // Every per-track setting moves up one place; the place left
            // empty at the end is an empty track's (use_tracks gives it a
            // new identity).
            fn shift<T>(list: &mut Vec<T>, k: usize, empty: T) {
                if k < list.len() {
                    list.remove(k);
                    list.push(empty);
                }
            }
            shift(&mut s.muted, k, false);
            shift(&mut s.soloed, k, false);
            shift(&mut s.quant, k, 0.0);
            shift(&mut s.strength, k, 1.0);
            shift(&mut s.inst, k, None);
            shift(&mut s.names, k, None);
            shift(&mut s.racks.tracks, k, None);
            loop_format::shift_keys(&mut s.racks.volume, k, n);
            s.racks.shift_sends(k, n);
            s.racks.shift_lanes(k);
            shift(&mut s.kinds, k, TrackKind::Midi);
            // Rotate only the active places. use_tracks retires the identity at n - 1.
            if let Some(active) = s.ids.get_mut(k..n) {
                active.rotate_left(1);
            }
            if let Some(sound) = &mut s.sound {
                shift(&mut sound.tracks, k, loop_format::TrackSound::default());
                if sound.is_empty() {
                    s.sound = None;
                }
            }
            // The record target: the armed track stays armed where it went;
            // the removed one's place is armed when it was.
            if s.armed > k {
                s.armed -= 1;
            }
            s.with_audio = s
                .with_audio
                .filter(|&t| t != k)
                .map(|t| if t > k { t - 1 } else { t });
            s.in_use = n;
            s.use_tracks(n - 1);
            (had, n)
        };
        debug_assert_eq!(self.state.borrow().tracks_in_use(), n - 1);
        if had_parts && !self.state.borrow().has_music() {
            self.empty(String::new(), false).await?;
        } else if self.state.borrow().has_content() {
            if self.state.borrow().layers.is_empty() {
                self.fit_drums().await?;
            }
            // The later tracks' parts are on new places: rebuilt, as any edit.
            self.changed().await?;
        } else {
            self.state.borrow_mut().rebuild();
            if self.state.borrow().running() {
                self.sync_held(None, None).await?;
            }
            self.publish(String::new()).await?;
        }
        Ok(true)
    }
    async fn remove_track(&self) -> Result<bool> {
        let (had_parts, n) = {
            let mut s = self.state.borrow_mut();
            let n = s.tracks_in_use();
            if !s.config.variable_tracks || s.recording() || n <= 1 {
                return Ok(false);
            }
            let last = n - 1;
            s.remember("removeTrack", None);
            let before = s.layers.len();
            s.layers.retain(|l| l.track as usize != last);
            // The record targets move off it first: they hold the count up.
            if s.armed == last {
                s.armed = last - 1;
            }
            s.with_audio = s.with_audio.filter(|&t| t != last);
            s.in_use = n;
            s.use_tracks(last);
            (s.layers.len() != before, n)
        };
        debug_assert_eq!(self.state.borrow().tracks_in_use(), n - 1);
        if had_parts && !self.state.borrow().has_music() {
            self.empty(String::new(), false).await?;
        } else if had_parts {
            if self.state.borrow().layers.is_empty() {
                self.fit_drums().await?;
            }
            self.changed().await?;
        } else {
            self.state.borrow_mut().rebuild();
            if self.state.borrow().running() {
                self.sync_held(None, None).await?;
            }
            self.publish(String::new()).await?;
            if self.state.borrow().has_content() {
                self.changed_notice().await?;
            }
        }
        Ok(true)
    }
    async fn changed(&self) -> Result<()> {
        {
            let mut s = self.state.borrow_mut();
            if s.batch != Batch::Closed {
                s.invalidate();
                if let Batch::Open { dirty, .. } = &mut s.batch {
                    *dirty = true;
                }
                return Ok(());
            }
            s.rebuild();
        }
        if self.state.borrow().running() {
            self.sync_held(None, None).await?;
        }
        self.publish(String::new()).await?;
        self.changed_notice().await
    }
    /// Opens the one batch; false while one is open (that caller does not
    /// own it and must not end it).
    fn batch_begin(&self) -> bool {
        let mut s = self.state.borrow_mut();
        if s.batch != Batch::Closed {
            return false;
        }
        s.batch = Batch::Open {
            stepped: false,
            dirty: false,
            emptied: false,
        };
        true
    }
    async fn batch_end(&self) -> Result<()> {
        let batch = std::mem::replace(&mut self.state.borrow_mut().batch, Batch::Closed);
        let Batch::Open { dirty, emptied, .. } = batch else {
            return Ok(());
        };
        let left_empty = {
            let s = self.state.borrow();
            emptied && !s.has_music() && !s.recording()
        };
        if left_empty {
            self.wipe(false).await?;
            self.fit_drums().await?;
        }
        if dirty {
            self.state.borrow_mut().rebuild();
            if self.state.borrow().running() {
                self.sync_held(None, None).await?;
            }
            self.publish(String::new()).await?;
            self.changed_notice().await?;
        }
        Ok(())
    }
    fn find(&self, id: f64) -> Option<(usize, usize)> {
        self.state
            .borrow()
            .layers
            .iter()
            .enumerate()
            .find_map(|(layer, l)| {
                l.notes
                    .iter()
                    .position(|n| n.id == id)
                    .map(|note| (layer, note))
            })
    }
    async fn edit_note(&self, id: f64, change: NoteChange) -> Result<bool> {
        let Some((layer, note)) = self.find(id) else {
            return Ok(false);
        };
        if finite(change.beat).is_none()
            && finite(change.midi).is_none()
            && finite(change.duration).is_none()
            && finite(change.velocity).is_none()
        {
            return Ok(false);
        }
        {
            let mut s = self.state.borrow_mut();
            s.remember("edit", None);
            let grid = s.quant_of(s.layers[layer].track as usize);
            let length = s.length;
            let looping = s.looping;
            fit_note(
                &mut s.layers[layer].notes[note],
                change,
                grid,
                length,
                looping,
            );
            if change.beat.is_some() || change.duration.is_some() {
                State::include_note_in_span(&mut s.layers[layer], note);
            }
        }
        self.changed().await?;
        Ok(true)
    }
    async fn edit_notes(&self, list: Vec<NoteEdit>) -> Result<f64> {
        let outer = self.batch_begin();
        let mut count = 0.0;
        let mut result = Ok(());
        for edit in list {
            if let Some(id) = edit.id {
                match self.edit_note(id, edit.change).await {
                    Ok(true) => count += 1.0,
                    Ok(false) => {}
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                }
            }
        }
        if outer {
            self.batch_end().await?;
        }
        result?;
        Ok(count)
    }
    async fn delete_note(&self, id: f64) -> Result<bool> {
        let Some((layer, note)) = self.find(id) else {
            return Ok(false);
        };
        {
            let mut s = self.state.borrow_mut();
            s.remember("delete", None);
            s.layers[layer].notes.remove(note);
            if s.layers[layer].notes.is_empty() {
                s.layers.remove(layer);
            }
        }
        self.parts_removed().await?;
        Ok(true)
    }
    async fn delete_notes(&self, ids: Vec<f64>) -> Result<f64> {
        let outer = self.batch_begin();
        let mut count = 0.0;
        let mut result = Ok(());
        for id in ids {
            match self.delete_note(id).await {
                Ok(true) => count += 1.0,
                Ok(false) => {}
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        if outer {
            self.batch_end().await?;
        }
        result?;
        Ok(count)
    }
    async fn add_note(&self, track: f64, change: AddedNote) -> Result<Option<f64>> {
        let Some(track) = self.state.borrow().track(track) else {
            return Ok(None);
        };
        if self.state.borrow().mode() == Mode::Recording
            || self.state.borrow().kinds[track].is_audio()
            || finite(change.beat).is_none()
            || finite(change.midi).is_none()
        {
            return Ok(None);
        }
        let note = {
            let mut s = self.state.borrow_mut();
            s.remember("add", None);
            let id = s.next_id;
            s.next_id += 1.0;
            let mut n = LoopNote {
                id,
                beat: 0.0,
                duration: 1.0,
                midi: 60.0,
                velocity: min(1.0, max(0.0, finite(change.velocity).unwrap_or(0.7))),
                raw: None,
            };
            fit_note(
                &mut n,
                NoteChange {
                    beat: change.beat,
                    midi: change.midi,
                    duration: change.duration,
                    velocity: None,
                },
                s.quant_of(track),
                s.length,
                s.looping,
            );
            n
        };
        let mut bar = None;
        if self.state.borrow().length == 0.0 {
            let first = self.bar().await?;
            let limit = (MAX_BEATS / first).floor() * self.bar().await?;
            let length = min(limit, self.bar_length(note.beat + note.duration).await?);
            self.state.borrow_mut().length = length;
            bar = Some(first);
        }
        // A note outside every part starts a part of its own: its bar.
        let home = {
            let s = self.state.borrow();
            Self::note_home(&s.layers, track as f64, note.beat)
        };
        let bar = match (home, bar) {
            (None, None) => self.bar().await?,
            (_, bar) => bar.unwrap_or(4.0),
        };
        let id = note.id;
        {
            let mut s = self.state.borrow_mut();
            if let Some((layer, grow)) = home {
                s.layers[layer].notes.push(note);
                let index = s.layers[layer].notes.len() - 1;
                if grow {
                    State::include_note_in_span(&mut s.layers[layer], index);
                }
            } else {
                let mut layer = Layer {
                    track: track as f64,
                    notes: vec![note],
                    ..Layer::default()
                };
                layer.set_span(
                    Some(State::derived_bounds(&layer, MAX_BEATS, bar))
                        .filter(|span| loop_format::valid_span(*span)),
                );
                s.layers.push(layer);
            }
            s.enter_paused_if_empty();
        }
        self.changed().await?;
        Ok(Some(id))
    }
    /// The layer a note added at `beat` joins, and whether its span may grow
    /// to hold it. The topmost sounding region it lands in takes it as it is
    /// (a trimmed region keeps its edges); outside every region it joins the
    /// track's last sounding layer, which grows unless a trim set its edges,
    /// in which case the note starts a region of its own (None), so a trim
    /// never uncovers the notes it hides.
    fn note_home(layers: &[Layer], track: f64, beat: f64) -> Option<(usize, bool)> {
        let sounding = |l: &Layer| l.track == track && l.audio.is_none() && l.active != Some(false);
        let inside = layers.iter().rposition(|l| {
            sounding(l)
                && l.span
                    .is_some_and(|[start, end]| beat >= start - 1e-9 && beat < end - 1e-9)
        });
        if let Some(layer) = inside {
            return Some((layer, layers[layer].trimmed != Some(true)));
        }
        let last = layers.iter().rposition(sounding)?;
        (layers[last].trimmed != Some(true)).then_some((last, true))
    }
    async fn quantize(&self, track: f64, division: f64) -> Result<()> {
        let Some(track) = self.state.borrow().track(track) else {
            return Ok(());
        };
        if !loop_format::GRID.contains(&division) || self.state.borrow().quant[track] == division {
            return Ok(());
        }
        let hit = {
            let mut s = self.state.borrow_mut();
            s.remember("quantize", None);
            s.quant[track] = division;
            s.reach(track + 1);
            s.requantize(track)
        };
        self.requantized(hit).await
    }
    /// How far the track's quantize moves a note (0–1). The changes of one
    /// drag (`gesture`) are one undo step.
    async fn quantize_strength(&self, track: f64, strength: f64, gesture: Option<u64>) -> Result<()> {
        let Some(track) = self.state.borrow().track(track) else {
            return Ok(());
        };
        let strength = loop_format::clean_strength(strength);
        if self.state.borrow().strength[track] == strength {
            return Ok(());
        }
        let hit = {
            let mut s = self.state.borrow_mut();
            if !(gesture.is_some() && s.strength_gesture == gesture) {
                s.remember("quantize", None);
                s.strength_gesture = gesture;
            }
            s.strength[track] = strength;
            s.reach(track + 1);
            s.requantize(track)
        };
        self.requantized(hit).await
    }
    /// The notes moved by a quantize change sound where they are now.
    async fn requantized(&self, hit: bool) -> Result<()> {
        if hit && self.state.borrow().running() {
            self.sync_held(None, None).await?;
        }
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn fix_cycle(&self) -> Result<()> {
        if self.state.borrow().cycle.is_none() {
            return Ok(());
        }
        let bar = self.bar().await?;
        let mut s = self.state.borrow_mut();
        let Some(mut cycle) = s.cycle else {
            return Ok(());
        };
        if cycle.end > s.length {
            cycle.end = s.length;
        }
        if cycle.start > cycle.end - bar {
            cycle.start = max(0.0, cycle.end - bar);
        }
        s.cycle = (cycle.end > cycle.start).then_some(cycle);
        Ok(())
    }
    async fn set_length(&self, beats: f64) -> Result<()> {
        let cannot_resize = {
            let s = self.state.borrow();
            // Refused while a take records: an audio take and the notes
            // already played keep the geometry they began with.
            s.recording() || !beats.is_finite()
        };
        if cannot_resize {
            return Ok(());
        }
        let bar = self.bar().await?;
        let next = normalized_length(beats, bar).unwrap();
        if next == self.state.borrow().length {
            return Ok(());
        }
        self.state.borrow_mut().remember("length", None);
        let place = self.leave_place().await?;
        {
            let mut s = self.state.borrow_mut();
            // A cycle over the whole song stays over the whole song (the
            // ruler's bar is the song's own: its end grip sets the end).
            if s.cycle == Some(Cycle { start: 0.0, end: s.length }) {
                s.cycle = None;
            }
            s.length = next;
            // The song's end was set by hand: exports end here.
            s.end_set = true;
        }
        self.fix_cycle().await?;
        self.state.borrow_mut().rebuild();
        self.take_place(place).await?;
        self.state.borrow_mut().last_published = -1.0;
        self.publish(String::new()).await?;
        self.changed_notice().await
    }
    /// Where the transport is before the song's length or cycle changes, as
    /// a song beat (on tape, `linear`: the transport's own beat).
    async fn leave_place(&self) -> Result<Place> {
        self.catch_up().await?;
        let tape = self.state.borrow().linear();
        let beat = if tape {
            self.state.borrow().beat
        } else {
            self.position().await?
        };
        Ok(Place { beat, tape })
    }
    /// Go on from the same song beat once the length or cycle has changed
    /// (from the cycle's start when that beat is outside it).
    async fn take_place(&self, from: Place) -> Result<()> {
        let to = {
            let s = self.state.borrow();
            if from.tape {
                from.beat
            } else if s.looping {
                s.in_cycle(from.beat)
            } else {
                min(from.beat, s.length)
            }
        };
        self.jump(to).await
    }
    async fn locate(&self, at: f64) -> Result<()> {
        let cannot_locate = {
            let s = self.state.borrow();
            s.length == 0.0 || s.mode() == Mode::Recording || !at.is_finite()
        };
        if cannot_locate {
            return Ok(());
        }
        self.catch_up().await?;
        if self.state.borrow().mode() == Mode::Overdubbing {
            let held_end = self.held_end().await?;
            let mut s = self.state.borrow_mut();
            let began = s.lap_start();
            s.close_input_at(held_end, began);
        }
        let to = {
            let s = self.state.borrow();
            if s.looping {
                s.in_cycle(max(0.0, at))
            } else if at >= s.length {
                0.0
            } else {
                max(0.0, at)
            }
        };
        self.jump(to).await?;
        // A queued pattern took over at the jump: the drums' song takes
        // its length.
        if self.state.borrow().layers.is_empty() {
            self.fit_drums().await?;
        }
        self.state.borrow_mut().last_published = -1.0;
        self.publish(String::new()).await
    }
    async fn set_meter(&self, meter: TimeSignature) -> Result<bool> {
        let next = (!meter.is_common()).then_some(meter);
        {
            let mut s = self.state.borrow_mut();
            if s.recording() {
                return Ok(false);
            }
            if s.meter == next {
                return Ok(true);
            }
            s.remember("meter", None);
            s.meter = next;
            if let Some(drums) = &mut s.drums {
                drums.refit(meter.steps());
            }
            let beat = s.beat;
            s.click_from(beat);
            s.invalidate();
        }
        // The range on the ruler moves to the new bar lines, so that what it
        // shows is what plays and what section edits take.
        let bar = self.bar().await?;
        let range = self.state.borrow().cycle;
        let fitted = range.and_then(|c| normalized_cycle(c.start, c.end, bar));
        if fitted != range {
            let place = self.leave_place().await?;
            {
                let mut s = self.state.borrow_mut();
                s.cycle = fitted;
                // Its last bar may end past a song that stopped inside it.
                s.length = max(s.length, fitted.map_or(0.0, |c| c.end));
                s.rebuild();
            }
            self.take_place(place).await?;
            self.state.borrow_mut().last_published = -1.0;
        }
        // Drums alone are as long as their bars.
        if self.state.borrow().layers.is_empty() {
            self.fit_drums().await?;
        }
        self.publish(String::new()).await?;
        self.changed_notice().await?;
        Ok(true)
    }
    async fn set_cycle(&self, start: Option<f64>, end: Option<f64>) -> Result<bool> {
        // Changing the cycle under an open audio take would misalign it.
        if self.state.borrow().recording() {
            return Ok(false);
        }
        let next = if start.is_some() || end.is_some() {
            let (Some(start), Some(end)) = (finite(start), finite(end)) else {
                return Ok(false);
            };
            let bar = self.bar().await?;
            let Some(cycle) = normalized_cycle(start, end, bar) else {
                return Ok(false);
            };
            Some(cycle)
        } else {
            None
        };
        if next == self.state.borrow().cycle {
            return Ok(false);
        }
        self.catch_up().await?;
        let at = if self.state.borrow().linear() {
            self.state.borrow().beat
        } else {
            self.position().await?
        };
        {
            let mut s = self.state.borrow_mut();
            s.remember("cycle", None);
            s.cycle = next;
            if let Some(cycle) = s.cycle {
                if cycle.end > s.length {
                    // A cycle end dragged past the song's end moves it
                    // there by hand: exports end there too.
                    s.length = cycle.end;
                    s.end_set = true;
                }
            }
            s.rebuild();
        }
        let to = {
            let s = self.state.borrow();
            if s.linear() {
                at
            } else {
                s.in_cycle(at)
            }
        };
        self.jump(to).await?;
        self.state.borrow_mut().last_published = -1.0;
        self.publish(String::new()).await?;
        self.changed_notice().await?;
        Ok(true)
    }
    async fn set_loop(&self, on: bool) -> Result<()> {
        if on == self.state.borrow().looping {
            return Ok(());
        }
        let tape = on && self.state.borrow().linear();
        if tape {
            self.finish(String::new()).await?;
        }
        self.catch_up().await?;
        let at = self.position().await?;
        self.state.borrow_mut().looping = on;
        self.state.borrow_mut().rebuild();
        let to = if on {
            self.state.borrow().in_cycle(at)
        } else {
            at
        };
        self.jump(to).await?;
        if tape && self.state.borrow().mode() == Mode::Playing {
            self.record().await
        } else {
            self.state.borrow_mut().last_published = -1.0;
            self.publish(String::new()).await
        }
    }
    async fn set_volume_lane(&self, strip: loop_format::RackStrip, points: Vec<[f64; 2]>) -> Result<bool> {
        {
            let mut s = self.state.borrow_mut();
            if s.recording() || !s.has_content() || !loop_format::valid_volume(&points)
                || matches!(strip, loop_format::RackStrip::Track(t) if t >= s.tracks_in_use())
                || matches!(strip, loop_format::RackStrip::Shared(id) if s.racks.channel(id).is_none())
            {
                return Ok(false);
            }
            let key = strip.volume_key();
            if s.racks.volume.get(&key).map_or(&[][..], Vec::as_slice) == points {
                return Ok(false);
            }
            s.remember("volume", None);
            if points.is_empty() {
                s.racks.volume.remove(&key);
            } else {
                s.racks.volume.insert(key, points);
            }
        }
        self.publish(String::new()).await?;
        self.changed_notice().await?;
        Ok(true)
    }
    /// Replace the lane that moves `to` on `strip`. The same history as a
    /// volume lane's.
    async fn set_lane(&self, strip: loop_format::RackStrip, to: String, points: Vec<[f64; 2]>) -> Result<bool> {
        {
            let mut s = self.state.borrow_mut();
            if s.recording() || !s.has_content()
                || matches!(strip, loop_format::RackStrip::Track(t) if t >= s.tracks_in_use())
            {
                return Ok(false);
            }
            let mut next = s.racks.clone();
            if !next.set_lane(strip, &to, points) {
                return Ok(false);
            }
            s.remember("volume", None);
            s.racks = next;
        }
        self.publish(String::new()).await?;
        self.changed_notice().await?;
        Ok(true)
    }
    async fn set_rack(
        &self,
        strip: loop_format::RackStrip,
        rack: Option<loop_format::Rack>,
        gesture: Option<u64>,
    ) -> Result<bool> {
        let rack = rack.filter(|r| !r.units.is_empty());
        if rack.as_ref().is_some_and(|r| !r.valid()) {
            return Ok(false);
        }
        {
            let mut s = self.state.borrow_mut();
            let tracks = s.config.tracks;
            if let loop_format::RackStrip::Track(t) = strip {
                if t >= tracks {
                    return Ok(false);
                }
            }
            if s.racks.get(strip) == rack.as_ref()
                || matches!(strip, loop_format::RackStrip::Shared(id) if s.racks.channel(id).is_none())
            {
                return Ok(false);
            }
            s.remember_rack(gesture);
            if let loop_format::RackStrip::Track(t) = strip {
                // A rack on a track past the song's count puts it in use.
                if rack.is_some() {
                    s.reach(t + 1);
                }
            }
            s.racks.set(strip, rack, tracks);
        }
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(true)
    }
    async fn set_sound(&self, sound: Option<loop_format::SongSound>) -> Result<()> {
        let tracks = self.state.borrow().config.tracks;
        // A field chosen for a track past the song's count puts it in use
        // (`used_tracks`: an attitude or environment). Player controls do
        // not: a host gives every track its instrument's controls, and a
        // track the song does not use keeps none (they are no edit).
        let sound = sound
            .map(|mut sound| {
                sound
                    .tracks
                    .resize(tracks, loop_format::TrackSound::default());
                self.state.borrow().trim_controls(&mut sound);
                sound
            })
            .filter(|s| !s.is_empty());
        if self.state.borrow().sound == sound {
            return Ok(());
        }
        self.state.borrow_mut().sound = sound;
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn set_instrument(&self, track: f64, id: Option<InstrumentId>) -> Result<()> {
        let Some(track) = self.state.borrow().track(track) else {
            return Ok(());
        };
        let id = id.filter(|s| !s.0.is_empty() && s.0.len() <= 200);
        if self.state.borrow().inst[track] == id {
            return Ok(());
        }
        // (Not a reach: hosts give every track its instrument, used or not;
        // the interface chooses one for the armed track, which is in use.
        // A track the song does not use stores none: no edit.)
        self.state.borrow_mut().inst[track] = id;
        self.publish(String::new()).await?;
        let edit = {
            let s = self.state.borrow();
            s.has_content() && track < s.tracks_in_use()
        };
        if edit {
            self.changed_notice().await?;
        }
        Ok(())
    }
    async fn load(&self, doc: Document, message: String) -> Result<bool> {
        let config = self.state.borrow().config;
        // Hosts with variable song tracks use the current file format. A host
        // without audio I/O still keeps recorded regions for file interchange.
        let Some(mut doc) = validate_document(doc, config.tracks, config.audio || config.variable_tracks) else {
            return Ok(false);
        };
        let bar = self.bar().await?;
        // A loop saved a sliver past a barline opens ending on it, as a loop
        // drag now ends (Document::settle_loop_ends).
        doc.settle_loop_ends(bar);
        self.end_audio().await?;
        self.cancel_timer().await?;
        self.release().await?;
        {
            let mut s = self.state.borrow_mut();
            let tracks = doc.tracks.unwrap_or_else(|| {
                loop_format::inferred_tracks(&doc.kinds, &doc.layers, doc.sound.as_deref())
            });
            // Whatever was recording ends here (its take was ended above).
            s.enter(Transport::Paused);
            s.layers = doc.layers;
            s.muted = doc.muted;
            s.soloed = doc.soloed;
            s.quant = doc.quantize;
            s.strength = doc.strength;
            let count = s.config.tracks;
            s.strength.resize(count, 1.0);
            s.quant.resize(count, 0.0);
            s.inst = doc.instruments;
            let mut names = doc.names;
            names.resize(s.config.tracks, None);
            s.names = names;
            let mut racks = doc.racks.map(|r| *r).unwrap_or_default();
            racks.tracks.resize(s.config.tracks, None);
            s.racks = racks;
            s.rack_gesture = None;
            s.sound = doc.sound.map(|s| *s);
            s.drums = doc.drums;
            s.drum_switch.step(SwitchEvent::Settle);
            s.drum_played.clear();
            s.drum_gesture = None;
            s.kinds = if doc.kinds.len() == s.config.tracks {
                doc.kinds
            } else {
                vec![TrackKind::Midi; s.config.tracks]
            };
            if s.config.variable_tracks {
                s.use_tracks(tracks);
                if let Some(mut sound) = s.sound.take() {
                    s.trim_controls(&mut sound);
                    s.sound = (!sound.is_empty()).then_some(sound);
                }
            }
            s.length = doc.length;
            s.end_set = doc.end_set;
            s.meter = doc.meter;
            s.cycle = doc.cycle.map(|c| Cycle {
                start: c[0],
                end: c[1],
            });
            if !s.has_music() {
                // A loop left on the ruler after its music was deleted.
                s.length = 0.0;
                s.end_set = false;
                s.cycle = None;
            }
            s.fix_targets();
            // Every part keeps its span: an older song's are its
            // derived bounds, written on its next save.
            s.backfill_spans(bar);
            s.rebuild();
            s.next_id = s
                .layers
                .iter()
                .flat_map(|l| l.notes.iter())
                .fold(1.0, |top, n| max(top, n.id + 1.0));
            s.forget_history();
            s.next_group = s
                .layers
                .iter()
                .filter_map(|l| l.group)
                .fold(s.next_group, |top, g| max(top, g + 1.0));
            s.beat = 0.0;
            s.last_published = -1.0;
        }
        if self.state.borrow().layers.is_empty() {
            self.fit_drums().await?;
        }
        self.publish(message).await?;
        self.changed_notice().await?;
        Ok(true)
    }
    fn index(&self, index: f64) -> Option<usize> {
        (index.is_finite()
            && index.fract() == 0.0
            && index >= 0.0
            && index < self.state.borrow().layers.len() as f64)
            .then_some(index as usize)
    }
    fn members(&self, index: f64) -> Option<Vec<usize>> {
        let index = self.index(index)?;
        let s = self.state.borrow();
        let layer = &s.layers[index];
        if layer.group.is_some_and(|g| s.recording_group(g)) {
            return None;
        }
        Some(if let Some(group) = layer.group.filter(|g| *g != 0.0) {
            s.layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.group == Some(group))
                .map(|(i, _)| i)
                .collect()
        } else {
            vec![index]
        })
    }
    fn lead_layer(&self, members: &[usize]) -> Option<usize> {
        let s = self.state.borrow();
        members
            .iter()
            .find(|&&i| s.layers.get(i).is_some_and(|l| l.active == Some(true)))
            .copied()
            .or_else(|| members.last().copied())
    }
    /// A part's bounds, or None when the meter's host callback changed the
    /// song (its members' indexes no longer name it).
    async fn bounds(&self, members: &[usize]) -> Result<Option<Cycle>> {
        let revision = self.state.borrow().notes_revision;
        let bar = self.bar().await?;
        let s = self.state.borrow();
        Ok(
            (s.notes_revision == revision && members.iter().all(|&i| i < s.layers.len()))
                .then(|| s.region_bounds(members[0], bar)),
        )
    }
    async fn cover(&self, notes: &[LoopNote], part_end: f64) -> Result<()> {
        let reach = notes
            .iter()
            .fold(part_end, |at, n| max(at, n.beat + n.duration));
        if reach > self.state.borrow().length + 1e-9 {
            let bar = self.bar().await?;
            let length = covered_length(self.state.borrow().length, reach, bar);
            self.state.borrow_mut().length = length;
        }
        Ok(())
    }
    fn retarget(&self, notes: &mut [LoopNote], track: usize) {
        let s = self.state.borrow();
        let grid = s.quant_of(track);
        for n in notes {
            retarget_note(n, grid, s.length, s.looping);
        }
    }
    fn retarget_layers(&self, members: &[usize], track: Option<usize>) {
        let mut s = self.state.borrow_mut();
        let length = s.length;
        let looping = s.looping;
        for &i in members {
            let Some(layer) = s.layers.get(i) else {
                continue;
            };
            let t = track.unwrap_or(layer.track as usize);
            let grid = s.quant_of(t);
            let layer = &mut s.layers[i];
            for n in &mut layer.notes {
                // Snapping a hidden pickup to the destination grid can
                // push it over the cut and add a note to the performance.
                if loop_format::before_trim(layer.trimmed, layer.span, n) {
                    if grid.step == 0.0 {
                        n.raw = None;
                    }
                    continue;
                }
                retarget_note(n, grid, length, looping);
            }
        }
    }
    fn total(&self) -> usize {
        self.state
            .borrow()
            .layers
            .iter()
            .map(|l| l.notes.len())
            .sum()
    }
    fn fits(layer: &Layer, delta: f64) -> bool {
        layer.notes.iter().all(|n| {
            let first = if layer.before_trim(n) { -MAX_BEATS } else { 0.0 };
            [n.beat, n.raw.unwrap_or(n.beat)]
                .into_iter()
                .all(|beat| beat + delta >= first && beat + delta < MAX_BEATS)
        })
    }
    fn copies(&self, notes: &[LoopNote], delta: f64) -> Vec<LoopNote> {
        let mut s = self.state.borrow_mut();
        notes
            .iter()
            .map(|n| {
                let id = s.next_id;
                s.next_id += 1.0;
                LoopNote {
                    id,
                    beat: n.beat + delta,
                    duration: n.duration,
                    midi: n.midi,
                    velocity: n.velocity,
                    raw: n.raw.map(|raw| raw + delta),
                }
            })
            .collect()
    }
    fn has_audio(&self, members: &[usize]) -> bool {
        let s = self.state.borrow();
        members
            .iter()
            .any(|&i| s.layers.get(i).is_some_and(|l| l.audio.is_some()))
    }
    /// Split audio parts at `at`: each take keeps its recording on both sides.
    async fn split_audio(&self, members: &[usize], bounds: Cycle, at: f64) -> Result<bool> {
        if !self.has_audio_only(members) {
            return Ok(false);
        }
        {
            let mut s = self.state.borrow_mut();
            s.remember("split", None);
            let group = if s.layers[members[0]].group.is_some() {
                let g = s.next_group;
                s.next_group += 1.0;
                Some(g)
            } else {
                None
            };
            let mut pos = members.iter().max().copied().unwrap() + 1;
            for &i in members {
                let [start, end] = s.layers[i].span.unwrap_or([bounds.start, bounds.end]);
                if at <= start || at >= end {
                    continue;
                }
                s.layers[i].set_span(Some([start, at]));
                let halves = s.layers[i].audio.as_ref().map(|a| a.halves(at));
                let original = &s.layers[i];
                let mut new = Layer {
                    track: original.track,
                    notes: vec![],
                    group,
                    take: group.and(original.take),
                    active: group.and(original.active),
                    span: Some([at, end]),
                    moves: original.moves.clone(),
                    audio: original.audio.clone(),
                    ..Layer::default()
                };
                if let Some((left, right)) = halves {
                    s.layers[i].audio = Some(left);
                    new.audio = Some(right);
                }
                s.layers.insert(pos, new);
                pos += 1;
            }
        }
        self.changed().await?;
        Ok(true)
    }
    fn has_audio_only(&self, members: &[usize]) -> bool {
        let s = self.state.borrow();
        members
            .iter()
            .all(|&i| s.layers.get(i).is_some_and(|l| l.audio.is_some()))
    }
    /// Trim a part (every take of its group) to `[start, end]`. An audio
    /// part sounds only that span of its recording; a MIDI part keeps its
    /// notes but sounds only those that start inside it.
    async fn region_trim(&self, index: f64, start: f64, end: f64) -> Result<bool> {
        let Some(members) = self.members(index) else {
            return Ok(false);
        };
        let mixed = self.has_audio(&members) && !self.has_audio_only(&members);
        if mixed || !loop_format::valid_span([start, end]) || end - start < 1.0 / 64.0 {
            return Ok(false);
        }
        {
            let mut s = self.state.borrow_mut();
            let trimmed = |l: &Layer| l.audio.is_some() || l.trimmed == Some(true);
            if members
                .iter()
                .all(|&i| s.layers[i].span == Some([start, end]) && trimmed(&s.layers[i]))
            {
                return Ok(false);
            }
            // A narrow trim can exceed the repeat limit. set_span would
            // silently clear the loop, losing every repeat on expansion.
            if members.iter().any(|&i| {
                s.layers[i].loop_end.is_some_and(|to| {
                    to > end + 1e-9 && !loop_format::valid_loop([start, end], to)
                })
            }) {
                return Ok(false);
            }
            s.remember("trim", None);
            for &i in &members {
                let layer = &mut s.layers[i];
                if let (Some(was), Some(audio)) = (layer.span, layer.audio.as_mut()) {
                    audio.refade(was, [start, end]);
                }
                // A live loop keeps its end while its repeats still follow.
                layer.set_span(Some([start, end]));
                if layer.audio.is_none() {
                    layer.trimmed = Some(true);
                }
            }
        }
        let extent = self.state.borrow().extent(members[0], Cycle { start, end });
        self.cover(&[], extent).await?;
        self.changed().await?;
        Ok(true)
    }
    /// See `Command::AudioShape`: every take of the part.
    async fn audio_shape(
        &self,
        index: f64,
        gain: Option<f64>,
        fade_in: Option<f64>,
        fade_out: Option<f64>,
        gesture: Option<u64>,
    ) -> Result<bool> {
        let Some(members) = self.members(index) else {
            return Ok(false);
        };
        if !self.has_audio(&members) || !self.has_audio_only(&members) {
            return Ok(false);
        }
        let finite = |v: Option<f64>| v.filter(|v| v.is_finite());
        {
            let mut s = self.state.borrow_mut();
            if s.recording() {
                return Ok(false);
            }
            let shaped: Vec<(usize, AudioClip)> = members
                .iter()
                .filter_map(|&i| {
                    let layer = &s.layers[i];
                    let (span, mut clip) = (layer.span?, layer.audio.clone()?);
                    let room = span[1] - span[0];
                    if let Some(db) = finite(gain) {
                        clip.gain = loop_format::clean_gain(db);
                    }
                    // Only a length that differs is set: a fade split across a
                    // cut keeps its shape otherwise.
                    if let Some(beats) = finite(fade_in).map(|b| b.clamp(0.0, room)) {
                        if (beats - clip.fade_in_beats(span)).abs() > 1e-9 {
                            clip.set_fade_in(span[0], beats);
                        }
                    }
                    if let Some(beats) = finite(fade_out).map(|b| b.clamp(0.0, room)) {
                        if (beats - clip.fade_out_beats(span)).abs() > 1e-9 {
                            clip.set_fade_out(span[1], beats);
                        }
                    }
                    (Some(&clip) != layer.audio.as_ref()).then_some((i, clip))
                })
                .collect();
            if shaped.is_empty() {
                return Ok(false);
            }
            if !(gesture.is_some() && s.shape_gesture == gesture) {
                s.remember("part sound", None);
                s.shape_gesture = gesture;
            }
            for (i, clip) in shaped {
                s.layers[i].audio = Some(clip);
            }
        }
        self.changed().await?;
        Ok(true)
    }
    async fn set_punch(&self, range: Option<[f64; 2]>) -> Result<bool> {
        if let Some([start, end]) = range {
            if !loop_format::valid_span([start, end]) || end - start < 1.0 / 64.0 {
                return Ok(false);
            }
        }
        self.state.borrow_mut().punch = range;
        Ok(true)
    }
    /// See `Command::ImportAudio`. A part whose track holds notes goes to
    /// the first empty track instead; one with nowhere to go is left out.
    async fn import_audio(&self, at: f64, parts: Vec<ImportedPart>) -> Result<usize> {
        let mut end = 0.0;
        let placed = {
            let mut s = self.state.borrow_mut();
            if !s.config.audio || s.recording() || !at.is_finite() {
                return Ok(0);
            }
            let at = at.clamp(0.0, MAX_BEATS - 1.0);
            let before = s.save();
            let mut used = vec![false; s.config.tracks];
            let mut placed = 0;
            for part in parts {
                if !loop_format::valid_audio_id(&part.take) || !(part.beats > 0.0) {
                    continue;
                }
                let holds_notes = |t: usize| {
                    s.layers
                        .iter()
                        .any(|l| l.track == t as f64 && l.audio.is_none())
                };
                let empty = |t: usize| !s.layers.iter().any(|l| l.track == t as f64);
                let tracks = s.config.tracks;
                let asked = Some(part.track)
                    .filter(|&t| t < tracks && !used[t] && !holds_notes(t));
                let Some(t) = asked.or_else(|| (0..tracks).find(|&t| !used[t] && empty(t)))
                else {
                    continue;
                };
                let in_use = s.tracks_in_use();
                if t >= in_use {
                    // New tracks come in empty, as an added one does.
                    for new in in_use..=t {
                        s.reset_track(new);
                    }
                    s.use_tracks(t + 1);
                }
                used[t] = true;
                s.kinds[t] = TrackKind::Audio;
                let to = (at + part.beats).min(MAX_BEATS);
                end = max(end, to);
                s.layers.push(Layer {
                    track: t as f64,
                    span: Some([at, to]),
                    audio: Some(AudioClip {
                        gain: 0.0,
                        fade_in: None,
                        fade_out: None,
                        id: part.take,
                        at,
                        tempo: part.tempo,
                    }),
                    ..Layer::default()
                });
                placed += 1;
            }
            if placed > 0 {
                s.fix_targets();
                s.remember("import", Some(before));
            }
            placed
        };
        if placed > 0 {
            self.cover(&[], end).await?;
            self.fix_cycle().await?;
            self.changed().await?;
        }
        Ok(placed)
    }
    /// See `Command::RetimeAudio`.
    async fn retime_audio(&self, parts: Vec<Retime>, step: bool) -> Result<bool> {
        let mut end = 0.0;
        {
            let mut s = self.state.borrow_mut();
            if s.recording() {
                return Ok(false);
            }
            let found: Vec<Retime> = parts
                .into_iter()
                .filter(|p| p.scale.is_finite() && p.scale > 0.0)
                .filter(|p| p.tempo.is_none_or(loop_format::valid_audio_tempo))
                .filter(|p| s.layers.get(p.index).is_some_and(|l| l.audio.is_some()))
                .collect();
            if found.is_empty() {
                return Ok(false);
            }
            if step {
                s.remember("retime", None);
            }
            for p in found {
                let layer = &mut s.layers[p.index];
                let Some(clip) = layer.audio.clone() else {
                    continue;
                };
                let [start, old_end] = layer.span.unwrap_or([clip.at.max(0.0), MAX_BEATS]);
                let at = start - (start - clip.at) * p.scale;
                let mut to = (start + (old_end - start) * p.scale).min(MAX_BEATS);
                // Never past the take's end, unless nothing else is left.
                if let Some(end) = p.beats.map(|b| at + b).filter(|&b| b - start >= 1.0 / 64.0) {
                    to = to.min(end);
                }
                let loop_end = layer
                    .loop_end
                    .map(|l| start + (l - start) * p.scale)
                    .filter(|&l| loop_format::valid_loop([start, to], l));
                layer.set_span(Some([start, to]));
                layer.loop_end = loop_end;
                // The fades stay on the same audio.
                let scaled = |r: Option<[f64; 2]>| r.map(|r| r.map(|b| b * p.scale));
                layer.audio = Some(AudioClip {
                    at,
                    tempo: p.tempo,
                    fade_in: scaled(clip.fade_in),
                    fade_out: scaled(clip.fade_out),
                    ..clip
                });
                end = max(end, loop_end.unwrap_or(to));
            }
        }
        self.cover(&[], end).await?;
        self.fix_cycle().await?;
        self.changed().await?;
        Ok(true)
    }
    /// See `Command::Resync`.
    async fn resync(&self) -> Result<bool> {
        let running = self.state.borrow().running();
        if running {
            self.sync_held(None, None).await?;
        }
        Ok(running)
    }
    async fn set_kind(&self, track: f64, kind: TrackKind) -> Result<bool> {
        let Some(t) = self.state.borrow().track(track) else {
            return Ok(false);
        };
        {
            let mut s = self.state.borrow_mut();
            if s.kinds[t] == kind {
                return Ok(true);
            }
            let other = s
                .layers
                .iter()
                .any(|l| l.track == t as f64 && l.audio.is_some() != kind.is_audio());
            if other || (s.recording() && (s.armed == t || s.targets(t))) {
                return Ok(false);
            }
            s.remember("kind", None);
            s.kinds[t] = kind;
            s.fix_targets();
            s.rebuild();
        }
        self.publish(String::new()).await?;
        self.changed_notice().await?;
        Ok(true)
    }
    /// Move a part and all takes together, including the notes outside
    /// the trim. Never accept a partial move that would discard an onset.
    async fn region_move(&self, index: f64, delta: f64, track: Option<f64>) -> Result<bool> {
        let Some(members) = self.members(index) else {
            return Ok(false);
        };
        let Some(bounds) = self.bounds(&members).await? else {
            return Ok(false);
        };
        if bounds.end <= bounds.start {
            return Ok(false);
        }
        let (track, delta) = {
            let s = self.state.borrow();
            let t = track
                .and_then(|t| s.track(t))
                .unwrap_or(s.layers[index as usize].track as usize);
            if members
                .iter()
                .any(|&i| s.layers[i].audio.is_some() != s.kinds[t].is_audio())
            {
                return Ok(false);
            }
            let limits = s.region_move_limits(index as usize, bounds);
            let d = (if delta.is_nan() { 0.0 } else { delta }).clamp(limits[0], limits[1]);
            if d.abs() < 1e-12 && members.iter().all(|&i| s.layers[i].track == t as f64) {
                return Ok(false);
            }
            if members.iter().any(|&i| {
                let l = &s.layers[i];
                l.audio.is_none() && l.notes.iter().any(|n| moved_part_note(l, n, d).is_none())
            }) {
                return Ok(false);
            }
            (t, d)
        };
        let notes = {
            let mut s = self.state.borrow_mut();
            s.remember("move", None);
            let mut all = vec![];
            for &i in &members {
                let layer = &mut s.layers[i];
                layer.notes = layer
                    .notes
                    .iter()
                    .map(|n| moved_part_note(layer, n, delta).expect("move checked for every take"))
                    .collect();
                layer.track = track as f64;
                // Takes share their part's envelope.
                layer.wheels = layer.shifted_wheels(delta, layer.trimmed == Some(true));
                layer.moves = layer.shifted_moves(delta, layer.trimmed == Some(true));
                let loop_end = layer.loop_end.map(|end| end + delta);
                layer.set_span_and_loop(Some([bounds.start + delta, bounds.end + delta]), loop_end);
                if let Some(audio) = &mut layer.audio {
                    audio.at += delta;
                }
                all.extend(
                    layer
                        .notes
                        .iter()
                        .filter(|n| loop_format::sounds(layer, n))
                        .cloned(),
                );
            }
            all
        };
        let extent = self.state.borrow().extent(
            members[0],
            Cycle {
                start: bounds.start + delta,
                end: bounds.end + delta,
            },
        );
        self.cover(&notes, extent).await?;
        self.retarget_layers(&members, Some(track));
        self.changed().await?;
        Ok(true)
    }
    async fn region_delete(&self, index: f64) -> Result<bool> {
        let Some(members) = self.members(index) else {
            return Ok(false);
        };
        {
            let mut s = self.state.borrow_mut();
            s.remember("delete", None);
            let mut at = 0;
            s.layers.retain(|_| {
                let keep = !members.contains(&at);
                at += 1;
                keep
            });
        }
        self.parts_removed().await?;
        Ok(true)
    }
    /// An independent copy of a part (not a loop) with everything it
    /// holds: its takes, audio, and recorded wheels and knobs. Placed at song
    /// beat `to` exactly, else butted against the part's end (after its
    /// repeats), on `track` if given.
    async fn region_duplicate(
        &self,
        index: f64,
        to: Option<f64>,
        track: Option<f64>,
    ) -> Result<Option<f64>> {
        let Some(members) = self.members(index) else {
            return Ok(None);
        };
        let revision = self.state.borrow().notes_revision;
        let bar = self.bar().await?;
        let mut reach: f64 = 0.0;
        let mut copies = Vec::with_capacity(members.len());
        let (delta, track) = {
            let s = self.state.borrow();
            if s.notes_revision != revision {
                return Ok(None);
            }
            let bounds = s.region_bounds(members[0], bar);
            let at = finite(to)
                .map(|n| max(0.0, n))
                .unwrap_or_else(|| s.extent(members[0], bounds));
            let delta = at - bounds.start;
            let track = track
                .and_then(|t| s.track(t))
                .unwrap_or(s.layers[members[0]].track as usize);
            let mut count: usize = s.layers.iter().map(loop_format::expanded_len).sum();
            for &i in &members {
                let source = &s.layers[i];
                let own = s.layer_bounds(i, bar);
                let hidden = source.trimmed == Some(true);
                let mut copy = Layer {
                    track: track as f64,
                    wheels: source.shifted_wheels(delta, hidden),
                    moves: source.shifted_moves(delta, hidden),
                    trimmed: source.trimmed,
                    audio: source.audio.clone().map(|mut audio| {
                        audio.at += delta;
                        audio
                    }),
                    ..Layer::default()
                };
                if members.len() > 1 {
                    copy.group = source.group;
                    copy.take = source.take;
                    copy.active = source.active;
                }
                copy.set_span_and_loop(
                    Some([own.start + delta, own.end + delta]),
                    source.loop_end.map(|end| end + delta),
                );
                reach = max(reach, copy.loop_end.unwrap_or(own.end + delta));
                count += loop_format::expanded_len(source);
                if reach > MAX_BEATS
                    || count > MAX_NOTES
                    || own.end <= own.start
                    || copy.audio.is_some() != s.kinds[track].is_audio()
                    || copy
                        .audio
                        .as_ref()
                        .is_some_and(|a| !loop_format::valid_audio_at(a.at))
                    || !Self::fits(source, delta)
                {
                    return Ok(None);
                }
                copies.push(copy);
            }
            (delta, track)
        };
        self.state.borrow_mut().remember("duplicate", None);
        let group = (members.len() > 1).then(|| {
            let mut s = self.state.borrow_mut();
            s.next_group += 1.0;
            s.next_group - 1.0
        });
        let first = self.state.borrow().layers.len();
        let mut notes = vec![];
        for (&i, mut copy) in members.iter().zip(copies) {
            let source = self.state.borrow().layers[i].notes.clone();
            copy.notes = self.copies(&source, delta);
            copy.group = group;
            notes.extend(copy.notes.iter().cloned());
            self.state.borrow_mut().layers.push(copy);
        }
        self.cover(&notes, reach).await?;
        let added: Vec<usize> = (first..first + members.len()).collect();
        self.retarget_layers(&added, Some(track));
        let lead = self.lead_layer(&added);
        self.changed().await?;
        Ok(lead.map(|i| i as f64))
    }
    /// Split a part at song beat `at`: one undo step. A live loop first
    /// becomes parts of its own, one per repeat, as GarageBand does; a cut
    /// on a seam between repeats is then already made.
    async fn region_split(&self, index: f64, at: f64) -> Result<bool> {
        let Some(members) = self.members(index) else {
            return Ok(false);
        };
        if !at.is_finite() {
            return Ok(false);
        }
        let Some(bounds) = self.bounds(&members).await? else {
            return Ok(false);
        };
        let extent = self.state.borrow().extent(members[0], bounds);
        if at <= bounds.start || at >= extent {
            return Ok(false);
        }
        let looped = {
            let s = self.state.borrow();
            members.iter().any(|&i| s.layers[i].loop_end.is_some())
        };
        if !looped {
            return self.split_part(members, bounds, at).await;
        }
        let outer = self.batch_begin();
        let instance = {
            let mut s = self.state.borrow_mut();
            s.remember("split", None);
            s.materialize(&members)
                .into_iter()
                .find(|(_, [from, to])| at > from + 1e-9 && at < to - 1e-9)
        };
        let result = match instance {
            Some((members, [start, end])) => {
                self.split_part(members, Cycle { start, end }, at).await
            }
            None => Ok(false),
        };
        let result = match result {
            Ok(false) => self.changed().await,
            other => other.map(|_| ()),
        };
        if outer {
            self.batch_end().await?;
        }
        result.map(|_| true)
    }
    async fn split_part(&self, members: Vec<usize>, bounds: Cycle, at: f64) -> Result<bool> {
        if self.has_audio(&members) {
            return self.split_audio(&members, bounds, at).await;
        }
        let parts: Vec<(Vec<LoopNote>, Vec<LoopNote>)> = {
            let s = self.state.borrow();
            members
                .iter()
                .map(|&i| s.layers[i].notes.iter().cloned().partition(|n| n.beat < at))
                .collect()
        };
        if parts.iter().all(|(a, _)| a.is_empty()) || parts.iter().all(|(_, b)| b.is_empty()) {
            return Ok(false);
        }
        // Empty takes are not yet a persisted layer type. Splitting a sparse
        // take group would otherwise promote an inactive alternative into a
        // simultaneous part. Refuse the whole operation without touching it.
        if members.len() > 1
            && parts
                .iter()
                .any(|(left, right)| left.is_empty() || right.is_empty())
        {
            return Ok(false);
        }
        {
            let mut s = self.state.borrow_mut();
            s.remember("split", None);
            let group = if s.layers[members[0]].group.is_some() {
                let g = s.next_group;
                s.next_group += 1.0;
                Some(g)
            } else {
                None
            };
            let mut pos = members.iter().max().copied().unwrap() + 1;
            for (&i, (left, right)) in members.iter().zip(parts) {
                if right.is_empty() {
                    s.layers[i].set_span(Some([bounds.start, at]));
                    continue;
                }
                if left.is_empty() {
                    s.layers[i].group = group;
                    s.layers[i].set_span(Some([at, bounds.end]));
                    continue;
                }
                s.layers[i].notes = left;
                s.layers[i].set_span(Some([bounds.start, at]));
                let original = &s.layers[i];
                let new = Layer {
                    track: original.track,
                    notes: right,
                    wheels: original.wheels.clone(),
                    moves: original.moves.clone(),
                    group,
                    take: if group.is_some() { original.take } else { None },
                    active: if group.is_some() {
                        original.active
                    } else {
                        None
                    },
                    span: Some([at, bounds.end]),
                    trimmed: original.trimmed,
                    ..Layer::default()
                };
                s.layers.insert(pos, new);
                pos += 1;
            }
        }
        self.changed().await?;
        Ok(true)
    }
    /// Loop a part live: it repeats `times` more times after itself
    /// (a fraction plays part of the last repeat), and each repeat plays
    /// the part as it is now. 0 ends the loop. Notes and audio alike; a
    /// take group loops when its takes share one span. Refused past the
    /// song's note or beat limit.
    async fn region_loop(&self, index: f64, times: f64) -> Result<bool> {
        let Some(members) = self.members(index) else {
            return Ok(false);
        };
        if !times.is_finite() || times < 0.0 || times > MAX_REGION_REPEATS as f64 {
            return Ok(false);
        }
        let bar = self.bar().await?;
        let Some(bounds) = self.bounds(&members).await? else {
            return Ok(false);
        };
        let width = bounds.end - bounds.start;
        // A loop dragged a sliver past a barline ends on it (the song keeps
        // its whole bars: no almost silent bar is added for the sliver).
        let end = (times > 1e-9).then(|| {
            let s = self.state.borrow();
            let parts: Vec<&Layer> = members.iter().map(|&i| &s.layers[i]).collect();
            loop_format::settled_loop_end(&parts, bounds.end + width * times, bar)
        });
        {
            let s = self.state.borrow();
            let shared = members
                .iter()
                .all(|&i| s.layers[i].span == Some([bounds.start, bounds.end]));
            if width <= 0.0
                || !shared
                || end.is_some_and(|e| !loop_format::valid_loop([bounds.start, bounds.end], e))
                || members.iter().all(|&i| {
                    s.layers[i].loop_end.map_or(end.is_none(), |old| {
                        end.is_some_and(|e| (e - old).abs() < 1e-9)
                    })
                })
            {
                return Ok(false);
            }
            // The repeats this loop adds must fit the song's note limit.
            let total: usize = (0..s.layers.len())
                .map(|i| {
                    if !members.contains(&i) {
                        return loop_format::expanded_len(&s.layers[i]);
                    }
                    let mut layer = s.layers[i].clone();
                    layer.set_loop_end(end);
                    loop_format::expanded_len(&layer)
                })
                .sum();
            if total > MAX_NOTES {
                return Ok(false);
            }
        }
        let notes = {
            let mut s = self.state.borrow_mut();
            s.remember("loop", None);
            let mut sounding = vec![];
            for &i in &members {
                s.layers[i].set_loop_end(end);
                let layer = &s.layers[i];
                let mut budget = usize::MAX;
                sounding.extend(loop_format::sounding_notes(layer, &mut budget).map(|(_, n)| n));
            }
            sounding
        };
        self.cover(&notes, end.unwrap_or(bounds.end)).await?;
        self.changed().await?;
        Ok(true)
    }
    /// Copy parts, notes or audio (an audio part copies its take's name:
    /// the paste plays the same recording).
    async fn regions_copy(&self, indexes: Vec<f64>) -> Result<Option<Clip>> {
        let revision = self.state.borrow().notes_revision;
        let bar = self.bar().await?;
        let s = self.state.borrow();
        if s.notes_revision != revision {
            return Ok(None);
        }
        Ok(s.copy_regions(&indexes, bar))
    }
    async fn regions_paste(
        &self,
        clip: Option<PastedClip>,
        track: Option<f64>,
        beat: Option<f64>,
    ) -> Result<Option<Vec<usize>>> {
        if self.state.borrow().mode() == Mode::Recording {
            return Ok(None);
        }
        let Some(clip) = clip else {
            return Ok(None);
        };
        let bar = self.bar().await?;
        // Exactly where it is asked to go (the editor snaps it to its grid).
        let at = match finite(beat) {
            Some(beat) => max(0.0, beat),
            None => max(0.0, self.position().await?),
        };
        if let Some(complete) = clip.complete {
            let target = track.and_then(|t| self.state.borrow().track(t));
            let Some([lo, hi]) = complete.placement_limits() else {
                return Ok(None);
            };
            let at = max(at, lo);
            if at > hi {
                return Ok(None);
            }
            return self
                .paste_complete(complete, target, at, bar, "paste", None)
                .await;
        }
        let tracks: Vec<usize> = {
            let s = self.state.borrow();
            clip.regions
                .iter()
                .map(|r| r.track.and_then(|t| s.track(t)).unwrap_or(0))
                .collect()
        };
        let target = track.and_then(|t| self.state.borrow().track(t));
        let shift = target
            .map(|t| {
                t as f64
                    - tracks
                        .iter()
                        .min()
                        .copied()
                        .map(|v| v as f64)
                        .unwrap_or(f64::INFINITY)
            })
            .unwrap_or(0.0);
        let mut made: Vec<(usize, Vec<RegionClipNote>, Option<[f64; 2]>)> = vec![];
        let mut count = 0;
        for (region, track) in clip.regions.into_iter().zip(tracks) {
            let span = region.span.map(|[start, end]| [start + at, end + at]);
            if span.is_some_and(|span| !loop_format::valid_span(span)) {
                return Ok(None);
            }
            let list: Vec<_> = region
                .notes
                .into_iter()
                .filter(|n| {
                    n.beat.is_finite()
                        && n.duration.is_finite()
                        && n.velocity.is_finite()
                        && n.midi.is_finite()
                        && n.midi.fract() == 0.0
                        && n.midi >= 0.0
                        && n.midi <= 127.0
                        && n.beat >= 0.0
                        && n.beat + at < MAX_BEATS
                        && n.duration > 0.0
                })
                .collect();
            if !list.is_empty() {
                count += list.len();
                let top = self.state.borrow().config.tracks - 1;
                made.push((
                    min(top as f64, max(0.0, track as f64 + shift)) as usize,
                    list,
                    span,
                ));
            }
        }
        if made.is_empty() || self.total() + count > MAX_NOTES {
            return Ok(None);
        }
        self.state.borrow_mut().remember("paste", None);
        let mut indexes = vec![];
        let mut all = vec![];
        let mut part_end = 0.0;
        for (track, list, span) in made {
            if let Some(span) = span {
                part_end = max(part_end, span[1]);
            }
            let mut notes = {
                let mut s = self.state.borrow_mut();
                list.into_iter()
                    .map(|n| {
                        let id = s.next_id;
                        s.next_id += 1.0;
                        LoopNote {
                            id,
                            beat: n.beat + at,
                            duration: min(MAX_BEATS, max(0.02, n.duration)),
                            midi: n.midi,
                            velocity: min(1.0, max(0.0, n.velocity)),
                            raw: None,
                        }
                    })
                    .collect::<Vec<_>>()
            };
            self.retarget(&mut notes, track);
            all.extend(notes.clone());
            let mut s = self.state.borrow_mut();
            let index = s.layers.len();
            let mut layer = Layer {
                track: track as f64,
                notes,
                span,
                ..Layer::default()
            };
            if layer.span.is_none() {
                layer.set_span(
                    Some(State::derived_bounds(&layer, MAX_BEATS, bar))
                        .filter(|span| loop_format::valid_span(*span)),
                );
            }
            s.layers.push(layer);
            indexes.push(index);
        }
        self.cover(&all, part_end).await?;
        {
            let mut s = self.state.borrow_mut();
            s.enter_paused_if_empty();
        }
        self.changed().await?;
        Ok(Some(indexes))
    }
    fn takes(&self, track: f64) -> Vec<TakeGroup> {
        let s = self.state.borrow();
        let mut out: Vec<TakeGroup> = vec![];
        for (layer, l) in s.layers.iter().enumerate() {
            if l.track != track {
                continue;
            }
            let Some(group) = l.group.filter(|g| *g != 0.0) else {
                continue;
            };
            let index = out
                .iter()
                .position(|g| g.group == group)
                .unwrap_or_else(|| {
                    out.push(TakeGroup {
                        group,
                        takes: vec![],
                    });
                    out.len() - 1
                });
            out[index].takes.push(Take {
                take: l.take,
                layer,
                notes: l.notes.len(),
                active: l.active == Some(true),
            });
        }
        out
    }
    async fn choose_take(&self, group: f64, take: f64) -> Result<bool> {
        if group == 0.0 || group.is_nan() || self.state.borrow().recording_group(group) {
            return Ok(false);
        }
        let pick = self
            .state
            .borrow()
            .layers
            .iter()
            .position(|l| l.group == Some(group) && l.take == Some(take));
        let Some(pick) = pick else {
            return Ok(false);
        };
        if self.state.borrow().layers[pick].active == Some(true) {
            return Ok(false);
        }
        {
            let mut s = self.state.borrow_mut();
            s.remember("take", None);
            for (i, l) in s.layers.iter_mut().enumerate() {
                if l.group == Some(group) {
                    l.active = Some(i == pick);
                }
            }
        }
        self.changed().await?;
        Ok(true)
    }
    async fn delete_take(&self, group: f64, take: f64) -> Result<bool> {
        if group == 0.0 || group.is_nan() || self.state.borrow().recording_group(group) {
            return Ok(false);
        }
        {
            let mut s = self.state.borrow_mut();
            let members: Vec<usize> = (0..s.layers.len())
                .filter(|&i| s.layers[i].group == Some(group))
                .collect();
            let Some(pick) = members
                .iter()
                .copied()
                .find(|&i| s.layers[i].take == Some(take))
            else {
                return Ok(false);
            };
            if members.len() < 2 {
                return Ok(false);
            }
            s.remember("take", None);
            let playing = s.layers[pick].active == Some(true);
            s.layers.remove(pick);
            if playing {
                let rest: Vec<usize> = members
                    .iter()
                    .filter(|&&i| i != pick)
                    .map(|&i| if i > pick { i - 1 } else { i })
                    .collect();
                let next = rest
                    .iter()
                    .rev()
                    .find(|&&i| i < pick)
                    .or(rest.first())
                    .copied();
                for &i in &rest {
                    s.layers[i].active = Some(Some(i) == next);
                }
            }
        }
        self.changed().await?;
        Ok(true)
    }
    fn drawn(note: &LoopNote, track: usize, layer: usize) -> DrawnNote {
        DrawnNote {
            id: Some(note.id),
            beat: note.beat,
            duration: note.duration,
            midi: note.midi,
            velocity: note.velocity,
            track,
            layer,
            raw: note.raw,
            group: None,
            take: None,
            active: None,
            draft: None,
            open: None,
        }
    }
    async fn pass(&self) -> Result<Vec<DrawnNote>> {
        let (mut out, has_input, track, layer) = {
            let s = self.state.borrow();
            if s.draft.is_empty() && s.input.len() == 0 {
                return Ok(vec![]);
            }
            let list = s
                .draft
                .iter()
                .map(|n| {
                    let mut note = Self::drawn(n, s.armed, s.layers.len());
                    note.id = None;
                    note.draft = Some(true);
                    note
                })
                .collect::<Vec<_>>();
            (list, s.input.len() > 0, s.armed, s.layers.len())
        };
        if has_input {
            let now = self.live_beat().await?;
            let s = self.state.borrow();
            let began = s.lap_start();
            for entry in &s.input.items {
                let from = entry.value.beat;
                let (beat, duration) = match began.filter(|began| from < began - 1e-9) {
                    None => (s.real(from), s.span(max(0.0, now - from))),
                    Some(began) => s.on_downbeat(from, now, began).map_or_else(
                        || (s.real(from), min(now, began) - from),
                        |duration| (s.loop_lo(), duration),
                    ),
                };
                out.push(DrawnNote {
                    id: None,
                    beat,
                    duration,
                    midi: entry.key,
                    velocity: entry.value.velocity,
                    track,
                    layer,
                    raw: None,
                    group: None,
                    take: None,
                    active: None,
                    draft: None,
                    open: Some(true),
                });
            }
        }
        Ok(out)
    }
    async fn notes(&self, all: bool, with_pass: bool) -> Result<NotesView> {
        let (mut notes, revision, has_pass) = {
            let s = self.state.borrow();
            let mut notes = vec![];
            for (layer, l) in s.layers.iter().enumerate() {
                if !all && l.group.is_some_and(|g| g != 0.0) && l.active != Some(true) {
                    continue;
                }
                for n in &l.notes {
                    // Notes a trim hides are listed only with `all`, as not
                    // sounding (active false), as an inactive take's are.
                    let sounds = loop_format::sounds(l, n);
                    if !all && !sounds {
                        continue;
                    }
                    let mut note = Self::drawn(n, l.track as usize, layer);
                    if let Some(group) = l.group.filter(|g| *g != 0.0) {
                        note.group = Some(group);
                        note.take = l.take;
                        note.active = Some(l.active == Some(true));
                    }
                    if !sounds {
                        note.active = Some(false);
                    }
                    notes.push(note);
                }
            }
            (
                notes,
                s.notes_revision,
                with_pass && (!s.draft.is_empty() || s.input.len() > 0),
            )
        };
        if has_pass {
            notes.extend(self.pass().await?);
        }
        Ok(NotesView {
            revision,
            cached: !has_pass,
            notes,
        })
    }
    async fn regions(&self) -> Result<RegionsView> {
        let bar = self.bar().await?;
        {
            let mut s = self.state.borrow_mut();
            if s.regions_cache.is_none() || s.regions_bar != bar {
                s.regions_bar = bar;
                s.regions_revision += 1;
                s.adopt_keys();
                let mut regions = vec![];
                let total: usize = s.layers.iter().map(loop_format::expanded_len).sum();
                for (layer, l) in s.layers.iter().enumerate() {
                    let bounds = s.region_bounds(layer, bar);
                    let group = l.group.filter(|g| *g != 0.0);
                    let count = group
                        .map(|g| {
                            s.layers
                                .iter()
                                .filter(|other| other.group == Some(g))
                                .count()
                        })
                        .unwrap_or(1);
                    let (move_limits, reach, members) = s.region_metrics(layer, bounds);
                    // The repeats a live loop may play: what the song's note
                    // limit leaves once this part's own repeats are taken out.
                    let own: usize = s
                        .group_members(layer)
                        .into_iter()
                        .map(|i| loop_format::expanded_len(&s.layers[i]) - s.layers[i].notes.len())
                        .sum();
                    let repeat_limit = if members == 0 {
                        MAX_REGION_REPEATS
                    } else {
                        repeat_capacity(total - own, members)
                    };
                    regions.push(Region {
                        track: l.track as usize,
                        layer,
                        start: bounds.start,
                        end: bounds.end,
                        move_limits,
                        reach,
                        bar,
                        repeat_limit,
                        group,
                        take: if group.is_some() { l.take } else { None },
                        take_count: count,
                        active: group.is_none() || l.active == Some(true),
                        live: None,
                        audio: l.audio.clone(),
                        key: l.key as f64,
                        loop_end: l.loop_end,
                        movement: s
                            .group_members(layer)
                            .iter()
                            .any(|&i| !s.layers[i].moves.is_empty()),
                    });
                }
                s.regions_cache = Some(regions);
            }
        }
        let (mut regions, revision, recording) = {
            let s = self.state.borrow();
            (
                s.regions_cache.clone().unwrap(),
                s.regions_revision,
                s.recording(),
            )
        };
        if !recording {
            return Ok(RegionsView {
                revision,
                cached: true,
                regions,
            });
        }
        let at = self.position().await?;
        let s = self.state.borrow();
        let Some(pass) = s.pass() else {
            return Ok(RegionsView {
                revision,
                cached: true,
                regions,
            });
        };
        // One live region per recording track: the armed track's, and the
        // audio take's when it records alongside a MIDI track.
        let audio_track = pass.audio.as_ref().map(|rec| rec.track);
        let mut live = vec![s.armed];
        live.extend(audio_track.filter(|&t| t != s.armed));
        for track in live {
            let run = pass.runs[track];
            let audio = pass.audio.as_ref().is_some_and(|rec| rec.track == track);
            regions.push(Region {
                track,
                layer: s.layers.len(),
                // Where the part will start: an audio take where it
                // began, notes at the bar where recording started.
                start: if s.length == 0.0 {
                    0.0
                } else if audio {
                    max(0.0, min(pass.start, at))
                } else {
                    s.recorded_span(&[], None)
                        .map_or(0.0, |[start, _]| min(start, at))
                },
                end: at,
                move_limits: [0.0, 0.0],
                reach: at,
                bar,
                repeat_limit: 0,
                group: (run.group != 0.0).then_some(run.group),
                take: Some(run.takes + 1.0),
                take_count: (run.takes + 1.0) as usize,
                active: true,
                live: Some(true),
                audio: pass
                    .audio
                    .as_ref()
                    .filter(|rec| rec.track == track)
                    .map(|rec| {
                        let at = if s.length == 0.0 || !s.looping {
                            rec.beat
                        } else {
                            rec.beat + s.loop_lo() - pass.cycle * s.loop_len()
                        };
                        AudioClip::new(rec.id.clone(), at)
                    }),
                key: 0.0,
                movement: false,
                loop_end: None,
            });
        }
        Ok(RegionsView {
            revision,
            cached: false,
            regions,
        })
    }
    async fn query(&self, query: Query) -> Result<Response> {
        Ok(match query {
            Query::Cycle => Response::Cycle(self.state.borrow().cycle_of()),
            Query::Punch => Response::Punch(self.state.borrow().punch),
            Query::WithAudio => {
                Response::OptionalNumber(self.state.borrow().with_audio_target().map(|t| t as f64))
            }
            Query::Muted(track) => {
                let s = self.state.borrow();
                Response::Bool(s.track(track).map(|t| s.muted[t]).unwrap_or(false))
            }
            Query::Soloed(track) => {
                let s = self.state.borrow();
                Response::Bool(s.track(track).map(|t| s.soloed[t]).unwrap_or(false))
            }
            Query::Quantized(track) => {
                let s = self.state.borrow();
                Response::Number(s.track(track).map(|t| s.quant[t]).unwrap_or(0.0))
            }
            Query::QuantizeStrength(track) => {
                let s = self.state.borrow();
                Response::Number(s.track(track).map(|t| s.strength[t]).unwrap_or(1.0))
            }
            Query::Instrument(track) => {
                let s = self.state.borrow();
                Response::Instrument(s.track(track).and_then(|t| s.inst[t].clone()))
            }
            Query::CanUndo => {
                let s = self.state.borrow();
                Response::Bool(s.recording() || !s.undos.is_empty())
            }
            Query::CanRedo => {
                let s = self.state.borrow();
                Response::Bool(!s.redos.is_empty() && !s.recording())
            }
            Query::Untouched => {
                let s = self.state.borrow();
                let mut steps = s.undos.iter().chain(&s.redos).flat_map(|h| &h.state);
                Response::Bool(
                    s.layers.is_empty()
                        && s.drums.is_none()
                        && steps.all(|s| s.layers.is_empty() && s.drums.is_none()),
                )
            }
            Query::Loop => Response::Bool(self.state.borrow().looping),
            Query::Position => Response::Number(self.position().await?),
            Query::State => Response::Mode(self.state.borrow().mode()),
            Query::Phase => Response::Phase(self.state.borrow().published_phase()),
            Query::AudioTake => Response::Take(
                self.state
                    .borrow()
                    .pass()
                    .and_then(|p| p.audio.as_ref())
                    .map(|rec| rec.id.clone()),
            ),
            Query::Drums => Response::Drums(self.state.borrow().drums.clone()),
            Query::Sound => Response::Sound(self.state.borrow().sound.clone().map(Box::new)),
            Query::Playable => Response::Bool(self.state.borrow().playable()),
            Query::Tracks => Response::Number(self.state.borrow().config.tracks as f64),
            Query::TracksInUse => Response::Number(self.state.borrow().tracks_in_use() as f64),
            Query::LayerCount => Response::Number(self.state.borrow().layers.len() as f64),
            Query::Length => Response::Number(self.state.borrow().length),
            Query::Armed => Response::Number(self.state.borrow().armed as f64),
            Query::CountIn => Response::Bool(self.state.borrow().counting()),
            Query::Beat => {
                let active = {
                    let s = self.state.borrow();
                    s.timer.is_some()
                        && (s.length != 0.0 || s.mode() == Mode::Recording)
                        && !s.waiting()
                };
                Response::OptionalNumber(if active {
                    Some(self.live_beat().await?)
                } else {
                    None
                })
            }
        })
    }
    async fn dispose(&self) -> Result<()> {
        let timer = {
            let mut s = self.state.borrow_mut();
            if s.disposed {
                return Ok(());
            }
            s.disposed = true;
            s.timer.take()
        };
        let mut first = None;
        if let Some(timer) = timer {
            if let Err(error) = self.unit(Effect::ClearTimer(timer)).await {
                first = Some(error);
            }
        }
        let now = match self.clock().await {
            Ok(now) => now,
            Err(error) => {
                first.get_or_insert(error);
                self.state.borrow().last_time
            }
        };
        let scheduled = {
            let s = self.state.borrow();
            !s.sched.queued.is_empty() || s.sched.click_last > now || s.sched.hit_last > now
        };
        if scheduled {
            if let Err(error) = self.unit(Effect::Cancel(now)).await {
                first.get_or_insert(error);
            }
        }
        let keys = {
            let s = self.state.borrow();
            let mut keys = s
                .sched
                .held
                .borrow()
                .items
                .iter()
                .map(|e| e.key)
                .collect::<Vec<_>>();
            for entry in &s.sched.host_notes.items {
                if !keys.iter().any(|key| same(*key, entry.key)) {
                    keys.push(entry.key);
                }
            }
            keys
        };
        for key in keys {
            if let Err(error) = self.off(key, None).await {
                first.get_or_insert(error);
            }
        }
        {
            let mut s = self.state.borrow_mut();
            s.sched.held.borrow_mut().clear();
            s.sched.host_notes.clear();
            s.sched.queued.clear();
            s.input.clear();
            s.draft.clear();
        }
        first.map_or(Ok(()), Err)
    }
    async fn dispatch(&self, command: Command) -> Result<Response> {
        if self.state.borrow().disposed && !matches!(command, Command::Dispose) {
            return Err(HostError::Disposed);
        }
        Ok(match command {
            Command::Tick => {
                self.tick().await?;
                Response::Unit
            }
            Command::Record => {
                self.record().await?;
                Response::Unit
            }
            Command::RecordTargets { midi, audio } => {
                Response::Bool(self.record_targets(midi, audio).await?)
            }
            Command::Finish(message) => {
                self.finish(message).await?;
                Response::Unit
            }
            Command::Play => {
                self.play(None).await?;
                Response::Unit
            }
            Command::PlayAt(when) => {
                self.play(Some(when)).await?;
                Response::Unit
            }
            Command::Stop(message) => {
                self.stop(message).await?;
                Response::Unit
            }
            Command::Undo => {
                self.undo().await?;
                Response::Unit
            }
            Command::Redo => {
                self.redo().await?;
                Response::Unit
            }
            Command::RememberSettings {
                changes,
                gesture,
                at,
            } => {
                let new = self
                    .state
                    .borrow_mut()
                    .remember_settings(changes, gesture, at);
                self.publish(String::new()).await?;
                // A new step is a change: whatever offered to undo the one
                // before it (a removed track's notice) is out of date.
                if new && self.state.borrow().has_content() {
                    self.changed_notice().await?;
                }
                Response::Unit
            }
            Command::TakeSettings => self.state.borrow_mut().take_settings(),
            Command::Clear => {
                self.clear().await?;
                Response::Unit
            }
            Command::NewSong => {
                self.new_song().await?;
                Response::Unit
            }
            Command::Capture {
                on,
                midi,
                velocity,
                at,
            } => {
                self.capture(on, midi, velocity, at).await?;
                Response::Unit
            }
            Command::Snapshot => Response::Document(self.state.borrow().snapshot()),
            Command::Load(data, message) => Response::Bool(self.load(data, message).await?),
            Command::Arm(track) => {
                self.arm(track).await?;
                Response::Unit
            }
            Command::Mute(track, on) => {
                self.mute(track, on).await?;
                Response::Unit
            }
            Command::Solo(track, on) => {
                self.solo(track, on).await?;
                Response::Unit
            }
            Command::ClearTrack(track) => {
                self.clear_track(track).await?;
                Response::Unit
            }
            Command::AddTrack => Response::Bool(self.add_track().await?),
            Command::ImportAudio { at, parts } => {
                Response::Number(self.import_audio(at, parts).await? as f64)
            }
            Command::RetimeAudio { parts, step } => {
                Response::Bool(self.retime_audio(parts, step).await?)
            }
            Command::Resync => Response::Bool(self.resync().await?),
            Command::DuplicateTrack { track, content } => Response::Bool(self.duplicate_track(track, content).await?),
            Command::RemoveTrack => Response::Bool(self.remove_track().await?),
            Command::RemoveTrackAt(track) => Response::Bool(self.remove_track_at(track).await?),
            Command::RenameTrack(track, name) => Response::Bool(self.rename_track(track, name).await?),
            Command::Notes { all, pass } => Response::Notes(self.notes(all, pass).await?),
            Command::Pass => Response::Pass(self.pass().await?),
            Command::Regions => Response::Regions(self.regions().await?),
            Command::Takes(track) => Response::Takes(self.takes(track)),
            Command::ChooseTake(group, take) => {
                Response::Bool(self.choose_take(group, take).await?)
            }
            Command::SetInstrument(track, id) => {
                self.set_instrument(track, id).await?;
                Response::Unit
            }
            Command::TrackInfo => Response::Tracks(self.state.borrow().track_info()),
            Command::SetLoop(on) => {
                self.set_loop(on).await?;
                Response::Unit
            }
            Command::AudioShape {
                index,
                gain,
                fade_in,
                fade_out,
                gesture,
            } => Response::Bool(self.audio_shape(index, gain, fade_in, fade_out, gesture).await?),
            Command::QuantizeStrength {
                track,
                strength,
                gesture,
            } => {
                self.quantize_strength(track, strength, gesture).await?;
                Response::Unit
            }
            Command::Quantize(track, d) => {
                self.quantize(track, d).await?;
                Response::Unit
            }
            Command::SetLength(beats) => {
                self.set_length(beats).await?;
                Response::Unit
            }
            Command::Locate(at) => {
                self.locate(at).await?;
                Response::Unit
            }
            Command::EditNote(id, change) => Response::Bool(self.edit_note(id, change).await?),
            Command::EditNotes(list) => Response::Number(self.edit_notes(list).await?),
            Command::DeleteNote(id) => Response::Bool(self.delete_note(id).await?),
            Command::DeleteNotes(ids) => Response::Number(self.delete_notes(ids).await?),
            Command::AddNote(track, change) => {
                Response::OptionalNumber(self.add_note(track, change).await?)
            }
            Command::BatchBegin => Response::Bool(self.batch_begin()),
            Command::BatchEnd => {
                self.batch_end().await?;
                Response::Unit
            }
            Command::SetCycle(start, end) => Response::Bool(self.set_cycle(start, end).await?),
            Command::Meter(meter) => Response::Bool(self.set_meter(meter).await?),
            Command::RegionMove {
                index,
                delta,
                track,
            } => Response::Bool(self.region_move(index, delta, track).await?),
            Command::RegionDelete(index) => Response::Bool(self.region_delete(index).await?),
            Command::RegionDuplicate { index, to, track } => {
                Response::OptionalNumber(self.region_duplicate(index, to, track).await?)
            }
            Command::RegionSplit(index, at) => Response::Bool(self.region_split(index, at).await?),
            Command::Section { op, to } => Response::Bool(self.section(op, to).await?),
            Command::RegionClearMovement(index) => {
                Response::Bool(self.region_clear_movement(index).await?)
            }
            Command::RegionLoop(index, times) => {
                Response::Bool(self.region_loop(index, times).await?)
            }
            Command::RegionTrim { index, start, end } => {
                Response::Bool(self.region_trim(index, start, end).await?)
            }
            Command::DeleteTake(group, take) => {
                Response::Bool(self.delete_take(group, take).await?)
            }
            Command::SetKind(track, kind) => Response::Bool(self.set_kind(track, kind).await?),
            Command::SetPunch(range) => Response::Bool(self.set_punch(range).await?),
            Command::SetSound(sound) => {
                self.set_sound(sound).await?;
                Response::Unit
            }
            Command::KeepPhrase { region, track, at, instrument } => {
                let bar = self.bar().await?;
                let clip = Clip { kind: "note-regions".into(), version: 2, regions: vec![region] };
                let keep = region_clip::Keep { instrument, performance: None };
                Response::Indexes(self.paste_complete(clip, Some(track), at, bar, "recall", Some(keep)).await?)
            }
            Command::KeepPerformance { region, track, at, instrument, alternative, source, controls, wheels, moves } => {
                let bar = self.bar().await?;
                let clip = Clip { kind: "note-regions".into(), version: 2, regions: vec![region] };
                let keep = region_clip::Keep {
                    instrument,
                    performance: Some(region_clip::Performance { alternative, source, controls, wheels, moves }),
                };
                Response::Indexes(self.paste_complete(clip, Some(track), at, bar, "recall", Some(keep)).await?)
            }
            Command::RegionsCopy(indexes) => Response::Clip(self.regions_copy(indexes).await?),
            Command::RegionsPaste { clip, track, beat } => {
                Response::Indexes(self.regions_paste(clip, track, beat).await?)
            }
            Command::Drum { edit, gesture } => {
                Response::OptionalNumber(self.drum(edit, gesture).await?)
            }
            Command::DrumFill(on) => {
                self.drum_fill(on).await?;
                Response::Unit
            }
            Command::Shared { edit, gesture } => Response::Bool(self.edit_shared(edit, gesture).await?),
            Command::Lane { strip, to, points } => Response::Bool(self.set_lane(strip, to, points).await?),
            Command::Volume { strip, points } => Response::Bool(self.set_volume_lane(strip, points).await?),
            Command::Rack {
                strip,
                rack,
                gesture,
            } => Response::Bool(self.set_rack(strip, rack, gesture).await?),
            Command::Query(query) => return self.query(query).await,
            Command::Dispose => {
                self.dispose().await?;
                Response::Unit
            }
        })
    }
}

// Browser ABI. Numeric commands/effects cross the hot path; only documents and
// view data use JSON. Registry-owned initialized buffers never transfer ownership.
#[derive(Default)]
struct WireState {
    status: u32,
    kind: u32,
    fields: [f64; 6],
    output: Vec<u8>,
}
struct WebOperation {
    owner: u32,
    operation: Operation,
    wire: WireState,
}
#[derive(Default)]
struct Registry {
    next: u32,
    loopers: BTreeMap<u32, Rc<Looper>>,
    operations: BTreeMap<u32, Rc<RefCell<WebOperation>>>,
    buffers: BTreeMap<u32, Vec<u8>>,
}
impl Registry {
    fn id(&mut self) -> u32 {
        self.next = self.next.checked_add(1).expect("looper handles exhausted");
        self.next
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
fn json<T: Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).expect("typed looper output is serializable")
}
fn effect_wire(effect: Effect) -> WireState {
    let mut w = WireState {
        status: 1,
        ..WireState::default()
    };
    match effect {
        Effect::Clock => w.kind = 1,
        Effect::Tempo => w.kind = 2,
        Effect::Meter => w.kind = 3,
        Effect::CountIn => w.kind = 4,
        Effect::NoteOn {
            midi,
            velocity,
            when,
            track,
        } => {
            w.kind = 5;
            w.fields = [
                midi,
                velocity,
                when.unwrap_or(0.0),
                track as f64,
                when.is_some() as u8 as f64,
                0.0,
            ];
        }
        Effect::NoteOff { midi, when, track } => {
            w.kind = 6;
            w.fields = [
                midi,
                when.unwrap_or(0.0),
                track as f64,
                when.is_some() as u8 as f64,
                0.0,
                0.0,
            ];
        }
        Effect::Cancel(now) => {
            w.kind = 7;
            w.fields[0] = now;
        }
        // The output is the moves, `[[from, to], ...]` (JSON).
        Effect::MoveTracks { moves } => {
            w.kind = 17;
            w.output = json(&moves);
        }
        Effect::Click {
            when,
            accent,
            beat,
            count,
        } => {
            w.kind = 8;
            w.fields = [
                when,
                accent as u8 as f64,
                beat,
                count as u8 as f64,
                0.0,
                0.0,
            ];
        }
        Effect::SetTimer(interval) => {
            w.kind = 9;
            w.fields[0] = interval;
        }
        Effect::ClearTimer(token) => {
            w.kind = 10;
            w.fields[0] = token as f64;
        }
        Effect::Publish(value) => {
            w.kind = 11;
            w.output = json(&value);
        }
        Effect::Changed => w.kind = 12,
        // Audio effects need a Config::audio host; the browser host has none.
        Effect::AudioRecord { track, beat, when } => {
            w.kind = 13;
            w.fields = [track as f64, beat, when, 0.0, 0.0, 0.0];
        }
        Effect::AudioStop { when } => {
            w.kind = 14;
            w.fields[0] = when;
        }
        Effect::Clip {
            track,
            id,
            when,
            offset,
            until,
            ..
        } => {
            w.kind = 15;
            w.fields = [track as f64, when, offset, until, 0.0, 0.0];
            w.output = id.into_bytes();
        }
        // The output is the hit's sound (JSON).
        Effect::Hit {
            voice,
            pad,
            velocity,
            when,
            beat,
            step,
            sound,
        } => {
            w.kind = 16;
            w.fields = [voice as f64, pad as f64, velocity, when, beat, step as f64];
            w.output = json(&sound);
        }
    }
    w
}
fn response_wire(response: Response) -> WireState {
    let mut w = WireState {
        status: 2,
        ..WireState::default()
    };
    match response {
        // Only the desktop host records settings, and it has no wire here.
        Response::Unit | Response::Settings(_) => {}
        Response::Bool(v) => {
            w.kind = 1;
            w.fields[0] = v as u8 as f64;
        }
        Response::Number(v) => {
            w.kind = 2;
            w.fields[0] = v;
        }
        Response::OptionalNumber(v) => {
            w.kind = 3;
            w.fields[0] = v.unwrap_or(0.0);
            w.fields[1] = v.is_some() as u8 as f64;
        }
        Response::Mode(v) => {
            w.kind = 4;
            w.output = json(&v);
        }
        Response::Cycle(v) => {
            w.kind = 5;
            w.output = json(&v);
        }
        Response::Document(v) => {
            w.kind = 6;
            w.output = json(&v);
        }
        Response::Notes(v) => {
            w.kind = 7;
            w.output = json(&v);
        }
        Response::Pass(v) => {
            w.kind = 8;
            w.output = json(&v);
        }
        Response::Regions(v) => {
            w.kind = 9;
            w.output = json(&v);
        }
        Response::Takes(v) => {
            w.kind = 10;
            w.output = json(&v);
        }
        Response::Tracks(v) => {
            w.kind = 11;
            w.output = json(&v);
        }
        Response::Instrument(v) => {
            w.kind = 12;
            w.output = json(&v);
        }
        Response::Clip(v) => {
            w.kind = 13;
            w.output = json(&v);
        }
        Response::Punch(v) => {
            w.kind = 5;
            w.output = json(&v);
        }
        Response::Phase(v) => {
            w.kind = 4;
            w.output = json(&v);
        }
        Response::Take(v) => {
            w.kind = 4;
            w.output = json(&v);
        }
        Response::Indexes(v) => {
            w.kind = 14;
            w.output = json(&v);
        }
        Response::Drums(v) => {
            w.kind = 15;
            w.output = json(&v);
        }
        Response::Sound(v) => {
            w.kind = 16;
            w.output = json(&v);
        }
    }
    w
}
fn command(kind: u32, a: f64, b: f64, c: f64, flags: u32, payload: &[u8]) -> Option<Command> {
    let value: serde_json::Value = if payload.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(payload).ok()?
    };
    let number = |v: &serde_json::Value| v.as_f64().unwrap_or(f64::NAN);
    let optional = |bit: u32, n: f64| (flags & bit != 0).then_some(n);
    let numbers = || {
        value
            .as_array()
            .map(|list| list.iter().map(number).collect())
            .unwrap_or_default()
    };
    let message = || value.as_str().unwrap_or_default().to_owned();
    Some(match kind {
        0 => Command::Tick,
        1 => Command::Record,
        2 => Command::Finish(message()),
        3 => Command::Play,
        4 => Command::Stop(message()),
        5 => Command::Undo,
        6 => Command::Redo,
        7 => Command::Clear,
        // Flag 1: the payload is the moment's renderer-clock seconds.
        8 => Command::Capture {
            on: a != 0.0,
            midi: b,
            velocity: c,
            at: (flags & 1 != 0).then(|| value.as_f64()).flatten(),
        },
        9 => Command::Snapshot,
        10 => Command::Load(
            serde_json::from_value(value.get("document")?.clone()).ok()?,
            value
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or_default()
                .to_owned(),
        ),
        11 => Command::Arm(a),
        12 => Command::Mute(a, b != 0.0),
        13 => Command::Solo(a, b != 0.0),
        14 => Command::ClearTrack(a),
        15 => Command::Notes {
            all: flags & 1 != 0,
            pass: flags & 2 != 0,
        },
        16 => Command::Pass,
        17 => Command::Regions,
        18 => Command::Takes(a),
        19 => Command::ChooseTake(a, b),
        20 => Command::SetInstrument(a, serde_json::from_value(value).ok()?),
        21 => Command::TrackInfo,
        22 => Command::SetLoop(a != 0.0),
        23 => Command::Quantize(a, b),
        61 => Command::AudioShape {
            index: a,
            gain: value.get("gain").and_then(serde_json::Value::as_f64),
            fade_in: value.get("fadeIn").and_then(serde_json::Value::as_f64),
            fade_out: value.get("fadeOut").and_then(serde_json::Value::as_f64),
            gesture: value.get("gesture").and_then(serde_json::Value::as_u64),
        },
        62 => Command::Section {
            op: match a as u8 {
                0 => SectionOp::Move,
                1 => SectionOp::Duplicate,
                2 => SectionOp::Insert,
                3 => SectionOp::Delete,
                _ => return None,
            },
            to: optional(1, b),
        },
        60 => Command::QuantizeStrength {
            track: a,
            strength: b,
            gesture: optional(1, c).map(|g| g as u64),
        },
        24 => Command::SetLength(a),
        25 => Command::Locate(a),
        26 => Command::EditNote(a, serde_json::from_value(value).ok()?),
        27 => Command::EditNotes(serde_json::from_value(value).ok()?),
        28 => Command::DeleteNote(a),
        29 => Command::DeleteNotes(numbers()),
        30 => Command::AddNote(a, serde_json::from_value(value).ok()?),
        31 => Command::BatchBegin,
        32 => Command::BatchEnd,
        33 => Command::SetCycle(optional(1, a), optional(2, b)),
        // The numbers as written: 6/8 is (6, 8).
        63 => Command::Meter(TimeSignature::new(a as u8, b as u8)?),
        34 => Command::RegionMove {
            index: a,
            delta: b,
            track: optional(1, c),
        },
        35 => Command::RegionDelete(a),
        36 => Command::RegionDuplicate {
            index: a,
            to: optional(1, b),
            track: optional(2, c),
        },
        37 => Command::RegionSplit(a, b),
        38 => Command::RegionLoop(a, b),
        39 => Command::RegionsCopy(numbers()),
        40 => {
            if value
                .get("clip")
                .and_then(|v| v.get("version"))
                .is_some_and(|v| v.as_u64() != Some(1) && v.as_u64() != Some(2))
            {
                return Some(Command::RegionsPaste {
                    clip: None,
                    track: optional(1, a),
                    beat: optional(2, b),
                });
            }
            if value
                .get("clip")
                .and_then(|c| c.get("version"))
                .and_then(|v| v.as_u64())
                == Some(2)
            {
                let clip =
                    region_clip::complete_from_value(&value["clip"], usize::MAX).map(|complete| {
                        PastedClip {
                            regions: vec![],
                            complete: Some(complete),
                        }
                    });
                return Some(Command::RegionsPaste {
                    clip,
                    track: optional(1, a),
                    beat: optional(2, b),
                });
            }
            let clip = value
                .get("clip")
                .and_then(|v| v.get("regions"))
                .and_then(|v| v.as_array())
                .map(|regions| PastedClip {
                    complete: None,
                    regions: regions
                        .iter()
                        .map(|r| PastedRegion {
                            track: r.get("track").and_then(|v| v.as_f64()),
                            span: (r.get("start").is_some() || r.get("end").is_some())
                                .then(|| [number(&r["start"]), number(&r["end"])]),
                            notes: r
                                .get("notes")
                                .and_then(|v| v.as_array())
                                .map(|notes| {
                                    notes
                                        .iter()
                                        .map(|n| RegionClipNote {
                                            raw: None,
                                            beat: number(&n["beat"]),
                                            duration: number(&n["duration"]),
                                            midi: number(&n["midi"]),
                                            velocity: number(&n["velocity"]),
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                        })
                        .collect(),
                });
            Command::RegionsPaste {
                clip,
                track: optional(1, a),
                beat: optional(2, b),
            }
        }
        45 => Command::RegionTrim {
            index: a,
            start: b,
            end: c,
        },
        46 => Command::DeleteTake(a, b),
        // A host made with audio (note_looper_new's `audio`): a track's kind
        // (b: 1 audio, 0 MIDI), and a pass's targets (flag 1: the MIDI
        // track a, flag 2: the audio track b).
        47 => Command::SetKind(
            a,
            if b != 0.0 {
                TrackKind::Audio
            } else {
                TrackKind::Midi
            },
        ),
        48 => Command::RecordTargets {
            midi: optional(1, a),
            audio: optional(2, b),
        },
        50 => Command::Query(match a as u32 {
            0 => Query::Cycle,
            1 => Query::Muted(b),
            2 => Query::Soloed(b),
            3 => Query::Quantized(b),
            19 => Query::QuantizeStrength(b),
            4 => Query::Instrument(b),
            5 => Query::CanUndo,
            6 => Query::CanRedo,
            7 => Query::Loop,
            8 => Query::Position,
            9 => Query::State,
            10 => Query::Tracks,
            11 => Query::LayerCount,
            12 => Query::Length,
            13 => Query::Armed,
            14 => Query::CountIn,
            15 => Query::Beat,
            16 => Query::Drums,
            17 => Query::Playable,
            18 => Query::TracksInUse,
            _ => return None,
        }),
        51 => Command::Dispose,
        // A drum edit: the payload is the edit (JSON); flag 1: `a` is its
        // gesture id.
        52 => Command::Drum {
            edit: serde_json::from_value(value).ok()?,
            gesture: (flags & 1 != 0 && a.is_finite() && a >= 0.0).then_some(a as u64),
        },
        53 => Command::DrumFill(a != 0.0),
        54 => Command::AddTrack,
        55 => Command::RemoveTrack,
        56 => Command::RenameTrack(a, value.as_str().map(str::to_owned)),
        57 => Command::RemoveTrackAt(a),
        59 => Command::RegionClearMovement(a),
        58 if a >= 0.0 && a.fract() == 0.0 => Command::DuplicateTrack { track: a as usize, content: b != 0.0 },
        _ => return None,
    })
}
#[no_mangle]
pub extern "C" fn note_looper_version() -> u32 {
    2
}
#[no_mangle]
pub extern "C" fn note_looper_new(
    tracks: u32,
    lookahead: f64,
    lead: f64,
    looping: u32,
    interval: f64,
    click: u32,
    // A host that records and plays audio tracks (a test desktop host); the
    // website passes none (0). Its count-in floor is the host's own.
    audio: u32,
    // Each song uses its own number of tracks (`Config::variable_tracks`:
    // a test desktop host); the website passes none (0), and every song
    // uses all `tracks`.
    variable_tracks: u32,
) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        r.loopers.insert(
            id,
            Rc::new(Looper::new(Config {
                tracks: tracks as usize,
                lookahead,
                lead,
                looping: looping != 0,
                interval,
                click: click != 0,
                audio: audio != 0,
                audio_count_in: 0.0,
                variable_tracks: variable_tracks != 0,
                ..Config::default()
            })),
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_looper_free(handle: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.operations.retain(|_, o| o.borrow().owner != handle);
        r.loopers.remove(&handle);
    });
}
#[no_mangle]
pub extern "C" fn note_looper_buffer_new(length: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let id = r.id();
        r.buffers.insert(id, vec![0; length as usize]);
        id
    })
}
#[no_mangle]
pub extern "C" fn note_looper_buffer_ptr(id: u32) -> *mut u8 {
    REGISTRY.with(|r| {
        r.borrow_mut()
            .buffers
            .get_mut(&id)
            .map(|v| v.as_mut_ptr())
            .unwrap_or(std::ptr::null_mut())
    })
}
#[no_mangle]
pub extern "C" fn note_looper_buffer_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_looper_begin(
    handle: u32,
    kind: u32,
    a: f64,
    b: f64,
    c: f64,
    flags: u32,
    payload: u32,
) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(looper) = r.loopers.get(&handle) else {
            return 0;
        };
        let Some(command) = command(
            kind,
            a,
            b,
            c,
            flags,
            r.buffers
                .get(&payload)
                .map(Vec::as_slice)
                .unwrap_or_default(),
        ) else {
            return 0;
        };
        let operation = looper.begin(command);
        let id = r.id();
        r.operations.insert(
            id,
            Rc::new(RefCell::new(WebOperation {
                owner: handle,
                operation,
                wire: WireState::default(),
            })),
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_looper_next(id: u32, reply: u32, value: f64) -> u32 {
    let Some(operation) = REGISTRY.with(|r| r.borrow().operations.get(&id).cloned()) else {
        return 0;
    };
    let reply = match reply {
        0 => None,
        1 => Some(Ok(Reply::Unit)),
        2 => Some(Ok(Reply::Number(value))),
        3 => Some(Ok(Reply::Timer((value != 0.0).then_some(value as u32)))),
        4 => Some(Err(HostError::Thrown(value as u32))),
        _ => Some(Err(HostError::InvalidReply)),
    };
    let mut operation = operation.borrow_mut();
    operation.wire = match operation.operation.advance(reply) {
        Advance::Effect(v) => effect_wire(v),
        Advance::Complete(v) => response_wire(v),
        Advance::Waiting => WireState {
            status: 4,
            ..WireState::default()
        },
        Advance::Failed(error) => {
            let (mut kind, mut fields) = (2, [0.0; 6]);
            match error {
                HostError::Thrown(token) => {
                    kind = 1;
                    fields[0] = token as f64;
                }
                HostError::Disposed => kind = 3,
                HostError::InvalidReply => {}
            }
            WireState {
                status: 3,
                kind,
                fields,
                output: vec![],
            }
        }
    };
    operation.wire.status
}
#[no_mangle]
pub extern "C" fn note_looper_kind(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .map(|o| o.borrow().wire.kind)
            .unwrap_or(0)
    })
}
#[no_mangle]
pub extern "C" fn note_looper_field(id: u32, index: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|o| o.borrow().wire.fields.get(index as usize).copied())
            .unwrap_or(0.0)
    })
}
#[no_mangle]
pub extern "C" fn note_looper_output_ptr(id: u32) -> *const u8 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .map(|o| o.borrow().wire.output.as_ptr())
            .unwrap_or(std::ptr::null())
    })
}
#[no_mangle]
pub extern "C" fn note_looper_output_len(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .map(|o| o.borrow().wire.output.len() as u32)
            .unwrap_or(0)
    })
}
#[no_mangle]
pub extern "C" fn note_looper_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_looper_notes_revision(id: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .loopers
            .get(&id)
            .map(|l| l.state.borrow().notes_revision as f64)
            .unwrap_or(-1.0)
    })
}
#[no_mangle]
pub extern "C" fn note_looper_has_pass(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .loopers
            .get(&id)
            .map(|l| {
                let s = l.state.borrow();
                (!s.draft.is_empty() || s.input.len() > 0) as u32
            })
            .unwrap_or(0)
    })
}
#[no_mangle]
pub extern "C" fn note_looper_live_loopers() -> u32 {
    REGISTRY.with(|r| r.borrow().loopers.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_looper_live_operations() -> u32 {
    REGISTRY.with(|r| r.borrow().operations.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_looper_live_buffers() -> u32 {
    REGISTRY.with(|r| r.borrow().buffers.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Host {
        time: f64,
        events: Vec<Effect>,
    }
    impl Host {
        fn run(&mut self, looper: &Looper, command: Command) -> Response {
            self.run_at(looper, command, None)
        }
        fn run_at(&mut self, looper: &Looper, command: Command, moment: Option<f64>) -> Response {
            let mut operation = looper.begin_at(command, moment);
            let mut reply = None;
            loop {
                match operation.advance(reply.take()) {
                    Advance::Complete(value) => return value,
                    Advance::Failed(error) => panic!("host operation failed: {error:?}"),
                    Advance::Waiting => panic!("missing effect"),
                    Advance::Effect(effect) => {
                        let result = match effect {
                            Effect::Clock => Reply::Number(self.time),
                            Effect::Tempo => Reply::Number(120.0),
                            Effect::Meter => Reply::Number(4.0),
                            Effect::CountIn => Reply::Number(0.0),
                            Effect::SetTimer(_) => Reply::Timer(Some(1)),
                            Effect::AudioRecord { .. } => Reply::Number(7.0),
                            _ => Reply::Unit,
                        };
                        self.events.push(effect);
                        reply = Some(Ok(result));
                    }
                }
            }
        }
    }

    fn audio_config() -> Config {
        Config {
            audio: true,
            lookahead: 0.1,
            // These tests start audio takes at once; the floor has its own.
            audio_count_in: 0.0,
            ..Config::default()
        }
    }
    fn clips(events: &[Effect]) -> Vec<(usize, String, f64, f64, f64)> {
        events
            .iter()
            .filter_map(|e| match e {
                Effect::Clip {
                    track,
                    id,
                    when,
                    offset,
                    until,
                    ..
                } => Some((*track, id.clone(), *when, *offset, *until)),
                _ => None,
            })
            .collect()
    }
    fn tick_to(host: &mut Host, looper: &Looper, to: f64) {
        while host.time < to - 1e-9 {
            host.time = (host.time + 0.01).min(to);
            host.run(looper, Command::Tick);
        }
    }
    fn document(looper: &Looper, host: &mut Host) -> Document {
        let Response::Document(Some(doc)) = host.run(looper, Command::Snapshot) else {
            panic!("document")
        };
        doc
    }
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }
    /// A command's moment places where the notes it ends end: at that
    /// moment's beat, even between the transport's ticks (a stop handled
    /// before the transport caught up), never after now; without a moment
    /// (the page) they end at the transport's beat as before.
    #[test]
    fn a_commands_moment_is_where_its_held_notes_end() {
        let held = |moment: Option<f64>| {
            let looper = Looper::new(Config::default());
            let mut host = Host {
                time: 0.0,
                events: vec![],
            };
            host.run(&looper, Command::Record);
            for midi in [60.0, 64.0] {
                let on = Command::Capture {
                    on: true,
                    midi,
                    velocity: 0.5,
                    at: None,
                };
                host.run(&looper, on);
            }
            tick_to(&mut host, &looper, 0.5);
            // Now is past the last tick (beat 1 at 0.5 s).
            host.time = 0.52;
            host.run_at(&looper, Command::Stop(String::new()), moment);
            let doc = document(&looper, &mut host);
            let durations: Vec<f64> = doc.layers[0].notes.iter().map(|n| n.duration).collect();
            assert_eq!(durations.len(), 2);
            assert!(close(durations[0], durations[1]), "{durations:?}");
            durations[0]
        };
        // Without a moment: the transport's beat at the last tick.
        assert!(close(held(None), 1.0));
        // Before the last tick, between it and now, and after now.
        assert!(close(held(Some(0.49)), 0.98));
        assert!(close(held(Some(0.515)), 1.03));
        assert!(close(held(Some(0.6)), 1.04));
        assert!(close(held(Some(f64::NAN)), 1.0));
    }
    #[test]
    fn song_sound_rides_with_the_document_and_survives_undo_and_reload() {
        let looper = Looper::new(audio_config());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        let sound = loop_format::SongSound {
            environment: Some(loop_format::FieldSound {
                character: "big-hall".into(),
                axes: [0.3, 0.7],
                parameters: Default::default(),
                own: false,
            }),
            tracks: vec![loop_format::TrackSound::default()],
        };
        host.run(&looper, Command::SetSound(Some(sound.clone())));
        host.run(&looper, Command::Record);
        host.run(
            &looper,
            Command::Capture {
                on: true,
                midi: 60.0,
                velocity: 0.5,
                at: None,
            },
        );
        tick_to(&mut host, &looper, 0.5);
        host.run(
            &looper,
            Command::Capture {
                on: false,
                midi: 60.0,
                velocity: 0.0,
                at: None,
            },
        );
        host.run(&looper, Command::Finish(String::new()));
        let doc = document(&looper, &mut host);
        let stored = doc.sound.clone().unwrap();
        assert_eq!(stored.tracks.len(), crate::config::TRACK_COUNT, "padded to the tracks");
        assert_eq!(stored.environment, sound.environment);
        assert_eq!(doc.version, 3);
        let value = serde_json::to_value(&doc).unwrap();
        assert_eq!(value["sound"]["environment"]["character"], "big-hall");
        // Undo keeps the sound (it is not an edit of the arrangement).
        host.run(&looper, Command::Undo);
        host.run(&looper, Command::Redo);
        assert_eq!(document(&looper, &mut host).sound, Some(stored.clone()));
        // A reopened document restores it; clearing it returns to version 2.
        let fresh = Looper::new(audio_config());
        let reread: Document = serde_json::from_value(value).unwrap();
        assert!(matches!(
            host.run(&fresh, Command::Load(reread, String::new())),
            Response::Bool(true)
        ));
        assert_eq!(document(&fresh, &mut host).sound, Some(stored));
        host.run(&fresh, Command::SetSound(None));
        let cleared = document(&fresh, &mut host);
        assert!(cleared.sound.is_none());
        assert_eq!(cleared.version, 2);
    }
    #[test]
    fn the_wasm_host_names_a_tracks_kind_and_a_passs_targets() {
        assert!(matches!(
            command(47, 1.0, 1.0, 0.0, 0, &[]),
            Some(Command::SetKind(t, TrackKind::Audio)) if t == 1.0
        ));
        assert!(matches!(
            command(47, 0.0, 0.0, 0.0, 0, &[]),
            Some(Command::SetKind(t, TrackKind::Midi)) if t == 0.0
        ));
        assert!(matches!(
            command(48, 0.0, 1.0, 0.0, 3, &[]),
            Some(Command::RecordTargets { midi: Some(m), audio: Some(a) }) if m == 0.0 && a == 1.0
        ));
        assert!(matches!(
            command(48, 0.0, 1.0, 0.0, 2, &[]),
            Some(Command::RecordTargets { midi: None, audio: Some(a) }) if a == 1.0
        ));
        // A browser looper (no audio) keeps refusing an audio track's takes.
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        assert!(matches!(
            host.run(
                &looper,
                Command::RecordTargets {
                    midi: None,
                    audio: Some(0.0)
                }
            ),
            Response::Bool(false)
        ));
    }
    #[test]
    fn audio_track_records_a_take_without_waiting_and_plays_it_in_sync() {
        let looper = Looper::new(audio_config());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        assert!(matches!(
            host.run(&looper, Command::SetKind(0.0, TrackKind::Audio)),
            Response::Bool(true)
        ));
        host.run(&looper, Command::Record);
        // No first-note wait: the take starts at once, at beat 0.
        assert!(host.events.iter().any(|e| matches!(e,
            Effect::AudioRecord { track: 0, beat, when } if *beat == 0.0 && *when == 0.0)));
        // Notes played on an audio track are not recorded.
        host.run(
            &looper,
            Command::Capture {
                on: true,
                midi: 60.0,
                velocity: 0.5,
                at: None,
            },
        );
        tick_to(&mut host, &looper, 3.9);
        host.events.clear();
        host.run(&looper, Command::Finish(String::new()));
        assert!(host
            .events
            .iter()
            .any(|e| matches!(e, Effect::AudioStop { when } if close(*when, 3.9))));
        let doc = document(&looper, &mut host);
        assert_eq!(doc.version, 3);
        assert_eq!(doc.kinds[..2], [TrackKind::Audio, TrackKind::Midi]);
        assert_eq!(doc.length, 8.0);
        assert_eq!(doc.layers.len(), 1);
        let layer = &doc.layers[0];
        assert!(layer.notes.is_empty());
        assert_eq!(layer.audio.as_ref().unwrap().id, "take-7");
        assert_eq!(layer.audio.as_ref().unwrap().at, 0.0);
        let span = layer.span.unwrap();
        assert!(span[0] == 0.0 && close(span[1], 7.8));
        // Playback restarts at beat 0 and the take sounds from its start.
        let started = clips(&host.events);
        assert_eq!(started.len(), 1);
        let (track, id, when, offset, until) = started[0].clone();
        assert_eq!((track, id.as_str()), (0, "take-7"));
        assert!(close(when, 3.9) && close(offset, 0.0) && close(until, 3.9 + 7.8 * 0.5));
        // The next loop pass is scheduled ahead, sample-for-sample one loop later.
        host.events.clear();
        tick_to(&mut host, &looper, 3.9 + 4.0 - 0.05);
        let next = clips(&host.events);
        assert_eq!(next.len(), 1);
        assert!(close(next[0].2, 3.9 + 4.0) && close(next[0].3, 0.0));
        // The document round-trips through the stored format.
        let value = serde_json::to_value(&doc).unwrap();
        assert_eq!(value["version"], 3);
        assert_eq!(value["kinds"], serde_json::json!((0..crate::config::TRACK_COUNT).map(|t| if t == 0 { "audio" } else { "midi" }).collect::<Vec<_>>()));
        let clean = loop_format::sanitize_audio(&value, 2).unwrap();
        assert_eq!(clean.layers, doc.layers);
        // Stop withdraws sounding clips.
        host.events.clear();
        host.run(&looper, Command::Stop(String::new()));
        assert!(host.events.iter().any(|e| matches!(e, Effect::Cancel(_))));
    }
    #[test]
    fn audio_count_in_keeps_pre_roll_before_the_song() {
        let looper = Looper::new(audio_config());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        host.run(&looper, Command::SetKind(1.0, TrackKind::Audio));
        host.run(&looper, Command::Arm(1.0));
        let mut operation = looper.begin(Command::Record);
        let mut reply = None;
        let mut record = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Complete(_) => break,
                Advance::Effect(effect) => {
                    reply = Some(Ok(match &effect {
                        Effect::Clock => Reply::Number(0.0),
                        Effect::Tempo => Reply::Number(120.0),
                        Effect::Meter => Reply::Number(4.0),
                        Effect::CountIn => Reply::Number(1.0),
                        Effect::SetTimer(_) => Reply::Timer(Some(1)),
                        Effect::AudioRecord { beat, .. } => {
                            record = Some(*beat);
                            Reply::Number(3.0)
                        }
                        _ => Reply::Unit,
                    }));
                }
                _ => panic!("unexpected continuation"),
            }
        }
        assert_eq!(record, Some(-4.0));
        tick_to(&mut host, &looper, 2.0 + 2.0);
        host.run(&looper, Command::Finish(String::new()));
        let doc = document(&looper, &mut host);
        let layer = &doc.layers[0];
        assert_eq!(layer.track, 1.0);
        assert_eq!(layer.audio.as_ref().unwrap().at, -4.0);
        assert_eq!(layer.audio.as_ref().unwrap().id, "take-3");
        assert!(layer.span.unwrap()[0] == 0.0 && close(layer.span.unwrap()[1], 4.0));
        // At beat 0 the file plays from its pre-roll offset (4 beats = 2 s).
        let started = clips(&host.events);
        assert!(close(started.last().unwrap().3, 2.0));
    }
    /// ts-ui cross-area 2: the page worked the audio floor out again
    /// (AUDIO_COUNT_IN_BARS). The engine publishes the count-in's length.
    #[test]
    fn a_count_in_publishes_its_length_with_the_audio_floor() {
        let looper = Looper::new(Config {
            audio_count_in: 1.0,
            ..audio_config()
        });
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        host.run(&looper, Command::SetKind(1.0, TrackKind::Audio));
        host.run(&looper, Command::Arm(1.0));
        let mut operation = looper.begin(Command::Record);
        let (mut reply, mut published) = (None, None);
        loop {
            match operation.advance(reply.take()) {
                Advance::Complete(_) => break,
                Advance::Effect(effect) => {
                    reply = Some(Ok(match &effect {
                        Effect::Clock => Reply::Number(0.0),
                        Effect::Tempo => Reply::Number(120.0),
                        Effect::Meter => Reply::Number(4.0),
                        // The count-in setting is off: the audio take's floor counts.
                        Effect::CountIn => Reply::Number(0.0),
                        Effect::SetTimer(_) => Reply::Timer(Some(1)),
                        Effect::AudioRecord { .. } => Reply::Number(3.0),
                        Effect::Publish(p) => {
                            published = Some(p.clone());
                            Reply::Unit
                        }
                        _ => Reply::Unit,
                    }));
                }
                _ => panic!("unexpected continuation"),
            }
        }
        let p = published.expect("a publication");
        assert_eq!(p.phase, Phase::CountIn);
        assert_eq!(p.count_beats, Some(4.0), "one bar of 4 beats");
        // Once the count-in is over, it publishes none.
        tick_to(&mut host, &looper, 2.5);
        let last = host.events.iter().rev().find_map(|e| match e {
            Effect::Publish(p) => Some(p.clone()),
            _ => None,
        });
        let last = last.expect("a later publication");
        assert_eq!(last.phase, Phase::Recording);
        assert_eq!(last.count_beats, None);
    }
    #[test]
    fn audio_cycle_passes_become_takes_of_one_recording() {
        let looper = Looper::new(audio_config());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        // A one-bar MIDI part sets the loop.
        let doc = Document::from(
            loop_format::sanitize(
                &serde_json::json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]}),
                2,
            )
            .unwrap(),
        );
        host.run(&looper, Command::Load(doc, String::new()));
        host.run(&looper, Command::SetKind(1.0, TrackKind::Audio));
        host.run(&looper, Command::Arm(1.0));
        host.run(&looper, Command::Record);
        // Two full passes (2 s each at 120 bpm) and half of a third.
        tick_to(&mut host, &looper, 5.0);
        host.run(&looper, Command::Finish(String::new()));
        let doc = document(&looper, &mut host);
        let takes: Vec<_> = doc.layers.iter().filter(|l| l.audio.is_some()).collect();
        assert_eq!(takes.len(), 3);
        let group = takes[0].group.unwrap();
        assert!(takes.iter().all(|l| l.group == Some(group)));
        // One file; each pass sees it one loop (4 beats) further in.
        let ats: Vec<f64> = takes.iter().map(|l| l.audio.as_ref().unwrap().at).collect();
        assert!(takes
            .iter()
            .all(|l| l.audio.as_ref().unwrap().id == "take-7"));
        assert!(close(ats[0] - ats[1], 4.0) && close(ats[1] - ats[2], 4.0));
        assert_eq!(takes.iter().filter(|l| l.active == Some(true)).count(), 1);
        assert_eq!(takes[2].active, Some(true));
        assert!(close(takes[2].span.unwrap()[1], 2.0));
        // Choosing an earlier pass switches what plays, as for MIDI takes.
        assert!(matches!(
            host.run(&looper, Command::ChooseTake(group, takes[0].take.unwrap())),
            Response::Bool(true)
        ));
    }
    #[test]
    fn imported_files_take_free_tracks_and_retiming_keeps_their_start() {
        let looper = Looper::new(audio_config());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        let doc = Document::from(
            loop_format::sanitize(
                &serde_json::json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0,"duration":1}]}],
                    "muted":[false,false],"soloed":[false,false],"quantize":[0,0],"instruments":["glass","glass"]}),
                2,
            )
            .unwrap(),
        );
        host.run(&looper, Command::Load(doc, String::new()));
        let part = |track, take: &str, beats| ImportedPart {
            track,
            take: take.into(),
            beats,
            tempo: None,
        };
        // Aimed at the track that holds notes: the first empty one instead.
        let placed = host.run(
            &looper,
            Command::ImportAudio {
                at: 2.0,
                parts: vec![part(0, "take-1", 6.0)],
            },
        );
        assert!(matches!(placed, Response::Number(n) if n == 1.0), "{placed:?}");
        let audio = |host: &mut Host| {
            let doc = document(&looper, host);
            let l = doc.layers.iter().find(|l| l.audio.is_some())?.clone();
            Some((l.track, l.span.unwrap(), l.audio.unwrap(), doc.length))
        };
        let (track, span, clip, length) = audio(&mut host).unwrap();
        assert_eq!((track, span, clip.at), (1.0, [2.0, 8.0], 2.0));
        assert_eq!(length, 8.0, "the song reaches the file's end");
        host.run(
            &looper,
            Command::RetimeAudio {
                parts: vec![Retime {
                    index: 1,
                    tempo: Some(90.0),
                    scale: 0.5,
                    beats: Some(2.5),
                }],
                step: true,
            },
        );
        let (_, span, clip, _) = audio(&mut host).unwrap();
        assert_eq!((span, clip.at, clip.tempo), ([2.0, 4.5], 2.0, Some(90.0)));
        host.run(&looper, Command::Undo);
        let (_, span, clip, _) = audio(&mut host).unwrap();
        assert_eq!((span, clip.tempo), ([2.0, 8.0], None));
        host.run(&looper, Command::Undo);
        assert!(audio(&mut host).is_none());
        assert!(matches!(
            host.run(&looper, Command::Redo),
            Response::Unit | Response::Bool(true)
        ));
        assert_eq!(audio(&mut host).unwrap().2.id, "take-1");
    }
    #[test]
    fn a_clip_says_where_it_and_its_part_start_in_the_take() {
        let looper = Looper::new(audio_config());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        // Trimmed: the part starts half a beat into its take, and repeats.
        let doc = Document::from(
            loop_format::sanitize_audio(
                &serde_json::json!({"version":9,"length":9,"kinds":["audio","midi"],"layers":[{"track":0,"notes":[],"span":[1,5],"loopEnd":9,"audio":{"id":"take-1","at":0.5,"tempo":90}}]}),
                2,
            )
            .unwrap(),
        );
        host.run(&looper, Command::Load(doc, String::new()));
        assert!(matches!(host.run(&looper, Command::Resync), Response::Bool(false)));
        let counts = |host: &mut Host| {
            let counts: Vec<_> = host
                .events
                .iter()
                .filter_map(|e| match e {
                    Effect::Clip { count, .. } => Some((count.tempo, count.beat, count.lead)),
                    _ => None,
                })
                .collect();
            host.events.clear();
            counts
        };
        host.run(&looper, Command::Locate(3.0));
        host.events.clear();
        host.run(&looper, Command::Play);
        assert_eq!(counts(&mut host), [(Some(90.0), 2.5, 0.5)]);
        // Four beats at 120.
        tick_to(&mut host, &looper, 2.0);
        // The repeat starts where the part does.
        assert_eq!(counts(&mut host), [(Some(90.0), 0.5, 0.5)]);
        // Asked again in place, and the song is as it was.
        let before = document(&looper, &mut host);
        assert!(matches!(host.run(&looper, Command::Resync), Response::Bool(true)));
        assert!(host.events.iter().any(|e| matches!(e, Effect::Cancel(_))));
        let again = counts(&mut host);
        assert_eq!(again.len(), 1);
        assert!((again[0].1 - 2.5).abs() < 0.1 && again[0].2 == 0.5, "{again:?}");
        assert_eq!(document(&looper, &mut host).layers, before.layers);
    }
    #[test]
    fn audio_parts_move_split_trim_and_refuse_note_tools() {
        let looper = Looper::new(audio_config());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        let doc = Document::from(
            loop_format::sanitize_audio(
                &serde_json::json!({"version":3,"length":8,"kinds":["audio","midi"],"layers":[{"track":0,"notes":[],"span":[1,5],"audio":{"id":"take-1","at":0.5}}]}),
                2,
            )
            .unwrap(),
        );
        host.run(&looper, Command::Load(doc, String::new()));
        let at = |host: &mut Host| {
            let doc = document(&looper, host);
            doc.layers
                .iter()
                .map(|l| (l.span.unwrap(), l.audio.as_ref().unwrap().at))
                .collect::<Vec<_>>()
        };
        assert!(matches!(
            host.run(
                &looper,
                Command::RegionMove {
                    index: 0.0,
                    delta: 2.0,
                    track: None
                }
            ),
            Response::Bool(true)
        ));
        assert_eq!(at(&mut host), [([3.0, 7.0], 2.5)]);
        // An audio part cannot move onto a MIDI track, nor become one.
        assert!(matches!(
            host.run(
                &looper,
                Command::RegionMove {
                    index: 0.0,
                    delta: 0.0,
                    track: Some(1.0)
                }
            ),
            Response::Bool(false)
        ));
        assert!(matches!(
            host.run(&looper, Command::SetKind(0.0, TrackKind::Midi)),
            Response::Bool(false)
        ));
        assert!(matches!(
            host.run(&looper, Command::RegionSplit(0.0, 4.0)),
            Response::Bool(true)
        ));
        assert_eq!(at(&mut host), [([3.0, 4.0], 2.5), ([4.0, 7.0], 2.5)]);
        assert!(matches!(
            host.run(
                &looper,
                Command::RegionTrim {
                    index: 1.0,
                    start: 4.5,
                    end: 6.0
                }
            ),
            Response::Bool(true)
        ));
        assert_eq!(at(&mut host)[1], ([4.5, 6.0], 2.5));
        let Response::OptionalNumber(Some(copy)) = host.run(
            &looper,
            Command::RegionDuplicate {
                index: 1.0,
                to: Some(8.0),
                track: None,
            },
        ) else {
            panic!("duplicate")
        };
        assert_eq!(at(&mut host)[copy as usize], ([8.0, 9.5], 6.0));
        // Copy, paste and live loops carry audio too, playing the same take.
        let Response::Clip(Some(clip)) = host.run(&looper, Command::RegionsCopy(vec![0.0])) else {
            panic!("audio copy")
        };
        assert_eq!(clip.regions[0].audio.as_ref().unwrap().id, "take-1");
        let Response::Indexes(Some(made)) = host.run(
            &looper,
            Command::RegionsPaste {
                clip: Some(PastedClip {
                    regions: vec![],
                    complete: Some(clip.clone()),
                }),
                track: Some(0.0),
                beat: Some(10.25),
            },
        ) else {
            panic!("audio paste")
        };
        assert_eq!(at(&mut host)[made[0]], ([10.25, 11.25], 9.75));
        // Not onto a note track.
        assert!(matches!(
            host.run(
                &looper,
                Command::RegionsPaste {
                    clip: Some(PastedClip {
                        regions: vec![],
                        complete: Some(clip),
                    }),
                    track: Some(1.0),
                    beat: Some(12.0),
                },
            ),
            Response::Indexes(None)
        ));
        host.run(&looper, Command::Undo);
        assert!(matches!(
            host.run(&looper, Command::RegionLoop(0.0, 2.0)),
            Response::Bool(true)
        ));
        assert_eq!(document(&looper, &mut host).layers[0].loop_end, Some(6.0));
        assert!(matches!(
            host.run(
                &looper,
                Command::AddNote(
                    0.0,
                    AddedNote {
                        beat: Some(0.0),
                        midi: Some(60.0),
                        duration: Some(1.0),
                        velocity: Some(0.5)
                    }
                )
            ),
            Response::OptionalNumber(None)
        ));
        // Undo returns each edit (move, split, trim, duplicate, loop), and
        // the kind with it.
        for _ in 0..5 {
            host.run(&looper, Command::Undo);
        }
        assert_eq!(at(&mut host), [([1.0, 5.0], 0.5)]);
    }
    #[test]
    fn hosts_without_audio_refuse_audio_documents_and_record_nothing() {
        // The website's Looper reads the stored format exactly as before.
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        let doc = Document::from(
            loop_format::sanitize_audio(
                &serde_json::json!({"version":3,"length":4,"kinds":["audio","midi"],"layers":[{"track":0,"notes":[],"span":[0,4],"audio":{"id":"take-1","at":0}},{"track":1,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]}),
                2,
            )
            .unwrap(),
        );
        assert!(matches!(
            host.run(&looper, Command::Load(doc, String::new())),
            Response::Bool(false)
        ));
        // Even with an audio track kind set, a host without audio records
        // no audio and no notes there.
        host.run(&looper, Command::SetKind(0.0, TrackKind::Audio));
        host.run(&looper, Command::Record);
        host.run(
            &looper,
            Command::Capture {
                on: true,
                midi: 60.0,
                velocity: 0.5,
                at: None,
            },
        );
        tick_to(&mut host, &looper, 1.0);
        host.run(&looper, Command::Finish(String::new()));
        assert!(host.events.iter().all(|e| !matches!(
            e,
            Effect::Clip { .. } | Effect::AudioRecord { .. } | Effect::AudioStop { .. }
        )));
        assert!(matches!(
            host.run(&looper, Command::Snapshot),
            Response::Document(None)
        ));
    }
    #[test]
    fn native_note_edit_undo_and_snapshot() {
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        assert!(matches!(
            host.run(
                &looper,
                Command::AddNote(
                    1.0,
                    AddedNote {
                        beat: Some(0.25),
                        midi: Some(64.0),
                        ..AddedNote::default()
                    }
                )
            ),
            Response::OptionalNumber(Some(1.0))
        ));
        host.run(
            &looper,
            Command::EditNote(
                1.0,
                NoteChange {
                    midi: Some(72.0),
                    ..NoteChange::default()
                },
            ),
        );
        host.run(&looper, Command::Undo);
        let Response::Document(Some(doc)) = host.run(&looper, Command::Snapshot) else {
            panic!("missing snapshot")
        };
        assert_eq!(doc.length, 4.0);
        assert_eq!(doc.layers[0].track, 1.0);
        assert_eq!(doc.layers[0].notes[0].midi, 64.0);
        host.run(&looper, Command::Redo);
        let Response::Document(Some(doc)) = host.run(&looper, Command::Snapshot) else {
            panic!("missing redo")
        };
        assert_eq!(doc.layers[0].notes[0].midi, 72.0);
    }
    #[test]
    fn a_batch_its_host_never_ended_closes_at_the_next_tick() {
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        let add = |host: &mut Host, beat: f64| {
            host.run(
                &looper,
                Command::AddNote(
                    0.0,
                    AddedNote {
                        beat: Some(beat),
                        midi: Some(60.0),
                        ..AddedNote::default()
                    },
                ),
            )
        };
        add(&mut host, 0.0);
        assert!(matches!(
            host.run(&looper, Command::BatchBegin),
            Response::Bool(true)
        ));
        assert!(matches!(
            host.run(&looper, Command::BatchBegin),
            Response::Bool(false)
        ));
        add(&mut host, 1.0);
        // The host dropped its batch without BatchEnd; a tick ends it.
        host.run(&looper, Command::Tick);
        assert_eq!(looper.state.borrow().batch, Batch::Closed);
        add(&mut host, 2.0);
        let Response::Document(Some(doc)) = host.run(&looper, Command::Snapshot) else {
            panic!("missing snapshot")
        };
        assert_eq!(doc.layers.iter().map(|l| l.notes.len()).sum::<usize>(), 3);
        // Each edit after the abandoned batch is its own undo step again.
        host.run(&looper, Command::Undo);
        let Response::Document(Some(doc)) = host.run(&looper, Command::Snapshot) else {
            panic!("missing undo")
        };
        assert_eq!(doc.layers.iter().map(|l| l.notes.len()).sum::<usize>(), 2);
    }
    #[test]
    fn native_recording_is_owned_and_reentrant() {
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        host.run(&looper, Command::Record);
        host.run(
            &looper,
            Command::Capture {
                on: true,
                midi: 60.0,
                velocity: 0.5,
                at: None,
            },
        );
        host.time = 0.2;
        host.run(&looper, Command::Tick);
        host.run(
            &looper,
            Command::Capture {
                on: false,
                midi: 60.0,
                velocity: 0.5,
                at: None,
            },
        );
        let mut operation = looper.begin(Command::Finish(String::new()));
        let mut reply = None;
        let mut reentered = false;
        loop {
            match operation.advance(reply.take()) {
                Advance::Complete(_) => break,
                Advance::Effect(effect) => {
                    if matches!(effect, Effect::Publish(_)) {
                        let Response::Document(Some(doc)) = host.run(&looper, Command::Snapshot)
                        else {
                            panic!("reentry snapshot")
                        };
                        assert_eq!(doc.layers.len(), 1);
                        reentered = true;
                    }
                    reply = Some(Ok(match effect {
                        Effect::Clock => Reply::Number(host.time),
                        Effect::Tempo => Reply::Number(120.0),
                        Effect::Meter => Reply::Number(4.0),
                        _ => Reply::Unit,
                    }));
                }
                _ => panic!("unexpected continuation"),
            }
        }
        assert!(reentered);
        host.run(&looper, Command::Dispose);
        assert!(matches!(
            looper.begin(Command::Snapshot).advance(None),
            Advance::Failed(HostError::Disposed)
        ));
    }
    #[test]
    fn native_load_validates_before_effects() {
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        let doc = Document {
            version: 2,
            length: 4.0,
            end_set: false,
            cycle: None,
            meter: None,
            layers: vec![Layer {
                track: 99.0,
                notes: vec![LoopNote {
                    id: 1.0,
                    beat: 0.0,
                    duration: 1.0,
                    midi: 60.0,
                    velocity: 0.5,
                    raw: None,
                }],
                ..Layer::default()
            }],
            muted: vec![],
            soloed: vec![],
            quantize: vec![],
            strength: vec![],
            instruments: vec![],
            tracks: None,
            kinds: vec![],
            sound: None,
            drums: None,
            racks: None,
            names: vec![],
        };
        assert!(matches!(
            host.run(&looper, Command::Load(doc, String::new())),
            Response::Bool(false)
        ));
        assert!(host.events.is_empty());
    }
    #[test]
    fn suspended_operation_cleans_late_timer_after_disposal() {
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        host.run(
            &looper,
            Command::AddNote(
                0.0,
                AddedNote {
                    beat: Some(0.0),
                    midi: Some(60.0),
                    ..AddedNote::default()
                },
            ),
        );
        let mut play = looper.begin(Command::Play);
        let mut reply = None;
        loop {
            match play.advance(reply.take()) {
                Advance::Effect(Effect::SetTimer(_)) => break,
                Advance::Effect(effect) => {
                    reply = Some(Ok(match effect {
                        Effect::Clock => Reply::Number(0.0),
                        _ => Reply::Unit,
                    }))
                }
                _ => panic!("play must acquire a timer"),
            }
        }
        host.run(&looper, Command::Dispose);
        assert!(matches!(
            play.advance(Some(Ok(Reply::Timer(Some(9))))),
            Advance::Effect(Effect::ClearTimer(9))
        ));
        assert!(matches!(
            play.advance(Some(Ok(Reply::Unit))),
            Advance::Failed(HostError::Disposed)
        ));
    }
    #[test]
    fn disposal_releases_a_note_yielded_before_resync_finishes() {
        let looper = Looper::new(Config::default());
        let mut host = Host {
            time: 0.0,
            events: vec![],
        };
        host.run(
            &looper,
            Command::AddNote(
                0.0,
                AddedNote {
                    beat: Some(0.0),
                    midi: Some(60.0),
                    ..AddedNote::default()
                },
            ),
        );
        let mut play = looper.begin(Command::Play);
        let mut reply = None;
        loop {
            match play.advance(reply.take()) {
                Advance::Effect(Effect::NoteOn { .. }) => break,
                Advance::Effect(effect) => {
                    reply = Some(Ok(match effect {
                        Effect::Clock => Reply::Number(0.0),
                        Effect::Tempo => Reply::Number(120.0),
                        Effect::SetTimer(_) => Reply::Timer(Some(4)),
                        _ => Reply::Unit,
                    }))
                }
                _ => panic!("play must yield a note"),
            }
        }
        host.events.clear();
        host.run(&looper, Command::Dispose);
        assert!(host
            .events
            .iter()
            .any(|effect| matches!(effect,Effect::NoteOff{midi,..} if *midi==60.0)));
        assert!(matches!(
            play.advance(Some(Ok(Reply::Unit))),
            Advance::Failed(HostError::Disposed)
        ));
    }
}
