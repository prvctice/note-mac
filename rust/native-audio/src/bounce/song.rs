//! What a bounce plays: the song ([`Song`]: its document, tempo and
//! musical preferences, its own mix or the session's) and where it finds
//! what the song names ([`Setup`]).
use super::{Result, BOUNCE_BAR};
use crate::control::{Choice, Host, Instruments, LoopSnapshot};
use crate::library;
use note_core::loop_format;
use note_core::looper;
use note_core::music_settings::MusicSettings;
use crate::control::song_mix_host::read_song_mix;
use std::path::PathBuf;

/// The song to bounce, as the live session holds it.
#[derive(Clone, Debug)]
pub struct Song {
    /// The saved document: notes, audio takes, kinds, mute and solo, sound.
    pub document: looper::Document,
    pub tempo: f64,
    /// The musical preferences it plays with: the session's, or (a saved
    /// song with its own mix) the song's mixer, room, sounds and organ.
    pub settings: MusicSettings,
    /// What a track that names no instrument plays (the selection).
    pub fallback: Choice,
    /// Optional exact export window, in beats. Render from zero for effect and drum history.
    pub range: Option<[f64; 2]>,
}
impl Song {
    /// The live session's song: its arrangement and preferences
    /// (`CaptureMusic`) and its selection. Refused while it records or has
    /// nothing to play.
    pub fn from_session(
        view: &LoopSnapshot,
        settings: MusicSettings,
        fallback: Choice,
    ) -> Result<Self> {
        if recording(view) {
            return Err("Stop recording before exporting.".into());
        }
        let document = view
            .document
            .as_ref()
            .clone()
            .filter(|d| d.length > 0.0 && d.playable())
            .ok_or("Record something before exporting.")?;
        Ok(Self {
            document,
            tempo: view.tempo,
            settings,
            fallback,
            range: None,
        })
    }
    /// Another song, read from its saved form (`value`) without opening
    /// it: as it would play opened in the session `view` shows (a song
    /// without a valid tempo plays at the session's), with its own mix
    /// (`mix`: mixer, room, sounds, organ) over the session's `settings`;
    /// a song saved without one plays with the session's.
    pub fn from_saved(
        value: &serde_json::Value,
        view: &LoopSnapshot,
        settings: MusicSettings,
        fallback: Choice,
    ) -> Result<Self> {
        let mut document: looper::Document =
            loop_format::sanitize_audio(value, note_core::config::TRACK_COUNT)
                .ok_or("This song's file is invalid or unsupported.")?
                .into();
        Host::validate_loop_document(&document)?;
        // As it opens (looper's load): a loop saved a sliver past a barline
        // ends on it, and the bar that sliver alone added goes. In the
        // bounce's meter (4/4), so the bounce's
        // own load leaves it as it is.
        document.settle_loop_ends(BOUNCE_BAR);
        let tempo = value["bpm"]
            .as_f64()
            .filter(|bpm| {
                (note_core::transport::TEMPO_MIN..=note_core::transport::TEMPO_MAX).contains(bpm)
            })
            .unwrap_or(view.tempo);
        if !document.playable() || document.length <= 0.0 {
            return Err("This song is empty: record something first.".into());
        }
        Ok(Self {
            document,
            tempo,
            settings,
            fallback,
            range: None,
        }
        .with_saved_mix(&value["mix"]))
    }

    /// Restore the song-owned settings from a file or an assistant export
    /// capture. Suite and library instruments may have their own envelopes.
    pub fn with_saved_mix(mut self, value: &serde_json::Value) -> Self {
        let owns = |id: &str| {
            id == self.fallback.id()
                || self
                    .document
                    .instruments
                    .iter()
                    .flatten()
                    .any(|stored| id.encode_utf16().eq(stored.0.iter().copied()))
        };
        if let Some(mix) = read_song_mix(value, &self.settings, owns) {
            self.settings = mix.apply(&self.settings);
        }
        self
    }
    /// The range belongs to the detached render, never to the live arrangement.
    pub fn select_range(&mut self, [start, end]: [f64; 2]) -> Result<()> {
        if !(start >= 0.0 && end - start >= 1.0 && end <= self.document.length) {
            return Err("Choose a range inside the current song.".into());
        }
        self.range = Some([start, end]);
        Ok(())
    }

    /// The song's length (the timeline's end) in seconds.
    pub fn seconds(&self) -> f64 {
        self.document.length * 60.0 / self.tempo
    }
    /// Where the bounce's music ends, in beats ([`looper::Document::music_end`]
    /// as it sounds: mute and solo heard, the bounce host's 4/4): the
    /// export's span runs from beat 0 to here, then its ring-out.
    pub fn music_beats(&self) -> f64 {
        self.document.music_end(BOUNCE_BAR, true)
    }
    /// Where a MIDI export of the song ends, in beats: the bar line after
    /// its last part, note or drum bar ([`looper::Document::midi_end`]).
    pub fn midi_beats(&self) -> f64 {
        self.document.midi_end(BOUNCE_BAR)
    }
}
/// Whether the arrangement is recording, counting in or waiting for a
/// first note: export is refused then.
pub fn recording(view: &LoopSnapshot) -> bool {
    view.state.phase.in_pass()
}

/// Where the bounce finds what the song names.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The session's rate (the bounce renders at it).
    pub rate: u32,
    /// The app's instrument set; the bounce plays a detached copy.
    pub instruments: Instruments,
    /// The instrument library (folder instruments, user characters).
    pub library: Option<library::Paths>,
    /// The folder the takes live in.
    pub takes: Option<PathBuf>,
    /// The most take audio the bounce may hold in memory (bytes): what the
    /// live session's budget leaves, so the two never hold two budgets.
    /// `None`: the full budget.
    pub clip_budget: Option<usize>,
}

/// The custom (and library) instrument ids the song plays.
pub(super) fn custom_ids(document: &looper::Document) -> Vec<String> {
    let mut ids = Vec::new();
    for layer in document.layers.iter().filter(|l| l.audio.is_none()) {
        let Some(Some(id)) = document.instruments.get(layer.track as usize) else {
            continue;
        };
        let Ok(id) = String::from_utf16(&id.0) else {
            continue;
        };
        let id = note_instrument::suite::canonical_id(&id);
        if matches!(Choice::from_id(id), Some(Choice::Custom(_))) && !ids.iter().any(|s| s == id) {
            ids.push(id.to_owned());
        }
    }
    ids
}
