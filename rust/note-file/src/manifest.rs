//! `manifest.json`: what a NOTE file holds, written second (after
//! `mimetype`) so a reader learns everything before it reads the rest.
//!
//! ```json
//! {
//!   "format": "note.file/1",
//!   "kind": "song",
//!   "document": "song.json",
//!   "documentFormat": "note.song/7",
//!   "app": {"name": "NOTE", "version": "1.4.0"},
//!   "title": "Night bus",
//!   "assets": [
//!     {"path": "audio/<sha256>.wav", "role": "take", "id": "take-3", "sha256": "…", "bytes": 1234}
//!   ]
//! }
//! ```
//!
//! Two versions: the container's (`note.file/1`) and the document's own
//! (`note.song/<version>`, the stored song's `version`). A reader refuses
//! a newer one of either with "made by a newer NOTE" ([`Error::Newer`]).
//!
//! Every entry other than `mimetype`, the manifest and the document is an
//! asset, listed with its role, its SHA-256 and its length:
//!
//! | role | path | id |
//! |---|---|---|
//! | `take` | `audio/<sha256>.wav` | the take's id in the song |
//! | `take-notes` | `audio/<sha256 of the take>.json` (its sidecar) | the take's id |
//!
//! Two takes with the very same bytes (two silent takes, say) are stored
//! twice, the second as `audio/<sha256>-2.wav`, so every take id has its
//! own asset.
//! | `sample` | `samples/<sha256>.wav` | none: the hash is its id |
//! | `instrument` | `instruments/<id>/<file>` (each file of the folder) | the instrument's id |
//! | `character` | `characters/<id>.json` | the character's id |
use crate::error::{Error, Result};
use crate::limits::{self, MAX_ENTRIES};
use note_core::drum_machine::valid_sample_hash;
use note_core::loop_format::{valid_audio_id, valid_character_id, LATEST_VERSION};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The container format this build writes and reads.
pub const FORMAT: &str = "note.file";
pub const FORMAT_VERSION: u64 = 1;
const MANIFEST: &str = "manifest.json";
/// Longest title kept.
const MAX_TITLE: usize = 200;

/// What a file holds: a song, one library instrument (its folder), or one
/// of the person's drum kits (its sound and samples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Song,
    Instrument,
    Kit,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Song => "song",
            Self::Instrument => "instrument",
            Self::Kit => "kit",
        }
    }
    /// The file name extension (`.notesong`).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Song => "notesong",
            Self::Instrument => "noteinstrument",
            Self::Kit => "notekit",
        }
    }
    /// The `mimetype` entry's content.
    pub fn mimetype(self) -> &'static str {
        match self {
            Self::Song => "application/vnd.note.song",
            Self::Instrument => "application/vnd.note.instrument",
            Self::Kit => "application/vnd.note.kit",
        }
    }
    /// The document's entry name.
    pub fn document(self) -> &'static str {
        match self {
            Self::Song => "song.json",
            Self::Instrument => "instrument.json",
            Self::Kit => "kit.json",
        }
    }
    fn document_format(self) -> &'static str {
        match self {
            Self::Song => "note.song",
            Self::Instrument => "note.instrument-file",
            Self::Kit => "note.kit-file",
        }
    }
    fn newest_document(self) -> u64 {
        match self {
            Self::Song => u64::from(LATEST_VERSION),
            Self::Instrument => crate::kinds::instrument::VERSION,
            Self::Kit => crate::kinds::kit::VERSION,
        }
    }
    fn read(name: &str) -> Option<Self> {
        match name {
            "song" => Some(Self::Song),
            "instrument" => Some(Self::Instrument),
            "kit" => Some(Self::Kit),
            _ => None,
        }
    }
}

/// What an asset is to the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Take,
    TakeNotes,
    Sample,
    Instrument,
    Character,
}
impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Take => "take",
            Self::TakeNotes => "take-notes",
            Self::Sample => "sample",
            Self::Instrument => "instrument",
            Self::Character => "character",
        }
    }
    fn read(name: &str) -> Option<Self> {
        [
            Self::Take,
            Self::TakeNotes,
            Self::Sample,
            Self::Instrument,
            Self::Character,
        ]
        .into_iter()
        .find(|r| r.name() == name)
    }
}

/// One asset entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub path: String,
    pub role: Role,
    pub id: Option<String>,
    pub sha256: String,
    pub bytes: u64,
}
impl Asset {
    /// For an instrument file, its path inside the instrument's folder.
    pub fn instrument_file(&self) -> Option<&str> {
        let id = self.id.as_deref()?;
        self.path
            .strip_prefix("instruments/")?
            .strip_prefix(id)?
            .strip_prefix('/')
    }
}

/// The app that wrote a file (shown, never relied on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub kind: Kind,
    /// The document's own version (a song's `version`).
    pub document_version: u64,
    pub app: App,
    pub title: String,
    /// Sorted by path.
    pub assets: Vec<Asset>,
}

fn refused(reason: impl Into<String>) -> Error {
    Error::refused(MANIFEST, reason)
}
/// `<name>/<n>`'s version number.
fn version_of(text: &str, name: &str) -> Option<u64> {
    text.strip_prefix(name)?.strip_prefix('/')?.parse().ok()
}
/// A title as shown: control characters and runs of spaces gone, trimmed.
pub fn clean_title(title: &str) -> String {
    let words: Vec<&str> = title
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ").chars().take(MAX_TITLE).collect()
}

impl Manifest {
    pub fn to_json(&self) -> Vec<u8> {
        let assets: Vec<Value> = self
            .assets
            .iter()
            .map(|a| {
                let mut v = json!({"path": a.path, "role": a.role.name()});
                if let Some(id) = &a.id {
                    v["id"] = json!(id);
                }
                v["sha256"] = json!(a.sha256);
                v["bytes"] = json!(a.bytes);
                v
            })
            .collect();
        let value = json!({
            "format": format!("{FORMAT}/{FORMAT_VERSION}"),
            "kind": self.kind.name(),
            "document": self.kind.document(),
            "documentFormat": format!("{}/{}", self.kind.document_format(), self.document_version),
            "app": {"name": self.app.name, "version": self.app.version},
            "title": self.title,
            "assets": assets,
        });
        let mut bytes = serde_json::to_vec_pretty(&value).unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }

    /// Read and check a manifest: its versions, its kind and every asset's
    /// path, role, id and hash.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|e| refused(format!("is not valid JSON ({e})")))?;
        let format = value["format"].as_str().unwrap_or_default();
        let version =
            version_of(format, FORMAT).ok_or_else(|| refused("is not a NOTE file manifest"))?;
        if version > FORMAT_VERSION {
            return Err(Error::Newer {
                what: "file".into(),
            });
        }
        let kind_name = value["kind"].as_str().unwrap_or_default();
        let kind = Kind::read(kind_name).ok_or_else(|| {
            refused(format!(
                "names a kind of file this NOTE cannot open ('{kind_name}')"
            ))
        })?;
        if value["document"].as_str() != Some(kind.document()) {
            return Err(refused(format!(
                "must name {} as its document",
                kind.document()
            )));
        }
        let document_version = value["documentFormat"]
            .as_str()
            .and_then(|f| version_of(f, kind.document_format()))
            .filter(|v| *v >= 1)
            .ok_or_else(|| refused("does not say its document's format"))?;
        if document_version > kind.newest_document() {
            return Err(Error::Newer {
                what: kind.name().into(),
            });
        }
        let text = |v: &Value, limit: usize| {
            clean_title(v.as_str().unwrap_or_default())
                .chars()
                .take(limit)
                .collect::<String>()
        };
        let app = App {
            name: text(&value["app"]["name"], 64),
            version: text(&value["app"]["version"], 64),
        };
        let list = value["assets"]
            .as_array()
            .ok_or_else(|| refused("has no asset list"))?;
        if list.len() > MAX_ENTRIES {
            return Err(refused("lists too many assets"));
        }
        let mut assets = list.iter().map(read_asset).collect::<Result<Vec<_>>>()?;
        assets.sort_by(|a, b| a.path.cmp(&b.path));
        check_assets(&assets)?;
        Ok(Self {
            kind,
            document_version,
            app,
            title: text(&value["title"], MAX_TITLE),
            assets,
        })
    }
}

fn read_asset(value: &Value) -> Result<Asset> {
    let path = value["path"].as_str().unwrap_or_default().to_owned();
    let bad = |reason: &str| refused(format!("lists '{path}', which {reason}"));
    if limits::cap(&path).is_none() {
        return Err(bad("is not a name a NOTE file holds"));
    }
    let role = value["role"]
        .as_str()
        .and_then(Role::read)
        .ok_or_else(|| bad("has no known role"))?;
    let sha256 = value["sha256"]
        .as_str()
        .filter(|s| valid_sample_hash(s))
        .ok_or_else(|| bad("has no SHA-256"))?
        .to_owned();
    let bytes = value["bytes"]
        .as_u64()
        .ok_or_else(|| bad("has no length"))?;
    let id = value["id"].as_str().map(str::to_owned);
    let asset = Asset {
        path: path.clone(),
        role,
        id,
        sha256,
        bytes,
    };
    let shaped = match (role, asset.id.as_deref()) {
        (Role::Take, Some(id)) => valid_audio_id(id) && take_stem(&asset).is_some(),
        (Role::TakeNotes, Some(id)) => {
            valid_audio_id(id) && asset.path.starts_with("audio/") && asset.path.ends_with(".json")
        }
        (Role::Sample, None) => asset.path == format!("samples/{}.wav", asset.sha256),
        (Role::Instrument, Some(id)) => {
            note_instrument::set::valid_id(id)
                && asset.instrument_file().is_some_and(|file| {
                    note_instrument::library::plain_path(file)
                        && (file.ends_with(".json") || limits::is_wav(file))
                })
        }
        (Role::Character, Some(id)) => {
            valid_character_id(id) && asset.path == format!("characters/{id}.json")
        }
        _ => false,
    };
    if !shaped {
        return Err(bad(&format!("does not fit its role ({})", role.name())));
    }
    Ok(asset)
}

/// A take's file name without `.wav`: its hash, then `-<n>` for a second
/// take with the same bytes.
fn take_stem(asset: &Asset) -> Option<&str> {
    let stem = asset.path.strip_prefix("audio/")?.strip_suffix(".wav")?;
    let rest = stem.strip_prefix(asset.sha256.as_str())?;
    let copy = |n: &str| !n.is_empty() && n.len() <= 4 && n.bytes().all(|b| b.is_ascii_digit());
    (rest.is_empty() || rest.strip_prefix('-').is_some_and(copy)).then_some(stem)
}

/// Across assets: no path twice, one take per id, and every take's notes
/// sit beside that take (`audio/<the take's file name>.json`).
fn check_assets(assets: &[Asset]) -> Result<()> {
    let mut paths = BTreeSet::new();
    let mut takes: BTreeMap<&str, &str> = BTreeMap::new();
    for asset in assets {
        if !paths.insert(asset.path.to_ascii_lowercase()) {
            return Err(refused(format!("lists '{}' twice", asset.path)));
        }
        if asset.role == Role::Take {
            let id = asset.id.as_deref().unwrap_or_default();
            if takes
                .insert(id, take_stem(asset).unwrap_or_default())
                .is_some()
            {
                return Err(refused(format!("lists take '{id}' twice")));
            }
        }
    }
    for notes in assets.iter().filter(|a| a.role == Role::TakeNotes) {
        let id = notes.id.as_deref().unwrap_or_default();
        let beside = takes
            .get(id)
            .is_some_and(|stem| notes.path == format!("audio/{stem}.json"));
        if !beside {
            return Err(refused(format!(
                "lists '{}' for a take it does not hold",
                notes.path
            )));
        }
    }
    Ok(())
}
