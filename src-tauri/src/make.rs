//! Make your own instrument: a recording dropped on the window becomes a
//! library instrument, selected and ready to play.
//!
//! - **One worker thread** (`note-make`) runs every capture, off the UI,
//!   control and audio threads. It links the lab's capture and fit code
//!   (`note_instrument_lab::capture`), whose dependencies the app already
//!   has (note-dsp, note-instrument, note-audio-render), so no sidecar is
//!   needed. A panic in a capture is caught and reported as a plain line;
//!   the session never sees it.
//! - **The library's rules**: an instrument is checked with the app's own
//!   check before anything is written (`note_instrument::library::check`,
//!   `Limits::DEFAULT`, which holds the memory budget); its files are
//!   written atomically into a hidden staging folder inside `instruments/`
//!   (the watcher skips hidden folders) and the folder is published with
//!   one rename, so the watcher never sees half of it. The id is new: it
//!   never names a built-in, a library instrument or a library character.
//! - **A strum or a mix** gives no clean notes, only a character: the
//!   result is the closest built-in that a library instrument may copy,
//!   played with the recording's attitude and environment.
//! - **The track's square** (src/desktop/square.ts) starts from the
//!   instrument's own fields: they are also saved as library characters
//!   (`<id>-attitude`, and `<id>-environment` when the fitted room is the
//!   instrument's room), the convention `note-mcp`'s capture_character uses.
//! - **The line** the frontend shows is [`wire::InstrumentCapture`], read
//!   on the state lane.
use note_desktop_protocol as wire;
use note_instrument::library::{self as shared, Candidate, Limits, Memory};
use note_instrument::Field;
use note_instrument_lab::capture::{self, fit};
use note_instrument_lab::{audio_file, Audio};
use note_native_audio::library::{Catalog, Paths, Status};
use note_native_audio::logbook;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The recordings a drop takes (by name; the reader checks the bytes).
pub const EXTENSIONS: [&str; 6] = ["wav", "wave", "aif", "aiff", "aifc", "flac"];
/// Files read up to this size (the MCP server's limit).
const MAX_BYTES: u64 = 512 * 1024 * 1024;
/// Recordings waiting behind the one being captured.
const QUEUE: usize = 4;
/// How long the library may take to load a published instrument.
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);
/// Display names (the format's limit).
const MAX_NAME: usize = 40;

/// The built-ins a capture without notes may stand on: a library
/// instrument plays its own files or a modelled voice, never the Grand's
/// recordings (Piano, Felt) or a tonewheel (Organ).
#[cfg_attr(not(test), allow(dead_code))]
pub const STANDS_ON: [&str; 5] = ["rhodes", "wurlitzer", "glass", "waves", "vibraphone"];

struct Shared {
    state: Mutex<wire::InstrumentCapture>,
}
impl Shared {
    /// The line alone (a hint, a refusal): the capture's own fields stay.
    fn set(&self, working: bool, line: String, instrument: Option<String>) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.revision += 1;
        s.working = working;
        s.line = line;
        s.instrument = instrument;
    }
    /// A capture of `name` begins (or waits behind one): the instrument window shows it from here.
    fn begin(&self, name: &str, step: wire::CaptureStep) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.revision += 1;
        s.working = true;
        s.line = format!("Capturing {name}…");
        s.instrument = None;
        s.name = name.to_owned();
        s.step = Some(step);
        s.started = Some(epoch_ms());
        s.outcome = None;
        s.made = None;
    }
    /// What the running capture is doing now.
    fn step(&self, step: wire::CaptureStep) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.working && s.step != Some(step) {
            s.revision += 1;
            s.step = Some(step);
        }
    }
    /// How it ended: the instrument it made (its id and name), or why not.
    fn ended(&self, outcome: Result<&Made, &str>) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.revision += 1;
        s.working = false;
        s.step = None;
        match outcome {
            Ok(made) => {
                s.line = made.line();
                s.instrument = Some(made.id.clone());
                s.outcome = Some(wire::CaptureOutcome::Made);
                s.made = Some(made.name.clone());
            }
            Err(line) => {
                s.line = line.to_owned();
                s.instrument = None;
                s.outcome = Some(wire::CaptureOutcome::Failed);
                s.made = None;
            }
        }
    }
    /// The instrument window opened or closed (main.rs).
    fn window(&self, open: bool) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.window != open {
            s.revision += 1;
            s.window = open;
        }
    }
    fn working(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).working
    }
}

/// The drop target and its worker.
pub struct Maker {
    jobs: SyncSender<PathBuf>,
    shared: Arc<Shared>,
}

/// Where a capture writes and what it listens through.
#[derive(Clone)]
pub struct Setup {
    pub paths: Paths,
    pub catalog: Option<Catalog>,
    /// Optional external bank for legacy sampled definitions.
    pub samples: PathBuf,
}

impl Maker {
    pub fn start(setup: Setup) -> Self {
        let (jobs, queue) = mpsc::sync_channel::<PathBuf>(QUEUE);
        let shared = Arc::new(Shared {
            state: Mutex::new(wire::InstrumentCapture::default()),
        });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("note-make".into())
            .spawn(move || {
                for path in queue {
                    let name = display_name(&path);
                    worker.begin(&name, wire::CaptureStep::Reading);
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        make(&setup, &path, &name, &|step| worker.step(step))
                    }))
                    .unwrap_or_else(|panic| {
                        let what = panic
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                            .unwrap_or_default();
                        eprintln!("NOTE capture of {}: panic {what}", path.display());
                        kept(&path, "stopped", &what);
                        Err(format!("Couldn't make an instrument from {name}."))
                    });
                    match &outcome {
                        Ok(made) => worker.ended(Ok(made)),
                        Err(line) => worker.ended(Err(line)),
                    }
                }
            })
            .expect("the capture worker starts");
        Self { jobs, shared }
    }
    /// The line and what it made, for the state lane.
    pub fn state(&self) -> wire::InstrumentCapture {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    /// The instrument window (`panel-instrument`) opened or closed.
    pub fn window(&self, open: bool) {
        self.shared.window(open);
    }
    /// Files are over the window (a hint while nothing is being captured).
    pub fn hovering(&self, paths: &[PathBuf]) {
        if self.shared.working() {
            return;
        }
        let line = match recordings(paths).first() {
            Some(path) => format!("Drop to make an instrument from {}", display_name(path)),
            None if paths.is_empty() => return,
            None => NOT_A_RECORDING.to_owned(),
        };
        self.shared.set(false, line, None);
    }
    /// The files left the window without a drop.
    pub fn left(&self) {
        if !self.shared.working() {
            self.shared.set(false, String::new(), None);
        }
    }
    /// Files were dropped on the window (a real drop, or QA's through the
    /// same call): each recording is queued for the worker.
    pub fn dropped(&self, paths: &[PathBuf]) {
        let found = recordings(paths);
        if found.is_empty() {
            self.shared
                .set(self.shared.working(), NOT_A_RECORDING.to_owned(), None);
            return;
        }
        for path in found {
            match self.jobs.try_send(path.clone()) {
                Ok(()) => {
                    if !self.shared.working() {
                        self.shared.begin(&display_name(&path), wire::CaptureStep::Waiting);
                    }
                }
                Err(TrySendError::Full(_)) => {
                    self.shared.set(
                        true,
                        format!(
                            "Still capturing. Drop {} again when it's done.",
                            display_name(&path)
                        ),
                        None,
                    );
                }
                Err(TrySendError::Disconnected(_)) => {
                    self.shared
                        .set(false, "Capture is not available.".into(), None);
                }
            }
        }
    }
}

fn epoch_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

const NOT_A_RECORDING: &str = "NOTE makes instruments from WAV, AIFF or FLAC recordings.";

fn recordings(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .cloned()
        .collect()
}

/// What a capture made.
struct Made {
    id: String,
    name: String,
    /// A strum or a mix: the built-in it stands on.
    stands_on: Option<String>,
}
impl Made {
    fn line(&self) -> String {
        match &self.stands_on {
            None => format!("Captured · {}", self.name),
            Some(builtin) => format!("Captured · {} · its sound on {builtin}", self.name),
        }
    }
}

/// A file name as an instrument's name: no extension, separators as
/// spaces, sentence case when it shouts, at most 40 characters.
pub fn display_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let spaced: String = stem
        .chars()
        .map(|c| {
            if matches!(c, '_' | '-' | '.' | '+') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut words = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    words = words
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_owned();
    if words.is_empty() {
        return "My instrument".into();
    }
    let shouts = words.chars().any(char::is_alphabetic)
        && !words.chars().any(char::is_lowercase)
        && words.chars().filter(|c| c.is_alphabetic()).count() > 1;
    if shouts {
        words = words.to_lowercase();
    }
    let mut chars = words.chars();
    let first = chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    let name: String = (first + chars.as_str()).chars().take(MAX_NAME).collect();
    name.trim_end().to_owned()
}

/// The id for `name`: lowercase letters, digits and '-', starting with a
/// letter, short enough for its characters' ids.
pub fn id_for(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            id.push(c);
        } else if !id.ends_with('-') && !id.is_empty() {
            id.push('-');
        }
    }
    let mut id = id.trim_matches('-').to_owned();
    if !id.starts_with(|c: char| c.is_ascii_lowercase()) {
        id = if id.is_empty() {
            "my-instrument".into()
        } else {
            format!("my-{id}")
        };
    }
    id.truncate(shared::MAX_CHARACTER_BASE - 4);
    id.trim_end_matches('-').to_owned()
}

/// `base`, or `base-2`, `base-3`… : the first id nothing uses.
fn unused_id(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .expect("an unused id")
}
/// `name`, or `name 2`… : a name no library instrument has.
fn unused_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|n| {
            let suffix = format!(" {n}");
            let room = MAX_NAME - suffix.chars().count();
            format!(
                "{}{suffix}",
                name.chars().take(room).collect::<String>().trim_end()
            )
        })
        .find(|n| !taken(n))
        .expect("an unused name")
}

/// The built-in whose voice a character-only capture plays: a voice on
/// the pad, a bell-bright take on Glass, a bright one on the reed piano,
/// anything else on the warm tine piano.
pub fn closest_builtin(kind: &str, centroid_hz: f64) -> &'static str {
    if kind == "monophonic_voice" {
        "waves"
    } else if centroid_hz >= 4000.0 {
        "glass"
    } else if centroid_hz >= 2500.0 {
        "wurlitzer"
    } else {
        "rhodes"
    }
}

fn pretty(v: &Value) -> Vec<u8> {
    let mut s = serde_json::to_string_pretty(v).expect("JSON value");
    s.push('\n');
    s.into_bytes()
}

/// Capture, then wait until the library plays it (and say why not, the
/// memory budget included).
fn make(setup: &Setup, path: &Path, file_name: &str, step: &dyn Fn(wire::CaptureStep)) -> Result<Made, String> {
    let made = capture_steps(setup, path, file_name, step)?;
    step(wire::CaptureStep::Loading);
    let (id, name) = (&made.id, &made.name);
    let Some(catalog) = &setup.catalog else {
        return Err(format!(
            "{name} is captured, but the instrument library is not running."
        ));
    };
    let start = Instant::now();
    loop {
        let snapshot = catalog.snapshot();
        if let Some(entry) = snapshot.entry(id) {
            match entry.status {
                Status::Ready if entry.playing => return Ok(made),
                Status::Error => {
                    let why = entry
                        .errors
                        .first()
                        .map(|i| i.message.clone())
                        .unwrap_or_default();
                    eprintln!("NOTE capture: the library refused {id}: {why}");
                    logbook::write(format!("NOTE capture: the library refused the instrument: {}", why.replace(id, "…")));
                    return Err(format!("{name} is captured, but it can't play: {why}"));
                }
                _ => {}
            }
        }
        if start.elapsed() > LOAD_TIMEOUT {
            return Err(format!("{name} is captured, but it is still loading."));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A failed capture in the log, without the recording's name or place.
fn kept(path: &Path, what: &str, error: &impl std::fmt::Display) {
    let mut error = error.to_string().replace(&*path.to_string_lossy(), "…");
    for name in [path.file_name(), path.file_stem()].into_iter().flatten() {
        error = error.replace(&*name.to_string_lossy(), "…");
    }
    logbook::write(format!("NOTE capture {what}: {error}"));
}

/// Read, analyze, fit, write and publish into the library folder (the tests' way in: no steps said).
#[cfg(test)]
fn capture_into(setup: &Setup, path: &Path, file_name: &str) -> Result<Made, String> {
    capture_steps(setup, path, file_name, &|_| {})
}
/// Read, analyze, fit, write and publish, saying each step as it starts.
fn capture_steps(setup: &Setup, path: &Path, file_name: &str, step: &dyn Fn(wire::CaptureStep)) -> Result<Made, String> {
    step(wire::CaptureStep::Reading);
    let couldnt = || format!("Couldn't make an instrument from {file_name}.");
    let meta = std::fs::metadata(path).map_err(|_| format!("Couldn't open {file_name}."))?;
    if !meta.is_file() {
        return Err(NOT_A_RECORDING.into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "{file_name} is too large to capture (over 512 MB)."
        ));
    }
    let audio: Audio = audio_file::read(path).map_err(|e| {
        eprintln!("NOTE capture of {}: {e}", path.display());
        kept(path, "could not read the recording", &e);
        format!("Couldn't read {file_name}. NOTE reads WAV, AIFF and FLAC.")
    })?;
    if audio.left.is_empty() {
        return Err(format!("{file_name} holds no sound."));
    }
    if audio.seconds() > capture::MAX_SECONDS {
        return Err(format!(
            "{file_name} is {} long; NOTE captures up to {}. Trim it first.",
            minutes(audio.seconds()),
            minutes(capture::MAX_SECONDS)
        ));
    }
    let peak = audio
        .left
        .iter()
        .chain(&audio.right)
        .fold(0f32, |m, s| m.max(s.abs()));
    if peak < 0.001 {
        return Err(format!("{file_name} is silent."));
    }
    let instruments = &setup.paths.instruments;
    let characters = &setup.paths.characters;
    std::fs::create_dir_all(instruments).map_err(|_| couldnt())?;
    std::fs::create_dir_all(characters).map_err(|_| couldnt())?;
    let listed = setup.catalog.as_ref().map(|c| c.snapshot());
    let taken_id = |id: &str| {
        note_instrument::set::is_builtin(id)
            || instruments.join(id).exists()
            || listed.as_ref().is_some_and(|l| l.entry(id).is_some())
            || [Field::Attitude, Field::Environment].iter().any(|&f| {
                characters
                    .join(format!("{}.json", shared::character_id(id, f)))
                    .exists()
            })
    };
    let id = unused_id(&id_for(file_name), taken_id);
    let name = unused_name(file_name, |n| {
        listed
            .as_ref()
            .is_some_and(|l| l.instruments.iter().any(|e| e.name == n))
    });
    let options = fit::FitOptions {
        samples: setup.samples.clone(),
        id: id.clone(),
        name: name.clone(),
        ..fit::FitOptions::default()
    };
    step(wire::CaptureStep::Analysing);
    let report = capture::analyze(&audio, &options.analysis);
    step(wire::CaptureStep::Fitting);
    let mut result = fit::fit(&report, &audio, &options).map_err(|e| {
        eprintln!("NOTE capture of {}: {e}", path.display());
        kept(path, "could not fit it", &e);
        couldnt()
    })?;
    drop(audio);
    // The Sound panel's line for it, in plain words (the analysis's own is in capture.json).
    let file = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    if let (Some(def), Some(inst)) = (result.definition.as_mut(), result.instrument.as_ref()) {
        def["origin"] = json!("recording");
        let n = inst.zones.len();
        def["description"] = json!(format!(
            "Made from {file}, sampled from {n} note{}.",
            if n == 1 { "" } else { "s" }
        ));
    }
    step(wire::CaptureStep::Writing);
    // A hidden staging folder beside the instruments (one volume, so the
    // publish is one rename).
    let staging = instruments.join(format!(".note-make-{}", shared::unique()));
    let cleanup = Cleanup(staging.clone());
    std::fs::create_dir_all(&staging).map_err(|_| couldnt())?;
    let stands_on = if result.definition.is_some() {
        fit::library::write_library(&result, &staging).map_err(|e| {
            eprintln!("NOTE capture of {}: {e}", path.display());
            kept(path, "could not write it", &e);
            couldnt()
        })?;
        None
    } else {
        let builtin = closest_builtin(report.instrument.kind, report.attitude.tone.centroid_hz);
        write_character_only(&result, builtin, &name, &staging.join(&id)).map_err(|e| {
            eprintln!("NOTE capture of {}: {e}", path.display());
            kept(path, "could not write it", &e);
            couldnt()
        })?;
        Some(builtin)
    };
    // The square starts from the instrument's own fields.
    let own_room = matches!(result.fit.room, "dry" | "none");
    for (field, doc, register) in [
        (Field::Attitude, &result.attitude, true),
        (Field::Environment, &result.environment, own_room),
    ] {
        if !register || note_instrument::chain::compile_character_value(doc).is_err() {
            continue;
        }
        let file = characters.join(format!("{}.json", shared::character_id(&id, field)));
        if let Err(e) = shared::write_atomic(&file, &pretty(doc)) {
            eprintln!("NOTE capture: {}: {e}", file.display());
            kept(path, "could not keep a character", &e);
        }
    }
    let target = instruments.join(&id);
    std::fs::rename(staging.join(&id), &target).map_err(|e| {
        eprintln!("NOTE capture: publish {}: {e}", target.display());
        kept(path, "could not publish it", &e);
        couldnt()
    })?;
    drop(cleanup);
    Ok(Made {
        id,
        name,
        stands_on: stands_on.map(builtin_name),
    })
}

fn minutes(seconds: f64) -> String {
    let s = seconds.round() as u64;
    if s < 120 {
        format!("{s} s")
    } else {
        format!("{} min", (s + 30) / 60)
    }
}

fn builtin_name(id: &str) -> String {
    note_instrument::bundled(id)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|v| v["name"].as_str().map(str::to_owned))
        .unwrap_or_else(|| id.to_owned())
}

/// A character-only capture as a library instrument: the built-in's
/// definition under the new id and name, with the recording's attitude and
/// environment as its folder characters. Checked as the app checks it, then
/// written into `folder` (definition last).
fn write_character_only(
    result: &fit::CaptureResult,
    builtin: &str,
    name: &str,
    folder: &Path,
) -> Result<(), String> {
    let source = note_instrument::bundled(builtin).ok_or("no such built-in")?;
    let mut def: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let on = def["name"].as_str().unwrap_or(builtin).to_owned();
    def["id"] = json!(result.id);
    def["name"] = json!(name);
    def["description"] = json!(format!("The sound of {name}, played on the {on}."));
    def["origin"] = json!("recording");
    if let Some(tags) = def["tags"].as_array_mut() {
        tags.push(json!("captured"));
    }
    let definition = pretty(&def);
    let attitude = pretty(&result.attitude);
    let environment = pretty(&result.environment);
    let text = |b: &[u8]| String::from_utf8(b.to_vec()).expect("JSON is UTF-8");
    let (d, a, e) = (text(&definition), text(&attitude), text(&environment));
    shared::check(
        &Candidate {
            id: &result.id,
            definition: Some(&d),
            attitude: Some(&a),
            environment: Some(&e),
        },
        &Memory {
            files: Vec::new(),
            base: None,
        },
        Limits::DEFAULT,
    )
    .map_err(|r| format!("the app would not play this capture: {r}"))?;
    let capture = json!({
        "format": "note-capture",
        "version": 1,
        "id": result.id,
        "stands_on": builtin,
        "analysis": result.analysis.to_json(),
        "fit": result.fit.to_json(),
    });
    let summary = format!("{}\n{}", result.analysis.summary(), result.fit.summary());
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    for (file, bytes) in [
        (shared::ATTITUDE, attitude),
        (shared::ENVIRONMENT, environment),
        (shared::CAPTURE, pretty(&capture)),
        ("summary.txt", summary.into_bytes()),
        (shared::DEFINITION, definition),
    ] {
        shared::write_atomic(&folder.join(file), &bytes).map_err(|e| format!("{file}: {e}"))?;
    }
    Ok(())
}

/// Removes a staging folder on every way out.
struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Sound's "Add…" (`desktop_make {version, request}`; the client is
/// src/desktop/make.ts). Every request is a struct variant, even with no
/// fields (serde ignores unknown fields beside a unit variant's tag).
#[derive(Debug, serde::Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    /// Sound's native chooser. A path never comes from the page.
    FromRecording {},
}

/// One filter so both kinds are selectable without switching file types.
fn instrument_extensions() -> Vec<&'static str> {
    let mut extensions = EXTENSIONS.to_vec();
    extensions.push(note_desktop_protocol::INSTRUMENT_FILE_EXTENSION);
    extensions
}

fn route_selection(paths: Vec<PathBuf>, waiting: &crate::song_file::Waiting) -> Vec<PathBuf> {
    let (files, audio): (Vec<_>, Vec<_>) =
        paths.into_iter().partition(|p| crate::song_file::waiting::is_instrument_file(p));
    // Use the same importer, validation and conflict handling as Finder drops.
    waiting.add(files);
    audio
}

/// Answers whether anything was chosen (false: the chooser was cancelled).
#[tauri::command]
pub async fn desktop_make(
    version: u32,
    request: Request,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    match request {
        Request::FromRecording {} => {
            let dialog = app
                .dialog()
                .file()
                .set_title("Add a NOTE instrument or a recording")
                .add_filter("NOTE instruments and recordings", &instrument_extensions());
            let chosen = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_files())
                .await
                .map_err(|e| e.to_string())?;
            let Some(chosen) = chosen else {
                return Ok(false);
            };
            let paths: Vec<PathBuf> = chosen.into_iter().filter_map(|f| f.into_path().ok()).collect();
            if paths.is_empty() {
                return Ok(false);
            }
            let audio = route_selection(paths, &songs.instruments);
            if !audio.is_empty() {
                state.maker.dropped(&audio);
            }
            Ok(true)
        }
    }
}

#[cfg(test)]
mod request_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_request_is_strict_and_carries_no_path() {
        let parse = |v: Value| serde_json::from_value::<Request>(v);
        assert!(matches!(parse(json!({"action": "fromRecording"})).unwrap(), Request::FromRecording {}));
        for bad in [
            json!({"action": "fromRecording", "path": "/etc/passwd"}),
            json!({"action": "fromRecording", "paths": ["/tmp/a.wav"]}),
            json!({"action": "fromFolder"}),
            json!({"action": "from_recording"}),
            json!({}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_chooser_offers_what_a_drop_takes() {
        let extensions = instrument_extensions();
        for e in ["wav", "aiff", "flac", "noteinstrument"] {
            assert!(extensions.contains(&e), "{e}");
        }
        let offered = extensions.iter().map(|e| PathBuf::from(format!("take.{e}"))).collect();
        let waiting = crate::song_file::Waiting::instruments();
        let audio = route_selection(offered, &waiting);
        assert_eq!(recordings(&audio), audio);
        assert_eq!(audio.len(), EXTENSIONS.len());
        assert_eq!(waiting.next(), Some(PathBuf::from("take.noteinstrument")));
        let file = PathBuf::from("Phase-77-Touch-Study.NOTEINSTRUMENT");
        assert!(route_selection(vec![file.clone()], &waiting).is_empty());
        assert_eq!(waiting.next(), Some(file));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A float WAV of decaying harmonic plucks, one per `(start, hz)`, each
    /// ringing `ring` seconds (overlapping when they start closer).
    pub fn plucks(rate: u32, seconds: f64, notes: &[(f64, f64)], ring: f64) -> Vec<u8> {
        let frames = (f64::from(rate) * seconds) as usize;
        let mut data = vec![0f32; frames];
        for &(start, hz) in notes {
            let from = (start * f64::from(rate)) as usize;
            for i in from..frames.min(from + (ring * f64::from(rate)) as usize) {
                let t = (i - from) as f64 / f64::from(rate);
                let env = (t / 0.003).min(1.0) * (-t / (ring / 4.0)).exp();
                let mut x = 0.0;
                for (k, a) in [(1.0, 1.0), (2.0, 0.45), (3.0, 0.25), (4.0, 0.1)] {
                    x += a * (-t * k * 0.4).exp() * (2.0 * std::f64::consts::PI * hz * k * t).sin();
                }
                data[i] += (0.25 * env * x) as f32;
            }
        }
        let refs: Vec<&[f32]> = vec![&data];
        note_instrument_lab::wav::encode_f32_channels(rate, &refs)
    }
    fn setup(root: &Path) -> Setup {
        Setup {
            paths: Paths::at(root),
            catalog: None,
            samples: root.join("uninstalled-legacy-bank"),
        }
    }
    fn hz(midi: f64) -> f64 {
        440.0 * 2f64.powf((midi - 69.0) / 12.0)
    }
    /// Single notes become a sampled instrument the app's own check plays;
    /// its attitude becomes a library character; nothing is left staged.
    #[test]
    fn a_dropped_recording_becomes_a_playable_instrument() {
        let root = std::env::temp_dir().join(format!("note-make-test-{}", shared::unique()));
        let file = root.join("take").join("porch_pluck.wav");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let notes: Vec<(f64, f64)> = [48.0, 55.0, 60.0, 64.0, 67.0]
            .iter()
            .enumerate()
            .map(|(i, m)| (0.3 + i as f64 * 2.2, hz(*m)))
            .collect();
        std::fs::write(&file, plucks(48000, 12.0, &notes, 1.8)).unwrap();
        let setup = setup(&root);
        let name = display_name(&file);
        let made = capture_into(&setup, &file, &name).expect("captured");
        assert_eq!(
            (
                made.id.as_str(),
                made.name.as_str(),
                made.stands_on.is_none()
            ),
            ("porch-pluck", "Porch pluck", true)
        );
        let folder = setup.paths.instruments.join("porch-pluck");
        let read = |f: &str| std::fs::read_to_string(folder.join(f)).ok();
        let (def, att, env) = (
            read(shared::DEFINITION).unwrap(),
            read(shared::ATTITUDE),
            read(shared::ENVIRONMENT),
        );
        shared::check(
            &Candidate {
                id: "porch-pluck",
                definition: Some(&def),
                attitude: att.as_deref(),
                environment: env.as_deref(),
            },
            &shared::Disk(&folder),
            Limits::DEFAULT,
        )
        .expect("the app plays it");
        assert!(setup
            .paths
            .characters
            .join("porch-pluck-attitude.json")
            .is_file());
        let hidden: Vec<_> = std::fs::read_dir(&setup.paths.instruments)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(hidden.is_empty(), "nothing staged is left");
        // The same file again gets a new id and name.
        let again = capture_into(&setup, &file, &name).expect("captured again");
        assert_eq!(
            (again.id.as_str(), again.name.as_str()),
            ("porch-pluck-2", "Porch pluck")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    /// A strum gives a character only: it plays on the closest built-in.
    #[test]
    fn a_strum_becomes_its_sound_on_a_built_in() {
        let root = std::env::temp_dir().join(format!("note-make-test-{}", shared::unique()));
        let file = root.join("Strum.wav");
        std::fs::create_dir_all(&root).unwrap();
        let mut notes = Vec::new();
        // Clusters strummed 20 ms a string, each over the last one's ring.
        for c in 0..4 {
            for (k, m) in [57.0, 58.0, 63.0, 65.0, 70.0, 71.0].iter().enumerate() {
                notes.push((
                    0.3 + c as f64 * 0.9 + k as f64 * 0.02,
                    hz(m + (c % 2) as f64 * 2.0),
                ));
            }
        }
        std::fs::write(&file, plucks(48000, 6.0, &notes, 2.4)).unwrap();
        let setup = setup(&root);
        let made = capture_into(&setup, &file, "Strum").expect("captured");
        let folder = setup.paths.instruments.join(&made.id);
        let report = std::fs::read_to_string(folder.join(shared::CAPTURE)).unwrap();
        let report: Value = serde_json::from_str(&report).unwrap();
        let on = made.stands_on.clone().unwrap_or_else(|| {
            panic!(
                "a strum stands on a built-in: {}",
                report["analysis"]["instrument"]
            )
        });
        assert!(
            made.line().starts_with("Captured · Strum · its sound on "),
            "{}",
            made.line()
        );
        let read = |f: &str| std::fs::read_to_string(folder.join(f)).ok();
        let def = read(shared::DEFINITION).unwrap();
        assert!(def.contains(&format!("played on the {on}")), "{def}");
        shared::check(
            &Candidate {
                id: &made.id,
                definition: Some(&def),
                attitude: read(shared::ATTITUDE).as_deref(),
                environment: read(shared::ENVIRONMENT).as_deref(),
            },
            &shared::Disk(&folder),
            Limits::DEFAULT,
        )
        .expect("the app plays it");
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn plain_reasons_when_it_cannot() {
        let root = std::env::temp_dir().join(format!("note-make-test-{}", shared::unique()));
        std::fs::create_dir_all(&root).unwrap();
        let setup = setup(&root);
        let silent = root.join("quiet.wav");
        std::fs::write(&silent, plucks(48000, 2.0, &[], 1.0)).unwrap();
        assert_eq!(
            capture_into(&setup, &silent, "Quiet").err().unwrap(),
            "Quiet is silent."
        );
        let text = root.join("notes.wav");
        std::fs::write(&text, b"not audio at all").unwrap();
        assert_eq!(
            capture_into(&setup, &text, "Notes").err().unwrap(),
            "Couldn't read Notes. NOTE reads WAV, AIFF and FLAC."
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn names_come_from_the_file_name() {
        let n = |s: &str| display_name(Path::new(s));
        assert_eq!(n("/x/porch_guitar-take2.wav"), "Porch guitar take2");
        assert_eq!(n("/x/NYLON GUITAR C3.aiff"), "Nylon guitar c3");
        assert_eq!(n("/x/my Rhodes.flac"), "My Rhodes");
        assert_eq!(n("/x/__.wav"), "My instrument");
        assert_eq!(n("/x/Ölgemälde klang.wav"), "Ölgemälde klang");
        assert!(n(&format!("/x/{}.wav", "a".repeat(80))).chars().count() <= MAX_NAME);
        assert_eq!(id_for("Porch guitar take2"), "porch-guitar-take2");
        assert_eq!(id_for("Ölgemälde klang"), "lgem-lde-klang");
        assert_eq!(id_for("808 kick"), "my-808-kick");
        assert_eq!(id_for("…"), "my-instrument");
        for name in ["Porch guitar", "808", "x".repeat(90).as_str()] {
            let id = id_for(name);
            assert!(note_instrument::set::valid_id(&id), "{id}");
            assert!(shared::character_id(&id, Field::Environment).len() <= 64);
        }
        assert_eq!(
            unused_id("piano", |id| id == "piano" || id == "piano-2"),
            "piano-3"
        );
        assert_eq!(unused_name("Porch", |n| n == "Porch"), "Porch 2");
    }
    #[test]
    fn only_recordings_are_taken() {
        let got = recordings(&[
            PathBuf::from("/a/take.WAV"),
            PathBuf::from("/a/notes.txt"),
            PathBuf::from("/a/b.aif"),
            PathBuf::from("/a/c.flac"),
            PathBuf::from("/a/d.mp3"),
        ]);
        assert_eq!(got.len(), 3);
    }
    #[test]
    fn every_stand_in_is_a_built_in_a_library_instrument_may_copy() {
        for id in STANDS_ON {
            let def = note_instrument::bundled(id).expect("bundled");
            let compiled = note_instrument::compile(def).expect("compiles");
            assert!(compiled.sample_set().is_none(), "{id} plays a bank set");
        }
        for (kind, hz) in [
            ("strum", 900.0),
            ("mixed", 3000.0),
            ("chords", 5000.0),
            ("monophonic_voice", 1000.0),
        ] {
            assert!(STANDS_ON.contains(&closest_builtin(kind, hz)));
        }
    }
}
