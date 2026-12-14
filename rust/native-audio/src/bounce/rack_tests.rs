//! Racks in the export: a song's strip racks (format version 7) bounce
//! with it, the same bytes every time, and the master's rack sits before
//! the output limiter (the export still holds −1 dBTP).
use super::tests::{bounce, fixture, rms, scratch, true_peak};
use super::*;
use serde_json::{json, Value};
use std::fs;

fn unit(kind: &str, set: &[(&str, f64)]) -> Value {
    let mut u = note_instrument::rack::new_unit(kind, std::iter::empty()).unwrap();
    for (k, v) in set {
        u.values.insert((*k).into(), *v);
    }
    let mut value = json!({"type": u.kind, "id": u.id, "values": u.values});
    if !u.options.is_empty() {
        value["options"] = Value::Object(u.options);
    }
    value
}
/// The fixture with a phaser on track 1, a spring on track 2 and a hot
/// master: a compressor pushed 12 dB into a limiter.
pub(super) fn racked(song: &Song) -> Song {
    let mut song = song.clone();
    let mut value = serde_json::to_value(&song.document).unwrap();
    value["version"] = json!(7);
    value["racks"] = json!({
        "tracks": [
            {"units": [unit("phaser", &[("rate", 1.0), ("mix", 0.6)])]},
            {"units": [unit("spring", &[("mix", 0.4)])]}
        ],
        "master": {"units": [
            unit("compressor", &[("makeup_db", 12.0)]),
            unit("limiter", &[("ceiling_db", 0.0), ("push_db", 6.0)])
        ]}
    });
    song.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid racked song")
        .into();
    assert!(song.document.racks.is_some());
    song
}

#[test]
fn a_songs_racks_bounce_with_it_the_same_every_time() {
    let dir = scratch("racks");
    let (song, setup) = fixture(&dir, 2);
    let (plain, _) = bounce(&song, &setup);
    let with = racked(&song);
    let (a, rendered) = bounce(&with, &setup);
    let (b, _) = bounce(&with, &setup);
    assert!(
        a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.map(f32::to_bits) == y.map(f32::to_bits)),
        "the same bytes twice"
    );
    let n = plain.len().min(a.len());
    let diff: Vec<[f32; 2]> = (0..n).map(|i| [a[i][0] - plain[i][0], a[i][1] - plain[i][1]]).collect();
    let (plain_rms, racked_rms, diff_rms) = (rms(&plain[..n]), rms(&a[..n]), rms(&diff));
    eprintln!("plain {plain_rms:.4} racked {racked_rms:.4} difference {diff_rms:.4}");
    assert!(diff_rms > 0.1 * plain_rms, "the racks are in the export");
    assert!(racked_rms > plain_rms * 1.5, "the hot master is louder");
    let peak = 20.0 * true_peak(&a[..rendered.song_frames as usize]).log10();
    eprintln!("true peak {peak:.2} dBTP");
    assert!(peak <= -0.95, "the output limiter still holds: {peak:.2} dBTP");
    fs::remove_dir_all(dir).unwrap();
}
