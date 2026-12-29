//! The player controls on the native host (desktop): the pad (`pad_x`,
//! `pad_y`) and knobs (`k1`, `k2`, `k3`, `glide`) a definition declares as
//! macros (`note_instrument::CONTROL_NAMES`), per track.
//!
//! - **Where they live:** each track's [`TrackControls`] in the song's sound
//!   (`SongSound::tracks[t].controls`), for the instrument they were set on,
//!   so they save and reopen with the song. A track whose instrument has
//!   changed starts at the new one's defaults. Before the first take or
//!   drums, explicit moves also go to preferences, by instrument. An empty
//!   launch or instrument selection recalls them onto the chosen track.
//! - **The voice** reads them at note start ([`Host::custom_controls`]): a
//!   note keeps the sound it started with, so a move never clicks a held
//!   note; the next note plays the new position.
//! - **The definition's own chain** (its attitude and environment) reads
//!   them through `ChainControls::set_macros`; the changes go as batches
//!   and every chain parameter glides, so a drag never steps.
//! - **Each track owns its whole sound** ([`Host::track_plays`], the one
//!   answer to "what does track N sound like" for the live session, the
//!   bounce and the meters): its voices at its own controls, and its own
//!   instance of its instrument's bus stages (the calibrated head: gain,
//!   lowpass, compressor, trim; then the chain: saturation, tape, glue,
//!   room or character). Two tracks on one definition never share a chain:
//!   one plays through the definition's plan bus ([`TrackBus::Instrument`],
//!   its chain at that track's controls, `MixerControl::Chain`), the other
//!   through its own copy on its sound slot ([`TrackBus::Copy`],
//!   `MixerControl::TrackParams`, `super::sound`). Which track holds the
//!   plan bus is decided by the song alone (the lowest track with notes on
//!   the instrument, else the lowest that plays it), never by the armed
//!   track: arming a track or moving one track's pad never changes how
//!   another sounds, and the bounce plays the session's song as the
//!   session does. A track alone on its instrument plays through the plan
//!   bus as it always has; an empty track's copy never runs.
//! - **Shared per song**, not per track: the master strip, the song's room
//!   or environment (which every track without its own environment sends
//!   to), the drums' bus, a built-in instrument's bus (built-ins keep no
//!   per-track controls, so two tracks on one sum into its compressor as
//!   ever) and a definition's instrument-scope LFOs in the engine (one
//!   instrument's free-running tremolo or wow, not a control).
//! - **Old songs** open on the suite: [`migrate_document`] maps an old id to
//!   its suite instrument and pad position (`note_instrument::migrate`).
use super::instrument_host::Choice;
use super::*;
use crate::render::PlanStatus;
use note_core::loop_format::TrackControls;
use note_instrument::ControlValues;

const TRACKS: usize = crate::render::TRACKS as usize;

/// A plan's bus chain controls, for the generation the renderer bound
/// (the sound core's, shared with the web session).
pub(super) use note_sound_core::PlanChain;

/// Where a track's notes play, and so whose bus stages and chain shape
/// them ([`Host::track_plays`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackBus {
    /// Its instrument's own bus: a built-in's, or the definition's plan bus
    /// with its chain at this track's controls.
    Instrument,
    /// Its sound slot, with the attitude and environment chosen for the
    /// track (a definition's body leading them).
    Fields,
    /// Its sound slot, with its own copy of its definition's bus head and
    /// chain at this track's controls: another track plays the definition
    /// through the plan bus.
    Copy,
    /// An audio track: its input plays through its slot.
    Audio,
}
/// What a track plays and through which bus ([`Host::track_plays`]).
#[derive(Clone, Debug, PartialEq)]
pub struct TrackPlay {
    pub choice: Choice,
    pub bus: TrackBus,
}

/// One player control of an instrument, as the Sound panel shows it, and
/// an instrument's declared ones (the sound core's).
pub use note_sound_core::{player_controls, PlayerControl};

/// Rewrite an old song's instruments onto the suite (desktop): each track
/// whose instrument has a suite migration plays the suite instrument, its
/// controls at the old sound's pad position. Returns whether anything
/// changed. A track that already names a suite instrument is untouched.
pub fn migrate_document(
    document: &mut note_core::looper::Document,
    installed: impl Fn(&str) -> bool,
) -> bool {
    let mut changed = false;
    for track in 0..document.instruments.len() {
        let Some(old) = document.instruments[track]
            .as_ref()
            .map(|id| String::from_utf16_lossy(&id.0))
        else {
            continue;
        };
        let Some(m) = note_instrument::migrate(&old).filter(|m| installed(m.to)) else {
            continue;
        };
        document.instruments[track] = Some(note_core::looper::InstrumentId::from(m.to));
        // The preview name changed but every knob and its range stayed
        // the same. Keep each track's own sparse controls on a mixed song.
        if *m == note_instrument::suite::STUDIO_PREVIEW {
            if let Some(controls) = document.sound.as_mut()
                .and_then(|sound| sound.tracks.get_mut(track))
                .and_then(|track| track.controls.as_mut())
                .filter(|controls| controls.instrument == m.from)
            {
                controls.instrument = m.to.to_owned();
            }
            changed = true;
            continue;
        }
        let sound = document.sound.get_or_insert_with(Default::default);
        if sound.tracks.len() < document.instruments.len() {
            sound
                .tracks
                .resize(document.instruments.len(), Default::default());
        }
        sound.tracks[track].controls = (!m.controls.is_empty()).then(|| TrackControls {
            instrument: m.to.to_owned(),
            values: m
                .controls
                .iter()
                .map(|(n, v)| ((*n).to_owned(), *v))
                .collect(),
        });
        if sound.is_empty() {
            document.sound = None;
        } else {
            // Sound fields are format version 3.
            document.version = document.version.max(3);
        }
        changed = true;
    }
    changed
}

impl Host {
    /// Whether definition `id` is in the set (the suite installs with the
    /// library, ahead of the user's folder).
    pub(super) fn installed(&self, id: &str) -> bool {
        self.custom.set.has(id)
    }
    /// A song about to load: its old instruments open on the suite, when
    /// the suite is installed (without the library, the app's tests and
    /// tools, old ids play the old built-ins as they always have).
    pub(super) fn migrate_loading(&self, document: &mut note_core::looper::Document) -> bool {
        migrate_document(document, |id| self.installed(id))
    }
    /// The app's host (with its library) lets the suite take over old songs
    /// and the old selection once it installs ([`Self::adopt_suite`]).
    /// Off by default, so tools and tests keep the old ids as they are.
    pub fn enable_suite_adoption(&mut self) {
        self.instruments.suite_adoption = true;
    }
    /// The suite has just installed (the library's first pump): a song
    /// that opened before it moves onto the suite, and a built-in selection
    /// (the app's default, or restored preferences) becomes its suite
    /// instrument at the old sound's pad position. Once per session; an
    /// old id chosen later on purpose (MCP, a test) plays as it is.
    pub fn adopt_suite(&mut self) -> Result<()> {
        if self.stopped() || !self.instruments.suite_adoption || self.instruments.suite_adopted {
            return Ok(());
        }
        if !note_instrument::SUITE
            .iter()
            .all(|(id, _)| self.installed(id))
        {
            return Ok(());
        }
        self.instruments.suite_adopted = true;
        // The song as it opened, migrated, before anything else moves: the
        // selection switch below sets the armed track to the suite
        // instrument, and a track already on it would not migrate (nor take
        // its old sound's pad position).
        let busy = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .is_some_and(|s| s.state.phase.in_pass());
        let migrated = self
            .looping
            .as_ref()
            .and_then(|l| l.document())
            .filter(|_| !busy)
            .and_then(|mut document| self.migrate_loading(&mut document).then_some(document));
        // Then the selection: loading the migrated song moves the selection
        // onto its armed track's instrument (the shared selection's follow),
        // which must find the suite instrument already selected with the
        // player's sound, not select it over the restored preferences.
        // A fresh host starts on Glass until the desktop sends its defaults.
        // Older builds also wrote Rhodes for an untouched opening. An explicit
        // Piano preference, an early selection or a song still migrates as saved.
        let saved = self.instruments.saved_selection;
        let startup_default = match self.settings_restored_at {
            None => self.selected_choice() == Choice::Builtin(FALLBACK),
            Some(at) => at == self.settings_revision
                && (!saved || self.selected_choice() == Choice::Builtin(Instrument::Rhodes)),
        };
        let selection = self.switch_selection(saved, startup_default)?;
        if let Some(document) = migrated {
            self.loop_command(note_core::looper::Command::Load(document, String::new()))?;
        }
        if let Some(m) = selection {
            self.place_armed(m, saved);
        }
        // The library and song have loaded. Only an empty session should
        // switch back to the last instrument tuned outside a song.
        if let Some(id) = self.instruments.opening_instrument.take() {
            if self.empty_for_positions() && self.installed(&id) && self.selected_choice().id() != id {
                self.keeping_rooms(|h| h.select_instrument(Choice::Custom(id)))?;
            }
        }
        // The tracks the song does not use were given the old selection too
        // (the selection's keep): they move onto the suite as well, so a
        // track that comes into the song never names a retired instrument
        // such as "Grand piano".
        let view = self.looping.as_ref().and_then(|l| l.snapshot.as_ref());
        let stale: Vec<(usize, &'static str)> = view
            .map(|v| {
                let in_use = v.state.tracks_in_use.unwrap_or(v.instrument_ids.len());
                v.instrument_ids
                    .iter()
                    .enumerate()
                    .skip(in_use)
                    .filter_map(|(t, id)| {
                        let m = note_instrument::migrate(id.as_deref()?)?;
                        Some((t, m.to))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (t, to) in stale {
            if self.installed(to) {
                self.loop_command(note_core::looper::Command::SetInstrument(
                    t as f64,
                    Some(note_core::looper::InstrumentId::from(to)),
                ))?;
            }
        }
        Ok(())
    }
    /// A built-in selection with a suite migration becomes the suite
    /// instrument. A saved selection (the player's own) puts the armed
    /// track at the old sound's pad position; the app's default starts at
    /// the resting position.
    ///
    /// The preferences keep built-ins only: the selection they name is the
    /// last built-in, their current sound is what the player last played
    /// (the suite instrument's, once the suite has taken over) and their
    /// per-instrument sounds are the built-ins' own. So a saved selection's
    /// suite instrument plays the restored current sound, and the old
    /// built-in keeps its restored sound: preferences reopen exactly, and a
    /// player's sound from before the suite carries onto it.
    pub(super) fn migrate_selection(&mut self, saved: bool) -> Result<()> {
        // The frontend may attach after the library has already installed.
        if let Some(m) = self.switch_selection(saved, !saved)? {
            self.place_armed(m, saved);
        }
        Ok(())
    }
    /// [`Self::migrate_selection`]'s switch: the suite instrument becomes
    /// the selection (returned), with the sounds as described there.
    fn switch_selection(
        &mut self,
        saved: bool,
        startup_default: bool,
    ) -> Result<Option<&'static note_instrument::Migration>> {
        let Choice::Builtin(old) = self.selected_choice() else {
            return Ok(None);
        };
        // Studio Piano is the desktop starting sound, not a migration for
        // the original Piano. Keep the same initial id on untouched tracks.
        let start_on_studio = match self.instruments.opening_instrument.as_deref() {
            Some(id) => id == NEW_TRACK_INSTRUMENT,
            None => startup_default && matches!(old, FALLBACK | Instrument::Piano | Instrument::Rhodes),
        };
        if start_on_studio && self.empty_for_positions() && self.bus.held_voices() == 0
            && self.installed(NEW_TRACK_INSTRUMENT)
        {
            let code = old.code() as usize;
            let stash = self.instruments.sounds[code];
            self.instrument_command(note_core::instrument_selection::Command::Keep(
                NEW_TRACK_INSTRUMENT.to_owned(),
            ))?;
            self.keeping_rooms(|h| h.select_instrument(Choice::Custom(NEW_TRACK_INSTRUMENT.to_owned())))?;
            self.opened_on_suite(Some((code, stash)))?;
            return Ok(None);
        }
        let Some(m) = note_instrument::migrate(old.id()).filter(|m| self.installed(m.to)) else {
            return Ok(None);
        };
        let opening = self.open_on_suite(m.to, saved)?;
        self.keeping_rooms(|h| h.select_instrument(Choice::Custom(m.to.to_owned())))?;
        self.opened_on_suite(opening)?;
        Ok(Some(m))
    }
    /// Before a selection moves from a built-in onto the suite instrument
    /// `to` it opens on (the takeover, or a restored song's armed track
    /// pulling the selection before it): the player's restored sound goes
    /// with it (`saved`), and the tracks that name no instrument keep `to`
    /// rather than the old id. The shared selection's `keep` writes the
    /// outgoing sound onto them; this change is not the player's, so a
    /// fresh song's untouched track plays and saves a suite id, at its
    /// resting position. Returns the old built-in's restored sound for
    /// [`Self::opened_on_suite`]; `None` when the selection is not that
    /// built-in.
    pub(super) fn open_on_suite(
        &mut self,
        to: &str,
        saved: bool,
    ) -> Result<Option<(usize, Option<SoundSettings>)>> {
        let Choice::Builtin(old) = self.selected_choice() else {
            return Ok(None);
        };
        if note_instrument::migrate(old.id()).is_none_or(|m| m.to != to) || !self.installed(to) {
            return Ok(None);
        }
        if saved {
            self.instruments
                .custom_sounds
                .insert(to.to_owned(), self.sound);
        }
        self.instrument_command(note_core::instrument_selection::Command::Keep(
            to.to_owned(),
        ))?;
        let code = old.code() as usize;
        Ok(Some((code, self.instruments.sounds[code])))
    }
    /// After [`Self::open_on_suite`]'s selection: selecting stashed the
    /// current sound as the old built-in's; it keeps its restored one.
    pub(super) fn opened_on_suite(
        &mut self,
        opening: Option<(usize, Option<SoundSettings>)>,
    ) -> Result<()> {
        if let Some((code, sound)) = opening {
            if self.instruments.sounds[code] != sound {
                self.instruments.sounds[code] = sound;
                self.settings_changed()?;
            }
        }
        Ok(())
    }
    /// [`Self::migrate_selection`]'s pad: a saved selection puts the armed
    /// track at the old sound's pad position, unless the track already has
    /// its own controls on the suite instrument (a song's).
    fn place_armed(&mut self, m: &note_instrument::Migration, saved: bool) {
        let track = self.armed_track();
        if saved
            && !m.controls.is_empty()
            && self
                .sound_fields
                .track_controls(track)
                .is_none_or(|c| c.instrument != m.to)
        {
            let values: Vec<(String, f64)> = m
                .controls
                .iter()
                .map(|(n, v)| ((*n).to_owned(), *v))
                .collect();
            if let Err(e) = self.set_track_controls(track, &values) {
                // The track plays something else (a song's own instrument).
                self.command(serde_json::json!({"intent":{"kind":"suite-controls","track":track},"status":e}));
            }
        }
    }
    /// The armed track (0 without a looper).
    pub(super) fn armed_track(&self) -> usize {
        self.loop_armed().min(TRACKS - 1)
    }
    /// The track whose controls a note of `owner` plays with: its own track,
    /// else (the keys, a score) the armed track.
    fn controls_track(&self, owner: bus::Owner) -> usize {
        match owner {
            bus::Owner::Loop(Some(t)) => (t as usize).min(TRACKS - 1),
            _ => self.armed_track(),
        }
    }
    /// `compiled`'s controls (definition `id`) with track `track`'s player
    /// controls on top, when they were set on this instrument.
    pub(super) fn controls_on_track(
        &self,
        id: &str,
        compiled: &note_instrument::CompiledInstrument,
        track: usize,
    ) -> ControlValues {
        let mut controls = note_sound_core::controls_on_track(id, compiled, self.sound_fields.track_controls(track));
        // Recorded movement over the setting, the wheel over that, a hand
        // still on a knob over all of them.
        for (name, value) in self.movement.played(track) {
            let _ = compiled.set_macro(&mut controls, name, value);
        }
        if let Some(y) = self.wheels.get(track).copied().flatten().and_then(|p| p.pad_y) {
            let _ = compiled.set_macro(&mut controls, "pad_y", f64::from(y) / 127.);
        }
        for (name, value) in self.movement.hands(track) {
            let _ = compiled.set_macro(&mut controls, name, value);
        }
        controls
    }
    /// [`Self::controls_on_track`] as it sounds now: the mod wheel on top of
    /// the armed track's pad Y. What is saved and recorded reads without it.
    pub(super) fn heard_on_track(
        &self,
        id: &str,
        compiled: &note_instrument::CompiledInstrument,
        track: usize,
    ) -> ControlValues {
        let mut controls = self.controls_on_track(id, compiled, track);
        if self.live_mod > 0.0
            && track == self.armed_track()
            && !self.movement.hands(track).any(|(name, _)| name == "pad_y")
        {
            if let Some(y) = compiled.macro_value(&controls, "pad_y") {
                let _ = compiled.set_macro(&mut controls, "pad_y", y + (1.0 - y) * self.live_mod);
            }
        }
        controls
    }
    /// The mod wheel moved to `amount` (0..1). The take and Recall keep what
    /// it makes of pad Y; [`Self::apply_live_mod`] gives it to held notes.
    pub(super) fn set_live_mod(&mut self, amount: f64, bend: u16) -> Result<()> {
        if amount == self.live_mod {
            return Ok(());
        }
        self.live_mod = amount;
        self.capture_live_mod(bend)
    }
    /// Recorded and exported as the pad Y it reaches from the player's own
    /// setting, so a take replays without the controller.
    pub(super) fn capture_live_mod(&mut self, bend: u16) -> Result<()> {
        if !(self.loop_in_pass() || self.interactive) {
            return Ok(());
        }
        let track = self.armed_track();
        let (choice, compiled) = self.track_definition(track)?;
        let Some(compiled) = compiled else { return Ok(()) };
        let setting = note_sound_core::controls_on_track(
            choice.id(),
            &compiled,
            self.sound_fields.track_controls(track),
        );
        if let Some(base) = compiled.macro_value(&setting, "pad_y") {
            let step = |v: f64| (v.clamp(0.0, 1.0) * 127.).round() as u8;
            self.capture_midi_wheel(bend, bend, Some((step(base), step(base + (1.0 - base) * self.live_mod))));
        }
        Ok(())
    }
    /// Once per control pass, however fast the wheel moved; also follows the
    /// armed track.
    pub fn apply_live_mod(&mut self) -> Result<()> {
        let track = self.armed_track();
        let next = (track, (self.live_mod * 127.).round() as u8);
        let last = self.live_applied;
        if next != last {
            if last.1 != 0 && last.0 != track {
                self.refresh_wheel_pad(last.0)?;
            }
            if last.1 != 0 || next.1 != 0 {
                self.refresh_wheel_pad(track)?;
            }
            self.live_applied = next;
        }
        self.live_pad = None;
        if next.1 != 0 {
            let (choice, compiled) = self.track_definition(track)?;
            if let Some(compiled) = compiled {
                let heard = self.heard_on_track(choice.id(), &compiled, track);
                self.live_pad = compiled.macro_value(&heard, "pad_y").map(|y| (track, y));
            }
        }
        Ok(())
    }
    // Replay into live voice controls without writing back into the saved
    // instrument or recording a new edit on every playback pump.
    pub(super) fn refresh_wheel_pad(&mut self, track: usize) -> Result<()> {
        let (choice, compiled) = self.track_definition(track)?;
        if let Some(compiled) = compiled {
            self.send_live_controls(track, choice.id(), &compiled)?;
        }
        Ok(())
    }
    /// The controls a custom note of `owner` starts with.
    pub(super) fn custom_controls(
        &self,
        id: &str,
        compiled: &note_instrument::CompiledInstrument,
        owner: bus::Owner,
    ) -> ControlValues {
        // The bass's own copy rests at its definition's own position, as the
        // track a recording makes for it does.
        if owner == bus::Owner::Bass {
            return compiled.default_controls();
        }
        if owner == bus::Owner::Loop(None) {
            if let Some(frozen) = self.recall_controls() {
                let mut controls = note_sound_core::controls_on_track(id, compiled, frozen);
                if let Some(y) = self.recall.wheels.pad() {
                    let _ = compiled.set_macro(&mut controls, "pad_y", f64::from(y) / 127.);
                }
                return controls;
            }
        }
        self.heard_on_track(id, compiled, self.controls_track(owner))
    }
    /// What track `track` plays now, with its compiled definition when it
    /// is a custom one.
    pub(super) fn track_definition(
        &mut self,
        track: usize,
    ) -> Result<(Choice, Option<note_instrument::CompiledInstrument>)> {
        let choice = if self.looping.is_some() {
            self.instrument_for(bus::Owner::Loop(Some(track as u32)))?
        } else {
            self.selected_choice()
        };
        let compiled = match &choice {
            Choice::Custom(id) => self
                .custom
                .set
                .read(|set| set.custom(id).map(|c| c.compiled().clone())),
            Choice::Builtin(_) => None,
        };
        Ok((choice, compiled))
    }
    /// What track `track` plays now: its instrument as the song names it
    /// (a song's instrument list is the one owner; the player controls a
    /// track keeps for another instrument wait unused).
    pub fn track_instrument(&mut self, track: usize) -> Result<Choice> {
        if track >= TRACKS {
            return Err("There is no such track.".into());
        }
        Ok(self.track_definition(track)?.0)
    }
    /// What every track plays and through which bus: the one answer to
    /// "what does track N sound like" (the module doc). From the song
    /// alone: each track's instrument and kind, whether it has its own
    /// attitude or environment, and which tracks have notes. Without a
    /// looper there is one player and nothing to tell apart.
    pub fn track_plays(&mut self) -> Result<Vec<TrackPlay>> {
        let view = self.looping.as_ref().and_then(|l| l.snapshot.clone());
        let mut plays = Vec::with_capacity(TRACKS);
        let mut notes = [0usize; TRACKS];
        let mut chained = [false; TRACKS];
        for (track, notes) in notes.iter_mut().enumerate() {
            let choice = if self.looping.is_some() {
                self.instrument_for(bus::Owner::Loop(Some(track as u32)))?
            } else {
                self.selected_choice()
            };
            let info = view.as_ref().and_then(|v| v.state.tracks.get(track));
            *notes = info.map_or(0, |t| t.notes);
            let fields = self.sound_fields.track_fields(track);
            chained[track] = match &choice {
                Choice::Custom(id) => self.custom.set.read(|set| {
                    set.custom(id)
                        .is_some_and(|c| c.compiled().chain().is_some())
                }),
                Choice::Builtin(_) => false,
            };
            // A track with a rack (rack_host.rs), or one that sends to a
            // shared channel (shared_host.rs), plays through its own
            // slot: its own copy of a chained definition, else the slot
            // with its instrument's bus head.
            let racked = self.track_apart(track);
            let bus = if info.is_some_and(|t| t.kind.is_audio()) {
                TrackBus::Audio
            } else if fields {
                TrackBus::Fields
            } else if racked && chained[track] && self.looping.is_some() {
                TrackBus::Copy
            } else if racked && self.looping.is_some() {
                TrackBus::Fields
            } else {
                TrackBus::Instrument
            };
            plays.push(TrackPlay { choice, bus });
        }
        if self.looping.is_none() {
            return Ok(plays);
        }
        // Of the tracks that play one chained definition through its bus,
        // the plan bus is the lowest with notes' (else the lowest's); the
        // others play their own copies.
        for track in 0..TRACKS {
            if plays[track].bus != TrackBus::Instrument || !chained[track] {
                continue;
            }
            let sharing = |t: &usize| {
                plays[*t].bus == TrackBus::Instrument && plays[*t].choice == plays[track].choice
            };
            let owner = (0..TRACKS)
                .filter(sharing)
                .find(|&t| notes[t] > 0)
                .or_else(|| (0..TRACKS).find(sharing));
            if owner != Some(track) {
                plays[track].bus = TrackBus::Copy;
            }
        }
        Ok(plays)
    }
    /// Track `track`'s instrument's player controls and where they are.
    /// Empty for a built-in or a definition that declares none (a capture:
    /// the Sound panel's square moves its attitude and environment then).
    pub fn track_player_controls(&mut self, track: usize) -> Result<Vec<PlayerControl>> {
        if track >= TRACKS {
            return Err("There is no such track.".into());
        }
        let (choice, compiled) = self.track_definition(track)?;
        let Some(compiled) = compiled else {
            return Ok(Vec::new());
        };
        let values = self.controls_on_track(choice.id(), &compiled, track);
        Ok(player_controls(&compiled)
            .into_iter()
            .map(|mut c| {
                c.value = compiled.macro_value(&values, &c.name).unwrap_or(c.default);
                c
            })
            .collect())
    }
    fn empty_for_positions(&self) -> bool {
        self.loop_snapshot()
            .is_some_and(|s| s.document.is_none() && !s.state.phase.in_pass())
    }

    /// The settings file keeps these separately from the song's track sound.
    pub fn empty_positions(&self) -> impl Iterator<Item = &TrackControls> {
        self.instruments.positions.values()
    }

    pub fn restore_empty_positions(
        &mut self,
        positions: impl Iterator<Item = TrackControls>,
        selected: Option<&str>,
    ) {
        self.instruments.positions = positions
            .filter(|c| c.valid() && note_instrument::set::valid_id(&c.instrument)
                && !note_instrument::set::is_builtin(&c.instrument))
            .map(|c| (c.instrument.clone(), c))
            .collect();
        let alias = note_instrument::suite::STUDIO_PREVIEW;
        if let Some(mut controls) = self.instruments.positions.remove(alias.from) {
            controls.instrument = alias.to.to_owned();
            if selected == Some(alias.from) {
                self.instruments.positions.insert(controls.instrument.clone(), controls);
            } else {
                self.instruments.positions.entry(controls.instrument.clone()).or_insert(controls);
            }
        }
        self.instruments.opening_instrument = selected
            .map(note_instrument::suite::canonical_id)
            .filter(|id| note_instrument::is_suite_id(id) || self.instruments.positions.contains_key(*id))
            .map(str::to_owned);
    }

    // Called only for a player gesture. Loading a song, recalling a position
    // and migrating a legacy instrument must never teach NOTE new defaults.
    pub(super) fn remember_empty_position(&mut self, track: usize) -> Result<()> {
        if !self.empty_for_positions() {
            return Ok(());
        }
        let Some(c) = self.sound_fields.track_controls(track) else {
            return Ok(());
        };
        if self.instruments.positions.get(&c.instrument) != Some(c) {
            self.instruments.positions.insert(c.instrument.clone(), c.clone());
            self.settings_changed()?;
        }
        Ok(())
    }

    /// Before a song exists a move is remembered per instrument: put back to
    /// its resting position, there is nothing to recall.
    pub(super) fn forget_empty_position(&mut self, id: &str) -> Result<()> {
        if self.empty_for_positions() && self.instruments.positions.remove(id).is_some() {
            self.settings_changed()?;
        }
        Ok(())
    }
    /// Sound selects the armed track. A header can address a different one,
    /// and arming a second track can leave the selected instrument unchanged.
    pub(super) fn recall_empty_position(&mut self, track: usize) -> Result<()> {
        if self.instruments.positions.is_empty() || !self.empty_for_positions() {
            return Ok(());
        }
        // A song emptied with music to go back to is no new song: its tracks
        // stay where the steps of its history expect them.
        let untouched = note_core::looper::Command::Query(note_core::looper::Query::Untouched);
        if !matches!(self.run_loop(untouched)?, note_core::looper::Response::Bool(true)) {
            return Ok(());
        }
        self.adopt_stored_sound();
        let Some(view) = self.loop_snapshot() else {
            return Ok(());
        };
        if track >= view.state.tracks_in_use.unwrap_or(TRACKS)
            || view.state.tracks.get(track).is_none_or(|t| t.kind.is_audio())
        {
            return Ok(());
        }
        let Some(id) = view.instrument_ids[track].as_deref().or_else(|| self.instruments.custom()) else {
            return Ok(());
        };
        let Some(saved) = self.instruments.positions.get(id) else {
            return Ok(());
        };
        // A second track on the same instrument can have its own position.
        if self.sound_fields.track_controls(track).is_some_and(|c| c.instrument == id) {
            return Ok(());
        }
        // A personal instrument may have dropped or renamed a control.
        let values = self.custom.set.read(|set| {
            let instrument = set.custom(id)?;
            Some(player_controls(instrument.compiled()).into_iter()
                .filter_map(|c| saved.values.get(&c.name).map(|v| (c.name, *v)))
                .collect::<Vec<_>>())
        }).unwrap_or_default();
        if !values.is_empty() {
            self.set_track_controls(track, &values)?;
            self.flush_sound_document()?;
        }
        Ok(())
    }

    /// Move track `track`'s player controls (names from `CONTROL_NAMES`,
    /// values clamped to 0..1). The next notes play there; the instrument's
    /// own chain glides there now; the song keeps it.
    pub(super) fn set_track_controls(
        &mut self,
        track: usize,
        values: &[(String, f64)],
    ) -> Result<()> {
        if track >= TRACKS {
            return Err("There is no such track.".into());
        }
        let (choice, compiled) = self.track_definition(track)?;
        let compiled = compiled.ok_or("This instrument has no pad or knobs.")?;
        let id = choice.id().to_owned();
        let own = note_sound_core::moved_controls(
            &id,
            &compiled,
            self.sound_fields.track_controls(track),
            values,
        )?;
        self.sound_fields.set_track_controls(track, Some(own));
        self.sync_plan_chains()?;
        self.sync_track_sound_macros()?;
        self.send_live_controls(track, &id, &compiled)?;
        self.sound_fields_changed_later();
        Ok(())
    }
    /// A hand on track `track`'s pad or knobs (`gesture`: a drag still on
    /// them). A recording pass keeps the move as movement; otherwise it is
    /// the setting ([`Self::set_track_controls`]), held over any movement.
    pub(super) fn turn_track_controls(
        &mut self,
        track: usize,
        values: &[(String, f64)],
        gesture: Option<u64>,
    ) -> Result<()> {
        if track >= TRACKS {
            return Err("There is no such track.".into());
        }
        let (choice, compiled) = self.track_definition(track)?;
        let compiled = compiled.ok_or("This instrument has no pad or knobs.")?;
        // Refuse what the setting would before anything takes it.
        note_sound_core::moved_controls(
            choice.id(),
            &compiled,
            self.sound_fields.track_controls(track),
            values,
        )?;
        let heard = self
            .controls_on_track(choice.id(), &compiled, track)
            .macros();
        let mut set = Vec::new();
        for (name, value) in values {
            let value = value.clamp(0.0, 1.0);
            let before = compiled
                .macros()
                .iter()
                .position(|m| m.name == *name)
                .map_or(value, |i| heard[i].clamp(0.0, 1.0));
            if !self.hand_on(track, choice.id(), name, before, value, gesture) {
                set.push((name.clone(), value));
            }
        }
        if set.is_empty() {
            self.send_live_controls(track, choice.id(), &compiled)
        } else {
            self.set_track_controls(track, &set)
        }
    }
    /// The held notes on track `track` (instrument `id`) follow its new
    /// controls: the fields their definition marks live glide to the new
    /// values (`CommandPort::live`); everything else keeps the sound the
    /// note started with. Nothing held: nothing happens.
    pub(super) fn send_live_controls(
        &mut self,
        track: usize,
        id: &str,
        compiled: &note_instrument::CompiledInstrument,
    ) -> Result<()> {
        let Some(slot) = self.custom.set.read(|set| set.custom(id).and_then(|c| c.slot())) else {
            return Ok(());
        };
        let controls = self.heard_on_track(id, compiled, track);
        self.port
            .commands
            .live(slot, track, controls)
            .map_err(|_| "Control queue full; the held notes keep their sound.".to_owned())?;
        // Not counted in `sent`: the renderer acknowledges no live packet.
        Ok(())
    }
    /// Keep every bound plan's own chain at the player controls of the
    /// track that plays through its bus ([`Self::track_plays`]; called on
    /// a move and once per pump: a track's instrument, sound or notes
    /// changing can move which track that is). No track: the resting
    /// position.
    pub(super) fn sync_plan_chains(&mut self) -> Result<()> {
        let bound: Vec<(String, usize, u64, note_instrument::CompiledInstrument)> =
            self.custom.set.read(|set| {
                set.entries()
                    .filter_map(|e| match e {
                        note_instrument::set::Entry::Custom(c) => Some(c),
                        _ => None,
                    })
                    .filter(|c| c.compiled().chain().is_some())
                    .filter(|c| !player_controls(c.compiled()).is_empty())
                    .filter_map(|c| {
                        Some((
                            c.id().to_owned(),
                            c.slot()?,
                            c.generation(),
                            c.compiled().clone(),
                        ))
                    })
                    .collect()
            });
        if bound.is_empty() {
            return Ok(());
        }
        let plays = self.track_plays()?;
        let rate = f64::from(self.rate);
        for (id, slot, generation, compiled) in bound {
            if !matches!(self.custom.slots[slot].answer, Some((g, PlanStatus::Bound { .. })) if g == generation)
            {
                continue;
            }
            let track = plays.iter().position(|p| {
                p.bus == TrackBus::Instrument && matches!(&p.choice, Choice::Custom(c) if *c == id)
            });
            let controls = match track {
                Some(t) => self.heard_on_track(&id, &compiled, t),
                None => compiled.default_controls(),
            };
            // The plan was prepared at the chain's defaults; only what moved
            // goes.
            let mut sets = Vec::new();
            PlanChain::sync(
                &mut self.custom.slots[slot].chain,
                &compiled,
                generation,
                rate,
                &controls,
                |set| sets.push(set),
            );
            for set in sets {
                self.send_mixer(crate::render::MixerControl::Chain {
                    slot,
                    generation,
                    set,
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "player_controls_tests.rs"]
mod tests;
