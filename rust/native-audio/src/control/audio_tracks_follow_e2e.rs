//! Audio parts at the song's tempo, through the real host, looper, renderer
//! and import worker: a take of clicks on its beats is put in a song, the
//! tempo changes, and what plays must be on the song's beats.
use super::*;
use crate::audio_follow::{self, Sound};
use crate::control::loop_host::LoopLoadGuard;
use std::sync::atomic::AtomicBool;

/// The tempo of the takes below.
const TAKE: f64 = 120.0;
/// A stretched hit starts within this of its beat (seconds).
const TIGHT: f64 = 0.005;

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("note-follow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
/// Take `id`: `beats` hits, each on a beat at 120.
fn take(dir: &std::path::Path, id: &str, beats: usize, tempo: Option<f64>) -> Vec<u8> {
    let beat = (60.0 / TAKE * f64::from(OUT_RATE)) as usize;
    let mut samples = vec![0.0f32; beat * beats];
    let mut noise = 7u32;
    for (i, x) in samples.iter_mut().enumerate() {
        noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let white = (noise >> 16) as f32 / 32768.0 - 1.0;
        *x = 0.8 * white * (-((i % beat) as f32) / 700.0).exp();
    }
    written(dir, id, &samples, tempo)
}
fn written(dir: &std::path::Path, id: &str, samples: &[f32], tempo: Option<f64>) -> Vec<u8> {
    let path = take_path(dir, id);
    let mut wav = audio_input::WavWriter::create(&path, OUT_RATE, 1).unwrap();
    wav.write_frames(samples).unwrap();
    wav.finish().unwrap();
    let mut notes = json!({"version": 1, "drift": 1.0, "truncated": false, "error": null});
    if let Some(tempo) = tempo {
        notes["tempo"] = json!(tempo);
    }
    std::fs::write(sidecar_path(dir, id), notes.to_string()).unwrap();
    std::fs::read(path).unwrap()
}
/// A song of audio parts: `(track, take, at, span)`.
fn song(parts: &[(usize, &str, f64, [f64; 2])]) -> looper::Document {
    let layers: Vec<Value> = parts
        .iter()
        .map(|(track, id, at, span)| {
            json!({"track": track, "notes": [], "span": span, "audio": {"id": id, "at": at}})
        })
        .collect();
    let stored = json!({
        "version": 3, "length": 32, "layers": layers, "kinds": ["midi", "audio", "audio"],
    });
    note_core::loop_format::sanitize_audio(&stored, 3).unwrap().into()
}
/// Open `song` as the app opens one, at its own tempo.
fn open(rig: &mut Rig, song: looper::Document, tempo: f64) {
    let guard = LoopLoadGuard {
        revision: rig.host.snapshot().looper.unwrap().revision,
        settings_revision: rig.host.settings_revision(),
    };
    rig.host.replace_loop_document(song, tempo, guard).unwrap();
    rig.step(0.02);
    rig.until(follows);
}
fn one_part(name: &str) -> (Rig, std::path::PathBuf, Vec<u8>) {
    let dir = folder(name);
    let bytes = take(&dir, "take-1", 16, Some(TAKE));
    let mut rig = Rig::new(&dir);
    open(&mut rig, song(&[(1, "take-1", 0.0, [0.0, 16.0])]), TAKE);
    (rig, dir, bytes)
}
/// The player sets the tempo, and everything catches up.
fn retempo(rig: &mut Rig, tempo: f64) {
    rig.host.change_loop_tempo(tempo).unwrap();
    rig.step(0.02);
    rig.until(follows);
}
/// Play from song beat `from` for `beats`, and return where each hit was
/// heard, in beats of the song.
fn hits(rig: &mut Rig, from: f64, beats: f64) -> Vec<f64> {
    let tempo = rig.host.looping.as_ref().unwrap().tempo;
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.step(0.3);
    rig.host.loop_command(Command::Locate(from)).unwrap();
    rig.host.loop_command(Command::Play).unwrap();
    rig.step((beats * 60.0 / tempo) + 0.05);
    let (now, beat) = position(rig);
    let zero = now - (beat - from) * 60.0 / tempo;
    let found = heard_hits(rig, zero, zero + beats * 60.0 / tempo);
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.step(0.05);
    found.iter().map(|t| from + (t - zero) * tempo / 60.0).collect()
}
/// The time now, and the song beat that plays then.
fn position(rig: &Rig) -> (f64, f64) {
    let (now, looping) = (rig.host.now(), rig.host.looping.as_ref().unwrap());
    (now, looping.core().playing_beat_at(now, looping.tempo).expect("it plays"))
}
/// When each hit between two music times was heard, in music time.
fn heard_hits(rig: &Rig, from: f64, to: f64) -> Vec<f64> {
    let rate = f64::from(OUT_RATE);
    let captured = rig.host.capture.full_samples();
    let base = rig.host.capture.observed_frames() - captured.len() as u64;
    let latency = heard_latency(rig);
    let at = |t: f64| (((t + latency) * rate) as u64 - base) as usize;
    let first = at(from - 0.01);
    onsets(captured[first..at(to)].iter().map(|s| s[0]), 0.12)
        .into_iter()
        .map(|i| (i + first) as f64 / rate + base as f64 / rate - latency)
        .collect()
}
/// `found` without what a cut leaves of the hit after it: a stretched hit
/// may start a moment before its beat, so before a part that ends there does.
fn before_cuts(found: &[f64], cuts: &[f64], tempo: f64) -> Vec<f64> {
    let left = |b: f64| cuts.iter().any(|c| (0.0..TIGHT).contains(&((c - b) * 60.0 / tempo)));
    found.iter().copied().filter(|b| !left(*b)).collect()
}
fn on_the_beats(found: &[f64], beats: std::ops::Range<usize>, tempo: f64, what: &str) -> f64 {
    let found = before_cuts(found, &[beats.end as f64], tempo);
    let expected: Vec<f64> = beats.map(|b| b as f64).collect();
    assert_eq!(found.len(), expected.len(), "{what}: {found:?}");
    let off = |(a, b): (&f64, &f64)| (a - b).abs() * 60.0 / tempo;
    let worst = found.iter().zip(&expected).map(off).fold(0.0, f64::max);
    assert!(worst <= TIGHT, "{what}: {:.2} ms off, {found:?}", worst * 1000.0);
    worst
}
fn layers(rig: &Rig) -> Vec<note_core::loop_format::Layer> {
    document(&rig.host).unwrap().layers.clone()
}
/// The files the audio in memory comes from.
fn in_memory(rig: &Rig) -> usize {
    rig.host.audio.as_ref().unwrap().clips.slots_in_use()
}

#[test]
fn a_part_follows_the_tempo_up_down_and_back_to_its_own_file() {
    let (mut rig, dir, original) = one_part("updown");
    let bounced = |rig: &Rig| bounce(rig, &dir);
    let before = bounced(&rig);
    let song = layers(&rig);
    for tempo in [150.0, 95.0, 120.0, 159.0] {
        retempo(&mut rig, tempo);
        assert_eq!(input(&rig.host).notice, None);
        assert_eq!(layers(&rig), song, "the song says the same at every tempo");
        let worst = on_the_beats(&hits(&mut rig, 0.0, 9.0), 0..9, tempo, "from the start");
        println!("{tempo}: hits within {:.2} ms", worst * 1000.0);
        // From the middle of the take.
        on_the_beats(&hits(&mut rig, 11.5, 4.0), 12..16, tempo, "from the middle");
    }
    retempo(&mut rig, TAKE);
    rig.step(0.3);
    assert_eq!(in_memory(&rig), 1, "only the take is in memory");
    assert!(rig.host.audio.as_ref().unwrap().handle_of(&Sound::own("take-1")).is_some());
    assert_eq!(std::fs::read(take_path(&dir, "take-1")).unwrap(), original);
    assert!(bounced(&rig) == before, "bit for bit what it was");
    finish(rig, dir);
}
fn bounce(rig: &Rig, takes: &std::path::Path) -> Vec<[f32; 2]> {
    use crate::bounce::{Bounce, Setup, Song};
    let song = Song {
        document: document(&rig.host).unwrap(),
        tempo: rig.host.looping.as_ref().unwrap().tempo,
        settings: rig.host.music_settings(),
        range: None,
        fallback: crate::control::Choice::Builtin(crate::control::Instrument::Glass),
    };
    let setup = Setup {
        rate: OUT_RATE,
        instruments: crate::control::Instruments::new(),
        library: None,
        takes: Some(takes.to_path_buf()),
        clip_budget: None,
    };
    let mut out = Vec::new();
    let mut write = |frames: &[[f32; 2]]| {
        out.extend_from_slice(frames);
        Ok(())
    };
    Bounce::prepare(song, &setup).unwrap().render(&mut write, &mut |_| {}).unwrap();
    out
}

#[test]
fn past_its_reach_a_part_keeps_its_speed_and_follows_again_once_back() {
    let (mut rig, dir, _) = one_part("far");
    retempo(&mut rig, 170.0);
    let notice = input(&rig.host).notice.expect("it says so");
    assert!(notice.contains("keeps its own tempo"), "{notice}");
    assert!(versions_in(&dir).is_empty());
    // A hit each half second, from where the part starts.
    let found = hits(&mut rig, 0.0, 16.0);
    for (n, beat) in found.iter().enumerate() {
        let own = n as f64 * 0.5 * 170.0 / 60.0;
        assert!(near(*beat, own) || (beat - own).abs() * 60.0 / 170.0 < TIGHT, "{found:?}");
    }
    assert_eq!(found.len(), 12, "as many as fit in the part's beats");
    retempo(&mut rig, 100.0);
    assert_eq!(input(&rig.host).notice, None, "back in reach");
    on_the_beats(&hits(&mut rig, 0.0, 16.0), 0..16, 100.0, "back in reach");
    finish(rig, dir);
}

#[test]
fn a_dragged_tempo_makes_one_version_when_it_settles() {
    let (mut rig, dir, _) = one_part("drag");
    let made = |rig: &Rig| rig.host.audio.as_ref().unwrap().imports.started();
    let before = made(&rig);
    rig.host.loop_command(Command::Play).unwrap();
    for tenth in 0..40 {
        rig.host.change_loop_tempo(120.0 + f64::from(tenth) / 2.0).unwrap();
        rig.step(0.05);
    }
    assert_eq!(made(&rig), before, "nothing is made while it moves");
    assert_eq!(rig.event("audio-clip").len(), 40, "the clip goes on at each");
    rig.until(follows);
    assert_eq!(made(&rig), before + 1);
    assert_eq!(versions_in(&dir).len(), 1);
    // A pointer sends more than the clips need to hear of.
    let clips = rig.event("audio-clip").len();
    for step in 0..100 {
        rig.host.change_loop_tempo(120.0 + f64::from(step % 7)).unwrap();
        rig.step(0.003);
        let voices = rig.host.audio.as_ref().unwrap().voices.len();
        assert!(voices <= 3, "{voices} voices for one clip");
    }
    let told = rig.event("audio-clip").len() - clips;
    assert!(told <= 15, "a hundred moves in half a second: {told}");
    rig.host.change_loop_tempo(139.5).unwrap();
    rig.until(follows);
    // Moved again before that is done, only the last tempo is made.
    rig.host.audio.as_mut().unwrap().imports.hold_versions(true);
    for tempo in [110.0, 105.0] {
        rig.host.change_loop_tempo(tempo).unwrap();
        rig.step(0.4);
    }
    rig.host.audio.as_mut().unwrap().imports.hold_versions(false);
    rig.until(follows);
    assert_eq!(versions_in(&dir).len(), 2, "{:?}", versions_in(&dir));
    finish(rig, dir);
}

#[test]
fn a_tempo_change_while_playing_never_leaves_a_gap() {
    // A steady noise, so any gap or doubled sound shows in its level.
    let dir = folder("playing");
    let mut noise = 9u32;
    let steady: Vec<f32> = (0..OUT_RATE as usize * 16)
        .map(|_| {
            noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12345);
            ((noise >> 16) as f32 / 32768.0 - 1.0) * 0.3
        })
        .collect();
    written(&dir, "take-1", &steady, Some(TAKE));
    let mut rig = Rig::new(&dir);
    open(&mut rig, song(&[(1, "take-1", 0.0, [0.0, 32.0])]), TAKE);
    let held = Arc::new(AtomicBool::new(true));
    rig.host.audio.as_mut().unwrap().imports.held = Some(held.clone());
    rig.host.loop_command(Command::Play).unwrap();
    rig.step(1.0);
    let from = rig.host.capture.full_samples().len();
    rig.host.change_loop_tempo(140.0).unwrap();
    rig.step(0.6);
    // It plays what it had, and the lane says what it waits for.
    let shown = input(&rig.host).imports;
    assert_eq!(shown.len(), 1);
    assert!(shown[0].matching && shown[0].track == 1 && shown[0].at == 0.0, "{shown:?}");
    assert!(!input(&rig.host).takes[0].loaded);
    held.store(false, Ordering::Release);
    rig.until(follows);
    rig.step(0.3);
    let captured = &rig.host.capture.full_samples()[from..];
    let level = |window: &[[f32; 2]]| {
        (window.iter().map(|s| s[0] * s[0]).sum::<f32>() / window.len() as f32).sqrt()
    };
    let whole = level(captured);
    let windows: Vec<f32> = captured.chunks_exact(240).map(|w| level(w) / whole).collect();
    let low = windows.iter().copied().fold(f32::MAX, f32::min);
    let high = windows.iter().copied().fold(0.0, f32::max);
    println!("5 ms levels while changing over: {low:.2} to {high:.2} of the mean");
    assert!(low > 0.5 && high < 1.6, "{low} to {high}");
    assert_eq!(rig.host.port.shared.late_starts.load(Ordering::Acquire), 0);
    finish(rig, dir);
}

#[test]
fn versions_take_turns_when_memory_is_short() {
    let dir = folder("memory");
    let ids = ["take-1", "take-2", "take-3"];
    for id in ids {
        take(&dir, id, 32, Some(TAKE));
    }
    let mut rig = Rig::new(&dir);
    let parts = [
        (1, ids[0], 0.0, [0.0, 16.0]),
        (1, ids[1], 16.0, [16.0, 32.0]),
        (2, ids[2], 0.0, [0.0, 32.0]),
    ];
    open(&mut rig, song(&parts), TAKE);
    // Room for the three and one more, not for six. (At 100 each is a fifth
    // longer.)
    let one = OUT_RATE as usize * 16 * 4;
    rig.host.set_audio_clip_budget(one * 5).unwrap();
    rig.host.loop_command(Command::Play).unwrap();
    rig.step(0.5);
    retempo(&mut rig, 100.0);
    rig.step(1.0);
    assert_eq!(in_memory(&rig), 3, "each made room for the next");
    assert_eq!(input(&rig.host).notice, None);
    // Not even one more: the parts go on as they are, and it says so.
    rig.host.set_audio_clip_budget(one * 4).unwrap();
    rig.host.change_loop_tempo(95.0).unwrap();
    rig.until(|h| input(h).notice.as_deref() == Some(NO_ROOM));
    rig.step(1.0);
    assert_eq!(in_memory(&rig), 3, "what plays stays");
    finish(rig, dir);
}

#[test]
fn after_a_change_while_playing_the_hits_are_on_the_click() {
    let dir = folder("midway");
    take(&dir, "take-1", 32, Some(TAKE));
    let mut rig = Rig::new(&dir);
    open(&mut rig, song(&[(1, "take-1", 0.0, [0.0, 32.0])]), TAKE);
    rig.host.loop_command(Command::Play).unwrap();
    rig.step(1.3);
    rig.host.change_loop_tempo(100.0).unwrap();
    rig.step(0.32);
    while !follows(&rig.host) {
        // The song waits here for the version, whatever else this Mac does.
        std::thread::sleep(std::time::Duration::from_millis(20));
        rig.step(0.005);
    }
    rig.step(0.1);
    let (when, beat) = position(&rig);
    rig.step(3.0);
    let from = (beat + 1.0).ceil();
    let time = |b: f64| when + (b - beat) * 0.6;
    let found: Vec<f64> = heard_hits(&rig, time(from) - 0.2, time(from) + 1.7)
        .iter()
        .map(|t| beat + (t - when) / 0.6)
        .collect();
    let first = from as usize;
    on_the_beats(&found, first..first + 3, 100.0, "after the change");
    finish(rig, dir);
}

#[test]
fn a_recording_holds_versions_until_it_ends_and_one_the_tempo_moved_under_keeps_its_speed() {
    let (mut rig, dir, _) = one_part("record");
    rig.host.set_track_kind(2, TrackKind::Audio).unwrap();
    rig.host.loop_command(Command::Arm(2.0)).unwrap();
    rig.lease = Some(rig.host.arm_audio_external(OUT_RATE, 1).unwrap());
    feed(&mut rig);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.5);
    rig.host.change_loop_tempo(130.0).unwrap();
    for _ in 0..50 {
        rig.step(0.02);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(input(&rig.host).recording.is_some(), "the take carries on");
    assert!(versions_in(&dir).is_empty(), "nothing is made meanwhile");
    assert!(input(&rig.host).imports.is_empty());
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.05);
    rig.until(|h| follows(h) && input(h).takes.len() == 2);
    assert_eq!(versions_in(&dir).len(), 1, "then it is");
    let takes = input(&rig.host).takes;
    let new = takes.iter().find(|t| t.id != "take-1").unwrap();
    assert_eq!(new.source.tempo, None, "its seconds are not the same beats throughout");
    // One recorded at a steady tempo has it, and follows.
    rig.host.loop_command(Command::Stop(String::new())).unwrap();
    rig.host.loop_command(Command::Undo).unwrap();
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(1.0);
    rig.host.loop_command(Command::Record).unwrap();
    rig.step(0.05);
    rig.until(|h| follows(h) && input(h).takes.len() == 2);
    let takes = input(&rig.host).takes;
    let new = takes.iter().find(|t| t.id != "take-1").unwrap();
    assert_eq!(new.source.tempo, Some(130.0));
    finish(rig, dir);
}

#[test]
fn split_trimmed_looped_and_duplicated_parts_share_one_version_and_keep_their_beats() {
    let dir = folder("edits");
    take(&dir, "take-1", 16, Some(TAKE));
    let mut rig = Rig::new(&dir);
    open(&mut rig, song(&[(1, "take-1", 0.0, [0.0, 16.0])]), TAKE);
    for command in [
        // Beats 0 to 8 and 8 to 16; the second loses its first beat.
        Command::RegionSplit(0.0, 8.0),
        Command::RegionTrim { index: 1.0, start: 9.0, end: 12.0 },
        // A copy on another track; three repeats of a trimmed beat.
        Command::RegionDuplicate { index: 1.0, to: Some(16.0), track: Some(2.0) },
    ] {
        rig.host.loop_command(command).unwrap();
    }
    rig.step(0.1);
    let before = layers(&rig);
    assert_eq!(before.len(), 3, "{before:?}");
    let made = rig.host.audio.as_ref().unwrap().imports.started();
    for tempo in [140.0, 100.0] {
        retempo(&mut rig, tempo);
        assert_eq!(layers(&rig), before);
        let found = before_cuts(&hits(&mut rig, 0.0, 19.5), &[8.0, 12.0, 19.0], tempo);
        let expected = [0, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 16, 17, 18];
        assert_eq!(found.len(), expected.len(), "{found:?}");
        for (a, b) in found.iter().zip(expected) {
            assert!((a - f64::from(b)).abs() * 60.0 / tempo < TIGHT, "{found:?}");
        }
        // Trimmed back out, the rest of the take is where it was.
        rig.host
            .loop_command(Command::RegionTrim { index: 1.0, start: 8.0, end: 16.0 })
            .unwrap();
        on_the_beats(&hits(&mut rig, 8.0, 7.9), 8..16, tempo, "trimmed out");
        rig.host.loop_command(Command::Undo).unwrap();
        assert_eq!(layers(&rig), before);
    }
    let started = rig.host.audio.as_ref().unwrap().imports.started();
    assert_eq!(started, made + 2, "one version a tempo");
    // Looped: a trimmed beat and a half, four times.
    rig.host
        .loop_command(Command::RegionTrim { index: 0.0, start: 0.0, end: 2.0 })
        .unwrap();
    rig.host.loop_command(Command::RegionLoop(0.0, 4.0)).unwrap();
    retempo(&mut rig, 132.0);
    on_the_beats(&hits(&mut rig, 0.0, 7.9), 0..8, 132.0, "looped");
    finish(rig, dir);
}

#[test]
fn two_songs_share_a_take_each_at_its_own_tempo() {
    let (mut rig, dir, original) = one_part("shared");
    retempo(&mut rig, 140.0);
    let started = |rig: &Rig| rig.host.audio.as_ref().unwrap().imports.started();
    // Another song, at the take's tempo, from its fifth beat.
    let second = song(&[(1, "take-1", -4.0, [0.0, 8.0])]);
    open(&mut rig, second, TAKE);
    assert!(rig.host.audio.as_ref().unwrap().handle_of(&Sound::own("take-1")).is_some());
    on_the_beats(&hits(&mut rig, 0.0, 7.9), 0..8, TAKE, "the second song");
    // The first again: what was made for it is still there.
    let made = started(&rig);
    open(&mut rig, song(&[(1, "take-1", 0.0, [0.0, 16.0])]), 140.0);
    assert_eq!(started(&rig), made, "nothing is made twice");
    on_the_beats(&hits(&mut rig, 0.0, 16.0), 0..16, 140.0, "the first song");
    assert_eq!(std::fs::read(take_path(&dir, "take-1")).unwrap(), original);
    finish(rig, dir);
}

#[test]
fn undo_and_redo_across_a_tempo_change_keep_every_beat() {
    let (mut rig, dir, _) = one_part("undo");
    let whole = layers(&rig);
    rig.host
        .loop_command(Command::RegionTrim { index: 0.0, start: 4.0, end: 12.0 })
        .unwrap();
    let trimmed = layers(&rig);
    retempo(&mut rig, 140.0);
    // Not set by hand, so no step: undo takes back the trim.
    rig.host.loop_command(Command::Undo).unwrap();
    assert_eq!(layers(&rig), whole);
    on_the_beats(&hits(&mut rig, 0.0, 16.0), 0..16, 140.0, "undone");
    rig.host.loop_command(Command::Redo).unwrap();
    assert_eq!(layers(&rig), trimmed);
    on_the_beats(&hits(&mut rig, 0.0, 16.0), 4..12, 140.0, "redone");
    // Undo while the version is still being made.
    rig.host.audio.as_mut().unwrap().imports.hold_versions(true);
    rig.host.change_loop_tempo(110.0).unwrap();
    rig.step(0.5);
    rig.host.loop_command(Command::Undo).unwrap();
    rig.step(0.05);
    rig.host.audio.as_mut().unwrap().imports.hold_versions(false);
    rig.until(follows);
    on_the_beats(&hits(&mut rig, 0.0, 16.0), 0..16, 110.0, "undone meanwhile");
    finish(rig, dir);
}

#[test]
fn a_saved_song_opens_at_its_tempo_with_its_versions_or_without() {
    let (mut rig, dir, _) = one_part("reopen");
    retempo(&mut rig, 105.0);
    let stored = serde_json::to_value(document(&rig.host).unwrap()).unwrap();
    let version = stored["version"].as_u64().unwrap();
    assert!(version < 9, "a part that follows says nothing new: {version}");
    let live = bounce(&rig, &dir);
    rig.host.stop("test-close").unwrap();
    drop(rig);
    for made_again in [false, true] {
        if made_again {
            std::fs::remove_dir_all(audio_follow::folder(&dir)).unwrap();
        }
        let clean = note_core::loop_format::sanitize_audio(&stored, 3).unwrap();
        let mut rig = Rig::new(&dir);
        open(&mut rig, clean.into(), 105.0);
        let started = rig.host.audio.as_ref().unwrap().imports.started();
        assert_eq!(started, u64::from(made_again));
        assert_eq!(versions_in(&dir).len(), 1);
        on_the_beats(&hits(&mut rig, 0.0, 16.0), 0..16, 105.0, "opened");
        assert!(bounce(&rig, &dir) == live, "the same sound");
        rig.host.stop("test-close").unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bounce_makes_what_it_needs_and_its_hits_are_where_live_ones_are() {
    let (mut rig, dir, _) = one_part("export");
    let held = Arc::new(AtomicBool::new(true));
    rig.host.audio.as_mut().unwrap().imports.held = Some(held.clone());
    rig.host.change_loop_tempo(150.0).unwrap();
    rig.step(0.5);
    assert!(versions_in(&dir).is_empty(), "live is still catching up");
    let bounced = bounce(&rig, &dir);
    assert_eq!(versions_in(&dir).len(), 1, "made for the bounce, and for the song");
    held.store(false, Ordering::Release);
    rig.until(follows);
    let live = hits(&mut rig, 0.0, 16.0);
    let beat = 0.4 * f64::from(OUT_RATE);
    let found: Vec<f64> = onsets(bounced.iter().map(|s| s[0]), 0.12)
        .into_iter()
        .map(|i| i as f64 / beat)
        .collect();
    on_the_beats(&found, 0..16, 150.0, "bounced");
    for (a, b) in live.iter().zip(&found) {
        assert!((a - b).abs() * 0.4 < 0.001, "live {live:?}, bounced {found:?}");
    }
    finish(rig, dir);
}

#[test]
fn a_take_from_before_this_keeps_its_own_speed_and_offers_nothing() {
    let dir = folder("old");
    take(&dir, "take-1", 8, None);
    let mut rig = Rig::new(&dir);
    open(&mut rig, song(&[(1, "take-1", 0.0, [0.0, 8.0])]), TAKE);
    retempo(&mut rig, 90.0);
    let notice = input(&rig.host).notice.expect("it says so");
    assert!(notice.contains("keeps its own tempo"), "{notice}");
    assert!(versions_in(&dir).is_empty());
    let found = hits(&mut rig, 0.0, 7.0);
    let own: Vec<f64> = (0..found.len()).map(|n| n as f64 * 0.75).collect();
    assert!(found.iter().zip(&own).all(|(a, b)| (a - b).abs() < 0.01), "{found:?}");
    let before = layers(&rig);
    rig.host.follow_audio_tempo(0, true).unwrap();
    assert_eq!(layers(&rig), before, "there is no tempo to follow by");
    finish(rig, dir);
}

#[test]
fn a_part_told_to_keep_its_speed_does_and_says_nothing_until_told_otherwise() {
    let (mut rig, dir, _) = one_part("told");
    rig.host.follow_audio_tempo(0, false).unwrap();
    assert_eq!(layers(&rig)[0].audio.as_ref().unwrap().tempo, Some(0.0));
    assert_eq!(layers(&rig)[0].span, Some([0.0, 16.0]), "at its own tempo nothing moves");
    retempo(&mut rig, 150.0);
    assert_eq!(input(&rig.host).notice, None, "it was told to");
    assert!(versions_in(&dir).is_empty());
    // A hit each half second.
    let found = hits(&mut rig, 0.0, 8.0);
    assert!(found.iter().enumerate().all(|(n, b)| (b - n as f64 * 1.25).abs() < 0.02), "{found:?}");
    // On again: one step, the whole take over its own beats.
    rig.host.follow_audio_tempo(0, true).unwrap();
    rig.step(0.02);
    rig.until(follows);
    let layer = &layers(&rig)[0];
    assert_eq!(layer.audio.as_ref().unwrap().tempo, None);
    on_the_beats(&hits(&mut rig, 0.0, 12.0), 0..12, 150.0, "told to follow");
    rig.host.loop_command(Command::Undo).unwrap();
    assert_eq!(layers(&rig)[0].audio.as_ref().unwrap().tempo, Some(0.0));
    rig.host.loop_command(Command::Undo).unwrap();
    assert_eq!(layers(&rig)[0].audio.as_ref().unwrap().tempo, None);
    // Too far to be told: it stays as it is, and says why.
    rig.host.follow_audio_tempo(0, false).unwrap();
    retempo(&mut rig, 165.0);
    rig.host.follow_audio_tempo(0, true).unwrap();
    assert_eq!(layers(&rig)[0].audio.as_ref().unwrap().tempo, Some(0.0));
    assert!(input(&rig.host).notice.unwrap().contains("too far"));
    finish(rig, dir);
}

/// The numbers the documentation gives, on this Mac:
/// `cargo test --release --lib measure_following -- --ignored --nocapture`.
/// NOTE's own drums, bounced, are the take; the same drums bounced at the
/// new tempo say where each hit belongs.
#[test]
#[ignore]
fn measure_following() {
    use crate::bounce::{Bounce, Setup, Song};
    use note_core::drum_machine::{DrumEdit, DrumMachine};
    let dir = folder("measure");
    let mut rig = Rig::new(&dir);
    written(&dir, "take-0", &vec![0.0; OUT_RATE as usize * 22], None);
    let kit = |voice: u8, steps: Vec<u8>| {
        let mut drums = DrumMachine::default();
        drums
            .apply(&DrumEdit::Paint { pattern: 0, voice, steps, on: true, velocity: None })
            .unwrap();
        // The drums repeat for as long as the song has something in it.
        let mut document = song(&[(1, "take-0", 0.0, [0.0, 32.0])]);
        document.drums = Some(Box::new(drums));
        document
    };
    let bounced = |rig: &Rig, document: looper::Document, tempo: f64| {
        let song = Song {
            document,
            tempo,
            settings: rig.host.music_settings(),
            range: None,
            fallback: crate::control::Choice::Builtin(crate::control::Instrument::Glass),
        };
        let setup = Setup {
            rate: OUT_RATE,
            instruments: crate::control::Instruments::new(),
            library: None,
            takes: Some(dir.clone()),
            clip_budget: None,
        };
        let mut out = Vec::new();
        let mut write = |frames: &[[f32; 2]]| {
            out.extend(frames.iter().map(|f| f[0]));
            Ok(())
        };
        Bounce::prepare(song, &setup).unwrap().render(&mut write, &mut |_| {}).unwrap();
        out
    };
    // A hit's start: where it first passes a part of its own peak. Half is
    // how the stretcher's own tests read it; at a tenth, what the stretch
    // smears ahead of the hit counts too.
    let starts = |audio: &[f32], tempo: f64, steps: &[u8], beats: usize, part: f32| -> Vec<f64> {
        let step = 15.0 / tempo * f64::from(OUT_RATE);
        (0..beats / 4)
            .flat_map(|bar| steps.iter().map(move |s| bar * 16 + usize::from(*s)))
            .map(|s| {
                let from = (s as f64 * step - 0.02 * f64::from(OUT_RATE)).max(0.0) as usize;
                let hit = &audio[from..(from + step as usize).min(audio.len())];
                let peak = hit.iter().fold(0.0f32, |a, x| a.max(x.abs()));
                let at = hit.iter().position(|x| x.abs() > peak * part).unwrap();
                (from + at) as f64 / f64::from(OUT_RATE) - s as f64 * step / f64::from(OUT_RATE)
            })
            .collect()
    };
    let beats = 32;
    for (n, (name, voice, steps)) in [
        ("kick", 0, vec![0, 4, 8, 12]),
        ("snare", 2, vec![4, 12]),
        ("closed hat", 4, vec![0, 2, 4, 6, 8, 10, 12, 14]),
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("take-{}", n + 1);
        let mut take = bounced(&rig, kit(voice, steps.clone()), TAKE);
        take.truncate(beats * OUT_RATE as usize / 2);
        written(&dir, &id, &take, Some(TAKE));
        for tempo in [90.0, 100.0, 110.0, 130.0, 145.0, 160.0] {
            let follows = bounced(&rig, song(&[(1, &id, 0.0, [0.0, beats as f64])]), tempo);
            let click = bounced(&rig, kit(voice, steps.clone()), tempo);
            for part in [0.5, 0.1] {
                let a = starts(&follows, tempo, &steps, beats, part);
                let b = starts(&click, tempo, &steps, beats, part);
                let off: Vec<f64> = a.iter().zip(&b).map(|(a, b)| (a - b) * 1000.0).collect();
                let worst = off.iter().fold(0.0f64, |w, x| w.max(x.abs()));
                let mean = off.iter().sum::<f64>() / off.len() as f64;
                let over = off.iter().filter(|x| x.abs() > TIGHT * 1000.0).count();
                let (part, hits) = (part * 100.0, off.len());
                println!(
                    "{name} at {tempo}, {part}% of its peak: {mean:+.2} ms, at most {worst:.2}, \
                     {over} of {hits} hits over 5"
                );
            }
        }
    }
    // Time and memory: five minutes of stereo.
    let minutes = 5;
    let frames = OUT_RATE as usize * 60 * minutes;
    let mut noise = 5u32;
    let long: Vec<f32> = (0..frames * 2)
        .map(|_| {
            noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12345);
            ((noise >> 16) as f32 / 32768.0 - 1.0) * 0.2
        })
        .collect();
    let path = take_path(&dir, "take-9");
    let mut wav = audio_input::WavWriter::create(&path, OUT_RATE, 2).unwrap();
    wav.write_frames(&long).unwrap();
    wav.finish().unwrap();
    std::fs::write(sidecar_path(&dir, "take-9"), r#"{"tempo":120}"#).unwrap();
    for tempo in [90.0, 130.0, 160.0] {
        let plan = audio_follow::Plan::new(
            "take-9",
            &audio_follow::source_of(&dir, "take-9"),
            None,
            tempo,
        );
        let start = std::time::Instant::now();
        audio_follow::make(&dir, &plan.sound, &mut |_| true).unwrap();
        let took = start.elapsed().as_secs_f64();
        println!("to {tempo}: {:.2} s a minute of stereo", took / minutes as f64);
    }
    open(&mut rig, song(&[(1, "take-9", 0.0, [0.0, 32.0])]), 90.0);
    let bytes = |rig: &Rig| rig.host.audio.as_ref().unwrap().clips.loaded_bytes() as f64 / 1e6;
    rig.step(1.0);
    println!("in memory at 90: {:.0} MB", bytes(&rig));
    rig.host.change_loop_tempo(130.0).unwrap();
    rig.step(0.02);
    let mut most = 0.0f64;
    while !follows(&rig.host) {
        rig.step(0.01);
        std::thread::sleep(std::time::Duration::from_millis(5));
        most = most.max(bytes(&rig));
    }
    rig.step(1.0);
    println!("changing to 130: at most {most:.0} MB; then {:.0} MB", bytes(&rig));
    finish(rig, dir);
}

#[path = "history_e2e.rs"]
mod history;

#[test]
fn an_empty_take_says_so_and_the_others_play() {
    let dir = folder("empty");
    written(&dir, "nothing", &[], None);
    take(&dir, "take-1", 16, None);
    let mut rig = Rig::new(&dir);
    let guard = LoopLoadGuard {
        revision: rig.host.snapshot().looper.unwrap().revision,
        settings_revision: rig.host.settings_revision(),
    };
    let parts = song(&[(1, "nothing", 0.0, [0.0, 16.0]), (2, "take-1", 0.0, [0.0, 16.0])]);
    rig.host.replace_loop_document(parts, 120.0, guard).unwrap();
    let find = |h: &Host, id: &str| input(h).takes.iter().find(|t| t.id == id).cloned().unwrap();
    rig.until(|h| input(h).notice.is_some() && find(h, "take-1").loaded);
    assert_eq!(input(&rig.host).notice.as_deref(), Some(EMPTY_TAKE));
    // Played, it is silent: not read again, not short of memory, no error.
    rig.host.loop_command(Command::Play).unwrap();
    for _ in 0..20 {
        rig.step(0.05);
        let empty = find(&rig.host, "nothing");
        assert!(empty.state == TakeState::Ready && !empty.loaded && !empty.no_room);
    }
    assert!(find(&rig.host, "take-1").loaded);
}
