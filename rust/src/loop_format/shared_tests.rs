use super::*;
use serde_json::json;

fn song(shared: Value) -> Value {
    json!({"version":10,"length":4,"tracks":2,
        "layers":[{"track":0,"notes":[{"id":1,"beat":0,"duration":1,"midi":60,"velocity":0.8}]}],
        "racks":{"tracks":[null,null],"shared":shared}})
}

#[test]
fn a_song_with_a_shared_channel_is_version_ten_and_reads_back_as_it_was() {
    let shared = json!([
        {"id":1,"name":"Shared 1","sends":{"track0":0.4,"drums":0.25},
            "rack":{"units":[{"type":"phaser","id":"phaser","values":{"rate":0.4}}]}},
        {"id":4,"name":"Tape","level":-6.0,"pan":0.5,"lowCut":120.0,"mute":true,"solo":true},
    ]);
    let read = sanitize_audio(&song(shared), 2).unwrap();
    assert_eq!(read.version, SHARED_VERSION);
    let racks = read.racks.clone().unwrap();
    assert_eq!(racks.shared.len(), 2);
    assert_eq!(racks.channel(1).unwrap().send(RackStrip::Drums), 0.25);
    assert_eq!(racks.get(RackStrip::Shared(1)).unwrap().units.len(), 1);
    let value = serde_json::to_value(&read).unwrap();
    assert_eq!(sanitize_audio(&value, 2), Some(read));
    // Without a shared channel it is the version it needs, and says nothing
    // of them.
    let read = sanitize_audio(&song(json!([])), 2).unwrap();
    assert_eq!((read.version, read.racks.is_none()), (2, true));
}

#[test]
fn a_damaged_channel_is_left_out_and_an_import_with_one_is_refused() {
    let good = json!({"id":2,"name":"Echo"});
    for bad in [
        json!({"id":0,"name":"None"}),
        json!({"id":2,"name":"Twice"}),
        json!({"id":3,"name":""}),
        json!({"id":3,"name":"Loud","level":40.0}),
        json!({"id":3,"name":"Far","pan":-1.5}),
        json!({"id":3,"name":"Loop","sends":{"shared2":0.5}}),
        json!({"id":3,"name":"Nobody","sends":{"track7":0.5}}),
        json!({"id":3,"name":"More","sends":{"track0":1.5}}),
        json!(7),
    ] {
        let racks = json!({"tracks":[null,null],"shared":[good, bad]});
        let read = SongRacks::read(&racks, 2).unwrap();
        assert_eq!(read.shared.iter().map(|c| c.id).collect::<Vec<_>>(), [2], "{bad}");
        assert!(!SongRacks::valid_for_import(&racks, 2), "{bad}");
    }
    assert!(SongRacks::valid_for_import(&json!({"shared":[good]}), 2));
}

#[test]
fn edits_clamp_name_and_forget_what_goes() {
    let mut racks = SongRacks::default();
    assert!(racks.edit_shared(&SharedEdit::Add, 2) && racks.edit_shared(&SharedEdit::Add, 2));
    let names = |r: &SongRacks| r.shared.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&racks), ["Shared 1", "Shared 2"]);
    let send = |id, strip, value| SharedEdit::Send { id, strip, value };
    assert!(racks.edit_shared(&send(1, RackStrip::Track(1), 3.0), 2));
    assert_eq!(racks.channel(1).unwrap().send(RackStrip::Track(1)), 1.0);
    // No loops, no strip that is not there, nothing that changes nothing.
    for nothing in [
        send(1, RackStrip::Shared(2), 0.5),
        send(1, RackStrip::Master, 0.5),
        send(1, RackStrip::Track(2), 0.5),
        send(1, RackStrip::Track(1), 1.0),
        send(9, RackStrip::Track(1), 0.5),
        send(1, RackStrip::Track(0), f64::NAN),
        SharedEdit::Rename { id: 1, name: "  ".into() },
        SharedEdit::Mute { id: 1, on: false },
        SharedEdit::Set { id: 1, control: SharedControl::LowCut, value: 12.0 },
    ] {
        let before = racks.clone();
        assert!(!racks.edit_shared(&nothing, 2), "{nothing:?}");
        assert_eq!(racks, before);
    }
    assert!(racks.edit_shared(&send(1, RackStrip::Track(1), 0.0), 2));
    assert!(racks.channel(1).unwrap().sends.is_empty());
    racks.volume.insert("shared1".into(), vec![[0.0, 0.5]]);
    assert!(racks.edit_shared(&SharedEdit::Remove { id: 1 }, 2));
    assert!(racks.volume.is_empty());
    assert!(racks.edit_shared(&SharedEdit::Add, 2));
    assert_eq!(names(&racks), ["Shared 2", "Shared 1"]);
}
