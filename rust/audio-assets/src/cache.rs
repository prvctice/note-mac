//! Control-thread cache policy shared by native and web hosts. PCM ownership and
//! render readers stay in the DSP bank; this model tracks submitted operations.
use note_dsp::piano::{
    Key, SampleToken, LAYERS, MAX_RESIDENT_BYTES, MAX_RESIDENT_SAMPLES, RESOURCE_SLOTS,
};
use std::collections::VecDeque;

pub const PREPARATIONS: usize = 4;
pub const MAX_OWNED_BYTES: usize = 512 * 1024 * 1024;
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub entries: usize,
    pub cached_bytes: usize,
    pub owned_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: MAX_RESIDENT_SAMPLES,
            cached_bytes: MAX_RESIDENT_BYTES,
            owned_bytes: MAX_OWNED_BYTES,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Stopped,
    Capacity,
    NotCurrent,
    StalePlan,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyState {
    Queued,
    Loading(SampleToken),
    Publishing(SampleToken),
    Ready(SampleToken),
}
#[derive(Clone, Copy, Debug)]
struct Resource {
    token: SampleToken,
    key: Key,
    bytes: usize,
    cached: bool,
    holds: usize,
    retiring: bool,
    publishing: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallPlan {
    token: SampleToken,
    key: Key,
    bytes: usize,
    evictions: Vec<SampleToken>,
    install: bool,
}
impl InstallPlan {
    pub fn evictions(&self) -> &[SampleToken] {
        &self.evictions
    }
    pub fn can_install(&self) -> bool {
        self.install
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub cached: usize,
    pub cached_bytes: usize,
    pub owned: usize,
    pub owned_bytes: usize,
    pub preparing: usize,
    pub publishing: usize,
    pub queued: usize,
    pub holds: usize,
}
pub struct Cache {
    limits: Limits,
    keys: [Option<KeyState>; 120],
    queue: VecDeque<Key>,
    jobs: Vec<(SampleToken, Key)>,
    resources: Vec<Resource>,
    lru: VecDeque<SampleToken>,
    stopped: bool,
    generations: [u32; RESOURCE_SLOTS],
}
fn index(key: Key) -> Result<usize, Error> {
    if !key.valid() {
        return Err(Error::Invalid);
    }
    Ok(usize::from((key.root - 21) / 3) * 4 + LAYERS.iter().position(|n| *n == key.layer).unwrap())
}
pub fn file_name(key: Key) -> Result<String, Error> {
    index(key)?;
    let names = [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ];
    Ok(format!(
        "{}{}v{}.flac",
        names[usize::from(key.root % 12)],
        i16::from(key.root) / 12 - 1,
        key.layer
    ))
}
impl Cache {
    pub fn new(limits: Limits) -> Result<Self, Error> {
        if limits.entries == 0
            || limits.entries > MAX_RESIDENT_SAMPLES
            || limits.cached_bytes == 0
            || limits.cached_bytes > MAX_RESIDENT_BYTES
            || limits.owned_bytes < limits.cached_bytes
            || limits.owned_bytes > MAX_OWNED_BYTES
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            limits,
            keys: [None; 120],
            queue: VecDeque::new(),
            jobs: Vec::new(),
            resources: Vec::new(),
            lru: VecDeque::new(),
            stopped: false,
            generations: [0; RESOURCE_SLOTS],
        })
    }
    pub fn peek(&self, key: Key) -> Option<SampleToken> {
        match self.keys[index(key).ok()?] {
            Some(KeyState::Ready(token)) => Some(token),
            _ => None,
        }
    }
    /// `load` cache hits refresh LRU. The original all-ready voice fast path
    /// instead uses peek for the whole pair and then holds its tokens.
    pub fn request(&mut self, key: Key) -> Result<Option<SampleToken>, Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        let i = index(key)?;
        match self.keys[i] {
            Some(KeyState::Ready(token)) => {
                self.lru.retain(|t| *t != token);
                self.lru.push_back(token);
                Ok(Some(token))
            }
            Some(_) => Ok(None),
            None => {
                self.keys[i] = Some(KeyState::Queued);
                self.queue.push_back(key);
                Ok(None)
            }
        }
    }
    pub fn next_key(&self) -> Option<Key> {
        (!self.stopped && self.jobs.len() < PREPARATIONS)
            .then(|| self.queue.front().copied())
            .flatten()
    }
    pub fn request_urgent(&mut self, key: Key) -> Result<Option<SampleToken>, Error> {
        let result = self.request(key)?;
        if self.keys[index(key)?] == Some(KeyState::Queued) {
            self.queue.retain(|k| *k != key);
            self.queue.push_front(key);
        }
        Ok(result)
    }
    pub fn begin(&mut self, key: Key, token: SampleToken) -> Result<(), Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        let i = index(key)?;
        if self.jobs.len() >= PREPARATIONS {
            return Err(Error::Capacity);
        }
        if token.slot == 0
            || usize::from(token.slot) > RESOURCE_SLOTS
            || token.generation == 0
            || self.keys[i] != Some(KeyState::Queued)
            || self.jobs.iter().any(|(t, _)| *t == token)
            || self.resources.iter().any(|r| r.token == token)
        {
            return Err(Error::NotCurrent);
        }
        let slot = usize::from(token.slot) - 1;
        if token.generation <= self.generations[slot]
            || self.jobs.iter().any(|(t, _)| t.slot == token.slot)
            || self.resources.iter().any(|r| r.token.slot == token.slot)
        {
            return Err(Error::NotCurrent);
        }
        self.generations[slot] = token.generation;
        self.queue.retain(|k| *k != key);
        self.keys[i] = Some(KeyState::Loading(token));
        self.jobs.push((token, key));
        Ok(())
    }
    pub fn job(&self, token: SampleToken) -> Option<Key> {
        self.jobs
            .iter()
            .find_map(|(t, k)| (*t == token).then_some(*k))
    }
    pub fn fail(&mut self, token: SampleToken) -> Result<Key, Error> {
        let key = self.job(token).ok_or(Error::NotCurrent)?;
        let i = index(key)?;
        if self.keys[i] != Some(KeyState::Loading(token)) {
            return Err(Error::NotCurrent);
        }
        self.keys[i] = None;
        self.jobs.retain(|(t, _)| *t != token);
        Ok(key)
    }
    pub fn plan(&self, token: SampleToken, bytes: usize) -> Result<InstallPlan, Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        let key = self.job(token).ok_or(Error::NotCurrent)?;
        if self.resource(token).is_some() {
            return Err(Error::NotCurrent);
        }
        if bytes == 0 || bytes > self.limits.cached_bytes {
            return Err(Error::Capacity);
        }
        let s = self.snapshot();
        let install = s
            .owned_bytes
            .checked_add(bytes)
            .is_some_and(|n| n <= self.limits.owned_bytes);
        let mut count = s.cached;
        let mut cached = s.cached_bytes;
        let mut potential = 0;
        let mut evictions = Vec::new();
        for token in &self.lru {
            if count < self.limits.entries
                && cached + bytes <= self.limits.cached_bytes
                && (install || s.owned_bytes + bytes - potential <= self.limits.owned_bytes)
            {
                break;
            }
            let resource = self.resource(*token).ok_or(Error::NotCurrent)?;
            if resource.publishing {
                continue;
            }
            count -= 1;
            cached -= resource.bytes;
            if resource.holds == 0 {
                potential += resource.bytes;
            }
            evictions.push(*token);
        }
        Ok(InstallPlan {
            token,
            key,
            bytes,
            evictions,
            install: install
                && count < self.limits.entries
                && cached + bytes <= self.limits.cached_bytes,
        })
    }
    pub fn commit(&mut self, plan: InstallPlan) -> Result<(), Error> {
        self.apply(plan, false)
    }
    /// Account an asynchronous publication before sending it. Its memory and
    /// cache slot are reserved, but neither peek nor pending voices see it ready.
    pub fn reserve_publication(&mut self, plan: InstallPlan) -> Result<(), Error> {
        if !plan.install {
            return Err(Error::Capacity);
        }
        self.apply(plan, true)
    }
    fn apply(&mut self, plan: InstallPlan, publishing: bool) -> Result<(), Error> {
        if self.plan(plan.token, plan.bytes)? != plan {
            return Err(Error::StalePlan);
        }
        for token in plan.evictions {
            let i = self
                .resources
                .iter()
                .position(|r| r.token == token)
                .ok_or(Error::NotCurrent)?;
            let resource = &mut self.resources[i];
            resource.cached = false;
            let key = index(resource.key)?;
            if self.keys[key] == Some(KeyState::Ready(token)) {
                self.keys[key] = None;
            }
            self.lru.retain(|t| *t != token);
        }
        if plan.install {
            if !publishing {
                self.jobs.retain(|(t, _)| *t != plan.token);
            }
            self.keys[index(plan.key)?] = Some(if publishing {
                KeyState::Publishing(plan.token)
            } else {
                KeyState::Ready(plan.token)
            });
            self.resources.push(Resource {
                token: plan.token,
                key: plan.key,
                bytes: plan.bytes,
                cached: true,
                holds: 0,
                retiring: false,
                publishing,
            });
            self.lru.push_back(plan.token);
        }
        Ok(())
    }
    pub fn confirm_publication(&mut self, token: SampleToken) -> Result<(), Error> {
        let i = self
            .resources
            .iter()
            .position(|r| r.token == token && r.publishing)
            .ok_or(Error::NotCurrent)?;
        let key = index(self.resources[i].key)?;
        if self.keys[key] != Some(KeyState::Publishing(token)) {
            return Err(Error::NotCurrent);
        }
        self.resources[i].publishing = false;
        self.jobs.retain(|(t, _)| *t != token);
        self.keys[key] = if self.stopped {
            None
        } else {
            Some(KeyState::Ready(token))
        };
        if !self.stopped {
            self.lru.retain(|t| *t != token);
            self.lru.push_back(token);
        }
        Ok(())
    }
    /// Only confirmed non-delivery/refusal permits retry with this reservation.
    /// Evictions already queued before the publication remain in force.
    pub fn refuse_publication(&mut self, token: SampleToken) -> Result<(), Error> {
        let i = self
            .resources
            .iter()
            .position(|r| r.token == token && r.publishing)
            .ok_or(Error::NotCurrent)?;
        let key = index(self.resources[i].key)?;
        if self.keys[key] != Some(KeyState::Publishing(token)) {
            return Err(Error::NotCurrent);
        }
        self.resources.remove(i);
        self.lru.retain(|t| *t != token);
        self.keys[key] = Some(KeyState::Loading(token));
        Ok(())
    }
    fn resource(&self, token: SampleToken) -> Option<&Resource> {
        self.resources.iter().find(|r| r.token == token)
    }
    pub fn hold(&mut self, token: SampleToken) -> Result<(), Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        let r = self
            .resources
            .iter_mut()
            .find(|r| r.token == token && !r.retiring && !r.publishing)
            .ok_or(Error::NotCurrent)?;
        r.holds = r.holds.checked_add(1).ok_or(Error::Capacity)?;
        Ok(())
    }
    pub fn release(&mut self, token: SampleToken) -> Result<(), Error> {
        let r = self
            .resources
            .iter_mut()
            .find(|r| r.token == token)
            .ok_or(Error::NotCurrent)?;
        r.holds = r.holds.checked_sub(1).ok_or(Error::NotCurrent)?;
        Ok(())
    }
    pub fn retire_candidates(&self) -> impl Iterator<Item = SampleToken> + '_ {
        self.resources
            .iter()
            .filter(|r| !r.cached && r.holds == 0 && !r.retiring && !r.publishing)
            .map(|r| r.token)
    }
    pub fn mark_retiring(&mut self, token: SampleToken) -> Result<(), Error> {
        let r = self
            .resources
            .iter_mut()
            .find(|r| r.token == token && !r.cached && r.holds == 0 && !r.retiring && !r.publishing)
            .ok_or(Error::NotCurrent)?;
        r.retiring = true;
        Ok(())
    }
    pub fn returned(&mut self, token: SampleToken) -> Result<(), Error> {
        let i = self
            .resources
            .iter()
            .position(|r| r.token == token && r.retiring && r.holds == 0 && !r.publishing)
            .ok_or(Error::NotCurrent)?;
        self.resources.remove(i);
        Ok(())
    }
    pub fn close(&mut self) {
        self.stopped = true;
        self.queue.clear();
        self.lru.clear();
        for state in &mut self.keys {
            if !matches!(state, Some(KeyState::Loading(_) | KeyState::Publishing(_))) {
                *state = None;
            }
        }
        for resource in &mut self.resources {
            resource.cached = false;
        }
    }
    /// Fault teardown only: the host must first destroy its renderer and
    /// discard both ownership queues. Dispatched preparation jobs still settle
    /// through fail; this does not manufacture successful sample returns.
    pub fn renderer_dropped(&mut self) -> Result<usize, Error> {
        if !self.stopped || self.resources.iter().any(|r| r.holds != 0) {
            return Err(Error::Invalid);
        }
        let count = self.resources.len();
        for state in &mut self.keys {
            if let Some(KeyState::Publishing(token)) = *state {
                *state = Some(KeyState::Loading(token));
            }
        }
        self.resources.clear();
        Ok(count)
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            cached: self.resources.iter().filter(|r| r.cached).count(),
            cached_bytes: self
                .resources
                .iter()
                .filter(|r| r.cached)
                .map(|r| r.bytes)
                .sum(),
            owned: self.resources.len(),
            owned_bytes: self.resources.iter().map(|r| r.bytes).sum(),
            preparing: self.jobs.len(),
            publishing: self.resources.iter().filter(|r| r.publishing).count(),
            queued: self.queue.len(),
            holds: self.resources.iter().map(|r| r.holds).sum(),
        }
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
