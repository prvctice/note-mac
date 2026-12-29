use super::*;
use crate::persistence::{Persistence, FILE_NAME};
use note_core::looper;
use note_native_audio::{control::Host, render::Renderer};
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "note-songs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
    fn json(&self, rel: &str) -> Value {
        serde_json::from_slice(&fs::read(self.path(rel)).unwrap()).unwrap()
    }
    fn files(&self, rel: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.path(rel))
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// A saved loop of one note (`midi`), with an audio take on track 2 when `take` names one.
fn song(midi: f64, take: Option<&str>) -> Value {
    let mut value = json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"id":1,"midi":midi,"velocity":0.7,"beat":0,"duration":1}]}],
        "muted":[false,false],"soloed":[false,false],"quantize":[0,0],"instruments":["glass","glass"],"bpm":120,"savedAt":1});
    if let Some(id) = take {
        value["version"] = json!(3);
        value["kinds"] = json!(["midi", "audio"]);
        value["layers"]
            .as_array_mut()
            .unwrap()
            .push(json!({"track":1,"notes":[],"span":[0,4],"audio":{"id":id,"at":0}}));
    }
    value
}
fn write(temp: &Temp, rel: &str, value: &Value) {
    let path = temp.path(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}
fn midi_of(value: &Value) -> f64 {
    value["layers"][0]["notes"][0]["midi"].as_f64().unwrap()
}
fn ids(songs: &Songs) -> Vec<String> {
    songs.list().into_iter().map(|l| l.entry.id).collect()
}

// ===== The engine side: a live host and the real loop persistence, as the session runs them.
struct Session {
    _renderer: Renderer,
    host: Host,
    storage: Persistence,
    wall: f64,
}
impl Session {
    fn start(dir: &Path) -> Self {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let host = Host::interactive(port, 48000, None).unwrap();
        let storage = Persistence::start(dir.to_path_buf(), &host);
        let mut s = Self {
            _renderer: renderer,
            host,
            storage,
            wall: 0.0,
        };
        s.settle();
        s
    }
    fn settle(&mut self) {
        let started = std::time::Instant::now();
        loop {
            self.wall += 0.5;
            self.storage.pump(&mut self.host, self.wall);
            let status = self.storage.status();
            if !status.loading && !status.pending {
                return;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(60),
                "storage did not settle"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    /// A document loaded back into the looper.
    fn load_value(&mut self, value: &Value) {
        let doc: looper::Document = note_core::loop_format::sanitize_audio(value, 2)
            .unwrap()
            .into();
        assert!(matches!(
            self.host
                .loop_command(looper::Command::Load(doc, String::new()))
                .unwrap(),
            looper::Response::Bool(true)
        ));
        self.settle();
    }
    fn record(&mut self, midi: f64) {
        let doc: looper::Document = note_core::loop_format::sanitize(&song(midi, None), 2)
            .unwrap()
            .into();
        self.host
            .loop_command(looper::Command::Load(doc, String::new()))
            .unwrap();
        self.settle();
    }
    fn clear(&mut self) {
        self.host.loop_command(looper::Command::Clear).unwrap();
        self.settle();
    }
    /// Render `seconds` into a buffer (nothing plays aloud) and let the host
    /// read every acknowledgement: a renderer rejection is an error here, as
    /// it is the fatal "Native audio stopped" in the app.
    fn run(&mut self, seconds: f64) -> Result<(), String> {
        let until = self.host.now() + seconds;
        let mut output = [0.0f32; note_native_audio::render::BLOCK * 2];
        while self.host.now() < until {
            self._renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now())?;
        }
        Ok(())
    }
    /// Play one note through the renderer (after it, the renderer has had
    /// music: a before-start preparation is refused).
    fn play(&mut self, midi: u8) {
        self.host.player_on_normalized(midi, 0.7).unwrap();
        self.run(0.3).unwrap();
        self.host.player_off(midi).unwrap();
        self.run(0.5).unwrap();
    }
    fn tracks_in_use(&self) -> Option<usize> {
        self.host.snapshot().looper?.state.tracks_in_use
    }
    fn midi(&self) -> Option<f64> {
        let snapshot = self.host.snapshot();
        let doc = snapshot.looper.as_ref()?.document.as_ref().clone()?;
        Some(doc.layers[0].notes[0].midi)
    }
    fn close(mut self) {
        self.host.stop("window-close").unwrap();
        self.storage.flush(&self.host, self.wall);
        let Self {
            host,
            mut storage,
            mut wall,
            ..
        } = self;
        drop(host);
        for _ in 0..5000 {
            wall += 0.5;
            storage.pump_closed(wall);
            if storage.close_if_ready() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("storage did not close");
    }
}
/// The session as an open drives it (`session::SongEngine` in the app): the
/// same host and storage, the looper's own guard, and a fault for each step.
struct Live<'a> {
    session: &'a mut Session,
    /// Runs as the load reaches the looper, before its guard is checked: the
    /// player (or a take, an undo, a tempo change) changing the music mid-open.
    meanwhile: Option<Box<dyn FnOnce(&mut Session) + 'a>>,
    /// The looper does not take the load (a page reload cancels it, say).
    refuse: Option<&'static str>,
    /// The target's first save fails (a full disk).
    fail_second_save: bool,
    saves: u32,
}
impl<'a> Live<'a> {
    fn new(session: &'a mut Session) -> Self {
        Self {
            session,
            meanwhile: None,
            refuse: None,
            fail_second_save: false,
            saves: 0,
        }
    }
}
impl Engine for Live<'_> {
    fn capture(&mut self) -> Result<Guard, String> {
        let view = self.session.host.snapshot().looper.unwrap();
        Ok(Guard {
            revision: view.revision,
            settings_revision: self.session.host.settings_revision(),
            tempo: view.tempo,
        })
    }
    fn save(&mut self) -> Result<(), String> {
        self.saves += 1;
        if self.fail_second_save && self.saves == 2 {
            return Err("The disk is full (a test fault).".into());
        }
        let wall = self.session.wall;
        self.session.storage.save(&self.session.host, wall);
        self.session.settle();
        self.session.storage.status().error.map_or(Ok(()), Err)
    }
    fn load(&mut self, document: Option<&Value>, tempo: f64, guard: Guard) -> Result<u64, String> {
        if let Some(edit) = self.meanwhile.take() {
            edit(self.session);
        }
        if let Some(why) = self.refuse {
            return Err(why.into());
        }
        let guard = note_native_audio::control::LoopLoadGuard {
            revision: guard.revision,
            settings_revision: guard.settings_revision,
        };
        // As the app's loop load applies it: the music, then its mix.
        let doc: Option<looper::Document> = match document {
            Some(value) => Some(
                note_core::loop_format::sanitize_audio(value, note_core::config::TRACK_COUNT)
                    .ok_or("unreadable")?
                    .into(),
            ),
            None => None,
        };
        let mix = document.and_then(|value| value.get("mix"));
        let receipt = self.session.host.open_song_document(doc, tempo, mix, guard)?;
        Ok(receipt.revision)
    }
}
/// The whole open, as the app runs it, then the storage settled.
fn open_song(songs: &mut Songs, session: &mut Session, id: &str) {
    songs.open_song(id, &mut Live::new(session)).unwrap();
    session.settle();
}
/// Where every song's music is: (the open song, each other song's file's midi).
fn music(temp: &Temp, songs: &Songs) -> (String, Vec<(String, Option<f64>)>) {
    let mut others: Vec<(String, Option<f64>)> = songs
        .list()
        .into_iter()
        .filter(|l| !l.current)
        .map(|l| {
            let rel = format!("songs/{}.json", l.entry.id);
            let midi = temp.path(&rel).exists().then(|| midi_of(&temp.json(&rel)));
            (l.entry.id, midi)
        })
        .collect();
    others.sort_by(|x, y| x.0.cmp(&y.0));
    (songs.current().to_owned(), others)
}

#[test]
fn an_existing_autosave_becomes_the_first_song_and_reopens_unchanged() {
    let temp = Temp::new();
    write(
        &temp,
        "audio/take-3.wav",
        &json!("not a real wav; only its time matters"),
    );
    write(&temp, FILE_NAME, &song(64.0, Some("take-3")));
    let before = fs::read(temp.path(FILE_NAME)).unwrap();
    let songs = Songs::open(&temp.0).unwrap();
    let list = songs.list();
    assert_eq!(list.len(), 1);
    assert!(list[0].current && !list[0].empty);
    assert_eq!(
        list[0].entry.name, None,
        "a default name: Song and the first take's date"
    );
    assert!(list[0].entry.first_take.is_some());
    // The autosave is untouched (same format, same bytes) and the index sits beside it.
    assert_eq!(fs::read(temp.path(FILE_NAME)).unwrap(), before);
    assert_eq!(
        temp.json("songs/index.json")["current"],
        json!(list[0].entry.id)
    );
    drop(songs);
    // Reopening keeps that one song (no second migration).
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(ids(&songs), vec![list[0].entry.id.clone()]);
    // The engine restores it as it always did.
    let session = Session::start(&temp.0);
    assert_eq!(session.midi(), Some(64.0));
    session.close();
}

#[test]
fn a_first_launch_without_an_autosave_starts_one_empty_song() {
    let temp = Temp::new();
    let songs = Songs::open(&temp.0).unwrap();
    let list = songs.list();
    assert_eq!(list.len(), 1);
    assert!(list[0].current && list[0].empty);
    assert_eq!(list[0].entry.first_take, None);
}

#[test]
fn new_song_keeps_the_current_one_and_opens_empty() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let first = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.record(60.0);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0);
    let fresh = songs.create().unwrap();
    open_song(&mut songs, &mut session, &fresh);
    assert_eq!(songs.current(), fresh);
    assert_eq!(session.midi(), None);
    assert!(!temp.path(FILE_NAME).exists(), "the new song is empty");
    // The first song is kept, whole, in its own file; nothing was set aside.
    assert_eq!(midi_of(&temp.json(&format!("songs/{first}.json"))), 60.0);
    assert!(temp.files("songs/cleared").is_empty());
    let list = songs.list();
    assert_eq!(
        list.iter()
            .map(|l| (l.entry.id.clone(), l.current, l.empty))
            .collect::<Vec<_>>(),
        vec![(fresh.clone(), true, true), (first.clone(), false, false)]
    );
    session.close();
}

/// An imported song is kept as a new song beside the others, unopened,
/// with its name and its music as the import gave them; a refused one
/// leaves nothing behind.
#[test]
fn an_imported_song_is_kept_as_a_new_song() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let open = songs.current().to_owned();
    let mut imported = song(67.0, Some("h0123456789abcdef"));
    imported["mix"] = json!({"sound": {"reverb": 0.6}});
    let id = songs.adopt(&imported, Some("  Night   bus ")).unwrap();
    assert_eq!(songs.current(), open, "nothing opened");
    let kept = songs.list().into_iter().find(|l| l.entry.id == id).unwrap();
    assert_eq!(
        (kept.entry.name.as_deref(), kept.empty),
        (Some("Night bus"), false)
    );
    assert_eq!(
        songs.read_song(&id).unwrap(),
        Some(imported.clone()),
        "its music, mix and all"
    );
    let other = songs.adopt(&imported, None).unwrap();
    assert_ne!(other, id, "every adopt is a new song");
    let before = temp.files("songs");
    assert!(songs.adopt(&json!({"version": 99}), None).is_err());
    assert_eq!(temp.files("songs"), before, "a refused song leaves nothing");
    // The list stays as kept after a restart.
    drop(songs);
    let songs = Songs::open(&temp.0).unwrap();
    assert!(ids(&songs).contains(&id) && ids(&songs).contains(&other));
}

/// Each song keeps its own mix: the mixer, the sound controls, the organ
/// and the scene are saved with the song (autosave fires on a fader, not
/// only on the music), another song opens with its own, and the first one
/// opens with its mix again. A song saved before mixes keeps the session's.
#[test]
fn each_song_keeps_its_own_mix() {
    use note_core::mixer::Key;
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let first = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.record(60.0);
    // A fader, a sound control, the organ and the scene: each saves the song.
    session.host.edit_song_mix(|h| h.set_mixer(0, Key::Level, -9.0)).unwrap();
    session.settle();
    assert_eq!(temp.json(FILE_NAME)["mix"]["mixer"]["track0"]["level"], json!(-9.0), "a fader alone saves the song");
    let sound = session.host.snapshot().sound;
    session.host.edit_song_mix(|h| h.set_sound(note_native_audio::control::SoundSettings { reverb: 0.55, ..sound })).unwrap();
    let organ = session.host.snapshot().organ;
    session.host.edit_song_mix(|h| h.set_organ(note_native_audio::control::OrganSettings { rotary: "fast".into(), ..organ })).unwrap();
    session.host.edit_song_mix(|h| h.set_song_scene(&json!({"id": "constellation", "look": "amber"}))).unwrap();
    session.settle();
    let saved = temp.json(FILE_NAME);
    assert_eq!(saved["mix"]["sound"]["reverb"], json!(0.55), "{saved}");
    assert_eq!(saved["mix"]["organ"]["rotary"], json!("fast"));
    assert_eq!(saved["mix"]["scene"], json!({"id": "constellation", "look": "amber"}));
    let mix = session.host.song_mix();

    // Another song, with a mix of its own.
    let second = songs.create().unwrap();
    open_song(&mut songs, &mut session, &second);
    assert_eq!(session.host.song_mix(), mix, "an empty song has no mix: the session's stays");
    session.record(72.0);
    session.host.edit_song_mix(|h| h.reset_mixer(None)).unwrap();
    session.host.edit_song_mix(|h| h.set_sound(note_native_audio::control::SoundSettings { reverb: 0.1, ..sound })).unwrap();
    session.host.edit_song_mix(|h| h.set_song_scene(&json!({"id": "cloud"}))).unwrap();
    session.settle();
    let other = session.host.song_mix();
    assert_ne!(other, mix);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 72.0);

    // Back to the first: its own mix, read back equal.
    open_song(&mut songs, &mut session, &first);
    assert_eq!(session.midi(), Some(60.0));
    assert_eq!(session.host.song_mix(), mix, "the first song's mix again");
    assert_eq!(session.host.song_mix().to_value()["mixer"]["track0"]["level"], json!(-9.0));
    // And the second one's, from its file.
    open_song(&mut songs, &mut session, &second);
    assert_eq!(session.host.song_mix(), other);

    // A song saved before mixes (no `mix`): it opens with the session's mix.
    let mut old = temp.json(&format!("songs/{first}.json"));
    old.as_object_mut().unwrap().remove("mix");
    write(&temp, &format!("songs/{first}.json"), &old);
    open_song(&mut songs, &mut session, &first);
    assert_eq!(session.host.song_mix(), other, "an old song keeps the session's mix");
    drop(songs);
    session.close();
}

/// A song packed into a song file in one data folder and imported into
/// another opens there with its music and its own mix.
#[test]
fn a_song_file_carries_its_mix_to_another_data_folder() {
    use note_core::mixer::Key;
    let (a, b) = (Temp::new(), Temp::new());
    let mut songs = Songs::open(&a.0).unwrap();
    let mut session = Session::start(&a.0);
    session.record(65.0);
    session.host.edit_song_mix(|h| h.set_mixer(1, Key::Pan, -0.4)).unwrap();
    session.host.edit_song_mix(|h| h.set_song_scene(&json!({"id": "night-passage"}))).unwrap();
    session.settle();
    let mix = session.host.song_mix();
    let document = songs.save_open_song(&mut Live::new(&mut session)).unwrap().unwrap();
    let mut file = std::io::Cursor::new(Vec::new());
    let about = note_file::About { title: "Night bus".into(), app_version: "test".into() };
    note_file::pack_song(&document, &note_file::DataDir::new(&a.0), &about, &mut file).unwrap();
    session.close();

    // Another Mac's NOTE: its own songs and its own (default) mix.
    let mut there = Songs::open(&b.0).unwrap();
    let mut session = Session::start(&b.0);
    session.record(50.0);
    let theirs = session.host.song_mix();
    assert_ne!(theirs, mix);
    file.set_position(0);
    let mut song = note_file::inspect(file).unwrap();
    song.verify().unwrap();
    let mut store = note_file::DataDir::new(&b.0);
    let plan = note_file::plan_import(&song, &store).unwrap();
    let imported = note_file::apply_import(&mut song, &plan, &mut store).unwrap();
    assert_eq!(imported.song, note_file::SongAction::Add);
    let id = there.adopt(&imported.document, Some(&song.manifest.title)).unwrap();
    open_song(&mut there, &mut session, &id);
    assert_eq!(session.midi(), Some(65.0));
    assert_eq!(session.host.song_mix(), mix, "the song's own mix, scene and all");
    drop(there);
    session.close();
}

/// A song file takes the open song as it is saved after every change the
/// session admitted: the save barrier runs first, so the newest music is
/// what is read; an empty song reads as none.
#[test]
fn the_open_song_is_saved_before_it_is_read_for_a_song_file() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let mut session = Session::start(&temp.0);
    assert_eq!(songs.save_open_song(&mut Live::new(&mut session)).unwrap(), None, "empty");
    session.record(61.0);
    session.record(66.0);
    let mut engine = Live::new(&mut session);
    let read = songs.save_open_song(&mut engine).unwrap().expect("its music");
    assert_eq!(engine.saves, 1, "the save barrier ran");
    assert_eq!(midi_of(&read), 66.0, "the newest change");
    assert_eq!(read, temp.json(FILE_NAME));
    drop(engine);
    session.close();
}

#[test]
fn another_songs_music_reads_for_an_export_without_opening_it() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let first = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.record(64.0);
    let fresh = songs.create().unwrap();
    open_song(&mut songs, &mut session, &fresh);
    let before = (
        temp.files(""),
        temp.files("songs"),
        songs.current().to_owned(),
    );
    assert_eq!(midi_of(&songs.read_song(&first).unwrap().unwrap()), 64.0);
    assert_eq!(
        (
            temp.files(""),
            temp.files("songs"),
            songs.current().to_owned()
        ),
        before,
        "nothing moved"
    );
    assert!(
        songs.read_song(&fresh).is_err(),
        "the open song's music is the session's"
    );
    assert!(songs.read_song("song-missing").is_err());
    let empty = songs.create().unwrap();
    assert_eq!(songs.read_song(&empty).unwrap(), None);
    session.close();
}
#[test]
fn switching_saves_the_current_song_and_keeps_each_songs_takes() {
    let temp = Temp::new();
    for take in ["take-1", "take-2"] {
        write(&temp, &format!("audio/{take}.wav"), &json!(take));
    }
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    // Song A: a note and audio take 1.
    let doc: looper::Document =
        note_core::loop_format::sanitize_audio(&song(60.0, Some("take-1")), 2)
            .unwrap()
            .into();
    session
        .host
        .loop_command(looper::Command::Load(doc, String::new()))
        .unwrap();
    session.settle();
    // Song B: a note and audio take 2.
    let b = songs.create().unwrap();
    open_song(&mut songs, &mut session, &b);
    let doc: looper::Document =
        note_core::loop_format::sanitize_audio(&song(67.0, Some("take-2")), 2)
            .unwrap()
            .into();
    session
        .host
        .loop_command(looper::Command::Load(doc, String::new()))
        .unwrap();
    session.settle();
    // Back to A: B is saved first, A opens with its own take.
    open_song(&mut songs, &mut session, &a);
    assert_eq!(session.midi(), Some(60.0));
    let open = temp.json(FILE_NAME);
    assert_eq!(open["layers"][1]["audio"]["id"], "take-1");
    let other = temp.json(&format!("songs/{b}.json"));
    assert_eq!(midi_of(&other), 67.0);
    assert_eq!(other["layers"][1]["audio"]["id"], "take-2");
    // Every take is still on disk, under its unique id.
    assert_eq!(temp.files("audio"), vec!["take-1.wav", "take-2.wav"]);
    // And B again.
    open_song(&mut songs, &mut session, &b);
    assert_eq!(session.midi(), Some(67.0));
    assert_eq!(temp.json(FILE_NAME)["layers"][1]["audio"]["id"], "take-2");
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0);
    assert!(
        !temp.path(&format!("songs/{b}.json")).exists(),
        "the open song lives in current-loop.json only"
    );
    session.close();
}

#[test]
fn rename_in_place_is_kept_across_a_reopen() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let id = songs.current().to_owned();
    songs.rename(&id, "  Late   night\tsketch  ").unwrap();
    assert_eq!(
        songs.list()[0].entry.name.as_deref(),
        Some("Late night sketch")
    );
    songs.rename(&id, &"x".repeat(200)).unwrap();
    assert_eq!(
        songs.list()[0].entry.name.as_ref().unwrap().chars().count(),
        MAX_NAME_CHARS
    );
    songs.rename(&id, "Rain").unwrap();
    drop(songs);
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.list()[0].entry.name.as_deref(), Some("Rain"));
    let mut songs = songs;
    songs.rename(&id, "   ").unwrap();
    assert_eq!(
        songs.list()[0].entry.name,
        None,
        "an empty name is the default name again"
    );
    assert!(songs.rename("song-nope", "x").is_err());
}

#[test]
fn delete_moves_the_song_aside_and_undo_restores_it_whole() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.record(62.0);
    let b = songs.create().unwrap();
    open_song(&mut songs, &mut session, &b);
    songs.rename(&a, "Keeper").unwrap();
    // The open song cannot be deleted; another can.
    assert!(songs.delete(&b).is_err());
    songs.delete(&a).unwrap();
    assert_eq!(ids(&songs), vec![b.clone()]);
    assert!(!temp.path(&format!("songs/{a}.json")).exists());
    let trashed = temp.json(&format!("songs/trash/{a}.json"));
    assert_eq!(
        midi_of(&trashed),
        62.0,
        "deleted, never removed: it waits in songs/trash"
    );
    assert_eq!(songs.trashed().len(), 1);
    // Undo, even after a reopen.
    drop(songs);
    let mut songs = Songs::open(&temp.0).unwrap();
    songs.restore(&a).unwrap();
    assert_eq!(ids(&songs), vec![b.clone(), a.clone()]);
    assert_eq!(songs.list()[1].entry.name.as_deref(), Some("Keeper"));
    assert!(songs.trashed().is_empty());
    open_song(&mut songs, &mut session, &a);
    assert_eq!(session.midi(), Some(62.0));
    // Deleting the empty song leaves no file to move and still restores.
    songs.delete(&b).unwrap();
    songs.restore(&b).unwrap();
    assert!(songs.list().iter().any(|l| l.entry.id == b && l.empty));
    session.close();
}

#[test]
fn a_deleted_song_stays_restorable_until_it_is_removed() {
    let (temp, mut songs, mut session, a, b) = two_songs();
    let bin = temp.path("the-macs-trash");
    fs::create_dir_all(&bin).unwrap();
    let trash = |file: &Path| fs::rename(file, bin.join(file.file_name().unwrap())).map_err(|e| e.to_string());
    // Opening, making and renaming songs leave the undo standing.
    open_song(&mut songs, &mut session, &b);
    songs.delete(&a).unwrap();
    assert_eq!(songs.undoable(), Some(a.as_str()));
    let c = songs.create().unwrap();
    songs.rename(&c, "Third").unwrap();
    open_song(&mut songs, &mut session, &c);
    assert_eq!(songs.undoable(), Some(a.as_str()));
    songs.restore(&a).unwrap();
    assert_eq!(songs.undoable(), None, "undone: nothing left to undo");
    // The next deletion takes the undo; the earlier song goes to the Trash whole.
    songs.delete(&a).unwrap();
    songs.delete(&b).unwrap();
    assert_eq!(songs.undoable(), Some(b.as_str()));
    // A Trash that refuses leaves the file and its entry where they are.
    assert!(songs.let_go(&a, |_| Err("no Trash here".into())).is_err());
    assert_eq!(midi_of(&temp.json(&format!("songs/trash/{a}.json"))), 60.0);
    assert_eq!(songs.trashed().len(), 2);
    songs.let_go(&a, trash).unwrap();
    assert_eq!(midi_of(&temp.json(&format!("the-macs-trash/{a}.json"))), 60.0);
    assert!(!temp.path(&format!("songs/trash/{a}.json")).exists());
    assert_eq!(songs.undoable(), Some(b.as_str()), "the newer one is still undoable");
    songs.restore(&b).unwrap();
    // Only a deleted song can be removed, and its versions go with it.
    assert!(songs.let_go(&c, |_| panic!("a kept song")).is_err());
    // Songs an earlier run left in songs/trash are not undoable, and stay.
    songs.delete(&b).unwrap();
    drop(songs);
    let mut songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.undoable(), None);
    songs.delete(&a).unwrap_err();
    assert!(temp.path(&format!("songs/trash/{b}.json")).exists());
    // An empty song has no file to move.
    let empty = songs.create().unwrap();
    songs.delete(&empty).unwrap();
    songs.let_go(&empty, |_| panic!("nothing to move")).unwrap();
    assert_eq!((songs.undoable(), songs.trashed().len()), (None, 1));
    session.close();
}

#[test]
fn a_deleted_song_leaves_for_the_trash_after_thirty_days_with_its_versions() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.adopt(&song(60.0, None), Some("Old")).unwrap();
    let b = songs.adopt(&song(61.0, None), Some("New")).unwrap();
    write(&temp, &format!("songs/history/{a}/v-1.json"), &song(59.0, None));
    songs.delete(&a).unwrap();
    songs.delete(&b).unwrap();
    let deleted = songs.trashed().iter().map(|t| t.deleted).max().unwrap();
    drop(songs);
    // Across a quit, the name, the day and the versions are all still there.
    let mut songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.trashed().len(), 2);
    assert_eq!(temp.files(&format!("songs/history/{a}")), ["v-1.json"]);
    songs.expire(deleted + KEEP_DELETED_MS - 60_000, |_| panic!("too early"));
    let mut gone = vec![];
    songs.expire(deleted + KEEP_DELETED_MS, |path| {
        gone.push(path.file_name().unwrap().to_string_lossy().into_owned());
        fs::rename(path, temp.path(&format!("bin-{}", gone.len()))).map_err(|e| e.to_string())
    });
    gone.sort();
    let mut want = vec![a.clone(), format!("{a}.json"), format!("{b}.json")];
    want.sort();
    assert_eq!(gone, want);
    assert!(songs.trashed().is_empty());
}

#[test]
fn restoring_over_a_leftover_song_file_keeps_the_leftover_aside() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.record(62.0);
    let b = songs.create().unwrap();
    open_song(&mut songs, &mut session, &b);
    songs.delete(&a).unwrap();
    // A file appears at the trashed song's name (by hand).
    write(&temp, &format!("songs/{a}.json"), &song(70.0, None));
    songs.restore(&a).unwrap();
    assert_eq!(
        midi_of(&temp.json(&format!("songs/{a}.json"))),
        62.0,
        "the trashed song came back"
    );
    assert_eq!(
        midi_of(&temp.json(&format!("songs/{a}.json.leftover"))),
        70.0,
        "the leftover was kept, not replaced"
    );
    session.close();
}

#[test]
fn clear_all_empties_the_song_keeps_it_listed_and_keeps_its_file() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let id = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.record(65.0);
    session.clear();
    songs.touch(false).unwrap();
    // Still the open song, now empty, with its music kept under songs/cleared.
    let list = songs.list();
    assert_eq!(list.len(), 1);
    assert!(list[0].current && list[0].empty && list[0].entry.id == id);
    assert!(!temp.path(FILE_NAME).exists());
    let cleared = temp.files("songs/cleared");
    assert_eq!(cleared.len(), 1);
    assert_eq!(
        midi_of(&temp.json(&format!("songs/cleared/{}", cleared[0]))),
        65.0
    );
    // The page's undo loads it back: the same song, saved again.
    session.load_value(&temp.json(&format!("songs/cleared/{}", cleared[0])));
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 65.0);
    assert_eq!(songs.current(), id);
    session.close();
}

#[test]
fn reopen_returns_to_the_last_chosen_song() {
    let temp = Temp::new();
    let chosen;
    {
        let mut songs = Songs::open(&temp.0).unwrap();
        let mut session = Session::start(&temp.0);
        session.record(60.0);
        let b = songs.create().unwrap();
        open_song(&mut songs, &mut session, &b);
        session.record(71.0);
        let c = songs.create().unwrap();
        open_song(&mut songs, &mut session, &c);
        session.record(55.0);
        // Choose B, then quit.
        open_song(&mut songs, &mut session, &b);
        chosen = b;
        session.close();
    }
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.current(), chosen);
    assert_eq!(songs.list().len(), 3);
    let session = Session::start(&temp.0);
    assert_eq!(
        session.midi(),
        Some(71.0),
        "the chosen song is the one the engine restores"
    );
    session.close();
}

#[test]
fn the_list_is_the_open_song_then_the_others_most_recent_first() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let open = songs.current().to_owned();
    let (b, c) = (songs.create().unwrap(), songs.create().unwrap());
    write(&temp, &format!("songs/{b}.json"), &song(60.0, None));
    write(&temp, &format!("songs/{c}.json"), &song(61.0, None));
    // Both creates can land in the same millisecond. Set the file and
    // index times explicitly so the test never depends on disk speed.
    let at = |id: &str, seconds: u64| {
        File::options()
            .write(true)
            .open(temp.path(&format!("songs/{id}.json")))
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap()
    };
    for entry in &mut songs.index.songs {
        if entry.id == b || entry.id == c {
            entry.created = 1000;
            entry.modified = 1000;
            at(&entry.id, 3);
        }
    }
    // A complete tie keeps index order. A later creation breaks that tie.
    assert_eq!(ids(&songs), vec![open.clone(), b.clone(), c.clone()]);
    let newer = songs.index.songs.iter_mut().find(|e| e.id == c).unwrap();
    newer.created += 1;
    newer.modified += 1;
    assert_eq!(ids(&songs), vec![open.clone(), c.clone(), b.clone()]);
    // A song's own file time counts: b changed most recently.
    at(&b, 4);
    assert_eq!(ids(&songs), vec![open.clone(), b.clone(), c.clone()]);
    at(&c, 5);
    assert_eq!(ids(&songs), vec![open, c, b]);
}

/// An engine for refusals that never reach it.
struct Never;
impl Engine for Never {
    fn capture(&mut self) -> Result<Guard, String> {
        panic!("the open must be refused before it starts")
    }
    fn save(&mut self) -> Result<(), String> {
        panic!("the open must be refused before it starts")
    }
    fn load(&mut self, _: Option<&Value>, _: f64, _: Guard) -> Result<u64, String> {
        panic!("the open must be refused before it starts")
    }
}
/// Two songs: A open with music (60), B with its own (70).
fn two_songs() -> (Temp, Songs, Session, String, String) {
    let temp = Temp::new();
    write(&temp, FILE_NAME, &song(60.0, None));
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let b = songs.create().unwrap();
    write(&temp, &format!("songs/{b}.json"), &song(70.0, None));
    let session = Session::start(&temp.0);
    assert_eq!(session.midi(), Some(60.0));
    (temp, songs, session, a, b)
}
/// The journal as a crash left it, written by hand.
fn journal(temp: &Temp, from: &str, to: &str, phase: Option<&str>) {
    let mut index = temp.json("songs/index.json");
    index["opening"] = json!({"from": from, "to": to});
    if let Some(phase) = phase {
        index["opening"]["phase"] = json!(phase);
    }
    write(temp, "songs/index.json", &index);
}

#[test]
fn a_journal_that_cannot_be_written_changes_nothing_and_the_next_open_works() {
    // A failed first journal write must not leave `opening` set in memory, or
    // every later open says "Another song is still opening".
    let (temp, mut songs, mut session, a, b) = two_songs();
    songs.fail_index_writes(&[1]);
    let error = songs.open_song(&b, &mut Live::new(&mut session)).unwrap_err();
    assert!(error.contains("could not be written"), "{error}");
    assert!(!songs.opening(), "nothing journaled in memory either");
    assert_eq!(songs.phase(), Phase::Idle);
    assert_eq!(songs.published().get(), Phase::Idle, "the page reads idle");
    assert_eq!(songs.current(), a);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0, "nothing moved");
    assert_eq!(session.midi(), Some(60.0));
    // The next open is not refused.
    open_song(&mut songs, &mut session, &b);
    assert_eq!((songs.current(), session.midi()), (b.as_str(), Some(70.0)));
    session.close();
}

#[test]
fn a_failed_swap_journal_rolls_the_files_back() {
    // The second save: if the move happens and the journal cannot say so, the
    // previous song is put back.
    let (temp, mut songs, mut session, a, b) = two_songs();
    songs.fail_index_writes(&[2]);
    assert!(songs.open_song(&b, &mut Live::new(&mut session)).is_err());
    assert_eq!((songs.current(), songs.phase()), (a.as_str(), Phase::Idle));
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0, "A's file is back");
    assert!(!temp.path(&format!("songs/{a}.json")).exists());
    assert_eq!(midi_of(&temp.json(&format!("songs/{b}.json"))), 70.0);
    open_song(&mut songs, &mut session, &b);
    assert_eq!(session.midi(), Some(70.0));
    session.close();
}

#[test]
fn a_refused_load_after_the_swap_puts_the_previous_song_back() {
    // The load fails after the files swapped (the looper refused it, or a page
    // reload cancelled it): the previous song stays open, whole.
    let (temp, mut songs, mut session, a, b) = two_songs();
    let error = {
        let mut engine = Live::new(&mut session);
        engine.refuse = Some("This arrangement load was canceled or superseded.");
        songs.open_song(&b, &mut engine).unwrap_err()
    };
    assert!(error.contains("canceled"), "{error}");
    assert_eq!((songs.current(), songs.phase()), (a.as_str(), Phase::Idle));
    assert_eq!(songs.published().get(), Phase::Idle);
    assert_eq!(session.midi(), Some(60.0), "the looper still holds A");
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0);
    assert!(!temp.path(&format!("songs/{a}.json")).exists(), "no duplicate of A");
    assert_eq!(midi_of(&temp.json(&format!("songs/{b}.json"))), 70.0, "B untouched");
    // A's autosave is A's.
    session.record(61.0);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 61.0);
    assert_eq!(midi_of(&temp.json(&format!("songs/{b}.json"))), 70.0);
    session.close();
}

#[test]
fn a_change_while_a_song_opens_refuses_the_load_and_keeps_the_change() {
    // A take or an undo landing mid-open must not let the page finish, or song
    // B would hold song A's music.
    for change in ["edit", "tempo"] {
        let (temp, mut songs, mut session, a, b) = two_songs();
        let error = {
            let mut engine = Live::new(&mut session);
            engine.meanwhile = Some(Box::new(move |session: &mut Session| match change {
                "edit" => session.record(62.0),
                _ => session.host.change_loop_tempo(97.0).unwrap(),
            }));
            songs.open_song(&b, &mut engine).unwrap_err()
        };
        assert!(error.contains("changed"), "{change}: {error}");
        session.settle();
        assert_eq!(songs.current(), a, "{change}: A stays open");
        assert_eq!(songs.phase(), Phase::Idle);
        let want = if change == "edit" { 62.0 } else { 60.0 };
        assert_eq!(session.midi(), Some(want), "{change}");
        assert_eq!(midi_of(&temp.json(FILE_NAME)), want, "{change}: A's change is A's");
        assert_eq!(
            music(&temp, &songs),
            (a.clone(), vec![(b.clone(), Some(70.0))]),
            "{change}: B holds its own music"
        );
        if change == "tempo" {
            assert_eq!(temp.json(FILE_NAME)["bpm"], 97.0);
        }
        session.close();
    }
}

#[test]
fn a_failed_save_after_the_load_still_opens_the_loaded_song() {
    // The target loaded but its save
    // fails. Rolling the open back while the looper holds B would let the next
    // autosave write B's music over A's file.
    let (temp, mut songs, mut session, a, b) = two_songs();
    {
        let mut engine = Live::new(&mut session);
        engine.fail_second_save = true;
        songs.open_song(&b, &mut engine).unwrap();
    }
    assert_eq!(songs.current(), b, "the looper holds B: B is open");
    assert_eq!(songs.phase(), Phase::Idle);
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0, "A is whole");
    assert_eq!(
        midi_of(&temp.json(&format!("songs/{b}.json"))),
        70.0,
        "B's own file stays its copy until its save lands"
    );
    // The autosave lands later: B's music, in B's place.
    session.settle();
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 70.0);
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0);
    session.close();
    drop(songs);
    // The next start takes B's older copy out of the list's way (this one
    // was written by hand, so it is not byte-equal: it is kept aside).
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.current(), b);
    assert!(!temp.path(&format!("songs/{b}.json")).exists());
    for kept in temp.files("songs/cleared") {
        assert_eq!(midi_of(&temp.json(&format!("songs/cleared/{kept}"))), 70.0);
    }
}

#[test]
fn a_loaded_song_commits_even_when_the_journal_cannot_say_so() {
    // The looper took B, then the index could not be written: B is open in
    // memory and the commit is retried, never rolled back.
    let (temp, mut songs, mut session, a, b) = two_songs();
    songs.fail_index_writes(&[4, 5]); // "loaded", then the commit
    let error = songs.open_song(&b, &mut Live::new(&mut session)).unwrap_err();
    assert!(error.contains("is open"), "{error}");
    assert_eq!(session.midi(), Some(70.0));
    let left = Phase::Opening {
        from: a.clone(),
        to: b.clone(),
        step: Some(OpenPhase::Loaded),
    };
    assert_eq!((songs.phase(), songs.published().get()), (left.clone(), left));
    // Export, record and loads read it; another song action resolves it first.
    assert!(admit(Act::Record, &songs.phase(), false).is_ok(), "the looper is B's");
    assert!(admit(Act::Open, &songs.phase(), false).is_err());
    songs.reconcile().unwrap();
    assert_eq!((songs.current(), songs.phase()), (b.as_str(), Phase::Idle));
    session.settle();
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 70.0);
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0);
    session.close();
}

#[test]
fn an_open_left_unresolved_is_resolved_on_reload_and_before_the_next_open() {
    // An open the page never finishes (a reload) must not lock every later
    // open until restart.
    let (temp, mut songs, mut session, a, b) = two_songs();
    // The swap's journal write fails, and so does the rollback's: the files
    // are back, the journal is not cleared.
    songs.fail_index_writes(&[2, 3]);
    let error = songs.open_song(&b, &mut Live::new(&mut session)).unwrap_err();
    assert!(error.contains("tries again"), "{error}");
    assert!(songs.opening());
    assert!(matches!(songs.published().get(), Phase::Opening { .. }), "the page sees it");
    // A reload (or any song action) resolves it: nothing is locked.
    songs.reconcile().unwrap();
    assert_eq!((songs.current(), songs.phase()), (a.as_str(), Phase::Idle));
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0);
    // Left again, then the next open resolves it by itself.
    songs.fail_index_writes(&[2, 3]);
    assert!(songs.open_song(&b, &mut Live::new(&mut session)).is_err());
    open_song(&mut songs, &mut session, &b);
    assert_eq!((songs.current(), session.midi()), (b.as_str(), Some(70.0)));
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0);
    session.close();
}

#[test]
fn a_new_song_whose_open_is_refused_leaves_no_empty_row() {
    let (_temp, mut songs, mut session, a, b) = two_songs();
    {
        let mut engine = Live::new(&mut session);
        engine.refuse = Some("Finish recording before opening another arrangement.");
        assert!(songs.new_song(&mut engine).is_err());
    }
    let mut left = ids(&songs);
    left.sort();
    let mut want = vec![a.clone(), b];
    want.sort();
    assert_eq!(left, want);
    assert_eq!(songs.current(), a);
    session.close();
}

#[test]
fn deleting_the_open_song_opens_another_and_undo_reopens_it() {
    let (temp, mut songs, mut session, a, b) = two_songs();
    songs.delete_song(&a, &mut Live::new(&mut session)).unwrap();
    session.settle();
    assert_eq!((songs.current(), session.midi()), (b.as_str(), Some(70.0)));
    assert_eq!(midi_of(&temp.json(&format!("songs/trash/{a}.json"))), 60.0);
    // Undo: back and open; repeated (its reopen had failed) it only reopens.
    songs.restore_song(&a, true, &mut Live::new(&mut session)).unwrap();
    session.settle();
    assert_eq!((songs.current(), session.midi()), (a.as_str(), Some(60.0)));
    songs.restore_song(&a, true, &mut Live::new(&mut session)).unwrap();
    assert_eq!(songs.current(), a);
    // The only song: a new empty one opens first.
    songs.delete(&b).unwrap();
    songs.delete_song(&a, &mut Live::new(&mut session)).unwrap();
    session.settle();
    assert_eq!(songs.list().len(), 1);
    assert_ne!(songs.current(), a);
    assert_eq!(session.midi(), None);
    session.close();
}

#[test]
fn one_rule_for_song_actions_export_loads_and_record() {
    let opening = |step| Phase::Opening {
        from: "song-a".into(),
        to: "song-b".into(),
        step,
    };
    for act in [Act::Open, Act::Export, Act::LoadLoop, Act::Record] {
        assert!(admit(act, &Phase::Idle, false).is_ok(), "{act:?}");
        for step in [None, Some(OpenPhase::Prepared), Some(OpenPhase::Swapped), Some(OpenPhase::Loading)] {
            assert!(admit(act, &opening(step), false).is_err(), "{act:?} {step:?}");
        }
    }
    assert!(admit(Act::Open, &Phase::Idle, true).is_err(), "a pass holds the songs");
    assert!(admit(Act::Export, &Phase::Idle, true).is_err());
    assert!(admit(Act::Record, &Phase::Idle, true).is_ok(), "the transport's own pass");
    let loaded = opening(Some(OpenPhase::Loaded));
    assert!(admit(Act::Record, &loaded, false).is_ok());
    assert!(admit(Act::LoadLoop, &loaded, false).is_ok());
    assert!(admit(Act::Export, &loaded, false).is_err(), "which song is open is not settled");
}

#[test]
fn an_interrupted_open_resolves_by_its_journal_phase() {
    // Each step of the journal, as a crash leaves it, and the next start.
    let start = || {
        let temp = Temp::new();
        write(&temp, FILE_NAME, &song(60.0, None));
        let mut songs = Songs::open(&temp.0).unwrap();
        let a = songs.current().to_owned();
        let b = songs.create().unwrap();
        write(&temp, &format!("songs/{b}.json"), &song(70.0, None));
        drop(songs);
        (temp, a, b)
    };
    let swapped = |temp: &Temp, a: &str| {
        fs::rename(temp.path(FILE_NAME), temp.path(&format!("songs/{a}.json"))).unwrap();
    };
    // Prepared, before the move: A stays.
    let (temp, a, b) = start();
    journal(&temp, &a, &b, Some("prepared"));
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!((songs.current(), songs.opening()), (a.as_str(), false));
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0);
    drop(songs);
    // Prepared or swapped, after the move: A's file goes back, A stays.
    for phase in ["prepared", "swapped"] {
        let (temp, a, b) = start();
        swapped(&temp, &a);
        journal(&temp, &a, &b, Some(phase));
        let songs = Songs::open(&temp.0).unwrap();
        assert_eq!(songs.current(), a, "{phase}");
        assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0, "{phase}");
        assert!(!temp.path(&format!("songs/{a}.json")).exists());
        assert_eq!(midi_of(&temp.json(&format!("songs/{b}.json"))), 70.0);
    }
    // Loading, nothing saved since: A goes back.
    let (temp, a, b) = start();
    swapped(&temp, &a);
    journal(&temp, &a, &b, Some("loading"));
    assert_eq!(Songs::open(&temp.0).unwrap().current(), a);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0);
    // Loading, B saved: B opens.
    let (temp, a, b) = start();
    swapped(&temp, &a);
    write(&temp, FILE_NAME, &song(70.0, None));
    journal(&temp, &a, &b, Some("loading"));
    assert_eq!(Songs::open(&temp.0).unwrap().current(), b);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 70.0);
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0);
    assert!(!temp.path(&format!("songs/{b}.json")).exists());
    // Loading, a loop file neither song's: kept aside, A goes back.
    let (temp, a, b) = start();
    swapped(&temp, &a);
    write(&temp, FILE_NAME, &song(71.0, None));
    journal(&temp, &a, &b, Some("loading"));
    assert_eq!(Songs::open(&temp.0).unwrap().current(), a);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0);
    let aside = temp.files("songs/cleared");
    assert_eq!(aside.len(), 1);
    assert_eq!(midi_of(&temp.json(&format!("songs/cleared/{}", aside[0]))), 71.0);
    assert_eq!(midi_of(&temp.json(&format!("songs/{b}.json"))), 70.0);
    // A journal naming a song no longer listed rolls
    // back properly (A's moved file comes back), whatever its phase.
    for phase in ["swapped", "loaded"] {
        let (temp, a, _) = start();
        swapped(&temp, &a);
        journal(&temp, &a, "song-gone", Some(phase));
        assert_eq!(Songs::open(&temp.0).unwrap().current(), a, "{phase}");
        assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0, "{phase}");
        assert!(!temp.path(&format!("songs/{a}.json")).exists(), "{phase}");
    }
    // Loaded, its save never landed: B opens with its own file.
    let (temp, a, b) = start();
    swapped(&temp, &a);
    journal(&temp, &a, &b, Some("loaded"));
    assert_eq!(Songs::open(&temp.0).unwrap().current(), b);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 70.0);
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0);
    // Loaded and edited: the edit is B's, B's older file kept aside.
    let (temp, a, b) = start();
    swapped(&temp, &a);
    write(&temp, FILE_NAME, &song(72.0, None));
    journal(&temp, &a, &b, Some("loaded"));
    assert_eq!(Songs::open(&temp.0).unwrap().current(), b);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 72.0);
    assert_eq!(temp.files("songs/cleared").len(), 1);
}

#[test]
fn an_interrupted_open_from_an_older_note_resolves_as_it_did() {
    // A journal with no phase (an older NOTE): its own rules, unchanged.
    let temp = Temp::new();
    write(&temp, FILE_NAME, &song(60.0, None));
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let b = songs.create().unwrap();
    write(&temp, &format!("songs/{b}.json"), &song(70.0, None));
    drop(songs);
    // After the journal, before the move: A stays.
    journal(&temp, &a, &b, None);
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.current(), a);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 60.0);
    drop(songs);
    // After the move, before the load: the target opened (as that NOTE did).
    fs::rename(temp.path(FILE_NAME), temp.path(&format!("songs/{a}.json"))).unwrap();
    journal(&temp, &a, &b, None);
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.current(), b);
    assert_eq!(midi_of(&temp.json(FILE_NAME)), 70.0);
    assert_eq!(midi_of(&temp.json(&format!("songs/{a}.json"))), 60.0);
    assert!(!temp.path(&format!("songs/{b}.json")).exists());
    drop(songs);
    // From an empty song, B loaded and saved: B.
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let b = songs.create().unwrap();
    write(&temp, &format!("songs/{b}.json"), &song(70.0, None));
    drop(songs);
    write(&temp, FILE_NAME, &song(70.0, None));
    let mut index = temp.json("songs/index.json");
    index["opening"] = json!({"from": a, "to": b, "fromEmpty": true});
    write(&temp, "songs/index.json", &index);
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.current(), b);
    assert!(!temp.path(&format!("songs/{a}.json")).exists(), "A is still empty");
    assert!(!temp.path(&format!("songs/{b}.json")).exists(), "no duplicate");
}

#[test]
fn an_open_from_an_empty_song_and_to_one_keeps_both_empty() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let b = songs.create().unwrap();
    let mut session = Session::start(&temp.0);
    open_song(&mut songs, &mut session, &b);
    assert_eq!(songs.current(), b);
    assert!(!temp.path(FILE_NAME).exists());
    assert!(!temp.path(&format!("songs/{a}.json")).exists());
    assert!(songs.list().iter().all(|l| l.empty));
    session.close();
}

#[test]
fn a_damaged_or_newer_list_is_never_overwritten() {
    let temp = Temp::new();
    write(
        &temp,
        "songs/index.json",
        &json!({"version": 9, "current": "x", "songs": []}),
    );
    let before = fs::read(temp.path("songs/index.json")).unwrap();
    assert!(Songs::open(&temp.0).is_err());
    assert_eq!(fs::read(temp.path("songs/index.json")).unwrap(), before);
    // One that cannot be got at is not damage either.
    use std::os::unix::fs::PermissionsExt;
    let index = temp.path("songs/index.json");
    fs::set_permissions(&index, fs::Permissions::from_mode(0o000)).unwrap();
    assert!(Songs::open(&temp.0).is_err());
    fs::set_permissions(&index, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(&index).unwrap(), before);
    assert!(temp.files("songs/unreadable").is_empty());
}

#[test]
fn a_damaged_list_is_kept_aside_and_rebuilt_with_the_names_it_still_holds() {
    let temp = Temp::new();
    let (named, other, gone, open);
    {
        let mut songs = Songs::open(&temp.0).unwrap();
        open = songs.current().to_owned();
        named = songs.adopt(&song(61.0, None), Some("Night bus")).unwrap();
        other = songs.adopt(&song(62.0, None), None).unwrap();
        gone = songs.adopt(&song(63.0, None), Some("Old one")).unwrap();
        songs.delete(&gone).unwrap();
        songs.rename(&open, "Kitchen").unwrap();
    }
    write(&temp, "current-loop.json", &song(60.0, None));
    let whole = fs::read_to_string(temp.path("songs/index.json")).unwrap();
    // Cut off at the end: what comes before still reads.
    let cut = &whole[..whole.len() - 20];
    for damaged in [cut.to_owned(), "{not json".to_owned()] {
        fs::write(temp.path("songs/index.json"), &damaged).unwrap();
        let mut songs = Songs::open(&temp.0).unwrap();
        assert!(songs.take_notice().is_some_and(|n| n.contains("unreadable")));
        assert_eq!(songs.take_notice(), None);
        let list = songs.list();
        assert_eq!(list.len(), 3, "{list:?}");
        let name = |id: &str| list.iter().find(|l| l.entry.id == id).unwrap().entry.name.clone();
        assert!(list.iter().any(|l| l.entry.id == named) && list.iter().any(|l| l.entry.id == other));
        assert_eq!(songs.trashed()[0].entry.id, gone);
        if damaged != "{not json" {
            assert_eq!(songs.current(), open);
            assert_eq!(name(&named).as_deref(), Some("Night bus"));
            assert_eq!(songs.trashed()[0].entry.name.as_deref(), Some("Old one"));
        } else {
            assert_eq!(name(songs.current()), None, "the autosave is a song of its own");
        }
        assert_eq!(midi_of(&temp.json("current-loop.json")), 60.0);
        let kept = temp.files("songs/unreadable");
        assert!(kept.iter().any(|f| fs::read_to_string(temp.path(&format!("songs/unreadable/{f}"))).unwrap() == damaged));
    }
    // A list that is gone beside songs is rebuilt too.
    fs::remove_file(temp.path("songs/index.json")).unwrap();
    let songs = Songs::open(&temp.0).unwrap();
    assert_eq!(songs.list().len(), 3);
}

#[test]
fn one_note_at_a_time_holds_the_song_list() {
    let temp = Temp::new();
    let songs = Songs::open(&temp.0).unwrap();
    assert!(Songs::open(&temp.0).err().unwrap().contains("another NOTE"));
    drop(songs);
    assert!(Songs::open(&temp.0).is_ok());
}

#[test]
fn ids_and_names_are_checked() {
    assert!(valid_id("song-18f3a-1"));
    for bad in ["", "../x", "a/b", "a.json", &"a".repeat(65)] {
        assert!(!valid_id(bad), "{bad}");
    }
    assert_eq!(clean_name(" a \n b "), Some("a b".into()));
    assert_eq!(clean_name(""), None);
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    assert!(songs.open_song("../current-loop", &mut Never).is_err());
    assert!(songs.delete("../current-loop").is_err());
}

/// A three-track song (tracks 2 and 3 with notes), as the desktop keeps it.
fn three_tracks(midi: f64) -> Value {
    json!({"version":3,"length":4,"tracks":3,"layers":[
        {"track":0,"notes":[{"id":1,"midi":midi,"velocity":0.7,"beat":0,"duration":1}]},
        {"track":1,"notes":[{"id":2,"midi":midi + 4.0,"velocity":0.7,"beat":1,"duration":1}]},
        {"track":2,"notes":[{"id":3,"midi":midi + 7.0,"velocity":0.7,"beat":2,"duration":1}]}],
        "instruments":["glass","rhodes","organ","glass"],"bpm":120,"savedAt":1})
}

/// Song management after music has played, as the owner does it: songs
/// with their own mixes (faders, a rack on a strip, sound fields on tracks
/// the next song does not have), an older song with no mix; open, delete
/// the open song, delete one that is not open, delete the only song, then
/// choose the new song's instrument. Audio keeps running throughout (a song
/// opening with its mix must not be refused by the renderer as "Renderer
/// rejected mixer configuration"), a new song keeps one track, and a
/// deleted song's own file (its tracks, its mix) is untouched by the rest.
#[test]
fn song_actions_after_music_keep_audio_running_and_each_song_its_own() {
    use note_core::mixer::Key;
    use note_core::rack::{RackAction, RackStrip};
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let a = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.run(0.2).unwrap();
    // Song A: three tracks, its own faders, a rack on track 3, a field on track 2.
    let doc: looper::Document = note_core::loop_format::sanitize_audio(&three_tracks(60.0), note_core::config::TRACK_COUNT)
        .unwrap()
        .into();
    session.host.loop_command(looper::Command::Load(doc, String::new())).unwrap();
    session.settle();
    session.host.edit_song_mix(|h| h.set_mixer(0, Key::Level, -9.0)).unwrap();
    session.host.edit_song_mix(|h| h.set_mixer(2, Key::Pan, 0.5)).unwrap();
    session
        .host
        .rack(RackAction::Add { strip: RackStrip::Track(2), unit_type: "eq".into(), at: None }, None)
        .unwrap();
    session.host.choose_track_sound(1, Some("dusty-vinyl"), None).unwrap();
    session.play(60);
    session.settle();
    assert_eq!(session.tracks_in_use(), Some(3));

    // Song B, new: one track, then its own mix (the faders back at their defaults).
    let (b, _) = songs.new_song(&mut Live::new(&mut session)).unwrap();
    session.settle();
    session.run(0.5).expect("a new song after music");
    assert_eq!(session.tracks_in_use(), Some(1));
    session.record(72.0);
    session.host.edit_song_mix(|h| h.reset_mixer(None)).unwrap();
    session.play(72);
    session.settle();
    // Song C: an older song, saved before songs kept a mix.
    let c = songs.adopt(&song(64.0, None), Some("old")).unwrap();

    // Back to A: its mix (not B's) opens with it, after music.
    open_song(&mut songs, &mut session, &a);
    session.run(0.5).expect("a song opens with its own mix after music");
    assert_eq!(session.host.song_mix().to_value()["mixer"]["track0"]["level"], json!(-9.0));
    assert_eq!(session.tracks_in_use(), Some(3));
    session.play(60);
    // Delete A while it is open: another song opens with its mix.
    songs.delete_song(&a, &mut Live::new(&mut session)).unwrap();
    session.settle();
    session.run(0.5).expect("deleting the open song keeps audio running");
    assert_ne!(songs.current(), a);
    let trashed = format!("songs/trash/{a}.json");
    let a_file = temp.json(&trashed);
    assert_eq!(a_file["tracks"], json!(3));
    assert_eq!(a_file["mix"]["mixer"]["track0"]["level"], json!(-9.0));
    session.play(64);
    // Open the older song (no mix) and back, then delete one that is not open.
    let other = if songs.current() == b { c.clone() } else { b.clone() };
    open_song(&mut songs, &mut session, &other);
    session.run(0.5).expect("opening a song without a mix");
    session.play(65);
    let not_open = if other == b { c.clone() } else { b.clone() };
    songs.delete_song(&not_open, &mut Live::new(&mut session)).unwrap();
    session.settle();
    session.run(0.5).expect("deleting a song that is not open");
    // Delete the only song: a new empty one opens.
    songs.delete_song(&other, &mut Live::new(&mut session)).unwrap();
    session.settle();
    session.run(0.5).expect("deleting the only song");
    assert_eq!(songs.list().len(), 1);
    assert_eq!(session.tracks_in_use(), Some(1));
    // The new song's instrument: still one track, none of A's fields.
    session
        .host
        .set_track_instrument(0, note_native_audio::control::Instrument::Rhodes)
        .unwrap();
    session.run(0.5).unwrap();
    session.host.choose_track_sound(0, Some("worn-cassette"), None).unwrap();
    session.run(0.5).unwrap();
    session.settle();
    assert_eq!(session.tracks_in_use(), Some(1), "choosing the new song's sound keeps one track");
    assert!(session.host.sound_snapshot().song.tracks.iter().skip(1).all(|t| t.attitude.is_none()));
    session.play(60);
    assert_eq!(temp.json(&trashed), a_file, "A's own file is untouched");
    drop(songs);
    session.close();
}

#[test]
fn duplicate_keeps_the_latest_music_take_effects_and_mix_without_switching() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let mut session = Session::start(&temp.0);
    let current = songs.current().to_owned();
    let owner = songs.published();
    assert_eq!(owner.recording_song().as_deref(), Some(current.as_str()));
    write(&temp, "audio/take-1.wav", &json!("take-1"));
    let mut music = song(60.0, Some("take-1"));
    music["version"] = json!(8);
    music["names"] = json!(["Keys", "Voice"]);
    music["racks"] = json!({"volume":{"master":[[0.0,0.0],[2.0,1.0]],"track1":[[1.0,0.5]]},
        "master":{"units":[{"type":"phaser","id":"p","values":{}}]}});
    session.load_value(&music);
    // The mixer edit is still due. Duplicate must pass the save barrier.
    session
        .host
        .edit_song_mix(|h| h.set_mixer(0, note_core::mixer::Key::Level, -9.0))
        .unwrap();
    let mut engine = Live::new(&mut session);
    let copy = songs.duplicate(&current, "Night bus", &mut engine).unwrap();
    let second = songs.duplicate(&current, "Night bus", &mut engine).unwrap();
    assert_eq!(engine.saves, 2);
    let saved = temp.json(FILE_NAME);
    assert_eq!(saved["mix"]["mixer"]["track0"]["level"], -9.0);
    assert_eq!(saved["racks"]["volume"], music["racks"]["volume"]);
    assert_eq!(saved["racks"]["master"], music["racks"]["master"]);
    assert_eq!(saved["layers"][1]["audio"]["id"], "take-1");
    assert_eq!(songs.read_song(&copy).unwrap(), Some(saved.clone()));
    assert_eq!(songs.read_song(&second).unwrap(), Some(saved.clone()));
    let name = |id: &str| {
        songs
            .list()
            .into_iter()
            .find(|s| s.entry.id == id)
            .unwrap()
            .entry
            .name
            .unwrap()
    };
    assert_eq!(name(&copy), "Night bus copy");
    assert_eq!(name(&second), "Night bus copy 2");
    // A noncurrent source is read from its own file. Its mix, music and
    // references stay intact even when the source is later deleted.
    let third = songs.duplicate(&copy, "ignored", &mut engine).unwrap();
    assert_eq!(engine.saves, 2);
    assert_eq!(songs.current(), current);
    assert_eq!(owner.recording_song().as_deref(), Some(current.as_str()));
    assert_eq!(temp.json(FILE_NAME), saved);
    songs.delete(&copy).unwrap();
    drop(engine);
    session.record(69.0);
    assert_eq!(songs.read_song(&third).unwrap(), Some(saved.clone()));
    assert_eq!(temp.files("audio"), vec!["take-1.wav"]);
    open_song(&mut songs, &mut session, &third);
    assert_eq!(owner.recording_song().as_deref(), Some(third.as_str()));
    assert_eq!(session.midi(), Some(60.0));
    assert_eq!(
        temp.json(FILE_NAME)["racks"]["volume"],
        music["racks"]["volume"]
    );
    session.close();
}

#[test]
fn duplicate_rolls_back_on_index_failure_and_reserves_room_for_the_suffix() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let mut session = Session::start(&temp.0);
    let mut engine = Live::new(&mut session);
    let source = songs
        .adopt(&song(65.0, None), Some(&"∞".repeat(MAX_NAME_CHARS)))
        .unwrap();
    let before = temp.files("songs");
    songs.fail_index_writes(&[1]);
    assert!(songs.duplicate(&source, "unused", &mut engine).is_err());
    assert_eq!(temp.files("songs"), before);
    assert_eq!(songs.list().len(), 2);
    let id = songs.duplicate(&source, "unused", &mut engine).unwrap();
    let name = songs
        .list()
        .into_iter()
        .find(|s| s.entry.id == id)
        .unwrap()
        .entry
        .name
        .unwrap();
    assert_eq!(name.chars().count(), MAX_NAME_CHARS);
    assert!(name.ends_with(" copy"));
    drop(engine);
    session.close();
}

#[test]
fn history_protects_the_first_edit_and_restores_independent_copies_with_take_and_mix() {
    let temp = Temp::new();
    let mut music = song(60.0, Some("take-1"));
    music["version"] = json!(8);
    music["names"] = json!(["Keys", "Voice"]);
    music["mix"] = json!({"mixer":{"track0":{"level":-9.0}}});
    music["racks"] = json!({"volume":{"master":[[0.0,0.0],[2.0,1.0]],"track1":[[1.0,0.5]]},
        "master":{"units":[{"type":"phaser","id":"p","values":{}}]}});
    write(&temp, FILE_NAME, &music);
    let mut songs = Songs::open(&temp.0).unwrap();
    let id = songs.current().to_owned();
    let mut session = Session::start(&temp.0);
    session.record(69.0);
    let latest = temp.json(FILE_NAME);
    let versions = songs.version_history(&id).unwrap();
    let prior = versions.last().expect("old document is retained");
    assert_eq!(prior["recovered"], false);
    let token = prior["id"].as_str().unwrap();
    assert!(songs.restore_version(&id, "Test", "../index.json").is_err());
    let before = temp.files("songs");
    songs.fail_index_writes(&[1]);
    assert!(songs.restore_version(&id, "Test", token).is_err());
    assert_eq!(before, temp.files("songs"), "rolled back a failed restore");

    let (first, missing) = songs.restore_version(&id, "Test", token).unwrap();
    assert_eq!(missing, 1, "missing take reported without losing the reference");
    assert_eq!(songs.read_song(&first).unwrap().as_ref(), Some(&music));
    write(&temp, "audio/take-1.wav", &json!("audio"));
    let (second, missing) = songs.restore_version(&id, "Test", token).unwrap();
    assert_eq!(missing, 0);
    assert_ne!(first, second);
    assert_eq!(songs.read_song(&second).unwrap().as_ref(), Some(&music));
    assert!(songs.list().iter().any(|s| s.entry.name.as_deref() == Some("Test restored 2")));
    assert_eq!(songs.current(), id);
    assert_eq!(temp.json(FILE_NAME), latest);
    assert_eq!(session.midi(), Some(69.0));
    session.clear();
    assert!(songs.version_history(&id).unwrap().len() > versions.len());
    session.close();
    drop(songs);

    let mut reopened = Songs::open(&temp.0).unwrap();
    let versions = reopened.version_history(&id).unwrap();
    let (saved, _) = reopened.restore_version(&id, "Test", versions[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(reopened.read_song(&saved).unwrap(), Some(latest));
    assert_eq!(temp.json("audio/take-1.wav"), "audio");
}

#[test]
fn song_swaps_never_offer_another_songs_history() {
    let temp = Temp::new();
    let mut songs = Songs::open(&temp.0).unwrap();
    let mut session = Session::start(&temp.0);
    let a = songs.current().to_owned();
    session.record(60.0);
    session.record(61.0);
    let b = songs.adopt(&song(70.0, None), Some("B")).unwrap();
    open_song(&mut songs, &mut session, &b);
    session.record(71.0);
    open_song(&mut songs, &mut session, &a);
    for (song, expected) in [(&a,60.0),(&b,70.0)] {
        let versions = songs.version_history(song).unwrap();
        assert!(!versions.is_empty());
        for v in versions {
            let (copy, _) = songs.restore_version(song, "Copy", v["id"].as_str().unwrap()).unwrap();
            assert_eq!(midi_of(&songs.read_song(&copy).unwrap().unwrap()), expected);
        }
    }
    assert_eq!(session.midi(), Some(61.0));
    session.close();
}
