//! Bounce the current, guarded song on an offline host, then publish a newly
//! mastered file only after measuring the encoded audio. No live mixer edits.
use super::{drums, object, Ctx, Output, Tool};
use crate::error::{ToolError, ToolResult};
use note_core::{loop_format, music_settings::MusicSettings};
use note_instrument_lab::{analysis, wav, Audio};
use note_native_audio::{
    bounce::{self, Bounce, Format, Setup, Song, WavFile},
    control::{Choice, Host, Instruments},
    library,
    render::Renderer,
};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const RATE: u32 = 48_000;
const TOOL: &str = "master_song_export";

pub fn tool() -> Tool {
    Tool {
        name: TOOL,
        title: "Engineer and export a song master",
        description: "Bounce the inspected open song through NOTE's mixer, optionally fade the stereo mix and rebalance tracks and drums on the export, then master to the requested integrated LUFS and true-peak ceiling. Writes a new, verified 24-bit stereo WAV at 48 kHz and returns its path and measured levels. The session stays as played. Start with get_song_arrangement.",
        schema: || {
            let mut fields = drums::guard_properties();
            let num = |lo: f64, hi: f64| json!({"type":"number","minimum":lo,"maximum":hi});
            for (key, direction) in [("fade_in_seconds", "in"), ("fade_out_seconds", "out")] {
                fields.insert(key.into(), json!({"type":"number","minimum":0,"maximum":600,
                    "description": format!("Fade {direction} the stereo mix for this many seconds before loudness matching. A fade-out ends at the musical end and omits the trailing effects tail. Default 0. Fades cannot overlap.")}));
            }
            fields.insert("target_lufs".into(), json!({"type":"number","minimum":-30,"maximum":-8,"description":"Integrated loudness in LUFS. Default -14."}));
            fields.insert("ceiling_dbtp".into(), json!({"type":"number","minimum":-12,"maximum":-0.1,"description":"Maximum true peak in dBTP. Default -1. Peak protection takes priority."}));
            fields.insert("name".into(), json!({"type":"string","minLength":1,"maxLength":120,"description":"Master file name, without the WAV extension. Default Song master."}));
            fields.insert("output_directory".into(), json!({"type":"string","minLength":1,"maxLength":4096,"description":"An existing absolute folder. Defaults to the NOTE data folder's Exports directory. Existing files are preserved."}));
            fields.insert("mix".into(), json!({"type":"array","maxItems":note_core::config::TRACK_COUNT+1,"description":"Optional export-only mixer settings. Absolute channel level in dB and pan from -1 left to +1 right. Name each strip once.","items":object(json!({
                "strip":{"enum":(0..note_core::config::TRACK_COUNT).map(|n|format!("track{n}")).chain(std::iter::once("drums".into())).collect::<Vec<_>>()},
                "level_db":num(-60.,6.),"pan":num(-1.,1.)
            }), &["strip"])}));
            object(Value::Object(fields), &["session","song_id","revision"])
        },
        read_only: false, destructive: false, idempotent: false, long: true, run: export,
    }
}

/// The worker can be killed at any point. The parent owns its private staging
/// directory, on the destination volume, and publishes only a successful result.
pub(super) struct Staged(pub(super) PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("master.wav"));
        let _ = fs::remove_file(self.0.join("song.notesong"));
        let _ = fs::remove_dir(&self.0);
    }
}
impl Staged {
    pub(super) fn new(folder: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let name = format!(
                ".note-master-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = folder.join(name);
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
use bounce::copy_new;

#[cfg(all(test, target_os = "macos"))]
#[path = "mastering/publish_tests.rs"]
mod publish_tests;

fn export(ctx: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let snapshot = drums::call(TOOL, args)?;
    let data = super::song::support_dir()?;
    let folder = match args["output_directory"].as_str() {
        Some(name) => {
            let dir = PathBuf::from(name);
            if !dir.is_absolute() || !dir.is_dir() {
                return Err(ToolError::arg(
                    "output_directory",
                    "Choose an existing absolute folder.",
                ));
            }
            dir
        }
        None => {
            let dir = data.join("Exports");
            fs::create_dir_all(&dir)?;
            fs::canonicalize(dir)?
        }
    };
    let staged = Staged::new(&folder)?;
    let wav = staged.0.join("master.wav");
    let job = json!({"job":"master","song":snapshot,"mix":args["mix"],
        "fade_in_seconds":args["fade_in_seconds"], "fade_out_seconds":args["fade_out_seconds"],
        "target_lufs":args["target_lufs"].as_f64().unwrap_or(-14.),
        "ceiling_dbtp":args["ceiling_dbtp"].as_f64().unwrap_or(-1.),
        "data":data,"library":snapshot["library"],
        "max_bytes":ctx.config.limits.input_bytes,"wav":wav});
    let mut result = crate::worker::run(
        &job,
        ctx.config.limits.capture_timeout,
        ctx.cancel,
        ctx.progress,
    )?;
    let check = || {
        if ctx.cancel.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "The export was cancelled.",
            ));
        }
        Ok(())
    };
    let name = args["name"].as_str().unwrap_or("Song master");
    let stem = bounce::file_stem(name.strip_suffix(".wav").unwrap_or(name));
    for version in 1u32.. {
        let name = if version == 1 {
            format!("{stem}.wav")
        } else {
            format!("{stem} {version}.wav")
        };
        let path = folder.join(name);
        check()?;
        match bounce::publish_new(&wav, &path, check) {
            Ok(()) => {
                result["path"] = json!(path);
                result["song_id"] = snapshot["song_id"].clone();
                result["revision"] = snapshot["revision"].clone();
                return Ok(Output::new(
                    format!(
                        "Exported {} at {:.1} LUFS and {:.1} dBTP.",
                        path.display(),
                        result["integrated_lufs"].as_f64().unwrap(),
                        result["true_peak_dbtp"].as_f64().unwrap()
                    ),
                    result,
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(ToolError::new("No available master file name."))
}

fn apply_mix(song: &mut Song, mix: &Value) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for change in mix.as_array().into_iter().flatten() {
        let strip = change["strip"].as_str().ok_or("Missing mixer strip.")?;
        if !seen.insert(strip) {
            return Err(format!("{strip} occurs twice in mix."));
        }
        let level = change["level_db"].as_f64();
        let pan = change["pan"].as_f64();
        if level.is_none() && pan.is_none() {
            return Err(format!("Specify level_db or pan for {strip}."));
        }
        if strip == "drums" {
            let drums = song
                .document
                .drums
                .as_mut()
                .ok_or("This song has no drums strip.")?;
            if let Some(level) = level {
                drums.strip.level = level;
            }
            if let Some(pan) = pan {
                drums.strip.pan = pan;
            }
        } else {
            let track = strip
                .strip_prefix("track")
                .and_then(|n| n.parse::<usize>().ok())
                .ok_or("Unknown mixer strip.")?;
            if track
                >= song
                    .document
                    .tracks
                    .unwrap_or(song.document.instruments.len())
            {
                return Err(format!("The captured song has no {strip}."));
            }
            let patch = note_core::mixer::Patch {
                level,
                pan,
                ..Default::default()
            };
            song.settings
                .mixer
                .set(strip, &patch)
                .map_err(|e| format!("Mixer: {e:?}"))?;
        }
    }
    Ok(())
}

fn loudness(audio: &Audio) -> Result<f64, String> {
    analysis::integrated_loudness(&audio.left, &audio.right, f64::from(audio.rate)).ok_or_else(
        || "The mix is silent or too short for an integrated loudness measurement.".into(),
    )
}

fn true_peak(audio: &Audio) -> f64 {
    // The meter interpolates 32 samples per phase. Overlap chunk boundaries
    // so all peaks are included without a second full-length f64 recording.
    let mut peak: f64 = -200.;
    for start in (0..audio.left.len()).step_by(192_000) {
        let lo = start.saturating_sub(32);
        let hi = (start + 192_000 + 32).min(audio.left.len());
        peak = peak.max(analysis::true_peak_db(
            &audio.left[lo..hi],
            &audio.right[lo..hi],
        ));
    }
    peak
}

// Apply identical gain to both channels before metering. The half-cosine
// joins silence and unity at zero slope and leaves unselected audio alone.
fn apply_fades(audio: &mut Audio, job: &Value) -> Result<[f64; 2], String> {
    let seconds = |key: &str| match &job[key] {
        Value::Null => Ok(0.0),
        v => v.as_f64().filter(|s| (0.0..=600.0).contains(s))
            .ok_or_else(|| format!("{key} must be between 0 and 600 seconds.")),
    };
    let times = [seconds("fade_in_seconds")?, seconds("fade_out_seconds")?];
    let [start, end] = times.map(|s| (s * audio.rate as f64).round() as usize);
    let len = audio.left.len();
    if start + end > len {
        return Err("The two fades must fit inside the bounce without overlapping.".into());
    }
    for (out, count) in [(false, start), (true, end)] {
        for i in 0..count {
            let t = i as f64 / (count - 1).max(1) as f64;
            let g = (0.5 - 0.5 * (std::f64::consts::PI * t).cos()) as f32;
            let at = if out { len - 1 - i } else { i };
            audio.left[at] *= g;
            audio.right[at] *= g;
        }
    }
    Ok(times)
}

pub(crate) fn render(job: &Value, progress: impl Fn(&str)) -> Result<Value, String> {
    let snapshot = &job["song"];
    let tempo = snapshot["tempo"].as_f64().ok_or("Missing song tempo.")?;
    let fallback = snapshot["fallback"].as_str().ok_or("Missing song sound.")?;
    let data = Path::new(job["data"].as_str().ok_or("Missing song data folder.")?);
    let library = Path::new(
        job["library"]
            .as_str()
            .ok_or("Missing instrument library.")?,
    );
    let output = Path::new(job["wav"].as_str().ok_or("Missing export path.")?);
    let max_frames = job["max_bytes"]
        .as_u64()
        .ok_or("Missing export size bound.")?
        / 8;
    let target = job["target_lufs"]
        .as_f64()
        .ok_or("Missing loudness target.")?;
    let ceiling = job["ceiling_dbtp"]
        .as_f64()
        .ok_or("Missing true-peak ceiling.")?;
    note_native_audio::control::synthesized_pianos_only();
    let document =
        loop_format::sanitize_audio(&snapshot["document"], note_core::config::TRACK_COUNT)
            .ok_or("The captured song is unreadable.")?
            .into();
    let settings = {
        let (_renderer, port) = Renderer::new(RATE)?;
        let defaults = Host::interactive(port, RATE, None)?.music_settings();
        MusicSettings::read(&snapshot["preferences"], &defaults)?
    };
    let mut song = Song {
        range: None, // Assistant mastering always renders the entire captured song.
        document,
        tempo,
        settings,
        fallback: Choice::from_id(fallback).ok_or("Unknown selected sound.")?,
    }.with_saved_mix(&snapshot["song_mix"]);
    apply_mix(&mut song, &job["mix"])?;
    let music_frames = (song.music_beats() * 60. / tempo * f64::from(RATE)).round() as u64;
    if music_frames > max_frames {
        return Err("The complete song exceeds the configured audio size limit.".into());
    }
    let setup = Setup {
        rate: RATE,
        instruments: Instruments::new(),
        library: Some(library::Paths::at(library)),
        takes: Some(data.join("audio")),
        clip_budget: snapshot["clip_budget"].as_u64().map(|n| n as usize),
    };
    progress("rendering the open song through NOTE's mixer");
    let bounce = Bounce::prepare(song, &setup)?;
    if !bounce.missing().is_empty() {
        return Err(format!(
            "Restore the missing audio takes before exporting: {}",
            bounce.missing().join(", ")
        ));
    }
    let mut audio = Audio {
        rate: RATE,
        left: Vec::new(),
        right: Vec::new(),
    };
    let rendered = bounce.render(
        &mut |frames| {
            if audio.left.len() as u64 + frames.len() as u64 > max_frames {
                return Err("The complete song exceeds the configured audio size limit.".into());
            }
            for &[l, r] in frames {
                audio.left.push(l);
                audio.right.push(r);
            }
            Ok(())
        },
        &mut |_| {},
    )?;
    progress("measuring the mix and mastering the stereo output");
    // Do not spend the requested fade on a long reverb tail after the last bar.
    let frames = if job["fade_out_seconds"].as_f64().unwrap_or(0.) > 0. {
        let end = music_frames.min(rendered.frames);
        audio.left.truncate(end as usize);
        audio.right.truncate(end as usize);
        end
    } else {
        rendered.frames
    };
    let [fade_in, fade_out] = apply_fades(&mut audio, job)?;
    let before = loudness(&audio)?;
    let original_peak = true_peak(&audio);
    let mut gain = target - before;
    let master = |gain: f64| -> Result<Audio, String> {
        let mut out = audio.clone();
        let mut post = json!({"makeup_db":gain});
        if original_peak + gain > ceiling - 0.04 {
            post["limiter"] = json!({"ceiling_db":ceiling-0.04,"release":0.1});
        }
        crate::post::apply(&mut out, &post)?;
        Ok(out)
    };
    let mut mastered = master(gain)?;
    // One correction for the loudness lost to limiting. Avoid repeatedly
    // driving the limiter into an impossible target on a sparse mix.
    let error = target - loudness(&mastered)?;
    if error > 0.2 {
        gain += error.min(3.);
        drop(mastered);
        mastered = master(gain)?;
    }
    drop(audio);
    let excess = (true_peak(&mastered) - (ceiling - 0.02)).max(0.);
    if excess > 0. {
        let trim = 10f32.powf(-excess as f32 / 20.);
        for x in mastered.left.iter_mut().chain(&mut mastered.right) {
            *x *= trim;
        }
    }
    progress("encoding and verifying the finished 24-bit WAV");
    let file = File::options()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| e.to_string())?;
    let mut writer = WavFile::new(file, Format::Pcm24, RATE)?;
    for (l, r) in mastered.left.chunks(8192).zip(mastered.right.chunks(8192)) {
        let frames: Vec<_> = l.iter().zip(r).map(|(&l, &r)| [l, r]).collect();
        writer.write(&frames)?;
    }
    writer.finish()?.sync_all().map_err(|e| e.to_string())?;
    drop(mastered);
    let finished = wav::read(output).map_err(|e| e.to_string())?;
    if finished.rate != RATE || finished.left.len() as u64 != frames {
        return Err("The encoded master has unexpected timing.".into());
    }
    let final_lufs = loudness(&finished)?;
    let peak = true_peak(&finished);
    if peak > ceiling {
        return Err(format!(
            "The encoded true peak ({peak:.3} dBTP) exceeds the requested ceiling."
        ));
    }
    Ok(
        json!({"format":"24-bit stereo PCM WAV","rate":RATE,"frames":frames,"seconds":frames as f64 / RATE as f64,
        "mix":job["mix"].as_array().cloned().unwrap_or_default(),"mix_lufs":before,"mix_dbtp":original_peak,
        "fade_in_seconds":fade_in,"fade_out_seconds":fade_out,
        "target_lufs":target,"ceiling_dbtp":ceiling,"integrated_lufs":final_lufs,"true_peak_dbtp":peak,
        "target_reached":(final_lufs-target).abs()<=0.5,"gain_db":gain,"peak_trim_db":excess}),
    )
}

#[cfg(test)]
mod fade_tests {
    use super::*;

    #[test]
    fn stereo_fades_leave_the_middle_and_timing_intact() {
        let mut a = Audio { rate: 10, left: vec![1.; 12], right: vec![-0.5; 12] };
        apply_fades(&mut a, &json!({})).unwrap();
        assert_eq!(a.left, vec![1.; 12]);
        for bad in [json!({"fade_in_seconds":-1}), json!({"fade_out_seconds":"2"}),
                    json!({"fade_in_seconds":0.9,"fade_out_seconds":0.5})] {
            assert!(apply_fades(&mut a, &bad).is_err());
        }
        apply_fades(&mut a, &json!({"fade_in_seconds":0.5,"fade_out_seconds":0.3})).unwrap();
        assert_eq!(&a.left[4..10], &[1.; 6]);
        assert_eq!((a.left[0], a.left[2], a.left[10], a.left[11]), (0., 0.5, 0.5, 0.));
        assert!(a.left.iter().zip(&a.right).all(|(l, r)| *r == -0.5 * l));
    }
}
