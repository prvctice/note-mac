use super::*;
use note_native_audio::{
    control::Host,
    render::{Renderer, BLOCK},
};
use std::{
    fs,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};
static NEXT: AtomicU32 = AtomicU32::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "note-loop-files-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        assert!(!dir.exists());
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn data(midi: f64) -> Value {
    json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"id":1,"midi":midi,"velocity":0.7,"beat":0,"duration":1}]}],"muted":[false,false],"soloed":[false,false],"quantize":[0,0],"instruments":["glass","glass"],"bpm":120,"savedAt":1})
}
fn document(midi: f64) -> looper::Document {
    note_core::loop_format::sanitize(&data(midi), 2)
        .unwrap()
        .into()
}
fn fixture() -> (Renderer, Host) {
    let (renderer, port) = Renderer::new(48000).unwrap();
    (renderer, Host::interactive(port, 48000, None).unwrap())
}
/// How long a file operation may take before a test gives up: a save waits for
/// the disk itself, which is slow while other programs write to it.
const PATIENCE: Duration = Duration::from_secs(60);
fn until(p: &mut Persistence, host: &mut Host, wall: f64, test: impl Fn(&Persistence) -> bool) {
    let start = Instant::now();
    while !test(p) {
        p.pump(host, wall);
        assert!(
            start.elapsed() < PATIENCE,
            "file operation did not settle: {:?}",
            p.status()
        );
        thread::sleep(Duration::from_millis(1));
    }
}
fn shutdown(p: &mut Persistence, host: &mut Host, wall: f64) {
    p.flush(host, wall);
    until(p, host, wall, |p| !p.pending());
    let start = Instant::now();
    while !p.close_if_ready() {
        p.pump(host, wall);
        assert!(start.elapsed() < PATIENCE);
        thread::sleep(Duration::from_millis(1));
    }
}
fn shutdown_closed(p: &mut Persistence, wall: f64) {
    let start = Instant::now();
    while !p.close_if_ready() {
        p.pump_closed(wall);
        assert!(
            start.elapsed() < PATIENCE,
            "closed file drain: {:?}",
            p.status()
        );
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn explicit_save_stays_open_and_a_second_edit_is_saved_before_shutdown() {
    let temp = Temp::new();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    host.loop_command(looper::Command::Load(document(60.0), String::new()))
        .unwrap();
    p.save(&host, 0.1);
    until(&mut p, &mut host, 0.1, |p| !p.pending());
    assert!(!p.closing());
    assert_eq!(p.written, 1);
    host.loop_command(looper::Command::Load(document(67.0), String::new()))
        .unwrap();
    p.save(&host, 0.2);
    until(&mut p, &mut host, 0.2, |p| !p.pending());
    assert_eq!(p.written, 2);
    let saved: Value = serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["layers"][0]["notes"][0]["midi"], 67.0);
    shutdown(&mut p, &mut host, 0.3);
}

#[test]
fn preferences_save_reopen_and_track_restore_share_existing_settings_without_changing_loop_format()
{
    let temp = Temp::new();
    let (_renderer, mut host) = fixture();
    let mut prefs = Persistence::start_settings(temp.0.clone(), &host);
    until(&mut prefs, &mut host, 0.0, |p| !p.reading());
    host.set_count_in(2).unwrap();
    host.set_click_volume(0).unwrap();
    host.set_organ(note_native_audio::control::OrganSettings {
        registration: "gospel".into(),
        chorus: "wide".into(),
        rotary: "fast".into(),
    })
    .unwrap();
    host.set_loop_tempo(137.0).unwrap();
    host.set_mixer(0, note_core::mixer::Key::Level, -12.0)
        .unwrap();
    host.set_mixer(1, note_core::mixer::Key::Pan, 0.35).unwrap();
    host.set_mixer(2, note_core::mixer::Key::Low, 6.0).unwrap();
    host.set_sound(note_native_audio::control::SoundSettings {
        attack: 0.032,
        release: 1.1,
        brightness: 0.6,
        volume: 0.42,
        reverb: 0.35,
    })
    .unwrap();
    host.select_instrument(note_native_audio::control::Instrument::Waves)
        .unwrap();
    host.set_sound(note_native_audio::control::SoundSettings {
        attack: 0.2,
        release: 1.8,
        brightness: 0.7,
        volume: 0.42,
        reverb: 0.35,
    })
    .unwrap();
    host.select_instrument(note_native_audio::control::Instrument::Rhodes)
        .unwrap();
    let expected = host.music_settings();
    prefs.pump(&mut host, 0.1);
    prefs.pump(&mut host, 0.6);
    until(&mut prefs, &mut host, 0.6, |p| !p.pending());
    assert_eq!(prefs.written, 1);
    let bytes = fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["countIn"], 2);
    assert_eq!(value["metronomeVolume"], 0);
    assert_eq!(value["organRegistration"], "gospel");
    assert_eq!(value["organChorus"], "wide");
    assert_eq!(value["rotary"], "fast");
    assert_eq!(value["bpm"], 137.0);
    assert_eq!(value["instrument"], "rhodes");
    assert_eq!(value["instrumentSounds"]["waves"]["releaseMs"], 1800.0);
    assert!(
        !temp.0.join(FILE_NAME).exists(),
        "preferences alone must not create a loop"
    );
    shutdown(&mut prefs, &mut host, 1.0);
    let (_renderer, mut restored) = fixture();
    let mut prefs = Persistence::start_settings(temp.0.clone(), &restored);
    until(&mut prefs, &mut restored, 0.0, |p| !p.reading());
    assert!(prefs.restored());
    assert_eq!(restored.music_settings(), expected);
    assert_eq!(prefs.written, 0);
    assert_eq!(
        restored.snapshot().click.state,
        note_core::click_controller::ClickState::Off
    );
    assert_eq!(
        restored.snapshot().looper.unwrap().state.state,
        looper::Mode::Empty
    );
    assert_eq!(fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap(), bytes);
    fs::write(
        temp.0.join(FILE_NAME),
        serde_json::to_vec(&data(60.0)).unwrap(),
    )
    .unwrap();
    let mut loops = Persistence::start(temp.0.clone(), &restored);
    until(&mut loops, &mut restored, 0.0, |p| !p.reading());
    assert!(loops.restored());
    assert_eq!(restored.snapshot().looper.unwrap().notes[0].midi, 60.0);
    assert_eq!(
        restored.snapshot().looper.unwrap().tempo,
        120.0,
        "saved song tempo wins over preferences"
    );
    restored.pump(0.0).unwrap(); // next music-owner turn applies queued armed-track follow
    assert_eq!(
        restored.snapshot().instrument,
        note_native_audio::control::Instrument::Glass
    );
    shutdown(&mut loops, &mut restored, 1.0);
    shutdown(&mut prefs, &mut restored, 1.0);
}

#[test]
fn late_preference_read_keeps_user_choice_and_preserves_unknown_fields() {
    let temp = Temp::new();
    let (_renderer, mut host) = fixture();
    let base = json!({"schemaVersion":5,"instrument":"glass","countIn":0,"futureControl":{"keep":true},
        "instrumentSounds":{"piano":{"pedal":true},"future":{"keep":17}}});
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        serde_json::to_vec(&base).unwrap(),
    )
    .unwrap();
    let mut prefs = Persistence::start_settings(temp.0.clone(), &host);
    host.set_count_in(2).unwrap();
    until(&mut prefs, &mut host, 0.0, |p| !p.reading());
    assert!(!prefs.restored());
    assert_eq!(host.snapshot().click.count_in, 2);
    prefs.pump(&mut host, 0.6);
    until(&mut prefs, &mut host, 0.6, |p| !p.pending());
    let saved: Value =
        serde_json::from_slice(&fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["countIn"], 2);
    assert_eq!(saved["futureControl"], base["futureControl"]);
    assert_eq!(
        saved["instrumentSounds"]["piano"],
        base["instrumentSounds"]["piano"]
    );
    assert_eq!(
        saved["instrumentSounds"]["future"],
        base["instrumentSounds"]["future"]
    );
    shutdown(&mut prefs, &mut host, 1.0);
}

/// Preferences that are damaged or from a newer NOTE are moved aside, kept
/// byte for byte, and NOTE goes on with the defaults and saving on.
#[test]
fn damaged_or_newer_preferences_are_kept_aside_and_saving_goes_on() {
    for (bytes, words) in [
        (b"broken json".to_vec(), "could not be read"),
        (serde_json::to_vec(&json!({"schemaVersion":99,"countIn":0})).unwrap(), "newer NOTE"),
    ] {
        let temp = Temp::new();
        let (_renderer, mut host) = fixture();
        fs::write(temp.0.join(SETTINGS_FILE_NAME), &bytes).unwrap();
        let mut prefs = Persistence::start_settings(temp.0.clone(), &host);
        host.set_count_in(2).unwrap();
        until(&mut prefs, &mut host, 1.0, |p| !p.reading());
        prefs.pump(&mut host, 2.0);
        let status = prefs.status();
        assert_eq!(status.error, None);
        assert!(status.notice.as_deref().is_some_and(|n| n.contains(words) && n.contains("unreadable")), "{status:?}");
        assert_eq!(host.snapshot().click.count_in, 2);
        until(&mut prefs, &mut host, 3.0, |p| !p.pending());
        assert_eq!(prefs.written, 1, "saving is on");
        assert_eq!(set_aside(&temp), [bytes]);
        shutdown(&mut prefs, &mut host, 4.0);
    }
}

#[test]
fn settings_write_failure_and_retry_preserve_the_last_good_preferences_and_loop() {
    let temp = Temp::new();
    let (_renderer, mut host) = fixture();
    let original = serde_json::to_vec(&json!({"schemaVersion":5,"countIn":1})).unwrap();
    let loop_bytes = serde_json::to_vec(&data(67.0)).unwrap();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), &original).unwrap();
    fs::write(temp.0.join(FILE_NAME), &loop_bytes).unwrap();
    let mut prefs = Persistence::start_settings(temp.0.clone(), &host);
    until(&mut prefs, &mut host, 0.0, |p| !p.reading());
    let collision = temp
        .0
        .join(format!(".settings.{}.1.tmp", std::process::id()));
    fs::create_dir(&collision).unwrap();
    host.set_count_in(2).unwrap();
    prefs.pump(&mut host, 0.1);
    prefs.pump(&mut host, 0.6);
    until(&mut prefs, &mut host, 0.6, |p| !p.pending());
    assert!(prefs.write_error.is_some());
    assert_eq!(fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap(), original);
    assert!(collision.is_dir());
    prefs.retry(1.0);
    until(&mut prefs, &mut host, 1.0, |p| !p.pending());
    assert!(prefs.write_error.is_none());
    assert_eq!(prefs.written, 1);
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), loop_bytes);
    shutdown(&mut prefs, &mut host, 1.5);
}

#[test]
fn closing_before_preferences_read_preserves_the_file_and_shared_close_order() {
    let temp = Temp::new();
    let (_renderer, mut host) = fixture();
    let original = serde_json::to_vec(&json!({"schemaVersion":5,"countIn":2,"bpm":150})).unwrap();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), &original).unwrap();
    let mut prefs = Persistence::start_settings(temp.0.clone(), &host);
    prefs.flush(&host, 0.0);
    shutdown(&mut prefs, &mut host, 0.0);
    assert!(!prefs.restored());
    assert_eq!(prefs.written, 0);
    assert_eq!(host.snapshot().click.count_in, 0);
    assert_eq!(fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap(), original);
    assert!(prefs.joined());
}
#[test]
fn file_codec_preserves_website_strings_and_rejects_invalid_unicode() {
    let temp = Temp::new();
    let file = files::Files::open(temp.0.clone()).unwrap();
    let capture = Capture {
        id: 1,
        key: Key {
            revision: 1,
            tempo: 0,
            mix: 0,
        },
        tempo: 120.0,
        saved_at: 123,
        document: Arc::new(Some(document(60.0))),
        preferences: None,
        mix: None,
    };
    let bytes = files::prepare(&capture).unwrap().unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["instruments"][0], "glass");
    assert_eq!(value["bpm"], 120.0);
    assert_eq!(value["savedAt"], 123);
    let public = public_loop_document(capture.document.as_ref().as_ref().unwrap()).unwrap();
    let mut stored_document = value.clone();
    stored_document.as_object_mut().unwrap().remove("bpm");
    stored_document.as_object_mut().unwrap().remove("savedAt");
    assert_eq!(serde_json::to_value(public).unwrap(), stored_document);
    file.commit(Some(&bytes), 1).unwrap();
    assert_eq!(
        file.read().unwrap().unwrap().data.layers[0].notes[0].midi,
        60.0
    );
    let mut invalid = document(64.0);
    invalid.instruments[0] = Some(looper::InstrumentId(vec![0xd800]));
    assert!(public_loop_document(&invalid).is_err());
    let bad = Capture {
        document: Arc::new(Some(invalid)),
        ..capture
    };
    assert!(files::prepare(&bad).is_err());
    assert_eq!(fs::read(temp.0.join(files::FILE_NAME)).unwrap(), bytes);
    assert!(
        files::Files::open(temp.0.clone()).is_err(),
        "a second writer must not open the same loop store"
    );
}
#[test]
fn a_song_with_drums_saves_as_version_four_and_one_without_writes_the_same_bytes() {
    let temp = Temp::new();
    let file = files::Files::open(temp.0.clone()).unwrap();
    let capture = |document: looper::Document| Capture {
        id: 1,
        key: Key {
            revision: 1,
            tempo: 0,
            mix: 0,
        },
        tempo: 120.0,
        saved_at: 123,
        document: Arc::new(Some(document)),
        preferences: None,
        mix: None,
    };
    // Without drums: exactly the bytes this format has always written.
    let bytes = files::prepare(&capture(document(60.0))).unwrap().unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        r#"{"version":2,"length":4.0,"layers":[{"track":0.0,"notes":[{"id":1.0,"beat":0.0,"duration":1.0,"midi":60.0,"velocity":0.7}]}],"muted":[false,false],"soloed":[false,false],"quantize":[0.0,0.0],"instruments":["glass","glass"],"bpm":120.0,"savedAt":123}"#
    );
    let drums = json!({"kit":"basement","mode":"pattern","selected":0,"seed":3,"accent":0.25,
        "voices":[],"patterns":[{"slot":0,"length":16,"swing":56,"accents":[0],
            "lanes":[{"steps":[{"at":0,"velocity":1},{"at":8,"velocity":0.7,"probability":50}]},
                {},{"steps":[{"at":4,"velocity":0.9,"ratchet":2}]}]}]});
    // Drums beside the song, and drums alone: version 4, read back whole.
    for layers in [data(60.0)["layers"].clone(), json!([])] {
        let mut value = data(60.0);
        value["version"] = json!(4);
        value["layers"] = layers;
        value["drums"] = drums.clone();
        let doc: looper::Document = note_core::loop_format::sanitize_audio(&value, 2)
            .unwrap()
            .into();
        let machine = doc.drums.clone().unwrap();
        assert_eq!(machine.pattern(0).swing, 56.0);
        let bytes = files::prepare(&capture(doc)).unwrap().unwrap();
        let written: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(written["version"], 4);
        assert_eq!(
            written["drums"]["patterns"][0]["lanes"][2]["steps"][0]["ratchet"],
            2
        );
        file.commit(Some(&bytes), 1).unwrap();
        let read = file.read().unwrap().unwrap().data;
        assert_eq!(read.version, 4);
        assert_eq!(read.drums, Some(machine));
        assert_eq!(read.layers.len(), value["layers"].as_array().unwrap().len());
    }
    // A document that carries drums is written as version 4 whatever its
    // version says (older builds then refuse it instead of dropping them).
    let mut stale = document(60.0);
    stale.drums = Some(Box::default());
    let written: Value =
        serde_json::from_slice(&files::prepare(&capture(stale)).unwrap().unwrap()).unwrap();
    assert_eq!(written["version"], 4);
    assert!(written["drums"].is_object());
}
/// A two-track song saved by an earlier build (versions 2, 3 and 4), read
/// the way this build reads `current-loop.json` (four tracks of capacity),
/// loaded into the looper and saved again: the very bytes it was read from.
/// Earlier builds read the per-track arrays by index 0..1, so the file must
/// keep two entries each and no `tracks` field. (The v2 file carries its
/// part's span, as every build since the timeline writes it: the looper
/// gives a part without one its span on load, whatever the track count.)
#[test]
fn a_two_track_song_from_an_earlier_build_saves_back_byte_for_byte() {
    let v2 = serde_json::to_vec(&json!({"version":2,"length":4.0,"layers":[{"track":0.0,"notes":[{"id":1.0,"beat":0.0,"duration":1.0,"midi":60.0,"velocity":0.7}],"span":[0.0,4.0]}],"muted":[false,false],"soloed":[false,false],"quantize":[0.0,0.0],"instruments":["glass","glass"],"bpm":120.0,"savedAt":123})).unwrap();
    let files: [(&str, &[u8]); 5] = [
        ("v2", &v2),
        ("v3 record-controls", include_bytes!("fixtures/record-controls-loop.json")),
        ("v3 tempo", include_bytes!("fixtures/tempo-loop.json")),
        ("v4 drums-piano", include_bytes!("fixtures/drums-piano-loop.json")),
        ("v4 song mode", include_bytes!("fixtures/synthetic-song-mode-loop.json")),
    ];
    let (_renderer, mut host) = fixture();
    for (name, bytes) in files {
        let value: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(value["muted"].as_array().unwrap().len(), 2, "{name}: a two-track song");
        let read =
            note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT).unwrap();
        assert_eq!(read.tracks, Some(2), "{name}: read as two tracks in use");
        let capture = |document: looper::Document| Capture {
            id: 1,
            key: Key {
            revision: 1,
            tempo: 0,
            mix: 0,
        },
            tempo: value["bpm"].as_f64().unwrap(),
            saved_at: value["savedAt"].as_u64().unwrap(),
            document: Arc::new(Some(document)),
            preferences: None,
            mix: None,
        };
        // As read, and after a pass through the looper (four tracks of
        // capacity, so its per-track state is four long).
        let direct = files::prepare(&capture(read.clone().into())).unwrap().unwrap();
        assert_eq!(String::from_utf8_lossy(&direct), String::from_utf8_lossy(bytes), "{name}: as read");
        host.loop_command(looper::Command::Load(read.into(), String::new()))
            .unwrap();
        let looped = host.snapshot().looper.unwrap().document.as_ref().clone().unwrap();
        assert_eq!(looped.muted.len(), note_core::config::TRACK_COUNT, "{name}: the looper holds four");
        let saved = files::prepare(&capture(looped)).unwrap().unwrap();
        // The looper gives a part saved without a span its span on load
        // (since aa0ef4f9, whatever the track count); apart from those, the
        // same document, and a file whose parts carry spans the same bytes.
        let mut written: Value = serde_json::from_slice(&saved).unwrap();
        let spans = value["layers"].as_array().unwrap().iter().all(|l| l.get("span").is_some());
        for (layer, was) in written["layers"].as_array_mut().unwrap().iter_mut().zip(value["layers"].as_array().unwrap()) {
            if was.get("span").is_none() {
                layer.as_object_mut().unwrap().remove("span");
            }
        }
        // Only the synthetic Song mode example meets the loop-end rule on load
        // (the_synthetic_song_mode_song_saves_and_reopens_whole): its sliver's
        // loop ends on bar 16 and the song is 16 bars long.
        let mut expected = value.clone();
        let settled = name == "v4 song mode";
        if settled {
            expected["layers"][0]["loopEnd"] = json!(64.0);
            expected["length"] = json!(64.0);
        }
        assert_eq!(written, expected, "{name}: through the looper");
        if spans && !settled {
            assert_eq!(String::from_utf8_lossy(&saved), String::from_utf8_lossy(bytes), "{name}: through the looper, bytes");
        }
    }
}
#[test]
fn file_failure_preserves_last_good_save_and_a_later_ticket_recovers() {
    let temp = Temp::new();
    let file = files::Files::open(temp.0.clone()).unwrap();
    let original = serde_json::to_vec(&data(60.0)).unwrap();
    file.commit(Some(&original), 1).unwrap();
    let collision = temp
        .0
        .join(format!(".current-loop.{}.2.tmp", std::process::id()));
    fs::create_dir(&collision).unwrap();
    let next = serde_json::to_vec(&data(64.0)).unwrap();
    assert!(file.commit(Some(&next), 2).is_err());
    assert_eq!(fs::read(temp.0.join(files::FILE_NAME)).unwrap(), original);
    assert!(collision.is_dir());
    file.commit(Some(&next), 3).unwrap();
    assert_eq!(fs::read(temp.0.join(files::FILE_NAME)).unwrap(), next);
    file.commit(None, 4).unwrap();
    assert!(!temp.0.join(files::FILE_NAME).exists());
}
/// A saved loop on disk (60), and music in the looper before it is read (64).
fn early_music() -> (Temp, Renderer, Host, Persistence) {
    let temp = Temp::new();
    fs::write(
        temp.0.join(files::FILE_NAME),
        serde_json::to_vec(&data(60.0)).unwrap(),
    )
    .unwrap();
    let (renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    host.loop_command(looper::Command::Load(document(64.0), String::new()))
        .unwrap();
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    (temp, renderer, host, p)
}
/// What was set aside as unusable, oldest name first.
fn set_aside(temp: &Temp) -> Vec<Vec<u8>> {
    let folder = temp.0.join(crate::songs::DIR).join(crate::songs::UNREADABLE);
    let mut files: Vec<_> = fs::read_dir(folder)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    files.iter().map(|f| fs::read(f).unwrap()).collect()
}
fn saved_midi(temp: &Temp) -> f64 {
    let stored: Value =
        serde_json::from_slice(&fs::read(temp.0.join(files::FILE_NAME)).unwrap()).unwrap();
    stored["layers"][0]["notes"][0]["midi"].as_f64().unwrap()
}
#[test]
fn a_saved_loop_read_after_early_music_is_held_and_never_overwritten() {
    // Skipping the read because the looper already holds music would let the
    // next autosave write over the saved song.
    let (temp, _renderer, mut host, mut p) = early_music();
    assert!(!p.restored());
    assert_eq!(host.snapshot().looper.unwrap().notes[0].midi, 64.0);
    let status = p.status();
    assert_eq!(status.error.as_deref(), Some(HELD), "the player is told");
    assert!(!status.loading && status.can_retry);
    // Edits and time pass: nothing is written over it.
    host.loop_command(looper::Command::Load(document(67.0), String::new()))
        .unwrap();
    for wall in [1.0, 1.6, 3.0, 5.0] {
        p.pump(&mut host, wall);
    }
    p.save(&host, 5.1);
    until(&mut p, &mut host, 5.1, |p| !p.pending());
    assert_eq!((p.written, p.removed), (0, 0));
    assert_eq!(saved_midi(&temp), 60.0);
    // Clear all frees the looper: the saved song restores, then autosave runs.
    host.loop_command(looper::Command::Clear).unwrap();
    p.pump(&mut host, 6.0);
    assert!(p.restored());
    assert_eq!(p.status().error, None);
    assert_eq!(host.snapshot().looper.unwrap().notes[0].midi, 60.0);
    p.pump(&mut host, 7.0);
    until(&mut p, &mut host, 7.0, |p| !p.pending());
    assert_eq!(saved_midi(&temp), 60.0);
    shutdown(&mut p, &mut host, 8.0);
    assert!(p.joined());
}
#[test]
fn keeping_what_was_played_sets_the_held_loop_aside_first() {
    let (temp, _renderer, mut host, mut p) = early_music();
    assert_eq!(p.status().error.as_deref(), Some(HELD));
    // The player keeps what they played (Retry): the saved song is kept under
    // songs/cleared/, then this music saves.
    p.retry(1.0);
    until(&mut p, &mut host, 1.0, |p| !matches!(p.restore, Restore::SettingAside(_)));
    p.pump(&mut host, 2.0);
    until(&mut p, &mut host, 2.0, |p| !p.pending());
    assert_eq!(p.status().error, None);
    assert_eq!(saved_midi(&temp), 64.0);
    let aside: Vec<_> = fs::read_dir(temp.0.join("songs/cleared"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(aside.len(), 1);
    let kept: Value = serde_json::from_slice(&fs::read(aside[0].path()).unwrap()).unwrap();
    assert_eq!(kept["layers"][0]["notes"][0]["midi"], 60.0);
    // Writes stay ordered after it.
    host.loop_command(looper::Command::Load(document(67.0), String::new()))
        .unwrap();
    p.pump(&mut host, 3.0);
    p.pump(&mut host, 3.6);
    until(&mut p, &mut host, 3.6, |p| !p.pending());
    assert_eq!(saved_midi(&temp), 67.0);
    shutdown(&mut p, &mut host, 4.0);
    assert_eq!(p.model.queued_writes(), 0);
}
#[test]
fn closing_with_a_held_loop_keeps_the_saved_file_until_the_player_decides() {
    let (temp, _renderer, mut host, mut p) = early_music();
    host.stop("window-close").unwrap();
    p.flush(&host, 1.0);
    p.pump(&mut host, 1.0);
    assert!(p.status().needs_decision, "what was played is unsaved");
    assert_eq!(p.written, 0);
    p.discard();
    drop(host);
    shutdown_closed(&mut p, 1.1);
    assert!(p.joined());
    assert_eq!(saved_midi(&temp), 60.0);
}
#[test]
fn a_saved_loop_deferred_by_a_pass_restores_when_the_pass_ends() {
    // The looper was waiting for a first note when the read landed: the
    // restore waits for the looper to be free, then happens.
    let temp = Temp::new();
    fs::write(
        temp.0.join(files::FILE_NAME),
        serde_json::to_vec(&data(60.0)).unwrap(),
    )
    .unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    host.loop_command(looper::Command::Record).unwrap();
    assert!(host.snapshot().looper.unwrap().state.waiting);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    assert!(!p.restored(), "deferred, not skipped");
    p.pump(&mut host, 1.0);
    p.pump(&mut host, 2.0);
    assert_eq!((p.written, p.removed), (0, 0));
    host.loop_command(looper::Command::Stop(String::new()))
        .unwrap();
    p.pump(&mut host, 3.0);
    assert!(p.restored());
    assert_eq!(host.snapshot().looper.unwrap().notes[0].midi, 60.0);
    assert_eq!(saved_midi(&temp), 60.0);
    shutdown(&mut p, &mut host, 4.0);
}
#[test]
fn an_out_of_order_storage_reply_is_an_error_not_a_panic() {
    // Prepared and Committed must not assert their queue heads.
    let temp = Temp::new();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    p.update(Some(&mut host), 0.1);
    let (replies, rx) = mpsc::channel();
    let real = std::mem::replace(&mut p.rx, rx);
    replies
        .send(Reply::Committed {
            id: 99,
            ticket: 99,
            result: Ok(None),
        })
        .unwrap();
    replies
        .send(Reply::Prepared {
            id: 98,
            result: Ok(()),
        })
        .unwrap();
    p.pump(&mut host, 0.2);
    assert!(p.status().error.is_some_and(|e| e.contains("out of order")));
    p.rx = real;
    shutdown(&mut p, &mut host, 0.3);
}
#[test]
fn successful_restore_is_paused_and_does_not_rewrite_the_file() {
    let temp = Temp::new();
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    fs::write(temp.0.join(files::FILE_NAME), &bytes).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    assert!(p.restored());
    assert_eq!(
        host.snapshot().looper.unwrap().state.state,
        looper::Mode::Paused
    );
    assert_eq!(host.snapshot().looper.unwrap().tempo, 120.0);
    assert_eq!(p.written, 0);
    host.stop("window-close").unwrap();
    p.flush(&host, 1.0);
    drop(host);
    shutdown_closed(&mut p, 1.0);
    assert_eq!(
        p.written, 0,
        "closing an unchanged restored loop must not rewrite it"
    );
    assert_eq!(fs::read(temp.0.join(files::FILE_NAME)).unwrap(), bytes);
}
#[test]
fn an_unsupported_saved_loop_is_kept_aside_and_early_music_saves() {
    let temp = Temp::new();
    let mut value = data(60.0);
    value["instruments"] = json!(["Sampler (website)", "glass"]);
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(temp.0.join(FILE_NAME), &bytes).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    host.loop_command(looper::Command::Load(document(67.0), String::new()))
        .unwrap();
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    until(&mut p, &mut host, 1.0, |p| !p.pending());
    assert_eq!(p.status().error, None);
    assert!(p.status().notice.is_some_and(|n| n.contains("unreadable")));
    assert_eq!(set_aside(&temp), [bytes]);
    assert_eq!(saved_midi(&temp), 67.0);
    shutdown(&mut p, &mut host, 2.0);
}
#[test]
fn a_newer_or_unsupported_saved_loop_changes_no_music_setting() {
    for newer in [false, true] {
        let temp = Temp::new();
        let mut value = data(60.0);
        if newer {
            value["version"] = json!(99);
        } else {
            value["instruments"] = json!(["Sampler (website)", "glass"]);
        }
        value["bpm"] = json!(220);
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(temp.0.join(FILE_NAME), &bytes).unwrap();
        let (_renderer, mut host) = fixture();
        host.set_loop_tempo(137.0).unwrap();
        let before = host.music_settings();
        let revision = host.settings_revision();
        let mut p = Persistence::start(temp.0.clone(), &host);
        until(&mut p, &mut host, 0.0, |p| !p.reading());
        let status = p.status();
        assert_eq!(status.error, None);
        assert_eq!(status.notice.as_deref().is_some_and(|n| n.contains("newer NOTE")), newer, "{status:?}");
        assert_eq!(host.music_settings(), before);
        assert_eq!(host.settings_revision(), revision);
        assert!(host.snapshot().looper.unwrap().document.is_none());
        assert!(!p.restored());
        assert_eq!(p.written, 0);
        assert!(!temp.0.join(FILE_NAME).exists());
        assert_eq!(set_aside(&temp), [bytes]);
        shutdown(&mut p, &mut host, 1.0);
        assert!(p.joined());
    }
}
/// A file that cannot be got at is not damage: it stays where it is, nothing
/// is written over it, and reading it again works once it can.
#[test]
fn a_file_that_cannot_be_opened_is_left_alone_and_read_again() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new();
    let path = temp.0.join(files::FILE_NAME);
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    fs::write(&path, &bytes).unwrap();
    let locked = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    locked(0o000);
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    let status = p.status();
    assert_eq!(status.label, NOT_READ);
    assert!(status.can_retry && status.error.is_some());
    // By itself, later; and when asked.
    p.pump(&mut host, 10.0);
    until(&mut p, &mut host, 10.0, |p| !p.pending());
    assert_eq!(p.status().label, NOT_READ);
    assert_eq!(p.written, 0);
    locked(0o600);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(set_aside(&temp).is_empty());
    p.save(&host, 11.0);
    until(&mut p, &mut host, 11.0, |p| !p.pending() && p.restored());
    assert_eq!(p.status().error, None);
    assert_eq!(host.snapshot().looper.unwrap().notes[0].midi, 60.0);
    shutdown(&mut p, &mut host, 12.0);
}

#[test]
fn closing_while_the_file_cannot_be_opened_keeps_it_and_can_discard() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new();
    let path = temp.0.join(files::FILE_NAME);
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    fs::write(&path, &bytes).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    host.loop_command(looper::Command::Load(document(64.0), String::new()))
        .unwrap();
    p.pump(&mut host, 1.0);
    p.flush(&host, 1.1);
    p.pump(&mut host, 1.1);
    assert!(p.status().needs_decision);
    assert_eq!(p.written, 0);
    p.discard();
    shutdown(&mut p, &mut host, 1.2);
    assert!(p.joined());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_mix_that_cannot_be_used_keeps_the_music_and_the_file() {
    let temp = Temp::new();
    let mut value = data(60.0);
    value["mix"] = json!({"scene": "no-such-scene-anywhere", "sounds": 7});
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(temp.0.join(FILE_NAME), &bytes).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    until(&mut p, &mut host, 1.0, |p| !p.pending());
    assert!(p.restored());
    assert_eq!(p.status().error, None);
    assert_eq!(host.snapshot().looper.unwrap().notes[0].midi, 60.0);
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), bytes, "not rewritten for opening");
    shutdown(&mut p, &mut host, 2.0);
}
#[test]
fn normal_save_retries_a_failed_write_without_closing_or_losing_the_last_file() {
    let temp = Temp::new();
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    fs::write(temp.0.join(FILE_NAME), &bytes).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    fs::create_dir(
        temp.0
            .join(format!(".current-loop.{}.1.tmp", std::process::id())),
    )
    .unwrap();
    host.loop_command(looper::Command::Load(document(64.0), String::new()))
        .unwrap();
    p.save(&host, 0.1);
    until(&mut p, &mut host, 0.1, |p| !p.pending());
    assert!(p.status().error.is_some());
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), bytes);
    p.save(&host, 0.2);
    assert!(p.status().pending);
    assert!(p.status().error.is_none());
    until(&mut p, &mut host, 0.2, |p| !p.pending());
    assert_eq!(p.written, 1);
    assert!(!p.closing());
    let saved: Value = serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["layers"][0]["notes"][0]["midi"], 64.0);
    shutdown(&mut p, &mut host, 0.3);
}

#[test]
fn failed_write_reports_unsaved_state_and_retry_preserves_order() {
    let temp = Temp::new();
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    fs::write(temp.0.join(files::FILE_NAME), &bytes).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    fs::create_dir(
        temp.0
            .join(format!(".current-loop.{}.1.tmp", std::process::id())),
    )
    .unwrap();
    host.loop_command(looper::Command::Load(document(64.0), String::new()))
        .unwrap();
    p.pump(&mut host, 1.0);
    p.pump(&mut host, 1.5);
    until(&mut p, &mut host, 1.5, |p| !p.pending());
    assert!(p.write_error.is_some());
    assert_eq!(fs::read(temp.0.join(files::FILE_NAME)).unwrap(), bytes);
    host.stop("window-close").unwrap();
    p.flush(&host, 2.0);
    drop(host);
    assert!(p.status().needs_decision);
    p.retry(2.0);
    shutdown_closed(&mut p, 2.0);
    assert!(p.write_error.is_none());
    assert_eq!(p.written, 1);
    assert!(p.joined());
}
#[test]
fn close_while_recording_keeps_the_finalized_document_after_disposal() {
    let temp = Temp::new();
    let (mut renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    host.loop_command(looper::Command::Record).unwrap();
    host.player_on_normalized(48, 0.7).unwrap();
    let mut output = [0.0; BLOCK * 2];
    for _ in 0..40 {
        renderer.output(&mut output, 2, false);
        host.pump(host.now()).unwrap();
    }
    host.stop("window-close").unwrap();
    p.flush(&host, 1.0);
    drop(host);
    drop(renderer);
    shutdown_closed(&mut p, 1.0);
    let stored: Value =
        serde_json::from_slice(&fs::read(temp.0.join(files::FILE_NAME)).unwrap()).unwrap();
    assert_eq!(stored["layers"][0]["notes"][0]["midi"], 48.0);
    assert!(
        stored["layers"][0]["notes"][0]["duration"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(p.joined());
}
#[test]
fn closing_before_read_reply_does_not_restore_or_overwrite_the_existing_loop() {
    let temp = Temp::new();
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    fs::write(temp.0.join(files::FILE_NAME), &bytes).unwrap();
    let (_renderer, host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    p.flush(&host, 0.0);
    drop(host);
    shutdown_closed(&mut p, 0.0);
    assert!(!p.restored());
    assert_eq!(p.written, 0);
    assert_eq!(fs::read(temp.0.join(files::FILE_NAME)).unwrap(), bytes);
    assert!(p.joined());
}
#[test]
fn tempo_changes_save_and_clear_moves_the_last_saved_loop_aside() {
    let temp = Temp::new();
    fs::write(
        temp.0.join(files::FILE_NAME),
        serde_json::to_vec(&data(60.0)).unwrap(),
    )
    .unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    host.set_loop_tempo(160.0).unwrap();
    p.pump(&mut host, 1.0);
    p.pump(&mut host, 1.5);
    until(&mut p, &mut host, 1.5, |p| !p.pending());
    let saved: Value =
        serde_json::from_slice(&fs::read(temp.0.join(files::FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["bpm"], 160.0);
    assert_eq!(p.written, 1);
    host.loop_command(looper::Command::Clear).unwrap();
    host.stop("window-close").unwrap();
    p.flush(&host, 2.0);
    drop(host);
    shutdown_closed(&mut p, 2.0);
    assert_eq!(p.removed, 1);
    assert!(!temp.0.join(files::FILE_NAME).exists());
    // Clear all never deletes the file: it is kept under songs/cleared/.
    let aside: Vec<_> = fs::read_dir(temp.0.join("songs/cleared"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(aside.len(), 1);
    let kept: Value = serde_json::from_slice(&fs::read(aside[0].path()).unwrap()).unwrap();
    assert_eq!(kept["bpm"], 160.0);
    assert_eq!(kept["layers"][0]["notes"][0]["midi"], 60.0);
    assert_eq!(p.report()["savedLatest"], true);
}
#[test]
fn a_saved_song_keeps_a_library_instruments_id_through_restore_and_save() {
    // A song names a library instrument that is not installed now: it
    // restores (the track plays the fallback), keeps the id, and an edit
    // saves it back unchanged.
    let temp = Temp::new();
    let mut value = data(60.0);
    value["instruments"] = json!(["my-captured-guitar", "glass"]);
    fs::write(temp.0.join(FILE_NAME), serde_json::to_vec(&value).unwrap()).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    assert!(p.restored(), "{:?}", p.status().error);
    let view = host.snapshot().looper.unwrap();
    assert_eq!(
        view.instrument_ids[0].as_deref(),
        Some("my-captured-guitar")
    );
    assert_eq!(
        view.instruments[0],
        Some(note_native_audio::control::FALLBACK)
    );
    host.loop_command(looper::Command::Quantize(0.0, 0.25))
        .unwrap();
    p.flush(&host, 1.0);
    p.pump(&mut host, 1.0);
    until(&mut p, &mut host, 1.6, |p| !p.pending());
    let stored: Value = serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
    assert!(p.written >= 1, "the edit was saved");
    assert_eq!(stored["instruments"][0], "my-captured-guitar");
    assert_eq!(stored["quantize"][0], 0.25);
    shutdown(&mut p, &mut host, 2.0);
}

/// The desktop session's start, headless (`session::run`'s turn): the real
/// library installs the stock suite on its first pump and offers it the
/// old selection and song (`Host::adopt_suite`); the saved records are
/// read and restored; the takeover's gate opens once they have.
struct SessionStart {
    renderer: Renderer,
    host: Host,
    library: note_native_audio::library::Library,
    records: Vec<Persistence>,
    admitted: bool,
}
impl SessionStart {
    fn new(dir: &std::path::Path) -> Self {
        use note_native_audio::library::{Budget, Library, Paths, Timing};
        let (renderer, host) = fixture();
        let mut library = Library::start(
            Paths::at(dir.join("library")),
            Budget::DEFAULT,
            Timing::default(),
        )
        .unwrap();
        library.attach(48000);
        let records = vec![
            Persistence::start_settings(dir.to_path_buf(), &host),
            Persistence::start(dir.to_path_buf(), &host),
        ];
        Self {
            renderer,
            host,
            library,
            records,
            admitted: false,
        }
    }
    fn turn(&mut self, wall: f64) {
        self.renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        let now = self.host.now();
        self.host.pump(now).unwrap();
        self.library.pump(&mut self.host);
        Persistence::pump_records(&mut self.records, &mut self.host, wall);
        if !self.admitted {
            self.admitted = Persistence::admit_suite_adoption(&self.records, &mut self.host);
        }
    }
    /// Until the records have loaded and the suite has taken over.
    fn settle(&mut self) {
        let start = Instant::now();
        while Persistence::combined_status(&self.records).loading
            || !matches!(
                self.host.selected_choice(),
                note_native_audio::control::Choice::Custom(_)
            )
        {
            self.turn(0.0);
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "session start did not settle"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    /// Save what changed, then close with an explicit discard (`discard`) or
    /// after the saves land.
    fn close(mut self, discard: bool) {
        for wall in [0.6, 1.2] {
            self.turn(wall);
        }
        for record in &mut self.records {
            if discard {
                record.discard();
            }
            shutdown(record, &mut self.host, 1.5);
        }
    }
}

/// The close QA's `unsupported-discard` case: valid preferences (Glass at
/// 137 BPM) beside a song that names an instrument no host has, at 220
/// BPM. If the suite took over on the library's first pump, before the
/// preferences are read, the restore would see that as the player's early
/// edit, refuse the preferences, and save the defaults (100 BPM) over them.
#[test]
fn the_suite_takes_over_only_after_saved_preferences_restore_beside_an_unsupported_song() {
    use note_native_audio::control::Choice;
    let temp = Temp::new();
    let settings =
        serde_json::to_vec(&json!({"schemaVersion":5,"instrument":"glass","bpm":137,"countIn":0}))
            .unwrap();
    let mut song = data(60.0);
    song["instruments"] = json!(["Sampler (website)", "glass"]);
    song["bpm"] = json!(220);
    let song = serde_json::to_vec(&song).unwrap();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), &settings).unwrap();
    fs::write(temp.0.join(FILE_NAME), &song).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let status = Persistence::combined_status(&s.records);
    assert_eq!(status.error, None, "{status:?}");
    assert!(status.notice.as_deref().is_some_and(|n| n.contains("unreadable")), "{status:?}");
    assert_eq!(
        s.host.snapshot().looper.unwrap().tempo,
        137.0,
        "The refused song's tempo must not apply, and the restored preferences' tempo must"
    );
    assert_eq!(s.host.music_settings().bpm, 137.0);
    assert_eq!(s.host.music_settings().instrument, "glass");
    assert_eq!(s.host.music_settings().count_in, 0);
    assert!(
        s.records[0].restored(),
        "Valid preferences restore beside a refused song"
    );
    assert!(!s.records[1].restored());
    assert!(s.host.snapshot().looper.unwrap().document.is_none());
    // The player's saved Glass opens on Bells (at Glass's pad position).
    assert_eq!(
        s.host.selected_choice(),
        Choice::Custom("note-bells".into())
    );
    // The takeover may save the preferences; they stay the player's.
    for wall in [0.6, 1.2] {
        s.turn(wall);
    }
    until(&mut s.records[0], &mut s.host, 1.2, |p| !p.pending());
    let saved: Value =
        serde_json::from_slice(&fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["bpm"], 137.0, "{saved}");
    assert_eq!(saved["instrument"], "glass", "{saved}");
    assert_eq!(saved["countIn"], 0, "{saved}");
    s.close(false);
    assert_eq!(set_aside(&temp), [song]);
}

/// Reopening an old song: its preferences restore whole (count-in, mixer,
/// tempo) and the song then opens on the suite at the old sounds' pad
/// positions, tempo from the song.
#[test]
fn an_old_song_reopens_on_the_suite_with_its_preferences_restored_whole() {
    use note_native_audio::control::Choice;
    let temp = Temp::new();
    let mut settings = json!({"schemaVersion":5,"instrument":"rhodes","bpm":137,"countIn":2,"accompanimentVolume":0.8});
    settings["mixer"] = json!({"track0":{"level":-6.0,"pan":0.25,"low":0.0,"mid":0.0,"high":0.0},
        "track1":{"level":0.0,"pan":0.0,"low":0.0,"mid":0.0,"high":0.0},"master":{"level":0.0,"low":0.0,"mid":0.0,"high":0.0}});
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        serde_json::to_vec(&settings).unwrap(),
    )
    .unwrap();
    let mut song = data(60.0);
    song["instruments"] = json!(["glass", "rhodes"]);
    song["bpm"] = json!(151);
    fs::write(temp.0.join(FILE_NAME), serde_json::to_vec(&song).unwrap()).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    assert!(s.records.iter().all(|r| r.restored()), "both records restore");
    assert!(Persistence::combined_status(&s.records).error.is_none());
    let music = s.host.music_settings();
    assert_eq!(music.count_in, 2);
    assert_eq!(music.accompaniment_volume, 0.8);
    assert_eq!(music.mixer, {
        let saved = note_core::music_settings::MusicSettings::read(&settings, &music).unwrap();
        saved.mixer
    });
    let looper = s.host.snapshot().looper.unwrap();
    assert_eq!(
        looper.tempo, 151.0,
        "the song's tempo, over its preferences'"
    );
    assert_eq!(
        &looper.instrument_ids[..2],
        &[
            Some("note-bells".to_owned()),
            Some("note-electric-piano".to_owned())
        ],
        "old ids open on the suite"
    );
    let tracks = &s.host.sound_snapshot().song.tracks;
    let pad = |track: usize| {
        let controls = tracks[track].controls.as_ref().expect("migrated pad");
        (controls.instrument.clone(), controls.values["pad_x"])
    };
    assert_eq!(pad(0), ("note-bells".to_owned(), 0.36));
    assert_eq!(pad(1), ("note-electric-piano".to_owned(), 0.3));
    // The armed track's instrument is the selection.
    assert_eq!(
        s.host.selected_choice(),
        Choice::Custom("note-bells".into())
    );
    s.close(false);
    let saved: Value =
        serde_json::from_slice(&fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["countIn"], 2, "{saved}");
    assert_eq!(saved["mixer"]["track0"]["level"], -6.0, "{saved}");
    // Opening is not an edit: the song file keeps its old ids (it opens on
    // the suite again next time) until the player changes it.
    assert_eq!(
        fs::read(temp.0.join(FILE_NAME)).unwrap(),
        serde_json::to_vec(&song).unwrap()
    );
}

/// A desktop QA run's saved session data (its run phase's `settings.json`
/// and `current-loop.json`) reopened: the records restore, the suite takes
/// over, and the preferences come back exactly as saved.
fn reopen_exactly(settings: &[u8], song: &[u8]) -> (Temp, SessionStart) {
    let temp = Temp::new();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), settings).unwrap();
    fs::write(temp.0.join(FILE_NAME), song).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    for wall in [0.1, 0.2, 0.3] {
        s.turn(wall);
    }
    assert!(s.records.iter().all(|r| r.restored()), "both records restore");
    let saved: Value = serde_json::from_slice(settings).unwrap();
    let music = s.host.music_settings();
    let expected = note_core::music_settings::MusicSettings::read(&saved, &music).unwrap();
    assert_eq!(music.sound, expected.sound, "the current sound");
    assert_eq!(music.sounds, expected.sounds, "each built-in's sound");
    assert_eq!(music, expected);
    (temp, s)
}

/// Each track `t` opened from old id `olds[t]` plays its suite instrument
/// where `note_instrument::MIGRATIONS` puts it: the song keeps those
/// controls, or none (the resting position) when the table names none,
/// and the Sound panel shows the pad there.
fn at_migrated_positions(s: &mut SessionStart, olds: &[&str]) {
    let tracks = s.host.sound_snapshot().song.tracks;
    for (track, old) in olds.iter().enumerate() {
        let m = note_native_audio::note_instrument::migrate(old).unwrap();
        let own = tracks[track].controls.clone();
        let shown = s.host.track_player_controls(track).unwrap();
        assert!(!shown.is_empty(), "track {track} plays {}", m.to);
        if m.controls.is_empty() {
            assert!(own.is_none(), "track {track} ({old}) rests: {own:?}");
        } else {
            let own = own.unwrap_or_else(|| panic!("track {track} has no controls"));
            assert_eq!(own.instrument, m.to, "track {track}");
            for (name, value) in m.controls {
                assert_eq!(own.values[*name], *value, "track {track} {name}");
            }
        }
        for c in &shown {
            let expected = m
                .controls
                .iter()
                .find(|(n, _)| *n == c.name)
                .map_or(c.default, |(_, v)| *v);
            assert_eq!(c.value, expected, "track {track} ({old}) {}", c.name);
        }
    }
}

/// The record-controls QA's reopen: the player recorded a Piano part
/// (track 1, armed) and a Felt part, both on purpose under their old ids,
/// with the Piano's sound current. The song opens on the suite (both tracks
/// on the suite Piano, each at its old sound's pad position) and pulls the
/// selection onto it before the takeover: the current sound stays the
/// Piano's, not the suite Piano's defaults.
#[test]
fn the_record_controls_session_reopens_its_preferences_exactly_on_the_suite() {
    use note_native_audio::control::Choice;
    let (_temp, mut s) = reopen_exactly(
        include_bytes!("fixtures/record-controls-settings.json"),
        include_bytes!("fixtures/record-controls-loop.json"),
    );
    assert_eq!(s.host.music_settings().instrument, "piano");
    assert_eq!(
        s.host.selected_choice(),
        Choice::Custom("note-piano".into())
    );
    let looper = s.host.snapshot().looper.unwrap();
    assert_eq!(
        looper.instrument_ids[..2],
        [Some("note-piano".into()), Some("note-piano".into())]
    );
    // Each track named an old id on purpose (piano, lofi): it opens where
    // the suite's table puts that old sound (the Piano at rest). Controls
    // the song kept for note-piano on track 0 were not in play while it
    // named piano.
    at_migrated_positions(&mut s, &["piano", "lofi"]);
    s.close(true);
}

/// The tempo QA's reopen: a song saved on the suite, the suite Piano's
/// sound current and the old Piano's own sound kept beside it. Reopening
/// keeps both (the selection switch must not stash the current sound as
/// the old Piano's).
#[test]
fn a_session_saved_on_the_suite_reopens_its_preferences_exactly() {
    let (_temp, s) = reopen_exactly(
        include_bytes!("fixtures/tempo-settings.json"),
        include_bytes!("fixtures/tempo-loop.json"),
    );
    s.close(true);
}

/// The controls QA's seed (an old Piano and Felt song) when the saved
/// records load before the suite installs, and the library's characters
/// arrive in the pump that takes over: each track still opens where the
/// suite's table puts its old sound, and keeps it.
/// - Switching the selection first would set the armed track to the suite
///   Piano, and the song's migration would skip that track (and its pad
///   position).
/// - The characters' arrival must not re-apply the sound last written (from
///   before the migrated song loaded), which would drop both tracks' pad and
///   knobs until the next pump.
#[test]
fn an_old_song_restored_before_the_suite_installs_opens_at_its_pad_positions() {
    let temp = Temp::new();
    let seed = json!({"version":2,"length":8,"bpm":137,"savedAt":1,"muted":[false,false],"soloed":[false,false],
        "quantize":[0,0.25],"instruments":["piano","lofi"],"layers":[
        {"track":0,"span":[0,4],"notes":[{"id":1,"midi":60,"velocity":0.72,"beat":0.15,"duration":0.4}]},
        {"track":1,"span":[0,4],"notes":[{"id":3,"midi":67,"velocity":0.6,"beat":0.6,"duration":0.5}]}]});
    let settings = json!({"schemaVersion":5,"instrument":"piano","bpm":137,"countIn":0});
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        serde_json::to_vec(&settings).unwrap(),
    )
    .unwrap();
    fs::write(temp.0.join(FILE_NAME), serde_json::to_vec(&seed).unwrap()).unwrap();
    let mut s = SessionStart::new(&temp.0);
    // The records first, without the library.
    let start = Instant::now();
    while Persistence::combined_status(&s.records).loading {
        s.renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        let now = s.host.now();
        s.host.pump(now).unwrap();
        Persistence::pump_records(&mut s.records, &mut s.host, 0.0);
        assert!(start.elapsed() < PATIENCE, "records load");
        thread::sleep(Duration::from_millis(1));
    }
    s.admitted = Persistence::admit_suite_adoption(&s.records, &mut s.host);
    // The library's first pump: the suite installs and takes over; the
    // characters arrive right after.
    s.library.pump(&mut s.host);
    s.host
        .set_library_characters(note_native_audio::note_instrument::signature_characters())
        .unwrap();
    at_migrated_positions(&mut s, &["piano", "lofi"]);
    s.settle();
    for wall in [0.1, 0.2, 0.3, 0.6, 1.2] {
        s.turn(wall);
    }
    at_migrated_positions(&mut s, &["piano", "lofi"]);
    let looper = s.host.snapshot().looper.unwrap();
    assert_eq!(
        looper.instrument_ids[..2],
        [Some("note-piano".into()), Some("note-piano".into())]
    );
    s.close(true);
}

/// One owner per setting (docs/architecture.md, "State and phases"): a setting
/// the engine changes on its own (tap tempo and the click's tempo, the
/// count-in, loop playback, the click) is saved like one the page sends,
/// and the next session opens with it.
#[test]
fn settings_the_engine_changes_are_saved_and_restored() {
    use note_core::click_controller as click;
    let temp = Temp::new();
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        serde_json::to_vec(&json!({"schemaVersion":5,"instrument":"glass","bpm":100,"countIn":1})).unwrap(),
    )
    .unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    assert_eq!(s.host.music_settings().bpm, 100.0);
    assert!(s.host.music_settings().loop_playback);
    // The engine's own changes: its click sets the tempo, the count-in
    // changes, loop playback goes off.
    s.host.click_command(click::Command::SetTempo(141.0)).unwrap();
    s.host.set_count_in(2).unwrap();
    s.host
        .loop_command(note_core::looper::Command::SetLoop(false))
        .unwrap();
    assert!(!s.host.snapshot().looper.unwrap().state.r#loop);
    s.close(false);
    let saved: Value =
        serde_json::from_slice(&fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["bpm"], 141.0, "{saved}");
    assert_eq!(saved["countIn"], 2, "{saved}");
    assert_eq!(saved["loopPlayback"], false, "{saved}");
    // The next session opens with them.
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let music = s.host.music_settings();
    assert_eq!(music.bpm, 141.0);
    assert_eq!(music.count_in, 2);
    assert!(!music.loop_playback);
    let looper = s.host.snapshot().looper.unwrap();
    assert_eq!(looper.tempo, 141.0);
    assert!(!looper.state.r#loop, "loop playback restores off");
    assert_eq!(s.host.snapshot().click.count_in, 2);
    s.close(false);
}

/// The loop record's closing and discard are the session lifecycle's: a
/// "Close without saving" from either dialog
/// (the shell's decision, or the native window's after its device closed)
/// reaches every record through the one lifecycle, and none asks again.
#[test]
fn records_read_closing_and_discard_from_the_session_lifecycle() {
    let (temp, _renderer, mut host, p) = early_music();
    let session = note_native_audio::lifecycle::Lifecycle::default();
    let mut p = p.with_session(session.clone());
    assert!(!p.closing());
    // The session ends (a forced close): the record is closing, unasked.
    session.close();
    host.stop("window-close").unwrap();
    p.pump(&mut host, 1.0);
    assert!(p.closing());
    assert!(p.status().needs_decision, "what was played is unsaved");
    // The window's own dialog: close without saving, on the lifecycle only.
    assert!(session.flushing());
    assert!(session.discard_unsaved());
    p.pump(&mut host, 1.0);
    assert!(p.discarded());
    assert!(!p.status().needs_decision, "nothing left to decide");
    drop(host);
    shutdown_closed(&mut p, 1.1);
    assert!(p.joined());
    assert_eq!(p.written, 0);
    assert_eq!(saved_midi(&temp), 60.0, "the saved song is untouched");
}

/// A song of drums alone (no note layers) on the suite Piano, its pad where
/// the old Piano's sound put it (the open end, a hard hammer). A moved pad or
/// knob must stay and save: the looper tells the host when it changes a
/// document's sound, with layers or without, or every pump puts the host's old
/// copy back over the player's move.
#[test]
fn a_drums_only_songs_pad_and_knobs_stick_and_save() {
    use note_native_audio::control::sound::{SoundAction, SoundTarget};
    let temp = Temp::new();
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        include_bytes!("fixtures/drums-piano-settings.json"),
    )
    .unwrap();
    fs::write(
        temp.0.join(FILE_NAME),
        include_bytes!("fixtures/drums-piano-loop.json"),
    )
    .unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    for wall in [0.1, 0.2, 0.3] {
        s.turn(wall);
    }
    let pad = |s: &mut SessionStart| -> Vec<(String, f64)> {
        s.host
            .track_player_controls(0)
            .unwrap()
            .into_iter()
            .map(|c| (c.name, c.value))
            .collect()
    };
    let opened = pad(&mut s);
    assert_eq!(
        opened,
        [("pad_x", 1.0), ("pad_y", 0.55), ("k1", 0.7), ("k2", 0.3), ("k3", 0.05)]
            .map(|(n, v)| (n.to_owned(), v))
    );
    // A drag toward muffled and the big room, then the tape knob.
    s.host
        .sound(SoundAction::Controls {
            target: SoundTarget::Track(0),
            values: vec![("pad_x".into(), 0.3), ("pad_y".into(), 0.9)],
        })
        .unwrap();
    s.host
        .sound(SoundAction::Controls {
            target: SoundTarget::Track(0),
            values: vec![("k3".into(), 0.6)],
        })
        .unwrap();
    let moved = [("pad_x", 0.3), ("pad_y", 0.9), ("k1", 0.7), ("k2", 0.3), ("k3", 0.6)]
        .map(|(n, v)| (n.to_owned(), v));
    // It stays where the player put it, pump after pump, past the moment
    // the move is written into the song (the sound's document delay).
    let from = s.host.now();
    let mut wall = 0.4;
    while s.host.now() < from + 1.0 {
        wall += 0.003;
        s.turn(wall);
        assert_eq!(pad(&mut s), moved, "{:.3}s after the move", s.host.now() - from);
    }
    let published = s.host.sound_snapshot().song.tracks[0]
        .controls
        .clone()
        .unwrap();
    assert_eq!(published.values["pad_x"], 0.3);
    assert_eq!(published.values["k3"], 0.6);
    let document = s.host.snapshot().looper.unwrap().document;
    let document = serde_json::to_value(&*document).unwrap();
    assert_eq!(
        document["sound"]["tracks"][0]["controls"]["values"]["pad_y"],
        0.9
    );
    // And the song saves with it (autosave, without waiting for a close).
    let start = Instant::now();
    loop {
        s.turn(wall + 5.0 + start.elapsed().as_secs_f64());
        let saved: Value =
            serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
        if saved["sound"]["tracks"][0]["controls"]["values"]["pad_x"] == 0.3 {
            assert_eq!(saved["sound"]["tracks"][0]["controls"]["values"]["k3"], 0.6);
            assert!(saved["drums"].is_object(), "the drums save with it");
            break;
        }
        assert!(
            start.elapsed() < PATIENCE,
            "the moved pad never saved: {saved}"
        );
        thread::sleep(Duration::from_millis(5));
    }
    s.close(false);
}

/// A player's preferences (the old Piano selected, saved before the
/// suite) with no song: the suite takes the selection over and the armed
/// track's stock Piano opens at rest, not at the open end with a hard
/// hammer (pad_x 1.0, hammer 0.7), which sounds like a harpsichord.
#[test]
fn a_saved_old_piano_selection_opens_on_the_stock_piano_at_rest() {
    use note_native_audio::control::Choice;
    let temp = Temp::new();
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        include_bytes!("fixtures/drums-piano-settings.json"),
    )
    .unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    for wall in [0.1, 0.2, 0.3] {
        s.turn(wall);
    }
    assert_eq!(s.host.music_settings().instrument, "piano");
    assert_eq!(
        s.host.selected_choice(),
        Choice::Custom("note-piano".into())
    );
    let shown = s.host.track_player_controls(0).unwrap();
    assert_eq!(shown.len(), 5);
    for c in &shown {
        assert_eq!(c.value, c.default, "{}", c.name);
    }
    assert!(s.host.sound_snapshot().song.tracks[0].controls.is_none());
    s.close(true);
}

/// A drums song with the pad where the player left it (far toward Muffled,
/// the Hammer turned back down from the 0.7 the old migration stores). Nothing the session
/// does on its own may move a track's pad or knobs, nor put the old
/// Piano's open-end, hard-hammer position (pad_x 1.0, k1 0.7) on one:
/// not the drum kit installing at open, the panel's pads, the pattern
/// playing, arming the other track (a new one, with nothing stored) and
/// playing it, nor closing and reopening the song.
#[test]
fn the_session_never_moves_a_tracks_pad_or_knobs_on_its_own() {
    use note_core::drum_machine::Quantize;
    use note_core::looper::Command;
    let temp = Temp::new();
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        include_bytes!("fixtures/drums-piano-settings.json"),
    )
    .unwrap();
    let mut song: Value =
        serde_json::from_slice(include_bytes!("fixtures/drums-piano-loop.json")).unwrap();
    let his = json!({"k1": 0.37, "k2": 0.3, "k3": 0.05, "pad_x": 0.025726318359375, "pad_y": 0.5920052083333334});
    song["sound"]["tracks"][0]["controls"]["values"] = his.clone();
    fs::write(temp.0.join(FILE_NAME), serde_json::to_vec(&song).unwrap()).unwrap();
    let expected: Vec<(String, f64)> = ["pad_x", "pad_y", "k1", "k2", "k3"]
        .iter()
        .map(|n| ((*n).to_owned(), his[n].as_f64().unwrap()))
        .collect();
    let check = |s: &mut SessionStart, when: &str| {
        let shown: Vec<(String, f64)> = s
            .host
            .track_player_controls(0)
            .unwrap()
            .into_iter()
            .map(|c| (c.name, c.value))
            .collect();
        assert_eq!(shown, expected, "track 0 {when}");
        let song = s.host.sound_snapshot().song;
        assert!(
            song.tracks[1].controls.is_none(),
            "track 1 {when}: {:?}",
            song.tracks[1].controls
        );
        // The armed track, whichever it is, plays at rest or at its own.
        for t in 0..2 {
            for c in s.host.track_player_controls(t).unwrap() {
                assert!(
                    !(c.name == "k1" && c.value == 0.7),
                    "track {t} {when}: the old hard hammer"
                );
            }
        }
    };
    let mut wall = 0.0;
    let mut run = |s: &mut SessionStart, seconds: f64| {
        let end = s.host.now() + seconds;
        while s.host.now() < end {
            wall += BLOCK as f64 / 48000.0;
            s.turn(wall);
        }
    };
    let mut s = SessionStart::new(&temp.0);
    // The device session readies the pads at open (`device.rs`).
    s.host.ready_drum_pads().unwrap();
    s.settle();
    run(&mut s, 0.5);
    assert!(s.host.drum_kit_ready().unwrap(), "the song's kit plays");
    check(&mut s, "at open");
    for pad in [36u8, 38, 42] {
        s.host
            .drum_hit(pad, 0.8, Quantize::Off, 0.0, false)
            .unwrap();
        run(&mut s, 0.2);
    }
    check(&mut s, "after the panel's pads");
    s.host.loop_command(Command::Play).unwrap();
    run(&mut s, 3.0);
    s.host.loop_command(Command::Stop(String::new())).unwrap();
    run(&mut s, 0.5);
    check(&mut s, "after the pattern played");
    s.host.loop_command(Command::Arm(1.0)).unwrap();
    run(&mut s, 0.3);
    s.host.positioned_on(60, 0.7, None, None).unwrap();
    run(&mut s, 0.3);
    s.host.player_off(60).unwrap();
    run(&mut s, 0.3);
    let rest: Vec<(String, f64)> = s
        .host
        .track_player_controls(1)
        .unwrap()
        .into_iter()
        .map(|c| (c.name, c.default))
        .collect();
    let new_track: Vec<(String, f64)> = s
        .host
        .track_player_controls(1)
        .unwrap()
        .into_iter()
        .map(|c| (c.name, c.value))
        .collect();
    assert_eq!(new_track, rest, "a new track plays the Piano at rest");
    check(&mut s, "after playing the new track");
    s.host.loop_command(Command::Arm(0.0)).unwrap();
    run(&mut s, 0.3);
    s.close(false);
    let saved: Value = serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["sound"]["tracks"][0]["controls"]["values"], his);
    assert!(saved["sound"]["tracks"][1]["controls"].is_null(), "{saved}");
    // Reopened: the same.
    let mut s = SessionStart::new(&temp.0);
    s.host.ready_drum_pads().unwrap();
    s.settle();
    for wall in [0.1, 0.2, 0.3] {
        s.turn(wall);
    }
    check(&mut s, "reopened");
    s.close(true);
}

/// Synthetic Bells duet with a sixteen-bar drum chain. The first part ends
/// a fraction of a beat beyond bar 16, extending the saved length to 68.
/// An open session snaps it to beat 64. Round-trip the initial file, then
/// make an edit and check that both tracks and the drum chain survive.
#[test]
fn the_synthetic_song_mode_song_saves_and_reopens_whole() {
    let original: Value =
        serde_json::from_slice(include_bytes!("fixtures/synthetic-song-mode-loop.json")).unwrap();
    let without_time = |mut v: Value| {
        let o = v.as_object_mut().unwrap();
        o.remove("savedAt");
        o.remove("bpm");
        v
    };
    assert_eq!(original["drums"]["mode"], "song");
    assert_eq!(original["drums"]["chain"].as_array().unwrap().len(), 16);
    // sanitize(public_document(x)) is x.
    let doc: looper::Document = note_core::loop_format::sanitize_audio(&original, 2)
        .unwrap()
        .into();
    Host::validate_loop_document(&doc).unwrap();
    let capture = Capture {
        id: 1,
        key: Key {
            revision: 1,
            tempo: 0,
            mix: 0,
        },
        tempo: 114.0,
        saved_at: original["savedAt"].as_u64().unwrap(),
        document: Arc::new(Some(doc)),
        preferences: None,
        mix: None,
    };
    let written: Value =
        serde_json::from_slice(&files::prepare(&capture).unwrap().unwrap()).unwrap();
    assert_eq!(written, original, "the saved form reads back to itself");
    // A session opens it as saved, and autosaves an edit of it whole.
    let temp = Temp::new();
    fs::write(
        temp.0.join(SETTINGS_FILE_NAME),
        include_bytes!("fixtures/synthetic-song-mode-settings.json"),
    )
    .unwrap();
    fs::write(
        temp.0.join(FILE_NAME),
        include_bytes!("fixtures/synthetic-song-mode-loop.json"),
    )
    .unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.host.ready_drum_pads().unwrap();
    s.settle();
    let mut wall = 0.0;
    for _ in 0..20 {
        wall += 0.01;
        s.turn(wall);
    }
    let status = Persistence::combined_status(&s.records);
    assert!(
        status.error.is_none() && !status.needs_decision,
        "{status:?}"
    );
    let opened = s.host.snapshot().looper.unwrap().document;
    let opened =
        serde_json::to_value(public_loop_document(opened.as_ref().as_ref().unwrap()).unwrap())
            .unwrap();
    let mut settled = without_time(original.clone());
    assert!(settled["layers"][0]["loopEnd"].as_f64().unwrap() > 64.0);
    settled["layers"][0]["loopEnd"] = json!(64.0);
    settled["length"] = json!(64.0);
    assert_eq!(
        opened, settled,
        "it opens as it was saved, its loop on bar 16 and 16 bars long"
    );
    s.host.set_loop_tempo(115.0).unwrap();
    let start = Instant::now();
    let saved = loop {
        wall += 0.05;
        s.turn(wall);
        let saved: Value =
            serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
        if saved["bpm"] == 115.0 {
            break saved;
        }
        assert!(
            start.elapsed() < PATIENCE,
            "the edit never saved"
        );
        thread::sleep(Duration::from_millis(5));
    };
    // Saved from now on with its mix (the session's: the song had none).
    let mut saved = without_time(saved);
    let mix = saved.as_object_mut().unwrap().remove("mix").expect("the song's mix is saved with it");
    assert!(mix["mixer"].is_object() && mix["sound"].is_object(), "{mix}");
    assert_eq!(saved, settled);
    s.close(false);
}


/// The settings.json a QA run of the packaged app could not start with, then
/// could not save before closing (the stock suite's instrument id): it
/// restores (the stock Electric piano stands for the built-in it took over
/// from), nothing goes back, and it saves again. One field that cannot be used
/// goes back to its default alone, the others kept, and the status says so
/// once in plain words.
#[test]
fn saved_preferences_never_stop_the_session() {
    for (saved, notice) in [
        (json!({"schemaVersion":5,"instrument":"note-electric-piano","bpm":100,"countIn":0}), None),
        (json!({"schemaVersion":5,"instrument":"someone-elses-synth","bpm":100,"countIn":0}), Some("instrument")),
        (json!({"schemaVersion":5,"instrument":"rhodes","bpm":"fast","countIn":0}), Some("tempo")),
        (json!({"schemaVersion":5,"instrument":"rhodes","bpm":100,"countIn":0,"releaseMs":-4}), Some("release")),
    ] {
        let temp = Temp::new();
        let (_renderer, mut host) = fixture();
        fs::write(temp.0.join(SETTINGS_FILE_NAME), serde_json::to_vec(&saved).unwrap()).unwrap();
        let mut prefs = Persistence::start_settings(temp.0.clone(), &host);
        until(&mut prefs, &mut host, 1.0, |p| !p.reading());
        prefs.pump(&mut host, 1.1);
        let status = prefs.status();
        assert_eq!(status.error, None, "{saved}");
        assert!(prefs.restored(), "{saved}");
        match notice {
            None => assert_eq!(status.notice, None, "{saved}"),
            Some(word) => assert!(status.notice.as_deref().is_some_and(|n| n.contains(word) && n.ends_with("default.")), "{saved}: {:?}", status.notice),
        }
        let music = host.music_settings();
        assert_eq!(music.count_in, 0, "{saved}: the count-in kept");
        if notice != Some("tempo") {
            assert_eq!(host.snapshot().looper.map(|l| l.tempo), Some(100.0), "{saved}: the tempo kept");
        }
        if saved["instrument"] == "note-electric-piano" {
            assert_eq!(music.instrument, "rhodes", "the suite's id stands for its built-in");
        }
        // It saves: an edit is written, and the session closes without an error.
        host.set_count_in(2).unwrap();
        prefs.pump(&mut host, 2.0);
        shutdown(&mut prefs, &mut host, 3.0);
        assert!(prefs.status().error.is_none(), "{:?}", prefs.status());
        let written: Value = serde_json::from_slice(&fs::read(temp.0.join(SETTINGS_FILE_NAME)).unwrap()).unwrap();
        assert_eq!(written["countIn"], 2, "{written}");
    }
}

/// The legacy built-in piano preference must not survive on unused tracks.
/// Adding a track selects Studio Piano, including after
/// removal, undo and redo.
#[test]
fn tracks_added_to_the_synthetic_song_start_on_studio_piano() {
    use looper::{Command, Response};
    let temp = Temp::new();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), include_bytes!("fixtures/synthetic-song-mode-settings.json")).unwrap();
    fs::write(temp.0.join(FILE_NAME), include_bytes!("fixtures/synthetic-song-mode-loop.json")).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    for w in [0.1, 0.2, 0.3] {
        s.turn(w);
    }
    let ids = |s: &SessionStart| s.host.snapshot().looper.unwrap().instrument_ids.to_vec();
    let in_use = |s: &SessionStart| s.host.snapshot().looper.unwrap().state.tracks_in_use;
    let bells = Some("note-bells".to_owned());
    let piano = Some("note-overtone".to_owned());
    assert_eq!(in_use(&s), Some(2));
    assert_eq!(ids(&s)[..2], [bells.clone(), bells.clone()]);
    assert!(
        ids(&s)[2..].iter().flatten().all(|id| note_native_audio::note_instrument::is_suite_id(id)),
        "the tracks out of the song name no retired instrument: {:?}",
        ids(&s)
    );
    let add = |s: &mut SessionStart| {
        assert!(matches!(s.host.loop_command(Command::AddTrack).unwrap(), Response::Bool(true)));
    };
    add(&mut s);
    add(&mut s);
    assert_eq!(in_use(&s), Some(4));
    assert_eq!(ids(&s)[..4], [bells.clone(), bells.clone(), piano.clone(), piano.clone()]);
    // Every track in the song names a stock instrument.
    for id in ids(&s).into_iter().flatten() {
        assert!(note_native_audio::note_instrument::is_suite_id(&id), "{id}");
    }
    // Another track's instrument changes; the new tracks keep theirs.
    s.host.set_track_instrument(0, note_native_audio::control::Choice::Custom("note-organ".into())).unwrap();
    s.turn(0.4);
    assert_eq!(ids(&s)[1..4], [bells.clone(), piano.clone(), piano.clone()]);
    // Remove the fourth and add it again on Studio Piano.
    s.host.set_track_instrument(3, note_native_audio::control::Choice::Custom("note-synth".into())).unwrap();
    assert!(matches!(s.host.loop_command(Command::RemoveTrack).unwrap(), Response::Bool(true)));
    add(&mut s);
    assert_eq!(ids(&s)[3], piano);
    // Undo the add (three tracks), redo it (four, Studio Piano on the fourth).
    s.host.loop_command(Command::Undo).unwrap();
    assert_eq!(in_use(&s), Some(3));
    s.host.loop_command(Command::Redo).unwrap();
    assert_eq!(in_use(&s), Some(4));
    assert_eq!(ids(&s)[3], piano);
    // Fill every remaining slot, including the fifth and sixth tracks.
    for t in 4..note_core::config::TRACK_COUNT {
        add(&mut s);
        assert_eq!(in_use(&s), Some(t + 1));
        assert_eq!(ids(&s)[t], piano);
    }
    assert!(matches!(s.host.loop_command(Command::AddTrack).unwrap(), Response::Bool(false)));
    s.close(true);
}


/// A first take over drums alone, with the Sound panel open, must not publish
/// a song of length 0: this writer's reader refuses it (a song is 1 to 4096
/// beats) and the player gets "Tracks: The loop is too large or invalid to
/// save.". The song during the take is its drums at their own length: the
/// change saves, nothing is refused, and the take saves when it ends. A
/// document the reader refuses (none the looper holds) is refused in the
/// player's words and the last good file stays.
#[test]
fn a_change_during_a_first_take_over_drums_saves_and_a_refusal_says_so_plainly() {
    use looper::Command;
    let temp = Temp::new();
    let steps: Vec<Value> = [0, 4, 8, 12].iter().map(|at| json!({"at": at, "velocity": 0.8})).collect();
    let song = json!({"version": 4, "length": 4, "layers": [], "tracks": 1,
        "drums": {"kit": "note-kit-basement", "mode": "pattern", "selected": 0,
            "patterns": [{"slot": 0, "length": 16, "lanes": [{"steps": steps}]}]},
        "bpm": 90, "savedAt": 1});
    fs::write(temp.0.join(FILE_NAME), serde_json::to_vec(&song).unwrap()).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let mut wall = 0.0;
    for _ in 0..20 {
        wall += 0.01;
        s.turn(wall);
    }
    assert!(Persistence::combined_status(&s.records).error.is_none());
    s.host.loop_command(Command::Record).unwrap();
    let mut moved = false;
    for step in 0..2000u32 {
        wall += BLOCK as f64 / 48000.0;
        s.turn(wall);
        if step == 300 {
            // The Sound panel: the first track's pad moves while it records.
            let mut sound = note_core::loop_format::SongSound::default();
            sound.tracks.resize(note_core::config::TRACK_COUNT, Default::default());
            sound.tracks[0].controls = Some(note_core::loop_format::TrackControls {
                instrument: "note-piano".into(),
                values: [("pad_x".to_owned(), 0.3)].into_iter().collect(),
            });
            s.host.loop_command(Command::SetSound(Some(sound))).unwrap();
            moved = true;
        }
        if moved {
            let snap = s.host.snapshot().looper.unwrap();
            let doc = snap.document.as_ref().as_ref().expect("the drums are the song");
            assert_eq!(doc.length, 4.0, "the drums' own length while the take records");
        }
        let status = Persistence::combined_status(&s.records);
        assert!(status.error.is_none(), "step {step}: {status:?}");
    }
    // The change was written, and the file reads back as a song of drums.
    let start = Instant::now();
    loop {
        wall += 0.05;
        s.turn(wall);
        let saved: Value = serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
        if saved["sound"]["tracks"][0]["controls"]["values"]["pad_x"] == 0.3 {
            assert_eq!(saved["length"], 4.0);
            assert!(note_core::loop_format::sanitize_audio(&saved, note_core::config::TRACK_COUNT).is_some());
            break;
        }
        assert!(start.elapsed() < PATIENCE, "the change during the take never saved");
        thread::sleep(Duration::from_millis(5));
    }
    s.close(true);
    // A document the reader refuses is refused in the player's words.
    let mut refused = document(60.0);
    refused.length = 0.0;
    let capture = Capture {
        id: 1,
        key: Key {
            revision: 1,
            tempo: 0,
            mix: 0,
        },
        tempo: 90.0,
        saved_at: 1,
        document: Arc::new(Some(refused)),
        preferences: None,
        mix: None,
    };
    assert_eq!(files::prepare(&capture).unwrap_err(), files::UNSAVABLE);
}
/// A save failure reaches the player (a native alert) in plain words: a
/// message of the player's ("Your song …") as it is, any other named for
/// its record.
#[test]
fn a_save_failure_is_said_in_the_players_words() {
    let temp = Temp::new();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    p.write_failed(files::UNSAVABLE.into());
    let status = Persistence::combined_status(std::slice::from_ref(&p));
    assert_eq!(status.error.as_deref(), Some(files::UNSAVABLE));
    assert_eq!(status.label, "Not saved");
    p.write_failed("No space left on device (os error 28)".into());
    let status = Persistence::combined_status(std::slice::from_ref(&p));
    assert_eq!(
        status.error.as_deref(),
        Some("Song: No space left on device (os error 28)")
    );
    // The next edit tries again, and a save that lands clears it.
    host.loop_command(looper::Command::Load(document(62.0), String::new()))
        .unwrap();
    p.save(&host, 1.0);
    until(&mut p, &mut host, 1.0, |p| !p.pending());
    assert_eq!(p.status().error, None, "{:?}", p.status());
    assert_eq!(saved_midi(&temp), 62.0);
    shutdown(&mut p, &mut host, 2.0);
}

#[test]
fn studio_piano_and_original_piano_keep_separate_saved_positions() {
    let temp = Temp::new();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), include_bytes!("fixtures/drums-piano-settings.json")).unwrap();
    let mut song = data(60.0);
    song["version"] = json!(3);
    song["instruments"] = json!(["note-piano", "note-overtone"]);
    song["sound"] = json!({"tracks": [
        {"controls": {"instrument":"note-piano","values":{"pad_x":0.14,"pad_y":0.86,"k3":0.41}}},
        {"controls": {"instrument":"note-overtone","values":{"pad_x":0.91,"pad_y":0.19,"k3":0.72}}}
    ]});
    fs::write(temp.0.join(FILE_NAME), song.to_string()).unwrap();
    for _ in 0..2 {
        let mut s = SessionStart::new(&temp.0);
        s.settle();
        let ids = s.host.snapshot().looper.unwrap().instrument_ids;
        for (track, id, expected) in [
            (0, "note-piano", (0.14, 0.86, 0.41)),
            (1, "note-overtone", (0.91, 0.19, 0.72)),
        ] {
            assert_eq!(ids[track].as_deref(), Some(id));
            let c = s.host.track_player_controls(track).unwrap();
            assert_eq!((c[0].value, c[1].value, c[4].value), expected);
        }
        s.close(false);
    }
}

#[test]
fn empty_project_remembers_instrument_positions_without_creating_music() {
    use note_native_audio::control::{sound::{SoundAction, SoundTarget}, Choice};
    let temp = Temp::new();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), include_bytes!("fixtures/drums-piano-settings.json")).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let move_controls = |s: &mut SessionStart, values: &[(&str, f64)]| {
        s.host.sound(SoundAction::Controls {
            target: SoundTarget::Track(0),
            values: values.iter().map(|&(k, v)| (k.into(), v)).collect(),
        }).unwrap();
    };
    let piano = Choice::Custom("note-piano".into());
    let bells = Choice::Custom("note-bells".into());
    assert_eq!(s.host.selected_choice(), piano);
    move_controls(&mut s, &[("pad_x", 0.13), ("pad_y", 0.81)]);
    move_controls(&mut s, &[("k1", 0.22), ("k2", 0.37), ("k3", 0.64)]);
    let tuned = s.host.track_player_controls(0).unwrap();
    s.close(false);
    assert!(!temp.0.join(FILE_NAME).exists());

    let mut s = SessionStart::new(&temp.0);
    s.settle();
    assert_eq!(s.host.track_player_controls(0).unwrap(), tuned);
    s.host.select_instrument(bells.clone()).unwrap();
    assert!(s.host.track_player_controls(0).unwrap().iter().all(|c| c.value == c.default));
    move_controls(&mut s, &[("pad_x", 0.91)]);
    let struck = s.host.track_player_controls(0).unwrap();
    s.close(false);

    let mut s = SessionStart::new(&temp.0);
    s.settle();
    assert_eq!(s.host.selected_choice(), bells);
    assert_eq!(s.host.track_player_controls(0).unwrap(), struck);
    s.host.select_instrument(piano).unwrap();
    assert_eq!(s.host.track_player_controls(0).unwrap(), tuned);
    s.close(false);
    assert!(!temp.0.join(FILE_NAME).exists());

    // The same instrument on a recorded track has its own sound, even
    // when the song leaves a knob at the factory setting.
    let mut song = data(60.0);
    song["version"] = json!(3);
    song["instruments"] = json!(["note-piano", "note-piano"]);
    song["sound"] = json!({"tracks":[{"controls":{"instrument":"note-piano","values":{"pad_x":0.44}}},{}]});
    fs::write(temp.0.join(FILE_NAME), song.to_string()).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let own = s.host.track_player_controls(0).unwrap();
    assert_eq!(own[0].value, 0.44);
    assert!(own[1..].iter().all(|c| c.value == c.default));
    move_controls(&mut s, &[("k1", 0.97)]);
    s.host.set_count_in(2).unwrap(); // also write preferences while in this song
    s.close(false);

    // Reopening without that song still gets the original tuning. A reset
    // (the UI sends the knob's default) must stick just like any other move.
    fs::rename(temp.0.join(FILE_NAME), temp.0.join("recorded.json")).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    assert_eq!(s.host.track_player_controls(0).unwrap(), tuned);
    move_controls(&mut s, &[("k1", tuned[2].default)]);
    s.close(false);
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let reset = s.host.track_player_controls(0).unwrap();
    assert_eq!(reset[2].value, tuned[2].default);
    assert_eq!(reset[0].value, tuned[0].value);
    assert_eq!(reset[4].value, tuned[4].value);
    s.close(false);
}

#[test]
fn fresh_launch_and_restart_keep_studio_without_moving_a_knob() {
    use note_native_audio::control::Choice;
    let temp = Temp::new();
    for _ in 0..2 {
        let mut s = SessionStart::new(&temp.0);
        s.settle();
        assert_eq!(s.host.selected_choice().id(), "note-overtone");
        let controls = s.host.track_player_controls(0).unwrap();
        assert_eq!(controls.len(), 5);
        assert!(controls.iter().all(|c| c.value == c.default));
        s.close(false);
        assert!(!temp.0.join(FILE_NAME).exists());
    }
    // A player can still choose the original Piano and keep it on restart.
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    s.host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
    s.close(false);
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    assert_eq!(s.host.selected_choice().id(), "note-piano");
    s.close(false);
}

#[test]
fn blank_launch_upgrades_the_old_rhodes_default_without_revoicing_a_restored_song() {
    use note_native_audio::control::Choice;
    for (saved, song, expected) in [
        ("rhodes", false, "note-overtone"),
        ("piano", false, "note-piano"),
        ("organ", false, "note-organ"),
        ("rhodes", true, "note-electric-piano"),
    ] {
        let temp = Temp::new();
        let prefs = json!({"schemaVersion":5,"instrument":saved,"bpm":133,"countIn":0});
        fs::write(temp.0.join(SETTINGS_FILE_NAME), prefs.to_string()).unwrap();
        if song {
            let mut doc = data(60.0);
            doc["instruments"] = json!(["rhodes", "rhodes"]);
            fs::write(temp.0.join(FILE_NAME), doc.to_string()).unwrap();
        }
        let mut s = SessionStart::new(&temp.0);
        s.settle();
        assert_eq!(s.host.selected_choice(), Choice::Custom(expected.into()), "{saved}, song={song}");
        if !song {
            assert_eq!(s.host.music_settings().bpm, 133.0);
            assert!(s.host.snapshot().looper.unwrap().document.is_none());
        }
        s.close(false);
    }
}

#[test]
fn failed_song_rename_keeps_the_new_edit_for_restore_on_restart() {
    let temp = Temp::new();
    let songs = crate::songs::Songs::open(&temp.0).unwrap();
    let id = songs.current().to_owned();
    let file = files::Files::open(temp.0.clone()).unwrap();
    let old = serde_json::to_vec(&data(60.0)).unwrap();
    let next = serde_json::to_vec(&data(64.0)).unwrap();
    assert_eq!(file.commit(Some(&old), 1).unwrap(), None);
    assert!(songs.version_history(&id).unwrap().is_empty());
    let collision = temp.0.join(format!(".current-loop.{}.2.tmp", std::process::id()));
    fs::create_dir(&collision).unwrap();
    assert!(file.commit(Some(&next), 2).is_err());
    assert!(collision.is_dir());
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), old);
    assert!(crate::songs::history::interrupted(&temp.0));
    drop(file);
    drop(songs);

    let mut reopened = crate::songs::Songs::open(&temp.0).unwrap();
    let (_renderer, mut host) = fixture();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    assert!(p.status().notice.as_deref().is_some_and(|s| s.contains("Version history")));
    let versions = reopened.version_history(&id).unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0]["recovered"], true);
    let token = versions[0]["id"].as_str().unwrap();
    let (copy, _) = reopened.restore_version(&id, "Test", token).unwrap();
    assert_eq!(reopened.read_song(&copy).unwrap(), Some(data(64.0)));
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), old);
    shutdown(&mut p, &mut host, 0.0);
    drop(p);

    let file = files::Files::open(temp.0.clone()).unwrap();
    assert_eq!(file.commit(Some(&next), 3).unwrap(), None);
    assert!(!crate::songs::history::interrupted(&temp.0));
    let versions = reopened.version_history(&id).unwrap();
    assert_eq!(versions.len(), 1, "retry published the pending version once");
    assert_eq!(versions[0]["recovered"], false);
}

#[test]
fn a_running_pass_is_offered_after_a_crash_and_leaves_nothing_behind_otherwise() {
    use looper::Command;
    let kept = |document: &Value| -> Vec<f64> {
        let layers = document["layers"].as_array().unwrap().iter();
        let notes = layers.flat_map(|l| l["notes"].as_array().unwrap().clone());
        notes.map(|n| n["midi"].as_f64().unwrap()).collect()
    };
    for end in ["crash", "stop", "undo", "quit", "discard"] {
        let temp = Temp::new();
        let mut songs = crate::songs::Songs::open(&temp.0).unwrap();
        let id = songs.current().to_owned();
        let (mut renderer, mut host) = fixture();
        host.set_count_in(0).unwrap();
        let mut p = Persistence::start(temp.0.clone(), &host);
        until(&mut p, &mut host, 0.0, |p| !p.reading());
        host.loop_command(Command::Load(document(60.0), String::new()))
            .unwrap();
        p.save(&host, 0.1);
        until(&mut p, &mut host, 0.1, |p| !p.pending());
        let saved = fs::read(temp.0.join(FILE_NAME)).unwrap();
        host.loop_command(Command::Arm(1.0)).unwrap();
        host.loop_command(Command::Record).unwrap();
        // One turn every 0.25 s of the saver's clock, a note every fourth.
        let mut wall = 1.0;
        for turn in 0..40u8 {
            let key = 64 + turn / 4;
            match turn % 4 {
                0 => host.player_on_normalized(key, 0.6).unwrap(),
                2 => host.player_off(key).unwrap(),
                _ => (),
            };
            renderer.output(&mut [0.0; BLOCK * 2], 2, false);
            host.pump(host.now()).unwrap();
            wall += 0.25;
            p.pump(&mut host, wall);
        }
        until(&mut p, &mut host, wall + PASS_EVERY, |p| p.pass.is_some_and(|n| n.1 == 10));
        // The song's own file waits for Stop, as it always has.
        assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), saved);
        assert_eq!(p.written, 1);
        match end {
            "crash" => (),
            "stop" => drop(host.loop_command(Command::Stop(String::new())).unwrap()),
            "undo" => drop(host.loop_command(Command::Undo).unwrap()),
            "discard" => p.discard(),
            _ => p.flush(&host, wall),
        }
        if end == "crash" {
            drop(p);
        } else {
            p.save(&host, wall + 3.0);
            until(&mut p, &mut host, wall + 3.0, |p| !p.pending() && p.pass.is_none());
            shutdown(&mut p, &mut host, wall + 4.0);
            drop(p);
        }
        assert_eq!(crate::songs::history::interrupted(&temp.0), end == "crash");
        let versions = songs.version_history(&id).unwrap();
        let recovered: Vec<_> = versions.iter().filter(|v| v["recovered"] == true).collect();
        let file: Value = serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
        if end != "crash" {
            assert!(recovered.is_empty(), "{end}");
            assert_eq!(kept(&file).len(), if end == "stop" { 11 } else { 1 }, "{end}");
            continue;
        }
        assert_eq!(recovered.len(), 1, "one copy, replaced as the pass grows");
        assert_eq!(kept(&file), [60.0]);
        let token = recovered[0]["id"].as_str().unwrap();
        let (copy, missing) = songs.restore_version(&id, "Test", token).unwrap();
        let notes = kept(&songs.read_song(&copy).unwrap().unwrap());
        assert_eq!(missing, 0);
        assert_eq!(notes[1..], (64..74).map(f64::from).collect::<Vec<_>>());
    }
}

/// A restored one-note song, a knob to turn, and a pass under way on it that
/// holds knob movement and no new note.
fn turning(temp: &Temp) -> (Renderer, Host, Persistence) {
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    fs::write(temp.0.join(FILE_NAME), &bytes).unwrap();
    let (mut renderer, mut host) = fixture();
    host.put_instrument(
        "note-synth",
        include_str!("../../../instrument/suite/note-synth.json"),
    )
    .unwrap();
    host.set_count_in(0).unwrap();
    let mut p = Persistence::start(temp.0.clone(), &host);
    until(&mut p, &mut host, 0.0, |p| !p.reading());
    host.loop_command(looper::Command::SetInstrument(
        0.0,
        Some("note-synth".into()),
    ))
    .unwrap();
    for _ in 0..40 {
        renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        host.pump(host.now()).unwrap();
    }
    host.loop_command(looper::Command::Record).unwrap();
    (renderer, host, p)
}
fn turn(host: &mut Host, renderer: &mut Renderer, value: f64) {
    use note_native_audio::control::sound::{SoundAction, SoundTarget};
    for _ in 0..20 {
        renderer.output(&mut [0.0; BLOCK * 2], 2, false);
        host.pump(host.now()).unwrap();
    }
    host.sound(SoundAction::Controls {
        target: SoundTarget::Track(0),
        values: vec![("k1".into(), value)],
    })
    .unwrap();
}

#[test]
fn a_pass_of_knob_movement_survives_a_crash() {
    let temp = Temp::new();
    let songs = crate::songs::Songs::open(&temp.0).unwrap();
    let id = songs.current().to_owned();
    let mut songs = songs;
    let (mut renderer, mut host, mut p) = turning(&temp);
    p.save(&host, 0.5);
    until(&mut p, &mut host, 0.5, |p| !p.pending());
    let saved = fs::read(temp.0.join(FILE_NAME)).unwrap();
    for k in 1..6 {
        turn(&mut host, &mut renderer, f64::from(k) * 0.15);
    }
    assert!(host.pass_movement() > 0);
    until(&mut p, &mut host, 1.0 + PASS_EVERY, |p| {
        p.pass.is_some_and(|n| n.3 > 0)
    });
    drop(p);
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), saved);
    let versions = songs.version_history(&id).unwrap();
    let recovered: Vec<_> = versions.iter().filter(|v| v["recovered"] == true).collect();
    assert_eq!(recovered.len(), 1);
    let token = recovered[0]["id"].as_str().unwrap();
    let (copy, _) = songs.restore_version(&id, "Test", token).unwrap();
    let document = songs.read_song(&copy).unwrap().unwrap();
    assert_eq!(document["version"], 9);
    assert!(!document["layers"][0]["moves"][0]["points"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(document["layers"][0]["notes"].as_array().unwrap().len(), 1);
}

#[test]
fn a_failed_save_of_a_take_with_movement_keeps_the_song_and_retries() {
    let temp = Temp::new();
    let (mut renderer, mut host, mut p) = turning(&temp);
    for k in 1..6 {
        turn(&mut host, &mut renderer, f64::from(k) * 0.15);
    }
    until(&mut p, &mut host, 0.5, |p| !p.pending());
    let saved = fs::read(temp.0.join(FILE_NAME)).unwrap();
    // Every temporary file the next writes would use is in the way.
    for n in p.written + 1..p.written + 8 {
        let _ = fs::create_dir(
            temp.0
                .join(format!(".current-loop.{}.{n}.tmp", std::process::id())),
        );
    }
    host.loop_command(looper::Command::Stop(String::new()))
        .unwrap();
    p.pump(&mut host, 2.0);
    p.pump(&mut host, 2.5);
    until(&mut p, &mut host, 3.0, |p| {
        !p.pending() || p.write_error.is_some()
    });
    assert!(p.write_error.is_some(), "{:?}", p.status());
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), saved);
    for entry in fs::read_dir(&temp.0).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() && path.to_string_lossy().ends_with(".tmp") {
            fs::remove_dir(path).unwrap();
        }
    }
    p.retry(4.0);
    until(&mut p, &mut host, 4.0, |p| {
        !p.pending() && p.write_error.is_none()
    });
    let stored: Value = serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(stored["version"], 9, "{stored}");
    assert!(stored.to_string().contains("\"moves\""));
    shutdown(&mut p, &mut host, 5.0);
}

#[cfg(unix)]
#[test]
fn history_folder_failure_does_not_prevent_primary_save_or_follow_links() {
    let temp = Temp::new();
    let _songs = crate::songs::Songs::open(&temp.0).unwrap();
    let file = files::Files::open(temp.0.clone()).unwrap();
    let unrelated = temp.0.join("other");
    fs::create_dir(&unrelated).unwrap();
    std::os::unix::fs::symlink(&unrelated, temp.0.join("songs/history")).unwrap();
    let bytes = serde_json::to_vec(&data(60.0)).unwrap();
    let notice = file.commit(Some(&bytes), 1).unwrap().unwrap();
    assert!(notice.contains("Version history"));
    assert_eq!(fs::read(temp.0.join(FILE_NAME)).unwrap(), bytes);
    assert_eq!(fs::read_dir(unrelated).unwrap().count(), 0);
}

#[test]
fn duplicate_track_captures_pending_sound_and_separate_mixer_settings() {
    use looper::{Command, Response};
    use note_native_audio::control::sound::{SoundAction, SoundTarget};
    use note_core::mixer::Key;
    let temp = Temp::new();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), include_bytes!("fixtures/drums-piano-settings.json")).unwrap();
    let mut song = data(60.0);
    song["instruments"] = json!(["note-piano", "note-piano"]);
    fs::write(temp.0.join(FILE_NAME), song.to_string()).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    s.turn(0.1);
    let tune = |s: &mut SessionStart, t, v| {
        s.host.sound(SoundAction::Controls {
            target: SoundTarget::Track(t),
            values: vec![("pad_x".into(), v)],
        }).unwrap();
    };
    s.host.set_mixer(0, Key::Pan, 0.35).unwrap();
    tune(&mut s, 0, 0.13);
    let copy = Command::DuplicateTrack { track: 0, content: true };
    assert!(matches!(s.host.loop_command(copy).unwrap(), Response::Bool(true)));
    s.turn(0.2);
    let tuned = s.host.track_player_controls(0).unwrap();
    assert_eq!(tuned[0].value, 0.13);
    assert_eq!(s.host.track_player_controls(2).unwrap(), tuned);
    let mixer = s.host.music_settings().mixer;
    assert_eq!(mixer.strips()[0], mixer.strips()[2]);
    s.host.loop_command(Command::Undo).unwrap();
    s.turn(0.3);
    assert_eq!(s.host.snapshot().looper.unwrap().state.tracks_in_use, Some(2));
    s.host.loop_command(Command::Redo).unwrap();
    s.turn(0.4);
    assert_eq!(s.host.music_settings().mixer, mixer);
    assert_eq!(s.host.track_player_controls(2).unwrap(), tuned);
    tune(&mut s, 2, 0.84);
    assert_eq!(s.host.track_player_controls(0).unwrap(), tuned);
    assert_eq!(s.host.track_player_controls(2).unwrap()[0].value, 0.84);
    // The desktop releases the player before flushing persistence on quit.
    s.host.release_player().unwrap();
    s.close(false);
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    s.turn(0.1);
    assert_eq!(s.host.track_player_controls(0).unwrap(), tuned);
    assert_eq!(s.host.track_player_controls(2).unwrap()[0].value, 0.84);
    s.close(false);
}

#[test]
fn empty_track_copy_keeps_the_pad_position_and_can_be_undone() {
    use looper::{Command, Response};
    use note_native_audio::control::sound::{SoundAction, SoundTarget};
    let temp = Temp::new();
    fs::write(temp.0.join(SETTINGS_FILE_NAME), include_bytes!("fixtures/drums-piano-settings.json")).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    s.host.sound(SoundAction::Controls {
        target: SoundTarget::Track(0),
        values: vec![("pad_x".into(), 0.16), ("k1".into(), 0.46)],
    }).unwrap();
    let tuned = s.host.track_player_controls(0).unwrap();
    let copy = Command::DuplicateTrack { track: 0, content: false };
    assert!(matches!(s.host.loop_command(copy).unwrap(), Response::Bool(true)));
    s.turn(0.1);
    s.host.loop_command(Command::Arm(1.0)).unwrap();
    s.turn(0.2);
    assert_eq!(s.host.track_player_controls(1).unwrap(), tuned);
    s.host.loop_command(Command::Undo).unwrap();
    s.turn(0.3);
    assert_eq!(s.host.snapshot().looper.unwrap().state.tracks_in_use, Some(1));
    assert_eq!(s.host.track_player_controls(0).unwrap(), tuned);
    s.close(false);
    assert!(!temp.0.join(FILE_NAME).exists());
}

/// Reproduce an actual quit, including the preferences and song written by
/// the two persistence workers. The last edited part need not be track 1.
#[test]
fn a_cold_open_keeps_the_song_mix_on_both_instruments_and_the_next_save() {
    use note_core::mixer::Key;
    use note_native_audio::control::SoundSettings;
    let temp = Temp::new();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let mut doc = document(60.0);
    doc.instruments = vec![Some("note-bass".into()), Some("note-piano".into())];
    doc.tracks = Some(2);
    s.host
        .loop_command(looper::Command::Load(doc, String::new()))
        .unwrap();
    let select = |s: &mut SessionStart, track: usize, id: &str| {
        s.host
            .loop_command(looper::Command::Arm(track as f64))
            .unwrap();
        s.host.settle_selection().unwrap();
        assert_eq!(s.host.selected_choice().id(), id);
    };
    let bass = SoundSettings {
        attack: 0.31,
        release: 1.21,
        brightness: 0.62,
        reverb: 0.14,
        volume: 0.55,
    };
    let piano = SoundSettings {
        attack: 0.07,
        release: 0.95,
        brightness: 0.81,
        reverb: 0.41,
        volume: 0.37,
    };
    select(&mut s, 0, "note-bass");
    s.host.edit_song_mix(|h| h.set_sound(bass)).unwrap();
    select(&mut s, 1, "note-piano");
    s.host.edit_song_mix(|h| h.set_sound(piano)).unwrap();
    s.host
        .edit_song_mix(|h| h.set_mixer(0, Key::Pan, 0.375))
        .unwrap();
    s.host.set_count_in(2).unwrap();
    s.close(false);
    let read =
        || -> Value { serde_json::from_slice(&fs::read(temp.0.join(FILE_NAME)).unwrap()).unwrap() };
    let saved = read();
    let sounds = &saved["mix"]["sounds"];
    assert_eq!(sounds["note-bass"]["attackMs"], 310.0);
    assert_eq!(sounds["note-piano"]["attackMs"], 70.0);
    for _ in 0..2 {
        let mut s = SessionStart::new(&temp.0);
        s.settle();
        assert_eq!(s.host.music_settings().count_in, 2);
        let mix = s.host.song_mix().to_value();
        for id in ["note-bass", "note-piano"] {
            assert_eq!(mix["sounds"][id], sounds[id], "{id} on reopening");
        }
        assert_eq!(mix["mixer"]["track0"]["pan"], 0.375);
        for (track, id) in [(0, "note-bass"), (1, "note-piano")] {
            select(&mut s, track, id);
            assert_eq!(
                s.host.song_mix().to_value()["sound"]["attackMs"],
                sounds[id]["attackMs"]
            );
        }
        s.host
            .edit_song_mix(|h| h.set_mixer(0, Key::Level, -3.0))
            .unwrap();
        s.close(false);
        let again = read();
        assert_eq!(again["mix"]["mixer"]["track0"]["level"], -3.0);
        for id in ["note-bass", "note-piano"] {
            assert_eq!(
                again["mix"]["sounds"][id], sounds[id],
                "{id} after a fader edit"
            );
        }
    }
}

#[test]
fn song_preferences_keep_the_last_committed_empty_selection_in_the_same_session() {
    use note_native_audio::control::Choice;
    for failed_edit in [false, true] {
        let temp = Temp::new();
        let path = temp.0.join(SETTINGS_FILE_NAME);
        let base = json!({
            "schemaVersion": 5, "instrument": "piano", "positionInstrument": "note-piano",
            "countIn": 0, "futureControl": {"keep": true}
        });
        fs::write(&path, base.to_string()).unwrap();
        let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
        let mut s = SessionStart::new(&temp.0);
        s.settle();
        assert_eq!(s.host.selected_choice().id(), "note-piano");

        // The player chose Bells without moving a knob. Let the first save
        // finish, then open music without an intervening restart.
        let prefs = &mut s.records[0];
        s.host.select_instrument(Choice::Custom("note-bells".into())).unwrap();
        prefs.save(&s.host, 0.1);
        until(prefs, &mut s.host, 0.1, |p| !p.pending());
        assert_eq!(read()["positionInstrument"], "note-bells");
        if failed_edit {
            // A later choice whose staged file failed must not become the
            // basis of the next unrelated save.
            let collision = temp.0.join(format!(".settings.{}.2.tmp", std::process::id()));
            fs::create_dir(&collision).unwrap();
            s.host.select_instrument(Choice::Custom("note-bass".into())).unwrap();
            prefs.save(&s.host, 0.2);
            until(prefs, &mut s.host, 0.2, |p| !p.pending());
            assert!(prefs.write_error.is_some());
            assert_eq!(read()["positionInstrument"], "note-bells");
        }
        s.host.loop_command(looper::Command::Load(document(60.0), String::new())).unwrap();
        assert!(!Persistence::looper_free(&s.host));
        s.host.set_count_in(2).unwrap();
        s.close(false);
        let saved = read();
        assert_eq!(saved["countIn"], 2);
        assert_eq!(saved["futureControl"], base["futureControl"]);
        assert_eq!(saved["positionInstrument"], "note-bells");

        fs::rename(temp.0.join(FILE_NAME), temp.0.join("recorded.json")).unwrap();
        let mut restarted = SessionStart::new(&temp.0);
        restarted.settle();
        assert_eq!(restarted.host.selected_choice().id(), "note-bells");
        restarted.close(false);
    }
}

/// Mixer/sound recall belongs to the song, count-in belongs to this Mac.
/// A partial mix must leave unspecified settings intact. A startup restore
/// must not signal that the player chose Open, nor dirty the song.
#[test]
fn a_cold_open_resolves_partial_mix_over_preferences_without_an_open_event() {
    let temp = Temp::new();
    let prefs = json!({
        "schemaVersion": 5, "instrument": "piano", "bpm": 113, "countIn": 2,
        "mixer":{"track0":{"level":-3.0,"pan":0.25,"low":0.0,"mid":0.0,"high":0.0}},
        "metronomeVolume": 21
    });
    fs::write(temp.0.join(SETTINGS_FILE_NAME), prefs.to_string()).unwrap();
    let mut song = data(64.0);
    song["version"] = json!(3);
    song["tracks"] = json!(2);
    song["instruments"] = json!(["note-overtone", "note-pocket-bass"]);
    let scene = json!({"id":"shimmer"});
    song["mix"] = json!({
        "mixer": {"track0": {"level": -9.5,"pan": -0.3,"low":0.0,"mid":0.0,"high":0.0}},
        "scene":scene, "organ":{"rotary":"fast"},
        "sounds":{
            "note-overtone-ii":{"attackMs":185,"brightness":3800},
            "note-pocket-bass":{"attackMs":128},
            "unused-instrument":{"attackMs":199}
        }
    });
    fs::write(temp.0.join(FILE_NAME), song.to_string()).unwrap();
    let mut s = SessionStart::new(&temp.0);
    s.settle();
    let mix = s.host.song_mix().to_value();
    assert_eq!(s.host.music_settings().count_in, 2);
    assert_eq!(s.host.music_settings().metronome_volume, 21);
    assert_eq!(s.host.music_settings().bpm, 120.0);
    assert_eq!(mix["mixer"]["track0"]["level"], -9.5);
    assert_eq!(mix["mixer"]["track0"]["pan"], -0.3);
    assert_eq!(mix["organ"]["rotary"], "fast");
    assert_eq!(mix["sounds"]["note-overtone"]["attackMs"], 185.0);
    assert_eq!(mix["sounds"]["note-pocket-bass"]["attackMs"], 128.0);
    assert!(mix["sounds"].get("unused-instrument").is_none());
    assert_eq!(mix["scene"], scene);
    assert_eq!(s.host.snapshot().song_scene_opened, 0);
    assert_eq!(s.host.song_mix_edits(), 0);
    s.close(false);
    assert_eq!(
        fs::read_to_string(temp.0.join(FILE_NAME)).unwrap(),
        song.to_string()
    );
}
