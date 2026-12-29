//! Editing (song version 10): triplet quantize grids and a quantize strength.
use super::track_count_tests::{desktop, read, stored, Host};
use super::*;
use serde_json::json;

/// One track with notes played early and late of the beat.
fn loose() -> serde_json::Value {
    json!({"version": 2, "length": 4, "muted": [false], "soloed": [false], "quantize": [0],
        "instruments": [null], "tracks": 1, "layers": [{"track": 0, "span": [0, 4], "notes": [
            {"id": 1, "beat": 0.3, "duration": 0.5, "midi": 60, "velocity": 0.5},
            {"id": 2, "beat": 1.6, "duration": 0.5, "midi": 62, "velocity": 0.5},
            {"id": 3, "beat": 3.95, "duration": 0.05, "midi": 64, "velocity": 0.5}]}]})
}
fn beats(host: &mut Host, looper: &Looper) -> Vec<f64> {
    let doc = host.document(looper).unwrap();
    doc.layers[0].notes.iter().map(|n| n.beat).collect()
}
fn close(a: &[f64], b: &[f64]) {
    assert!(a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} != {b:?}");
}

#[test]
fn triplets_and_strength_move_notes_from_their_raw_timing_and_undo() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&loose()), String::new()));
    host.run(&looper, Command::Quantize(0.0, 1.0 / 3.0));
    // The last note would land on the loop's end: it goes to the top.
    close(&beats(&mut host, &looper), &[1.0 / 3.0, 5.0 / 3.0, 0.0]);
    let doc = host.document(&looper).unwrap();
    assert_eq!(doc.version, 10);
    host.run(&looper, Command::QuantizeStrength { track: 0.0, strength: 0.5, gesture: Some(7) });
    close(&beats(&mut host, &looper)[..2], &[0.3 + (1.0 / 3.0 - 0.3) / 2.0, 1.6 + (5.0 / 3.0 - 1.6) / 2.0]);
    // A drag's later moves are the same undo step.
    host.run(&looper, Command::QuantizeStrength { track: 0.0, strength: 0.0, gesture: Some(7) });
    close(&beats(&mut host, &looper), &[0.3, 1.6, 3.95]);
    host.run(&looper, Command::Undo);
    close(&beats(&mut host, &looper), &[1.0 / 3.0, 5.0 / 3.0, 0.0]);
    // Off gives the played timing back.
    host.run(&looper, Command::Quantize(0.0, 0.0));
    close(&beats(&mut host, &looper), &[0.3, 1.6, 3.95]);
}

#[test]
fn a_strength_is_saved_and_read_back_and_songs_without_it_are_stored_as_before() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&loose()), String::new()));
    host.run(&looper, Command::Quantize(0.0, 0.5));
    let doc = host.document(&looper).unwrap();
    assert!(doc.version < 10);
    assert!(stored(&doc).get("quantizeStrength").is_none());
    host.run(&looper, Command::QuantizeStrength { track: 0.0, strength: 0.4, gesture: None });
    let doc = host.document(&looper).unwrap();
    let text = stored(&doc);
    assert_eq!(doc.version, 10);
    assert_eq!(text["quantizeStrength"], json!([0.4]));
    let again = read(&text);
    assert_eq!(again.strength[0], 0.4);
    assert_eq!(again.layers, doc.layers);
}

#[test]
fn a_take_records_at_the_tracks_strength() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.run(&looper, Command::Quantize(0.0, 1.0));
    host.run(&looper, Command::QuantizeStrength { track: 0.0, strength: 0.5, gesture: None });
    host.run(&looper, Command::SetLength(4.0));
    host.pass(&looper, 0, 60.0);
    let note = host.document(&looper).unwrap().layers[0].notes[0].clone();
    let raw = note.raw.expect("the played timing is kept");
    assert!((note.beat - (raw + (raw.round() - raw) / 2.0)).abs() < 1e-9, "{note:?}");
}

/// One audio part on beats 0–8 of take-1.
fn take() -> serde_json::Value {
    json!({"version": 3, "length": 8, "kinds": ["audio"], "muted": [false], "soloed": [false], "quantize": [0],
        "instruments": [null], "tracks": 1, "layers": [{"track": 0, "span": [0, 8], "notes": [], "audio": {"id": "take-1", "at": 0, "tempo": 120}}]})
}
/// What the host is asked to play from the top of the song.
fn clips(host: &mut Host, looper: &Looper) -> Vec<(f64, f64, f64, ClipCount)> {
    host.run(looper, Command::Stop(String::new()));
    host.run(looper, Command::Locate(0.0));
    host.events.clear();
    host.run(looper, Command::Play);
    host.events
        .iter()
        .filter_map(|e| match e {
            Effect::Clip { when, offset, until, count, .. } => Some((*when, *offset, *until, *count)),
            _ => None,
        })
        .collect()
}
fn audio(host: &mut Host, looper: &Looper, layer: usize) -> (loop_format::AudioClip, [f64; 2]) {
    let doc = host.document(looper).unwrap();
    let layer = &doc.layers[layer];
    (layer.audio.clone().unwrap(), layer.span.unwrap())
}
fn shape(host: &mut Host, looper: &Looper, layer: f64, gain: Option<f64>, fade_in: Option<f64>, fade_out: Option<f64>) -> bool {
    host.ok(looper, Command::AudioShape { index: layer, gain, fade_in, fade_out, gesture: None })
}

#[test]
fn a_split_part_is_asked_for_exactly_as_the_whole_one() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&take()), String::new()));
    assert!(shape(&mut host, &looper, 0.0, Some(-6.0), Some(3.0), Some(2.0)));
    assert!(!shape(&mut host, &looper, 0.0, Some(-6.0), Some(3.0), Some(2.0)), "nothing new: no step");
    let doc = host.document(&looper).unwrap();
    assert_eq!(doc.version, 10);
    let text = stored(&doc);
    assert_eq!(read(&text).layers, doc.layers);
    let whole = clips(&mut host, &looper);
    assert_eq!(whole.len(), 1);
    let envelope = whole[0].3.envelope;
    assert!((envelope.gain - 10f64.powf(-0.3)).abs() < 1e-12);
    assert_eq!(envelope.fade_in, Some([0.0, 1.5]));
    assert_eq!(envelope.fade_out, Some([3.0, 4.0]));
    // Cut inside the fade in, then past it: the three pieces play as one.
    for at in [2.0, 5.0] {
        let layer = if at == 2.0 { 0.0 } else { 1.0 };
        assert!(host.ok(&looper, Command::RegionSplit(layer, at)));
    }
    assert_eq!(host.document(&looper).unwrap().layers.len(), 3);
    assert_eq!(clips(&mut host, &looper), whole);
    // Each half shows its own share of the fades.
    let (first, span) = audio(&mut host, &looper, 0);
    assert_eq!((first.fade_in_beats(span), first.fade_out_beats(span)), (2.0, 0.0));
    let (last, span) = audio(&mut host, &looper, 2);
    assert_eq!((last.fade_in_beats(span), last.fade_out_beats(span)), (0.0, 2.0));
    // A change to one piece's volume parts it from the others.
    assert!(shape(&mut host, &looper, 2.0, Some(3.0), None, None));
    // (The first stretch now ends at beat 5, 2.5 s in.)
    assert_eq!(clips(&mut host, &looper)[0].2, 2.5);
}

#[test]
fn a_fade_follows_a_trimmed_edge_and_the_whole_part_fades_once() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Load(read(&take()), String::new()));
    assert!(shape(&mut host, &looper, 0.0, None, Some(1.0), Some(2.0)));
    assert!(host.ok(&looper, Command::RegionTrim { index: 0.0, start: 0.0, end: 4.0 }));
    let (clip, span) = audio(&mut host, &looper, 0);
    assert_eq!((clip.fade_in_beats(span), clip.fade_out_beats(span)), (1.0, 2.0));
    // Looped twice: in at the start, out at the last repeat's end.
    assert!(host.ok(&looper, Command::RegionLoop(0.0, 1.0)));
    let played = clips(&mut host, &looper);
    let first = played.first().unwrap().3.envelope;
    assert_eq!(first.fade_in.map(|r| r[1] - r[0]), Some(0.5));
    assert_eq!(first.fade_out, Some([3.0, 4.0]), "at the last repeat's end");
    host.run(&looper, Command::Undo);
    host.run(&looper, Command::Undo);
    let (clip, span) = audio(&mut host, &looper, 0);
    assert_eq!(span, [0.0, 8.0]);
    assert_eq!((clip.fade_in_beats(span), clip.fade_out_beats(span)), (1.0, 2.0));
}
