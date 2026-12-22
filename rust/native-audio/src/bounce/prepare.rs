//! Preparing a bounce: a fresh renderer and host load the song and every
//! resource it plays (instruments, library installs, the Piano's
//! recordings, takes, drum kit, chains and racks) without rendering: the
//! clock stays at 0 however long files take.
use super::render::pull_frames;
use super::song::custom_ids;
use super::takes::{missing_takes, playing_takes, Links};
use super::{Bounce, Result, Setup, Song, Stop, BOUNCE_BAR, STOPPED, TAIL_CAP_SECONDS};
use crate::control::{audio_tracks::TakeState, Host, LoopLoadGuard, PlanOutcome, PutError};
use crate::library;
use crate::render::{Renderer, SeededEntropy};
use note_core::looper::{self, Command};
use note_dsp::mixer::Mix;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// A bounce whose takes do not fit the memory it may use.
const NO_ROOM: &str = "There is not enough memory to bounce every take this song plays. Remove some takes, then export again.";
/// Preparation (files, recordings, plans) must finish within this.
pub(super) const READY_TIMEOUT: Duration = Duration::from_secs(60);
/// The host keeps this much capture between drains (each pull drains it).
pub(super) const CAPTURE_SECONDS: f64 = 2.0;
/// Host noise for every bounce ("NOTEboun").
const SEED: u64 = 0x4e4f_5445_626f_756e;

impl Bounce {
    /// Load `song` into a fresh renderer and host and wait (without
    /// rendering) until everything it plays is in place.
    pub fn prepare(song: Song, setup: &Setup) -> Result<Self> {
        Self::prepare_stoppable(song, setup, None)
    }
    /// [`Bounce::prepare`] that `stop` ends (with [`STOPPED`]) between its
    /// steps and in its waits; the bounce it makes stops in its render too.
    pub fn prepare_stoppable(song: Song, setup: &Setup, stop: Option<Stop>) -> Result<Self> {
        Self::prepare_mix(song, setup, stop, Mix::FULL)
    }
    /// [`Bounce::prepare_stoppable`] keeping `mix` of the mix: one strip
    /// alone, with or without the master stage and the space (a stem,
    /// `bounce/stems.rs`).
    pub fn prepare_mix(song: Song, setup: &Setup, stop: Option<Stop>, mix: Mix) -> Result<Self> {
        Self::prepare_with(song, setup, stop, mix, None)
    }
    /// [`Bounce::prepare_mix`]; with `visuals`, the host publishes the visual
    /// events the song sends there, as the live session's host does for its
    /// page (attached before any voice is made: a film's bounce, `film.rs`).
    pub(crate) fn prepare_with(
        song: Song,
        setup: &Setup,
        stop: Option<Stop>,
        mix: Mix,
        visuals: Option<std::sync::mpsc::SyncSender<crate::control::VisualEvent>>,
    ) -> Result<Self> {
        if stop.as_ref().is_some_and(|s| s.load(Ordering::Acquire)) {
            return Err(STOPPED.into());
        }
        if !(8000..=192000).contains(&setup.rate) {
            return Err("The session's sample rate is out of range.".into());
        }
        let _entropy = SeededEntropy::enter(SEED);
        let mut document = song.document;
        let takes = match &setup.takes {
            Some(dir) => Some(Links::new(dir, &document, song.tempo)?),
            None if document.layers.iter().any(|l| l.audio.is_some()) => {
                return Err("The song's takes have no folder.".into())
            }
            None => None,
        };
        // A track that names no instrument plays the session's selection.
        let fallback = looper::InstrumentId::from(song.fallback.id());
        for id in document.instruments.iter_mut().filter(|id| id.is_none()) {
            *id = Some(fallback.clone());
        }
        let customs = custom_ids(&document);
        let (mut renderer, port) = Renderer::with_mix(setup.rate, mix)?;
        renderer.enable_offline_workers();
        let tracks = renderer
            .take_tracks()
            .ok_or("The bounce renderer has no audio tracks.")?;
        let mut host = Host::interactive_with_instruments(
            port,
            setup.rate,
            Some(CAPTURE_SECONDS),
            // Only what the song plays: every bound plan's chain runs.
            setup
                .instruments
                .detached_with(|id| customs.iter().any(|c| c == id)),
        )?;
        host.static_mix_before_load();
        if let Some(sender) = visuals {
            host.attach_visual_events(sender)?;
        }
        host.attach_audio_tracks(tracks)?;
        // Only the takes the song plays, within what the session leaves.
        host.load_only_playing_takes()?;
        if let Some(bytes) = setup.clip_budget {
            host.set_audio_clip_budget(bytes)?;
        }
        if let Some(links) = &takes {
            host.set_audio_directory(links.dir.clone())?;
        }
        // Sampled drum pads play from the session's store (read only).
        if let Some(dir) = &setup.takes {
            host.set_drum_sample_store(dir.join(crate::drum_sample::SAMPLES_DIR));
        }
        if let Some(paths) = &setup.library {
            host.set_library_characters(library::character_documents(paths))?;
        }
        // Preferences accept the legacy built-ins. A portable song can also
        // carry envelopes for stock suite and library IDs; restore those once
        // its instruments are installed and the arrangement is selected.
        let mut preferences = song.settings;
        let built_in = |id: &str| note_core::instrument_catalog::by_id(id).is_some();
        let song_mix = preferences
            .sounds
            .keys()
            .any(|id| !built_in(id))
            .then(|| note_core::song_mix::SongMix::of(&preferences, None));
        preferences.sounds.retain(|id, _| built_in(id));
        host.restore_music_settings(preferences)?;
        // Keep the arrangement intact for a cut. In particular, a selected drum outro
        // may run beyond the point where automatic exports stop the pattern.
        let beats = if let Some(range) = song.range {
            document.end_set = true;
            range[1]
        } else {
            document.music_end(BOUNCE_BAR, true)
        };
        // Drums in Pattern mode repeat their pattern to the song's end
        // (`Document::pattern_end`) and stop there, as a song played
        // through stops at its length: the bounce's song is as long as the
        // export, so no beat runs on into the ring-out. (That end is a bar
        // line, a length the song format holds.)
        if document
            .drums
            .as_deref()
            .is_some_and(|d| d.mode == note_core::drum_machine::Mode::Pattern && d.has_beat())
            && song.range.is_none()
            && beats < document.length
            && beats >= 1.0
            && beats.fract() == 0.0
        {
            document.length = beats;
        }
        let mut bounce = Self {
            renderer,
            host: Box::new(host),
            rate: setup.rate,
            frame: 0,
            beats,
            cap_seconds: if song.range.is_some() { 0.0 } else { TAIL_CAP_SECONDS },
            from_beat: song.range.map(|range| range[0]),
            tempo: song.tempo,
            output: vec![0.0; pull_frames(setup.rate) * 2],
            _takes: takes,
            missing: Vec::new(),
            stop,
            film: None,
        };
        bounce.install_library(&customs, setup.library.as_ref())?;
        let keys = Host::loop_load_sample_keys(
            &mut document,
            &song.fallback,
            setup.rate,
            bounce.host.instruments(),
        )?;
        let preparation = bounce.host.prepare_piano_samples(&keys)?;
        bounce.wait("the Piano's recordings", |host| {
            host.piano_preparation_ready(preparation)
        })?;
        let view = bounce
            .host
            .snapshot()
            .looper
            .ok_or("No bounce arrangement.")?;
        let guard = LoopLoadGuard {
            revision: view.revision,
            settings_revision: bounce.host.settings_revision(),
        };
        bounce
            .host
            .replace_loop_document(document, song.tempo, guard)?;
        if let Some(mix) = song_mix {
            bounce.host.apply_song_mix(&mix)?;
        }
        bounce.host.cancel_piano_preparation(preparation)?;
        bounce.host.loop_command(Command::SetLoop(false))?;
        bounce.host.loop_command(Command::Locate(0.0))?;
        bounce.wait("the song's instruments and takes", |host| {
            ready(host, &customs)
        })?;
        bounce.missing = missing_takes(&bounce.host);
        Ok(bounce)
    }
    /// Takes the song plays that are missing: they bounce as silence.
    pub fn missing(&self) -> &[String] {
        &self.missing
    }
    /// Install the folder instruments the song plays that the detached set
    /// gave up (their recordings must be in this renderer).
    fn install_library(&mut self, ids: &[String], paths: Option<&library::Paths>) -> Result<()> {
        let mut left = library::Budget::DEFAULT.library_bytes;
        for id in ids {
            self.stopped()?;
            if self.host.instruments().has(id) {
                continue;
            }
            let rate = self.rate;
            let load = || {
                match (paths, note_instrument::suite(id)) {
                    (_, Some(json)) => library::load_bundled(id, json, rate),
                    (Some(paths), None) => library::load_instrument(
                        &paths.instruments.join(id),
                        rate,
                        library::Budget::DEFAULT,
                        left,
                    ),
                    (None, None) => Err(library::Failure::one(library::Issue::new(
                        library::DEFINITION,
                        None,
                        "not installed",
                    ))),
                }
                .map_err(|failure| {
                    let why = failure
                        .issues
                        .first()
                        .map_or(String::new(), |i| format!(": {}", i.message));
                    format!("The song's instrument {id} did not load{why}")
                })
            };
            let started = Instant::now();
            loop {
                let prepared = load()?;
                let bytes = prepared.bytes();
                match self.host.put_library(prepared) {
                    Ok(_) => {
                        left = left.saturating_sub(bytes);
                        break;
                    }
                    // The queue is full: let the renderer take it, then again.
                    Err(PutError::Busy(_)) if started.elapsed() < READY_TIMEOUT => {
                        self.settle_once()?;
                    }
                    Err(error) => return Err(format!("The song's instrument {id}: {error}")),
                }
            }
        }
        Ok(())
    }
    /// One preparation step: the renderer takes its queue, the host its
    /// acknowledgments and worker results. The clock does not move.
    fn settle_once(&mut self) -> Result<()> {
        self.stopped()?;
        self.renderer.service();
        self.host.pump(0.0)?;
        self.fault()?;
        std::thread::sleep(Duration::from_millis(1));
        Ok(())
    }
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Host) -> Result<bool>) -> Result<()> {
        let mut started = Instant::now();
        let mut followed = None;
        // Done twice running with nothing queued: every packet a step's
        // results sent has been taken too.
        let mut quiet = 0;
        while quiet < 2 {
            self.settle_once()?;
            if done(&mut self.host)? && self.host.port.commands.pending() == 0 {
                quiet += 1;
            } else {
                quiet = 0;
            }
            // Fitting long takes to the tempo takes its time: only a wait
            // that gets nowhere is one too long.
            let following = self.host.audio_catching_up();
            if following != followed {
                followed = following;
                started = Instant::now();
            }
            if started.elapsed() > READY_TIMEOUT {
                return Err(format!("Preparing {what} for the bounce timed out."));
            }
        }
        Ok(())
    }
    /// Asked to stop: [`STOPPED`].
    pub(super) fn stopped(&self) -> Result<()> {
        match &self.stop {
            Some(stop) if stop.load(Ordering::Acquire) => Err(STOPPED.into()),
            _ => Ok(()),
        }
    }
    pub(super) fn fault(&self) -> Result<()> {
        match self.host.port.shared.fault() {
            None => Ok(()),
            Some(fault) => Err(format!("The bounce renderer stopped: {}", fault.message())),
        }
    }
}
/// Every instrument the song plays is bound and every take it plays is in
/// memory at the song's tempo or missing (a missing take plays as silence, as it does live); a
/// refused instrument, or a take with no room in memory, is an error.
fn ready(host: &mut Host, customs: &[String]) -> Result<bool> {
    // A song with drums plays its kit (installed as the song loads) and
    // its pads' samples (resident, or missing: the kit plays those).
    if !host.drum_kit_ready()? || !host.drum_samples_ready() {
        return Ok(false);
    }
    // Each track's own chain is on its slot before the first note
    // (`Host::track_plays`).
    if !host.track_sounds_settled()? {
        return Ok(false);
    }
    // Each strip's rack is in before the first note.
    if !host.racks_settled() {
        return Ok(false);
    }
    for id in customs {
        match host.plan_outcome(id) {
            Some(PlanOutcome::Bound { .. }) => {}
            Some(PlanOutcome::Refused(error)) => {
                return Err(format!("The song's instrument {id} cannot play: {error}"))
            }
            _ => return Ok(false),
        }
    }
    if let Some(why) = host.audio_left_behind() {
        return Err(why.into());
    }
    let Some(audio) = host.audio_snapshot() else {
        return Ok(true);
    };
    for id in playing_takes(host) {
        match audio.takes.iter().find(|t| t.id == id) {
            Some(t) if t.state == TakeState::Ready && t.loaded => {}
            Some(t) if t.state == TakeState::Missing => {}
            Some(t) if t.no_room => return Err(NO_ROOM.into()),
            _ => return Ok(false),
        }
    }
    Ok(true)
}
