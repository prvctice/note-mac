use super::*;
use serde_json::json;

fn unit(id: &str, kind: &str) -> RackUnit {
    serde_json::from_value(json!({"type":kind,"id":id,"values":{"mix":0.5}})).unwrap()
}
fn rack(units: Vec<RackUnit>) -> Option<Rack> {
    Some(Rack { units, ..Rack::default() })
}
fn racks() -> SongRacks {
    let mut r = SongRacks::default();
    r.edit_shared(&SharedEdit::Add, 3);
    r.edit_shared(&SharedEdit::Add, 3);
    r.set(RackStrip::Track(1), rack(vec![unit("phaser", "phaser"), unit("delay2", "delay")]), 3);
    r
}
const LINE: [[f64; 2]; 2] = [[0.0, 0.2], [4.0, 1.0]];

#[test]
fn a_control_has_one_name_and_only_where_it_is() {
    let r = racks();
    for (strip, to, has) in [
        (RackStrip::Track(0), "pan", true),
        (RackStrip::Track(0), "reverb", true),
        (RackStrip::Track(0), "send2", true),
        (RackStrip::Track(0), "send3", false),
        (RackStrip::Track(0), "send02", false),
        (RackStrip::Track(0), "send+2", false),
        (RackStrip::Track(0), "volume", false),
        (RackStrip::Track(1), "fx:phaser.rate", true),
        (RackStrip::Track(1), "fx:phaser.bands.0.gain_db", true),
        (RackStrip::Track(1), "fx:tape.wow", false),
        (RackStrip::Track(0), "fx:phaser.rate", false),
        (RackStrip::Drums, "send1", true),
        (RackStrip::Master, "lowCut", true),
        (RackStrip::Master, "pan", false),
        (RackStrip::Master, "reverb", false),
        (RackStrip::Shared(1), "pan", true),
        (RackStrip::Shared(1), "send2", false),
        (RackStrip::Shared(9), "pan", false),
    ] {
        assert_eq!(r.has_control(strip, to), has, "{strip:?} {to}");
    }
}

#[test]
fn lanes_go_where_their_track_goes_and_with_what_they_move() {
    let mut r = racks();
    for (t, to) in [(0, "pan"), (1, "send1"), (1, "fx:phaser.rate"), (1, "fx:delay2.time"), (2, "send2")] {
        assert!(r.set_lane(RackStrip::Track(t), to, LINE.to_vec()), "{t} {to}");
        assert!(!r.set_lane(RackStrip::Track(t), to, LINE.to_vec()), "no change");
    }
    assert!(!r.set_lane(RackStrip::Track(0), "pan", vec![[0.0, 1.2]]));
    assert!(r.set_lane(RackStrip::Shared(2), "lowCut", LINE.to_vec()));
    let keys = |r: &SongRacks| r.lanes.keys().cloned().collect::<Vec<_>>();
    r.copy_lanes(1, 3);
    assert_eq!(r.lane(RackStrip::Track(3), "send1"), LINE);
    r.clear_lanes(RackStrip::Track(3));
    // Track 1 goes: its lanes with it, track 2's move up.
    let mut fewer = r.clone();
    fewer.shift_lanes(0);
    assert_eq!(keys(&fewer), ["shared2:lowCut", "track0:fx:delay2.time", "track0:fx:phaser.rate", "track0:send1", "track1:send2"]);
    // An effect removed takes its lanes; one that is changed or moved keeps
    // them; another kind by the same name starts without.
    let t = RackStrip::Track(1);
    r.set(t, rack(vec![unit("delay2", "delay"), unit("phaser", "phaser")]), 3);
    assert_eq!(r.strip_lanes(t).count(), 3);
    r.set(t, rack(vec![unit("delay2", "tape"), unit("phaser", "phaser")]), 3);
    assert_eq!(r.strip_lanes(t).map(|l| l.0).collect::<Vec<_>>(), ["fx:phaser.rate", "send1"]);
    r.set(t, None, 3);
    assert_eq!(r.strip_lanes(t).map(|l| l.0).collect::<Vec<_>>(), ["send1"]);
    // A shared channel removed takes its own and the sends to it.
    assert!(r.edit_shared(&SharedEdit::Remove { id: 2 }, 3));
    assert_eq!(keys(&r), ["track0:pan", "track1:send1"]);
    // Whatever carries the song's time reaches every lane.
    r.volume.insert("master".into(), LINE.to_vec());
    assert_eq!(r.lanes_mut().count(), 3);
}

#[test]
fn a_song_with_a_lane_is_version_ten_and_a_damaged_lane_costs_only_itself() {
    let song = |lanes: Value| json!({"version":10,"length":4,"tracks":2,
        "layers":[{"track":0,"notes":[{"id":1,"beat":0,"duration":1,"midi":60,"velocity":0.8}]}],
        "racks":{"tracks":[null,null],"lanes":lanes}});
    let read = sanitize_audio(&song(json!({"track0:pan":LINE,"drums:reverb":[[1.0,0.0]]})), 2).unwrap();
    assert_eq!(read.version, 10);
    let value = serde_json::to_value(&read).unwrap();
    assert_eq!(value["racks"]["lanes"]["track0:pan"], json!(LINE));
    assert_eq!(sanitize_audio(&value, 2), Some(read));
    for (key, points) in [
        ("track0:reverb", json!([[1.0, 0.5], [1.0, 0.6]])),
        ("track0:reverb", json!([[1.0, 1.5]])),
        ("track0:reverb", json!(7)),
        ("track0:send1", json!(LINE)),
        ("track0:fx:phaser.rate", json!(LINE)),
        ("track7:pan", json!(LINE)),
        ("track0", json!(LINE)),
    ] {
        let racks = json!({"tracks":[null,null],"lanes":{"track0:pan":LINE,key:points}});
        let kept = SongRacks::read(&racks, 2).unwrap();
        assert_eq!(kept.lanes.keys().collect::<Vec<_>>(), ["track0:pan"], "{key} {points}");
        assert!(!SongRacks::valid_for_import(&racks, 2), "{key} {points}");
    }
    // Volume alone is still version 8.
    let racks = SongRacks { volume: [("master".to_owned(), LINE.to_vec())].into(), ..Default::default() };
    assert_eq!(with_racks(2, Some(&racks)), 8);
}
