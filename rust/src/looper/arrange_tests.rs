//! Arrangement policy (docs/recording/ARRANGE-PLAN.md): every part keeps a
//! span (D1, D5), moves anywhere its span fits (D2), loops live (D3), butts
//! against its neighbours, copies with its audio, and keeps its key.
use super::recording_tests::{audio_config, close, played, played_audio, sounding, Host};
use super::*;

fn region_move(host: &mut Host, looper: &Looper, index: f64, delta: f64) -> bool {
    host.bool(
        looper,
        Command::RegionMove {
            index,
            delta,
            track: None,
        },
    )
}
fn regions(host: &mut Host, looper: &Looper) -> Vec<Region> {
    let Response::Regions(view) = host.run(looper, Command::Regions) else {
        panic!("regions")
    };
    view.regions
}
fn spans(host: &mut Host, looper: &Looper) -> Vec<[f64; 2]> {
    host.document(looper)
        .layers
        .iter()
        .map(|l| l.span.unwrap())
        .collect()
}
fn audio_song(host: &mut Host, looper: &Looper, layers: serde_json::Value) {
    host.load(
        looper,
        serde_json::json!({"version":3,"length":16,"kinds":["audio","midi"],"layers":layers}),
    );
}

#[test]
fn an_old_song_opens_with_its_derived_spans_and_round_trips_unchanged() {
    // A song saved before parts kept spans (D5).
    let old = serde_json::json!({"version":2,"length":16,"layers":[
        {"track":0,"notes":[{"id":1,"beat":0.13,"duration":0.5,"midi":60,"velocity":0.7},
                            {"id":3,"beat":5.37,"duration":0.75,"midi":64,"velocity":0.8}]},
        {"track":1,"notes":[{"id":2,"beat":9.17,"duration":0.6,"midi":67,"velocity":0.6}]},
        {"track":1,"notes":[{"id":4,"beat":20,"duration":1,"midi":69,"velocity":0.6}]}]});
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, old.clone());
    // The bounds the parts were drawn with: whole bars around their notes,
    // inside the song (a part past the song's end keeps its own bars).
    assert_eq!(
        spans(&mut host, &looper),
        [[0.0, 8.0], [8.0, 12.0], [20.0, 24.0]]
    );
    let regions = regions(&mut host, &looper);
    assert_eq!((regions[0].start, regions[0].end), (0.0, 8.0));
    assert_eq!((regions[1].start, regions[1].end), (8.0, 12.0));
    // They sound exactly as stored: the spans hide nothing.
    assert_eq!(sounding(&mut host, &looper), [60.0, 64.0, 67.0, 69.0]);
    let heard = played(&mut host, &looper);
    // The document keeps everything else, still version 2, and once saved
    // it reopens identically.
    let doc = host.document(&looper);
    assert_eq!(doc.version, 2);
    let stored = serde_json::to_value(&doc).unwrap();
    assert!(stored.get("kinds").is_none());
    assert!(stored["layers"]
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l.get("loopEnd").is_none() && l.get("audio").is_none()));
    for (a, b) in stored["layers"]
        .as_array()
        .unwrap()
        .iter()
        .zip(old["layers"].as_array().unwrap())
    {
        let notes = |v: &serde_json::Value| -> Vec<LoopNote> {
            serde_json::from_value(v["notes"].clone()).unwrap()
        };
        assert_eq!(notes(a), notes(b));
    }
    let again = Looper::new(Config::default());
    let mut other = Host::new();
    other.load(&again, stored.clone());
    assert_eq!(
        serde_json::to_value(other.document(&again)).unwrap(),
        stored
    );
    assert_eq!(played(&mut other, &again), heard);
}

#[test]
fn a_recorded_part_ends_on_the_beat_after_its_last_release() {
    // D1 as amended: the empty time it took to reach Stop is clipped away.
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    // A first take waits for its first note (beat 0); its last note is
    // released at beat 3.3 and Stop comes two bars later, at beat 11.3.
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 1.0);
    host.press(&looper, 60.0);
    host.tick_to(&looper, 1.25);
    host.lift(&looper, 60.0);
    host.tick_to(&looper, 2.25);
    host.press(&looper, 62.0);
    host.tick_to(&looper, 2.65);
    host.lift(&looper, 62.0);
    host.tick_to(&looper, 6.65);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.length, 12.0, "the song keeps the bars recorded");
    assert_eq!(doc.layers[0].span, Some([0.0, 4.0]));
    // Undo of the record step removes the whole part.
    host.run(&looper, Command::Undo);
    assert!(matches!(
        host.run(&looper, Command::Snapshot),
        Response::Document(None)
    ));
    host.run(&looper, Command::Redo);
    // An overdub from beat 5 (inside bar 2) starts at that bar and ends on
    // the beat after its note (released at 6.5), not where it stopped.
    host.run(&looper, Command::Locate(5.0));
    let t = host.time;
    host.run(&looper, Command::Record);
    host.tick_to(&looper, t + 0.5);
    host.press(&looper, 64.0);
    host.tick_to(&looper, t + 0.75);
    host.lift(&looper, 64.0);
    host.tick_to(&looper, t + 2.0);
    host.run(&looper, Command::Finish(String::new()));
    let doc = host.document(&looper);
    assert_eq!(doc.layers[1].span, Some([4.0, 7.0]));
    // The edge trim still sets it as before.
    assert!(host.bool(
        &looper,
        Command::RegionTrim {
            index: 1.0,
            start: 4.0,
            end: 8.0
        }
    ));
    assert_eq!(host.document(&looper).layers[1].span, Some([4.0, 8.0]));
}

#[test]
fn a_cycle_recording_keeps_the_cycles_span() {
    for takes in [false, true] {
        let looper = Looper::new(Config {
            midi_cycle_takes: takes,
            ..Config::default()
        });
        let mut host = Host::new();
        host.load(
            &looper,
            serde_json::json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]}),
        );
        // Passes of a one-bar (2 s) loop on track 2, each with an early
        // note: the parts stay the loop's full length.
        host.run(&looper, Command::Arm(1.0));
        host.run(&looper, Command::Record);
        for (on, off, midi) in [(0.25, 0.5, 67.0), (2.3, 2.4, 69.0), (4.2, 4.4, 72.0)] {
            host.tick_to(&looper, on);
            host.press(&looper, midi);
            host.tick_to(&looper, off);
            host.lift(&looper, midi);
        }
        host.tick_to(&looper, 4.9);
        host.run(&looper, Command::Finish(String::new()));
        let doc = host.document(&looper);
        let parts: Vec<_> = doc.layers.iter().filter(|l| l.track == 1.0).collect();
        assert_eq!(parts.len(), if takes { 3 } else { 1 }, "takes: {takes}");
        assert!(
            parts.iter().all(|l| l.span == Some([0.0, 4.0])),
            "takes: {takes}: {:?}",
            parts.iter().map(|l| l.span).collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_recording_with_no_notes_makes_no_part() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":8,"layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]}),
    );
    host.run(&looper, Command::Arm(1.0));
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 2.0);
    host.run(&looper, Command::Finish(String::new()));
    assert_eq!(host.document(&looper).layers.len(), 1);
}

#[test]
fn moving_a_trimmed_part_preserves_the_hidden_notes_at_the_song_boundary() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    // A quantized note played early (3.8, placed at 4) once held the part
    // off beat 0; a trimmed part's hidden note before it did too (D2).
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":16,"quantize":[1,0],"layers":[
            {"track":0,"notes":[{"id":1,"beat":4,"raw":3.8,"midi":60,"duration":0.5,"velocity":0.7}]},
            {"track":1,"span":[8,12],"trimmed":true,"notes":[
                {"id":2,"beat":5,"midi":62,"duration":0.5,"velocity":0.7},
                {"id":3,"beat":9,"midi":64,"duration":0.5,"velocity":0.7}]}]}),
    );
    assert_eq!(regions(&mut host, &looper)[0].move_limits[0], -4.0);
    assert!(region_move(&mut host, &looper, 0.0, -4.0));
    let doc = host.document(&looper);
    assert_eq!(doc.layers[0].span, Some([0.0, 4.0]));
    assert_eq!(doc.layers[0].notes[0].beat, 0.0);
    assert_eq!(doc.layers[0].notes[0].raw, Some(0.0));
    // The visible edge can reach zero. Its hidden prefix travels with
    // it, stays silent and can be uncovered again after a reload.
    assert_eq!(regions(&mut host, &looper)[1].move_limits[0], -8.0);
    assert!(region_move(&mut host, &looper, 1.0, -80.0));
    let moved = assert_reopens(&mut host, &looper);
    assert_eq!(moved.layers[1].span, Some([0.0, 4.0]));
    assert_eq!(moved.layers[1].notes[0].beat, -3.0);
    assert_eq!(moved.layers[1].notes[1].beat, 1.0);
    assert_eq!(sounding(&mut host, &looper), [60., 64.]);
    host.run(&looper, Command::Undo);
    assert_eq!(host.document(&looper).layers, doc.layers);
    host.run(&looper, Command::Redo);
    assert_eq!(host.document(&looper).layers, moved.layers);
    let fresh = Looper::new(Config::default());
    host.load(&fresh, serde_json::to_value(&moved).unwrap());
    assert_eq!(played(&mut host, &fresh), [60., 64.]);
    assert!(region_move(&mut host, &fresh, 1., 8.));
    assert!(super::recording_tests::trim(&mut host, &fresh, 1., 0., 12.));
    assert_eq!(sounding(&mut host, &fresh), [60., 62., 64.]);
    assert_eq!(host.document(&fresh).layers[1].notes, doc.layers[1].notes);
}

#[test]
fn a_fractional_left_trim_moves_to_zero_with_all_takes_and_repeats() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, serde_json::json!({"version":2,"length":128,"layers":[
        {"track":0,"group":1,"take":1,"active":true,"span":[0,96],"notes":[
            {"id":1,"beat":0,"midi":48,"duration":1,"velocity":0.8},
            {"id":2,"beat":33.25,"midi":60,"duration":1,"velocity":0.7}]},
        {"track":0,"group":1,"take":2,"active":false,"span":[0,96],"notes":[
            {"id":3,"beat":1,"midi":54,"duration":1,"velocity":0.5}]}]}));
    assert!(super::recording_tests::trim(&mut host, &looper, 0., 32.925, 96.));
    assert!(host.bool(&looper, Command::RegionLoop(0., 1.)));
    let before = host.document(&looper);
    assert!(region_move(&mut host, &looper, 0., -32.925));
    let after = assert_reopens(&mut host, &looper);
    for (old, new) in before.layers.iter().zip(&after.layers) {
        assert_eq!(new.span, Some([0., 96. - 32.925]));
        assert_eq!(old.notes.len(), new.notes.len());
        assert!(close(new.loop_end.unwrap(), old.loop_end.unwrap() - 32.925));
    }
    assert_eq!(sounding(&mut host, &looper), [60.]);
    assert!(close(after.layers[0].notes[1].beat, 0.325));
    assert!(region_move(&mut host, &looper, 0., 32.925));
    assert!(super::recording_tests::trim(&mut host, &looper, 0., 0., 96.));
    assert_eq!(sounding(&mut host, &looper), [48., 60.]);
}

#[test]
fn a_hidden_pickup_does_not_snap_onto_the_downbeat() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, serde_json::json!({"version":2,"length":16,"quantize":[1,0],
        "layers":[{"track":0,"trimmed":true,"span":[4.125,8],"notes":[
            {"id":1,"beat":4,"raw":4.1,"midi":48,"duration":0.5,"velocity":0.7},
            {"id":2,"beat":5,"raw":5.1,"midi":60,"duration":0.5,"velocity":0.7}]}]}));
    assert!(region_move(&mut host, &looper, 0., -3.3));
    assert_eq!(sounding(&mut host, &looper), [60.]);
    assert!(region_move(&mut host, &looper, 0., -4.125));
    assert_eq!(sounding(&mut host, &looper), [60.]);
    let doc = assert_reopens(&mut host, &looper);
    let mut invalid = serde_json::to_value(&doc).unwrap();
    invalid["layers"][0]["trimmed"] = serde_json::json!(false);
    assert!(loop_format::sanitize(&invalid, 2).is_none());
    invalid["layers"][0]["trimmed"] = serde_json::json!(true);
    invalid["layers"][0]["notes"][0]["raw"] = serde_json::json!(0.0);
    assert!(loop_format::sanitize(&invalid, 2).is_none());
}

#[test]
fn reopening_a_pickup_straddling_zero_keeps_both_onsets_valid() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, serde_json::json!({"version":2,"length":16,"quantize":[1,0],
        "layers":[{"track":0,"trimmed":true,"span":[4.125,8],"notes":[
            {"id":1,"beat":4,"raw":4.1,"midi":48,"duration":0.5,"velocity":0.7},
            {"id":2,"beat":5,"raw":5.1,"midi":60,"duration":0.5,"velocity":0.7}]}]}));
    assert!(region_move(&mut host, &looper, 0., -4.05));
    assert_eq!(sounding(&mut host, &looper), [60.]);
    assert_reopens(&mut host, &looper);
    assert!(super::recording_tests::trim(&mut host, &looper, 0., 0., 3.95));
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(doc.layers[0].notes[0].beat, 0.);
    assert!(close(doc.layers[0].notes[0].raw.unwrap(), 0.05));
    assert_eq!(sounding(&mut host, &looper), [48., 60.]);
}

#[test]
fn trimming_and_reopening_a_repeated_part_preserves_its_music() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    super::recording_tests::four_note_part(&mut host, &looper);
    assert!(host.bool(&looper, Command::RegionLoop(0., 40.)));
    let before = host.document(&looper);
    assert!(!super::recording_tests::trim(&mut host, &looper, 0., 0., 1.));
    assert!(super::recording_tests::trim(&mut host, &looper, 0., 0., 4.));
    let saved = assert_reopens(&mut host, &looper);
    assert_eq!(saved.layers[0].loop_end, Some(328.));
    let fresh = Looper::new(Config::default());
    host.load(&fresh, serde_json::to_value(saved).unwrap());
    assert!(super::recording_tests::trim(&mut host, &fresh, 0., 0., 8.));
    let after = host.document(&fresh);
    assert_eq!(after.layers[0].notes, before.layers[0].notes);
    assert_eq!(after.layers[0].loop_end, before.layers[0].loop_end);
    assert_eq!(sounding(&mut host, &fresh), [60., 62., 65., 67.]);
    // A seek into a repeat resumes a held note, even between onsets.
    host.run(&fresh, Command::Locate(13.25));
    host.events.clear();
    host.run(&fresh, Command::Play);
    assert!(host.ons().iter().any(|(midi, _)| *midi == 65.));
}

#[test]
fn parts_butt_end_to_end_without_bar_rounding() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[
            {"track":0,"span":[0.5,3.25],"notes":[{"beat":1,"midi":60,"duration":0.5,"velocity":0.7}]}]}),
    );
    // Duplicate lands against the part's end.
    let Response::OptionalNumber(Some(copy)) = host.run(
        &looper,
        Command::RegionDuplicate {
            index: 0.0,
            to: None,
            track: None,
        },
    ) else {
        panic!("duplicate")
    };
    assert_eq!(spans(&mut host, &looper)[copy as usize], [3.25, 6.0]);
    // Duplicate-to and paste go exactly where they are asked.
    let Response::OptionalNumber(Some(copy)) = host.run(
        &looper,
        Command::RegionDuplicate {
            index: 0.0,
            to: Some(6.0),
            track: None,
        },
    ) else {
        panic!("duplicate to")
    };
    assert_eq!(spans(&mut host, &looper)[copy as usize], [6.0, 8.75]);
    let Response::Clip(Some(clip)) = host.run(&looper, Command::RegionsCopy(vec![0.0])) else {
        panic!("copy")
    };
    let Response::Indexes(Some(made)) = host.run(
        &looper,
        Command::RegionsPaste {
            clip: Some(PastedClip {
                regions: vec![],
                complete: Some(clip),
            }),
            track: Some(1.0),
            beat: Some(8.75),
        },
    ) else {
        panic!("paste")
    };
    assert_eq!(spans(&mut host, &looper)[made[0]], [8.75, 11.5]);
    // A move butts a part against another exactly.
    assert!(region_move(&mut host, &looper, made[0] as f64, -0.5));
    assert_eq!(spans(&mut host, &looper)[made[0]], [8.25, 11.0]);
}

#[test]
fn butted_audio_parts_hand_over_on_the_same_beat() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    // A take split in two, and another take butted after it.
    audio_song(
        &mut host,
        &looper,
        serde_json::json!([
            {"track":0,"notes":[],"span":[0,2],"audio":{"id":"take-1","at":0}},
            {"track":0,"notes":[],"span":[2,4],"audio":{"id":"take-1","at":0}},
            {"track":0,"notes":[],"span":[4,6],"audio":{"id":"take-2","at":4}}]),
    );
    let played = played_audio(&mut host, &looper, 3.5);
    assert_eq!(played.len(), 3, "each part plays once: {played:?}");
    for pair in played.windows(2) {
        // The next part starts on the frame the last one ends.
        assert!(close(pair[0].3, pair[1].1), "{pair:?}");
    }
    assert!(close(played[1].2, 2.0) && close(played[2].2, 0.0));
}

#[test]
fn a_live_loop_repeats_audio_and_travels_with_its_part() {
    let looper = Looper::new(audio_config());
    let mut host = Host::new();
    audio_song(
        &mut host,
        &looper,
        serde_json::json!([{"track":0,"notes":[],"span":[1,3],"audio":{"id":"take-1","at":0.5}}]),
    );
    assert!(host.bool(&looper, Command::RegionLoop(0.0, 2.5)));
    let doc = host.document(&looper);
    assert_eq!(doc.layers[0].loop_end, Some(8.0));
    // Saved, it keeps its loop (an optional field, version unchanged).
    let stored = serde_json::to_value(&doc).unwrap();
    assert_eq!(stored["layers"][0]["loopEnd"], 8.0);
    assert_eq!(stored["version"], 3, "audio, not the loop, needs version 3");
    let reopened = loop_format::sanitize_audio(&stored, 2).unwrap();
    assert_eq!(reopened.layers[0].loop_end, Some(8.0));
    let region = &regions(&mut host, &looper)[0];
    assert_eq!((region.end, region.loop_end), (3.0, Some(8.0)));
    // Each repeat plays the take from the same place in the part; the last
    // is cut at the loop's end.
    let played = played_audio(&mut host, &looper, 4.5);
    let starts: Vec<(f64, f64, f64)> = played.iter().map(|c| (c.1, c.2, c.3)).collect();
    assert_eq!(starts.len(), 4);
    for ((start, offset, end), (s, o, e)) in starts.iter().zip([
        (1.0, 0.5, 3.0),
        (3.0, 0.5, 5.0),
        (5.0, 0.5, 7.0),
        (7.0, 0.5, 8.0),
    ]) {
        assert!(
            close(*start, s) && close(*offset, o) && close(*end, e),
            "{starts:?}"
        );
    }
    // Moving the part moves its repeats.
    assert!(host.bool(
        &looper,
        Command::RegionMove {
            index: 0.0,
            delta: -1.0,
            track: None
        }
    ));
    let doc = host.document(&looper);
    assert_eq!(
        (doc.layers[0].span, doc.layers[0].loop_end),
        (Some([0.0, 2.0]), Some(7.0))
    );
    // 0 ends the loop; undo brings it back.
    assert!(host.bool(&looper, Command::RegionLoop(0.0, 0.0)));
    assert_eq!(host.document(&looper).layers[0].loop_end, None);
    host.run(&looper, Command::Undo);
    assert_eq!(host.document(&looper).layers[0].loop_end, Some(7.0));
}

#[test]
fn splitting_a_live_loop_turns_its_repeats_into_parts() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"span":[0,4],"notes":[
            {"beat":0,"midi":60,"duration":1,"velocity":0.7},
            {"beat":2,"midi":62,"duration":1,"velocity":0.7}]}]}),
    );
    assert!(host.bool(&looper, Command::RegionLoop(0.0, 2.0)));
    let heard = played(&mut host, &looper);
    assert!(host.bool(&looper, Command::RegionSplit(0.0, 6.0)));
    let doc = host.document(&looper);
    let parts: Vec<_> = doc
        .layers
        .iter()
        .map(|l| {
            (
                l.span.unwrap(),
                l.loop_end,
                l.notes.iter().map(|n| n.beat).collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        parts,
        [
            ([0.0, 4.0], None, vec![0.0, 2.0]),
            ([4.0, 6.0], None, vec![4.0]),
            ([6.0, 8.0], None, vec![6.0]),
            ([8.0, 12.0], None, vec![8.0, 10.0]),
        ]
    );
    // It sounds the same, and one undo is the loop again.
    assert_eq!(played(&mut host, &looper), heard);
    host.run(&looper, Command::Undo);
    let doc = host.document(&looper);
    assert_eq!((doc.layers.len(), doc.layers[0].loop_end), (1, Some(12.0)));
}

#[test]
fn a_part_keeps_its_key_through_edits_deletes_and_undo() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[
            {"track":0,"span":[0,4],"notes":[{"beat":0,"midi":60,"duration":1,"velocity":0.7}]},
            {"track":0,"span":[4,8],"notes":[{"beat":4,"midi":62,"duration":1,"velocity":0.7},
                                            {"beat":6,"midi":64,"duration":1,"velocity":0.7}]},
            {"track":1,"span":[0,4],"notes":[{"beat":1,"midi":64,"duration":1,"velocity":0.7}]}]}),
    );
    let keys: Vec<f64> = regions(&mut host, &looper).iter().map(|r| r.key).collect();
    assert!(keys.iter().all(|&k| k > 0.0) && keys[0] != keys[1] && keys[1] != keys[2]);
    assert!(region_move(&mut host, &looper, 1.0, 1.0));
    assert!(host.bool(&looper, Command::RegionDelete(0.0)));
    let after: Vec<f64> = regions(&mut host, &looper).iter().map(|r| r.key).collect();
    assert_eq!(after, keys[1..]);
    host.run(&looper, Command::Undo);
    let undone: Vec<f64> = regions(&mut host, &looper).iter().map(|r| r.key).collect();
    assert_eq!(undone, keys);
    // A split keeps the key on the first half; the second is a new part.
    assert!(host.bool(&looper, Command::RegionSplit(1.0, 7.0)));
    let split: Vec<f64> = regions(&mut host, &looper).iter().map(|r| r.key).collect();
    assert_eq!(split[..2], keys[..2]);
    assert!(!keys.contains(&split[2]));
}

#[test]
fn a_live_loop_and_its_repeats_stay_inside_the_song_limits() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"span":[4090,4094],"notes":[
            {"beat":4090,"midi":60,"duration":1,"velocity":0.7}]}]}),
    );
    // Past the song's last beat, or more repeats than a loop plays.
    assert!(!host.bool(&looper, Command::RegionLoop(0.0, 1.0)));
    host.load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"span":[0,1],"notes":[
            {"beat":0,"midi":60,"duration":0.5,"velocity":0.7}]}]}),
    );
    assert!(!host.bool(&looper, Command::RegionLoop(0.0, 257.0)));
    assert!(host.bool(&looper, Command::RegionLoop(0.0, 256.0)));
    // The song grows to hold the repeats.
    assert_eq!(host.document(&looper).length, 260.0);
    // A stored loop end that does not follow its part is dropped: the part
    // plays once and the song still opens. One that is not a number at all
    // refuses the song, as an invalid span does.
    for end in [serde_json::json!(1), serde_json::json!(4097)] {
        let bad = serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"span":[0,1],"loopEnd":end,"notes":[
            {"beat":0,"midi":60,"duration":0.5,"velocity":0.7}]}]});
        let data = loop_format::sanitize(&bad, 2).expect("opens");
        assert_eq!(data.layers[0].loop_end, None, "{end}");
        assert_eq!(data.layers[0].span, Some([0.0, 1.0]));
    }
    let bad = serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"span":[0,1],"loopEnd":"8","notes":[
        {"beat":0,"midi":60,"duration":0.5,"velocity":0.7}]}]});
    assert!(loop_format::sanitize(&bad, 2).is_none());
}

/// Every way a part's span changes keeps its live loop's end valid, so the
/// song it is in always saves and opens again: the loop end stays where it
/// still follows the part, and otherwise the part plays once (as it already
/// sounded).
fn assert_reopens(host: &mut Host, looper: &Looper) -> Document {
    let doc = host.document(looper);
    for l in &doc.layers {
        if let Some(end) = l.loop_end {
            assert!(
                l.span.is_some_and(|s| loop_format::valid_loop(s, end)),
                "stored loop end {end} for span {:?}",
                l.span
            );
        }
    }
    let stored = serde_json::to_value(&doc).unwrap();
    assert!(
        loop_format::sanitize(&stored, 2).is_some(),
        "the saved song no longer opens"
    );
    let fresh = Looper::new(Config::default());
    let mut again = Host::new();
    assert!(
        again.bool(&fresh, Command::Load(doc.clone(), String::new())),
        "the looper refuses its own document"
    );
    doc
}
fn looped_song(host: &mut Host, looper: &Looper) {
    host.load(
        looper,
        serde_json::json!({"version":2,"length":16,"layers":[
            {"track":0,"span":[0,4],"notes":[{"id":1,"beat":1,"duration":1,"midi":60,"velocity":0.7}]}]}),
    );
    assert!(host.bool(looper, Command::RegionLoop(0.0, 1.0)));
    assert_eq!(host.document(looper).layers[0].loop_end, Some(8.0));
}

#[test]
fn a_note_dragged_past_a_live_loops_end_leaves_a_song_that_opens() {
    // The reviewer's case: [0, 4] looped to 8, a note now ends at 10.
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    looped_song(&mut host, &looper);
    host.run(
        &looper,
        Command::EditNote(
            1.0,
            NoteChange {
                duration: Some(9.0),
                ..NoteChange::default()
            },
        ),
    );
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(doc.layers[0].span, Some([0.0, 10.0]));
    assert_eq!(doc.layers[0].loop_end, None);
    // Undo brings the loop back, unchanged.
    host.run(&looper, Command::Undo);
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(
        (doc.layers[0].span, doc.layers[0].loop_end),
        (Some([0.0, 4.0]), Some(8.0))
    );
    // A part that still has a repeat after it keeps its loop end.
    host.run(
        &looper,
        Command::EditNote(
            1.0,
            NoteChange {
                duration: Some(4.0),
                ..NoteChange::default()
            },
        ),
    );
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(
        (doc.layers[0].span, doc.layers[0].loop_end),
        (Some([0.0, 5.0]), Some(8.0))
    );
}

#[test]
fn a_note_added_past_a_live_loop_grows_its_part_and_leaves_a_song_that_opens() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    looped_song(&mut host, &looper);
    // Outside every part, so it joins the track's part, which grows.
    host.run(
        &looper,
        Command::AddNote(
            0.0,
            AddedNote {
                beat: Some(12.0),
                midi: Some(64.0),
                duration: Some(1.0),
                velocity: None,
            },
        ),
    );
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(doc.layers.len(), 1);
    assert_eq!(doc.layers[0].span, Some([0.0, 13.0]));
    assert_eq!(doc.layers[0].loop_end, None);
}

/// Two takes of one part: the first loops to 8 over [0, 4]; the other grew
/// to [0, 10]. The part moves and copies by the takes' union.
fn drifted_takes() -> serde_json::Value {
    serde_json::json!({"version":2,"length":32,"layers":[
        {"track":0,"group":1,"take":1,"active":true,"span":[0,4],"loopEnd":8,
         "notes":[{"id":1,"beat":1,"duration":1,"midi":60,"velocity":0.7}]},
        {"track":0,"group":1,"take":2,"active":false,"span":[0,10],
         "notes":[{"id":2,"beat":1,"duration":9,"midi":62,"velocity":0.7}]}]})
}

#[test]
fn moving_takes_that_drifted_apart_keeps_their_loop_valid() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, drifted_takes());
    assert_eq!(host.document(&looper).layers[0].loop_end, Some(8.0));
    assert!(region_move(&mut host, &looper, 0.0, 2.0));
    let doc = assert_reopens(&mut host, &looper);
    assert!(doc.layers.iter().all(|l| l.span == Some([2.0, 12.0])));
    assert!(doc.layers.iter().all(|l| l.loop_end.is_none()));
}

#[test]
fn duplicating_takes_that_drifted_apart_keeps_the_copys_loop_valid() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, drifted_takes());
    let Response::OptionalNumber(Some(_)) = host.run(
        &looper,
        Command::RegionDuplicate {
            index: 0.0,
            to: Some(16.0),
            track: None,
        },
    ) else {
        panic!("duplicate")
    };
    assert_reopens(&mut host, &looper);
}

#[test]
fn moving_a_live_loop_keeps_its_loop() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    looped_song(&mut host, &looper);
    assert!(region_move(&mut host, &looper, 0.0, 2.0));
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(
        (doc.layers[0].span, doc.layers[0].loop_end),
        (Some([2.0, 6.0]), Some(10.0))
    );
}

#[test]
fn a_song_saved_with_a_stale_loop_end_opens_plays_once_and_saves_again() {
    // Written by a build with the bug: span [0, 10], loop end 8.
    let stored = serde_json::json!({"version":2,"length":16,"layers":[
        {"track":0,"span":[0,10],"loopEnd":8,"notes":[{"id":1,"beat":1,"duration":9,"midi":60,"velocity":0.7}]},
        {"track":1,"span":[0,4],"loopEnd":8,"notes":[{"id":2,"beat":0,"duration":1,"midi":64,"velocity":0.7}]}]});
    let data = loop_format::sanitize(&stored, 2).expect("the song opens");
    assert_eq!(data.layers[0].loop_end, None);
    // The other part's loop is untouched.
    assert_eq!(data.layers[1].loop_end, Some(8.0));
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, stored);
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(doc.layers[0].loop_end, None);
    assert_eq!(doc.layers[1].loop_end, Some(8.0));
    // Saved and opened again, it is the same song.
    let again = loop_format::sanitize(&serde_json::to_value(&doc).unwrap(), 2).unwrap();
    assert_eq!(again.layers, doc.layers);
}

/// A one-bar part looped by a free (off-grid) drag to `end`.
fn loop_freely_to(host: &mut Host, looper: &Looper, notes: serde_json::Value, end: f64) -> Document {
    host.load(
        looper,
        serde_json::json!({"version":2,"length":4,"layers":[{"track":0,"span":[0,4],"notes":notes}]}),
    );
    assert!(host.bool(looper, Command::RegionLoop(0.0, (end - 4.0) / 4.0)));
    assert_reopens(host, looper)
}

/// The owner's song (drums-4, 2026-11-08): a part looped by a free drag to
/// a hair past bar 4 grew the song a fifth, almost silent bar, which it
/// played and exported. The loop ends on the barline, and the song is 4 bars.
#[test]
fn a_loop_dragged_a_sliver_past_a_barline_ends_on_it() {
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    let note = serde_json::json!([{"id":1,"beat":1,"duration":1,"midi":60,"velocity":0.7}]);
    let doc = loop_freely_to(&mut host, &looper, note.clone(), 16.15);
    assert_eq!(doc.layers[0].loop_end, Some(16.0));
    assert_eq!(doc.length, 16.0, "no fifth bar for the sliver");
    // Under the barline, the loop ends where it was dragged (inside bar 4).
    let doc = loop_freely_to(&mut host, &looper, note.clone(), 15.97);
    assert_eq!((doc.layers[0].loop_end, doc.length), (Some(15.97), 16.0));
    // On the sixteenth grid, past the sliver: a loop end the grid placed stays.
    let doc = loop_freely_to(&mut host, &looper, note, 16.25);
    assert_eq!((doc.layers[0].loop_end, doc.length), (Some(16.25), 20.0));
    // A repeat that starts a note in the sliver is music: the loop keeps it.
    let early = serde_json::json!([{"id":1,"beat":0.05,"duration":1,"midi":60,"velocity":0.7}]);
    let doc = loop_freely_to(&mut host, &looper, early, 16.15);
    assert_eq!((doc.layers[0].loop_end, doc.length), (Some(16.15), 20.0));
}

/// A song saved with a loop a sliver past a barline opens through the same
/// rule: its loop ends on the barline, and the bar the sliver alone added
/// goes. A length made longer by hand stays.
#[test]
fn a_song_saved_with_a_loop_a_sliver_past_a_barline_opens_without_its_extra_bar() {
    let saved = |length: f64| {
        serde_json::json!({"version":2,"length":length,"layers":[
            {"track":0,"span":[0,4],"loopEnd":16.15,"notes":[{"id":1,"beat":1,"duration":1,"midi":60,"velocity":0.7}]},
            {"track":1,"span":[0,4],"loopEnd":15.97,"notes":[{"id":2,"beat":2,"duration":1,"midi":64,"velocity":0.7}]}]})
    };
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(&looper, saved(20.0));
    let doc = assert_reopens(&mut host, &looper);
    assert_eq!(doc.layers[0].loop_end, Some(16.0));
    assert_eq!(doc.layers[1].loop_end, Some(15.97), "under the barline: as saved");
    assert_eq!(doc.length, 16.0);
    host.load(&looper, saved(24.0));
    let doc = host.document(&looper);
    assert_eq!((doc.layers[0].loop_end, doc.length), (Some(16.0), 24.0));
    // Opened again, it is the same song.
    let mut again = doc.clone();
    assert!(!again.settle_loop_ends(4.0));
    assert_eq!(again.length, doc.length);
}
