//! The strips' racks in the song (`Command::Rack`, format version 7): undo
//! steps (a drag's edits one step), moving with their tracks, saved and
//! read back, and songs without racks saved exactly as before.
use super::track_count_tests::{desktop, read, stored, Host};
use super::*;
use crate::config::TRACK_COUNT;
use loop_format::{Rack, RackStrip, RackUnit};

fn unit(kind: &str, id: &str, rate: f64) -> RackUnit {
    RackUnit {
        kind: kind.into(),
        id: id.into(),
        on: true,
        options: serde_json::Map::new(),
        values: [("rate".to_owned(), rate)].into_iter().collect(),
    }
}
fn rack(units: Vec<RackUnit>) -> Option<Rack> {
    Some(Rack {
        units,
        ..Default::default()
    })
}
fn set(host: &mut Host, looper: &Looper, strip: RackStrip, r: Option<Rack>, gesture: Option<u64>) -> bool {
    host.ok(
        looper,
        Command::Rack {
            strip,
            rack: r,
            gesture,
        },
    )
}
fn racks(host: &mut Host, looper: &Looper) -> loop_format::SongRacks {
    let mut r = host
        .document(looper)
        .and_then(|d| d.racks.map(|r| *r))
        .unwrap_or_default();
    r.tracks.resize(TRACK_COUNT, None);
    r
}
fn units(r: &loop_format::SongRacks, t: usize) -> Vec<RackUnit> {
    r.tracks[t].as_ref().map(|r| r.units.clone()).unwrap_or_default()
}

#[test]
fn rack_edits_are_undo_steps_and_a_drag_is_one() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.pass(&looper, 0, 60.0);
    // Add a unit, add another, then a drag of five moves.
    assert!(set(&mut host, &looper, RackStrip::Track(0), rack(vec![unit("phaser", "phaser", 0.4)]), None));
    let two = vec![unit("phaser", "phaser", 0.4), unit("tremolo", "tremolo", 4.0)];
    assert!(set(&mut host, &looper, RackStrip::Track(0), rack(two.clone()), None));
    for (i, rate) in [0.5, 0.6, 0.7, 0.8, 0.9].into_iter().enumerate() {
        let mut moved = two.clone();
        moved[0].values.insert("rate".into(), rate);
        assert!(set(&mut host, &looper, RackStrip::Track(0), rack(moved), Some(77)), "move {i}");
    }
    // The same rack again changes nothing (no step).
    let mut last = two.clone();
    last[0].values.insert("rate".into(), 0.9);
    assert!(!set(&mut host, &looper, RackStrip::Track(0), rack(last.clone()), Some(77)));
    assert_eq!(units(&racks(&mut host, &looper), 0), last);
    // Undo: the whole drag; again: the second unit; again: the first.
    host.run(&looper, Command::Undo);
    assert_eq!(units(&racks(&mut host, &looper), 0), two);
    host.run(&looper, Command::Undo);
    assert_eq!(units(&racks(&mut host, &looper), 0).len(), 1);
    host.run(&looper, Command::Undo);
    assert!(units(&racks(&mut host, &looper), 0).is_empty());
    // Redo brings them back in order.
    host.run(&looper, Command::Redo);
    host.run(&looper, Command::Redo);
    host.run(&looper, Command::Redo);
    assert_eq!(units(&racks(&mut host, &looper), 0), last);
    // Master and drums racks are steps too.
    assert!(set(&mut host, &looper, RackStrip::Master, rack(vec![unit("limiter", "limiter", 0.0)]), None));
    host.run(&looper, Command::Undo);
    assert!(racks(&mut host, &looper).master.is_none());
}

#[test]
fn removing_a_track_moves_the_racks_with_their_strips() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.ok(&looper, Command::AddTrack);
    host.ok(&looper, Command::AddTrack);
    for t in 0..3 {
        host.pass(&looper, t, 60.0 + t as f64);
        set(&mut host, &looper, RackStrip::Track(t), rack(vec![unit("phaser", "phaser", 0.1 * (t + 1) as f64)]), None);
    }
    let rate = |r: &loop_format::SongRacks, t: usize| r.tracks[t].as_ref().map(|r| r.units[0].values["rate"]);
    assert!(host.ok(&looper, Command::RemoveTrackAt(0.0)));
    let after = racks(&mut host, &looper);
    assert_eq!(rate(&after, 0), Some(0.2), "track 2's rack moved up with it");
    assert_eq!(rate(&after, 1), Some(0.1 * 3.0));
    assert_eq!(after.tracks[2], None);
    host.run(&looper, Command::Undo);
    let back = racks(&mut host, &looper);
    assert_eq!((rate(&back, 0), rate(&back, 1)), (Some(0.1), Some(0.2)));
    // Each track owns its own: editing track 1's leaves track 0's.
    set(&mut host, &looper, RackStrip::Track(1), rack(vec![unit("plate", "plate", 2.0)]), None);
    assert_eq!(rate(&racks(&mut host, &looper), 0), Some(0.1));
}

#[test]
fn racks_save_as_version_seven_and_read_back() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.pass(&looper, 0, 60.0);
    let plain = stored(&host.document(&looper).unwrap());
    let mut off = unit("tape", "tape", 0.5);
    off.on = false;
    off.options.insert("note".into(), serde_json::json!("x"));
    let mut r = rack(vec![unit("phaser", "phaser", 0.4), off]).unwrap();
    r.chain = Some("phased-seventies".into());
    r.name = Some("Phased seventies".into());
    r.edited = true;
    set(&mut host, &looper, RackStrip::Track(0), Some(r.clone()), None);
    set(&mut host, &looper, RackStrip::Drums, rack(vec![unit("spring", "spring", 1.0)]), None);
    set(&mut host, &looper, RackStrip::Master, rack(vec![unit("limiter", "limiter", 0.0)]), None);
    let doc = host.document(&looper).unwrap();
    assert_eq!(doc.version, 7);
    let value = stored(&doc);
    assert_eq!(value["version"], 7);
    assert_eq!(value["racks"]["tracks"].as_array().unwrap().len(), 1, "cut to the tracks in use");
    assert_eq!(value["racks"]["tracks"][0]["units"][1]["on"], false);
    assert!(value["racks"]["tracks"][0]["units"][0].get("on").is_none(), "on is the default");
    let again = read(&value);
    let racks = again.racks.as_deref().unwrap();
    assert_eq!(racks.tracks[0].as_ref(), Some(&r));
    assert_eq!(racks.drums.as_ref().unwrap().units[0].kind, "spring");
    assert_eq!(stored(&again), value, "the same bytes again");
    // A loaded song plays its racks.
    let fresh = desktop();
    let mut other = Host::new();
    other.run(&fresh, Command::Load(again.clone(), String::new()));
    assert_eq!(other.document(&fresh).unwrap().racks.as_deref(), Some(racks));
    // Every rack taken away: the song saves exactly as before, at its old
    // version.
    for strip in [RackStrip::Track(0), RackStrip::Drums, RackStrip::Master] {
        set(&mut host, &looper, strip, None, None);
    }
    let cleared = stored(&host.document(&looper).unwrap());
    assert_eq!(serde_json::to_string(&cleared).unwrap(), serde_json::to_string(&plain).unwrap());
    // An invalid rack is dropped and the song still opens; an older reader
    // (the website's) refuses version 7.
    let mut bad = value.clone();
    bad["racks"]["tracks"][0]["units"][0]["values"]["rate"] = serde_json::json!("fast");
    let read_bad = read(&bad);
    assert!(read_bad.racks.as_deref().is_none_or(|r| r.tracks[0].is_none()));
    assert!(loop_format::sanitize(&value, TRACK_COUNT).is_none());
}

/// A two-track song of an older version reads, stores and passes through
/// the looper with no racks key and its old version, and stores the same
/// bytes again.
#[test]
fn songs_without_racks_save_as_they_did() {
    let note = |beat: f64, midi: f64| serde_json::json!({"id": midi, "beat": beat, "duration": 1, "midi": midi, "velocity": 0.5});
    for value in [
        serde_json::json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}, {"track": 1, "notes": [note(1.0, 64.0)]}], "muted": [false, true], "soloed": [false, false], "quantize": [0, 0.5], "instruments": ["glass", "piano"]}),
        serde_json::json!({"version": 3, "length": 8, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}], "muted": [false, false], "soloed": [false, false], "quantize": [0, 0], "instruments": [null, null], "sound": {"tracks": [{"attitude": {"character": "worn-cassette", "axes": [0.5, 0.5]}}, {}]}}),
    ] {
        let first = stored(&read(&value));
        assert!(first.get("racks").is_none());
        assert_eq!(first["version"], value["version"]);
        let looper = desktop();
        let mut host = Host::new();
        host.run(&looper, Command::Load(read(&value), String::new()));
        let saved = stored(&host.document(&looper).unwrap());
        assert!(saved.get("racks").is_none());
        assert_eq!(saved["version"], value["version"]);
        let again = stored(&read(&saved));
        assert_eq!(serde_json::to_string(&again).unwrap(), serde_json::to_string(&saved).unwrap());
    }
}

#[test]
fn volume_lanes_round_trip_as_one_undo_step_and_reject_bad_points() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.pass(&looper, 0, 60.0);
    let plain = stored(&host.document(&looper).unwrap());
    let edit = |points| Command::Volume { strip: RackStrip::Track(0), points };
    let points = vec![[0., 0.], [1., 1.], [2., 0.25]];
    assert!(host.ok(&looper, edit(points.clone())));
    let saved = stored(&host.document(&looper).unwrap());
    assert_eq!(saved["version"], 8);
    assert_eq!(stored(&read(&saved)), saved);
    assert_eq!(racks(&mut host, &looper).volume["track0"], points);
    assert_eq!(loop_format::volume_at(&points, 0.5), 0.5);
    assert_eq!(loop_format::volume_at(&points, 99.), 0.25);
    for bad in [vec![[0., 1.1]], vec![[0., f64::NAN]], vec![[1., 0.], [1., 1.]], vec![[-1., 0.]]] {
        assert!(!host.ok(&looper, edit(bad)));
    }
    host.run(&looper, Command::Undo);
    assert_eq!(stored(&host.document(&looper).unwrap()), plain);
    host.run(&looper, Command::Redo);
    assert_eq!(stored(&host.document(&looper).unwrap()), saved);
    assert!(host.ok(&looper, edit(vec![])));
    assert_eq!(stored(&host.document(&looper).unwrap()), plain);
}

#[test]
fn duplicate_track_keeps_effects_and_only_copies_automation_with_content() {
    let l = desktop();
    let mut h = Host::new();
    h.pass(&l, 0, 60.0);
    let strip = RackStrip::Track(0);
    assert!(set(&mut h, &l, strip, rack(vec![unit("chorus", "a", 0.5)]), None));
    let points = vec![[0., 0.1], [2., 0.5]];
    assert!(h.ok(&l, Command::Volume { strip, points: points.clone() }));
    for content in [true, false] {
        assert!(h.ok(&l, Command::DuplicateTrack { track: 0, content }));
    }
    let r = racks(&mut h, &l);
    assert_eq!(r.tracks[0], r.tracks[1]);
    assert_eq!(r.tracks[0], r.tracks[2]);
    assert_eq!(r.volume["track1"], points);
    assert!(!r.volume.contains_key("track2"));
}
