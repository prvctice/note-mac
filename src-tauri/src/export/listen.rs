//! Listen… (`desktop_finish_listen`): the finishes heard on the loudest
//! stretch of a song before it is exported. The song is read as an export
//! reads it, rendered once on a thread of its own
//! (`note_native_audio::bounce::previews`) and handed to the session, which
//! plays the excerpts to the output only (`note_native_audio::preview`).
//! Nothing is written. It ends when the Export window closes, or when an
//! export starts.
use note_desktop_protocol::{self as wire, ExportFinish, ListenRequest};
use note_native_audio::bounce::{self, Finish};
use note_native_window::session::{Handle, PreviewAction};
use std::time::Duration;

pub(super) fn finish(asked: Option<ExportFinish>) -> Finish {
    match asked.unwrap_or_default() {
        ExportFinish::AsIs => Finish::AsIs,
        ExportFinish::Warm => Finish::Warm,
        ExportFinish::Loud => Finish::Loud,
    }
}
/// Where `finish`'s excerpt sits among the session's three.
pub fn index(asked: Option<ExportFinish>) -> usize {
    Finish::ALL.iter().position(|&f| f == finish(asked)).unwrap_or(0)
}

/// Ask the session, and wait for its answer.
fn ask(handle: &Handle, action: PreviewAction) -> Result<(), String> {
    handle
        .request_preview(action)?
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "The session did not answer. Try again.".to_owned())?
}

/// End Listen…, if it is open: its render stops and the session lets the
/// excerpts go.
pub fn close(handle: &Handle, exports: &super::progress::Exports) {
    // The session is told while the book is held: a render finishing now
    // cannot load its excerpts after this.
    exports.listen_close(|| drop(handle.request_preview(PreviewAction::Close)));
}

#[tauri::command]
pub async fn desktop_finish_listen(
    version: u32,
    request: ListenRequest,
    desktop: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<bool, String> {
    if version != wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    match request {
        ListenRequest::Open { request } => {
            if !request.kind.takes_finish() || request.kind == wire::ExportKind::Video {
                return Err("Listen is for audio exports.".into());
            }
            if songs.exports.running() {
                return Err("An export is still running.".into());
            }
            let (song, setup, _) = super::capture(&request, &desktop, &songs).await?;
            let exports = songs.exports.clone();
            let handle = desktop.handle.clone();
            close(&handle, &exports);
            let (mine, stop) = exports.listen_open(request);
            std::thread::Builder::new()
                .name("note-listen".into())
                .spawn(move || {
                    note_native_audio::thread_class::enter(note_native_audio::thread_class::ThreadClass::Utility);
                    let rendered = bounce::previews(song, &setup, Some(stop), &mut |done| {
                        exports.listen_progress(mine, done);
                    });
                    match rendered {
                        Ok(excerpts) => {
                            let Some(reply) = exports.listen_current(mine, || handle.request_preview(PreviewAction::Load(excerpts))) else {
                                return;
                            };
                            let loaded = reply.and_then(|reply| {
                                reply
                                    .recv_timeout(Duration::from_secs(5))
                                    .map_err(|_| "The session did not answer. Try again.".to_owned())?
                            });
                            exports.listen_loaded(mine, loaded);
                        }
                        Err(e) => exports.listen_loaded(mine, Err(e)),
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        ListenRequest::Choose { finish } => {
            let Some(ready) = songs.exports.listen_choose(finish) else { return Ok(false) };
            // A feel chosen while one sounds carries on in the new one.
            let at = index(Some(finish));
            if ready && desktop.handle.snapshot().listening.is_some_and(|sounding| sounding != at) {
                ask(&desktop.handle, PreviewAction::Play(at))?;
            }
        }
        ListenRequest::Play => {
            let Some(chosen) = songs.exports.listen_ready() else { return Ok(false) };
            ask(&desktop.handle, PreviewAction::Play(index(chosen)))?;
        }
        ListenRequest::Stop => ask(&desktop.handle, PreviewAction::Stop)?,
        ListenRequest::Close => close(&desktop.handle, &songs.exports),
    }
    Ok(true)
}
