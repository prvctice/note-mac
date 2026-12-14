//! Single-trigger percussion ownership for one suite's organ destinations.
//! Note times are supplied by the control owner, including scheduled releases.
//! Render leases can be reused before an old logical cleanup arrives; generation
//! checks keep that cleanup from removing a replacement key.
use crate::live_timing::VoiceToken;
#[derive(Clone, Copy, Debug)]
struct Key {
    token: VoiceToken,
    destination: u32,
    on: f64,
    off: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Token,
    Time,
    Occupied,
}
pub struct Keys<const N: usize> {
    keys: [Option<Key>; N],
}
impl<const N: usize> Default for Keys<N> {
    fn default() -> Self {
        Self { keys: [None; N] }
    }
}
impl<const N: usize> Keys<N> {
    /// Reserve the same slot/generation as the owning voice lease. The return
    /// value decides whether this voice constructs its one percussion source.
    pub fn insert(
        &mut self,
        token: VoiceToken,
        destination: u32,
        on: f64,
        now: f64,
    ) -> Result<bool, Error> {
        let index = token
            .slot
            .checked_sub(1)
            .filter(|i| (*i as usize) < N)
            .ok_or(Error::Token)? as usize;
        if token.generation == 0 {
            return Err(Error::Token);
        }
        if ![on, now].into_iter().all(f64::is_finite) || now < 0.0 || on < now {
            return Err(Error::Time);
        }
        if self.keys[index]
            .is_some_and(|old| old.token.generation >= token.generation || old.off > now)
        {
            return Err(Error::Occupied);
        }
        let trigger = !self
            .keys
            .iter()
            .flatten()
            .any(|key| key.destination == destination && key.on <= on && key.off > on);
        self.keys[index] = Some(Key {
            token,
            destination,
            on,
            off: f64::INFINITY,
        });
        Ok(trigger)
    }
    fn key(&mut self, token: VoiceToken) -> Option<&mut Key> {
        self.keys
            .get_mut(token.slot.checked_sub(1)? as usize)?
            .as_mut()
            .filter(|k| k.token == token)
    }
    pub fn release(&mut self, token: VoiceToken, at: f64) -> Result<bool, Error> {
        if !at.is_finite() || at < 0.0 {
            return Err(Error::Time);
        }
        let Some(key) = self.key(token) else {
            return Ok(false);
        };
        key.off = key.off.min(key.on.max(at));
        Ok(true)
    }
    pub fn stop(&mut self, token: VoiceToken, now: f64) -> Result<bool, Error> {
        if !now.is_finite() || now < 0.0 {
            return Err(Error::Time);
        }
        let Some(key) = self.key(token) else {
            return Ok(false);
        };
        key.off = key.off.min(now);
        Ok(true)
    }
    pub fn remove(&mut self, token: VoiceToken) -> bool {
        let Some(slot) = token
            .slot
            .checked_sub(1)
            .and_then(|i| self.keys.get_mut(i as usize))
        else {
            return false;
        };
        if slot.is_some_and(|key| key.token == token) {
            *slot = None;
            true
        } else {
            false
        }
    }
    pub fn retained(&self) -> usize {
        self.keys.iter().flatten().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn token(slot: u32, generation: u32) -> VoiceToken {
        VoiceToken { slot, generation }
    }
    #[test]
    fn percussion_is_legato_and_destination_scoped_at_the_requested_note_time() {
        let mut keys = Keys::<8>::default();
        assert!(keys.insert(token(1, 1), 0, 1.0, 0.5).unwrap());
        assert!(!keys.insert(token(2, 1), 0, 1.0, 0.5).unwrap());
        assert!(keys.insert(token(3, 1), 1, 1.0, 0.5).unwrap());
        keys.release(token(1, 1), 1.4).unwrap();
        keys.release(token(2, 1), 1.5).unwrap();
        assert!(!keys.insert(token(4, 1), 0, 1.499, 0.6).unwrap());
        keys.release(token(4, 1), 1.5).unwrap();
        assert!(keys.insert(token(5, 1), 0, 1.5, 0.6).unwrap());
    }
    #[test]
    fn future_keys_do_not_hide_earlier_onsets_and_stop_differs_from_release() {
        let mut keys = Keys::<8>::default();
        assert!(keys.insert(token(1, 1), 0, 2.0, 0.0).unwrap());
        assert!(keys.insert(token(2, 1), 0, 1.0, 0.0).unwrap());
        keys.release(token(2, 1), 1.5).unwrap();
        keys.stop(token(1, 1), 0.5).unwrap();
        assert!(keys.insert(token(3, 1), 0, 2.0, 0.6).unwrap());
        keys.release(token(3, 1), 1.0).unwrap();
        assert!(keys.insert(token(4, 1), 0, 2.0, 0.6).unwrap());
    }
    #[test]
    fn stale_cleanup_cannot_remove_a_reused_slot_and_failed_insertion_is_atomic() {
        let mut keys = Keys::<2>::default();
        let old = token(1, 1);
        let new = token(1, 2);
        keys.insert(old, 0, 1.0, 0.0).unwrap();
        assert_eq!(keys.insert(new, 0, 2.0, 0.0), Err(Error::Occupied));
        assert_eq!(keys.insert(token(0, 1), 0, 2.0, 0.0), Err(Error::Token));
        assert_eq!(keys.insert(token(2, 1), 0, 0.1, 1.0), Err(Error::Time));
        keys.stop(old, 1.5).unwrap();
        assert!(keys.insert(new, 0, 2.0, 1.6).unwrap());
        assert!(!keys.remove(old));
        assert!(!keys.release(old, 3.0).unwrap());
        assert!(!keys.insert(token(2, 1), 0, 2.5, 1.6).unwrap());
        assert!(keys.remove(new));
        assert_eq!(keys.retained(), 1);
    }
}
