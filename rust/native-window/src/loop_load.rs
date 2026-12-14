//! Prepared loop replacement. Schema/score planning runs before the music FIFO;
//! the coordinator waits for cache ownership, then checks both live revisions.
use note_native_audio::control::{
    Choice, Host, Instruments, LoopLoadGuard, LoopLoadReceipt, PianoKey,
};
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::mpsc::SyncSender;

#[derive(Clone, Debug)]
pub struct Prepared {
    /// None: an empty song (the looper is emptied, its tempo kept).
    document: Option<note_core::looper::Document>,
    tempo: f64,
    keys: Vec<PianoKey>,
    /// A song's stored mix (`note_core::song_mix`), applied with its music
    /// (`Host::open_song_document`). Only a song open gives one: the page's
    /// own loads (an arrangement, Clear all's undo) never change the mix.
    mix: Option<Value>,
}
impl Prepared {
    /// An empty song's load: the looper empties, under the same guard.
    pub fn empty() -> Self {
        Self {
            document: None,
            tempo: 0.0,
            keys: Vec::new(),
            mix: None,
        }
    }
    /// The song's stored mix goes with its music.
    pub fn with_mix(mut self, mix: Option<&Value>) -> Self {
        self.mix = mix.filter(|m| m.is_object()).cloned();
        self
    }
    /// Ordinary worker only. Accept the established stored formats through the
    /// same sanitizer used by startup persistence, with its existing byte limit.
    /// An old song opens on the suite when `instruments` (the app's set) has
    /// it, and only the migrated instruments' recordings are prepared; a track
    /// that names no instrument plays `fallback`, the selection.
    pub fn read(
        value: &Value,
        tempo: f64,
        fallback: &Choice,
        rate: u32,
        instruments: &Instruments,
    ) -> Result<Self, String> {
        if !tempo.is_finite()
            || !(note_core::transport::TEMPO_MIN..=note_core::transport::TEMPO_MAX).contains(&tempo)
        {
            return Err("Invalid arrangement tempo.".into());
        }
        if serde_json::to_vec(value)
            .map_err(|error| error.to_string())?
            .len() as u64
            > crate::persistence::MAX_FILE_BYTES
        {
            return Err("This arrangement exceeds the native file size limit.".into());
        }
        let mut document =
            note_core::loop_format::sanitize_audio(value, note_core::config::TRACK_COUNT)
                .ok_or("This arrangement is invalid or unsupported.")?
                .into();
        let keys = Host::loop_load_sample_keys(&mut document, fallback, rate, instruments)?;
        Ok(Self {
            document: Some(document),
            tempo,
            keys,
            mix: None,
        })
    }
}

#[derive(Default)]
pub(crate) struct Control {
    sequence: u64,
    current: Option<(u64, String)>,
    cancelled: VecDeque<String>,
}
impl Control {
    pub(crate) fn admit(&mut self, request: String) -> Result<u64, String> {
        if request.is_empty()
            || request.len() > 64
            || !request
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err("Invalid native load request identity.".into());
        }
        if self.cancelled.contains(&request)
            || self
                .current
                .as_ref()
                .is_some_and(|(_, current)| *current == request)
        {
            return Err("This arrangement load was cancelled or already submitted.".into());
        }
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or("Native load identity exhausted.")?;
        self.sequence = sequence;
        self.current = Some((sequence, request));
        Ok(sequence)
    }
    pub(crate) fn is_current(&self, sequence: u64) -> bool {
        self.current
            .as_ref()
            .is_some_and(|(current, _)| *current == sequence)
    }
    pub(crate) fn cancel(&mut self, request: Option<&str>) -> bool {
        let identity = request
            .map(str::to_owned)
            .or_else(|| self.current.as_ref().map(|(_, current)| current.clone()));
        if let Some(identity) =
            identity.filter(|identity| identity.len() <= 64 && !self.cancelled.contains(identity))
        {
            if self.cancelled.len() == 128 {
                self.cancelled.pop_front();
            }
            self.cancelled.push_back(identity);
        }
        if self
            .current
            .as_ref()
            .is_some_and(|(_, current)| request.is_none_or(|request| request == current))
        {
            self.current = None;
            return true;
        }
        false
    }
}
#[derive(Clone, Debug)]
pub struct Request {
    pub(crate) prepared: Prepared,
    pub(crate) guard: LoopLoadGuard,
    pub(crate) generation: u64,
    pub(crate) reply: SyncSender<Result<LoopLoadReceipt, String>>,
}
struct Pending {
    request: Request,
    preparation: u64,
    started: f64,
}
#[derive(Default)]
pub(crate) struct Loader {
    active: Option<Pending>,
}
impl Loader {
    pub(crate) fn loading(&self) -> bool {
        self.active.is_some()
    }
    pub(crate) fn begin(
        &mut self,
        host: &mut Host,
        request: Request,
        wall: f64,
        current: bool,
    ) -> Result<(), String> {
        if !current {
            let _ = request.reply.try_send(Err(
                "This arrangement load was cancelled or superseded.".into(),
            ));
            return Ok(());
        }
        self.cancel(host, "This arrangement load was superseded.")?;
        let admission = host
            .check_loop_load(request.guard)
            .and_then(|()| host.prepare_piano_samples(&request.prepared.keys));
        match admission {
            Ok(preparation) => {
                self.active = Some(Pending {
                    request,
                    preparation,
                    started: wall,
                })
            }
            Err(error) => {
                let _ = request.reply.try_send(Err(error));
            }
        }
        Ok(())
    }
    pub(crate) fn cancel(&mut self, host: &mut Host, message: &str) -> Result<(), String> {
        if let Some(active) = self.active.take() {
            host.cancel_piano_preparation(active.preparation)?;
            let _ = active.request.reply.try_send(Err(message.into()));
        }
        Ok(())
    }
    pub(crate) fn poll(
        &mut self,
        host: &mut Host,
        wall: f64,
        current: impl FnOnce(u64) -> bool,
    ) -> Result<(), String> {
        let Some(active) = &self.active else {
            return Ok(());
        };
        let state = if !current(active.request.generation) {
            Err("This arrangement load was cancelled or superseded.".into())
        } else if wall - active.started >= crate::waits::LOADER_SECONDS as f64 {
            Err(
                "Preparing this arrangement timed out. Your previous arrangement is unchanged."
                    .into(),
            )
        } else {
            host.check_loop_load(active.request.guard)
                .and_then(|()| host.piano_preparation_ready(active.preparation))
        };
        if matches!(state, Ok(false)) {
            return Ok(());
        }
        let active = self.active.take().unwrap();
        let prepared = active.request.prepared;
        let result = state.and_then(|_| {
            host.open_song_document(
                prepared.document,
                prepared.tempo,
                prepared.mix.as_ref(),
                active.request.guard,
            )
        });
        host.cancel_piano_preparation(active.preparation)?;
        let _ = active.request.reply.try_send(result);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../audio-assets/tests/support/piano_bank.rs"]
mod piano_bank;

#[cfg(test)]
mod tests {
    use super::*;
    use note_core::looper::{Command, Mode};
    use note_native_audio::control::Instrument;
    use note_native_audio::render::{Renderer, BLOCK};
    use serde_json::json;
    use std::{
        sync::mpsc::{self, Receiver, TryRecvError},
        time::{Duration, Instant},
    };
    fn document(pitch: u8, instrument: &str) -> Value {
        json!({"version":2,"length":8,"muted":[false,false],"soloed":[false,false],"quantize":[0,0],
            "instruments":[instrument,"lofi"],"layers":[
                {"track":0,"span":[0,8],"notes":[{"id":1,"midi":pitch,"beat":0,"duration":2,"velocity":0.7}]},
                {"track":1,"span":[0,8],"notes":[{"id":2,"midi":67,"beat":1,"duration":2,"velocity":0.6}]}]})
    }
    fn fixture() -> (Renderer, Host) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_piano_assets(piano_bank::directory()).unwrap();
        let mut initial = document(60, "glass");
        initial["instruments"][1] = json!("organ");
        host.loop_command(Command::Load(
            note_core::loop_format::sanitize(&initial, note_core::config::TRACK_COUNT)
                .unwrap()
                .into(),
            String::new(),
        ))
        .unwrap();
        host.set_loop_tempo(137.0).unwrap();
        (renderer, host)
    }
    fn guard(host: &Host) -> LoopLoadGuard {
        LoopLoadGuard {
            revision: host.snapshot().looper.unwrap().revision,
            settings_revision: host.settings_revision(),
        }
    }
    fn current(host: &Host) -> (Value, note_core::music_settings::MusicSettings) {
        (
            serde_json::to_value(&*host.snapshot().looper.unwrap().document).unwrap(),
            host.music_settings(),
        )
    }
    fn begin(
        loader: &mut Loader,
        host: &mut Host,
        value: Value,
        generation: u64,
    ) -> Receiver<Result<LoopLoadReceipt, String>> {
        let prepared = Prepared::read(
            &value,
            151.0,
            &host.snapshot().choice,
            48000,
            &host.instruments().clone(),
        )
        .unwrap();
        let (reply, receive) = mpsc::sync_channel(1);
        loader
            .begin(
                host,
                Request {
                    prepared,
                    guard: guard(host),
                    generation,
                    reply,
                },
                0.0,
                true,
            )
            .unwrap();
        receive
    }
    fn pump(renderer: &mut Renderer, host: &mut Host) {
        renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        host.pump(host.now()).unwrap();
    }
    fn finish(
        loader: &mut Loader,
        renderer: &mut Renderer,
        host: &mut Host,
        receiver: &Receiver<Result<LoopLoadReceipt, String>>,
        generation: u64,
    ) -> Result<LoopLoadReceipt, String> {
        let start = Instant::now();
        loop {
            pump(renderer, host);
            loader
                .poll(host, start.elapsed().as_secs_f64(), |current| {
                    current == generation
                })
                .unwrap();
            match receiver.try_recv() {
                Ok(result) => return result,
                Err(TryRecvError::Empty) => {}
                Err(error) => panic!("{error}"),
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "Load did not complete"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn close(mut renderer: Renderer, mut host: Host) {
        host.stop("load-test").unwrap();
        let start = Instant::now();
        while !host.drained() {
            pump(&mut renderer, &mut host);
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{}",
                host.cleanup()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let piano = host.piano_snapshot();
        assert_eq!(piano.loaded, piano.returned);
        assert_eq!(piano.forced, 0);
    }
    #[test]
    fn prepared_replacement_returns_completed_revision_and_exact_two_track_document() {
        let (mut renderer, mut host) = fixture();
        let old = current(&host);
        let mut loader = Loader::default();
        let value = document(72, "piano");
        let reply = begin(&mut loader, &mut host, value.clone(), 1);
        assert_eq!(current(&host), old, "Preparation must not replace music");
        let receipt = finish(&mut loader, &mut renderer, &mut host, &reply, 1).unwrap();
        let snapshot = host.snapshot();
        let view = snapshot.looper.unwrap();
        assert_eq!(view.revision, receipt.revision);
        assert_eq!(host.settings_revision(), receipt.settings_revision);
        assert_eq!(view.tempo, 151.0);
        assert_eq!(view.state.state, Mode::Paused);
        assert_eq!(
            crate::persistence::public_loop_document(view.document.as_ref().as_ref().unwrap())
                .unwrap(),
            // The desktop's reader: a two-track song, its count said.
            note_core::loop_format::sanitize_audio(&value, 2).unwrap()
        );
        assert_eq!(view.notes.len(), 2);
        assert!(host.piano_snapshot().loaded > 0);
        assert!(loader.active.is_none());
        close(renderer, host);
    }
    /// With the suite installed, an old song's replacement migrates before
    /// its samples are planned, and commits the migrated document. The suite
    /// Piano has been the synthesized (resonator) piano since f898872b
    /// (2026-11-07): it has no samples, so the migrated song plans no keys
    /// and loads none; without the suite the same song still plans the old
    /// sampled Piano's keys. (Written when the suite Piano played the
    /// Salamander samples; red from f898872b until restated.)
    #[test]
    fn an_old_replacement_prepares_and_opens_on_the_suite() {
        let (mut renderer, mut host) = fixture();
        // Both tracks' old ids (piano, lofi) open on the suite Piano.
        host.put_instrument(
            "note-piano",
            include_str!("../../instrument/suite/note-piano.json"),
        )
        .unwrap();
        let prepared = Prepared::read(
            &document(72, "piano"),
            151.0,
            &host.snapshot().choice,
            48000,
            &host.instruments().clone(),
        )
        .unwrap();
        let instruments = |document: &note_core::looper::Document| {
            document
                .instruments
                .iter()
                .map(|id| id.as_ref().map(|id| String::from_utf16_lossy(&id.0)))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            instruments(prepared.document.as_ref().unwrap())[..2],
            [Some("note-piano".into()), Some("note-piano".into())]
        );
        assert!(prepared.keys.is_empty(), "the synthesized Piano has no samples to plan");
        // Without the suite the same song plans the old Piano's keys.
        let old = Prepared::read(
            &document(72, "piano"),
            151.0,
            &host.snapshot().choice,
            48000,
            &Instruments::new(),
        )
        .unwrap();
        assert_eq!(instruments(old.document.as_ref().unwrap())[0].as_deref(), Some("piano"));
        assert!(!old.keys.is_empty(), "the old sampled Piano plans its keys");
        let mut loader = Loader::default();
        let reply = begin(&mut loader, &mut host, document(72, "piano"), 1);
        finish(&mut loader, &mut renderer, &mut host, &reply, 1).unwrap();
        let view = host.snapshot().looper.unwrap();
        assert_eq!(view.instrument_ids[0].as_deref(), Some("note-piano"));
        // Nothing sampled loads for it; the suite Piano is ready to play.
        assert_eq!(host.piano_snapshot().loaded, 0);
        assert!(matches!(
            host.plan_outcome("note-piano"),
            Some(note_native_audio::control::PlanOutcome::Bound { .. })
        ));
        close(renderer, host);
    }
    #[test]
    fn settings_or_note_changes_during_preparation_preserve_the_newer_music() {
        for notes in [false, true] {
            let (mut renderer, mut host) = fixture();
            let mut loader = Loader::default();
            let reply = begin(&mut loader, &mut host, document(72, "piano"), 1);
            if notes {
                host.loop_command(Command::EditNotes(vec![serde_json::from_value(
                    json!({"id":1,"midi":62}),
                )
                .unwrap()]))
                    .unwrap();
            } else {
                host.set_loop_tempo(149.0).unwrap();
            }
            let changed = current(&host);
            assert!(finish(&mut loader, &mut renderer, &mut host, &reply, 1)
                .unwrap_err()
                .contains("music changed"));
            assert_eq!(current(&host), changed);
            close(renderer, host);
        }
    }
    #[test]
    fn schema_instrument_tempo_and_resource_limits_fail_before_music_changes() {
        let (renderer, host) = fixture();
        let before = current(&host);
        let mut invalid = document(72, "piano");
        invalid["version"] = json!(99);
        assert!(Prepared::read(
            &invalid,
            151.0,
            &Choice::Builtin(Instrument::Glass),
            48000,
            &Instruments::new()
        )
        .is_err());
        assert!(Prepared::read(
            &document(72, "Sampler (website)"),
            151.0,
            &Choice::Builtin(Instrument::Glass),
            48000,
            &Instruments::new()
        )
        .is_err());
        assert!(Prepared::read(
            &document(72, "piano"),
            f64::NAN,
            &Choice::Builtin(Instrument::Glass),
            48000,
            &Instruments::new()
        )
        .is_err());
        let mut large = document(72, "piano");
        large["layers"][0]["notes"] = json!((21..=108)
            .step_by(3)
            .flat_map(|midi| [0.01, 0.5, 1.0].map(
                move |velocity| json!({"midi":midi,"beat":0,"duration":1,"velocity":velocity})
            ))
            .collect::<Vec<_>>());
        assert!(Prepared::read(
            &large,
            151.0,
            &Choice::Builtin(Instrument::Glass),
            48000,
            &Instruments::new()
        )
        .unwrap_err()
        .contains("more samples"));
        assert_eq!(current(&host), before);
        close(renderer, host);
    }
    #[test]
    fn failed_samples_preserve_live_input_and_the_complete_previous_document() {
        let (mut renderer, mut host) = fixture();
        host.set_piano_assets("/nonexistent-note-loop-load-assets".into())
            .unwrap();
        host.player_on_normalized(84, 0.7).unwrap();
        for _ in 0..100 {
            pump(&mut renderer, &mut host);
        }
        let before = current(&host);
        let held = host.snapshot().held;
        assert_eq!(held, 1);
        let mut loader = Loader::default();
        let reply = begin(&mut loader, &mut host, document(72, "piano"), 1);
        assert!(finish(&mut loader, &mut renderer, &mut host, &reply, 1)
            .unwrap_err()
            .contains("unavailable"));
        assert_eq!(current(&host), before);
        let after = host.snapshot();
        assert_eq!(after.held, held);
        assert!(after.piano.error.is_none());
        close(renderer, host);
    }
    #[test]
    fn cancellation_supersession_timeout_and_close_release_the_preparation() {
        let (mut renderer, mut host) = fixture();
        let mut loader = Loader::default();
        let before = current(&host);
        let cancelled = begin(&mut loader, &mut host, document(72, "piano"), 1);
        loader.poll(&mut host, 0.0, |_| false).unwrap();
        assert!(cancelled.recv().unwrap().unwrap_err().contains("cancelled"));
        assert_eq!(current(&host), before);
        let old = begin(&mut loader, &mut host, document(72, "piano"), 2);
        let replacement = begin(&mut loader, &mut host, document(76, "piano"), 3);
        assert!(old.recv().unwrap().unwrap_err().contains("superseded"));
        finish(&mut loader, &mut renderer, &mut host, &replacement, 3).unwrap();
        let accepted = current(&host);
        let timeout = begin(&mut loader, &mut host, document(81, "piano"), 4);
        loader.poll(&mut host, 30.0, |_| true).unwrap();
        assert!(timeout.recv().unwrap().unwrap_err().contains("timed out"));
        assert_eq!(current(&host), accepted);
        let closing = begin(&mut loader, &mut host, document(84, "piano"), 5);
        loader.cancel(&mut host, "closing").unwrap();
        assert_eq!(closing.recv().unwrap().unwrap_err(), "closing");
        assert_eq!(current(&host), accepted);
        close(renderer, host);
    }
    #[test]
    fn identities_reject_stale_completion_and_cancel_before_admission() {
        let mut control = Control::default();
        let old = control.admit("old".into()).unwrap();
        let new = control.admit("new".into()).unwrap();
        assert!(!control.is_current(old));
        assert!(control.is_current(new));
        assert!(!control.cancel(Some("old")));
        assert!(control.is_current(new));
        assert!(!control.cancel(Some("not-yet-admitted")));
        assert!(control.admit("not-yet-admitted".into()).is_err());
        assert!(control.cancel(None));
        assert!(!control.is_current(new));
        assert!(control.admit("new".into()).is_err());
    }

    #[test]
    fn busy_or_closing_load_admission_never_uses_the_emergency_lane() {
        let (handle, commands) = crate::session::Handle::for_test(1);
        let generation = handle.reserve_loop_load("busy".into()).unwrap();
        handle
            .try_send(crate::session::Command::Tempo(137.0))
            .unwrap();
        let prepared = Prepared::read(
            &document(72, "piano"),
            151.0,
            &Choice::Builtin(Instrument::Glass),
            48000,
            &Instruments::new(),
        )
        .unwrap();
        assert!(handle
            .request_loop_load(
                generation,
                prepared.clone(),
                LoopLoadGuard {
                    revision: 0,
                    settings_revision: 0
                }
            )
            .is_err());
        assert!(matches!(
            commands.recv().unwrap(),
            crate::session::Command::Tempo(137.0)
        ));
        handle.try_send(crate::session::Command::Off(60)).unwrap();
        commands.recv().unwrap();
        use note_native_audio::lifecycle::{Decision, Intent, Phase, Request};
        let Request::Begun(token) = handle.lifecycle().request_close(Intent::Window) else {
            panic!("a close request begins")
        };
        assert!(handle.reserve_loop_load("closing".into()).is_err());
        assert!(handle
            .request_loop_load(
                generation,
                prepared,
                LoopLoadGuard {
                    revision: 0,
                    settings_revision: 0
                }
            )
            .is_err());
        handle.lifecycle().save_failed(token, Phase::Preparing);
        handle.lifecycle().decide(Decision::KeepOpen).unwrap();
        assert!(handle.reserve_loop_load("resumed".into()).is_ok());
        handle.close();
        assert!(handle.reserve_loop_load("closed".into()).is_err());
    }

    #[test]
    fn recording_refusal_preserves_the_unfinished_take_and_held_input() {
        let (mut renderer, mut host) = fixture();
        host.set_count_in(0).unwrap();
        host.loop_command(Command::Record).unwrap();
        host.player_on_normalized(84, 0.7).unwrap();
        for _ in 0..100 {
            pump(&mut renderer, &mut host);
        }
        let before = current(&host);
        let snapshot = host.snapshot();
        assert_eq!(snapshot.looper.unwrap().state.state, Mode::Overdubbing);
        let mut loader = Loader::default();
        let reply = begin(&mut loader, &mut host, document(72, "piano"), 1);
        assert!(reply
            .recv()
            .unwrap()
            .unwrap_err()
            .contains("Finish recording"));
        assert_eq!(current(&host), before);
        assert_eq!(host.snapshot().held, snapshot.held);
        assert_eq!(
            host.snapshot().looper.unwrap().state.state,
            Mode::Overdubbing
        );
        assert!(loader.active.is_none());
        close(renderer, host);
    }
}
