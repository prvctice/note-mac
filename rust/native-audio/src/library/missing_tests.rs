//! A library instrument that is gone (deleted from the Sound panel, or its
//! folder removed in Finder, with NOTE running or closed): whatever names it
//! (a track, the selection, an undo step, the song restored at launch)
//! plays the stock Piano at once, notes kept, with one plain notice. Never
//! a silent track, never a "Missing" row. Real host and renderer, scratch
//! folders; nothing played aloud.
use super::tests::*;
use crate::control::Choice;
use note_core::looper;
use serde_json::{json, Value};

fn faults(rig: &Rig) -> u32 {
    rig.host
        .port
        .shared
        .fault
        .load(std::sync::atomic::Ordering::Acquire)
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
/// Move instrument `id`'s folder out of the library (the Trash, or Finder).
fn take_away(rig: &Rig, id: &str) {
    let bin = rig.temp.0.join("scratch-trash");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::rename(rig.temp.0.join("instruments").join(id), bin.join(id)).unwrap();
}
/// A long sampled instrument `id` (a 6 s tone) in the rig's library.
fn sustained_instrument(rig: &Rig, id: &str, hz: f64) {
    let mut doc = definition(id, &[("samples/long.wav", 57, 0, 127)]);
    doc["name"] = json!(format!("Long {id}"));
    write(
        &rig.temp.0,
        id,
        &[
            ("definition.json", serde_json::to_vec_pretty(&doc).unwrap()),
            (
                "samples/long.wav",
                wav(RATE, 1, Format::F32, &tone(RATE, 1, hz, 6.0, 0.5)),
            ),
        ],
    );
}
fn ids(rig: &Rig) -> Vec<Option<String>> {
    rig.host.snapshot().looper.unwrap().instrument_ids.to_vec()
}
fn load(rig: &mut Rig, data: &Value) {
    let document: looper::Document = note_core::loop_format::sanitize(data, 2).unwrap().into();
    rig.host
        .loop_command(looper::Command::Load(document, String::new()))
        .unwrap();
    rig.step(2);
}
/// Notes on a track: a held note every beat of a 4-beat loop.
fn notes(first_id: u64, midi: u8) -> Vec<Value> {
    (0..4)
        .map(|i| json!({"id": first_id + i, "midi": midi, "velocity": 0.8, "beat": i, "duration": 0.9}))
        .collect()
}
/// Every whole second of `x` sounds.
fn never_silent(x: &[f32], why: &str) {
    let second = RATE as usize;
    for (i, window) in x.chunks(second).enumerate() {
        if window.len() == second {
            assert!(rms(window) > 1e-4, "{why}: second {i} was silent");
        }
    }
}
fn notice(rig: &Rig) -> Option<String> {
    rig.library.catalog().snapshot().notice.map(|n| n.text)
}

/// Delete an instrument whose track had been removed (the removal is an
/// undo step), then undo: the track comes back on the Piano, notes kept,
/// and says so; the song never stops.
#[test]
fn undoing_back_to_a_deleted_instruments_track_plays_the_piano() {
    let mut rig = Rig::new("undo-deleted");
    sustained_instrument(&rig, "leaving", 220.0);
    rig.ready("leaving", 0);
    rig.host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
    let data = json!({"version": 2, "length": 4,
        "layers": [{"track": 0, "notes": notes(1, 57)}, {"track": 1, "notes": notes(10, 60)}],
        "instruments": ["leaving", "note-piano"]});
    load(&mut rig, &data);
    rig.host.loop_command(looper::Command::Play).unwrap();
    rig.step(200);
    // Track 1 (playing it) is removed: one undo step that remembers it.
    rig.host.loop_command(looper::Command::RemoveTrackAt(0.0)).unwrap();
    rig.step(4);
    assert_eq!(ids(&rig)[0].as_deref(), Some("note-piano"));
    // Delete: nothing plays it now, so nothing moves; the folder goes.
    assert!(rig.host.leave_instrument("leaving").unwrap().is_empty());
    take_away(&rig, "leaving");
    assert!(rig.until(10.0, |rig| rig.entry("leaving").is_none()));
    assert!(!rig.host.instruments().has("leaving"));
    rig.step(40);
    let before = rig.heard.len();
    // ⌘Z: the removed track comes back. It plays the Piano, not nothing.
    rig.host.loop_command(looper::Command::Undo).unwrap();
    let now = ids(&rig);
    assert_eq!(now[0].as_deref(), Some("note-piano"), "{now:?}");
    assert_eq!(now[1].as_deref(), Some("note-piano"), "{now:?}");
    let saved = rig.host.snapshot().looper.unwrap().document;
    let saved = (*saved).as_ref().unwrap();
    assert_eq!(saved.layers.iter().filter(|l| l.track == 0.0).map(|l| l.notes.len()).sum::<usize>(), 4, "its notes stay");
    rig.step(4);
    let said = notice(&rig).expect("a notice");
    assert!(said.contains("Long leaving") && said.contains("Piano"), "{said}");
    // Redo and undo again: still the Piano, still sounding.
    rig.host.loop_command(looper::Command::Redo).unwrap();
    rig.host.loop_command(looper::Command::Undo).unwrap();
    assert_eq!(ids(&rig)[0].as_deref(), Some("note-piano"));
    rig.step(400);
    // Track 1 alone (solo) sounds: it plays the Piano.
    never_silent(&rig.heard[before..], "after the undo");
    assert!(!rig.host.used_instruments().contains("leaving"));
    assert_eq!(faults(&rig), 0);
    assert!(rig.host.events.iter().all(|row| row["kind"] != "fault"));
    rig.drain();
}

/// The song NOTE restores at launch (`current-loop.json`, loaded through
/// the same `Load` the restore sends) names an instrument whose folder was
/// removed in Finder while NOTE was closed: that track plays the Piano from
/// its first note, notes kept, one notice; an instrument still there stays.
#[test]
fn a_song_restored_at_launch_whose_instrument_is_gone_plays_the_piano() {
    let mut rig = Rig::new("launch-gone");
    sustained_instrument(&rig, "kept", 330.0);
    assert!(rig.until(10.0, |rig| rig.entry("kept").is_some()));
    // "gone-in-finder" was in the library when the song was saved; the
    // second place names one still there.
    let data = json!({"version": 2, "length": 4,
        "layers": [{"track": 0, "notes": notes(1, 57)}],
        "instruments": ["gone-in-finder", "kept"]});
    load(&mut rig, &data);
    let now = ids(&rig);
    assert_eq!(now[0].as_deref(), Some("note-piano"), "{now:?}");
    assert_eq!(now[1].as_deref(), Some("kept"), "{now:?}");
    let saved = rig.host.snapshot().looper.unwrap().document;
    let saved = (*saved).as_ref().unwrap();
    assert_eq!(saved.layers.iter().filter(|l| l.track == 0.0).map(|l| l.notes.len()).sum::<usize>(), 4, "its notes stay");
    rig.step(4);
    assert_eq!(
        notice(&rig).as_deref(),
        Some("“gone-in-finder” is no longer in your instruments, so its tracks play the Piano.")
    );
    // Its only track sounds (the Piano plays its notes), from the start.
    assert!(rig.until(10.0, |rig| rig.host.used_instruments_bound()));
    rig.host.loop_command(looper::Command::Play).unwrap();
    let start = rig.heard.len();
    rig.step(400);
    never_silent(&rig.heard[start..], "the restored song");
    assert_eq!(faults(&rig), 0);
    // A library folder that is not there at all (a drive not mounted)
    // takes nothing for gone: the song keeps its ids.
    let mut elsewhere = Rig::new("launch-no-library");
    load(&mut elsewhere, &data);
    assert_eq!(ids(&elsewhere)[0].as_deref(), Some("gone-in-finder"));
    assert_eq!(notice(&elsewhere), None);
    elsewhere.drain();
    rig.drain();
}

/// NOTE running, the song playing an instrument and the player on it: its
/// folder is removed in Finder. The watcher sees it go; the track and the
/// selection fall to the Piano at once, the audio never stops, and the
/// main window is told once.
#[test]
fn an_instrument_removed_in_finder_while_its_song_plays_falls_to_the_piano() {
    let mut rig = Rig::new("finder-gone");
    sustained_instrument(&rig, "reed", 220.0);
    rig.ready("reed", 0);
    let data = json!({"version": 2, "length": 4,
        "layers": [{"track": 0, "notes": notes(1, 57)}],
        "instruments": ["reed"]});
    load(&mut rig, &data);
    rig.host.loop_command(looper::Command::Play).unwrap();
    rig.step(200);
    rig.host.player_on(57, 0.8).unwrap();
    rig.step(20);
    assert!(rig.entry("reed").unwrap().loaded);
    let before = rig.heard.len();
    take_away(&rig, "reed");
    assert!(rig.until(10.0, |rig| rig.entry("reed").is_none()));
    assert_eq!(ids(&rig)[0].as_deref(), Some("note-piano"));
    assert_eq!(rig.host.selected_choice().id(), "note-piano");
    assert_eq!(
        notice(&rig).as_deref(),
        Some("“Long reed” is no longer in your instruments, so its tracks play the Piano.")
    );
    let serial = rig.library.catalog().snapshot().notice.unwrap().serial;
    rig.host.player_off(57).unwrap();
    rig.step(400);
    never_silent(&rig.heard[before..], "while the folder went");
    assert_eq!(rig.library.catalog().snapshot().notice.unwrap().serial, serial, "said once");
    assert_eq!(rig.host.library_report()["live"], 0, "its recordings are retired");
    assert_eq!(faults(&rig), 0);
    assert!(rig.host.events.iter().all(|row| row["kind"] != "fault"));
    rig.drain();
}
