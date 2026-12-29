//! Stems export (`desktop_export` of kind `stems`): NOTE asks for a folder,
//! and the song's stems folder (`note_native_audio::bounce::write_stems`:
//! each track with parts and the drums, as heard and dry, the mix, combined and per-part MIDI when present
//! and `info.txt`) appears inside it, whole or not at all. Its name is the
//! first free one of `<Song> stems`, `<Song> stems 2`, …: nothing there is
//! ever replaced. The renders run on a worker thread of their own and report
//! "render N of M" on the state lane; Stop ends them with nothing left
//! behind (the engine writes into a staging folder it removes).
use super::progress::{Exporting, Exports, Progress};
use note_desktop_protocol::{self as wire, ExportKind};
use note_native_audio::bounce::{self, Format, Setup, Song, Stop};
use std::path::{Path, PathBuf};
use tauri_plugin_dialog::DialogExt;

/// The most numbered names tried for one folder (`<Song> stems 999`).
const MOST_NAMES: u32 = 999;

/// Export `song` (called `name`) as stems in `format` into a folder the
/// player chooses. `None`: the chooser was cancelled. Refused before the
/// chooser when the song has no part to make a stem of.
pub(super) async fn export(
    app: &tauri::AppHandle,
    name: &str,
    song: Song,
    setup: Setup,
    format: Format,
    busy: &Exporting,
    exports: &Exports,
) -> Result<Option<wire::ExportReceipt>, String> {
    if bounce::strips(&song.document).is_empty() {
        return Err(NO_PARTS.into());
    }
    let dialog = app
        .dialog()
        .file()
        .set_title("Choose where to save the universal folder")
        .set_can_create_directories(true);
    busy.choosing();
    let parent = match super::qa_folder().await? {
        Some(dir) => dir,
        None => {
            let chosen = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_folder())
                .await
                .map_err(|e| e.to_string())?;
            let Some(chosen) = chosen else { return Ok(None) };
            chosen.into_path().map_err(|e| e.to_string())?
        }
    };
    let (progress, stop) = (busy.progress(), busy.stop());
    progress.phase(wire::ExportPhase::Preparing);
    let title = name.to_owned();
    let worker = std::thread::Builder::new()
        .name("note-export-stems".into())
        .spawn(move || {
                // A bounce must not take cores from the live session
                // (note_native_audio::thread_class).
                note_native_audio::thread_class::enter(note_native_audio::thread_class::ThreadClass::Utility);
            write(&parent, &title, song, &setup, format, Some(stop), &progress)
        })
        .map_err(|e| e.to_string())?;
    let receipt = tauri::async_runtime::spawn_blocking(move || {
        worker.join().unwrap_or_else(|_| Err("The export stopped unexpectedly.".into()))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| if e == bounce::STOPPED { wire::EXPORT_STOPPED.to_owned() } else { e })?;
    exports.exported(PathBuf::from(&receipt.path));
    Ok(Some(receipt))
}

/// What a song without parts says (the engine would write a mix alone).
const NO_PARTS: &str = "This song has no parts to make stems of: record a part first.";

/// The command's work once the folder is chosen: the stems folder of `song`
/// (called `title`) in the first free name inside `parent`, its renders
/// reported to `progress`. An ordinary worker thread.
fn write(
    parent: &Path,
    title: &str,
    song: Song,
    setup: &Setup,
    format: Format,
    stop: Option<Stop>,
    progress: &Progress,
) -> Result<wire::ExportReceipt, String> {
    if bounce::strips(&song.document).is_empty() {
        return Err(NO_PARTS.into());
    }
    let folder = free_folder(parent, title)?;
    let stems = bounce::write_stems(song, setup, format, title, &folder, stop, &mut |done, total| {
        progress.renders(done, total)
    })?;
    Ok(wire::ExportReceipt {
        kind: ExportKind::Stems,
        path: stems.folder.to_string_lossy().into_owned(),
        folder: parent.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        seconds: stems.frames as f64 / f64::from(stems.rate),
        missing_takes: (stems.missing_takes > 0).then_some(stems.missing_takes),
        float_for_headroom: stems.raised.then_some(true),
        loudness: None,
        true_peak: None,
    })
}

/// The first name inside `parent` that nothing holds: `<Song> stems`, then
/// `<Song> stems 2`, `<Song> stems 3`, … ([`bounce::folder_name`]).
fn free_folder(parent: &Path, title: &str) -> Result<PathBuf, String> {
    if !parent.is_dir() {
        return Err("That folder is not there any more. Choose another.".into());
    }
    let base = bounce::folder_name(title);
    (1..=MOST_NAMES)
        .map(|n| parent.join(if n == 1 { base.clone() } else { format!("{base} {n}") }))
        .find(|path| matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
        .ok_or_else(|| "That folder holds too many stems of this song. Choose another.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_core::drum_machine::{DrumEdit, DrumMachine};
    use note_native_audio::audio_input::read_wav;
    use note_native_audio::control::{Choice, Host, Instrument, Instruments};
    use note_native_audio::render::Renderer;
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    const RATE: u32 = 48_000;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("note-stems-export-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    /// Two bars at 100 BPM: Glass on track 1, a Rhodes line on track 3 named
    /// "Keys", and a drum beat.
    fn song() -> (Song, Setup) {
        let value = serde_json::json!({
            "version": 3, "length": 8,
            "instruments": [null, null, "rhodes"],
            "names": [null, null, "Keys"],
            "layers": [
                {"track": 0, "notes": [
                    {"id": 1, "midi": 60, "beat": 0, "duration": 2, "velocity": 0.7},
                    {"id": 2, "midi": 67, "beat": 4, "duration": 2, "velocity": 0.6}
                ]},
                {"track": 2, "notes": [
                    {"id": 3, "midi": 72, "beat": 1, "duration": 0.5, "velocity": 0.8},
                    {"id": 4, "midi": 74, "beat": 5, "duration": 0.5, "velocity": 0.8}
                ]}
            ]
        });
        let mut document: note_core::looper::Document =
            note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT).expect("a valid song").into();
        let mut drums = DrumMachine::default();
        for (voice, steps) in [(0, vec![0, 8]), (2, vec![4, 12])] {
            drums.apply(&DrumEdit::Paint { pattern: 0, voice, steps, on: true, velocity: None }).unwrap();
        }
        document.drums = Some(Box::new(drums));
        let (_renderer, port) = Renderer::new(RATE).unwrap();
        let settings = Host::interactive(port, RATE, None).unwrap().music_settings();
        let song = Song { range: None, document, tempo: 100.0, settings, fallback: Choice::Builtin(Instrument::Glass) };
        let setup = Setup { rate: RATE, instruments: Instruments::new(), library: None, takes: None, clip_budget: None };
        (song, setup)
    }
    /// A folder's names, without the `._` sidecars macOS writes beside
    /// files on a volume that is not APFS (an exFAT drive).
    fn listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with("._"))
            .collect();
        names.sort();
        names
    }
    fn progress() -> (Exports, Exporting) {
        let exports = Exports::default();
        let busy = exports.begin(ExportKind::Stems, "Night drive").unwrap();
        busy.choosing();
        busy.progress().phase(wire::ExportPhase::Preparing);
        (exports, busy)
    }

    /// The free name: the plain one, then numbered past anything there (a
    /// file, a folder, a link), never one already taken; a parent that is
    /// not a folder is refused.
    #[test]
    fn the_stems_folder_takes_the_first_free_name() {
        let dir = scratch("names");
        assert_eq!(free_folder(&dir, "Night drive"), Ok(dir.join("Night drive stems")));
        fs::create_dir(dir.join("Night drive stems")).unwrap();
        assert_eq!(free_folder(&dir, "Night drive"), Ok(dir.join("Night drive stems 2")));
        fs::write(dir.join("Night drive stems 2"), b"a file").unwrap();
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("Night drive stems 3")).unwrap();
        assert_eq!(free_folder(&dir, "Night drive"), Ok(dir.join("Night drive stems 4")), "a dangling link is taken too");
        assert_eq!(free_folder(&dir, "a/b"), Ok(dir.join("a b stems")), "the name is made safe");
        assert!(free_folder(&dir.join("Night drive stems 2"), "Song").is_err(), "a file is no parent");
        assert!(free_folder(&dir.join("gone"), "Song").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    /// A song without parts is refused in words, and nothing is written.
    #[test]
    fn a_song_without_parts_makes_no_folder() {
        let dir = scratch("empty");
        let (mut song, setup) = song();
        song.document.layers.clear();
        song.document.drums = None;
        let (_exports, busy) = progress();
        assert_eq!(write(&dir, "Empty", song, &setup, Format::Pcm24, None, &busy.progress()), Err(NO_PARTS.into()));
        assert!(listing(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Stopped (before the first render, or between renders), the export
    /// ends with the engine's STOPPED and the chosen folder holds exactly
    /// what it held: no stems folder, no staging folder, the folder of an
    /// earlier export untouched.
    #[test]
    fn a_stopped_export_leaves_the_folder_as_it_was() {
        let dir = scratch("stop");
        fs::create_dir(dir.join("Night drive stems")).unwrap();
        fs::write(dir.join("Night drive stems").join("Mix.wav"), b"kept").unwrap();
        let before = listing(&dir);
        let (song, setup) = song();
        let (exports, busy) = progress();
        let stop: Stop = Arc::new(AtomicBool::new(true));
        assert_eq!(write(&dir, "Night drive", song.clone(), &setup, Format::Pcm24, Some(stop), &busy.progress()), Err(bounce::STOPPED.into()));
        assert_eq!(listing(&dir), before, "stopped at once");
        // Stopped after the mix is written: the staging folder goes with it.
        let stop: Stop = Arc::new(AtomicBool::new(false));
        let progress = busy.progress();
        let (signal, lane) = (stop.clone(), exports.clone());
        let watcher = std::thread::spawn(move || {
            let start = std::time::Instant::now();
            while start.elapsed() < std::time::Duration::from_secs(120) {
                if lane.state(None).export.and_then(|e| e.renders).is_some_and(|r| r.done >= 1) {
                    signal.store(true, Ordering::Release);
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            false
        });
        let result = write(&dir, "Night drive", song, &setup, Format::Pcm24, Some(stop), &progress);
        assert!(watcher.join().unwrap(), "a render was reported");
        assert_eq!(result, Err(bounce::STOPPED.into()));
        assert_eq!(listing(&dir), before, "stopped between renders");
        assert_eq!(fs::read(dir.join("Night drive stems").join("Mix.wav")).unwrap(), b"kept");
        let _ = fs::remove_dir_all(&dir);
    }
    /// The proof: the command's own path (free name, the engine, the
    /// renders reported, the receipt) on two tracks and drums at 48 kHz.
    /// Every WAV is as long as the mix, and info.txt says the tempo and rate.
    #[test]
    fn stems_of_two_tracks_and_drums_at_48k() {
        let dir = scratch("proof");
        let (song, setup) = song();
        let (exports, busy) = progress();
        let receipt = write(&dir, "Night drive", song, &setup, Format::Pcm24, None, &busy.progress()).unwrap();
        let folder = dir.join("Night drive stems");
        assert_eq!(receipt.path, folder.to_string_lossy());
        assert_eq!((receipt.kind, receipt.missing_takes), (ExportKind::Stems, None));
        let now = exports.state(None).export.unwrap();
        assert_eq!((now.phase, now.renders), (wire::ExportPhase::Finishing, Some(wire::ExportRenders { done: 7, total: 7 })));
        assert_eq!(listing(&folder), ["As heard", "Dry", "MIDI", "Mix.wav", "Night drive.mid", "info.txt"]);
        assert_eq!(listing(&folder.join("MIDI")), ["01 Track 1.mid", "03 Keys.mid", "Drums.mid"]);
        let keys = fs::read(folder.join("MIDI/03 Keys.mid")).unwrap();
        let imported = note_core::midi_import::to_song(&keys).unwrap();
        assert_eq!(imported.bpm, 100.0);
        let notes = imported.document["layers"][0]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0]["beat"], 1.0, "the first beat of silence stays");
        assert_eq!(notes[1]["beat"], 5.0);
        let stems = ["01 Track 1.wav", "03 Keys.wav", "Drums.wav"];
        assert_eq!(listing(&folder.join("As heard")), stems);
        assert_eq!(listing(&folder.join("Dry")), stems);
        let (mix, rate) = frames(&folder.join("Mix.wav"));
        assert_eq!(rate, RATE);
        assert!(mix > u64::from(RATE) * 4, "two bars at 100 BPM and a tail: {mix}");
        assert!((receipt.seconds - mix as f64 / f64::from(RATE)).abs() < 1e-9);
        for sub in ["As heard", "Dry"] {
            for stem in stems {
                assert_eq!(frames(&folder.join(sub).join(stem)), (mix, RATE), "{sub}/{stem}");
            }
        }
        let info = fs::read_to_string(folder.join("info.txt")).unwrap();
        assert!(info.contains("Tempo: 100 BPM") && info.contains("Sample rate: 48000 Hz"), "{info}");
        // A second export of the same song takes the next free name.
        let (song, setup) = super::tests::song();
        let again = write(&dir, "Night drive", song, &setup, Format::Pcm24, None, &busy.progress()).unwrap();
        assert_eq!(again.path, dir.join("Night drive stems 2").to_string_lossy());
        let _ = fs::remove_dir_all(&dir);
    }
    fn frames(path: &Path) -> (u64, u32) {
        let wav = read_wav(path).unwrap();
        (wav.frames as u64, wav.rate)
    }
}
