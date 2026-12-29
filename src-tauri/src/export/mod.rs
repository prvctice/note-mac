//! Song export (`desktop_export`): an audio bounce (WAV, AIFF, FLAC, M4A or
//! MP3: one render into the chosen encoder), a MIDI file or a folder of stems
//! of the open song, or
//! of another song read from its file without opening it. The
//! session is asked for the song once (refused while it records); NOTE
//! asks where to save it; the bounce then runs on a worker thread of its
//! own (`note_native_audio::bounce`), never on the session's threads, and
//! the file appears only once it is complete.
//!
//! - `progress.rs`: the one export at a time, where it is and how the last
//!   one ended, as every window reads them.
//! - `stems.rs`: a folder of stems, in a folder NOTE asks for.
//! - `listen.rs`: Listen…, the finishes heard before an export.
//! - `video.rs`: a film of the open song (its sound and the visual), the
//!   picture made by the main window's page.
pub mod listen;
pub mod progress;
mod stems;
pub mod video;

use note_desktop_protocol::{self as wire, ExportKind};
use note_native_audio::bounce::{self, Format, Setup, Song};
use note_native_window::session::PreviewAction;
use std::path::PathBuf;
use std::time::Duration;
use tauri_plugin_dialog::DialogExt;

/// Only the immutable selection crosses to the save worker. Cancelling
/// leaves both the song and the open review untouched.
pub async fn recall_midi(
    app: &tauri::AppHandle,
    phrase: std::sync::Arc<note_core::recall::Phrase>,
    tempo: f64,
    name: String,
    wheels: Vec<note_core::loop_format::WheelPoint>,
) -> Result<(), String> {
    let dialog = app.dialog().file()
        .set_title("Save recalled MIDI")
        .set_file_name("NOTE Recall.mid")
        .add_filter("MIDI file", &["mid", "midi"]);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = dialog.blocking_save_file() else { return Ok(()) };
        let path = file.into_path().map_err(|e| e.to_string())?;
        // Publish only to the exact path confirmed by the native dialog.
        if !path.extension().and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi")) {
            return Err("Choose a filename ending in .mid or .midi.".into());
        }
        note_native_window::export::publish(&path, &phrase.midi_with_wheels(tempo, name, &wheels))
    }).await.map_err(|e| e.to_string())?
}

/// A file name from a song's name ([`bounce::file_stem`]) and the kind's
/// extension.
fn file_name(name: &str, kind: ExportKind) -> String {
    format!("{}.{}", bounce::file_stem(name), extension(kind))
}
fn extension(kind: ExportKind) -> &'static str {
    match kind {
        ExportKind::Midi => "mid",
        ExportKind::DawProject => "dawproject",
        ExportKind::Wav => "wav",
        ExportKind::Aiff => "aiff",
        ExportKind::Flac => "flac",
        ExportKind::M4a => "m4a",
        ExportKind::Mp3 => "mp3",
        ExportKind::Stems => "",
        ExportKind::Video => "mp4",
    }
}
/// The save sheet's filter: what the file is, in words, and the
/// extensions it may carry.
fn filter(kind: ExportKind) -> (&'static str, &'static [&'static str]) {
    match kind {
        ExportKind::Midi => ("MIDI file", &["mid"]),
        ExportKind::DawProject => ("Editable DAW project", &["dawproject"]),
        ExportKind::Wav => ("WAV audio", &["wav"]),
        ExportKind::Aiff => ("AIFF audio", &["aiff", "aif"]),
        ExportKind::Flac => ("FLAC audio", &["flac"]),
        ExportKind::M4a => ("M4A audio (AAC)", &["m4a"]),
        ExportKind::Mp3 => ("MP3 audio", &["mp3"]),
        ExportKind::Stems => ("Stems folder", &[]),
        ExportKind::Video => ("MPEG-4 video", &["mp4"]),
    }
}
/// The bounce's encoder for a one-file audio kind (None: MIDI, or stems,
/// which are WAVs of their own: [`stems`]).
fn codec(kind: ExportKind, float: bool) -> Option<bounce::Codec> {
    match kind {
        ExportKind::Midi | ExportKind::DawProject | ExportKind::Stems | ExportKind::Video => None,
        ExportKind::Wav => Some(bounce::Codec::Wav(if float { Format::Float32 } else { Format::Pcm24 })),
        ExportKind::Aiff => Some(bounce::Codec::Aiff),
        ExportKind::Flac => Some(bounce::Codec::Flac),
        ExportKind::M4a => Some(bounce::Codec::M4a),
        ExportKind::Mp3 => Some(bounce::Codec::Mp3),
    }
}

/// The rate a `kind` export renders at: the one `asked` for (one of
/// [`wire::EXPORT_RATES`]), or the device's. M4A and MP3 files are 48 kHz at
/// most, so a faster rate asked for them renders at 48 kHz rather than twice
/// as long for the encoder to resample.
fn render_rate(asked: Option<u32>, device: u32, kind: ExportKind) -> Result<u32, String> {
    let Some(rate) = asked else { return Ok(device) };
    if !wire::EXPORT_RATES.contains(&rate) {
        return Err("Choose 44.1, 48 or 96 kHz, or the device's rate.".into());
    }
    Ok(match kind {
        ExportKind::M4a | ExportKind::Mp3 | ExportKind::Video => rate.min(48_000),
        _ => rate,
    })
}

/// QA only: an unattended QA launch (the QA bundle or NOTE_DESKTOP_QA_DIR,
/// as main.rs's starts_with_sound decides) cannot answer the save sheet.
/// With NOTE_DESKTOP_QA_EXPORT_DIR set it waits NOTE_DESKTOP_QA_EXPORT_SHEET_MS
/// (600) in "choosing", then answers that folder (a file export takes
/// `<dir>/<name>`); the rest is the real path. A normal launch gets `None`.
pub(crate) async fn qa_folder() -> Result<Option<PathBuf>, String> {
    let Some(dir) = crate::qa::var("NOTE_DESKTOP_QA_EXPORT_DIR")
        .filter(|_| crate::qa::in_qa_bundle() || crate::qa::var("NOTE_DESKTOP_QA_DIR").is_some())
    else {
        return Ok(None);
    };
    let ms = crate::qa::text("NOTE_DESKTOP_QA_EXPORT_SHEET_MS").and_then(|v| v.parse().ok()).unwrap_or(600);
    tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms)))
        .await
        .map_err(|e| e.to_string())?;
    Ok(Some(PathBuf::from(dir)))
}

/// The song an export (or Listen…) reads, its range applied, and what
/// renders it; and whether it is the open song. Refused while the session
/// loads or records.
async fn capture(
    request: &wire::ExportRequest,
    desktop: &crate::Desktop,
    songs: &crate::songs::State,
) -> Result<(Song, Setup, bool), String> {
    let status = desktop.handle.snapshot();
    // Still loading (storage, preferences): the published phase says so.
    if crate::delivery::phase(desktop.handle.lifecycle().phase(), &status) == wire::SessionPhase::Starting {
        return Err("Your session is still loading. Try again in a moment.".into());
    }
    songs.admit(note_native_window::songs::Act::Export, &status)?;
    let audio = status.audio.ok_or("The native music owner is unavailable.")?;
    // The session's song and preferences, in one ordered read, together
    // with which song is open (no open can finish in between). Another
    // song's music comes from its file; the open song's from the session.
    let (captured, saved) = {
        let songs = songs.clone();
        let id = request.song.clone();
        let handle = desktop.handle.clone();
        tauri::async_runtime::spawn_blocking(move || {
            songs.export_music(id.as_deref(), || {
                handle
                    .request_music_capture()?
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|_| "The session did not answer. Try exporting again.".to_owned())?
            })
        })
        .await
        .map_err(|e| e.to_string())??
    };
    let view = captured.arrangement.arrangement;
    if bounce::recording(&view) {
        return Err("Stop recording before exporting.".into());
    }
    let open = saved.is_none();
    let mut song = match saved {
        None => Song::from_session(&view, captured.song_mix.apply(&captured.preferences), audio.choice.clone())?,
        Some(None) => return Err("This song is empty: record something first.".into()),
        Some(Some(value)) => Song::from_saved(&value, &view, captured.preferences, audio.choice.clone())?,
    };
    let kind = request.kind;
    if let Some(range) = request.range {
        if !open || matches!(kind, ExportKind::Midi | ExportKind::DawProject | ExportKind::Stems) {
            return Err("Choose a range for audio or video of the open song.".into());
        }
        song.select_range(range)?;
    }
    let mut rate = render_rate(request.rate, audio.sample_rate, kind)?;
    // A film's sound is AAC at the bounce's own rate (44.1 or 48 kHz).
    if kind == ExportKind::Video {
        rate = video::sound_rate(rate);
    }
    let setup = Setup {
        rate,
        instruments: desktop.instruments.clone(),
        library: Some(note_native_audio::library::Paths::resolve(&desktop.data_dir)),
        takes: Some(desktop.data_dir.join("audio")),
        // One take budget for the session and the bounce: the bounce holds
        // what the session's leaves.
        clip_budget: audio
            .audio_tracks
            .as_ref()
            .map(|t| t.budget_bytes.saturating_sub(t.loaded_bytes) as usize),
    };
    Ok((song, setup, open))
}

/// Returns `None` when the save was cancelled.
#[tauri::command]
pub async fn desktop_export(
    version: u32,
    request: wire::ExportRequest,
    app: tauri::AppHandle,
    desktop: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
    films: tauri::State<'_, video::Films>,
) -> Result<Option<wire::ExportReceipt>, String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let lifecycle = desktop.handle.lifecycle().phase();
    if !lifecycle.admits_commands() {
        return Err("NOTE is saving before closing.".into());
    }
    // One export at a time; the page reads that it runs, and where it is once
    // its save sheet opens (progress::Exports).
    let mut busy = songs.exports.begin(request.kind, &request.name)?;
    busy.wears(request.finish.filter(|_| request.kind.takes_finish()));
    // Listen… has had its say: silent now. An audio export keeps its window
    // as it was until the file is chosen (a cancelled sheet goes back to it).
    if codec(request.kind, false).is_some() {
        let _ = desktop.handle.request_preview(PreviewAction::Stop);
    } else {
        listen::close(&desktop.handle, &songs.exports);
    }
    let result: Result<Option<wire::ExportReceipt>, String> = async {
        let (song, setup, open) = capture(&request, &desktop, &songs).await?;
        let kind = request.kind;
        // A film's picture is checked before its save sheet.
        let film = (kind == ExportKind::Video).then(|| video::film_size(request.film)).transpose()?;
        // MP3 needs the add-on beside the app (Contents/Frameworks): without it,
        // say so before the save sheet; every other format works as before.
        if kind == ExportKind::Mp3 {
            bounce::Mp3Addon::shared()?;
    }
        let instruments = desktop.instruments.clone();
        let finish = listen::finish(request.finish.filter(|_| kind.takes_finish()));
        let float = request.float == Some(true);
        if kind == ExportKind::Stems {
            let format = if float { Format::Float32 } else { Format::Pcm24 };
            return stems::export(&app, &request.name, song, setup, format, &busy, &songs.exports).await;
        }
        if let Some(size) = film {
            let Some((path, receipt)) = video::export(&app, &request.name, song, setup, size, finish, open, &busy, &films).await? else {
                return Ok(None);
            };
            songs.exports.exported(path);
            return Ok(Some(receipt));
        }
        let name = file_name(&request.name, kind);
        let (what, extensions) = filter(kind);
        let dialog = app
            .dialog()
            .file()
            .set_title(match kind {
                ExportKind::Midi => "Export MIDI",
                ExportKind::DawProject => "Export DAWproject to a new file",
                _ => "Export audio",
            })
            .set_file_name(&name)
            .add_filter(what, extensions)
            .set_can_create_directories(true);
        busy.choosing();
        let chosen = match qa_folder().await? {
            Some(dir) => Some(tauri_plugin_dialog::FilePath::Path(dir.join(&name))),
            None => tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file())
                .await
                .map_err(|e| e.to_string())?,
        };
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let mut path: PathBuf = chosen.into_path().map_err(|e| e.to_string())?;
        let named = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        if !named.as_deref().is_some_and(|e| extensions.contains(&e)) {
            path.as_mut_os_string().push(format!(".{}", extension(kind)));
        }

        listen::close(&desktop.handle, &songs.exports);
        let title = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem).to_owned();
        let codec = codec(kind, float);
        let target = path.clone();
        let (progress, stop) = (busy.progress(), busy.stop());
        progress.phase(wire::ExportPhase::Preparing);
        // The bounce's own thread: a renderer and host of its own, faster than
        // real time; the session's audio thread and host are not involved.
        let worker = std::thread::Builder::new()
            .name("note-export".into())
            .spawn(move || -> Result<(f64, u32, bool, Option<f32>, Option<f32>), String> {
                // A bounce must not take cores from the live session
                // (note_native_audio::thread_class).
                note_native_audio::thread_class::enter(note_native_audio::thread_class::ThreadClass::Utility);
                if kind == ExportKind::DawProject {
                    let rendered = bounce::write_dawproject(song, &setup, &title, &target, Some(stop), &mut |done, total| {
                        progress.renders(done, total);
                    })?;
                    progress.phase(wire::ExportPhase::Finishing);
                    return Ok((rendered.seconds(), rendered.missing_takes, rendered.float_for_headroom, None, None));
                }
                match codec {
                    Some(codec) => bounce::write_audio_finished(song, &setup, codec, finish, &target, Some(stop), &mut |stage| {
                        match stage {
                            bounce::Stage::Rendering(done) => progress.rendering(done),
                            bounce::Stage::Finishing => progress.phase(wire::ExportPhase::Finishing),
                        }
                    })
                    .map(|r| (r.seconds(), r.missing_takes, false, r.loudness, r.true_peak)),
                    None => {
                        progress.phase(wire::ExportPhase::Finishing);
                        let bytes =
                            bounce::document_midi(&song.document, song.tempo, &instruments, &title)?;
                        bounce::publish_bytes(&target, &bytes)?;
                        // It ends on the bar line after the music.
                        Ok((song.midi_beats() * 60.0 / song.tempo, 0, false, None, None))
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let (seconds, missing, raised, loudness, true_peak) = tauri::async_runtime::spawn_blocking(move || {
            worker
                .join()
                .unwrap_or_else(|_| Err("The export stopped unexpectedly.".into()))
        })
        .await
        .map_err(|e| e.to_string())?
        // Stopped: the page's own words for it (it tells it from a failure).
        .map_err(|e| if e == bounce::STOPPED { wire::EXPORT_STOPPED.to_owned() } else { e })?;
        songs.exports.exported(path.clone());
        let folder = path
            .parent()
            .and_then(|p| p.file_name())
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        Ok(Some(wire::ExportReceipt {
            kind,
            path: path.to_string_lossy().into_owned(),
            folder,
            seconds,
            missing_takes: (missing > 0).then_some(missing),
            float_for_headroom: raised.then_some(true),
            loudness,
            true_peak,
        }))
    }
    .await;
    // How it ended, once its file was chosen, for every window (the Export
    // window reads it on the state lane); then the export is over.
    busy.ended(&result);
    drop(busy);
    result
}

/// Stop the export under way (the Export window's Stop): it ends with
/// `EXPORT_STOPPED` and leaves no file. False when none runs.
#[tauri::command]
pub fn desktop_export_cancel(version: u32, songs: tauri::State<'_, crate::songs::State>) -> Result<bool, String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    Ok(songs.exports.stop())
}

/// Dismiss how the last export ended (the Export window's Done): no window
/// shows it any more. `id` names the ending shown, so a newer one stays.
#[tauri::command]
pub fn desktop_export_dismiss(version: u32, id: u32, songs: tauri::State<'_, crate::songs::State>) -> Result<bool, String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    Ok(songs.exports.dismiss(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_names_come_from_the_song_name() {
        assert_eq!(file_name("Night drive", ExportKind::Wav), "Night drive.wav");
        assert_eq!(file_name("a/b:c", ExportKind::Midi), "a b c.mid");
        assert_eq!(file_name("Night drive", ExportKind::DawProject), "Night drive.dawproject");
        assert_eq!(filter(ExportKind::DawProject).1, &["dawproject"]);
        assert_eq!(file_name("  ..", ExportKind::Wav), "Song.wav");
        assert_eq!(file_name(".hidden", ExportKind::Wav), "hidden.wav");
        assert_eq!(file_name(&"x".repeat(300), ExportKind::Midi).len(), 124);
        // Every audio format keeps the song's name, with its own extension.
        for (kind, name) in [
            (ExportKind::Aiff, "Night drive.aiff"),
            (ExportKind::Flac, "Night drive.flac"),
            (ExportKind::M4a, "Night drive.m4a"),
            (ExportKind::Mp3, "Night drive.mp3"),
        ] {
            assert_eq!(file_name("Night drive", kind), name);
            assert!(filter(kind).1.contains(&extension(kind)));
        }
    }
    /// The rate asked for reaches the bounce; none asked is the device's;
    /// a rate NOTE does not offer is refused in words; M4A and MP3 stop at
    /// 48 kHz, which every other kind passes.
    #[test]
    fn the_rate_asked_for_is_the_bounces() {
        assert_eq!(render_rate(None, 88_200, ExportKind::Wav), Ok(88_200));
        assert_eq!(render_rate(None, 96_000, ExportKind::Mp3), Ok(96_000), "the device's, as before");
        for rate in wire::EXPORT_RATES {
            assert_eq!(render_rate(Some(rate), 44_100, ExportKind::Flac), Ok(rate));
            assert_eq!(render_rate(Some(rate), 44_100, ExportKind::Stems), Ok(rate));
            assert_eq!(render_rate(Some(rate), 44_100, ExportKind::M4a), Ok(rate.min(48_000)));
            assert_eq!(render_rate(Some(rate), 44_100, ExportKind::Mp3), Ok(rate.min(48_000)));
        }
        for odd in [0, 8_000, 22_050, 192_000] {
            assert!(render_rate(Some(odd), 48_000, ExportKind::Wav).unwrap_err().contains("kHz"), "{odd}");
        }
    }
    #[test]
    fn each_audio_kind_bounces_to_its_own_encoder() {
        assert_eq!(codec(ExportKind::Midi, false), None);
        assert_eq!(codec(ExportKind::Stems, true), None, "stems are WAVs of their own");
        assert_eq!(codec(ExportKind::Wav, false), Some(bounce::Codec::Wav(Format::Pcm24)));
        assert_eq!(codec(ExportKind::Wav, true), Some(bounce::Codec::Wav(Format::Float32)));
        assert_eq!(codec(ExportKind::Aiff, true), Some(bounce::Codec::Aiff));
        assert_eq!(codec(ExportKind::Flac, false), Some(bounce::Codec::Flac));
        assert_eq!(codec(ExportKind::M4a, false), Some(bounce::Codec::M4a));
        assert_eq!(codec(ExportKind::Mp3, false), Some(bounce::Codec::Mp3));
        assert_eq!(filter(ExportKind::Mp3), ("MP3 audio", &["mp3"][..]));
        for kind in [ExportKind::Wav, ExportKind::Aiff, ExportKind::Flac, ExportKind::M4a, ExportKind::Mp3] {
            assert_eq!(codec(kind, false).unwrap().extension(), extension(kind));
        }
    }
}
