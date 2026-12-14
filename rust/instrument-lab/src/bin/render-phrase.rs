//! `render-phrase`: render an instrument definition playing a phrase,
//! offline and silently, to a WAV file plus an analysis report (JSON); with
//! `--reference`, compare a WAV clip against the render.
//!
//! ```text
//! render-phrase --definition <built-in id | definition.json>
//!               (--phrase <phrase.json> | --note <key>[:<velocity>[:<seconds>]])
//!               [--wav <out.wav>] [--report <out.json>]
//!               [--reference <clip.wav>] [--samples <recordings dir>]
//! render-phrase --blocks          # the block catalog and JSON Schema
//! render-phrase capture <recording> --out <dir>
//! render-phrase fit <recording> --out <library dir> [--id <id>] [--name <name>]
//!               [--room auto|baked|dry] [--reverb fdn|impulse] [--rounds <n>]
//!               [--character-only] [--samples <recordings dir>]
//! render-phrase demo --out <dir> [--samples <recordings dir>]
//! render-phrase signature --out <dir> [--samples <recordings dir>]
//! render-phrase signature measure <id> [--samples <recordings dir>]
//! render-phrase bells (--out <dir> | measure) [--samples <recordings dir>]
//! render-phrase piano (--out <dir> | measure | baseline | compare) [--samples <recordings dir>]
//! render-phrase piano stages [--definition <file>] [--macros pad_x=0.5,k3=0.4] [--wavs <dir>]
//! render-phrase piano image [--samples <recordings dir>]
//! render-phrase piano ab --before <file> --after <file> --out <dir>
//! ```
//!
//! `signature` renders a musical phrase on each of NOTE's signature
//! instruments (and the same phrase on its nearest built-in), matched to
//! -16 LUFS, with `index.md`, `index.json` and `measurements.json` (range,
//! velocity, loudness, aliasing and stereo measurements). `signature
//! measure <id>` prints one instrument's measurements as JSON.
//!
//! The report goes to `--report`, else to standard output. A definition
//! file's folder is its instrument folder: file-zone samples and impulse
//! files resolve there.
//!
//! `capture` analyzes a recording (WAV, AIFF, FLAC; with `ffmpeg` on the
//! PATH also m4a, mp3 and anything else it reads, through a temporary WAV
//! that is deleted afterwards) and writes `capture.json`, `summary.txt`,
//! `samples/<key>-<n>.wav` (the clean notes, sliced with their fades) and
//! `room-ir.wav` (the estimated impulse response) into `<dir>`.
//!
//! `demo` renders every shipped character on a phrase that suits it (the
//! built-in piano and Rhodes, or the synthetic singer on an audio track),
//! the voice-and-piano recipe and dry references, normalized to -16 LUFS,
//! as 24-bit WAVs in `<dir>` with `index.md` and `index.json` (words,
//! descriptions and measurements). Nothing is played.
//!
//! `fit` analyzes a recording and fits it (`capture::fit`): it writes the
//! desktop library layout `<dir>/<id>/` with `definition.json` (the sampled
//! instrument), `samples/*.wav`, `attitude.json` and `environment.json`
//! (the characters), `capture.json` (the analysis and the fit report),
//! `room-ir.wav` for an impulse room and `summary.txt`. With
//! `--character-only` (a strum or a mix) it fits the characters alone.
use note_instrument_lab::{
    audio_file, capture, compare_to_reference, list_blocks, render_phrase, wav, Audio, Definition,
    Options, Phrase,
};
use std::path::{Path, PathBuf};

fn usage() -> ! {
    eprintln!(
        "usage: render-phrase --definition <id|file.json> (--phrase <phrase.json> | --note \
         <key>[:<velocity>[:<seconds>]]) [--wav <out.wav>] [--report <out.json>] [--reference \
         <clip.wav>] [--samples <dir>]\n       render-phrase --blocks\n       render-phrase capture \
         <recording> --out <dir>\n       render-phrase fit <recording> --out <dir> [--id <id>] \
         [--name <name>] [--room auto|baked|dry] [--reverb fdn|impulse] [--rounds <n>] \
         [--character-only] [--samples <dir>]\n       render-phrase demo --out <dir> [--samples <dir>]\n       render-phrase signature (--out <dir> | measure <id>) [--samples <dir>]"
    );
    std::process::exit(2)
}
fn main() {
    if let Err(e) = run() {
        eprintln!("render-phrase: {e}");
        std::process::exit(1);
    }
}
fn run() -> Result<(), String> {
    if std::env::args().nth(1).as_deref() == Some("capture") {
        return run_capture(std::env::args().skip(2).collect());
    }
    if std::env::args().nth(1).as_deref() == Some("fit") {
        return run_fit(std::env::args().skip(2).collect());
    }
    if std::env::args().nth(1).as_deref() == Some("demo") {
        return run_demo(std::env::args().skip(2).collect());
    }
    if std::env::args().nth(1).as_deref() == Some("signature") {
        return run_signature(std::env::args().skip(2).collect());
    }
    if std::env::args().nth(1).as_deref() == Some("piano") {
        return run_piano(std::env::args().skip(2).collect());
    }
    if std::env::args().nth(1).as_deref() == Some("bells") {
        return run_bells(std::env::args().skip(2).collect());
    }
    let mut args = std::env::args().skip(1);
    let (mut definition, mut phrase, mut note, mut wav_out, mut report, mut reference, mut samples) =
        (None, None, None, None, None, None, None);
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--definition" => definition = Some(value()),
            "--phrase" => phrase = Some(value()),
            "--note" => note = Some(value()),
            "--wav" => wav_out = Some(PathBuf::from(value())),
            "--report" => report = Some(PathBuf::from(value())),
            "--reference" => reference = Some(PathBuf::from(value())),
            "--samples" => samples = Some(PathBuf::from(value())),
            "--blocks" => {
                println!("{}", serde_json::to_string_pretty(&list_blocks()).unwrap());
                return Ok(());
            }
            _ => usage(),
        }
    }
    let definition_arg = definition.unwrap_or_else(|| usage());
    let phrase = match (phrase, note) {
        (Some(path), None) => {
            Phrase::from_json(&std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?)?
        }
        (None, Some(spec)) => {
            let parts: Vec<f64> = spec
                .split(':')
                .map(|p| {
                    p.parse()
                        .map_err(|_| format!("--note {spec}: expected numbers"))
                })
                .collect::<Result<_, _>>()?;
            Phrase::single(
                parts[0],
                parts.get(1).copied().unwrap_or(0.8),
                parts.get(2).copied().unwrap_or(1.0),
            )
        }
        _ => usage(),
    };
    let mut options = Options::default();
    if let Some(dir) = samples {
        options.samples = dir;
    }
    let definition = if options.samples.as_os_str().is_empty() {
        note_instrument_lab::render::migrated_piano(&definition_arg)
    } else {
        None
    }
    .map_or_else(|| Definition::from_arg(&definition_arg), Ok)?;
    // A definition file's folder is its instrument folder: file-zone
    // samples and impulse files resolve there (a captured instrument's
    // `<library>/<id>/definition.json`).
    if matches!(definition, Definition::Json(_)) {
        options.folder = Path::new(&definition_arg).parent().map(|p| {
            if p.as_os_str().is_empty() {
                Path::new(".")
            } else {
                p
            }
            .to_path_buf()
        });
    }
    let (json, audio) = match reference {
        Some(path) => {
            let clip = wav::read(&path).map_err(|e| e.to_string())?;
            let comparison = compare_to_reference(&definition, &phrase, &clip, &options)?;
            (comparison.to_json(), comparison.render.audio)
        }
        None => {
            let rendered = render_phrase(&definition, &phrase, &options)?;
            (rendered.report.to_json(), rendered.audio)
        }
    };
    if let Some(path) = wav_out {
        wav::write_f32(&path, audio.rate, &audio.left, &audio.right)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let text = serde_json::to_string_pretty(&json).unwrap();
    match report {
        Some(path) => {
            std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?
        }
        None => println!("{text}"),
    }
    Ok(())
}

/// Read a recording (WAV, AIFF, FLAC; other formats through `ffmpeg`).
fn read_recording(path: &Path) -> Result<Audio, String> {
    audio_file::read_recording(path, &std::env::temp_dir())
}

fn run_capture(args: Vec<String>) -> Result<(), String> {
    let mut input = None;
    let mut out = None;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(it.next().unwrap_or_else(|| usage()))),
            _ if input.is_none() && !arg.starts_with("--") => input = Some(PathBuf::from(arg)),
            _ => usage(),
        }
    }
    let (Some(input), Some(out)) = (input, out) else {
        usage()
    };
    let audio = read_recording(&input)?;
    let report = capture::analyze(&audio, &capture::Options::default());
    let samples_dir = out.join("samples");
    std::fs::create_dir_all(&samples_dir).map_err(|e| format!("{}: {e}", samples_dir.display()))?;
    let write = |path: &Path, bytes: Vec<u8>| -> Result<(), String> {
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    let mut json = report.to_json();
    for (index, name) in capture::sample_names(&report) {
        let note = &report.instrument.notes[index];
        let region = note.region.as_ref().expect("named samples have regions");
        let channels = capture::slice_sample(&audio, region, report.source.stereo);
        let refs: Vec<&[f32]> = channels.iter().map(Vec::as_slice).collect();
        let file = format!("samples/{name}.wav");
        write(
            &out.join(&file),
            wav::encode_f32_channels(audio.rate, &refs),
        )?;
        if let Some(sample) = json["instrument"]["notes"][index].get_mut("sample") {
            sample["file"] = serde_json::Value::String(file);
        }
    }
    match &report.environment.impulse_response {
        Some(spec) => {
            let channels = capture::impulse_response(spec, audio.rate);
            let refs: Vec<&[f32]> = channels.iter().map(Vec::as_slice).collect();
            write(
                &out.join("room-ir.wav"),
                wav::encode_f32_channels(audio.rate, &refs),
            )?;
        }
        None => {
            json["environment"]["impulse_response"] = serde_json::Value::Null;
        }
    }
    write(
        &out.join("capture.json"),
        serde_json::to_string_pretty(&json).unwrap().into_bytes(),
    )?;
    write(&out.join("summary.txt"), report.summary().into_bytes())?;
    print!("{}", report.summary());
    Ok(())
}

fn run_fit(args: Vec<String>) -> Result<(), String> {
    use capture::fit::{self, FitOptions, ReverbKind, RoomMode};
    let mut input = None;
    let mut out = None;
    let mut options = FitOptions::default();
    let mut character_only = false;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value())),
            "--id" => options.id = value(),
            "--name" => options.name = value(),
            "--samples" => options.samples = PathBuf::from(value()),
            "--rounds" => options.rounds = value().parse().map_err(|_| "--rounds takes a count")?,
            "--room" => {
                options.room = match value().as_str() {
                    "auto" => RoomMode::Auto,
                    "baked" => RoomMode::Baked,
                    "dry" => RoomMode::Dry,
                    _ => usage(),
                }
            }
            "--reverb" => {
                options.reverb = match value().as_str() {
                    "fdn" => ReverbKind::Algorithmic,
                    "impulse" => ReverbKind::Impulse,
                    _ => usage(),
                }
            }
            "--character-only" => character_only = true,
            _ if input.is_none() && !arg.starts_with("--") => input = Some(PathBuf::from(arg)),
            _ => usage(),
        }
    }
    let (Some(input), Some(out)) = (input, out) else {
        usage()
    };
    if options.id == "captured" {
        if let Some(stem) = input.file_stem().and_then(|s| s.to_str()) {
            options.id = stem.to_string();
        }
    }
    let audio = read_recording(&input)?;
    let report = capture::analyze(&audio, &options.analysis);
    let result = if character_only {
        fit::fit_character(&report, &audio, &options)?
    } else {
        fit::fit(&report, &audio, &options)?
    };
    let folder = fit::library::write_library(&result, &out)?;
    print!("{}\n{}", result.analysis.summary(), result.fit.summary());
    println!("\nWrote {}", folder.display());
    Ok(())
}

fn run_demo(args: Vec<String>) -> Result<(), String> {
    let (mut out, mut options) = (None, Options::default());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value())),
            "--samples" => options.samples = PathBuf::from(value()),
            _ => usage(),
        }
    }
    let out = out.unwrap_or_else(|| usage());
    let entries = note_instrument_lab::demo::render_demos(&out, &options, |e| {
        eprintln!(
            "{:<52} {:>6.1} LUFS -> {:>5.1} LUFS, {:>5.1} dBTP",
            e.file, e.rendered_lufs, e.lufs, e.true_peak_db
        )
    })?;
    eprintln!(
        "{} demos and index.md / index.json in {}",
        entries.len(),
        out.display()
    );
    Ok(())
}

fn run_signature(args: Vec<String>) -> Result<(), String> {
    use note_instrument_lab::signature;
    let mut options = Options::default();
    let (mut out, mut measure) = (None, None);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value())),
            "--samples" => options.samples = PathBuf::from(value()),
            "measure" => measure = Some(value()),
            _ => usage(),
        }
    }
    if let Some(id) = measure {
        let all = signature::signatures();
        let s = all
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| format!("no signature instrument '{id}'"))?;
        let m = signature::measure(s, &options)?;
        println!("{}", serde_json::to_string_pretty(&m).unwrap());
        return Ok(());
    }
    let out = out.unwrap_or_else(|| usage());
    signature::run(&out, &options, |what| eprintln!("{what}"))
}

/// `bells --out <dir>`: the Bells demos and measurements; `bells measure`
/// prints the measurements.
fn run_bells(args: Vec<String>) -> Result<(), String> {
    use note_instrument_lab::bells;
    let mut options = Options::default();
    let (mut out, mut measure) = (None, false);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value())),
            "--samples" => options.samples = PathBuf::from(value()),
            "measure" => measure = true,
            _ => usage(),
        }
    }
    if measure {
        let m = bells::measure(&options)?;
        println!("{}", serde_json::to_string_pretty(&m).unwrap());
        return Ok(());
    }
    let out = out.unwrap_or_else(|| usage());
    bells::run(&out, &options, |what| eprintln!("{what}"))
}

/// `piano --out <dir>`: the Piano demos and measurements; `piano measure`
/// prints the measurements, `piano baseline` the built-ins' alone.
fn run_piano(args: Vec<String>) -> Result<(), String> {
    use note_instrument_lab::piano;
    let mut options = Options::default();
    let (mut out, mut mode) = (None, "");
    let (mut definition, mut before, mut after, mut wavs) = (None, None, None, None);
    let mut site: Option<PathBuf> = None;
    let mut positions: Vec<(f64, f64)> = Vec::new();
    let mut macros: Vec<(String, f64)> = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value())),
            "--samples" => options.samples = PathBuf::from(value()),
            "--definition" => definition = Some(PathBuf::from(value())),
            "--before" => before = Some(PathBuf::from(value())),
            "--after" => after = Some(PathBuf::from(value())),
            "--wavs" => wavs = Some(PathBuf::from(value())),
            "--site" => site = Some(PathBuf::from(value())),
            "--positions" => {
                for pair in value().split(',') {
                    let (x, y) = pair.split_once(':').unwrap_or_else(|| usage());
                    positions.push((
                        x.parse().unwrap_or_else(|_| usage()),
                        y.parse().unwrap_or_else(|_| usage()),
                    ));
                }
            }
            "--macros" => {
                for pair in value().split(',') {
                    let (k, v) = pair.split_once('=').unwrap_or_else(|| usage());
                    macros.push((k.to_owned(), v.parse().unwrap_or_else(|_| usage())));
                }
            }
            "stages" => mode = "stages",
            "image" => mode = "image",
            "ab" => mode = "ab",
            "score" => mode = "score",
            "felt" => mode = "felt",
            "song" => mode = "song",
            "ab2" => mode = "ab2",
            "measure" => mode = "measure",
            "baseline" => mode = "baseline",
            "moody" => mode = "moody",
            "compare" => mode = "compare",
            _ => usage(),
        }
    }
    let read = |p: &Option<PathBuf>| -> Result<String, String> {
        match p {
            Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display())),
            None => Ok(piano::DEFINITION.to_owned()),
        }
    };
    let tables = || note_instrument::piano_tables::prepare("note-grand");
    let named: Vec<(&str, f64)> = macros.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let m = match mode {
        "stages" => Some(note_instrument_lab::piano_app::stage_report(
            &read(&definition)?,
            &named,
            tables()?,
            &options,
            wavs.as_deref(),
        )?),
        "image" => Some(note_instrument_lab::piano_app::image(
            tables()?,
            &options.samples,
            &[
                "C1v7", "C1v11", "C2v7", "C2v11", "C3v7", "C3v11", "C4v7", "C4v11", "C5v7",
                "C5v11", "C6v7", "C6v11", "C7v11", "A0v11", "Eb2v11", "Gb3v11", "A4v11", "Eb5v11",
                "Gb5v11", "Eb4v11", "A3v11",
            ],
        )?),
        "ab" => {
            let out = out.clone().unwrap_or_else(|| usage());
            Some(note_instrument_lab::piano_app::listening_set(
                &read(&before)?,
                &read(&after)?,
                tables()?,
                &options,
                &out,
            )?)
        }
        "score" => {
            let mut music = note_instrument_lab::piano_felt::phrases();
            music.extend(note_instrument_lab::piano_felt::notes());
            music.push(note_instrument_lab::piano_felt::song(5).0);
            music.push(note_instrument_lab::piano_felt::song(1).0);
            Some(note_instrument_lab::piano_felt::score(&music))
        }
        "felt" => Some(note_instrument_lab::piano_felt::report(
            &read(&definition)?,
            &positions,
            site.as_deref().unwrap_or_else(|| usage()),
            &options,
        )?),
        "song" => {
            let mut defs = vec![("before".to_owned(), read(&before)?)];
            if after.is_some() {
                defs.push(("after".to_owned(), read(&after)?));
            }
            let named: Vec<(&str, &str)> =
                defs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            Some(note_instrument_lab::piano_felt::song_report(
                &named,
                site.as_deref().unwrap_or_else(|| usage()),
                &options,
            )?)
        }
        "ab2" => {
            let out = out.clone().unwrap_or_else(|| usage());
            Some(note_instrument_lab::piano_felt::listening_set(
                &read(&before)?,
                &read(&after)?,
                site.as_deref().unwrap_or_else(|| usage()),
                &options,
                &out,
            )?)
        }
        "measure" => Some(piano::measure(&options)?),
        "baseline" => Some(piano::baseline(&options)?),
        "moody" => Some(piano::moody(&options)?),
        "compare" => Some(piano::compare(&options)?),
        _ => None,
    };
    if let Some(m) = m {
        println!("{}", serde_json::to_string_pretty(&m).unwrap());
        return Ok(());
    }
    let out = out.unwrap_or_else(|| usage());
    piano::run(&out, &options, |what| eprintln!("{what}"))
}
