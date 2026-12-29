//! Keep the window and native owner alive until a save succeeds or the user
//! explicitly discards unsaved work. Audio tail shutdown remains independent.
//!
//! The phase itself lives in the session's one lifecycle
//! (`note_native_audio::lifecycle`, where the shutdown order is written down).
//! This module drives it: it asks the page to drain, starts the closing save,
//! shows the decision dialog and carries out the close, quit or restart once
//! the lifecycle allows it. Window close, Cmd-Q, the recovery screen's Reload
//! and a destroyed window all go through the same transitions. An export
//! under way is asked about first: closing would throw it away.
use crate::Desktop;
use note_native_audio::lifecycle::{Decided, Decision, Intent, Lifecycle, Phase, Request};
use serde_json::json;
use std::{
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::Manager;
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

/// The shell's view of the session lifecycle (no second copy of the phase),
/// and whether the question about a running export is on screen.
pub struct Gate(Lifecycle, AtomicBool);
impl Gate {
    pub fn new(lifecycle: Lifecycle) -> Self {
        Self(lifecycle, AtomicBool::new(false))
    }
    /// Ordinary page commands, including the ones the page drains while a
    /// close is being prepared.
    pub fn accepting_commands(&self) -> bool {
        self.0.phase().admits_commands()
    }
    pub fn close_request(&self) -> Option<u32> {
        self.0.close_request()
    }
    /// The close is decided (or the session already ended): the window may
    /// close and the app may exit.
    pub fn allowed(&self) -> bool {
        self.0.phase().ended()
    }
    pub fn phase(&self) -> &'static str {
        self.0.phase().name()
    }
    fn intent(&self) -> Intent {
        self.0.intent()
    }
}

pub fn trace(app: &tauri::AppHandle, stage: &str, error: Option<&str>) {
    let state = app.state::<Desktop>();
    let Some(dir) = &state.qa_dir else {
        return;
    };
    let snapshot = state.handle.snapshot();
    let value = json!({"stage":stage,"phase":state.closing.phase(),"quit":state.closing.intent()!=Intent::Window,"closeRequest":state.closing.close_request(),
        "error":error,"held":snapshot.audio.as_ref().map(|a|a.held),
        "loopState":snapshot.audio.as_ref().and_then(|a|a.looper.as_ref()).map(|l|l.state.state),
        "cachedStoragePending":snapshot.storage.pending,"cachedStorageError":snapshot.storage.error});
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("close-events.jsonl"))
    {
        let _ = writeln!(file, "{value}");
    }
}

/// A hidden or minimised window may not run the page's timers (WebKit
/// suspends background pages), so it would never see the close request and
/// the close would time out. Show it first.
fn reveal(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        }
        if !window.is_visible().unwrap_or(true) {
            let _ = window.show();
        }
    }
}

pub fn request(app: &tauri::AppHandle, intent: Intent) {
    let state = app.state::<Desktop>();
    let exports = &app.state::<crate::songs::State>().exports;
    if exports.under_way() {
        // Silent QA answers no question.
        if state.qa_dir.is_none() {
            ask_about_export(app, intent);
            return;
        }
        exports.stop();
    }
    let token = match state.handle.lifecycle().request_close(intent) {
        Request::Begun(token) => token,
        Request::Pending => return,
        // Already ending (a forced close, a failed session): nothing is
        // left to save, so the close, quit or restart goes ahead.
        Request::Ended(intent) => {
            carry_out(app, intent);
            return;
        }
    };
    begin(app, token);
}
const QUIT: &str = "Quit NOTE";
/// An export runs: keep it going, or stop it and close. Asked again while the
/// question is on screen, it stays the one question.
fn ask_about_export(app: &tauri::AppHandle, intent: Intent) {
    if app.state::<Desktop>().closing.1.swap(true, Ordering::AcqRel) {
        return;
    }
    reveal(app);
    let mut dialog = app
        .dialog()
        .message("If you quit now, the export stops and its file is not made.")
        .title("NOTE is still exporting")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Keep exporting".into(), QUIT.into()));
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let app = app.clone();
    dialog.show_with_result(move |result| {
        app.state::<Desktop>().closing.1.store(false, Ordering::Release);
        if matches!(result, MessageDialogResult::Custom(text) if text == QUIT) {
            app.state::<crate::songs::State>().exports.stop();
            request(&app, intent);
        }
    });
}
/// Preparing: ask the page to drain, then save (see `ready`).
pub(crate) fn begin(app: &tauri::AppHandle, token: u32) {
    let state = app.state::<Desktop>();
    trace(app, "requested", None);
    let status = state.handle.snapshot();
    // An unopened/already-finished owner cannot have new unsaved musical work.
    if (status.done || status.audio.is_none())
        && !status.storage.pending
        && status.storage.error.is_none()
    {
        finish(app, token);
        return;
    }
    // End held input immediately while the original frontend drains commands
    // it already accepted. The final recording commit and disk barrier follow
    // the frontend receipt, independently of animation-frame delivery.
    // (The lifecycle has already paused live MIDI and output changes.)
    state.handle.cancel_loop_load(None);
    state.handle.release_player();
    reveal(app);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if app
            .state::<Desktop>()
            .handle
            .lifecycle()
            .frontend_timed_out(token, Duration::from_secs(5))
        {
            failed(&app, token, Phase::Preparing, "The interface did not finish its pending actions. NOTE is still open; keep it open to review your changes, or retry closing.".into());
        }
    });
}

/// How long a close waits for a song open already running when the close
/// began: every stage of the open at its limit, plus a margin for its file
/// moves and journal writes (most opens take a moment). Built from the
/// open's own stage limits, so it never gives up on an open still within
/// them.
const OPEN_WAIT: Duration = Duration::from_secs(
    note_native_window::waits::open::STAGES.as_secs() + OPEN_WAIT_MARGIN_SECONDS,
);
const OPEN_WAIT_MARGIN_SECONDS: u64 = 5;
/// How long a close waits for an export it stopped to take back what it wrote.
const EXPORT_WAIT: Duration = Duration::from_secs(5);
/// The page drained: once no song open is running, save (Preparing ->
/// Saving). A song open admitted before the close keeps its transaction
/// (journal, files, load): the close waits for it rather than saving beside
/// it; if it has not finished in time, the user decides (the close dialog).
pub fn ready(app: &tauri::AppHandle, token: u32) {
    // The page's part is done: its watchdog ends here, whatever the wait.
    if !app.state::<Desktop>().handle.lifecycle().frontend_acknowledged(token) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let songs = app.state::<crate::songs::State>();
        songs.exports.wait_stopped(EXPORT_WAIT);
        if !songs.wait_idle(OPEN_WAIT) {
            failed(&app, token, Phase::Preparing, "A song is still opening, so NOTE could not save yet. NOTE is still open; retry closing in a moment.".into());
            return;
        }
        save_closing(&app, token);
    });
}
fn save_closing(app: &tauri::AppHandle, token: u32) {
    let state = app.state::<Desktop>();
    if !state.handle.lifecycle().frontend_flushed(token) {
        return;
    }
    trace(app, "frontend-flushed", None);
    let reply = match state.handle.request_close_save() {
        Ok(reply) => reply,
        Err(error) => {
            failed(app, token, Phase::Saving, error);
            return;
        }
    };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        match reply
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| Err("The save did not complete. NOTE is still open.".into()))
        {
            Ok(()) => {
                trace(&app, "saved", None);
                if let Err(error) = crate::update::after_save(&app, token) {
                    let life = app.state::<Desktop>().handle.lifecycle().clone();
                    if life.save_failed(token, Phase::Saving) {
                        let _ = decide(&app, "keepOpen");
                        trace(&app, "update-failed", Some(&error.to_string()));
                        if app.state::<Desktop>().qa_dir.is_none() {
                            app.dialog().message(error.to_string()).title("NOTE couldn’t update").kind(MessageDialogKind::Warning).show(|_| {});
                        }
                    }
                    return;
                }
                finish(&app, token);
            }
            Err(error) => failed(&app, token, Phase::Saving, error),
        }
    });
}
fn finish(app: &tauri::AppHandle, token: u32) {
    let state = app.state::<Desktop>();
    let Some(intent) = state.handle.lifecycle().allow(token) else {
        return;
    };
    trace(app, "allowed", None);
    carry_out(app, intent);
}
/// The lifecycle is Draining (or later): close the window, quit or restart.
fn carry_out(app: &tauri::AppHandle, intent: Intent) {
    // A concurrent recovery request can promote Quit to Restart. Once the
    // swap succeeds only the updater may launch the replacement on exit.
    if crate::update::installed(app) {
        app.exit(0);
        return;
    }
    match intent {
        Intent::Quit => app.exit(0),
        // Exit runs the same bounded worker join before the process is
        // replaced. A page reload alone cannot reopen CPAL.
        Intent::Restart => app.request_restart(),
        Intent::Window => match app.get_webview_window("main") {
            Some(window) => {
                let _ = window.close();
            }
            None => app.exit(0),
        },
    }
}
fn failed(app: &tauri::AppHandle, token: u32, from: Phase, error: String) {
    let state = app.state::<Desktop>();
    if !state.handle.lifecycle().save_failed(token, from) {
        return;
    }
    state.handle.release_player();
    trace(app, "save-failed", Some(&error));
    // Silent QA drives the same decision function; it never answers a dialog
    // belonging to a normal user's session.
    if state.qa_close.is_some() && state.qa_close.as_deref() != Some("failure-ui") {
        // A workflow that has already written its results answers no
        // decision: the run ends, unsaved, and the process exits non-zero.
        if state.qa_finished.load(std::sync::atomic::Ordering::Acquire) {
            eprintln!("NOTE QA: the closing save failed after the workflow finished: {error}");
            trace(app, "qa-unattended-discard", Some(&error));
            state.qa_exit.store(1, std::sync::atomic::Ordering::Release);
            let _ = decide(app, "discard");
        }
        return;
    }
    reveal(app);
    let mut dialog=app.dialog().message(format!("{error}\n\nYour session is still open. Retry saving, keep NOTE open, or close and discard unsaved changes."))
        .title("NOTE couldn’t save your session")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::YesNoCancelCustom("Retry save".into(),"Close without saving".into(),"Keep open".into()));
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let app = app.clone();
    dialog.show_with_result(move |result| {
        let action = match result {
            MessageDialogResult::Custom(text) if text == "Retry save" => "retry",
            MessageDialogResult::Custom(text) if text == "Close without saving" => "discard",
            MessageDialogResult::Yes => "retry",
            MessageDialogResult::No => "discard",
            _ => "keepOpen",
        };
        // Every decision is a transition that cannot fail; an error here only
        // means the session already moved on (a forced close), which needs
        // nothing more from the dialog.
        if let Err(error) = decide(&app, action) {
            trace(&app, "decision-ignored", Some(&error));
        }
    });
}
pub fn decide(app: &tauri::AppHandle, action: &str) -> Result<(), String> {
    let decision = match action {
        "retry" => Decision::Retry,
        "discard" => Decision::Discard,
        "keepOpen" => Decision::KeepOpen,
        _ => return Err("Unknown close decision.".into()),
    };
    let state = app.state::<Desktop>();
    match state.handle.lifecycle().decide(decision)? {
        Decided::Retry(token) => {
            trace(app, "retry", None);
            crate::update::retried(app, token);
            begin(app, token);
        }
        // The control thread reads the discard from the lifecycle while it
        // drains: no message that could be refused.
        Decided::Discard(intent) => {
            trace(app, "discard", None);
            crate::update::cancel(app);
            carry_out(app, intent);
        }
        Decided::KeepOpen => {
            trace(app, "kept-open", None);
            crate::update::cancel(app);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_native_window::waits::{open, LOADER_SECONDS};

    /// An open's stages can take 60 s (capture 5, save 10, load 35, the
    /// target's first save 10): a close that waits less refuses to save
    /// while the open is still within its own limits.
    #[test]
    fn a_close_waits_out_the_longest_song_open() {
        let worst = open::CAPTURE + open::SAVE + open::LOAD + open::SAVE;
        assert!(OPEN_WAIT > worst, "{OPEN_WAIT:?} vs {worst:?}");
        assert!(OPEN_WAIT > Duration::from_secs(LOADER_SECONDS));
    }
}
