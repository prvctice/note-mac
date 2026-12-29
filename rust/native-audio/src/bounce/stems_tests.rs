//! Stems against the mix they come from: one length for every file, the
//! same frames, a set that adds up to the mix, dry stems without a tail,
//! the folder's names, and which strips get a stem.
use super::tests::{fixture, scratch, with_drums, RATE};
use super::*;
use crate::audio_input::read_wav;
use crate::control::{Choice, Instrument};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The mix as the stems folder renders it, in memory.
fn mix(song: &Song, setup: &Setup) -> (Vec<[f32; 2]>, Rendered) {
    let mut out = Vec::new();
    let rendered = Bounce::prepare(song.clone(), setup)
        .unwrap()
        .render(
            &mut |frames| {
                out.extend_from_slice(frames);
                Ok(())
            },
            &mut |_| {},
        )
        .unwrap();
    (out, rendered)
}
/// One strip's stem, `frames` long, in memory.
fn stem(song: &Song, setup: &Setup, strip: Strip, space: bool, frames: u64) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    let keep = strip.alone(space);
    let rendered = Bounce::prepare_mix(song.clone(), setup, None, keep)
        .unwrap()
        .render_exact(
            frames,
            &mut |f| {
                out.extend_from_slice(f);
                Ok(())
            },
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(rendered.frames, frames);
    out
}
/// One Glass note at beat 1 (an eighth long) on track 1, `beats` long, in
/// the song's plate.
fn one_note(dir: &Path, beats: usize, rate: u32) -> (Song, Setup) {
    fs::create_dir_all(dir).unwrap();
    let (mut song, mut setup) = fixture(dir, 1);
    let value = serde_json::json!({
        "version": 3, "length": beats,
        "instruments": [null],
        "layers": [{"track": 0, "notes": [
            {"id": 1, "midi": 69, "beat": 0, "duration": 0.5, "velocity": 0.8}
        ]}],
        "sound": {"environment": {"character": "seventies-plate", "axes": [0.6, 0.6]}}
    });
    song.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .unwrap()
        .into();
    song.fallback = Choice::Builtin(Instrument::Glass);
    setup.rate = rate;
    (song, setup)
}
#[test]
fn piano_level_leaves_the_electric_part_and_drums_unchanged() {
    use crate::control::{Host, Instruments};
    use crate::render::Renderer;
    use serde_json::json;
    let dir = scratch("piano-level");
    let (mut song, mut setup) = fixture(&dir, 1);
    let instruments = Instruments::new();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host =
        Host::interactive_with_instruments(port, RATE, None, instruments.clone()).unwrap();
    for id in ["note-phase-77", "note-piano"] {
        let prepared =
            crate::library::load_bundled(id, note_instrument::suite(id).unwrap(), RATE).unwrap();
        host.put_library(prepared).unwrap();
    }
    setup.instruments = instruments;
    let doc = json!({
        "version": 4, "length": 4, "instruments": ["note-phase-77", "note-piano"],
        "kinds": ["midi", "midi"], "layers": [
            {"track": 0, "notes": [{"id":1,"midi":52,"beat":0,"duration":1.5,"velocity":0.7}]},
            {"track": 1, "notes": [{"id":2,"midi":67,"beat":0,"duration":1.5,"velocity":0.7}]}
        ]
    });
    song.document = note_core::loop_format::sanitize_audio(&doc, note_core::config::TRACK_COUNT)
        .unwrap()
        .into();
    with_drums(&mut song);
    let play = |song: &Song, strip| stem(song, &setup, strip, false, RATE as u64);
    let electric = play(&song, Strip::Track(0));
    let piano = play(&song, Strip::Track(1));
    let drums = play(&song, Strip::Drums);
    for part in [&electric, &piano, &drums] {
        assert!(peak(part) > 0.001);
    }
    for level in [-14.0, -60.0, 0.0] {
        song.settings.mixer.set_strip(
            1,
            note_core::mixer::Strip {
                level,
                ..note_core::mixer::Strip::defaults(false)
            },
        );
        let changed = play(&song, Strip::Track(1));
        let gain = peak(&changed) / peak(&piano);
        eprintln!("Piano {level} dB: relative peak {gain}");
        assert!(play(&song, Strip::Track(0)) == electric);
        assert!(play(&song, Strip::Drums) == drums);
        if level == 0.0 {
            assert!(changed == piano);
        } else if level == -60.0 {
            assert!(gain < 0.00001, "silent after the gain ramp");
        } else {
            // Compare the rendered peak after processing. The fader itself is in dB.
            assert!((20.0 * gain.log10() + 14.0).abs() < 0.5);
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

fn first_sound(frames: &[[f32; 2]]) -> Option<usize> {
    frames
        .iter()
        .position(|f| f[0].abs().max(f[1].abs()) > 1e-4)
}
fn peak(frames: &[[f32; 2]]) -> f32 {
    frames
        .iter()
        .fold(0.0, |p, f| p.max(f[0].abs()).max(f[1].abs()))
}

/// The folder: the mix, each strip (a muted one too) with and without its
/// space under its own name, the MIDI and the notes, every audio file as
/// long as the mix; nothing else is left beside it.
#[test]
fn a_stems_folder_holds_every_strip_twice_as_long_as_the_mix() {
    let dir = scratch("stems-folder");
    let (mut song, setup) = fixture(&dir, 1);
    with_drums(&mut song);
    song.document
        .names
        .resize(note_core::config::TRACK_COUNT, None);
    song.document.names[1] = Some("Voice: take/2".into());
    // A muted track has its stems all the same.
    song.document.muted[1] = true;
    let out = dir.join("out");
    fs::create_dir(&out).unwrap();
    let folder = out.join(folder_name("Night drive"));
    let mut heard = Vec::new();
    let stems = write_stems(
        song.clone(),
        &setup,
        Format::Float32,
        "Night drive",
        &folder,
        None,
        &mut |done, total| heard.push((done, total)),
    )
    .unwrap();
    assert_eq!(
        stems.strips,
        [Strip::Track(0), Strip::Track(1), Strip::Drums]
    );
    assert_eq!(heard, (0..=7).map(|n| (n, 7)).collect::<Vec<_>>());
    let mut names: Vec<String> = Vec::new();
    for entry in walk(&folder) {
        names.push(entry.strip_prefix(&folder).unwrap().display().to_string());
    }
    names.sort();
    assert_eq!(
        names,
        [
            "As heard/01 Track 1.wav",
            "As heard/02 Voice  take 2.wav",
            "As heard/Drums.wav",
            "Dry/01 Track 1.wav",
            "Dry/02 Voice  take 2.wav",
            "Dry/Drums.wav",
            "MIDI/01 Track 1.mid",
            "MIDI/Drums.mid",
            "Mix.wav",
            "Night drive.mid",
            "info.txt",
        ]
    );
    let (bounced, rendered) = mix(&song, &setup);
    assert_eq!(stems.frames, rendered.frames);
    for name in names.iter().filter(|n| n.ends_with(".wav")) {
        let wav = read_wav(&folder.join(name)).unwrap();
        assert_eq!(
            (wav.rate, wav.frames as u64),
            (RATE, stems.frames),
            "{name}"
        );
        assert!(wav.samples.iter().any(|x| x.abs() > 1e-3), "{name} sounds");
    }
    let mixed = read_wav(&folder.join("Mix.wav")).unwrap();
    assert!(mixed
        .samples
        .iter()
        .zip(bounced.iter().flatten())
        .all(|(a, b)| a.to_bits() == b.to_bits()));
    let info = fs::read_to_string(folder.join("info.txt")).unwrap();
    assert!(info.starts_with("Night drive\n"), "{info}");
    for expected in [
        "Tempo: 120 BPM",
        "Time signature: 4/4",
        "Ableton Live",
        "Logic Pro",
        "Reason",
        "Muted in the reference mix: 02 Voice  take 2.wav",
        "Night drive.mid",
    ] {
        assert!(info.contains(expected), "{info}");
    }
    let piano = fs::read(folder.join("MIDI/01 Track 1.mid")).unwrap();
    assert_eq!(&piano[..12], b"MThd\0\0\0\x06\0\0\0\x01");
    let imported = note_core::midi_import::to_song(&piano).unwrap();
    assert_eq!(imported.bpm, song.tempo);
    assert_eq!(
        imported.document["layers"][0]["notes"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    let drums = fs::read(folder.join("MIDI/Drums.mid")).unwrap();
    assert!(drums.contains(&0x99), "drums use channel 10");
    assert_eq!(
        fs::read(folder.join("Night drive.mid")).unwrap(),
        document_midi(
            &song.document,
            song.tempo,
            &setup.instruments,
            "Night drive"
        )
        .unwrap()
    );
    assert!(
        info.contains("Sample rate: 48000 Hz") && info.contains("32-bit float"),
        "{info}"
    );
    assert!(info.contains(&format!("{} frames", stems.frames)), "{info}");
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1, "only the folder");
    // A second export to the same place is refused and leaves it alone.
    let again = write_stems(
        song,
        &setup,
        Format::Pcm24,
        "x",
        &folder,
        None,
        &mut |_, _| {},
    );
    assert!(again.is_err());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}
fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn a_late_solo_excluded_part_survives_and_all_wavs_align() {
    let dir = scratch("stems-late");
    let (mut song, setup) = fixture(&dir, 1);
    let value = serde_json::json!({
        "version": 3, "length": 16, "instruments": [null, null],
        "soloed": [true, false],
        "layers": [
            {"track": 0, "notes": [{"id":1,"midi":60,"beat":0,"duration":0.5,"velocity":0.8}]},
            {"track": 1, "notes": [{"id":2,"midi":72,"beat":12,"duration":1,"velocity":0.8}]}
        ]
    });
    song.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .unwrap()
        .into();
    song.fallback = Choice::Builtin(Instrument::Glass);
    assert!(song.music_beats() < 12.0);
    for format in [Format::Float32, Format::Pcm24] {
        let folder = dir.join(format!("{format:?}"));
        let stems = write_stems(
            song.clone(),
            &setup,
            format,
            "Late",
            &folder,
            None,
            &mut |_, _| {},
        )
        .unwrap();
        for path in walk(&folder)
            .into_iter()
            .filter(|p| p.extension().unwrap() == "wav")
        {
            let wav = read_wav(&path).unwrap();
            assert_eq!(wav.frames as u64, stems.frames);
            let late = &wav.samples[12 * RATE as usize..]; // stereo at 120 BPM
            assert_eq!(
                late.iter().any(|x| x.abs() > 1e-3),
                path.ends_with("02 Track 2.wav"),
                "{path:?}"
            );
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn audio_only_folder_keeps_the_recording_without_empty_midi_files() {
    let dir = scratch("stems-recording");
    let (mut song, setup) = fixture(&dir, 1);
    song.document.layers.retain(|l| l.audio.is_some());
    song.document.meter = note_core::signature::TimeSignature::new(3, 4);
    let folder = dir.join("Voice stems");
    assert!(document_midi(&song.document, song.tempo, &setup.instruments, "Voice").is_err());
    write_stems(
        song,
        &setup,
        Format::Pcm24,
        "Voice",
        &folder,
        None,
        &mut |_, _| {},
    )
    .unwrap();
    assert!(!folder.join("MIDI").exists());
    assert!(!folder.join("Voice.mid").exists());
    let info = fs::read_to_string(folder.join("info.txt")).unwrap();
    assert!(info.contains("audio only"), "{info}");
    // The song's own time signature, wherever it is said.
    assert!(info.contains("Time signature: 3/4") && info.contains("BPM and 3/4") && !info.contains("4/4"), "{info}");
    let wav = read_wav(&folder.join("As heard/02 Track 2.wav")).unwrap();
    assert!(wav.samples.iter().any(|x| x.abs() > 1e-3));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stopping_after_the_last_wav_discards_the_staged_folder() {
    let dir = scratch("stems-final-stop");
    let (song, setup) = one_note(&dir, 4, RATE);
    let folder = dir.join("Song stems");
    let stop: Stop = Arc::new(AtomicBool::new(false));
    let result = write_stems(
        song,
        &setup,
        Format::Pcm24,
        "Song",
        &folder,
        Some(stop.clone()),
        &mut |done, total| {
            if done == total {
                stop.store(true, Ordering::Release);
            }
        },
    );
    assert_eq!(result.unwrap_err(), STOPPED);
    assert!(fs::read_dir(&dir)
        .unwrap()
        .all(|entry| entry.unwrap().path().is_file()));
    fs::remove_dir_all(dir).unwrap();
}

/// A stopped export ends with [`STOPPED`] and leaves nothing behind.
#[test]
fn a_stopped_stems_export_leaves_nothing() {
    let dir = scratch("stems-stop");
    let (song, setup) = one_note(&dir, 4, RATE);
    let out = dir.join("out");
    fs::create_dir(&out).unwrap();
    let stop: Stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let result = write_stems(
        song,
        &setup,
        Format::Pcm24,
        "Song",
        &out.join("Song stems"),
        Some(stop),
        &mut |done, _| {
            if done == 1 {
                flag.store(true, Ordering::Release);
            }
        },
    );
    assert_eq!(result.unwrap_err(), STOPPED);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    fs::remove_dir_all(dir).unwrap();
}

/// The note at beat 1 lands on the same frame in its stem as in the mix:
/// one strip, no master rack, the limiter at rest, so the stem is the mix.
#[test]
fn a_note_at_beat_one_lands_on_the_same_frame_in_its_stem_and_the_mix() {
    let dir = scratch("stems-onset");
    let (song, setup) = one_note(&dir, 8, RATE);
    let (bounced, rendered) = mix(&song, &setup);
    assert_eq!(rendered.reduction_db, 0.0);
    let alone = stem(&song, &setup, Strip::Track(0), true, rendered.frames);
    let at = first_sound(&bounced).expect("the note sounds");
    assert!(at < (RATE / 100) as usize, "it starts the song: {at}");
    assert_eq!(first_sound(&alone), Some(at));
    assert!(bounced
        .iter()
        .zip(&alone)
        .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits)));
    fs::remove_dir_all(dir).unwrap();
}

/// With the master rack empty and the limiter at rest, the stems with
/// their space add up to the mix: the Electric piano through its attitude,
/// the audio takes through theirs, the drums, all in the song's plate.
/// What differs is float rounding: each stem feeds the plate (and the room
/// stage) on its own, and the mix their sum.
#[test]
fn the_stems_as_heard_add_up_to_the_mix() {
    let dir = scratch("stems-sum");
    let (mut song, setup) = fixture(&dir, 1);
    with_drums(&mut song);
    // The master fader down, so the limiter rests.
    let master = song.settings.mixer.strips().len() - 1;
    song.settings.mixer.set_strip(
        master,
        note_core::mixer::Strip {
            level: -12.0,
            ..note_core::mixer::Strip::defaults(true)
        },
    );
    let (bounced, rendered) = mix(&song, &setup);
    assert_eq!(rendered.reduction_db, 0.0, "the limiter rests");
    let mut sum = vec![[0.0f32; 2]; bounced.len()];
    for strip in strips(&song.document) {
        let part = stem(&song, &setup, strip, true, rendered.frames);
        assert!(peak(&part) > 1e-3, "{strip:?} sounds");
        for (s, x) in sum.iter_mut().zip(&part) {
            s[0] += x[0];
            s[1] += x[1];
        }
    }
    let worst = sum
        .iter()
        .zip(&bounced)
        .map(|(s, m)| (s[0] - m[0]).abs().max((s[1] - m[1]).abs()))
        .fold(0.0f32, f32::max);
    println!("stems against the mix: worst {worst:e}");
    assert!(worst < 1e-5, "{worst}");
    fs::remove_dir_all(dir).unwrap();
}

/// The dry stem of a track in the song's plate: it is not the stem as
/// heard, and once the note and its own release are over it is silent,
/// to the sample, while the stem as heard still rings.
#[test]
fn a_dry_stem_has_no_room_tail() {
    let dir = scratch("stems-dry");
    let (song, setup) = one_note(&dir, 8, RATE);
    let (_, rendered) = mix(&song, &setup);
    let heard = stem(&song, &setup, Strip::Track(0), true, rendered.frames);
    let dry = stem(&song, &setup, Strip::Track(0), false, rendered.frames);
    assert_ne!(heard, dry);
    // The note ends at 0.25 s and Glass's own release within half a
    // second after it (the dry stem measured: silent from 0.8 s). From
    // 1 s on, the dry stem is exactly silent while the plate still rings.
    let from = f64::from(RATE) as usize;
    assert!(
        heard.len() > from + f64::from(RATE) as usize / 2,
        "a ring-out"
    );
    let (heard_tail, dry_tail) = (peak(&heard[from..]), peak(&dry[from..]));
    println!("from 1 s: as heard {heard_tail:e}, dry {dry_tail:e}");
    assert_eq!(dry_tail, 0.0);
    assert!(heard_tail > 1e-3, "{heard_tail}");
    assert!(peak(&dry) > 0.01, "the note itself is there");
    fs::remove_dir_all(dir).unwrap();
}

/// The rate the stems are written at changes no timing: at 44.1 and
/// 48 kHz the song (beat 0 to the music's end) is as long to a frame, and
/// its note starts at the same time to a frame. The files' whole length
/// adds the ring-out, which ends where it falls under the bounce's silence
/// threshold: the plate at each rate crosses it at its own moment
/// (measured 32 ms apart here), so that part is bounded, not equal.
#[test]
fn stems_at_44_1_and_48_khz_keep_the_same_time() {
    let dir = scratch("stems-rates");
    let mut song_seconds = Vec::new();
    let mut onsets = Vec::new();
    let mut seconds = Vec::new();
    for rate in [44100, 48000] {
        let (song, setup) = one_note(&dir.join(rate.to_string()), 4, rate);
        let (_, rendered) = mix(&song, &setup);
        let folder = dir.join(format!("{rate} stems"));
        let stems = write_stems(
            song,
            &setup,
            Format::Float32,
            "Song",
            &folder,
            None,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(stems.frames, rendered.frames);
        for name in ["Mix.wav", "As heard/01 Track 1.wav", "Dry/01 Track 1.wav"] {
            let wav = read_wav(&folder.join(name)).unwrap();
            assert_eq!(
                (wav.rate, wav.frames as u64),
                (rate, stems.frames),
                "{name}"
            );
            let frames: Vec<[f32; 2]> = wav.samples.chunks(2).map(|c| [c[0], c[1]]).collect();
            onsets.push(first_sound(&frames).unwrap() as f64 / f64::from(rate));
        }
        song_seconds.push(rendered.song_frames as f64 / f64::from(rate));
        seconds.push(stems.frames as f64 / f64::from(rate));
    }
    println!("song {song_seconds:?} s, onsets {onsets:?} s, files {seconds:?} s");
    let frame = 1.0 / 44100.0;
    assert!(
        (song_seconds[0] - song_seconds[1]).abs() <= frame,
        "{song_seconds:?}"
    );
    for (a, b) in onsets[..3].iter().zip(&onsets[3..]) {
        assert!((a - b).abs() <= frame, "{onsets:?}");
    }
    assert!((seconds[0] - seconds[1]).abs() < 0.1, "{seconds:?}");
    fs::remove_dir_all(dir).unwrap();
}

/// Every track with a part gets a stem, muted or not; a track without one
/// gets none; the drums get one when they have a beat.
#[test]
fn every_strip_with_parts_gets_a_stem_muted_or_not() {
    let dir = scratch("stems-strips");
    let (mut song, _) = fixture(&dir, 1);
    song.document.muted[1] = true;
    song.document.soloed[0] = true;
    assert_eq!(strips(&song.document), [Strip::Track(0), Strip::Track(1)]);
    song.document.layers.retain(|l| l.track == 1.0);
    assert_eq!(strips(&song.document), [Strip::Track(1)]);
    with_drums(&mut song);
    assert_eq!(strips(&song.document), [Strip::Track(1), Strip::Drums]);
    song.document.drums = Some(Box::default());
    assert_eq!(strips(&song.document), [Strip::Track(1)]);
    fs::remove_dir_all(dir).unwrap();
}

/// A normal song's stems are 24-bit at their own level, byte for byte what
/// a 24-bit render of each writes. A hot song's would clip there, so the
/// whole set is float32: nothing is cut and no level moves.
#[test]
fn stems_over_full_scale_are_float_and_a_normal_songs_are_untouched() {
    use note_core::mixer::Strip as Fader;
    let dir = scratch("stems-headroom");
    let (mut song, setup) = fixture(&dir, 1);
    with_drums(&mut song);
    let write = |song: &Song, name: &str| {
        write_stems(song.clone(), &setup, Format::Pcm24, name, &dir.join(name), None, &mut |_, _| {}).unwrap()
    };
    let normal = write(&song, "normal");
    assert_eq!((normal.format, normal.raised), (Format::Pcm24, false));
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut wav = WavFile::new(&mut bytes, Format::Pcm24, setup.rate).unwrap();
    wav.write(&stem(&song, &setup, normal.strips[0], true, normal.frames)).unwrap();
    wav.finish().unwrap();
    let first = fs::read_dir(normal.folder.join("As heard")).unwrap().map(|e| e.unwrap().path()).min().unwrap();
    assert!(fs::read(&first).unwrap() == bytes.into_inner(), "a 24-bit stem is the 24-bit render");
    assert!(!fs::read_to_string(normal.folder.join("info.txt")).unwrap().contains("full scale"));

    // Each track far past full scale.
    for t in 0..2 {
        song.settings.mixer.set_strip(t, Fader { level: 6.0, low: 12.0, mid: 12.0, high: 12.0, ..Fader::defaults(false) });
    }
    let hot = write(&song, "hot");
    assert_eq!((hot.format, hot.raised), (Format::Float32, true));
    let mut files: Vec<_> = fs::read_dir(hot.folder.join("As heard")).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut loudest = 0.0f32;
    // Each stem against its own render: nothing was cut or turned down.
    for (file, strip) in files.iter().zip(&hot.strips) {
        let wav = read_wav(file).unwrap();
        let own = stem(&song, &setup, *strip, true, hot.frames);
        assert!(own.iter().enumerate().all(|(i, f)| wav.samples[2 * i] == f[0] && wav.samples[2 * i + 1] == f[1]));
        loudest = wav.samples.iter().fold(loudest, |m, s| m.max(s.abs()));
    }
    assert!(loudest > 1.0, "the song is hot: {loudest}");
    let info = fs::read_to_string(hot.folder.join("info.txt")).unwrap();
    assert!(info.contains("Bit depth: 32-bit float") && info.contains("nothing is clipped"), "{info}");
    let _ = fs::remove_dir_all(&dir);
}

/// Two tracks and drums sending to two shared channels (one of them holds
/// the whole mix back) as files that add up to the mix, with a track or a
/// channel soloed or muted too.
#[test]
fn shared_channels_are_stems_and_the_set_still_adds_up() {
    use note_core::loop_format::{RackStrip, SharedControl, SharedEdit};
    let dir = scratch("stems-shared");
    let (mut song, setup) = fixture(&dir, 1);
    with_drums(&mut song);
    // Quiet enough for the mix's limiter to rest.
    for t in 0..2 {
        let strip = note_core::mixer::Strip { level: -18.0, ..song.settings.mixer.strips()[t] };
        song.settings.mixer.set_strip(t, strip);
    }
    song.document.drums.as_mut().unwrap().strip.level = -18.0;
    song.document.version = note_core::loop_format::SHARED_VERSION;
    let racks = song.document.racks.get_or_insert_with(Default::default);
    let send = |id, strip, value| SharedEdit::Send { id, strip, value };
    for edit in [
        SharedEdit::Add,
        SharedEdit::Add,
        SharedEdit::Add,
        SharedEdit::Rename { id: 2, name: "Drums".into() },
        SharedEdit::Set { id: 1, control: SharedControl::Pan, value: -0.4 },
        send(1, RackStrip::Track(0), 0.6),
        send(1, RackStrip::Drums, 0.4),
        send(2, RackStrip::Track(1), 0.8),
        send(2, RackStrip::Track(0), 0.3),
    ] {
        assert!(racks.edit_shared(&edit, 2), "{edit:?}");
    }
    for (id, kind) in [(1, "delay"), (2, "limiter")] {
        let mut unit = note_instrument::rack::new_unit(kind, std::iter::empty()).unwrap();
        if let Some(mix) = unit.values.get_mut("mix") {
            *mix = 1.0;
        }
        let unit = note_core::loop_format::RackUnit {
            kind: unit.kind,
            id: unit.id,
            on: true,
            options: unit.options,
            values: unit.values,
        };
        let rack = note_core::loop_format::Rack { units: vec![unit], ..Default::default() };
        racks.set(RackStrip::Shared(id), Some(rack), 2);
    }
    type Change = fn(&mut note_core::looper::Document);
    let cases: [(&str, Change, &[&str]); 4] = [
        ("plain", |_| {}, &[]),
        ("a soloed track", |d| d.soloed[0] = true, &["02 Track 2", "Drums"]),
        ("a soloed channel", |d| d.racks.as_mut().unwrap().shared[0].solo = true, &["01 Track 1", "02 Track 2", "Drums", "Drums (Shared 2)"]),
        ("a muted channel", |d| d.racks.as_mut().unwrap().shared[1].mute = true, &["Drums (Shared 2)"]),
    ];
    for (name, change, silent) in cases {
        let mut song = song.clone();
        change(&mut song.document);
        let folder = dir.join(format!("{name} stems"));
        let mut renders = 0;
        let stems = write_stems(song, &setup, Format::Float32, name, &folder, None, &mut |_, total| renders = total).unwrap();
        // (The third channel has nothing sent to it: no file.)
        let all = [Strip::Track(0), Strip::Track(1), Strip::Drums, Strip::Shared(1), Strip::Shared(2)];
        assert_eq!(stems.strips, all);
        assert_eq!(renders, 9);
        let info = fs::read_to_string(folder.join("info.txt")).unwrap();
        let mut left = read_wav(&folder.join("Mix.wav")).unwrap().samples;
        let loud = left.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(loud > 0.02, "{name}: {loud}");
        for file in ["01 Track 1", "02 Track 2", "Drums", "Shared 1", "Drums (Shared 2)"] {
            let wav = read_wav(&folder.join(format!("As heard/{file}.wav"))).unwrap();
            let peak = wav.samples.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 1e-3, "{name}: {file} sounds ({peak})");
            let out = silent.contains(&file);
            assert_eq!(info.contains(&format!("Muted in the reference mix: {file}.wav")), out, "{name}: {info}");
            if !out {
                left.iter_mut().zip(&wav.samples).for_each(|(a, b)| *a -= b);
            }
        }
        let rest = left.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(rest < loud * 1e-4, "{name}: {rest} of {loud} is missing");
        assert!(!folder.join("Dry/Shared 1.wav").exists());
        fs::remove_dir_all(folder).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}
