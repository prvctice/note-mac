//! Video export (`desktop_export` of kind `video`): a film of the open song,
//! its sound bounced as the audio export bounces it and its picture the
//! visual on screen played to the song. NOTE asks
//! where to save it; the export's worker thread bounces the sound into the
//! file (`note_native_audio::bounce::write_film`), then hands the main
//! window's page the picture to film (`desktop_film_job`: the size, the frame
//! count and the song's visual events at the times they sound). The page
//! plays its scene to that clock offline, encodes each frame (H.264,
//! WebCodecs: macOS's encoder) and sends the frames back
//! (`desktop_film_frames`, then `desktop_film_done`); the file appears whole
//! once every frame is in. Stop ends it with nothing left behind; a page
//! that stops answering ends it in words.
use super::progress::Exporting;
use note_desktop_protocol::{self as wire, ExportKind};
use note_native_audio::bounce::{self, FilmBatch, FilmFrame, FilmPicture, FilmPlan, FilmSize, Setup, Song, Stop};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri_plugin_dialog::DialogExt;

/// A page that sends nothing for this long has stopped filming.
const NO_ANSWER_AFTER: Duration = Duration::from_secs(60);
const NO_ANSWER: &str = "The visual stopped answering while the film was made. Keep NOTE open and try exporting again.";
/// What a video of a song that is not open says: the visual plays the open song.
const NOT_OPEN: &str = "Open this song to export its video: the visual films the open song.";
/// H.264 bit rates (bits per second) by height and frame rate.
fn bit_rate(height: u32, fps: u32) -> u32 {
    let base = if height >= 1080 { 12_000_000 } else { 6_000_000 };
    if fps > 30 { base * 3 / 2 } else { base }
}
/// The sound's rate: the rate asked for (at most 48 kHz, as an M4A's), or
/// the device's when it is 44.1 or 48 kHz, else 48 kHz. AAC is encoded at
/// the bounce's own rate: nothing is resampled.
pub(super) fn sound_rate(rate: u32) -> u32 {
    if rate == 44_100 { 44_100 } else { 48_000 }
}
/// The picture asked for, checked: 16:9 at one of FILM_HEIGHTS, one of
/// FILM_RATES (absent: 1080p at 30 fps).
pub(super) fn film_size(options: Option<wire::FilmOptions>) -> Result<FilmSize, String> {
    let o = options.unwrap_or(wire::FilmOptions { height: 1080, fps: 30 });
    if !wire::FILM_HEIGHTS.contains(&o.height) || !wire::FILM_RATES.contains(&o.fps) {
        return Err("Choose 1080p or 720p, at 30 or 60 frames a second.".into());
    }
    Ok(FilmSize { width: o.height * 16 / 9, height: o.height, fps: o.fps })
}

enum Message {
    Frames(Vec<FilmFrame>),
    Done(Vec<u8>),
    Failed(String),
}
struct Session {
    token: u32,
    job: Option<wire::FilmJob>,
    lane: Sender<Message>,
}
/// The film the main window's page is asked to make (one at a time, as
/// exports are): its job until the page takes it, and the lane its frames
/// come back on.
#[derive(Default, Clone)]
pub struct Films {
    session: Arc<Mutex<Option<Session>>>,
    next: Arc<AtomicU32>,
}
impl Films {
    /// A film is being made.
    pub fn active(&self) -> bool {
        self.with(|session| session.is_some())
    }
    fn with<T>(&self, f: impl FnOnce(&mut Option<Session>) -> T) -> T {
        f(&mut self.session.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn open(&self, job: impl FnOnce(u32) -> wire::FilmJob, lane: Sender<Message>) -> u32 {
        let token = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let job = job(token);
        self.with(|s| *s = Some(Session { token, job: Some(job), lane }));
        token
    }
    fn close(&self, token: u32) {
        self.with(|s| {
            if s.as_ref().is_some_and(|s| s.token == token) {
                *s = None;
            }
        });
    }
    /// The film to make, once (None: none waits).
    pub fn take_job(&self) -> Option<wire::FilmJob> {
        self.with(|s| s.as_mut().and_then(|s| s.job.take()))
    }
    fn send(&self, token: u32, message: Message) -> Result<(), String> {
        self.with(|s| match s {
            Some(s) if s.token == token => s.lane.send(message).map_err(|_| wire::EXPORT_STOPPED.to_owned()),
            // Stopped, failed or finished: the page stops filming.
            _ => Err(wire::EXPORT_STOPPED.to_owned()),
        })
    }
}

/// The page's picture, as the engine's film writer reads it.
struct PagePicture {
    films: Films,
    lane: Option<Sender<Message>>,
    frames: Receiver<Message>,
    token: Option<u32>,
    stop: Stop,
    heard: Instant,
    bit_rate: u32,
}
impl FilmPicture for PagePicture {
    fn start(&mut self, plan: &FilmPlan) -> Result<(), String> {
        let lane = self.lane.take().ok_or("The film started twice.")?;
        let events = plan
            .events
            .iter()
            .enumerate()
            .map(|(i, e)| wire::Event {
                sequence: i as u64 + 1,
                audio_frame: 0,
                audio_time: e.seconds,
                control_seconds: e.seconds,
                kind: crate::delivery::wire_kind(e.kind),
            })
            .collect();
        let (width, height, fps, frames, bit_rate) = (plan.width, plan.height, plan.fps, plan.frames, self.bit_rate);
        self.token = Some(self.films.open(|token| wire::FilmJob { token, width, height, fps, frames, bit_rate, events }, lane));
        self.heard = Instant::now();
        Ok(())
    }
    fn next(&mut self) -> Result<FilmBatch, String> {
        loop {
            match self.frames.recv_timeout(Duration::from_millis(100)) {
                Ok(Message::Frames(frames)) => {
                    self.heard = Instant::now();
                    return Ok(FilmBatch::Frames(frames));
                }
                Ok(Message::Done(avcc)) => return Ok(FilmBatch::Done { avcc }),
                Ok(Message::Failed(message)) => return Err(message),
                Err(RecvTimeoutError::Timeout) => {
                    if self.stop.load(Ordering::Acquire) {
                        return Err(bounce::STOPPED.into());
                    }
                    if self.heard.elapsed() > NO_ANSWER_AFTER {
                        return Err(NO_ANSWER.into());
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Err(NO_ANSWER.into()),
            }
        }
    }
}
impl Drop for PagePicture {
    fn drop(&mut self) {
        if let Some(token) = self.token {
            self.films.close(token);
        }
    }
}

/// Export the open `song` (called `name`) as a film of `size`. `None`: the
/// save sheet was cancelled. `saved`: the song was read from its file (not
/// the open one), which the visual cannot film.
#[allow(clippy::too_many_arguments)]
pub(super) async fn export(
    app: &tauri::AppHandle,
    name: &str,
    song: Song,
    setup: Setup,
    size: FilmSize,
    finish: bounce::Finish,
    open: bool,
    busy: &Exporting,
    films: &Films,
) -> Result<Option<(PathBuf, wire::ExportReceipt)>, String> {
    if !open {
        return Err(NOT_OPEN.into());
    }
    let file = super::file_name(name, ExportKind::Video);
    let (what, extensions) = super::filter(ExportKind::Video);
    let dialog = app
        .dialog()
        .file()
        .set_title("Export video")
        .set_file_name(&file)
        .add_filter(what, extensions)
        .set_can_create_directories(true);
    busy.choosing();
    let chosen = match super::qa_folder().await? {
        Some(dir) => Some(tauri_plugin_dialog::FilePath::Path(dir.join(&file))),
        None => tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file())
            .await
            .map_err(|e| e.to_string())?,
    };
    let Some(chosen) = chosen else { return Ok(None) };
    let mut path: PathBuf = chosen.into_path().map_err(|e| e.to_string())?;
    if !path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
        path.as_mut_os_string().push(".mp4");
    }
    let (progress, stop) = (busy.progress(), busy.stop());
    progress.phase(wire::ExportPhase::Preparing);
    let (lane, frames) = mpsc::channel();
    let mut picture = PagePicture {
        films: films.clone(),
        lane: Some(lane),
        frames,
        token: None,
        stop: stop.clone(),
        heard: Instant::now(),
        bit_rate: bit_rate(size.height, size.fps),
    };
    let target = path.clone();
    let worker = std::thread::Builder::new()
        .name("note-export-video".into())
        .spawn(move || {
                // A bounce must not take cores from the live session
                // (note_native_audio::thread_class).
                note_native_audio::thread_class::enter(note_native_audio::thread_class::ThreadClass::Utility);
            bounce::write_film_finished(song, &setup, size, finish, &target, Some(stop), &mut picture, &mut |stage| match stage {
                bounce::Stage::Rendering(done) => progress.rendering(done),
                bounce::Stage::Finishing => progress.phase(wire::ExportPhase::Finishing),
            })
        })
        .map_err(|e| e.to_string())?;
    let rendered = tauri::async_runtime::spawn_blocking(move || {
        worker.join().unwrap_or_else(|_| Err("The export stopped unexpectedly.".into()))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| if e == bounce::STOPPED { wire::EXPORT_STOPPED.to_owned() } else { e })?;
    let folder = path
        .parent()
        .and_then(|p| p.file_name())
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let receipt = wire::ExportReceipt {
        kind: ExportKind::Video,
        path: path.to_string_lossy().into_owned(),
        folder,
        seconds: rendered.seconds(),
        missing_takes: (rendered.missing_takes > 0).then_some(rendered.missing_takes),
        float_for_headroom: None,
        loudness: None,
        true_peak: None,
    };
    Ok(Some((path, receipt)))
}

/// The film the page is asked to make, once it is ready (`null`: none
/// waits: the page asks again while its video export runs).
#[tauri::command]
pub fn desktop_film_job(version: u32, films: tauri::State<'_, Films>) -> Result<Option<wire::FilmJob>, String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    Ok(films.take_job())
}

/// Read a little-endian u32 at `at`.
fn word(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| "The film's frames were cut short.".to_owned())
}
/// Frames from the page's body: version, token, count, then each frame's
/// index, key flag (one byte), length and bytes (little endian).
fn frames_from(body: &[u8]) -> Result<(u32, Vec<FilmFrame>), String> {
    if word(body, 0)? != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let token = word(body, 4)?;
    let count = word(body, 8)? as usize;
    let mut at = 12;
    let mut frames = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let index = word(body, at)?;
        let key = *body.get(at + 4).ok_or("The film's frames were cut short.")? != 0;
        let len = word(body, at + 5)? as usize;
        let data = body.get(at + 9..at + 9 + len).ok_or("The film's frames were cut short.")?.to_vec();
        at += 9 + len;
        frames.push(FilmFrame { index, key, data });
    }
    if at != body.len() {
        return Err("The film's frames do not add up.".into());
    }
    Ok((token, frames))
}

/// Encoded frames of the film under way (a binary body: `frames_from`).
/// Fails with EXPORT_STOPPED once the export is over (stopped, failed or
/// done): the page stops filming.
#[tauri::command]
pub fn desktop_film_frames(request: tauri::ipc::Request<'_>, films: tauri::State<'_, Films>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return Err("The film's frames come as bytes.".into());
    };
    let (token, frames) = frames_from(body)?;
    films.send(token, Message::Frames(frames))
}

/// Every frame is sent: the encoder's AVCDecoderConfigurationRecord.
#[tauri::command]
pub fn desktop_film_done(version: u32, token: u32, avcc: Vec<u8>, films: tauri::State<'_, Films>) -> Result<(), String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    films.send(token, Message::Done(avcc))
}

/// The page could not film (its sentence ends the export).
#[tauri::command]
pub fn desktop_film_failed(version: u32, token: u32, message: String, films: tauri::State<'_, Films>) -> Result<(), String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    let message = if message.trim().is_empty() { "The visual could not be filmed.".to_owned() } else { message };
    films.send(token, Message::Failed(message))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(token: u32, frames: &[(u32, bool, &[u8])]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&wire::VERSION.to_le_bytes());
        b.extend_from_slice(&token.to_le_bytes());
        b.extend_from_slice(&(frames.len() as u32).to_le_bytes());
        for (i, k, d) in frames {
            b.extend_from_slice(&i.to_le_bytes());
            b.push(u8::from(*k));
            b.extend_from_slice(&(d.len() as u32).to_le_bytes());
            b.extend_from_slice(d);
        }
        b
    }
    #[test]
    fn the_pages_frames_read_back_and_a_short_body_is_refused() {
        let (token, frames) = frames_from(&body(7, &[(0, true, &[1, 2, 3]), (1, false, &[4])])).unwrap();
        assert_eq!(token, 7);
        assert_eq!(frames.len(), 2);
        assert_eq!((frames[0].index, frames[0].key, frames[0].data.as_slice()), (0, true, &[1u8, 2, 3][..]));
        assert_eq!((frames[1].index, frames[1].key, frames[1].data.as_slice()), (1, false, &[4u8][..]));
        let mut short = body(7, &[(0, true, &[1, 2, 3])]);
        short.pop();
        assert!(frames_from(&short).is_err());
        let mut old = body(7, &[]);
        old[0] = 1;
        assert!(frames_from(&old).unwrap_err().contains("version"));
    }
    /// The job is taken once; frames reach the export under way only, and
    /// once it is over the page hears it stopped.
    #[test]
    fn a_film_is_handed_out_once_and_closes() {
        let films = Films::default();
        assert!(films.take_job().is_none());
        let (lane, rx) = mpsc::channel();
        let token = films.open(|token| wire::FilmJob { token, width: 1920, height: 1080, fps: 30, frames: 3, bit_rate: 1, events: vec![] }, lane);
        assert_eq!(films.take_job().map(|j| j.token), Some(token));
        assert!(films.take_job().is_none(), "once");
        films.send(token, Message::Done(vec![1])).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Message::Done(_))));
        assert_eq!(films.send(token + 1, Message::Done(vec![])).unwrap_err(), wire::EXPORT_STOPPED);
        films.close(token);
        assert_eq!(films.send(token, Message::Done(vec![])).unwrap_err(), wire::EXPORT_STOPPED);
    }
    #[test]
    fn a_film_is_16_9_at_the_sizes_and_rates_offered() {
        assert_eq!(film_size(None).unwrap(), FilmSize { width: 1920, height: 1080, fps: 30 });
        assert_eq!(film_size(Some(wire::FilmOptions { height: 720, fps: 60 })).unwrap(), FilmSize { width: 1280, height: 720, fps: 60 });
        assert!(film_size(Some(wire::FilmOptions { height: 480, fps: 30 })).is_err());
        assert!(film_size(Some(wire::FilmOptions { height: 1080, fps: 25 })).is_err());
        assert_eq!((sound_rate(44_100), sound_rate(48_000), sound_rate(96_000), sound_rate(88_200)), (44_100, 48_000, 48_000, 48_000));
    }
}
