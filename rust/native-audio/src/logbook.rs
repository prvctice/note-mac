//! A small log that stays on this Mac, so that a crash or a quiet failure
//! leaves something to go on. Nothing is sent anywhere.
//!
//! [`start`] is the app's alone: without it (tests, the plug-ins, the MCP
//! server) every call here does nothing and [`report!`](crate::report) only
//! prints. Lines are handed to the `note-log` thread, which does the file
//! work; nothing here belongs in an audio callback or render worker. A log
//! that cannot be written is left unwritten.
//!
//! The file is `note.log`, with one older file, `note.1.log`. Beside them,
//! each running NOTE holds a locked `running-<pid>` marker and removes it on a
//! clean quit: a marker nobody holds is a run that ended some other way.
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Each of the two files stays under this.
const FILE_LIMIT: u64 = 256 * 1024;
const ENTRY_LIMIT: usize = 8 * 1024;
/// A line said again within this long is counted, not written.
const REPEAT: Duration = Duration::from_secs(60);
/// Different lines written within [`REPEAT`], at most.
const BURST: u32 = 100;
const THREAD: &str = "note-log";

/// Print a failure to stderr, and keep it in the log.
#[macro_export]
macro_rules! report {
    ($($part:tt)*) => {
        $crate::logbook::report(::std::format_args!($($part)*))
    };
}

pub fn report(args: std::fmt::Arguments) {
    let text = args.to_string();
    eprintln!("{text}");
    write(text);
}

enum Entry {
    Line(String),
    Flush(mpsc::SyncSender<()>),
}
static SENDER: OnceLock<mpsc::Sender<Entry>> = OnceLock::new();
static MARKER: Mutex<Option<(File, PathBuf)>> = Mutex::new(None);

/// Keep a line (the log only).
pub fn write(text: String) {
    if let Some(sender) = SENDER.get() {
        let _ = sender.send(Entry::Line(text));
    }
}

/// Wait, briefly, for the lines so far to reach the file.
fn flush() {
    let (done, wait) = mpsc::sync_channel(1);
    if SENDER.get().is_some_and(|s| s.send(Entry::Flush(done)).is_ok()) {
        let _ = wait.recv_timeout(Duration::from_millis(500));
    }
}

/// Open the log in `dir`, say what is starting (and whether the last run
/// ended cleanly), and keep panics from here on.
pub fn start(dir: &Path, version: &str) {
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let (sender, lines) = mpsc::channel();
    let mut book = Book::new(dir);
    let writer = std::thread::Builder::new().name(THREAD.into()).spawn(move || {
        for entry in lines {
            match entry {
                Entry::Line(text) => book.add(Instant::now(), &text),
                Entry::Flush(done) => {
                    let _ = done.send(());
                }
            }
        }
    });
    if writer.is_err() || SENDER.set(sender).is_err() {
        return;
    }
    write(format!("NOTE {version} started. macOS {}, {}.", system("kern.osproductversion"), system("machdep.cpu.brand_string")));
    let (unclean, marker) = begin_run(dir, std::process::id());
    for started in unclean {
        write(format!("The run that started {started} did not end cleanly."));
    }
    *MARKER.lock().unwrap_or_else(|e| e.into_inner()) = marker;
    catch_panics();
}

/// The app is quitting as it should.
pub fn ended_cleanly() {
    flush();
    if let Some((_held, path)) = MARKER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = fs::remove_file(path);
    }
}

/// Clear the markers of runs that are over, returning when each began, and
/// make this run's. One another NOTE holds is left alone.
fn begin_run(dir: &Path, pid: u32) -> (Vec<String>, Option<(File, PathBuf)>) {
    let mut unclean = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().starts_with("running-") {
            continue;
        }
        let path = entry.path();
        let Ok(held) = File::open(&path) else { continue };
        if matches!(held.try_lock(), Err(TryLockError::WouldBlock)) {
            continue;
        }
        let started = fs::read_to_string(&path).unwrap_or_default();
        // Empty: another NOTE made it a moment ago and has yet to lock it.
        if !started.is_empty() && fs::remove_file(&path).is_ok() {
            unclean.push(started);
        }
    }
    let path = dir.join(format!("running-{pid}"));
    let marker = File::create(&path).ok().and_then(|mut file| {
        file.try_lock().ok()?;
        file.write_all(now().as_bytes()).ok()?;
        Some((file, path))
    });
    (unclean, marker)
}

/// Keep each panic, on any thread, after what already happens to it.
fn catch_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        if name == THREAD {
            return;
        }
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("(no message)");
        let at = info.location().map_or_else(String::new, |l| format!(" at {}:{}", l.file(), l.line()));
        write(format!("panic on thread {name}{at}: {what}\n{}", std::backtrace::Backtrace::force_capture()));
        // The process may be about to abort.
        flush();
    }));
}

struct Book {
    path: PathBuf,
    older: PathBuf,
    /// Lines written lately: the line, when, and how often said since.
    recent: VecDeque<(String, Instant, u32)>,
    burst: (Option<Instant>, u32),
}

impl Book {
    fn new(dir: &Path) -> Self {
        Self { path: dir.join("note.log"), older: dir.join("note.1.log"), recent: VecDeque::new(), burst: (None, 0) }
    }

    fn add(&mut self, now_at: Instant, text: &str) {
        let mut text = private(text, std::env::var("HOME").ok().as_deref());
        if text.len() > ENTRY_LIMIT {
            let mut end = ENTRY_LIMIT;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        let mut again = 0;
        if let Some(at) = self.recent.iter().position(|(line, ..)| *line == text) {
            if now_at.duration_since(self.recent[at].1) < REPEAT {
                self.recent[at].2 += 1;
                return;
            }
            again = self.recent.remove(at).map_or(0, |line| line.2);
        }
        if !self.burst.0.is_some_and(|began| now_at.duration_since(began) < REPEAT) {
            self.burst = (Some(now_at), 0);
        }
        self.burst.1 += 1;
        if self.burst.1 > BURST {
            if self.burst.1 == BURST + 1 {
                self.append("Too many lines at once; some are left out.");
            }
            return;
        }
        self.recent.push_back((text.clone(), now_at, 0));
        if self.recent.len() > 16 {
            self.recent.pop_front();
        }
        if again > 0 {
            text.push_str(&format!(" (said {again} more times before this)"));
        }
        self.append(&text);
    }

    fn append(&self, text: &str) {
        let line = format!("{} {}\n", now(), text.trim_end().replace('\n', "\n    "));
        if fs::metadata(&self.path).is_ok_and(|m| m.len() + line.len() as u64 > FILE_LIMIT) {
            // A file that cannot be moved aside is started again: never past the limit.
            if fs::rename(&self.path, &self.older).is_err() {
                let _ = fs::remove_file(&self.path);
            }
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// The home folder as `~` (and anyone's: a build's own source paths name its
/// builder's), and no names from the folders whose entries are named by the
/// person, or after their recordings.
fn private(text: &str, home: Option<&str>) -> String {
    let mut text = match home {
        Some(home) if home.len() > 1 => text.replace(home, "~"),
        _ => text.to_owned(),
    };
    while let Some(at) = text.find("/Users/") {
        let name = at + "/Users/".len();
        let end = text[name..].find(['/', ' ', ':', '"', '\'', '\n']).map_or(text.len(), |n| name + n);
        text.replace_range(at..end, "~");
    }
    for folder in ["/instruments/", "/characters/", "/drum-kits/", "/chains/", "/skills/"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(folder) {
            let name = from + at + folder.len();
            let end = text[name..].find([':', '"', '\n']).map_or(text.len(), |n| name + n);
            text.replace_range(name..end, "…");
            from = name;
        }
    }
    text
}

/// This Mac's local time, to the second.
fn now() -> String {
    // SAFETY: time accepts null, and localtime_r fills the zeroed tm it is given.
    let t = unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut t);
        t
    };
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
}

/// A `sysctl` string (the macOS version, the chip).
fn system(name: &str) -> String {
    let mut value = [0u8; 128];
    let mut length = value.len();
    let Ok(name) = std::ffi::CString::new(name) else {
        return "unknown".into();
    };
    // SAFETY: the name is a C string and `length` is the buffer's size.
    #[cfg(target_os = "macos")]
    let read = unsafe { libc::sysctlbyname(name.as_ptr(), value.as_mut_ptr().cast(), &mut length, std::ptr::null_mut(), 0) };
    #[cfg(not(target_os = "macos"))]
    let read = {
        let _ = (&name, &mut value, &mut length);
        -1
    };
    if read != 0 {
        return "unknown".into();
    }
    String::from_utf8_lossy(&value[..length]).trim_end_matches('\0').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("note-logbook-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn read(dir: &Path) -> String {
        fs::read_to_string(dir.join("note.log")).unwrap_or_default()
    }

    #[test]
    fn the_log_is_capped_with_one_older_file_and_repeats_are_counted() {
        let dir = scratch("cap");
        let mut book = Book::new(&dir);
        let began = Instant::now();
        for _ in 0..1000 {
            book.add(began, "same failure");
        }
        assert_eq!(read(&dir).lines().count(), 1);
        book.add(began + REPEAT, "same failure");
        assert!(read(&dir).ends_with("same failure (said 999 more times before this)\n"));
        for n in 0..500 {
            book.add(began + REPEAT * (n + 2), &format!("{n} {}", "x".repeat(ENTRY_LIMIT * 2)));
        }
        for name in ["note.log", "note.1.log"] {
            assert!(fs::metadata(dir.join(name)).unwrap().len() <= FILE_LIMIT, "{name}");
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        // A burst of different lines is cut off.
        let before = read(&dir).len();
        for n in 0..BURST * 3 {
            book.add(began + REPEAT * 1000, &format!("line {n}"));
        }
        assert!(read(&dir)[before..].lines().count() <= BURST as usize + 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_run_that_is_over_without_quitting_counts_as_unclean() {
        let dir = scratch("marker");
        let (unclean, first) = begin_run(&dir, 1);
        assert!(unclean.is_empty());
        // A second NOTE while the first runs.
        let (unclean, second) = begin_run(&dir, 2);
        assert!(unclean.is_empty());
        // The second quits cleanly; the first just stops.
        fs::remove_file(second.unwrap().1).unwrap();
        drop(first);
        let (unclean, third) = begin_run(&dir, 3);
        assert_eq!(unclean.len(), 1);
        fs::remove_file(third.unwrap().1).unwrap();
        assert!(begin_run(&dir, 4).0.is_empty(), "said once, and clean quits say nothing");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn home_and_the_persons_names_are_left_out() {
        assert_eq!(private("open /Users/ada/Library/x failed", Some("/Users/ada")), "open ~/Library/x failed");
        assert_eq!(private("at /Users/builder/.cargo/a.rs:3", Some("/Users/ada")), "at ~/.cargo/a.rs:3");
        assert_eq!(private("/d/NOTE/instruments/my song/a.wav: denied", None), "/d/NOTE/instruments/…: denied");
    }

    /// The one test that starts the process's log.
    #[test]
    fn a_panic_is_kept_with_its_thread_place_and_backtrace() {
        let dir = scratch("panic");
        start(&dir, "9.9.9");
        let thread = std::thread::Builder::new().name("note-probe".into()).spawn(|| panic!("probe {}", 7)).unwrap();
        assert!(thread.join().is_err());
        let log = read(&dir);
        assert!(log.contains("NOTE 9.9.9 started. macOS "), "{log}");
        assert!(log.contains("panic on thread note-probe at ") && log.contains("logbook.rs:"), "{log}");
        assert!(log.contains("probe 7") && log.contains("\n    "), "{log}");
        ended_cleanly();
        assert!(!dir.join(format!("running-{}", std::process::id())).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
