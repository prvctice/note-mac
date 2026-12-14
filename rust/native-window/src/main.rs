//! Isolated real native window, not a webview or replacement website.
mod app;
mod export;
mod keyboard_input;
mod keyboard_surface;
#[allow(dead_code)]
mod link;
#[allow(dead_code)]
mod midi_out;
// The session names these by `crate::` path; the window uses only part of them.
#[allow(dead_code)]
mod loop_load;
#[allow(dead_code)]
mod midi;
mod persistence;
mod platform;
mod session;
#[allow(dead_code)]
mod songs;
mod store_host;
#[allow(dead_code)]
mod waits;

use app::{App, Evidence, Qa};
use note_native_audio::{
    control::InputScore,
    device::{output_path, wav},
};
use serde_json::{json, Value};
use std::{
    env,
    fs::{self, OpenOptions},
    io::BufWriter,
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    sync::{Arc, Mutex},
};

const USAGE: &str = "Usage: note-native-window [--interactive] [--score <score.json>] [--audible] [--silent] [--data-dir <directory> | --no-save]\n       note-native-window --score <score.json> --capture <music.wav> --report <report.json> [--max-seconds <5..300>] [--qa complete|stop|close-held|focus-loss|device-error|keyboard]\n\nNo arguments opens the native NOTE preview with local loop autosave. Sound starts off. --silent locks device output off. --no-save keeps loops in memory only; --data-dir chooses an explicit loop store. Capture/report options retain bounded audition mode unless --interactive is explicit. Interactive QA supports interactive, mixer, mixer-restore, tracks, target-switch, target-restore, quantize, quantize-restore, notes, notes-restore, commands, regions, regions-restore, restore, instruments, instrument-restore, waves, wave-restore, ice, ice-restore, rhodes, rhodes-restore, organ, organ-restore, piano, piano-restore, felt and felt-restore; QA disables storage unless --data-dir is explicit. Restore QA requires that directory. --screenshot <image.rgba> requests one GPU frame. Existing diagnostic outputs are never overwritten.";
struct Args {
    score: Option<PathBuf>,
    capture: Option<PathBuf>,
    report: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    marquee_screenshot: Option<PathBuf>,
    max_seconds: f64,
    bounded: bool,
    qa: Option<Qa>,
    audible: bool,
    interactive: bool,
    silent: bool,
    data_dir: Option<PathBuf>,
}
fn parse() -> Result<Option<Args>, String> {
    parse_args(env::args().skip(1))
}
fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut score = None;
    let mut capture = None;
    let mut report = None;
    let mut screenshot = None;
    let mut max_seconds = 45.0;
    let mut bounded = false;
    let mut qa = None;
    let mut audible = false;
    let mut explicit = false;
    let mut silent = false;
    let mut data_dir = None;
    let mut no_save = false;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--score" => score = Some(PathBuf::from(args.next().ok_or("Missing score path.")?)),
            "--capture" => {
                capture = Some(PathBuf::from(args.next().ok_or("Missing capture path.")?))
            }
            "--report" => report = Some(PathBuf::from(args.next().ok_or("Missing report path.")?)),
            "--screenshot" => {
                screenshot = Some(PathBuf::from(
                    args.next().ok_or("Missing screenshot path.")?,
                ))
            }
            "--max-seconds" => {
                max_seconds = args
                    .next()
                    .ok_or("Missing duration.")?
                    .parse::<f64>()
                    .map_err(|e| e.to_string())?;
                bounded = true;
            }
            "--qa" => qa = Some(Qa::parse(&args.next().ok_or("Missing QA mode.")?)?),
            "--audible" => audible = true,
            "--interactive" => explicit = true,
            "--silent" => silent = true,
            "--no-save" => no_save = true,
            "--data-dir" => {
                data_dir = Some(PathBuf::from(args.next().ok_or("Missing data directory.")?))
            }
            _ => return Err(format!("Unknown argument {flag}.\n{USAGE}")),
        }
    }
    if !max_seconds.is_finite() || !(5.0..=300.0).contains(&max_seconds) {
        return Err("--max-seconds must be 5..300.".into());
    }
    if audible && silent {
        return Err("--audible and --silent cannot be combined.".into());
    }
    let interactive = explicit || (capture.is_none() && report.is_none() && qa.is_none());
    if no_save && data_dir.is_some() {
        return Err("--data-dir and --no-save cannot be combined.".into());
    }
    if data_dir.is_some() && !interactive {
        return Err("Loop storage requires --interactive.".into());
    }
    if capture.is_some() && report.is_none() {
        return Err("A capture requires a report path.".into());
    }
    if screenshot.is_some() && report.is_none() {
        return Err("A raw screenshot requires a report with its dimensions.".into());
    }
    if !interactive && (score.is_none() || capture.is_none() || report.is_none()) {
        return Err(USAGE.into());
    }
    if qa == Some(Qa::Interactive) && !interactive {
        return Err("Interactive QA requires --interactive.".into());
    }
    if interactive
        && qa.is_some_and(|q| {
            !matches!(
                q,
                Qa::Interactive
                    | Qa::SoundPort
                    | Qa::Mixer
                    | Qa::MixerRestore
                    | Qa::Tracks
                    | Qa::TargetSwitch
                    | Qa::TargetRestore
                    | Qa::Quantize
                    | Qa::QuantizeRestore
                    | Qa::Notes
                    | Qa::Commands
                    | Qa::Regions
                    | Qa::RegionsRestore
                    | Qa::NotesRestore
                    | Qa::Restore
                    | Qa::Instruments
                    | Qa::InstrumentRestore
                    | Qa::Waves
                    | Qa::WaveRestore
                    | Qa::Ice
                    | Qa::IceRestore
                    | Qa::Rhodes
                    | Qa::Organ
                    | Qa::RhodesRestore
                    | Qa::OrganRestore
                    | Qa::Piano
                    | Qa::PianoRestore
                    | Qa::Felt
                    | Qa::FeltRestore
            )
        })
    {
        return Err("Use --qa interactive, mixer, mixer-restore, tracks, target-switch, target-restore, quantize, quantize-restore, notes, notes-restore, commands, regions, regions-restore, restore, instruments, instrument-restore, waves, wave-restore, ice, ice-restore, rhodes, rhodes-restore, organ, organ-restore, piano, piano-restore, felt or felt-restore for continuous-session QA.".into());
    }
    if matches!(
        qa,
        Some(
            Qa::Mixer
                | Qa::SoundPort
                | Qa::Tracks
                | Qa::TargetSwitch
                | Qa::Quantize
                | Qa::Notes
                | Qa::Commands
                | Qa::Regions
                | Qa::RegionsRestore
                | Qa::Instruments
                | Qa::Waves
                | Qa::Ice
                | Qa::Rhodes
                | Qa::Organ
                | Qa::Piano
                | Qa::Felt
        )
    ) && !interactive
    {
        return Err("Tracks QA requires --interactive.".into());
    }
    if matches!(
        qa,
        Some(
            Qa::MixerRestore
                | Qa::Restore
                | Qa::RegionsRestore
                | Qa::TargetRestore
                | Qa::QuantizeRestore
                | Qa::NotesRestore
                | Qa::InstrumentRestore
                | Qa::WaveRestore
                | Qa::IceRestore
                | Qa::RhodesRestore
                | Qa::OrganRestore
                | Qa::PianoRestore
                | Qa::FeltRestore
        )
    ) && (!interactive || data_dir.is_none())
    {
        return Err("Restore QA requires --interactive and --data-dir.".into());
    }
    let capture = capture.map(|p| output_path(&p)).transpose()?;
    let report = report.map(|p| output_path(&p)).transpose()?;
    let screenshot = screenshot.map(|p| output_path(&p)).transpose()?;
    let marquee_screenshot = if qa == Some(Qa::Notes) {
        screenshot
            .as_ref()
            .map(|path| {
                output_path(&path.with_file_name(format!(
                    "{}-marquee.rgba",
                    path.file_stem().ok_or("Screenshot filename has no stem.")?.to_string_lossy()
                )))
            })
            .transpose()?
    } else {
        None
    };
    let outputs = [
        capture.as_ref(),
        report.as_ref(),
        screenshot.as_ref(),
        marquee_screenshot.as_ref(),
    ];
    for i in 0..outputs.len() {
        for j in i + 1..outputs.len() {
            if outputs[i].is_some() && outputs[i] == outputs[j] {
                return Err("Output paths must be different.".into());
            }
        }
    }
    if let Some(input) = &score {
        if let Ok(input) = input.canonicalize() {
            if outputs.into_iter().flatten().any(|p| *p == input) {
                return Err("Score input and outputs must be different.".into());
            }
        }
    }
    let data_dir = if interactive && !no_save {
        data_dir.or_else(|| {
            // Diagnostics do not access the user's real loop store implicitly.
            (qa.is_none() && capture.is_none() && report.is_none())
                .then(persistence::default_directory)
                .flatten()
        })
    } else {
        None
    };
    let data_dir = data_dir
        .map(|dir| {
            let absolute = std::path::absolute(&dir).map_err(|e| e.to_string())?;
            Ok::<_, String>(absolute.canonicalize().unwrap_or(absolute))
        })
        .transpose()?;
    if let Some(dir) = &data_dir {
        for name in [
            persistence::FILE_NAME,
            "current-loop.lock",
            persistence::SETTINGS_FILE_NAME,
            "settings.lock",
        ] {
            let target = dir.join(name);
            if outputs.into_iter().flatten().any(|path| *path == target)
                || score
                    .as_ref()
                    .and_then(|p| p.canonicalize().ok())
                    .is_some_and(|input| input == target)
            {
                return Err("Loop storage, score and diagnostic paths must be different.".into());
            }
        }
    }
    Ok(Some(Args {
        score,
        capture,
        report,
        screenshot,
        marquee_screenshot,
        max_seconds,
        bounded,
        qa,
        audible,
        interactive,
        silent,
        data_dir,
    }))
}
fn screenshot_unavailable(report: &mut Value) {
    report["success"] = json!(false);
    if report["error"].is_null() {
        report["error"] = json!("Requested native GPU screenshot was not received.");
    }
    if report["window"]["error"].is_null() {
        report["window"]["error"] = json!("Requested native GPU screenshot was not received.");
    }
}
fn qa_check(qa: Qa, report: &Value, evidence: &Evidence) -> Result<(), String> {
    if !report["window"]["error"].is_null() {
        return Err("Native UI exited with an error.".into());
    }
    let cleanup = &report["cleanup"];
    for key in [
        "queued",
        "callbacks",
        "timers",
        "heldVoices",
        "logicalVoices",
        "lights",
        "leases",
        "renderVoices",
        "organKeys",
        "mixerTailFrames",
    ] {
        if cleanup[key] != 0 {
            return Err(format!("QA retained {key}."));
        }
    }
    if cleanup["rendererAlive"] != false || report["window"]["controlThreadJoined"] != true {
        return Err("QA did not confirm renderer/thread disposal.".into());
    }
    if report["device"]["audibleOptIn"] == false && report["device"]["nonzeroOutputSamples"] != 0 {
        return Err("QA emitted device audio.".into());
    }
    if evidence.frames < 3 {
        return Err("QA did not render a real window.".into());
    }
    if qa == Qa::DeviceError {
        if report["success"] != false || report["clock"]["callbackFault"] != 1 || !evidence.saw_held
        {
            return Err("QA device failure was not exercised while a voice was active.".into());
        }
    } else {
        if report["success"] != true
            || report["clock"]["lateStarts"] != 0
            || cleanup["forcedLeaseTeardown"] != 0
        {
            return Err("QA device run failed or forced cleanup.".into());
        }
        if evidence.max_energy <= 0.0 || evidence.max_peak <= 0.0 {
            return Err("QA did not observe shared expression and real captured PCM.".into());
        }
        match qa {
            Qa::Mixer | Qa::MixerRestore => {
                let mix = &report["graph"]["mixer"];
                if mix["track0"]["level"] != -12.0
                    || mix["master"]["low"] != 6.0
                    || mix["track1"]["pan"]
                        .as_f64()
                        .is_none_or(|v| (v - 0.35).abs() > 1e-9)
                    || evidence.layout["mixerOpen"] != true
                    || report["completion"]["reason"] != "window-close"
                {
                    return Err(
                        "Mixer widgets or saved mixer restore did not reach their expected values."
                            .into(),
                    );
                }
            }
            Qa::Instruments
            | Qa::InstrumentRestore
            | Qa::Waves
            | Qa::WaveRestore
            | Qa::Ice
            | Qa::IceRestore
            | Qa::Rhodes
            | Qa::Organ
            | Qa::RhodesRestore
            | Qa::OrganRestore
            | Qa::Piano
            | Qa::PianoRestore
            | Qa::Felt
            | Qa::FeltRestore => {
                let restored = matches!(
                    qa,
                    Qa::InstrumentRestore
                        | Qa::WaveRestore
                        | Qa::IceRestore
                        | Qa::RhodesRestore
                        | Qa::OrganRestore
                        | Qa::PianoRestore
                        | Qa::FeltRestore
                );
                let waves = matches!(qa, Qa::Waves | Qa::WaveRestore);
                let ice = matches!(qa, Qa::Ice | Qa::IceRestore);
                let rhodes = matches!(qa, Qa::Rhodes | Qa::RhodesRestore);
                let organ = matches!(qa, Qa::Organ | Qa::OrganRestore);
                let piano = matches!(qa, Qa::Piano | Qa::PianoRestore);
                let felt = matches!(qa, Qa::Felt | Qa::FeltRestore);
                let held_close = waves || ice || rhodes || organ || piano || felt;
                let lead_sound = if piano {
                    "piano"
                } else if felt {
                    "lofi"
                } else if organ {
                    "organ"
                } else if rhodes {
                    "rhodes"
                } else if ice {
                    "ice"
                } else if waves {
                    "waves"
                } else {
                    "wurlitzer"
                };
                let expected_notes = if restored {
                    if held_close {
                        2
                    } else {
                        1
                    }
                } else {
                    4
                };
                let expected_offs = expected_notes - u32::from(held_close);
                if evidence.note_ons != expected_notes
                    || evidence.note_offs != expected_offs
                    || evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(2)
                    || report["looper"]["state"]["tracks"][0]["notes"] != 1
                    || report["looper"]["state"]["tracks"][1]["notes"] != 1
                    || report["looper"]["disposed"] != true
                    || report["completion"]["reason"] != "window-close"
                {
                    return Err(
                        "Native instrument record/play/held-note/close path incomplete.".into(),
                    );
                }
                if restored
                    && (report["persistence"]["restored"] != true
                        || report["persistence"]["written"] != 0
                        || report["persistence"]["threadJoined"] != true
                        || report["persistence"]["savedLatest"] != true)
                {
                    return Err("Native instrument restore did not preserve the saved loop.".into());
                }
                if !restored
                    && !evidence
                        .instrument_states
                        .iter()
                        .any(|s| s["selected"] == lead_sound)
                {
                    return Err(
                        "The first track sound was not selected through the native interface."
                            .into(),
                    );
                }
                if !evidence
                    .instrument_states
                    .iter()
                    .any(|s| s["selected"] == "vibraphone")
                {
                    return Err("Vibraphone was not selected through the native interface.".into());
                }
                if held_close
                    && (!evidence
                        .instrument_states
                        .iter()
                        .any(|s| s["selected"] == lead_sound)
                        || report["instruments"]["selected"] != lead_sound)
                {
                    return Err("Native instrument armed-track follow was not exercised.".into());
                }
                let lead_default_release =
                    note_native_audio::control::Host::instrument_record(if piano {
                        note_native_audio::control::Instrument::Piano
                    } else if felt {
                        note_native_audio::control::Instrument::Felt
                    } else if rhodes {
                        note_native_audio::control::Instrument::Rhodes
                    } else {
                        note_native_audio::control::Instrument::Ice
                    })
                    .sound_defaults
                    .map_or_else(
                        || note_native_audio::control::SoundSettings::default().release,
                        |defaults| defaults.release_ms / 1000.0,
                    );
                if (ice || rhodes || piano || felt)
                    && !restored
                    && !report["commands"].as_array().is_some_and(|commands| {
                        commands.iter().any(|row| {
                            row["intent"]["instrument"] == lead_sound
                                && row["intent"]["release"].as_f64().is_some_and(|release| {
                                    (release - lead_default_release).abs() > 0.01
                                })
                        })
                    })
                {
                    return Err("Native release control did not reach its renderer.".into());
                }
                if waves
                    && !restored
                    && !report["commands"].as_array().is_some_and(|commands| {
                        commands.iter().any(|row| {
                            row["intent"]["instrument"] == "waves"
                                && row["intent"]["attack"]
                                    .as_f64()
                                    .is_some_and(|attack| attack > 0.12)
                        })
                    })
                {
                    return Err("Native Waves attack control did not reach its renderer.".into());
                }
            }
            Qa::Restore => {
                if evidence.note_ons != 1
                    || evidence.note_offs != 1
                    || evidence.loop_commands != 2
                    || evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(3)
                    || report["looper"]["state"]["tracks"][0]["notes"] != 2
                    || report["looper"]["state"]["tracks"][1]["notes"] != 1
                    || report["looper"]["disposed"] != true
                    || report["persistence"]["restored"] != true
                    || report["persistence"]["written"] != 0
                    || report["persistence"]["savedLatest"] != true
                    || report["persistence"]["threadJoined"] != true
                    || report["completion"]["reason"] != "window-close"
                {
                    return Err(
                        "Native loop restore/play/live-note/pause/close path incomplete.".into(),
                    );
                }
            }
            Qa::TargetSwitch | Qa::TargetRestore => {
                let restored = qa == Qa::TargetRestore;
                let undo = evidence.loop_states.windows(3).any(|states| {
                    states[0]["notes"] == 2 && states[1]["notes"] == 1 && states[2]["notes"] == 2
                });
                if evidence.note_ons != if restored { 0 } else { 2 }
                    || evidence.note_offs != if restored { 0 } else { 2 }
                    || evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(2)
                    || report["looper"]["state"]["tracks"][0]["notes"] != 1
                    || report["looper"]["state"]["tracks"][1]["notes"] != 1
                    || report["looper"]["disposed"] != true
                    || (!restored && !undo)
                    || (restored
                        && (report["persistence"]["restored"] != true
                            || report["persistence"]["written"] != 0))
                {
                    return Err(
                        "First-record track switch/undo/redo/save/restore path incomplete.".into(),
                    );
                }
            }
            Qa::RegionsRestore => {
                if evidence.note_ons != 2
                    || evidence.note_offs != 1
                    || evidence.loop_commands != 2
                    || evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(3)
                    || report["persistence"]["restored"] != true
                    || report["persistence"]["written"] != 0
                    || report["persistence"]["savedLatest"] != true
                {
                    return Err(
                        "Native region restore/playback/audition/close-held path incomplete."
                            .into(),
                    );
                }
            }
            Qa::Regions => {
                let actions = report["events"].as_array().map(|events| {
                    events
                        .iter()
                        .filter(|e| e["kind"] == "loop-note-command" && e["accepted"] == true)
                        .count()
                });
                if evidence.note_ons != 2
                    || evidence.note_offs != 2
                    || actions != Some(3)
                    || evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(3)
                    || report["looper"]["state"]["tracks"][0]["notes"] != 2
                    || report["looper"]["state"]["tracks"][1]["notes"] != 1
                {
                    return Err("Native region move/repeat/cancel/history path incomplete.".into());
                }
            }
            Qa::Commands => {
                let actions = report["events"].as_array().map(|events| {
                    events
                        .iter()
                        .filter(|e| e["kind"] == "loop-note-command" && e["accepted"] == true)
                        .count()
                });
                if evidence.note_ons != 2
                    || evidence.note_offs != 2
                    || actions != Some(4)
                    || evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(2)
                    || report["looper"]["state"]["tracks"][0]["notes"] != 1
                    || report["looper"]["state"]["tracks"][1]["notes"] != 1
                {
                    return Err("Native clipboard/nudge/duplicate/history path incomplete.".into());
                }
            }
            Qa::Notes | Qa::NotesRestore => {
                let edits = report["events"].as_array().map(|events| {
                    events
                        .iter()
                        .filter(|e| e["kind"] == "loop-edit" && e["accepted"] == true)
                        .count()
                });
                if edits != Some(if qa == Qa::Notes { 3 } else { 0 })
                    || evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(2)
                    || report["looper"]["disposed"] != true
                {
                    return Err(
                        "Native note gesture/undo/redo/save/restore path incomplete.".into(),
                    );
                }
            }
            Qa::Quantize | Qa::QuantizeRestore => {
                if evidence.close_requests != 1
                    || report["looper"]["notes"].as_array().map(Vec::len) != Some(2)
                    || report["looper"]["quantize"] != json!([0.0, 0.25])
                    || report["looper"]["disposed"] != true
                {
                    return Err("Native quantize UI/save/restore path incomplete.".into());
                }
            }
            Qa::Tracks => {
                let notes = report["looper"]["notes"]
                    .as_array()
                    .ok_or("Tracks QA has no loop note snapshot.")?;
                let undo = evidence.loop_states.windows(3).any(|states| {
                    states[0]["notes"] == 3 && states[1]["notes"] == 2 && states[2]["notes"] == 3
                });
                if evidence.note_ons != 4
                    || evidence.note_offs != 4
                    || evidence.play_clicks != 1
                    || evidence.stop_clicks != 1
                    || !evidence.player_after_stop
                    || evidence.loop_commands < 10
                    || evidence.close_requests != 1
                    || notes.len() != 3
                    || report["looper"]["disposed"] != true
                    || report["looper"]["state"]["tracks"][0]["notes"] != 2
                    || report["looper"]["state"]["tracks"][1]["notes"] != 1
                    || report["looper"]["state"]["tracks"][0]["muted"] != true
                    || !undo
                    || report["completion"]["reason"] != "window-close"
                    || report["window"]["interactive"]["stopWhilePlaying"] != 1
                {
                    return Err("Native Tracks record/overdub/play/pause/undo/redo/mute/close path incomplete.".into());
                }
            }
            Qa::Interactive => {
                if evidence.play_clicks != 2
                    || evidence.stop_clicks != 1
                    || evidence.note_ons != 2
                    || evidence.note_offs != 2
                    || !evidence.saw_finished_ready
                    || !evidence.player_after_stop
                    || evidence.close_requests != 1
                    || report["window"]["interactive"]["enabled"] != true
                    || report["window"]["interactive"]["stopWhilePlaying"]
                        .as_u64()
                        .unwrap_or(0)
                        < 1
                    || report["completion"]["reason"] != "window-close"
                {
                    return Err("Interactive completion/replay/Stop/continued-keyboard/close path incomplete.".into());
                }
            }
            Qa::Complete
                if evidence.play_clicks != 1 || report["completion"]["reason"] != "finished" =>
            {
                return Err("QA score did not finish from the Play widget.".into())
            }
            Qa::Stop
                if evidence.play_clicks != 1
                    || evidence.stop_clicks != 1
                    || evidence.note_ons != 1
                    || report["completion"]["reason"] != "user-stop" =>
            {
                return Err("QA pointer/keyboard stop path failed.".into())
            }
            Qa::CloseHeld
                if !evidence.saw_held
                    || evidence.close_requests != 1
                    || report["completion"]["reason"] != "window-close" =>
            {
                return Err("QA held-note close was not exercised.".into())
            }
            Qa::FocusLoss
                if !evidence.saw_focus_released
                    || evidence.note_ons != 2
                    || evidence.close_requests != 1 =>
            {
                return Err("QA focus-loss or pointer release path failed.".into())
            }
            Qa::SoundPort => {
                if evidence.note_ons != 2
                    || evidence.note_offs != 2
                    || evidence.close_requests != 1
                    || evidence.layout["soundOpen"] != true
                    || report["instruments"]["selected"] != "lofi"
                    || evidence.layout["instrumentSelectors"]
                        .as_array()
                        .is_none_or(|a| a.len() != 9)
                    || evidence.layout["soundRelease"].is_null()
                    || !report["commands"].as_array().is_some_and(|commands| {
                        commands.iter().any(|c| {
                            c["intent"]["kind"] == "mixer-control"
                                && c["intent"]["operation"] == "sound"
                                && c["intent"]["reverb"]
                                    .as_f64()
                                    .is_some_and(|v| (v - 0.42).abs() < 1e-9)
                        })
                    })
                {
                    return Err("Original Sound panel Piano/Felt selection and native key audition did not complete.".into());
                }
            }
            Qa::Keyboard => {
                let edges = &evidence.player_edges;
                let sequence: Vec<_> = edges
                    .iter()
                    .map(|edge| {
                        (
                            edge["kind"].as_str().unwrap_or(""),
                            edge["midi"].as_u64().unwrap_or(0),
                        )
                    })
                    .collect();
                if sequence
                    != [
                        ("on", 60),
                        ("off", 60),
                        ("on", 64),
                        ("off", 64),
                        ("on", 61),
                        ("off", 61),
                        ("on", 60),
                        ("on", 60),
                    ]
                    || evidence.player_edges_truncated
                    || evidence.pointer_captures != 0
                    || evidence.focus_releases != 1
                    || evidence.close_requests != 1
                {
                    return Err(format!(
                        "QA shared keyboard glissando/overlap/lifetime failed: {edges:?}"
                    ));
                }
                for (index, velocity) in [
                    (0, 0.7),
                    (2, note_core::pitch::note_velocity(0, 0.8)),
                    (4, note_core::pitch::note_velocity(0, 0.25)),
                ] {
                    if (edges[index]["velocity"].as_f64().unwrap_or(-1.0) - velocity).abs()
                        > 0.00001
                    {
                        return Err(
                            "QA pointer depth did not reach shared strike normalization.".into(),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}
fn run() -> Result<bool, String> {
    let Some(args) = parse()? else {
        return Ok(true);
    };
    // A standalone preview can explicitly exercise an external legacy bank.
    // By default it plays the same synthesized piano as the desktop app.
    if std::env::var_os("NOTE_PIANO_ASSETS").is_none_or(|path| path.is_empty()) {
        note_native_audio::control::synthesized_pianos_only();
    }
    let score_bytes = if let Some(path) = &args.score {
        if fs::metadata(path).map_err(|e| e.to_string())?.len() > 16 * 1024 * 1024 {
            return Err("Score exceeds 16 MiB.".into());
        }
        fs::read(path).map_err(|e| e.to_string())?
    } else {
        include_bytes!("../fixtures/aquarium.json").to_vec()
    };
    let score = serde_json::from_slice::<InputScore>(&score_bytes)
        .map_err(|e| e.to_string())?
        .into_score(if args.interactive {
            f64::INFINITY
        } else {
            args.max_seconds
        })?;
    let worker = if args.interactive {
        session::Worker::spawn_interactive(
            score,
            args.audible,
            args.silent,
            args.capture.as_ref().map(|_| args.max_seconds),
            (args.bounded || args.qa.is_some() || args.capture.is_some())
                .then_some(args.max_seconds),
            args.data_dir.clone(),
        )?
    } else {
        session::Worker::spawn(score, args.audible, args.max_seconds)?
    };
    let handle = worker.handle.clone();
    let evidence = Arc::new(Mutex::new(Evidence::default()));
    let app_evidence = evidence.clone();
    let qa = args.qa;
    let audible = args.audible;
    let interactive = args.interactive;
    let capture_frame = args.screenshot.is_some();
    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(if args.qa == Some(Qa::SoundPort) {
                [1440.0, 900.0]
            } else if interactive {
                [1280.0, 800.0]
            } else {
                [860.0, 660.0]
            })
            .with_min_inner_size([740.0, 640.0]),
        run_and_return: true,
        persist_window: false,
        ..Default::default()
    };
    let window_error = catch_unwind(AssertUnwindSafe(|| {
        eframe::run_native(
            if interactive {
                "NOTE · Native preview"
            } else {
                "NOTE · Native audition"
            },
            native_options,
            Box::new(move |cc| {
                let mut app = App::new(cc, handle, qa, audible, app_evidence);
                app.configure_desktop(&cc.egui_ctx, interactive, capture_frame);
                Ok(Box::new(app))
            }),
        )
    }))
    .map_or_else(
        |_| Some("Native UI panicked; control/device shutdown was requested.".into()),
        |result| result.err().map(|e| e.to_string()),
    );
    worker.handle.close();
    let joined = worker.join();
    let evidence = evidence.lock().unwrap_or_else(|e| e.into_inner());
    let mut success = false;
    let report = match joined.result {
        Ok(mut capture) => {
            capture.report["window"]["controlThreadJoined"] = json!(true);
            capture.report["window"]["ui"] = evidence.value();
            capture.report["window"]["renderer"] = json!("eframe-0.37.0-wgpu");
            if let Some(error) = window_error {
                capture.report["success"] = json!(false);
                capture.report["error"] = json!(&error);
                capture.report["window"]["error"] = json!(error);
            }
            for (key, path, image) in [
                ("screenshot", &args.screenshot, &evidence.screenshot),
                (
                    "marqueeScreenshot",
                    &args.marquee_screenshot,
                    &evidence.marquee_screenshot,
                ),
            ] {
                if let Some(path) = path {
                    if let Some(image) = image {
                        use std::io::Write;
                        let mut file = BufWriter::new(
                            OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .open(path)
                                .map_err(|e| e.to_string())?,
                        );
                        for color in &image.pixels {
                            file.write_all(&color.to_array())
                                .map_err(|e| e.to_string())?;
                        }
                        file.flush().map_err(|e| e.to_string())?;
                        capture.report["window"][key] = json!({"path":path,"width":image.width(),"height":image.height(),"format":"RGBA8 GPU readback"});
                    } else {
                        screenshot_unavailable(&mut capture.report);
                    }
                }
            }
            if let Some(qa) = qa {
                let check = qa_check(qa, &capture.report, &evidence);
                success = check.is_ok();
                capture.report["qa"] = json!({"mode":format!("{qa:?}"),"passed":success,"error":check.err(),"inputBoundary":"simulated egui interaction and focus in a real native window; OS interaction events suppressed, viewport close preserved; OS input/focus is separate evidence"});
            } else {
                success = capture.report["success"] == true;
            }
            if args.interactive && args.capture.is_none() {
                capture.report["capture"]["samples"] = json!(&capture.samples);
                capture.report["capture"]["sampleEncoding"] =
                    json!("retained stereo f32 values; whole-stream counters are separate");
            }
            if let Some(path) = &args.capture {
                let file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|e| e.to_string())?;
                wav(&mut BufWriter::new(file), &capture.samples, capture.rate)?;
            }
            capture.report
        }
        Err(control_error) => {
            json!({"kind":"note-native-window-audition","version":1,"success":false,
            "error":window_error.as_deref().unwrap_or(&control_error),
            "window":{"controlThreadJoined":joined.joined,"error":window_error,"controlError":control_error,"ui":evidence.value()},
            "scope":"failed before a confirmed device report; renderer ownership is not asserted"})
        }
    };
    if let Some(path) = &args.report {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(file, &report).map_err(|e| e.to_string())?;
        println!(
            "Native window {}. Report: {}",
            if success { "passed" } else { "failed" },
            path.display()
        );
    } else if !success {
        eprintln!("Native session failed: {}", report["error"]);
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

#[cfg(test)]
mod launch_tests {
    use super::*;
    #[test]
    fn missing_diagnostic_frame_preserves_the_original_failure() {
        let mut report = json!({"success":false,"error":"Original device failure","window":{"error":"Original window failure"}});
        screenshot_unavailable(&mut report);
        assert_eq!(report["error"], "Original device failure");
        assert_eq!(report["window"]["error"], "Original window failure");
        let mut report = json!({"success":true,"error":null,"window":{}});
        screenshot_unavailable(&mut report);
        assert_eq!(report["success"], false);
        assert!(report["error"].as_str().unwrap().contains("screenshot"));
    }

    fn args(values: &[&str]) -> Result<Args, String> {
        parse_args(values.iter().map(|s| s.to_string()))?.ok_or("help".into())
    }
    #[test]
    fn no_arguments_opens_continuous_muted_preview_without_output_files() {
        let a = args(&[]).unwrap();
        assert!(a.interactive);
        assert!(!a.audible);
        assert!(!a.silent);
        assert!(!a.bounded);
        assert!(a.score.is_none() && a.capture.is_none() && a.report.is_none());
        assert_eq!(a.data_dir, persistence::default_directory());
        let score: InputScore =
            serde_json::from_slice(include_bytes!("../fixtures/aquarium.json")).unwrap();
        assert!(score.into_score(f64::INFINITY).is_ok());
    }
    #[test]
    fn incompatible_modes_and_unsafe_outputs_fail_before_startup() {
        assert!(args(&["--interactive", "--audible", "--silent"]).is_err());
        assert!(args(&["--interactive", "--qa", "complete"]).is_err());
        assert!(args(&["--qa", "interactive"]).is_err());
        assert!(args(&["--screenshot", "/private/tmp/note-test-unwritten.rgba"]).is_err());
        assert!(args(&["--interactive", "--max-seconds", "NaN"]).is_err());
        assert!(args(&[
            "--interactive",
            "--data-dir",
            "/private/tmp/note-loop",
            "--no-save"
        ])
        .is_err());
        assert!(args(&["--interactive", "--qa", "restore"]).is_err());
    }
    #[test]
    fn diagnostics_do_not_implicitly_access_user_storage() {
        assert!(args(&["--interactive", "--qa", "tracks"])
            .unwrap()
            .data_dir
            .is_none());
        assert!(args(&["--no-save"]).unwrap().data_dir.is_none());
        assert!(args(&[
            "--interactive",
            "--qa",
            "restore",
            "--data-dir",
            "/private/tmp/note-explicit-store"
        ])
        .unwrap()
        .data_dir
        .is_some());
    }
    #[test]
    fn storage_cannot_alias_a_score_or_diagnostic_output() {
        let temp = std::env::temp_dir();
        let dir = temp.to_str().unwrap();
        let target = temp.join(persistence::FILE_NAME);
        assert!(args(&[
            "--interactive",
            "--data-dir",
            dir,
            "--report",
            target.to_str().unwrap()
        ])
        .is_err());
        let lock = temp.join("current-loop.lock");
        assert!(args(&[
            "--interactive",
            "--data-dir",
            dir,
            "--report",
            lock.to_str().unwrap()
        ])
        .is_err());
        for name in [persistence::SETTINGS_FILE_NAME, "settings.lock"] {
            let target = temp.join(name);
            assert!(args(&[
                "--interactive",
                "--data-dir",
                dir,
                "--report",
                target.to_str().unwrap()
            ])
            .is_err());
        }
    }
}
