//! Shared ordinary-thread ownership of recordings awaited by sampled voices.
//! File/network workers and render submission stay outside this model.
use crate::cache::{Cache, Error};
use note_dsp::piano::{Bindings, Key, Plan, SampleToken};
use std::collections::BTreeMap;

struct Request {
    keys: [Option<Key>; 2],
    tokens: [Option<SampleToken>; 2],
    mode_mask: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ready {
    pub bindings: Bindings,
    pub mode_mask: u32,
}

/// A ready request keeps its holds until the host has successfully enqueued
/// attachment, then calls cancel. A full render queue never releases them early.
/// Pass the same cache to every operation, and cancel all pending requests before
/// closing that cache or dropping its renderer-owned resources.
#[derive(Default)]
pub struct PendingVoices {
    requests: BTreeMap<u32, Request>,
}
impl PendingVoices {
    pub fn len(&self) -> usize {
        self.requests.len()
    }
    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.requests.keys().copied()
    }
    pub fn for_key(&self, key: Key) -> impl Iterator<Item = u32> + '_ {
        self.requests
            .iter()
            .filter_map(move |(id, r)| r.keys.contains(&Some(key)).then_some(*id))
    }
    pub fn request(
        &mut self,
        cache: &mut Cache,
        id: u32,
        plan: Plan,
        mode_mask: u32,
    ) -> Result<(), Error> {
        if id == 0
            || !(1..=2).contains(&plan.required)
            || mode_mask == 0
            || mode_mask & !((1u32 << plan.required) - 1) != 0
        {
            return Err(Error::Invalid);
        }
        if self.requests.contains_key(&id) {
            return Err(Error::NotCurrent);
        }
        let mut keys = [None; 2];
        for (i, layer) in plan.layers[..plan.required].iter().enumerate() {
            let key = Key {
                root: plan.root,
                layer: layer.velocity,
            };
            if !key.valid() || keys.contains(&Some(key)) {
                return Err(Error::Invalid);
            }
            keys[i] = Some(key);
        }
        // The all-cached fast path must not refresh LRU. A partial hit uses
        // load/request semantics and retains every readiness neighbor, including
        // one whose current blend weight is zero.
        let all_ready = keys.iter().flatten().all(|key| cache.peek(*key).is_some());
        let mut request = Request {
            keys,
            tokens: [None; 2],
            mode_mask,
        };
        let result = (|| {
            for (i, key) in keys.into_iter().enumerate() {
                let Some(key) = key else { continue };
                let token = if all_ready {
                    cache.peek(key)
                } else {
                    cache.request_urgent(key)?
                };
                if let Some(token) = token {
                    cache.hold(token)?;
                    request.tokens[i] = Some(token);
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            for token in request.tokens.into_iter().flatten() {
                cache.release(token)?;
            }
            return Err(error);
        }
        self.requests.insert(id, request);
        Ok(())
    }
    /// Poll only after the host has confirmed this logical voice is still live.
    /// Each newly available generation is held once, including across repeated
    /// queue refusals. An evicted generation already held by this voice survives.
    pub fn ready(&mut self, cache: &mut Cache, id: u32) -> Result<Option<Ready>, Error> {
        let Some(request) = self.requests.get_mut(&id) else {
            return Ok(None);
        };
        for (key, held) in request.keys.iter().zip(request.tokens.iter_mut()) {
            if held.is_none() {
                if let Some(token) = key.and_then(|key| cache.peek(key)) {
                    cache.hold(token)?;
                    *held = Some(token);
                }
            }
        }
        Ok(request
            .keys
            .iter()
            .zip(request.tokens)
            .all(|(key, token)| key.is_none() || token.is_some())
            .then_some(Ready {
                bindings: Bindings(request.tokens),
                mode_mask: request.mode_mask,
            }))
    }
    /// Called on release/cleanup, a failed required recording, or after accepted
    /// attachment. Missing/already-canceled requests are harmless.
    pub fn cancel(&mut self, cache: &mut Cache, id: u32) -> Result<(), Error> {
        if let Some(request) = self.requests.remove(&id) {
            for token in request.tokens.into_iter().flatten() {
                cache.release(token)?;
            }
        }
        Ok(())
    }
    pub fn cancel_all(&mut self, cache: &mut Cache) -> Result<(), Error> {
        for id in self.ids().collect::<Vec<_>>() {
            self.cancel(cache, id)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::Limits;
    use note_dsp::VoiceParams;

    fn token(slot: u16) -> SampleToken {
        SampleToken {
            slot,
            generation: 1,
        }
    }
    fn plan(midi: f64, velocity: f64) -> Plan {
        Plan::new(
            48000.0,
            VoiceParams {
                midi,
                velocity,
                ..Default::default()
            },
            false,
        )
        .unwrap()
    }
    fn key(plan: Plan, i: usize) -> Key {
        Key {
            root: plan.root,
            layer: plan.layers[i].velocity,
        }
    }
    fn install(cache: &mut Cache, key: Key, token: SampleToken) {
        assert_eq!(cache.request(key), Ok(None));
        cache.begin(key, token).unwrap();
        let plan = cache.plan(token, 16).unwrap();
        assert!(plan.can_install());
        cache.commit(plan).unwrap();
    }
    #[test]
    fn zero_weight_neighbor_keeps_held_evicted_generation_until_attachment() {
        let mut cache = Cache::new(Limits {
            entries: 1,
            cached_bytes: 32,
            owned_bytes: 64,
        })
        .unwrap();
        let mut pending = PendingVoices::default();
        let p = plan(60.0, 7.0 / 16.0);
        assert_eq!(p.required, 2);
        assert_eq!(p.layers[1].gain, 0.0);
        install(&mut cache, key(p, 0), token(1));
        pending.request(&mut cache, 1, p, 1).unwrap();
        assert_eq!(pending.ready(&mut cache, 1), Ok(None));
        assert_eq!(cache.snapshot().holds, 1);
        install(&mut cache, key(p, 1), token(2));
        assert_eq!(cache.peek(key(p, 0)), None); // First recording was evicted.
        let ready = Ready {
            bindings: Bindings([Some(token(1)), Some(token(2))]),
            mode_mask: 1,
        };
        for _ in 0..4 {
            assert_eq!(pending.ready(&mut cache, 1), Ok(Some(ready)));
            assert_eq!(cache.snapshot().holds, 2); // A full output queue may retry.
            assert_eq!(cache.retire_candidates().count(), 0);
        }
        pending.cancel(&mut cache, 1).unwrap();
        assert_eq!(cache.snapshot().holds, 0);
        assert_eq!(cache.retire_candidates().collect::<Vec<_>>(), [token(1)]);
        assert!(pending.is_empty());
    }
    #[test]
    fn release_before_ready_cannot_attach_when_late_preparation_arrives() {
        let mut cache = Cache::new(Limits::default()).unwrap();
        let mut pending = PendingVoices::default();
        let p = plan(48.0, 0.7);
        install(&mut cache, key(p, 0), token(1));
        pending.request(&mut cache, 42, p, 3).unwrap();
        pending.cancel(&mut cache, 42).unwrap();
        pending.cancel(&mut cache, 42).unwrap();
        install(&mut cache, key(p, 1), token(2));
        assert_eq!(pending.ready(&mut cache, 42), Ok(None));
        assert_eq!(cache.snapshot().holds, 0);
    }
    #[test]
    fn owners_share_recordings_without_sharing_pending_holds_or_failure_scope() {
        let mut cache = Cache::new(Limits::default()).unwrap();
        let mut pending = PendingVoices::default();
        let a = plan(48.0, 0.7);
        let b = plan(84.0, 0.7);
        install(&mut cache, key(a, 0), token(1));
        pending.request(&mut cache, 1, a, 3).unwrap();
        pending.request(&mut cache, 2, a, 3).unwrap();
        pending.request(&mut cache, 3, b, 3).unwrap();
        assert_eq!(cache.snapshot().holds, 2);
        assert_eq!(pending.for_key(key(a, 1)).collect::<Vec<_>>(), [1, 2]);
        pending.cancel(&mut cache, 1).unwrap();
        assert_eq!(cache.snapshot().holds, 1);
        assert_eq!(pending.ids().collect::<Vec<_>>(), [2, 3]);
        for id in pending.for_key(key(a, 1)).collect::<Vec<_>>() {
            pending.cancel(&mut cache, id).unwrap();
        }
        assert_eq!(pending.ids().collect::<Vec<_>>(), [3]);
        assert_eq!(cache.snapshot().holds, 0);
        pending.cancel_all(&mut cache).unwrap();
        cache.close();
        assert!(pending.is_empty());
        assert_eq!(cache.snapshot().queued, 0);
    }
    #[test]
    fn invalid_or_duplicate_request_does_not_overwrite_owned_holds() {
        let mut cache = Cache::new(Limits::default()).unwrap();
        let mut pending = PendingVoices::default();
        let p = plan(60.0, 1.0);
        install(&mut cache, key(p, 0), token(1));
        pending.request(&mut cache, 1, p, 1).unwrap();
        assert_eq!(pending.request(&mut cache, 1, p, 1), Err(Error::NotCurrent));
        assert_eq!(pending.request(&mut cache, 0, p, 1), Err(Error::Invalid));
        assert_eq!(pending.request(&mut cache, 2, p, 3), Err(Error::Invalid));
        let mut invalid = p;
        invalid.required = 3;
        assert_eq!(
            pending.request(&mut cache, 2, invalid, 1),
            Err(Error::Invalid)
        );
        assert_eq!(cache.snapshot().holds, 1);
        assert_eq!(pending.len(), 1);
        pending.cancel_all(&mut cache).unwrap();
        cache.close();
        assert_eq!(pending.request(&mut cache, 2, p, 1), Err(Error::Stopped));
        assert_eq!(cache.snapshot().holds, 0);
        assert!(pending.is_empty());
    }
    #[test]
    fn all_ready_fast_path_leaves_original_lru_order_unchanged() {
        let mut cache = Cache::new(Limits {
            entries: 2,
            cached_bytes: 32,
            owned_bytes: 64,
        })
        .unwrap();
        let mut pending = PendingVoices::default();
        let a = plan(48.0, 1.0);
        let b = plan(60.0, 1.0);
        let c = plan(84.0, 1.0);
        install(&mut cache, key(a, 0), token(1));
        install(&mut cache, key(b, 0), token(2));
        pending.request(&mut cache, 1, a, 1).unwrap();
        assert!(pending.ready(&mut cache, 1).unwrap().is_some());
        pending.cancel(&mut cache, 1).unwrap();
        install(&mut cache, key(c, 0), token(3));
        assert_eq!(cache.peek(key(a, 0)), None);
        assert_eq!(cache.peek(key(b, 0)), Some(token(2)));
    }
    #[test]
    fn partial_hit_refreshes_lru_before_missing_neighbor_is_installed() {
        let mut cache = Cache::new(Limits {
            entries: 2,
            cached_bytes: 32,
            owned_bytes: 64,
        })
        .unwrap();
        let mut pending = PendingVoices::default();
        let a = plan(48.0, 7.0 / 16.0);
        let b = plan(84.0, 1.0);
        install(&mut cache, key(a, 0), token(1));
        install(&mut cache, key(b, 0), token(2));
        pending.request(&mut cache, 1, a, 1).unwrap();
        assert_eq!(cache.next_key(), Some(key(a, 1)));
        install(&mut cache, key(a, 1), token(3));
        assert_eq!(cache.peek(key(a, 0)), Some(token(1)));
        assert_eq!(cache.peek(key(b, 0)), None);
        assert_eq!(
            pending.ready(&mut cache, 1).unwrap().unwrap().bindings,
            Bindings([Some(token(1)), Some(token(3))])
        );
        pending.cancel_all(&mut cache).unwrap();
        assert_eq!(cache.snapshot().holds, 0);
    }
}
