//! Where the server reads and writes, and its limits.
use std::path::PathBuf;
use std::time::Duration;

/// Names another library root, as the app reads it (`<root>/instruments`,
/// `<root>/characters`).
pub const ENV_LIBRARY: &str = "NOTE_LIBRARY_DIR";
/// Names the scratch directory for renders.
pub const ENV_SCRATCH: &str = "NOTE_MCP_SCRATCH_DIR";

/// The limits that keep one call from hanging or flooding the server.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Largest JSON-RPC message (one line).
    pub message_bytes: usize,
    /// Largest recording or reference file read.
    pub input_bytes: u64,
    /// Longest recording or reference (seconds).
    pub input_seconds: f64,
    /// Longest render: the last release plus the tail (seconds).
    pub render_seconds: f64,
    /// Largest definition or character document.
    pub json_bytes: usize,
    /// Largest sample WAV put into an instrument.
    pub sample_bytes: u64,
    /// Largest render returned inline as MCP audio content.
    pub inline_audio_bytes: u64,
    /// The scratch folder's size cap.
    pub scratch_bytes: u64,
    /// How long a scratch render is kept.
    pub scratch_age: Duration,
    /// Time limits per kind of long call.
    pub render_timeout: Duration,
    pub analyze_timeout: Duration,
    pub capture_timeout: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            message_bytes: 16 * 1024 * 1024,
            input_bytes: 512 * 1024 * 1024,
            input_seconds: 600.0,
            render_seconds: 60.0,
            json_bytes: 4 * 1024 * 1024,
            sample_bytes: 512 * 1024 * 1024,
            inline_audio_bytes: 2 * 1024 * 1024,
            scratch_bytes: 1024 * 1024 * 1024,
            scratch_age: Duration::from_secs(24 * 3600),
            render_timeout: Duration::from_secs(90),
            analyze_timeout: Duration::from_secs(90),
            capture_timeout: Duration::from_secs(300),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    /// The library root (`~/Library/Application Support/NOTE`).
    pub root: PathBuf,
    /// Optional external bank for legacy sampled definitions.
    pub samples: PathBuf,
    /// Renders and fitting scratch.
    pub scratch: PathBuf,
    /// A folder that stands in for the Mac's Trash.
    pub trash: Option<PathBuf>,
    pub limits: Limits,
}

pub const USAGE: &str = "\
note-mcp: NOTE's local MCP server (stdio). Edit drums in the open song, analyze
reference audio, and build, measure or capture instruments in the desktop library.

usage: note-mcp [--library <dir>] [--samples <dir>] [--scratch <dir>]
                [--trash <dir>] [--scratch-cap-mib <n>] [--timeout <seconds>]
                [--max-message-bytes <n>]

  --library <dir>   the library root holding instruments/ and characters/
                    (default $NOTE_LIBRARY_DIR, else
                    ~/Library/Application Support/NOTE)
  --samples <dir>   optional external bank for legacy sampled instruments (or $NOTE_PIANO_ASSETS)
  --scratch <dir>   where renders go (default $NOTE_MCP_SCRATCH_DIR, else
                    $TMPDIR/note-mcp); capped and cleaned of old renders
  --trash <dir>     where removed and replaced files go instead of the Mac's
                    Trash (for tests)
  --timeout <s>     one time limit for every long call (renders, analysis,
                    fits); by default 90 s for renders and analysis, 300 s
                    for fits
  --version         print the version
";

/// The app's data folder.
fn data_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join("Library/Application Support/NOTE"),
        None => PathBuf::from("NOTE"),
    }
}
pub fn parse(args: &[String]) -> Result<Config, String> {
    let mut root = std::env::var_os(ENV_LIBRARY)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from);
    let mut samples = None;
    let mut scratch = std::env::var_os(ENV_SCRATCH)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from);
    let mut trash = None;
    let mut limits = Limits::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value\n\n{USAGE}"))
        };
        match arg.as_str() {
            "--library" => root = Some(PathBuf::from(value("--library")?)),
            "--samples" => samples = Some(PathBuf::from(value("--samples")?)),
            "--scratch" => scratch = Some(PathBuf::from(value("--scratch")?)),
            "--trash" => trash = Some(PathBuf::from(value("--trash")?)),
            "--scratch-cap-mib" => {
                let mib: u64 = value("--scratch-cap-mib")?
                    .parse()
                    .map_err(|_| "--scratch-cap-mib takes a whole number")?;
                limits.scratch_bytes = mib.max(1) * 1024 * 1024;
            }
            "--timeout" => {
                let s: f64 = value("--timeout")?
                    .parse()
                    .map_err(|_| "--timeout takes seconds")?;
                if !(s.is_finite() && s > 0.0) {
                    return Err("--timeout takes a positive number of seconds".into());
                }
                let d = Duration::from_secs_f64(s);
                limits.render_timeout = d;
                limits.analyze_timeout = d;
                limits.capture_timeout = d;
            }
            "--max-message-bytes" => {
                limits.message_bytes = value("--max-message-bytes")?
                    .parse()
                    .map_err(|_| "--max-message-bytes takes a whole number")?;
            }
            other => return Err(format!("unknown argument '{other}'\n\n{USAGE}")),
        }
    }
    Ok(Config {
        root: root.unwrap_or_else(data_dir),
        samples: samples.unwrap_or_else(note_instrument_lab::render::default_samples),
        scratch: scratch.unwrap_or_else(|| std::env::temp_dir().join("note-mcp")),
        trash,
        limits,
    })
}
