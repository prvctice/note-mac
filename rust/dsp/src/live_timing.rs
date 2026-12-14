//! Production-host resource leases and requested-time stop semantics.
//! Used by the isolated live host; the website does not select this path yet.
//! Logical voice lifecycle belongs to voice_control; these leases only prevent
//! stale asynchronous messages from affecting a reused rendering resource.

use crate::{Error, GlassEngine, VoiceId, STOP_SECONDS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceToken {
    /// One-based host slot, also used as the renderer's VoiceId.
    pub slot: u32,
    pub generation: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Lease {
    generation: u32,
    active: bool,
}

pub struct LeasePool<const N: usize> {
    slots: [Lease; N],
}

impl<const N: usize> Default for LeasePool<N> {
    fn default() -> Self {
        Self {
            slots: [Lease::default(); N],
        }
    }
}

impl<const N: usize> LeasePool<N> {
    pub fn available(&self) -> bool {
        self.slots.iter().enumerate().any(|(index, lease)| {
            !lease.active && lease.generation != u32::MAX && u32::try_from(index + 1).is_ok()
        })
    }
    pub fn reserve(&mut self) -> Option<VoiceToken> {
        for (index, lease) in self.slots.iter_mut().enumerate() {
            if lease.active {
                continue;
            }
            // Exhausted generations are never wrapped into an old identity.
            let Some(generation) = lease.generation.checked_add(1) else {
                continue;
            };
            let Ok(slot) = u32::try_from(index + 1) else {
                continue;
            };
            lease.generation = generation;
            lease.active = true;
            return Some(VoiceToken { slot, generation });
        }
        None
    }
    pub fn contains(&self, token: VoiceToken) -> bool {
        token
            .slot
            .checked_sub(1)
            .and_then(|slot| self.slots.get(slot as usize))
            .is_some_and(|lease| lease.active && lease.generation == token.generation)
    }
    /// Only a matching audio-thread retirement/start-rejection acknowledgment
    /// releases a lease. Logical ended or a stale acknowledgment cannot do so.
    pub fn retire(&mut self, token: VoiceToken) -> bool {
        if !self.contains(token) {
            return false;
        }
        self.slots[(token.slot - 1) as usize].active = false;
        true
    }
    pub fn generation(&self, slot: u32) -> Option<u32> {
        slot.checked_sub(1)
            .and_then(|slot| self.slots.get(slot as usize))
            .map(|lease| lease.generation)
    }
    pub fn active(&self) -> usize {
        self.slots.iter().filter(|lease| lease.active).count()
    }
}

impl<const N: usize> GlassEngine<N> {
    /// Immediate controls carry the clock read at the original host call. The
    /// logical fade uses that time; its audible endpoints clamp to actual now.
    pub fn stop_at(&mut self, id: VoiceId, requested_time: f64) -> Result<(), Error> {
        if !requested_time.is_finite() {
            return Err(Error::InvalidParameter);
        }
        let now = self.current_time();
        let (_, voice) = self
            .voices
            .iter_mut()
            .flatten()
            .find(|(candidate, _)| *candidate == id)
            .ok_or(Error::UnknownVoice)?;
        // This helper carries the Suite linear envelope. Rhodes requires its
        // exponential control effects; refuse rather than silently applying it.
        if voice.rhodes.is_some() {
            return Err(Error::InvalidParameter);
        }
        voice.life = voice.life.release();
        voice.end(requested_time, STOP_SECONDS, now);
        Ok(())
    }
}

// The control-thread instance allocates a pool during route preparation, then
// reserves/retires tokens synchronously without invoking JavaScript or the DSP.
#[cfg(target_arch = "wasm32")]
mod boundary {
    use super::{LeasePool, VoiceToken};
    type Pool = LeasePool<64>;
    #[no_mangle]
    pub extern "C" fn note_glass_leases_new() -> *mut Pool {
        Box::into_raw(Box::new(Pool::default()))
    }
    /// # Safety
    /// A live pool from leases_new, freed once; null is allowed.
    #[no_mangle]
    pub unsafe extern "C" fn note_glass_leases_free(pool: *mut Pool) {
        if !pool.is_null() {
            drop(Box::from_raw(pool));
        }
    }
    /// # Safety
    /// `pool` is a live, exclusively accessed pool.
    #[no_mangle]
    pub unsafe extern "C" fn note_glass_lease_reserve(pool: *mut Pool) -> u32 {
        (*pool).reserve().map_or(0, |token| token.slot)
    }
    /// # Safety
    /// `pool` is a live pool. Read immediately after reserve to obtain its token.
    #[no_mangle]
    pub unsafe extern "C" fn note_glass_lease_generation(pool: *const Pool, slot: u32) -> u32 {
        (*pool).generation(slot).unwrap_or(0)
    }
    /// # Safety
    /// `pool` is a live pool.
    #[no_mangle]
    pub unsafe extern "C" fn note_glass_lease_contains(
        pool: *const Pool,
        slot: u32,
        generation: u32,
    ) -> u32 {
        u32::from((*pool).contains(VoiceToken { slot, generation }))
    }
    /// # Safety
    /// `pool` is a live, exclusively accessed pool.
    #[no_mangle]
    pub unsafe extern "C" fn note_glass_lease_retire(
        pool: *mut Pool,
        slot: u32,
        generation: u32,
    ) -> u32 {
        u32::from((*pool).retire(VoiceToken { slot, generation }))
    }
    /// # Safety
    /// `pool` is a live pool.
    #[no_mangle]
    pub unsafe extern "C" fn note_glass_leases_active(pool: *const Pool) -> u32 {
        (*pool).active() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, GlassParams};
    #[test]
    fn only_matching_retirement_releases_a_reserved_slot() {
        let mut pool = LeasePool::<2>::default();
        let first = pool.reserve().unwrap();
        let second = pool.reserve().unwrap();
        assert!(pool.reserve().is_none());
        assert!(!pool.retire(VoiceToken {
            slot: first.slot,
            generation: first.generation + 1
        }));
        assert_eq!(pool.active(), 2);
        assert!(pool.retire(first));
        assert!(!pool.retire(first));
        let replacement = pool.reserve().unwrap();
        assert_eq!(replacement.slot, first.slot);
        assert_eq!(replacement.generation, first.generation + 1);
        assert!(!pool.retire(first));
        assert!(pool.contains(replacement));
        assert!(pool.contains(second));
    }
    #[test]
    fn generations_never_wrap_into_an_old_voice_identity() {
        let mut pool = LeasePool::<2>::default();
        pool.slots[0].generation = u32::MAX;
        assert_eq!(pool.reserve().unwrap().slot, 2);
        assert!(pool.reserve().is_none());
    }
    #[test]
    fn delayed_stop_keeps_requested_fade_anchor() {
        let mut engine = GlassEngine::<1>::new(48000.0).unwrap();
        engine
            .command(Command::Start {
                id: VoiceId(1),
                params: GlassParams::default(),
            })
            .unwrap();
        let mut left = [0.0; 480];
        let mut right = [0.0; 480];
        engine.process(&mut left, &mut right).unwrap();
        engine.stop_at(VoiceId(1), 0.006).unwrap();
        let voice = &engine.voices[0].as_ref().unwrap().1;
        assert_eq!(voice.fade.unwrap().start, 0.006);
        assert_eq!(voice.audible_fade.unwrap().start, 0.01);
        assert_eq!(voice.audible_fade.unwrap().end, 0.014);
        assert_eq!(voice.envelope_sample(0.01), 0.504_f32);
        assert_eq!(voice.envelope_sample(0.014), 0.0);
    }
}
