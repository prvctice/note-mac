use super::*;
use crate::render::{Renderer, BLOCK};
use std::time::{Duration, Instant};

fn fixture() -> (Renderer, Host) {
    let (renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(30.0)).unwrap();
    host.set_piano_assets(crate::piano_bank::directory()).unwrap();
    (renderer, host)
}
fn until(renderer: &mut Renderer, host: &mut Host, done: impl Fn(&Host) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut output = [0.0f32; BLOCK * 2];
    loop {
        renderer.output(&mut output, 2, false);
        host.pump(host.now()).unwrap();
        if done(host) {
            return;
        }
        assert!(Instant::now() < deadline, "{}", host.cleanup());
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn close(renderer: &mut Renderer, host: &mut Host) {
    host.stop("piano-test").unwrap();
    until(renderer, host, Host::drained);
    let piano = host.piano_snapshot();
    assert_eq!(
        (piano.workers, piano.preparing, piano.owned, piano.pending),
        (0, 0, 0, 0)
    );
    assert_eq!(piano.loaded, piano.returned);
    assert_eq!(host.port.commands.piano_sample_credits(), 0);
    assert_eq!(host.sent, host.acknowledged);
}

#[test]
fn preparation_retains_samples_without_changing_music_and_supersedes_safely() {
    let (mut renderer, mut host) = fixture();
    let before = host.music_settings();
    let revision = host.settings_revision();
    let keys = [
        Key { root: 21, layer: 3 },
        Key {
            root: 60,
            layer: 11,
        },
        Key { root: 21, layer: 3 },
    ];
    let first = host.prepare_piano_samples(&keys).unwrap();
    until(&mut renderer, &mut host, |host| {
        host.piano_preparation_ready(first).unwrap()
    });
    let state = host.piano.as_ref().unwrap();
    assert_eq!(state.cache.snapshot().holds, 2);
    for key in keys {
        assert!(state.cache.peek(key).is_some());
    }
    assert_eq!(host.music_settings(), before);
    assert_eq!(host.settings_revision(), revision);
    assert_eq!(host.voices.counts().allocated, 0);
    assert!(host.snapshot().looper.unwrap().document.is_none());
    let second = host
        .prepare_piano_samples(&[Key {
            root: 108,
            layer: 15,
        }])
        .unwrap();
    assert_ne!(first, second);
    assert!(host.piano_preparation_ready(first).is_err());
    assert!(!host.cancel_piano_preparation(first).unwrap());
    until(&mut renderer, &mut host, |host| {
        host.piano_preparation_ready(second).unwrap()
    });
    assert_eq!(host.piano.as_ref().unwrap().cache.snapshot().holds, 1);
    assert!(host.cancel_piano_preparation(second).unwrap());
    assert_eq!(host.piano.as_ref().unwrap().cache.snapshot().holds, 0);
    close(&mut renderer, &mut host);
}

#[test]
fn failed_or_cancelled_preparation_preserves_live_music_and_does_not_poison_readiness() {
    let (mut renderer, mut host) = fixture();
    host.set_piano_assets(PathBuf::from("/nonexistent-note-preparation-test-assets"))
        .unwrap();
    host.player_on_normalized(60, 0.7).unwrap();
    until(&mut renderer, &mut host, |host| host.bus.held_voices() == 1);
    let before = host.music_settings();
    let held = host.bus.held_voices();
    let id = host
        .prepare_piano_samples(&[
            Key { root: 21, layer: 3 },
            Key {
                root: 108,
                layer: 15,
            },
        ])
        .unwrap();
    until(&mut renderer, &mut host, |host| {
        host.piano_preparation_ready(id).is_err()
    });
    assert!(host
        .piano_preparation_ready(id)
        .unwrap_err()
        .contains("unavailable"));
    assert_eq!(host.music_settings(), before);
    assert_eq!(host.bus.held_voices(), held);
    assert!(host.piano_snapshot().error.is_none());
    assert!(host.cancel_piano_preparation(id).unwrap());
    let cancelled = host
        .prepare_piano_samples(&[
            Key { root: 24, layer: 7 },
            Key {
                root: 105,
                layer: 11,
            },
        ])
        .unwrap();
    assert!(host.cancel_piano_preparation(cancelled).unwrap());
    until(&mut renderer, &mut host, |host| {
        host.piano_snapshot().queued == 0 && host.piano_snapshot().preparing == 0
    });
    assert!(
        host.piano_snapshot().error.is_none(),
        "Late cancelled failures belong to their preparation"
    );
    assert_eq!(host.music_settings(), before);
    assert_eq!(host.bus.held_voices(), held);
    assert_eq!(host.port.shared.fault.load(Ordering::Acquire), 0);
    host.player_off(60).unwrap();
    close(&mut renderer, &mut host);
}

#[test]
fn invalid_or_oversized_preparation_does_not_supersede_and_close_releases_holds() {
    let (mut renderer, mut host) = fixture();
    let id = host
        .prepare_piano_samples(&[Key {
            root: 60,
            layer: 11,
        }])
        .unwrap();
    until(&mut renderer, &mut host, |host| {
        host.piano_preparation_ready(id).unwrap()
    });
    let all = (21..=108)
        .step_by(3)
        .flat_map(|root| LAYERS.map(|layer| Key { root, layer }))
        .collect::<Vec<_>>();
    assert!(host
        .prepare_piano_samples(&all)
        .unwrap_err()
        .contains("limit"));
    assert!(host
        .prepare_piano_samples(&[Key { root: 20, layer: 3 }])
        .is_err());
    assert!(host.piano_preparation_ready(id).unwrap());
    assert_eq!(host.piano.as_ref().unwrap().cache.snapshot().holds, 1);
    close(&mut renderer, &mut host);
    assert!(host.piano_preparation_ready(id).is_err());
    assert!(host.prepare_piano_samples(&[]).is_err());
}

#[test]
fn close_cancels_inflight_preparation_without_creating_a_voice() {
    let (mut renderer, mut host) = fixture();
    let id = host
        .prepare_piano_samples(&[
            Key { root: 21, layer: 3 },
            Key {
                root: 108,
                layer: 15,
            },
        ])
        .unwrap();
    assert_eq!(host.voices.counts().allocated, 0);
    close(&mut renderer, &mut host);
    assert!(host.piano_preparation_ready(id).is_err());
    assert_eq!(host.piano.as_ref().unwrap().cache.snapshot().holds, 0);
}

#[test]
fn actual_piano_and_felt_play_all_registers_and_restore_saved_selection() {
    let (mut renderer, mut host) = fixture();
    for instrument in [Instrument::Piano, Instrument::Felt] {
        host.select_instrument(instrument).unwrap();
        host.set_track_instrument(0, instrument).unwrap();
        assert_eq!(host.music_settings().instrument, instrument.id());
        for (midi, velocity) in [(21, 0.2), (60, 0.65), (108, 1.0)] {
            let before = host.capture.full_samples().len();
            let voices = host.voices.counts().allocated;
            host.player_on_normalized(midi, velocity).unwrap();
            until(&mut renderer, &mut host, |h| {
                h.voices.counts().allocated > voices && h.piano_snapshot().pending == 0
            });
            let attached = host.capture.full_samples().len();
            until(&mut renderer, &mut host, |h| {
                h.capture.full_samples().len() > attached + 8192
            });
            assert!(
                host.capture.full_samples()[before..]
                    .iter()
                    .any(|f| f[0].abs() > 0.00001 || f[1].abs() > 0.00001),
                "No {} sample output for {midi}: {}",
                instrument.id(),
                host.cleanup()
            );
            host.player_off(midi).unwrap();
            until(&mut renderer, &mut host, |h| h.voices.is_empty());
        }
    }
    let saved = host.music_settings();
    assert_eq!(saved.instrument, "lofi");
    assert_eq!(host.port.shared.fault.load(Ordering::Acquire), 0);
    close(&mut renderer, &mut host);
    let (mut restored_renderer, mut restored) = fixture();
    restored.restore_music_settings(saved).unwrap();
    assert_eq!(restored.snapshot().instrument, Instrument::Felt);
    assert!(restored.piano_snapshot().preparing > 0);
    close(&mut restored_renderer, &mut restored);
}

#[test]
fn release_before_loading_never_attaches_or_revives_the_voice() {
    let (mut renderer, mut host) = fixture();
    host.select_instrument(Instrument::Piano).unwrap();
    host.player_on_normalized(108, 0.8).unwrap();
    // Move the scheduled note into the voice host without observing a worker
    // result in between its construction and the release command.
    let mut output = [0.0f32; BLOCK * 2];
    for _ in 0..40 {
        renderer.output(&mut output, 2, false);
    }
    host.pump(host.now()).unwrap();
    assert_eq!(host.piano_snapshot().pending, 1);
    host.player_off(108).unwrap();
    until(&mut renderer, &mut host, |h| {
        h.bus.held_voices() == 0 && h.piano_snapshot().pending == 0 && h.voices.is_empty()
    });
    assert!(host
        .capture
        .full_samples()
        .iter()
        .all(|f| f[0] == 0.0 && f[1] == 0.0));
    close(&mut renderer, &mut host);
}

#[test]
fn missing_sample_fails_only_its_pending_voice_and_cleans_every_reservation() {
    let (mut renderer, mut host) = fixture();
    host.set_piano_assets(PathBuf::from("/nonexistent-note-piano-test-assets"))
        .unwrap();
    host.select_instrument(Instrument::Felt).unwrap();
    host.player_on_normalized(108, 0.8).unwrap();
    until(&mut renderer, &mut host, |h| {
        h.voices.counts().allocated > 0
            && h.piano_snapshot().error.is_some()
            && h.piano_snapshot().pending == 0
            && h.voices.is_empty()
    });
    assert!(host.piano_snapshot().error.unwrap().contains("unavailable"));
    host.player_off(108).unwrap();
    host.select_instrument(Instrument::Glass).unwrap();
    host.player_on_normalized(60, 0.7).unwrap();
    until(&mut renderer, &mut host, |h| {
        h.capture.full_samples().iter().any(|f| f[0] != 0.0)
    });
    host.player_off(60).unwrap();
    close(&mut renderer, &mut host);
}

#[test]
fn closing_during_initial_preparation_joins_workers_without_an_error() {
    let (mut renderer, mut host) = fixture();
    host.select_instrument(Instrument::Piano).unwrap();
    assert_eq!(host.piano_snapshot().workers, cache::PREPARATIONS);
    assert!(host.set_piano_assets(PathBuf::new()).is_err());
    close(&mut renderer, &mut host);
    assert!(host.piano_snapshot().error.is_none());
}

#[test]
fn device_failure_discards_owned_pcm_without_reporting_a_successful_drain() {
    let (mut renderer, mut host) = fixture();
    host.select_instrument(Instrument::Felt).unwrap();
    until(&mut renderer, &mut host, |h| h.piano_snapshot().loaded >= 4);
    assert!(host.after_device_drop().is_err());
    drop(renderer);
    host.after_device_drop().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while host.piano_snapshot().workers != 0 {
        host.collect().unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let piano = host.piano_snapshot();
    assert!(piano.forced > 0);
    assert_eq!((piano.owned, piano.preparing, piano.pending), (0, 0, 0));
    assert_eq!(host.port.commands.piano_sample_credits(), 0);
    assert!(!host.drained());
}
