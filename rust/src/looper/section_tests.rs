//! Section moves: every track, the drums and the automation move together.

use super::recording_tests::audio_config;
use super::track_count_tests::{read, stored, Host};
use super::*;
use serde_json::json;

fn desktop() -> Looper {
    Looper::new(Config { variable_tracks: true, ..audio_config() })
}
fn note(id: u32, beat: f64) -> serde_json::Value {
    json!({"id": id, "beat": beat, "midi": 60, "duration": 1, "velocity": 0.8})
}
/// Four bars: a note on every bar of track 1, an audio take over bars 1–3, a
/// looped part over bars 3–4, a drum chain, and automation of everything a
/// lane can move on every kind of strip.
fn song() -> serde_json::Value {
    let mut drums = serde_json::to_value(crate::drum_machine::DrumMachine::default()).unwrap();
    drums["mode"] = json!("song");
    drums["chain"] = json!([0, 1, 2, 3]);
    let echo = json!({"units": [{"type": "delay", "id": "delay", "values": {"mix": 0.4}}]});
    let line = |a: f64, b: f64| json!([[1, a], [7, b], [7.5, 0.5], [13, a]]);
    json!({"version": 10, "length": 16, "kinds": ["midi", "audio", "midi"], "muted": [false, false, false],
        "soloed": [false, false, false], "quantize": [0, 0, 0], "instruments": [null, null, null], "tracks": 3,
        "layers": [
            {"track": 0, "span": [0, 16], "notes": [note(1, 0.0), note(2, 4.0), note(3, 8.0), note(4, 12.0)],
             "wheels": [{"beat": 9, "bend": 9000}]},
            {"track": 1, "span": [0, 12], "notes": [], "audio": {"id": "take-1", "at": 0, "tempo": 120, "fadeIn": [0, 6]}},
            {"track": 2, "span": [8, 10], "loopEnd": 16, "notes": [note(5, 8.0)]}],
        "drums": drums,
        "racks": {"tracks": [echo, null, null], "drums": echo, "master": echo,
            "shared": [{"id": 1, "name": "Shared 1", "rack": echo}],
            "volume": {"track0": [[0, 1], [8, 0.5]], "drums": line(0.3, 1.0), "shared1": line(1.0, 0.0), "master": [[6, 0.25]]},
            "lanes": {
                "track0:pan": line(0.0, 1.0), "track1:lowCut": line(0.0, 0.9), "track2:reverb": line(0.6, 0.1),
                "track1:send1": line(1.0, 0.2), "track0:fx:delay.time": line(0.2, 0.8),
                "drums:pan": line(0.9, 0.4), "drums:lowCut": line(0.1, 0.7), "drums:reverb": line(0.0, 0.5),
                "drums:send1": line(0.8, 0.0), "drums:fx:delay.mix": line(0.5, 1.0),
                "shared1:pan": line(1.0, 0.1), "shared1:lowCut": line(0.3, 0.6), "shared1:fx:delay.feedback": line(0.1, 0.5),
                "master:lowCut": line(0.0, 0.4), "master:fx:delay.mix": line(0.2, 0.0)}}})
}
fn loaded(range: [f64; 2]) -> (Looper, Host, Document) {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&song()), String::new()));
    assert!(host.ok(&looper, Command::SetCycle(Some(range[0]), Some(range[1]))));
    let doc = host.document(&looper).unwrap();
    (looper, host, doc)
}
/// Every onset of `track` that sounds, repeats included.
fn onsets(doc: &Document, track: f64) -> Vec<f64> {
    let mut budget = usize::MAX;
    let mut out: Vec<f64> = doc
        .layers
        .iter()
        .filter(|l| l.track == track)
        .flat_map(|l| loop_format::sounding_notes(l, &mut budget).map(|(_, n)| n.beat).collect::<Vec<_>>())
        .collect();
    out.sort_by(f64::total_cmp);
    out
}
/// The audio spans of track 2 and where each one's take starts.
fn takes(doc: &Document) -> Vec<([f64; 2], f64)> {
    let mut out: Vec<_> = doc.layers.iter().filter_map(|l| Some((l.span?, l.audio.as_ref()?.at))).collect();
    out.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    out
}
fn chain(doc: &Document) -> Vec<Option<u16>> {
    doc.drums.as_ref().unwrap().chain.clone()
}
/// Every automation lane, by what it moves.
fn lanes(doc: &Document) -> Vec<(String, Vec<[f64; 2]>)> {
    let racks = doc.racks.as_ref().unwrap();
    racks.volume.iter().chain(&racks.lanes).map(|(key, points)| (key.clone(), points.clone())).collect()
}
fn section(host: &mut Host, looper: &Looper, op: SectionOp, to: Option<f64>) -> Document {
    assert!(host.ok(looper, Command::Section { op, to }), "{op:?}");
    let doc = host.document(looper).unwrap();
    assert_eq!(read(&stored(&doc)).layers.len(), doc.layers.len(), "it stores");
    doc
}
/// The new song equals the old one read through `from`: the old beat that now
/// sounds at each new beat (none: silence).
fn carried(before: &Document, after: &Document, from: impl Fn(f64) -> Option<f64>) {
    for track in [0.0, 2.0] {
        let (old, new) = (onsets(before, track), onsets(after, track));
        for beat in 0..after.length as u32 {
            let beat = f64::from(beat);
            let was = from(beat).is_some_and(|b| old.contains(&b));
            assert_eq!(new.contains(&beat), was, "track {track} beat {beat}: {new:?}");
        }
    }
    for beat in 0..after.length as u32 {
        let at = f64::from(beat) + 0.5;
        let Some(old) = from(at) else { continue };
        let (was, is) = (lanes(before), lanes(after));
        assert_eq!((was.len(), is.len()), (19, 19), "every lane is there");
        for ((key, old_points), (same, points)) in was.iter().zip(&is) {
            assert_eq!(key, same);
            let (a, b) = (loop_format::volume_at(old_points, old), loop_format::volume_at(points, at));
            assert!((a - b).abs() < 1e-4, "{key} at {at}: {a} is {b}, {points:?}");
        }
        let take = |doc: &Document, at: f64| takes(doc).iter().find(|t| at >= t.0[0] && at < t.0[1]).map(|t| at - t.1);
        assert_eq!(take(before, old), take(after, at), "audio at {at}: {:?}", takes(after));
        assert_eq!(chain(before).get((old / 4.0) as usize), chain(after).get((at / 4.0) as usize), "drums at {at}");
    }
}

#[test]
fn deleting_bars_closes_the_gap_on_every_track_as_one_step() {
    let (looper, mut host, before) = loaded([4.0, 8.0]);
    let after = section(&mut host, &looper, SectionOp::Delete, None);
    assert_eq!(after.length, 12.0);
    carried(&before, &after, |b| Some(if b < 4.0 { b } else { b + 4.0 }));
    host.run(&looper, Command::Undo);
    let undone = host.document(&looper).unwrap();
    assert_eq!(chain(&undone).len(), 4);
    assert_eq!((&undone.layers, undone.length), (&before.layers, 16.0));
    assert_eq!(undone.racks, before.racks);
}

#[test]
fn inserted_bars_are_empty_and_everything_after_moves_on() {
    let (looper, mut host, before) = loaded([4.0, 8.0]);
    let after = section(&mut host, &looper, SectionOp::Insert, None);
    assert_eq!(after.length, 20.0);
    carried(&before, &after, |b| if b < 4.0 { Some(b) } else if b < 8.0 { None } else { Some(b - 4.0) });
    assert_eq!(chain(&after), [Some(0), None, Some(1), Some(2), Some(3)]);
}

#[test]
fn a_duplicated_range_plays_again_right_after_itself() {
    let (looper, mut host, before) = loaded([4.0, 8.0]);
    let after = section(&mut host, &looper, SectionOp::Duplicate, None);
    assert_eq!(after.length, 20.0);
    assert_eq!(after.cycle, Some([8.0, 12.0]));
    carried(&before, &after, |b| Some(if b < 8.0 { b } else { b - 4.0 }));
}

#[test]
fn a_moved_range_trades_places_with_what_it_passes() {
    // Bars 3 to the front, then bar 1 to the end.
    let (looper, mut host, before) = loaded([8.0, 12.0]);
    let after = section(&mut host, &looper, SectionOp::Move, Some(0.0));
    assert_eq!((after.length, after.cycle), (16.0, Some([0.0, 4.0])));
    let map = |b: f64| Some(if b < 4.0 { b + 8.0 } else if b < 12.0 { b - 4.0 } else { b });
    carried(&before, &after, map);
    assert!(!host.ok(&looper, Command::Section { op: SectionOp::Move, to: Some(0.0) }), "already there");
    let before = after;
    let after = section(&mut host, &looper, SectionOp::Move, Some(12.0));
    assert_eq!((after.length, after.cycle), (16.0, Some([12.0, 16.0])));
    carried(&before, &after, |b| Some(if b < 12.0 { b + 4.0 } else { b - 12.0 }));
    // Later by less than its own length: it trades with the bar it passes.
    let (looper, mut host, before) = loaded([0.0, 8.0]);
    let after = section(&mut host, &looper, SectionOp::Move, Some(4.0));
    assert_eq!((after.length, after.cycle), (16.0, Some([4.0, 12.0])));
    carried(&before, &after, |b| Some(if b < 4.0 { b + 8.0 } else if b < 12.0 { b - 4.0 } else { b }));
}

#[test]
fn with_no_range_it_is_the_whole_song_which_cannot_be_deleted() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&song()), String::new()));
    let op = |op| Command::Section { op, to: None };
    assert!(!host.ok(&looper, op(SectionOp::Delete)), "the whole song");
    assert!(host.ok(&looper, op(SectionOp::Duplicate)));
    assert_eq!(host.document(&looper).unwrap().length, 32.0);
}

#[test]
fn take_groups_are_cut_together_and_a_silent_stretch_stays_silent() {
    let looper = desktop();
    let mut host = Host::new();
    let take = |n: u32, active: bool, notes: Vec<serde_json::Value>| json!({"track": 0, "span": [0, 16], "group": 1, "take": n, "active": active, "notes": notes});
    let value = json!({"version": 8, "length": 16, "kinds": ["midi"], "muted": [false], "soloed": [false], "quantize": [0],
        "instruments": [null], "tracks": 1, "layers": [
            take(1, false, vec![note(1, 1.0), note(2, 9.0), note(3, 13.0)]),
            // The playing take has nothing in the last bar.
            take(2, true, vec![note(4, 2.0), note(5, 10.0)])]});
    host.run(&looper, Command::Load(read(&value), String::new()));
    assert!(host.ok(&looper, Command::SetCycle(Some(4.0), Some(8.0))));
    let after = section(&mut host, &looper, SectionOp::Delete, None);
    let sounding: Vec<f64> = after.layers.iter().filter(|l| l.active != Some(false)).flat_map(|l| l.notes.iter().map(|n| n.beat)).collect();
    assert_eq!(sounding, [2.0, 6.0]);
    for layer in &after.layers {
        let group: Vec<_> = after.layers.iter().filter(|l| l.group == layer.group).collect();
        assert!(layer.group.is_none() || group.iter().all(|l| l.span == layer.span), "{:?}", after.layers);
    }
}

/// A song in 4/4 of a drum chain and one part over its second and third bars.
fn chained() -> serde_json::Value {
    let mut drums = serde_json::to_value(crate::drum_machine::DrumMachine::default()).unwrap();
    drums["mode"] = json!("song");
    drums["chain"] = json!([0, 1, 2, 3]);
    json!({"version": 10, "length": 16, "kinds": ["midi"], "muted": [false], "soloed": [false], "quantize": [0],
        "instruments": [null], "tracks": 1, "drums": drums,
        "layers": [{"track": 0, "span": [9, 12], "notes": [note(1, 9.0)]}]})
}

#[test]
fn after_a_new_time_signature_the_drums_and_the_parts_move_by_the_same_bars() {
    use crate::signature::TimeSignature::ThreeFour;
    // The range in 4/4 (none: the whole song), the range in 3/4 it becomes,
    // and by how many bars of 3 a duplicate moves what follows it.
    for (range, on_lines, bars) in [(Some([4.0, 8.0]), Some([3.0, 9.0]), 2), (None, None, 6)] {
        let looper = desktop();
        let mut host = Host::new();
        host.run(&looper, Command::Load(read(&chained()), String::new()));
        if let Some([a, b]) = range {
            assert!(host.ok(&looper, Command::SetCycle(Some(a), Some(b))));
        }
        assert!(host.ok(&looper, Command::Meter(ThreeFour)));
        let before = host.document(&looper).unwrap();
        assert_eq!((before.cycle, before.length), (on_lines, 16.0));
        let after = section(&mut host, &looper, SectionOp::Duplicate, None);
        assert_eq!(after.length % 3.0, 0.0);
        let shift = 3.0 * bars as f64;
        assert!(onsets(&after, 0.0).contains(&(9.0 + shift)), "{:?}", onsets(&after, 0.0));
        assert_eq!(chain(&after)[3 + bars], chain(&before)[3], "{:?}", chain(&after));
        // Undone, the section and then the time signature: the old range.
        host.run(&looper, Command::Undo);
        host.run(&looper, Command::Undo);
        let undone = host.document(&looper).unwrap();
        assert_eq!((undone.meter, undone.cycle, undone.length), (None, range, 16.0));
    }
}

#[test]
fn a_range_past_the_songs_last_whole_bar_keeps_its_last_bar() {
    let looper = desktop();
    let mut host = Host::new();
    let mut song = chained();
    song["layers"][0]["span"] = json!([4, 8]);
    song["layers"][0]["notes"] = json!([note(1, 4.0)]);
    song["length"] = json!(8);
    song["drums"]["chain"] = json!([0, 1]);
    song["cycle"] = json!([4, 8]);
    host.run(&looper, Command::Load(read(&song), String::new()));
    assert!(host.ok(&looper, Command::Meter(crate::signature::TimeSignature::ThreeFour)));
    let doc = host.document(&looper).unwrap();
    assert_eq!((doc.cycle, doc.length), (Some([3.0, 9.0]), 9.0));
    assert_eq!(read(&stored(&doc)).cycle, doc.cycle);
}

#[test]
fn a_song_opened_with_its_range_off_the_bar_lines_moves_whole_bars() {
    let looper = desktop();
    let mut host = Host::new();
    let mut song = chained();
    song["meter"] = json!("3/4");
    song["cycle"] = json!([4, 8]);
    host.run(&looper, Command::Load(read(&song), String::new()));
    let after = section(&mut host, &looper, SectionOp::Duplicate, None);
    assert_eq!((after.cycle, onsets(&after, 0.0)), (Some([9.0, 15.0]), vec![15.0]));
    assert_eq!(chain(&after)[..6], [Some(0), Some(1), Some(2), Some(1), Some(2), Some(3)]);
}

/// Bar 1 deleted, then instead bar 2 moved to the front, on a song of `parts`
/// (four bars of 4/4, sixteenths quantized): track 1's part that starts the
/// song afterwards, each time stored and read back.
fn first_parts(parts: serde_json::Value) -> [Layer; 2] {
    let song = json!({"version": 10, "length": 16, "kinds": ["midi"], "muted": [false], "soloed": [false],
        "quantize": [0.25], "instruments": [null], "tracks": 1, "layers": parts});
    [(SectionOp::Delete, 0.0, None), (SectionOp::Move, 4.0, Some(0.0))].map(|(op, start, to)| {
        let looper = desktop();
        let mut host = Host::new();
        host.run(&looper, Command::Load(read(&song), String::new()));
        assert!(host.ok(&looper, Command::SetCycle(Some(start), Some(start + 4.0))));
        let after = section(&mut host, &looper, op, to);
        let first = |l: &&Layer| l.span.is_some_and(|s| s[0] == 0.0);
        after.layers.iter().find(first).unwrap().clone()
    })
}

#[test]
fn a_note_played_early_onto_the_bar_line_stays_in_the_song() {
    let early = json!({"id": 1, "beat": 4, "raw": 3.98, "midi": 60, "duration": 1, "velocity": 0.8});
    // Whole parts, and parts the section cuts.
    for span in [[4, 8], [4, 16], [0, 16]] {
        for part in first_parts(json!([{"track": 0, "span": span, "notes": [early, note(2, 5.0)]}])) {
            assert_eq!(part.notes.iter().map(|n| (n.beat, n.raw)).collect::<Vec<_>>()[0], (0.0, Some(0.0)));
        }
    }
}

#[test]
fn what_the_wheel_and_the_knobs_did_before_the_song_is_held_at_its_start() {
    let wheels = json!([{"beat": 1, "bend": 9000}, {"beat": 2, "bend": 10000, "pad_y": 40}, {"beat": 5, "bend": 8192}]);
    let moves = json!([{"to": "k1", "points": [[1, 0.0], [3, 0.2], [5, 0.6], [6, 1.0]]}, {"to": "k2", "points": [[6, 0.5]]}]);
    // A part the section cuts, and the right half of a split part.
    for span in [[0, 16], [4, 16], [4, 8]] {
        for part in first_parts(json!([{"track": 0, "span": span, "notes": [note(1, 4.0)], "wheels": wheels, "moves": moves}])) {
            let held = WheelPoint { beat: 0.0, bend: 10000, pad_y: Some(40) };
            assert_eq!(part.wheels, [held, WheelPoint { beat: 1.0, bend: 8192, pad_y: None }]);
            // The knob was halfway from 0.2 to 0.6 when the bar began.
            assert!((part.moves[0].points[0][1] - 0.4).abs() < 1e-12);
            assert_eq!(part.moves[0].points.iter().map(|p| p[0]).collect::<Vec<_>>(), [0.0, 1.0, 2.0]);
            assert_eq!(part.moves[1].points, [[2.0, 0.5]]);
        }
    }
    // What a trim hides keeps its place before the song.
    let trimmed = json!([{"track": 0, "span": [4, 16], "trimmed": true, "wheels": wheels, "moves": moves,
        "notes": [note(1, 1.0), note(2, 4.0)]}]);
    for part in first_parts(trimmed) {
        assert_eq!((part.notes[0].beat, part.wheels[0].beat), (-3.0, -3.0));
        assert_eq!(part.moves[0].points[0], [-3.0, 0.0]);
    }
}

/// Xorshift: the same songs every time.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 11
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    /// 0 to 1.
    fn part(&mut self) -> f64 {
        self.below(1 << 20) as f64 / f64::from(1 << 20)
    }
    /// Sorted beats from `lo` to `hi`, some on sixteenths.
    fn beats(&mut self, most: usize, lo: f64, hi: f64) -> Vec<f64> {
        let mut out: Vec<f64> = (0..1 + self.below(most))
            .map(|_| {
                let at = lo + self.part() * (hi - lo);
                if self.one_in(2) { ((at * 4.0).round() / 4.0).clamp(lo, hi) } else { at }
            })
            .collect();
        out.sort_by(f64::total_cmp);
        out.dedup();
        out
    }
    fn curve(&mut self, end: f64) -> serde_json::Value {
        self.beats(6, 0.0, end).into_iter().map(|b| json!([b, self.part()])).collect()
    }
}

/// A song with everything a section edit carries, of a few bars of 4/4, 3/4
/// or 7/8.
fn random_song(dice: &mut Dice) -> serde_json::Value {
    let (meter, bar) = [("4/4", 4.0), ("3/4", 3.0), ("7/8", 3.5)][dice.below(3)];
    let bars = 2 + dice.below(6);
    // At times it ends inside a bar, as after a new time signature.
    let length = bars as f64 * bar + if dice.one_in(4) { 0.5 + dice.below(4) as f64 / 2.0 } else { 0.0 };
    let quantize: Vec<f64> = (0..3).map(|_| [0.0, 1.0, 0.5, 0.25][dice.below(4)]).collect();
    let mut id = 0;
    let mut layers = vec![];
    for n in 0..2 + dice.below(5) {
        // Tracks 1 to 3 play notes, track 4 audio.
        let track = dice.below(4);
        let line = |dice: &mut Dice, lo: usize| (lo + dice.below(bars - lo + 1)) as f64 * bar;
        let start = if dice.one_in(3) { dice.below((2.0 * length) as usize - 1) as f64 / 2.0 } else { line(dice, 0).min(length - bar) };
        let end = (start + if dice.one_in(3) { 0.5 + dice.part() * 6.0 } else { bar * (1 + dice.below(bars)) as f64 }).min(length);
        let looped = dice.one_in(4) && end < length - 0.5;
        let loop_end = end + 0.25 + dice.part() * (length - end - 0.25);
        if track == 3 {
            let at = start - dice.part() * 5.0;
            let mut audio = json!({"id": format!("take-{n}"), "at": at, "tempo": 120});
            if dice.one_in(2) {
                audio["gain"] = json!(-3.0);
                audio["fadeIn"] = json!([start - at, start - at + 1.0]);
                audio["fadeOut"] = json!([end - at - 0.5, end - at]);
            }
            let mut layer = json!({"track": 3, "span": [start, end], "notes": [], "audio": audio});
            if looped {
                layer["loopEnd"] = json!(loop_end);
            }
            layers.push(layer);
            continue;
        }
        let trimmed = dice.one_in(3);
        // Hidden before a trim, down to before the song, and after it.
        let (lo, hi) = if trimmed { (start - 6.0, end + 6.0) } else { (start, end - 0.01) };
        let grid = quantize[track];
        let takes = if dice.one_in(3) { 2 + dice.below(2) } else { 1 };
        for take in 0..takes {
            let mut notes: Vec<_> = dice.beats(6, lo, hi).into_iter().map(|beat| {
                id += 1;
                let mut note = json!({"id": id, "beat": beat, "midi": 40 + dice.below(40), "duration": 0.1 + dice.part() * 4.0, "velocity": 0.7});
                if grid > 0.0 && beat >= start {
                    // Played early or late, and quantized into the part.
                    let snapped = ((beat / grid).round() * grid).max(start);
                    note["beat"] = json!(snapped);
                    note["raw"] = json!((snapped + (dice.part() - 0.5) * grid).max(0.0));
                }
                note
            }).collect();
            if notes.iter().all(|n| n["beat"].as_f64().unwrap() < start) {
                id += 1;
                notes.push(json!({"id": id, "beat": start, "midi": 60, "duration": 1, "velocity": 0.7}));
            }
            let mut layer = json!({"track": track, "span": [start, end], "notes": notes});
            if trimmed {
                layer["trimmed"] = json!(true);
            }
            if takes > 1 {
                layer["group"] = json!(n + 1);
                layer["take"] = json!(take + 1);
                layer["active"] = json!(take == 0);
            }
            if looped {
                layer["loopEnd"] = json!(loop_end);
            }
            // The envelope of a split part's halves reaches past them.
            let from = if trimmed { lo } else { 0.0 };
            if dice.one_in(2) {
                layer["wheels"] = dice.beats(8, from, length).into_iter()
                    .map(|beat| json!({"beat": beat, "bend": dice.below(16384), "pad_y": dice.below(128)})).collect();
            }
            if dice.one_in(2) {
                layer["moves"] = ["k1", "pad_x"].map(|to| {
                    let points: Vec<_> = dice.beats(8, from, length).into_iter().map(|b| [b, dice.part()]).collect();
                    json!({"to": to, "points": points})
                }).to_vec().into();
            }
            layers.push(layer);
        }
    }
    let mut drums = serde_json::to_value(crate::drum_machine::DrumMachine::default()).unwrap();
    drums["mode"] = json!("song");
    drums["chain"] = (0..bars).map(|_| if dice.one_in(4) { json!(null) } else { json!(dice.below(4)) }).collect();
    let mut song = json!({"version": 10, "length": length, "meter": meter, "tracks": 4,
        "kinds": ["midi", "midi", "midi", "audio"], "muted": [false, false, false, false], "soloed": [false, false, false, false],
        "quantize": [quantize[0], quantize[1], quantize[2], 0], "instruments": [null, null, null, null], "layers": layers,
        "racks": {"tracks": [null, null, null, null], "volume": {"track0": dice.curve(length), "drums": dice.curve(length)},
            "lanes": {"track1:pan": dice.curve(length), "track3:lowCut": dice.curve(length), "master:lowCut": dice.curve(length)}}});
    if dice.one_in(2) {
        song["drums"] = drums;
    }
    if dice.one_in(4) {
        // A range off the bar lines.
        song["cycle"] = json!([1, 5 + dice.below(length as usize - 4)]);
    }
    song
}

/// Two stored songs are the same (else the fields that differ).
fn same(a: &serde_json::Value, b: &serde_json::Value, what: &str) {
    let (a, b) = (a.as_object().unwrap(), b.as_object().unwrap());
    for key in a.keys().chain(b.keys()) {
        assert_eq!(a.get(key), b.get(key), "{what}: {key}");
    }
}
/// The song as it is stored, which opens as the same song again.
fn storable(doc: &Document, what: &str) -> serde_json::Value {
    let value = stored(doc);
    let again = loop_format::sanitize_audio(&value, crate::config::TRACK_COUNT)
        .unwrap_or_else(|| panic!("{what}: it can be saved but not opened: {value}"));
    same(&stored(&again.into()), &value, &format!("{what}: read back"));
    value
}

#[test]
fn any_section_edits_leave_a_song_that_stores_and_undoes_exactly() {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let mut edits = [0; 4];
    for round in 0..400 {
        let song = random_song(&mut dice);
        let looper = desktop();
        let mut host = Host::new();
        host.run(&looper, Command::Load(read(&song), String::new()));
        let mut what = format!("song {round}");
        for _ in 0..6 {
            let doc = host.document(&looper).unwrap();
            let bar = doc.meter.map_or(4.0, |m| m.bar());
            let bars = (doc.length / bar) as usize;
            if !dice.one_in(4) {
                let a = dice.below(bars);
                let b = a + 1 + dice.below((bars - a).min(3));
                host.ok(&looper, Command::SetCycle(Some(a as f64 * bar), Some(b as f64 * bar)));
            } else if dice.one_in(3) {
                host.ok(&looper, Command::SetCycle(None, None));
            }
            let kind = dice.below(4);
            let op = [SectionOp::Move, SectionOp::Duplicate, SectionOp::Insert, SectionOp::Delete][kind];
            let to = (op == SectionOp::Move).then(|| dice.below(bars + 1) as f64 * bar);
            let before = storable(&host.document(&looper).unwrap(), &what);
            what += &format!(", {op:?} {} to {to:?}", before["cycle"]);
            let done = host.ok(&looper, Command::Section { op, to });
            let Some(after) = host.document(&looper) else {
                // Its only parts were in the deleted bars.
                assert_eq!((op, host.published().beats), (SectionOp::Delete, 0.0), "{what}");
                host.run(&looper, Command::Undo);
                same(&stored(&host.document(&looper).unwrap()), &before, &format!("{what}: undone"));
                continue;
            };
            let after = storable(&after, &what);
            if !done {
                same(&after, &before, &format!("{what}: refused"));
                continue;
            }
            edits[kind] += 1;
            host.run(&looper, Command::Undo);
            same(&stored(&host.document(&looper).unwrap()), &before, &format!("{what}: undone"));
            host.run(&looper, Command::Redo);
            same(&stored(&host.document(&looper).unwrap()), &after, &format!("{what}: redone"));
        }
    }
    assert!(edits.iter().all(|&n| n > 200), "{edits:?}");
}
