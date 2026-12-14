use super::*;
fn key(n: usize) -> Key {
    Key {
        root: 21 + (n / 4) as u8 * 3,
        layer: LAYERS[n % 4],
    }
}
fn token(n: u16) -> SampleToken {
    SampleToken {
        slot: n,
        generation: 1,
    }
}
fn cache() -> Cache {
    Cache::new(Limits {
        entries: 2,
        cached_bytes: 16,
        owned_bytes: 64,
    })
    .unwrap()
}
fn publish(c: &mut Cache, n: usize, slot: u16, bytes: usize) {
    assert_eq!(c.request(key(n)).unwrap(), None);
    c.begin(key(n), token(slot)).unwrap();
    let plan = c.plan(token(slot), bytes).unwrap();
    assert!(plan.can_install());
    c.commit(plan).unwrap();
}
#[test]
fn forced_renderer_drop_requires_close_and_preserves_dispatched_preparation() {
    let mut c = cache();
    publish(&mut c, 0, 1, 8);
    c.hold(token(1)).unwrap();
    c.request(key(1)).unwrap();
    c.begin(key(1), token(2)).unwrap();
    assert_eq!(c.renderer_dropped(), Err(Error::Invalid));
    c.close();
    assert_eq!(c.renderer_dropped(), Err(Error::Invalid));
    c.release(token(1)).unwrap();
    assert_eq!(c.renderer_dropped(), Ok(1));
    assert_eq!(c.snapshot().owned, 0);
    assert_eq!(c.snapshot().preparing, 1);
    assert_eq!(c.fail(token(2)), Ok(key(1)));
    assert_eq!(c.snapshot(), Snapshot::default());
    assert_eq!(c.request(key(0)), Err(Error::Stopped));
}
#[test]
fn ready_pair_peeks_preserve_lru_but_load_hits_refresh_it_and_stale_plans_are_atomic() {
    let mut c = cache();
    publish(&mut c, 0, 1, 8);
    publish(&mut c, 1, 2, 8);
    assert_eq!(c.peek(key(0)), Some(token(1)));
    c.request(key(2)).unwrap();
    c.begin(key(2), token(3)).unwrap();
    let old = c.plan(token(3), 8).unwrap();
    assert_eq!(old.evictions(), &[token(1)]);
    c.request(key(0)).unwrap();
    let before = c.snapshot();
    assert_eq!(c.commit(old), Err(Error::StalePlan));
    assert_eq!(c.snapshot(), before);
    let plan = c.plan(token(3), 8).unwrap();
    assert_eq!(plan.evictions(), &[token(2)]);
    c.commit(plan).unwrap();
    assert_eq!(c.peek(key(0)), Some(token(1)));
    assert_eq!(c.peek(key(1)), None);
    assert_eq!(c.peek(key(2)), Some(token(3)));
}
#[test]
fn evicted_pending_hold_survives_until_attachment_or_cancellation_releases_it() {
    let mut c = cache();
    publish(&mut c, 0, 1, 8);
    c.hold(token(1)).unwrap();
    publish(&mut c, 1, 2, 8);
    publish(&mut c, 2, 3, 8);
    assert_eq!(c.peek(key(0)), None);
    assert_eq!(c.snapshot().owned, 3);
    assert_eq!(c.snapshot().holds, 1);
    assert!(!c.retire_candidates().any(|t| t == token(1)));
    assert_eq!(c.mark_retiring(token(1)), Err(Error::NotCurrent));
    c.release(token(1)).unwrap();
    assert!(c.retire_candidates().any(|t| t == token(1)));
    c.mark_retiring(token(1)).unwrap();
    assert_eq!(c.hold(token(1)), Err(Error::NotCurrent));
    c.returned(token(1)).unwrap();
    assert_eq!(c.snapshot().owned, 2);
    assert_eq!(c.returned(token(1)), Err(Error::NotCurrent));
}
#[test]
fn physical_budget_waits_for_actual_handback_instead_of_logical_eviction() {
    let mut c = Cache::new(Limits {
        entries: 2,
        cached_bytes: 16,
        owned_bytes: 16,
    })
    .unwrap();
    publish(&mut c, 0, 1, 8);
    publish(&mut c, 1, 2, 8);
    c.request(key(2)).unwrap();
    c.begin(key(2), token(3)).unwrap();
    let plan = c.plan(token(3), 8).unwrap();
    assert!(!plan.can_install());
    assert_eq!(plan.evictions(), &[token(1)]);
    c.commit(plan).unwrap();
    assert_eq!(c.snapshot().cached_bytes, 8);
    assert_eq!(c.snapshot().owned_bytes, 16);
    assert_eq!(c.peek(key(2)), None);
    assert!(!c.plan(token(3), 8).unwrap().can_install());
    c.mark_retiring(token(1)).unwrap();
    c.returned(token(1)).unwrap();
    let plan = c.plan(token(3), 8).unwrap();
    assert!(plan.can_install());
    c.commit(plan).unwrap();
    assert_eq!(c.peek(key(2)), Some(token(3)));
}
#[test]
fn four_jobs_include_completed_unpublished_work_and_failure_allows_a_new_generation() {
    let mut c = cache();
    for i in 0..5 {
        c.request(key(i)).unwrap();
    }
    for i in 0..PREPARATIONS {
        c.begin(key(i), token(i as u16 + 1)).unwrap();
    }
    assert!(c.next_key().is_none());
    assert_eq!(c.begin(key(4), token(5)), Err(Error::Capacity));
    assert_eq!(c.fail(token(1)).unwrap(), key(0));
    c.begin(key(4), token(5)).unwrap();
    c.request(key(0)).unwrap();
    c.fail(token(2)).unwrap();
    assert_eq!(c.begin(key(0), token(1)), Err(Error::NotCurrent));
    let next = SampleToken {
        slot: 1,
        generation: 2,
    };
    c.begin(key(0), next).unwrap();
    assert_eq!(c.fail(token(1)), Err(Error::NotCurrent));
    assert_eq!(c.job(next), Some(key(0)));
}
#[test]
fn close_drains_dispatched_jobs_and_held_resources_without_accepting_late_publication() {
    let mut c = cache();
    publish(&mut c, 0, 1, 8);
    c.hold(token(1)).unwrap();
    c.request(key(1)).unwrap();
    c.begin(key(1), token(2)).unwrap();
    c.request(key(2)).unwrap();
    c.close();
    assert_eq!(c.request(key(3)), Err(Error::Stopped));
    assert_eq!(c.plan(token(2), 8), Err(Error::Stopped));
    assert_eq!(c.snapshot().queued, 0);
    c.fail(token(2)).unwrap();
    c.release(token(1)).unwrap();
    c.mark_retiring(token(1)).unwrap();
    c.returned(token(1)).unwrap();
    assert_eq!(c.snapshot(), Snapshot::default());
    assert_eq!(file_name(Key { root: 21, layer: 3 }).unwrap(), "A0v3.flac");
    assert_eq!(file_name(Key { root: 60, layer: 7 }).unwrap(), "C4v7.flac");
    assert_eq!(
        file_name(Key {
            root: 108,
            layer: 15
        })
        .unwrap(),
        "C8v15.flac"
    );
}

#[test]
fn asynchronous_publication_reserves_capacity_without_exposing_readiness() {
    let mut cache = Cache::new(Limits {
        entries: 1,
        cached_bytes: 64,
        owned_bytes: 96,
    })
    .unwrap();
    let a = Key { root: 60, layer: 7 };
    let b = Key {
        root: 60,
        layer: 11,
    };
    let ta = SampleToken {
        slot: 1,
        generation: 1,
    };
    let tb = SampleToken {
        slot: 2,
        generation: 1,
    };
    cache.request(a).unwrap();
    cache.begin(a, ta).unwrap();
    let plan = cache.plan(ta, 32).unwrap();
    cache.reserve_publication(plan).unwrap();
    assert_eq!(cache.peek(a), None);
    assert_eq!(cache.request(a), Ok(None));
    assert_eq!(
        (
            cache.snapshot().publishing,
            cache.snapshot().owned_bytes,
            cache.snapshot().preparing
        ),
        (1, 32, 1)
    );
    assert_eq!(cache.hold(ta), Err(Error::NotCurrent));
    cache.request(b).unwrap();
    cache.begin(b, tb).unwrap();
    assert!(!cache.plan(tb, 32).unwrap().can_install());
    assert_eq!(cache.retire_candidates().count(), 0);
    cache.confirm_publication(ta).unwrap();
    cache.hold(ta).unwrap();
    let plan = cache.plan(tb, 32).unwrap();
    assert_eq!(plan.evictions(), [ta]);
    cache.reserve_publication(plan).unwrap();
    assert_eq!(cache.peek(a), None);
    assert_eq!(cache.peek(b), None);
    cache.close();
    cache.release(ta).unwrap();
    cache.confirm_publication(tb).unwrap();
    assert_eq!(cache.peek(b), None);
    assert_eq!(cache.snapshot().publishing, 0);
    for token in cache.retire_candidates().collect::<Vec<_>>() {
        cache.mark_retiring(token).unwrap();
        cache.returned(token).unwrap();
    }
    assert_eq!(cache.snapshot().owned, 0);
    assert_eq!(cache.snapshot().preparing, 0);
}

#[test]
fn refused_publication_retries_but_uncertain_publication_needs_renderer_destruction() {
    let mut cache = Cache::new(Limits::default()).unwrap();
    let key = Key { root: 60, layer: 7 };
    let token = SampleToken {
        slot: 1,
        generation: 1,
    };
    cache.request(key).unwrap();
    cache.begin(key, token).unwrap();
    let plan = cache.plan(token, 32).unwrap();
    cache.reserve_publication(plan).unwrap();
    cache.refuse_publication(token).unwrap();
    assert_eq!(cache.snapshot().owned, 0);
    assert_eq!(cache.job(token), Some(key));
    let plan = cache.plan(token, 32).unwrap();
    cache.reserve_publication(plan).unwrap();
    assert_eq!(cache.fail(token), Err(Error::NotCurrent));
    cache.close();
    assert_eq!(cache.retire_candidates().count(), 0);
    assert_eq!(cache.renderer_dropped(), Ok(1));
    assert_eq!(cache.fail(token), Ok(key));
    assert_eq!(cache.snapshot().preparing, 0);
    assert_eq!(cache.returned(token), Err(Error::NotCurrent));
}
