//! Native effects for the existing shared selection policy. The Looper remains
//! the only owner of track assignments; the controller owns selection and follow.
use super::*;
use note_core::{
    instrument_catalog as catalog, instrument_selection as selection, looper, take::FieldValue,
};

pub const AVAILABLE: [Instrument; 9] = [
    Instrument::Glass,
    Instrument::Wurlitzer,
    Instrument::Vibraphone,
    Instrument::Waves,
    Instrument::Ice,
    Instrument::Rhodes,
    Instrument::Organ,
    Instrument::Piano,
    Instrument::Felt,
];
/// The built-in a custom choice plays while its definition cannot (missing
/// from the library, still loading, or removed): the app's default sound.
pub const FALLBACK: Instrument = Instrument::Glass;
/// What the player or a track plays: a built-in, or a custom definition
/// (a library instrument) by id. Songs and the selection store the id; a
/// custom id whose definition is not installed plays [`FALLBACK`] and is
/// reported missing, so nothing a song names can fail to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Builtin(Instrument),
    Custom(String),
}
/// Whether instruments that play recorded piano audio may sound
/// ([`synthesized_pianos_only`]). On by default (tools, tests, the web).
static RECORDED_PIANO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// The ids that play the Salamander recordings: the built-in `piano` and
/// `felt` (`lofi`), and the signature `bedroom-felt` (a `samples` source).
pub const RECORDED_PIANO_IDS: [&str; 3] = ["piano", "lofi", "bedroom-felt"];
/// The product synthesizes its pianos: from
/// now on, in this process, an id that would play recorded piano audio
/// resolves to the suite instrument it migrates to (`note-piano`), so no
/// path (an old song, MCP, restored preferences) can play a recording. The
/// desktop app calls this before any host is made.
pub fn synthesized_pianos_only() {
    RECORDED_PIANO.store(false, std::sync::atomic::Ordering::Relaxed);
}
/// Whether recorded piano audio may play in this process.
pub fn recorded_piano_allowed() -> bool {
    RECORDED_PIANO.load(std::sync::atomic::Ordering::Relaxed)
}
impl Choice {
    /// A built-in's id (one the native renderer plays), else a custom id
    /// by the format's id rule. With [`synthesized_pianos_only`], an id that
    /// plays recordings is its suite migration.
    pub fn from_id(id: &str) -> Option<Self> {
        let id = note_instrument::suite::canonical_id(id);
        if !recorded_piano_allowed() && RECORDED_PIANO_IDS.contains(&id) {
            if let Some(m) = note_instrument::migrate(id) {
                return Some(Self::Custom(m.to.into()));
            }
        }
        if let Some(instrument) = Instrument::from_id(id) {
            return AVAILABLE
                .contains(&instrument)
                .then_some(Self::Builtin(instrument));
        }
        (note_instrument::set::valid_id(id) && !note_instrument::set::is_builtin(id))
            .then(|| Self::Custom(id.into()))
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Builtin(instrument) => instrument.id(),
            Self::Custom(id) => id,
        }
    }
    pub fn builtin(&self) -> Option<Instrument> {
        match self {
            Self::Builtin(instrument) => Some(*instrument),
            Self::Custom(_) => None,
        }
    }
}
impl From<Instrument> for Choice {
    fn from(instrument: Instrument) -> Self {
        Self::Builtin(instrument)
    }
}
pub(super) struct InstrumentHost {
    pub core: selection::Selection,
    /// What the player plays: one value. Written only through
    /// [`InstrumentHost::choose`].
    choice: Choice,
    /// The built-in the preferences save: the selected one, or the last one
    /// before a custom definition was chosen (settings persist built-ins
    /// only). Follows `choice` whenever it is a built-in.
    builtin: Instrument,
    /// "The instrument follows the armed track" is due (the looper's armed
    /// track changed); it runs at the next note, pump, or before the session
    /// publishes ([`Host::settle_selection`]).
    pub follow_queued: bool,
    /// The suite has taken over the old selection and song once
    /// (`Host::adopt_suite`).
    pub(super) suite_adopted: bool,
    /// The app enabled the takeover (`Host::enable_suite_adoption`).
    pub(super) suite_adoption: bool,
    /// The selection came from the player's saved preferences (not the
    /// app's defaults).
    pub(super) saved_selection: bool,
    pub(super) sounds: [Option<SoundSettings>; AVAILABLE.len()],
    /// Sound settings per suite or personal instrument. Songs keep the ids they use.
    pub(super) custom_sounds: BTreeMap<String, SoundSettings>,
    /// Only explicit pad/knob moves made before a song exists.
    pub(super) positions: BTreeMap<String, note_core::loop_format::TrackControls>,
    pub(super) opening_instrument: Option<String>,
}
impl InstrumentHost {
    pub fn new() -> Self {
        Self {
            core: selection::Selection::new(
                note_core::config::TRACK_COUNT as u32,
                selection::Catalog {
                    fallback: "glass".into(),
                    voices: AVAILABLE
                        .iter()
                        .map(|kind| {
                            catalog::by_id(kind.id())
                                .expect("native instrument catalog")
                                .selection_policy()
                        })
                        .collect(),
                },
            ),
            choice: Choice::Builtin(Instrument::Glass),
            builtin: Instrument::Glass,
            follow_queued: false,
            suite_adopted: false,
            suite_adoption: false,
            saved_selection: false,
            sounds: [None; AVAILABLE.len()],
            custom_sounds: BTreeMap::new(),
            positions: BTreeMap::new(),
            opening_instrument: None,
        }
    }
    /// The one transition of the selection.
    pub(super) fn choose(&mut self, choice: Choice) {
        if let Choice::Builtin(kind) = choice {
            self.builtin = kind;
        }
        self.choice = choice;
    }
    /// The saved built-in changes (a restore): it is the selection unless a
    /// custom definition is selected.
    pub(super) fn set_builtin(&mut self, kind: Instrument) {
        self.builtin = kind;
        if matches!(self.choice, Choice::Builtin(_)) {
            self.choice = Choice::Builtin(kind);
        }
    }
    pub fn builtin(&self) -> Instrument {
        self.builtin
    }
    /// Keep `choice`'s own sound for when it is played.
    fn stash(&mut self, choice: Choice, sound: SoundSettings) {
        match choice {
            Choice::Custom(id) => {
                self.custom_sounds.insert(id, sound);
            }
            Choice::Builtin(kind) => self.sounds[kind.code() as usize] = Some(sound),
        }
    }
    pub(super) fn custom(&self) -> Option<&str> {
        match &self.choice {
            Choice::Custom(id) => Some(id),
            Choice::Builtin(_) => None,
        }
    }
}
fn choice(id: &str) -> Result<Choice> {
    Choice::from_id(id).ok_or_else(|| format!("'{id}' is not an instrument id."))
}
fn number(value: FieldValue) -> Result<f64> {
    match value {
        FieldValue::Number(value) if value.is_finite() => Ok(value),
        _ => Err("Native sound setting is not a finite number.".into()),
    }
}
fn field(sound: SoundSettings, key: selection::SoundKey) -> FieldValue {
    FieldValue::Number(match key {
        // Fixed-attack instruments ignore this setting. Waves uses its minimum.
        selection::SoundKey::AttackMs => sound.attack * 1000.0,
        selection::SoundKey::ReleaseMs => sound.release * 1000.0,
        selection::SoundKey::Brightness => sound.brightness * 8500.0,
        selection::SoundKey::Reverb => sound.reverb,
    })
}
impl Host {
    pub(crate) fn instrument_report(&self) -> Value {
        json!({"selected":self.selected_choice().id(),"selectionDisposed":self.stopped(),"followQueued":self.instruments.follow_queued,"settingsPersistent":false,
            "tracks":self.looping.as_ref().and_then(|host|host.snapshot.as_ref()).map(|view|view.instruments.iter().map(|kind|kind.map(Instrument::id)).collect::<Vec<_>>())})
    }
    pub fn instrument_record(instrument: Instrument) -> &'static catalog::Record {
        catalog::by_id(instrument.id()).expect("native instrument catalog")
    }
    pub fn instrument_name(instrument: Instrument) -> &'static str {
        Self::instrument_record(instrument).name
    }
    pub fn select_instrument(&mut self, instrument: impl Into<Choice>) -> Result<()> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        let choice = instrument.into();
        let armed = self.armed_track_if_looping();
        let before = self.room_instrument(armed)?;
        self.instrument_command(selection::Command::Select(choice.id().into()))?;
        self.recall_empty_position(self.armed_track())?;
        self.room_follows_instrument(before)
    }
    fn armed_track_if_looping(&mut self) -> Option<usize> {
        (self.looping.is_some() && !self.stopped()).then(|| self.armed_track())
    }
    /// Track `track`'s instrument now, to tell whether a choice changed it.
    fn room_instrument(&mut self, track: Option<usize>) -> Result<Option<(usize, Choice)>> {
        Ok(match track.filter(|&t| t < crate::render::TRACKS as usize) {
            Some(t) => Some((t, self.instrument_for(bus::Owner::Loop(Some(t as u32)))?)),
            None => None,
        })
    }
    /// A track given another instrument takes that instrument's Reverb.
    fn room_follows_instrument(&mut self, before: Option<(usize, Choice)>) -> Result<()> {
        let Some((track, was)) = before else { return Ok(()) };
        let now = self.instrument_for(bus::Owner::Loop(Some(track as u32)))?;
        if now != was {
            self.set_instrument_room(track, &now)?;
        }
        Ok(())
    }
    pub fn set_track_instrument(
        &mut self,
        track: usize,
        instrument: impl Into<Choice>,
    ) -> Result<()> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        let choice = instrument.into();
        let before = self.room_instrument(self.looping.is_some().then_some(track))?;
        self.instrument_command(selection::Command::SetTrack {
            track: FieldValue::Number(track as f64),
            id: choice.id().into(),
        })?;
        self.recall_empty_position(track)?;
        self.room_follows_instrument(before)
    }
    /// Put back `choice`'s own Release, Tone and Reverb, whether it is the
    /// one played now or not. The monitor level stays.
    pub(super) fn restore_voice(&mut self, choice: Choice, sound: SoundSettings) -> Result<()> {
        if self.plays_choice(&choice) {
            let volume = self.sound.volume;
            // The tracks' rooms are their strips' steps.
            return self.apply_sound(SoundSettings { volume, ..sound });
        }
        self.instruments.stash(choice, sound);
        self.settings_changed()
    }
    pub(super) fn plays_choice(&self, choice: &Choice) -> bool {
        &self.instruments.choice == choice
    }
    /// What the player plays now.
    pub fn selected_choice(&self) -> Choice {
        self.instruments.choice.clone()
    }
    /// Run the queued "follow the armed track" now, so a snapshot taken next
    /// names the instrument the player will hear (unsettled, a session would
    /// publish the old selection for a pump after arming another track).
    pub fn settle_selection(&mut self) -> Result<()> {
        self.flush_instrument_follow()
    }
    /// A custom definition's starting sound: the current sound under the
    /// definition's own sound defaults (`note_instrument::voice_params`'s
    /// rule), as a built-in starts from its catalog defaults. Its Tone is
    /// its own: the definition's, else `b = 1` (what `render_phrase`
    /// measures), never the previous instrument's knob.
    /// A definition may start outside the settings the preferences admit
    /// (the Organ's release is 12 ms): its setting is the nearest admitted
    /// one (`note_sound_core::starting_sound`, the web session's rule too).
    fn default_custom_sound(&self, id: &str) -> SoundSettings {
        let current: note_core::music_settings::Sound = self.sound.into();
        self.custom
            .set
            .read(|set| {
                note_sound_core::starting_sound(current, set.custom(id).map(|c| c.compiled()))
            })
            .into()
    }
    /// The sound a note of `choice` plays with.
    pub(super) fn sound_for_choice(&self, choice: &Choice) -> SoundSettings {
        match choice {
            Choice::Builtin(instrument) if self.instruments.custom().is_some() => {
                let mut sound = self.instruments.sounds[instrument.code() as usize]
                    .unwrap_or_else(|| self.default_sound_for(*instrument));
                sound.volume = self.sound.volume;
                sound
            }
            Choice::Builtin(instrument) => self.sound_for(*instrument),
            Choice::Custom(id) => {
                let mut sound = if self.instruments.custom() == Some(id.as_str()) {
                    self.sound
                } else {
                    self.instruments
                        .custom_sounds
                        .get(id)
                        .copied()
                        .unwrap_or_else(|| self.default_custom_sound(id))
                };
                sound.volume = self.sound.volume;
                sound
            }
        }
    }
    /// What the readout calls `choice`: a built-in's catalog name, a custom
    /// definition's own name (its id while it is not installed).
    pub fn choice_name(&self, choice: &Choice) -> String {
        match choice {
            Choice::Builtin(instrument) => Self::instrument_name(*instrument).into(),
            Choice::Custom(id) => self.custom_name(id),
        }
    }
    /// A custom definition's display name (its definition's), or its id.
    fn custom_name(&self, id: &str) -> String {
        self.custom
            .set
            .read(|set| set.custom(id).map(|c| c.compiled().metadata().name.clone()))
            .unwrap_or_else(|| id.to_owned())
    }
    /// The selection core's catalog questions about a custom id.
    fn custom_catalog_reply(&self, effect: &selection::Effect) -> Option<selection::Reply> {
        use selection::{Effect as E, Reply as R};
        let custom = |id: &str| matches!(Choice::from_id(id), Some(Choice::Custom(_)));
        match effect {
            E::Has(id) if custom(id) => Some(R::Bool(true)),
            E::ResolveName(id) if custom(id) => Some(R::Text(self.custom_name(id))),
            // Library recordings are resident once installed; nothing to prepare.
            E::ResolveSamples(id) if custom(id) => Some(R::Bool(false)),
            _ => None,
        }
    }
    fn default_sound_for(&self, instrument: Instrument) -> SoundSettings {
        let mut sound = self.sound;
        if let Some(defaults) = Self::instrument_record(instrument).sound_defaults {
            sound.attack = defaults.attack_ms / 1000.0;
            sound.release = defaults.release_ms / 1000.0;
            sound.brightness = defaults.brightness / 8500.0;
            sound.reverb = defaults.reverb;
        }
        sound
    }
    pub(super) fn sound_for(&self, instrument: Instrument) -> SoundSettings {
        let mut sound =
            if self.instruments.choice == Choice::Builtin(instrument) {
                self.sound
            } else {
                self.instruments.sounds[instrument.code() as usize]
                    .unwrap_or_else(|| self.default_sound_for(instrument))
            };
        // Level is the global monitor volume, shared across sounds;
        // the website's four-key per-instrument stash does not include it.
        sound.volume = self.sound.volume;
        sound
    }
    pub(super) fn instrument_for(&mut self, owner: bus::Owner) -> Result<Choice> {
        if owner == bus::Owner::Loop(None) && self.recall.preview.is_some() {
            if let Some(r) = &self.recall.review { return Ok(r.choice.clone()); }
        }
        if let bus::Owner::Loop(Some(track)) = owner {
            let result = self.instrument_command(selection::Command::Track(FieldValue::Number(
                f64::from(track),
            )))?;
            if let selection::Outcome::Text(id) = result {
                // An id the native renderer cannot play (a song from a newer
                // app) plays the fallback rather than failing the session.
                return Ok(Choice::from_id(&id).unwrap_or(Choice::Builtin(FALLBACK)));
            }
            return Err("Shared instrument selection returned no track sound.".into());
        }
        Ok(self.selected_choice())
    }
    pub(super) fn flush_instrument_follow(&mut self) -> Result<()> {
        if self.instruments.follow_queued && !self.stopped() {
            self.instruments.follow_queued = false;
            self.instrument_command(selection::Command::FollowNow)?;
            self.recall_empty_position(self.armed_track())?;
        }
        Ok(())
    }
    pub(super) fn instrument_command(
        &mut self,
        mut command: selection::Command,
    ) -> Result<selection::Outcome> {
        let before = (
            self.instruments.choice.clone(),
            self.instruments.builtin,
            self.sound,
            self.instruments.sounds,
        );
        loop {
            let core = self.instruments.core.clone();
            let mut operation = core.start(command);
            let mut reply = None;
            let mut incoming = None;
            let result = loop {
                match operation.advance(reply.take()) {
                    selection::Advance::Effect(effect) => {
                        reply = Some(if let Some(reply) = self.custom_catalog_reply(&effect) {
                            reply
                        } else if let Some(reply) = core.catalog_reply(&effect) {
                            reply
                        } else {
                            self.instrument_effect(effect, &mut incoming)?
                        });
                    }
                    selection::Advance::Complete(value) => break value,
                    selection::Advance::Failed(error) => {
                        return Err(format!("Native instrument selection: {error:?}"))
                    }
                    selection::Advance::Waiting => {
                        return Err(
                            "Native instrument selection awaited an unavailable host effect."
                                .into(),
                        )
                    }
                }
            };
            if let selection::Outcome::Select(id) = result {
                // Before the suite takes over (a restored song loading at
                // session start), its armed track can pull the selection
                // from the restored built-in onto the suite instrument it
                // opens on: that is the takeover's own move.
                if !self.instruments.suite_adopted {
                    let saved = self.instruments.saved_selection;
                    if let Some(opening) = self.open_on_suite(&id, saved)? {
                        let outcome = self.instrument_command(selection::Command::Select(id))?;
                        self.opened_on_suite(Some(opening))?;
                        return Ok(outcome);
                    }
                }
                command = selection::Command::Select(id);
            } else {
                if before
                    != (
                        self.instruments.choice.clone(),
                        self.instruments.builtin,
                        self.sound,
                        self.instruments.sounds,
                    )
                {
                    self.settings_changed()?;
                }
                let bank_custom = self
                    .instruments
                    .custom()
                    .is_some_and(|id| self.custom_plays_bank(id));
                if bank_custom
                    || matches!(
                        self.instruments.choice,
                        Choice::Builtin(Instrument::Piano | Instrument::Felt)
                    )
                {
                    self.warm_piano()?;
                }
                return Ok(result);
            }
        }
    }
    fn instrument_effect(
        &mut self,
        effect: selection::Effect,
        incoming: &mut Option<SoundSettings>,
    ) -> Result<selection::Reply> {
        use selection::{Effect as E, Reply as R, SoundKey as K};
        match effect {
            E::CaptureLoop(_) => return Ok(R::Bool(self.looping.is_some() && !self.stopped())),
            E::Armed(_) => {
                let looper::Response::Number(track) =
                    self.run_loop(looper::Command::Query(looper::Query::Armed))?
                else {
                    return Err("Looper did not return its armed track.".into());
                };
                return Ok(R::Value(FieldValue::Number(track)));
            }
            E::Track { track, .. } => {
                let looper::Response::Instrument(id) = self.run_loop(looper::Command::Query(
                    looper::Query::Instrument(number(track)?),
                ))?
                else {
                    return Err("Looper did not return its track instrument.".into());
                };
                return Ok(R::OptionalText(
                    id.map(|id| {
                        String::from_utf16(&id.0)
                            .map_err(|_| "Invalid native instrument identifier.".to_owned())
                    })
                    .transpose()?,
                ));
            }
            E::SetTrack { track, id, .. } => {
                choice(&id)?;
                self.loop_command(looper::Command::SetInstrument(
                    number(track)?,
                    Some(looper::InstrumentId(id.encode_utf16().collect())),
                ))?;
            }
            E::CurrentSelected | E::Selected => {
                return Ok(R::Text(self.selected_choice().id().into()))
            }
            E::ReleasePlayer => self.release_player()?,
            E::ReadSound(key) => return Ok(R::Value(field(self.sound, key))),
            E::Stash(values) => {
                let mut sound = self.sound;
                sound.attack = number(values[0].clone())? / 1000.0;
                sound.release = number(values[1].clone())? / 1000.0;
                sound.brightness = number(values[2].clone())? / 8500.0;
                sound.reverb = number(values[3].clone())?;
                self.instruments.stash(self.instruments.choice.clone(), sound);
            }
            E::StoredSound(id) => {
                *incoming = match choice(&id)? {
                    Choice::Builtin(kind) => self.instruments.sounds[kind.code() as usize],
                    Choice::Custom(id) => self.instruments.custom_sounds.get(&id).copied(),
                };
                return Ok(R::Bool(incoming.is_some()));
            }
            E::DefaultSound(id) => {
                *incoming = Some(match choice(&id)? {
                    Choice::Builtin(kind) => self.default_sound_for(kind),
                    Choice::Custom(id) => self.default_custom_sound(&id),
                });
            }
            E::ReadIncoming(key) => {
                return Ok(R::Value(field(
                    incoming.ok_or("Native selection has no incoming sound.")?,
                    key,
                )))
            }
            E::WriteSound { key, value } => {
                let value = number(value)?;
                let mut sound = self.sound;
                match key {
                    K::AttackMs => sound.attack = value / 1000.0,
                    K::ReleaseMs => sound.release = value / 1000.0,
                    K::Brightness => sound.brightness = value / 8500.0,
                    K::Reverb => sound.reverb = value,
                }
                if self.sound.reverb != sound.reverb {
                    self.send_mixer(crate::render::MixerControl::Sound {
                        volume: sound.volume,
                        reverb: sound.reverb,
                    })?;
                }
                // Another instrument's Reverb about to be heard: the
                // tracks keep what they have.
                if sound.reverb != self.sound.reverb {
                    self.settle_rooms();
                }
                self.sound = sound;
            }
            E::EngineSelect(id) => {
                if let Choice::Builtin(kind) = choice(&id)? {
                    self.send_mixer(crate::render::MixerControl::Warm(kind))?
                }
            }
            E::SelectSetting(id) => self.instruments.choose(choice(&id)?),
            E::QueueFollow => self.instruments.follow_queued = true,
            E::Range => {
                return Ok(R::Range([
                    FieldValue::Number(0.0),
                    FieldValue::Number(127.0),
                ]))
            }
            E::Root => return Ok(R::Value(FieldValue::Number(0.0))),
            E::BeginPrepare | E::Prepare { .. } => return Ok(R::Bool(true)), // These supported voices have no samples or preparation I/O.
            E::Save => {
                let id = self.selected_choice().id().to_owned();
                self.event(json!({"kind":"instrument-settings-changed","instrument":id,"settingsPersistent":false}))
            }
            E::ApplyMinimums => {
                if let Choice::Builtin(kind) = self.instruments.choice {
                    let min = Self::instrument_record(kind).min_attack_ms / 1000.0;
                    if self.sound.attack < min {
                        self.sound.attack = min;
                    }
                }
            }
            E::CaptureSettings
            | E::EnsureSounds
            | E::CaptureStash
            | E::Sound(_)
            | E::Refresh
            | E::EnsureAudio
            | E::Status(_) => {}
            _ => return Err("Unsupported native instrument-selection effect.".into()),
        }
        Ok(R::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};
    fn fixture() -> (Renderer, Host) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        (renderer, Host::interactive(port, 48000, None).unwrap())
    }
    #[test]
    fn ice_routes_nine_sources_through_shared_bend_and_terminal_cleanup() {
        let (mut renderer, mut host) = fixture();
        let defaults = host.sound_for(Instrument::Ice);
        assert_eq!(defaults.release, catalog::SOFT.release_ms / 1000.0);
        assert_eq!(defaults.brightness, catalog::SOFT.brightness / 8500.0);
        host.select_instrument(Instrument::Ice).unwrap();
        assert_eq!(host.snapshot().sound.brightness, defaults.brightness);
        host.set_sound(SoundSettings {
            release: 1.3,
            brightness: 0.4,
            ..defaults
        })
        .unwrap();
        host.select_instrument(Instrument::Vibraphone).unwrap();
        host.select_instrument(Instrument::Ice).unwrap();
        assert_eq!(host.snapshot().sound.release, 1.3);
        assert_eq!(host.snapshot().sound.brightness, 0.4);
        host.set_track_instrument(1, Instrument::Ice).unwrap();
        let id = host
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Loop(Some(1)))
            .unwrap();
        host.voice_command(id, voice::Command::PitchBend(1.5))
            .unwrap();
        let mut output = [0.0; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        let detunes = host
            .commands
            .iter()
            .filter(|row| row["intent"]["kind"] == "detune")
            .map(|row| {
                (
                    row["intent"]["mode"].as_u64().unwrap(),
                    row["intent"]["cents"].as_f64().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(detunes.len(), 9);
        assert_eq!(
            detunes.iter().map(|v| v.0).collect::<Vec<_>>(),
            (0..9).collect::<Vec<_>>()
        );
        assert_eq!(detunes[0].1, detunes[1].1);
        assert_eq!(detunes[4].1, detunes[5].1);
        assert_eq!(detunes[8].1, 150.0);
        host.stop("ice-close-held").unwrap();
        for _ in 0..(crate::render::DRAIN_SECONDS * 48000.0 / BLOCK as f64).ceil() as usize {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
        }
        assert!(host.drained());
        assert_eq!(
            host.voices.counts().logical_ended,
            host.voices.counts().render_retired
        );
        assert_eq!(host.voices.active_leases(), 0);
    }
    #[test]
    fn waves_stashes_its_attack_and_bends_each_original_detuned_source() {
        let (mut renderer, mut host) = fixture();
        host.select_instrument(Instrument::Waves).unwrap();
        assert_eq!(host.snapshot().sound.attack, 0.12);
        let sound = SoundSettings {
            attack: 0.5,
            release: 1.0,
            ..SoundSettings::default()
        };
        host.set_sound(sound).unwrap();
        host.select_instrument(Instrument::Wurlitzer).unwrap();
        host.set_sound(SoundSettings {
            attack: 0.02,
            ..sound
        })
        .unwrap();
        host.select_instrument(Instrument::Waves).unwrap();
        assert_eq!(host.snapshot().sound.attack, 0.5);
        host.set_track_instrument(1, Instrument::Waves).unwrap();
        let id = host
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Loop(Some(1)))
            .unwrap();
        host.voice_command(id, voice::Command::PitchBend(1.5))
            .unwrap();
        let mut output = [0.0; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        let start = host
            .commands
            .iter()
            .find(|row| row["intent"]["kind"] == "start")
            .unwrap();
        assert_eq!(start["intent"]["instrument"], "waves");
        assert_eq!(start["intent"]["attack"], 0.5);
        let detunes = host
            .commands
            .iter()
            .filter(|row| row["intent"]["kind"] == "detune")
            .map(|row| {
                (
                    row["intent"]["mode"].as_u64().unwrap(),
                    row["intent"]["cents"].as_f64().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(detunes, [(0, 145.0), (1, 155.0), (2, 150.0), (3, 150.0)]);
        host.stop("test-close").unwrap();
        for _ in 0..(crate::render::DRAIN_SECONDS * 48000.0 / BLOCK as f64).ceil() as usize {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
        }
        assert!(host.drained());
        assert_eq!(
            host.voices.counts().logical_ended,
            host.voices.counts().render_retired
        );
    }
    #[test]
    fn selecting_a_sound_preserves_the_other_track_and_arm_follows_its_assignment() {
        let (_renderer, mut host) = fixture();
        host.player_on_normalized(60, 0.7).unwrap();
        host.select_instrument(Instrument::Wurlitzer).unwrap();
        let snapshot = host.snapshot();
        assert_eq!(snapshot.held, 0);
        assert_eq!(snapshot.instrument, Instrument::Wurlitzer);
        assert_eq!(
            &snapshot.looper.unwrap().instruments[..2],
            &[Some(Instrument::Wurlitzer), Some(Instrument::Glass)]
        );
        host.loop_command(looper::Command::Arm(1.0)).unwrap();
        // The next admitted player note observes the deferred shared follow.
        host.player_on_normalized(62, 0.7).unwrap();
        assert_eq!(host.snapshot().instrument, Instrument::Glass);
        assert_eq!(
            &host.snapshot().looper.unwrap().instruments[..2],
            &[Some(Instrument::Wurlitzer), Some(Instrument::Glass)]
        );
        host.stop("test-close").unwrap();
        assert!(matches!(
            host.instruments
                .core
                .start(selection::Command::FollowNow)
                .advance(None),
            selection::Advance::Failed(selection::Failure::Disposed)
        ));
    }
    /// After arming another track the published selection must not lag a
    /// pump. The session settles the follow before it
    /// publishes, so the snapshot names what the player will hear.
    #[test]
    fn a_settled_selection_publishes_the_armed_tracks_instrument_at_once() {
        let (_renderer, mut host) = fixture();
        host.select_instrument(Instrument::Wurlitzer).unwrap();
        host.loop_command(looper::Command::Arm(1.0)).unwrap();
        assert!(host.instruments.follow_queued, "the follow is due");
        host.settle_selection().unwrap();
        assert_eq!(host.snapshot().choice, Choice::Builtin(Instrument::Glass));
        assert_eq!(host.snapshot().instrument, Instrument::Glass);
        assert!(!host.instruments.follow_queued);
        // A custom choice keeps the saved built-in beside it.
        host.instruments.choose(Choice::Custom("my-ep".into()));
        assert_eq!(host.instruments.builtin(), Instrument::Glass);
        host.instruments.set_builtin(Instrument::Rhodes);
        assert_eq!(host.selected_choice(), Choice::Custom("my-ep".into()));
        host.instruments.choose(Choice::Builtin(Instrument::Vibraphone));
        assert_eq!(host.instruments.builtin(), Instrument::Vibraphone);
        host.stop("test-close").unwrap();
    }
    #[test]
    fn per_instrument_settings_survive_selection_and_route_to_their_loop_track() {
        let (mut renderer, mut host) = fixture();
        host.set_sound(SoundSettings {
            attack: 0.016,
            release: 1.25,
            brightness: 0.4,
            volume: 0.6,
            reverb: 0.35,
        })
        .unwrap();
        host.select_instrument(Instrument::Vibraphone).unwrap();
        host.set_sound(SoundSettings {
            attack: 0.016,
            release: 0.25,
            brightness: 1.5,
            volume: 0.3,
            reverb: 0.35,
        })
        .unwrap();
        host.select_instrument(Instrument::Glass).unwrap();
        assert_eq!(
            host.snapshot().sound,
            SoundSettings {
                attack: 0.016,
                release: 1.25,
                brightness: 0.4,
                volume: 0.3,
                reverb: 0.35
            }
        );
        host.set_track_instrument(1, Instrument::Vibraphone)
            .unwrap();
        assert_eq!(host.snapshot().instrument, Instrument::Glass);
        let id = host
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Loop(Some(1)))
            .unwrap();
        host.voice_command(id, voice::Command::Release { at: Some(0.1) })
            .unwrap();
        let mut output = [0.0; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        let start = host
            .commands
            .iter()
            .find(|row| {
                row["intent"]["kind"] == "start" && row["intent"]["instrument"] == "vibraphone"
            })
            .unwrap();
        assert_eq!(start["intent"]["release"], 0.25);
        assert_eq!(start["intent"]["brightness"], 1.5);
        assert_eq!(start["intent"]["volume"], 1.0);
        let ending = host
            .commands
            .iter()
            .find(|row| row["intent"]["kind"] == "envelope")
            .unwrap();
        assert!((ending["intent"]["duration"].as_f64().unwrap() - 0.14).abs() < 1e-12);
    }
    #[test]
    fn natural_struck_completion_cleans_once_and_keeps_the_held_key_intent() {
        for instrument in [Instrument::Wurlitzer, Instrument::Vibraphone] {
            let (mut renderer, mut host) = fixture();
            host.select_instrument(instrument).unwrap();
            host.player_on_normalized(60, 0.7).unwrap();
            let original = host
                .voices
                .get(host.voices.ids().next().unwrap())
                .unwrap()
                .token();
            let mut output = [0.0; BLOCK * 2];
            for _ in 0..1710 {
                renderer.output(&mut output, 2, false);
                host.pump(host.now()).unwrap();
            }
            assert!(host.voices.is_empty());
            assert_eq!(host.voices.active_leases(), 0);
            assert_eq!(host.snapshot().held, 1);
            assert_eq!(
                host.events
                    .iter()
                    .filter(|e| e["kind"] == "source-ended")
                    .count(),
                1
            );
            assert_eq!(
                (
                    host.voices.counts().logical_ended,
                    host.voices.counts().render_retired
                ),
                (1, 1)
            );
            host.player_off(60).unwrap();
            host.player_on_normalized(62, 0.7).unwrap();
            let replacement = host
                .voices
                .get(host.voices.ids().next().unwrap())
                .unwrap()
                .token();
            assert_eq!(replacement.slot, original.slot);
            assert_ne!(replacement.generation, original.generation);
            host.stop("test-close").unwrap();
            for _ in 0..(crate::render::DRAIN_SECONDS * 48000.0 / BLOCK as f64).ceil() as usize {
                renderer.output(&mut output, 2, false);
                host.pump(host.now()).unwrap();
            }
            assert!(host.drained());
            assert_eq!(
                host.voices.counts().logical_ended,
                host.voices.counts().render_retired
            );
        }
    }
    #[test]
    fn unsupported_saved_instruments_are_rejected_before_replacing_the_document() {
        let (_renderer, mut host) = fixture();
        let data = json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0,"duration":1}]}],"instruments":["Unknown sound",null]});
        let document = note_core::loop_format::sanitize(&data, 2).unwrap().into();
        let answer = host.loop_command(looper::Command::Load(document, String::new()));
        assert!(matches!(answer, Ok(looper::Response::Bool(false))));
        assert_eq!(
            host.snapshot().looper.unwrap().state.state,
            looper::Mode::Empty
        );
        assert_eq!(host.voices.active_leases(), 0);
    }
}
