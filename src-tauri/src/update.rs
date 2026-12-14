//! The running NOTE bundle is the only target. A download never initiates
//! replacement until the existing close lifecycle has acknowledged a save.
pub mod backup;
mod feed;
use crate::{closing, songs, Desktop};
use note_native_audio::lifecycle::{Intent, Phase, Request};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};
use tauri::Manager;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn private_dir(path: &Path) -> Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(e)
            if e.kind() == std::io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(path)?.is_dir() =>
        {
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

// Shared with the manual installer so two upgrades cannot move the same app.
struct InstallLock(PathBuf);
impl InstallLock {
    fn acquire(parent: &Path) -> Result<Self> {
        let lock = parent.join(".NOTE.install-lock");
        if !Command::new("/usr/bin/shlock")
            .args(["-p", &std::process::id().to_string(), "-f"])
            .arg(&lock)
            .status()?
            .success()
        {
            return Err(
                "Another installation is in progress, or the app folder is read-only.".into(),
            );
        }
        Ok(Self(lock))
    }
}
impl Drop for InstallLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn scratch(parent: &Path, prefix: &str) -> Result<Scratch> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let path = parent.join(format!("{prefix}-{}-{stamp}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&path)?;
    Ok(Scratch(path))
}

// One atomic filesystem transaction. If the volume doesn't implement swap,
// leave the old installation in place. Never emulate this with delete/copy.
#[cfg(target_os = "macos")]
fn exchange(a: &Path, b: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let (a, b) = (
        CString::new(a.as_os_str().as_bytes())?,
        CString::new(b.as_os_str().as_bytes())?,
    );
    // SAFETY: two owned NUL-terminated names remain alive through the syscall.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(format!(
            "The disk could not switch versions safely. {}. Try your Applications folder.",
            std::io::Error::last_os_error()
        )
        .into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn exchange(_a: &Path, _b: &Path) -> Result<()> {
    Err("Updates require macOS.".into())
}

#[derive(Default)]
pub struct State {
    downloading: Mutex<()>,
    pending: Mutex<Option<(u32, feed::Prepared)>>,
    installed: Mutex<Option<feed::Prepared>>,
}

fn source(app: &tauri::AppHandle) -> Result<feed::Source> {
    let d = app.state::<Desktop>();
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or("Unknown app location.")?;
    if !crate::settings::release_build(Some(dir), env!("CARGO_PKG_VERSION")) {
        return Err("Update checks are only available in a release build.".into());
    }
    let bundle = dir
        .parent()
        .and_then(Path::parent)
        .ok_or("Missing app bundle.")?
        .to_path_buf();
    let fixture = d
        .qa_dir
        .as_ref()
        .and_then(|_| std::env::var_os("NOTE_UPDATE_FIXTURE"))
        .map(PathBuf::from);
    Ok(feed::Source { bundle, fixture })
}
fn idle(app: &tauri::AppHandle) -> Result<()> {
    let d = app.state::<Desktop>();
    let status = d.handle.snapshot();
    let songs = app.state::<songs::State>().state();
    if !status.ready
        || status.done
        || status.storage.loading
        || status.storage.error.is_some()
        || d.handle.lifecycle().phase() != Phase::Ready
        || songs.opening.is_some()
        || songs.exporting
    {
        return Err("Wait for NOTE to finish saving, opening or exporting, then try again.".into());
    }
    if songs::passing(&status)
        || status.audio.as_ref().is_none_or(|a| {
            a.audio_tracks
                .as_ref()
                .is_some_and(|t| t.recording.is_some())
                || a.looper.as_ref().is_some_and(|l| {
                    !matches!(
                        l.state.state,
                        note_core::looper::Mode::Empty | note_core::looper::Mode::Paused
                    )
                })
        })
    {
        return Err("Stop playback and recording before updating NOTE.".into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Check,
    Install { version: String, digest: String },
    Backups,
}

#[tauri::command]
pub async fn desktop_update(
    app: tauri::AppHandle,
    version: u32,
    request: Action,
) -> std::result::Result<Value, String> {
    if version != crate::wire::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    tauri::async_runtime::spawn_blocking(move || handle(&app, request).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

fn handle(app: &tauri::AppHandle, request: Action) -> Result<Value> {
    let d = app.state::<Desktop>();
    match request {
        Action::Check => Ok(serde_json::to_value(source(app)?.inspect()?)?),
        Action::Backups => {
            let folder = backup::root(&d.data_dir)?;
            if d.qa_dir.is_none()
                && !Command::new("/usr/bin/open")
                    .arg(folder)
                    .status()?
                    .success()
            {
                return Err("Couldn’t open the backup folder.".into());
            }
            Ok(Value::Null)
        }
        Action::Install { version, digest } => {
            let updates = app.state::<State>();
            let _busy = updates
                .downloading
                .try_lock()
                .map_err(|_| "An update is already downloading.")?;
            idle(app)?;
            let source = source(app)?;
            if let Some(qa) = &d.qa_dir {
                let allowed = qa
                    .parent()
                    .ok_or("No QA root.")?
                    .join("Applications/NOTE.app");
                if source.fixture.is_none()
                    || allowed.canonicalize()? != source.bundle
                    || !d
                        .data_dir
                        .canonicalize()?
                        .starts_with(qa.parent().unwrap().canonicalize()?)
                {
                    return Err("QA updates need an isolated fixture.".into());
                }
            }
            let staged = source.stage(&version, &digest)?;
            idle(app)?;
            let mut slot = updates.pending.lock().unwrap();
            let Request::Begun(token) = d.handle.lifecycle().request_close(Intent::Quit) else {
                return Err("NOTE is already closing.".into());
            };
            *slot = Some((token, staged));
            drop(slot);
            closing::begin(app, token);
            Ok(json!({"scheduled":true}))
        }
    }
}

pub fn cancel(app: &tauri::AppHandle, token: u32) {
    let mut slot = app.state::<State>().inner().pending.lock().unwrap();
    if slot.as_ref().is_some_and(|(n, _)| *n == token) {
        slot.take();
    }
}

impl feed::Prepared {
    fn staged(&self) -> PathBuf {
        self.work.path().join("new/NOTE.app")
    }
    fn apply(&self, data: &Path) -> Result<()> {
        let new = self.staged();
        feed::verify_bundle(&new, &self.version)?;
        self.package.check_architectures(&new)?;
        feed::verify_bundle(&self.target, env!("CARGO_PKG_VERSION"))?;
        let saved = backup::snapshot(data)?;
        let zip = saved.join("Previous.app.zip");
        let partial = saved.join(".Previous.partial");
        if !Command::new("/usr/bin/ditto")
            .args([
                "-c",
                "-k",
                "--keepParent",
                "--norsrc",
                "--noextattr",
                "--noqtn",
                "--noacl",
            ])
            .arg(&self.target)
            .arg(&partial)
            .status()?
            .success()
        {
            return Err("Couldn’t keep a copy of the existing NOTE app. Check free space.".into());
        }
        if !Command::new("/usr/bin/unzip")
            .arg("-tq")
            .arg(&partial)
            .output()?
            .status
            .success()
        {
            return Err(
                "The previous app backup failed verification. Nothing was installed.".into(),
            );
        }
        fs::rename(partial, zip)?;
        fs::write(
            saved.join("versions.json"),
            serde_json::to_vec(&json!({"from":env!("CARGO_PKG_VERSION"),"to":self.version}))?,
        )?;
        exchange(&new, &self.target)
    }
}

// On a failed save, close cancellation, timeout, or discard, this transition
// is never reached. Normal close and quit do no update work.
pub fn after_save(app: &tauri::AppHandle, token: u32) -> Result<()> {
    let state = app.state::<State>();
    let mut slot = state.pending.lock().unwrap();
    if !slot.as_ref().is_some_and(|(n, _)| *n == token) {
        return Ok(());
    }
    let (_, ready) = slot.take().unwrap();
    let data = &app.state::<Desktop>().data_dir;
    ready.apply(data)?;
    *state.installed.lock().unwrap() = Some(ready);
    Ok(())
}

// The old instance continues to own the song index until the process exits.
// Spawn the signed replacement directly and wait in the child before it opens
// any WebView, session, or audio device. No name-based Launch Services lookup.
pub fn wait_for_parent() {
    if let Some(pid) = std::env::var("NOTE_REPLACING_PID")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
    {
        std::env::remove_var("NOTE_REPLACING_PID");
        for _ in 0..600 {
            // SAFETY: getppid has no arguments and cannot fail.
            if unsafe { libc::getppid() } != pid {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // The old one still owns the lock. Don't open an incomplete Library.
        std::process::exit(1);
    }
}

pub fn installed(app: &tauri::AppHandle) -> bool {
    app.state::<State>().installed.lock().unwrap().is_some()
}

pub fn restart(app: &tauri::AppHandle) {
    let Some(ready) = app.state::<State>().installed.lock().unwrap().take() else {
        return;
    };
    let desk = app.state::<Desktop>();
    let start = || {
        use std::process::Stdio;
        let mut child = Command::new(ready.target.join("Contents/MacOS/note-desktop"));
        child
            .env("NOTE_REPLACING_PID", std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(qa) = &desk.qa_dir {
            let next = qa.join("reopened");
            std::fs::create_dir_all(&next)?;
            child
                .env("NOTE_DESKTOP_QA_DIR", &next)
                .env("NOTE_DESKTOP_DATA_DIR", &desk.data_dir)
                .env("NOTE_DESKTOP_SILENT", "1")
                .env_remove("NOTE_UPDATE_FIXTURE");
        }
        child.spawn().map(|_| ())
    };
    if start().is_err() {
        if exchange(&ready.staged(), &ready.target).is_ok() {
            let _ = start();
        }
        if desk.qa_dir.is_none() {
            let _=Command::new("/usr/bin/osascript").args(["-e",r#"display alert "NOTE could not restart after updating" message "The old app and your songs are preserved in ~/Library/Application Support/NOTE Backups.""#]).status();
        }
    }
}
