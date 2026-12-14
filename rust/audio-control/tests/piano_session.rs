use note_audio_assets::cache::Limits;
use note_audio_control::{outbox::Outbox, piano_session::Piano, session::Session, Voice};
use note_dsp::{
    instrument::Instrument,
    piano::{Key, SampleToken},
    VoiceParams,
};
fn token(slot: u16) -> SampleToken {
    SampleToken {
        slot,
        generation: 1,
    }
}
fn accept(q: &mut Outbox<[f64; 32]>) -> Vec<[f64; 32]> {
    let b = q.batch(256).unwrap().unwrap();
    q.receipt(b.ticket, b.items.len()).unwrap();
    b.items
}
fn prepared(p: &mut Piano, layer: u8, slot: u16) {
    p.begin(Key { root: 60, layer }, token(slot), 0.0).unwrap();
    p.complete(token(slot), 128, 2).unwrap();
}
#[test]
fn readiness_neighbor_holds_survive_eviction_and_local_attachment_pressure() {
    let mut p = Piano::new(Limits {
        entries: 1,
        cached_bytes: 4096,
        owned_bytes: 8192,
    })
    .unwrap();
    let mut s = Session::<64>::new().unwrap();
    let mut q = Outbox::new(1).unwrap();
    let params = VoiceParams {
        midi: 60.0,
        velocity: 7.0 / 16.0,
        ..Default::default()
    };
    let plan = note_audio_render::instruments()
        .unwrap()
        .sample_plan(Instrument::Piano, 48000.0, params)
        .unwrap();
    assert_eq!(plan.layers[1].gain, 0.0);
    let r = s.reserve().unwrap();
    let (v, _) = Voice::prepare(
        48000,
        r.token(),
        Instrument::Piano,
        params,
        0,
        Default::default(),
    )
    .unwrap();
    let mask = v.prepared_mask();
    s.commit(r, v).unwrap();
    p.request(r.id(), plan, mask).unwrap();
    prepared(&mut p, 7, 1);
    q.push([0.0; 32]).unwrap();
    assert!(!p.publication(token(1), 0.1, &mut q).unwrap());
    assert_eq!(p.cache.peek(Key { root: 60, layer: 7 }), None);
    accept(&mut q);
    assert!(p.publication(token(1), 0.1, &mut q).unwrap());
    p.publication_receipt(token(1), 0).unwrap();
    assert_eq!(p.attach_ready(&s, &mut q), Ok(0));
    assert_eq!(p.cache.snapshot().holds, 1);
    prepared(&mut p, 11, 2);
    assert!(!p.publication(token(2), 0.1, &mut q).unwrap());
    assert_eq!(accept(&mut q)[0][0], 17.0);
    assert!(p.publication(token(2), 0.1, &mut q).unwrap());
    p.publication_receipt(token(2), 0).unwrap();
    q.push([0.0; 32]).unwrap();
    assert_eq!(p.attach_ready(&s, &mut q), Ok(0));
    assert_eq!(p.cache.snapshot().holds, 2);
    assert_eq!(p.cache.retire_candidates().count(), 0);
    accept(&mut q);
    assert_eq!(p.attach_ready(&s, &mut q), Ok(1));
    p.retire_ready(&mut q).unwrap();
    let attachment = accept(&mut q);
    assert_eq!(attachment[0][0], 9.0);
    assert_eq!(p.cache.snapshot().holds, 0);
    p.retire_ready(&mut q).unwrap();
    assert_eq!(accept(&mut q)[0][0], 18.0);
    assert_eq!(p.cache.snapshot().owned, 2);
    p.returned(token(1)).unwrap();
    assert_eq!(p.cache.snapshot().owned, 1);
    assert_eq!(p.returned, 1);
}
#[test]
fn completed_timeout_and_failure_membership_do_not_revive_cancelled_notes() {
    let mut p = Piano::new(Limits::default()).unwrap();
    let mut q = Outbox::new(8).unwrap();
    let params = VoiceParams {
        midi: 60.0,
        velocity: 7.0 / 16.0,
        ..Default::default()
    };
    let plan = note_audio_render::instruments()
        .unwrap()
        .sample_plan(Instrument::Piano, 48000.0, params)
        .unwrap();
    p.request(1, plan, 1).unwrap();
    p.request(2, plan, 1).unwrap();
    p.cancel(2).unwrap();
    prepared(&mut p, 7, 1);
    assert_eq!(
        p.publication(token(1), 31.0, &mut q),
        Err(note_audio_control::piano_session::Error::Timeout)
    );
    p.fail(token(1)).unwrap();
    assert_eq!(p.failed_voice(), Some(1));
    assert_eq!(p.failed_voice(), None);
    assert!(p.pending.is_empty());
    assert_eq!(p.cache.snapshot().preparing, 0);
}
#[test]
fn closing_in_flight_publication_confirms_then_retires_without_becoming_ready() {
    let mut p = Piano::new(Limits::default()).unwrap();
    let mut q = Outbox::new(8).unwrap();
    p.cache.request(Key { root: 60, layer: 7 }).unwrap();
    prepared(&mut p, 7, 1);
    assert!(p.publication(token(1), 0.1, &mut q).unwrap());
    p.close().unwrap();
    p.publication_receipt(token(1), 0).unwrap();
    assert_eq!(p.cache.peek(Key { root: 60, layer: 7 }), None);
    p.retire_ready(&mut q).unwrap();
    assert_eq!(accept(&mut q)[0][0], 18.0);
    p.returned(token(1)).unwrap();
    assert_eq!(p.cache.snapshot().owned, 0);
    assert_eq!(p.forced, 0);
}
