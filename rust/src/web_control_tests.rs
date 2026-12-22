use super::*;
use serde_json::json;

fn control() -> WebControl {
    WebControl::new(1.0, "note-electric-piano").unwrap()
}
fn send(c: &mut WebControl, message: Value) -> Result<Option<Value>> {
    c.message(&message)
}
fn loop_action(
    c: &mut WebControl,
    action: &str,
    track: Option<u8>,
    value: Option<f64>,
) -> Result<Option<Value>> {
    send(
        c,
        json!({"type": "loop", "action": action, "track": track, "value": value, "ticket": null}),
    )
}
fn transport(c: &WebControl) -> Value {
    c.transport_lane()
}
fn song() -> looper::Document {
    crate::loop_format::sanitize(
        &json!({"version": 2, "length": 8, "layers": [
            {"track": 0, "span": [0, 8], "notes": [
                {"id": 1, "beat": 0, "midi": 60, "duration": 1, "velocity": 0.7},
                {"id": 2, "beat": 4, "midi": 64, "duration": 1, "velocity": 0.7}]}]}),
        TRACK_COUNT,
    )
    .unwrap()
    .into()
}

#[test]
fn it_starts_as_the_desktop_host_does() {
    let c = control();
    let t = transport(&c);
    assert_eq!(t["state"]["state"], "empty");
    assert_eq!(t["state"]["phase"], "empty");
    assert_eq!(t["tempo"], 100.0);
    assert_eq!(t["answered"], 0);
    assert_eq!(t["state"]["tracksInUse"], 1);
    let l = c.loop_lane().unwrap();
    assert_eq!(l["revision"], 1);
    assert_eq!(l["instruments"].as_array().unwrap().len(), TRACK_COUNT);
    assert_eq!(l["quantize"].as_array().unwrap().len(), TRACK_COUNT);
    assert_eq!(
        c.click_lane(),
        json!({"enabled": false, "state": "off", "beat": null, "countIn": 0, "volume": 25})
    );
}

#[test]
fn tracks_are_added_armed_renamed_and_removed_with_undo_and_redo() {
    let mut c = control();
    loop_action(&mut c, "addTrack", None, None).unwrap();
    assert_eq!(transport(&c)["state"]["tracksInUse"], 2);
    // A track added starts on the stock Piano.
    assert_eq!(
        c.track_instruments()[1].as_deref(),
        Some(NEW_TRACK_INSTRUMENT)
    );
    assert_eq!(transport(&c)["canUndo"], true);
    // Arming it: the player plays its instrument (the selection follows).
    loop_action(&mut c, "arm", Some(1), None).unwrap();
    assert_eq!(c.armed(), 1);
    assert_eq!(c.selection(), NEW_TRACK_INSTRUMENT);
    send(
        &mut c,
        json!({"type": "renameTrack", "track": 1, "name": "Bass line"}),
    )
    .unwrap();
    assert_eq!(transport(&c)["state"]["tracks"][1]["name"], "Bass line");
    // An empty song has no document (as on the desktop).
    assert_eq!(c.loop_lane().unwrap()["document"], Value::Null);
    loop_action(&mut c, "mute", Some(1), Some(1.0)).unwrap();
    assert_eq!(transport(&c)["state"]["tracks"][1]["muted"], true);
    loop_action(&mut c, "solo", Some(0), Some(1.0)).unwrap();
    assert_eq!(transport(&c)["state"]["tracks"][0]["soloed"], true);
    loop_action(&mut c, "removeTrack", Some(1), None).unwrap();
    assert_eq!(transport(&c)["state"]["tracksInUse"], 1);
    loop_action(&mut c, "undo", None, None).unwrap();
    assert_eq!(transport(&c)["state"]["tracksInUse"], 2);
    assert_eq!(transport(&c)["canRedo"], true);
    loop_action(&mut c, "redo", None, None).unwrap();
    assert_eq!(transport(&c)["state"]["tracksInUse"], 1);
    // Refused as the desktop refuses: a track the engine does not have.
    assert_eq!(
        loop_action(&mut c, "arm", Some(9), None).unwrap_err(),
        "Invalid track"
    );
    assert!(loop_action(&mut c, "teleport", None, None).is_err());
}

#[test]
fn a_ticket_is_answered_whether_its_request_ran_or_was_refused() {
    let mut c = control();
    send(
        &mut c,
        json!({"type": "loop", "action": "loop", "value": 0, "ticket": 3}),
    )
    .unwrap();
    assert_eq!(transport(&c)["answered"], 3);
    assert_eq!(transport(&c)["state"]["loop"], false);
    let _ = send(
        &mut c,
        json!({"type": "loop", "action": "arm", "track": 40, "ticket": 4}),
    );
    assert_eq!(transport(&c)["answered"], 4);
}

#[test]
fn instruments_follow_the_desktop_selection_rules() {
    let mut c = control();
    // The Sound panel's choice is the armed track's own instrument.
    send(&mut c, json!({"type": "instrument", "id": "note-organ"})).unwrap();
    assert_eq!(c.selection(), "note-organ");
    assert_eq!(c.track_instruments()[0].as_deref(), Some("note-organ"));
    loop_action(&mut c, "addTrack", None, None).unwrap();
    // Another track's header: the song's, not the player's.
    send(
        &mut c,
        json!({"type": "trackInstrument", "track": 1, "id": "note-clav"}),
    )
    .unwrap();
    assert_eq!(c.selection(), "note-organ");
    assert_eq!(c.track_instruments()[1].as_deref(), Some("note-clav"));
    loop_action(&mut c, "arm", Some(1), None).unwrap();
    assert_eq!(c.selection(), "note-clav");
    loop_action(&mut c, "arm", Some(0), None).unwrap();
    assert_eq!(c.selection(), "note-organ");
    // The armed track's header is the player's choice.
    send(
        &mut c,
        json!({"type": "trackInstrument", "track": 0, "id": "note-bells"}),
    )
    .unwrap();
    assert_eq!(c.selection(), "note-bells");
    assert_eq!(c.track_instruments()[0].as_deref(), Some("note-bells"));
}

#[test]
fn tempo_and_count_in_take_what_the_desktop_takes() {
    let mut c = control();
    send(&mut c, json!({"type": "tempo", "bpm": 132})).unwrap();
    assert_eq!(transport(&c)["tempo"], 132.0);
    // Past what the page may ask for, and past what the looper plays.
    assert!(send(&mut c, json!({"type": "tempo", "bpm": 250})).is_err());
    assert!(send(&mut c, json!({"type": "tempo", "bpm": 35})).is_err());
    assert_eq!(transport(&c)["tempo"], 132.0);
    send(&mut c, json!({"type": "countIn", "bars": 2})).unwrap();
    assert_eq!(c.click_lane()["countIn"], 2);
    assert!(send(&mut c, json!({"type": "countIn", "bars": 3})).is_err());
}

#[test]
fn click_volume_is_independent_of_transport_and_accepts_only_integer_percentages() {
    let mut c = control();
    c.take_ops();
    for percent in [100, 39, 0] {
        let message = json!({"type": "clickVolume", "percent": percent});
        send(&mut c, message.clone()).unwrap();
        assert_eq!(c.take_ops(), vec![Op::ClickVolume { percent }]);
        assert_eq!(c.click_lane()["volume"], percent);
        assert_eq!(c.click_lane()["enabled"], false);
        send(&mut c, message).unwrap();
        assert!(c.take_ops().is_empty());
    }
    for invalid in [
        json!(-1),
        json!(101),
        json!(256),
        json!(1.5),
        json!("1"),
        json!(null),
    ] {
        assert!(send(&mut c, json!({"type": "clickVolume", "percent": invalid})).is_err());
    }
    assert!(c.take_ops().is_empty());
    send(&mut c, json!({"type": "countIn", "bars": 1})).unwrap();
    send(&mut c, json!({"type": "click"})).unwrap();
    assert_eq!(c.click_lane()["volume"], 0);
    assert_eq!(c.click_lane()["enabled"], true);
}

#[test]
fn the_metronome_sends_its_clicks_ahead_on_the_renderer_clock() {
    let mut c = control();
    send(&mut c, json!({"type": "tempo", "bpm": 120})).unwrap();
    c.take_ops();
    c.at(2.0);
    // On, with nothing playing: armed (it counts in and clicks with the
    // song); silent until the transport runs.
    send(
        &mut c,
        json!({"type": "click", "action": "set", "enabled": true}),
    )
    .unwrap();
    assert_eq!(c.click_lane()["state"], "armed");
    assert!(c.take_ops().is_empty());
    send(
        &mut c,
        json!({"type": "click", "action": "set", "enabled": false}),
    )
    .unwrap();
    c.take_ops();
    // The click key (a tap): the free metronome sounds.
    send(&mut c, json!({"type": "click"})).unwrap();
    assert_eq!(c.click_lane()["enabled"], true);
    let mut clicks = Vec::new();
    let collect = |ops: Vec<Op>, clicks: &mut Vec<(f64, bool)>| {
        for op in ops {
            if let Op::Click { at, accent, scope } = op {
                assert_eq!(scope, Scope::Metronome);
                clicks.push((at, accent));
            }
        }
    };
    collect(c.take_ops(), &mut clicks);
    // The first is half a tenth of a second ahead, the horizon 0.12 s.
    assert_eq!(
        clicks.first().map(|c| c.0),
        Some(2.0 + transport::TIMING[5])
    );
    let mut now = 2.0;
    while now < 4.0 {
        now += 0.005;
        c.pump(now).unwrap();
        collect(c.take_ops(), &mut clicks);
    }
    assert_eq!(c.click_lane()["state"], "sounding");
    for pair in clicks.windows(2) {
        assert!((pair[1].0 - pair[0].0 - 0.5).abs() < 1e-9, "{pair:?}");
    }
    let accents: Vec<bool> = clicks.iter().map(|c| c.1).collect();
    assert_eq!(&accents[..5], &[true, false, false, false, true]);
    // Never later than the horizon ahead of the clock.
    assert!(clicks.last().unwrap().0 <= now + transport::TIMING[6] + 0.5);
    // A tap again: off, the metronome's clicks from now cancelled.
    send(&mut c, json!({"type": "click"})).unwrap();
    assert_eq!(c.click_lane()["state"], "off");
    assert!(c.take_ops().iter().any(|op| *op
        == Op::CancelClicks {
            scope: Some(Scope::Metronome),
            from: Some(now)
        }));
    c.pump(now + 1.0).unwrap();
    assert!(c.take_ops().is_empty());
}

#[test]
fn tap_tempo_sets_the_tempo_from_the_taps() {
    let mut c = control();
    for n in 0..4 {
        c.at(10.0 + f64::from(n) * 0.5);
        send(&mut c, json!({"type": "click", "action": "tapTempo"})).unwrap();
    }
    assert_eq!(transport(&c)["tempo"], 120.0);
}

#[test]
fn editing_tempo_while_stopped_preserves_the_first_downbeat() {
    let mut c = control();
    assert!(c.load(song()).unwrap());
    c.at(1.25);
    c.change_tempo(72.0).unwrap();
    assert_eq!(transport(&c)["position"], 0.0);
    send(
        &mut c,
        json!({"type": "click", "action": "set", "enabled": true}),
    )
    .unwrap();
    loop_action(&mut c, "play", None, None).unwrap();
    assert!(c.take_ops().iter().any(|op| matches!(
        op,
        Op::Click {
            accent: true,
            scope: Scope::Loop,
            ..
        }
    )));
}

#[test]
fn a_song_plays_on_the_renderer_clock_and_locates() {
    let mut c = control();
    assert!(c.load(song()).unwrap());
    assert_eq!(transport(&c)["state"]["playable"], true);
    loop_action(&mut c, "play", None, None).unwrap();
    assert_eq!(transport(&c)["state"]["phase"], "playing");
    let mut now = 1.0;
    let start = transport(&c)["position"].as_f64().unwrap();
    while now < 2.0 {
        now += 0.01;
        c.pump(now).unwrap();
    }
    let position = transport(&c)["position"].as_f64().unwrap();
    // A second at 100 bpm is about 1.67 beats (the looper's tick is 25 ms).
    assert!(
        position - start > 1.5 && position - start < 1.75,
        "{start} -> {position}"
    );
    loop_action(&mut c, "stop", None, None).unwrap();
    assert_eq!(transport(&c)["state"]["phase"], "paused");
    loop_action(&mut c, "locate", None, Some(4.0)).unwrap();
    assert_eq!(transport(&c)["position"], 4.0);
    loop_action(&mut c, "length", None, Some(16.0)).unwrap();
    assert_eq!(transport(&c)["state"]["beats"], 16.0);
}

#[test]
fn the_boundary_answers_json() {
    let put = |handle: u32, text: &str| {
        let p = note_web_control_input(handle, text.len() as u32);
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), p, text.len()) };
    };
    let read = |handle: u32| -> Value {
        let p = note_web_control_output_ptr(handle);
        let n = note_web_control_output_len(handle) as usize;
        serde_json::from_slice(unsafe { std::slice::from_raw_parts(p, n) }).unwrap()
    };
    put(0, "note-piano");
    let h = note_web_control_new(0.5, 10);
    assert!(h > 0);
    let message = r#"{"type":"click"}"#;
    put(h, message);
    assert_eq!(note_web_control_call(h, 1, 0.5, message.len() as u32), 0);
    let out = read(h);
    assert_eq!(out["handled"], true);
    assert_eq!(out["error"], Value::Null);
    assert_eq!(out["ops"][0]["type"], "click");
    assert_eq!(out["ops"][0]["scope"], "metronome");
    assert_eq!(out["selection"], "note-piano");
    let message = r#"{"type":"on","midi":60}"#;
    put(h, message);
    note_web_control_call(h, 1, 0.5, message.len() as u32);
    assert_eq!(read(h)["handled"], false);
    assert_eq!(note_web_control_call(h, 3, 0.5, 0), 0);
    let lanes = read(h);
    assert_eq!(lanes["click"]["enabled"], true);
    assert_eq!(lanes["transport"]["tempo"], 100.0);
    note_web_control_free(h);
    assert_eq!(note_web_control_call(h, 2, 1.0, 0), 1);
}

#[test]
fn a_keys_moment_comes_from_the_contexts_output_timestamp() {
    // The context's 2.0 s reaches the speaker at 5,020 ms (performance.now());
    // a key at 5,010 ms was heard with the music 10 ms before it, less the
    // renderer's monitor latency (48 frames: 1 ms at 48 kHz).
    let at = heard_from_output(48000, 2.0, 5020.0, 5010.0, 48.0).unwrap();
    assert!((at - (2.0 - 0.010 - 0.001)).abs() < 1e-9, "{at}");
    // The shared rule, with the page's clock standing for both clocks.
    let clock = song_control::OutputClock {
        frame: 96000,
        playback_ns: 5_020_000_000,
        callback_ns: 5_020_000_000,
        mono_ns: 5_020_000_000,
        rate: 48000,
    };
    assert_eq!(Some(at), song_control::heard_at(clock, 5_010_000_000, 48));
    // A context not started (a zero timestamp), a clock without a rate: none.
    assert_eq!(heard_from_output(48000, 0.0, 0.0, 5010.0, 48.0), None);
    assert_eq!(heard_from_output(0, 2.0, 5020.0, 5010.0, 48.0), None);
    assert!(note_web_control_heard(48000, 0.0, 0.0, 1.0, 0.0).is_nan());
    // A capture outside a pass records nothing.
    let mut c = control();
    c.capture(true, 60.0, 0.8, Some(1.0)).unwrap();
    assert_eq!(c.loop_lane().unwrap()["document"], Value::Null);
}

#[test]
fn the_drum_machine_is_edited_played_and_its_hits_sent_as_ops() {
    let mut c = control();
    c.take_ops();
    // Before the engine named its kits a kit change is refused, after it
    // one it has not got is.
    let set_kit = |kit: &str| json!({"type": "drum", "edit": {"kind": "setKit", "kit": kit}, "gesture": null});
    assert!(send(&mut c, set_kit("note-kit-tight")).is_err());
    send(&mut c, json!({"type": "drumKits", "ids": ["note-kit-basement", "note-kit-tight"]})).unwrap();
    assert_eq!(
        send(&mut c, set_kit("nope")).unwrap_err(),
        "There is no drum kit called nope."
    );
    assert_eq!(
        send(&mut c, json!({"type": "drum", "edit": {"kind": "recordHit", "pad": 36, "velocity": 0.8, "quantize": "sixteenth", "strength": 1, "erase": false}})).unwrap_err(),
        "A live pad is a drumHit, not an edit."
    );
    // A step painted: answered as the desktop's receipt; the song has
    // drums now (the engine is told its kit).
    let receipt = send(&mut c, json!({"type": "drum", "edit": {"kind": "paint", "pattern": 0, "voice": 0, "steps": [0, 8], "on": true, "velocity": null}, "gesture": 7})).unwrap().unwrap();
    assert_eq!(receipt["revision"], c.loop_lane().unwrap()["revision"]);
    assert!(receipt.get("drum").is_some());
    let ops = c.take_ops();
    assert!(ops.iter().any(|o| matches!(o, Op::Drums { kit: Some(k), .. } if k == "note-kit-basement")), "{ops:?}");
    assert_eq!(c.drums_lane()["machine"]["kit"], "note-kit-basement");
    send(&mut c, set_kit("note-kit-tight")).unwrap();
    assert!(c.take_ops().iter().any(|o| matches!(o, Op::Drums { kit: Some(k), .. } if k == "note-kit-tight")));
    // A live pad sounds (nothing recorded while stopped); a bad one is
    // refused as the desktop shell refuses it.
    send(&mut c, json!({"type": "drumHit", "pad": 38, "velocity": 0.9, "quantize": "sixteenth", "strength": 1.0, "erase": false})).unwrap();
    assert!(matches!(c.take_ops()[..], [Op::PadHit { pad: 38, voice: 2, step: None, .. }]));
    for bad in [json!({"type": "drumHit", "pad": 60, "velocity": 0.9}), json!({"type": "drumHit", "pad": 38, "velocity": 2.0})] {
        assert_eq!(send(&mut c, bad).unwrap_err(), "Invalid desktop command");
    }
    // Played: the pattern's hits come ahead of their moments; a stop
    // withdraws what is not yet due.
    loop_action(&mut c, "play", None, None).unwrap();
    let mut hits = 0;
    for n in 1..=200 {
        c.pump(1.0 + n as f64 * 0.01).unwrap();
        hits += c.take_ops().iter().filter(|o| matches!(o, Op::Hit { pad: 36, .. })).count();
    }
    assert!(hits >= 2, "the kick played ({hits})");
    assert_eq!(transport(&c)["state"]["phase"], "playing");
    let r = loop_action(&mut c, "stop", None, None);
    assert!(r.is_ok(), "{r:?}");
    c.take_ops();
    for n in 1..=200 {
        c.pump(3.0 + n as f64 * 0.01).unwrap();
        assert!(!c.take_ops().iter().any(|o| matches!(o, Op::Hit { .. })), "no hit after the stop");
    }
    assert_eq!(transport(&c)["state"]["phase"], "paused");
    send(&mut c, json!({"type": "drumFill", "on": true})).unwrap();
}

#[test]
fn the_mixer_keeps_its_strips_and_sends_their_changes_as_ops() {
    let mut c = control();
    c.take_ops();
    let mix = |c: &mut WebControl, strip: u64, key: &str, value: Value| {
        send(c, json!({"type": "mixer", "strip": strip, "key": key, "value": value}))
    };
    // A fader: one op, the value kept (clamped to its range).
    assert_eq!(mix(&mut c, 1, "level", json!(-80.0)), Ok(Some(Value::Null)));
    assert_eq!(c.take_ops(), vec![Op::Strip { strip: 1, key: 0, value: -60.0 }]);
    assert_eq!(c.mixer().strips()[1].level, -60.0);
    // The same value again: nothing to send.
    assert_eq!(mix(&mut c, 1, "level", json!(-60.0)), Ok(Some(Value::Null)));
    assert!(c.take_ops().is_empty());
    // The master's EQ; its pan refused (it has none), as on the desktop.
    let master = TRACK_COUNT as u64;
    mix(&mut c, master, "high", json!(3.0)).unwrap();
    assert_eq!(c.take_ops(), vec![Op::Strip { strip: TRACK_COUNT, key: 4, value: 3.0 }]);
    assert_eq!(mix(&mut c, master, "pan", json!(0.5)), Err("Invalid native mixer control.".into()));
    assert_eq!(mix(&mut c, master + 1, "level", json!(0.0)), Err("Invalid desktop command".into()));
    assert_eq!(mix(&mut c, 0, "volume", json!(0.0)), Err("Unknown mixer key".into()));
    assert_eq!(mix(&mut c, 0, "level", Value::Null), Err("Invalid desktop command".into()));
    assert!(c.take_ops().is_empty());
    // The lane carries the strips as the desktop's preferences do.
    let lane = c.mixer_lane();
    assert_eq!(lane["track1"]["level"], -60.0);
    assert_eq!(lane["master"]["high"], 3.0);
    assert!(lane["master"].get("pan").is_none());
    assert_eq!(c.message(&json!({"type": "metering", "enabled": true})), Ok(Some(Value::Null)));
    // The display's spectrum: a strip, none, one past the master (none).
    for (strip, want) in [(json!(2), Some(2)), (Value::Null, None), (json!(master + 1), None)] {
        send(&mut c, json!({"type": "spectrum", "strip": strip})).unwrap();
        assert_eq!(c.take_ops(), vec![Op::Spectrum { strip: want }]);
    }
    // A track removed from the middle: the later tracks' strips move up
    // with them, sent as every strip at once; its undo moves them back.
    for _ in 0..3 {
        loop_action(&mut c, "addTrack", None, None).unwrap();
    }
    mix(&mut c, 2, "pan", json!(0.5)).unwrap();
    c.take_ops();
    loop_action(&mut c, "removeTrack", Some(1), None).unwrap();
    let strips = c.take_ops().into_iter().find_map(|op| match op {
        Op::Strips { strips } => Some(strips),
        _ => None,
    });
    let strips = strips.expect("the strips moved");
    assert_eq!(strips[1].pan, Some(0.5), "Track 3's strip is Track 2's now");
    assert_eq!(strips[1].level, 0.0);
    assert_eq!(strips[0].level, 0.0);
    assert_eq!(strips[TRACK_COUNT].high, 3.0, "the master stays");
    loop_action(&mut c, "undo", None, None).unwrap();
    assert_eq!(c.mixer().strips()[1].level, -60.0, "Track 2's own strip back");
    assert_eq!(c.mixer().strips()[2].pan, Some(0.5));
}

/// A longer song: four tracks, a part every 8 bars, two notes a beat.
fn long_song(beats: u32) -> looper::Document {
    let mut layers = Vec::new();
    for track in 0..4u32 {
        for start in (0..beats).step_by(32) {
            let notes: Vec<Value> = (0..64u32)
                .map(|k| json!({"beat": f64::from(start) + f64::from(k) * 0.5, "midi": 40 + track * 9 + (k * 5 % 12), "duration": 0.45, "velocity": 0.7}))
                .collect();
            layers.push(json!({"track": track, "span": [start, start + 32], "notes": notes}));
        }
    }
    crate::loop_format::sanitize(&json!({"version": 2, "length": beats, "layers": layers}), TRACK_COUNT)
        .unwrap()
        .into()
}
/// The host's lanes composed from `lanes_since` are exactly the whole
/// lanes, now: what the page receives is unchanged.
fn check_lanes(c: &mut WebControl, host: &mut LanesSince, step: &str) -> Vec<&'static str> {
    let answer = c.lanes_since(&host.held.clone());
    let changed = host.take(&answer);
    assert_eq!(host.compose_loop(), c.loop_lane().unwrap(), "{step}: loop");
    assert_eq!(host.compose_transport(), c.transport_lane(), "{step}: transport");
    assert_eq!(host.click, c.click_lane(), "{step}: click");
    assert_eq!(host.drums, c.drums_lane(), "{step}: drums");
    assert_eq!(host.mixer, c.mixer_lane(), "{step}: mixer");
    changed
}

#[test]
fn the_lanes_since_a_revision_compose_the_whole_lanes_through_a_session() {
    let mut c = control();
    let mut host = LanesSince::default();
    let mut now = 1.0;
    let mut steps = 0;
    let mut step = |c: &mut WebControl, host: &mut LanesSince, now: &mut f64, what: &str, pumps: u32| {
        for _ in 0..pumps {
            *now += 0.01;
            c.pump(*now).unwrap();
            c.take_ops();
        }
        steps += 1;
        check_lanes(c, host, what)
    };
    // Every part comes on the first read.
    let first = step(&mut c, &mut host, &mut now, "start", 0);
    assert_eq!(first, vec!["loop", "transport", "click", "drums", "mixer"]);
    // Nothing changed: no part at all.
    assert!(step(&mut c, &mut host, &mut now, "again", 0).is_empty());
    assert!(c.load(long_song(128)).unwrap());
    step(&mut c, &mut host, &mut now, "loaded", 0);
    send(&mut c, json!({"type": "drumKits", "ids": ["note-kit-basement"]})).unwrap();
    send(&mut c, json!({"type": "drum", "edit": {"kind": "paint", "pattern": 0, "voice": 0, "steps": [0, 8], "on": true, "velocity": null}, "gesture": 7})).unwrap();
    send(&mut c, json!({"type": "mixer", "strip": 1, "key": "level", "value": -6.0})).unwrap();
    send(&mut c, json!({"type": "click", "action": "set", "enabled": true})).unwrap();
    let changed = step(&mut c, &mut host, &mut now, "drums, mixer, click", 0);
    for lane in ["loop", "drums", "mixer", "click"] {
        assert!(changed.contains(&lane), "{lane} in {changed:?}");
    }
    // Playing: only the transport (and the click's beat) moves.
    loop_action(&mut c, "play", None, None).unwrap();
    step(&mut c, &mut host, &mut now, "play", 0);
    for n in 0..20 {
        let changed = step(&mut c, &mut host, &mut now, &format!("playing {n}"), 10);
        assert!(!changed.contains(&"loop"), "playing {n}: {changed:?}");
        assert!(!changed.contains(&"drums"));
    }
    loop_action(&mut c, "stop", None, None).unwrap();
    // A recording pass on track 2 that gathers notes, a key held across
    // polls: the drafted notes come once each, not on every poll.
    loop_action(&mut c, "arm", Some(1), None).unwrap();
    loop_action(&mut c, "record", None, None).unwrap();
    step(&mut c, &mut host, &mut now, "record", 0);
    for k in 0..40 {
        let midi = 48.0 + f64::from(k % 12);
        c.capture(true, midi, 0.7, Some(now)).unwrap();
        step(&mut c, &mut host, &mut now, &format!("key {k} down"), 10);
        let draft = host.held.draft;
        step(&mut c, &mut host, &mut now, &format!("key {k} held"), 5);
        assert_eq!(host.held.draft, draft, "a held key moves no drafted note");
        c.capture(false, midi, 0.0, Some(now)).unwrap();
        step(&mut c, &mut host, &mut now, &format!("key {k} up"), 10);
    }
    let pass = c.transport_lane()["pass"].as_array().unwrap().len();
    assert!(pass >= 40, "the pass holds the notes ({pass})");
    let (song, draft) = (host.held.song, host.held.draft);
    for n in 0..5 {
        step(&mut c, &mut host, &mut now, &format!("pass {n}"), 10);
    }
    assert_eq!((host.held.song, host.held.draft), (song, draft), "only the playhead moved");
    loop_action(&mut c, "stop", None, None).unwrap();
    step(&mut c, &mut host, &mut now, "recorded", 0);
    loop_action(&mut c, "undo", None, None).unwrap();
    step(&mut c, &mut host, &mut now, "undo", 0);
    loop_action(&mut c, "redo", None, None).unwrap();
    step(&mut c, &mut host, &mut now, "redo", 0);
    // A track removed from the middle, and back.
    loop_action(&mut c, "removeTrack", Some(1), None).unwrap();
    step(&mut c, &mut host, &mut now, "removed", 0);
    loop_action(&mut c, "undo", None, None).unwrap();
    step(&mut c, &mut host, &mut now, "removal undone", 0);
    send(&mut c, json!({"type": "tempo", "bpm": 132})).unwrap();
    step(&mut c, &mut host, &mut now, "tempo", 0);
    loop_action(&mut c, "clear", None, None).unwrap();
    step(&mut c, &mut host, &mut now, "cleared", 0);
    assert!(steps > 100);
    // A second host (a fresh page) gets everything at once.
    let mut fresh = LanesSince::default();
    check_lanes(&mut c, &mut fresh, "fresh");
}

#[test]
fn a_poll_with_nothing_changed_sends_no_part_and_the_answer_names_the_next_timer() {
    let mut c = control();
    assert!(c.load(long_song(256)).unwrap());
    let mut host = LanesSince::default();
    check_lanes(&mut c, &mut host, "first");
    let answer = c.lanes_since(&host.held);
    assert!(answer.len() < 200, "{answer}");
    assert!(answer.starts_with("{\"revisions\":{") && !answer.contains("notes"));
    // Stopped, nothing runs: no timer; playing, the looper's tick.
    assert_eq!(c.next_due(), None);
    loop_action(&mut c, "play", None, None).unwrap();
    let next = c.next_due().expect("the looper ticks");
    assert!(next > 1.0 && next <= 1.0 + 0.025 + 1e-9, "{next}");
    loop_action(&mut c, "stop", None, None).unwrap();
    assert_eq!(c.next_due(), None);
}

#[test]
fn a_pass_sends_each_drafted_note_once_and_a_fresh_host_gets_them_all() {
    let mut c = control();
    assert!(c.load(long_song(64)).unwrap());
    loop_action(&mut c, "record", None, None).unwrap();
    let mut host = LanesSince::default();
    check_lanes(&mut c, &mut host, "record");
    let mut now = 1.0;
    let mut sizes = Vec::new();
    for k in 0..30 {
        c.capture(true, 50.0 + f64::from(k % 7), 0.7, Some(now)).unwrap();
        for _ in 0..10 {
            now += 0.01;
            c.pump(now).unwrap();
        }
        c.capture(false, 50.0 + f64::from(k % 7), 0.0, Some(now)).unwrap();
        let answer = c.lanes_since(&host.held.clone());
        let draft: Value = serde_json::from_str::<Value>(&answer).unwrap()["draft"].clone();
        if k > 0 {
            assert!(draft["from"].as_u64().unwrap() > 0, "note {k}: only the new note ({draft})");
        }
        sizes.push(draft["notes"].as_array().unwrap().len());
        host.take(&answer);
        assert_eq!(host.compose_transport(), c.transport_lane(), "note {k}");
    }
    assert!(sizes.iter().all(|n| *n <= 2), "{sizes:?}");
    // A host that missed a change, and a fresh one: every drafted note.
    let mut behind = LanesSince::default();
    check_lanes(&mut c, &mut behind, "fresh");
    c.capture(true, 70.0, 0.7, Some(now)).unwrap();
    c.pump(now + 0.05).unwrap();
    c.capture(false, 70.0, 0.0, Some(now + 0.05)).unwrap();
    check_lanes(&mut c, &mut host, "the first host, one step on");
    c.capture(true, 71.0, 0.7, Some(now + 0.1)).unwrap();
    c.pump(now + 0.15).unwrap();
    c.capture(false, 71.0, 0.0, Some(now + 0.15)).unwrap();
    check_lanes(&mut c, &mut host, "again");
    check_lanes(&mut c, &mut behind, "a host two changes behind");
}

#[test]
fn a_version_nine_song_keeps_its_movement_through_open_and_save() {
    let moves = json!([{"to": "k1", "points": [[0.0, 0.2], [2.0, 0.9]]}]);
    let mut c = control();
    let song = json!({"version": 9, "length": 4, "layers": [{"track": 0, "span": [0.0, 4.0],
        "notes": [{"beat": 0, "duration": 1, "midi": 60, "velocity": 0.5}], "moves": moves}]});
    c.open_song(song.clone()).unwrap();
    let saved = c.save_song(None).unwrap();
    assert_eq!(saved["version"], 9);
    assert_eq!(saved["layers"][0]["moves"], moves);
    // A part this build cannot read is refused, never dropped.
    let mut odd = song;
    odd["layers"][0]["moves"][0]["curve"] = json!("ease");
    assert!(c
        .open_song(odd)
        .unwrap_err()
        .to_string()
        .contains("unsupported"));
    // Without movement the file says what it always said.
    let still = json!({"version": 8, "length": 4, "layers": [{"track": 0,
        "notes": [{"beat": 0, "duration": 1, "midi": 60, "velocity": 0.5}]}]});
    c.open_song(still).unwrap();
    let saved = c.save_song(None).unwrap();
    assert_eq!(saved["version"], 8);
    assert!(saved["layers"][0].get("moves").is_none());
}

/// Undo and Redo on the website: what a hand sets is a step of the looper's
/// one history, as on the desktop.
#[test]
fn undo_takes_back_what_a_hand_sets_as_on_the_desktop() {
    fn state(c: &mut WebControl) -> Value {
        c.take_ops();
        let mut song = c.loop_lane().unwrap()["document"].take();
        // What each track plays: one with none of its own plays the player's.
        if let Some(song) = song.as_object_mut() {
            song.remove("instruments");
        }
        let player = c.selection().to_owned();
        let plays: Vec<_> = c
            .track_instruments()
            .iter()
            .map(|own| own.as_deref().unwrap_or(&player).to_owned())
            .collect();
        let sound = match c.run_loop(Command::Query(looper::Query::Sound)).unwrap() {
            Response::Sound(sound) => sound,
            _ => panic!("sound"),
        };
        json!([
            song,
            plays,
            c.mixer_lane(),
            c.transport_lane()["tempo"],
            sound.map(|s| *s),
        ])
    }
    /// `edit` is one step, whatever number of moves it took.
    fn one_step(c: &mut WebControl, what: &str, edit: impl FnOnce(&mut WebControl)) {
        // (Choices less than half a second apart may join.)
        c.pump(c.wall + 1.0).unwrap();
        let before = state(c);
        edit(c);
        let after = state(c);
        assert_ne!(before, after, "{what} changed something");
        loop_action(c, "undo", None, None).unwrap();
        assert_eq!(state(c), before, "{what} undone");
        loop_action(c, "redo", None, None).unwrap();
        assert_eq!(state(c), after, "{what} redone");
    }
    let mut c = control();
    assert!(c.load(song()).unwrap());
    // With no history Undo does nothing.
    let opened = state(&mut c);
    assert_eq!(transport(&c)["canUndo"], false);
    loop_action(&mut c, "undo", None, None).unwrap();
    assert_eq!(state(&mut c), opened);

    one_step(&mut c, "a tempo typed", |c| {
        send(c, json!({"type": "tempo", "bpm": 90})).unwrap();
    });
    one_step(&mut c, "a tempo drag", |c| {
        for bpm in 100..120 {
            send(c, json!({"type": "tempo", "bpm": bpm, "gesture": 11})).unwrap();
        }
    });
    one_step(&mut c, "a run of taps", |c| {
        let from = c.wall;
        for tap in 0..5 {
            c.at(from + f64::from(tap) * 0.4);
            send(c, json!({"type": "click", "action": "tapTempo"})).unwrap();
        }
    });
    for (strip, name) in [(0, "a track's fader"), (TRACK_COUNT, "the Master's level")] {
        one_step(&mut c, name, |c| {
            for level in 1..9 {
                send(c, json!({"type": "mixer", "strip": strip, "key": "level", "value": -level, "gesture": 12 + strip}))
                    .unwrap();
            }
        });
    }
    one_step(&mut c, "the Master's EQ", |c| {
        send(c, json!({"type": "mixer", "strip": TRACK_COUNT, "key": "high", "value": 3})).unwrap();
    });
    one_step(&mut c, "a knob", |c| {
        for k in 1..5 {
            let sound = json!({"tracks": [{"controls": {"instrument": "note-electric-piano", "values": {"k1": f64::from(k) / 10.0}}}]});
            c.hand_song_sound(sound, Some(40)).unwrap();
        }
    });
    // The instrument opens as itself; the earlier one keeps its own knobs.
    one_step(&mut c, "an instrument chosen", |c| {
        send(c, json!({"type": "instrument", "id": "note-organ"})).unwrap();
        let Response::Sound(sound) = c.run_loop(Command::Query(looper::Query::Sound)).unwrap() else {
            panic!("sound")
        };
        let kept = sound.unwrap().tracks[0].controls.clone().unwrap();
        assert_eq!((kept.instrument.as_str(), kept.values["k1"]), ("note-electric-piano", 0.4));
    });
    one_step(&mut c, "Clear all", |c| {
        loop_action(c, "clear", None, None).unwrap();
        assert_eq!(c.loop_lane().unwrap()["document"], Value::Null);
    });

    // An empty song has no document: the page is told the sound to show, once.
    let told = |c: &mut WebControl| -> Vec<Option<f64>> {
        let ops = c.take_ops().into_iter();
        ops.filter_map(|op| match op {
            Op::SongSound { sound } => {
                Some(sound.and_then(|s| s.tracks[0].attitude.as_ref()?.axes.first().copied()))
            }
            _ => None,
        })
        .collect()
    };
    let mut c = control();
    let square = json!({"tracks": [{"attitude": {"character": "worn-cassette", "axes": [0.9, 0.5]}}]});
    c.hand_song_sound(square, None).unwrap();
    assert!(told(&mut c).is_empty(), "the page's own change");
    c.pump(c.wall + 1.0).unwrap();
    send(&mut c, json!({"type": "instrument", "id": "note-organ"})).unwrap();
    assert_eq!(c.loop_lane().unwrap()["document"], Value::Null);
    assert_eq!(told(&mut c), [None], "it opens as itself");
    for (action, worn) in [("undo", Some(0.9)), ("undo", None), ("redo", Some(0.9)), ("redo", None)] {
        loop_action(&mut c, action, None, None).unwrap();
        assert_eq!(told(&mut c), [worn], "{action}");
    }

    // The page keeps an instrument's own voice: it is told what to put back.
    let voice = |release: f64| json!({"attack": 0.01, "release": release, "brightness": 4000.0, "reverb": 0.2});
    send(&mut c, json!({"type": "voice", "id": "note-organ", "before": voice(0.5), "after": voice(1.5)})).unwrap();
    for (action, release) in [("undo", 0.5), ("redo", 1.5)] {
        c.take_ops();
        loop_action(&mut c, action, None, None).unwrap();
        let ops = c.take_ops();
        assert!(
            ops.iter().any(|op| matches!(op, Op::Voice { id, release: r, .. } if id == "note-organ" && *r == release)),
            "{action}: {ops:?}"
        );
    }
}
