//! A song saved as a file (`note_file`) plays the same wherever it is
//! opened: packed from one data folder and imported into an empty one, or
//! into one that holds another instrument under the same id, it bounces
//! bit for bit as it did at home, and a second import adds nothing. And a
//! saved song plays with its own mix (`mix`), not the session's.
use super::tests::{bounce, settings, RATE};
use super::*;
use crate::audio_input::WavWriter;
use crate::control::{audio_tracks::take_path, Choice, Host, Instrument, Instruments};
use crate::drum_sample::{self, Audio};
use crate::library::{
    self,
    tests::{definition, tone, wav, write, Format, Temp},
};
use crate::render::Renderer;
use note_core::drum_machine::{DrumEdit, DrumMachine};
use note_core::song_mix::SongMix;
use note_file::{
    apply_import, inspect, pack_song, plan_import, About, Action, DataDir, Role, SongAction,
};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const REED: &str = "file-reed";
const ROOM: &str = "file-plate";

fn json_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(value).unwrap()
}
/// A library instrument that plays one recording at `hz`.
fn instrument(root: &Path, hz: f64) {
    write(
        root,
        REED,
        &[
            (
                "definition.json",
                json_bytes(&definition(REED, &[("samples/a4.wav", 69, 0, 127)])),
            ),
            (
                "samples/a4.wav",
                wav(RATE, 1, Format::I16, &tone(RATE, 1, hz, 1.5, 0.6)),
            ),
        ],
    );
}
/// Data folder A, and the song: the library instrument on track 1, a
/// recorded take (with its notes) on track 2, a library character as the
/// song's room, and a sampled kick.
fn folder_a(root: &Path) -> Value {
    instrument(root, 440.0);
    let mut room: Value =
        serde_json::from_str(note_instrument::chain::character("seventies-plate").unwrap())
            .unwrap();
    room["id"] = json!(ROOM);
    fs::create_dir_all(root.join("characters")).unwrap();
    fs::write(
        root.join(format!("characters/{ROOM}.json")),
        json_bytes(&room),
    )
    .unwrap();
    let audio = root.join("audio");
    fs::create_dir_all(audio.join(drum_sample::SAMPLES_DIR)).unwrap();
    let mut take = WavWriter::create(&take_path(&audio, "take-1"), RATE, 1).unwrap();
    take.write_frames(&tone(RATE, 1, 330.0, 2.0, 0.4)).unwrap();
    take.finish().unwrap();
    let notes = json!({"version": 1, "id": "take-1", "rate": RATE, "channels": 1, "drift": 1.0});
    fs::write(audio.join("take-1.json"), json_bytes(&notes)).unwrap();
    let kick = drum_sample::encode(&Audio {
        rate: 44100,
        planes: vec![tone(44100, 1, 70.0, 0.3, 0.9)],
    });
    let hash = drum_sample::sha256(&kick);
    fs::write(
        drum_sample::stored_path(&audio.join(drum_sample::SAMPLES_DIR), &hash),
        kick,
    )
    .unwrap();
    let mut drums = DrumMachine::default();
    drums
        .apply(&DrumEdit::Paint {
            pattern: 0,
            voice: 0,
            steps: vec![0, 8],
            on: true,
            velocity: None,
        })
        .unwrap();
    let mut drums = serde_json::to_value(&drums).unwrap();
    drums["voices"][0]["sample"] = json!(0);
    drums["samples"] = json!([{"hash": hash, "name": "Kick.wav"}]);
    let notes: Vec<Value> = (0..8)
        .map(|i| json!({"id": i + 1, "midi": 57 + 3 * (i % 4), "beat": i, "duration": 0.75, "velocity": 0.8}))
        .collect();
    json!({
        "version": 5, "length": 8, "bpm": 120, "savedAt": 1,
        "instruments": [REED, null],
        "kinds": ["midi", "audio"],
        "layers": [
            {"track": 0, "notes": notes},
            {"track": 1, "notes": [], "span": [0, 4], "audio": {"id": "take-1", "at": 0}}
        ],
        "sound": {"environment": {"character": ROOM, "axes": [0.6, 0.6]}, "tracks": []},
        "drums": drums
    })
}
fn setup(root: &Path) -> Setup {
    Setup {
        rate: RATE,
        instruments: Instruments::new(),
        library: Some(library::Paths::at(root)),
        takes: Some(root.join("audio")),
        clip_budget: None,
    }
}
/// The saved song `value` bounced in data folder `root`, as an export of
/// a song that is not open (the session at its default preferences).
fn bounce_saved(value: &Value, root: &Path) -> Vec<[f32; 2]> {
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let view = Host::interactive(port, RATE, None)
        .unwrap()
        .snapshot()
        .looper
        .unwrap();
    let song =
        Song::from_saved(value, &view, settings(), Choice::Builtin(Instrument::Glass)).unwrap();
    bounce(&song, &setup(root)).0
}
/// Import the file at `path` into data folder `root`.
fn import(path: &Path, root: &Path) -> (note_file::Plan, note_file::Imported) {
    let mut store = DataDir::new(root);
    let mut file = inspect(fs::File::open(path).unwrap()).unwrap();
    let plan = plan_import(&file, &store).unwrap();
    let imported = apply_import(&mut file, &plan, &mut store).unwrap();
    (plan, imported)
}
/// Every file under `dir` with its bytes (no macOS `._` sidecars).
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with("._") {
            continue;
        }
        if path.is_dir() {
            out.extend(tree(&path));
        } else {
            out.push((path.clone(), fs::read(&path).unwrap()));
        }
    }
    out.sort();
    out
}

#[test]
fn a_song_file_opened_in_another_data_folder_bounces_bit_for_bit() {
    let temp = Temp::new("song-file");
    let (a, b, c) = (temp.0.join("a"), temp.0.join("b"), temp.0.join("c"));
    let song = folder_a(&a);
    let home = bounce_saved(&song, &a);
    let file = temp.0.join("Song.notesong");
    let about = About {
        title: "Song".into(),
        app_version: "test".into(),
    };
    let packed = pack_song(
        &song,
        &DataDir::new(&a),
        &about,
        &mut fs::File::create(&file).unwrap(),
    )
    .unwrap();
    assert!(packed.left_out.is_empty());
    assert_eq!(
        packed.manifest.assets.len(),
        6,
        "take, its notes, sample, character, instrument's two files"
    );

    // Into an empty folder: everything installs, and it plays the same.
    fs::create_dir_all(&b).unwrap();
    let (_, imported) = import(&file, &b);
    assert_eq!(imported.song, SongAction::Add);
    let there = bounce_saved(&imported.document, &b);
    assert_eq!(there.len(), home.len());
    assert!(
        there == home,
        "the imported song bounces bit for bit as it did at home"
    );
    // (What the file carried is heard: without the take, the sample and
    // the room, the song sounds otherwise.)
    let bare = temp.0.join("bare");
    instrument(&bare, 440.0);
    fs::create_dir_all(bare.join("audio")).unwrap();
    assert!(bounce_saved(&song, &bare) != home);

    // Again into the same folder, once the app keeps it: nothing new.
    fs::create_dir_all(b.join("songs")).unwrap();
    fs::write(
        b.join("songs/index.json"),
        br#"{"version":1,"current":"song-0","songs":[]}"#,
    )
    .unwrap();
    fs::write(
        b.join("songs/song-1.json"),
        serde_json::to_vec(&imported.document).unwrap(),
    )
    .unwrap();
    let before = tree(&b);
    let (plan, again) = import(&file, &b);
    assert!(plan.reuses_everything() && plan.items.iter().all(|i| i.action == Action::Reuse));
    assert_eq!(again.song, SongAction::Existing("song-1".into()));
    assert!(tree(&b) == before, "nothing duplicated or changed");

    // Into a folder with another instrument under the same id: it installs
    // as file-reed-2, the song follows, theirs is untouched.
    instrument(&c, 220.0);
    let theirs = tree(&c.join("instruments"));
    let (plan, imported) = import(&file, &c);
    let renamed = format!("{REED}-2");
    let instrument = plan
        .items
        .iter()
        .find(|i| i.role == Role::Instrument)
        .unwrap();
    assert_eq!(
        (instrument.to.as_str(), instrument.action),
        (renamed.as_str(), Action::Install)
    );
    assert_eq!(imported.document["instruments"][0], json!(renamed));
    let definition: Value = serde_json::from_slice(
        &fs::read(c.join(format!("instruments/{renamed}/definition.json"))).unwrap(),
    )
    .unwrap();
    assert_eq!(definition["id"], json!(renamed));
    let ours: Vec<_> = tree(&c.join("instruments"))
        .into_iter()
        .filter(|(p, _)| p.starts_with(c.join("instruments").join(REED)))
        .collect();
    assert!(ours == theirs, "their instrument is untouched");
    assert!(
        bounce_saved(&imported.document, &c) == home,
        "the renamed instrument plays the same"
    );
}

#[test]
fn a_saved_song_plays_with_its_own_mix() {
    let temp = Temp::new("song-mix");
    let song = folder_a(&temp.0);
    let mut mixed = settings();
    mixed
        .mixer
        .set(
            "track0",
            &note_core::mixer::Patch {
                level: Some(-12.0),
                pan: Some(-0.5),
                low: None,
                mid: None,
                high: None,
            },
        )
        .unwrap();
    mixed.sound.reverb = 0.9;
    let mut with_mix = song.clone();
    with_mix["mix"] = SongMix::of(&mixed, Some(json!({"scene": "constellation"}))).to_value();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let view = Host::interactive(port, RATE, None)
        .unwrap()
        .snapshot()
        .looper
        .unwrap();
    let saved = |value: &Value, session| {
        let song =
            Song::from_saved(value, &view, session, Choice::Builtin(Instrument::Glass)).unwrap();
        bounce(&song, &setup(&temp.0)).0
    };
    let own = saved(&with_mix, settings());
    // As if the session had that mix: the song's own mix is what plays.
    assert!(own == saved(&song, mixed), "the song's mix plays");
    // Saved and read back, it plays the same.
    let reread: Value = serde_json::from_str(&serde_json::to_string(&with_mix).unwrap()).unwrap();
    assert!(saved(&reread, settings()) == own, "a save and load keep it");
    // A song saved without one plays with the session's, as before.
    let session = saved(&song, settings());
    assert!(session != own, "the session's mix sounds otherwise");
    let open =
        Song::from_saved(&song, &view, settings(), Choice::Builtin(Instrument::Glass)).unwrap();
    assert_eq!(
        open.settings,
        settings(),
        "a song without a mix keeps the session's"
    );

    let mut shaped = with_mix.clone();
    shaped["mix"]["sounds"][REED] = json!({
        "attackMs": 330.0, "releaseMs": 750.0, "brightness": 1000.0, "reverb": 0.25
    });
    let shaped_song = Song::from_saved(&shaped, &view, settings(), Choice::Builtin(Instrument::Glass)).unwrap();
    let envelope = shaped_song.settings.sounds[REED];
    assert_eq!(envelope.attack, 0.33);
    let prepared = Bounce::prepare(shaped_song, &setup(&temp.0)).unwrap();
    assert_eq!(prepared.host.song_mix().sounds[REED].attack, envelope.attack);
    assert!(saved(&shaped, settings()) != own, "the file instrument's envelope changes its bounce");
}

/// An instrument exported as a file (`.noteinstrument`, the Sound panel's
/// Export as file…) and imported into another data folder plays bit for
/// bit as it did at home: in an empty library, and in one whose same id
/// is another instrument (it arrives renamed, that one untouched). The
/// same file imported twice adds nothing.
#[test]
fn an_instrument_file_imported_elsewhere_renders_bit_for_bit() {
    let temp = Temp::new("instrument-file");
    let (a, b, c) = (temp.0.join("a"), temp.0.join("b"), temp.0.join("c"));
    instrument(&a, 440.0);
    // Its own attitude travels in its folder.
    let mut worn: Value =
        serde_json::from_str(note_instrument::chain::character("worn-cassette").unwrap()).unwrap();
    worn["id"] = json!("attitude");
    fs::write(a.join("instruments").join(REED).join("attitude.json"), json_bytes(&worn)).unwrap();
    let file = temp.0.join("Reed.noteinstrument");
    let about = About { title: "File reed".into(), app_version: "test".into() };
    note_file::pack_instrument(REED, &DataDir::new(&a), &about, &mut fs::File::create(&file).unwrap())
        .unwrap();
    let import_into = |root: &Path| {
        let mut store = DataDir::new(root);
        let mut opened = note_file::inspect_instrument(fs::File::open(&file).unwrap()).unwrap();
        opened.verify().unwrap();
        let plan = plan_import(&opened, &store).unwrap();
        let done = apply_import(&mut opened, &plan, &mut store).unwrap();
        (note_file::instrument_id(&done.document).unwrap(), done.installed)
    };
    let song = |id: &str| {
        let notes: Vec<Value> = (0..8)
            .map(|i| json!({"id": i + 1, "midi": 57 + 3 * (i % 4), "beat": i, "duration": 0.75, "velocity": 0.8}))
            .collect();
        json!({"version": 5, "length": 8, "bpm": 120, "savedAt": 1, "instruments": [id],
            "layers": [{"track": 0, "notes": notes}]})
    };
    let home = bounce_saved(&song(REED), &a);
    assert!(home.iter().any(|f| f[0].abs() > 1e-3), "it sounds at home");
    // An empty library.
    assert_eq!(import_into(&b), (REED.to_owned(), 1));
    assert_eq!(bounce_saved(&song(REED), &b), home, "bit for bit");
    let before = tree(&b);
    assert_eq!(import_into(&b), (REED.to_owned(), 0), "the same file again: the one already there");
    assert_eq!(tree(&b), before, "nothing was added");
    // A library whose file-reed is another instrument.
    instrument(&c, 220.0);
    let theirs = tree(&c.join("instruments").join(REED));
    let (renamed, _) = import_into(&c);
    assert_eq!(renamed, format!("{REED}-2"));
    assert_eq!(tree(&c.join("instruments").join(REED)), theirs, "theirs untouched");
    // Renamed, its files are the same but for the definition's id, and it
    // plays the same sound: not bit for bit, since an instrument's random
    // processes (here the cassette's wow and hiss) are seeded by its id.
    for (file, bytes) in tree(&b.join("instruments").join(REED)) {
        let name = file.strip_prefix(b.join("instruments").join(REED)).unwrap();
        let there = fs::read(c.join("instruments").join(&renamed).join(name)).unwrap();
        if name.ends_with("definition.json") {
            let mut ours: Value = serde_json::from_slice(&bytes).unwrap();
            ours["id"] = json!(renamed);
            assert_eq!(serde_json::from_slice::<Value>(&there).unwrap(), ours);
        } else {
            assert_eq!(there, bytes, "{}", name.display());
        }
    }
    let level = |x: &[[f32; 2]]| {
        let sum: f64 = x.iter().map(|f| f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2)).sum();
        10.0 * (sum / x.len() as f64).log10()
    };
    let there = bounce_saved(&song(&renamed), &c);
    // The music's length (the tail is trimmed where the noise ends, which
    // the seed moves by a few milliseconds).
    let n = there.len().min(home.len()).min(4 * RATE as usize);
    let (there, home) = (&there[..n], &home[..n]);
    assert!((level(there) - level(home)).abs() < 0.1, "{} vs {} dB", level(there), level(home));
}
