//! The one model of held notes: which keys are down on one input layer, in
//! press order, and (for a MIDI keyboard) whether the sustain pedal holds
//! notes whose keys are already up.
//!
//! Every input layer (pointer keys, focused keys, computer keys, the canvas,
//! a MIDI keyboard, a scene's voice bank) keeps one [`HeldNotes`] registry
//! keyed by its own identity (a pointer id, a key element, a binding, a raw
//! MIDI key). It owns no sound: the note bus owns voices. Each layer changes
//! its registry only through [`HeldNotes::apply`], so the rules live in one
//! place:
//!
//! - a press of a key already down replaces its value and keeps its place
//!   (and its [`Ticket`]), as a JavaScript `Map.set` does;
//! - a release always removes the key's entry, whether or not the press
//!   produced a sounding note. A key whose note normalized to nothing can
//!   therefore never stay down;
//! - a release by ticket removes the entry only if that very press still
//!   holds the key, so a stale release can never end a newer press;
//! - forgetting says which state it clears ([`Forget`]): the notes, or the
//!   notes and the pedal.
//!
//! The pedal is input state ([`Pedal`]), kept apart from note state: it
//! describes the player's foot, and only a reset that loses the device
//! ([`Forget::NotesAndPedal`]) forgets it.

/// Key identity for a registry: JavaScript `Map` key equality
/// (SameValueZero) for numbers, plain equality otherwise.
pub trait NoteKey: Clone {
    fn same(&self, other: &Self) -> bool;
    /// The form a key is stored in (`-0` is stored as `0`, as a `Map` does).
    fn canonical(self) -> Self {
        self
    }
}
impl NoteKey for f64 {
    fn same(&self, other: &Self) -> bool {
        self == other || (self.is_nan() && other.is_nan())
    }
    fn canonical(self) -> Self {
        if self == 0.0 {
            0.0
        } else {
            self
        }
    }
}
macro_rules! exact_keys {
    ($($t:ty),*) => {$(
        impl NoteKey for $t {
            fn same(&self, other: &Self) -> bool {
                self == other
            }
        }
    )*};
}
exact_keys!(u8, u32, u64, usize);

/// One press of one key: its place in press order and its identity. A key
/// pressed again while down keeps its ticket; a key released and pressed
/// again gets a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Ticket(pub u64);

/// The registry cannot issue another ticket (2^64 presses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exhausted;

/// What a reset clears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forget {
    /// The held notes only. The pedal stays as the player's foot left it.
    Notes,
    /// The held notes and the pedal: the device that held them is gone.
    NotesAndPedal,
}

/// The sustain pedal, as the player's foot holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Pedal {
    #[default]
    Up,
    Down,
}
impl Pedal {
    /// MIDI CC64: a value of 64 or more holds the pedal down.
    pub fn from_cc(value: f64) -> Self {
        if value >= 64.0 {
            Self::Down
        } else {
            Self::Up
        }
    }
    pub fn is_down(self) -> bool {
        self == Self::Down
    }
}

/// One change to a registry. [`HeldNotes::apply`] is the only writer.
#[derive(Clone, Debug, PartialEq)]
pub enum Change<K, V> {
    /// `key` went down holding `value`.
    Press { key: K, value: V },
    /// `key` went up.
    Release(K),
    /// The press with this ticket ended (a no-op if a later press, or no
    /// press, holds its key now).
    ReleaseTicket(Ticket),
    /// Every key is forgotten without a release.
    Clear,
}

/// What [`HeldNotes::apply`] did.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome<V> {
    /// A new press of a key that was up.
    Pressed(Ticket),
    /// The key was already down: its value was replaced in place.
    Replaced { ticket: Ticket, previous: V },
    /// The key's entry was removed; this is what it held.
    Released { ticket: Ticket, value: V },
    /// Nothing held that key (or that ticket).
    NotHeld,
    /// Every entry was forgotten; these are what they held, in press order.
    Cleared(Vec<V>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry<K, V> {
    pub ticket: Ticket,
    pub key: K,
    pub value: V,
}

/// The keys down on one input layer, in press order.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldNotes<K, V> {
    issued: u64,
    entries: Vec<Entry<K, V>>,
}
impl<K, V> Default for HeldNotes<K, V> {
    fn default() -> Self {
        Self {
            issued: 0,
            entries: Vec::new(),
        }
    }
}
impl<K: NoteKey, V: Clone> HeldNotes<K, V> {
    pub fn new() -> Self {
        Self::default()
    }
    /// A registry holding `keys` keys before its storage grows.
    pub fn with_capacity(keys: usize) -> Self {
        Self {
            issued: 0,
            entries: Vec::with_capacity(keys),
        }
    }
    /// The only transition function.
    pub fn apply(&mut self, change: Change<K, V>) -> Result<Outcome<V>, Exhausted> {
        Ok(match change {
            Change::Press { key, value } => {
                let key = key.canonical();
                if let Some(entry) = self.entries.iter_mut().find(|e| e.key.same(&key)) {
                    let previous = std::mem::replace(&mut entry.value, value);
                    Outcome::Replaced {
                        ticket: entry.ticket,
                        previous,
                    }
                } else {
                    self.issued = self.issued.checked_add(1).ok_or(Exhausted)?;
                    let ticket = Ticket(self.issued);
                    self.entries.push(Entry { ticket, key, value });
                    Outcome::Pressed(ticket)
                }
            }
            Change::Release(key) => match self.entries.iter().position(|e| e.key.same(&key)) {
                Some(index) => {
                    let Entry { ticket, value, .. } = self.entries.remove(index);
                    Outcome::Released { ticket, value }
                }
                None => Outcome::NotHeld,
            },
            Change::ReleaseTicket(ticket) => {
                match self.entries.iter().position(|e| e.ticket == ticket) {
                    Some(index) => {
                        let Entry { ticket, value, .. } = self.entries.remove(index);
                        Outcome::Released { ticket, value }
                    }
                    None => Outcome::NotHeld,
                }
            }
            Change::Clear => Outcome::Cleared(
                std::mem::take(&mut self.entries)
                    .into_iter()
                    .map(|e| e.value)
                    .collect(),
            ),
        })
    }
    /// `key` went down holding `value`: its ticket, and the value it
    /// replaced if it was already down.
    pub fn press(&mut self, key: K, value: V) -> Result<(Ticket, Option<V>), Exhausted> {
        match self.apply(Change::Press { key, value })? {
            Outcome::Pressed(ticket) => Ok((ticket, None)),
            Outcome::Replaced { ticket, previous } => Ok((ticket, Some(previous))),
            _ => unreachable!("a press presses"),
        }
    }
    /// `key` went up: what it held, if it was down. The entry is gone
    /// either way.
    pub fn release(&mut self, key: &K) -> Option<V> {
        self.released(Change::Release(key.clone()))
    }
    /// The press `ticket` ended: what it held, if it still holds its key.
    pub fn release_ticket(&mut self, ticket: Ticket) -> Option<V> {
        self.released(Change::ReleaseTicket(ticket))
    }
    fn released(&mut self, change: Change<K, V>) -> Option<V> {
        match self.apply(change) {
            Ok(Outcome::Released { value, .. }) => Some(value),
            _ => None,
        }
    }
    /// Forget every key without releasing it: what they held.
    pub fn clear(&mut self) -> Vec<V> {
        match self.apply(Change::Clear) {
            Ok(Outcome::Cleared(values)) => values,
            _ => unreachable!("a clear clears"),
        }
    }
    pub fn get(&self, key: &K) -> Option<&V> {
        self.entries
            .iter()
            .find(|e| e.key.same(key))
            .map(|e| &e.value)
    }
    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        self.entries
            .iter_mut()
            .find(|e| e.key.same(key))
            .map(|e| &mut e.value)
    }
    pub fn ticket(&self, key: &K) -> Option<Ticket> {
        self.entries
            .iter()
            .find(|e| e.key.same(key))
            .map(|e| e.ticket)
    }
    pub fn contains(&self, key: &K) -> bool {
        self.get(key).is_some()
    }
    /// The first entry pressed after `ticket` that is still down: a cursor
    /// that walks the registry as a live `Map` iterator does (an entry
    /// added during the walk is visited; one removed before its turn is
    /// not).
    pub fn after(&self, ticket: Ticket) -> Option<&Entry<K, V>> {
        self.entries.iter().find(|e| e.ticket > ticket)
    }
    pub fn entries(&self) -> impl Iterator<Item = &Entry<K, V>> {
        self.entries.iter()
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().map(|e| &e.value)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_release_removes_the_key_even_when_its_press_held_no_note() {
        let mut held = HeldNotes::<u32, Option<f64>>::new();
        held.press(7, None).unwrap();
        assert!(held.contains(&7));
        assert_eq!(held.release(&7), Some(None));
        assert!(
            held.is_empty(),
            "a note that normalized to nothing is not held"
        );
        assert_eq!(held.release(&7), None);
    }
    #[test]
    fn a_repeated_press_replaces_in_place_and_a_new_press_gets_a_new_ticket() {
        let mut held = HeldNotes::<f64, f64>::new();
        let (a, _) = held.press(1.0, 60.0).unwrap();
        let (b, _) = held.press(2.0, 62.0).unwrap();
        assert_eq!(held.press(1.0, 64.0).unwrap(), (a, Some(60.0)));
        assert_eq!(
            held.values().copied().collect::<Vec<_>>(),
            vec![64.0, 62.0],
            "the first key keeps its place"
        );
        held.release(&1.0);
        let (c, _) = held.press(1.0, 65.0).unwrap();
        assert!(c > b);
        assert_eq!(held.release_ticket(a), None, "a stale ticket ends nothing");
        assert!(held.contains(&1.0));
        assert_eq!(held.release_ticket(c), Some(65.0));
    }
    #[test]
    fn numeric_keys_follow_map_equality() {
        let mut held = HeldNotes::<f64, u8>::new();
        held.press(-0.0, 1).unwrap();
        assert_eq!(
            held.entries().next().unwrap().key.to_bits(),
            0.0f64.to_bits()
        );
        assert_eq!(held.get(&0.0), Some(&1));
        held.press(f64::NAN, 2).unwrap();
        assert_eq!(held.get(&f64::NAN), Some(&2));
        assert_eq!(held.clear(), vec![1, 2]);
    }
    #[test]
    fn the_cursor_walks_like_a_live_map_iterator() {
        let mut held = HeldNotes::<u32, u32>::new();
        for key in [1, 2, 3] {
            held.press(key, key).unwrap();
        }
        let mut seen = vec![];
        let mut at = Ticket::default();
        while let Some(entry) = held.after(at).cloned() {
            at = entry.ticket;
            seen.push(entry.key);
            if entry.key == 1 {
                held.release(&2);
                held.press(4, 4).unwrap();
            }
        }
        assert_eq!(seen, vec![1, 3, 4]);
    }
}
