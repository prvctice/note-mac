//! Fixed renderer ownership, separate from off-thread cache/loading policy.
//! Installation and return move existing PCM; neither path allocates or frees it.
use super::{Key, KEYS, MAX_RESIDENT_BYTES, MAX_RESIDENT_SAMPLES};
use crate::{sample::Pcm, Error};

pub const RESOURCE_SLOTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleToken {
    pub slot: u16,
    pub generation: u32,
}
impl SampleToken {
    fn index(self) -> Option<usize> {
        usize::from(self.slot)
            .checked_sub(1)
            .filter(|i| *i < RESOURCE_SLOTS && self.generation != 0)
    }
}
pub struct PreparedSample {
    pub token: SampleToken,
    pub key: Key,
    pub pcm: Pcm,
}
impl std::fmt::Debug for PreparedSample {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedSample")
            .field("token", &self.token)
            .field("key", &self.key)
            .field("info", &self.pcm.info())
            .finish()
    }
}
#[derive(Debug)]
pub struct RejectedSample {
    pub error: Error,
    pub sample: PreparedSample,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Residency {
    pub cached: usize,
    pub cached_bytes: usize,
    pub owned: usize,
    pub owned_bytes: usize,
}
struct Entry {
    sample: PreparedSample,
    cached: bool,
    retiring: bool,
    readers: u32,
}
#[derive(Default)]
struct Slot {
    generation: u32,
    entry: Option<Entry>,
}
pub struct Bank {
    slots: Box<[Slot]>,
    // Boxed with the slots: the renderer moves by value between threads
    // (device changes), and an inline key table would grow every copy.
    cached: Box<[Option<SampleToken>; KEYS]>,
    residency: Residency,
}
impl Default for Bank {
    fn default() -> Self {
        Self::new()
    }
}
impl Bank {
    /// Allocate all ownership slots before the render clock starts.
    pub fn new() -> Self {
        Self {
            slots: std::iter::repeat_with(Slot::default)
                .take(RESOURCE_SLOTS)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            cached: Box::new([None; KEYS]),
            residency: Residency::default(),
        }
    }
    /// Compatibility preparation only: errors may drop the supplied PCM.
    /// The runtime path uses `install` and returns rejected ownership intact.
    pub fn insert(&mut self, key: Key, pcm: Pcm) -> Result<(), Error> {
        let token = self
            .slots
            .iter()
            .enumerate()
            .find_map(|(i, slot)| {
                slot.entry.is_none().then(|| {
                    slot.generation
                        .checked_add(1)
                        .map(|generation| SampleToken {
                            slot: (i + 1) as u16,
                            generation,
                        })
                })?
            })
            .ok_or(Error::Capacity)?;
        self.install(PreparedSample { token, key, pcm })
            .map_err(|rejected| rejected.error)
    }
    /// Take ownership of a prepared recording. A bank recording becomes the
    /// cached recording of its key (one per key, within the cache's
    /// residency limits). A file zone (`Key::zone`) is owned only, addressed
    /// by its token: several definitions, and the old and new version of one
    /// definition during a live swap, each hold their own zone `i`, so zone
    /// keys are never cached and never count against the bank cache's
    /// limits (their host keeps its own memory budget).
    pub fn install(&mut self, sample: PreparedSample) -> Result<(), RejectedSample> {
        let zone = sample.key.zone_index().is_some();
        let validate = || {
            let i = sample.token.index().ok_or(Error::InvalidParameter)?;
            let key = sample.key.index().ok_or(Error::InvalidParameter)?;
            let slot = &self.slots[i];
            if slot.entry.is_some()
                || sample.token.generation <= slot.generation
                || (!zone && self.cached[key].is_some())
            {
                return Err(Error::InvalidParameter);
            }
            let info = sample.pcm.info();
            let bytes = info.frames * info.channels * 4;
            if (!zone
                && (self.residency.cached >= MAX_RESIDENT_SAMPLES
                    || bytes > MAX_RESIDENT_BYTES - self.residency.cached_bytes))
                || self.residency.owned_bytes.checked_add(bytes).is_none()
            {
                return Err(Error::Capacity);
            }
            Ok((i, key, bytes))
        };
        let (i, key, bytes) = match validate() {
            Ok(value) => value,
            Err(error) => return Err(RejectedSample { error, sample }),
        };
        if !zone {
            self.cached[key] = Some(sample.token);
            self.residency.cached += 1;
            self.residency.cached_bytes += bytes;
        }
        self.slots[i].generation = sample.token.generation;
        self.slots[i].entry = Some(Entry {
            sample,
            cached: !zone,
            retiring: false,
            readers: 0,
        });
        self.residency.owned += 1;
        self.residency.owned_bytes += bytes;
        Ok(())
    }
    fn entry(&self, token: SampleToken) -> Option<&Entry> {
        let slot = self.slots.get(token.index()?)?;
        (slot.generation == token.generation)
            .then_some(slot.entry.as_ref())
            .flatten()
    }
    fn entry_mut(&mut self, token: SampleToken) -> Option<&mut Entry> {
        let slot = self.slots.get_mut(token.index()?)?;
        (slot.generation == token.generation)
            .then_some(slot.entry.as_mut())
            .flatten()
    }
    pub fn cached_token(&self, key: Key) -> Option<SampleToken> {
        self.cached[key.index()?]
    }
    pub fn get(&self, key: Key) -> Option<&Pcm> {
        self.get_token(self.cached_token(key)?)
    }
    pub fn get_token(&self, token: SampleToken) -> Option<&Pcm> {
        self.entry(token).map(|e| &e.sample.pcm)
    }
    pub(super) fn admissible(&self, token: SampleToken, key: Key) -> Option<&Pcm> {
        self.entry(token)
            .filter(|e| !e.retiring && e.sample.key == key)
            .map(|e| &e.sample.pcm)
    }
    /// Remove cache residency. Pending users can still acquire this generation
    /// until the owner explicitly retires it; existing voices retain their PCM.
    pub fn evict(&mut self, token: SampleToken) -> Result<(), Error> {
        let entry = self.entry_mut(token).ok_or(Error::NotPrepared)?;
        if entry.cached {
            entry.cached = false;
            let key = entry.sample.key.index().unwrap();
            let info = entry.sample.pcm.info();
            debug_assert_eq!(self.cached[key], Some(token));
            self.cached[key] = None;
            self.residency.cached -= 1;
            self.residency.cached_bytes -= info.frames * info.channels * 4;
        }
        Ok(())
    }
    /// Relinquish new uses, without destroying PCM or interrupting held voices.
    pub fn retire(&mut self, token: SampleToken) -> Result<(), Error> {
        self.evict(token)?;
        self.entry_mut(token).unwrap().retiring = true;
        Ok(())
    }
    pub(super) fn retain(&mut self, tokens: [Option<SampleToken>; 2]) -> Result<(), Error> {
        for (i, token) in tokens.iter().enumerate() {
            let Some(token) = token else { continue };
            if tokens[..i].contains(&Some(*token)) {
                continue;
            }
            let entry = self
                .entry(*token)
                .filter(|e| !e.retiring)
                .ok_or(Error::NotPrepared)?;
            let count = tokens.iter().filter(|t| **t == Some(*token)).count() as u32;
            entry.readers.checked_add(count).ok_or(Error::Capacity)?;
        }
        for token in tokens.into_iter().flatten() {
            self.entry_mut(token).unwrap().readers += 1;
        }
        Ok(())
    }
    /// A drum pad's recording (any zone key), if it is resident and not
    /// retiring: what a new sampled hit may start on.
    pub(crate) fn drum_sample(&self, token: SampleToken) -> Option<&Pcm> {
        self.entry(token)
            .filter(|e| !e.retiring && e.sample.key.zone_index().is_some())
            .map(|e| &e.sample.pcm)
    }
    /// Hold one reader of `token` (a sampled drum hit).
    pub(crate) fn retain_one(&mut self, token: SampleToken) -> Result<(), Error> {
        self.retain([Some(token), None])
    }
    /// Let go of one reader of `token`.
    pub(crate) fn release_one(&mut self, token: SampleToken) {
        self.release([Some(token), None]);
    }
    pub(super) fn release(&mut self, tokens: [Option<SampleToken>; 2]) {
        for token in tokens.into_iter().flatten() {
            let entry = self.entry_mut(token).expect("held piano resource");
            entry.readers = entry.readers.checked_sub(1).expect("piano resource reader");
        }
    }
    /// Move a retired, unused resource to the host's return queue. The caller
    /// must retain ownership under queue backpressure and destroy it off callback.
    pub fn take_retired(&mut self) -> Option<PreparedSample> {
        let slot = self.slots.iter_mut().find(|s| {
            s.entry
                .as_ref()
                .is_some_and(|e| e.retiring && e.readers == 0)
        })?;
        let entry = slot.entry.take().unwrap();
        let info = entry.sample.pcm.info();
        self.residency.owned -= 1;
        self.residency.owned_bytes -= info.frames * info.channels * 4;
        Some(entry.sample)
    }
    pub fn residency(&self) -> Residency {
        self.residency
    }
    pub fn len(&self) -> usize {
        self.residency.cached
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn bytes(&self) -> usize {
        self.residency.cached_bytes
    }
}
