//! The running NOTE bundle is the only target. A download never initiates
//! replacement until the existing close lifecycle has acknowledged a save,
//! and only a click starts that.
pub mod backup;
mod feed;
mod quiet;
use crate::{closing, songs, Desktop};
use note_native_audio::lifecycle::{Intent, Phase, Request};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use quiet::{Gate, Halt, Listen};
use std::{
    cell::Cell,
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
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
const LOCK: &str = ".NOTE.install-lock";
struct InstallLock(PathBuf);
impl InstallLock {
    fn acquire(parent: &Path) -> Result<Self> {
        let lock = parent.join(LOCK);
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
const STAGING: &str = ".note-update";
/// A staging folder whose NOTE ended in the middle of an update.
fn abandoned(name: &str) -> bool {
    left_by_an_ended_note(name, STAGING)
}
/// A `scratch` folder of this prefix whose process no longer runs.
fn left_by_an_ended_note(name: &str, prefix: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((pid, stamp)) = name
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-')?.split_once('-'))
    else {
        return false;
    };
    // SAFETY: signal 0 only asks whether the process exists.
    let ended = |pid| unsafe { libc::kill(pid, 0) } != 0
        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
    number(pid) && number(stamp) && pid.parse().is_ok_and(|pid| pid > 0 && ended(pid))
}
/// Remove what an interrupted update left beside the running app.
fn clear_staging(running: &Path) -> Result<()> {
    let apps = running.parent().ok_or("Missing application folder.")?;
    let mut left = vec![];
    for entry in fs::read_dir(apps)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && entry.file_name().to_str().is_some_and(abandoned)
            && !running.starts_with(entry.path())
        {
            left.push(entry.path());
        }
    }
    if left.is_empty() && fs::symlink_metadata(apps.join(LOCK)).is_err() {
        return Ok(());
    }
    // An installer at work keeps the lock, and then nothing is touched. A lock
    // whose owner ended is taken over here, and goes with the rest.
    let _lock = InstallLock::acquire(apps)?;
    for folder in left {
        fs::remove_dir_all(folder)?;
    }
    Ok(())
}
fn scratch(parent: &Path, prefix: &str) -> Result<Scratch> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    // The clock alone may give two folders made at once the same name.
    // (Digits only: `abandoned` reads these names.)
    static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = parent.join(format!("{prefix}-{}-{stamp}{made:04}", std::process::id()));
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

// A download belongs to the running app, even when the Settings window
// that started it has been closed. Only transient display data crosses over.
#[derive(Clone, Default, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
enum Progress {
    #[default]
    Idle,
    Preparing,
    Downloading {
        percent: u8,
    },
    Verifying,
    /// Downloaded and checked. A click switches to it.
    Ready {
        version: String,
        digest: String,
        notes: String,
    },
    /// Arriving by itself. No percent while it is being checked.
    Fetching {
        version: String,
        percent: Option<u8>,
        paused: bool,
    },
    /// Out, and not fetched by itself: a click downloads it.
    Out {
        version: String,
    },
    Saving,
    Backup,
    Restarting,
}

fn report(app: &tauri::AppHandle, progress: Progress) {
    let event = format!(
        "window.dispatchEvent(new CustomEvent('note-update-progress',{{detail:{}}}))",
        json!(progress)
    );
    *app.state::<State>().progress.lock().unwrap() = progress;
    for label in ["main", "panel-settings"] {
        if let Some(view) = app.get_webview_window(label) {
            let _ = view.eval(&event);
        }
    }
}

/// The one download NOTE started by itself.
#[derive(Default)]
struct Unasked(Option<(String, String, Arc<AtomicBool>)>);
impl Unasked {
    /// The flag for a new download of this release, stopping any other; None
    /// when this one is already on its way.
    fn begin(&mut self, version: &str, digest: &str) -> Option<Arc<AtomicBool>> {
        if self.0.as_ref().is_some_and(|(v, d, _)| (v.as_str(), d.as_str()) == (version, digest)) {
            return None;
        }
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        self.0 = Some((version.into(), digest.into(), stop.clone()));
        Some(stop)
    }
    fn stop(&mut self) {
        if let Some((_, _, stop)) = self.0.take() {
            stop.store(true, Ordering::Release);
        }
    }
    fn end(&mut self, ended: &Arc<AtomicBool>) {
        if self.0.as_ref().is_some_and(|(_, _, stop)| Arc::ptr_eq(stop, ended)) {
            self.0 = None;
        }
    }
    /// Already on its way, and not this release.
    fn other(&self, version: &str, digest: &str) -> bool {
        self.0.as_ref().is_some_and(|(v, d, _)| (v.as_str(), d.as_str()) != (version, digest))
    }
}

#[derive(Default)]
pub struct State {
    progress: Mutex<Progress>,
    /// Held by whoever is downloading or unpacking.
    downloading: Mutex<()>,
    /// One click at a time.
    clicked: Mutex<()>,
    unasked: Mutex<Unasked>,
    /// Unpacked beside the app, waiting for a click.
    staged: Mutex<Option<feed::Prepared>>,
    /// A release that failed its checks: not fetched again by itself this run.
    broken: Mutex<Option<(String, String)>>,
    pending: Mutex<Option<(u32, feed::Prepared)>>,
    installed: Mutex<Option<feed::Prepared>>,
    /// A backup to restore: waiting for the close's save, then for the exit.
    restoring: Mutex<Option<(u32, String)>>,
    restore: Mutex<Option<String>>,
}
fn ready(update: &feed::Prepared) -> Progress {
    Progress::Ready {
        version: update.version.clone(),
        digest: update.digest.clone(),
        notes: update.notes.clone(),
    }
}

fn source(app: &tauri::AppHandle) -> Result<feed::Source> {
    let d = app.state::<Desktop>();
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or("Unknown app location.")?;
    if !crate::settings::release_build(Some(dir), env!("CARGO_PKG_VERSION")) {
        return Err("Update checks are only available in a release build.".into());
    }
    let id = crate::qa::bundle_id().ok_or("Missing app bundle.")?.into();
    let bundle = dir
        .parent()
        .and_then(Path::parent)
        .ok_or("Missing app bundle.")?
        .to_path_buf();
    let fixture = d
        .qa_dir
        .as_ref()
        .and_then(|_| crate::qa::var("NOTE_UPDATE_FIXTURE"))
        .map(PathBuf::from);
    // macOS may clear a cache when the disk fills. The download starts again.
    let downloads = match &d.qa_dir {
        Some(qa) => qa.join("update"),
        None => app.path().app_cache_dir()?.join("Update"),
    };
    Ok(feed::Source {
        root: feed::ROOT.into(),
        bundle,
        id,
        downloads,
        library: d.data_dir.clone(),
        fixture,
    })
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

/// Below this a sample is silence (-66 dB).
const SILENT: f32 = 0.0005;
/// The song plays or records, or something sounds.
fn sounding(app: &tauri::AppHandle) -> bool {
    let status = app.state::<Desktop>().handle.snapshot();
    app.state::<songs::State>().state().exporting
        || app.state::<crate::export::video::Films>().active()
        || status.listening.is_some()
        || status.audio.as_ref().is_some_and(|a| {
            a.held > 0
                || a.peak > SILENT
                || a.audio_tracks.as_ref().is_some_and(|t| t.recording.is_some())
                || a.looper.as_ref().is_some_and(|l| {
                    !matches!(
                        l.state.state,
                        note_core::looper::Mode::Empty | note_core::looper::Mode::Paused
                    )
                })
        })
}

/// An install the person asked for is under way.
fn switching(updates: &State) -> bool {
    updates.clicked.try_lock().is_err()
        || updates.pending.lock().unwrap().is_some()
        || updates.installed.lock().unwrap().is_some()
}

/// Bring a release here by itself, unless it is here or on its way.
fn fetch(app: &tauri::AppHandle, version: String, digest: String) {
    let updates = app.state::<State>();
    if switching(&updates) {
        return;
    }
    {
        let mut staged = updates.staged.lock().unwrap();
        if let Some(update) = staged.as_ref() {
            if update.version == version && update.digest == digest {
                let now = ready(update);
                drop(staged);
                return report(app, now);
            }
            staged.take();
        }
    }
    let release = (version.clone(), digest.clone());
    if updates.broken.lock().unwrap().as_ref() == Some(&release) {
        return report(app, Progress::Out { version });
    }
    let Some(stop) = updates.unasked.lock().unwrap().begin(&version, &digest) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        quiet::work_in_background(true);
        let updates = app.state::<State>();
        let _busy = updates.downloading.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(source) = source(&app) else {
            return;
        };
        if stop.load(Ordering::Acquire) {
            return;
        }
        // What an earlier run left unpacked goes first.
        let _ = clear_staging(&source.bundle);
        let (held, percent, arrived) = (Cell::new(false), Cell::new(None), Cell::new(false));
        let show = || {
            if !stop.load(Ordering::Acquire) {
                report(
                    &app,
                    Progress::Fetching {
                        version: version.clone(),
                        percent: percent.get(),
                        paused: held.get(),
                    },
                );
            }
        };
        let busy = || sounding(&app);
        let hold = |now| {
            held.set(now);
            show();
        };
        let gate = Gate::new(
            &stop,
            Some(Listen {
                busy: &busy,
                metered: &quiet::metered,
                calm: quiet::CALM,
                reserve: feed::RESERVE,
                held: &hold,
            }),
        );
        let result = source.prepare(&version, &digest, &gate, |step| {
            match step {
                Progress::Downloading { percent: now } => percent.set(Some(now)),
                _ => percent.set(None),
            }
            arrived.set(true);
            show();
        });
        let mut unasked = updates.unasked.lock().unwrap();
        if stop.load(Ordering::Acquire) {
            return;
        }
        unasked.end(&stop);
        match result {
            Ok(update) => {
                let now = ready(&update);
                *updates.staged.lock().unwrap() = Some(update);
                report(&app, now);
            }
            Err(error) => {
                note_native_audio::report!("NOTE did not get the update by itself. {error}");
                let halt = error.downcast_ref::<Halt>();
                // The connection: the next look tries again, quietly.
                if matches!(halt, Some(Halt::Lost(_) | Halt::Refused(_))) {
                    return report(&app, Progress::Idle);
                }
                // What arrived and failed is not fetched again this run.
                if halt.is_none() && arrived.get() {
                    *updates.broken.lock().unwrap() = Some(release);
                }
                report(&app, Progress::Out { version: version.clone() });
            }
        }
    });
}

/// Stop what NOTE started by itself. `discard` also drops an unpacked update.
fn stop(app: &tauri::AppHandle, discard: bool) {
    let updates = app.state::<State>();
    updates.unasked.lock().unwrap().stop();
    if discard {
        updates.staged.lock().unwrap().take();
    }
    if switching(&updates) {
        return;
    }
    let kept = updates.staged.lock().unwrap().as_ref().map(ready);
    report(app, kept.unwrap_or_default());
}

/// A newer release replaces the older one: never two downloads.
fn replace(app: &tauri::AppHandle, source: &feed::Source, offer: &feed::Check) {
    let updates = app.state::<State>();
    if switching(&updates) {
        return;
    }
    let current = |v: &str, d: &str| offer.available && v == offer.latest && d == offer.digest;
    let old = updates
        .staged
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|u| !current(&u.version, &u.digest))
        || updates.unasked.lock().unwrap().other(&offer.latest, &offer.digest);
    if old {
        stop(app, true);
    }
    if let Ok(_free) = updates.downloading.try_lock() {
        let small = offer.small_digest();
        let _ = feed::clear_downloads(&source.downloads, |v, d| {
            current(v, d) || offer.available && v == offer.latest && Some(d) == small
        });
    };
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Check,
    Progress,
    /// Download by itself, at low priority.
    Fetch { version: String, digest: String },
    /// Automatic downloads went off, or (`discard`) checks did.
    Stop { discard: bool },
    Install { version: String, digest: String },
    /// Open the backups folder.
    Backups,
    BackupList,
    /// Save, restart and put this backup in place of the Library.
    Restore { name: String },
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
        Action::Progress => Ok(json!(*app.state::<State>().progress.lock().unwrap())),
        Action::Check => {
            let source = source(app)?;
            let offer = source.inspect()?;
            replace(app, &source, &offer);
            Ok(serde_json::to_value(offer)?)
        }
        Action::Fetch { version, digest } => {
            source(app)?;
            fetch(app, version, digest);
            Ok(Value::Null)
        }
        Action::Stop { discard } => {
            stop(app, discard);
            Ok(Value::Null)
        }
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
        Action::BackupList => Ok(serde_json::to_value(backup::list(&d.data_dir)?)?),
        Action::Restore { name } => begin_restore(app, name),
        Action::Install { version, digest } => {
            let updates = app.state::<State>();
            let _one = updates
                .clicked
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
            // The click takes over from what was arriving by itself.
            updates.unasked.lock().unwrap().stop();
            report(app, Progress::Preparing);
            // Its own thread, so its lower priority ends with it.
            let result = std::thread::scope(|scope| {
                scope
                    .spawn(|| install(app, &source, &version, &digest))
                    .join()
                    .unwrap_or_else(|_| Err("The update stopped unexpectedly.".into()))
            });
            if result.is_err() {
                report(app, Progress::Idle);
            }
            result
        }
    }
}

fn install(
    app: &tauri::AppHandle,
    source: &feed::Source,
    version: &str,
    digest: &str,
) -> Result<Value> {
    let (d, updates) = (app.state::<Desktop>(), app.state::<State>());
    quiet::work_in_background(false);
    let _busy = updates.downloading.lock().unwrap_or_else(|e| e.into_inner());
    let kept = updates
        .staged
        .lock()
        .unwrap()
        .take()
        .filter(|u| u.version == version && u.digest == digest);
    let update = match kept {
        Some(update) => update,
        None => {
            let never = AtomicBool::new(false);
            source.prepare(version, digest, &Gate::new(&never, None), |p| report(app, p))?
        }
    };
    // Someone playing or recording is never interrupted, not even by a
    // message. The update stays ready.
    if idle(app).is_err() {
        let now = ready(&update);
        *updates.staged.lock().unwrap() = Some(update);
        report(app, now);
        return Ok(json!({"scheduled":false}));
    }
    let mut slot = updates.pending.lock().unwrap();
    let Request::Begun(token) = d.handle.lifecycle().request_close(Intent::Quit) else {
        return Err("NOTE is already closing.".into());
    };
    *slot = Some((token, update));
    drop(slot);
    report(app, Progress::Saving);
    closing::begin(app, token);
    Ok(json!({"scheduled":true}))
}

/// The closing save failed and is tried again, as another close.
pub fn retried(app: &tauri::AppHandle, token: u32) {
    app.state::<State>().carry(token);
}
/// NOTE stays open, or closes without saving.
pub fn cancel(app: &tauri::AppHandle) {
    if let Some(now) = app.state::<State>().let_go() {
        report(app, now);
    }
}

// What waits for a close's save.
impl State {
    /// It goes on waiting, for the close `token`.
    fn carry(&self, token: u32) {
        if let Some((waits_for, _)) = self.restoring.lock().unwrap().as_mut() {
            *waits_for = token;
        }
        if let Some((waits_for, _)) = self.pending.lock().unwrap().as_mut() {
            *waits_for = token;
        }
    }
    /// No save comes: the restore is dropped, the update ready for a click.
    fn let_go(&self) -> Option<Progress> {
        self.restoring.lock().unwrap().take();
        let (_, update) = self.pending.lock().unwrap().take()?;
        let now = ready(&update);
        *self.staged.lock().unwrap() = Some(update);
        Some(now)
    }
    /// The close `token` saved: a backup asked for goes to the exit.
    fn hand_over(&self, token: u32) -> bool {
        let asked = self.restoring.lock().unwrap().take_if(|(n, _)| *n == token);
        let handed = asked.is_some();
        if let Some((_, name)) = asked {
            *self.restore.lock().unwrap() = Some(name);
        }
        handed
    }
}

impl feed::Prepared {
    fn staged(&self) -> PathBuf {
        self.work.path().join("new/NOTE.app")
    }
    fn apply(&self, data: &Path) -> Result<()> {
        let new = self.staged();
        let _lock = InstallLock::acquire(self.target.parent().ok_or("Missing application folder.")?)?;
        feed::verify_bundle(&new, &self.version, &self.id)?;
        self.package.check_architectures(&new)?;
        feed::verify_installed(&self.target, env!("CARGO_PKG_VERSION"), &self.id)?;
        let saved = backup::snapshot(data)?;
        let zip = saved.join(backup::PREVIOUS_APP);
        let partial = saved.join(backup::UNFINISHED_APP);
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
        // Without a switch there is no previous app. The Library copy stays.
        exchange(&new, &self.target).inspect_err(|_| {
            let _ = fs::remove_file(saved.join(backup::PREVIOUS_APP));
        })
    }
}

fn tidy(source: &feed::Source, running: &str) -> Result<()> {
    let version = semver::Version::parse(running)?;
    let newer = |v: &str| semver::Version::parse(v).is_ok_and(|v| v > version);
    // Each on its own: one that fails leaves the others to be done.
    let done = [
        backup::keep_newest_apps(&source.library, running),
        feed::clear_downloads(&source.downloads, |v, _| newer(v)),
        clear_staging(&source.bundle),
    ];
    done.into_iter().collect()
}

/// After a launch has had time to open, then this often, NOTE asks whether
/// today's backup is made.
const BACKUP_AFTER: std::time::Duration = std::time::Duration::from_secs(90);
const BACKUP_EVERY: std::time::Duration = std::time::Duration::from_secs(600);

/// Tell the person the daily backup fails, or works again (src/ui/problems.ts).
fn say_backup(app: &tauri::AppHandle, failed: bool, space: bool) {
    if let Some(view) = app.get_webview_window("main") {
        let _ = view.eval(format!(
            "window.dispatchEvent(new CustomEvent('note-backup',{{detail:{}}}))",
            json!({"failed":failed,"space":space})
        ));
    }
}

/// Only the installed NOTE makes and clears daily backups: a development build
/// or a test run shares the folder's name and must not.
fn keep_daily_backups(app: &tauri::AppHandle) {
    let installed = std::env::current_exe().is_ok_and(|exe| {
        crate::settings::release_build(exe.parent(), env!("CARGO_PKG_VERSION"))
    });
    if !installed || app.state::<Desktop>().qa_dir.is_some() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        quiet::work_in_background(true);
        std::thread::sleep(BACKUP_AFTER);
        let mut failing = false;
        loop {
            // Never while anything plays or records, or is being saved.
            let busy = || sounding(&app) || idle(&app).is_err();
            if !busy() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64);
                match backup::daily(&app.state::<Desktop>().data_dir, now, &busy) {
                    // Put off, because something began to sound: not a failure.
                    Err(_) if busy() => {}
                    Err(error) => {
                        // Said and logged when it starts to fail, not on every try.
                        if !failing {
                            failing = true;
                            note_native_audio::report!("NOTE could not back up the Library today. {error}");
                            say_backup(&app, true, error.to_string().contains("Not enough free disk space"));
                        }
                    }
                    Ok(_) if failing => {
                        failing = false;
                        say_backup(&app, false, false);
                    }
                    Ok(_) => {}
                }
            }
            std::thread::sleep(BACKUP_EVERY);
        }
    });
}

/// Restore `name` once the work is saved: NOTE closes, and the NOTE that
/// follows puts the backup in place before it opens anything.
fn begin_restore(app: &tauri::AppHandle, name: String) -> Result<serde_json::Value> {
    let (d, updates) = (app.state::<Desktop>(), app.state::<State>());
    let _one = updates
        .clicked
        .try_lock()
        .map_err(|_| "NOTE is busy updating.")?;
    if idle(app).is_err() {
        return Err("Stop playback and recording, then try again.".into());
    }
    if !backup::offers(&d.data_dir, &name) {
        return Err("That backup is no longer there.".into());
    }
    let mut slot = updates.restoring.lock().unwrap();
    let Request::Begun(token) = d.handle.lifecycle().request_close(Intent::Quit) else {
        return Err("NOTE is already closing.".into());
    };
    *slot = Some((token, name));
    drop(slot);
    closing::begin(app, token);
    Ok(json!({"scheduled":true}))
}

/// Start the NOTE that takes over from this one.
fn successor(program: &Path) -> Command {
    use std::process::Stdio;
    let mut child = Command::new(program);
    child
        .env("NOTE_REPLACING_PID", std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child
}

/// Clear what past updates left, once this version has proved it runs.
pub fn settle(app: &tauri::AppHandle) {
    keep_daily_backups(app);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        let (desk, updates) = (app.state::<Desktop>(), app.state::<State>());
        // An update already under way comes first. The next launch clears.
        let Ok(_none) = updates.downloading.try_lock() else {
            return;
        };
        let Ok(source) = source(&app) else {
            return;
        };
        if !desk.handle.snapshot().ready || updates.pending.lock().unwrap().is_some() {
            return;
        }
        if let Err(error) = tidy(&source, env!("CARGO_PKG_VERSION")) {
            note_native_audio::report!("NOTE could not clear up after an update. {error}");
        }
    });
}

// On a failed save, close cancellation, timeout, or discard, this transition
// is never reached. Normal close and quit do no update work.
pub fn after_save(app: &tauri::AppHandle, token: u32) -> Result<()> {
    let state = app.state::<State>();
    if state.hand_over(token) {
        return Ok(());
    }
    let Some((_, ready)) = state.pending.lock().unwrap().take_if(|(n, _)| *n == token) else {
        return Ok(());
    };
    let data = &app.state::<Desktop>().data_dir;
    report(app, Progress::Backup);
    if let Err(error) = ready.apply(data) {
        report(app, Progress::Out { version: ready.version.clone() });
        return Err(error);
    }
    *state.installed.lock().unwrap() = Some(ready);
    report(app, Progress::Restarting);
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
        backup::gave_up_waiting();
        std::process::exit(1);
    }
}

pub fn installed(app: &tauri::AppHandle) -> bool {
    app.state::<State>().installed.lock().unwrap().is_some()
}

pub fn restart(app: &tauri::AppHandle) {
    let state = app.state::<State>();
    // On the way out, an update nobody clicked is not left beside the app.
    state.unasked.lock().unwrap().stop();
    state.staged.lock().unwrap().take();
    if let Some(name) = state.restore.lock().unwrap().take() {
        let started = std::env::current_exe().and_then(|program| {
            successor(&program)
                .env(backup::RESTORE_ENV, name)
                .spawn()
                .map(|_| ())
        });
        if let Err(error) = started {
            note_native_audio::report!("NOTE could not restart to restore a backup. {error}");
            backup::never_began(&app.state::<Desktop>().data_dir);
        }
        return;
    }
    let Some(ready) = state.installed.lock().unwrap().take() else {
        return;
    };
    let desk = app.state::<Desktop>();
    let start = || {
        let mut child = successor(&ready.target.join("Contents/MacOS/note-desktop"));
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

#[cfg(test)]
mod tests {
    use super::*;
    use note_native_audio::lifecycle::{Decided, Decision, Lifecycle};
    const QA: &str = "com.prvctice.note.update-test";
    const CURRENT: &str = env!("CARGO_PKG_VERSION");

    fn tool(name: &str, args: &[&str]) {
        let r = Command::new(name).args(args).output().unwrap();
        assert!(r.status.success(), "{name} {args:?}: {}", String::from_utf8_lossy(&r.stderr));
    }
    fn text(path: &Path) -> &str {
        path.to_str().unwrap()
    }
    /// A stand-in app that only answers --bridge-version, signed ad hoc.
    fn app(folder: &Path, program: &Path, version: &str, id: &str, minimum: &str) -> PathBuf {
        app_with(folder, program, version, id, minimum, &[])
    }
    fn app_with(folder: &Path, program: &Path, version: &str, id: &str, minimum: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let app = folder.join("NOTE.app");
        let contents = app.join("Contents");
        for name in ["MacOS", "Resources", "Frameworks"] {
            fs::create_dir_all(contents.join(name)).unwrap();
        }
        let values = [
            ("CFBundleIdentifier", id),
            ("CFBundleShortVersionString", version),
            ("CFBundleExecutable", "note-desktop"),
            ("CFBundlePackageType", "APPL"),
            ("LSMinimumSystemVersion", minimum),
        ];
        let plist: String = values.iter().map(|(k, v)| format!("<key>{k}</key><string>{v}</string>")).collect();
        fs::write(contents.join("Info.plist"), format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>{plist}</dict></plist>")).unwrap();
        fs::write(contents.join("Resources/release.json"), json!({"version": version}).to_string()).unwrap();
        for (path, bytes) in files {
            let at = contents.join("Resources").join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, bytes).unwrap();
        }
        for name in ["Frameworks/libnote_mp3.dylib", "MacOS/note-mcp", "MacOS/note-desktop"] {
            fs::copy(program, contents.join(name)).unwrap();
            if name != "MacOS/note-desktop" {
                tool("/usr/bin/codesign", &["-s", "-", "-f", text(&contents.join(name))]);
            }
        }
        tool("/usr/bin/codesign", &["-s", "-", "-f", text(&app)]);
        app
    }
    fn get(source: &feed::Source, digest: &str) -> Result<feed::Archive> {
        let never = AtomicBool::new(false);
        source.download("99.0.0", digest, false, &Cell::new(false), &Gate::new(&never, None), |_| {})
    }
    fn stage(source: &feed::Source, archive: feed::Archive) -> Result<feed::Prepared> {
        source.stage(&archive, &Gate::new(&AtomicBool::new(false), None))
    }
    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn an_update_downloads_once_waits_installs_and_cleans_up_after_itself() -> Result<()> {
        let root = scratch(&std::env::temp_dir(), "note-update-test")?;
        let root = root.path().canonicalize()?;
        let at = |name: &str| root.join(name);
        for name in ["Applications", "feed", "Support/NOTE", "Other", "Elsewhere"] {
            fs::create_dir_all(at(name))?;
        }
        let (apps, feed, program, library) = (at("Applications"), at("feed"), at("program"), at("Support/NOTE"));
        fs::write(library.join("current-loop.json"), "a song")?;
        fs::write(at("program.c"), "#include <stdio.h>\nint main(void) { puts(\"NOTE-DESKTOP-PROTOCOL:1\"); }")?;
        tool("clang", &["-arch", "arm64", "-arch", "x86_64", text(&at("program.c")), "-o", text(&program)]);
        tool("/usr/bin/openssl", &["genrsa", "-out", text(&at("key.pem")), "2048"]);
        tool("/usr/bin/openssl", &["rsa", "-in", text(&at("key.pem")), "-pubout", "-out", text(&feed.join("public.pem"))]);
        let archive = feed.join("NOTE-mac-universal.zip");
        let publish = |minimum: &str| {
            let new = app(&at("Other"), &program, "99.0.0", QA, minimum);
            let _ = fs::remove_file(&archive);
            tool("/usr/bin/ditto", &["-c", "-k", "--keepParent", text(&new), text(&archive)]);
            let sum = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(&archive).output().unwrap().stdout;
            let sha256 = String::from_utf8(sum).unwrap()[..64].to_owned();
            fs::write(feed.join("version.json"), json!({"name": "NOTE", "version": "99.0.0", "architecture": "universal",
                "file": "NOTE-mac-universal.zip", "bytes": fs::metadata(&archive).unwrap().len(), "sha256": sha256,
                "minimumMacOS": "13.3"}).to_string()).unwrap();
            tool("/usr/bin/openssl", &["dgst", "-sha256", "-sign", text(&at("key.pem")), "-out",
                text(&feed.join("version.json.sig")), text(&feed.join("version.json"))]);
            sha256
        };
        let bundle = app(&apps, &program, CURRENT, QA, "11.0");
        let source = || feed::Source {
            root: feed::ROOT.into(),
            bundle: bundle.clone(),
            id: QA.into(),
            downloads: at("Caches/Update"),
            library: library.clone(),
            fixture: Some(feed.clone()),
        };

        // An app that says it needs a newer macOS than its release does.
        let digest = publish("99.0");
        let downloaded = get(&source(), &digest)?;
        let refused = stage(&source(), downloaded).err().unwrap().to_string();
        assert!(refused.contains("needs macOS 99.0"), "{refused}");
        assert_eq!(names(&apps), ["NOTE.app"]);

        let digest = publish("13.3");
        assert!(!source().inspect()?.downloaded);
        get(&source(), &digest)?;
        // Still playing: nothing beside the app, and the archive is kept. The
        // earlier release's is not.
        assert_eq!(names(&apps), ["NOTE.app"]);
        assert_eq!(names(&at("Caches/Update")), [format!("NOTE-99.0.0-{digest}.zip")]);
        assert!(source().inspect()?.downloaded);
        fs::remove_file(&archive)?;
        let staged = stage(&source(), get(&source(), &digest)?)?;
        // The person kept NOTE open instead of quitting.
        drop(staged);
        assert_eq!(names(&apps), ["NOTE.app"]);
        feed::verify_installed(&bundle, CURRENT, QA)?;

        let staged = stage(&source(), get(&source(), &digest)?)?;
        staged.apply(&library)?;
        drop(staged);
        feed::verify_bundle(&bundle, "99.0.0", QA)?;
        assert_eq!(names(&apps), ["NOTE.app"]);
        let backups = at("Support/NOTE Backups");
        let snapshot = backups.join(&names(&backups)[0]);
        assert_eq!(fs::read(snapshot.join("Library/current-loop.json"))?, b"a song");
        assert!(snapshot.join("Previous.app.zip").exists());

        // The next launch clears what interrupted updates left, and only that.
        let mut ended = Command::new("/usr/bin/true").spawn()?;
        ended.wait()?;
        let (ended, running) = (ended.id(), std::process::id());
        let real = scratch(&apps, STAGING)?.path().file_name().unwrap().to_string_lossy().into_owned();
        let left = apps.join(real.replacen(&format!("-{running}-"), &format!("-{ended}-"), 1));
        fs::create_dir_all(left.join("new/NOTE.app"))?;
        std::os::unix::fs::symlink(at("Elsewhere"), left.join("link"))?;
        fs::write(at("Elsewhere/song"), "keep")?;
        std::os::unix::fs::symlink(at("Elsewhere"), apps.join(format!(".note-update-{ended}-2")))?;
        fs::create_dir(apps.join(format!(".note-update-{running}-3")))?;
        fs::create_dir(apps.join(".note-update-notes"))?;
        fs::write(apps.join(LOCK), format!("{running}\n"))?;
        assert!(tidy(&source(), "99.0.0").is_err(), "an installation is under way");
        assert!(left.exists());
        assert!(names(&at("Caches/Update")).is_empty(), "the installed archive is gone");
        fs::write(apps.join(LOCK), format!("{ended}\n"))?;
        std::thread::sleep(std::time::Duration::from_millis(1100));
        tidy(&source(), "99.0.0")?;
        let mut kept = vec![
            format!(".note-update-{ended}-2"),
            format!(".note-update-{running}-3"),
            ".note-update-notes".into(),
            "NOTE.app".into(),
        ];
        kept.sort();
        assert_eq!(names(&apps), kept);
        assert_eq!(fs::read(at("Elsewhere/song"))?, b"keep");

        // NOTE itself is only replaced by what its developer signed.
        let copy = app(&at("Other"), &program, "99.0.0", crate::legacy_id::NEW_ID, "11.0");
        feed::verify_installed(&copy, "99.0.0", crate::legacy_id::NEW_ID)?;
        let refused = feed::verify_bundle(&copy, "99.0.0", crate::legacy_id::NEW_ID).unwrap_err();
        assert!(refused.to_string().contains("signature"));
        Ok(())
    }

    const FILM_A: &str = "frontend/site/scenes/signal/assets/collection/a.mp4";
    const FILM_B: &str = "frontend/site/scenes/blue-hour/assets/01.mp4";
    fn sha(path: &Path) -> String {
        let out = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(path).output().unwrap().stdout;
        String::from_utf8(out).unwrap()[..64].to_owned()
    }
    /// A release server folder with an installed app, as scripts/small-update.mjs
    /// and the publisher leave it.
    struct Release {
        root: Scratch,
    }
    impl Release {
        fn new() -> Result<Self> {
            let root = scratch(&std::env::temp_dir(), "note-small-test")?;
            let at = |name: &str| root.path().join(name);
            for name in ["Applications", "feed", "Support/NOTE", "new"] {
                fs::create_dir_all(at(name))?;
            }
            fs::write(at("Support/NOTE/current-loop.json"), "a song")?;
            fs::write(at("program.c"), "#include <stdio.h>\nint main(void) { puts(\"NOTE-DESKTOP-PROTOCOL:1\"); }")?;
            tool("clang", &["-arch", "arm64", "-arch", "x86_64", text(&at("program.c")), "-o", text(&at("program"))]);
            tool("/usr/bin/openssl", &["genrsa", "-out", text(&at("key.pem")), "2048"]);
            tool("/usr/bin/openssl", &["rsa", "-in", text(&at("key.pem")), "-pubout", "-out", text(&at("feed/public.pem"))]);
            Ok(Self { root })
        }
        fn at(&self, name: &str) -> PathBuf {
            self.root.path().canonicalize().unwrap().join(name)
        }
        fn install(&self, films: &[(&str, &[u8])]) {
            let _ = fs::remove_dir_all(self.at("Applications/NOTE.app"));
            let _ = fs::remove_dir_all(self.at("Caches"));
            app_with(&self.at("Applications"), &self.at("program"), CURRENT, QA, "11.0", films);
        }
        fn zip(&self, app: &Path, name: &str) -> (u64, String) {
            let zip = self.at("feed").join(name);
            let _ = fs::remove_file(&zip);
            tool("/usr/bin/ditto", &["-c", "-k", "--keepParent", "--norsrc", text(app), text(&zip)]);
            (fs::metadata(&zip).unwrap().len(), sha(&zip))
        }
        /// Release 99.0.0 with both films, both archives and a signed
        /// manifest. `change` alters the manifest before it is signed.
        fn publish(&self, change: impl Fn(&mut Value)) -> (String, String) {
            let films: [(&str, &[u8]); 2] = [(FILM_A, &[7; 90_000]), (FILM_B, &[9; 70_000])];
            let new = app_with(&self.at("new"), &self.at("program"), "99.0.0", QA, "13.3", &films);
            let (bytes, sha256) = self.zip(&new, "NOTE-mac-universal.zip");
            let listed: Vec<_> = films.iter().map(|(path, _)| {
                let at = new.join("Contents/Resources").join(path);
                json!({"path": path, "bytes": fs::metadata(&at).unwrap().len(), "sha256": sha(&at)})
            }).collect();
            for (path, _) in films {
                fs::remove_file(new.join("Contents/Resources").join(path)).unwrap();
            }
            let (small_bytes, small_sha) = self.zip(&new, "NOTE-mac-universal-small.zip");
            fs::remove_dir_all(new).unwrap();
            let mut manifest = json!({"name": "NOTE", "version": "99.0.0", "architecture": "universal",
                "file": "NOTE-mac-universal.zip", "bytes": bytes, "sha256": sha256, "minimumMacOS": "13.3", "notes": "New things.",
                "small": {"file": "NOTE-mac-universal-small.zip", "bytes": small_bytes, "sha256": small_sha, "videos": listed}});
            change(&mut manifest);
            self.sign(&manifest);
            (sha256, small_sha)
        }
        fn sign(&self, manifest: &Value) {
            fs::write(self.at("feed/version.json"), manifest.to_string()).unwrap();
            tool("/usr/bin/openssl", &["dgst", "-sha256", "-sign", text(&self.at("key.pem")), "-out",
                text(&self.at("feed/version.json.sig")), text(&self.at("feed/version.json"))]);
        }
        fn source(&self) -> feed::Source {
            feed::Source {
                root: feed::ROOT.into(),
                bundle: self.at("Applications/NOTE.app"),
                id: QA.into(),
                downloads: self.at("Caches/Update"),
                library: self.at("Support/NOTE"),
                fixture: Some(self.at("feed")),
            }
        }
        fn kept(&self) -> Vec<String> {
            if self.at("Caches/Update").is_dir() { names(&self.at("Caches/Update")) } else { vec![] }
        }
        /// Download and unpack; the archive kept, and the films in the result.
        fn prepare(&self, digest: &str) -> Result<()> {
            let never = AtomicBool::new(false);
            let update = self.source().prepare("99.0.0", digest, &Gate::new(&never, None), |_| {})?;
            let resources = update.staged().join("Contents/Resources");
            assert_eq!(fs::read(resources.join(FILM_A))?, [7; 90_000]);
            assert_eq!(fs::read(resources.join(FILM_B))?, [9; 70_000]);
            assert_eq!(update.notes, "New things.");
            feed::verify_bundle(&update.staged(), "99.0.0", QA)?;
            Ok(())
        }
    }
    /// A close that asked for `ask`, with its save failed once.
    fn failed_close(state: &State, ask: impl FnOnce(&State, u32)) -> Lifecycle {
        let life = Lifecycle::default();
        let Request::Begun(token) = life.request_close(Intent::Quit) else { panic!() };
        ask(state, token);
        assert!(life.frontend_flushed(token) && life.save_failed(token, Phase::Saving));
        life
    }
    fn restore_asked(state: &State, token: u32) {
        *state.restoring.lock().unwrap() = Some((token, "Library-1".into()));
    }
    fn update_asked(state: &State, token: u32) {
        let update = feed::Prepared {
            package: feed::Package::Universal,
            target: PathBuf::new(),
            id: QA.into(),
            work: scratch(&std::env::temp_dir(), "note-retry-test").unwrap(),
            version: "99.0.0".into(),
            digest: "d".into(),
            notes: String::new(),
        };
        *state.pending.lock().unwrap() = Some((token, update));
    }
    #[test]
    fn a_retried_save_still_restores_or_updates() {
        for ask in [restore_asked, update_asked] {
            let state = State::default();
            let life = failed_close(&state, ask);
            let Ok(Decided::Retry(again)) = life.decide(Decision::Retry) else { panic!() };
            state.carry(again);
            // A second failure and retry change nothing.
            assert!(life.save_failed(again, Phase::Preparing));
            let Ok(Decided::Retry(again)) = life.decide(Decision::Retry) else { panic!() };
            state.carry(again);
            assert!(life.frontend_flushed(again));
            let restores = state.hand_over(again);
            let updates = state.pending.lock().unwrap().take_if(|(n, _)| *n == again).is_some();
            assert!(restores != updates);
            assert_eq!(state.restore.lock().unwrap().take().is_some(), restores);
        }
    }
    #[test]
    fn keeping_note_open_drops_the_restore_and_keeps_the_update_ready() {
        for ask in [restore_asked, update_asked] {
            let state = State::default();
            let life = failed_close(&state, ask);
            assert_eq!(life.decide(Decision::KeepOpen), Ok(Decided::KeepOpen));
            let now = state.let_go();
            assert_eq!(matches!(now, Some(Progress::Ready { .. })), state.staged.lock().unwrap().is_some());
            // The next quit is only a quit.
            let Request::Begun(token) = life.request_close(Intent::Quit) else { panic!() };
            assert!(!state.hand_over(token));
            assert!(state.pending.lock().unwrap().is_none() && state.restore.lock().unwrap().is_none());
        }
    }
    fn only(digest: &str) -> Vec<String> {
        vec![format!("NOTE-99.0.0-{digest}.zip")]
    }

    #[test]
    fn a_small_update_adds_the_installed_films_and_anything_wrong_takes_the_whole_one() -> Result<()> {
        let release = Release::new()?;
        let same: [(&str, &[u8]); 2] = [(FILM_A, &[7; 90_000]), (FILM_B, &[9; 70_000])];
        release.install(&same);
        let (whole, small) = release.publish(|_| {});
        // Offered as the smaller download.
        let offer = release.source().inspect()?;
        assert_eq!(offer.digest, whole);
        assert!(offer.bytes < fs::metadata(release.at("feed/NOTE-mac-universal.zip"))?.len());
        release.prepare(&whole)?;
        assert_eq!(release.kept(), only(&small));
        assert!(release.source().inspect()?.downloaded);
        assert_eq!(names(&release.at("Applications")), ["NOTE.app"], "the unpacked copy goes with its owner");
        // And installs: the finished app is the release, films and all.
        let never = AtomicBool::new(false);
        let update = release.source().prepare("99.0.0", &whole, &Gate::new(&never, None), |_| {})?;
        update.apply(&release.at("Support/NOTE"))?;
        drop(update);
        let installed = release.at("Applications/NOTE.app");
        feed::verify_bundle(&installed, "99.0.0", QA)?;
        assert_eq!(fs::read(installed.join("Contents/Resources").join(FILM_B))?, [9; 70_000]);

        // An older copy without one of the films: the whole archive, directly.
        release.install(&same[..1]);
        release.prepare(&whole)?;
        assert_eq!(release.kept(), only(&whole), "never two downloads");

        // A film here differs, at the same length.
        release.install(&[(FILM_A, &[7; 90_000]), (FILM_B, &[1; 70_000])]);
        release.prepare(&whole)?;
        assert_eq!(release.kept(), only(&whole));

        // The small archive is damaged on the server, or missing from it.
        for damage in [true, false] {
            release.install(&same);
            release.publish(|_| {});
            let (digest, _) = release.publish(|_| {});
            let zip = release.at("feed/NOTE-mac-universal-small.zip");
            if damage {
                let mut bytes = fs::read(&zip)?;
                let middle = bytes.len() / 2;
                bytes[middle] ^= 1;
                fs::write(&zip, bytes)?;
            } else {
                fs::remove_file(&zip)?;
            }
            release.prepare(&digest)?;
            assert_eq!(release.kept(), only(&digest));
        }

        // A signed small archive that does not finish to a sealed app: it lacks
        // something that is not on the list, or the list names another film.
        for fault in ["lacks", "names"] {
            release.install(&same);
            let (digest, _) = release.publish(|m| {
                if fault == "names" {
                    m["small"]["videos"][1]["sha256"] = "0".repeat(64).into();
                } else {
                    m["small"]["videos"].as_array_mut().unwrap().pop();
                }
            });
            release.prepare(&digest)?;
            assert_eq!(release.kept(), only(&digest), "{fault}");
        }

        // A list that could reach outside, or is not the expected shape, is
        // ignored as a whole.
        for bad in ["../a.mp4", "/tmp/a.mp4", "a/../../b.mp4", "a/.b.mp4", "a//b.mp4", "frontend/site/app.js", "a\\b.mp4"] {
            release.install(&same);
            let (digest, _) = release.publish(|m| m["small"]["videos"][0]["path"] = bad.into());
            assert!(release.source().inspect()?.small_digest().is_none(), "{bad}");
            release.prepare(&digest)?;
        }
        for (field, value) in [("file", json!("../NOTE-mac-universal-small.zip")), ("file", json!("NOTE-mac-universal.zip")),
            ("sha256", json!("x")), ("bytes", json!(0)), ("videos", json!("all"))] {
            release.publish(|m| m["small"][field] = value.clone());
            assert!(release.source().inspect()?.small_digest().is_none(), "{field} {value}");
        }

        // Changed after signing: nothing is read from it.
        release.install(&same);
        release.publish(|_| {});
        let mut altered: Value = serde_json::from_slice(&fs::read(release.at("feed/version.json"))?)?;
        altered["small"]["videos"][0]["sha256"] = "1".repeat(64).into();
        fs::write(release.at("feed/version.json"), altered.to_string())?;
        assert!(release.source().inspect().unwrap_err().to_string().contains("publisher"));
        assert!(release.kept().is_empty());
        Ok(())
    }

    #[test]
    fn a_film_is_only_taken_from_a_real_file_inside_the_installed_app() -> Result<()> {
        let release = Release::new()?;
        release.install(&[(FILM_A, &[7; 90_000])]);
        let (_, small) = release.publish(|m| { m["small"]["videos"].as_array_mut().unwrap().pop(); });
        assert!(release.source().inspect()?.small_digest() == Some(&small));
        let film = release.at("Applications/NOTE.app/Contents/Resources").join(FILM_A);
        fs::rename(&film, release.at("elsewhere.mp4"))?;
        std::os::unix::fs::symlink(release.at("elsewhere.mp4"), &film)?;
        // A link is not the film: the small archive is not even tried.
        let offer = release.source().inspect()?;
        assert_eq!(offer.bytes, fs::metadata(release.at("feed/NOTE-mac-universal.zip"))?.len());
        Ok(())
    }

    #[test]
    fn an_unasked_download_needs_a_free_network_spare_room_and_a_writable_folder() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let release = Release::new()?;
        release.install(&[(FILM_A, &[7; 90_000]), (FILM_B, &[9; 70_000])]);
        let (whole, small) = release.publish(|_| {});
        let never = AtomicBool::new(false);
        let unasked = |metered: bool, reserve: u64| -> Result<()> {
            let asked = move || Some(metered);
            let listen = Listen { busy: &|| false, metered: &asked, calm: std::time::Duration::ZERO, reserve, held: &|_| {} };
            release.source().prepare("99.0.0", &whole, &Gate::new(&never, Some(listen)), |_| {}).map(drop)
        };
        let halted = |e: &(dyn std::error::Error + 'static)| matches!(e.downcast_ref::<Halt>(), Some(Halt::Metered));
        assert!(halted(unasked(true, 0).unwrap_err().as_ref()));
        assert!(release.kept().is_empty(), "nothing fetched over a metered network");
        let room = unasked(false, u64::MAX / 2).unwrap_err().to_string();
        assert!(room.contains("GB of free space"), "{room}");
        assert!(release.kept().is_empty());

        let apps = release.at("Applications");
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o500))?;
        let refused = unasked(false, 0).unwrap_err().to_string();
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o700))?;
        assert!(refused.contains("write access"), "{refused}");
        assert!(release.kept().is_empty());

        unasked(false, 0)?;
        assert_eq!(release.kept(), only(&small));
        // Already here: unpacking it uses no network.
        unasked(true, 0)?;
        Ok(())
    }

    #[test]
    fn a_newer_release_takes_over_from_the_one_on_its_way() {
        let mut unasked = Unasked::default();
        let first = unasked.begin("1.0.0", "a").unwrap();
        assert!(unasked.begin("1.0.0", "a").is_none(), "once");
        assert!(!unasked.other("1.0.0", "a") && unasked.other("1.0.1", "b"));
        let second = unasked.begin("1.0.1", "b").unwrap();
        assert!(first.load(Ordering::Acquire) && !second.load(Ordering::Acquire));
        unasked.end(&first);
        assert!(unasked.begin("1.0.1", "b").is_none(), "a stopped one ending changes nothing");
        unasked.end(&second);
        assert!(unasked.begin("1.0.1", "b").is_some(), "a finished one can be asked for again");
    }
}
