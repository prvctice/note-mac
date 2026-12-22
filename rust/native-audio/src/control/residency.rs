//! Which custom instruments are loaded (desktop): the set holds any number
//! of definitions, the stock suite, the drum kits and every library
//! instrument; only the ones something uses now hold a plan slot and a
//! custom bus (`note_instrument::live::SLOTS`, `note_dsp::instrument::
//! CUSTOM_BUSES`), and only those hold their recordings.
//!
//! - **Used** ([`Host::used_instruments`]): the instruments of the open
//!   song's tracks, the player's selection, the song's drum kit, the bass
//!   under the chords while it is on (`bass_host.rs`) and whatever is pinned
//!   for a moment (an audition, a test, a preview).
//! - **Loaded on use**, here on the control thread: a parked definition
//!   with no files loads at once (its plan published through the same
//!   ordered queue as any put); one with recordings or impulse files is
//!   read again by the library's watcher first, its notes waiting (never
//!   another instrument's sound) until it is bound.
//! - **Parked when unused**: loaded instruments nothing uses stay loaded
//!   (switching back is instant) up to [`LOADED_TARGET`]; past it the one
//!   used longest ago is parked: its plan removed (sounding notes finish on
//!   their own bus), its recordings retired, its definition kept. So at
//!   least [`SPARE_BUSES`] custom buses are free or draining, and a new
//!   instrument (another drum kit) binds at once instead of waiting for
//!   an old one's tail.
//!
//! The audio thread is unchanged: plans and recordings come and go through
//! the existing install and removal packets.
use super::*;
use std::collections::BTreeSet;

/// Custom buses kept free (or draining) for the next instrument to bind
/// at once.
pub const SPARE_BUSES: usize = 4;
/// Loaded instruments kept at most (the rest park).
pub const LOADED_TARGET: usize = note_instrument::live::SLOTS - SPARE_BUSES;
/// How long a pin keeps an instrument loaded (an audition, a preview).
const PIN_SECONDS: f64 = 30.0;

#[derive(Default)]
pub(super) struct Residency {
    /// When each instrument was last used (host wall seconds).
    used: BTreeMap<String, f64>,
    /// Pinned until (wall seconds).
    pinned: BTreeMap<String, f64>,
    /// Loads that failed for a reason worth saying, by id.
    pub refused: BTreeMap<String, String>,
}

impl Host {
    /// The custom instruments something uses now: the open song's tracks
    /// (those it uses), the player's selection, the song's drum kit and the
    /// pinned ones.
    pub fn used_instruments(&self) -> BTreeSet<String> {
        let mut used = BTreeSet::new();
        let mut add = |id: &str| {
            if matches!(Choice::from_id(id), Some(Choice::Custom(_))) {
                used.insert(id.to_owned());
            }
        };
        if let Some(view) = self.looping.as_ref().and_then(|l| l.snapshot.as_ref()) {
            let n = view
                .state
                .tracks_in_use
                .unwrap_or(view.instrument_ids.len())
                .min(view.instrument_ids.len());
            for id in view.instrument_ids[..n].iter().flatten() {
                add(id);
            }
        }
        add(self.selected_choice().id());
        if let Some(r) = &self.recall.review { add(r.choice.id()); }
        if let Some(kit) = self.wanted_drum_kit() {
            add(kit);
        }
        for id in self.bass_instruments() {
            add(id);
        }
        for (id, until) in &self.residency.pinned {
            if *until >= self.wall {
                add(id);
            }
        }
        used
    }
    /// Keep custom instrument `id` loaded for a while (an audition, a
    /// preview, a test), and load it now if it is parked.
    pub fn pin_instrument(&mut self, id: &str) -> Result<()> {
        self.residency
            .pinned
            .insert(id.to_owned(), self.wall + PIN_SECONDS);
        self.sync_residency()
    }
    /// Pin `id` without loading anything now.
    pub(super) fn residency_pin(&mut self, id: &str) {
        self.residency
            .pinned
            .insert(id.to_owned(), self.wall + PIN_SECONDS);
    }
    /// Every instrument something uses is loaded and bound (a song, the
    /// selection and the kit can play now).
    pub fn used_instruments_bound(&self) -> bool {
        self.used_instruments()
            .iter()
            .all(|id| matches!(self.plan_outcome(id), Some(PlanOutcome::Bound { .. })))
    }
    /// Park `id` now if nothing uses it (tests: what the loaded target
    /// does to the oldest unused instrument).
    #[doc(hidden)]
    pub fn park_for_tests(&mut self, id: &str) -> Result<()> {
        if self.used_instruments().contains(id) {
            return Ok(());
        }
        self.park_instrument(id)
    }
    /// Whether custom instrument `id` is loaded (holds a plan slot).
    pub fn instrument_loaded(&self, id: &str) -> bool {
        self.custom
            .set
            .read(|set| set.custom(id).is_some_and(|c| c.loaded()))
    }
    /// Why custom instrument `id` could not load, if it could not.
    pub fn residency_refusal(&self, id: &str) -> Option<String> {
        self.residency.refused.get(id).cloned()
    }
    /// Load what is used and parked; park what is unused past the target.
    /// Called once per pump and whenever the song or the selection changes.
    pub(super) fn sync_residency(&mut self) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        let wall = self.wall;
        self.residency.pinned.retain(|_, until| *until >= wall);
        let used = self.used_instruments();
        self.keep_reloads(&used);
        for id in &used {
            self.residency.used.insert(id.clone(), wall);
        }
        let (loaded, parked): (Vec<String>, Vec<String>) = self.custom.set.read(|set| {
            let customs = set.entries().filter_map(|e| match e {
                note_instrument::set::Entry::Custom(c) => Some(c),
                _ => None,
            });
            let mut loaded = Vec::new();
            let mut parked = Vec::new();
            for c in customs {
                if c.loaded() {
                    loaded.push(c.id().to_owned());
                } else if used.contains(c.id()) {
                    parked.push(c.id().to_owned());
                }
            }
            (loaded, parked)
        });
        // Room first: the unused ones used longest ago park while the loaded
        // and the ones about to load are past the target.
        let mut unused: Vec<(f64, String)> = loaded
            .iter()
            .filter(|id| !used.contains(*id))
            .map(|id| (self.residency.used.get(id).copied().unwrap_or(f64::MIN), id.clone()))
            .collect();
        unused.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut count = loaded.len();
        for (_, id) in unused {
            if count + parked.len() <= LOADED_TARGET {
                break;
            }
            match self.park_instrument(&id) {
                Ok(()) => count -= 1,
                // A full queue: next pump.
                Err(_) => break,
            }
        }
        for id in parked {
            match self.load_parked(&id) {
                Ok(()) => {
                    self.residency.refused.remove(&id);
                }
                Err(PutError::Busy(_)) => {}
                Err(PutError::Refused(why)) => {
                    if self.residency.refused.get(&id) != Some(&why) {
                        self.event(json!({"kind":"instrument-load","id":id,"error":why}));
                        self.residency.refused.insert(id, why);
                    }
                }
            }
        }
        Ok(())
    }
    /// Load parked instrument `id`: a library one through the library (its
    /// files first, when it has any), any other from its definition.
    fn load_parked(&mut self, id: &str) -> std::result::Result<(), PutError> {
        if self.load_parked_library(id)? {
            return Ok(());
        }
        let Some(source) = self.custom.set.read(|set| {
            set.custom(id)
                .filter(|c| {
                    // A definition that plays files waits for the library
                    // to read them (a session reopened before its watcher).
                    c.compiled().sample_zones().is_none_or(|z| z.is_empty())
                        && c.compiled().chain().is_none_or(|ch| ch.impulse_paths().is_empty())
                })
                .map(|c| c.source().to_owned())
        }) else {
            return Ok(());
        };
        self.put_instrument(id, &source)
            .map(|_| ())
            .map_err(|e| {
                if e.contains("queue full") {
                    PutError::Busy(e)
                } else {
                    PutError::Refused(e)
                }
            })
    }
    /// Park loaded instrument `id` (library or not).
    pub(super) fn park_instrument(&mut self, id: &str) -> Result<()> {
        if self.park_library(id)? {
            return Ok(());
        }
        self.park_custom(id).map(|_| ())
    }
    /// Give custom instrument `id`'s slot back: its plan removed first
    /// (sounding notes finish on their own bus), then the set parks it.
    pub(super) fn park_custom(&mut self, id: &str) -> Result<Option<(usize, u64)>> {
        let set = self.custom.set.clone();
        let mut set = set.lock();
        let Some(slot) = set.custom(id).and_then(|c| c.slot()) else {
            return Ok(None);
        };
        self.port
            .commands
            .remove_plan(slot)
            .map_err(|_| "Control queue full; the instrument parks in a moment.".to_owned())?;
        let held = set.park(id).map_err(|e| e.to_string())?;
        drop(set);
        let record = &mut self.custom.slots[slot];
        record.bound = None;
        record.chain = None;
        record.refused = None;
        if let Some((slot, generation)) = held {
            self.command(json!({"intent":{"kind":"park-plan","id":id,"slot":slot,"generation":generation},"status":"Sent"}));
        }
        Ok(held)
    }
}
