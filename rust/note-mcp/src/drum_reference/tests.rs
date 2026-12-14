use super::*;
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

fn analyze_explicit(path: &Path, start: f64, bars: u8, bpm: Option<f64>) -> Result<Value, String> {
    analyze(path, Some(start), bars, bpm, 60.0)
}

struct Fixture(PathBuf);
impl Fixture {
    fn new(bpm: f64, bars: usize, lead: f64) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "note-transcription-{}-{}.wav",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let duration = lead + (4 * bars) as f64 * 60.0 / bpm;
        let mut data = vec![0.0f32; (RATE as f64 * duration).ceil() as usize];
        for step in 0..16 * bars {
            let within = step % 16;
            let mut hit = |frequencies: &[f64], strength: f64, decay: f64, offset: f64| {
                let t = lead + step as f64 * 15.0 / bpm + offset;
                for (j, sample) in data
                    .iter_mut()
                    .skip((t * RATE as f64).round() as usize)
                    .take((decay * 5.0 * RATE as f64) as usize)
                    .enumerate()
                {
                    let t = j as f64 / RATE as f64;
                    let tone = frequencies
                        .iter()
                        .map(|f| (std::f64::consts::TAU * f * t).sin())
                        .sum::<f64>()
                        / frequencies.len() as f64;
                    *sample += (strength * tone * (-t / decay).exp()) as f32;
                }
            };
            if within % 8 == 0 {
                hit(&[68.0, 91.0], 0.9, 0.033, 0.0);
            }
            if within % 8 == 4 {
                hit(&[220.0, 687.0, 1303.0, 1583.0], 0.6, 0.030, 0.0);
            }
            if within % 2 == 0 {
                hit(
                    &[4870.0, 6991.0, 7993.0],
                    if within % 4 == 0 { 0.42 } else { 0.24 },
                    0.017,
                    if within == 6 { 0.024 } else { 0.0 },
                );
            }
        }
        fs::write(
            &path,
            note_instrument_lab::wav::encode_f32(RATE as u32, &data, &data),
        )
        .unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn steps(result: &Value, voice: u8) -> BTreeSet<u64> {
    result["pattern"]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["voice"] == voice)
        .map(|h| h["step"].as_u64().unwrap())
        .collect()
}

#[test]
fn local_audio_keeps_coincident_voices_timing_and_accents() {
    let fixture = Fixture::new(120.0, 2, 1.0);
    let result = analyze_explicit(&fixture.0, 1.0, 1, Some(120.0)).unwrap();
    assert_eq!(result["pattern"]["length"], 16);
    assert_eq!(steps(&result, 0), [0, 8].into());
    assert_eq!(steps(&result, 2), [4, 12].into());
    assert_eq!(steps(&result, 4), [0, 2, 4, 6, 8, 10, 12, 14].into());
    let hats: Vec<_> = result["pattern"]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["voice"] == 4)
        .collect();
    assert!(hats[0]["velocity"].as_f64() > hats[1]["velocity"].as_f64());
    assert!(hats[3]["nudge"].as_i64().unwrap() > 25);
}

#[test]
fn steady_reference_estimates_tempo_from_the_audio() {
    let fixture = Fixture::new(104.0, 4, 0.0);
    let result = analyze_explicit(&fixture.0, 0.0, 2, None).unwrap();
    assert_eq!(result["bpmSource"], "estimated");
    assert!(
        (result["bpm"].as_f64().unwrap() - 104.0).abs() <= 1.0,
        "{result}"
    );
}

#[test]
fn automatic_start_finds_the_groove_after_an_intro_and_honors_a_scan_limit() {
    let intro = 14.375;
    let fixture = Fixture::new(120.0, 3, intro);
    let mut song = note_instrument_lab::wav::read(&fixture.0).unwrap();
    // A single low thump in an otherwise quiet intro isn't the start of a beat.
    for i in 0..1500 {
        let t = i as f64 / RATE as f64;
        let v = (0.5 * (-t * 35.0).exp() * (t * 75.0 * std::f64::consts::TAU).sin()) as f32;
        song.left[RATE + i] = v;
        song.right[RATE + i] = v;
    }
    fs::write(
        &fixture.0,
        note_instrument_lab::wav::encode_f32(song.rate, &song.left, &song.right),
    )
    .unwrap();
    let automatic = analyze(&fixture.0, None, 2, None, 60.0).unwrap();
    assert_eq!(automatic["startSource"], "estimated");
    assert!(
        (automatic["startSeconds"].as_f64().unwrap() - intro).abs() < 0.035,
        "{automatic}"
    );
    assert!((automatic["bpm"].as_f64().unwrap() - 120.0).abs() < 1.0);
    assert_eq!(steps(&automatic, 0), [0, 8, 16, 24].into());
    let bounded = analyze(&fixture.0, None, 1, Some(120.0), 8.0).unwrap_err();
    assert!(bounded.contains("8.0s") && bounded.contains("start_seconds"));
    let fixed = analyze(&fixture.0, Some(0.0), 1, Some(120.0), 60.0).unwrap();
    assert_eq!(fixed["startSeconds"], 0.0);
    assert_eq!(fixed["startSource"], "provided");
    assert_eq!(steps(&fixed, 0), [8].into());
}

#[test]
fn silence_invalid_audio_bounds_and_short_excerpt_fail() {
    let fixture = Fixture::new(120.0, 1, 3.0);
    assert!(analyze_explicit(&fixture.0, 0.0, 1, Some(120.0))
        .unwrap_err()
        .contains("attacks"));
    assert!(analyze_explicit(&fixture.0, 3.0, 4, Some(120.0))
        .unwrap_err()
        .contains("available"));
    for (start, bars, bpm) in [
        (-1.0, 1, None),
        (0.0, 0, None),
        (0.0, 1, Some(0.0)),
        (0.0, 1, Some(f64::NAN)),
        (0.0, 5, None),
    ] {
        assert!(analyze_explicit(&fixture.0, start, bars, bpm).is_err());
    }
    fs::write(&fixture.0, b"not an audio file").unwrap();
    assert!(analyze_explicit(&fixture.0, 0.0, 1, Some(120.0)).is_err());
}

#[test]
fn mp3_reference_uses_the_same_grid_as_pcm() {
    // FFmpeg is a fixture encoder only. On Mac the actual decode calls Core Audio.
    let ffmpeg = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output();
    if ffmpeg.is_err() {
        return;
    }
    let intro = 12.625;
    let fixture = Fixture::new(120.0, 2, intro);
    let mp3 = Fixture(fixture.0.with_extension("mp3"));
    let encoded = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(&fixture.0)
        .args(["-codec:a", "libmp3lame", "-b:a", "128k"])
        .arg(&mp3.0)
        .status()
        .unwrap();
    assert!(encoded.success());
    let wave = analyze_explicit(&fixture.0, intro, 1, Some(120.0)).unwrap();
    let compressed = analyze_explicit(&mp3.0, intro, 1, Some(120.0)).unwrap();
    let automatic = analyze(&mp3.0, None, 1, None, 60.0).unwrap();
    assert!((automatic["startSeconds"].as_f64().unwrap() - intro).abs() < 0.035);
    for voice in VOICES {
        assert_eq!(steps(&wave, voice as u8), steps(&compressed, voice as u8));
        assert_eq!(steps(&wave, voice as u8), steps(&automatic, voice as u8));
    }
}

#[test]
fn reconstructs_an_editable_backbeat_from_the_rendered_basement_kit() {
    use note_instrument_lab::{render, wav, Definition, Phrase};
    let kit = Definition::Json(
        note_instrument::kit("note-kit-basement")
            .unwrap()
            .to_owned(),
    );
    let mut notes = vec![];
    for (key, steps) in [
        (36, vec![0, 10]),
        (38, vec![4, 12]),
        (42, vec![0, 2, 4, 6, 8, 10, 12, 14]),
    ] {
        for step in steps {
            notes.push(json!({"key":key,"velocity":if key==42 {0.52} else {0.8},
                "start":f64::from(step) * 0.15,"duration":0.09}));
        }
    }
    let phrase =
        Phrase::from_json(&json!({"rate":44100,"notes":notes,"tail":0.5}).to_string()).unwrap();
    let rendered = render::render(&kit, &phrase, Path::new("")).unwrap();
    let wav = Fixture::new(100.0, 1, 0.0);
    fs::write(
        &wav.0,
        wav::encode_f32(rendered.rate, &rendered.left, &rendered.right),
    )
    .unwrap();
    let result = analyze_explicit(&wav.0, 0.0, 1, Some(100.0)).unwrap();
    assert_eq!(steps(&result, 0), [0, 10].into());
    assert!(steps(&result, 2).is_superset(&[4, 12].into()));
    assert!(steps(&result, 4).is_superset(&[2, 6, 8, 14].into()));
}
