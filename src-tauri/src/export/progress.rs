//! The one export at a time and what every window reads of it: whether one
//! runs, where the one under way is once its save sheet opens, how the last
//! one ended (until it is dismissed), whether the Export window is open, and
//! the file or folder the last export wrote (Show in Finder). The state lane
//! publishes it inside the songs' state (`wire::SongsState`).
use note_desktop_protocol as wire;
use note_native_audio::bounce;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

/// Every export's shared state: `running` says an export runs, `book` where
/// it is and how the last one ended, `stop` asks it to stop, and `last` is
/// what the last export wrote.
#[derive(Clone, Default)]
pub struct Exports {
    running: Arc<AtomicBool>,
    book: Progress,
    stop: bounce::Stop,
    last: Arc<Mutex<Option<PathBuf>>>,
}

/// Where the export under way is, and how the last one ended, as the state
/// lane publishes them (one lock, so a window never reads an export both
/// running and ended), and whether the Export window is open.
#[derive(Clone, Default)]
pub struct Progress(Arc<Mutex<Book>>);
#[derive(Default)]
struct Book {
    now: Option<wire::ExportProgress>,
    /// When the file was chosen (the time it has taken counts from it).
    chosen: Option<Instant>,
    ended: Option<wire::ExportEnded>,
    /// The last ending's id.
    count: u32,
    window: bool,
}
impl Progress {
    fn with<T>(&self, f: impl FnOnce(&mut Book) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    /// Its phase (the fraction and the renders are kept while it renders,
    /// dropped before). Leaving the save sheet, its file is chosen: the time
    /// counts from here, and the last export's ending gives way to this one.
    pub fn phase(&self, phase: wire::ExportPhase) {
        self.with(|b| {
            let Some(p) = b.now.as_mut() else { return };
            p.phase = phase;
            if phase == wire::ExportPhase::Choosing || phase == wire::ExportPhase::Preparing {
                p.fraction = None;
                p.renders = None;
            }
            if phase != wire::ExportPhase::Choosing && p.started.is_none() {
                p.started = Some(epoch_ms());
                b.chosen = Some(Instant::now());
                b.ended = None;
            }
        });
    }
    /// It renders, `done` of the song (never going back).
    pub fn rendering(&self, done: f64) {
        self.phase(wire::ExportPhase::Rendering);
        self.with(|b| {
            if let Some(p) = b.now.as_mut() {
                p.fraction = Some(done.clamp(0.0, 1.0).max(p.fraction.unwrap_or(0.0)));
            }
        });
    }
    /// A run of renders (stems): `done` of `total` are written. The fraction
    /// is their share; once all are done the folder is being finished.
    pub fn renders(&self, done: usize, total: usize) {
        let total = total.max(1);
        let done = done.min(total);
        self.rendering(done as f64 / total as f64);
        self.with(|b| {
            if let Some(p) = b.now.as_mut() {
                p.renders = Some(wire::ExportRenders { done: done as u32, total: total as u32 });
            }
        });
        if done == total {
            self.phase(wire::ExportPhase::Finishing);
        }
    }
}
fn epoch_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// One export at a time: held while it runs, published while held (and
/// where it is, once its save sheet opens). Dropped, it is over.
pub struct Exporting {
    flag: Arc<AtomicBool>,
    progress: Progress,
    stop: bounce::Stop,
    kind: wire::ExportKind,
    name: String,
}
impl Exporting {
    /// The save sheet opens: from here the page shows where it is.
    pub fn choosing(&self) {
        let (kind, name) = (self.kind, self.name.clone());
        self.progress.with(|b| {
            b.now = Some(wire::ExportProgress { kind, name, phase: wire::ExportPhase::Choosing, fraction: None, renders: None, started: None });
            b.chosen = None;
        });
    }
    /// How it ended, once its file was chosen (before that, a refusal or a
    /// cancelled sheet is the page's to say, and nothing is kept): finished
    /// with what was written, stopped (`EXPORT_STOPPED`), or failed with its
    /// sentence. Kept for every window until it is dismissed.
    pub fn ended(&self, result: &Result<Option<wire::ExportReceipt>, String>) {
        let (kind, name) = (self.kind, self.name.clone());
        self.progress.with(|b| {
            let Some(now) = b.now.take() else { return };
            let Some(chosen) = b.chosen.take().filter(|_| now.started.is_some()) else { return };
            let (outcome, receipt, message) = match result {
                Ok(Some(receipt)) => (wire::ExportOutcome::Finished, Some(receipt.clone()), None),
                Ok(None) => return,
                Err(e) if e == wire::EXPORT_STOPPED => (wire::ExportOutcome::Stopped, None, None),
                Err(e) => (wire::ExportOutcome::Failed, None, Some(e.clone())),
            };
            b.count = b.count.wrapping_add(1);
            let fraction = if outcome == wire::ExportOutcome::Finished { Some(1.0) } else { now.fraction };
            b.ended = Some(wire::ExportEnded { id: b.count, kind, name, outcome, receipt, message, fraction, took: chosen.elapsed().as_secs_f64() });
        });
    }
    pub fn progress(&self) -> Progress {
        self.progress.clone()
    }
    /// What stops it (desktop_export_cancel sets it).
    pub fn stop(&self) -> bounce::Stop {
        self.stop.clone()
    }
}
impl Drop for Exporting {
    fn drop(&mut self) {
        self.progress.with(|b| {
            b.now = None;
            b.chosen = None;
        });
        self.stop.store(false, Ordering::Release);
        self.flag.store(false, Ordering::Release);
    }
}

impl Exports {
    /// What the page reads on the state lane, beside the song `opening`.
    pub fn state(&self, opening: Option<wire::SongOpening>) -> wire::SongsState {
        let (export, ended, export_window) = self.book.with(|b| (b.now.clone(), b.ended.clone(), b.window));
        wire::SongsState { opening, exporting: self.running.load(Ordering::Acquire), export, ended, export_window, files_waiting: 0, instruments_waiting: 0 }
    }
    /// Claim the one export (of `kind`, the song `name`).
    pub fn begin(&self, kind: wire::ExportKind, name: &str) -> Result<Exporting, String> {
        if self.running.swap(true, Ordering::AcqRel) {
            return Err("An export is still running.".into());
        }
        self.stop.store(false, Ordering::Release);
        Ok(Exporting { flag: self.running.clone(), progress: self.book.clone(), stop: self.stop.clone(), kind, name: name.to_owned() })
    }
    /// Ask the export under way to stop (it ends with bounce::STOPPED and
    /// leaves nothing). False when none runs.
    pub fn stop(&self) -> bool {
        if !self.running.load(Ordering::Acquire) {
            return false;
        }
        self.stop.store(true, Ordering::Release);
        true
    }
    /// Dismiss the last export's ending `id` (the Export window's Done):
    /// no window shows it any more. False when it is not the one kept.
    pub fn dismiss(&self, id: u32) -> bool {
        self.book.with(|b| {
            let ours = b.ended.as_ref().is_some_and(|e| e.id == id);
            if ours {
                b.ended = None;
            }
            ours
        })
    }
    /// The Export window opened or closed. Closed once the export is over,
    /// its ending is dismissed with it (its close button is its Done);
    /// closed while it runs, the export goes on and its ending is kept for
    /// the main window to say.
    pub fn window(&self, open: bool) {
        let running = self.running.load(Ordering::Acquire);
        self.book.with(|b| {
            b.window = open;
            if !open && !running && b.now.is_none() {
                b.ended = None;
            }
        });
    }
    /// The file (or stems folder) the last export wrote (for Show in Finder).
    pub fn exported(&self, path: PathBuf) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }
    pub fn last(&self) -> Option<PathBuf> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One export at a time, and the page reads that it runs.
    #[test]
    fn one_export_at_a_time_is_published() {
        let exports = Exports::default();
        assert!(!exports.state(None).exporting);
        let running = exports.begin(wire::ExportKind::Wav, "Song").unwrap();
        assert!(exports.state(None).exporting);
        assert!(exports.begin(wire::ExportKind::Midi, "Song").is_err());
        drop(running);
        assert!(!exports.state(None).exporting);
        assert!(exports.state(None).opening.is_none());
    }

    /// Where the export is reaches the state lane: nothing before its save
    /// sheet, then each phase, the fraction rising to 1 (never back), and
    /// nothing once it ends; Stop is heard by the bounce, and the flag and
    /// the stop are let go when it ends.
    #[test]
    fn the_export_under_way_is_published_and_stops() {
        use wire::ExportPhase as P;
        let exports = Exports::default();
        assert!(!exports.stop(), "nothing to stop");
        let running = exports.begin(wire::ExportKind::Flac, "Night drive").unwrap();
        assert_eq!(exports.state(None).export, None, "nothing before the sheet");
        running.choosing();
        assert_eq!(exports.state(None).export.map(|e| (e.kind, e.name, e.phase, e.fraction)),
            Some((wire::ExportKind::Flac, "Night drive".to_owned(), P::Choosing, None)));
        let progress = running.progress();
        progress.phase(P::Preparing);
        assert_eq!(exports.state(None).export.unwrap().phase, P::Preparing);
        let mut seen = Vec::new();
        for f in [0.0, 0.2, 0.1, 0.5, 1.0] {
            progress.rendering(f);
            seen.push(exports.state(None).export.unwrap().fraction.unwrap());
        }
        assert_eq!(seen, [0.0, 0.2, 0.2, 0.5, 1.0], "never back, ends at 1");
        progress.phase(P::Finishing);
        assert_eq!(exports.state(None).export.unwrap().fraction, Some(1.0));
        let stop = running.stop();
        assert!(exports.stop());
        assert!(stop.load(Ordering::Acquire), "the bounce hears it");
        drop(running);
        let after = exports.state(None);
        assert!(!after.exporting && after.export.is_none(), "over");
        assert!(!stop.load(Ordering::Acquire), "the next export starts unstopped");
        assert!(exports.begin(wire::ExportKind::Wav, "Again").is_ok(), "the flag is free");
    }

    /// Stems report renders, not a fraction of one song: "render N of M"
    /// reaches the state lane with its share as the fraction, and the last
    /// render done is the folder being finished.
    #[test]
    fn stems_publish_render_n_of_m() {
        use wire::ExportPhase as P;
        let exports = Exports::default();
        let running = exports.begin(wire::ExportKind::Stems, "Night drive").unwrap();
        running.choosing();
        let progress = running.progress();
        progress.phase(P::Preparing);
        assert_eq!(exports.state(None).export.unwrap().renders, None);
        progress.renders(0, 5);
        let now = exports.state(None).export.unwrap();
        assert_eq!((now.phase, now.fraction, now.renders), (P::Rendering, Some(0.0), Some(wire::ExportRenders { done: 0, total: 5 })));
        progress.renders(2, 5);
        let now = exports.state(None).export.unwrap();
        assert_eq!((now.fraction, now.renders), (Some(0.4), Some(wire::ExportRenders { done: 2, total: 5 })));
        progress.renders(5, 5);
        let now = exports.state(None).export.unwrap();
        assert_eq!((now.phase, now.fraction, now.renders.map(|r| r.done)), (P::Finishing, Some(1.0), Some(5)));
    }

    fn receipt() -> wire::ExportReceipt {
        wire::ExportReceipt { kind: wire::ExportKind::Wav, path: "/Users/you/Desktop/Song.wav".into(), folder: "Desktop".into(), seconds: 8.0, missing_takes: None }
    }

    /// Once its file is chosen the time counts, and how it ends is kept for
    /// every window: finished with its receipt, stopped, or failed with its
    /// sentence (the bar's fraction where it was). A refusal or a cancelled
    /// sheet keeps nothing. The next export's chosen file replaces it; its
    /// save sheet alone does not.
    #[test]
    fn how_an_export_ended_is_kept_for_every_window() {
        use wire::{ExportOutcome as O, ExportPhase as P};
        let exports = Exports::default();
        // Refused before its sheet, and a cancelled sheet: nothing.
        let busy = exports.begin(wire::ExportKind::Wav, "Song").unwrap();
        busy.ended(&Err("Stop recording before exporting.".into()));
        drop(busy);
        let busy = exports.begin(wire::ExportKind::Wav, "Song").unwrap();
        busy.choosing();
        assert_eq!(exports.state(None).export.unwrap().started, None, "no time while the sheet is open");
        busy.ended(&Ok(None));
        drop(busy);
        assert_eq!(exports.state(None).ended, None);
        // Finished.
        let busy = exports.begin(wire::ExportKind::Wav, "Song").unwrap();
        busy.choosing();
        busy.progress().phase(P::Preparing);
        let started = exports.state(None).export.unwrap().started.expect("the time counts from the file chosen");
        assert!(started > 1.6e12, "ms since the epoch: {started}");
        busy.progress().rendering(0.5);
        busy.ended(&Ok(Some(receipt())));
        let mid = exports.state(None);
        assert!(mid.export.is_none(), "never both running and ended");
        drop(busy);
        let ended = exports.state(None).ended.expect("kept");
        assert_eq!((ended.id, ended.outcome, ended.receipt, ended.message, ended.fraction), (1, O::Finished, Some(receipt()), None, Some(1.0)));
        assert!(ended.took >= 0.0);
        // The next export's save sheet leaves it; its chosen file replaces it.
        let busy = exports.begin(wire::ExportKind::Flac, "Night drive").unwrap();
        busy.choosing();
        assert_eq!(exports.state(None).ended.map(|e| e.id), Some(1), "kept while the sheet is open");
        busy.progress().phase(P::Preparing);
        assert_eq!(exports.state(None).ended, None, "the new export speaks now");
        busy.progress().rendering(0.42);
        busy.ended(&Err(wire::EXPORT_STOPPED.into()));
        drop(busy);
        let stopped = exports.state(None).ended.unwrap();
        assert_eq!((stopped.id, stopped.outcome, stopped.name.as_str(), stopped.fraction), (2, O::Stopped, "Night drive", Some(0.42)));
        // Failed: its sentence.
        let busy = exports.begin(wire::ExportKind::Mp3, "Song").unwrap();
        busy.choosing();
        busy.progress().phase(P::Preparing);
        busy.ended(&Err("The disk is full.".into()));
        drop(busy);
        let failed = exports.state(None).ended.unwrap();
        assert_eq!((failed.id, failed.outcome, failed.message.as_deref(), failed.fraction), (3, O::Failed, Some("The disk is full."), None));
    }

    /// The Export window's Done dismisses the ending it showed (not a newer
    /// one); its close button does the same once the export is over, but
    /// closed while it runs the ending is kept for the main window to say.
    #[test]
    fn the_export_window_dismisses_the_ending_and_is_published() {
        use wire::ExportPhase as P;
        let exports = Exports::default();
        let run = |result: Result<Option<wire::ExportReceipt>, String>| {
            let busy = exports.begin(wire::ExportKind::Wav, "Song").unwrap();
            busy.choosing();
            busy.progress().phase(P::Preparing);
            busy.ended(&result);
        };
        run(Ok(Some(receipt())));
        assert!(!exports.dismiss(7), "not the one kept");
        assert!(exports.dismiss(1));
        assert_eq!(exports.state(None).ended, None);
        assert!(!exports.dismiss(1), "once");
        // The window opens and closes on the state lane; closed after the end, the ending goes with it.
        exports.window(true);
        assert!(exports.state(None).export_window);
        run(Err(wire::EXPORT_STOPPED.into()));
        exports.window(false);
        assert!(!exports.state(None).export_window);
        assert_eq!(exports.state(None).ended, None, "its close is its Done");
        // Closed while it runs: the export goes on and its ending is kept.
        exports.window(true);
        let busy = exports.begin(wire::ExportKind::Wav, "Song").unwrap();
        busy.choosing();
        busy.progress().phase(P::Preparing);
        exports.window(false);
        busy.ended(&Ok(Some(receipt())));
        drop(busy);
        assert_eq!(exports.state(None).ended.map(|e| e.outcome), Some(wire::ExportOutcome::Finished), "the main window says it");
    }
}
