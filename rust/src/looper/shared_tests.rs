//! The song's shared channels: undo, what moves with a track, and what mute
//! and solo leave open.
use super::track_count_tests::{desktop, read, stored, Host};
use super::*;
use crate::config::TRACK_COUNT;
use loop_format::{RackStrip, SharedChannel, SharedControl, SharedEdit};

fn edit(host: &mut Host, looper: &Looper, edit: SharedEdit, gesture: Option<u64>) -> bool {
    host.ok(looper, Command::Shared { edit, gesture })
}
fn send(id: u32, t: usize, value: f64) -> SharedEdit {
    SharedEdit::Send { id, strip: RackStrip::Track(t), value }
}
fn shared(host: &mut Host, looper: &Looper) -> Vec<SharedChannel> {
    host.document(looper).and_then(|d| d.racks).map(|r| r.shared).unwrap_or_default()
}
/// Three tracks with a note each and two shared channels.
fn song() -> (Looper, Host) {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.pass(&looper, 0, 60.0);
    for t in 1..3 {
        assert!(host.ok(&looper, Command::AddTrack));
        host.pass(&looper, t, 60.0 + t as f64);
    }
    assert!(edit(&mut host, &looper, SharedEdit::Add, None));
    assert!(edit(&mut host, &looper, SharedEdit::Add, None));
    (looper, host)
}

#[test]
fn edits_are_undo_steps_a_drag_is_one_and_mutes_are_none() {
    let (looper, mut host) = song();
    for v in [0.1, 0.2, 0.3] {
        assert!(edit(&mut host, &looper, send(1, 0, v), Some(5)));
    }
    let level = SharedEdit::Set { id: 1, control: SharedControl::Level, value: -9.0 };
    assert!(edit(&mut host, &looper, level, Some(6)));
    assert!(edit(&mut host, &looper, SharedEdit::Mute { id: 1, on: true }, None));
    host.run(&looper, Command::Undo);
    let now = shared(&mut host, &looper);
    assert_eq!((now[0].level, now[0].mute), (0.0, true), "undo leaves the mute");
    assert_eq!(now[0].send(RackStrip::Track(0)), 0.3);
    host.run(&looper, Command::Undo);
    assert!(shared(&mut host, &looper)[0].sends.is_empty(), "the drag is one step");
    host.run(&looper, Command::Undo);
    assert_eq!(shared(&mut host, &looper).len(), 1);
    for _ in 0..3 {
        host.run(&looper, Command::Redo);
    }
    assert_eq!(shared(&mut host, &looper)[0].level, -9.0);
    // A channel that is removed comes back with everything it had.
    assert!(edit(&mut host, &looper, SharedEdit::Remove { id: 1 }, None));
    host.run(&looper, Command::Undo);
    assert_eq!(shared(&mut host, &looper)[0].send(RackStrip::Track(0)), 0.3);
}

#[test]
fn sends_follow_their_track() {
    let (looper, mut host) = song();
    for (t, v) in [(0, 0.1), (1, 0.2), (2, 0.3)] {
        assert!(edit(&mut host, &looper, send(2, t, v), None));
    }
    let sends = |host: &mut Host| -> Vec<f64> {
        let c = &shared(host, &looper)[1];
        (0..4).map(|t| c.send(RackStrip::Track(t))).collect()
    };
    assert!(host.ok(&looper, Command::DuplicateTrack { track: 1, content: true }));
    assert_eq!(sends(&mut host), [0.1, 0.2, 0.3, 0.2]);
    assert!(host.ok(&looper, Command::RemoveTrackAt(1.0)));
    assert_eq!(sends(&mut host), [0.1, 0.3, 0.2, 0.0]);
    host.run(&looper, Command::Undo);
    assert_eq!(sends(&mut host), [0.1, 0.2, 0.3, 0.2]);
    // The last track goes with what it sent; a new one sends nothing.
    assert!(host.ok(&looper, Command::RemoveTrack));
    assert!(host.ok(&looper, Command::AddTrack));
    assert_eq!(sends(&mut host), [0.1, 0.2, 0.3, 0.0]);
    // Saved, opened, saved again.
    let doc = host.document(&looper).unwrap();
    assert_eq!(doc.version, loop_format::SHARED_VERSION);
    let value = stored(&doc);
    assert_eq!(stored(&read(&value)), value);
    // A new song has none.
    host.run(&looper, Command::Clear);
    assert!(shared(&mut host, &looper).is_empty());
}

#[test]
fn solo_keeps_a_track_with_its_shared_effects() {
    let (looper, mut host) = song();
    let gates = || looper.shared_gates().unwrap();
    let all = [true; TRACK_COUNT + 1];
    assert_eq!(gates().dry, all);
    assert!(gates().channels.iter().all(|c| c.open && c.heard == all));
    // A soloed track: its sends alone, through every channel.
    host.run(&looper, Command::Solo(1.0, true));
    let g = gates();
    assert_eq!(g.dry, all, "the strips' own gates close the rest");
    let only: [bool; TRACK_COUNT + 1] = std::array::from_fn(|i| i == 1);
    assert!(g.channels.iter().all(|c| c.open && c.heard == only));
    // With a soloed channel beside it: everything sent there too.
    assert!(edit(&mut host, &looper, SharedEdit::Solo { id: 2, on: true }, None));
    let g = gates();
    assert_eq!(g.dry, only);
    assert!(g.channels[0].open && g.channels[0].heard == only);
    assert!(g.channels[1].open && g.channels[1].heard == all);
    // A soloed channel alone.
    host.run(&looper, Command::Solo(1.0, false));
    let g = gates();
    assert_eq!(g.dry, [false; TRACK_COUNT + 1]);
    assert!(!g.channels[0].open && g.channels[1].open && g.channels[1].heard == all);
    // Mute wins.
    assert!(edit(&mut host, &looper, SharedEdit::Mute { id: 2, on: true }, None));
    assert!(!gates().channels[1].open);
}

#[test]
fn lanes_are_undo_steps_and_follow_their_track() {
    let (looper, mut host) = song();
    let line = vec![[0.0, 0.1], [4.0, 0.9]];
    let lane = |t: usize, to: &str, points: &[[f64; 2]]| Command::Lane {
        strip: RackStrip::Track(t),
        to: to.into(),
        points: points.to_vec(),
    };
    let lanes = |host: &mut Host| -> Vec<String> {
        host.document(&looper).and_then(|d| d.racks).map(|r| r.lanes.into_keys().collect()).unwrap_or_default()
    };
    assert!(host.ok(&looper, lane(1, "send2", &line)));
    assert!(host.ok(&looper, lane(2, "pan", &line)));
    assert!(!host.ok(&looper, lane(2, "pan", &line)), "no change is no step");
    assert!(!host.ok(&looper, lane(2, "fx:phaser.rate", &line)), "no such effect");
    assert!(!host.ok(&looper, lane(4, "pan", &line)), "no such track");
    let shared = Command::Volume { strip: RackStrip::Shared(2), points: line.clone() };
    assert!(host.ok(&looper, shared));
    host.run(&looper, Command::Undo);
    host.run(&looper, Command::Undo);
    assert_eq!(lanes(&mut host), ["track1:send2"]);
    host.run(&looper, Command::Redo);
    assert_eq!(lanes(&mut host), ["track1:send2", "track2:pan"]);
    // A copy with the music has the lanes; one of the settings alone has not.
    assert!(host.ok(&looper, Command::DuplicateTrack { track: 1, content: true }));
    assert_eq!(lanes(&mut host), ["track1:send2", "track2:pan", "track3:send2"]);
    assert!(host.ok(&looper, Command::DuplicateTrack { track: 1, content: false }));
    assert_eq!(lanes(&mut host).len(), 3);
    assert!(host.ok(&looper, Command::RemoveTrackAt(1.0)));
    assert_eq!(lanes(&mut host), ["track1:pan", "track2:send2"]);
    host.run(&looper, Command::Undo);
    assert_eq!(lanes(&mut host), ["track1:send2", "track2:pan", "track3:send2"]);
    // Without the shared channel there is no send to move.
    assert!(edit(&mut host, &looper, SharedEdit::Remove { id: 2 }, None));
    assert_eq!(lanes(&mut host), ["track2:pan"]);
}
