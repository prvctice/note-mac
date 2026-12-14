//! Finite native audio audition. The reusable owner also serves the window host.
use note_native_audio::{
    control::InputScore,
    device::{output_path, wav, DeviceSession},
};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, BufWriter},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
type Result<T> = std::result::Result<T, String>;
const USAGE: &str = "Usage: note-native-audio --score <score.json> --capture <music.wav> --report <report.json> [--stop-after <seconds>] [--max-seconds <seconds>] [--audible]\n\nRuns a finite shared NOTE score through a real output device. Device output is SILENT by default; pre-monitor stereo music is captured independently. --audible explicitly enables playback through the shared monitor gain. Press Enter to stop and drain. Outputs must not exist. This is a finite instrument/room/master audition, not the finished app.";
struct Args {
    score: PathBuf,
    capture: PathBuf,
    report: PathBuf,
    audible: bool,
    stop_after: Option<f64>,
    max_seconds: f64,
}
fn number(value: Option<String>, flag: &str) -> Result<f64> {
    let n = value
        .ok_or_else(|| format!("Missing value for {flag}."))?
        .parse::<f64>()
        .map_err(|_| format!("Invalid {flag}."))?;
    if !n.is_finite() || n <= 0.0 {
        return Err(format!("{flag} needs positive finite seconds."));
    }
    Ok(n)
}
fn parse() -> Result<Option<Args>> {
    let mut score = None;
    let mut capture = None;
    let mut report = None;
    let mut audible = false;
    let mut stop_after = None;
    let mut max_seconds = 120.0;
    let mut args = env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--score" => score = Some(PathBuf::from(args.next().ok_or("Missing --score path.")?)),
            "--capture" => {
                capture = Some(PathBuf::from(args.next().ok_or("Missing --capture path.")?))
            }
            "--report" => {
                report = Some(PathBuf::from(args.next().ok_or("Missing --report path.")?))
            }
            "--audible" => audible = true,
            "--stop-after" => stop_after = Some(number(args.next(), &flag)?),
            "--max-seconds" => max_seconds = number(args.next(), &flag)?,
            _ => return Err(format!("Unknown option {flag}.\n{USAGE}")),
        }
    }
    if !(2.0..=300.0).contains(&max_seconds) || stop_after.is_some_and(|s| s + 1.0 >= max_seconds) {
        return Err(
            "--max-seconds must be 2..300 and leave at least one second after --stop-after.".into(),
        );
    }
    Ok(Some(Args {
        score: score.ok_or(USAGE)?,
        capture: capture.ok_or(USAGE)?,
        report: report.ok_or(USAGE)?,
        audible,
        stop_after,
        max_seconds,
    }))
}
fn audition(
    args: &Args,
    score: note_core::demo::Score,
) -> Result<(Vec<[f32; 2]>, serde_json::Value, u32)> {
    let mut session = DeviceSession::open(args.audible, args.max_seconds, Some(score))?;
    let user_stop = Arc::new(AtomicBool::new(false));
    let stop_reader = user_stop.clone();
    thread::spawn(move || {
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            stop_reader.store(true, Ordering::Release);
        }
    });
    let mut error = None;
    let mut draining = None;
    loop {
        let wall = session.elapsed();
        if let Err(e) = session.pump() {
            error = Some(e);
            break;
        }
        if draining.is_none()
            && (user_stop.load(Ordering::Acquire) || args.stop_after.is_some_and(|at| wall >= at))
        {
            if let Err(e) = session.host.stop("user-stop") {
                error = Some(e);
                break;
            }
            draining = Some(wall);
        }
        if session.host.drained() {
            break;
        }
        if wall >= args.max_seconds
            || draining.is_some_and(|at| wall > at + note_native_audio::render::DRAIN_SECONDS)
        {
            error = Some(
                "Device clock or resource drain did not complete before the wall-clock deadline."
                    .into(),
            );
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let capture = session.finish(error)?;
    Ok((capture.samples, capture.report, capture.rate))
}
fn run() -> Result<bool> {
    let Some(args) = parse()? else {
        return Ok(true);
    };
    let capture = output_path(&args.capture)?;
    let report_path = output_path(&args.report)?;
    if capture == report_path {
        return Err("Capture and report paths must be different.".into());
    }
    if fs::metadata(&args.score).map_err(|e| e.to_string())?.len() > 16 * 1024 * 1024 {
        return Err("Score JSON exceeds 16 MiB.".into());
    }
    let score: InputScore =
        serde_json::from_slice(&fs::read(&args.score).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let score = score.into_score(args.max_seconds)?;
    let (samples, report, rate) = audition(&args, score)?;
    let mut capture_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(capture)
        .map_err(|e| e.to_string())?;
    wav(&mut BufWriter::new(&mut capture_file), &samples, rate)?;
    let report_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(report_path)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(report_file, &report).map_err(|e| e.to_string())?;
    let success = report["success"] == true;
    println!(
        "{}: {} captured frames; device output {}.",
        if success { "Complete" } else { "Failed" },
        samples.len(),
        if args.audible {
            "audible by explicit opt-in"
        } else {
            "silent"
        }
    );
    if !success {
        eprintln!("{}", report["error"]);
    }
    Ok(success)
}
fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
