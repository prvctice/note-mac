//! Loading one library instrument folder on an ordinary (loader) thread:
//! read and validate `definition.json`, apply the folder's own
//! `attitude.json` / `environment.json` characters, read every file zone's
//! WAV and convert it to the engine rate with the offline windowed-sinc
//! resampler, and read the impulse responses its chain names. Nothing here
//! touches a renderer; the result ([`Prepared`]) moves to the control
//! thread, which publishes it ([`crate::control::Host::put_library`]).
use crate::audio_input::resample_offline;
use note_dsp::chain::ImpulseData;
use note_dsp::sample::{Pcm, MAX_FRAMES};
use note_instrument::chain::ImpulseResolver;
use note_instrument::library::{self as shared, check_folder, folder_file, wav, Limits};
pub use note_instrument::library::{
    plain_path, Issue, ATTITUDE, CAPTURE, DEFINITION, ENVIRONMENT, MAX_JSON_BYTES, MAX_WAV_BYTES,
};
use note_instrument::{CompiledInstrument, Family};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Memory budget for library recordings, after conversion to the engine
/// rate (32-bit float, per channel). Library instruments are fully
/// resident: every zone of every installed instrument is in memory while
/// it plays, so a song never waits for a disk read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// One instrument's recordings.
    pub instrument_bytes: usize,
    /// All installed library instruments together.
    pub library_bytes: usize,
}
impl Budget {
    /// 384 MiB per instrument ([`note_instrument::library::INSTRUMENT_BYTES`],
    /// measured at the library's worst-case engine rate, 96 kHz: about 8.7
    /// minutes of stereo recordings there, 17 at 48 kHz), 1 GiB for the
    /// whole library at the engine's own rate. The built-in Salamander cache
    /// keeps its own 192 MiB.
    pub const DEFAULT: Self = Self {
        instrument_bytes: note_instrument::library::INSTRUMENT_BYTES,
        library_bytes: 1024 * 1024 * 1024,
    };
}
impl Default for Budget {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why a folder did not load. `incomplete` marks problems a writer still
/// in progress causes (a truncated WAV or JSON), which the watcher retries
/// quietly for a while before it reports them.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub issues: Vec<Issue>,
    pub incomplete: bool,
    /// What the definition says about itself, when it parsed far enough.
    pub info: Option<Box<Info>>,
}
impl Failure {
    pub fn one(issue: Issue) -> Self {
        Self {
            issues: vec![issue],
            incomplete: false,
            info: None,
        }
    }
}

/// What a library instrument says about itself: the shared language of
/// the three fields (`words` from its attitude and environment and its
/// tags) and its family.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    pub family: &'static str,
    /// Its player controls (`crate::control::player_controls`).
    pub controls: Vec<crate::control::player_controls::PlayerControl>,
    /// Who made it: `recording`, `builder` or `import` (the definition's
    /// `origin`; absent: `import`).
    pub origin: &'static str,
}
pub fn family_name(family: Family) -> &'static str {
    match family {
        Family::Modal => "modal",
        Family::Sampled => "sampled",
        Family::Tonewheel => "tonewheel",
        Family::Tine => "tine",
        Family::Strings => "strings",
        Family::Resonator => "resonator",
        Family::Percussion => "percussion",
    }
}
pub fn info(compiled: &CompiledInstrument) -> Info {
    let meta = compiled.metadata();
    let mut words: Vec<String> = Vec::new();
    let fields = compiled
        .chain()
        .map(|c| c.fields().to_vec())
        .unwrap_or_default();
    for word in fields
        .iter()
        .flat_map(|f| f.words.iter())
        .chain(meta.tags.iter())
    {
        let word = word.to_lowercase();
        if words.len() < 8 && !words.contains(&word) {
            words.push(word);
        }
    }
    Info {
        id: meta.id.clone(),
        name: meta.name.clone(),
        description: meta.description.clone(),
        words,
        family: family_name(compiled.family()),
        controls: crate::control::player_controls::player_controls(compiled),
        origin: meta.origin.as_str(),
    }
}

/// What identifies a recording on disk: its relative path, size and a
/// 64-bit FNV-1a hash of its bytes. A replaced definition whose zone keeps
/// the same index and identity keeps its recording (no second copy).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileIdentity {
    pub file: String,
    pub bytes: u64,
    pub hash: u64,
}
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// One file zone's recording at the engine rate.
pub struct PreparedZone {
    pub identity: FileIdentity,
    pub pcm: Pcm,
}
impl std::fmt::Debug for PreparedZone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedZone")
            .field("identity", &self.identity)
            .field("info", &self.pcm.info())
            .finish()
    }
}
impl PreparedZone {
    pub fn bytes(&self) -> usize {
        let info = self.pcm.info();
        info.frames * info.channels * 4
    }
}

/// A loaded instrument folder, ready for the control thread.
#[derive(Debug)]
pub struct Prepared {
    pub id: String,
    pub folder: PathBuf,
    pub info: Info,
    /// The definition JSON as installed (with the folder's characters).
    pub source: String,
    /// The engine rate the recordings were converted to.
    pub rate: u32,
    /// File zones in definition order (zone `i` plays as `Key::zone(i)`).
    pub zones: Vec<PreparedZone>,
    /// Impulse responses the chain names, by path, at their file's rate.
    pub impulses: BTreeMap<String, Arc<ImpulseData>>,
    /// Non-fatal problems (an unreadable capture report).
    pub warnings: Vec<Issue>,
    /// Wall time the load took.
    pub load_seconds: f64,
    /// Read for the listing only ([`load_definition`]): checked, no
    /// recordings or impulse files read. The host parks it; it loads in
    /// full once something uses it.
    pub parked: bool,
}
impl Prepared {
    /// Recording memory (after conversion).
    pub fn bytes(&self) -> usize {
        self.zones.iter().map(PreparedZone::bytes).sum()
    }
    /// Resolves this instrument's impulse files from what was read at load.
    pub fn resolver(&self) -> PreparedImpulses<'_> {
        PreparedImpulses(&self.impulses)
    }
}

/// Impulse files a load already read ([`Prepared::impulses`]); a path the
/// load did not read is refused (the chain was prepared once at load, so
/// every path it names is here).
pub struct PreparedImpulses<'a>(pub &'a BTreeMap<String, Arc<ImpulseData>>);
impl ImpulseResolver for PreparedImpulses<'_> {
    fn load(&self, path: &str) -> Result<ImpulseData, String> {
        self.0
            .get(path)
            .map(|data| (**data).clone())
            .ok_or_else(|| format!("impulse file '{path}' was not loaded with the instrument"))
    }
}

fn read_limited(path: &Path, limit: u64, file: &str) -> Result<Vec<u8>, Issue> {
    let len = std::fs::metadata(path)
        .map_err(|e| Issue::new(file, None, format!("cannot read: {e}")))?
        .len();
    if len > limit {
        return Err(Issue::new(
            file,
            None,
            format!("is {len} bytes; at most {limit} are read"),
        ));
    }
    std::fs::read(path).map_err(|e| Issue::new(file, None, format!("cannot read: {e}")))
}
fn read_json(folder: &Path, file: &str) -> Result<Option<String>, Failure> {
    shared::read_json(folder, file).map_err(|r| Failure {
        issues: r.issues,
        incomplete: r.incomplete,
        info: None,
    })
}

/// A recording read and converted: its identity and planes at `rate`.
struct Recording {
    identity: FileIdentity,
    rate: f64,
    left: Vec<f32>,
    right: Option<Vec<f32>>,
}
/// Read a recording (the library's strict WAV reader: 8-32-bit integer or
/// 32/64-bit float, mono or stereo, any rate) and convert it to `rate`.
/// Returns the planes and the bytes' identity. `incomplete` errors are
/// truncations.
fn read_recording(
    folder: &Path,
    file: &str,
    rate: u32,
    budget_left: usize,
) -> Result<Recording, (Issue, bool)> {
    let path = folder_file(folder, file).map_err(|m| (Issue::new(file, None, m), false))?;
    let bytes = read_limited(&path, MAX_WAV_BYTES, file).map_err(|e| (e, false))?;
    let identity = FileIdentity {
        file: file.into(),
        bytes: bytes.len() as u64,
        hash: fnv1a(&bytes),
    };
    let wav =
        wav::recording(&bytes).map_err(|e| (Issue::new(file, None, e.message), e.truncated))?;
    let channels = usize::from(wav.channels);
    let ratio = f64::from(rate) / f64::from(wav.rate);
    let frames = (wav.frames as f64 * ratio).round() as usize;
    if frames > MAX_FRAMES {
        return Err((
            Issue::new(
                file,
                None,
                format!(
                    "is {:.1} s long; a recording plays at most {:.0} s",
                    wav.frames as f64 / f64::from(wav.rate),
                    MAX_FRAMES as f64 / f64::from(rate)
                ),
            ),
            false,
        ));
    }
    let needed = frames * channels * 4;
    if needed > budget_left {
        return Err((
            Issue::new(
                file,
                None,
                format!(
                    "needs {} MiB at {rate} Hz, over the instrument's memory budget",
                    mib(needed)
                ),
            ),
            false,
        ));
    }
    let converted = resample_offline(&wav.samples, channels, ratio);
    let left: Vec<f32> = converted.iter().step_by(channels).copied().collect();
    let right = (channels == 2).then(|| converted.iter().skip(1).step_by(2).copied().collect());
    Ok(Recording {
        identity,
        rate: f64::from(rate),
        left,
        right,
    })
}
pub fn mib(bytes: usize) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

/// Records every impulse file the chain asks for while it is prepared
/// once at load (so the control thread never reads files).
struct ReadImpulses<'a> {
    folder: &'a Path,
    rate: u32,
    read: RefCell<BTreeMap<String, Arc<ImpulseData>>>,
    issues: RefCell<Vec<(Issue, bool)>>,
}
impl ImpulseResolver for ReadImpulses<'_> {
    fn load(&self, path: &str) -> Result<ImpulseData, String> {
        if let Some(data) = self.read.borrow().get(path) {
            return Ok((**data).clone());
        }
        // Converted to the engine rate here, with the offline resampler.
        let result =
            read_recording(self.folder, path, self.rate, usize::MAX).map(|r| ImpulseData {
                rate: r.rate,
                left: r.left,
                right: r.right,
            });
        match result {
            Ok(data) => {
                self.read
                    .borrow_mut()
                    .insert(path.into(), Arc::new(data.clone()));
                Ok(data)
            }
            Err((issue, incomplete)) => {
                let message = issue.message.clone();
                self.issues.borrow_mut().push((issue, incomplete));
                Err(format!("impulse file '{path}': {message}"))
            }
        }
    }
}

/// Load the instrument in `folder` (its name is the id) for an engine at
/// `rate`, within `budget_left` bytes of recordings.
pub fn load_instrument(
    folder: &Path,
    rate: u32,
    budget: Budget,
    budget_left: usize,
) -> Result<Prepared, Failure> {
    let started = Instant::now();
    // The library's one playability check (the MCP server and the capture
    // fitter run the same before they write), held to the worst-case
    // engine rate so the verdict does not depend on this device.
    let playable = check_folder(folder, Limits::for_engine(rate, budget.instrument_bytes))
        .map_err(|r| Failure {
            issues: r.issues,
            incomplete: r.incomplete,
            info: r.compiled.map(|c| Box::new(info(&c))),
        })?;
    let id = playable.id.clone();
    let source = playable.effective.clone();
    let compiled = playable.compiled;
    let about = info(&compiled);
    let fail = |issues: Vec<Issue>, incomplete: bool| Failure {
        issues,
        incomplete,
        info: Some(Box::new(about.clone())),
    };
    let mut warnings = Vec::new();
    match read_json(folder, CAPTURE) {
        Ok(Some(text)) => {
            if !serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|v| v.is_object()) {
                warnings.push(Issue::new(
                    CAPTURE,
                    Some("$".into()),
                    "is not a JSON object",
                ));
            }
        }
        Ok(None) => {}
        Err(failure) if failure.incomplete => return Err(fail(failure.issues, true)),
        Err(failure) => warnings.extend(failure.issues),
    }
    // Recordings, in zone order, within the instrument's budget.
    let mut zones = Vec::new();
    let mut issues = Vec::new();
    let mut incomplete = false;
    let mut left = budget.instrument_bytes.min(budget_left);
    let mut used = 0usize;
    for (index, zone) in compiled.sample_zones().unwrap_or(&[]).iter().enumerate() {
        match read_recording(folder, &zone.file, rate, left) {
            Ok(Recording {
                identity,
                rate,
                left: l,
                right: r,
            }) => {
                let pcm = Pcm::new(rate, l.into_boxed_slice(), r.map(Vec::into_boxed_slice))
                    .map_err(|e| {
                        fail(
                            vec![Issue::new(
                                zone.file.clone(),
                                None,
                                format!("cannot play: {e}"),
                            )],
                            false,
                        )
                    })?;
                let zone = PreparedZone { identity, pcm };
                left -= zone.bytes();
                used += zone.bytes();
                zones.push(zone);
            }
            Err((mut issue, truncated)) => {
                if issue.message.contains("memory budget") {
                    issue.message = format!(
                        "{} (zone {index}; {} MiB already loaded; the budget is {} MiB per \
                         instrument and {} MiB for the library)",
                        issue.message,
                        mib(used),
                        mib(budget.instrument_bytes),
                        mib(budget.library_bytes)
                    );
                }
                issue.path = Some(format!("$.voice.sources[0].zones[{index}].file"));
                incomplete |= truncated;
                issues.push(issue);
                if issues.len() >= 8 {
                    break;
                }
            }
        }
    }
    if !issues.is_empty() {
        return Err(fail(issues, incomplete));
    }
    // Prepare the chain once at the engine rate: this checks it and reads
    // every impulse file it names.
    let reader = ReadImpulses {
        folder,
        rate,
        read: RefCell::new(BTreeMap::new()),
        issues: RefCell::new(Vec::new()),
    };
    if let Some(chain) = compiled.chain() {
        if let Err(e) = chain.prepare(f64::from(rate), &chain.default_inputs(), &reader) {
            let read = reader.issues.into_inner();
            let incomplete = read.iter().any(|(_, t)| *t);
            let mut issues: Vec<Issue> = read.into_iter().map(|(i, _)| i).collect();
            if issues.is_empty() {
                issues.push(Issue::new(DEFINITION, None, e.to_string()));
            }
            return Err(fail(issues, incomplete));
        }
    }
    Ok(Prepared {
        id,
        folder: folder.to_path_buf(),
        info: about,
        source,
        rate,
        zones,
        impulses: reader.read.into_inner(),
        warnings,
        load_seconds: started.elapsed().as_secs_f64(),
        parked: false,
    })
}

/// An instrument folder read for the listing only, for an instrument
/// nothing plays yet: the library's playability check (as
/// [`load_instrument`] runs it), its listing and its definition, with no
/// recording decoded and no impulse file read, so a library of any size
/// costs only its definitions until an instrument is used. The host parks
/// it ([`crate::control::Host::put_library`]); a full load follows once
/// something chooses it.
pub fn load_definition(folder: &Path, rate: u32, budget: Budget) -> Result<Prepared, Failure> {
    let started = Instant::now();
    let playable = check_folder(folder, Limits::for_engine(rate, budget.instrument_bytes))
        .map_err(|r| Failure {
            issues: r.issues,
            incomplete: r.incomplete,
            info: r.compiled.map(|c| Box::new(info(&c))),
        })?;
    Ok(Prepared {
        id: playable.id.clone(),
        folder: folder.to_path_buf(),
        info: info(&playable.compiled),
        source: playable.effective.clone(),
        rate,
        zones: Vec::new(),
        impulses: BTreeMap::new(),
        warnings: Vec::new(),
        load_seconds: started.elapsed().as_secs_f64(),
        parked: true,
    })
}

/// A signature instrument that ships with the app (`note_instrument::
/// SIGNATURE`), ready for the control thread like a loaded folder: no
/// files (its fields' chains are FDN reverbs and inline blocks; a sampled
/// one plays the bank's set through the piano host), checked and its chain
/// prepared once at `rate` here.
pub fn load_bundled(id: &str, json: &str, rate: u32) -> Result<Prepared, Failure> {
    let started = Instant::now();
    let compiled = note_instrument::compile(json)
        .map_err(|e| Failure::one(Issue::new(DEFINITION, Some(e.path.clone()), e.to_string())))?;
    let about = info(&compiled);
    if let Some(chain) = compiled.chain() {
        if !chain.impulse_paths().is_empty() {
            return Err(Failure::one(Issue::new(
                DEFINITION,
                None,
                "a bundled instrument has no folder to read impulse files from",
            )));
        }
        chain
            .prepare(
                f64::from(rate),
                &chain.default_inputs(),
                &PreparedImpulses(&BTreeMap::new()),
            )
            .map_err(|e| Failure::one(Issue::new(DEFINITION, None, e.to_string())))?;
    }
    Ok(Prepared {
        id: id.to_owned(),
        folder: PathBuf::new(),
        info: about,
        source: json.to_owned(),
        rate,
        zones: Vec::new(),
        impulses: BTreeMap::new(),
        warnings: Vec::new(),
        load_seconds: started.elapsed().as_secs_f64(),
        parked: false,
    })
}

/// A standalone character in the library's `characters/` folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterInfo {
    pub id: String,
    pub field: &'static str,
    pub name: String,
    pub description: String,
    pub words: Vec<String>,
    pub source: String,
}
/// Read and validate `characters/<id>.json` (`note.character/1`): the
/// library's standalone-character rule
/// ([`note_instrument::library::check_character`]: named for its id, not a
/// shipped id, no impulse files).
pub fn load_character(file: &Path) -> Result<CharacterInfo, Failure> {
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let folder = file.parent().unwrap_or(Path::new("."));
    let text = read_json(folder, &name)?
        .ok_or_else(|| Failure::one(Issue::new(name.clone(), None, "disappeared while reading")))?;
    let compiled = shared::check_character(&name, &text).map_err(Failure::one)?;
    let field = compiled.info();
    Ok(CharacterInfo {
        id: compiled.id.clone(),
        field: compiled.field.name(),
        name: field.name.clone().unwrap_or_else(|| compiled.id.clone()),
        description: field.description.clone(),
        words: field.words.clone(),
        source: text,
    })
}
