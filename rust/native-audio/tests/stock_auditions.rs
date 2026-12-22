//! Rapid Sound panel auditions, through the native host and renderer. All
//! samples go to a scratch buffer, with no device, music files or library.
use note_core::{config::TRACK_COUNT, loop_format, looper::Command};
use note_native_audio::{
    control::{Choice, Host},
    library::load_bundled,
    note_instrument::{DEFAULT_KIT, SUITE},
    render::{Renderer, BLOCK},
};
use serde_json::json;

#[test]
fn rapid_stock_auditions_start_every_chord_while_previous_tails_ring() {
    const RATE: u32 = 44_100;
    const CHORD: [u8; 3] = [60, 64, 67];
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    // Desktop sessions have live drum pads even before a pattern is added.
    host.ready_drum_pads().unwrap();
    for (id, definition) in SUITE {
        let mut prepared = load_bundled(id, definition, RATE).unwrap();
        prepared.parked = true;
        host.put_library(prepared).unwrap();
    }
    // Keep the second Piano in use throughout, just as in the packaged
    // controls workflow. The song is paused while the player tries Track 1.
    let song = loop_format::sanitize_audio(
        &json!({"version":3, "length":8, "tracks":2, "instruments":["note-piano","note-piano"],
            "layers":[{"track":0,"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0,"duration":1}]},
                      {"track":1,"notes":[{"id":2,"midi":71,"velocity":0.6,"beat":1,"duration":1}]}]}),
        TRACK_COUNT,
    )
    .unwrap();
    host.loop_command(Command::Load(song.into(), String::new()))
        .unwrap();
    let mut advance = |host: &mut Host, seconds: f64| {
        let end = host.now() + seconds;
        while host.now() < end {
            renderer.output(&mut [0.0; BLOCK * 2], 2, false);
            host.pump(host.now()).unwrap();
        }
    };
    advance(&mut host, 0.1);
    assert!(host.used_instruments().contains(DEFAULT_KIT));
    assert!(host.drum_kit_ready().unwrap());

    let mut misses = Vec::new();
    let mut overlapping = false;
    for (id, _) in SUITE {
        host.select_instrument(Choice::Custom(id.into())).unwrap();
        // A short browse and strike. Do not wait for the new plan to bind
        // or drain the preceding tails, either would hide a missed chord.
        advance(&mut host, 0.3);
        overlapping |= host.snapshot().leases > 0;
        for key in CHORD {
            host.player_on(key, 0.7).unwrap();
        }
        advance(&mut host, 0.12);
        let live = host.snapshot();
        assert_eq!(live.choice.id(), id);
        assert_eq!(
            live.looper.unwrap().instrument_ids[1].as_deref(),
            Some("note-piano")
        );
        // Legato can share a single renderer voice across three held keys.
        if live.held != CHORD.len()
            || !CHORD
                .iter()
                .all(|&k| live.lit_notes.contains(&f64::from(k)))
        {
            misses.push((id, live.held, host.plan_outcome(id)));
        }
        for key in CHORD {
            host.player_off(key).unwrap();
        }
        advance(&mut host, 0.04);
        let released = host.snapshot();
        assert_eq!(released.held, 0, "{id} left a key held");
        assert!(released.lit_notes.is_empty(), "{id} left a key lit");
    }
    assert!(
        overlapping,
        "the audition must exercise overlapping releases"
    );
    let stats = host.cleanup();
    assert!(
        misses.is_empty(),
        "missing chords {misses:?}, refused starts {}",
        stats["refusedVoiceStarts"]
    );
    assert_eq!(stats["refusedVoiceStarts"], 0);
    assert_eq!(stats["stoppedReleaseTails"], 0);
    host.stop("test").unwrap();
    advance(&mut host, 5.0);
    assert!(host.drained_but_tails(), "{}", host.cleanup());
}
