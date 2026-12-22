//! Files brought in as takes: what each format gives, what is refused, and
//! the tempo change.
#![cfg(target_vendor = "apple")]
#[path = "support/audio_files.rs"]
mod files;

use files::*;
use note_native_audio::audio_import::{import, stretch_take, ImportError, Imported};
use note_native_audio::audio_input::read_wav;
use std::path::Path;

fn bring(source: &Path, folder: &Folder, id: &str, rate: u32) -> Result<Imported, ImportError> {
    import(source, &folder.0, id, rate, None, &mut |_| true)
}

fn refusal(source: &Path, folder: &Folder) -> String {
    let before = folder.names();
    let error = bring(source, folder, "take-9", 48_000).expect_err("refused");
    assert_eq!(folder.names(), before, "a refusal leaves nothing behind");
    error.to_string()
}

#[test]
fn every_format_keeps_length_pitch_channels_and_where_the_music_starts() {
    let folder = Folder::new("formats");
    let master = folder.path("master.wav");
    let (lead, seconds) = (0.5, 2.0);
    wav(
        &master,
        44_100,
        2,
        0,
        &tones(44_100, lead, seconds, &[440.0, 660.0], 0.5),
    );
    let formats: [(&str, &[&str]); 8] = [
        ("int16.wav", &["-f", "WAVE", "-d", "LEI16"]),
        ("int24.wav", &["-f", "WAVE", "-d", "LEI24"]),
        ("sound.aiff", &["-f", "AIFF", "-d", "BEI16"]),
        ("sound.aifc", &["-f", "AIFC", "-d", "BEI16"]),
        ("sound.flac", &["-f", "flac", "-d", "flac"]),
        ("aac.m4a", &["-f", "m4af", "-d", "aac", "-b", "192000"]),
        ("alac.m4a", &["-f", "m4af", "-d", "alac"]),
        ("sound.caf", &["-f", "caff", "-d", "aac", "-b", "192000"]),
    ];
    let mut sources = vec![master.clone()];
    for (name, args) in formats {
        afconvert(&master, &folder.path(name), args);
        sources.push(folder.path(name));
    }
    for (name, args) in [
        ("constant.mp3", &["-b:a", "192k"][..]),
        ("variable.mp3", &["-q:a", "2"][..]),
        (
            "tagged.mp3",
            &["-b:a", "192k", "-metadata", "title=Untitled"][..],
        ),
    ] {
        if mp3(&master, &folder.path(name), args) {
            sources.push(folder.path(name));
        }
    }
    for (n, source) in sources.iter().enumerate() {
        let name = source.file_name().unwrap().to_string_lossy().into_owned();
        let original = std::fs::read(source).unwrap();
        for rate in [44_100u32, 48_000] {
            let id = format!("take-{}-{rate}", n + 1);
            let got = bring(source, &folder, &id, rate).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(
                (got.channels, got.rate, got.source_rate),
                (2, rate, 44_100),
                "{name}"
            );
            assert!(!got.truncated, "{name}");
            let expected = ((lead + seconds) * f64::from(rate)).round() as i64;
            let slack = if name.ends_with("flac") || name.ends_with("wav") {
                1
            } else {
                2
            };
            assert!(
                (got.frames as i64 - expected).abs() <= slack,
                "{name} at {rate}: {} frames, not {expected}",
                got.frames
            );
            let take = read_wav(&got.path).unwrap();
            assert_eq!(
                (take.frames as u64, take.channels, take.rate),
                (got.frames, 2, rate)
            );
            assert!(
                got.peak > 0.45 && got.peak < 0.65,
                "{name} peak {}",
                got.peak
            );
            let start = (lead * f64::from(rate)).round() as i64;
            for (c, f) in [440.0, 660.0].into_iter().enumerate() {
                let x = channel(&take.samples, 2, c);
                let at = onset(&x, 0.2) as i64;
                assert!(
                    (at - start).abs() <= 6,
                    "{name} at {rate}: starts {} late",
                    at - start
                );
                let body = &x[start as usize + 2000..x.len() - 2000];
                let measured = frequency(body, rate);
                assert!((measured - f).abs() < 0.5, "{name}: {measured} Hz, not {f}");
                // LAME itself takes a quarter of a decibel off.
                assert!(
                    (rms(body) - 0.5 / 2f64.sqrt()).abs() < 0.012,
                    "{name} level"
                );
            }
            let notes: serde_json::Value =
                serde_json::from_slice(&std::fs::read(got.path.with_extension("json")).unwrap())
                    .unwrap();
            assert_eq!(notes["drift"], 1.0);
            assert_eq!(notes["frames"], got.frames);
        }
        assert_eq!(
            std::fs::read(source).unwrap(),
            original,
            "{name} is untouched"
        );
    }
    assert!(!folder.names().iter().any(|n| n.ends_with(".partial")));
}

#[test]
fn resampling_keeps_clicks_in_place_and_tones_clean() {
    let folder = Folder::new("rates");
    for from in [44_100u32, 48_000, 96_000] {
        for to in [44_100u32, 48_000, 96_000] {
            let source = folder.path(&format!("{from}-{to}.wav"));
            let mut x = tones(from, 0.0, 2.0, &[1000.0], 0.5);
            // A single click a second in, on a second channel.
            let mut click = vec![0.0f32; x.len()];
            click[from as usize] = 1.0;
            x = x.iter().zip(&click).flat_map(|(&a, &b)| [a, b]).collect();
            wav(&source, from, 2, 0, &x);
            let got = bring(&source, &folder, &format!("take-{from}-{to}"), to).unwrap();
            assert!(
                (got.frames as i64 - 2 * i64::from(to)).abs() <= 1,
                "{}",
                got.frames
            );
            let take = read_wav(&got.path).unwrap();
            let click = channel(&take.samples, 2, 1);
            let peak = (0..click.len())
                .max_by(|&a, &b| click[a].abs().total_cmp(&click[b].abs()))
                .unwrap();
            assert!(
                (peak as i64 - i64::from(to)).abs() <= 1,
                "{from}->{to}: click at {peak}"
            );
            // What is left after fitting a 1 kHz sine is noise and distortion.
            let tone = &channel(&take.samples, 2, 0)[to as usize / 4..to as usize * 7 / 4];
            let step = std::f64::consts::TAU * 1000.0 / f64::from(to);
            let fit = |f: fn(f64) -> f64| {
                2.0 / tone.len() as f64
                    * tone
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| f64::from(v) * f(step * i as f64))
                        .sum::<f64>()
            };
            let (a, b) = (fit(f64::sin), fit(f64::cos));
            let residue: Vec<f32> = tone
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    v - (a * (step * i as f64).sin() + b * (step * i as f64).cos()) as f32
                })
                .collect();
            let db = 20.0 * (rms(&residue) / rms(tone)).log10();
            assert!(db < -90.0, "{from}->{to}: distortion {db:.1} dB");
        }
    }
}

#[test]
fn channels_fold_to_stereo_and_odd_samples_are_handled() {
    let folder = Folder::new("channels");
    // 5.1: each speaker alone, one after another.
    let rate = 48_000u32;
    let part = 4800;
    let mut x = vec![0.0f32; part * 6 * 6];
    for speaker in 0..6 {
        for i in 0..part {
            x[(speaker * part + i) * 6 + speaker] = 0.5;
        }
    }
    let surround = folder.path("surround.wav");
    wav(&surround, rate, 6, 0x3f, &x);
    let got = bring(&surround, &folder, "take-1", rate).unwrap();
    assert_eq!(got.channels, 2);
    let take = read_wav(&got.path).unwrap();
    let at = |speaker: usize| {
        let i = speaker * part + part / 2;
        [take.samples[2 * i], take.samples[2 * i + 1]]
    };
    let half = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
    let wanted = [
        [0.5, 0.0],
        [0.0, 0.5],
        [half, half],
        [0.0, 0.0],
        [half, 0.0],
        [0.0, half],
    ];
    for (speaker, want) in wanted.into_iter().enumerate() {
        let is = at(speaker);
        assert!(
            (is[0] - want[0]).abs() < 1e-4 && (is[1] - want[1]).abs() < 1e-4,
            "speaker {speaker}: {is:?}, not {want:?}"
        );
    }
    // Mono stays mono; not-a-number and infinity become silence; over full
    // scale stays over.
    let odd = folder.path("odd.wav");
    let mut mono = vec![0.25f32; 4800];
    mono[10] = f32::NAN;
    mono[11] = f32::INFINITY;
    mono[12] = f32::NEG_INFINITY;
    mono[13] = 2.5;
    wav(&odd, rate, 1, 0, &mono);
    let got = bring(&odd, &folder, "take-2", rate).unwrap();
    assert_eq!((got.channels, got.frames, got.peak), (1, 4800, 2.5));
    let take = read_wav(&got.path).unwrap();
    assert_eq!(&take.samples[9..15], &[0.25, 0.0, 0.0, 0.0, 2.5, 0.25]);
}

/// An MP4 with an index holding one track of `handler`, its samples `kind`.
fn movie(handler: &[u8; 4], kind: &[u8; 4]) -> Vec<u8> {
    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend_from_slice(name);
        out.extend_from_slice(body);
        out
    }
    let hdlr = boxed(b"hdlr", &[&[0; 8][..], handler, &[0; 13]].concat());
    let entry = boxed(kind, &[0; 28]);
    let stsd = boxed(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &entry].concat());
    let minf = boxed(b"minf", &boxed(b"stbl", &stsd));
    let mdia = boxed(b"mdia", &[hdlr, minf].concat());
    [
        boxed(b"ftyp", b"isom\0\0\0\0isom"),
        boxed(b"moov", &boxed(b"trak", &mdia)),
    ]
    .concat()
}

#[test]
fn files_that_cannot_be_used_are_refused_in_plain_words() {
    let folder = Folder::new("refusals");
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(folder.path(name), bytes).unwrap();
        folder.path(name)
    };
    let plain = "That isn't an audio file NOTE can read.";
    let text = b"Dear diary, today I wrote a song.".repeat(200);
    assert_eq!(
        refusal(&write("empty.wav", b""), &folder),
        "That file is empty."
    );
    assert_eq!(refusal(&write("notes.txt", &text), &folder), plain);
    assert_eq!(refusal(&write("notes.wav", &text), &folder), plain);
    assert_eq!(refusal(&write("notes.mp3", &text), &folder), plain);
    assert_eq!(refusal(&folder.0, &folder), plain);
    assert_eq!(
        refusal(&folder.path("gone.wav"), &folder),
        "That file can't be found."
    );
    let damaged = "That file is damaged and can't be read.";
    let mut junk = b"RIFF\xff\x00\x00\x00WAVE".to_vec();
    junk.extend_from_slice(&text[..200]);
    assert_eq!(refusal(&write("junk.wav", &junk), &folder), damaged);
    assert_eq!(
        refusal(
            &write("junk.flac", &[&b"fLaC"[..], &text].concat()),
            &folder
        ),
        damaged
    );
    let locked = "That file is copy-protected, so NOTE can't use it.";
    assert_eq!(
        refusal(&write("shop.m4a", &movie(b"soun", b"drms")), &folder),
        locked
    );
    assert_eq!(
        refusal(
            &write("shop.m4p", b"\0\0\0\x14ftypM4P \0\0\0\0M4P "),
            &folder
        ),
        locked
    );
    assert_eq!(
        refusal(&write("silent.mp4", &movie(b"vide", b"avc1")), &folder),
        "That video has no sound in it."
    );
    // Half an hour and a minute, sparse on disk.
    let long = folder.path("long.wav");
    wav(&long, 8000, 1, 0, &[]);
    let mut header = std::fs::read(&long).unwrap();
    let data: u32 = 31 * 60 * 8000 * 4;
    header[4..8].copy_from_slice(&(data + 36).to_le_bytes());
    header[40..44].copy_from_slice(&data.to_le_bytes());
    std::fs::write(&long, &header).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&long)
        .unwrap()
        .set_len(44 + u64::from(data))
        .unwrap();
    assert!(refusal(&long, &folder).contains("30 minutes"));
}

#[test]
fn a_file_cut_off_keeps_what_decodes_only_past_a_second() {
    let folder = Folder::new("cut");
    let master = folder.path("master.wav");
    wav(
        &master,
        44_100,
        1,
        0,
        &tones(44_100, 0.0, 6.0, &[440.0], 0.5),
    );
    let cut = |source: &Path, name: &str, keep: f64| {
        let bytes = std::fs::read(source).unwrap();
        let path = folder.path(name);
        std::fs::write(&path, &bytes[..(bytes.len() as f64 * keep) as usize]).unwrap();
        path
    };
    let flac = folder.path("whole.flac");
    afconvert(&master, &flac, &["-f", "flac", "-d", "flac"]);
    let mut sources = vec![(master.clone(), "wav"), (flac, "flac")];
    let mp3_path = folder.path("whole.mp3");
    if mp3(&master, &mp3_path, &["-b:a", "128k"]) {
        sources.push((mp3_path, "mp3"));
    }
    for (n, (source, kind)) in sources.iter().enumerate() {
        let half = cut(source, &format!("half.{kind}"), 0.5);
        let got = bring(&half, &folder, &format!("take-{}", n + 1), 44_100)
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        let seconds = got.frames as f64 / 44_100.0;
        assert!(got.truncated, "{kind}");
        assert!(seconds > 1.5 && seconds < 4.5, "{kind}: {seconds}");
        let stub = cut(source, &format!("stub.{kind}"), 0.08);
        let before = folder.names();
        let error = bring(&stub, &folder, "take-8", 44_100)
            .expect_err(kind)
            .to_string();
        assert!(
            error.contains("less than a second") || error.contains("damaged"),
            "{kind}: {error}"
        );
        assert_eq!(folder.names(), before);
    }
}

/// Bare streams do not say how long they are: a whole one must not pass for
/// a cut one, however short.
#[test]
fn a_bare_stream_is_not_taken_for_a_cut_file() {
    let folder = Folder::new("streams");
    let master = folder.path("master.wav");
    wav(
        &master,
        44_100,
        1,
        0,
        &tones(44_100, 0.0, 0.6, &[440.0], 0.5),
    );
    let adts = folder.path("sound.aac");
    afconvert(&master, &adts, &["-f", "adts", "-d", "aac"]);
    let mut sources = vec![adts];
    let bare = folder.path("bare.mp3");
    if mp3(&master, &bare, &["-q:a", "4", "-write_xing", "0"]) {
        sources.push(bare);
    }
    for (n, source) in sources.iter().enumerate() {
        let got = bring(source, &folder, &format!("take-{}", n + 1), 44_100).unwrap();
        assert!(!got.truncated, "{source:?}");
        let seconds = got.frames as f64 / 44_100.0;
        assert!((0.6..0.7).contains(&seconds), "{source:?}: {seconds}");
    }
    let silent = folder.path("nothing.wav");
    wav(&silent, 44_100, 1, 0, &[]);
    assert_eq!(refusal(&silent, &folder), "There's no sound in that file.");
}

#[test]
fn a_cancel_leaves_nothing_and_a_used_name_is_refused() {
    let folder = Folder::new("cancel");
    let source = folder.path("song.wav");
    wav(
        &source,
        48_000,
        2,
        0,
        &tones(48_000, 0.0, 20.0, &[220.0, 330.0], 0.3),
    );
    let takes = Folder::new("cancel-takes");
    // At the first report, part way through, and at the very end.
    for stop in [0.0f32, 0.4, 1.0] {
        let mut seen = 0.0f32;
        let error = import(&source, &takes.0, "take-1", 48_000, None, &mut |p| {
            assert!(p >= seen && p <= 1.0);
            seen = p;
            p < stop
        })
        .unwrap_err();
        assert_eq!(error, ImportError::Cancelled);
        assert_eq!(takes.names(), Vec::<String>::new(), "cancel at {stop}");
    }
    let first = bring(&source, &takes, "take-1", 48_000).unwrap();
    assert!(bring(&source, &takes, "take-1", 48_000).is_err());
    assert_eq!(takes.names(), ["take-1.json", "take-1.wav"]);
    for stop in [0.0f32, 0.5, 1.0] {
        let error =
            stretch_take(&first.path, &takes.0, "take-2", 0.9, &mut |p| p < stop).unwrap_err();
        assert_eq!(error, ImportError::Cancelled);
        assert_eq!(takes.names(), ["take-1.json", "take-1.wav"]);
    }
}

#[test]
fn a_tempo_change_keeps_pitch_start_and_exact_length() {
    let folder = Folder::new("stretch");
    let rate = 48_000u32;
    let source = folder.path("tone.wav");
    let (lead, seconds) = (1.0, 4.0);
    wav(
        &source,
        rate,
        2,
        0,
        &tones(rate, lead, seconds, &[220.0, 1000.0], 0.5),
    );
    let take = bring(&source, &folder, "take-1", rate).unwrap();
    for (n, speed) in [0.75, 0.9, 1.0, 1.1, 4.0 / 3.0].into_iter().enumerate() {
        let got = stretch_take(
            &take.path,
            &folder.0,
            &format!("take-{}", n + 2),
            speed,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(got.frames, (take.frames as f64 / speed).round() as u64);
        let out = read_wav(&got.path).unwrap();
        assert_eq!(
            (out.frames as u64, out.channels, out.rate),
            (got.frames, 2, rate)
        );
        let start = lead / speed * f64::from(rate);
        for (c, f) in [220.0, 1000.0].into_iter().enumerate() {
            let x = channel(&out.samples, 2, c);
            // An abrupt edge is softened by the analysis window; it stays
            // centred where it was.
            let late = (onset(&x, 0.25) as f64 - start) / f64::from(rate);
            assert!(
                late.abs() < 0.012,
                "speed {speed}: {:.1} ms late",
                late * 1000.0
            );
            let body = &x[start as usize + 8000..x.len() - 8000];
            let measured = frequency(body, rate);
            assert!(
                (measured / f - 1.0).abs() < 0.001,
                "speed {speed}: {measured} Hz"
            );
            let level = 20.0 * (rms(body) / (0.5 / 2f64.sqrt())).log10();
            assert!(level.abs() < 0.5, "speed {speed}: level {level:.2} dB");
        }
    }
    for speed in [0.7, 1.4, f64::NAN, 0.0] {
        assert!(stretch_take(&take.path, &folder.0, "take-20", speed, &mut |_| true).is_err());
    }
    assert!(!folder.path("take-20.wav").exists());
    // Shorter than the stretcher's own window still comes out right.
    let blip = folder.path("blip.wav");
    wav(&blip, rate, 1, 0, &tones(rate, 0.0, 0.01, &[1000.0], 0.5));
    let blip = bring(&blip, &folder, "take-30", rate).unwrap();
    for (n, speed) in [0.75, 4.0 / 3.0].into_iter().enumerate() {
        let got = stretch_take(
            &blip.path,
            &folder.0,
            &format!("take-{}", 31 + n),
            speed,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(got.frames, (480.0 / speed).round() as u64);
    }
}

#[test]
fn a_drum_loop_comes_in_with_its_tempo_and_a_held_tone_without_one() {
    let folder = Folder::new("loop");
    let rate = 44_100u32;
    // Four bars at 100 BPM: a low thump on 1 and 3, a hiss on 2 and 4.
    let beat = (f64::from(rate) * 0.6) as usize;
    let mut x = vec![0.0f32; beat * 16];
    let mut seed = 7u32;
    for n in 0..16 {
        for i in 0..beat / 3 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let t = i as f32 / rate as f32;
            x[n * beat + i] = if n % 2 == 0 {
                (std::f32::consts::TAU * 60.0 * t).sin() * (-t / 0.08).exp() * 0.8
            } else {
                ((seed >> 16) as f32 / 32_768.0 - 1.0) * (-t / 0.05).exp() * 0.5
            };
        }
    }
    let source = folder.path("loop.wav");
    wav(&source, rate, 1, 0, &x);
    let got = import(
        &source,
        &folder.0,
        "take-1",
        48_000,
        Some(96.0),
        &mut |_| true,
    )
    .unwrap();
    let tempo = got.tempo.expect("a steady loop");
    assert_eq!(tempo.bpm, 100.0);
    assert!(tempo.downbeat_seconds < 0.03, "{tempo:?}");
    let held = folder.path("held.wav");
    wav(&held, rate, 1, 0, &tones(rate, 0.0, 10.0, &[220.0], 0.4));
    assert_eq!(bring(&held, &folder, "take-2", 48_000).unwrap().tempo, None);
}
