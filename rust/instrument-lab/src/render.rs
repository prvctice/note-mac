//! Offline, silent renders through the app's own engine path: the shared
//! renderer (`note_audio_render::Renderer`, the one the native host wraps,
//! with the desktop's voice headroom) and the shared logical voice
//! controllers (`note_audio_control::Voice`) owned by the shared voice
//! session (`note_audio_control::session::Session`, leases and retirement)
//! and run through its effect loop (`Session::run`), as the native host
//! runs them. Around a note this host does what the native host does:
//! queueing ahead of onsets, cleanup timers, the Organ key ledger, sample
//! loading and source-end cleanup.
//! Built-in ids play their built-in voice on its bus; JSON definitions play
//! as a custom plan on a custom bus (`note_instrument::live`). The music is
//! the renderer's recording tap (post bus processing and room, before the
//! master strip, click and monitor); no device is opened and nothing reaches
//! the speakers.
use crate::phrase::Phrase;
use crate::wav::Audio;
use note_audio_control::{
    session::{Effects, Session},
    Command, Voice,
};
use note_audio_render::{
    Ack, Applied, Control, Message, MixerControl, PlanStatus, Port, Renderer, BLOCK, TRACKS, VOICES,
};
use note_dsp::{
    instrument::Instrument,
    live_timing::VoiceToken,
    organ::Options,
    piano::{Bindings, Key, PreparedSample, SampleToken},
    voice_control::TimerId,
    VoiceParams,
};
use note_instrument::chain::{ChainControls, CompiledChain, Field, ImpulseResolver};
use note_instrument::library;
use note_instrument::{
    compile, CompiledInstrument, ControlValues, DefinitionError, Family, Plan, SoundOverrides,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Audio time of the phrase's start: the renderer runs this long first, so
/// the first note is queued ahead of its onset as the app queues notes.
pub const LEAD_SECONDS: f64 = 0.1;
/// How far ahead of its onset (or release) a note is sent.
const LOOKAHEAD: f64 = 0.04;
/// Plan slot the lab installs a JSON definition in.
const SLOT: usize = 0;

/// What to render.
#[derive(Clone, Debug)]
pub enum Definition {
    /// A built-in id (`rhodes`, `glass`, ...): its built-in voice.
    Builtin(Instrument),
    /// A definition's JSON: played as a custom plan.
    Json(String),
}
impl Definition {
    /// A stock or legacy built-in id, else a path to a JSON file.
    pub fn from_arg(arg: &str) -> Result<Self, String> {
        if let Some(json) = note_instrument::suite(arg).or_else(|| note_instrument::signature(arg)) {
            return Ok(Self::Json(json.to_owned()));
        }
        if let Some(instrument) = Instrument::from_id(arg).filter(|i| i.id() == arg) {
            if note_instrument::bundled(arg).is_some() {
                return Ok(Self::Builtin(instrument));
            }
        }
        let path = Path::new(arg);
        let json = std::fs::read_to_string(path).map_err(|e| {
            format!("'{arg}' is neither a built-in id nor a readable definition file ({e})")
        })?;
        Ok(Self::Json(json))
    }
    /// The compiled definition.
    pub fn compile(&self) -> Result<CompiledInstrument, DefinitionError> {
        match self {
            Self::Builtin(instrument) => {
                compile(note_instrument::bundled(instrument.id()).unwrap())
            }
            Self::Json(json) => compile(json),
        }
    }
}

/// The stock synthesized sound a current host uses for a legacy piano id.
pub fn migrated_piano(id: &str) -> Option<Definition> {
    let migration = note_instrument::migrate(id).filter(|m| m.to == "note-piano")?;
    let source = note_instrument::suite(migration.to)?;
    if migration.controls.is_empty() {
        return Some(Definition::Json(source.to_owned()));
    }
    let mut doc: serde_json::Value = serde_json::from_str(source).expect("stock piano definition");
    let controls = doc["macros"].as_array_mut().expect("stock piano macros");
    for (name, value) in migration.controls {
        let control = controls
            .iter_mut()
            .find(|m| m["name"] == *name)
            .expect("known migrated piano control");
        control["default"] = (*value).into();
    }
    Some(Definition::Json(doc.to_string()))
}

/// A rendered phrase: the music from the phrase start (time 0).
#[derive(Clone, Debug)]
pub struct Rendered {
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// The instrument bus the notes played on.
    pub bus: usize,
    /// Notes the renderer refused (none in a healthy render).
    pub refused: usize,
}

/// Optional external bank for the old sampled-piano definitions and research.
pub fn default_samples() -> PathBuf {
    std::env::var_os("NOTE_PIANO_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Deterministic host noise (`random: "host"` bursts): the same sequence the
/// renderer's preparation and a lab plan take, so a definition rendered as
/// JSON and as the built-in it copies share their noise.
pub fn uniforms(count: usize) -> Vec<f64> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 * (1.0 / 9007199254740992.0)
        })
        .collect()
}

/// What the lab keeps per logical voice besides its controller: the
/// phrase note it plays and its pending cleanup timers.
struct Sounding {
    note: usize,
    timers: Vec<(f64, TimerId)>,
}
/// The host's side of a voice operation (`Session::run`).
struct Lab<'a> {
    port: &'a mut Port,
    rate: u32,
    sounding: &'a mut BTreeMap<u32, Sounding>,
    organ_keys: &'a mut note_dsp::organ_keys::Keys<VOICES>,
    next_timer: &'a mut u32,
}
impl Effects for Lab<'_> {
    fn now(&mut self) -> f64 {
        clock(self.port, self.rate)
    }
    fn cancel_pending_samples(&mut self, _id: u32) -> Result<(), String> {
        // Recordings are attached synchronously at note start.
        Ok(())
    }
    fn release_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String> {
        self.organ_keys
            .release(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ release: {e:?}"))
    }
    fn stop_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String> {
        self.organ_keys
            .stop(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ stop: {e:?}"))
    }
    fn rhodes_gain(&mut self, token: VoiceToken) -> Option<f32> {
        self.port.shared.rhodes_output_value(token)
    }
    fn send(&mut self, message: Message) -> Result<(), String> {
        send(self.port, message)
    }
    fn start_timer(&mut self, id: u32, delay_ms: f64) -> Result<TimerId, String> {
        *self.next_timer += 1;
        let timer = TimerId(*self.next_timer);
        let at = self.now() + delay_ms / 1000.0;
        if let Some(sounding) = self.sounding.get_mut(&id) {
            sounding.timers.push((at, timer));
        }
        Ok(timer)
    }
    fn clear_timer(&mut self, id: u32, timer: TimerId) {
        if let Some(sounding) = self.sounding.get_mut(&id) {
            sounding.timers.retain(|(_, t)| *t != timer);
        }
    }
    fn detach(&mut self, token: VoiceToken) {
        self.organ_keys.remove(token);
    }
    fn ended(&mut self, id: u32) {
        self.sounding.remove(&id);
    }
}
fn clock(port: &Port, rate: u32) -> f64 {
    port.shared.frame.load(std::sync::atomic::Ordering::Acquire) as f64 / f64::from(rate)
}
fn send(port: &mut Port, message: Message) -> Result<(), String> {
    port.commands
        .push(message)
        .map_err(|_| "render queue full".to_owned())
}
struct Host {
    renderer: Renderer,
    port: Port,
    rate: u32,
    voices: Session<VOICES>,
    sounding: BTreeMap<u32, Sounding>,
    organ_keys: note_dsp::organ_keys::Keys<VOICES>,
    next_timer: u32,
    published: Vec<(Key, SampleToken)>,
    samples: PathBuf,
    /// A file-zone instrument's zones and the folder they resolve in.
    zones: Vec<note_instrument::SampleZone>,
    folder: Option<PathBuf>,
    manifest: Option<BTreeMap<(u8, u8), String>>,
    left: Vec<f32>,
    right: Vec<f32>,
    refused: usize,
    plan: Option<(u64, Option<PlanStatus>)>,
    /// Audio tracks' takes: (track, frames, the renderer frame of the
    /// first), fed to the tracks' audio-input buses block by block.
    inputs: Vec<(usize, Vec<[f32; 2]>, u64)>,
    scratch: [[[f32; 2]; BLOCK]; TRACKS as usize],
}
impl Host {
    fn now(&self) -> f64 {
        clock(&self.port, self.rate)
    }
    fn send(&mut self, message: Message) -> Result<(), String> {
        send(&mut self.port, message)
    }
    fn block(&mut self) -> Result<(), String> {
        let mut output = [0.0f32; BLOCK * 2];
        if self.inputs.is_empty() {
            // Gate closed: the device output stays silent; the recording
            // tap carries the music.
            self.renderer.output(&mut output, 2, false);
        } else {
            // Audio tracks: this block's frames of each take enter its
            // track's input bus, as the native host's callback feeds them.
            // The monitor gate stays off, so nothing is audible either.
            let frame = self
                .port
                .shared
                .frame
                .load(std::sync::atomic::Ordering::Acquire);
            for buffer in self.scratch.iter_mut() {
                *buffer = [[0.0; 2]; BLOCK];
            }
            for (track, frames, first) in &self.inputs {
                for (i, out) in self.scratch[*track].iter_mut().enumerate() {
                    let at = (frame + i as u64).checked_sub(*first);
                    if let Some(x) = at.and_then(|at| frames.get(at as usize)) {
                        *out = *x;
                    }
                }
            }
            let mut tracks: [&[[f32; 2]]; TRACKS as usize] = [&[]; TRACKS as usize];
            for (t, buffer) in self.scratch.iter().enumerate() {
                if self.inputs.iter().any(|(track, _, _)| *track == t) {
                    tracks[t] = &buffer[..];
                }
            }
            self.renderer.output_to_bus(
                &mut output,
                2,
                note_audio_render::InputBuses {
                    tracks,
                    ..Default::default()
                },
            );
        }
        self.port.collect_retired_plans();
        while let Ok(pcm) = self.port.capture.pop() {
            self.left.extend_from_slice(&pcm.left[..pcm.len]);
            self.right.extend_from_slice(&pcm.right[..pcm.len]);
        }
        let fault = self
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire);
        if fault != 0 {
            return Err(format!("the renderer faulted (code {fault})"));
        }
        while let Ok(ack) = self.port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    generation, status, ..
                } => {
                    if let Some((g, s)) = &mut self.plan {
                        if *g == generation {
                            *s = Some(status);
                        }
                    }
                }
                Ack::SourceEnded { token, .. } => {
                    if let Some(id) = self.voices.id_for(token) {
                        self.command(id, Command::Clean)?;
                    }
                }
                Ack::Retired(token) => {
                    if self.voices.retire(token) {
                        self.organ_keys.remove(token);
                    }
                }
                Ack::Command {
                    status: Applied::Rejected | Applied::Stale,
                    message,
                    ..
                } if matches!(
                    message.control,
                    Control::StartCustom { .. }
                        | Control::StartInstrument { .. }
                        | Control::Start { .. }
                        | Control::StartOrgan { .. }
                        | Control::StartPendingPiano { .. }
                ) =>
                {
                    self.refused += 1
                }
                _ => {}
            }
        }
        // Cleanup timers due by now.
        let now = self.now();
        let due: Vec<u32> = self
            .sounding
            .iter()
            .filter(|(_, v)| v.timers.iter().any(|(at, _)| *at <= now))
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            if let Some(v) = self.sounding.get_mut(&id) {
                v.timers.retain(|(at, _)| *at > now);
            }
            self.command(id, Command::Clean)?;
        }
        Ok(())
    }
    /// Run one logical voice command through the shared session's effect
    /// loop, as the native host does.
    fn command(&mut self, id: u32, command: Command) -> Result<(), String> {
        let mut lab = Lab {
            port: &mut self.port,
            rate: self.rate,
            sounding: &mut self.sounding,
            organ_keys: &mut self.organ_keys,
            next_timer: &mut self.next_timer,
        };
        self.voices
            .run(id, command, &mut lab)
            .map(|_| ())
            .map_err(|e| format!("voice controller: {e}"))
    }
    fn recording(&mut self, key: Key) -> Result<SampleToken, String> {
        if let Some((_, token)) = self.published.iter().find(|(k, _)| *k == key) {
            return Ok(*token);
        }
        if let Some(zone) = key.zone_index() {
            return self.zone_recording(key, usize::from(zone));
        }
        if self.samples.as_os_str().is_empty() {
            return Err("this legacy sampled piano requires an external bank; use --samples <dir> or NOTE_PIANO_ASSETS".into());
        }
        if self.manifest.is_none() {
            let manifest: serde_json::Value = serde_json::from_slice(
                &std::fs::read(self.samples.join("manifest.json")).map_err(|e| {
                    format!(
                        "sampled instruments need the recordings ({}): {e}",
                        self.samples.display()
                    )
                })?,
            )
            .map_err(|e| format!("recording manifest: {e}"))?;
            let files = manifest["samples"]
                .as_array()
                .ok_or("recording manifest has no samples")?
                .iter()
                .filter_map(|s| {
                    Some((
                        (s["midi"].as_u64()? as u8, s["layer"].as_u64()? as u8),
                        s["file"].as_str()?.to_owned(),
                    ))
                })
                .collect();
            self.manifest = Some(files);
        }
        let file = self.manifest.as_ref().unwrap().get(&(key.root, key.layer))
            .ok_or_else(|| format!("no sample for key {} at layer {} in the reference bank", key.root, key.layer))?
            .clone();
        let bytes = std::fs::read(self.samples.join(&file)).map_err(|e| format!("{file}: {e}"))?;
        let pcm = note_audio_assets::decode_flac(&bytes, f64::from(self.rate))
            .map_err(|e| format!("{file}: {e:?}"))?;
        let token = self
            .port
            .commands
            .reserve_piano_sample()
            .ok_or("too many recordings for one render")?;
        self.port
            .commands
            .publish_piano_sample(PreparedSample { token, key, pcm })
            .map_err(|e| e.error.to_string())?;
        self.published.push((key, token));
        Ok(token)
    }
}

impl Host {
    /// A file zone's recording, read from the instrument's folder at its
    /// own rate (the sample source converts the rate as it plays).
    fn zone_recording(&mut self, key: Key, zone: usize) -> Result<SampleToken, String> {
        let file = &self
            .zones
            .get(zone)
            .ok_or_else(|| format!("the definition has no sample zone {zone}"))?
            .file;
        let folder = self.folder.as_ref().ok_or_else(|| {
            format!("sample zone '{file}' needs the instrument's folder (Options::folder)")
        })?;
        let wav = library_recording(folder, file)?;
        let mut planes = wav.planes().into_iter();
        let left = planes.next().unwrap_or_default().into_boxed_slice();
        let right = planes.next().map(Vec::into_boxed_slice);
        let pcm = note_dsp::sample::Pcm::new(f64::from(wav.rate), left, right)
            .map_err(|e| format!("{file}: {e}"))?;
        let token = self
            .port
            .commands
            .reserve_piano_sample()
            .ok_or("too many recordings for one render")?;
        self.port
            .commands
            .publish_piano_sample(PreparedSample { token, key, pcm })
            .map_err(|e| e.error.to_string())?;
        self.published.push((key, token));
        Ok(token)
    }
}

/// The voice parameters a note plays with: the phrase's sound controls,
/// else the definition's sound defaults, else the app's defaults
/// (`note_instrument::voice_params`, the live audition's rule too).
pub fn voice_params(compiled: &CompiledInstrument, phrase: &Phrase) -> VoiceParams {
    let app = note_core::app_settings::InstrumentDefaults::default();
    let c = &phrase.controls;
    note_instrument::voice_params(
        compiled,
        VoiceParams {
            attack: app.attack_ms / 1000.0,
            release: app.release_ms / 1000.0,
            brightness: app.brightness / note_instrument::BRIGHTNESS_HZ,
            volume: 1.0,
            ..VoiceParams::default()
        },
        SoundOverrides {
            attack: c.attack,
            release: c.release,
            brightness: c.brightness,
        },
    )
}
/// The macro and variation values a JSON definition plays with.
pub fn control_values(
    compiled: &CompiledInstrument,
    phrase: &Phrase,
) -> Result<ControlValues, String> {
    let mut values = compiled.default_controls();
    if let Some(name) = &phrase.controls.variation {
        compiled
            .apply_variation(&mut values, name)
            .map_err(|e| format!("phrase.controls.variation: {e:?}"))?;
    }
    for (name, value) in &phrase.controls.macros {
        compiled
            .set_macro(&mut values, name, *value)
            .map_err(|e| format!("phrase.controls.macros.{name}: {e:?}"))?;
    }
    Ok(values)
}

/// A recording an instrument folder holds (a zone or an impulse file),
/// read the library's way: the app's strict WAV reader, mono or stereo,
/// the plain-path and link rules (`note_instrument::library`), so a
/// render reads exactly what the app would.
pub fn library_recording(folder: &Path, file: &str) -> Result<library::wav::Wav, String> {
    let path = library::folder_file(folder, file).map_err(|e| format!("{file} {e}"))?;
    let meta = std::fs::metadata(&path).map_err(|e| format!("{file}: {e}"))?;
    if meta.len() > library::MAX_WAV_BYTES {
        return Err(format!(
            "{file} is {} bytes; at most {} are read",
            meta.len(),
            library::MAX_WAV_BYTES
        ));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{file}: {e}"))?;
    library::wav::recording(&bytes).map_err(|e| format!("{file}: {e}"))
}

/// Loads impulse responses a chain names by path, from one folder (the
/// instrument's), through the library's reader ([`library_recording`]:
/// 8-32-bit PCM or 32/64-bit float, mono or stereo, at any rate; the chain
/// resamples the response to the render rate).
pub struct ImpulseFolder<'a>(pub Option<&'a Path>);
impl ImpulseResolver for ImpulseFolder<'_> {
    fn load(&self, path: &str) -> Result<note_dsp::chain::ImpulseData, String> {
        let folder = self
            .0
            .ok_or_else(|| "no instrument folder was given (Options::folder)".to_owned())?;
        let wav = library_recording(folder, path)?;
        let mut planes = wav.planes().into_iter();
        Ok(note_dsp::chain::ImpulseData {
            rate: f64::from(wav.rate),
            left: planes.next().unwrap_or_default(),
            right: planes.next(),
        })
    }
}

/// The chain controls a phrase sets up (axes, macros, direct parameters).
pub fn chain_controls(
    compiled: &CompiledInstrument,
    chain: &CompiledChain,
    values: &ControlValues,
    phrase: &Phrase,
    rate: f64,
) -> Result<ChainControls, String> {
    let mut controls = ChainControls::new(chain, rate);
    set_macros(compiled, chain, &mut controls, values);
    if let Some([x, y]) = phrase.controls.attitude {
        controls.set_axes(chain, Field::Attitude, x, y);
    }
    if let Some([x, y]) = phrase.controls.environment {
        controls.set_axes(chain, Field::Environment, x, y);
    }
    for (id, value) in &phrase.controls.parameters {
        controls
            .set_parameter(chain, id, *value)
            .map_err(|e| format!("phrase.controls.parameters: {e}"))?;
    }
    Ok(controls)
}
fn set_macros(
    compiled: &CompiledInstrument,
    chain: &CompiledChain,
    controls: &mut ChainControls,
    values: &ControlValues,
) {
    let mut macros = controls.inputs().macros;
    for (i, spec) in compiled.macros().iter().enumerate() {
        macros[i] = compiled
            .macro_value(values, &spec.name)
            .unwrap_or(spec.default);
    }
    controls.set_macros(chain, macros);
}

/// Render `definition` playing `phrase`, offline and silently, through the
/// app's engine path. `samples` is the recordings directory (sampled
/// instruments). Deterministic: the same inputs render the same samples.
pub fn render(
    definition: &Definition,
    phrase: &Phrase,
    samples: &Path,
) -> Result<Rendered, String> {
    render_with(definition, phrase, samples, None)
}
/// [`render`], loading chain impulse files and file-zone samples from the
/// instrument's `folder`.
pub fn render_with(
    definition: &Definition,
    phrase: &Phrase,
    samples: &Path,
    folder: Option<&Path>,
) -> Result<Rendered, String> {
    render_song(
        &Song {
            instrument: Some((definition, phrase)),
            ..Song::new(phrase.rate)
        },
        samples,
        folder,
    )
}

/// An audio track's take in a [`Song`]: it enters track `track`'s
/// audio-input bus (its strip, sidechain key sum and environment rule, as
/// a recorded take plays in the desktop app) through the track's sound.
#[derive(Clone, Debug)]
pub struct TrackAudio<'a> {
    pub track: usize,
    /// At the session's rate.
    pub audio: &'a Audio,
    /// Phrase time of the take's first sample.
    pub at: f64,
    /// The track's sound, `{"attitude": section?, "environment": section?}`
    /// as `Host::set_track_sound` builds it
    /// (`note_instrument::chain::compile_track_sound`); `None` leaves the
    /// bus at unity.
    pub sound: Option<serde_json::Value>,
    /// The sound's 2D controls (default: each character's own axes).
    pub attitude: Option<[f64; 2]>,
    pub environment: Option<[f64; 2]>,
    /// Chain parameters set directly, by id.
    pub parameters: Vec<(String, f64)>,
}
impl<'a> TrackAudio<'a> {
    /// `audio` on `track` from phrase time 0 with `sound`.
    pub fn new(track: usize, audio: &'a Audio, sound: Option<serde_json::Value>) -> Self {
        Self {
            track,
            audio,
            at: 0.0,
            sound,
            attitude: None,
            environment: None,
            parameters: Vec::new(),
        }
    }
}
/// A render with any of an instrument phrase, audio tracks and a song
/// environment: the two-track system offline.
#[derive(Clone, Debug)]
pub struct Song<'a> {
    pub rate: u32,
    /// A definition playing a phrase (its notes, controls, beat and
    /// automation).
    pub instrument: Option<(&'a Definition, &'a Phrase)>,
    /// The track the instrument's notes sound on; `None` is the preview
    /// destination (`render_phrase`'s default, outside both tracks).
    pub instrument_track: Option<usize>,
    pub audio: Vec<TrackAudio<'a>>,
    /// The song environment: a `note.character/1` environment that
    /// replaces the room for every bus without its own, with its axes
    /// (default: the character's).
    pub environment: Option<(&'a str, Option<[f64; 2]>)>,
    /// Seconds rendered after the last take ends (the phrase keeps its own
    /// tail).
    pub tail: f64,
}
impl Song<'_> {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            instrument: None,
            instrument_track: None,
            audio: Vec::new(),
            environment: None,
            tail: 2.0,
        }
    }
}

/// Render a [`Song`] offline and silently through the app's renderer.
pub fn render_song(song: &Song, samples: &Path, folder: Option<&Path>) -> Result<Rendered, String> {
    let silent = Definition::Builtin(Instrument::Glass);
    let mut no_notes = Phrase::single(60.0, 0.0, 0.0);
    no_notes.notes.clear();
    no_notes.rate = song.rate;
    no_notes.tail = song.tail;
    let (definition, phrase) = song.instrument.unwrap_or((&silent, &no_notes));
    if phrase.rate != song.rate {
        return Err(format!(
            "the phrase's rate {} is not the song's {}",
            phrase.rate, song.rate
        ));
    }
    let compiled = definition.compile().map_err(|e| e.to_string())?;
    let rate = phrase.rate;
    let (renderer, mut port) = Renderer::new(rate, |count| Ok(uniforms(count)))?;
    port.commands
        .mixer(MixerControl::Sound {
            volume: 1.0,
            reverb: phrase.controls.reverb,
        })
        .map_err(|_| "render queue full")?;
    let mut host = Host {
        renderer,
        port,
        rate,
        voices: Session::new().map_err(|e| e.to_string())?,
        sounding: BTreeMap::new(),
        organ_keys: Default::default(),
        next_timer: 0,
        published: Vec::new(),
        samples: samples.to_path_buf(),
        zones: compiled
            .sample_zones()
            .map(<[_]>::to_vec)
            .unwrap_or_default(),
        folder: folder.map(Path::to_path_buf),
        manifest: None,
        left: Vec::new(),
        right: Vec::new(),
        refused: 0,
        plan: None,
        inputs: Vec::new(),
        scratch: [[[0.0; 2]; BLOCK]; TRACKS as usize],
    };
    let params = voice_params(&compiled, phrase);
    let destination = match song.instrument_track {
        Some(t) if t < TRACKS as usize => t,
        Some(t) => return Err(format!("song.instrument_track: {t} is not a track")),
        None => TRACKS as usize,
    };
    // The song environment, then each audio track: routed into its strip
    // and given its sound, as the desktop host does.
    if let Some((character, axes)) = song.environment {
        let c = note_instrument::compile_character(character).map_err(|e| e.to_string())?;
        if c.field != Field::Environment {
            return Err("song.environment: not an environment character".into());
        }
        let chain = c
            .prepare(
                f64::from(rate),
                axes.unwrap_or(c.info().axes),
                &ImpulseFolder(folder),
            )
            .map_err(|e| format!("song.environment: {e:?}"))?;
        // Layout 0: an offline song sets each chain once and sends no parameter
        // batches afterwards, so no batch can be stale against it.
        host.port
            .commands
            .set_environment(0, Some(chain))
            .map_err(|_| "render queue full")?;
    }
    let mut takes_end = 0.0f64;
    for (i, take) in song.audio.iter().enumerate() {
        if take.track >= TRACKS as usize {
            return Err(format!(
                "song.audio[{i}]: track {} is not a track",
                take.track
            ));
        }
        if take.audio.rate != rate {
            return Err(format!(
                "song.audio[{i}]: the take is at {} Hz, the song at {rate} Hz",
                take.audio.rate
            ));
        }
        host.port
            .commands
            .mixer(MixerControl::Input { track: take.track })
            .map_err(|_| "render queue full")?;
        if let Some(sound) = &take.sound {
            let chain = note_instrument::chain::compile_track_sound(sound)
                .map_err(|e| format!("song.audio[{i}].sound: {e}"))?;
            if let Some(chain) = chain {
                let mut controls = ChainControls::new(&chain, f64::from(rate));
                if let Some([x, y]) = take.attitude {
                    controls.set_axes(&chain, Field::Attitude, x, y);
                }
                if let Some([x, y]) = take.environment {
                    controls.set_axes(&chain, Field::Environment, x, y);
                }
                for (id, value) in &take.parameters {
                    controls
                        .set_parameter(&chain, id, *value)
                        .map_err(|e| format!("song.audio[{i}].parameters: {e}"))?;
                }
                let prepared = chain
                    .prepare_values(f64::from(rate), controls.values(), &ImpulseFolder(folder))
                    .map_err(|e| format!("song.audio[{i}].sound: {e:?}"))?;
                host.port
                    .commands
                    .set_input_chain(take.track, 0, Some(prepared))
                    .map_err(|_| "render queue full")?;
            }
        }
        let first = ((LEAD_SECONDS + take.at) * f64::from(rate)).round() as u64;
        let frames = take
            .audio
            .left
            .iter()
            .zip(&take.audio.right)
            .map(|(l, r)| [*l, *r])
            .collect();
        host.inputs.push((take.track, frames, first));
        takes_end = takes_end.max(take.at + take.audio.seconds());
    }
    // What starts a note.
    enum Starter {
        Builtin(Instrument, Options),
        Custom(ControlValues, u64),
    }
    let mut chain_state: Option<ChainControls> = None;
    if compiled.chain().is_none()
        && (phrase.controls.attitude.is_some()
            || phrase.controls.environment.is_some()
            || !phrase.controls.parameters.is_empty())
    {
        return Err("phrase.controls: this definition has no attitude or environment".into());
    }
    let (mut starter, bus) = match definition {
        Definition::Builtin(instrument) => {
            let builtins = note_audio_render::instruments()?;
            if let Some((name, _)) = phrase.controls.macros.first() {
                return Err(format!(
                    "phrase.controls.macros.{name}: the built-in '{}' has no macros",
                    instrument.id()
                ));
            }
            // Selecting a sound warms its bus in the app.
            host.port
                .commands
                .mixer(MixerControl::Warm(*instrument))
                .map_err(|_| "render queue full")?;
            let mut options = Options::default();
            if let Some(name) = &phrase.controls.variation {
                if compiled.variations().iter().all(|v| v.name != *name) {
                    return Err(format!(
                        "phrase.controls.variation: '{}' has no variation '{name}'",
                        instrument.id()
                    ));
                }
                options.registration = builtins.organ_registration(name);
            }
            (
                Starter::Builtin(*instrument, options),
                note_instrument::builtins::bus(*instrument),
            )
        }
        Definition::Json(_) => {
            let values = control_values(&compiled, phrase)?;
            if let Some(chain) = compiled.chain() {
                chain_state = Some(chain_controls(
                    &compiled,
                    chain,
                    &values,
                    phrase,
                    f64::from(rate),
                )?);
            }
            let plan = Plan::with_chain(
                SLOT,
                1,
                compiled.clone(),
                f64::from(rate),
                &uniforms(compiled.noise_frames(f64::from(rate))),
                chain_state.as_ref().map(|c| c.values()),
                &ImpulseFolder(folder),
            )
            .map_err(|e| e.to_string())?;
            host.plan = Some((1, None));
            host.port
                .commands
                .install_plan(Box::new(plan))
                .map_err(|_| "render queue full")?;
            host.block()?;
            let bus = match host.plan.and_then(|(_, s)| s) {
                Some(PlanStatus::Bound { bus }) => bus,
                other => return Err(format!("the plan did not bind: {other:?}")),
            };
            (Starter::Custom(values, 1), bus)
        }
    };
    let audio = |t: f64| t + LEAD_SECONDS;
    if let Some(beat) = phrase.beat {
        let grid = note_dsp::mixer::BeatGrid::new(
            f64::from(rate),
            beat.bpm,
            audio(beat.start) * f64::from(rate),
        )
        .ok_or("phrase.beat: bpm is 20-400")?;
        host.port
            .commands
            .mixer(MixerControl::Beat(Some(grid)))
            .map_err(|_| "render queue full")?;
    }
    let mut automation = phrase.automation.iter().peekable();
    let n = phrase.notes.len();
    let mut started = vec![None::<u32>; n];
    let mut released = vec![false; n];
    let end = (audio(phrase.last_release()) + phrase.tail).max(
        audio(takes_end)
            + if song.audio.is_empty() {
                0.0
            } else {
                song.tail
            },
    );
    while host.now() < end {
        let now = host.now();
        // Chain automation: moves the running chain through parameter
        // batches; the plan is not republished.
        while let Some(step) =
            automation.next_if(|s| audio(s.at) <= now + BLOCK as f64 / f64::from(rate))
        {
            let (Some(chain), Some(controls)) = (compiled.chain(), chain_state.as_mut()) else {
                return Err(format!(
                    "phrase.automation at {}: this definition has no attitude or environment",
                    step.at
                ));
            };
            if let Starter::Custom(values, _) = &mut starter {
                for (name, value) in &step.macros {
                    compiled
                        .set_macro(values, name, *value)
                        .map_err(|e| format!("phrase.automation.macros.{name}: {e:?}"))?;
                }
                set_macros(&compiled, chain, controls, values);
            }
            if let Some([x, y]) = step.attitude {
                controls.set_axes(chain, Field::Attitude, x, y);
            }
            if let Some([x, y]) = step.environment {
                controls.set_axes(chain, Field::Environment, x, y);
            }
            for (id, value) in &step.parameters {
                controls
                    .set_parameter(chain, id, *value)
                    .map_err(|e| format!("phrase.automation.parameters: {e}"))?;
            }
            let mut batches = Vec::new();
            controls.take_updates(|set| batches.push(set));
            for set in batches {
                host.port
                    .commands
                    .mixer(MixerControl::Chain {
                        slot: SLOT,
                        generation: 1,
                        set,
                    })
                    .map_err(|_| "render queue full")?;
            }
        }
        for (i, note) in phrase.notes.iter().enumerate() {
            if started[i].is_none()
                && audio(note.start) < now + LOOKAHEAD + BLOCK as f64 / f64::from(rate)
            {
                let reservation = host
                    .voices
                    .reserve()
                    .map_err(|_| "more notes sound at once than the renderer's voices")?;
                let (id, token) = (reservation.id(), reservation.token());
                let params = VoiceParams {
                    midi: note.key,
                    velocity: note.velocity,
                    start_time: audio(note.start).max(now + 0.002),
                    ..params
                };
                let (voice, message) = match &starter {
                    Starter::Builtin(instrument, options) => {
                        let mut options = *options;
                        if compiled.family() == Family::Tonewheel {
                            options.percussion = host
                                .organ_keys
                                .insert(token, destination as u32, params.start_time, now)
                                .map_err(|e| format!("Organ key: {e:?}"))?;
                        }
                        Voice::prepare(rate, token, *instrument, params, destination, options)
                    }
                    Starter::Custom(values, generation) => Voice::prepare_custom(
                        rate,
                        token,
                        &compiled,
                        values,
                        SLOT,
                        *generation,
                        params,
                        destination,
                    ),
                }
                .map_err(|e| format!("note {i}: {e}"))?;
                host.send(message)?;
                let mask = voice.prepared_mask();
                host.voices
                    .commit(reservation, voice)
                    .map_err(|e| format!("note {i}: {e}"))?;
                host.sounding.insert(
                    id,
                    Sounding {
                        note: i,
                        timers: Vec::new(),
                    },
                );
                host.command(id, Command::Initialize)?;
                if compiled.family() == Family::Sampled {
                    let plan = compiled
                        .sampled_profile(
                            f64::from(rate),
                            &params,
                            &match &starter {
                                Starter::Custom(values, _) => *values,
                                Starter::Builtin(..) => compiled.default_controls(),
                            },
                        )
                        .map_err(|e| format!("note {i}: {e}"))?
                        .plan;
                    let mut bindings = Bindings([None; 2]);
                    for (b, layer) in plan.layers[..plan.required].iter().enumerate() {
                        bindings.0[b] = Some(host.recording(Key {
                            root: plan.root,
                            layer: layer.velocity,
                        })?);
                    }
                    host.send(Message {
                        token,
                        control: Control::AttachPiano {
                            bindings,
                            semitones: 0.0,
                        },
                    })?;
                    host.voices
                        .attach_prepared_sources(id, mask)
                        .map_err(|e| format!("note {i}: {e}"))?;
                }
                started[i] = Some(id);
            }
            if let (Some(id), false) = (started[i], released[i]) {
                let at = audio(phrase.release_time(note));
                if at < now + LOOKAHEAD + BLOCK as f64 / f64::from(rate) {
                    if host.sounding.get(&id).is_some_and(|v| v.note == i) {
                        host.command(
                            id,
                            Command::Release {
                                at: Some(at.max(now)),
                            },
                        )?;
                    }
                    released[i] = true;
                }
            }
        }
        host.block()?;
    }
    let skip = (LEAD_SECONDS * f64::from(rate)).round() as usize;
    let frames = ((end - LEAD_SECONDS) * f64::from(rate)).round() as usize;
    let take = |x: &[f32]| x[skip.min(x.len())..(skip + frames).min(x.len())].to_vec();
    Ok(Rendered {
        rate,
        left: take(&host.left),
        right: take(&host.right),
        bus,
        refused: host.refused,
    })
}
