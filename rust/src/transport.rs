//! Audio-clock transport shared by the web host and a future native host.
//!
//! The queue contains no callbacks, clocks or audio objects. A host drains one
//! event ID at a time, performs its side effect, then asks again. This preserves
//! reentrant scheduling without holding a Rust borrow across host code.
use std::cell::RefCell;
use std::collections::BTreeMap;

pub const TIMING: [f64; 7] = [0.1, 25.0, 0.012, 0.002, 0.5, 0.05, 0.12];
pub const TEMPO_MIN: f64 = 40.0;
pub const TEMPO_MAX: f64 = 220.0;

pub fn clamp_tempo(bpm: f64) -> f64 {
    if bpm.is_nan() {
        f64::NAN
    } else {
        bpm.clamp(TEMPO_MIN, TEMPO_MAX)
    }
}
pub fn should_prebuild(now: f64, at: Option<f64>) -> bool {
    at.is_some_and(|at| at > now + TIMING[3])
}
pub fn stop_built_voice(built: bool, accepted: bool) -> bool {
    built && !accepted
}
pub fn is_due(when: f64, now: f64) -> bool {
    when <= now
}
/// When a voice built ahead for a note at `when` starts, the clock now at
/// `now`: at `when`, but never sooner than the lead every immediate start
/// keeps (`TIMING[2]`: the renderer may already be a callback past `now`
/// when the start arrives; a start in its past plays late, counted). The
/// desktop host adds what its callback can still render before it takes
/// the start (`note_native_audio::control::start_lead`).
/// A note scheduled within the lead (a loop's first pass after Finish)
/// sounds a few milliseconds late instead. Both hosts' rule (the desktop
/// host's `prebuilt_start`, the web session's song notes).
pub fn prebuilt_start(when: f64, now: f64) -> f64 {
    when.max(now + TIMING[2])
}
/// The drum machine's hits, as a transport owner.
pub const DRUM_PATTERN: &str = "drums";
/// The transport owner a bus note is scheduled under: `player`, `demo`,
/// `loop` (the song, no track), `loop:<track>` (a track of the song),
/// `drums`, `bass`. A cancel reaches every owner under its name (`loop` cancels
/// every track's, [`Owner::owns`]). Both hosts' rule (the desktop host's
/// `schedule`, the web session's song notes).
pub fn note_owner(owner: crate::note_bus::Owner) -> Owner {
    use crate::note_bus::Owner as Bus;
    match owner {
        Bus::Player => Owner::from("player"),
        Bus::Demo => Owner::from("demo"),
        Bus::Loop(None) => Owner::from("loop"),
        Bus::Loop(Some(track)) => {
            // "loop:<track>", written in place (no formatting allocation).
            let mut name = Owner::from("loop:");
            let mut digits = [0u16; 10];
            let mut n = track;
            let mut count = 0;
            loop {
                digits[count] = b'0' as u16 + (n % 10) as u16;
                count += 1;
                n /= 10;
                if n == 0 {
                    break;
                }
            }
            for unit in digits[..count].iter().rev() {
                name.push(*unit);
            }
            name
        }
        Bus::Drums => Owner::from(DRUM_PATTERN),
        Bus::Bass => Owner::from("bass"),
    }
}

/// Owner names up to this many UTF-16 units are kept inline (every name the
/// hosts make: `player`, `demo`, `loop:<track>`, `drums`, the drum lights);
/// a longer one (a browser page may name any owner) is kept on the heap.
const OWNER_INLINE: usize = 22;
#[derive(Clone)]
enum Units {
    Inline(u8, [u16; OWNER_INLINE]),
    Heap(Vec<u16>),
}

/// UTF-16 preserves browser owner names exactly, including colon-delimited
/// scopes. Native callers normally construct names with `Owner::from("loop:0")`.
/// A name of up to `OWNER_INLINE` units allocates nothing.
#[derive(Clone)]
pub struct Owner(Units);
impl Default for Owner {
    fn default() -> Self {
        Self(Units::Inline(0, [0; OWNER_INLINE]))
    }
}
impl PartialEq for Owner {
    fn eq(&self, other: &Self) -> bool {
        self.units() == other.units()
    }
}
impl Eq for Owner {}
impl std::fmt::Debug for Owner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Owner").field(&self.units()).finish()
    }
}
impl From<&str> for Owner {
    fn from(value: &str) -> Self {
        let mut owner = Self::default();
        for unit in value.encode_utf16() {
            owner.push(unit);
        }
        owner
    }
}
impl Owner {
    fn units(&self) -> &[u16] {
        match &self.0 {
            Units::Inline(len, units) => &units[..usize::from(*len)],
            Units::Heap(units) => units,
        }
    }
    fn push(&mut self, unit: u16) {
        match &mut self.0 {
            Units::Inline(len, units) if usize::from(*len) < OWNER_INLINE => {
                units[usize::from(*len)] = unit;
                *len += 1;
            }
            Units::Inline(len, units) => {
                let mut heap = units[..usize::from(*len)].to_vec();
                heap.push(unit);
                self.0 = Units::Heap(heap);
            }
            Units::Heap(units) => units.push(unit),
        }
    }
    pub fn owns(&self, other: &Self) -> bool {
        let (mine, theirs) = (self.units(), other.units());
        theirs == mine || (theirs.starts_with(mine) && theirs.get(mine.len()) == Some(&58))
    }
}

/// One queued event. `serial` is unique per `add`: the entry's identity
/// (what an `Rc` gave it before: an id added twice is two entries).
#[derive(Clone, Debug)]
struct Entry {
    id: u32,
    when: f64,
    owner: Owner,
    serial: u64,
}
/// A list of entries, shared by the queue (its current list) and the
/// cancellations that captured it (`refs` holders); free at 0, its storage
/// kept for the next list. What `Rc<RefCell<Vec<Rc<Entry>>>>` was, in
/// storage made ahead.
struct List {
    refs: usize,
    entries: Vec<Entry>,
}
struct Cancellation {
    token: u32,
    source: usize,
    length: usize,
    index: usize,
    /// A list of its own (held once).
    kept: usize,
    scope: Owner,
}

/// Entries one list holds before it grows (an allocation): a song's notes
/// and key-ups queued ahead of their moment are those inside the looper's
/// lookahead (`TIMING[0]`, 0.1 s) on every track, at most a few dozen even
/// in a dense song; a list at capacity grows exactly as a `Vec` did, so
/// nothing is ever refused.
pub const QUEUE_CAPACITY: usize = 512;
/// Lists made ahead: the queue's and one cancellation's (a cancellation
/// inside a cancellation's callback, the browser adapter's reentrancy, makes
/// another).
const LISTS: usize = 2;
/// Cancellations under way at once made ahead (they nest only reentrantly).
const CANCELLATIONS: usize = 4;

/// The transport queue. Every list, the live index and the cancellations
/// keep their storage between uses: with fewer than [`QUEUE_CAPACITY`]
/// entries queued and no reentrant cancellation, nothing here allocates
/// (`add`, `pop_due`, `begin_cancel`, `next_cancelled`, `contains`).
pub struct TransportQueue {
    lists: Vec<List>,
    /// The queue's list (one of `lists`).
    current: usize,
    /// Each id's latest entry (`serial`), as the map of weak references was.
    live: Vec<(u32, u64)>,
    cancellations: Vec<Cancellation>,
    next_cancel: u32,
    next_serial: u64,
}
impl Default for TransportQueue {
    fn default() -> Self {
        Self::with_capacity(QUEUE_CAPACITY)
    }
}
impl TransportQueue {
    /// A queue whose lists hold `entries` before growing.
    pub fn with_capacity(entries: usize) -> Self {
        let mut lists = Vec::with_capacity(LISTS + 2);
        for n in 0..LISTS {
            lists.push(List {
                refs: usize::from(n == 0),
                entries: Vec::with_capacity(entries),
            });
        }
        Self {
            lists,
            current: 0,
            live: Vec::with_capacity(entries),
            cancellations: Vec::with_capacity(CANCELLATIONS),
            next_cancel: 0,
            next_serial: 0,
        }
    }
    /// A free list (one holder), made if none is free.
    fn take_list(&mut self) -> usize {
        if let Some(n) = self.lists.iter().position(|l| l.refs == 0) {
            self.lists[n].refs = 1;
            n
        } else {
            let capacity = self.lists[self.current].entries.capacity();
            self.lists.push(List {
                refs: 1,
                entries: Vec::with_capacity(capacity),
            });
            self.lists.len() - 1
        }
    }
    /// One holder lets list `n` go; the last empties it (its storage kept).
    fn drop_list(&mut self, n: usize) {
        let list = &mut self.lists[n];
        list.refs -= 1;
        if list.refs == 0 {
            list.entries.clear();
        }
    }
    /// Insert before asking the host clock for `now`: even the clock may reenter
    /// a web host. Then `is_due(when, now)` selects an immediate drain or a timer.
    pub fn add(&mut self, id: u32, when: f64, owner: Owner) {
        self.next_serial += 1;
        let serial = self.next_serial;
        match self.live.iter_mut().find(|(n, _)| *n == id) {
            Some(live) => live.1 = serial,
            None => self.live.push((id, serial)),
        }
        let entries = &mut self.lists[self.current].entries;
        let mut index = entries.len();
        while index > 0 && entries[index - 1].when > when {
            index -= 1;
        }
        entries.insert(
            index,
            Entry {
                id,
                when,
                owner,
                serial,
            },
        );
    }
    pub fn pop_due(&mut self, until: f64) -> Option<u32> {
        let entries = &mut self.lists[self.current].entries;
        let id = if entries.first().is_some_and(|entry| entry.when <= until) {
            Some(entries.remove(0).id)
        } else {
            None
        };
        if let Some(id) = id {
            self.contains(id);
        }
        id
    }
    pub fn len(&self) -> usize {
        self.lists[self.current].entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Whether the entry `serial` is still held: by a list someone holds
    /// (the queue's, a cancellation's source) or a cancellation's kept list.
    fn held(&self, serial: u64) -> bool {
        self.lists
            .iter()
            .any(|l| l.refs > 0 && l.entries.iter().any(|e| e.serial == serial))
    }
    /// Includes entries still referenced by a reentrant cancellation. The host
    /// can release callback metadata only after this returns false.
    pub fn contains(&mut self, id: u32) -> bool {
        let Some(n) = self.live.iter().position(|(i, _)| *i == id) else {
            return false;
        };
        let live = self.held(self.live[n].1);
        if !live {
            self.live.swap_remove(n);
        }
        live
    }
    /// Call only after draining all owners through the cancellation time.
    pub fn begin_cancel(&mut self, scope: Owner) -> u32 {
        self.next_cancel = self
            .next_cancel
            .checked_add(1)
            .expect("cancellation ID exhausted");
        let token = self.next_cancel;
        let source = self.current;
        self.lists[source].refs += 1;
        let kept = self.take_list();
        self.cancellations.push(Cancellation {
            token,
            source,
            length: self.len(),
            index: 0,
            kept,
            scope,
        });
        token
    }
    /// Mirrors the existing Array.filter boundary: captured length, live source
    /// indices, final replacement. A drop callback may add, drain or cancel
    /// recursively, including the old implementation's unusual insertion edge.
    pub fn next_cancelled(&mut self, token: u32) -> Option<u32> {
        let c = self.cancellations.iter().position(|c| c.token == token)?;
        loop {
            let cancellation = &mut self.cancellations[c];
            if cancellation.index >= cancellation.length {
                break;
            }
            let entry = self.lists[cancellation.source]
                .entries
                .get(cancellation.index)
                .cloned();
            cancellation.index += 1;
            if let Some(entry) = entry {
                if cancellation.scope.owns(&entry.owner) {
                    return Some(entry.id);
                }
                let kept = cancellation.kept;
                self.lists[kept].entries.push(entry);
            }
        }
        // The filter commits: its kept list becomes the queue's.
        let cancellation = self.cancellations.remove(c);
        let previous = self.current;
        self.current = cancellation.kept;
        self.drop_list(previous);
        self.drop_list(cancellation.source);
        self.prune();
        None
    }
    /// A host operation such as clearing a timer threw. The original filter
    /// never committed, so discard only its cursor, leaving the live queue alone.
    pub fn abort_cancel(&mut self, token: u32) {
        if let Some(c) = self.cancellations.iter().position(|c| c.token == token) {
            let cancellation = self.cancellations.remove(c);
            self.drop_list(cancellation.kept);
            self.drop_list(cancellation.source);
        }
        self.prune();
    }
    fn prune(&mut self) {
        let mut n = 0;
        while n < self.live.len() {
            if self.held(self.live[n].1) {
                n += 1;
            } else {
                self.live.swap_remove(n);
            }
        }
    }
}

// The web ABI is an adapter over the public Rust type above. Numeric handles
// avoid exposing pointers or retaining any borrow while JavaScript runs.
#[derive(Default)]
struct WebQueue {
    queue: TransportQueue,
    owners: Vec<Owner>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    queues: BTreeMap<u32, WebQueue>,
}
thread_local! { static QUEUES: RefCell<Registry> = RefCell::new(Registry::default()); }
fn with_queue<R: Default>(handle: u32, f: impl FnOnce(&mut WebQueue) -> R) -> R {
    QUEUES.with(|registry| {
        registry
            .borrow_mut()
            .queues
            .get_mut(&handle)
            .map(f)
            .unwrap_or_default()
    })
}
#[no_mangle]
pub extern "C" fn note_transport_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_transport_timing(index: u32) -> f64 {
    TIMING.get(index as usize).copied().unwrap_or(f64::NAN)
}
#[no_mangle]
pub extern "C" fn note_transport_clamp_tempo(bpm: f64) -> f64 {
    clamp_tempo(bpm)
}
#[no_mangle]
pub extern "C" fn note_transport_prebuild(now: f64, at: f64, present: u32) -> u32 {
    u32::from(should_prebuild(now, (present != 0).then_some(at)))
}
#[no_mangle]
pub extern "C" fn note_transport_stop_built(built: u32, accepted: u32) -> u32 {
    u32::from(stop_built_voice(built != 0, accepted != 0))
}
#[no_mangle]
pub extern "C" fn note_transport_delay(when: f64, now: f64) -> f64 {
    (when - now) * 1000.0
}
#[no_mangle]
pub extern "C" fn note_transport_is_due(when: f64, now: f64) -> u32 {
    u32::from(is_due(when, now))
}
#[no_mangle]
pub extern "C" fn note_transport_new() -> u32 {
    QUEUES.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.next = registry.next.checked_add(1).expect("queue ID exhausted");
        let id = registry.next;
        registry.queues.insert(id, WebQueue::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_transport_free(handle: u32) {
    QUEUES.with(|registry| {
        registry.borrow_mut().queues.remove(&handle);
    });
}
#[no_mangle]
pub extern "C" fn note_transport_live_queues() -> u32 {
    QUEUES.with(|registry| registry.borrow().queues.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_transport_owner_new(handle: u32) -> u32 {
    with_queue(handle, |state| {
        state.owners.push(Owner::default());
        state.owners.len() as u32
    })
}
#[no_mangle]
pub extern "C" fn note_transport_owner_push(handle: u32, owner: u32, unit: u32) {
    with_queue(handle, |state| {
        if let Some(owner) = state.owners.get_mut(owner.wrapping_sub(1) as usize) {
            owner.push(unit as u16);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_transport_add(handle: u32, id: u32, when: f64, owner: u32) {
    with_queue(handle, |state| {
        if let Some(owner) = state.owners.get(owner.wrapping_sub(1) as usize).cloned() {
            state.queue.add(id, when, owner);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_transport_pop_due(handle: u32, until: f64) -> u32 {
    with_queue(handle, |state| state.queue.pop_due(until).unwrap_or(0))
}
#[no_mangle]
pub extern "C" fn note_transport_cancel_begin(handle: u32, owner: u32) -> u32 {
    with_queue(handle, |state| {
        state
            .owners
            .get(owner.wrapping_sub(1) as usize)
            .cloned()
            .map(|owner| state.queue.begin_cancel(owner))
            .unwrap_or_default()
    })
}
#[no_mangle]
pub extern "C" fn note_transport_cancel_next(handle: u32, token: u32) -> u32 {
    with_queue(handle, |state| {
        state.queue.next_cancelled(token).unwrap_or(0)
    })
}
#[no_mangle]
pub extern "C" fn note_transport_cancel_abort(handle: u32, token: u32) {
    with_queue(handle, |state| state.queue.abort_cancel(token));
}
#[no_mangle]
pub extern "C" fn note_transport_size(handle: u32) -> u32 {
    with_queue(handle, |state| state.queue.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_transport_contains(handle: u32, id: u32) -> u32 {
    with_queue(handle, |state| u32::from(state.queue.contains(id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_order_and_reentrant_due() {
        let mut q = TransportQueue::default();
        q.add(1, 1.0, "demo".into());
        q.add(2, 1.0, "loop:0".into());
        q.add(3, 0.5, "demo".into());
        assert_eq!(q.pop_due(1.0), Some(3));
        q.add(4, 0.75, "player".into());
        assert_eq!(q.pop_due(1.0), Some(4));
        assert_eq!(q.pop_due(1.0), Some(1));
        assert_eq!(q.pop_due(1.0), Some(2));
        assert!(q.is_empty());
        assert!(q.live.is_empty());
        assert!(!q.contains(1));
    }
    #[test]
    fn cancellation_preserves_scopes_and_filter_reentrancy() {
        let mut q = TransportQueue::default();
        q.add(1, 1.0, "demo".into());
        q.add(2, 3.0, "keep".into());
        let cancel = q.begin_cancel("demo".into());
        assert_eq!(q.next_cancelled(cancel), Some(1));
        q.add(3, 2.0, "other".into()); // A drop callback inserts before keep.
        assert_eq!(q.next_cancelled(cancel), None);
        assert_eq!(q.len(), 1);
        assert_eq!(q.pop_due(4.0), Some(3));
        assert!(Owner::from("loop").owns(&Owner::from("loop:1:voice")));
        assert!(!Owner::from("loop:1").owns(&Owner::from("loop:10")));
        assert!(!Owner::from("loop").owns(&Owner::from("looper")));
    }
    #[test]
    fn limits_and_voice_adoption() {
        assert_eq!(clamp_tempo(1.0), 40.0);
        assert_eq!(clamp_tempo(1000.0), 220.0);
        assert!(clamp_tempo(f64::NAN).is_nan());
        assert!(!should_prebuild(0.0, None));
        assert!(!should_prebuild(0.0, Some(0.002)));
        assert!(should_prebuild(0.0, Some(0.0021)));
        assert!(!should_prebuild(0.0, Some(f64::NAN)));
        assert!(stop_built_voice(true, false));
        assert!(!stop_built_voice(true, true));
        assert_eq!(prebuilt_start(1.0, 0.5), 1.0);
        assert_eq!(prebuilt_start(1.0, 0.995), 0.995 + TIMING[2]);
    }
    /// The queue before its storage was made ahead (`Rc` entries, a shared
    /// `Rc` list, maps of weak references), kept to hold the new one to it.
    mod reference {
        use super::Owner;
        use std::cell::RefCell;
        use std::collections::BTreeMap;
        use std::rc::{Rc, Weak};
        struct Entry {
            id: u32,
            when: f64,
            owner: Owner,
        }
        type Entries = Rc<RefCell<Vec<Rc<Entry>>>>;
        struct Cancellation {
            source: Entries,
            length: usize,
            index: usize,
            kept: Vec<Rc<Entry>>,
            scope: Owner,
        }
        #[derive(Default)]
        pub struct Queue {
            entries: Entries,
            live: BTreeMap<u32, Weak<Entry>>,
            cancellations: BTreeMap<u32, Cancellation>,
            next_cancel: u32,
        }
        impl Queue {
            pub fn add(&mut self, id: u32, when: f64, owner: Owner) {
                let entry = Rc::new(Entry { id, when, owner });
                self.live.insert(id, Rc::downgrade(&entry));
                let mut entries = self.entries.borrow_mut();
                let mut index = entries.len();
                while index > 0 && entries[index - 1].when > when {
                    index -= 1;
                }
                entries.insert(index, entry);
            }
            pub fn pop_due(&mut self, until: f64) -> Option<u32> {
                let mut entries = self.entries.borrow_mut();
                let id = if entries.first().is_some_and(|e| e.when <= until) {
                    Some(entries.remove(0).id)
                } else {
                    None
                };
                drop(entries);
                if let Some(id) = id {
                    self.contains(id);
                }
                id
            }
            pub fn len(&self) -> usize {
                self.entries.borrow().len()
            }
            pub fn contains(&mut self, id: u32) -> bool {
                let live = self.live.get(&id).is_some_and(|e| e.strong_count() != 0);
                if !live {
                    self.live.remove(&id);
                }
                live
            }
            pub fn begin_cancel(&mut self, scope: Owner) -> u32 {
                self.next_cancel += 1;
                let id = self.next_cancel;
                let c = Cancellation {
                    source: self.entries.clone(),
                    length: self.len(),
                    index: 0,
                    kept: Vec::new(),
                    scope,
                };
                self.cancellations.insert(id, c);
                id
            }
            pub fn next_cancelled(&mut self, token: u32) -> Option<u32> {
                let mut c = self.cancellations.remove(&token)?;
                while c.index < c.length {
                    let entry = c.source.borrow().get(c.index).cloned();
                    c.index += 1;
                    if let Some(entry) = entry {
                        if c.scope.owns(&entry.owner) {
                            let id = entry.id;
                            self.cancellations.insert(token, c);
                            return Some(id);
                        }
                        c.kept.push(entry);
                    }
                }
                self.entries = Rc::new(RefCell::new(std::mem::take(&mut c.kept)));
                drop(c);
                self.live.retain(|_, e| e.strong_count() != 0);
                None
            }
            pub fn abort_cancel(&mut self, token: u32) {
                self.cancellations.remove(&token);
                self.live.retain(|_, e| e.strong_count() != 0);
            }
            pub fn live(&self) -> usize {
                self.live.len()
            }
        }
    }
    /// Random interleavings of every operation (ids reused, owners nested
    /// by scope, cancellations nested and aborted, adds and drains inside a
    /// cancellation, as the browser adapter's callbacks may): the queue with
    /// its storage made ahead answers exactly as the one it replaced.
    #[test]
    fn storage_made_ahead_answers_as_the_queue_it_replaced() {
        let owners = [
            "loop", "loop:0", "loop:1", "loop:10", "demo", "drums", "player",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..300 {
            let mut a = TransportQueue::with_capacity(4);
            let mut b = reference::Queue::default();
            let mut tokens: Vec<u32> = Vec::new();
            for _ in 0..200 {
                match next(10) {
                    0..=3 => {
                        let (id, when) = (next(12) as u32 + 1, next(8) as f64 * 0.25);
                        let owner = Owner::from(owners[next(7) as usize]);
                        a.add(id, when, owner.clone());
                        b.add(id, when, owner);
                    }
                    4 => {
                        let until = next(8) as f64 * 0.25;
                        assert_eq!(a.pop_due(until), b.pop_due(until));
                    }
                    5 => {
                        let id = next(14) as u32;
                        assert_eq!(a.contains(id), b.contains(id));
                    }
                    6 => {
                        let scope = Owner::from(owners[next(7) as usize]);
                        let t = a.begin_cancel(scope.clone());
                        assert_eq!(t, b.begin_cancel(scope));
                        tokens.push(t);
                    }
                    7 | 8 if !tokens.is_empty() => {
                        let t = tokens[next(tokens.len() as u64) as usize];
                        let (x, y) = (a.next_cancelled(t), b.next_cancelled(t));
                        assert_eq!(x, y);
                        if x.is_none() {
                            tokens.retain(|k| *k != t);
                        }
                    }
                    9 if !tokens.is_empty() => {
                        let t = tokens.remove(next(tokens.len() as u64) as usize);
                        a.abort_cancel(t);
                        b.abort_cancel(t);
                    }
                    _ => {}
                }
                assert_eq!(a.len(), b.len());
                assert_eq!(a.live.len(), b.live());
            }
            while let Some(t) = tokens.pop() {
                while let Some(id) = b.next_cancelled(t) {
                    assert_eq!(a.next_cancelled(t), Some(id));
                }
                assert_eq!(a.next_cancelled(t), None);
            }
            loop {
                let (x, y) = (a.pop_due(f64::MAX), b.pop_due(f64::MAX));
                assert_eq!(x, y);
                if x.is_none() {
                    break;
                }
            }
            for id in 0..14 {
                assert_eq!(a.contains(id), b.contains(id));
            }
        }
    }
    #[test]
    fn owners_compare_by_their_units_inline_or_not() {
        let long = "a-page-may-name-any-owner-it-likes:3";
        assert_eq!(Owner::from(long), Owner::from(long));
        assert!(Owner::from("a-page-may-name-any-owner-it-likes").owns(&Owner::from(long)));
        assert_ne!(Owner::from(long), Owner::from("loop:3"));
        for t in [0, 7, 10, 255, u32::MAX] {
            use crate::note_bus::Owner as Bus;
            assert_eq!(
                note_owner(Bus::Loop(Some(t))),
                Owner::from(format!("loop:{t}").as_str())
            );
        }
        assert_eq!(
            format!("{:?}", Owner::from("demo")),
            format!("Owner({:?})", "demo".encode_utf16().collect::<Vec<u16>>())
        );
    }
    #[test]
    fn bus_notes_are_owned_by_their_track_under_the_song() {
        use crate::note_bus::Owner as Bus;
        assert_eq!(note_owner(Bus::Loop(Some(2))), Owner::from("loop:2"));
        assert_eq!(note_owner(Bus::Player), Owner::from("player"));
        assert_eq!(note_owner(Bus::Drums), Owner::from("drums"));
        assert!(Owner::from("loop").owns(&note_owner(Bus::Loop(Some(3)))));
        assert!(!Owner::from("loop").owns(&note_owner(Bus::Drums)));
    }
}
