//! Opening a song file ([`inspect`]): the container's rules, then the
//! manifest's, then the document's, then that the manifest and the
//! entries agree one for one and that the document uses every asset. The
//! small JSON assets (characters, instrument documents, take notes) are
//! read and their SHA-256 checked here; the large ones (takes, samples,
//! recordings) are checked as an import copies them, or all at once by
//! [`SongFile::verify`].
use crate::container::Archive;
use crate::error::{Error, Result};
use crate::kinds::song;
use crate::manifest::{Kind, Manifest, Role};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek};

/// An open, checked song file.
pub struct SongFile<R> {
    pub(crate) archive: Archive<R>,
    pub manifest: Manifest,
    /// The song as it was saved.
    pub document: Value,
    /// The JSON assets' bytes, by path.
    pub(crate) json: BTreeMap<String, Vec<u8>>,
    /// A kit file's kit (its document), else `None`.
    pub(crate) kit: Option<crate::kinds::kit::Kit>,
}

/// Open the song file `source`, checking everything but the large assets'
/// bytes (see the module notes).
pub fn inspect<R: Read + Seek>(source: R) -> Result<SongFile<R>> {
    open_kind(source, Kind::Song)
}

/// Open the instrument file `source` ([`crate::kinds::instrument`]),
/// checked as a song file is. Its `document` is the song that plays only
/// its instrument, so it imports through [`crate::plan_import`] and
/// [`crate::apply_import`]; [`instrument_id`] reads the imported id.
pub fn inspect_instrument<R: Read + Seek>(source: R) -> Result<SongFile<R>> {
    open_kind(source, Kind::Instrument)
}
/// Open the drum kit file `source` ([`crate::kinds::kit`]), checked as a
/// song file is. Its `document` is the song whose pads play only the kit's
/// samples, so they import through [`crate::plan_import`] and
/// [`crate::apply_import`] (reused when the data folder holds them); the
/// kit itself is [`kit_of`], the caller's to add.
pub fn inspect_kit<R: Read + Seek>(source: R) -> Result<SongFile<R>> {
    open_kind(source, Kind::Kit)
}
/// The kit a kit file carries (`None` for a song or instrument file).
pub fn kit_of<R>(file: &SongFile<R>) -> Option<&crate::kinds::kit::Kit> {
    file.kit.as_ref()
}
/// The instrument an imported instrument file installed (its id, renamed
/// when its own was taken): the carrier song's one instrument.
pub fn instrument_id(document: &Value) -> Option<String> {
    document["instruments"][0].as_str().map(str::to_owned)
}

fn open_kind<R: Read + Seek>(source: R, kind: Kind) -> Result<SongFile<R>> {
    let mut archive = Archive::open(source)?;
    let (mimetype, _) = archive.read("mimetype")?;
    if mimetype != kind.mimetype().as_bytes() {
        return Err(Error::refused(
            "mimetype",
            format!(
                "does not say this is {} ({})",
                match kind {
                    Kind::Song => "a song",
                    Kind::Instrument => "an instrument",
                    Kind::Kit => "a drum kit",
                },
                kind.mimetype()
            ),
        ));
    }
    let (manifest, _) = archive.read("manifest.json")?;
    let manifest = Manifest::read(&manifest)?;
    if manifest.kind != kind {
        return Err(Error::refused(
            "manifest.json",
            format!("names another kind of file ({})", manifest.kind.name()),
        ));
    }
    let (document, _) = archive.read(kind.document())?;
    let mut kit = None;
    let document = match kind {
        Kind::Song => {
            let document = song::read(&document)?;
            if document["version"].as_u64() != Some(manifest.document_version) {
                return Err(Error::refused(
                    kind.document(),
                    "is not the version its manifest names",
                ));
            }
            document
        }
        Kind::Instrument => {
            let id = crate::kinds::instrument::read(&document)?;
            let own = |a: &crate::manifest::Asset| {
                a.role == Role::Instrument && a.id.as_deref() == Some(id.as_str())
            };
            if !manifest.assets.iter().all(own) {
                return Err(Error::refused(
                    "manifest.json",
                    "lists something other than its instrument's files",
                ));
            }
            let definition = format!("instruments/{id}/definition.json");
            if !manifest.assets.iter().any(|a| a.path == definition) {
                return Err(Error::refused(
                    definition,
                    "is missing (an instrument needs its definition)",
                ));
            }
            crate::kinds::instrument::carrier(&id)
        }
        Kind::Kit => {
            let read = crate::kinds::kit::read(&document)?;
            if !manifest.assets.iter().all(|a| a.role == Role::Sample) {
                return Err(Error::refused(
                    "manifest.json",
                    "lists something other than the kit's samples",
                ));
            }
            let carrier = crate::kinds::kit::carrier(&read.sound);
            kit = Some(read);
            carrier
        }
    };
    // The manifest and the entries, one for one.
    let listed: BTreeMap<&str, u64> = manifest
        .assets
        .iter()
        .map(|a| (a.path.as_str(), a.bytes))
        .collect();
    let fixed = ["mimetype", "manifest.json", kind.document()];
    for entry in archive.entries() {
        if fixed.contains(&entry.name.as_str()) {
            continue;
        }
        match listed.get(entry.name.as_str()) {
            None => return Err(Error::refused(&entry.name, "is not listed in the manifest")),
            Some(&bytes) if bytes != entry.bytes => {
                return Err(Error::refused(
                    &entry.name,
                    "is not the length the manifest gives",
                ))
            }
            Some(_) => {}
        }
    }
    for asset in &manifest.assets {
        if archive.entry(&asset.path).is_none() {
            return Err(Error::refused(
                &asset.path,
                "is listed in the manifest but missing",
            ));
        }
    }
    let json_bytes: u64 = manifest
        .assets
        .iter()
        .filter(|a| a.path.ends_with(".json"))
        .map(|a| a.bytes)
        .sum();
    if json_bytes > crate::limits::MAX_JSON_TOTAL {
        return Err(Error::refused(
            "archive",
            "holds more JSON documents than NOTE reads",
        ));
    }
    let mut json = BTreeMap::new();
    for asset in manifest.assets.iter().filter(|a| a.path.ends_with(".json")) {
        let (bytes, sha) = archive.read(&asset.path)?;
        if sha != asset.sha256 {
            return Err(Error::refused(
                &asset.path,
                "is damaged (its SHA-256 does not match)",
            ));
        }
        json.insert(asset.path.clone(), bytes);
    }
    check_used(&manifest, &document, &json)?;
    Ok(SongFile {
        archive,
        manifest,
        document,
        json,
        kit,
    })
}

/// Every asset is one the song uses: a file cannot bring anything else.
fn check_used(
    manifest: &Manifest,
    document: &Value,
    json: &BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    let refs = song::references(document);
    // The originals of the song's stretched takes come with them.
    let originals: BTreeSet<String> = manifest
        .assets
        .iter()
        .filter(|a| a.role == Role::TakeNotes)
        .filter(|a| a.id.as_ref().is_some_and(|id| refs.takes.contains(id)))
        .filter_map(|a| song::source_take(json.get(&a.path)?))
        .collect();
    for asset in &manifest.assets {
        let id = asset.id.clone().unwrap_or_default();
        let used = match asset.role {
            Role::Take | Role::TakeNotes => refs.takes.contains(&id) || originals.contains(&id),
            Role::Sample => refs.samples.contains(&asset.sha256),
            Role::Instrument => refs.instruments.contains(&id),
            Role::Character => refs.characters.contains(&id),
        };
        if !used {
            return Err(Error::refused(&asset.path, "is not used by the song"));
        }
    }
    let instruments: BTreeSet<&str> = manifest
        .assets
        .iter()
        .filter(|a| a.role == Role::Instrument)
        .filter_map(|a| a.id.as_deref())
        .collect();
    for id in instruments {
        let definition = format!("instruments/{id}/definition.json");
        if !manifest.assets.iter().any(|a| a.path == definition) {
            return Err(Error::refused(
                definition,
                "is missing (an instrument needs its definition)",
            ));
        }
    }
    Ok(())
}

impl<R: Read + Seek> SongFile<R> {
    /// Read every asset whole, checking its CRC and SHA-256: whether the
    /// file is intact. The number of assets checked.
    pub fn verify(&mut self) -> Result<usize> {
        for asset in &self.manifest.assets {
            let sha = self.archive.copy(&asset.path, &mut std::io::sink())?;
            if sha != asset.sha256 {
                return Err(Error::refused(
                    &asset.path,
                    "is damaged (its SHA-256 does not match)",
                ));
            }
        }
        Ok(self.manifest.assets.len())
    }
    /// Copy asset `path` to `out`, checking its CRC and SHA-256.
    pub fn copy(&mut self, path: &str, out: &mut dyn std::io::Write) -> Result<()> {
        let expected = self
            .manifest
            .assets
            .iter()
            .find(|a| a.path == path)
            .map(|a| a.sha256.clone());
        let sha = self.archive.copy(path, out)?;
        match expected {
            Some(expected) if expected != sha => Err(Error::refused(
                path,
                "is damaged (its SHA-256 does not match)",
            )),
            _ => Ok(()),
        }
    }
    /// Every entry's name and length, in the order they are stored.
    pub fn entries(&self) -> Vec<(String, u64)> {
        self.archive
            .entries()
            .iter()
            .map(|e| (e.name.clone(), e.bytes))
            .collect()
    }
}
