//! Native file/thread services around the shared cache and voice policies.
use super::*;
use note_audio_assets::{
    cache::{self, Cache},
    decode_flac,
    pending::PendingVoices,
    MAX_ENCODED_BYTES,
};
use note_dsp::piano::{Key, Plan, PreparedSample, SampleToken, LAYERS};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::AtomicBool,
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
        Arc,
    },
    thread::{self, JoinHandle},
};

#[derive(Clone, Debug, Default)]
pub struct PianoSnapshot {
    pub queued: usize,
    pub preparing: usize,
    pub cached: usize,
    pub owned: usize,
    pub owned_bytes: usize,
    pub pending: usize,
    pub workers: usize,
    pub loaded: u64,
    pub returned: u64,
    pub forced: usize,
    pub error: Option<String>,
}
#[derive(Clone, Copy)]
struct Job {
    token: SampleToken,
    key: Key,
}
struct ResultRow {
    job: Job,
    pcm: std::result::Result<note_dsp::sample::Pcm, String>,
}
struct Active {
    job: Job,
    started: f64,
    result: Option<std::result::Result<note_dsp::sample::Pcm, String>>,
}
struct Worker {
    send: Option<SyncSender<Option<Job>>>,
    receive: Receiver<ResultRow>,
    handle: Option<JoinHandle<()>>,
    active: Option<Active>,
}
struct Preparation {
    id: u64,
    keys: Vec<(Key, Option<SampleToken>)>,
    error: Option<String>,
}
pub(super) struct PianoHost {
    root: PathBuf,
    rate: u32,
    cache: Cache,
    workers: Vec<Worker>,
    requests: PendingVoices,
    closing: bool,
    close_flag: Arc<AtomicBool>,
    warmed: bool,
    loaded: u64,
    returned: u64,
    forced: usize,
    error: Option<String>,
    preparation: Option<Preparation>,
    preparation_id: u64,
    /// Jobs admitted only for a preparation may finish after cancellation. Their
    /// expected failures belong to that request, unless a live voice also needs it.
    preparation_keys: Vec<Key>,
}
fn cache_error(e: cache::Error) -> String {
    format!("Piano cache: {e:?}")
}
fn decode(root: &Path, rate: u32, key: Key) -> std::result::Result<note_dsp::sample::Pcm, String> {
    if root.as_os_str().is_empty() {
        return Err("Piano sample unavailable: no external sample bank was configured.".into());
    }
    let path = root.join(cache::file_name(key).map_err(cache_error)?);
    let file = std::fs::File::open(&path)
        .map_err(|e| format!("Piano sample unavailable: {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_ENCODED_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Piano sample read failed: {e}"))?;
    decode_flac(&bytes, f64::from(rate)).map_err(|e| e.to_string())
}
impl PianoHost {
    pub fn new(rate: u32) -> Self {
        Self {
            root: std::env::var_os("NOTE_PIANO_ASSETS").map(PathBuf::from).unwrap_or_default(),
            rate,
            cache: Cache::new(cache::Limits::default()).unwrap(),
            workers: Vec::new(),
            requests: PendingVoices::default(),
            closing: false,
            close_flag: Arc::new(AtomicBool::new(false)),
            warmed: false,
            loaded: 0,
            returned: 0,
            forced: 0,
            error: None,
            preparation: None,
            preparation_id: 0,
            preparation_keys: Vec::new(),
        }
    }
    fn spawn(&mut self) -> Result<()> {
        if !self.workers.is_empty() {
            return Ok(());
        }
        for n in 0..cache::PREPARATIONS {
            let (send, input) = mpsc::sync_channel::<Option<Job>>(1);
            let (output, receive) = mpsc::sync_channel(1);
            let root = self.root.clone();
            let rate = self.rate;
            let closed = self.close_flag.clone();
            let handle = thread::Builder::new()
                .name(format!("NOTE sample {n}"))
                .spawn(move || {
                    while let Ok(Some(job)) = input.recv() {
                        let pcm = if closed.load(Ordering::Acquire) {
                            Err("Piano loader closed.".into())
                        } else {
                            decode(&root, rate, job.key)
                        };
                        if output.send(ResultRow { job, pcm }).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            self.workers.push(Worker {
                send: Some(send),
                receive,
                handle: Some(handle),
                active: None,
            });
        }
        Ok(())
    }
    fn request(&mut self, id: u32, plan: Plan, mode_mask: u32) -> Result<()> {
        self.requests
            .request(&mut self.cache, id, plan, mode_mask)
            .map_err(cache_error)
    }
    pub(super) fn cancel(&mut self, id: u32) -> Result<()> {
        self.requests
            .cancel(&mut self.cache, id)
            .map_err(cache_error)
    }
    fn close(&mut self) -> Result<()> {
        self.cancel_preparation()?;
        self.closing = true;
        self.close_flag.store(true, Ordering::Release);
        self.requests
            .cancel_all(&mut self.cache)
            .map_err(cache_error)?;
        self.cache.close();
        Ok(())
    }
    fn cancel_preparation(&mut self) -> Result<()> {
        if let Some(preparation) = self.preparation.take() {
            for (_, token) in preparation.keys {
                if let Some(token) = token {
                    self.cache.release(token).map_err(cache_error)?;
                }
            }
        }
        Ok(())
    }
    fn pin_preparation(&mut self) -> Result<()> {
        if let Some(preparation) = &mut self.preparation {
            if preparation.error.is_none() {
                for (key, token) in &mut preparation.keys {
                    if token.is_none() {
                        if let Some(ready) = self.cache.peek(*key) {
                            self.cache.hold(ready).map_err(cache_error)?;
                            *token = Some(ready);
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn snapshot(&self) -> PianoSnapshot {
        let s = self.cache.snapshot();
        PianoSnapshot {
            queued: s.queued,
            preparing: s.preparing,
            cached: s.cached,
            owned: s.owned,
            owned_bytes: s.owned_bytes,
            pending: self.requests.len(),
            workers: self.workers.iter().filter(|w| w.handle.is_some()).count(),
            loaded: self.loaded,
            returned: self.returned,
            forced: self.forced,
            error: self.error.clone(),
        }
    }
    /// Teardown has closed this host (tests of `Host::stop`).
    #[cfg(test)]
    pub(super) fn closing(&self) -> bool {
        self.closing
    }
    pub(super) fn drained(&self) -> bool {
        let s = self.snapshot();
        self.closing
            && s.forced == 0
            && s.preparing == 0
            && s.queued == 0
            && s.owned == 0
            && s.pending == 0
            && s.workers == 0
    }
}
impl Drop for PianoHost {
    fn drop(&mut self) {
        self.close_flag.store(true, Ordering::Release);
        for worker in &mut self.workers {
            worker.send.take();
            if worker.handle.as_ref().is_some_and(|h| h.is_finished()) {
                let _ = worker.handle.take().unwrap().join();
            }
        }
    }
}
impl Host {
    /// Prepare and retain resources without selecting an instrument or creating
    /// a voice. One bounded preparation supersedes the previous one; callers
    /// must release its holds after commitment, refusal or cancellation.
    pub fn prepare_piano_samples(&mut self, keys: &[Key]) -> Result<u64> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        if keys.len() > 120 || keys.iter().any(|key| !key.valid()) {
            return Err("Invalid Piano preparation keys.".into());
        }
        let mut unique = Vec::new();
        for key in keys {
            if !unique.contains(key) {
                unique.push(*key);
            }
        }
        if unique.len() > note_dsp::piano::MAX_RESIDENT_SAMPLES {
            return Err("This preparation exceeds the Piano sample cache limit.".into());
        }
        let state = self.piano.as_mut().ok_or("Piano loader is busy.")?;
        if state.closing {
            return Err("Piano loader is closing.".into());
        }
        let id = state
            .preparation_id
            .checked_add(1)
            .ok_or("Piano preparation identity exhausted.")?;
        state.cancel_preparation()?;
        state.preparation_id = id;
        for key in &unique {
            if !state.preparation_keys.contains(key) && state.cache.peek(*key).is_none() {
                state.preparation_keys.push(*key);
            }
            state.cache.request_urgent(*key).map_err(cache_error)?;
        }
        state.preparation = Some(Preparation {
            id,
            keys: unique.into_iter().map(|key| (key, None)).collect(),
            error: None,
        });
        state.pin_preparation()?;
        self.collect_piano()?;
        Ok(id)
    }
    pub fn piano_preparation_ready(&self, id: u64) -> Result<bool> {
        let preparation = self
            .piano
            .as_ref()
            .and_then(|state| state.preparation.as_ref())
            .filter(|preparation| preparation.id == id)
            .ok_or("This Piano preparation was cancelled or superseded.".to_owned())?;
        if let Some(error) = &preparation.error {
            return Err(error.clone());
        }
        Ok(preparation.keys.iter().all(|(_, token)| token.is_some()))
    }
    /// A stale caller cannot cancel the replacement preparation.
    pub fn cancel_piano_preparation(&mut self, id: u64) -> Result<bool> {
        let state = self.piano.as_mut().ok_or("Piano loader is busy.")?;
        if state
            .preparation
            .as_ref()
            .is_some_and(|preparation| preparation.id == id)
        {
            state.cancel_preparation()?;
            return Ok(true);
        }
        Ok(false)
    }
    pub fn set_piano_assets(&mut self, root: PathBuf) -> Result<()> {
        let s = self.piano.as_mut().ok_or("Piano loader is busy.")?;
        if !s.workers.is_empty() || !s.requests.is_empty() || s.warmed {
            return Err("Piano assets must be configured before use.".into());
        }
        s.root = root;
        Ok(())
    }
    pub fn piano_snapshot(&self) -> PianoSnapshot {
        self.piano
            .as_deref()
            .map_or_else(PianoSnapshot::default, PianoHost::snapshot)
    }
    pub(super) fn warm_piano(&mut self) -> Result<()> {
        let Some(s) = &mut self.piano else {
            return Ok(());
        };
        if !s.warmed && !s.closing {
            for root in (48..=84).step_by(3) {
                for layer in LAYERS {
                    let key = Key { root, layer };
                    s.preparation_keys.retain(|prepared| *prepared != key);
                    s.cache.request(key).map_err(cache_error)?;
                }
            }
            s.warmed = true;
        }
        self.collect_piano()
    }
    pub(super) fn piano_cleanup(&self) -> Value {
        let s = self.piano_snapshot();
        json!({"assetsDirectory":self.piano.as_ref().map(|p|p.root.display().to_string()),"queued":s.queued,"preparing":s.preparing,"cached":s.cached,"owned":s.owned,"ownedBytes":s.owned_bytes,"pending":s.pending,"workers":s.workers,"loaded":s.loaded,"returned":s.returned,"forced":s.forced,"credits":self.port.commands.piano_sample_credits(),"error":s.error})
    }
    pub(super) fn piano_after_device_drop(&mut self) -> Result<()> {
        let library_live = self.library_live() + self.drum_samples_live();
        self.library_after_device_drop();
        self.drum_samples_after_device_drop();
        if let Some(s) = &mut self.piano {
            s.close()?;
            let forced = self.port.discard_piano_after_device_drop()?;
            let owned = s.cache.renderer_dropped().map_err(cache_error)?;
            // Library zones were published beside the cache's recordings.
            let forced = forced.saturating_sub(library_live);
            if forced != owned {
                return Err("Forced piano sample ownership did not balance.".into());
            }
            s.forced += forced;
        }
        self.collect_piano()?;
        // No renderer remains. Finish loader ownership on this ordinary control
        // thread before returning a terminal snapshot or restarting the app.
        let deadline = std::time::Instant::now()
            + std::time::Duration::from_secs_f64(super::PIANO_RELEASE_SECONDS);
        while self
            .piano
            .as_ref()
            .is_some_and(|s| s.snapshot().workers != 0 || s.snapshot().preparing != 0)
        {
            if std::time::Instant::now() >= deadline {
                return Err(
                    "Piano workers did not acknowledge shutdown; ownership is unconfirmed.".into(),
                );
            }
            thread::sleep(std::time::Duration::from_millis(2));
            self.collect_piano()?;
        }
        Ok(())
    }
    pub(super) fn request_piano(
        &mut self,
        id: u32,
        params: GlassParams,
        instrument: Instrument,
        mask: u32,
    ) -> Result<()> {
        let plan = note_audio_render::instruments()?
            .sample_plan(instrument, f64::from(self.rate), params)
            .map_err(|e| e.to_string())?;
        self.request_piano_plan(id, plan, mask)
    }
    /// Load and attach the bank recordings a sampled voice's `plan` names
    /// (a built-in's, or a bundled signature definition's over the same
    /// set), as for every Piano and Felt note: cached, or decoded on a
    /// worker and attached once ready.
    pub(super) fn request_piano_plan(
        &mut self,
        id: u32,
        plan: note_dsp::piano::Plan,
        mask: u32,
    ) -> Result<()> {
        let state = self.piano.as_mut().ok_or("Piano loader is busy.")?;
        state.preparation_keys.retain(|key| {
            !plan.layers[..plan.required]
                .iter()
                .any(|layer| key.root == plan.root && key.layer == layer.velocity)
        });
        state.request(id, plan, mask)?;
        self.collect_piano()
    }
    pub(super) fn close_piano(&mut self) -> Result<()> {
        if let Some(s) = &mut self.piano {
            s.close()?;
        }
        self.collect_piano()
    }
    pub(super) fn collect_piano(&mut self) -> Result<()> {
        let Some(mut s) = self.piano.take() else {
            return Ok(());
        };
        let result = self.service_piano(&mut s);
        self.piano = Some(s);
        result
    }
    fn ready_piano(&mut self, s: &mut PianoHost) -> Result<()> {
        for id in s.requests.ids().collect::<Vec<_>>() {
            let alive = self.voices.get(id).is_some_and(|v| !v.state().released);
            if !alive {
                s.cancel(id)?;
                continue;
            }
            let Some(ready) = s.requests.ready(&mut s.cache, id).map_err(cache_error)? else {
                continue;
            };
            if self.port.commands.available() == 0 {
                continue;
            }
            let voice = self.voices.get(id).unwrap();
            let semitones = voice
                .state()
                .pitch_bend
                .ok_or("Missing sampled voice pitch state.")?;
            let token = voice.token();
            drop(voice);
            self.send(Message {
                token,
                control: Control::AttachPiano {
                    bindings: ready.bindings,
                    semitones,
                },
            })?;
            self.voices
                .attach_prepared_sources(id, ready.mode_mask)
                .map_err(|e| e.to_string())?;
            s.cancel(id)?;
        }
        Ok(())
    }
    fn fail_piano_job(
        &mut self,
        s: &mut PianoHost,
        token: SampleToken,
        error: String,
    ) -> Result<()> {
        let key = s.cache.fail(token).map_err(cache_error)?;
        let preparation_only = s.preparation_keys.contains(&key);
        s.preparation_keys.retain(|prepared| *prepared != key);
        if !self.port.commands.release_piano_reservation(token) {
            return Err("Piano reservation was already published.".into());
        }
        let preparation_owns = s
            .preparation
            .as_ref()
            .is_some_and(|preparation| preparation.keys.iter().any(|(needed, _)| *needed == key));
        if preparation_owns {
            let preparation = s.preparation.as_mut().unwrap();
            preparation.error.get_or_insert_with(|| error.clone());
        }
        if !s.closing && (!preparation_only || s.requests.for_key(key).next().is_some()) {
            s.error = Some(error);
        }
        for id in s.requests.for_key(key).collect::<Vec<_>>() {
            s.cancel(id)?;
            self.voice_command(id, voice::Command::Clean)?;
        }
        Ok(())
    }
    fn service_piano(&mut self, s: &mut PianoHost) -> Result<()> {
        while let Some(sample) = self.port.take_returned_piano_sample() {
            // Drum samples and library zones share the bank and its return
            // queue; they are theirs, never the piano cache's.
            let Some(sample) = self.drum_sample_returned(sample) else {
                continue;
            };
            if sample.key.zone_index().is_some() {
                self.library_sample_returned(sample);
                continue;
            }
            s.cache.returned(sample.token).map_err(cache_error)?;
            s.returned += 1;
            drop(sample);
        }
        self.ready_piano(s)?;
        for i in 0..s.workers.len() {
            if s.workers[i]
                .active
                .as_ref()
                .is_some_and(|a| a.result.is_none())
            {
                match s.workers[i].receive.try_recv() {
                    Ok(row) => {
                        let active = s.workers[i].active.as_mut().unwrap();
                        if row.job.token != active.job.token || row.job.key != active.job.key {
                            return Err("Piano worker returned a stale job.".into());
                        }
                        active.result = Some(row.pcm);
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        s.workers[i].active.as_mut().unwrap().result =
                            Some(Err("Piano worker closed.".into()));
                    }
                }
            }
            let Some(active) = s.workers[i].active.as_ref() else {
                continue;
            };
            if active.result.is_none() {
                continue;
            }
            let token = active.job.token;
            let failure = if s.closing {
                Some("Piano loader closed.".into())
            } else if self.wall - active.started >= 30.0 {
                Some("Piano sample loading timed out.".into())
            } else {
                active.result.as_ref().unwrap().as_ref().err().cloned()
            };
            if let Some(error) = failure {
                s.workers[i].active.take();
                self.fail_piano_job(s, token, error)?;
                continue;
            }
            let info = active.result.as_ref().unwrap().as_ref().unwrap().info();
            let plan = match s.cache.plan(token, info.frames * info.channels * 4) {
                Ok(plan) => plan,
                Err(e) => {
                    s.workers[i].active.take();
                    self.fail_piano_job(s, token, cache_error(e))?;
                    continue;
                }
            };
            let needed = plan.evictions().len() + usize::from(plan.can_install());
            if self.port.commands.available() < needed {
                continue;
            }
            for token in plan.evictions() {
                self.port
                    .commands
                    .evict_piano_sample(*token)
                    .map_err(|_| "Piano eviction queue full.")?;
                self.sent += 1;
            }
            let install = plan.can_install();
            if install {
                let active = s.workers[i].active.take().unwrap();
                let sample = PreparedSample {
                    token: active.job.token,
                    key: active.job.key,
                    pcm: active.result.unwrap().unwrap(),
                };
                self.port
                    .commands
                    .publish_piano_sample(sample)
                    .map_err(|_| "Piano publication failed after queue preflight.")?;
                self.sent += 1;
                s.loaded += 1;
                s.error = None;
                s.preparation_keys
                    .retain(|prepared| *prepared != active.job.key);
            }
            s.cache.commit(plan).map_err(cache_error)?;
            // Pin each completed resource before another worker's install can
            // choose it as an eviction candidate in this same service pass.
            s.pin_preparation()?;
            self.ready_piano(s)?;
        }
        for token in s.cache.retire_candidates().collect::<Vec<_>>() {
            if self.port.commands.available() == 0 {
                break;
            }
            self.port
                .commands
                .retire_piano_sample(token)
                .map_err(|_| "Piano retirement queue full.")?;
            self.sent += 1;
            s.cache.mark_retiring(token).map_err(cache_error)?;
        }
        if s.closing {
            for worker in &mut s.workers {
                if let Some(sender) = worker.send.take() {
                    match sender.try_send(None) {
                        Ok(()) | Err(TrySendError::Disconnected(_)) => {}
                        Err(TrySendError::Full(_)) => worker.send = Some(sender),
                    }
                }
                if worker.handle.as_ref().is_some_and(|h| h.is_finished()) {
                    worker
                        .handle
                        .take()
                        .unwrap()
                        .join()
                        .map_err(|_| "Piano worker panicked.")?;
                }
            }
        } else if s.cache.next_key().is_some() {
            s.spawn()?;
            for worker in &mut s.workers {
                if worker.active.is_some() {
                    continue;
                }
                let Some(key) = s.cache.next_key() else { break };
                let Some(token) = self.port.commands.reserve_piano_sample() else {
                    break;
                };
                let job = Job { token, key };
                match worker.send.as_ref().unwrap().try_send(Some(job)) {
                    Ok(()) => {
                        s.cache.begin(key, token).map_err(cache_error)?;
                        worker.active = Some(Active {
                            job,
                            started: self.wall,
                            result: None,
                        });
                    }
                    Err(_) => {
                        self.port.commands.release_piano_reservation(token);
                        return Err("Piano worker queue unavailable.".into());
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "piano_host_tests.rs"]
mod tests;
