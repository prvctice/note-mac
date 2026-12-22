//! Library instruments in the native host (desktop): a loaded instrument
//! folder ([`crate::library::Prepared`]) is installed through the step 7
//! live swap, with its file zones published to the renderer's sample bank
//! first, in the same ordered command queue, so they are resident before
//! the plan can bind.
//!
//! - **Recordings.** Each zone is a `PreparedSample` under `Key::zone(i)`,
//!   owned by its token (zones are never cached, so every instrument and
//!   every version holds its own). A replacement keeps the recordings of
//!   zones whose index and file are unchanged (same bytes), so editing a
//!   definition does not copy its samples again.
//! - **Swap.** The new version's notes start once its plan is bound; the
//!   old version's sounding notes finish on their own bus with their own
//!   recordings. When the new version binds, recordings only older
//!   versions used are retired: the bank hands each back once no voice
//!   reads it, and it is dropped here, never on the audio thread.
//! - **Refusal.** If the renderer refuses a replacement (or rejected one of
//!   its recordings), the previous good version is installed again with
//!   its own recordings, so it keeps playing, and the refusal is reported
//!   ([`Host::library_refusal`]).
//! - **Removal.** The plan is removed first (sounding notes finish), then
//!   every recording is retired.
use super::*;
use crate::library::{FileIdentity, Prepared, PreparedImpulses};
use crate::render::PlanStatus;
use note_dsp::chain::ImpulseData;
use note_dsp::piano::{Bindings, Key, PreparedSample, SampleToken};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

type Impulses = Arc<BTreeMap<String, Arc<ImpulseData>>>;

/// Zone `i`'s recording in the renderer: its file, token and memory.
#[derive(Clone, Debug)]
struct Zone {
    identity: FileIdentity,
    token: SampleToken,
    bytes: usize,
}
/// One installed version of a library instrument.
#[derive(Debug)]
struct Version {
    generation: u64,
    source: String,
    rate: u32,
    zones: Vec<Zone>,
    impulses: Impulses,
    bound: bool,
}
impl Version {
    fn bytes(&self) -> usize {
        self.zones.iter().map(|z| z.bytes).sum()
    }
}
#[derive(Debug, Default)]
struct Entry {
    folder: PathBuf,
    /// Oldest first; the last is the set's current version. Older versions
    /// stay until the current one is bound (or refused, to restore them).
    versions: Vec<Version>,
}

/// What became of a library instrument's latest put.
#[derive(Clone, Debug, PartialEq)]
pub enum LibraryOutcome {
    /// Playable: this generation is bound.
    Ready { generation: u64, bus: usize },
    /// Published, not bound yet.
    Waiting { generation: u64 },
    /// The renderer refused `generation`. `restored`: the previous version
    /// was installed again and plays (as generation `playing`).
    Refused {
        generation: u64,
        error: String,
        restored: Option<u64>,
    },
    /// Known, checked and parked: nothing uses it, so it holds no
    /// recordings and no plan; it loads once something does.
    Parked { generation: u64 },
    /// Not installed.
    Absent,
}

#[derive(Default)]
pub(super) struct LibraryHost {
    entries: BTreeMap<String, Entry>,
    /// Retirements waiting for room in the command queue.
    retire: Vec<SampleToken>,
    /// Recordings the renderer rejected at installation (none should be).
    rejected: Vec<SampleToken>,
    /// Library recordings published and not yet handed back.
    live: usize,
    /// Handed back and dropped here (for the cleanup report).
    returned: u64,
    /// The latest refusal per id: generation, error, restored generation.
    refusals: BTreeMap<String, (u64, String, Option<u64>)>,
    /// Library instruments known and checked but not loaded (nothing uses
    /// them): their folder and definition; no recording is held. They load
    /// once something uses them (residency.rs).
    parked: BTreeMap<String, Parked>,
    /// Parked instruments whose files must be read before they load: the
    /// library reads them again ([`Host::library_reload_requests`]).
    reloads: BTreeSet<String>,
    /// The library's instrument folders (`<library>/instruments`), once a
    /// library is attached: a library instrument whose folder is not there
    /// is gone, and nothing plays it ([`Host::fall_back_missing`]).
    folder: Option<PathBuf>,
    /// Library instruments found gone and replaced by the Piano since the
    /// library last asked ([`Host::take_fallen`]), for its notice.
    fallen: Vec<String>,
}
/// A parked library instrument.
#[derive(Clone, Debug)]
pub(super) struct Parked {
    pub folder: PathBuf,
    pub source: String,
    pub generation: u64,
    /// Its definition plays recordings or impulse files from its folder:
    /// loading it reads them first.
    pub needs_files: bool,
}
impl LibraryHost {
    fn tokens(&self) -> impl Iterator<Item = SampleToken> + '_ {
        self.entries
            .values()
            .flat_map(|e| e.versions.iter())
            .flat_map(|v| v.zones.iter().map(|z| z.token))
    }
    fn used(&self, token: SampleToken) -> bool {
        self.tokens().any(|t| t == token)
    }
}

/// Why a put did not happen. `Busy` is temporary (retry later).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PutError {
    Busy(String),
    Refused(String),
}
impl std::fmt::Display for PutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy(m) | Self::Refused(m) => f.write_str(m),
        }
    }
}

impl Host {
    /// Install or replace a library instrument from its loaded folder.
    /// Returns the new generation; notes use it once it is bound
    /// ([`Self::library_outcome`]). Nothing changes on an error.
    pub fn put_library(&mut self, prepared: Prepared) -> std::result::Result<u64, PutError> {
        if self.stopped() {
            return Err(PutError::Busy("The native music session is closed.".into()));
        }
        if prepared.rate != self.rate {
            return Err(PutError::Busy(format!(
                "The recordings were prepared at {} Hz; the engine runs at {} Hz.",
                prepared.rate, self.rate
            )));
        }
        if prepared.parked {
            return self.park_library_definition(prepared);
        }
        let Prepared {
            id,
            folder,
            source,
            zones,
            impulses,
            ..
        } = prepared;
        self.library.reloads.remove(&id);
        let current = self
            .library
            .entries
            .get(&id)
            .and_then(|e| e.versions.last())
            .filter(|v| v.rate == self.rate);
        // A zone keeps its recording when its index and file are unchanged.
        let plan: Vec<ZoneSource> = zones
            .into_iter()
            .enumerate()
            .map(|(i, zone)| {
                match current
                    .and_then(|v| v.zones.get(i))
                    .filter(|z| z.identity == zone.identity)
                {
                    Some(kept) => ZoneSource::Kept(kept.clone()),
                    None => ZoneSource::Fresh(zone),
                }
            })
            .collect();
        self.install_version(&id, folder, source, Arc::new(impulses), plan)
    }

    /// Stage, publish recordings and plan, commit: one version.
    fn install_version(
        &mut self,
        id: &str,
        folder: PathBuf,
        source: String,
        impulses: Impulses,
        zones: Vec<ZoneSource>,
    ) -> std::result::Result<u64, PutError> {
        let set = self.custom.set.clone();
        let mut set = set.lock();
        let staged = set
            .stage(id, &source)
            .map_err(|e| PutError::Refused(e.to_string()))?;
        let count = staged
            .custom()
            .compiled()
            .sample_zones()
            .map_or(0, <[_]>::len);
        if count != zones.len() {
            return Err(PutError::Refused(format!(
                "the definition lists {count} zones but {} recordings were loaded",
                zones.len()
            )));
        }
        let fresh = zones
            .iter()
            .filter(|z| matches!(z, ZoneSource::Fresh(_)))
            .count();
        // Room for every packet first, so a publication never stops half way.
        self.port.collect_retired_plans();
        if self.port.commands.available() < fresh + 2 {
            return Err(PutError::Busy(
                "The control queue is busy; the instrument installs in a moment.".into(),
            ));
        }
        let mut reserved = Vec::with_capacity(fresh);
        for _ in 0..fresh {
            match self.port.commands.reserve_piano_sample() {
                Some(token) => reserved.push(token),
                None => {
                    for token in reserved {
                        self.port.commands.release_piano_reservation(token);
                    }
                    return Err(PutError::Refused(format!(
                        "the engine holds {} recordings at once (library and Grand piano \
                         together) and has no room for {fresh} more; remove an instrument or \
                         use fewer zones",
                        note_dsp::piano::RESOURCE_SLOTS
                    )));
                }
            }
        }
        let rate = f64::from(self.rate);
        let prepared = crate::render::host_entropy(staged.custom().compiled().noise_frames(rate))
            .and_then(|noise| {
                staged
                    .plan_with(rate, &noise, &PreparedImpulses(&impulses))
                    .map_err(|e| e.to_string())
            });
        let plan = match prepared {
            Ok(plan) => plan,
            Err(e) => {
                for token in reserved {
                    self.port.commands.release_piano_reservation(token);
                }
                return Err(PutError::Refused(e));
            }
        };
        // Recordings first: queued ahead of the plan, resident before it binds.
        let mut placed: Vec<Zone> = Vec::with_capacity(count);
        let mut reserved = reserved.into_iter();
        let mut failed = false;
        for (i, zone) in zones.into_iter().enumerate() {
            match zone {
                ZoneSource::Kept(kept) => placed.push(kept),
                ZoneSource::Fresh(prepared) => {
                    let token = reserved.next().expect("one reservation per fresh zone");
                    let bytes = prepared.bytes();
                    let identity = prepared.identity;
                    let sample = PreparedSample {
                        token,
                        key: Key::zone(i as u8),
                        pcm: prepared.pcm,
                    };
                    if self.port.commands.publish_piano_sample(sample).is_err() {
                        // Unreachable after the room check.
                        self.port.commands.release_piano_reservation(token);
                        failed = true;
                        break;
                    }
                    self.sent += 1;
                    self.library.live += 1;
                    placed.push(Zone {
                        identity,
                        token,
                        bytes,
                    });
                }
            }
        }
        for token in reserved {
            self.port.commands.release_piano_reservation(token);
        }
        if failed || self.port.commands.install_plan(plan).is_err() {
            // Published recordings no version uses go back.
            for zone in &placed {
                self.queue_retirement(zone.token);
            }
            self.flush_library_retirements();
            return Err(PutError::Busy(
                "The control queue filled; the instrument installs in a moment.".into(),
            ));
        }
        let slot = staged.custom().slot().expect("a staged load holds a slot");
        let put = match set.commit(staged) {
            Ok(put) => put,
            Err(e) => {
                // Unreachable under the set's lock; leave nothing new behind.
                if set.custom(id).is_none() {
                    let _ = self.port.commands.remove_plan(slot);
                }
                drop(set);
                for zone in &placed {
                    self.queue_retirement(zone.token);
                }
                self.flush_library_retirements();
                return Err(PutError::Refused(e.to_string()));
            }
        };
        drop(set);
        self.custom.slots[slot].refused = None;
        self.library.parked.remove(id);
        let bytes: usize = placed.iter().map(|z| z.bytes).sum();
        let entry = self.library.entries.entry(id.to_owned()).or_default();
        entry.folder = folder;
        entry.versions.push(Version {
            generation: put.generation,
            source,
            rate: self.rate,
            zones: placed,
            impulses,
            bound: false,
        });
        self.command(json!({"intent":{"kind":"install-library","id":id,"slot":put.slot,"generation":put.generation,"zones":count,"fresh":fresh,"bytes":bytes},"status":"Sent"}));
        Ok(put.generation)
    }
    /// The impulse files the current version of library instrument `id`
    /// loaded with (for another instance of its chain: a track's copy).
    pub(super) fn definition_impulses(&self, id: &str) -> Option<Impulses> {
        self.library
            .entries
            .get(id)?
            .versions
            .last()
            .map(|v| v.impulses.clone())
            .filter(|i| !i.is_empty())
    }
    /// Retire `token` once no version of any library instrument uses it.
    fn queue_retirement(&mut self, token: SampleToken) {
        if !self.library.used(token) && !self.library.retire.contains(&token) {
            self.library.retire.push(token);
        }
    }
    fn retire_version(&mut self, version: Version) {
        for zone in version.zones {
            self.queue_retirement(zone.token);
        }
    }

    /// Remove library instrument `id`: its plan first (sounding notes
    /// finish on their recordings), then every recording is retired.
    pub fn remove_library(&mut self, id: &str) -> Result<()> {
        if !self.library.entries.contains_key(id) {
            if self.library.parked.remove(id).is_some() {
                self.library.reloads.remove(id);
                self.library.refusals.remove(id);
                let _ = self.custom.set.lock().remove(id);
                return Ok(());
            }
            return Err(format!("No library instrument has the id '{id}'."));
        }
        if self.instruments().read(|set| set.custom(id).is_some()) {
            self.remove_instrument(id)?;
        }
        if let Some(entry) = self.library.entries.remove(id) {
            for version in entry.versions {
                self.retire_version(version);
            }
        }
        self.library.refusals.remove(id);
        self.flush_library_retirements();
        Ok(())
    }
    /// Library instrument `id` is being deleted (the Sound panel's
    /// Delete…), or its folder is gone: every track of the open song that
    /// plays it, and the player's selection, move to the stock Piano now,
    /// so nothing is left on an instrument about to go. The tracks keep
    /// their notes (only the song's instrument list changes; no undo step).
    /// Its removal itself follows when its folder is gone
    /// ([`crate::library::Library::pump`] → [`Self::remove_library`]):
    /// sounding notes finish, its recordings are retired, the audio never
    /// stops. Answers the tracks of the song (those in use) that moved;
    /// places the song does not use move too, unsaid.
    pub fn leave_instrument(&mut self, id: &str) -> Result<Vec<usize>> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        let gone = Choice::Custom(id.to_owned());
        let piano = self.piano_choice();
        let mut moved = Vec::new();
        let in_use = self.tracks_in_use();
        // The tracks whose song names it (a track that names none plays the
        // selection, which moves below).
        for track in self.tracks_naming(id) {
            self.set_track_instrument(track, piano.clone())?;
            if track < in_use {
                moved.push(track);
            }
        }
        if self.selected_choice() == gone {
            self.select_instrument(piano)?;
        }
        Ok(moved)
    }
    /// The stock Piano (the built-in fallback before the suite installs).
    fn piano_choice(&self) -> Choice {
        let piano_id = crate::library::MISSING_INSTRUMENT_FALLBACK;
        if self.custom.set.has(piano_id) {
            Choice::Custom(piano_id.to_owned())
        } else {
            Choice::Builtin(super::FALLBACK)
        }
    }
    /// The track places (every one, used or not) whose instrument is `id`.
    fn tracks_naming(&self, id: &str) -> Vec<usize> {
        self.looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .map(|view| {
                view.instrument_ids
                    .iter()
                    .enumerate()
                    .filter(|(_, named)| named.as_deref() == Some(id))
                    .map(|(track, _)| track)
                    .collect()
            })
            .unwrap_or_default()
    }
    /// How many tracks the open song uses.
    pub(super) fn tracks_in_use(&self) -> usize {
        self.looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .map_or(0, |view| {
                view.state
                    .tracks_in_use
                    .unwrap_or(view.instrument_ids.len())
                    .min(view.instrument_ids.len())
            })
    }
    /// The tracks of the open song (those in use) that play `id`: what
    /// deleting it would move to the Piano.
    pub fn tracks_playing(&self, id: &str) -> Vec<usize> {
        let in_use = self.tracks_in_use();
        self.tracks_naming(id).into_iter().filter(|t| *t < in_use).collect()
    }
    /// Where the library's instrument folders are (`None`: no library;
    /// nothing is ever taken for gone).
    pub fn set_library_folder(&mut self, folder: Option<PathBuf>) {
        self.library.folder = folder;
    }
    pub fn library_folder(&self) -> Option<&std::path::Path> {
        self.library.folder.as_deref()
    }
    /// Whether instrument `id` is a library instrument that is gone: a
    /// custom id that ships with no build of NOTE (not the stock suite, a
    /// signature instrument or an old id that opens on the suite), that
    /// was not installed here by a tool (`put_instrument`), and whose
    /// folder is not in the library (a library folder that is not there at
    /// all, a drive not mounted, takes nothing for gone). The rule a song
    /// file's open follows
    /// too ([`crate::library::fallback_missing`]).
    pub fn library_instrument_gone(&self, id: &str) -> bool {
        let Some(folder) = self.library.folder.as_ref() else {
            return false;
        };
        let Some(Choice::Custom(id)) = Choice::from_id(id) else {
            return false;
        };
        if crate::library::shipped(&id) || (self.custom.set.has(&id) && !self.is_library(&id)) {
            return false;
        }
        crate::library::folder_gone(folder, &id)
    }
    /// Keep the open song and the selection off library instruments that
    /// are gone (deleted, or their folder removed in Finder; an undo or a
    /// redo that brings one back; a song restored at launch): each track
    /// that names one, and the selection, plays the stock Piano at once,
    /// notes kept ([`Self::leave_instrument`]). Answers the ids replaced;
    /// they also wait for the library's notice ([`Self::take_fallen`]).
    pub fn fall_back_missing(&mut self) -> Result<Vec<String>> {
        if self.stopped() || self.library.folder.is_none() {
            return Ok(Vec::new());
        }
        let in_use = self.tracks_in_use();
        let mut named: Vec<String> = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .map(|view| view.instrument_ids[..in_use].iter().flatten().cloned().collect())
            .unwrap_or_default();
        named.push(self.selected_choice().id().to_owned());
        let mut replaced = Vec::new();
        for id in named {
            if replaced.contains(&id) || !self.library_instrument_gone(&id) {
                continue;
            }
            let moved = self.leave_instrument(&id)?;
            // Said when a track of the song moved (the selection alone
            // follows quietly: the Sound panel shows what it plays).
            if !moved.is_empty() && !self.library.fallen.contains(&id) {
                self.library.fallen.push(id.clone());
            }
            replaced.push(id);
        }
        Ok(replaced)
    }
    /// A song about to load: its tracks that name a library instrument
    /// that is gone name the stock Piano instead (notes kept), for the
    /// library's notice. The rule of [`Self::fall_back_missing`], before
    /// the song plays a note.
    pub(super) fn fall_back_missing_in(&mut self, document: &mut note_core::looper::Document) {
        let tracks = document
            .tracks
            .unwrap_or(document.instruments.len())
            .min(document.instruments.len());
        for (track, slot) in document.instruments.iter_mut().enumerate() {
            let Some(id) = slot.as_ref().and_then(|id| String::from_utf16(&id.0).ok()) else {
                continue;
            };
            if !self.library_instrument_gone(&id) {
                continue;
            }
            *slot = Some(note_core::looper::InstrumentId::from(crate::library::MISSING_INSTRUMENT_FALLBACK));
            if track < tracks && !self.library.fallen.contains(&id) {
                self.library.fallen.push(id);
            }
        }
    }
    /// The library instruments found gone and replaced by the Piano since
    /// the last call (the library says so once).
    pub fn take_fallen(&mut self) -> Vec<String> {
        std::mem::take(&mut self.library.fallen)
    }
    /// What became of library instrument `id`'s latest put (non-blocking).
    pub fn library_outcome(&self, id: &str) -> LibraryOutcome {
        if let Some(parked) = self.library.parked.get(id) {
            return LibraryOutcome::Parked {
                generation: parked.generation,
            };
        }
        let current = self
            .library
            .entries
            .get(id)
            .and_then(|e| e.versions.last())
            .map(|v| v.generation);
        let refusal = self.library.refusals.get(id).cloned();
        match (current, refusal) {
            (Some(generation), Some((refused, error, restored)))
                if restored == Some(generation) =>
            {
                LibraryOutcome::Refused {
                    generation: refused,
                    error,
                    restored,
                }
            }
            (Some(generation), _) => match self.plan_outcome(id) {
                Some(PlanOutcome::Bound { bus }) => LibraryOutcome::Ready { generation, bus },
                Some(PlanOutcome::Refused(error)) => LibraryOutcome::Refused {
                    generation,
                    error: error.to_string(),
                    restored: None,
                },
                _ => LibraryOutcome::Waiting { generation },
            },
            (None, Some((generation, error, _))) => LibraryOutcome::Refused {
                generation,
                error,
                restored: None,
            },
            (None, None) => LibraryOutcome::Absent,
        }
    }
    /// Whether a version of library instrument `id` is bound (plays).
    /// (A parked one counts: a checked version is there and loads when
    /// used.)
    pub fn library_playing(&self, id: &str) -> bool {
        self.library.parked.contains_key(id)
            || matches!(self.plan_outcome(id), Some(PlanOutcome::Bound { .. }))
                && self.library.entries.contains_key(id)
    }
    /// Library ids installed in this host (loaded or parked).
    pub fn library_ids(&self) -> Vec<String> {
        self.library
            .entries
            .keys()
            .chain(self.library.parked.keys())
            .cloned()
            .collect()
    }
    /// Whether library instrument `id` is loaded (holds a plan and its
    /// recordings), not parked.
    pub fn library_loaded(&self, id: &str) -> bool {
        self.library.entries.contains_key(id)
    }
    /// Parked library instruments that must be read again (their files)
    /// before they load, because something uses them now: the library's
    /// watcher reads each in full ([`crate::library::Library::pump`]).
    pub fn library_reload_requests(&self) -> Vec<String> {
        self.library.reloads.iter().cloned().collect()
    }
    /// Reads asked for instruments no longer used are not needed.
    pub(super) fn keep_reloads(&mut self, used: &BTreeSet<String>) {
        self.library.reloads.retain(|id| used.contains(id));
    }
    /// Keep a library instrument's checked definition without loading it
    /// (a [`Prepared::parked`] read: no recordings). A loaded version gives
    /// way first (parked: its plan removed, its recordings retired).
    fn park_library_definition(&mut self, prepared: Prepared) -> std::result::Result<u64, PutError> {
        let id = prepared.id.clone();
        if self.library.entries.contains_key(&id) {
            self.park_instrument(&id)
                .map_err(PutError::Busy)?;
        }
        let set = self.custom.set.clone();
        let mut set = set.lock();
        let staged = set
            .stage_parked(&id, &prepared.source)
            .map_err(|e| PutError::Refused(e.to_string()))?;
        let compiled = staged.custom().compiled();
        let needs_files = compiled.sample_zones().is_some_and(|z| !z.is_empty())
            || compiled.chain().is_some_and(|c| !c.impulse_paths().is_empty());
        let put = set
            .commit(staged)
            .map_err(|e| PutError::Refused(e.to_string()))?;
        drop(set);
        self.library.refusals.remove(&id);
        self.library.parked.insert(
            id.clone(),
            Parked {
                folder: prepared.folder,
                source: prepared.source,
                generation: put.generation,
                needs_files,
            },
        );
        self.command(json!({"intent":{"kind":"park-library","id":id,"generation":put.generation,"needsFiles":needs_files},"status":"Kept"}));
        Ok(put.generation)
    }
    /// Load parked library instrument `id` (something uses it now): at
    /// once when its definition needs no files, otherwise its files are
    /// read again first ([`Self::library_reload_requests`]). False: it is
    /// not a parked library instrument.
    pub(super) fn load_parked_library(&mut self, id: &str) -> std::result::Result<bool, PutError> {
        let Some(parked) = self.library.parked.get(id).cloned() else {
            return Ok(false);
        };
        if parked.needs_files {
            self.library.reloads.insert(id.to_owned());
            return Ok(true);
        }
        self.install_version(id, parked.folder, parked.source, Arc::new(BTreeMap::new()), Vec::new())?;
        Ok(true)
    }
    /// Park loaded library instrument `id`: its plan removed (sounding
    /// notes finish), its recordings retired, its definition kept.
    pub(super) fn park_library(&mut self, id: &str) -> Result<bool> {
        let Some(entry) = self.library.entries.get(id) else {
            return Ok(false);
        };
        let folder = entry.folder.clone();
        let Some(source) = entry.versions.last().map(|v| v.source.clone()) else {
            return Ok(false);
        };
        let held = self.park_custom(id)?;
        let generation = held.map_or(0, |(_, g)| g);
        if let Some(entry) = self.library.entries.remove(id) {
            for version in entry.versions {
                self.retire_version(version);
            }
        }
        self.library.refusals.remove(id);
        let needs_files = self.custom.set.read(|set| {
            set.custom(id).is_some_and(|c| {
                c.compiled().sample_zones().is_some_and(|z| !z.is_empty())
                    || c.compiled().chain().is_some_and(|ch| !ch.impulse_paths().is_empty())
            })
        });
        self.library.parked.insert(
            id.to_owned(),
            Parked {
                folder,
                source,
                generation,
                needs_files,
            },
        );
        self.flush_library_retirements();
        Ok(true)
    }
    /// Recording memory of library instrument `id`'s current version.
    pub fn library_bytes(&self, id: &str) -> usize {
        self.library
            .entries
            .get(id)
            .and_then(|e| e.versions.last())
            .map_or(0, Version::bytes)
    }
    /// Recording memory and counts for the report.
    pub fn library_report(&self) -> Value {
        json!({
            "instruments": self.library.entries.iter().map(|(id, e)| json!({
                "id": id,
                "folder": e.folder.display().to_string(),
                "versions": e.versions.iter().map(|v| json!({"generation":v.generation,"zones":v.zones.len(),"bytes":v.bytes(),"bound":v.bound})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "live": self.library.live,
            "returned": self.library.returned,
            "retiring": self.library.retire.len(),
        })
    }

    /// The renderer acknowledged plan `generation` of slot `slot`
    /// (custom_host calls this after its own bookkeeping). Returns true when
    /// it was a library version's refusal, handled here (the previous
    /// version restored, or the instrument removed).
    pub(super) fn library_plan_acknowledged(
        &mut self,
        slot: usize,
        generation: u64,
        status: &PlanStatus,
    ) -> bool {
        let Some(id) = self.custom.set.read(|set| {
            set.entries().find_map(|entry| match entry {
                note_instrument::set::Entry::Custom(c)
                    if c.slot() == Some(slot) && c.generation() == generation =>
                {
                    Some(c.id().to_owned())
                }
                _ => None,
            })
        }) else {
            return false;
        };
        let Some(entry) = self.library.entries.get(&id) else {
            return false;
        };
        let Some(current) = entry.versions.last().filter(|v| v.generation == generation) else {
            return false;
        };
        let poisoned = current
            .zones
            .iter()
            .any(|z| self.library.rejected.contains(&z.token));
        match status {
            PlanStatus::Bound { .. } if !poisoned => {
                let entry = self.library.entries.get_mut(&id).unwrap();
                let mut current = entry.versions.pop().unwrap();
                current.bound = true;
                let older = std::mem::replace(&mut entry.versions, vec![current]);
                for version in older {
                    self.retire_version(version);
                }
                // A good newer version supersedes an older refusal.
                if self
                    .library
                    .refusals
                    .get(&id)
                    .is_some_and(|(_, _, restored)| *restored != Some(generation))
                {
                    self.library.refusals.remove(&id);
                }
                self.flush_library_retirements();
                false
            }
            PlanStatus::Bound { .. } | PlanStatus::Refused(_) => {
                let (code, error) = match status {
                    PlanStatus::Refused(e) => (*e, format!("the engine refused it ({e})")),
                    _ => (
                        note_dsp::Error::NotPrepared,
                        "the engine rejected one of its recordings".into(),
                    ),
                };
                let restored = self.refuse_library_version(&id, generation, error);
                self.custom.slots[slot].refused = Some((id, generation, code, restored));
                true
            }
            _ => false,
        }
    }
    /// The renderer refused library version `generation` of `id`: install
    /// the previous good version again with its own recordings, or remove
    /// the instrument when there is none (or a restoration was refused).
    fn refuse_library_version(&mut self, id: &str, generation: u64, error: String) -> Option<u64> {
        let restoring = self
            .library
            .refusals
            .get(id)
            .is_some_and(|(_, _, restored)| *restored == Some(generation));
        let entry = self.library.entries.get_mut(id).unwrap();
        let refused = entry.versions.pop().unwrap();
        let previous = entry
            .versions
            .iter()
            .rev()
            .find(|v| v.bound && v.rate == self.rate)
            .map(|v| (v.source.clone(), v.impulses.clone(), v.zones.clone()));
        let folder = entry.folder.clone();
        // The previous version stays listed (its recordings stay alive)
        // while the restoration installs; the refused one's own go back.
        self.retire_version(refused);
        let restored = match previous {
            Some((source, impulses, zones)) if !restoring => self
                .install_version(
                    id,
                    folder,
                    source,
                    impulses,
                    zones.into_iter().map(ZoneSource::Kept).collect(),
                )
                .ok(),
            _ => None,
        };
        if restored.is_none() {
            // Nothing good to go back to: the set and the renderer drop it.
            if self.instruments().read(|set| set.custom(id).is_some()) {
                let _ = self.remove_instrument(id);
            }
            if let Some(entry) = self.library.entries.remove(id) {
                for version in entry.versions {
                    self.retire_version(version);
                }
            }
        }
        self.event(json!({"kind":"library-refused","id":id,"generation":generation,"error":error,"restored":restored}));
        self.library
            .refusals
            .insert(id.to_owned(), (generation, error, restored));
        self.flush_library_retirements();
        restored
    }
    /// Publish waiting retirements while the queue has room.
    pub(super) fn flush_library_retirements(&mut self) {
        while let Some(token) = self.library.retire.last().copied() {
            if self.port.commands.retire_piano_sample(token).is_err() {
                break;
            }
            // Acknowledged like every recording packet (`drained` counts).
            self.sent += 1;
            self.library.retire.pop();
        }
    }
    /// A recording installation the renderer acknowledged (every one passes
    /// through here; only library zones are this host's).
    pub(super) fn library_sample_acknowledged(&mut self, token: SampleToken, rejected: bool) {
        if rejected && self.library.used(token) && !self.library.rejected.contains(&token) {
            self.library.rejected.push(token);
        }
    }
    /// A zone recording came back from the renderer (retired and unread, or
    /// rejected at installation): it is dropped here, off the audio thread.
    pub(super) fn library_sample_returned(&mut self, sample: PreparedSample) {
        self.library.live = self.library.live.saturating_sub(1);
        self.library.returned += 1;
        self.library.rejected.retain(|t| *t != sample.token);
        drop(sample);
    }
    /// Library recordings published and not handed back.
    pub(super) fn library_live(&self) -> usize {
        self.library.live
    }
    /// Session stop: retire every recording (sounding voices finish first).
    pub(super) fn close_library(&mut self) {
        let entries = std::mem::take(&mut self.library.entries);
        for version in entries.into_values().flat_map(|e| e.versions) {
            self.retire_version(version);
        }
        self.flush_library_retirements();
    }
    /// After the renderer was dropped: its recordings went with it.
    pub(super) fn library_after_device_drop(&mut self) {
        self.library = LibraryHost::default();
    }
    /// The recordings a note of library instrument `id` (`generation`, the
    /// current version) plays for its sampled `plan`.
    pub(super) fn library_bindings(
        &self,
        id: &str,
        generation: u64,
        plan: &note_dsp::piano::Plan,
    ) -> Option<Bindings> {
        let version = self
            .library
            .entries
            .get(id)?
            .versions
            .last()
            .filter(|v| v.generation == generation)?;
        let mut bindings = Bindings([None; 2]);
        for (b, layer) in plan.layers[..plan.required].iter().enumerate() {
            let zone = Key {
                root: plan.root,
                layer: layer.velocity,
            }
            .zone_index()?;
            bindings.0[b] = Some(version.zones.get(usize::from(zone))?.token);
        }
        Some(bindings)
    }
    /// Whether custom definition `id` came from the library (it needs its
    /// folder's recordings or impulse files).
    pub(super) fn is_library(&self, id: &str) -> bool {
        self.library.entries.contains_key(id) || self.library.parked.contains_key(id)
    }
}

/// Where a version's zone recording comes from.
enum ZoneSource {
    /// The current version's recording of the same file at the same index.
    Kept(Zone),
    /// A newly loaded recording.
    Fresh(crate::library::PreparedZone),
}
