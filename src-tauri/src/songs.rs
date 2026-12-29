//! The Library's songs (rust/native-window/src/songs.rs keeps them on disk).
//! One command, `desktop_songs`, with one action per call. An open is one
//! call: the songs run the whole transaction against the session
//! (`Songs::open_song` with `SongEngine`), so a page reload cannot leave it
//! half done. What the songs are doing is published on the state lane
//! (`StateChange::Songs`); the page keeps no copy of it.
use crate::export::progress::Exports;
use note_desktop_protocol as wire;
use note_native_window::{
    session::Status,
    songs::{self, Act, Listed, OpenPhase, Phase, Published, Songs},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

/// The song list, or why it is unavailable (another NOTE holds it, or its
/// file could not be read: it is then left exactly as it is). `published`
/// is its phase, readable without its lock; `exports` is the one export at a
/// time and how the last one ended (crate::export::progress).
#[derive(Clone)]
pub struct State {
    songs: Arc<Mutex<Result<Songs, String>>>,
    pub(crate) published: Published,
    pub exports: Exports,
    /// Song files from Finder waiting for the page (crate::song_file).
    pub files: crate::song_file::Waiting,
    /// Instrument files from Finder waiting for the page (crate::instrument_file).
    pub instruments: crate::song_file::Waiting,
}

/// Open the list before the session restores `current-loop.json`: an open a
/// crash interrupted is resolved first.
pub fn start(data_dir: &Path) -> State {
    let songs = Songs::open(data_dir);
    if let Err(error) = &songs {
        note_native_audio::report!("NOTE songs: {error}");
    }
    let published = songs.as_ref().map(Songs::published).unwrap_or_default();
    State {
        songs: Arc::new(Mutex::new(songs)),
        published,
        exports: Exports::default(),
        files: Default::default(),
        instruments: crate::song_file::Waiting::instruments(),
    }
}

/// The looper is in a pass: it records, counts in or waits for a first note
/// (the looper's one published rule, `Phase::in_pass`).
pub fn passing(status: &Status) -> bool {
    status
        .audio
        .as_ref()
        .and_then(|a| a.looper.as_ref())
        .is_some_and(|l| l.state.phase.in_pass())
}

impl State {
    /// Words for the page, said when it first reads the list.
    pub fn say(&self, words: String) {
        if let Ok(songs) = self.songs.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            songs.say(words);
        }
    }
    /// Keep the current song stable through a live assistant read or edit.
    pub fn with_current<T>(&self, run: impl FnOnce(&str) -> Result<T, String>) -> Result<T, String> {
        let guard = self.songs.try_lock().map_err(|_| "NOTE is switching or saving songs. Try again.")?;
        let songs = guard.as_ref().map_err(Clone::clone)?;
        songs::admit(Act::Export, &songs.phase(), false)?;
        run(songs.current())
    }
    /// Wait until no song open is running (an open holds the list for its
    /// whole transaction: journal, file moves, load, save), for at most
    /// `limit`. A close waits for it before its saving starts, so the
    /// closing save never runs beside a half-opened song. New opens are
    /// refused meanwhile: the
    /// session is closing. False when the open is still running at `limit`.
    pub fn wait_idle(&self, limit: std::time::Duration) -> bool {
        let start = std::time::Instant::now();
        loop {
            if self.songs.try_lock().is_ok() {
                return true;
            }
            if start.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    /// The songs' one rule (`songs::admit`), for `act` now.
    pub fn admit(&self, act: Act, status: &Status) -> Result<(), String> {
        songs::admit(act, &self.published.get(), passing(status)).map_err(str::to_owned)
    }
    /// What the page reads on the state lane.
    pub fn state(&self) -> wire::SongsState {
        let opening = match self.published.get() {
            Phase::Idle => None,
            Phase::Opening { from, to, step } => Some(wire::SongOpening {
                from,
                to,
                step: match step {
                    None => wire::SongStep::Saving,
                    Some(OpenPhase::Prepared) => wire::SongStep::Prepared,
                    Some(OpenPhase::Swapped) => wire::SongStep::Swapped,
                    Some(OpenPhase::Loading) => wire::SongStep::Loading,
                    Some(OpenPhase::Loaded) => wire::SongStep::Loaded,
                },
            }),
        };
        let mut state = self.exports.state(opening);
        state.files_waiting = self.files.count();
        state.instruments_waiting = self.instruments.count();
        state
    }
    /// The page reloaded: an open left in the journal (one whose rollback
    /// could not be written) is resolved now. A running open holds the list
    /// and finishes on its own, so this never waits for it.
    pub fn reconcile_after_reload(&self) {
        if let Ok(mut guard) = self.songs.try_lock() {
            if let Ok(songs) = guard.as_mut() {
                if let Err(error) = songs.reconcile() {
                    note_native_audio::report!("NOTE songs: {error}");
                }
            }
        }
    }
    /// An export's music: `capture` reads the session (its song and
    /// preferences), and song `id`'s saved music comes with it (`None` for
    /// `id`, or the open song's id: the session's music is that song's;
    /// `Some(None)`: an empty song). The open song needs no list, so it
    /// exports while the list is unavailable. Both happen under the list's lock,
    /// so no open can finish in between (another song's export would then
    /// take the session's music for its own); while an open is under way
    /// the session may hold either song, and the export is refused. File
    /// work: call off the main thread.
    pub fn export_music<T>(
        &self,
        id: Option<&str>,
        capture: impl FnOnce() -> Result<T, String>,
    ) -> Result<(T, Option<Option<Value>>), String> {
        let guard = self.songs.lock().unwrap_or_else(|e| e.into_inner());
        let songs = match (guard.as_ref(), id) {
            // No list: nothing can open either, and the open song needs none.
            (Err(_), None) => return Ok((capture()?, None)),
            (Err(error), Some(_)) => return Err(format!("Your songs are unavailable: {error}")),
            (Ok(songs), _) => songs,
        };
        songs::admit(Act::Export, &songs.phase(), false)?;
        let saved = match id {
            Some(id) if id != songs.current() => Some(songs.read_song(id)?),
            _ => None,
        };
        Ok((capture()?, saved))
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    List,
    /// New song: a fresh empty song opens; the open one is kept.
    New,
    Open { id: String },
    Rename { id: String, name: String },
    /// Keep the current song open. The page provides the localized default name.
    Duplicate { id: String, name: String },
    VersionHistory { id: String },
    RestoreVersion { id: String, name: String, version: String },
    /// Recoverably; the open song first gives way to another.
    Delete { id: String },
    /// Take a deleted song out of Recently deleted for good: to the Mac's Trash.
    Remove { id: String },
    /// Undo a delete; `open`: it was the open song, and opens again.
    Restore {
        id: String,
        #[serde(default)]
        open: bool,
    },
    Touch {
        #[serde(rename = "firstTake")]
        first_take: bool,
    },
}

/// Whether a song may open now (New, Open, a Delete of the open song, a
/// Restore that reopens it), from the session's one published phase: only
/// while it runs; a missing output still edits. Not while it starts (the
/// saved song or preferences are still loading), and not once a close is
/// pending: an open journals and swaps `current-loop.json`, which the
/// closing save is about to write.
fn open_admitted(phase: wire::SessionPhase) -> Result<(), String> {
    use wire::SessionPhase as P;
    match phase {
        P::Ready | P::Degraded => Ok(()),
        P::Starting => Err("Your session is still loading. Try again in a moment.".into()),
        P::Closing | P::Closed => Err("NOTE is saving before closing.".into()),
        P::Failed => Err("Native audio has stopped. Reload NOTE to reconnect.".into()),
    }
}

/// Whether the open song may be left for another now (an open, New song, a
/// song file): the engine must agree. The session runs (not loading, not
/// closing), it is not in a pass, and its save has not failed.
pub fn admit_open(songs: &Songs, handle: &note_native_window::session::Handle) -> Result<(), String> {
    let status = handle.snapshot();
    open_admitted(crate::delivery::phase(handle.lifecycle().phase(), &status))?;
    if status.storage.error.is_some() {
        return Err("This song could not be saved, so another one cannot open yet. Retry saving first.".into());
    }
    songs::admit(Act::Open, &songs.phase(), passing(&status)).map_err(str::to_owned)
}

impl State {
    /// Run `work` on the song list off the main thread, as a song action
    /// does: it holds the list for its whole run (no open can start or
    /// finish meanwhile), after an unresolved open is resolved. Refused at
    /// once while an open runs.
    pub async fn with_list<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Songs) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        if !matches!(self.published.get(), Phase::Idle) && self.songs.try_lock().is_err() {
            return Err("One moment: a song is still opening.".into());
        }
        let shared = self.songs.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            let songs = guard.as_mut().map_err(|error| format!("Your songs are unavailable: {error}"))?;
            let _ = songs.reconcile();
            work(songs)
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

/// A removed song goes to the Mac's Trash, as deleted instruments and chains
/// do, never straight off the disk.
fn to_trash() -> impl FnMut(&Path) -> Result<(), String> {
    let stand_in = crate::instrument_file::qa_trash();
    move |path: &Path| {
        note_native_audio::trash::move_to_trash(path, stand_in.as_deref())
            .map_err(|_| "macOS couldn't move the song to the Trash. Nothing was deleted.".to_owned())
    }
}

fn list(songs: &Songs) -> Value {
    json!({
        "current": songs.current(),
        "undoable": songs.undoable(),
        "songs": songs.list().iter().map(Listed::value).collect::<Vec<_>>(),
        "deleted": songs.trashed().iter().map(|t| t.value()).collect::<Vec<_>>(),
    })
}

/// File work (a song is up to 16 MiB) and an open's wait on the session run
/// off the main thread.
#[tauri::command]
pub async fn desktop_songs(
    version: u32,
    action: Action,
    state: tauri::State<'_, State>,
    desktop: tauri::State<'_, crate::Desktop>,
) -> Result<Value, String> {
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    // A running open holds the list until it ends: song actions that would
    // wait for it are refused at once instead.
    if !matches!(action, Action::List | Action::Rename { .. } | Action::Touch { .. })
        && !matches!(state.published.get(), Phase::Idle)
        && state.songs.try_lock().is_err()
    {
        return Err("One moment: a song is still opening.".into());
    }
    let handle = desktop.handle.clone();
    let shared = state.songs.clone();
    let mut engine = desktop.song_engine();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        let songs = guard.as_mut().map_err(|error| format!("Your songs are unavailable: {error}"))?;
        // An open left unresolved is resolved first (its error waits for the
        // next action, which tries again).
        let _ = songs.reconcile();
        let opens = match &action {
            Action::New | Action::Open { .. } => true,
            Action::Restore { open, .. } => *open,
            Action::Delete { id } => songs.current() == id,
            _ => false,
        };
        if opens || matches!(&action, Action::Duplicate { .. }) {
            admit_open(songs, &handle)?;
        }
        // An action that opened a song answers with the looper's revision once
        // it held it: the page's view waits for that before going on.
        let revision = match action {
            Action::List => {
                songs.expire(songs::now_ms(), to_trash());
                let mut reply = list(songs);
                if let Some(notice) = songs.take_notice() {
                    reply["notice"] = json!(notice);
                }
                return Ok(reply);
            }
            Action::Remove { id } => songs.let_go(&id, to_trash()).map(|_| None)?,
            Action::New => {
                let (id, revision) = songs.new_song(&mut engine)?;
                return Ok(json!({"id": id, "list": list(songs), "revision": revision}));
            }
            Action::Open { id } => Some(songs.open_song(&id, &mut engine)?),
            Action::Rename { id, name } => songs.rename(&id, &name).map(|_| None)?,
            Action::VersionHistory { id } => {
                // Flush a just-edited song first when possible. A save fault
                // must never block access to its older or interrupted saves.
                if songs.current() == id && admit_open(songs, &handle).is_ok() {
                    let _ = songs.save_open_song(&mut engine);
                }
                return Ok(Value::Array(songs.version_history(&id)?));
            }
            Action::RestoreVersion { id, name, version } => {
                let status = handle.snapshot();
                open_admitted(crate::delivery::phase(handle.lifecycle().phase(), &status))?;
                songs::admit(Act::Open, &songs.phase(), passing(&status)).map_err(str::to_owned)?;
                let (id, missing) = songs.restore_version(&id, &name, &version)?;
                return Ok(json!({"id": id, "list": list(songs), "missingAudio": missing}));
            }
            Action::Duplicate { id, name } => {
                let id = songs.duplicate(&id, &name, &mut engine)?;
                return Ok(json!({"id": id, "list": list(songs)}));
            }
            Action::Delete { id } => songs.delete_song(&id, &mut engine)?,
            Action::Restore { id, open } => songs.restore_song(&id, open, &mut engine)?,
            Action::Touch { first_take } => songs.touch(first_take).map(|_| None)?,
        };
        let mut reply = list(songs);
        if let Some(revision) = revision {
            reply["revision"] = json!(revision);
        }
        // Instruments the song named that were deleted: its tracks play the Piano.
        if let Some(notice) = engine.notice() {
            reply["notice"] = json!(notice);
        }
        Ok(reply)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(songs: Result<Songs, String>) -> State {
        let published = songs.as_ref().map(Songs::published).unwrap_or_default();
        State {
            songs: Arc::new(Mutex::new(songs)),
            published,
            exports: Exports::default(),
            files: Default::default(),
            instruments: crate::song_file::Waiting::instruments(),
        }
    }

    /// A song opens only while the session runs: never while it still
    /// loads, and never once a close is pending (the page may still be
    /// draining, but an open's swap of current-loop.json must not race the
    /// closing save).
    #[test]
    fn a_song_opens_only_while_the_session_runs() {
        use wire::SessionPhase as P;
        assert!(open_admitted(P::Ready).is_ok());
        assert!(open_admitted(P::Degraded).is_ok(), "no output still edits");
        for phase in [P::Starting, P::Closing, P::Closed, P::Failed] {
            assert!(open_admitted(phase).is_err(), "{phase:?}");
        }
        // The lifecycle's Preparing admits drained commands, but the
        // published phase is Closing: no open starts under a close.
        use note_native_audio::lifecycle::Phase;
        let status = note_native_window::session::Status {
            ready: true,
            ..Default::default()
        };
        assert_eq!(crate::delivery::phase(Phase::Preparing, &status), P::Closing);
        assert!(Phase::Preparing.admits_commands());
    }

    /// A close waits for a running song open (which holds the list) before
    /// its saving starts, within a limit.
    #[test]
    fn a_close_waits_for_a_running_open() {
        let state = state(Err("unavailable".into()));
        assert!(state.wait_idle(std::time::Duration::ZERO), "nothing opening");
        let held = state.songs.clone();
        let (started, running) = std::sync::mpsc::channel();
        let open = std::thread::spawn(move || {
            let _guard = held.lock().unwrap();
            started.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(150));
        });
        running.recv().unwrap();
        assert!(!state.wait_idle(std::time::Duration::from_millis(20)), "still opening");
        let start = std::time::Instant::now();
        assert!(state.wait_idle(std::time::Duration::from_secs(5)), "it ends");
        assert!(start.elapsed() >= std::time::Duration::from_millis(50));
        open.join().unwrap();
    }

    /// The list is unavailable (another NOTE holds it, or its file is
    /// unreadable): the open song still exports, as the session holds it.
    #[test]
    fn the_open_song_exports_while_the_song_list_is_unavailable() {
        let state = state(Err("Another NOTE has your songs open.".into()));
        let (captured, saved) = state.export_music(None, || Ok("session")).unwrap();
        assert_eq!((captured, saved), ("session", None), "the open song needs no list");
        let other = state.export_music(Some("song-2"), || Ok(())).unwrap_err();
        assert!(other.contains("unavailable"), "{other}");
    }

    /// The session's music and which song is open are read in one step: no
    /// open can finish in between and make another song's export use the
    /// session's music.
    #[test]
    fn an_export_reads_the_session_and_the_open_song_in_one_step() {
        let dir = std::env::temp_dir().join(format!("note-export-songs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = state(Songs::open(&dir));
        let (open, other) = {
            let mut guard = state.songs.lock().unwrap();
            let songs = guard.as_mut().unwrap();
            (songs.current().to_owned(), songs.create().unwrap())
        };
        for id in [None, Some(open.as_str()), Some(other.as_str())] {
            let (held, saved) = state
                .export_music(id, || Ok(state.songs.try_lock().is_err()))
                .unwrap();
            assert!(held, "{id:?}: no open can finish while the session is read");
            assert_eq!(saved.is_some(), id == Some(other.as_str()), "{id:?}");
        }
        drop(state);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
