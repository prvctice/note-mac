//! Can the app play this instrument folder? The one check: the app's
//! loader runs it before it decodes anything, the MCP server runs it on
//! what it is about to write (and on every folder it reads), and the
//! capture fitter runs it before it writes a library folder. Every problem
//! names its file and, where it has one, its JSON path.
use super::wav::{self, Wav, WavError, WavInfo};
use super::{
    folder_file, ATTITUDE, DEFINITION, ENVIRONMENT, INSTRUMENT_BYTES, MAX_JSON_BYTES,
    MAX_WAV_BYTES, WORST_CASE_RATE,
};
use crate::chain::{
    apply_character, compile_character, ApplyMode, CompiledCharacter, Field, ImpulseResolver,
};
use crate::compile::{compile, CompiledInstrument, Family, FILE_SET};
use crate::error::DefinitionError;
use note_dsp::chain::ImpulseData;
use note_dsp::sample::MAX_FRAMES;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

/// One problem with a library file: which file, where in it (a JSON path
/// such as `$.voice.sources[0].zones[3].file`, when it has one) and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub file: String,
    pub path: Option<String>,
    pub message: String,
}
impl Issue {
    pub fn new(file: impl Into<String>, path: Option<String>, message: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            path,
            message: message.into(),
        }
    }
    fn definition(e: &DefinitionError, file: &str) -> Self {
        Self::new(file, Some(e.path.clone()), e.message.clone())
    }
}
impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.path {
            Some(path) => write!(f, "{} {}: {}", self.file, path, self.message),
            None => write!(f, "{}: {}", self.file, self.message),
        }
    }
}

/// What an instrument is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The engine rate the frame limit and the memory budget are measured
    /// at.
    pub rate: u32,
    /// Recording memory one instrument may hold at that rate.
    pub instrument_bytes: usize,
}
impl Limits {
    /// The library's own limits: [`WORST_CASE_RATE`] and
    /// [`INSTRUMENT_BYTES`]. Producers check against these.
    pub const DEFAULT: Self = Self {
        rate: WORST_CASE_RATE,
        instrument_bytes: INSTRUMENT_BYTES,
    };
    /// An engine at `rate` with its own per-instrument budget: the worst
    /// case, or the engine's rate when it runs faster still.
    pub fn for_engine(rate: u32, instrument_bytes: usize) -> Self {
        Self {
            rate: rate.max(WORST_CASE_RATE),
            instrument_bytes,
        }
    }
}
impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why a file could not be used. `incomplete` marks a file a writer is
/// probably still writing (it ends early).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub incomplete: bool,
}
impl Problem {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            incomplete: false,
        }
    }
}
impl From<WavError> for Problem {
    fn from(e: WavError) -> Self {
        Self {
            message: e.message,
            incomplete: e.truncated,
        }
    }
}

/// Where an instrument's recordings come from: its folder on disk, or
/// files a writer holds in memory before it writes them.
pub trait Files {
    /// The headers of the recording at `rel`.
    fn info(&self, rel: &str) -> Result<WavInfo, Problem>;
    /// The recording at `rel`, decoded.
    fn read(&self, rel: &str) -> Result<Wav, Problem>;
}

/// An instrument folder on disk.
pub struct Disk<'a>(pub &'a Path);
impl Disk<'_> {
    fn file(&self, rel: &str) -> Result<std::path::PathBuf, Problem> {
        let path = folder_file(self.0, rel).map_err(Problem::new)?;
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Problem::new("is missing from the instrument's folder"))
            }
            Err(e) => return Err(Problem::new(format!("cannot read: {e}"))),
        };
        if !meta.is_file() {
            return Err(Problem::new("is not a file"));
        }
        if meta.len() > MAX_WAV_BYTES {
            return Err(Problem::new(format!(
                "is {} bytes; at most {MAX_WAV_BYTES} are read",
                meta.len()
            )));
        }
        Ok(path)
    }
}
impl Files for Disk<'_> {
    fn info(&self, rel: &str) -> Result<WavInfo, Problem> {
        Ok(wav::info(&self.file(rel)?)?)
    }
    fn read(&self, rel: &str) -> Result<Wav, Problem> {
        Ok(wav::read(&self.file(rel)?)?)
    }
}

/// Files in memory (what a writer is about to write), over another source
/// (the folder as it is) for the rest.
pub struct Memory<'a> {
    pub files: Vec<(&'a str, &'a [u8])>,
    pub base: Option<&'a dyn Files>,
}
impl Memory<'_> {
    fn bytes(&self, rel: &str) -> Option<Result<&[u8], Problem>> {
        let (_, bytes) = self.files.iter().rev().find(|(name, _)| *name == rel)?;
        if bytes.len() as u64 > MAX_WAV_BYTES {
            return Some(Err(Problem::new(format!(
                "is {} bytes; at most {MAX_WAV_BYTES} are read",
                bytes.len()
            ))));
        }
        Some(Ok(bytes))
    }
    fn missing() -> Problem {
        Problem::new("is missing from the instrument's folder")
    }
}
impl Files for Memory<'_> {
    fn info(&self, rel: &str) -> Result<WavInfo, Problem> {
        match self.bytes(rel) {
            Some(bytes) => Ok(wav::info_of(bytes?)?),
            None => self.base.ok_or_else(Self::missing)?.info(rel),
        }
    }
    fn read(&self, rel: &str) -> Result<Wav, Problem> {
        match self.bytes(rel) {
            Some(bytes) => Ok(wav::parse(bytes?)?),
            None => self.base.ok_or_else(Self::missing)?.read(rel),
        }
    }
}

/// An instrument folder's documents: its name (the id), `definition.json`
/// and the folder characters, as written or about to be written.
#[derive(Clone, Copy, Debug)]
pub struct Candidate<'a> {
    pub id: &'a str,
    pub definition: Option<&'a str>,
    pub attitude: Option<&'a str>,
    pub environment: Option<&'a str>,
}

/// A playable folder.
#[derive(Clone, Debug)]
pub struct Playable {
    pub id: String,
    /// `definition.json` as written.
    pub source: String,
    /// What the app plays: the definition with the folder's characters.
    pub effective: String,
    /// `effective`, compiled.
    pub compiled: CompiledInstrument,
    /// The folder characters that apply.
    pub characters: Vec<Field>,
    /// Each file zone's recording, in zone order.
    pub zones: Vec<WavInfo>,
    /// The impulse files the chain names.
    pub impulses: Vec<String>,
    /// Recording memory at [`Limits::rate`].
    pub bytes: usize,
}

/// Why a folder does not play.
#[derive(Clone)]
pub struct Rejection {
    pub issues: Vec<Issue>,
    /// The problems are what a writer still at work causes (a truncated
    /// WAV or JSON, a definition not written yet): worth a quiet retry.
    pub incomplete: bool,
    /// The definition, compiled as far as it got (for its name and words).
    pub compiled: Option<Box<CompiledInstrument>>,
}
impl Rejection {
    fn one(issue: Issue) -> Self {
        Self {
            issues: vec![issue],
            incomplete: false,
            compiled: None,
        }
    }
    /// The first problem.
    pub fn first(&self) -> &Issue {
        &self.issues[0]
    }
}
impl std::fmt::Debug for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rejection")
            .field("issues", &self.issues)
            .field("incomplete", &self.incomplete)
            .finish()
    }
}
impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, issue) in self.issues.iter().enumerate() {
            if i > 0 {
                f.write_str("; ")?;
            }
            write!(f, "{issue}")?;
        }
        Ok(())
    }
}

fn mib(bytes: usize) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

/// Read a library JSON document (`file` in `folder`): `None` when it does
/// not exist. Links are refused (the library's link rule), and a document
/// that ends early is `incomplete`.
pub fn read_json(folder: &Path, file: &str) -> Result<Option<String>, Rejection> {
    let path = folder_file(folder, file).map_err(|m| Rejection::one(Issue::new(file, None, m)))?;
    if !path.is_file() {
        return Ok(None);
    }
    let len = std::fs::metadata(&path)
        .map_err(|e| Rejection::one(Issue::new(file, None, format!("cannot read: {e}"))))?
        .len();
    if len > MAX_JSON_BYTES {
        return Err(Rejection::one(Issue::new(
            file,
            None,
            format!("is {len} bytes; at most {MAX_JSON_BYTES} are read"),
        )));
    }
    let bytes = std::fs::read(&path)
        .map_err(|e| Rejection::one(Issue::new(file, None, format!("cannot read: {e}"))))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| Rejection::one(Issue::new(file, None, "is not UTF-8 text")))?;
    // A truncated document (a writer still at work) reads as an early end.
    if let Err(e) = serde_json::from_str::<Value>(&text) {
        return Err(Rejection {
            issues: vec![Issue::new(
                file,
                Some("$".into()),
                format!("is not valid JSON: {e}"),
            )],
            incomplete: e.is_eof(),
            compiled: None,
        });
    }
    Ok(Some(text))
}

/// [`check`] the instrument folder at `folder` (its name is the id).
pub fn check_folder(folder: &Path, limits: Limits) -> Result<Playable, Rejection> {
    let id = folder
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    check_id(&id)?;
    let definition = read_json(folder, DEFINITION)?;
    let read_character = |file: &str| {
        read_json(folder, file).map_err(|r| Rejection {
            compiled: definition
                .as_deref()
                .and_then(|d| compile(d).ok())
                .map(Box::new),
            ..r
        })
    };
    let (attitude, environment) = match &definition {
        Some(_) => (read_character(ATTITUDE)?, read_character(ENVIRONMENT)?),
        // Only whether they exist matters without a definition.
        None => (
            folder.join(ATTITUDE).is_file().then(String::new),
            folder.join(ENVIRONMENT).is_file().then(String::new),
        ),
    };
    let candidate = Candidate {
        id: &id,
        definition: definition.as_deref(),
        attitude: attitude.as_deref(),
        environment: environment.as_deref(),
    };
    check(&candidate, &Disk(folder), limits)
}

fn check_id(id: &str) -> Result<(), Rejection> {
    if crate::set::is_builtin(id) {
        return Err(Rejection::one(Issue::new(
            id,
            None,
            format!("'{id}' is a built-in instrument's id; name the folder another id"),
        )));
    }
    if crate::suite(id).is_some() {
        return Err(Rejection::one(Issue::new(
            id,
            None,
            format!(
                "'{id}' is a NOTE stock instrument's id (it ships with the app); name the \
                 folder another id"
            ),
        )));
    }
    if crate::signature(id).is_some() {
        return Err(Rejection::one(Issue::new(
            id,
            None,
            format!(
                "'{id}' is a NOTE signature instrument's id (it ships with the app); name the \
                 folder another id"
            ),
        )));
    }
    if !crate::set::valid_id(id) {
        return Err(Rejection::one(Issue::new(
            id,
            None,
            format!(
                "the folder name '{id}' is not an instrument id (1-64 characters of a-z, 0-9, _ \
                 and -, starting with a letter)"
            ),
        )));
    }
    Ok(())
}

/// Where each impulse path sits in a definition (`$.<field>.chain[i]`) or
/// a character (`$.chain[i]`).
fn impulse_locations(doc: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut scan = |chain: &Value, prefix: &str| {
        for (i, block) in chain.as_array().into_iter().flatten().enumerate() {
            if let Some(p) = block["impulse"]["path"].as_str() {
                out.push((format!("{prefix}.chain[{i}].impulse.path"), p.to_owned()));
            }
        }
    };
    scan(&doc["chain"], "$");
    for field in ["attitude", "environment"] {
        scan(&doc[field]["chain"], &format!("$.{field}"));
    }
    out
}

/// Reads the impulse files a chain names while it is prepared once.
struct Impulses<'a> {
    files: &'a dyn Files,
    problems: RefCell<Vec<(String, Problem)>>,
}
impl ImpulseResolver for Impulses<'_> {
    fn load(&self, path: &str) -> Result<ImpulseData, String> {
        let result = self
            .files
            .info(path)
            .and_then(|info| wav::recording_rule(&info).map_err(Problem::from))
            .and_then(|()| self.files.read(path));
        match result {
            Ok(wav) => {
                let mut planes = wav.planes().into_iter();
                Ok(ImpulseData {
                    rate: f64::from(wav.rate),
                    left: planes.next().unwrap_or_default(),
                    right: planes.next(),
                })
            }
            Err(problem) => {
                let message = problem.message.clone();
                self.problems.borrow_mut().push((path.into(), problem));
                Err(message)
            }
        }
    }
}

/// Can the app play `candidate` with the recordings in `files`, within
/// `limits`? The rules, in the order the app's loader applies them:
///
/// 1. the folder name is an instrument id and not a built-in's;
/// 2. `definition.json` exists (without it the folder holds only
///    characters, or a writer has not finished: `incomplete`);
/// 3. it validates, and its `id` is the folder's name;
/// 4. it is not a tonewheel (the live host cannot play custom organs);
/// 5. `attitude.json` / `environment.json` are characters of their field
///    and apply;
/// 6. the result validates and plays its own file zones (not a bank set
///    such as the built-in Grand's recordings);
/// 7. every zone's recording is a mono or stereo WAV the reader accepts,
///    within the frame limit and the memory budget at [`Limits::rate`];
/// 8. every impulse file the chain names is one too, and the chain
///    prepares with them at that rate.
pub fn check(
    candidate: &Candidate,
    files: &dyn Files,
    limits: Limits,
) -> Result<Playable, Rejection> {
    let id = candidate.id;
    check_id(id)?;
    let Some(source) = candidate.definition else {
        let characters_only = candidate.attitude.is_some() || candidate.environment.is_some();
        return Err(Rejection {
            issues: vec![Issue::new(
                DEFINITION,
                None,
                if characters_only {
                    "is missing: this capture holds only its attitude and environment (a strum \
                     or a mix gives no clean notes to play)"
                } else {
                    "is missing"
                },
            )],
            // Writers put definition.json last, so this may be one at work.
            incomplete: true,
            compiled: None,
        });
    };
    let written = compile(source).map_err(|e| Rejection::one(Issue::definition(&e, DEFINITION)))?;
    let reject = |issues: Vec<Issue>, incomplete: bool, compiled: &CompiledInstrument| Rejection {
        issues,
        incomplete,
        compiled: Some(Box::new(compiled.clone())),
    };
    if written.id() != id {
        return Err(reject(
            vec![Issue::new(
                DEFINITION,
                Some("$.id".into()),
                format!(
                    "the id is '{}', but the folder is '{id}'; they must match",
                    written.id()
                ),
            )],
            false,
            &written,
        ));
    }
    if written.family() == Family::Tonewheel && written.cabinet_profile().is_some() {
        return Err(reject(
            vec![Issue::new(
                DEFINITION,
                Some("$.voice".into()),
                crate::live::TONEWHEEL_UNSUPPORTED,
            )],
            false,
            &written,
        ));
    }
    let mut effective = source.to_owned();
    let mut characters = Vec::new();
    for (file, field, text) in [
        (ATTITUDE, Field::Attitude, candidate.attitude),
        (ENVIRONMENT, Field::Environment, candidate.environment),
    ] {
        let Some(text) = text else { continue };
        let compiled = compile_character(text)
            .map_err(|e| reject(vec![Issue::definition(&e, file)], false, &written))?;
        if compiled.field != field {
            return Err(reject(
                vec![Issue::new(
                    file,
                    Some("$.field".into()),
                    format!(
                        "is a {} character; {file} holds the {}",
                        compiled.field.name(),
                        field.name()
                    ),
                )],
                false,
                &written,
            ));
        }
        effective = apply_character(&effective, text, ApplyMode::Replace)
            .map_err(|e| reject(vec![Issue::definition(&e, file)], false, &written))?;
        characters.push(field);
    }
    let compiled = compile(&effective)
        .map_err(|e| reject(vec![Issue::definition(&e, DEFINITION)], false, &written))?;
    if compiled.sample_set().is_some_and(|set| set != FILE_SET) {
        return Err(reject(
            vec![Issue::new(
                DEFINITION,
                Some("$.voice.sources[0].set".into()),
                "a library instrument plays its own files (zones); the built-in Grand piano \
                 recordings play only as the Piano and Felt",
            )],
            false,
            &compiled,
        ));
    }

    // Recordings: headers only, against the frame limit and the budget.
    let mut issues = Vec::new();
    let mut incomplete = false;
    let mut zones = Vec::new();
    let mut bytes = 0usize;
    for (index, zone) in compiled.sample_zones().unwrap_or(&[]).iter().enumerate() {
        let at = Some(format!("$.voice.sources[0].zones[{index}].file"));
        let info = files.info(&zone.file).and_then(|info| {
            wav::recording_rule(&info)
                .map(|()| info)
                .map_err(Problem::from)
        });
        let problem = match info {
            Err(problem) => Some(problem),
            Ok(info) => {
                let frames = info.frames_at(limits.rate);
                let needed = frames * usize::from(info.channels) * 4;
                if frames > MAX_FRAMES {
                    Some(Problem::new(format!(
                        "is {:.1} s long; a recording plays at most {:.0} s at {} Hz",
                        info.seconds(),
                        MAX_FRAMES as f64 / f64::from(limits.rate),
                        limits.rate
                    )))
                } else if bytes + needed > limits.instrument_bytes {
                    Some(Problem::new(format!(
                        "needs {} MiB at {} Hz, over the instrument's memory budget (zone \
                         {index}; {} MiB before it; the budget is {} MiB per instrument at {} Hz)",
                        mib(needed),
                        limits.rate,
                        mib(bytes),
                        mib(limits.instrument_bytes),
                        limits.rate
                    )))
                } else {
                    bytes += needed;
                    zones.push(info);
                    None
                }
            }
        };
        if let Some(problem) = problem {
            incomplete |= problem.incomplete;
            issues.push(Issue::new(zone.file.clone(), at, problem.message));
            if issues.len() >= 8 {
                break;
            }
        }
    }
    if !issues.is_empty() {
        return Err(reject(issues, incomplete, &compiled));
    }

    // Impulse files: read and prepared once with the chain at the rate.
    let mut impulses = Vec::new();
    if let Some(chain) = compiled.chain() {
        for path in chain.impulse_paths() {
            if !impulses.iter().any(|p| p == path) {
                impulses.push(path.to_owned());
            }
        }
        let reader = Impulses {
            files,
            problems: RefCell::new(Vec::new()),
        };
        if let Err(e) = chain.prepare(f64::from(limits.rate), &chain.default_inputs(), &reader) {
            let doc: Value = serde_json::from_str(&effective).unwrap_or(Value::Null);
            let locations: BTreeMap<String, String> = impulse_locations(&doc)
                .into_iter()
                .rev()
                .map(|(at, path)| (path, at))
                .collect();
            let problems = reader.problems.into_inner();
            let incomplete = problems.iter().any(|(_, p)| p.incomplete);
            let mut issues: Vec<Issue> = problems
                .into_iter()
                .map(|(path, p)| {
                    let at = locations.get(&path).cloned();
                    Issue::new(path, at, p.message)
                })
                .collect();
            if issues.is_empty() {
                // The chain refused the response itself (silent, too long).
                let at = (impulses.len() == 1)
                    .then(|| locations.get(&impulses[0]).cloned())
                    .flatten();
                let file = match &at {
                    Some(_) => impulses[0].clone(),
                    None => DEFINITION.to_owned(),
                };
                issues.push(Issue::new(file, at, e.to_string()));
            }
            return Err(reject(issues, incomplete, &compiled));
        }
    }
    Ok(Playable {
        id: id.to_owned(),
        source: source.to_owned(),
        effective,
        compiled,
        characters,
        zones,
        impulses,
        bytes,
    })
}

/// A standalone library character, `characters/<file>`: valid, named for
/// its id, not a shipped character's id, and needing no files (a
/// standalone character has no folder to read impulse responses from).
pub fn check_character(file: &str, text: &str) -> Result<CompiledCharacter, Issue> {
    let compiled = compile_character(text).map_err(|e| Issue::definition(&e, file))?;
    let stem = file.strip_suffix(".json").unwrap_or(file);
    if compiled.id != stem {
        return Err(Issue::new(
            file,
            Some("$.id".into()),
            format!(
                "the id is '{}', but the file is '{file}'; name it {}.json",
                compiled.id, compiled.id
            ),
        ));
    }
    if crate::is_signature_id(&compiled.id) {
        return Err(Issue::new(
            file,
            Some("$.id".into()),
            format!(
                "'{}' is a NOTE signature instrument's character; the shipped one is used, so \
                 give this one another id",
                compiled.id
            ),
        ));
    }
    if crate::chain::character(&compiled.id).is_some() {
        return Err(Issue::new(
            file,
            Some("$.id".into()),
            format!(
                "'{}' is a shipped character's id; the shipped one is used, so give this one \
                 another id",
                compiled.id
            ),
        ));
    }
    let paths = compiled.chain().impulse_paths();
    if let Some(first) = paths.first() {
        let doc: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let at = impulse_locations(&doc)
            .into_iter()
            .find(|(_, p)| p == first)
            .map(|(at, _)| at);
        return Err(Issue::new(
            file,
            at,
            format!(
                "names the impulse file '{first}'; a standalone character has no folder to read \
                 it from (give the response inline as samples, or use the character as an \
                 instrument folder's {}.json beside the file)",
                compiled.field.name()
            ),
        ));
    }
    Ok(compiled)
}
