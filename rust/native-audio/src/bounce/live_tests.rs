//! The export against the live session as the app builds it
//! (`native-window::session::run`): a host on the app's instrument set, the
//! library attached (the stock suite installs), the player's saved
//! preferences restored, the suite taking over the old selection, the song
//! opened through the loop loader's path, time passing as it does in the
//! app, either track armed. The song it captures ([`Song::from_session`]),
//! or a saved song read from its file ([`Song::from_saved`]), must bounce
//! what that session plays, whichever track the player has armed (how a
//! song sounds never depends on it: `Host::track_plays`).
use super::prepare::{CAPTURE_SECONDS, READY_TIMEOUT};
use super::render::pull_frames;
use super::*;
use crate::control::{Choice, Host, Instruments, LoopLoadGuard};
use crate::library;
use crate::render::{Renderer, SeededEntropy};
use note_core::loop_format;
use note_core::looper::{self, Command};
use note_core::music_settings::MusicSettings;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const RATE: u32 = 48000;

/// The owner's preferences file (schema 5, from before the suite: the old
/// "piano" selection and its legacy sound fields).
pub(super) fn owner_preferences() -> Value {
    json!({
        "schemaVersion": 5, "instrument": "piano", "bpm": 114.0, "countIn": 1,
        "accompanimentVolume": 1.5, "metronomeOn": false, "organRegistration": "jazz",
        "organChorus": "off", "rotary": "slow",
        "mixer": {
            "track0": {"level": -4.5, "pan": -0.05, "low": 0.0, "mid": 0.0, "high": -1.5},
            "track1": {"level": -3.2, "pan": 0.17, "low": -1.0, "mid": 0.0, "high": 0.0},
            "master": {"level": 3.1, "low": 1.5, "mid": -1.5, "high": -1.5}
        },
        "attackMs": 5.0, "releaseMs": 1400.0, "brightness": 6200.0, "reverb": 0.08, "volume": 0.71,
        "instrumentSounds": {
            "piano": {"attackMs": 1.0, "releaseMs": 50.0, "brightness": 6200.0, "reverb": 0.15},
            "organ": {"attackMs": 8.0, "releaseMs": 900.0, "brightness": 6200.0, "reverb": 0.58},
            "rhodes": {"attackMs": 16.0, "releaseMs": 700.0, "brightness": 8500.0, "reverb": 0.35}
        },
        "loopPlayback": true
    })
}

/// Two tracks of the stock Piano an octave and more apart, each at its own
/// pad and knobs (track 1 a felt piano through some tape in a big room,
/// track 0 an open lid, no tape, a small room): the shape of the owner's
/// "Song Nov 7 · 2". `instruments` names each track's instrument. (Tape
/// stays low: its hiss is host noise, which a session and a bounce draw
/// differently, and these renders are compared sample for sample.)
pub(super) fn two_piano_song(instruments: [&str; 2]) -> Value {
    let mut low = Vec::new();
    let mut high = Vec::new();
    for (i, midi) in [36, 43, 40, 45].iter().enumerate() {
        low.push(json!({"id": i + 1, "beat": i, "duration": 0.9, "midi": midi, "velocity": 0.7}));
        high.push(json!({"id": i + 11, "beat": i as f64 + 0.5, "duration": 0.4, "midi": midi + 31, "velocity": 0.6}));
    }
    json!({
        "version": 3, "length": 4.0, "bpm": 114.0,
        "muted": [false, false], "soloed": [false, false], "quantize": [0.0, 0.0],
        "instruments": instruments,
        "layers": [
            {"track": 1.0, "span": [0.0, 4.0], "notes": low},
            {"track": 0.0, "span": [0.0, 4.0], "notes": high}
        ],
        "sound": {"tracks": [
            {"controls": {"instrument": "note-piano", "values": {"k1": 0.6, "k2": 0.2, "k3": 0.0, "pad_x": 0.95, "pad_y": 0.0}}},
            {"controls": {"instrument": "note-piano", "values": {"k1": 0.37, "k2": 0.475, "k3": 0.3, "pad_x": 0.17, "pad_y": 1.0}}}
        ]}
    })
}

pub(super) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-live-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("audio")).unwrap();
    dir
}

/// A live session and what owns it beside the host.
pub(super) struct Live {
    pub(super) bounce: Bounce,
    pub(super) library: library::Library,
    pub(super) instruments: Instruments,
}
impl Live {
    /// One turn of the session loop with the clock still (preparation).
    fn settle(&mut self) {
        self.bounce.renderer.service();
        self.library.pump(&mut self.bounce.host);
        self.bounce
            .host
            .pump(self.bounce.frame as f64 / f64::from(RATE))
            .unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    /// Time passes as in the app: the device renders, the session pumps.
    pub(super) fn run(&mut self, seconds: f64) {
        let end = self.bounce.frame + (seconds * f64::from(RATE)) as u64;
        while self.bounce.frame < end {
            self.library.pump(&mut self.bounce.host);
            self.bounce.pull(512).unwrap();
        }
    }
}

/// The app's session with `preferences` restored and the suite in, then
/// `song` opened through the loop loader's path, track `armed` armed.
pub(super) fn live_session(dir: &Path, preferences: &Value, song: &Value, armed: usize) -> Live {
    // A device's noise, but the same every run (not the bounce's seed).
    let _entropy = SeededEntropy::enter(0x6c69_7665);
    let set = Instruments::new();
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let tracks = renderer.take_tracks().unwrap();
    let mut host =
        Host::interactive_with_instruments(port, RATE, Some(CAPTURE_SECONDS), set.clone()).unwrap();
    host.attach_audio_tracks(tracks).unwrap();
    host.set_audio_directory(dir.join("audio")).unwrap();
    let saved = MusicSettings::read(preferences, &host.music_settings()).unwrap();
    host.restore_music_settings(saved).unwrap();
    let mut library = library::Library::start(
        library::Paths::at(dir),
        library::Budget::DEFAULT,
        library::Timing::default(),
    )
    .unwrap();
    library.attach(RATE);
    host.enable_suite_adoption();
    let mut live = Live {
        bounce: Bounce {
            renderer,
            host: Box::new(host),
            rate: RATE,
            frame: 0,
            beats: 0.0,
            from_beat: None,
            cap_seconds: TAIL_CAP_SECONDS,
            tempo: 120.0,
            output: vec![0.0; pull_frames(RATE) * 2],
            _takes: None,
            missing: Vec::new(),
            stop: None,
            film: None,
        },
        library,
        instruments: set,
    };
    let started = Instant::now();
    // The library's own folders (a test's library instruments), listed.
    let folders: Vec<String> = fs::read_dir(dir.join("instruments"))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    // The suite is in (parked until used); what is used is bound.
    while !(note_instrument::SUITE
        .iter()
        .all(|(id, _)| live.bounce.host.instruments().has(id))
        && folders.iter().all(|id| live.bounce.host.instruments().has(id))
        && live.bounce.host.used_instruments_bound())
    {
        live.settle();
        assert!(
            started.elapsed() < READY_TIMEOUT,
            "the suite did not install"
        );
    }
    live.run(0.5);
    assert_eq!(
        live.bounce.host.selected_choice(),
        Choice::Custom("note-piano".into()),
        "the old Piano selection opens on the stock Piano"
    );
    // Open the song as `loop_load::Prepared::read` and `Loader` do.
    let tempo = song["bpm"].as_f64().unwrap();
    let mut document: looper::Document =
        loop_format::sanitize_audio(song, note_core::config::TRACK_COUNT)
            .unwrap()
            .into();
    let selection = live.bounce.host.selected_choice();
    let keys =
        Host::loop_load_sample_keys(&mut document, &selection, RATE, &live.instruments).unwrap();
    let preparation = live.bounce.host.prepare_piano_samples(&keys).unwrap();
    while !live
        .bounce
        .host
        .piano_preparation_ready(preparation)
        .unwrap()
    {
        live.settle();
    }
    let view = live.bounce.host.snapshot().looper.unwrap();
    let guard = LoopLoadGuard {
        revision: view.revision,
        settings_revision: live.bounce.host.settings_revision(),
    };
    live.bounce.beats = document.length;
    live.bounce.tempo = tempo;
    live.bounce
        .host
        .replace_loop_document(document, tempo, guard)
        .unwrap();
    live.bounce
        .host
        .cancel_piano_preparation(preparation)
        .unwrap();
    // The player works on their own track; the song plays through once.
    live.bounce
        .host
        .loop_command(Command::Arm(armed as f64))
        .unwrap();
    live.bounce
        .host
        .loop_command(Command::SetLoop(false))
        .unwrap();
    live.bounce.host.loop_command(Command::Locate(0.0)).unwrap();
    // The song's own instruments bind (a library instrument loads on use).
    while !live.bounce.host.used_instruments_bound() {
        live.settle();
        assert!(started.elapsed() < READY_TIMEOUT, "the song's instruments did not bind");
    }
    live.run(0.5);
    live
}

/// Each track's instrument and its compiled family, as `host` plays it.
fn resolved(host: &mut Host) -> Vec<(String, String)> {
    // The tracks the song uses (the engine's others play nothing).
    let in_use = host
        .snapshot()
        .looper
        .and_then(|v| v.state.tracks_in_use)
        .unwrap_or(note_core::config::TRACK_COUNT);
    (0..in_use)
        .map(|t| {
            let choice = host.track_instrument(t).unwrap();
            let family = match &choice {
                Choice::Custom(id) => host
                    .instruments()
                    .read(|set| {
                        set.custom(id)
                            .map(|c| format!("{:?}", c.compiled().family()))
                    })
                    .unwrap_or_else(|| "missing (plays the fallback)".into()),
                Choice::Builtin(kind) => format!("built-in {}", kind.id()),
            };
            (choice.id().to_owned(), family)
        })
        .collect()
}

pub(super) fn render_all(bounce: Bounce) -> (Vec<[f32; 2]>, Rendered) {
    let mut out = Vec::new();
    let rendered = bounce
        .render(
            &mut |f| {
                out.extend_from_slice(f);
                Ok(())
            },
            &mut |_| {},
        )
        .unwrap();
    (out, rendered)
}

/// Octave bands (63 Hz to 8 kHz): each band's energy in dB, over the
/// song's own frames and over its tail. The session's chains run free
/// (tape wow and drift, the room's modulation), so a bounce matches a
/// session in its balance, not sample for sample.
pub(super) const BANDS: [f64; 8] = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
pub(super) fn bands(frames: &[[f32; 2]]) -> Vec<f64> {
    BANDS
        .iter()
        .map(|&hz| {
            // RBJ band-pass, one octave wide (constant 0 dB peak gain).
            let w = std::f64::consts::TAU * hz / f64::from(RATE);
            let alpha = w.sin() * (std::f64::consts::LN_2 / 2.0 * w / w.sin()).sinh();
            let a0 = 1.0 + alpha;
            let (b0, b2) = (alpha / a0, -alpha / a0);
            let (a1, a2) = (-2.0 * w.cos() / a0, (1.0 - alpha) / a0);
            let mut sum = 0.0;
            for c in 0..2 {
                let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
                for f in frames {
                    let x = f64::from(f[c]);
                    let y = b0 * x + b2 * x2 - a1 * y1 - a2 * y2;
                    (x2, x1, y2, y1) = (x1, x, y1, y);
                    sum += y * y;
                }
            }
            10.0 * (sum / (2 * frames.len().max(1)) as f64 + 1e-20).log10()
        })
        .collect()
}
/// The largest band difference (dB) between two renders over the song and
/// over the tail; the tails' lengths must agree within half a second.
pub(super) fn compare(
    label: &str,
    played: &[[f32; 2]],
    exported: &[[f32; 2]],
    song: usize,
) -> (f64, f64) {
    compare_tails(label, played, exported, song, 0.5)
}
/// [`compare`] with the tails' lengths agreeing within `tails` seconds.
pub(super) fn compare_tails(
    label: &str,
    played: &[[f32; 2]],
    exported: &[[f32; 2]],
    song: usize,
    tails: f64,
) -> (f64, f64) {
    let tail = |f: &[[f32; 2]]| (f.len().saturating_sub(song)) as f64 / f64::from(RATE);
    let mut worst = [0f64; 2];
    for (i, (part, a, b)) in [
        ("song", &played[..song], &exported[..song]),
        ("tail", &played[song..], &exported[song..]),
    ]
    .into_iter()
    .enumerate()
    {
        let (a, b) = (bands(a), bands(b));
        let diff: Vec<f64> = a.iter().zip(&b).map(|(x, y)| y - x).collect();
        println!(
            "{label} {part}: session {:?} dB; export - session {:?}",
            a.iter().map(|x| x.round()).collect::<Vec<_>>(),
            diff.iter()
                .map(|x| (x * 10.0).round() / 10.0)
                .collect::<Vec<_>>()
        );
        // Bands far under the music (under -80 dB) do not count.
        for ((x, y), d) in a.iter().zip(&b).zip(&diff) {
            if x.max(*y) > -80.0 {
                worst[i] = worst[i].max(d.abs());
            }
        }
    }
    println!(
        "{label}: tails {:.2} s (session) and {:.2} s (export); worst band {:.2} dB (song), {:.2} dB (tail)",
        tail(played),
        tail(exported),
        worst[0],
        worst[1]
    );
    assert!(
        (tail(played) - tail(exported)).abs() < tails,
        "{label}: the export's tail is {:.2} s, the session's {:.2} s",
        tail(exported),
        tail(played)
    );
    (worst[0], worst[1])
}

/// A session's export setup, as `desktop_export` builds it.
pub(super) fn export_setup(live: &Live, dir: &Path) -> Setup {
    Setup {
        rate: RATE,
        instruments: live.instruments.clone(),
        library: Some(library::Paths::at(dir)),
        takes: Some(dir.join("audio")),
        clip_budget: None,
    }
}

/// The owner's report: "the piano sounds good in app and very cheap synth
/// in export". Two tracks on the stock Piano shared its bus, and its chain
/// (tape, room, glue) played at the armed track's knobs: the session had
/// the player's track armed, the bounce track 0, so the export put the
/// whole song through the other track's tape and room. Each track now
/// plays its own chain, so the export is the session whichever track is
/// armed.
#[test]
fn an_open_song_exports_as_the_session_plays_it() {
    for armed in 0..2 {
        an_open_song_exports_as_the_session_plays_it_armed(armed);
    }
}
fn an_open_song_exports_as_the_session_plays_it_armed(armed: usize) {
    let dir = scratch("open");
    let song = two_piano_song(["note-piano", "note-piano"]);
    let mut live = live_session(&dir, &owner_preferences(), &song, armed);
    let view = live.bounce.host.snapshot().looper.unwrap();
    assert_eq!(view.state.armed, armed);
    let exported = Song::from_session(
        &view,
        live.bounce.host.music_settings(),
        live.bounce.host.selected_choice(),
    )
    .unwrap();
    let mut export = Bounce::prepare(exported, &export_setup(&live, &dir)).unwrap();
    let heard = resolved(&mut live.bounce.host);
    assert_eq!(heard, resolved(&mut export.host), "each track's instrument");
    for (id, family) in &heard {
        assert_eq!((id.as_str(), family.as_str()), ("note-piano", "Resonator"));
    }
    for t in 0..2 {
        assert_eq!(
            live.bounce.host.track_player_controls(t).unwrap(),
            export.host.track_player_controls(t).unwrap(),
            "track {t}'s pad and knobs"
        );
    }
    let (exported, rendered) = render_all(export);
    let Live {
        bounce, library, ..
    } = live;
    let (played, _) = render_all(bounce);
    drop(library);
    let (song, tail) = compare(
        &format!("open song, track {armed} armed"),
        &played,
        &exported,
        rendered.song_frames as usize,
    );
    // Measured: 0.2 dB and 1.5 dB (the room's free-running modulation);
    // before, the song 2.5 dB and the tail 10.7 dB (0.8 s of tail, not 6).
    assert!(
        song < 0.5,
        "the song's balance differs from the session's by {song:.2} dB"
    );
    assert!(
        tail < 3.0,
        "the tail's balance differs from the session's by {tail:.2} dB"
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A song exported from its file (not open) bounces as it would play
/// opened in the session: the same instruments, controls and chain.
#[test]
fn a_saved_song_exports_as_the_session_would_play_it() {
    for armed in 0..2 {
        a_saved_song_exports_as_the_session_would_play_it_armed(armed);
    }
}
fn a_saved_song_exports_as_the_session_would_play_it_armed(armed: usize) {
    let dir = scratch("saved");
    let song = two_piano_song(["note-piano", "note-piano"]);
    let live = live_session(&dir, &owner_preferences(), &song, armed);
    let view = live.bounce.host.snapshot().looper.unwrap();
    let exported = Song::from_saved(
        &song,
        &view,
        live.bounce.host.music_settings(),
        live.bounce.host.selected_choice(),
    )
    .unwrap();
    let export = Bounce::prepare(exported, &export_setup(&live, &dir)).unwrap();
    let (exported, rendered) = render_all(export);
    let Live {
        bounce, library, ..
    } = live;
    let (played, _) = render_all(bounce);
    drop(library);
    let (song, tail) = compare(
        &format!("saved song, track {armed} armed"),
        &played,
        &exported,
        rendered.song_frames as usize,
    );
    // Measured: 0.2 dB and 1.5 dB (the room's free-running modulation);
    // before, the song 2.5 dB and the tail 10.7 dB (0.8 s of tail, not 6).
    assert!(
        song < 0.5,
        "the song's balance differs from the session's by {song:.2} dB"
    );
    assert!(
        tail < 3.0,
        "the tail's balance differs from the session's by {tail:.2} dB"
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A file whose track names one instrument while its stored pad and knobs
/// were set on another (the owner's `song-1a1b489f474-1.json`: track 0 the
/// Organ, its controls the Piano's). The instrument list owns what a track
/// plays; controls belong to the instrument they were set on and wait
/// unused. The session and the export resolve it alike: the Organ, at its
/// resting position.
#[test]
fn a_track_whose_controls_name_another_instrument_exports_as_the_session_plays_it() {
    let dir = scratch("mismatch");
    let song = two_piano_song(["note-organ", "note-piano"]);
    let mut live = live_session(&dir, &owner_preferences(), &song, 1);
    let view = live.bounce.host.snapshot().looper.unwrap();
    let stored = view.document.as_ref().clone().unwrap().sound.unwrap();
    assert_eq!(
        stored.tracks[0].controls.as_ref().unwrap().instrument,
        "note-piano",
        "the file's controls stay as they were saved"
    );
    let exported = Song::from_session(
        &view,
        live.bounce.host.music_settings(),
        live.bounce.host.selected_choice(),
    )
    .unwrap();
    let mut export = Bounce::prepare(exported, &export_setup(&live, &dir)).unwrap();
    let heard = resolved(&mut live.bounce.host);
    assert_eq!(heard, resolved(&mut export.host));
    assert_eq!(heard[0].0, "note-organ");
    let organ = live.bounce.host.track_player_controls(0).unwrap();
    assert!(
        organ.iter().all(|c| c.value == c.default),
        "the Organ at rest"
    );
    assert_eq!(organ, export.host.track_player_controls(0).unwrap());
    let (exported, rendered) = render_all(export);
    let Live {
        bounce, library, ..
    } = live;
    let (played, _) = render_all(bounce);
    drop(library);
    let (song, tail) = compare(
        "mismatched controls",
        &played,
        &exported,
        rendered.song_frames as usize,
    );
    // The Organ's rotary runs free too: measured 0.9 dB and 2.4 dB.
    assert!(
        song < 1.5,
        "the song's balance differs from the session's by {song:.2} dB"
    );
    assert!(
        tail < 3.5,
        "the tail's balance differs from the session's by {tail:.2} dB"
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A song on two library pianos (copies of the stock Piano's definition
/// under their own ids, each with its own hammer, felt and pad and knobs,
/// as the owner's assistant builds one): the export loads them from the
/// library folder and bounces what the session plays, within the stock
/// Piano's own tolerances (`an_open_song_exports_as_the_session_plays_it`).
#[test]
fn a_song_on_library_pianos_exports_as_the_session_plays_it() {
    let dir = scratch("library-pianos");
    for (id, hardness, felt) in [("lib-grand-a", 0.8, 0.0), ("lib-grand-b", -0.6, 0.4)] {
        let mut doc: Value = serde_json::from_str(note_instrument::suite("note-piano").unwrap()).unwrap();
        doc["id"] = json!(id);
        doc["name"] = json!(id);
        doc["voice"]["sources"][0]["hardness"] = json!(hardness);
        doc["voice"]["sources"][0]["felt"] = json!(felt);
        let folder = dir.join("instruments").join(id);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("definition.json"), serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    }
    let mut song = two_piano_song(["lib-grand-a", "lib-grand-b"]);
    song["sound"]["tracks"][0]["controls"]["instrument"] = json!("lib-grand-a");
    song["sound"]["tracks"][1]["controls"]["instrument"] = json!("lib-grand-b");
    let mut live = live_session(&dir, &owner_preferences(), &song, 0);
    let view = live.bounce.host.snapshot().looper.unwrap();
    let exported = Song::from_session(
        &view,
        live.bounce.host.music_settings(),
        live.bounce.host.selected_choice(),
    )
    .unwrap();
    let mut export = Bounce::prepare(exported, &export_setup(&live, &dir)).unwrap();
    let heard = resolved(&mut live.bounce.host);
    assert_eq!(
        heard,
        [("lib-grand-a".to_owned(), "Resonator".to_owned()), ("lib-grand-b".to_owned(), "Resonator".to_owned())]
    );
    assert_eq!(heard, resolved(&mut export.host), "each track's instrument");
    for t in 0..2 {
        assert_eq!(
            live.bounce.host.track_player_controls(t).unwrap(),
            export.host.track_player_controls(t).unwrap(),
            "track {t}'s pad and knobs"
        );
    }
    let (exported, rendered) = render_all(export);
    let Live {
        bounce, library, ..
    } = live;
    let (played, _) = render_all(bounce);
    drop(library);
    let (song, tail) = compare("library pianos", &played, &exported, rendered.song_frames as usize);
    assert!(song < 0.5, "the song's balance differs from the session's by {song:.2} dB");
    assert!(tail < 3.0, "the tail's balance differs from the session's by {tail:.2} dB");
    fs::remove_dir_all(dir).unwrap();
}

/// Not a test: renders the owner's songs (copies in `NOTE_EXPORT_FIXTURES`,
/// `NOTE_EXPORT_SONGS` comma-separated, the session's armed track
/// `NOTE_EXPORT_ARMED`) into `NOTE_EXPORT_OUT`: as the session plays them
/// and as the export does.
#[test]
#[ignore]
fn render_owner_songs() {
    let fixtures = PathBuf::from(std::env::var("NOTE_EXPORT_FIXTURES").unwrap());
    let out = PathBuf::from(std::env::var("NOTE_EXPORT_OUT").unwrap());
    let armed: usize = std::env::var("NOTE_EXPORT_ARMED").map_or(1, |a| a.parse().unwrap());
    let read = |name: &str| -> Value {
        serde_json::from_slice(&fs::read(fixtures.join(name)).unwrap()).unwrap()
    };
    let preferences = read("settings.json");
    for name in std::env::var("NOTE_EXPORT_SONGS").unwrap().split(',') {
        let dir = scratch("owner");
        let song = read(name);
        let stem = name.trim_end_matches(".json");
        let mut live = live_session(&dir, &preferences, &song, armed);
        let view = live.bounce.host.snapshot().looper.unwrap();
        let settings = live.bounce.host.music_settings();
        let choice = live.bounce.host.selected_choice();
        let export = Song::from_session(&view, settings, choice).unwrap();
        let setup = export_setup(&live, &dir);
        println!(
            "{stem}: session resolves {:?}",
            resolved(&mut live.bounce.host)
        );
        let mut renders = Vec::new();
        let mut song_frames = 0;
        for (tag, song) in [("export", export)] {
            let mut bounce = Bounce::prepare(song, &setup).unwrap();
            println!(
                "{stem} {tag}: export resolves {:?}",
                resolved(&mut bounce.host)
            );
            let (frames, rendered) = render_all(bounce);
            song_frames = rendered.song_frames as usize;
            renders.push((tag, frames));
        }
        let Live {
            bounce, library, ..
        } = live;
        renders.push(("session", render_all(bounce).0));
        drop(library);
        for (tag, frames) in &renders[..1] {
            let label = format!("{stem} {tag}");
            let worst =
                std::panic::catch_unwind(|| compare(&label, &renders[1].1, frames, song_frames));
            println!("{label}: worst band vs session {worst:?}");
        }
        for (tag, frames) in &renders {
            let path = out.join(format!("{stem}-{tag}.wav"));
            let mut w = WavFile::new(
                BufWriter::new(File::create(&path).unwrap()),
                Format::Float32,
                RATE,
            )
            .unwrap();
            w.write(frames).unwrap();
            w.finish().unwrap();
            println!(
                "{stem} {tag}: {} frames -> {}",
                frames.len(),
                path.display()
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
