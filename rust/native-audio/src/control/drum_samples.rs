//! The drum machine's sampler in the native host: user samples on pads and
//! user kits (`crate::drum_sample` is the disk side).
//!
//! - **Import** ([`Host::set_drum_pad_sample`]): a loader thread decodes
//!   the file, stores it (content-addressed) and prepares it at the
//!   engine's rate; the pump then makes its recording resident and puts it
//!   on the pad with an ordinary drum edit (`DrumEdit::SetSample`, one undo
//!   step). A refused file leaves the pad as it was and is reported in
//!   plain words ([`DrumSampleSnapshot::notice`]).
//! - **Resident recordings** follow the song: every sample its drum machine
//!   names is loaded from the store on a loader thread and published to
//!   the renderer's sample bank (the library's reserve → publish pattern,
//!   in the one ordered command queue, so a hit queued after it always
//!   finds it). A sample no longer named is retired: the bank hands it back
//!   once no hit reads it, and it is dropped here, never on the audio
//!   thread.
//! - **Hits** ([`Host::drum_hit_sample`]): a pad's hit plays its resident
//!   recording; while it is still loading the hit is seen but silent; a
//!   sample whose file is missing or unreadable plays the kit's
//!   synthesized sound, reported once.
//! - **User kits** (`drum_sample::Kits`): save the pads' sound under a
//!   name; load one (`DrumEdit::LoadKit`, one undo step); rename; delete.
//!   They are listed after the stock kits ([`Host::drum_kit_list`]).
use super::*;
use crate::drum_sample::{self, Imported, Kits, UserKit};
use note_core::drum_machine::{self, DrumEdit, PadSample};
use note_dsp::piano::{Key, PreparedSample, SampleToken};
use note_dsp::sample::Pcm;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

/// The bank key drum samples are published under (a zone key: owned by
/// token, never cached).
const KEY: Key = Key::zone(255);

/// One sample the song names.
enum Slot {
    /// On its loader thread.
    Loading(Receiver<std::result::Result<Pcm, String>>),
    /// Loaded, waiting for room in the command queue.
    Waiting(Pcm),
    /// Published to the renderer's bank.
    Ready { token: SampleToken },
    /// Its file is missing or unreadable (or the engine refused it): hits
    /// play the kit's sound.
    Missing(String),
}

/// An import on its loader thread.
struct Import {
    voice: u8,
    receiver: Receiver<std::result::Result<Imported, String>>,
}

/// Where a hit's sound comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HitSample {
    /// The kit's synthesized voice (no sample, or its file is missing).
    Kit,
    /// The resident recording.
    Sample(SampleToken),
    /// Not resident yet: the hit is seen, not heard.
    Loading,
}

/// A pad's sound source as the panel shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PadSource {
    Synth,
    Sample {
        name: String,
        /// Its file is missing or unreadable: the pad plays the kit.
        missing: bool,
        /// Still loading.
        loading: bool,
    },
}
/// A kit the panel lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitEntry {
    pub id: String,
    pub name: String,
    pub user: bool,
}
/// The sampler's state for the page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrumSampleSnapshot {
    /// Twelve pads, in voice order.
    pub pads: Vec<PadSource>,
    /// Voices with an import under way.
    pub importing: Vec<u8>,
    /// The latest import refusal or note (a trimmed file), in plain words.
    pub notice: Option<String>,
    /// Stock kits, then user kits.
    pub kits: Vec<KitEntry>,
}

/// A sampler action (`Message::DrumSample`).
#[derive(Clone, Debug, PartialEq)]
pub enum DrumSampleAction {
    SetPadSample { voice: u8, path: PathBuf },
    ClearPadSample { voice: u8 },
    SaveKit { name: String },
    /// Save the pads' sound over user kit `id` (its id, name and file stay).
    UpdateKit { id: String },
    LoadKit { id: String },
    RenameKit { id: String, name: String },
    /// The kits' folder changed (a kit went to the Trash:
    /// `src-tauri/src/library_files.rs`): read it again.
    ReadKits,
    /// Add a kit that came in a kit file (its samples are in the store
    /// already: `src-tauri/src/library_files.rs`): the kept kit with the
    /// same sound, else a new one ([`Kits::adopt`]). Nothing on the pads
    /// changes.
    AdoptKit { name: String, sound: drum_machine::KitSound },
}
/// What a sampler action did: the loop revision that shows it and, for a
/// saved kit, its id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrumSampleReceipt {
    pub revision: u64,
    pub kit: Option<String>,
    /// An adopted kit was kept already (nothing was added).
    pub existed: bool,
}

#[derive(Default)]
pub(super) struct DrumSamples {
    store: Option<PathBuf>,
    kits: Option<Kits>,
    /// User kits as last read (the state poll never reads the disk).
    listed: Vec<UserKit>,
    slots: BTreeMap<String, Slot>,
    imports: Vec<Import>,
    /// Retirements waiting for room in the command queue.
    retire: Vec<SampleToken>,
    /// Tokens published and not yet handed back.
    published: Vec<SampleToken>,
    /// Hashes whose missing file was reported.
    reported: BTreeSet<String>,
    notice: Option<String>,
}
impl DrumSamples {
    #[cfg(test)]
    fn ready(&self, hash: &str) -> Option<SampleToken> {
        match self.slots.get(hash) {
            Some(Slot::Ready { token }) => Some(*token),
            _ => None,
        }
    }
}

impl Host {
    /// Where drum samples are stored (`<audio>/samples`).
    pub fn set_drum_sample_store(&mut self, dir: PathBuf) {
        self.drums.samples.store = Some(dir);
    }
    /// Where user kits are kept (`<data>/drum-kits`).
    pub fn set_drum_kit_directory(&mut self, dir: PathBuf) {
        let kits = Kits::new(dir);
        self.drums.samples.listed = kits.list();
        self.drums.samples.kits = Some(kits);
    }
    /// The song's drum machine, if it has one.
    fn song_drums(&self) -> Option<&drum_machine::DrumMachine> {
        self.looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|s| s.document.as_ref().as_ref())
            .and_then(|d| d.drums.as_deref())
    }
    /// Run a sampler action.
    pub fn drum_sample_action(&mut self, action: DrumSampleAction) -> Result<DrumSampleReceipt> {
        let receipt = |host: &Self, kit: Option<String>| DrumSampleReceipt {
            revision: host.loop_revision(),
            kit,
            existed: false,
        };
        match action {
            DrumSampleAction::SetPadSample { voice, path } => {
                self.set_drum_pad_sample(voice, path)?;
                Ok(receipt(self, None))
            }
            DrumSampleAction::ClearPadSample { voice } => {
                if usize::from(voice) >= drum_machine::VOICES {
                    return Err("That is not a drum pad.".into());
                }
                self.drum_edit(
                    DrumEdit::SetSample {
                        voice,
                        sample: None,
                    },
                    None,
                )?;
                Ok(receipt(self, None))
            }
            DrumSampleAction::SaveKit { name } => {
                let kits = self.drums.samples.kits.clone().ok_or("Kits can't be saved here.")?;
                let sound = self
                    .song_drums()
                    .cloned()
                    .unwrap_or_default()
                    .kit_sound();
                let kit = kits.save(&name, sound)?;
                self.drums.samples.listed = kits.list();
                // The song's drums are that kit now (no undo step).
                if self.song_drums().is_some() {
                    self.drum_edit(DrumEdit::KeepKit { id: kit.id.clone() }, None)?;
                }
                self.event(json!({"kind":"drum-kit-saved","id":kit.id,"name":kit.name}));
                Ok(receipt(self, Some(kit.id)))
            }
            DrumSampleAction::UpdateKit { id } => {
                let kits = self.drums.samples.kits.clone().ok_or("Kits can't be saved here.")?;
                let sound = self
                    .song_drums()
                    .cloned()
                    .unwrap_or_default()
                    .kit_sound();
                let kit = kits.update(&id, sound)?;
                self.drums.samples.listed = kits.list();
                if self.song_drums().is_some() {
                    self.drum_edit(DrumEdit::KeepKit { id: kit.id.clone() }, None)?;
                }
                self.event(json!({"kind":"drum-kit-saved","id":kit.id,"name":kit.name}));
                Ok(receipt(self, Some(kit.id)))
            }
            DrumSampleAction::LoadKit { id } => {
                if note_instrument::kit(&id).is_some() {
                    self.drum_edit(DrumEdit::SetKit { kit: id }, None)?;
                    return Ok(receipt(self, None));
                }
                let kits = self.drums.samples.kits.clone().ok_or("That kit is gone.")?;
                let kit = kits.get(&id).ok_or("That kit is gone.")?;
                self.drum_edit(
                    DrumEdit::LoadKit {
                        sound: kit.sound,
                        id: Some(id),
                    },
                    None,
                )?;
                Ok(receipt(self, None))
            }
            DrumSampleAction::RenameKit { id, name } => {
                let kits = self.drums.samples.kits.clone().ok_or("That kit is gone.")?;
                kits.rename(&id, &name)?;
                self.drums.samples.listed = kits.list();
                Ok(receipt(self, Some(id)))
            }
            DrumSampleAction::ReadKits => {
                let kits = self.drums.samples.kits.clone().ok_or("Kits can't be read here.")?;
                self.drums.samples.listed = kits.list();
                Ok(receipt(self, None))
            }
            DrumSampleAction::AdoptKit { name, sound } => {
                let kits = self.drums.samples.kits.clone().ok_or("Kits can't be added here.")?;
                let (kit, existed) = kits.adopt(&name, sound)?;
                self.drums.samples.listed = kits.list();
                if !existed {
                    self.event(json!({"kind":"drum-kit-saved","id":kit.id,"name":kit.name}));
                }
                Ok(DrumSampleReceipt {
                    existed,
                    ..receipt(self, Some(kit.id))
                })
            }
        }
    }
    /// Put the audio file at `path` on drum voice `voice`: imported on a
    /// loader thread; the pad changes once it is ready (the pump).
    pub fn set_drum_pad_sample(&mut self, voice: u8, path: PathBuf) -> Result<()> {
        if usize::from(voice) >= drum_machine::VOICES {
            return Err("That is not a drum pad.".into());
        }
        let store = self
            .drums
            .samples
            .store
            .clone()
            .ok_or("Samples can't be stored here.")?;
        let rate = self.rate;
        let (send, receiver) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("note-drum-import".into())
            .spawn(move || {
                let _ = send.send(drum_sample::import(&path, &store, rate));
            })
            .map_err(|e| format!("The sample could not be read ({e})."))?;
        let samples = &mut self.drums.samples;
        samples.imports.retain(|i| i.voice != voice);
        samples.imports.push(Import { voice, receiver });
        samples.notice = None;
        Ok(())
    }
    /// Imports under way (voices).
    pub fn drum_imports(&self) -> Vec<u8> {
        self.drums.samples.imports.iter().map(|i| i.voice).collect()
    }
    /// Stock kits, then the user's.
    pub fn drum_kit_list(&self) -> Vec<KitEntry> {
        drum_host::kits()
            .iter()
            .map(|(id, name)| KitEntry {
                id: id.clone(),
                name: name.clone(),
                user: false,
            })
            .chain(self.drums.samples.listed.iter().map(|k| KitEntry {
                id: k.id.clone(),
                name: k.name.clone(),
                user: true,
            }))
            .collect()
    }
    /// The sampler's state for the page.
    pub(super) fn drum_sample_snapshot(&self) -> DrumSampleSnapshot {
        let machine = self.song_drums();
        let pads = (0..drum_machine::VOICES)
            .map(|v| match machine.and_then(|m| m.voice_sample(v)) {
                None => PadSource::Synth,
                Some(sample) => {
                    let slot = self.drums.samples.slots.get(&sample.hash);
                    PadSource::Sample {
                        name: sample.name.clone(),
                        missing: matches!(slot, Some(Slot::Missing(_))),
                        loading: matches!(
                            slot,
                            None | Some(Slot::Loading(_) | Slot::Waiting(_))
                        ),
                    }
                }
            })
            .collect();
        DrumSampleSnapshot {
            pads,
            importing: self.drum_imports(),
            notice: self.drums.samples.notice.clone(),
            kits: self.drum_kit_list(),
        }
    }
    /// Every sample the song names is resident: what a bounce waits for
    /// (a missing one counts: it plays the kit).
    pub fn drum_samples_ready(&self) -> bool {
        let samples = &self.drums.samples;
        samples.imports.is_empty()
            && self.song_drums().is_none_or(|m| {
                m.samples.iter().all(|s| {
                    matches!(
                        samples.slots.get(&s.hash),
                        Some(Slot::Ready { .. } | Slot::Missing(_))
                    )
                })
            })
    }
    /// What a hit carrying sample `key` plays.
    pub(super) fn drum_hit_sample(&self, key: Option<u64>) -> HitSample {
        let Some(key) = key else {
            return HitSample::Kit;
        };
        let Some(sample) = self
            .song_drums()
            .and_then(|m| m.samples.iter().find(|s| s.key() == key))
        else {
            // Its voice changed since the hit was scheduled.
            return HitSample::Loading;
        };
        match self.drums.samples.slots.get(&sample.hash) {
            Some(Slot::Ready { token }) => HitSample::Sample(*token),
            Some(Slot::Missing(_)) => HitSample::Kit,
            _ => HitSample::Loading,
        }
    }
    /// The pump's turn: finished imports go on their pads, the song's
    /// samples load and become resident, unused ones retire.
    pub(super) fn sync_drum_samples(&mut self) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        self.finish_drum_imports()?;
        let wanted: BTreeSet<String> = self
            .song_drums()
            .map(|m| m.samples.iter().map(|s| s.hash.clone()).collect())
            .unwrap_or_default();
        let rate = self.rate;
        let samples = &mut self.drums.samples;
        // New ones load.
        for hash in &wanted {
            if samples.slots.contains_key(hash) {
                continue;
            }
            let slot = match samples.store.clone() {
                Some(store) => {
                    let (send, receiver) = std::sync::mpsc::sync_channel(1);
                    let h = hash.clone();
                    match std::thread::Builder::new()
                        .name("note-drum-sample".into())
                        .spawn(move || {
                            let _ = send.send(drum_sample::load(&store, &h, rate));
                        }) {
                        Ok(_) => Slot::Loading(receiver),
                        Err(e) => Slot::Missing(e.to_string()),
                    }
                }
                None => Slot::Missing("Samples have no folder here.".into()),
            };
            samples.slots.insert(hash.clone(), slot);
        }
        // Loads finish.
        let mut missing = vec![];
        for (hash, slot) in samples.slots.iter_mut() {
            if let Slot::Loading(receiver) = slot {
                match receiver.try_recv() {
                    Ok(Ok(pcm)) => *slot = Slot::Waiting(pcm),
                    Ok(Err(error)) => *slot = Slot::Missing(error),
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        *slot = Slot::Missing("The sample could not be read.".into())
                    }
                }
            }
            if let Slot::Missing(error) = slot {
                if wanted.contains(hash) && samples.reported.insert(hash.clone()) {
                    missing.push((hash.clone(), error.clone()));
                }
            }
        }
        // Unused ones go (a resident recording retires).
        let unused: Vec<String> = samples
            .slots
            .keys()
            .filter(|h| !wanted.contains(*h))
            .cloned()
            .collect();
        for hash in unused {
            if let Some(Slot::Ready { token }) = samples.slots.remove(&hash) {
                samples.retire.push(token);
            }
            samples.reported.remove(&hash);
        }
        for (hash, error) in missing {
            let name = self
                .song_drums()
                .and_then(|m| m.samples.iter().find(|s| s.hash == hash))
                .map(|s| s.name.clone())
                .unwrap_or_default();
            self.event(json!({"kind":"drum-sample-missing","hash":hash,"name":name,"error":error}));
            self.drums.samples.notice = Some(format!(
                "{name} can't be found, so its pad plays the kit's sound."
            ));
        }
        self.publish_drum_samples();
        self.flush_drum_retirements();
        Ok(())
    }
    /// Imports that finished: resident, then on their pads.
    fn finish_drum_imports(&mut self) -> Result<()> {
        let mut done = vec![];
        self.drums.samples.imports.retain(|import| match import.receiver.try_recv() {
            Ok(result) => {
                done.push((import.voice, result));
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                done.push((import.voice, Err("The sample could not be read.".into())));
                false
            }
        });
        for (voice, result) in done {
            let imported = match result {
                Ok(imported) => imported,
                Err(error) => {
                    self.event(json!({"kind":"drum-sample-refused","voice":voice,"error":error}));
                    self.drums.samples.notice = Some(error);
                    continue;
                }
            };
            let Some(sample) = PadSample::new(&imported.hash, &imported.name) else {
                continue;
            };
            let samples = &mut self.drums.samples;
            if !matches!(samples.slots.get(&imported.hash), Some(Slot::Ready { .. })) {
                samples
                    .slots
                    .insert(imported.hash.clone(), Slot::Waiting(imported.pcm));
            }
            samples.reported.remove(&imported.hash);
            samples.notice = imported.trimmed.then(|| {
                format!(
                    "{} is longer than {} seconds, so its pad plays the first {}.",
                    imported.name,
                    drum_sample::MAX_SECONDS,
                    drum_sample::MAX_SECONDS
                )
            });
            // Resident first, so the edit's first hit finds it.
            self.publish_drum_samples();
            if let Err(error) = self.drum_edit(
                DrumEdit::SetSample {
                    voice,
                    sample: Some(sample),
                },
                None,
            ) {
                self.drums.samples.notice = Some(error);
                continue;
            }
            self.event(json!({"kind":"drum-sample-set","voice":voice,"hash":imported.hash,"name":imported.name,"trimmed":imported.trimmed,"stored":!imported.existed}));
        }
        Ok(())
    }
    /// Publish loaded recordings while the queue has room.
    fn publish_drum_samples(&mut self) {
        let waiting: Vec<String> = self
            .drums
            .samples
            .slots
            .iter()
            .filter(|(_, s)| matches!(s, Slot::Waiting(_)))
            .map(|(h, _)| h.clone())
            .collect();
        for hash in waiting {
            self.port.collect_retired_plans();
            if self.port.commands.available() < 2 {
                return;
            }
            let Some(token) = self.port.commands.reserve_piano_sample() else {
                let error = format!(
                    "The engine holds {} recordings at once and has no room for another sample.",
                    note_dsp::piano::RESOURCE_SLOTS
                );
                self.drums.samples.slots.insert(hash, Slot::Missing(error));
                continue;
            };
            let Some(Slot::Waiting(pcm)) = self.drums.samples.slots.remove(&hash) else {
                self.port.commands.release_piano_reservation(token);
                continue;
            };
            match self.port.commands.publish_piano_sample(PreparedSample {
                token,
                key: KEY,
                pcm,
            }) {
                Ok(()) => {
                    self.sent += 1;
                    self.drums.samples.published.push(token);
                    self.drums.samples.slots.insert(hash, Slot::Ready { token });
                }
                Err(rejected) => {
                    self.port.commands.release_piano_reservation(token);
                    self.drums
                        .samples
                        .slots
                        .insert(hash, Slot::Waiting(rejected.sample.pcm));
                    return;
                }
            }
        }
    }
    /// Publish waiting retirements while the queue has room.
    fn flush_drum_retirements(&mut self) {
        while let Some(token) = self.drums.samples.retire.last().copied() {
            if self.port.commands.retire_piano_sample(token).is_err() {
                break;
            }
            self.sent += 1;
            self.drums.samples.retire.pop();
        }
    }
    /// A recording came back from the renderer: a drum sample's is dropped
    /// here (retired and unread, or rejected at installation, when its
    /// pad plays the kit from now on). Anyone else's is handed back.
    pub(super) fn drum_sample_returned(&mut self, sample: PreparedSample) -> Option<PreparedSample> {
        let samples = &mut self.drums.samples;
        let Some(at) = samples.published.iter().position(|t| *t == sample.token) else {
            return Some(sample);
        };
        samples.published.swap_remove(at);
        // Still in use: the engine refused it.
        if let Some(hash) = samples
            .slots
            .iter()
            .find(|(_, s)| matches!(s, Slot::Ready { token } if *token == sample.token))
            .map(|(h, _)| h.clone())
        {
            samples.slots.insert(
                hash,
                Slot::Missing("The engine refused the sample.".into()),
            );
        }
        drop(sample);
        None
    }
    /// Drum samples published and not handed back.
    pub(super) fn drum_samples_live(&self) -> usize {
        self.drums.samples.published.len()
    }
    /// Session stop: retire every recording.
    pub(super) fn close_drum_samples(&mut self) {
        let samples = &mut self.drums.samples;
        for (_, slot) in std::mem::take(&mut samples.slots) {
            if let Slot::Ready { token } = slot {
                samples.retire.push(token);
            }
        }
        samples.imports.clear();
        self.flush_drum_retirements();
    }
    /// After the renderer was dropped: its recordings went with it; they
    /// load again for the next one.
    pub(super) fn drum_samples_after_device_drop(&mut self) {
        let samples = &mut self.drums.samples;
        samples.slots.clear();
        samples.retire.clear();
        samples.published.clear();
    }
    /// The resident token of sample `hash` (tests).
    #[cfg(test)]
    pub(super) fn drum_sample_token(&self, hash: &str) -> Option<SampleToken> {
        self.drums.samples.ready(hash)
    }
}

#[cfg(test)]
mod tests;
