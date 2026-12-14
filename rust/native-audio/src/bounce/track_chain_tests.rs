//! Each track owns its whole sound (the owner: "If I have two tracks of
//! piano, they should each have their own settings. They shouldn't
//! share."). Two tracks on the stock Piano at very different pads and
//! knobs: each track's output is what that part plays alone at its own
//! controls, whichever track the player has armed, in the session and in
//! the export; editing one track never moves the other; the song keeps
//! each track's controls apart through a save and a reopen, a song of
//! drums alone included.
//!
//! The chains run free (tape wow and drift, the rooms' modulation), so
//! renders are compared by their octave-band balance and tail length
//! ([`compare`]), not sample for sample.
use super::live_tests::{
    compare, compare_tails, export_setup, live_session, owner_preferences, render_all, scratch,
    two_piano_song, Live, RATE,
};
use super::*;
use crate::control::sound::{SoundAction, SoundTarget};
use crate::control::{Host, LoopLoadGuard};
use crate::render::Renderer;
use note_core::loop_format;
use note_core::looper::{self, Command};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// `song` with only track `keep`'s part (the other track still names the
/// Piano and keeps its pad and knobs; it has no notes).
fn solo(song: &Value, keep: usize) -> Value {
    let mut solo = song.clone();
    solo["layers"]
        .as_array_mut()
        .unwrap()
        .retain(|l| l["track"].as_f64() == Some(keep as f64));
    solo
}
/// As long in the session as [`mute`] takes, without muting: every render
/// a check compares starts its free-running chains (a Leslie's rotors, a
/// tape's wow) at the same moment.
fn same_time(live: &mut Live) {
    live.run(0.2);
}
/// The player mutes track `track` in the session (the song's mute).
fn mute(live: &mut Live, track: usize) {
    live.bounce
        .host
        .loop_command(Command::Mute(track as f64, true))
        .unwrap();
    live.run(0.2);
    let view = live.bounce.host.snapshot().looper.unwrap();
    assert!(view.state.tracks[track].muted, "track {track} muted");
}
/// What a session with `song` open and track `armed` armed plays, and what
/// its export bounces: (played, exported, song frames).
fn played_and_exported(
    dir: &Path,
    song: &Value,
    armed: usize,
    before: impl FnOnce(&mut Live),
) -> (Vec<[f32; 2]>, Vec<[f32; 2]>, usize) {
    let mut live = live_session(dir, &owner_preferences(), song, armed);
    before(&mut live);
    let view = live.bounce.host.snapshot().looper.unwrap();
    let exported = Song::from_session(
        &view,
        live.bounce.host.music_settings(),
        live.bounce.host.selected_choice(),
    )
    .unwrap();
    let export = Bounce::prepare(exported, &export_setup(&live, dir)).unwrap();
    let (exported, rendered) = render_all(export);
    let Live {
        bounce, library, ..
    } = live;
    let (played, _) = render_all(bounce);
    drop(library);
    (played, exported, rendered.song_frames as usize)
}
/// Each part alone, its own track armed: the part at its own controls
/// through its own chain (as it always was), as the session plays it and
/// as it exports. A session's render is compared with a session's, an
/// export with an export: each starts its free-running chains at its own
/// moment (a slow Leslie's rotors are far apart between the two).
struct Solos {
    played: [Vec<[f32; 2]>; 2],
    exported: [Vec<[f32; 2]>; 2],
}
fn solos(dir: &Path, song: &Value) -> Solos {
    let [a, b] = std::array::from_fn(|t| played_and_exported(dir, &solo(song, t), t, same_time));
    Solos {
        played: [a.0, b.0],
        exported: [a.1, b.1],
    }
}
/// Two renders summed sample for sample (the longer one's tail kept).
fn sum(a: &[[f32; 2]], b: &[[f32; 2]]) -> Vec<[f32; 2]> {
    (0..a.len().max(b.len()))
        .map(|i| {
            let x = a.get(i).copied().unwrap_or([0.0; 2]);
            let y = b.get(i).copied().unwrap_or([0.0; 2]);
            [x[0] + y[0], x[1] + y[1]]
        })
        .collect()
}
/// The band balance of `heard` against `reference` holds within the free
/// running chains' wander (the existing export bound: 0.5 dB over the
/// song, 3 dB over the tail).
fn close(label: &str, reference: &[[f32; 2]], heard: &[[f32; 2]], song: usize) {
    close_within(label, reference, heard, song, (0.5, 3.0));
}
/// [`close`] within `bound` (dB over the song, dB over the tail).
fn close_within(
    label: &str,
    reference: &[[f32; 2]],
    heard: &[[f32; 2]],
    song: usize,
    bound: (f64, f64),
) {
    let (body, tail) = compare(label, reference, heard, song);
    assert!(
        body < bound.0,
        "{label}: the song's balance differs by {body:.2} dB"
    );
    assert!(
        tail < bound.1,
        "{label}: the tail's balance differs by {tail:.2} dB"
    );
}

/// With track `armed` armed: each track's own output (the other muted)
/// is its part alone at its own controls, and the whole song is the two
/// parts summed, in the session and in the export.
fn each_track_plays_its_own_chain(armed: usize, name: &str) {
    let song = two_piano_song(["note-piano", "note-piano"]);
    each_track_plays_its_own_sound(&song, armed, name, (0.5, 3.0));
}
/// [`each_track_plays_its_own_chain`] for `song`, within `bound`.
fn each_track_plays_its_own_sound(song: &Value, armed: usize, name: &str, bound: (f64, f64)) {
    let dir = scratch(name);
    let solos = solos(&dir, song);
    let close = |label: &str, reference: &[[f32; 2]], heard: &[[f32; 2]], song: usize| {
        close_within(label, reference, heard, song, bound)
    };
    for track in 0..2 {
        let (played, exported, frames) =
            played_and_exported(&dir, song, armed, |live| mute(live, 1 - track));
        let label = format!("track {track} (track {armed} armed)");
        close(
            &format!("{label}, session"),
            &solos.played[track],
            &played,
            frames,
        );
        close(
            &format!("{label}, export"),
            &solos.exported[track],
            &exported,
            frames,
        );
    }
    let (played, exported, frames) = played_and_exported(&dir, song, armed, same_time);
    let label = format!("both tracks (track {armed} armed)");
    // The song is its solos summed ([`summed_within`]: the sum's tail and
    // the louder mix's need not end together).
    summed_within(
        &format!("{label}, session"),
        [&solos.played[0], &solos.played[1]],
        &played,
        frames,
        bound,
    );
    summed_within(
        &format!("{label}, export"),
        [&solos.exported[0], &solos.exported[1]],
        &exported,
        frames,
        bound,
    );
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn two_piano_tracks_each_play_their_own_chain_with_track_0_armed() {
    each_track_plays_its_own_chain(0, "own-chains-0");
}
#[test]
fn two_piano_tracks_each_play_their_own_chain_with_track_1_armed() {
    each_track_plays_its_own_chain(1, "own-chains-1");
}

/// Two Organ tracks at opposite ends of the drawbars (track 0 soft, track
/// 1 full), the Leslie fast on both (its rotors run free; fast, a tail
/// hears many turns of them, so its level does not hang on where they
/// were when the song ended): the track that plays through its own
/// copy of the Organ's chain plays that chain's drawbars
/// (`Engine::set_track_drawbars`), not the shared bus's. Each track heard
/// alone is its part alone, and the song the two summed, with either track
/// armed, within the Organ export test's bound.
fn two_organ_song() -> Value {
    let mut song = two_piano_song(["note-organ", "note-organ"]);
    for (track, pad_x) in [(0, 0.05), (1, 1.0)] {
        song["sound"]["tracks"][track]["controls"] = json!({
            "instrument": "note-organ",
            "values": {"pad_x": pad_x, "pad_y": 1.0, "k1": 0.45, "k2": 0.4, "k3": 0.4}
        });
    }
    song
}
#[test]
fn two_organ_tracks_each_play_their_own_drawbars_with_track_0_armed() {
    each_track_plays_its_own_sound(&two_organ_song(), 0, "organ-0", (1.5, 3.5));
}
#[test]
fn two_organ_tracks_each_play_their_own_drawbars_with_track_1_armed() {
    each_track_plays_its_own_sound(&two_organ_song(), 1, "organ-1", (1.5, 3.5));
}

/// Track 0 (armed: the player is working on it) moves far across its pad
/// and knobs; track 1, heard alone, sounds as it did, live and exported.
#[test]
fn editing_one_tracks_knobs_leaves_the_other_track_as_it_was() {
    let dir = scratch("edit-other");
    let song = two_piano_song(["note-piano", "note-piano"]);
    let (played, exported, frames) = played_and_exported(&dir, &song, 0, |live| mute(live, 0));
    let mut controls = Vec::new();
    let (played_after, exported_after, _) = played_and_exported(&dir, &song, 0, |live| {
        mute(live, 0);
        let before = live.bounce.host.track_player_controls(1).unwrap();
        live.bounce
            .host
            .sound(SoundAction::Controls {
                target: SoundTarget::Track(0),
                values: vec![
                    ("pad_x".into(), 0.0),
                    ("pad_y".into(), 1.0),
                    ("k1".into(), 1.0),
                    ("k2".into(), 1.0),
                    ("k3".into(), 1.0),
                ],
            })
            .unwrap();
        live.run(0.5);
        assert_eq!(
            live.bounce.host.track_player_controls(1).unwrap(),
            before,
            "track 1's pad and knobs"
        );
        controls = live.bounce.host.track_player_controls(0).unwrap();
    });
    assert!(
        controls.iter().all(|c| c.value == 0.0 || c.value == 1.0),
        "track 0 moved: {controls:?}"
    );
    close(
        "track 1 after track 0's edit, session",
        &played,
        &played_after,
        frames,
    );
    close(
        "track 1 after track 0's edit, export",
        &exported,
        &exported_after,
        frames,
    );
    fs::remove_dir_all(dir).unwrap();
}

/// Two tracks at the same pad and knobs: two chains, each the part alone,
/// so the song is the two solos summed (not one chain driven twice as
/// hard, nor a part lost).
#[test]
fn two_tracks_at_the_same_controls_sound_as_their_two_solos_summed() {
    let dir = scratch("same-controls");
    let mut song = two_piano_song(["note-piano", "note-piano"]);
    song["sound"]["tracks"][0] = song["sound"]["tracks"][1].clone();
    let solos = solos(&dir, &song);
    let (played, exported, frames) = played_and_exported(&dir, &song, 1, same_time);
    summed(
        "same controls, session",
        [&solos.played[0], &solos.played[1]],
        &played,
        frames,
    );
    summed(
        "same controls, export",
        [&solos.exported[0], &solos.exported[1]],
        &exported,
        frames,
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A mix is its two solos summed: over their common length its band
/// balance is the summed solos' (0.5 dB over the song, 3 dB over the tail);
/// and whatever the mix plays past the summed solos' end is what the
/// ring-out's threshold leaves, not music: under [`super::SILENCE_DBFS`]
/// (rms, and in every octave band), at most the tail cap.
///
/// Since the ring-out threshold rose to -70 dBFS (exports end with the
/// music, 2026-11-13), a mix 6 dB over each solo near its end crosses it
/// later than either solo, by the ring's decay (0.5 s for an Organ through
/// a fast Leslie and the room): ring under the threshold, not a part lost.
///
/// Why not a bound on the tails' lengths (written when the threshold was
/// -90 dBFS): a render's tail ends once no sample has passed the threshold
/// for half a second, and near its end the tail was the rooms' late
/// residue at about -100 dBFS rms, decorrelated, which passed -90 only in
/// scattered peaks. The mix holds two tracks'
/// residue and a solo one, so its last stray peak falls later, by chance:
/// 0.57 s here after the decay refit (62a00008), where the mix is only
/// 1.3 dB over the longer solo at its end and falls 11 dB/s (a level and
/// decay bound allows 0.1 s plus margin). The half-second bound this
/// replaces broke on that, not on any difference in the music.
fn summed(label: &str, solos: [&[[f32; 2]]; 2], mix: &[[f32; 2]], song: usize) {
    summed_within(label, solos, mix, song, (0.5, 3.0));
}
/// [`summed`] within `bound` (dB over the song, dB over the tail).
fn summed_within(
    label: &str,
    solos: [&[[f32; 2]]; 2],
    mix: &[[f32; 2]],
    song: usize,
    bound: (f64, f64),
) {
    let both = sum(solos[0], solos[1]);
    let n = both.len().min(mix.len());
    let (body, tail) = compare_tails(label, &both[..n], &mix[..n], song, f64::INFINITY);
    assert!(
        body < bound.0,
        "{label}: the song's balance differs by {body:.2} dB"
    );
    assert!(
        tail < bound.1,
        "{label}: the tail's balance differs by {tail:.2} dB"
    );
    let energy = |f: &[[f32; 2]]| {
        f.iter()
            .map(|s| f64::from(s[0]).powi(2) + f64::from(s[1]).powi(2))
            .sum::<f64>()
    };
    let (longer, past) = if mix.len() >= both.len() {
        (mix, &mix[n..])
    } else {
        (&both[..], &both[n..])
    };
    let extra = (mix.len() as f64 - both.len() as f64) / f64::from(RATE);
    let rms = 10.0 * (energy(past) / (2 * past.len().max(1)) as f64 + 1e-30).log10();
    let loudest_band = super::live_tests::bands(past)
        .into_iter()
        .fold(-300.0f64, f64::max);
    println!(
        "{label}: the {} runs {:.2} s past the other; that stretch is {rms:.1} dBFS rms, its loudest octave band {loudest_band:.1} dB",
        if std::ptr::eq(longer.as_ptr(), mix.as_ptr()) { "mix" } else { "summed solos" },
        extra.abs()
    );
    assert!(
        past.is_empty() || rms < super::SILENCE_DBFS,
        "{label}: {:.2} s past the other at {rms:.1} dBFS: music, not residue",
        extra.abs()
    );
    assert!(
        past.is_empty() || loudest_band < super::SILENCE_DBFS,
        "{label}: an octave band at {loudest_band:.1} dB past the other"
    );
    assert!(
        extra.abs() <= super::TAIL_CAP_SECONDS,
        "{label}: tails differ by {extra:.2} s"
    );
}

/// The pad and knobs a session sets on each track, in its song.
fn set_both(live: &mut Live) -> [Vec<(String, f64)>; 2] {
    let values = [
        [
            ("pad_x", 0.9),
            ("pad_y", 0.1),
            ("k1", 0.8),
            ("k2", 0.0),
            ("k3", 0.2),
        ],
        [
            ("pad_x", 0.1),
            ("pad_y", 0.9),
            ("k1", 0.2),
            ("k2", 0.6),
            ("k3", 0.7),
        ],
    ]
    .map(|v| v.map(|(n, x)| (n.to_owned(), x)).to_vec());
    for (track, values) in values.iter().enumerate() {
        live.bounce
            .host
            .sound(SoundAction::Controls {
                target: SoundTarget::Track(track),
                values: values.clone(),
            })
            .unwrap();
        live.run(0.2);
    }
    live.run(0.5);
    values
}
/// Track `track`'s pad and knobs as (name, value) in `expected`'s order.
fn held(live: &mut Live, track: usize, expected: &[(String, f64)]) -> Vec<(String, f64)> {
    let controls = live.bounce.host.track_player_controls(track).unwrap();
    expected
        .iter()
        .map(|(name, _)| {
            let c = controls.iter().find(|c| c.name == *name).unwrap();
            (name.clone(), c.value)
        })
        .collect()
}
/// The song document's stored controls for `track` in `expected`'s order.
fn stored(
    document: &looper::Document,
    track: usize,
    expected: &[(String, f64)],
) -> Vec<(String, f64)> {
    let controls = document.sound.as_ref().unwrap().tracks[track]
        .controls
        .clone()
        .unwrap();
    assert_eq!(controls.instrument, "note-piano");
    expected
        .iter()
        .map(|(name, _)| (name.clone(), controls.values[name]))
        .collect()
}

/// Each track's controls, set in the session, ride in the song, save, and
/// reopen on their own tracks.
#[test]
fn each_tracks_controls_save_and_reopen_on_their_own_track() {
    let dir = scratch("round-trip");
    let mut song = two_piano_song(["note-piano", "note-piano"]);
    song["sound"] = json!(null);
    let mut live = live_session(&dir, &owner_preferences(), &song, 0);
    let set = set_both(&mut live);
    let view = live.bounce.host.snapshot().looper.unwrap();
    let document = view.document.as_ref().clone().unwrap();
    for track in 0..2 {
        assert_eq!(
            held(&mut live, track, &set[track]),
            set[track],
            "track {track}"
        );
        assert_eq!(
            stored(&document, track, &set[track]),
            set[track],
            "track {track} in the song"
        );
    }
    // Saved as the app saves it, and opened again.
    let mut saved = serde_json::to_value(&document).unwrap();
    saved["bpm"] = json!(114.0);
    drop(live);
    let mut reopened = live_session(&dir, &owner_preferences(), &saved, 1);
    for track in 0..2 {
        assert_eq!(
            held(&mut reopened, track, &set[track]),
            set[track],
            "track {track} reopened"
        );
    }
    drop(reopened);
    fs::remove_dir_all(dir).unwrap();
}

/// A song of drums alone (no note parts yet): pad and knob moves on every
/// track hold, ride in the song and mark it changed (so it saves), rather
/// than snapping back to what the song held.
#[test]
fn a_drums_only_songs_track_controls_hold_and_save() {
    let dir = scratch("drums-only");
    let song = json!({
        "version": 4, "length": 4.0, "bpm": 114.0,
        "instruments": ["note-piano", "note-piano"],
        "layers": [],
        "drums": serde_json::to_value(note_core::drum_machine::DrumMachine::default()).unwrap(),
    });
    let mut live = live_session(&dir, &owner_preferences(), &song, 0);
    let view = live.bounce.host.snapshot().looper.unwrap();
    assert!(view.document.as_ref().as_ref().unwrap().layers.is_empty());
    let set = set_both(&mut live);
    live.run(0.5);
    let view = live.bounce.host.snapshot().looper.unwrap();
    let document = view.document.as_ref().clone().unwrap();
    for track in 0..2 {
        assert_eq!(
            held(&mut live, track, &set[track]),
            set[track],
            "track {track} holds"
        );
        assert_eq!(
            stored(&document, track, &set[track]),
            set[track],
            "track {track} in the song"
        );
    }
    drop(live);
    fs::remove_dir_all(dir).unwrap();
}

/// Not a test: the two-piano song (track 0 the high part at a bright,
/// open pad; track 1 the low part, muffled, in a big room) and each part
/// alone, rendered through the export path into `NOTE_CHAINS_OUT` as
/// `<NOTE_CHAINS_TAG>-<name>.wav`, with the session's armed track
/// `NOTE_CHAINS_ARMED` (default 1). Prints each render's loudness, true
/// peak, octave bands, tail, how long the bounce took to render, and the
/// song against its two solos summed.
#[test]
#[ignore]
fn render_track_chains() {
    use super::tests::{lufs, true_peak};
    let out = PathBuf::from(std::env::var("NOTE_CHAINS_OUT").unwrap());
    let tag = std::env::var("NOTE_CHAINS_TAG").unwrap();
    let armed: usize = std::env::var("NOTE_CHAINS_ARMED").map_or(1, |a| a.parse().unwrap());
    let dir = scratch("render-chains");
    let song = two_piano_song(["note-piano", "note-piano"]);
    let mut renders = Vec::new();
    for (name, song) in [
        ("song", song.clone()),
        ("solo-track0-high-bright", solo(&song, 0)),
        ("solo-track1-low-muffled", solo(&song, 1)),
    ] {
        // Each solo with the session on its own track (its own chain
        // before and after); the song with `armed`.
        let armed = match name {
            "song" => armed,
            n if n.contains("track0") => 0,
            _ => 1,
        };
        let live = live_session(&dir, &owner_preferences(), &song, armed);
        let cost = live.instruments.read(|set| {
            set.custom("note-piano")
                .and_then(|c| c.compiled().chain().map(|chain| chain.cost()))
        });
        println!(
            "MEASURE {tag} the stock Piano's bus chain costs {cost:?} units (budget {} per bus)",
            note_instrument::chain::bus_cost::MAX_BUS
        );
        let view = live.bounce.host.snapshot().looper.unwrap();
        let exported = Song::from_session(
            &view,
            live.bounce.host.music_settings(),
            live.bounce.host.selected_choice(),
        )
        .unwrap();
        let export = Bounce::prepare(exported, &export_setup(&live, &dir)).unwrap();
        drop(live);
        let started = Instant::now();
        let (frames, rendered) = render_all(export);
        let took = started.elapsed().as_secs_f64();
        let song_frames = rendered.song_frames as usize;
        let path = out.join(format!("{tag}-{name}.wav"));
        let mut w = WavFile::new(
            BufWriter::new(File::create(&path).unwrap()),
            Format::Float32,
            RATE,
        )
        .unwrap();
        w.write(&frames).unwrap();
        w.finish().unwrap();
        let tail = (frames.len() - song_frames) as f64 / f64::from(RATE);
        println!(
            "MEASURE {tag} {name} armed={armed}: {:.2} LUFS, true peak {:.2} dBTP, tail {tail:.2} s, \
             render {took:.3} s for {:.2} s of audio, bands song {:?} tail {:?} -> {}",
            lufs(&frames[..song_frames]),
            20.0 * true_peak(&frames).log10(),
            frames.len() as f64 / f64::from(RATE),
            super::live_tests::bands(&frames[..song_frames])
                .iter()
                .map(|b| (b * 10.0).round() / 10.0)
                .collect::<Vec<_>>(),
            super::live_tests::bands(&frames[song_frames..])
                .iter()
                .map(|b| (b * 10.0).round() / 10.0)
                .collect::<Vec<_>>(),
            path.display()
        );
        renders.push((frames, song_frames));
    }
    let both = sum(&renders[1].0, &renders[2].0);
    let worst = std::panic::catch_unwind(|| {
        compare(
            &format!("MEASURE {tag} sum check"),
            &both,
            &renders[0].0,
            renders[0].1,
        )
    });
    println!("MEASURE {tag} sum check (song vs solos summed, worst band dB song/tail): {worst:?}");
    fs::remove_dir_all(dir).unwrap();
}
/// A song's saved mutes survive reopening it (the session's load path),
/// on the armed track too. Arming a muted track unmutes it on purpose
/// (`Looper::arm`: the player hears the track they work on), which is what
/// dropped the mutes in this file's session harness, not the load.
#[test]
fn a_songs_saved_mutes_survive_reopening_it() {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let tracks = renderer.take_tracks().unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    host.attach_audio_tracks(tracks).unwrap();
    let mut song = two_piano_song(["glass", "glass"]);
    song["muted"] = json!([true, true]);
    let document: looper::Document = loop_format::sanitize_audio(&song, 2).unwrap().into();
    let view = host.snapshot().looper.unwrap();
    assert_eq!(view.state.armed, 0);
    let guard = LoopLoadGuard {
        revision: view.revision,
        settings_revision: host.settings_revision(),
    };
    host.replace_loop_document(document, 114.0, guard).unwrap();
    for _ in 0..5 {
        renderer.service();
        host.pump(0.0).unwrap();
    }
    let muted = |host: &mut Host| {
        let view = host.snapshot().looper.unwrap();
        // The song's two tracks (the engine's later ones are empty).
        let state: Vec<bool> = view.state.tracks.iter().take(2).map(|t| t.muted).collect();
        (
            state,
            view.document.as_ref().as_ref().unwrap().muted[..2].to_vec(),
        )
    };
    assert_eq!(muted(&mut host), (vec![true, true], vec![true, true]));
    host.loop_command(Command::Arm(1.0)).unwrap();
    assert_eq!(muted(&mut host), (vec![true, false], vec![true, false]));
}
