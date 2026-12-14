//! The two-track recipe: a voice on track 1 through `soul-vocal-70s`, a
//! piano on track 0 carrying `make-room-for-the-voice` (keyed by track
//! 1), both in one song environment (`vocal-plate`). Rendered through the
//! renderer as a song, the piano's presence band dips while the voice
//! sings and comes back when it stops, and the pair stays clean and level.
//! The piano's own contribution is isolated by rendering the voice alone
//! and subtracting: the voice's chain is the same in both renders, and
//! everything after the buses (the plate, the strips) is linear at these
//! levels.
mod support;
use note_instrument::chain::{character, ApplyMode};
use note_instrument::{apply_character, bundled};
use note_instrument_lab::voice::sung_line;
use note_instrument_lab::{
    render_song, track_sound, Definition, Phrase, Song, TrackAudio,
};
use support::measure::*;

const RATE: u32 = 48000;
const SR: f64 = RATE as f64;

/// Sustained piano chords under the whole take and three seconds after.
fn chords() -> Phrase {
    let mut notes = Vec::new();
    for (k, root) in [45, 41, 48, 43, 45, 41, 48].iter().enumerate() {
        for (i, interval) in [0, 7, 12, 16].iter().enumerate() {
            notes.push(format!(
                r#"{{"key": {}, "velocity": {}, "start": {}, "duration": 2.0}}"#,
                root + interval,
                0.62 - 0.04 * i as f64,
                k as f64 * 2.0
            ));
        }
    }
    Phrase::from_json(&format!(
        r#"{{"tail": 2.0, "notes": [{}]}}"#,
        notes.join(",")
    ))
    .unwrap()
}

#[test]
fn the_piano_makes_room_for_the_singer_in_one_shared_plate() {
    let take = sung_line(RATE, -6.0);
    let piano = Definition::Json(
        apply_character(
            &bundled("piano").unwrap().replacen(
                "\"id\": \"piano\"",
                "\"id\": \"piano_under_voice\"",
                1,
            ),
            character("make-room-for-the-voice").unwrap(),
            ApplyMode::Replace,
        )
        .unwrap(),
    );
    let phrase = chords();
    let plate = character("vocal-plate").unwrap();
    let voice = || {
        TrackAudio::new(
            1,
            &take.audio,
            Some(track_sound(Some("soul-vocal-70s"), None).unwrap()),
        )
    };
    let song = |with_piano: bool, with_voice: bool| {
        render_song(
            &Song {
                instrument: with_piano.then_some((&piano, &phrase)),
                instrument_track: Some(0),
                audio: if with_voice {
                    vec![voice()]
                } else {
                    Vec::new()
                },
                environment: Some((plate, None)),
                ..Song::new(RATE)
            },
            &support::sampled_options(),
        )
        .unwrap()
    };
    let both = song(true, true);
    let voice_alone = song(false, true);
    let piano_alone = song(true, false);
    let n = both
        .left
        .len()
        .min(voice_alone.left.len())
        .min(piano_alone.left.len());
    let piano_in_song: Vec<f64> = mono(&both)[..n]
        .iter()
        .zip(&mono(&voice_alone)[..n])
        .map(|(a, b)| a - b)
        .collect();
    let alone = &mono(&piano_alone)[..n];
    // The piano's presence (2-3.5 kHz) and its body (150-500 Hz), with the
    // singer against without, over windows while she sings and after.
    let level = |x: &[f64], lo: f64, hi: f64, t0: f64, t1: f64| {
        rms_db(window(&band(x, SR, lo, hi), SR, t0, t1))
    };
    let dip = |lo: f64, hi: f64, t0: f64, t1: f64| {
        level(&piano_in_song, lo, hi, t0, t1) - level(alone, lo, hi, t0, t1)
    };
    let singing = [(2.2, 2.9), (6.8, 7.7), (10.7, 11.6)];
    let after = take.last_sound() + 1.0;
    let rest = (after, after + 1.0);
    println!("voice on track 1 (soul-vocal-70s), piano on track 0 (make-room-for-the-voice), song environment vocal-plate");
    let mut presence = Vec::new();
    for (t0, t1) in singing {
        let (p, b) = (dip(2000.0, 3500.0, t0, t1), dip(150.0, 500.0, t0, t1));
        println!("  singing {t0:.1}-{t1:.1} s: piano presence {p:+.2} dB, body {b:+.2} dB");
        presence.push((p, b));
    }
    let (p, b) = (
        dip(2000.0, 3500.0, rest.0, rest.1),
        dip(150.0, 500.0, rest.0, rest.1),
    );
    println!(
        "  after the voice {:.1}-{:.1} s: piano presence {p:+.2} dB, body {b:+.2} dB",
        rest.0, rest.1
    );
    for (pd, bd) in &presence {
        assert!(*pd < -2.0, "the presence band makes room: {pd}");
        assert!(
            *pd < bd - 1.0,
            "more in the presence band than the body: {pd} vs {bd}"
        );
    }
    assert!(
        p.abs() < 0.5 && b.abs() < 0.5,
        "it comes back when she stops: {p} {b}"
    );
    // The pair: level and peaks.
    let (l, tp) = (lufs(&both), true_peak(&both));
    println!(
        "  the pair: {l:.1} LUFS, {tp:.1} dBTP (voice alone {:.1} LUFS, piano alone {:.1} LUFS)",
        lufs(&voice_alone),
        lufs(&piano_alone)
    );
    assert!(tp <= -1.0, "the pair clips: {tp}");
}
