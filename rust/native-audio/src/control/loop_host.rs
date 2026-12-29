//! Platform effects for the existing shared beat looper. No second scheduler or
//! note catalog: the shared Looper owns the document; Host owns bus/device effects.
use super::*;
use note_core::looper::{self, Advance, Command, Effect, Reply, Response};
pub use note_core::song_control::EditRefusal;
use note_core::song_control::{self, NotePlan};
use std::sync::Arc;

/// A track's instrument: a built-in the native renderer plays, or a custom
/// (library) id. A song keeps a library id even while that instrument is
/// missing; its track plays the fallback and is reported until it returns.
fn validate_loop_instrument(id: &looper::InstrumentId) -> Result<Choice> {
    let id = String::from_utf16(&id.0)
        .map_err(|_| "Invalid native instrument identifier.".to_owned())?;
    Choice::from_id(&id)
        .ok_or_else(|| format!("Instrument {id} is not yet available in the native renderer."))
}

#[derive(Clone, Debug)]
pub struct LoopSnapshot {
    pub state: looper::Publication,
    pub position: f64,
    /// The renderer seconds `position` is for and its beats a second
    /// ([`looper::Looper::motion`]); both 0 while it rests.
    pub at: f64,
    pub rate: f64,
    pub tempo: f64,
    pub notes: Arc<[looper::DrawnNote]>,
    pub pass: Arc<[looper::DrawnNote]>,
    pub regions: Arc<[looper::Region]>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub revision: u64,
    pub document: Arc<Option<looper::Document>>,
    /// The built-in each track sounds through (a custom track's is
    /// [`super::FALLBACK`]; see `instrument_ids`).
    pub instruments: Arc<[Option<Instrument>]>,
    /// Each track's instrument id as the song stores it (built-in or custom).
    pub instrument_ids: Arc<[Option<String>]>,
    /// Query the model even when an empty track has no serializable document.
    pub quantize: [f64; note_core::config::TRACK_COUNT],
    pub quantize_strength: [f64; note_core::config::TRACK_COUNT],
    pub takes: Arc<[Vec<looper::TakeGroup>]>,
    /// The newest page transport request handled or refused.
    pub answered: u32,
}
pub(super) struct LoopHost {
    core: looper::Looper,
    pub(super) publication: Option<looper::Publication>,
    notes: Arc<[looper::DrawnNote]>,
    pass: Arc<[looper::DrawnNote]>,
    regions: Arc<[looper::Region]>,
    takes: Arc<[Vec<looper::TakeGroup>]>,
    regions_revision: Option<u64>,
    /// The newest page transport request handled or refused (its ticket).
    answered: u32,
    dirty: bool,
    pub(super) disposed: bool,
    pub(super) tempo: f64,
    revision: u64,
    document: Arc<Option<looper::Document>>,
    /// The song's sound fields as the looper keeps them, read with the
    /// document but also when there is none (an empty or just-cleared song):
    /// the sound host follows these, never a previous song's.
    pub(super) sound: Option<note_core::loop_format::SongSound>,
    instruments: Arc<[Option<Instrument>]>,
    instrument_ids: Arc<[Option<String>]>,
    instruments_dirty: bool,
    /// The looper's track place identities as last followed
    /// ([`Host::follow_track_moves`]), and the settings of places whose
    /// track left (an undo may bring it back), newest last: the shared rule
    /// (`song_control::TrackPlaces`).
    places: song_control::TrackPlaces<PlaceSettings>,
    pub(super) snapshot: Option<LoopSnapshot>,
    /// The output stream's timing (`audio_input::AnchorCell`, read only):
    /// where a played note's moment is found on the renderer clock.
    clock: Option<Arc<crate::audio_input::AnchorCell>>,
    /// When the input being handled now was played (`audio_input::mono_ns`),
    /// while [`Host::struck`] runs it.
    strike: Option<u64>,
}
/// The notice for a tempo change that some of the song's audio cannot
/// follow: too far from its own, or its own is not known.
pub const TEMPO_NOTICE: &str =
    "Recorded audio keeps its own tempo, so it won't follow this change.";
/// What the host keeps per track place, not in the song: the mixer strip
/// (app-wide per place) and the input's settings. They go where the place's
/// track goes ([`Host::follow_track_moves`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PlaceSettings {
    strip: note_core::mixer::Strip,
    input: Option<super::audio_tracks::TrackAudio>,
}
impl Default for PlaceSettings {
    fn default() -> Self {
        Self {
            strip: note_core::mixer::Strip::defaults(false),
            input: Some(Default::default()),
        }
    }
}
/// The instrument a new song or added track starts on (Studio Piano),
/// when the suite is installed; without it (tools, tests) the track names
/// none and plays the selection, as before.
pub const NEW_TRACK_INSTRUMENT: &str = "note-overtone";
/// The renderer-clock seconds of the music a player was hearing at
/// `mono_ns` (`audio_input::mono_ns`), through the output anchor and the
/// monitor latency (seam B, live): [`song_control::heard_at`].
pub fn heard_at(
    anchor: crate::audio_input::OutputAnchor,
    mono_ns: u64,
    monitor_latency: u64,
) -> Option<f64> {
    let clock = song_control::OutputClock {
        frame: anchor.frame,
        playback_ns: anchor.playback_ns,
        callback_ns: anchor.callback_ns,
        mono_ns: anchor.mono_ns,
        rate: anchor.rate,
    };
    song_control::heard_at(clock, mono_ns, monitor_latency)
}
impl LoopHost {
    /// The shared looper, including the live strip gates and transport clock.
    pub(super) fn core(&self) -> &looper::Looper {
        &self.core
    }
    /// The current song document, if any.
    pub(super) fn document(&self) -> Option<looper::Document> {
        self.document.as_ref().clone()
    }
    pub(super) fn new() -> Self {
        Self {
            // The app's looper, with audio tracks.
            core: looper::Looper::new(song_control::looper_config(true)).with_live_mixer(),
            publication: None,
            notes: Arc::from([]),
            pass: Arc::from([]),
            regions: Arc::from([]),
            takes: (0..crate::render::TRACKS)
                .map(|_| vec![])
                .collect::<Vec<_>>()
                .into(),
            regions_revision: None,
            answered: 0,
            dirty: true,
            disposed: false,
            tempo: 100.0,
            revision: 0,
            document: Arc::new(None),
            sound: None,
            instruments: vec![None; crate::render::TRACKS as usize].into(),
            instrument_ids: vec![None; crate::render::TRACKS as usize].into(),
            instruments_dirty: true,
            places: Default::default(),
            snapshot: None,
            clock: None,
            strike: None,
        }
    }
}
impl LoopHost {
    /// The output stream's timing cell, for a reader on another thread.
    pub(super) fn anchor_cell(&self) -> Option<Arc<crate::audio_input::AnchorCell>> {
        self.clock.clone()
    }
}
impl LoopSnapshot {
    pub fn drawn_notes(&self) -> impl Iterator<Item = &looper::DrawnNote> {
        self.notes
            .iter()
            .chain(self.pass.iter())
            .filter(|n| n.active != Some(false))
    }
}
#[derive(Clone, Debug)]
pub struct NoteActionResult {
    pub revision: u64,
    pub accepted: bool,
    /// Why it was not accepted (None when it was).
    pub refusal: Option<EditRefusal>,
    /// None keeps selection; Some replaces it only after this revision is visible.
    pub selection: Option<Vec<f64>>,
    /// An acknowledged destination part, or an explicit cleared region.
    pub region: Option<Option<usize>>,
    pub clipboard: Option<looper::Clip>,
}
#[derive(Clone, Copy, Debug)]
pub struct LoopLoadGuard {
    pub revision: u64,
    pub settings_revision: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct LoopLoadReceipt {
    pub revision: u64,
    pub settings_revision: u64,
    pub tempo: f64,
}
impl Host {
    /// Pure preparation plan, on any ordinary thread (the caller validates
    /// the stored schema before entering the music FIFO). An old song opens
    /// on the suite when `set` has it installed, as the host's Load does
    /// ([`player_controls::migrate_document`]), so `document` migrates
    /// first; then come the bank recordings its instruments need: the Grand
    /// piano's and the Felt's, and those of a bundled definition over the
    /// bank (the suite Piano), each note at its track's player controls. A
    /// track that names no instrument plays `fallback` (the selection).
    pub fn loop_load_sample_keys(
        document: &mut looper::Document,
        fallback: &Choice,
        rate: u32,
        set: &Instruments,
    ) -> Result<Vec<PianoKey>> {
        Self::validate_loop_document(document)?;
        player_controls::migrate_document(document, |id| set.has(id));
        let rate = f64::from(rate);
        let mut keys = Vec::new();
        let mut add = |plan: note_dsp::piano::Plan| {
            for layer in &plan.layers[..plan.required] {
                let key = PianoKey {
                    root: plan.root,
                    layer: layer.velocity,
                };
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        };
        // Each bank definition the song plays, compiled once (None: the id
        // does not play the bank, or is not installed and plays the
        // fallback built-in, which prepares nothing).
        let mut bank: Vec<(String, Option<note_instrument::CompiledInstrument>)> = Vec::new();
        for layer in &document.layers {
            let track = layer.track as usize;
            let choice = document
                .instruments
                .get(track)
                .and_then(Option::as_ref)
                .map(validate_loop_instrument)
                .transpose()?
                .unwrap_or_else(|| fallback.clone());
            let params = |note: &note_core::loop_format::LoopNote| GlassParams {
                midi: note.midi,
                velocity: pitch::note_velocity(7, note.velocity),
                ..GlassParams::default()
            };
            match &choice {
                Choice::Builtin(instrument @ (Instrument::Piano | Instrument::Felt)) => {
                    for note in &layer.notes {
                        add(note_audio_render::instruments()?
                            .sample_plan(*instrument, rate, params(note))
                            .map_err(|error| error.to_string())?);
                    }
                }
                Choice::Custom(id) => {
                    let at = match bank.iter().position(|(known, _)| known == id) {
                        Some(at) => at,
                        None => {
                            let compiled = set.read(|set| {
                                custom_host::plays_bank(set, id)
                                    .then(|| set.custom(id).map(|c| c.compiled().clone()))
                                    .flatten()
                            });
                            bank.push((id.clone(), compiled));
                            bank.len() - 1
                        }
                    };
                    let Some(compiled) = &bank[at].1 else {
                        continue;
                    };
                    // As the host plays it: the definition's defaults under
                    // the track's own controls when they were set on it.
                    let mut controls = compiled.default_controls();
                    if let Some(own) = document
                        .sound
                        .as_ref()
                        .and_then(|sound| sound.tracks.get(track))
                        .and_then(|sound| sound.controls.as_ref())
                        .filter(|own| own.instrument == *id)
                    {
                        for (name, value) in &own.values {
                            let _ = compiled.set_macro(&mut controls, name, *value);
                        }
                    }
                    for note in &layer.notes {
                        // A key no zone covers is refused when it plays.
                        if let Ok(profile) =
                            compiled.sampled_profile(rate, &params(note), &controls)
                        {
                            add(profile.plan);
                        }
                    }
                }
                Choice::Builtin(_) => {}
            }
        }
        if keys.len() > note_dsp::piano::MAX_RESIDENT_SAMPLES {
            return Err(
                "This arrangement needs more samples than one prepared load can retain.".into(),
            );
        }
        Ok(keys)
    }
    pub fn check_loop_load(&self, guard: LoopLoadGuard) -> Result<()> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        let current = self
            .looping
            .as_ref()
            .filter(|state| !state.disposed)
            .and_then(|state| state.snapshot.as_ref())
            .ok_or("No native arrangement is available.")?;
        if current.revision != guard.revision || self.settings_revision != guard.settings_revision
            || self.sound_change_pending()
        {
            return Err(
                "The music changed while this arrangement was preparing. Open it again.".into(),
            );
        }
        if current.state.waiting
            || current.state.count_in
            || !matches!(
                current.state.state,
                looper::Mode::Empty | looper::Mode::Paused | looper::Mode::Playing
            )
        {
            return Err("Finish recording before opening another arrangement.".into());
        }
        Ok(())
    }
    /// The only musical commitment after resource preparation. Expected refusal
    /// happens before Load releases the outgoing loop; tempo changes only after
    /// the shared owner has accepted the complete replacement document.
    pub fn replace_loop_document(
        &mut self,
        document: looper::Document,
        tempo: f64,
        guard: LoopLoadGuard,
    ) -> Result<LoopLoadReceipt> {
        Self::validate_loop_document(&document)?;
        if !tempo.is_finite() || !(transport::TEMPO_MIN..=transport::TEMPO_MAX).contains(&tempo) {
            return Err("Invalid arrangement tempo.".into());
        }
        self.check_loop_load(guard)?;
        if !matches!(
            self.loop_command(Command::Load(document, String::new()))?,
            Response::Bool(true)
        ) {
            return Err("This arrangement is invalid or unsupported.".into());
        }
        self.set_loop_tempo(tempo)?;
        self.flush_instrument_follow()?;
        // The song's instruments load with it (residency.rs).
        self.sync_residency()?;
        let revision = self
            .looping
            .as_ref()
            .and_then(|state| state.snapshot.as_ref())
            .ok_or("No loaded arrangement receipt.")?
            .revision;
        Ok(LoopLoadReceipt {
            revision,
            settings_revision: self.settings_revision,
            tempo,
        })
    }
    /// Empty the looper for an empty song, under the same guard as
    /// [`Self::replace_loop_document`]: the receipt says the looper took it.
    /// The tempo stays as it is (an empty song has none of its own).
    pub fn clear_loop_document(&mut self, guard: LoopLoadGuard) -> Result<LoopLoadReceipt> {
        self.check_loop_load(guard)?;
        self.loop_command(Command::NewSong)?;
        // The first track of a new song starts at its instrument's own
        // defaults (Clear all, an edit of the song, leaves it its sound).
        if self.installed(NEW_TRACK_INSTRUMENT) {
            self.loop_command(Command::SetSound(None))?;
            self.loop_command(Command::SetInstrument(
                0.0,
                Some(looper::InstrumentId::from(NEW_TRACK_INSTRUMENT)),
            ))?;
        }
        self.flush_instrument_follow()?;
        let looping = self.looping.as_ref().ok_or("No native looper.")?;
        let revision = looping
            .snapshot
            .as_ref()
            .ok_or("No loaded arrangement receipt.")?
            .revision;
        Ok(LoopLoadReceipt {
            revision,
            settings_revision: self.settings_revision,
            tempo: looping.tempo,
        })
    }
    /// Pure compatibility preflight, also used by ordinary file workers before
    /// a saved document can be ignored, restored or replaced by autosave.
    pub fn validate_loop_document(document: &looper::Document) -> Result<()> {
        for id in document.instruments.iter().flatten() {
            validate_loop_instrument(id)?;
        }
        Ok(())
    }
    pub fn apply_note_action(
        &mut self,
        revision: u64,
        action: note_core::timeline_notes::NoteAction,
    ) -> Result<NoteActionResult> {
        let current = self
            .looping
            .as_ref()
            .filter(|s| !s.disposed)
            .and_then(|s| s.snapshot.as_ref())
            .ok_or("No native looper.")?;
        // Admission and the commands are the shared rules (song_control);
        // the host runs them, publishes and logs.
        let refusal = song_control::admit_note_action(
            current.state.state,
            current.revision,
            revision,
            &action,
        );
        let accepted = refusal.is_none();
        let mut result = NoteActionResult {
            revision: current.revision,
            accepted,
            refusal,
            selection: None,
            region: None,
            clipboard: None,
        };
        let observed_revision = result.revision;
        if !accepted {
            self.events.push(json!({"kind":"loop-note-command","revision":revision,"currentRevision":observed_revision,"notes":action.count(),"accepted":false}));
            return Ok(result);
        }
        let outcome = match song_control::note_plan(&action) {
            NotePlan::One(command) => {
                let response = self.run_loop(command)?;
                song_control::note_outcome(&action, response)
            }
            NotePlan::Place(commands) => {
                self.run_loop(Command::BatchBegin)?;
                let placed = (|| -> Result<Vec<f64>> {
                    let mut ids = Vec::new();
                    for command in commands {
                        let adds = matches!(command, Command::AddNote(..));
                        let response = self.run_loop(command)?;
                        if adds {
                            let Response::OptionalNumber(Some(id)) = response else {
                                return Err("Looper did not accept the pasted note.".into());
                            };
                            ids.push(id);
                        }
                    }
                    Ok(ids)
                })();
                let end = self.run_loop(Command::BatchEnd);
                let refresh = self.refresh_loop();
                let ids = placed?;
                end?;
                refresh?;
                song_control::placed(ids)
            }
        };
        result.accepted = outcome.accepted;
        result.selection = outcome.selection;
        result.region = outcome.region;
        result.clipboard = outcome.clipboard;
        if !result.accepted {
            result.refusal = Some(EditRefusal::Engine);
        }
        self.refresh_loop()?;
        result.revision = self
            .looping
            .as_ref()
            .and_then(|s| s.snapshot.as_ref())
            .ok_or("No native loop snapshot.")?
            .revision;
        self.events.push(json!({"kind":"loop-note-command","revision":revision,"currentRevision":observed_revision,"notes":action.count(),"accepted":result.accepted}));
        Ok(result)
    }

    /// Admit a completed GUI gesture only against the document it previewed.
    /// The control thread owns this check and the complete batch mutation.
    pub fn edit_loop(&mut self, commit: note_core::timeline_notes::Commit) -> Result<bool> {
        let current = self
            .looping
            .as_ref()
            .filter(|s| !s.disposed)
            .and_then(|s| s.snapshot.as_ref())
            .filter(|s| song_control::gestures_open(s.state.state))
            .map(|s| s.revision);
        let accepted = song_control::admit_commit(current, &commit);
        self.events.push(json!({"kind":"loop-edit","revision":commit.revision,"currentRevision":current,"notes":commit.edits.len(),"accepted":accepted}));
        if accepted {
            self.loop_command(Command::EditNotes(commit.edits))?;
        }
        Ok(accepted)
    }
    pub(crate) fn loop_report(&self) -> Value {
        let Some(host) = &self.looping else {
            return Value::Null;
        };
        match &host.snapshot {
            Some(s) => {
                json!({"disposed":host.disposed,"state":s.state,"position":s.position,"tempo":s.tempo,"notes":&*s.notes,"regions":&*s.regions,"quantize":s.quantize,"quantizeStrength":s.quantize_strength,"canUndo":s.can_undo,"canRedo":s.can_redo})
            }
            None => json!({"disposed":host.disposed}),
        }
    }
    /// Offline renders never switch Solo mid-song. Schedule only the
    /// sources requested by the export, including for isolated stems.
    pub(crate) fn static_mix_before_load(&mut self) {
        let state = self.looping.as_mut().expect("interactive bounce host");
        debug_assert!(state.document.is_none());
        state.core = looper::Looper::new(song_control::looper_config(true));
    }

    /// Run `command`. One the engine declines is said as a notice and
    /// answers "no"; an error is a fault, which ends the session.
    pub fn loop_command(&mut self, command: Command) -> Result<Response> {
        let done = self.admit_loop_command(command, false);
        Ok(self.settled(done)?.unwrap_or(Response::Bool(false)))
    }
    /// The one place a refusal and a fault part, for what the host is asked
    /// to do and for its own steps.
    pub(super) fn settled<T>(
        &mut self,
        done: std::result::Result<T, Stopped>,
    ) -> Result<Option<T>> {
        match done {
            Ok(value) => Ok(Some(value)),
            Err(Stopped::Declined(why)) => {
                self.refuse_audio(why);
                Ok(None)
            }
            Err(Stopped::Fault(error)) => Err(error),
        }
    }
    /// Run the command that waited for the audio input, now that the input
    /// has answered.
    pub(super) fn run_waiting_command(&mut self) -> Result<()> {
        let Some(command) = self.audio.as_mut().and_then(|a| a.ready_command()) else {
            return Ok(());
        };
        let recording = self
            .looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .is_some_and(|p| p.phase.in_pass());
        // Record would end a pass that began meanwhile.
        if recording && matches!(command, Command::Record) {
            return Ok(());
        }
        // An Arm runs whether or not its input opened.
        let waited = matches!(command, Command::Arm(_));
        let done = self.admit_loop_command(command, waited);
        self.settled(done).map(|_| ())
    }
    fn admit_loop_command(
        &mut self,
        command: Command,
        waited: bool,
    ) -> std::result::Result<Response, Stopped> {
        // Listen…'s excerpt gives way to the song itself.
        if matches!(command, Command::Record | Command::Play | Command::PlayAt(_)) {
            self.preview_stop();
        }
        // An old song opens on the suite (desktop, once the suite is in).
        let command = match command {
            Command::Load(mut document, name) => {
                self.migrate_loading(&mut document);
                // A track naming a library instrument that is gone plays
                // the Piano (a song restored at launch, say).
                self.fall_back_missing_in(&mut document);
                Command::Load(document, name)
            }
            other => other,
        };
        // Preserve a saved document rather than substitute the wrong sound.
        match &command {
            Command::Load(document, _) => {
                Self::validate_loop_document(document).map_err(Stopped::Declined)?
            }
            Command::SetInstrument(_, Some(id)) | Command::KeepPhrase { instrument: id, .. } | Command::KeepPerformance { instrument: id, .. } => {
                validate_loop_instrument(id).map_err(Stopped::Declined)?;
            }
            _ => {}
        }
        if matches!(
            &command,
            Command::SetInstrument(..)
                | Command::KeepPhrase { .. }
                | Command::KeepPerformance { .. }
                | Command::Load(..)
                | Command::Clear
                | Command::NewSong
                | Command::Undo
                | Command::Redo
                | Command::AddTrack
                | Command::DuplicateTrack { .. }
                | Command::RemoveTrack
                | Command::RemoveTrackAt(_)
        ) {
            self.looping
                .as_mut()
                .ok_or("No native looper.")?
                .instruments_dirty = true;
        }
        // A take on an audio track waits for its input, or is refused (the
        // input's error says why).
        let command = if waited {
            command
        } else {
            match self.await_input(command) {
                Some(command) => command,
                None => return Ok(Response::Unit),
            }
        };
        let strip_change = matches!(command, Command::Solo(..) | Command::Mute(..));
        // The last track leaving (by either command) forgets its input.
        let removes = match &command {
            Command::RemoveTrack => true,
            Command::RemoveTrackAt(t) => self
                .looping
                .as_ref()
                .and_then(|l| l.publication.as_ref())
                .and_then(|p| p.tracks_in_use)
                .is_some_and(|n| *t == (n as f64) - 1.0),
            _ => false,
        };
        let adds = matches!(command, Command::AddTrack);
        let duplicate = if let Command::DuplicateTrack { track, .. } = &command {
            self.flush_sound_document()?;
            if !self.duplicate_rack_fits(*track)? {
                return Err(Stopped::Declined(
                    "Duplicating this track would exceed the song’s effects limit.".into(),
                ));
            }
            Some(*track)
        } else {
            None
        };
        // Undo and redo can bring back a track with its own instrument.
        let restores = matches!(command, Command::Undo | Command::Redo);
        let replaces =
            matches!(command, Command::Load(..) | Command::Clear | Command::NewSong);
        if restores
            || replaces
            || matches!(
                command,
                Command::SetInstrument(..) | Command::RemoveTrack | Command::RemoveTrackAt(_)
            )
        {
            self.drop_hands();
        }
        // Direct loads and Clear can also switch the armed instrument. Its
        // release must never flush an outgoing drag into the replacement.
        if replaces {
            self.flush_sound_document()?;
            // Files coming in were for the song that is leaving.
            if let Some(audio) = self.audio.as_mut() {
                audio.abandon_imports();
                audio.song_opened();
            }
        }
        if matches!(command, Command::Record | Command::Stop(_)) || replaces {
            self.stop_recall()?;
        }
        // Locate reissues only notes actually due at the destination. The
        // looper already lifts pitched notes, end the old GM pulses too.
        if matches!(command, Command::Locate(_)) {
            self.midi_out_stop(true);
        }
        let stop_output = replaces || matches!(command, Command::Stop(_));
        // A take that ends may leave a knob where the hand did: in the sound
        // the track has now, not the one last written into the song.
        if self.sound_change_pending() && self.loop_in_pass() {
            self.flush_sound_document()?;
        }
        let mut response = self.run_loop(command);
        // An undo step's settings, and a knob a take left, are applied the
        // way a hand would.
        let waiting = |l: &LoopHost| l.core.settings_waiting();
        if response.is_ok() && self.looping.as_ref().is_some_and(waiting) {
            if let Err(e) = self.apply_settings() {
                response = Err(e);
            }
        }
        if stop_output && !matches!(response, Err(_) | Ok(Response::Bool(false))) {
            self.midi_out_stop(false);
        }
        self.midi_out_gates();
        if replaces && !matches!(response, Err(_) | Ok(Response::Bool(false))) {
            self.racks.audition = true;
            self.interrupt_recall(true)?;
        }
        // A track added to the song starts on Studio Piano (when the suite
        // is in), its own from the first moment: its header, the Sound panel,
        // the mixer and what it plays all name it, whatever the selection is.
        // Inside the add's undo step (an instrument is no step of its own).
        if adds && matches!(response, Ok(Response::Bool(true))) && self.installed(NEW_TRACK_INSTRUMENT) {
            let added = self
                .looping
                .as_ref()
                .and_then(|l| l.publication.as_ref())
                .and_then(|p| p.tracks_in_use)
                .and_then(|n| n.checked_sub(1));
            if let Some(track) = added {
                self.run_loop(Command::SetInstrument(
                    track as f64,
                    Some(looper::InstrumentId::from(NEW_TRACK_INSTRUMENT)),
                ))?;
            }
        }
        // A track that left the song takes its input settings with it (its
        // parts, kind, mute, solo, instrument and sound left in the looper;
        // the sound host follows the document on its next pump).
        if removes && matches!(response, Ok(Response::Bool(true))) {
            let gone = self
                .looping
                .as_ref()
                .and_then(|l| l.publication.as_ref())
                .and_then(|p| p.tracks_in_use);
            if let (Some(track), Some(audio)) = (gone, self.audio.as_mut()) {
                audio.forget_track(track);
            }
        }
        // Whatever the operation did, a take the looper does not name stops
        // now: an operation that failed after its take began
        // never leaves that take running.
        // Tracks that moved (a track removed from the middle, or its undo)
        // take their strip and input settings with them.
        if response.is_ok() {
            self.follow_track_moves(duplicate.filter(|_| matches!(response, Ok(Response::Bool(true)))))?;
        }
        let reconciled = self.follow_loop_take();
        let response = response?;
        reconciled?;
        let playback = self.loop_playback();
        self.refresh_loop()?;
        if strip_change || replaces || restores || duplicate.is_some() {
            self.sync_volume_lanes()?;
        }
        // A song with drums plays its kit (drum_host.rs) and its samples.
        self.sync_drum_kit()?;
        self.sync_drum_samples()?;
        // Loop playback is a saved preference (the engine's one owner): a
        // change is saved like any other setting.
        if self.loop_playback() != playback {
            self.settings_changed()?;
        }
        self.refresh_click()?;
        // One a library instrument that is gone since plays the Piano at
        // once (the instrument change is no undo step of its own).
        if restores {
            self.fall_back_missing()?;
        }
        Ok(response)
    }
    /// The settings a track place keeps outside the song.
    fn place_settings(&self, track: usize) -> PlaceSettings {
        PlaceSettings {
            strip: self.mixer.strips().get(track).copied().unwrap_or(note_core::mixer::Strip::defaults(false)),
            input: self.audio.as_ref().and_then(|a| a.track_settings(track)),
        }
    }
    /// Follow the looper's track places ([`looper::Publication::track_ids`]):
    /// when tracks moved (a track removed from the middle: the later ones
    /// move up; its undo moves them back), each place's mixer strip and
    /// input settings go where its track went, so every track sounds as it
    /// did; a track that left keeps its own aside for its undo; a place left
    /// empty (any removed track's, the last's too) takes a new track's.
    fn follow_track_moves(&mut self, duplicate: Option<usize>) -> Result<()> {
        let Some(publication) = self
            .looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .filter(|p| !p.track_ids.is_empty())
        else {
            return Ok(());
        };
        let ids = publication.track_ids.clone();
        let added = publication.tracks_in_use.and_then(|n| n.checked_sub(1));
        let old: Vec<PlaceSettings> = (0..ids.len()).map(|t| self.place_settings(t)).collect();
        let moves = self
            .looping
            .as_mut()
            .unwrap()
            .places
            .follow(&ids, |t| old[t]);
        let mut next = match moves {
            song_control::PlaceMoves::Changed { next } => next,
            song_control::PlaceMoves::Kept if duplicate.is_some() => old.clone(),
            song_control::PlaceMoves::Kept => return Ok(()),
        };
        if let (Some(source), Some(target)) = (duplicate, added) {
            let dest = &mut next[target];
            *dest = old[source];
            if let Some(input) = &mut dest.input {
                input.monitor = false;
            }
        }
        let mut mixer = self.mixer.clone();
        for (t, place) in next.iter().enumerate() {
            mixer.set_strip(t, place.strip);
        }
        if mixer != self.mixer {
            self.send_mixer(crate::render::MixerControl::Strips {
                values: crate::render::strip_parameters(&mixer),
                initial: false,
            })?;
            self.mixer = mixer;
            self.settings_changed()?;
        }
        if let Some(audio) = self.audio.as_mut() {
            for (t, place) in next.iter().enumerate() {
                if let Some(input) = place.input {
                    audio.set_track_settings(t, input);
                }
            }
        }
        self.looping.as_mut().unwrap().places.settle(&ids);
        Ok(())
    }
    /// Loop playback as the looper last published it (on before it has).
    pub(super) fn loop_playback(&self) -> bool {
        self.looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .is_none_or(|s| s.state.r#loop)
    }
    /// Make the audio tracks' running take the looper's own (its one
    /// recording truth), or none.
    fn follow_loop_take(&mut self) -> Result<()> {
        if self.audio.is_none() {
            return Ok(());
        }
        let live = self.looping.as_ref().is_some_and(|l| !l.disposed);
        let take = if live {
            match self.run_loop(Command::Query(looper::Query::AudioTake)) {
                Ok(Response::Take(take)) => take,
                _ => None,
            }
        } else {
            None
        };
        let now = self.now();
        self.audio
            .as_mut()
            .map_or(Ok(()), |audio| audio.follow_take(take.as_deref(), now))
    }
    /// The page's transport request `ticket` has been handled or refused:
    /// its "requested" state can end. Tickets only grow; a
    /// page that reloads starts above the last one it reads.
    pub fn answer_loop(&mut self, ticket: u32) {
        if let Some(looping) = self.looping.as_mut() {
            looping.answered = looping.answered.max(ticket);
            if let Some(snapshot) = looping.snapshot.as_mut() {
                snapshot.answered = looping.answered;
            }
        }
    }
    /// The loop document's revision (moves with every change to it).
    pub fn loop_revision(&self) -> u64 {
        self.looping.as_ref().map_or(0, |l| l.revision)
    }
    pub(super) fn live_output_anchor(&self) -> Option<crate::audio_input::OutputAnchor> {
        self.looping.as_ref()?.clock.as_ref()?.read()
    }
    pub(super) fn playing_beat_at(&self, time: f64) -> Option<f64> {
        let state = self.looping.as_ref()?;
        state.core.playing_beat_at(time, state.tempo)
    }
    /// The armed track (0 before the looper has published).
    pub(super) fn loop_armed(&self) -> usize {
        self.looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .map_or(0, |p| p.armed)
    }
    /// The input went away during a pass. One that records only audio has
    /// nothing left to take in, so it ends as Stop would, keeping the take;
    /// one that also records notes plays on, with the notice on screen.
    pub(super) fn end_lost_take(&mut self) -> Result<()> {
        if !self.audio.as_mut().is_some_and(|a| a.take_lost()) {
            return Ok(());
        }
        let audio_only = self
            .looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .is_some_and(|p| {
                p.phase.in_pass() && p.tracks.get(p.armed).is_some_and(|t| t.kind.is_audio())
            });
        if audio_only {
            self.loop_command(Command::Stop(String::new()))?;
        }
        Ok(())
    }
    /// Which audio track `command` begins a take on, if any: Record on an
    /// audio target, or an Arm that moves a running pass to an audio track
    /// (see `AudioTracks::await_input`).
    fn await_input(&mut self, command: Command) -> Option<Command> {
        let Some(publication) = self.looping.as_ref().and_then(|l| l.publication.as_ref()) else {
            return Some(command);
        };
        let audio = |t: &usize| publication.tracks.get(*t).is_some_and(|t| t.kind.is_audio());
        let recording = publication.phase.in_pass();
        let begins = match &command {
            Command::Record if !recording => publication
                .with_audio
                .or(Some(publication.armed).filter(audio)),
            Command::Arm(track) if recording => Some(*track as usize)
                .filter(|t| *t as f64 == *track)
                .filter(audio),
            _ => None,
        };
        match self.audio.as_mut() {
            Some(audio) => audio.await_input(command, begins),
            None => Some(command),
        }
    }
    /// Translate a local monotonic timestamp to the renderer frame whose
    /// sound reaches the output then. A silent host may have no device
    /// anchor. In that case use the process clock and known mixer delay.
    fn link_render_time(&self, mono_ns: u64) -> f64 {
        let latency = self.port.shared.monitor_latency.load(Ordering::Acquire);
        if let Some(at) = self.looping.as_ref()
            .and_then(|l| l.clock.as_ref()?.read())
            .and_then(|anchor| heard_at(anchor, mono_ns, latency))
        {
            return at;
        }
        let delta = i128::from(mono_ns) - i128::from(crate::audio_input::mono_ns());
        self.now() + delta as f64 / 1e9 - latency as f64 / f64::from(self.rate)
    }
    fn link_output_delay(&self) -> f64 {
        let output = self.looping.as_ref()
            .and_then(|l| l.clock.as_ref()?.read())
            .map_or(0., |a| a.playback_ns.saturating_sub(a.callback_ns) as f64 / 1e9);
        let mixer = self.port.shared.monitor_latency.load(Ordering::Acquire);
        output + mixer as f64 / f64::from(self.rate)
    }
    /// Seconds until the earliest safe audible launch. In addition to
    /// the renderer lead, allow for a callback already computed since
    /// its timestamp, the mixer delay and the output stream latency.
    pub fn link_start_lead(&self) -> f64 {
        let frames = self.port.shared.callback_frames.load(Ordering::Relaxed);
        self.start_lead() + self.link_output_delay() + f64::from(frames) / f64::from(self.rate)
    }
    /// Arm playback on an audible boundary. Re-arming while counting down
    /// changes the boundary, never the point the player chose to resume.
    pub fn link_play(&mut self, target_mono_ns: u64) -> Result<()> {
        let when = self.link_render_time(target_mono_ns);
        self.link_play_at(when)
    }
    fn link_play_at(&mut self, when: f64) -> Result<()> {
        // A late network request can only start on a safe future frame.
        let when = when.max(self.now() + self.start_lead());
        self.loop_command(Command::PlayAt(when)).map(|_| ())
    }
    /// Playing but still waiting for the shared launch boundary.
    pub fn link_waiting(&self) -> bool {
        self.looping.as_ref().is_some_and(|l| l.core.pending_launch().is_some())
    }
    /// Unwrapped beat at the speaker, including pre-roll before beat zero.
    pub fn link_playing_beat(&self, mono_ns: u64) -> Option<f64> {
        let looping = self.looping.as_ref()?;
        looping.core.unwrapped_beat_at(self.link_render_time(mono_ns), looping.tempo)
    }
    /// Trim only the running transport rate. Positive means NOTE is behind.
    pub fn link_adjust_phase(&mut self, error_beats: f64) {
        if let Some(looping) = &self.looping {
            looping.core.trim_playback_rate(self.now(), looping.tempo, error_beats);
        }
    }
    pub fn set_loop_tempo(&mut self, bpm: f64) -> Result<()> {
        if !bpm.is_finite() || !(transport::TEMPO_MIN..=transport::TEMPO_MAX).contains(&bpm) {
            return Err("Invalid loop tempo.".into());
        }
        // Only a running transport has an interval at the previous tempo.
        // A synthetic tick while paused would advance the resume point and
        // skip the first note after a tempo edit or joining a Link session.
        if self.looping.as_ref().and_then(|l| l.publication.as_ref())
            .is_some_and(|p| p.phase == looper::Phase::Playing || p.phase.in_pass())
        {
            self.loop_command(Command::Tick)?;
        }
        let looping = self.looping.as_ref().ok_or("No native looper.")?;
        if looping.tempo != bpm {
            let retime = looping.core.pending_launch().map(|at| {
                // Preserve the beat distance *at the speaker*. Re-timing
                // around the current render frame instead would add a
                // fraction of the device latency to every tempo change.
                let heard = self.now() - self.link_output_delay();
                heard + (at - heard) * looping.tempo / bpm
            });
            self.looping.as_mut().unwrap().tempo = bpm;
            self.settings_changed()?;
            if let Some(when) = retime {
                self.link_play_at(when)?;
            }
        }
        self.refresh_loop()
    }
    /// The player changes the tempo (the tempo control, tap tempo). Audio
    /// follows it; the performer is told when some cannot. Songs and
    /// settings that load their own tempo use [`Self::set_loop_tempo`].
    pub fn change_loop_tempo(&mut self, bpm: f64) -> Result<()> {
        let before = self.looping.as_ref().map(|l| l.tempo);
        self.set_loop_tempo(bpm)?;
        if before.is_some_and(|tempo| tempo != bpm) {
            self.tell_of_tempo();
        }
        Ok(())
    }
    /// Give the looper the output stream's timing, so played notes record
    /// where the player heard them (see [`Self::struck`]). The device
    /// attaches the renderer's anchor; nothing writes through this handle.
    pub fn attach_output_clock(&mut self, anchor: Arc<crate::audio_input::AnchorCell>) {
        if let Some(looping) = self.looping.as_mut() {
            looping.clock = Some(anchor);
        }
    }
    /// Handle a player's input that happened at `mono_ns`
    /// (`audio_input::mono_ns`: a MIDI packet's timestamp, or when a key
    /// reached the session). The notes `f` starts and ends record at the
    /// beat the player was hearing then; they still sound at once. A looper
    /// command handled inside (a new record target, the end of a take, a
    /// locate) ends the notes held then at that moment too
    /// ([`looper::Looper::begin_at`]). `None` records them at the current
    /// beat.
    pub fn struck<T>(
        &mut self,
        mono_ns: Option<u64>,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let Some(looping) = self.looping.as_mut() else {
            return f(self);
        };
        let outer = std::mem::replace(&mut looping.strike, mono_ns);
        let result = f(self);
        if let Some(looping) = self.looping.as_mut() {
            looping.strike = outer;
        }
        result
    }
    /// Where the input being handled was heard, on the renderer clock
    /// (seam A's `at`), or None without a timestamp or an output clock.
    pub(super) fn strike_at(&self) -> Option<f64> {
        let looping = self.looping.as_ref()?;
        let anchor = looping.clock.as_ref()?.read()?;
        let latency = self.port.shared.monitor_latency.load(Ordering::Acquire);
        let at = heard_at(anchor, looping.strike?, latency)?;
        song_control::strike_moment(at, self.now())
    }
    pub(super) fn run_loop(&mut self, command: Command) -> Result<Response> {
        // A command the session stamped (see [`Self::struck`]) happened when
        // it reached the session: the notes it ends end there, like a key's.
        let moment = self.strike_at();
        let state = self
            .looping
            .as_ref()
            .ok_or("No native looper in finite audition mode.")?;
        if state.disposed {
            return Err("Native looper is disposed.".into());
        }
        let mut operation = state.core.begin_at(command, moment);
        let mut reply = None;
        let mut errors = Vec::new();
        let result = self.drive_loop(&mut operation, &mut reply, &mut errors);
        // Clips the operation withdrew and did not ask for again stop now.
        if let Some(audio) = self.audio.as_mut() {
            audio.flush()?;
        }
        result
    }
    fn drive_loop(
        &mut self,
        operation: &mut looper::Operation,
        reply: &mut Option<std::result::Result<Reply, looper::HostError>>,
        errors: &mut Vec<String>,
    ) -> Result<Response> {
        loop {
            match operation.advance(reply.take()) {
                Advance::Effect(effect) => {
                    *reply = Some(match self.loop_effect(effect) {
                        Ok(value) => Ok(value),
                        Err(error) => {
                            errors.push(error);
                            Err(looper::HostError::Thrown(errors.len() as u32))
                        }
                    });
                }
                Advance::Complete(value) => return Ok(value),
                Advance::Failed(looper::HostError::Thrown(index)) => {
                    return Err(errors
                        .get(index.saturating_sub(1) as usize)
                        .cloned()
                        .unwrap_or("Unknown native looper host failure.".into()))
                }
                Advance::Failed(error) => return Err(format!("Native looper: {error:?}")),
                Advance::Waiting => {
                    return Err("Native looper awaited an unavailable host reply.".into())
                }
            }
        }
    }
    fn loop_effect(&mut self, effect: Effect) -> Result<Reply> {
        // After a control-thread stall the looper still advances through every event.
        // Replaying missed attacks at the live lead collapses them into a single chord.
        // Allow one scheduler tick of jitter. Always deliver releases, immediate
        // resyncs and future events. The recorded notes and the playhead are unchanged.
        match &effect {
            Effect::NoteOn { when: Some(at), .. } | Effect::Hit { when: at, .. }
                if *at < self.now() - transport::TIMING[1] / 1000.0 =>
            {
                return Ok(Reply::Unit);
            }
            _ => {}
        }
        match effect {
            Effect::Clock => return Ok(Reply::Number(self.now())),
            Effect::Tempo => {
                return Ok(Reply::Number(
                    self.looping.as_ref().ok_or("No native looper.")?.tempo,
                ))
            }
            Effect::Meter | Effect::CountIn => {
                let command = if matches!(effect, Effect::Meter) {
                    note_core::click_controller::Command::Meter
                } else {
                    note_core::click_controller::Command::CountIn
                };
                if let note_core::click_controller::Outcome::Number(value) =
                    self.click_command(command)?
                {
                    return Ok(Reply::Number(value));
                }
                return Err("Invalid native click timing reply.".into());
            }
            Effect::SetTimer(ms) => {
                return Ok(Reply::Timer(Some(
                    self.timer(ms / 1000.0, TimerKind::LoopTick(ms / 1000.0))?,
                )))
            }
            Effect::ClearTimer(id) => {
                self.timers.cancel(id);
            }
            Effect::NoteOn {
                midi,
                velocity,
                when,
                track,
            } => {
                // Silent backing parts follow the score, but reserve the
                // final quarter of the voice pool for audible tracks and
                // live keys. A skipped attack is never replayed on unmute.
                if self.voices.active_leases() >= VOICES * 3 / 4
                    && self.looping.as_ref().is_some_and(|l| l.core.mixer_mutes().0.get(track) == Some(&true))
                {
                    return Ok(Reply::Unit);
                }
                self.event(json!({"kind":"loop-note-on","midi":midi,"velocity":velocity,"when":when,"track":track,"audioTime":self.now()}));
                let velocity = pitch::note_velocity(7, velocity);
                let voice = if transport::should_prebuild(self.now(), when)
                    && self.voice_capacity_available()
                {
                    let at = self.prebuilt_start(when.unwrap());
                    Some(self.build_voice_for(
                        midi,
                        velocity,
                        at,
                        bus::Owner::Loop(Some(track as u32)),
                    )?)
                } else {
                    None
                };
                self.schedule(
                    when,
                    Pending::On {
                        midi,
                        velocity,
                        voice,
                        owner: bus::Owner::Loop(Some(track as u32)),
                    },
                )?;
            }
            Effect::NoteOff { midi, when, track } => {
                self.event(json!({"kind":"loop-note-off","midi":midi,"when":when,"track":track,"audioTime":self.now()}));
                self.schedule(
                    when,
                    Pending::Off {
                        midi,
                        at: when,
                        owner: bus::Owner::Loop(Some(track as u32)),
                    },
                )?;
            }
            // Tracks moved while notes sound: their held voices answer to
            // their new places from now on (their key-ups name them), and
            // play on where they started, not struck again.
            Effect::MoveTracks { moves } => {
                self.event(json!({"kind":"loop-move-tracks","moves":moves,"audioTime":self.now()}));
                let moves: Vec<(u32, u32)> = moves.iter().map(|&(from, to)| (from as u32, to as u32)).collect();
                self.bus.move_tracks(&moves);
                return Ok(Reply::Number(1.0));
            }
            Effect::Cancel(now) => {
                if let Some(audio) = self.audio.as_mut() {
                    audio.cancel(now)?;
                }
                self.cancel_source(now, transport::note_owner(bus::Owner::Loop(None)))?;
                // Drum hits not yet started are withdrawn; sounding ones ring.
                self.cancel_source(now, transport::Owner::from(super::drum_host::PATTERN))?;
                self.cancel_clicks(Some(super::click_host::Scope::Loop), Some(now))?;
            }
            Effect::Click {
                when,
                accent,
                beat,
                count,
            } => {
                self.click_command(note_core::click_controller::Command::LoopClick {
                    when,
                    accent,
                    beat,
                    count,
                })?;
            }
            Effect::Publish(value) => {
                self.drums_follow(matches!(
                    value.state,
                    looper::Mode::Recording | looper::Mode::Overdubbing
                ));
                self.looping
                    .as_mut()
                    .ok_or("No native looper.")?
                    .publication = Some(value);
                self.instrument_command(note_core::instrument_selection::Command::Follow)?;
            }
            Effect::Changed => {
                self.looping.as_mut().ok_or("No native looper.")?.dirty = true;
            }
            Effect::AudioRecord { track, beat, when } => {
                self.event(json!({"kind":"audio-record","track":track,"beat":beat,"when":when,"audioTime":self.now()}));
                // Where the take's first sample sits in the song, noted so a
                // take left mid-recording goes back there (recovery.rs).
                let looping = self.looping.as_ref();
                let at = super::audio_tracks::first_sample_at(
                    beat,
                    looping.and_then(|l| l.publication.as_ref()),
                );
                let bpm = looping.map_or(0.0, |l| l.tempo);
                let audio = self
                    .audio
                    .as_mut()
                    .ok_or("Audio input is not available here.")?;
                let number = audio.record(track, when)?;
                // 0: no take started (nothing to note).
                if number >= 1.0 {
                    audio.note_start(number, track, at, bpm);
                }
                return Ok(Reply::Number(number));
            }
            Effect::AudioStop { when } => {
                self.event(json!({"kind":"audio-stop","when":when,"audioTime":self.now()}));
                if let Some(audio) = self.audio.as_mut() {
                    audio.stop(when);
                }
            }
            Effect::Clip {
                track,
                id,
                when,
                offset,
                until,
                count,
            } => {
                self.event(json!({"kind":"audio-clip","track":track,"id":id,"when":when,"offset":offset,"until":until,"audioTime":self.now()}));
                if let Some(audio) = self.audio.as_mut() {
                    audio.clip(track, id, when, offset, until, count)?;
                }
            }
            // Drum hits (songs with drums): drum_host.rs sounds them.
            Effect::Hit {
                voice,
                pad,
                velocity,
                when,
                step,
                sound,
                ..
            } => {
                self.loop_hit(voice, pad, velocity, when, step, &sound)?;
            }
        }
        Ok(Reply::Unit)
    }
    pub(super) fn refresh_loop(&mut self) -> Result<()> {
        let state = self.looping.as_ref().ok_or("No native looper.")?;
        let Some(publication) = state.publication.clone() else {
            return Ok(());
        };
        if state.disposed {
            return Ok(());
        }
        let refresh_notes = state.dirty;
        let refresh_instruments = state.dirty || state.instruments_dirty;
        if refresh_instruments {
            let mut instruments = Vec::new();
            let mut ids = Vec::new();
            for track in 0..crate::render::TRACKS as usize {
                let Response::Instrument(id) =
                    self.run_loop(Command::Query(looper::Query::Instrument(track as f64)))?
                else {
                    return Err("Looper did not return its instrument assignment.".into());
                };
                let id = id
                    .map(|id| {
                        String::from_utf16(&id.0)
                            .map_err(|_| "Invalid instrument identifier.".to_owned())
                    })
                    .transpose()?;
                let choice = id
                    .as_deref()
                    .map(|id| {
                        Choice::from_id(id)
                            .ok_or_else(|| format!("Unsupported native instrument {id}."))
                    })
                    .transpose()?;
                instruments.push(choice.map(|c| c.builtin().unwrap_or(super::FALLBACK)));
                ids.push(id);
            }
            let state = self.looping.as_mut().unwrap();
            state.instruments = Arc::from(instruments);
            state.instrument_ids = Arc::from(ids);
            state.instruments_dirty = false;
        }
        if refresh_notes {
            let Response::Document(document) = self.run_loop(Command::Snapshot)? else {
                return Err("Native looper did not return its document.".into());
            };
            let Response::Notes(view) = self.run_loop(Command::Notes {
                all: true,
                pass: false,
            })?
            else {
                return Err("Native looper did not return its note view.".into());
            };
            let mut takes = Vec::with_capacity(crate::render::TRACKS as usize);
            for track in 0..crate::render::TRACKS as usize {
                let Response::Takes(groups) = self.run_loop(Command::Takes(track as f64))? else {
                    return Err("Native looper did not return its takes.".into());
                };
                takes.push(groups);
            }
            let state = self.looping.as_mut().unwrap();
            state.notes = Arc::from(view.notes);
            state.takes = Arc::from(takes);
            state.revision = state
                .revision
                .checked_add(1)
                .ok_or("Loop document revisions exhausted.")?;
            state.document = Arc::new(document);
            state.dirty = false;
        }
        // The song's sound fields, every refresh: an empty song's change no
        // edit notice (there is no document to change).
        let Response::Sound(sound) = self.run_loop(Command::Query(looper::Query::Sound))? else {
            return Err("Native looper did not return its sound.".into());
        };
        let sound = sound.map(|s| *s);
        let state = self.looping.as_mut().unwrap();
        if state.sound != sound {
            state.sound = sound;
        }
        if publication.phase.in_pass() {
            // A pass never hears the editor's audition (audition_host.rs).
            self.audition_off()?;
            if !self.looping.as_ref().and_then(|l| l.snapshot.as_ref())
                .is_some_and(|s| s.state.phase.in_pass())
            {
                self.interrupt_recall(false)?;
            }
            let Response::Pass(pass) = self.run_loop(Command::Pass)? else {
                return Err("Native looper did not return its recording pass.".into());
            };
            self.looping.as_mut().unwrap().pass = Arc::from(pass);
        } else if !self.looping.as_ref().unwrap().pass.is_empty() {
            self.looping.as_mut().unwrap().pass = Arc::from([]);
        }
        let Response::Regions(regions) = self.run_loop(Command::Regions)? else {
            return Err("Native looper did not return its regions.".into());
        };
        let host = self.looping.as_mut().unwrap();
        if !regions.cached || host.regions_revision != Some(regions.revision) {
            host.regions = Arc::from(regions.regions);
            host.regions_revision = Some(regions.revision);
        }
        let Response::Number(position) = self.run_loop(Command::Query(looper::Query::Position))?
        else {
            return Err("Native looper did not return its position.".into());
        };
        let Response::Bool(can_undo) = self.run_loop(Command::Query(looper::Query::CanUndo))?
        else {
            return Err("Native looper did not return undo state.".into());
        };
        let Response::Bool(can_redo) = self.run_loop(Command::Query(looper::Query::CanRedo))?
        else {
            return Err("Native looper did not return redo state.".into());
        };
        let mut quantize = [0.0; note_core::config::TRACK_COUNT];
        for (track, division) in quantize.iter_mut().enumerate() {
            let Response::Number(value) =
                self.run_loop(Command::Query(looper::Query::Quantized(track as f64)))?
            else {
                return Err("Native looper did not return its quantize grid.".into());
            };
            *division = value;
        }
        let mut quantize_strength = [1.0; note_core::config::TRACK_COUNT];
        for (track, strength) in quantize_strength.iter_mut().enumerate() {
            let Response::Number(value) =
                self.run_loop(Command::Query(looper::Query::QuantizeStrength(track as f64)))?
            else {
                return Err("Native looper did not return its quantize strength.".into());
            };
            *strength = value;
        }
        let state = self.looping.as_mut().unwrap();
        let (at, rate) = state.core.motion(state.tempo);
        state.snapshot = Some(LoopSnapshot {
            state: publication,
            position,
            at,
            rate,
            tempo: state.tempo,
            notes: state.notes.clone(),
            pass: state.pass.clone(),
            regions: state.regions.clone(),
            can_undo,
            can_redo,
            revision: state.revision,
            document: state.document.clone(),
            instruments: state.instruments.clone(),
            instrument_ids: state.instrument_ids.clone(),
            quantize,
            quantize_strength,
            takes: state.takes.clone(),
            answered: state.answered,
        });
        self.sync_audio_tracks()
    }
    /// A recording pass is under way (count-in, waiting, recording or
    /// overdubbing): the looper's published phase.
    pub(super) fn loop_in_pass(&self) -> bool {
        self.looping.as_ref().is_some_and(|s| {
            !s.disposed && s.publication.as_ref().is_some_and(|p| p.phase.in_pass())
        })
    }
    pub(super) fn capture_loop(&mut self, on: bool, midi: f64, velocity: f64) -> Result<()> {
        // A note the chord performer planned records where it sounds.
        let at = self.chord_capture_at().or_else(|| self.strike_at());
        if !self.loop_in_pass() {
            self.remember_strike(on, midi, velocity, at);
        } else {
            self.loop_command(Command::Capture {
                on,
                midi,
                velocity,
                at,
            })?;
        }
        Ok(())
    }
    pub(super) fn close_loop(&mut self) -> Result<()> {
        if self.looping.as_ref().is_none_or(|s| s.disposed) {
            return Ok(());
        }
        let first = self.loop_command(Command::Stop(String::new())).err();
        let second = self.run_loop(Command::Dispose).err();
        self.looping.as_mut().unwrap().disposed = true;
        match first.or(second) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "loop_host_timing_tests.rs"]
mod timing_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};

    fn fixture() -> (Renderer, Host) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_loop_tempo(120.0).unwrap();
        (renderer, host)
    }
    #[test]
    fn complete_part_copy_and_duplicate_retain_take_alternatives_and_original_timing() {
        let (_renderer, mut host) = fixture();
        let data=note_core::loop_format::sanitize(&json!({"version":2,"length":16,"quantize":[1,1],"layers":[
            {"track":0,"span":[4,8],"group":7,"take":1,"active":false,"notes":[{"id":1,"beat":4,"raw":3.8,"midi":60,"duration":0.5,"velocity":0.7}]},
            {"track":0,"span":[4,12],"group":7,"take":2,"active":true,"notes":[{"id":2,"beat":8,"raw":7.8,"midi":67,"duration":0.75,"velocity":0.8}]}
        ]}),2).unwrap();
        host.loop_command(Command::Load(data.into(), String::new()))
            .unwrap();
        let before = host.snapshot().looper.unwrap();
        let Response::Clip(Some(clip)) = host
            .loop_command(Command::RegionsCopy(vec![1.0, 0.0]))
            .unwrap()
        else {
            panic!("part clipboard missing");
        };
        assert_eq!(clip.version, 2);
        assert_eq!(clip.regions.len(), 2);
        assert_eq!(clip.regions[0].active, Some(false));
        assert_eq!(clip.regions[0].notes[0].raw, Some(3.8 - 4.0));
        assert_eq!(
            json!(&*host.snapshot().looper.unwrap().document),
            json!(&*before.document)
        );
        let Response::Indexes(Some(made)) = host
            .loop_command(Command::RegionsPaste {
                clip: Some(looper::PastedClip {
                    regions: vec![],
                    complete: Some(clip),
                }),
                track: Some(1.0),
                beat: Some(16.0),
            })
            .unwrap()
        else {
            panic!("part paste failed");
        };
        assert_eq!(made, vec![3]);
        let after = host.snapshot().looper.unwrap();
        let saved = json!(&*after.document);
        assert_eq!(saved["layers"].as_array().unwrap().len(), 4);
        assert_eq!(saved["layers"][2]["group"], saved["layers"][3]["group"]);
        assert_eq!(saved["layers"][2]["active"], false);
        assert_eq!(saved["layers"][3]["active"], true);
        assert_eq!(saved["layers"][2]["span"], json!([16.0, 20.0]));
        assert_eq!(saved["layers"][3]["span"], json!([16.0, 24.0]));
        assert!(note_core::loop_format::sanitize(&saved, 2).is_some());
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(
            json!(&*host.snapshot().looper.unwrap().document),
            json!(&*before.document)
        );
        host.loop_command(Command::Redo).unwrap();
        assert_eq!(json!(&*host.snapshot().looper.unwrap().document), saved);
        let group = saved["layers"][2]["group"].as_f64().unwrap();
        host.loop_command(Command::ChooseTake(group, 1.0)).unwrap();
        assert!(host
            .snapshot()
            .looper
            .unwrap()
            .drawn_notes()
            .any(|n| n.track == 1 && n.midi == 60.0));
        assert!(!host
            .snapshot()
            .looper
            .unwrap()
            .drawn_notes()
            .any(|n| n.track == 1 && n.midi == 67.0));
        host.loop_command(Command::Load(data_again(), String::new()))
            .unwrap();
        let Response::OptionalNumber(Some(lead)) = host
            .loop_command(Command::RegionDuplicate {
                index: 1.0,
                to: None,
                track: None,
            })
            .unwrap()
        else {
            panic!("folder duplicate failed");
        };
        assert_eq!(lead, 3.0);
        let duplicated = json!(&*host.snapshot().looper.unwrap().document);
        assert_eq!(duplicated["layers"].as_array().unwrap().len(), 4);
        fn data_again() -> looper::Document {
            note_core::loop_format::sanitize(&json!({"version":2,"length":16,"layers":[
            {"track":0,"span":[4,8],"group":7,"take":1,"active":false,"notes":[{"id":1,"beat":4,"midi":60,"duration":0.5,"velocity":0.7}]},
            {"track":0,"span":[4,12],"group":7,"take":2,"active":true,"notes":[{"id":2,"beat":8,"midi":67,"duration":0.75,"velocity":0.8}]}
        ]}),2).unwrap().into()
        }
    }
    #[test]
    fn recording_ticks_share_committed_notes_and_update_only_the_live_pass() {
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Load(document(), String::new()))
            .unwrap();
        let before = host.snapshot().looper.unwrap();
        host.loop_command(Command::Record).unwrap();
        host.player_on_normalized(64, 0.7).unwrap();
        step(&mut renderer, &mut host, 0.2);
        let during = host.snapshot().looper.unwrap();
        assert!(Arc::ptr_eq(&before.notes, &during.notes));
        assert_eq!(during.notes.len(), 1);
        assert_eq!(during.pass.len(), 1);
        assert!(during.pass[0].duration > 0.0);
        close(&mut renderer, &mut host);
        assert_eq!(host.snapshot().looper.unwrap().notes.len(), 2);
        assert_eq!(before.notes.len(), 1);
    }
    #[test]
    fn a_control_stall_does_not_restrike_overdue_notes_as_one_chord() {
        let (mut renderer, mut host) = fixture();
        host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap()).unwrap();
        step(&mut renderer, &mut host, 0.1);
        let notes: Vec<_> = [0.4, 0.5, 0.6, 0.7, 1.2].iter().enumerate()
            .map(|(i, beat)| json!({"id":i+1,"beat":beat,"duration":0.05,"midi":60+i,"velocity":0.7}))
            .collect();
        let song = note_core::loop_format::sanitize(&json!({
            "version":2,"length":4,"instruments":["note-piano","glass"],
            "layers":[{"track":0,"notes":notes}]
        }), 2).unwrap();
        host.loop_command(Command::Load(song.into(), String::new())).unwrap();
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.03);
        // Device keeps rendering during a control-thread stall shorter than the interruption cutoff.
        let resume = host.now() + 0.43;
        let mut output = [0.0; BLOCK * 2];
        while host.now() < resume {
            renderer.output(&mut output, 2, false);
        }
        step(&mut renderer, &mut host, 0.35);
        let starts: Vec<_> = host.commands.iter()
            .filter(|c| c["intent"]["kind"] == "start-custom")
            .map(|c| c["intent"]["midi"].as_f64().unwrap())
            .collect();
        assert_eq!(starts, vec![64.0], "only the next on-time note should start");
        // The stock piano's effect tail can outlast the normal window close timeout.
        host.stop("test-close").unwrap();
        step(&mut renderer, &mut host, crate::render::DRAIN_SECONDS);
        assert!(host.drained_but_tails(), "{}", host.cleanup());
    }

    /// A loop note due within the lead (the first pass right after Finish,
    /// on a busy control thread) is built ahead at the lead, never at a
    /// time the renderer may already have passed: a start in its past is a
    /// session fault ("missed its renderer deadline").
    #[test]
    fn a_loop_note_due_within_the_lead_starts_at_the_lead() {
        let (mut renderer, mut host) = fixture();
        step(&mut renderer, &mut host, 0.05);
        let now = host.now();
        host.loop_effect(Effect::NoteOn {
            midi: 60.0,
            velocity: 0.7,
            when: Some(now + 0.0025),
            track: 0,
        })
        .unwrap();
        step(&mut renderer, &mut host, 0.1);
        let start = host
            .commands
            .iter()
            .find(|c| c["intent"]["kind"] == "start" && c["intent"]["midi"].as_f64() == Some(60.0))
            .expect("the loop note's start is acknowledged");
        let requested = start["intent"]["requestedTime"].as_f64().unwrap();
        assert!(
            requested >= now + transport::TIMING[2],
            "{requested} < {now} + lead"
        );
        assert_eq!(host.port.shared.fault.load(Ordering::Acquire), 0);
        close(&mut renderer, &mut host);
    }
    fn step(renderer: &mut Renderer, host: &mut Host, seconds: f64) {
        let end = host.now() + seconds;
        let mut output = [0.0; BLOCK * 2];
        while host.now() < end {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
        }
    }
    fn close(renderer: &mut Renderer, host: &mut Host) {
        host.stop("test-close").unwrap();
        step(renderer, host, crate::render::DRAIN_SECONDS);
        assert!(host.drained());
        assert_eq!(host.loop_report()["disposed"], true);
    }
    fn document() -> looper::Document {
        looper::Document::from(note_core::loop_format::sanitize(&json!({
            "version":2,"length":4,"layers":[{"track":0,"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0.05,"duration":0.4}]}],
            "muted":[false,false],"soloed":[false,false],"quantize":[0,0],"instruments":["glass","glass"]
        }), 2).unwrap())
    }
    #[test]
    fn new_songs_and_added_tracks_start_on_studio_without_replacing_piano() {
        let (mut renderer, mut host) = fixture();
        for id in ["note-piano", "note-overtone"] {
            host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
        }
        step(&mut renderer, &mut host, 0.1);
        host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
        host.loop_command(Command::AddTrack).unwrap();
        let view = host.snapshot().looper.unwrap();
        assert_eq!(view.instrument_ids[0].as_deref(), Some("note-piano"));
        assert_eq!(view.instrument_ids[1].as_deref(), Some("note-overtone"));

        host.loop_command(Command::Arm(1.0)).unwrap();
        host.settle_selection().unwrap();
        assert_eq!(host.selected_choice().id(), "note-overtone");
        host.set_track_controls(1, &[("k3".into(), 0.9)]).unwrap();
        host.flush_sound_document().unwrap();
        let guard = LoopLoadGuard {
            revision: host.snapshot().looper.unwrap().revision,
            settings_revision: host.settings_revision(),
        };
        host.open_song_document(None, 120.0, None, guard).unwrap();
        step(&mut renderer, &mut host, 0.1);
        let view = host.snapshot().looper.unwrap();
        assert_eq!(view.state.tracks_in_use, Some(1));
        assert_eq!(view.instrument_ids[0].as_deref(), Some("note-overtone"));
        assert_eq!(host.selected_choice().id(), "note-overtone");
        let controls = host.track_player_controls(0).unwrap();
        assert!(!controls.is_empty());
        assert!(controls.iter().all(|c| c.value == c.default));
        close(&mut renderer, &mut host);
    }

    /// The page's transport request ends when the engine
    /// answers its ticket, whether it ran the command or refused it, and an
    /// older ticket never takes the answer back.
    #[test]
    fn a_transport_ticket_is_answered_once_and_only_grows() {
        let (_renderer, mut host) = fixture();
        assert_eq!(host.snapshot().looper.unwrap().answered, 0);
        host.loop_command(Command::Play).unwrap();
        host.answer_loop(7);
        assert_eq!(host.snapshot().looper.unwrap().answered, 7);
        host.answer_loop(3);
        assert_eq!(host.snapshot().looper.unwrap().answered, 7);
        // A refresh keeps it.
        host.loop_command(Command::Stop(String::new())).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().answered, 7);
    }
    #[test]
    fn unsupported_instrument_is_rejected_before_document_changes() {
        let (mut renderer, mut host) = fixture();
        let before = host.snapshot().looper.unwrap();
        let mut doc = document();
        // Not an instrument id at all (a library id would be kept: a song
        // may name an instrument that is missing for now).
        doc.instruments[0] = Some(looper::InstrumentId(
            "Unknown sound".encode_utf16().collect(),
        ));
        let answer = host.loop_command(Command::Load(doc, String::new()));
        assert!(matches!(answer, Ok(Response::Bool(false))));
        assert!(host.snapshot().looper.unwrap().document.is_none());
        assert!(Arc::ptr_eq(
            &before.notes,
            &host.snapshot().looper.unwrap().notes
        ));
        assert!(host
            .instrument_command(note_core::instrument_selection::Command::Select(
                "Unknown sound".into()
            ))
            .is_err());
        assert_eq!(host.snapshot().instrument, Instrument::Glass);
        close(&mut renderer, &mut host);
    }
    #[test]
    fn quantize_snapshot_reads_empty_tracks_without_rebuilding_notes() {
        let (mut renderer, mut host) = fixture();
        let before = host.snapshot().looper.unwrap();
        assert!(before.document.is_none());
        host.loop_command(Command::Quantize(1.0, 0.25)).unwrap();
        let changed = host.snapshot().looper.unwrap();
        assert_eq!(changed.quantize, std::array::from_fn(|i| if i == 1 { 0.25 } else { 0.0 }));
        assert!(changed.document.is_none());
        assert!(Arc::ptr_eq(&before.notes, &changed.notes));
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().quantize, [0.0; note_core::config::TRACK_COUNT]);
        host.loop_command(Command::Redo).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().quantize, std::array::from_fn(|i| if i == 1 { 0.25 } else { 0.0 }));
        close(&mut renderer, &mut host);
    }
    #[test]
    fn track_quantize_preserves_duration_raw_timing_history_and_reopen() {
        for playing in [false, true] {
            let (mut renderer, mut host) = fixture();
            let mut doc = document();
            doc.layers.push(doc.layers[0].clone());
            doc.layers[1].track = 1.0;
            doc.layers[1].notes[0].id = 2.0;
            doc.layers[1].notes[0].beat = 1.37;
            host.loop_command(Command::Load(doc, String::new()))
                .unwrap();
            if playing {
                host.loop_command(Command::Play).unwrap();
                step(&mut renderer, &mut host, 0.3);
            }
            let before = host.snapshot().looper.unwrap();
            for (grid, beat) in [(1.0, 1.0), (0.5, 1.5), (0.25, 1.25), (0.0, 1.37)] {
                host.loop_command(Command::Quantize(1.0, grid)).unwrap();
                let view = host.snapshot().looper.unwrap();
                assert_eq!(view.quantize, std::array::from_fn(|i| if i == 1 { grid } else { 0.0 }));
                assert_eq!(view.notes[0].beat, before.notes[0].beat);
                assert_eq!(view.notes[1].beat, beat);
                assert_eq!(view.notes[1].duration, 0.4);
                assert_eq!(view.state.state, before.state.state);
            }
            host.loop_command(Command::Undo).unwrap();
            assert_eq!(host.snapshot().looper.unwrap().quantize, std::array::from_fn(|i| if i == 1 { 0.25 } else { 0.0 }));
            host.loop_command(Command::Redo).unwrap();
            assert_eq!(host.snapshot().looper.unwrap().notes[1].beat, 1.37);
            host.loop_command(Command::Quantize(1.0, 0.25)).unwrap();
            let saved = host
                .snapshot()
                .looper
                .unwrap()
                .document
                .as_ref()
                .clone()
                .unwrap();
            host.loop_command(Command::Load(saved, String::new()))
                .unwrap();
            assert_eq!(host.snapshot().looper.unwrap().quantize, std::array::from_fn(|i| if i == 1 { 0.25 } else { 0.0 }));
            host.loop_command(Command::Quantize(1.0, 0.0)).unwrap();
            let restored = host.snapshot().looper.unwrap();
            assert_eq!(restored.notes[0].beat, before.notes[0].beat);
            assert_eq!(restored.notes[1].beat, 1.37);
            assert_eq!(restored.notes[1].duration, 0.4);
            close(&mut renderer, &mut host);
        }
    }
    #[test]
    fn gesture_preview_matches_real_multi_track_edits_and_one_history_step() {
        use note_core::timeline_notes::{Begin, Context, NoteEditor};
        for playing in [false, true] {
            let (mut renderer, mut host) = fixture();
            let mut doc = document();
            let mut second = doc.layers[0].clone();
            second.track = 1.0;
            second.notes[0].id = 2.0;
            second.notes[0].beat = 1.37;
            second.notes[0].midi = 64.0;
            doc.layers.push(second);
            host.loop_command(Command::Load(doc, String::new()))
                .unwrap();
            host.loop_command(Command::Quantize(0.0, 0.5)).unwrap();
            host.loop_command(Command::Quantize(1.0, 1.0)).unwrap();
            if playing {
                host.loop_command(Command::Play).unwrap();
                step(&mut renderer, &mut host, 0.2);
            }
            let before = host.snapshot().looper.unwrap();
            let begin = Begin {
                point: [100.0, 100.0],
                scale: [100.0, 10.0],
                resize: false,
                context: Context {
                    revision: before.revision,
                    length: 4.0,
                    looping: true,
                    quantize: before.quantize,
                    strength: [1.0; note_core::config::TRACK_COUNT],
                    snap_step: 0.0,
                    bar: 4.0,
                    beat: 1.0,
                },
            };
            let mut editor = NoteEditor::default();
            editor.press(&before.notes, 2.0, begin, true);
            editor.press(&before.notes, 1.0, begin, true);
            editor.press(&before.notes, 1.0, begin, false);
            editor.motion([160.0, 80.0], true);
            let preview = before
                .notes
                .iter()
                .map(|n| editor.preview(n))
                .collect::<Vec<_>>();
            let commit = editor.finish().unwrap();
            assert_eq!(commit.edits.len(), 2);
            assert!(host.edit_loop(commit).unwrap());
            let after = host.snapshot().looper.unwrap();
            assert_eq!(json!(&*after.notes), json!(preview));
            assert_eq!(after.state.state, before.state.state);
            host.loop_command(Command::Undo).unwrap();
            assert_eq!(
                json!(&*host.snapshot().looper.unwrap().notes),
                json!(&*before.notes)
            );
            host.loop_command(Command::Redo).unwrap();
            assert_eq!(
                json!(&*host.snapshot().looper.unwrap().notes),
                json!(preview)
            );
            host.loop_command(Command::Load(
                after.document.as_ref().clone().unwrap(),
                String::new(),
            ))
            .unwrap();
            assert_eq!(
                json!(&*host.snapshot().looper.unwrap().notes),
                json!(preview)
            );
            close(&mut renderer, &mut host);
        }
    }
    #[test]
    fn stale_or_recording_gestures_cannot_change_notes_or_history() {
        use note_core::{looper::NoteChange, timeline_notes::Commit};
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Load(document(), String::new()))
            .unwrap();
        let before = host.snapshot().looper.unwrap();
        let commit = Commit {
            revision: before.revision,
            edits: vec![looper::NoteEdit {
                id: Some(1.0),
                change: NoteChange {
                    midi: Some(90.0),
                    ..Default::default()
                },
            }],
        };
        host.loop_command(Command::Quantize(0.0, 0.25)).unwrap();
        let changed = host.snapshot().looper.unwrap();
        assert!(!host.edit_loop(commit.clone()).unwrap());
        assert_eq!(
            json!(&*host.snapshot().looper.unwrap().document),
            json!(&*changed.document)
        );
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().quantize, [0.0; note_core::config::TRACK_COUNT]);
        let revision = host.snapshot().looper.unwrap().revision;
        host.loop_command(Command::Record).unwrap();
        assert!(!host.edit_loop(Commit { revision, ..commit }).unwrap());
        assert_eq!(host.snapshot().looper.unwrap().notes[0].midi, 60.0);
        close(&mut renderer, &mut host);
    }
    #[test]
    fn editor_actions_place_one_note_set_velocity_trim_and_delete_a_take_as_single_undo_steps() {
        use note_core::{looper::ClipNote, timeline_notes::NoteAction};
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Load(document(), String::new()))
            .unwrap();
        let notes = |host: &Host| host.snapshot().looper.unwrap().notes.len();
        let revision = |host: &Host| host.snapshot().looper.unwrap().revision;
        // A double-click's note: one note, and one undo removes it.
        let placed = host
            .apply_note_action(
                revision(&host),
                NoteAction::Place {
                    track: 0,
                    at: 2.0,
                    notes: vec![ClipNote {
                        beat: 0.0,
                        midi: 64.0,
                        duration: 0.5,
                        velocity: 0.8,
                    }],
                    initialize_length: None,
                },
            )
            .unwrap();
        assert!(placed.accepted);
        assert_eq!(placed.selection.as_ref().map(Vec::len), Some(1));
        assert_eq!(notes(&host), 2);
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(notes(&host), 1);
        // Velocity alone.
        let edit = host
            .apply_note_action(
                revision(&host),
                NoteAction::Edit(vec![looper::NoteEdit {
                    id: Some(1.0),
                    change: looper::NoteChange {
                        velocity: Some(0.25),
                        ..Default::default()
                    },
                }]),
            )
            .unwrap();
        assert!(edit.accepted);
        let note = host.snapshot().looper.unwrap().notes[0].clone();
        assert_eq!((note.velocity, note.midi, note.beat), (0.25, 60.0, 0.05));
        // A MIDI trim hides the note without deleting it.
        let trim = host
            .apply_note_action(
                revision(&host),
                NoteAction::RegionTrim {
                    layer: 0,
                    start: 1.0,
                    end: 4.0,
                },
            )
            .unwrap();
        assert!(trim.accepted);
        let shown = host.snapshot().looper.unwrap().notes.clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].active, Some(false), "listed, not sounding");
        host.loop_command(Command::Undo).unwrap();
        // Delete one take of three.
        let mut doc = document();
        let mut layer = doc.layers[0].clone();
        doc.layers[0].group = Some(7.0);
        doc.layers[0].take = Some(1.0);
        doc.layers[0].active = Some(false);
        layer.group = Some(7.0);
        layer.take = Some(2.0);
        layer.active = Some(true);
        layer.notes[0].id = 2.0;
        doc.layers.push(layer);
        host.loop_command(Command::Load(doc, String::new()))
            .unwrap();
        let deleted = host
            .apply_note_action(
                revision(&host),
                NoteAction::DeleteTake {
                    group: 7.0,
                    take: 2.0,
                },
            )
            .unwrap();
        assert!(deleted.accepted);
        assert_eq!(notes(&host), 1);
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(notes(&host), 2);
        let refused = host
            .apply_note_action(
                revision(&host),
                NoteAction::DeleteTake {
                    group: 7.0,
                    take: 9.0,
                },
            )
            .unwrap();
        assert!(!refused.accepted);
        // A part's move and live loop report what the engine did.
        host.loop_command(Command::Load(document(), String::new()))
            .unwrap();
        let mut act = |action| host.apply_note_action(revision(&host), action).unwrap();
        let moved = act(NoteAction::RegionMove {
            layer: 0,
            delta: 1.0,
            track: None,
        });
        assert!(moved.accepted);
        let still = act(NoteAction::RegionMove {
            layer: 0,
            delta: 0.0,
            track: None,
        });
        assert!(!still.accepted, "nothing to move");
        assert!(
            act(NoteAction::RegionLoop {
                layer: 0,
                times: 1.5
            })
            .accepted
        );
        assert!(
            !act(NoteAction::RegionLoop {
                layer: 0,
                times: 1.5
            })
            .accepted,
            "already looping there"
        );
        close(&mut renderer, &mut host);
    }
    #[test]
    fn a_refused_edit_says_why() {
        use note_core::timeline_notes::NoteAction;
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Load(document(), String::new()))
            .unwrap();
        let revision = |host: &Host| host.snapshot().looper.unwrap().revision;
        let mov = |delta| NoteAction::RegionMove {
            layer: 0,
            delta,
            track: None,
        };
        // Made against another revision.
        let stale = host
            .apply_note_action(revision(&host).wrapping_sub(1), mov(1.0))
            .unwrap();
        assert_eq!((stale.accepted, stale.refusal), (false, Some(EditRefusal::Revision)));
        // The engine's own word: nothing to move.
        let still = host.apply_note_action(revision(&host), mov(0.0)).unwrap();
        assert_eq!((still.accepted, still.refusal), (false, Some(EditRefusal::Engine)));
        let moved = host.apply_note_action(revision(&host), mov(1.0)).unwrap();
        assert_eq!((moved.accepted, moved.refusal), (true, None));
        // A pass under way refuses every edit but a locate during an overdub, even one made against
        // another revision (waiting for the pass is what helps, not trying again).
        host.loop_command(Command::Record).unwrap();
        assert_eq!(
            host.snapshot().looper.unwrap().state.state,
            looper::Mode::Overdubbing
        );
        for at in [revision(&host), revision(&host).wrapping_sub(1)] {
            let passing = host.apply_note_action(at, mov(1.0)).unwrap();
            assert_eq!((passing.accepted, passing.refusal), (false, Some(EditRefusal::Pass)));
        }
        let located = host
            .apply_note_action(revision(&host), NoteAction::Locate { at: 2.0 })
            .unwrap();
        assert_eq!((located.accepted, located.refusal), (true, None));
        host.loop_command(Command::Stop(String::new())).unwrap();
        // The ruler works before recording. A part move still needs a part.
        host.loop_command(Command::Clear).unwrap();
        let cycle = host
            .apply_note_action(revision(&host), NoteAction::Cycle { start: 0.0, end: 4.0 })
            .unwrap();
        assert_eq!((cycle.accepted, cycle.refusal), (true, None));
        let empty = host.apply_note_action(revision(&host), mov(1.0)).unwrap();
        assert_eq!((empty.accepted, empty.refusal), (false, Some(EditRefusal::Engine)));
        close(&mut renderer, &mut host);
    }
    #[test]
    fn native_drawing_excludes_inactive_alternative_takes() {
        let (mut renderer, mut host) = fixture();
        let mut doc = document();
        doc.layers[0].group = Some(7.0);
        doc.layers[0].take = Some(0.0);
        doc.layers[0].active = Some(false);
        let mut chosen = doc.layers[0].clone();
        chosen.take = Some(1.0);
        chosen.active = Some(true);
        chosen.notes[0].id = 2.0;
        chosen.notes[0].midi = 64.0;
        doc.layers.push(chosen);
        host.loop_command(Command::Load(doc, String::new()))
            .unwrap();
        let view = host.snapshot().looper.unwrap();
        assert_eq!(view.notes.len(), 2);
        let visible = view.drawn_notes().collect::<Vec<_>>();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].midi, 64.0);
        close(&mut renderer, &mut host);
    }
    #[test]
    fn two_tracks_record_and_overdub_without_capturing_loop_playback() {
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Record).unwrap();
        host.player_on_normalized(60, 0.6).unwrap();
        step(&mut renderer, &mut host, 0.1);
        host.player_off(60).unwrap();
        step(&mut renderer, &mut host, 0.1);
        host.player_on_normalized(64, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.1);
        host.player_off(64).unwrap();
        host.loop_command(Command::Record).unwrap();
        assert_eq!(
            host.snapshot().looper.unwrap().state.state,
            looper::Mode::Playing
        );
        step(&mut renderer, &mut host, 2.2);
        assert_eq!(host.snapshot().looper.unwrap().notes.len(), 2);
        assert!(
            host.events
                .iter()
                .filter(|e| e["kind"] == "loop-note-on")
                .count()
                >= 4
        );
        host.loop_command(Command::Arm(1.0)).unwrap();
        host.loop_command(Command::Record).unwrap();
        host.player_on_normalized(67, 0.7).unwrap();
        step(&mut renderer, &mut host, 0.1);
        host.player_off(67).unwrap();
        host.loop_command(Command::Record).unwrap();
        let view = host.snapshot().looper.unwrap();
        assert_eq!(view.state.tracks[0].notes, 2);
        assert_eq!(view.state.tracks[1].notes, 1);
        assert_eq!(view.notes.len(), 3);
        assert_eq!(
            view.notes.iter().find(|n| n.midi == 60.0).unwrap().velocity,
            0.6
        );
        close(&mut renderer, &mut host);
    }
    #[test]
    fn changing_target_during_first_recording_keeps_the_old_part_and_timeline() {
        for repeat in [false, true] {
            for held in [false, true] {
                let (mut renderer, mut host) = fixture();
                host.loop_command(Command::SetLoop(repeat)).unwrap();
                host.select_instrument(Instrument::Rhodes).unwrap();
                host.loop_command(Command::Record).unwrap();
                host.player_on_normalized(60, 0.6).unwrap();
                step(&mut renderer, &mut host, 0.2);
                if !held {
                    host.player_off(60).unwrap();
                }
                let Response::Number(before) = host
                    .loop_command(Command::Query(looper::Query::Position))
                    .unwrap()
                else {
                    panic!("live position")
                };
                host.loop_command(Command::Arm(1.0)).unwrap();
                let switched = host.snapshot().looper.unwrap();
                assert_eq!(switched.notes.len(), 1, "commit the previous target's part");
                assert_eq!(switched.notes[0].track, 0);
                assert_eq!(switched.notes[0].midi, 60.0);
                assert_eq!(switched.state.armed, 1);
                assert_eq!(switched.state.state, looper::Mode::Overdubbing);
                assert!(
                    (switched.position - before).abs() < 0.02,
                    "no rewind on target change: {before} -> {} (repeat={repeat}, held={held})",
                    switched.position
                );
                assert!(switched.pass.is_empty());
                if held {
                    assert!(host.bus.voice_at(60.0, bus::Owner::Player).is_some());
                    host.player_off(60).unwrap();
                }
                host.select_instrument(Instrument::Vibraphone).unwrap();
                host.player_on_normalized(67, 0.8).unwrap();
                step(&mut renderer, &mut host, 0.2);
                host.player_off(67).unwrap();
                host.loop_command(Command::Finish(String::new())).unwrap();
                let finished = host.snapshot().looper.unwrap();
                assert_eq!(finished.notes.len(), 2);
                let second = finished.notes.iter().find(|note| note.track == 1).unwrap();
                assert_eq!(second.midi, 67.0);
                assert!((second.beat - before).abs() < 0.02);
                assert!((second.duration - 0.4).abs() < 0.02);
                assert_eq!(
                    &finished.instruments[..2],
                    &[Some(Instrument::Rhodes), Some(Instrument::Vibraphone)]
                );
                host.loop_command(Command::Undo).unwrap();
                let undone = host.snapshot().looper.unwrap();
                assert_eq!(undone.notes.len(), 1);
                assert_eq!(undone.notes[0].track, 0);
                host.loop_command(Command::Redo).unwrap();
                assert_eq!(host.snapshot().looper.unwrap().notes.len(), 2);
                close(&mut renderer, &mut host);
            }
        }
    }
    #[test]
    fn cycle_recording_keeps_each_pass_together_inside_a_longer_document() {
        for (length, start, end) in [(4.0, 0.0, 4.0), (12.0, 4.0, 8.0), (16.0, 4.0, 12.0)] {
            let (mut renderer, mut host) = fixture();
            let doc = looper::Document::from(note_core::loop_format::sanitize(&json!({
                "version":2,"length":length,"cycle":[start,end],
                "layers":[{"track":0,"notes":[{"beat":start,"midi":60,"duration":0.3,"velocity":0.6}]}]
            }),2).unwrap());
            host.loop_command(Command::Load(doc, String::new()))
                .unwrap();
            host.loop_command(Command::Arm(1.0)).unwrap();
            host.loop_command(Command::Record).unwrap();
            let period = (end - start) / 2.0;
            let mut strikes = Vec::new();
            for (at, midi, on) in [
                (0.25, 67, true),
                (0.5, 67, false),
                (period + 0.15, 69, true),
                (period + 0.4, 69, false),
                (period + 0.7, 71, true),
                (period + 0.85, 71, false),
                (period * 2.0 + 0.2, 72, true),
                (period * 2.0 + 0.4, 72, false),
            ] {
                let wait = (at - host.now()).max(0.0);
                step(&mut renderer, &mut host, wait);
                strikes.push((host.now(), midi, on));
                if on {
                    host.player_on_normalized(midi, 0.7).unwrap();
                } else {
                    host.player_off(midi).unwrap();
                }
            }
            host.loop_command(Command::Finish(String::new())).unwrap();
            host.loop_command(Command::Stop(String::new())).unwrap();
            let Response::Takes(groups) = host.loop_command(Command::Takes(1.0)).unwrap() else {
                panic!("takes")
            };
            assert_eq!(groups.len(), 1);
            let group = &groups[0];
            assert_eq!(
                group
                    .takes
                    .iter()
                    .map(|t| (t.notes, t.active))
                    .collect::<Vec<_>>(),
                [(1, false), (2, false), (1, true)]
            );
            let view = host.snapshot().looper.unwrap();
            let notes = view
                .notes
                .iter()
                .filter(|n| n.track == 1)
                .collect::<Vec<_>>();
            assert_eq!(
                notes.iter().map(|n| n.midi).collect::<Vec<_>>(),
                [67.0, 69.0, 71.0, 72.0]
            );
            for (note, pair) in notes.iter().zip(strikes.as_chunks::<2>().0) {
                let expected = start + ((pair[0].0 - transport::TIMING[2]) * 2.0) % (end - start);
                assert!((note.beat - expected).abs() < 0.02);
                assert!((note.duration - (pair[1].0 - pair[0].0) * 2.0).abs() < 0.02);
            }
            let sounding = |host: &mut Host| {
                host.snapshot()
                    .looper
                    .unwrap()
                    .notes
                    .iter()
                    .filter(|note| note.track == 1 && note.active != Some(false))
                    .map(|note| note.midi)
                    .collect::<Vec<_>>()
            };
            assert_eq!(sounding(&mut host), [72.0]);
            host.loop_command(Command::ChooseTake(
                group.group,
                group.takes[1].take.unwrap(),
            ))
            .unwrap();
            assert_eq!(sounding(&mut host), [69.0, 71.0]);
            host.loop_command(Command::Undo).unwrap();
            assert_eq!(sounding(&mut host), [72.0]);
            host.loop_command(Command::Undo).unwrap();
            assert_eq!(host.snapshot().looper.unwrap().notes.len(), 1);
            host.loop_command(Command::Redo).unwrap();
            assert_eq!(sounding(&mut host), [72.0]);
            close(&mut renderer, &mut host);
        }
    }
    #[test]
    fn cycle_boundary_closes_the_recorded_hold_without_releasing_the_player() {
        let (mut renderer, mut host) = fixture();
        let doc=looper::Document::from(note_core::loop_format::sanitize(&json!({
            "version":2,"length":12,"cycle":[4,8],
            "layers":[{"track":0,"notes":[{"beat":4,"midi":60,"duration":0.3,"velocity":0.6}]}]
        }),2).unwrap());
        host.loop_command(Command::Load(doc, String::new()))
            .unwrap();
        host.loop_command(Command::Arm(1.0)).unwrap();
        host.loop_command(Command::Record).unwrap();
        step(&mut renderer, &mut host, 1.75);
        host.player_on_normalized(74, 0.7).unwrap();
        step(&mut renderer, &mut host, 0.4);
        assert!(host.bus.voice_at(74.0, bus::Owner::Player).is_some());
        let view = host.snapshot().looper.unwrap();
        let notes = view
            .notes
            .iter()
            .filter(|n| n.track == 1)
            .collect::<Vec<_>>();
        assert_eq!(notes.len(), 1);
        assert!((notes[0].beat + notes[0].duration - 8.0).abs() < 1e-10);
        assert!(view.pass.is_empty());
        host.player_off(74).unwrap();
        host.loop_command(Command::Finish(String::new())).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().notes.len(), 2);
        close(&mut renderer, &mut host);
    }
    #[test]
    fn seeking_past_an_attack_keeps_its_release_separate_from_the_next_attack() {
        let (mut renderer, mut host) = fixture();
        let data = note_core::loop_format::sanitize(&json!({"version":2,"length":8,"layers":[
            {"track":0,"notes":[{"id":1,"beat":0,"midi":60,"duration":4,"velocity":0.7},
                {"id":2,"beat":3,"midi":60,"duration":3,"velocity":0.6}]}
        ]}), note_core::config::TRACK_COUNT).unwrap();
        host.loop_command(Command::Load(data.into(), String::new())).unwrap();
        host.loop_command(Command::Locate(2.)).unwrap();
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.25);
        let key = bus::Owner::Loop(Some(0));
        assert!(host.bus.voice_at(60., key).is_none());
        step(&mut renderer, &mut host, 0.5);
        let second = host.bus.voice_at(60., key).unwrap();
        step(&mut renderer, &mut host, 0.6);
        assert_eq!(host.bus.voice_at(60., key), Some(second));
        step(&mut renderer, &mut host, 0.85);
        assert!(host.bus.voice_at(60., key).is_none());
        close(&mut renderer, &mut host);
    }
    #[test]
    fn mute_glides_prebuilt_onsets_and_keeps_every_sounding_owner() {
        let (mut renderer, mut host) = fixture();
        let data = note_core::loop_format::sanitize(
            &json!({"version":2,"length":4,"layers":[
                {"track":0,"notes":[{"beat":0.1,"midi":60,"duration":2,"velocity":0.7}]},
                {"track":1,"notes":[{"beat":0,"midi":67,"duration":4,"velocity":0.6}]}
            ]}),
            note_core::config::TRACK_COUNT,
        )
        .unwrap();
        host.loop_command(Command::Load(data.into(), String::new()))
            .unwrap();
        let score =
            serde_json::from_str::<InputScore>(r#"{"bpm":120,"events":[[0,1,72,0.7],[8,0,72,0]]}"#)
                .unwrap()
                .into_score(10.0)
                .unwrap();
        host.start(score).unwrap();
        // Establish the independently scheduled score owner before placing
        // a near-future Tracks onset inside its 100 ms lookahead.
        step(&mut renderer, &mut host, 0.2);
        host.player_on_normalized(84, 0.7).unwrap();
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.03);
        assert!(
            host.pending.values().any(|p| matches!(
                p,
                Pending::On {
                    voice: Some(_),
                    owner: bus::Owner::Loop(Some(0)),
                    ..
                }
            )),
            "An actual prebuilt onset is waiting ahead of the audio clock"
        );
        let other = host.bus.voice_at(67.0, bus::Owner::Loop(Some(1))).unwrap();
        let player = host.bus.voice_at(84.0, bus::Owner::Player).unwrap();
        let score = host.bus.voice_at(72.0, bus::Owner::Demo).unwrap();
        host.loop_command(Command::Mute(0.0, true)).unwrap();
        step(&mut renderer, &mut host, 0.12);
        // Even a future attack remains in musical time under a muted strip.
        let muted = host.bus.voice_at(60.0, bus::Owner::Loop(Some(0))).unwrap();
        assert_eq!(
            host.bus.voice_at(67.0, bus::Owner::Loop(Some(1))),
            Some(other)
        );
        host.loop_command(Command::Mute(0.0, false)).unwrap();
        let resumed = host.bus.voice_at(60.0, bus::Owner::Loop(Some(0))).unwrap();
        assert_eq!(muted, resumed);
        assert_eq!(
            host.bus.voice_at(67.0, bus::Owner::Loop(Some(1))),
            Some(other)
        );
        host.loop_command(Command::Solo(0.0, true)).unwrap();
        step(&mut renderer, &mut host, 0.02);
        assert_eq!(host.bus.voice_at(67.0, bus::Owner::Loop(Some(1))), Some(other));
        assert_eq!(
            host.bus.voice_at(60.0, bus::Owner::Loop(Some(0))),
            Some(resumed)
        );
        assert_eq!(host.bus.voice_at(84.0, bus::Owner::Player), Some(player));
        assert_eq!(host.bus.voice_at(72.0, bus::Owner::Demo), Some(score));
        close(&mut renderer, &mut host);
    }
    #[test]
    fn cancelling_future_loop_voices_keeps_score_and_player_owners() {
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Load(document(), String::new()))
            .unwrap();
        let score =
            serde_json::from_str::<InputScore>(r#"{"bpm":120,"events":[[0,1,72,0.7],[8,0,72,0]]}"#)
                .unwrap()
                .into_score(10.0)
                .unwrap();
        host.start(score).unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        host.loop_command(Command::Play).unwrap();
        // Future notes are admitted by the shared looper's first interval tick.
        // Advance past that tick while both future onsets are still pending.
        step(&mut renderer, &mut host, 0.03);
        assert!(host.pending.values().any(|p| matches!(
            p,
            Pending::On {
                owner: bus::Owner::Loop(Some(0)),
                ..
            }
        )));
        host.loop_command(Command::Stop(String::new())).unwrap();
        assert!(host.pending.values().any(|p| matches!(
            p,
            Pending::On {
                owner: bus::Owner::Demo,
                ..
            }
        )));
        assert!(!host.pending.values().any(|p| matches!(
            p,
            Pending::On {
                owner: bus::Owner::Loop(_),
                ..
            }
        )));
        step(&mut renderer, &mut host, 0.2);
        assert!(host.bus.voice_at(60.0, bus::Owner::Player).is_some());
        assert!(host.bus.voice_at(72.0, bus::Owner::Demo).is_some());
        assert!(host.bus.voice_at(60.0, bus::Owner::Loop(Some(0))).is_none());
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.05);
        host.stop_playback().unwrap();
        assert!(host.bus.voice_at(72.0, bus::Owner::Demo).is_none());
        assert!(host.bus.voice_at(60.0, bus::Owner::Player).is_some());
        assert!(host.bus.voice_at(60.0, bus::Owner::Loop(Some(0))).is_some());
        close(&mut renderer, &mut host);
    }
    #[test]
    fn editing_and_undo_use_the_same_document_and_refresh_owned_views() {
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Load(document(), String::new()))
            .unwrap();
        let original = host.snapshot().looper.unwrap();
        let id = original.notes[0].id.unwrap();
        host.loop_command(Command::DeleteNote(id)).unwrap();
        assert!(host.snapshot().looper.unwrap().notes.is_empty());
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().notes.len(), 1);
        host.loop_command(Command::Redo).unwrap();
        assert!(host.snapshot().looper.unwrap().notes.is_empty());
        assert_eq!(
            original.notes.len(),
            1,
            "an earlier immutable GUI view remains owned"
        );
        close(&mut renderer, &mut host);
    }
    #[test]
    fn focus_release_finalizes_player_intents_and_close_commits_held_recording() {
        let (mut renderer, mut host) = fixture();
        host.loop_command(Command::Record).unwrap();
        host.player_on_normalized(60, 0.7).unwrap();
        step(&mut renderer, &mut host, 0.2);
        host.release_player().unwrap();
        step(&mut renderer, &mut host, 0.2);
        host.player_on_normalized(64, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.2);
        close(&mut renderer, &mut host);
        let view = host.snapshot().looper.unwrap();
        assert_eq!(view.notes.len(), 2);
        assert!(view
            .notes
            .iter()
            .all(|n| n.duration > 0.3 && n.duration < 0.5));
        assert_eq!(view.state.state, looper::Mode::Paused);
        assert!(host
            .loop_command(Command::Record)
            .unwrap_err()
            .contains("disposed"));
    }
}
