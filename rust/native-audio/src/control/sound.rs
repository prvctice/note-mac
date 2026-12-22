//! Sound fields on the native host (desktop): each track's **attitude** and
//! **environment** and the song's shared environment, played through one
//! effects path (the chain builder's `Chain`) and one control model
//! (`note_instrument::chain::ChainControls`).
//!
//! - **A track's sound slot** is its input bus (`note_dsp::instrument::
//!   input_bus`). An audio track's input already plays there; a MIDI track
//!   with a sound plays its built-in voices there too, after a copy of its
//!   instrument's calibrated bus head, so the chain runs after the
//!   instrument exactly as a definition's own chain would
//!   (`CommandPort::set_track_sound`). A track without a sound plays as it
//!   always has, bit for bit.
//! - **A track's own copy of its instrument** also lives on its slot: when
//!   two tracks play one definition, the one that does not hold the
//!   definition's plan bus plays through a copy of the definition's bus
//!   head and chain at its own pad and knobs (`super::player_controls`,
//!   `TrackBus::Copy`), so no two tracks share a chain. The copy is
//!   settled here before it is published and wakes with the track's first
//!   voice (`TrackSound::wake_on_voice`): an empty track adds nothing.
//!   It is the instrument's own sound, not a field: the Sound panel shows
//!   no fields for it and its parameters are not the track's to set.
//! - **The song environment** replaces the room for every track without
//!   its own environment (`CommandPort::set_environment`); none is the room.
//! - **Characters** are a list of `note.character/1` documents: the shipped
//!   ones now, library documents later through [`Host::set_library_characters`].
//! - **Live changes** (axes, a knob, a reset) never republish a chain: the
//!   controls emit `ParamSet` batches (`MixerControl::TrackParams`,
//!   `MixerControl::EnvironmentParams`). Choosing another character, the
//!   track's instrument or kind changing, or reopening a song prepares a
//!   chain here, on the control thread, and publishes it.
//! - **The song keeps it**: [`SongSound`] rides in the loop document
//!   (`looper::Command::SetSound`), and a reopened song's sound is applied.
//! - **The beat grid** for `beat` keys follows the loop transport or the
//!   metronome (`MixerControl::Beat`), even with the click muted.
use super::player_controls::{TrackBus, TrackPlay};
use super::*;
use note_core::loop_format::{FieldSound, SongSound, TrackControls, TrackKind, TrackSound};
use note_instrument::chain::{self, CompiledChain, ParameterState};
/// A definition section for a chosen character (save_sound.rs).
use note_sound_core::fields::section;
pub use note_instrument::chain::{Field, AXIS_NAMES};
use std::collections::BTreeMap;
use std::sync::Arc;

const TRACKS: usize = crate::render::TRACKS as usize;
/// How long axis and knob moves wait before the song document takes them
/// (so a drag does not republish the arrangement every frame).
const DOCUMENT_DELAY: f64 = 0.15;
/// How long a track's copy of its instrument's chain runs on silence before
/// it is published (as a freshly bound plan's chain does on its bus before
/// its first note: wow, drift and room modulation leave their rest).
const COPY_SETTLE_SECONDS: f64 = 1.0;
/// A beat grid is resent when its phase moves by more than this (seconds).
const BEAT_TOLERANCE: f64 = 0.0005;

/// Who a sound action addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundTarget {
    Track(usize),
    /// The song's shared environment.
    Song,
}
/// A sound action from the UI, the MCP server or a test.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundAction {
    /// Choose a field's character by id (`None`: an untouched attitude, a
    /// track that plays into the song's environment, or the song's room).
    /// The field starts at the character's own axes, with no overrides.
    Choose {
        target: SoundTarget,
        field: Field,
        character: Option<String>,
    },
    /// Give a track's field back to its instrument: the instrument's own
    /// attitude or environment (its definition's section, at its axes)
    /// becomes the track's field, which the square then moves. Refused
    /// when the instrument has no such field of its own.
    Own { target: SoundTarget, field: Field },
    /// Move a field's 2D control (each axis 0..1).
    Axes {
        target: SoundTarget,
        field: Field,
        x: f64,
        y: f64,
    },
    /// Set one parameter directly (clamped to its range): it ignores its
    /// axis mapping until reset.
    Set {
        target: SoundTarget,
        id: String,
        value: f64,
    },
    /// Give a parameter back to its field (`id`), or every override of
    /// `field`, or every override of the target.
    Reset {
        target: SoundTarget,
        id: Option<String>,
        field: Option<Field>,
    },
    Describe {
        target: SoundTarget,
    },
    /// Move a track's player controls (the pad's `pad_x`, `pad_y` and the
    /// knobs `k1`, `k2`, `k3`, `glide`, each 0..1) for the instrument it plays
    /// (`super::player_controls`).
    Controls {
        target: SoundTarget,
        values: Vec<(String, f64)>,
    },
    /// [`Self::Controls`] from a drag still under way: over recorded
    /// movement the hand is heard until [`Self::LetGo`] of `gesture`.
    Drag {
        target: SoundTarget,
        values: Vec<(String, f64)>,
        gesture: u64,
    },
    /// The drag `gesture` let go.
    LetGo {
        target: SoundTarget,
        gesture: u64,
    },
}
/// A character document in the list (the sound core's).
pub use note_sound_core::CharacterInfo;
/// The fields a track's instrument has of its own (a library definition's
/// `attitude` / `environment`), each at the definition's axes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstrumentFields {
    /// Whose they are (`None`: a built-in, an audio track).
    pub instrument: Option<String>,
    pub attitude: Option<[f64; 2]>,
    pub environment: Option<[f64; 2]>,
}
impl InstrumentFields {
    pub fn get(&self, field: Field) -> Option<[f64; 2]> {
        match field {
            Field::Attitude => self.attitude,
            Field::Environment => self.environment,
        }
    }
}
/// A field as a control shows it: its character's words and the axes now.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldView {
    pub field: Field,
    pub character: Option<String>,
    pub name: Option<String>,
    pub description: String,
    pub words: Vec<String>,
    pub axes: [f64; 2],
    /// The character's own axes (where the field starts).
    pub home: [f64; 2],
}
/// One parameter: its description, live value and where its field would
/// put it now (`field_value`, the reset target).
#[derive(Clone, Debug, PartialEq)]
pub struct ParameterView {
    pub state: ParameterState,
    pub field_value: f64,
}
/// A target's full sound description ([`SoundAction::Describe`], and the
/// reply to every action).
#[derive(Clone, Debug, PartialEq)]
pub struct SoundView {
    pub target: SoundTarget,
    pub revision: u64,
    /// Changes whenever the parameter list changes (another character).
    pub layout: u64,
    pub fields: Vec<FieldView>,
    pub parameters: Vec<ParameterView>,
}
/// The published sound state (small; descriptions come from
/// [`Host::sound`]).
#[derive(Clone, Debug, PartialEq)]
pub struct SoundSnapshot {
    /// Per track, the pad and knob values heard in place of the song's
    /// (recorded movement playing, or a hand holding it).
    pub moving: Vec<std::collections::BTreeMap<String, f64>>,
    pub revision: u64,
    pub characters: Arc<[CharacterInfo]>,
    pub song: SongSound,
    /// Per track: the layout of its chain (0: none).
    pub layouts: [u64; TRACKS],
    pub song_layout: u64,
    pub notice: Option<String>,
    /// Per track: its instrument's own fields.
    pub instrument_fields: [InstrumentFields; TRACKS],
}

/// A prepared chain's live control state (the sound core's).
type Live = note_sound_core::FieldChain;
/// What a track's sound slot was published with.
#[derive(Clone, PartialEq)]
struct Installed {
    kind: TrackKind,
    choice: super::instrument_host::Choice,
    /// The custom definition's generation (a reloaded definition brings
    /// its own bus head and body).
    generation: Option<u64>,
    /// The slot carries the track's own copy of its instrument.
    copy: bool,
    /// The track has a rack (rack_host.rs): its voices play through the
    /// slot even with no chain there.
    rack: bool,
}
pub(super) struct SoundHost {
    characters: note_sound_core::Characters,
    published: Arc<[CharacterInfo]>,
    song: SongSound,
    tracks: [Option<Live>; TRACKS],
    installed: [Option<Installed>; TRACKS],
    environment: Option<Live>,
    /// What this host last wrote into (or adopted from) the song document.
    written: SongSound,
    document_due: Option<f64>,
    /// The renderer's cut sidechain keys last surfaced (`Shared::key_cut`).
    key_cut: u32,
    beat: Option<note_dsp::mixer::BeatGrid>,
    revision: u64,
    layouts: u64,
    notice: Option<String>,
    instrument_fields: [InstrumentFields; TRACKS],
}
impl SoundHost {
    pub(super) fn new() -> Self {
        let mut host = Self {
            characters: note_sound_core::Characters::default(),
            published: Arc::from(Vec::new()),
            song: empty_song(),
            tracks: Default::default(),
            installed: Default::default(),
            environment: None,
            written: empty_song(),
            document_due: None,
            key_cut: 0,
            beat: None,
            revision: 1,
            layouts: 0,
            notice: None,
            instrument_fields: Default::default(),
        };
        host.set_characters(Vec::new())
            .expect("the shipped characters compile");
        host
    }
    fn set_characters(&mut self, library: Vec<serde_json::Value>) -> Result<()> {
        let characters = note_sound_core::Characters::new(library)?;
        self.published = characters.infos().cloned().collect();
        self.characters = characters;
        self.revision += 1;
        Ok(())
    }
    fn character(&self, id: &str, field: Field) -> Result<&note_sound_core::Character> {
        self.characters.get(id, field)
    }
    pub(super) fn set_notice(&mut self, notice: String) {
        self.notice = Some(notice);
        self.revision += 1;
    }
    fn next_layout(&mut self) -> u64 {
        self.layouts += 1;
        self.layouts
    }
    /// `target`'s chosen fields' running chain (a track's copy of its
    /// instrument is not one).
    fn live(&self, target: SoundTarget) -> Option<&Live> {
        match target {
            SoundTarget::Track(t) => self.tracks.get(t)?.as_ref().filter(|l| !l.copy),
            SoundTarget::Song => self.environment.as_ref(),
        }
    }
    fn live_mut(&mut self, target: SoundTarget) -> Option<&mut Live> {
        match target {
            SoundTarget::Track(t) => self.tracks.get_mut(t)?.as_mut().filter(|l| !l.copy),
            SoundTarget::Song => self.environment.as_mut(),
        }
    }
    /// Whether track `track` has an attitude or environment of its own.
    pub(super) fn track_fields(&self, track: usize) -> bool {
        self.song
            .tracks
            .get(track)
            .is_some_and(|t| t.attitude.is_some() || t.environment.is_some())
    }
    fn choice(&self, target: SoundTarget, field: Field) -> Option<&FieldSound> {
        match (target, field) {
            (SoundTarget::Track(t), Field::Attitude) => self.song.tracks[t].attitude.as_ref(),
            (SoundTarget::Track(t), Field::Environment) => self.song.tracks[t].environment.as_ref(),
            (SoundTarget::Song, _) => self.song.environment.as_ref(),
        }
    }
    /// Track `track`'s player controls as the song keeps them.
    pub(super) fn track_controls(&self, track: usize) -> Option<&TrackControls> {
        self.song.tracks.get(track)?.controls.as_ref()
    }
    pub(super) fn set_track_controls(&mut self, track: usize, controls: Option<TrackControls>) {
        if let Some(t) = self.song.tracks.get_mut(track) {
            t.controls = controls;
        }
    }
    /// The song's shared room.
    pub(super) fn room(&self) -> Option<&FieldSound> {
        self.song.environment.as_ref()
    }
    fn choice_mut(&mut self, target: SoundTarget, field: Field) -> &mut Option<FieldSound> {
        match (target, field) {
            (SoundTarget::Track(t), Field::Attitude) => &mut self.song.tracks[t].attitude,
            (SoundTarget::Track(t), Field::Environment) => &mut self.song.tracks[t].environment,
            (SoundTarget::Song, _) => &mut self.song.environment,
        }
    }
}
fn field_of(id: &str) -> Option<Field> {
    match id.split('.').next()? {
        "attitude" => Some(Field::Attitude),
        "environment" => Some(Field::Environment),
        _ => None,
    }
}
fn empty_song() -> SongSound {
    SongSound {
        environment: None,
        tracks: vec![TrackSound::default(); TRACKS],
    }
}
/// The form the Looper stores (empty: none), so writes compare equal.
fn normalized(song: &SongSound) -> Option<SongSound> {
    (!song.is_empty()).then(|| song.clone())
}
impl Host {
    /// The sound state the frontend draws from.
    pub fn sound_snapshot(&self) -> SoundSnapshot {
        let s = &self.sound_fields;
        SoundSnapshot {
            revision: s.revision,
            characters: s.published.clone(),
            song: s.song.clone(),
            layouts: std::array::from_fn(|t| s.live(SoundTarget::Track(t)).map_or(0, |l| l.layout)),
            song_layout: s.environment.as_ref().map_or(0, |l| l.layout),
            notice: s.notice.clone(),
            instrument_fields: s.instrument_fields.clone(),
            moving: self.moving_controls(),
        }
    }
    /// Replace the library characters (after the shipped ones, which win on
    /// a shared id). Choices of characters that are gone keep their last
    /// chain until chosen again.
    pub fn set_library_characters(&mut self, documents: Vec<serde_json::Value>) -> Result<()> {
        self.sound_fields.set_characters(documents)?;
        // A song opened before its library characters arrived: apply what it
        // names now. A song that has just loaded (the suite's takeover of an
        // old one) is its document's sound, not yet taken (`sync_sound`
        // takes it on the next pump): take it now. Otherwise it is what was
        // last written, with this session's unwritten pad and knob moves on
        // top; they stay due to be written.
        match self.stored_sound() {
            Some(document) if normalized(&document) != normalized(&self.sound_fields.written) => {
                self.adopt_sound(document);
            }
            _ => {
                let written = self.sound_fields.written.clone();
                let mut stored = written.clone();
                stored.tracks.resize(TRACKS, TrackSound::default());
                for (track, sound) in stored.tracks.iter_mut().enumerate() {
                    sound.controls = self.sound_fields.song.tracks[track].controls.clone();
                }
                if normalized(&stored) != normalized(&self.sound_fields.song) {
                    self.adopt_sound(stored);
                    self.sound_fields.written = written;
                }
            }
        }
        Ok(())
    }
    /// Apply a sound action; the reply describes its target afterwards.
    pub fn sound(&mut self, action: SoundAction) -> Result<SoundView> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        let target = match &action {
            SoundAction::Choose { target, .. }
            | SoundAction::Own { target, .. }
            | SoundAction::Axes { target, .. }
            | SoundAction::Set { target, .. }
            | SoundAction::Reset { target, .. }
            | SoundAction::Describe { target }
            | SoundAction::Controls { target, .. }
            | SoundAction::Drag { target, .. }
            | SoundAction::LetGo { target, .. } => *target,
        };
        if let SoundTarget::Track(t) = target {
            if t >= TRACKS {
                return Err("There is no such track.".into());
            }
        }
        match action {
            SoundAction::Describe { .. } => {}
            SoundAction::Controls { target, values } => {
                let SoundTarget::Track(track) = target else {
                    return Err("The pad and knobs belong to a track's instrument.".into());
                };
                self.turn_track_controls(track, &values, None)?;
                self.remember_empty_position(track)?;
            }
            SoundAction::Drag {
                target,
                values,
                gesture,
            } => {
                let SoundTarget::Track(track) = target else {
                    return Err("The pad and knobs belong to a track's instrument.".into());
                };
                self.turn_track_controls(track, &values, Some(gesture))?;
                self.remember_empty_position(track)?;
            }
            SoundAction::LetGo { gesture, .. } => self.release_hands(gesture),
            SoundAction::Choose {
                target,
                field,
                character,
            } => {
                if target == SoundTarget::Song && field != Field::Environment {
                    return Err("The song shares an environment, not an attitude.".into());
                }
                self.choose(target, &[(field, character)])?;
            }
            SoundAction::Own { target, field } => {
                let SoundTarget::Track(track) = target else {
                    return Err("The song has no instrument of its own.".into());
                };
                self.choose_own(track, field)?;
            }
            SoundAction::Axes {
                target,
                field,
                x,
                y,
            } => {
                if !(x.is_finite() && y.is_finite()) {
                    return Err("The field's position is not a number.".into());
                }
                let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
                let choice = self
                    .sound_fields
                    .choice_mut(target, field)
                    .as_mut()
                    .ok_or("Choose a character for this field first.")?;
                choice.axes = [x, y];
                let live = self
                    .sound_fields
                    .live_mut(target)
                    .ok_or("This field has no running chain.")?;
                live.controls.set_axes(&live.chain, field, x, y);
                self.send_sound_updates(target)?;
                self.sound_document_later();
            }
            SoundAction::Set { target, id, value } => {
                let field = field_of(&id).ok_or_else(|| format!("No parameter {id}."))?;
                let live = self
                    .sound_fields
                    .live_mut(target)
                    .ok_or("This field has no running chain.")?;
                let value = live.controls.set_parameter(&live.chain, &id, value)?;
                if let Some(choice) = self.sound_fields.choice_mut(target, field).as_mut() {
                    choice.parameters.insert(id, value);
                }
                self.send_sound_updates(target)?;
                self.sound_document_later();
            }
            SoundAction::Reset { target, id, field } => {
                let live = self.sound_fields.live_mut(target);
                let mut cleared: Vec<(Field, String)> = Vec::new();
                if let Some(live) = live {
                    let ids: Vec<String> = match &id {
                        Some(id) => vec![id.clone()],
                        None => live
                            .controls
                            .describe(&live.chain)
                            .into_iter()
                            .filter(|p| p.overridden && field.is_none_or(|f| p.field == f))
                            .map(|p| p.id)
                            .collect(),
                    };
                    for id in ids {
                        live.controls.reset_parameter(&live.chain, &id)?;
                        if let Some(f) = field_of(&id) {
                            cleared.push((f, id));
                        }
                    }
                }
                for (f, id) in cleared {
                    if let Some(choice) = self.sound_fields.choice_mut(target, f).as_mut() {
                        choice.parameters.remove(&id);
                    }
                }
                self.send_sound_updates(target)?;
                self.sound_document_later();
            }
        }
        self.sound_fields.revision += 1;
        self.describe_sound(target)
    }
    /// Track `track`'s sound as the song keeps it.
    pub(super) fn stored_track_sound(&self, track: usize) -> TrackSound {
        self.sound_fields
            .song
            .tracks
            .get(track)
            .cloned()
            .unwrap_or_default()
    }
    /// Put track `track`'s sound back. The pad and knobs alone move as a
    /// hand moves them; a changed field builds its chain again, as choosing
    /// a character does.
    pub(super) fn restore_track_sound(&mut self, track: usize, sound: TrackSound) -> Result<()> {
        self.adopt_stored_sound();
        if self.stored_track_sound(track) == sound {
            return Ok(());
        }
        let rest = sound.controls.is_none();
        self.put_track_sound(track, sound)?;
        let (choice, compiled) = self.track_definition(track)?;
        if rest {
            self.forget_empty_position(choice.id())?;
        }
        if let Some(compiled) = compiled {
            self.send_live_controls(track, choice.id(), &compiled)?;
        }
        self.remember_empty_position(track)
    }
    /// Track `track` is given another instrument, which opens as itself: the
    /// square on the track was the last one's. The pad and knobs name the
    /// instrument they belong to: no other plays them, and it has them again
    /// when it is chosen again.
    pub(super) fn open_track_sound(&mut self, track: usize) -> Result<()> {
        self.adopt_stored_sound();
        let now = self.stored_track_sound(track);
        if now.attitude.is_none() && now.environment.is_none() {
            return Ok(());
        }
        self.put_track_sound(track, TrackSound { controls: now.controls, ..Default::default() })
    }
    fn put_track_sound(&mut self, track: usize, sound: TrackSound) -> Result<()> {
        let now = self.stored_track_sound(track);
        let fields = now.attitude != sound.attitude || now.environment != sound.environment;
        self.sound_fields.set_track_controls(track, sound.controls.clone());
        if fields {
            match self.build_track(track, &sound) {
                Ok(live) => {
                    self.sound_fields.song.tracks[track] = sound;
                    self.install_track(track, live)?;
                    self.sync_choice_overrides(SoundTarget::Track(track));
                }
                Err(why) => self.play_without_characters(track, &why)?,
            }
        }
        self.sync_plan_chains()?;
        self.sync_track_sound_macros()?;
        self.sound_fields.revision += 1;
        self.sound_fields_changed_later();
        Ok(())
    }
    /// Track `track`'s characters cannot be built (one is gone, say): it
    /// plays on without them, its pad and knobs as they are, and the notice
    /// says `why`. What opening a song with them does.
    fn play_without_characters(&mut self, track: usize, why: &str) -> Result<()> {
        let sound = TrackSound {
            controls: self.stored_track_sound(track).controls,
            ..Default::default()
        };
        let live = self.build_track(track, &sound).unwrap_or(None);
        self.sound_fields.song.tracks[track] = sound;
        self.install_track(track, live)?;
        self.sound_fields.notice = Some(format!("Track {}: {why}", track + 1));
        self.sound_fields.revision += 1;
        self.sound_fields_changed_later();
        Ok(())
    }
    /// Put the song's room back; one that is gone is said and left out.
    pub(super) fn restore_room(&mut self, room: Option<FieldSound>) -> Result<()> {
        self.adopt_stored_sound();
        let (room, live) = match self.build_environment(room.as_ref()) {
            Ok(live) => (room, live),
            Err(why) => {
                self.sound_fields.notice = Some(why);
                (None, None)
            }
        };
        self.sound_fields.song.environment = room;
        self.install_environment(live)?;
        self.sync_choice_overrides(SoundTarget::Song);
        self.sound_fields.revision += 1;
        self.sound_fields_changed_later();
        Ok(())
    }
    /// The `ParamSet` batches for what changed on `target`'s chain.
    fn send_sound_updates(&mut self, target: SoundTarget) -> Result<()> {
        let s = &mut self.sound_fields;
        let Some(live) = (match target {
            SoundTarget::Track(t) => s.tracks[t].as_mut(),
            SoundTarget::Song => s.environment.as_mut(),
        }) else {
            return Ok(());
        };
        let mut sets = Vec::new();
        live.controls.take_updates(|set| sets.push(set));
        // The renderer applies a batch only to the chain of this layout
        // (else `Stale`): never to one it refused or has replaced.
        let layout = live.layout;
        for set in sets {
            self.send_mixer(match target {
                SoundTarget::Track(track) => {
                    crate::render::MixerControl::TrackParams { track, layout, set }
                }
                SoundTarget::Song => crate::render::MixerControl::EnvironmentParams { layout, set },
            })?;
        }
        Ok(())
    }
    fn describe_sound(&self, target: SoundTarget) -> Result<SoundView> {
        let s = &self.sound_fields;
        let fields_for = match target {
            SoundTarget::Track(_) => &chain::FIELDS[..],
            SoundTarget::Song => &[Field::Environment][..],
        };
        let live = s.live(target);
        let mut fields = Vec::new();
        for &field in fields_for {
            let Some(choice) = s.choice(target, field) else {
                continue;
            };
            let info = live.and_then(|l| l.chain.field(field));
            fields.push(FieldView {
                field,
                character: Some(choice.character.clone()),
                name: info.and_then(|i| i.name.clone()),
                description: info.map(|i| i.description.clone()).unwrap_or_default(),
                words: info.map(|i| i.words.clone()).unwrap_or_default(),
                axes: choice.axes,
                home: info.map_or([0.5; 2], |i| i.axes),
            });
        }
        let parameters = live.map_or_else(Vec::new, |l| {
            let inputs = l.controls.inputs();
            l.controls
                .describe(&l.chain)
                .into_iter()
                // The instrument's body is not a field's: the pad and knobs
                // move it.
                .filter(|state| !state.id.starts_with("body."))
                .map(|state| ParameterView {
                    field_value: l
                        .chain
                        .parameter(&state.id)
                        .map_or(state.value, |p| p.evaluate(f64::from(self.rate), &inputs)),
                    state,
                })
                .collect()
        });
        Ok(SoundView {
            target,
            revision: s.revision,
            layout: live.map_or(0, |l| l.layout),
            fields,
            parameters,
        })
    }
    /// Choose characters for some of a target's fields at once (one chain
    /// publication). Every choice is checked before anything changes.
    fn choose(&mut self, target: SoundTarget, choices: &[(Field, Option<String>)]) -> Result<()> {
        let mut picks = Vec::new();
        for (field, character) in choices {
            let chosen = match character {
                Some(id) => {
                    let c = self.sound_fields.character(id, *field)?;
                    let keep = self
                        .sound_fields
                        .choice(target, *field)
                        .filter(|f| f.character == *id && !f.own)
                        .cloned();
                    Some(keep.unwrap_or(FieldSound {
                        character: id.clone(),
                        axes: c.info.axes,
                        parameters: BTreeMap::new(),
                        own: false,
                    }))
                }
                None => None,
            };
            picks.push((*field, chosen));
        }
        self.install_choices(target, picks)
    }
    /// Make track `track`'s `field` its instrument's own (the definition's
    /// section at the definition's axes; kept as it is when it already is).
    fn choose_own(&mut self, track: usize, field: Field) -> Result<()> {
        let choice = self.track_instrument(track)?;
        let fields = self.instrument_fields_of(&choice);
        let (Some(id), Some(axes)) = (fields.instrument.clone(), fields.get(field)) else {
            return Err(format!(
                "This instrument has no {} of its own.",
                field.name()
            ));
        };
        let keep = self
            .sound_fields
            .choice(SoundTarget::Track(track), field)
            .filter(|f| f.own && f.character == id)
            .cloned();
        let chosen = keep.unwrap_or(FieldSound {
            character: id,
            axes,
            parameters: BTreeMap::new(),
            own: true,
        });
        self.install_choices(SoundTarget::Track(track), vec![(field, Some(chosen))])
    }
    /// The fields `choice` has of its own: a library definition's
    /// `attitude` and `environment`, at the definition's axes.
    fn instrument_fields_of(&self, choice: &super::instrument_host::Choice) -> InstrumentFields {
        let super::instrument_host::Choice::Custom(id) = choice else {
            return InstrumentFields::default();
        };
        self.custom
            .set
            .read(|set| {
                set.custom(id).map(|c| {
                    let chain = c.compiled().chain();
                    let axes = |f| chain.and_then(|c| c.field(f)).map(|i| i.axes);
                    InstrumentFields {
                        instrument: Some(id.clone()),
                        attitude: axes(Field::Attitude),
                        environment: axes(Field::Environment),
                    }
                })
            })
            .unwrap_or_default()
    }
    /// Install chosen fields for `target` (one chain publication); every
    /// choice was checked before.
    fn install_choices(
        &mut self,
        target: SoundTarget,
        picks: Vec<(Field, Option<FieldSound>)>,
    ) -> Result<()> {
        let mut next = self.sound_fields.song.clone();
        for (field, chosen) in picks {
            let slot = match (target, field) {
                (SoundTarget::Track(t), Field::Attitude) => &mut next.tracks[t].attitude,
                (SoundTarget::Track(t), Field::Environment) => &mut next.tracks[t].environment,
                (SoundTarget::Song, _) => &mut next.environment,
            };
            *slot = chosen;
        }
        // Installed with the chosen song in place: whether the track has
        // fields of its own is part of what it plays (`Host::track_plays`).
        let previous = std::mem::replace(&mut self.sound_fields.song, next);
        let installed = match target {
            SoundTarget::Track(t) => {
                let sound = self.sound_fields.song.tracks[t].clone();
                self.build_track(t, &sound)
                    .and_then(|built| self.install_track(t, built))
            }
            SoundTarget::Song => {
                let environment = self.sound_fields.song.environment.clone();
                self.build_environment(environment.as_ref())
                    .and_then(|built| self.install_environment(built))
            }
        };
        if let Err(e) = installed {
            self.sound_fields.song = previous;
            return Err(e);
        }
        // The built chain may have dropped overrides it no longer has.
        self.sync_choice_overrides(target);
        self.sound_fields.notice = None;
        self.sound_fields.revision += 1;
        self.sound_document_now()
    }
    /// Keep only the overrides the running chain has.
    fn sync_choice_overrides(&mut self, target: SoundTarget) {
        let s = &mut self.sound_fields;
        let present: Vec<String> = s.live(target).map_or_else(Vec::new, |l| {
            l.controls
                .describe(&l.chain)
                .into_iter()
                .filter(|p| p.overridden)
                .map(|p| p.id)
                .collect()
        });
        for field in chain::FIELDS {
            if target == SoundTarget::Song && field == Field::Attitude {
                continue;
            }
            if let Some(choice) = s.choice_mut(target, field).as_mut() {
                choice.parameters.retain(|id, _| present.contains(id));
            }
        }
    }
    /// Compile a track's chosen fields into one chain with its controls
    /// (`None`: no sound). A MIDI track's voices play through the slot
    /// instead of their instrument's bus, so a custom instrument's `body`
    /// (an organ's drive and rotary cabinet) leads the chain, at the
    /// track's player controls, as on the instrument's own bus.
    fn build_track(&mut self, track: usize, sound: &TrackSound) -> Result<Option<Live>> {
        self.build_track_with(track, sound, true)
    }
    /// [`Self::build_track`], optionally without the instrument's body.
    fn build_track_with(
        &mut self,
        track: usize,
        sound: &TrackSound,
        with_body: bool,
    ) -> Result<Option<Live>> {
        let installed = self.track_installation(track)?;
        // What the track's notes play, when it is a library definition: its
        // body leads the chain, and its own sections are what an `own`
        // field plays (read from the definition now: one source of truth).
        let custom = match (&installed.choice, installed.kind.is_audio()) {
            (super::instrument_host::Choice::Custom(id), false) => self
                .custom
                .set
                .read(|set| {
                    set.custom(id)
                        .map(|c| (c.compiled().clone(), c.source().to_owned()))
                })
                .map(|(c, source)| (id.clone(), c, source)),
            _ => None,
        };
        let parts = note_sound_core::track_chain(
            sound,
            custom
                .as_ref()
                .map(|(id, compiled, source)| note_sound_core::TrackInstrument {
                    id,
                    compiled,
                    source,
                }),
            &self.sound_fields.characters,
            with_body,
        )?;
        let Some(parts) = parts else {
            return Ok(if installed.copy {
                self.copy_of_instrument(track, &installed)
            } else {
                None
            });
        };
        if let Some(key) = parts.chain.key_track() {
            if key == track {
                return Err(format!(
                    "This attitude listens to track {}. Give it to the other track.",
                    key + 1
                ));
            }
            let other = self.sound_fields.tracks.get(key).and_then(Option::as_ref);
            if other.and_then(|l| l.chain.key_track()) == Some(track) {
                return Err(format!(
                    "Track {} already listens to this track; two tracks cannot duck each other.",
                    key + 1
                ));
            }
        }
        // The body's macros: the track's player controls on its instrument.
        let macros = custom
            .as_ref()
            .filter(|_| parts.body.is_some())
            .map(|(id, compiled, _)| self.controls_on_track(id, compiled, track).macros());
        let layout = self.sound_fields.next_layout();
        Ok(Some(Live::for_track(
            parts,
            sound,
            macros,
            f64::from(self.rate),
            layout,
        )))
    }
    /// Track `track`'s own copy of its definition's chain at the track's
    /// player controls (`TrackBus::Copy`).
    fn copy_of_instrument(&mut self, track: usize, installed: &Installed) -> Option<Live> {
        let super::instrument_host::Choice::Custom(id) = &installed.choice else {
            return None;
        };
        let compiled = self
            .custom
            .set
            .read(|set| set.custom(id).map(|c| c.compiled().clone()))?;
        compiled.chain()?;
        let macros = self.controls_on_track(id, &compiled, track).macros();
        let layout = self.sound_fields.next_layout();
        Live::copy_of(id, &compiled, macros, f64::from(self.rate), layout)
    }
    fn controls_for<'a>(
        &mut self,
        compiled: CompiledChain,
        fields: impl Iterator<Item = (Field, &'a FieldSound)>,
    ) -> Live {
        // A parameter the chain no longer has is dropped.
        let layout = self.sound_fields.next_layout();
        Live::new(compiled, fields, f64::from(self.rate), layout)
    }
    fn build_environment(&mut self, choice: Option<&FieldSound>) -> Result<Option<Live>> {
        let (Some(choice), Some(chain)) = (
            choice,
            self.sound_fields.characters.environment_chain(choice)?,
        ) else {
            return Ok(None);
        };
        Ok(Some(self.controls_for(
            chain,
            std::iter::once((Field::Environment, choice)),
        )))
    }
    /// The kind and instrument a track's sound slot follows now.
    fn track_installation(&mut self, track: usize) -> Result<Installed> {
        let plays = self.track_plays()?;
        Ok(self.installation_of(track, &plays))
    }
    /// [`Self::track_installation`] from what every track plays.
    fn installation_of(&self, track: usize, plays: &[TrackPlay]) -> Installed {
        let kind = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|v| v.state.tracks.get(track).map(|t| t.kind))
            .unwrap_or_default();
        // What the track's notes play (a built-in or a library instrument).
        let choice = plays[track].choice.clone();
        let generation = match &choice {
            super::instrument_host::Choice::Custom(id) => self
                .custom
                .set
                .read(|set| set.custom(id).map(|c| c.generation())),
            super::instrument_host::Choice::Builtin(_) => None,
        };
        Installed {
            kind,
            choice,
            generation,
            copy: plays[track].bus == TrackBus::Copy,
            rack: self.track_racked(track),
        }
    }
    /// The calibrated bus head of what a track plays.
    fn head_of(
        &self,
        choice: &super::instrument_host::Choice,
    ) -> Result<note_dsp::instrument::BusProfile> {
        Ok(match choice {
            super::instrument_host::Choice::Builtin(instrument) => {
                note_audio_render::instruments()?.bus_profiles()[instrument.code() as usize]
            }
            super::instrument_host::Choice::Custom(id) => self
                .custom
                .set
                .read(|set| set.custom(id).map(|c| c.compiled().bus_profile()))
                .unwrap_or_else(crate::render::input_profile),
        })
    }
    /// Publish a track's sound slot: the chain at its controls' values, the
    /// instrument's bus head for a MIDI track's voices, unity for audio.
    fn install_track(&mut self, track: usize, live: Option<Live>) -> Result<()> {
        let installed = self.track_installation(track)?;
        let mut live = live;
        let copy = live.as_ref().is_some_and(|l| l.copy);
        let chain = match live.as_mut() {
            Some(l) => {
                let rate = f64::from(self.rate);
                // A copy loads its definition's impulse files as its plan did.
                let impulses = l
                    .body
                    .as_ref()
                    .filter(|_| l.copy || l.own)
                    .and_then(|(id, _)| self.definition_impulses(id));
                let mut chain = match &impulses {
                    Some(files) => l.chain.prepare_values(
                        rate,
                        l.controls.values(),
                        &crate::library::PreparedImpulses(files),
                    ),
                    None => l
                        .chain
                        .prepare_values(rate, l.controls.values(), &chain::NoFiles),
                }
                .map_err(|e| format!("Prepare the track's sound: {e}"))?;
                if l.copy {
                    settle(&mut chain, rate);
                }
                // The running chain starts at these values.
                l.controls.take_updates(|_| {});
                Some(chain)
            }
            None => None,
        };
        let voices = (chain.is_some() || installed.rack) && !installed.kind.is_audio();
        // A MIDI track leaving its slot as its rack goes keeps the head
        // there while its sounding notes glide back to their bus (no step).
        let leaving_rack = !voices
            && !installed.kind.is_audio()
            && self.sound_fields.installed[track]
                .as_ref()
                .is_some_and(|i| i.rack && i.choice == installed.choice);
        let profile = if voices || leaving_rack {
            self.head_of(&installed.choice)?
        } else {
            crate::render::input_profile()
        };
        self.port.collect_retired_plans();
        self.port
            .commands
            .set_track_sound(
                track,
                crate::render::TrackSound {
                    profile,
                    voices,
                    wake_on_voice: copy,
                    layout: live.as_ref().map_or(0, |l| l.layout),
                    chain,
                },
            )
            .map_err(|_| "Control queue full; the track's sound was not changed.".to_owned())?;
        self.sent += 1;
        let attitude = live
            .as_ref()
            .filter(|l| !l.copy)
            .and_then(|l| l.chain.field(Field::Attitude))
            .and_then(|i| i.character.clone());
        let environment = live
            .as_ref()
            .filter(|l| !l.copy)
            .and_then(|l| l.chain.field(Field::Environment))
            .and_then(|i| i.character.clone());
        self.sound_fields.tracks[track] = live;
        self.sound_fields.installed[track] = Some(installed.clone());
        if let Some(audio) = self.audio.as_mut() {
            audio.set_sound_names(track, attitude, environment);
        }
        Ok(())
    }
    fn install_environment(&mut self, live: Option<Live>) -> Result<()> {
        let mut live = live;
        let chain = match live.as_mut() {
            Some(l) => {
                let chain = l
                    .chain
                    .prepare_values(f64::from(self.rate), l.controls.values(), &chain::NoFiles)
                    .map_err(|e| format!("Prepare the song's environment: {e}"))?;
                l.controls.take_updates(|_| {});
                Some(chain)
            }
            None => None,
        };
        self.port.collect_retired_plans();
        let layout = live.as_ref().map_or(0, |l| l.layout);
        self.port
            .commands
            .set_environment(layout, chain)
            .map_err(|_| {
                "Control queue full; the song's environment was not changed.".to_owned()
            })?;
        self.sent += 1;
        self.sound_fields.environment = live;
        Ok(())
    }
    /// Keep each track sound slot that carries its instrument's body at the
    /// track's player controls: the changes go as `TrackParams` batches and
    /// glide (called on a move and once per pump).
    pub(super) fn sync_track_sound_macros(&mut self) -> Result<()> {
        for track in 0..TRACKS {
            let Some(id) = self.sound_fields.tracks[track]
                .as_ref()
                .and_then(|l| l.body.as_ref())
                .map(|(id, _)| id.clone())
            else {
                continue;
            };
            let Some(macros) = self.custom.set.read(|set| {
                set.custom(&id)
                    .map(|c| self.controls_on_track(&id, c.compiled(), track).macros())
            }) else {
                continue;
            };
            let Some(live) = self.sound_fields.tracks[track].as_mut() else {
                continue;
            };
            if live.set_body_macros(macros) {
                self.send_sound_updates(SoundTarget::Track(track))?;
            }
        }
        Ok(())
    }
    /// Audio tracks' character seam: give `track` an attitude and an
    /// environment override by character id (`None`: untouched, the song's
    /// environment), at the characters' own axes.
    pub fn choose_track_sound(
        &mut self,
        track: usize,
        attitude: Option<&str>,
        environment: Option<&str>,
    ) -> Result<()> {
        if track >= TRACKS {
            return Err("There is no such track.".into());
        }
        self.choose(
            SoundTarget::Track(track),
            &[
                (Field::Attitude, attitude.map(str::to_owned)),
                (Field::Environment, environment.map(str::to_owned)),
            ],
        )
    }
    /// An edit made since the last ordered capture is real even during
    /// the coalescing interval, before the looper revision advances.
    pub(super) fn sound_change_pending(&self) -> bool {
        self.sound_fields.document_due.is_some()
            && normalized(&self.sound_fields.written) != normalized(&self.sound_fields.song)
    }
    /// Write a pending field move into the song document now (closing,
    /// saving): the last moments of a drag are never lost.
    pub fn flush_sound_document(&mut self) -> Result<()> {
        if self.sound_fields.document_due.is_some() {
            self.sound_document_now()?;
        }
        Ok(())
    }
    /// A change the song document takes shortly (a drag coalesces).
    pub(super) fn sound_fields_changed_later(&mut self) {
        self.sound_document_later();
    }
    fn sound_document_later(&mut self) {
        if self.sound_fields.document_due.is_none() {
            self.sound_fields.document_due = Some(self.wall + DOCUMENT_DELAY);
        }
    }
    /// Write the sound into the song document now.
    fn sound_document_now(&mut self) -> Result<()> {
        self.sound_fields.document_due = None;
        let sound = normalized(&self.sound_fields.song);
        if self.looping.is_none() || normalized(&self.sound_fields.written) == sound {
            return Ok(());
        }
        self.sound_fields.written = self.sound_fields.song.clone();
        self.loop_command(note_core::looper::Command::SetSound(sound))?;
        Ok(())
    }
    /// The song's sound as the looper keeps it (empty when it keeps none),
    /// once the looper has published. With or without a document: an empty
    /// song (a new one, or one just cleared) has the looper's fields too, so
    /// the live fields never stay a previous song's (which the next write
    /// would put back into the song, its tracks with them).
    fn stored_sound(&self) -> Option<SongSound> {
        self.looping
            .as_ref()
            .filter(|l| l.snapshot.is_some())
            .map(|l| l.sound.clone().unwrap_or_else(empty_song))
    }
    /// Selection can follow a track before the next sound pump. In both
    /// cases the looper owns a newly loaded song's or moved track's fields.
    pub(super) fn adopt_stored_sound(&mut self) {
        if let Some(stored) = self.stored_sound() {
            if normalized(&stored) != normalized(&self.sound_fields.written) {
                self.adopt_sound(stored);
            }
        }
    }
    /// Once per pump: take a reopened song's sound, follow the tracks'
    /// instruments and kinds, write pending moves into the document and keep
    /// the beat grid.
    pub(super) fn sync_sound(&mut self) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        self.adopt_stored_sound();
        let plays = self.track_plays()?;
        // What each track's instrument has of its own (the square starts
        // there).
        let fields: [InstrumentFields; TRACKS] = std::array::from_fn(|t| {
            if self.installation_of(t, &plays).kind.is_audio() {
                InstrumentFields::default()
            } else {
                self.instrument_fields_of(&plays[t].choice)
            }
        });
        if fields != self.sound_fields.instrument_fields {
            self.sound_fields.instrument_fields = fields;
            self.sound_fields.revision += 1;
        }
        for track in 0..TRACKS {
            let now = self.installation_of(track, &plays);
            // Nothing on the slot and nothing wanted there: the track plays
            // as it always has. (A track with fields but no chain wants one
            // when its instrument changes: an instrument's own field waits
            // for that instrument, a library one that loads late. A track
            // with a rack, or one that just lost it, is followed too.)
            if self.sound_fields.tracks[track].is_none()
                && !now.copy
                && !now.rack
                && !self.sound_fields.installed[track].as_ref().is_some_and(|i| i.rack)
                && !self.sound_fields.track_fields(track)
            {
                continue;
            }
            if self.sound_fields.installed[track].as_ref() != Some(&now) {
                // The command queue is momentarily full (`Publish::Busy`):
                // the track stays wanted and the next pump installs it.
                if self.port.commands.room() == 0 {
                    continue;
                }
                // Rebuild for the new instrument (its body leads a MIDI
                // track's chain) and reinstall with its head (or unity for
                // audio). The song keeps the fields' positions and
                // overrides, so the rebuilt chain starts where this one is.
                let sound = self.sound_fields.song.tracks[track].clone();
                let live = match self.build_track(track, &sound) {
                    Ok(live) => live,
                    Err(e) => {
                        // The new instrument's body does not fit with these
                        // characters: they play on without it.
                        self.sound_fields.notice = Some(format!("Track {}: {e}", track + 1));
                        match self.build_track_with(track, &sound, false) {
                            Ok(live) => live,
                            Err(why) => {
                                self.play_without_characters(track, &why)?;
                                continue;
                            }
                        }
                    }
                };
                self.install_track(track, live)?;
                self.sound_fields.revision += 1;
            }
        }
        self.sync_track_sound_macros()?;
        if self
            .sound_fields
            .document_due
            .is_some_and(|due| self.wall >= due)
        {
            self.sound_document_now()?;
        }
        self.sync_plan_chains()?;
        self.sync_key_cut();
        self.sync_beat()
    }
    /// Surface a sidechain key the renderer had to cut (it closed a cycle
    /// with how the tracks play now).
    fn sync_key_cut(&mut self) {
        let cut = self
            .port
            .shared
            .key_cut
            .load(std::sync::atomic::Ordering::Relaxed);
        if cut == self.sound_fields.key_cut {
            return;
        }
        self.sound_fields.key_cut = cut;
        let tracks: Vec<String> = (0..TRACKS)
            .filter(|&t| cut & (1 << note_dsp::instrument::input_bus(t)) != 0)
            .map(|t| format!("Track {}", t + 1))
            .collect();
        let notice = match (cut, tracks.is_empty()) {
            (0, _) => None,
            (_, false) => Some(format!(
                "{}: the attitude cannot hear the track it listens to while that track plays \
                 through it.",
                tracks.join(", ")
            )),
            (_, true) => Some(
                "An instrument's attitude cannot hear the track it listens to while that track \
                 plays through it."
                    .to_owned(),
            ),
        };
        let ours = self
            .sound_fields
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("cannot hear the track it listens to"));
        if notice.is_some() || ours {
            self.sound_fields.notice = notice;
            self.sound_fields.revision += 1;
        }
    }
    /// Apply a song document's sound (a reopened or loaded song). What
    /// cannot be applied (a character that is gone) is reported and left
    /// out; the song still plays.
    fn adopt_sound(&mut self, mut stored: SongSound) {
        stored.tracks.resize(TRACKS, TrackSound::default());
        self.sound_fields.written = stored.clone();
        // Built with the stored song in place (which tracks have fields of
        // their own decides who plays through a copy), then what applied.
        self.sound_fields.song = stored.clone();
        let mut problems = Vec::new();
        let mut applied = empty_song();
        match self
            .build_environment(stored.environment.as_ref())
            .and_then(|live| self.install_environment(live))
        {
            Ok(()) => applied.environment = stored.environment.clone(),
            Err(e) => {
                problems.push(e);
                let _ = self.install_environment(None);
            }
        }
        for track in 0..TRACKS {
            let sound = stored.tracks[track].clone();
            match self
                .build_track(track, &sound)
                .and_then(|live| self.install_track(track, live))
            {
                Ok(()) => applied.tracks[track] = sound,
                Err(e) => {
                    problems.push(format!("Track {}: {e}", track + 1));
                    let _ = self.install_track(track, None);
                    // The pad and knobs need no chain of the track's own.
                    applied.tracks[track].controls = sound.controls.clone();
                }
            }
        }
        self.sound_fields.song = applied;
        self.sync_choice_overrides(SoundTarget::Song);
        for track in 0..TRACKS {
            self.sync_choice_overrides(SoundTarget::Track(track));
        }
        self.sound_fields.notice = (!problems.is_empty()).then(|| problems.join(" "));
        self.sound_fields.revision += 1;
    }
    /// The transport's beat grid for `beat` keys: the loop while it runs,
    /// else the metronome while it runs, else none.
    fn sync_beat(&mut self) -> Result<()> {
        let rate = f64::from(self.rate);
        let now = self.now();
        let grid = match self.loop_beat()? {
            Some(beat) => {
                let bpm = self.click_tempo();
                let origin = now - beat.rem_euclid(1.0) * 60.0 / bpm;
                note_dsp::mixer::BeatGrid::new(rate, bpm, origin * rate)
            }
            None => self
                .metronome_grid()
                .and_then(|(next, bpm)| note_dsp::mixer::BeatGrid::new(rate, bpm, next * rate)),
        };
        let same = match (self.sound_fields.beat, grid) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                let phase = (a.origin - b.origin) / b.period;
                (a.period - b.period).abs() < 1e-6
                    && (phase - phase.round()).abs() * b.period / rate < BEAT_TOLERANCE
            }
            _ => false,
        };
        if !same {
            self.send_mixer(crate::render::MixerControl::Beat(grid))?;
            self.sound_fields.beat = grid;
        }
        Ok(())
    }
    /// Whether every track's slot carries what the track plays now
    /// ([`Host::track_plays`]): a bounce waits for it before its first note.
    pub(crate) fn track_sounds_settled(&mut self) -> Result<bool> {
        let plays = self.track_plays()?;
        for track in 0..TRACKS {
            let now = self.installation_of(track, &plays);
            if (self.sound_fields.tracks[track].is_some()
                || now.copy
                || now.rack
                || self.sound_fields.track_fields(track))
                && self.sound_fields.installed[track].as_ref() != Some(&now)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// The beat grid the renderer follows (tests, diagnostics).
    pub fn beat_grid(&self) -> Option<note_dsp::mixer::BeatGrid> {
        self.sound_fields.beat
    }
}

/// Run a freshly prepared chain on silence, as a bus runs a bound plan's
/// before its first note (`note_dsp::mixer` `FRESH`), on this ordinary
/// thread.
fn settle(chain: &mut note_dsp::chain::Chain, rate: f64) {
    for _ in 0..(COPY_SETTLE_SECONDS * rate) as usize {
        chain.process([0.0; 2], &note_dsp::chain::Keys::NONE);
    }
}

#[cfg(test)]
#[path = "sound_tests.rs"]
mod tests;

#[path = "save_sound.rs"]
mod save_sound;
pub use save_sound::SavedSound;
