//! The bounce against a simulated real-time play of the same song (bit for
//! bit), its determinism, its files (float exact, 24-bit dither as
//! `note-wav.ts` dithers, atomic), its speed, and the MIDI export.
use super::*;
use crate::audio_input::{read_wav, WavWriter};
use crate::control::{audio_tracks::take_path, Choice, Host, Instrument, Instruments};
use crate::library;
use crate::render::Renderer;
use note_core::loop_format;
use note_core::looper::{self, Command};
use note_core::music_settings::MusicSettings;
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const RATE: u32 = 48000;
pub(super) const TEMPO: f64 = 120.0;

pub(super) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-bounce-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}
/// A take: decaying tone bursts, one per beat at 120 BPM, `beats` long.
fn take(dir: &Path, id: &str, channels: u16, hz: f64, beats: usize) {
    let frames = beats * RATE as usize / 2;
    let mut samples = Vec::with_capacity(frames * channels as usize);
    for i in 0..frames {
        let t = (i % (RATE as usize / 2)) as f64 / f64::from(RATE);
        let x = (0.4 * (-6.0 * t).exp() * (std::f64::consts::TAU * hz * t).sin()) as f32;
        for c in 0..channels {
            samples.push(if c == 0 { x } else { x * 0.7 });
        }
    }
    let mut w = WavWriter::create(&take_path(dir, id), RATE, channels).unwrap();
    w.write_frames(&samples).unwrap();
    w.finish().unwrap();
}
/// The app's set with the suite's Electric piano installed (as the
/// library installs it in the session).
fn instruments() -> Instruments {
    let set = Instruments::new();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive_with_instruments(port, RATE, None, set.clone()).unwrap();
    let id = "note-electric-piano";
    let prepared = library::load_bundled(id, note_instrument::suite(id).unwrap(), RATE).unwrap();
    host.put_library(prepared).unwrap();
    assert!(set.has(id));
    set
}
pub(super) fn settings() -> MusicSettings {
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    Host::interactive(port, RATE, None)
        .unwrap()
        .music_settings()
}
/// `bars` of 4/4: the Electric piano on track 1 (a chord every bar and a
/// line), two audio takes on track 2 (mono, then stereo), a worn-cassette
/// attitude on track 1, warm-tube-studio on track 2, a plate for the room.
pub(super) fn fixture(dir: &Path, bars: usize) -> (Song, Setup) {
    let beats = bars * 4;
    let half = beats / 2;
    take(dir, "take-1", 1, 330.0, half);
    take(dir, "take-2", 2, 495.0, half);
    let mut notes = Vec::new();
    let mut id = 1;
    for bar in 0..bars {
        for (k, midi) in [48, 55, 60, 64].iter().enumerate() {
            notes.push(json!({"id":id,"midi":midi,"beat":bar * 4,"duration":3.5,"velocity":0.5 + 0.1 * k as f64}));
            id += 1;
        }
        for step in 0..4 {
            notes.push(json!({"id":id,"midi":72 + (bar + step) % 7,"beat":bar as f64 * 4.0 + step as f64 + 0.5,"duration":0.4,"velocity":0.8}));
            id += 1;
        }
    }
    let value = json!({
        "version": 3, "length": beats,
        "instruments": ["note-electric-piano", null],
        "kinds": ["midi", "audio"],
        "layers": [
            {"track": 0, "notes": notes},
            {"track": 1, "notes": [], "span": [0, half], "audio": {"id": "take-1", "at": 0}},
            {"track": 1, "notes": [], "span": [half, beats], "audio": {"id": "take-2", "at": half}}
        ],
        "sound": {
            "environment": {"character": "seventies-plate", "axes": [0.5, 0.5]},
            "tracks": [
                {"attitude": {"character": "worn-cassette", "axes": [0.4, 0.6]}},
                {"attitude": {"character": "warm-tube-studio", "axes": [0.5, 0.5]}}
            ]
        }
    });
    let document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid fixture")
        .into();
    (
        Song {
            document,
            tempo: TEMPO,
            settings: settings(),
            range: None,
            fallback: Choice::Builtin(Instrument::Glass),
        },
        Setup {
            rate: RATE,
            instruments: instruments(),
            library: None,
            takes: Some(dir.to_path_buf()),
            clip_budget: None,
        },
    )
}
pub(super) fn bounce(song: &Song, setup: &Setup) -> (Vec<[f32; 2]>, Rendered) {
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
    assert_eq!(out.len() as u64, rendered.frames);
    (out, rendered)
}
pub(super) fn rms(frames: &[[f32; 2]]) -> f64 {
    (frames
        .iter()
        .map(|f| f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2))
        .sum::<f64>()
        / (2 * frames.len().max(1)) as f64)
        .sqrt()
}

/// The null test. A real-time play: the same song prepared in its own
/// renderer and host, driven like the device does (512-frame callbacks,
/// the host pumped after each), Play pressed, the renderer's `pre_master`
/// capture read. The bounce (larger pulls, fewer pumps) must equal that
/// capture from beat 0 to the end of its tail, bit for bit.
#[test]
fn bounce_equals_a_real_time_play() {
    let dir = scratch("null");
    let (song, setup) = fixture(&dir, 8);
    let (bounced, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, (32.0 * 0.5 * f64::from(RATE)) as u64);
    assert!(rendered.frames > rendered.song_frames, "a tail follows");
    assert!(rendered.frames < rendered.song_frames + (TAIL_CAP_SECONDS * f64::from(RATE)) as u64);

    // The real-time play presses Play the way the session does (the
    // command, then the session loop's pump) and finds beat 0 from what
    // the Looper scheduled: its first note, after the mixer's latency.
    let mut live = Bounce::prepare(song.clone(), &setup).unwrap();
    live.preroll(512).unwrap();
    let pressed = live.frame;
    live.host.loop_command(Command::Play).unwrap();
    live.host.pump(pressed as f64 / f64::from(RATE)).unwrap();
    let mut heard = Vec::new();
    let mut observed = pressed;
    let mut start = None;
    while start.is_none_or(|s| observed < s + bounced.len() as u64) {
        let frames = live.pull(512).unwrap();
        start = start.or_else(|| {
            let when = live
                .host
                .events
                .iter()
                .find(|e| e["kind"] == "loop-note-on")?["when"]
                .as_f64()?;
            let latency = live
                .host
                .port
                .shared
                .monitor_latency
                .load(Ordering::Acquire);
            Some((when * f64::from(RATE)).round() as u64 + latency)
        });
        heard.extend(frames);
        observed = pressed + heard.len() as u64;
    }
    let start = (start.unwrap() - pressed) as usize;
    let heard = &heard[start..start + bounced.len()];
    let first = heard
        .iter()
        .zip(&bounced)
        .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
    assert_eq!(first, None, "the bounce differs from the real-time play");

    // The music is all there: notes from beat 0 (the chords), each take in
    // its half, then a tail under the threshold at the end.
    let beat = RATE as usize / 2;
    assert!(rms(&bounced[..beat]) > 1e-3, "beat 0 is not silent");
    let song = rendered.song_frames as usize;
    for half in [&bounced[..song / 2], &bounced[song / 2..song]] {
        assert!(rms(half) > 1e-3);
    }
    let last = bounced.last().unwrap();
    assert!(last[0].abs().max(last[1].abs()) > 10f32.powf(SILENCE_DBFS as f32 / 20.0));
    println!(
        "null test: {} frames ({} song + {} tail) equal bit for bit; peak {:.3}",
        rendered.frames,
        rendered.song_frames,
        rendered.frames - rendered.song_frames,
        rendered.peak
    );
    fs::remove_dir_all(dir).unwrap();
}

/// [`fixture`] with a drum machine: a kick, a backbeat snare, closed hats
/// with ratchets and a choking open hat, swing, probability and accents.
pub(super) fn with_drums(song: &mut Song) {
    use note_core::drum_machine::{DrumEdit, DrumMachine, PatternChange, StepChange};
    let mut m = DrumMachine::default();
    let paint = |m: &mut DrumMachine, voice: u8, steps: Vec<u8>| {
        m.apply(&DrumEdit::Paint {
            pattern: 0,
            voice,
            steps,
            on: true,
            velocity: None,
        })
        .unwrap();
    };
    paint(&mut m, 0, vec![0, 6, 8, 11]);
    paint(&mut m, 2, vec![4, 12]);
    paint(&mut m, 4, (0..16).step_by(2).collect());
    paint(&mut m, 5, vec![7, 15]);
    m.apply(&DrumEdit::SetSteps {
        pattern: 0,
        voice: 4,
        steps: vec![6, 14],
        change: StepChange {
            ratchet: Some(3.0),
            probability: Some(60.0),
            ..StepChange::default()
        },
    })
    .unwrap();
    m.apply(&DrumEdit::SetAccent {
        pattern: 0,
        step: 4,
        on: true,
    })
    .unwrap();
    m.apply(&DrumEdit::SetPattern {
        pattern: 0,
        change: PatternChange {
            swing: Some(58.0),
            ..PatternChange::default()
        },
    })
    .unwrap();
    song.document.drums = Some(Box::new(m));
}

/// Recorded pads on the song's drums: a decaying 100 Hz kick (with a tune
/// lock on its step 8) and a noisy open hat, imported into the session's
/// sample store under `dir`.
fn with_samples(song: &mut Song, dir: &Path) {
    use note_core::drum_machine::{DrumEdit, LockParam, PadSample};
    let store = dir.join(crate::drum_sample::SAMPLES_DIR);
    let write = |name: &str, f: &mut dyn FnMut(f64) -> f64, seconds: f64| {
        let audio = crate::drum_sample::Audio {
            rate: 44100,
            planes: vec![(0..(seconds * 44100.0) as usize)
                .map(|i| f(i as f64 / 44100.0) as f32)
                .collect()],
        };
        let path = dir.join(name);
        fs::write(&path, crate::drum_sample::encode(&audio)).unwrap();
        let imported = crate::drum_sample::import(&path, &store, RATE).unwrap();
        PadSample::new(&imported.hash, &imported.name).unwrap()
    };
    let kick = write(
        "Kick.wav",
        &mut |t| 0.9 * (-t * 9.0).exp() * (std::f64::consts::TAU * 100.0 * t).sin(),
        0.6,
    );
    let mut seed = 0x1234_5678u32;
    let hat = write(
        "Open hat.wav",
        &mut |t| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            0.4 * (-t * 3.0).exp() * (f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0)
        },
        1.0,
    );
    let m = song.document.drums.as_mut().unwrap();
    for (voice, sample) in [(0, kick), (5, hat)] {
        m.apply(&DrumEdit::SetSample {
            voice,
            sample: Some(sample),
        })
        .unwrap();
    }
    m.apply(&DrumEdit::SetLock {
        pattern: 0,
        voice: 0,
        steps: vec![8],
        param: LockParam::Tune,
        value: Some(-7.0),
    })
    .unwrap();
    assert!(m.uses_samples());
}

/// Play `song` in real time (the null test's way) and check it equals
/// `bounced` bit for bit: the number of drum hits it played.
pub(super) fn drums_play_as_bounced(song: &Song, setup: &Setup, bounced: &[[f32; 2]]) -> usize {
    let mut live = Bounce::prepare(song.clone(), setup).unwrap();
    live.preroll(512).unwrap();
    let pressed = live.frame;
    live.host.loop_command(Command::Play).unwrap();
    live.host.pump(pressed as f64 / f64::from(RATE)).unwrap();
    let mut heard = Vec::new();
    let mut observed = pressed;
    let mut start = None;
    while start.is_none_or(|s| observed < s + bounced.len() as u64) {
        let frames = live.pull(512).unwrap();
        start = start.or_else(|| {
            let when = live
                .host
                .events
                .iter()
                .find(|e| e["kind"] == "loop-note-on")?["when"]
                .as_f64()?;
            let latency = live.host.port.shared.monitor_latency.load(Ordering::Acquire);
            Some((when * f64::from(RATE)).round() as u64 + latency)
        });
        heard.extend(frames);
        observed = pressed + heard.len() as u64;
    }
    let hits = live
        .host
        .events
        .iter()
        .filter(|e| e["kind"] == "loop-hit")
        .count();
    let start = (start.unwrap() - pressed) as usize;
    let heard = &heard[start..start + bounced.len()];
    let first = heard
        .iter()
        .zip(bounced)
        .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
    assert_eq!(first, None, "the bounce with drums differs from the real-time play");
    hits
}

/// The null test with drums: the kit's hits (swing, ratchets, chokes,
/// probability, the per-hit noise seed) bounce bit for bit as a real-time
/// play hears them, alongside the notes and takes.
#[test]
fn a_song_with_drums_bounces_as_a_real_time_play() {
    let dir = scratch("drums");
    let (mut song, setup) = fixture(&dir, 4);
    let (plain, _) = bounce(&song, &setup);
    with_drums(&mut song);
    let (bounced, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, (16.0 * 0.5 * f64::from(RATE)) as u64);
    let hits = drums_play_as_bounced(&song, &setup, &bounced);
    // The drums are in it: it differs from the same song without them.
    assert!(hits > 40, "the drums were hit: {hits}");
    let n = plain.len().min(bounced.len());
    let diff = rms(
        &plain[..n]
            .iter()
            .zip(&bounced[..n])
            .map(|(a, b)| [a[0] - b[0], a[1] - b[1]])
            .collect::<Vec<_>>(),
    );
    assert!(diff > 1e-3, "the drums sound in the bounce: {diff}");
    // And a drums-only song bounces (no notes, no takes).
    let mut drums = song.clone();
    drums.document.layers.clear();
    let (only, rendered) = bounce(&drums, &setup);
    assert_eq!(rendered.song_frames, (16.0 * 0.5 * f64::from(RATE)) as u64);
    assert!(rms(&only[..RATE as usize / 2]) > 1e-3, "beat 0 has the kick");
    println!("drums null test: {} frames equal, {hits} hits, {diff:.4} rms from the plain song", bounced.len());
    // Sampled pads (the sampler): a recorded kick with a tune lock on one
    // step, and a recorded open hat the kit's closed hat chokes, bounce
    // bit for bit as a real-time play too.
    let mut sampled = song.clone();
    with_samples(&mut sampled, &dir);
    let (bounced_sampled, _) = bounce(&sampled, &setup);
    let hits = drums_play_as_bounced(&sampled, &setup, &bounced_sampled);
    assert!(hits > 40, "the drums were hit: {hits}");
    let n = bounced.len().min(bounced_sampled.len());
    let diff = rms(
        &bounced[..n]
            .iter()
            .zip(&bounced_sampled[..n])
            .map(|(a, b)| [a[0] - b[0], a[1] - b[1]])
            .collect::<Vec<_>>(),
    );
    assert!(diff > 1e-3, "the samples sound in the bounce: {diff}");
    println!("sampled drums null test: {} frames equal, {diff:.4} rms from the kit's", bounced_sampled.len());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn metronome_volume_cannot_change_exported_audio() {
    let dir = scratch("metronome-volume");
    let (mut song, setup) = fixture(&dir, 1);
    song.settings.metronome_volume = 0;
    let (plain, _) = bounce(&song, &setup);
    assert!(rms(&plain) > 1e-3);

    // Even if a click is explicitly enabled in the export host, its
    // monitor-only signal must never reach the samples sent to the encoder.
    song.settings.metronome_volume = 100;
    let mut clicked = Bounce::prepare(song, &setup).unwrap();
    clicked.host.click_command(note_core::click_controller::Command::Set(true)).unwrap();
    let click = clicked.host.snapshot().click;
    assert!(click.enabled);
    assert_eq!(click.volume, 100);
    let mut exported = Vec::new();
    clicked.render(
        &mut |frames| {
            exported.extend_from_slice(frames);
            Ok(())
        },
        &mut |_| {},
    ).unwrap();
    assert!(same_bytes(&plain, &exported));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_same_song_bounces_the_same_bytes_and_the_takes_folder_is_untouched() {
    let dir = scratch("again");
    let (song, setup) = fixture(&dir, 2);
    let before: Vec<_> = {
        let mut names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let (a, _) = bounce(&song, &setup);
    let (b, _) = bounce(&song, &setup);
    assert!(
        a.len() == b.len()
            && a.iter()
                .zip(&b)
                .all(|(x, y)| x.map(f32::to_bits) == y.map(f32::to_bits))
    );
    let mut after: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    after.sort();
    assert_eq!(before, after, "the bounce wrote nothing beside the takes");
    // Its own folder of links is gone with it.
    let links = super::takes::Links::new(&dir, &song.document, song.tempo).unwrap();
    let private = links.dir.clone();
    assert!(private.join("take-1.wav").exists());
    drop(links);
    assert!(!private.exists() && dir.join("take-1.wav").is_file());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_files_hold_the_render_float_exactly_and_24_bit_with_tpdf_dither() {
    let dir = scratch("files");
    let (song, setup) = fixture(&dir, 2);
    let (bounced, _) = bounce(&song, &setup);
    let float = dir.join("song.wav");
    let rendered = write_wav(song.clone(), &setup, Format::Float32, &float, &mut |_| {}).unwrap();
    assert_eq!(rendered.frames as usize, bounced.len());
    let wav = read_wav(&float).unwrap();
    assert_eq!(
        (wav.rate, wav.channels, wav.frames),
        (RATE, 2, bounced.len())
    );
    assert!(wav
        .samples
        .iter()
        .zip(bounced.iter().flatten())
        .all(|(a, b)| a.to_bits() == b.to_bits()));

    let fixed = dir.join("song-24.wav");
    write_wav(song, &setup, Format::Pcm24, &fixed, &mut |_| {}).unwrap();
    let bytes = fs::read(&fixed).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 24);
    assert_eq!(bytes.len(), 44 + bounced.len() * 6);
    // The error against the float render, in LSBs: TPDF (variance 1/6) plus
    // rounding (1/12) has mean 0 and standard deviation 1/2, and never
    // exceeds 1.5 LSB.
    let (mut n, mut sum, mut square, mut worst) = (0f64, 0f64, 0f64, 0f64);
    for (chunk, x) in bytes[44..].chunks_exact(3).zip(bounced.iter().flatten()) {
        let v = i32::from_le_bytes([0, chunk[0], chunk[1], chunk[2]]) >> 8;
        let e = f64::from(v) - f64::from(x.clamp(-1.0, 1.0)) * 8388607.0;
        n += 1.0;
        sum += e;
        square += e * e;
        worst = worst.max(e.abs());
    }
    let mean = sum / n;
    let sd = (square / n - mean * mean).sqrt();
    println!(
        "24-bit dither: mean {mean:+.4} LSB, sd {sd:.4} LSB, worst {worst:.3} LSB over {n} samples"
    );
    assert!(mean.abs() < 0.01, "{mean}");
    assert!((sd - 0.5).abs() < 0.01, "{sd}");
    assert!(worst <= 1.5);
    assert_eq!(read_wav(&fixed).unwrap().frames, bounced.len());
    fs::remove_dir_all(dir).unwrap();
}

/// The website's encoder (`src/record/note-wav.ts`, run in Node) gives
/// these for the same inputs from a fresh generator.
#[test]
fn dither_is_note_wav_ts_bit_for_bit() {
    let mut d = Dither::new();
    let uniforms: Vec<f64> = (0..4).map(|_| d.next()).collect();
    assert_eq!(
        uniforms,
        [
            0.16597263514995575,
            0.4373472696170211,
            0.045448090648278594,
            0.9954539951868355
        ]
    );
    let mut d = Dither::new();
    let q: Vec<u32> = [0.0, 0.5, -0.25, 1.5, -1.0, 1e-7, 0.123456, f32::NAN]
        .iter()
        .map(|x| d.quantize(*x) as u32 & 0xff_ffff)
        .collect();
    assert_eq!(q, [0, 4194303, 14680065, 8388606, 8388609, 1, 1035624, 0]);
}

#[test]
fn a_failed_or_refused_publish_leaves_the_destination_as_it_was() {
    let dir = scratch("publish");
    let path = dir.join("song.mid");
    publish_bytes(&path, b"first").unwrap();
    let failed: Result<()> = publish(&path, |mut file| {
        file.write_all(b"half").unwrap();
        Err("stopped".into())
    });
    assert!(failed.is_err());
    assert_eq!(fs::read(&path).unwrap(), b"first");
    assert!(publish_bytes(&dir, b"a folder").is_err());
    #[cfg(unix)]
    {
        let link = dir.join("link.mid");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(publish_bytes(&link, b"through a link").is_err());
    }
    publish_bytes(&path, b"second").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"second");
    assert!(!fs::read_dir(&dir).unwrap().any(|f| f
        .unwrap()
        .file_name()
        .to_string_lossy()
        .ends_with(".tmp")));
    fs::remove_dir_all(dir).unwrap();
}

/// The song loaded in a host as the session holds it, for the session-side
/// checks: export refused while it records, and the MIDI file.
fn session(song: &Song, dir: &Path) -> (Renderer, Host) {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let tracks = renderer.take_tracks().unwrap();
    let set = instruments();
    let mut host = Host::interactive_with_instruments(port, RATE, None, set).unwrap();
    host.attach_audio_tracks(tracks).unwrap();
    host.set_audio_directory(dir.to_path_buf()).unwrap();
    host.loop_command(Command::Load(song.document.clone(), String::new()))
        .unwrap();
    host.set_loop_tempo(song.tempo).unwrap();
    (renderer, host)
}

#[test]
fn midi_has_one_track_per_note_track_with_the_documents_notes() {
    let dir = scratch("midi");
    let (song, setup) = fixture(&dir, 2);
    let (_renderer, host) = session(&song, &dir);
    let view = host.snapshot().looper.unwrap();
    let bytes = song_midi(&view, &setup.instruments, "My song").unwrap();
    // A song that is not open: the same file from its saved document.
    assert_eq!(
        document_midi(&song.document, song.tempo, &setup.instruments, "My song").unwrap(),
        bytes
    );
    // A tempo track and Track 1 only: Track 2 is audio.
    assert_eq!(&bytes[..12], b"MThd\0\0\0\x06\0\x01\0\x02");
    assert!(bytes
        .windows(25)
        .any(|b| b == "Track 1 · Electric piano".as_bytes()));
    assert!(bytes.windows(7).any(|b| b == b"My song"));
    let imported = note_core::midi_import::parse(&bytes).unwrap();
    let mut on: Vec<(f64, f64)> = imported
        .score
        .events
        .iter()
        .filter(|e| e.on)
        .map(|e| (e.beat, e.midi))
        .collect();
    let mut want: Vec<(f64, f64)> = song.document.layers[0]
        .notes
        .iter()
        .map(|n| (n.beat, n.midi))
        .collect();
    on.sort_by(|a, b| a.partial_cmp(b).unwrap());
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(on, want);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn midi_export_adds_the_drums_as_a_general_midi_channel_ten_track() {
    let dir = scratch("midi-drums");
    let (mut song, setup) = fixture(&dir, 2);
    with_drums(&mut song);
    let bytes = document_midi(&song.document, song.tempo, &setup.instruments, "Beat").unwrap();
    // A tempo track, Track 1 and the drums.
    assert_eq!(&bytes[..12], b"MThd\0\0\0\x06\0\x01\0\x03");
    let name = "Drums · Basement".as_bytes();
    assert!(bytes.windows(name.len()).any(|b| b == name));
    // The kick's first hit, on channel 10 at the default velocity.
    assert!(bytes.windows(3).any(|b| b == [0x99, 36, 102]));
    // The notes import as before: the importer leaves channel 10 out.
    let imported = note_core::midi_import::parse(&bytes).unwrap();
    assert!(imported.score.events.iter().all(|e| e.midi >= 48.0));
    // A drums-only song exports its drums.
    let mut drums = song.document.clone();
    drums.layers.clear();
    let only = document_midi(&drums, song.tempo, &setup.instruments, "Beat").unwrap();
    assert!(only.windows(3).any(|b| b == [0x99, 36, 102]));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn export_is_refused_while_the_song_records_or_is_empty() {
    let dir = scratch("refuse");
    let (song, _) = fixture(&dir, 2);
    let (_renderer, mut host) = session(&song, &dir);
    let view = host.snapshot().looper.unwrap();
    let settings = host.music_settings();
    assert!(
        Song::from_session(&view, settings.clone(), Choice::Builtin(Instrument::Glass)).is_ok()
    );
    host.loop_command(Command::Arm(0.0)).unwrap();
    host.loop_command(Command::Record).unwrap();
    let view = host.snapshot().looper.unwrap();
    assert!(recording(&view));
    let refused = Song::from_session(&view, settings.clone(), Choice::Builtin(Instrument::Glass));
    assert_eq!(refused.unwrap_err(), "Stop recording before exporting.");
    let (_r, empty) = {
        let (r, port) = Renderer::new(RATE).unwrap();
        (r, Host::interactive(port, RATE, None).unwrap())
    };
    let view = empty.snapshot().looper.unwrap();
    assert!(Song::from_session(&view, settings, Choice::Builtin(Instrument::Glass)).is_err());
    fs::remove_dir_all(dir).unwrap();
}

/// A three-minute song (90 bars at 120 BPM: the Electric piano, two
/// takes, two attitudes and a plate) bounces several times faster than
/// real time in a release build; the speed is printed. The bounce costs
/// what the live callback costs for the same song: it is the same DSP.
#[test]
fn a_three_minute_song_bounces_faster_than_real_time() {
    let dir = scratch("speed");
    let (song, setup) = fixture(&dir, 90);
    let started = Instant::now();
    let path = dir.join("three-minutes.wav");
    let rendered = write_wav(song, &setup, Format::Pcm24, &path, &mut |_| {}).unwrap();
    let seconds = started.elapsed().as_secs_f64();
    println!(
        "bounced {:.1} s of song ({:.1} s with its tail) in {seconds:.2} s: {:.1}x real time",
        rendered.song_frames as f64 / f64::from(RATE),
        rendered.seconds(),
        rendered.seconds() / seconds
    );
    assert!(rendered.song_frames as f64 / f64::from(RATE) >= 180.0);
    if !cfg!(debug_assertions) {
        assert!(rendered.seconds() / seconds > 3.0, "{seconds:.2} s");
    }
    fs::remove_dir_all(dir).unwrap();
}

// ---- Missing takes (rec/fixes2): the bounce plays a take whose file is
// gone as silence, as the live session does, and says so; an alternative
// the song does not play never matters.

/// The fixture with take-2 as the playing take of a group whose other take
/// (take-9) is an alternative the song does not play.
fn with_alternative(song: &Song) -> Song {
    let mut value = serde_json::to_value(&song.document).unwrap();
    let layers = value["layers"].as_array_mut().unwrap();
    let mut alternative = layers[2].clone();
    alternative["audio"]["id"] = json!("take-9");
    for (layer, take, active) in [(&mut alternative, 1, false), (&mut layers[2], 2, true)] {
        layer["group"] = json!(1);
        layer["take"] = json!(take);
        layer["active"] = json!(active);
    }
    layers.insert(2, alternative);
    let document: looper::Document =
        note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
            .expect("a valid song")
            .into();
    assert_eq!(document.layers.len(), 4);
    Song {
        document,
        ..song.clone()
    }
}
fn same_bytes(a: &[[f32; 2]], b: &[[f32; 2]]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.map(f32::to_bits) == y.map(f32::to_bits))
}

#[test]
fn an_alternative_take_whose_file_is_gone_does_not_stop_the_bounce() {
    let dir = scratch("alternative");
    let (song, setup) = fixture(&dir, 2);
    let song = with_alternative(&song);
    assert!(!take_path(&dir, "take-9").exists());
    let bounced = Bounce::prepare(song.clone(), &setup);
    assert!(bounced.is_ok(), "{:?}", bounced.err());
    assert!(
        bounced.unwrap().missing().is_empty(),
        "only played takes count"
    );
    let (_, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.missing_takes, 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_playing_take_whose_file_is_gone_bounces_as_silence() {
    let dir = scratch("missing");
    let (song, setup) = fixture(&dir, 2);
    fs::remove_file(take_path(&dir, "take-2")).unwrap();
    let prepared = Bounce::prepare(song.clone(), &setup);
    assert!(prepared.is_ok(), "{:?}", prepared.err());
    assert_eq!(prepared.unwrap().missing(), ["take-2"]);
    let (missing, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.missing_takes, 1, "the receipt says so");
    // The same as the song without that take's layer, bit for bit.
    let mut without = song.clone();
    without
        .document
        .layers
        .retain(|l| l.audio.as_ref().is_none_or(|a| a.id != "take-2"));
    let (silent, rendered) = bounce(&without, &setup);
    assert_eq!(rendered.missing_takes, 0);
    assert!(same_bytes(&missing, &silent), "the missing take is silence");
    fs::remove_dir_all(dir).unwrap();
}

// ---- Room for the takes (rec/fixes2): the bounce holds its takes within
// what the live session's budget leaves, and a song whose takes do not fit
// is refused at once, in words, not after a minute's wait.
#[test]
fn a_song_whose_takes_do_not_fit_is_refused_at_once() {
    let dir = scratch("no-room");
    let (song, mut setup) = fixture(&dir, 2);
    // Room for its mono take (2 s, 384 kB), not the stereo one as well.
    setup.clip_budget = Some(2 * RATE as usize * 4 + 100_000);
    let started = Instant::now();
    let refused = Bounce::prepare(song, &setup).err();
    let seconds = started.elapsed().as_secs_f64();
    assert!(seconds < 10.0, "refused after {seconds:.1} s: {refused:?}");
    let refused = refused.expect("refused");
    assert!(refused.contains("memory"), "{refused}");
    assert!(!refused.contains("timed out"), "{refused}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_bounce_loads_only_the_takes_the_song_plays() {
    let dir = scratch("playing-only");
    let (song, setup) = fixture(&dir, 2);
    let song = with_alternative(&song);
    take(&dir, "take-9", 2, 600.0, 4);
    let prepared = Bounce::prepare(song, &setup).unwrap();
    let audio = prepared.host.audio_snapshot().unwrap();
    let loaded: Vec<&str> = audio
        .takes
        .iter()
        .filter(|t| t.loaded)
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(
        loaded,
        ["take-1", "take-2"],
        "the alternative stays on disk"
    );
    drop(prepared);
    fs::remove_dir_all(dir).unwrap();
}

// ---- Arrangement: a live loop
// bounces as its repeats, and the MIDI file holds what the song plays.
/// `fixture`'s setup and takes (take-1: two beats, mono) with `layers` as
/// the song.
fn arranged(dir: &Path, length: f64, layers: serde_json::Value) -> (Song, Setup) {
    let (song, setup) = fixture(dir, 1);
    (rearranged(&song, length, layers), setup)
}
/// `song` with `layers` instead.
fn rearranged(song: &Song, length: f64, layers: serde_json::Value) -> Song {
    let mut song = song.clone();
    let value = json!({"version":3,"length":length,"kinds":["midi","audio"],
        "instruments":["note-electric-piano",null],"layers":layers});
    song.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid song")
        .into();
    song
}

#[test]
fn a_looped_audio_part_bounces_as_its_repeats_written_out() {
    let dir = scratch("looped-audio");
    let (looped, setup) = arranged(
        &dir,
        8.0,
        json!([{"track":1,"notes":[],"span":[0,2],"loopEnd":8,"audio":{"id":"take-1","at":0}}]),
    );
    // The same take as four parts butted end to end.
    let written = rearranged(
        &looped,
        8.0,
        json!((0..4)
            .map(|k| json!({"track":1,"notes":[],"span":[2 * k, 2 * k + 2],
            "audio":{"id":"take-1","at":2 * k}}))
            .collect::<Vec<_>>()),
    );
    let (a, rendered) = bounce(&looped, &setup);
    let (b, _) = bounce(&written, &setup);
    assert!(same_bytes(&a, &b), "a loop is its repeats, bit for bit");
    // The song runs the loop's whole length, and every repeat sounds as the
    // part does: one voice at a time, never two over a seam.
    let window = (RATE as usize) as u64; // two beats at 120 BPM
    assert_eq!(rendered.song_frames, 4 * window);
    let level: Vec<f64> = (0..4)
        .map(|k| rms(&a[(k * window) as usize..((k + 1) * window) as usize]))
        .collect();
    // (The first window is a touch louder while the room and the track's
    // chain settle; a doubled voice would be twice as loud.)
    assert!(level[0] > 0.01, "{level:?}");
    for l in &level {
        assert!((l / level[1] - 1.0).abs() < 0.1, "{level:?}");
    }
    for l in &level[2..] {
        assert!((l / level[1] - 1.0).abs() < 0.01, "{level:?}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn midi_export_expands_loops_and_keeps_only_what_the_song_plays() {
    let dir = scratch("midi-arranged");
    let note =
        |beat: f64, midi: f64| json!({"beat":beat,"duration":0.5,"midi":midi,"velocity":0.6});
    let (song, setup) = arranged(
        &dir,
        16.0,
        json!([
            // Trimmed to its first bar (61 hidden), looped to beat 8.
            {"track":0,"span":[0,4],"trimmed":true,"loopEnd":8,"notes":[note(0.0,60.0),note(5.0,61.0)]},
            // A take group: only the active take plays.
            {"track":0,"span":[8,12],"group":1,"take":1,"active":false,"notes":[note(8.0,62.0)]},
            {"track":0,"span":[8,12],"group":1,"take":2,"active":true,"notes":[note(9.0,64.0)]}
        ]),
    );
    let (_renderer, host) = session(&song, &dir);
    let view = host.snapshot().looper.unwrap();
    let bytes = song_midi(&view, &setup.instruments, "Arranged").unwrap();
    assert_eq!(
        document_midi(&song.document, song.tempo, &setup.instruments, "Arranged").unwrap(),
        bytes
    );
    let imported = note_core::midi_import::parse(&bytes).unwrap();
    let mut on: Vec<(f64, f64)> = imported
        .score
        .events
        .iter()
        .filter(|e| e.on)
        .map(|e| (e.beat, e.midi))
        .collect();
    on.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(on, [(0.0, 60.0), (4.0, 60.0), (9.0, 64.0)]);
    fs::remove_dir_all(dir).unwrap();
}

/// The stock Piano (version 3, the resonator piano) in a bounce: installed
/// as the library installs it, a phrase of chords and a line with key ups
/// (each landing its damper) bounces finite, at a musical level, with a
/// tail that ends, and the same bytes twice.
#[test]
fn the_stock_piano_bounces_finite_at_its_level() {
    let dir = scratch("piano");
    let set = Instruments::new();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive_with_instruments(port, RATE, None, set.clone()).unwrap();
    let id = "note-piano";
    let prepared = library::load_bundled(id, note_instrument::suite(id).unwrap(), RATE).unwrap();
    assert_eq!(prepared.info.family, "resonator");
    host.put_library(prepared).unwrap();
    assert!(set.has(id));
    let mut notes = Vec::new();
    let mut n = 1;
    for bar in 0..4 {
        for (k, midi) in [36, 43, 48, 52, 55].iter().enumerate() {
            notes.push(json!({"id":n,"midi":midi,"beat":bar * 4,"duration":3.0,"velocity":0.45 + 0.08 * k as f64}));
            n += 1;
        }
        for step in 0..6 {
            notes.push(json!({"id":n,"midi":67 + (bar * 2 + step * 3) % 14,"beat":bar as f64 * 4.0 + step as f64 * 0.66,"duration":0.3,"velocity":0.55 + 0.05 * step as f64}));
            n += 1;
        }
    }
    let value = json!({
        "version": 3, "length": 16,
        "instruments": ["note-piano"],
        "kinds": ["midi"],
        "layers": [{"track": 0, "notes": notes}]
    });
    let document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid song")
        .into();
    let song = Song {
        document,
        tempo: TEMPO,
        settings: settings(),
        range: None,
        fallback: Choice::Builtin(Instrument::Glass),
    };
    let setup = Setup {
        rate: RATE,
        instruments: set,
        library: None,
        takes: Some(dir.clone()),
        clip_budget: None,
    };
    let (bounced, rendered) = bounce(&song, &setup);
    assert!(bounced.iter().all(|f| f[0].is_finite() && f[1].is_finite()));
    let song_frames = rendered.song_frames as usize;
    let level = 20.0 * rms(&bounced[..song_frames]).log10();
    let peak = 20.0 * f64::from(rendered.peak).log10();
    println!(
        "Piano bounce: {} frames ({} song + {} tail), RMS {level:.1} dBFS, peak {peak:.1} dBFS",
        rendered.frames,
        rendered.song_frames,
        rendered.frames - rendered.song_frames
    );
    // A piano at a playing level: well above silence, under full scale.
    assert!((-36.0..-12.0).contains(&level), "{level}");
    assert!((-20.0..-1.0).contains(&peak), "{peak}");
    // Every bar sounds; the tail (room, released strings) ends.
    let bar = 2 * RATE as usize;
    for b in 0..4 {
        assert!(rms(&bounced[b * bar..(b + 1) * bar]) > 1e-3, "bar {b}");
    }
    assert!(rendered.frames < rendered.song_frames + (TAIL_CAP_SECONDS * f64::from(RATE)) as u64);
    let (again, _) = bounce(&song, &setup);
    assert!(
        again
            .iter()
            .zip(&bounced)
            .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits)),
        "the same song bounces the same bytes"
    );
    fs::remove_dir_all(dir).unwrap();
}

/// Integrated loudness (ITU-R BS.1770 K-weighting at 48 kHz, ungated), in
/// LUFS: a fairer ear than RMS for a kick against a piano.
pub(super) fn lufs(frames: &[[f32; 2]]) -> f64 {
    // Stage 1 (the head's high shelf) and stage 2 (the RLB high-pass).
    let shelf = ([1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85]);
    let high = ([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]);
    let mut sum = 0.0;
    for c in 0..2 {
        let mut state = [[0.0f64; 4]; 2];
        for f in frames {
            let mut x = f64::from(f[c]);
            for (s, (b, a)) in state.iter_mut().zip([shelf, high]) {
                let y = b[0] * x + b[1] * s[0] + b[2] * s[1] - a[0] * s[2] - a[1] * s[3];
                *s = [x, s[0], y, s[2]];
                x = y;
            }
            sum += x * x;
        }
    }
    -0.691 + 10.0 * (sum / frames.len() as f64).log10()
}

/// The highest inter-sample peak (dBTP-style, linear): 8x windowed-sinc
/// interpolation around every sample near the running peak.
pub(super) fn true_peak(frames: &[[f32; 2]]) -> f64 {
    const TAPS: i64 = 16;
    let mut peak = 0.0f64;
    for c in 0..2 {
        let s: Vec<f64> = frames.iter().map(|f| f64::from(f[c])).collect();
        for n in 0..s.len() {
            peak = peak.max(s[n].abs());
            if s[n].abs() < peak * 0.7 {
                continue;
            }
            for phase in 1..8 {
                let t = f64::from(phase) / 8.0;
                let mut v = 0.0;
                for k in -TAPS + 1..=TAPS {
                    let i = n as i64 + k;
                    if i < 0 || i >= s.len() as i64 {
                        continue;
                    }
                    let d = k as f64 - t;
                    let x = std::f64::consts::PI * d;
                    v += s[i as usize] * (x.sin() / x) * (0.5 + 0.5 * (x / TAPS as f64).cos());
                }
                peak = peak.max(v.abs());
            }
        }
    }
    peak
}

/// The stock Piano at its default pad position playing four bars of chords
/// and a line, and the song and setup it needs (the gain-staging reference).
fn stock_piano_phrase(dir: &Path) -> (Song, Setup) {
    let set = Instruments::new();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive_with_instruments(port, RATE, None, set.clone()).unwrap();
    let id = "note-piano";
    host.put_library(library::load_bundled(id, note_instrument::suite(id).unwrap(), RATE).unwrap())
        .unwrap();
    let mut notes = Vec::new();
    let mut n = 1;
    for bar in 0..4 {
        for (k, midi) in [48, 55, 60, 64, 67].iter().enumerate() {
            notes.push(json!({"id":n,"midi":midi,"beat":bar * 4,"duration":3.5,"velocity":0.5 + 0.05 * k as f64}));
            n += 1;
        }
        for step in 0..8 {
            notes.push(json!({"id":n,"midi":72 + (bar * 2 + step * 3) % 12,"beat":bar as f64 * 4.0 + step as f64 * 0.5,"duration":0.45,"velocity":0.6}));
            n += 1;
        }
    }
    let song = song_of(json!({"version": 3, "length": 16, "instruments": [id], "kinds": ["midi"], "layers": [{"track": 0, "notes": notes}]}), None);
    let setup = Setup {
        rate: RATE,
        instruments: set,
        library: None,
        takes: Some(dir.to_path_buf()),
        clip_budget: None,
    };
    (song, setup)
}
/// A song from its saved form, with `drums` as its drum machine.
fn song_of(mut value: serde_json::Value, drums: Option<&note_core::drum_machine::DrumMachine>) -> Song {
    if let Some(drums) = drums {
        value["drums"] = serde_json::to_value(drums).unwrap();
    }
    let document: looper::Document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid song")
        .into();
    Song {
        document,
        tempo: TEMPO,
        settings: settings(),
        range: None,
        fallback: Choice::Builtin(Instrument::Glass),
    }
}
/// A drum machine built by `edits` (drum_machine.rs `DrumEdit`s as JSON).
fn drums_of(edits: serde_json::Value) -> note_core::drum_machine::DrumMachine {
    use note_core::drum_machine::{DrumEdit, DrumMachine};
    let mut m = DrumMachine::default();
    for e in edits.as_array().unwrap() {
        let edit: DrumEdit = serde_json::from_value(e.clone()).unwrap();
        // An edit to what the machine already is (the default kit) changes nothing.
        let _ = m.apply(&edit);
    }
    m
}
/// A song's loudness: integrated, the loudest momentary (400 ms) window
/// (both LUFS), and its true peak (dBFS), over the song's own frames.
struct Loudness {
    integrated: f64,
    momentary: f64,
    true_peak: f64,
}
fn loudness_of(frames: &[[f32; 2]], song_frames: usize) -> Loudness {
    let body = &frames[..song_frames];
    let window = (0.4 * f64::from(RATE)) as usize;
    let momentary = (0..body.len().saturating_sub(window) / (window / 4) + 1)
        .filter_map(|i| body.get(i * window / 4..i * window / 4 + window))
        .map(lufs)
        .fold(f64::NEG_INFINITY, f64::max);
    Loudness {
        integrated: lufs(body),
        momentary,
        true_peak: 20.0 * true_peak(frames).log10(),
    }
}

/// Gain staging: every stock kit's plain groove (four bars of it), at the
/// drum machine's default voice levels and a unity strip, against the
/// stock Piano at its default pad position playing a phrase of chords and
/// a line, through the same bounce (mixer, room, master). Each kit sits
/// about 3 LU under the piano overall and a few LU under its loudest
/// moment, its drum bus holding the transients so its true peak stays
/// under -1 dBFS.
///
/// Measured with the piano at -15.9 LUFS (momentary max -12.2). Without the
/// bus treatment below: Basement -20.4 LUFS (momentary max -16.1, true peak -2.8 dBFS), Boom
/// -19.9 (-16.8, -5.5), Tight -22.5 (-18.1, -3.0), Dust -24.0 (-19.7,
/// -4.8). (A one-bar Pattern-mode
/// groove in a four-bar song plays the drums in the first bar only and
/// reads 6 LU quieter than it plays.) Each kit's bus holds
/// its transients (Basement's glue reads peaks at 3 ms and its tape is
/// driven 4 dB harder; Boom's valve 3 dB harder; Tight's transient shaper
/// leads 4 dB less and its console is driven to 15 dB; Dust's shaper
/// softens fronts 4 dB more and its record is driven to 14 dB) and makes
/// up the level after: every groove is -18.9 LUFS (-3.0 LU), its loudest
/// moment 2.6 to 3.8 LU under the piano's, true peak -2.5 to -5.4 dBFS.
/// A groove's loudest moment sits as far over its average as the
/// piano's does, so 3 LU under overall is about as near level at the
/// loudest moment as it can come.
///
/// Those levels are for a piano at -15.9 LUFS. The stock Piano is -16.8 LUFS
/// (momentary max -13.3), so each kit's bus trim (`balance_db`) is 0.8 dB
/// lower. Against it, integrated: Basement -2.8 LU, Boom -2.7, Tight -2.7,
/// Dust -2.9; momentary -1.9, -3.6, -1.9, -2.1.
#[test]
fn every_stock_kit_groove_sits_with_the_stock_piano() {
    let dir = scratch("gain");
    let (piano, setup) = stock_piano_phrase(&dir);
    let (frames, rendered) = bounce(&piano, &setup);
    let p = loudness_of(&frames, rendered.song_frames as usize);
    println!(
        "gain staging: stock Piano {:.1} LUFS (momentary max {:.1}, true peak {:.1} dBFS)",
        p.integrated, p.momentary, p.true_peak
    );
    let mut misses = Vec::new();
    for (kit, _) in note_instrument::KITS {
        let mut groove = json!([{"kind": "setKit", "kit": kit}]);
        for (voice, steps) in [(0, json!([0, 8, 10])), (2, json!([4, 12])), (4, json!([0, 2, 4, 6, 8, 10, 12])), (5, json!([14]))] {
            groove.as_array_mut().unwrap().push(json!({"kind": "paint", "pattern": 0, "voice": voice, "steps": steps, "on": true}));
        }
        // Four bars of it: a drums-only song is as long as its drums (a
        // Pattern-mode song would be one bar, its pattern), so the chain
        // makes the song the piano's length.
        groove.as_array_mut().unwrap().extend([
            json!({"kind": "setMode", "mode": "song"}),
            json!({"kind": "setChain", "bar": 0, "bars": 4, "pattern": 0}),
        ]);
        let song = song_of(json!({"version": 4, "length": 16, "layers": []}), Some(&drums_of(groove)));
        let (frames, rendered) = bounce(&song, &setup);
        // The groove plays through the whole song: a bar of silence would
        // read as a quieter groove.
        let bar = 2 * RATE as usize;
        assert_eq!(rendered.song_frames as usize, 4 * bar, "{kit}");
        for b in 0..4 {
            assert!(rms(&frames[b * bar..(b + 1) * bar]) > 1e-2, "{kit}: bar {b} is silent");
        }
        let d = loudness_of(&frames, rendered.song_frames as usize);
        let (under, moment) = (d.integrated - p.integrated, d.momentary - p.momentary);
        println!(
            "gain staging: {kit} groove {:.1} LUFS (momentary max {:.1}, true peak {:.1} dBFS): {under:+.1} LU integrated, {moment:+.1} LU momentary",
            d.integrated, d.momentary, d.true_peak
        );
        if !(-5.0..=-2.5).contains(&under) || !(-4.0..=1.0).contains(&moment) || d.true_peak > -1.0 {
            misses.push(format!(
                "{kit}: {under:+.1} LU integrated (want -5 to -2.5), {moment:+.1} LU momentary (want -4 to +1), true peak {:.1} dBFS (want <= -1)",
                d.true_peak
            ));
        }
    }
    assert!(misses.is_empty(), "{misses:#?}");
    fs::remove_dir_all(dir).unwrap();
}

/// Listening renders through the export path (`write_wav`, 48 kHz float):
/// per stock kit an 8-bar drums-only song (swing, a ratchet, an open hat
/// the closed hat chokes, a fill every fourth bar, a crash on bars 1 and
/// 5), and the stock Piano's chord progression over the Basement groove,
/// each with its measurements in `measure.md`. Silent: it only writes
/// files.
///
/// ```sh
/// NOTE_DRUM_RENDERS=/abs/dir cargo test --release -- --ignored drum_listening_renders
/// ```
#[test]
#[ignore = "writes listening renders; run on demand with NOTE_DRUM_RENDERS"]
fn drum_listening_renders() {
    use note_core::drum_machine::{DrumMachine, Playback};
    use std::fmt::Write as _;
    let out = PathBuf::from(std::env::var_os("NOTE_DRUM_RENDERS").expect("NOTE_DRUM_RENDERS: the folder to write"));
    fs::create_dir_all(&out).unwrap();
    let dir = scratch("renders");
    let tempo = 96.0;
    // A1: the groove with its fill; A2: A1 with a crash on the downbeat.
    let groove = |kit: &str| {
        json!([
            {"kind": "setKit", "kit": kit},
            {"kind": "paint", "pattern": 0, "voice": 0, "steps": [0, 7, 8, 10], "on": true},
            {"kind": "paint", "pattern": 0, "voice": 2, "steps": [4, 12], "on": true},
            {"kind": "paint", "pattern": 0, "voice": 4, "steps": [0, 2, 4, 6, 8, 10, 12], "on": true},
            {"kind": "setSteps", "pattern": 0, "voice": 4, "steps": [6], "change": {"ratchet": 3}},
            {"kind": "paint", "pattern": 0, "voice": 5, "steps": [14], "on": true},
            {"kind": "setSteps", "pattern": 0, "voice": 5, "steps": [14], "change": {"condition": {"kind": "notFill"}}},
            {"kind": "paint", "pattern": 0, "voice": 8, "steps": [13], "on": true},
            {"kind": "paint", "pattern": 0, "voice": 7, "steps": [14], "on": true},
            {"kind": "paint", "pattern": 0, "voice": 6, "steps": [15], "on": true},
            {"kind": "paint", "pattern": 0, "voice": 2, "steps": [14, 15], "on": true, "velocity": 0.55},
            {"kind": "setSteps", "pattern": 0, "voice": 8, "steps": [13], "change": {"condition": {"kind": "fill"}}},
            {"kind": "setSteps", "pattern": 0, "voice": 7, "steps": [14], "change": {"condition": {"kind": "fill"}}},
            {"kind": "setSteps", "pattern": 0, "voice": 6, "steps": [15], "change": {"condition": {"kind": "fill"}}},
            {"kind": "setSteps", "pattern": 0, "voice": 2, "steps": [14, 15], "change": {"condition": {"kind": "fill"}, "ratchet": 2}},
            {"kind": "setPattern", "pattern": 0, "change": {"swing": 58}},
            {"kind": "setFillEvery", "bars": 4},
            {"kind": "duplicate", "from": 0, "to": 1},
            {"kind": "paint", "pattern": 1, "voice": 9, "steps": [0], "on": true}
        ])
    };
    let song_mode = json!([
        {"kind": "setMode", "mode": "song"},
        {"kind": "setChain", "bar": 0, "bars": 1, "pattern": 1},
        {"kind": "setChain", "bar": 1, "bars": 3, "pattern": 0},
        {"kind": "setChain", "bar": 4, "bars": 1, "pattern": 1},
        {"kind": "setChain", "bar": 5, "bars": 3, "pattern": 0}
    ]);
    let (_, setup) = stock_piano_phrase(&dir);
    let mut songs: Vec<(String, Song, DrumMachine)> = Vec::new();
    for (kit, _) in note_instrument::KITS {
        let mut edits = groove(kit);
        edits.as_array_mut().unwrap().extend(song_mode.as_array().unwrap().iter().cloned());
        let m = drums_of(edits);
        let mut song = song_of(json!({"version": 4, "length": 32, "layers": []}), Some(&m));
        song.tempo = tempo;
        songs.push((format!("{}-8-bars", kit.trim_start_matches("note-kit-")), song, m));
    }
    // C, Am, F, G twice: whole-bar chords over a root, at the default pad.
    let mut notes = Vec::new();
    let mut n = 1;
    for bar in 0..8 {
        let chord: &[i32] = match bar % 4 {
            0 => &[36, 48, 52, 55, 60],
            1 => &[45, 48, 52, 57, 60],
            2 => &[41, 48, 53, 57, 60],
            _ => &[43, 47, 50, 55, 59],
        };
        for (k, midi) in chord.iter().enumerate() {
            notes.push(json!({"id": n, "midi": midi, "beat": bar * 4, "duration": 3.8, "velocity": 0.55 + 0.04 * k as f64}));
            n += 1;
        }
    }
    let m = drums_of(groove("note-kit-basement"));
    let piano = json!({"version": 4, "length": 32, "instruments": ["note-piano"], "kinds": ["midi"], "layers": [{"track": 0, "notes": notes}]});
    let mut song = song_of(piano.clone(), Some(&m));
    song.tempo = tempo;
    songs.push(("piano-and-basement".into(), song, m.clone()));
    // Its two parts alone, for the balance between them.
    let mut alone = song_of(piano, None);
    alone.tempo = tempo;
    songs.push(("piano-alone".into(), alone, DrumMachine::default()));
    // Drums alone, a song is as long as its drums: the same groove as a
    // chain of eight bars (Pattern mode would make it one bar long).
    let mut edits = groove("note-kit-basement");
    edits.as_array_mut().unwrap().extend([
        json!({"kind": "setMode", "mode": "song"}),
        json!({"kind": "setChain", "bar": 0, "bars": 8, "pattern": 0}),
    ]);
    let m = drums_of(edits);
    let mut alone = song_of(json!({"version": 4, "length": 32, "layers": []}), Some(&m));
    alone.tempo = tempo;
    songs.push(("basement-groove-alone".into(), alone, m));

    let mut md = String::from(
        "# Drum listening renders\n\nRendered through the native export path (`write_wav`: the bounce, mixer, room and master), 48 kHz 32-bit float, 96 BPM, 8 bars. \
         Loudness is BS.1770 K-weighted and ungated over the song (the tail excluded), as the gain-staging test measures it; momentary is the loudest 400 ms window. \
         True peak by 8x interpolation. Clicks: at every choke (a closed hat cutting an open hat) and retrigger (a ratchet's repeat), the largest sample-to-sample step within 3 ms \
         against the largest in the 50 ms around it. A click would stand well above the same moment played without the open hat (nothing to choke there: the kick and closed hat's own onsets), \
         and above plain closed-hat onsets.\n\n\
         | File | Integrated LUFS | Momentary max LUFS | True peak dBFS | Sample peak dBFS | DC (L, R) | Chokes: worst step ratio | Same moments, open hat muted: worst | Retriggers: worst step ratio | Plain hat onsets: median, worst | Plain hat onsets on a kick: worst |\n|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for (name, song, m) in &songs {
        let path = out.join(format!("{name}.wav"));
        let rendered = write_wav(song.clone(), &setup, Format::Float32, &path, &mut |_| {}).unwrap();
        let wav = read_wav(&path).unwrap();
        assert_eq!((wav.rate, wav.channels), (RATE, 2));
        let frames: Vec<[f32; 2]> = wav.samples.chunks(2).map(|c| [c[0], c[1]]).collect();
        let l = loudness_of(&frames, rendered.song_frames as usize);
        let dc = |c: usize| frames.iter().map(|f| f64::from(f[c])).sum::<f64>() / frames.len() as f64;
        // The hits as played: song beats to frames.
        let hits = m.hits_between(-1.0, 32.0, &Playback::new(4.0));
        let frame = |beat: f64| (beat * 60.0 / tempo * f64::from(RATE)).round() as usize;
        let ratio_in = |frames: &[[f32; 2]], at: usize| {
            let step = |i: usize| (0..2).map(|c| (frames[i][c] - frames[i - 1][c]).abs()).fold(0.0f32, f32::max);
            let near = (at.saturating_sub(144).max(1)..(at + 144).min(frames.len())).map(step).fold(0.0f32, f32::max);
            let around = (at.saturating_sub(2400).max(1)..(at + 2400).min(frames.len()))
                .filter(|i| i.abs_diff(at) > 144)
                .map(step)
                .fold(0.0f32, f32::max);
            f64::from(near / around.max(1e-9))
        };
        let ratio = |at: usize| ratio_in(&frames, at);
        let (mut chokes, mut retriggers, mut plain, mut on_kick) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut choke_frames = Vec::new();
        for (k, h) in hits.iter().enumerate() {
            let before = hits[..k].iter().rev().find(|p| p.voice == h.voice || (h.sound.choke != 0 && p.sound.choke == h.sound.choke));
            let at = frame(h.beat);
            match before {
                Some(p) if p.voice != h.voice && h.voice == 4 => {
                    chokes.push(ratio(at));
                    choke_frames.push(at);
                }
                Some(p) if p.voice == h.voice && h.beat - p.beat < 0.2 => retriggers.push(ratio(at)),
                _ if h.voice == 4 => {
                    plain.push(ratio(at));
                    if hits.iter().any(|k| k.voice == 0 && (k.beat - h.beat).abs() < 1e-6) {
                        on_kick.push(ratio(at));
                    }
                }
                _ => {}
            }
        }
        plain.sort_by(f64::total_cmp);
        // The same song with the open hat muted: the choke moments without a choke.
        let unchoked: Vec<f64> = if choke_frames.is_empty() {
            Vec::new()
        } else {
            let mut quiet = m.clone();
            let mute: note_core::drum_machine::DrumEdit =
                serde_json::from_value(json!({"kind": "setVoice", "voice": 5, "change": {"mute": true}})).unwrap();
            quiet.apply(&mute).unwrap();
            let mut other = song.clone();
            other.document.drums = Some(Box::new(quiet));
            let (frames, _) = bounce(&other, &setup);
            choke_frames.iter().map(|&at| ratio_in(&frames, at)).collect()
        };
        let worst = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
        writeln!(
            md,
            "| {name}.wav | {:.1} | {:.1} | {:.1} | {:.1} | {:+.1e}, {:+.1e} | {:.2} ({} chokes) | {:.2} | {:.2} ({} repeats) | {:.2}, {:.2} ({} onsets) | {:.2} ({} onsets) |",
            l.integrated,
            l.momentary,
            l.true_peak,
            20.0 * f64::from(rendered.peak).log10(),
            dc(0),
            dc(1),
            worst(&chokes),
            chokes.len(),
            worst(&unchoked),
            worst(&retriggers),
            retriggers.len(),
            plain.get(plain.len() / 2).copied().unwrap_or(0.0),
            worst(&plain),
            plain.len(),
            worst(&on_kick),
            on_kick.len()
        )
        .unwrap();
        println!("rendered {}", path.display());
    }
    fs::write(out.join("measure.md"), md).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

/// Two synthetic Bells parts and a sixteen-bar drum chain using three
/// patterns. Export the session and saved file, checking each bar of MIDI
/// against its pattern and the silence after the end of the chain.
#[test]
fn the_synthetic_song_mode_song_exports_with_its_chained_drums() {
    let value: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../native-window/src/persistence/fixtures/synthetic-song-mode-loop.json"
    ))
    .unwrap();
    let document: looper::Document =
        loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
            .unwrap()
            .into();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    assert!(matches!(
        host.loop_command(Command::Load(document.clone(), String::new()))
            .unwrap(),
        looper::Response::Bool(true)
    ));
    let view = host.snapshot().looper.unwrap();
    let open = Song::from_session(&view, settings(), Choice::Builtin(Instrument::Glass)).unwrap();
    assert_eq!(open.document.layers.len(), 2);
    assert_eq!(open.document.length, 64.0);
    let saved = Song::from_saved(
        &value,
        &view,
        settings(),
        Choice::Builtin(Instrument::Glass),
    )
    .unwrap();
    assert_eq!(saved.tempo, 114.0);
    // The MIDI file's drums: each bar plays the hits of the pattern the chain names.
    let machine = document.drums.as_deref().unwrap();
    let part = super::midi::drum_part(machine, document.length);
    let mut per_bar = [0usize; 17];
    for hit in &part.hits {
        per_bar[(hit.0 / 4.0) as usize] += 1;
    }
    let steps = |slot: usize| -> usize {
        value["drums"]["patterns"][slot]["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|lane| lane["steps"].as_array().map_or(0, Vec::len))
            .sum()
    };
    let chain: Vec<usize> = value["drums"]["chain"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_u64().unwrap() as usize)
        .collect();
    let mut want: Vec<usize> = chain.iter().map(|&slot| steps(slot)).collect();
    want.push(0);
    assert_eq!(per_bar.to_vec(), want, "bar by bar, the chain's patterns");
    let bytes = document_midi(&document, saved.tempo, &Instruments::new(), "Song").unwrap();
    assert!(
        bytes.windows(3).any(|b| b[0] == 0x99),
        "the drums are in the MIDI file"
    );
}

// ===== The export formats (bounce/encode.rs)

/// A tool's output, or None when it is not installed (the format checks
/// that need ffmpeg then say so and pass on what they can check alone).
fn tool(name: &str, args: &[&str]) -> Option<std::process::Output> {
    let found = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|p| p.exists())?;
    std::process::Command::new(found).args(args).output().ok()
}
/// ffprobe's view of a file: (codec, sample rate, channels, seconds). The
/// seconds are what plays: an M4A's encoder priming, which its edit data
/// tells players to skip (ffprobe reports it as the stream's start), is
/// not counted.
/// Samples in one AAC frame: a raw M4A container's length is a whole
/// number of them.
const AAC_FRAME: f64 = 1024.0;
fn probe(path: &Path) -> Option<(String, u32, u32, f64)> {
    let out = tool(
        "ffprobe",
        &["-v", "error", "-show_entries", "stream=codec_name,sample_rate,channels,start_time:format=duration", "-of", "json", path.to_str()?],
    )?;
    assert!(out.status.success(), "ffprobe refused {}: {}", path.display(), String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &v["streams"][0];
    Some((
        s["codec_name"].as_str()?.to_owned(),
        s["sample_rate"].as_str()?.parse().ok()?,
        s["channels"].as_u64()? as u32,
        v["format"]["duration"].as_str()?.parse::<f64>().ok()?
            - s["start_time"].as_str().and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0),
    ))
}
/// The file decoded by ffmpeg to 32-bit integers.
fn decoded(path: &Path) -> Option<Vec<u8>> {
    let out = tool("ffmpeg", &["-v", "error", "-i", path.to_str()?, "-f", "s32le", "-"])?;
    assert!(out.status.success(), "ffmpeg could not decode {}: {}", path.display(), String::from_utf8_lossy(&out.stderr));
    Some(out.stdout)
}
/// Integrated loudness (LUFS) as ffmpeg's EBU R128 meter reads it.
fn integrated(path: &Path) -> Option<f64> {
    let out = tool("ffmpeg", &["-nostats", "-i", path.to_str()?, "-af", "ebur128=framelog=quiet", "-f", "null", "-"])?;
    let text = String::from_utf8_lossy(&out.stderr);
    let summary = &text[text.rfind("Integrated loudness:")?..];
    summary.lines().find_map(|l| l.trim().strip_prefix("I:")).and_then(|v| v.trim().trim_end_matches("LUFS").trim().parse().ok())
}

#[test]
fn flac_parts_match_their_specifications() {
    // MD5 (RFC 1321's test suite).
    for (input, want) in [
        ("", "d41d8cd98f00b204e9800998ecf8427e"),
        ("abc", "900150983cd24fb0d6963f7d28e17f72"),
        ("12345678901234567890123456789012345678901234567890123456789012345678901234567890", "57edf4a22be3c955ac49da2e2107b67a"),
    ] {
        let mut md5 = encode::Md5::new();
        // In pieces that straddle the 64-byte blocks.
        for piece in input.as_bytes().chunks(7) {
            md5.update(piece);
        }
        let hex: String = md5.digest().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, want, "{input:?}");
    }
    // AIFF's 80-bit sample rate.
    assert_eq!(encode::extended(48000), [0x40, 0x0E, 0xBB, 0x80, 0, 0, 0, 0, 0, 0]);
    assert_eq!(encode::extended(44100), [0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]);
}

/// Every audio format from one render: the song's frames go to each
/// encoder in turn. Each file is valid (ffprobe reads its codec, rate,
/// channels and length: within 10 ms of the WAV's), the AIFF and FLAC hold
/// exactly the WAV's samples (one dither), and the M4A's loudness is
/// within 0.5 LU of the WAV's. Then `write_audio` publishes each format
/// atomically from a bounce of its own.
#[test]
fn every_export_format_writes_a_valid_file_from_one_render() {
    let dir = scratch("formats");
    let (song, setup) = fixture(&dir, 4);
    let (frames, rendered) = bounce(&song, &setup);
    let seconds = rendered.frames as f64 / f64::from(RATE);
    let wav = dir.join("song.wav");
    let aiff = dir.join("song.aiff");
    let flac = dir.join("song.flac");
    publish(&wav, |file| {
        let mut w = WavFile::new(file, Format::Pcm24, RATE)?;
        for chunk in frames.chunks(1000) {
            w.write(chunk)?;
        }
        Ok(((), w.finish()?))
    })
    .unwrap();
    publish(&aiff, |file| {
        let mut w = AiffFile::new(file, RATE)?;
        for chunk in frames.chunks(1000) {
            w.write(chunk)?;
        }
        Ok(((), w.finish()?))
    })
    .unwrap();
    publish(&flac, |file| {
        let mut w = FlacFile::new(file, RATE)?;
        for chunk in frames.chunks(1000) {
            w.write(chunk)?;
        }
        Ok(((), w.finish()?))
    })
    .unwrap();
    let mut files = vec![(wav.clone(), "pcm_s24le"), (aiff.clone(), "pcm_s24be"), (flac.clone(), "flac")];
    #[cfg(target_vendor = "apple")]
    {
        let m4a = dir.join("song.m4a");
        let mut w = M4aFile::create(&m4a, RATE).unwrap();
        for chunk in frames.chunks(1000) {
            w.write(chunk).unwrap();
        }
        w.finish().unwrap();
        files.push((m4a, "aac"));
    }
    // FLAC compresses (it is not a 24-bit WAV in disguise).
    let size = |p: &Path| fs::metadata(p).unwrap().len();
    assert!(size(&flac) < size(&wav) * 3 / 4, "flac {} wav {}", size(&flac), size(&wav));
    let Some(_) = probe(&wav) else {
        println!("ffprobe is not installed: the format files were written, not checked");
        fs::remove_dir_all(dir).unwrap();
        return;
    };
    for (path, codec) in &files {
        let (name, rate, channels, duration) = probe(path).unwrap();
        println!("{}: {name} {rate} Hz {channels} ch {duration:.4} s ({} bytes)", path.display(), size(path));
        assert_eq!((name.as_str(), rate, channels), (*codec, RATE, 2), "{}", path.display());
        // AAC cannot end a file inside its 1024-sample frame, so the raw
        // container runs up to one frame long; the exact length is the
        // gapless tag's, checked to the sample below. Other formats: 10 ms.
        let bound = if *codec == "aac" { AAC_FRAME / f64::from(RATE) } else { 0.010 };
        assert!((duration - seconds).abs() <= bound, "{}: {duration} s, the WAV {seconds} s", path.display());
    }
    // The M4A names its exact length for gapless players (iTunSMPB: priming,
    // padding, frames), so it plays as long as the WAV to the sample.
    #[cfg(target_vendor = "apple")]
    {
        let out = tool("ffprobe", &["-v", "error", "-show_entries", "format_tags=iTunSMPB", "-of", "default=nw=1:nk=1", files[3].0.to_str().unwrap()]).unwrap();
        let smpb = String::from_utf8_lossy(&out.stdout);
        let words: Vec<&str> = smpb.split_whitespace().collect();
        assert_eq!(u64::from_str_radix(words[3], 16).unwrap(), rendered.frames, "iTunSMPB: {smpb}");
        // At the bit rate it is asked for (256 kbps).
        let out = tool("ffprobe", &["-v", "error", "-show_entries", "stream=bit_rate", "-of", "default=nw=1:nk=1", files[3].0.to_str().unwrap()]).unwrap();
        let rate: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
        println!("m4a: {rate} bit/s");
        assert!((rate - 256_000.0).abs() < 16_000.0, "{rate} bit/s");
    }
    let pcm = decoded(&wav).unwrap();
    assert_eq!(pcm.len(), rendered.frames as usize * 8);
    assert!(decoded(&aiff).unwrap() == pcm, "the AIFF holds the WAV's samples");
    assert!(decoded(&flac).unwrap() == pcm, "the FLAC holds the WAV's samples");
    // ffmpeg checks every frame's CRC and the stream's MD5 when asked to.
    let strict = tool("ffmpeg", &["-v", "error", "-err_detect", "crccheck+bitstream", "-i", flac.to_str().unwrap(), "-f", "null", "-"]).unwrap();
    assert!(strict.status.success() && strict.stderr.is_empty(), "{}", String::from_utf8_lossy(&strict.stderr));
    let loud = integrated(&wav).unwrap();
    for (path, _) in &files[1..] {
        let other = integrated(path).unwrap();
        println!("{}: {other:.2} LUFS (WAV {loud:.2})", path.display());
        assert!((other - loud).abs() <= 0.5, "{}: {other} LUFS, the WAV {loud}", path.display());
    }
    // Published from a bounce of its own, each with its extension's contents.
    let mut codecs = vec![Codec::Aiff, Codec::Flac];
    if cfg!(target_vendor = "apple") {
        codecs.push(Codec::M4a);
    }
    for codec in codecs {
        let path = dir.join(format!("published.{}", codec.extension()));
        let rendered = write_audio(song.clone(), &setup, codec, &path, &mut |_| {}).unwrap();
        let (_, rate, channels, duration) = probe(&path).unwrap();
        assert_eq!((rate, channels), (RATE, 2));
        let bound = if codec == Codec::M4a { AAC_FRAME / f64::from(RATE) } else { 0.010 };
        assert!((duration - rendered.seconds()).abs() <= bound, "{codec:?} {duration}");
    }
    let leftovers: Vec<_> = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
    assert!(leftovers.is_empty(), "nothing is left behind");
    fs::remove_dir_all(dir).unwrap();
}

/// The MP3 add-on for the tests: `NOTE_MP3_DYLIB` (scripts/test-native-audio.mjs
/// builds rust/note-mp3 and names it). Absent, the MP3 checks say so and
/// pass, unless `NOTE_MP3_REQUIRED` is set (the script sets it).
fn mp3_addon() -> Option<&'static Mp3Addon> {
    if std::env::var_os("NOTE_MP3_DYLIB").is_none() {
        assert!(
            std::env::var_os("NOTE_MP3_REQUIRED").is_none(),
            "NOTE_MP3_DYLIB must name libnote_mp3.dylib"
        );
        println!("NOTE_MP3_DYLIB is not set: the MP3 add-on was not checked");
        return None;
    }
    Some(Mp3Addon::shared().unwrap())
}

#[test]
fn mp3_export_without_the_addon_says_it_is_missing() {
    let dir = scratch("mp3-missing");
    // No file there, or not an absolute path: the add-on is missing.
    for path in [
        dir.join("Frameworks").join(mp3::FILE),
        PathBuf::from("libnote_mp3.dylib"),
    ] {
        assert_eq!(
            Mp3Addon::load(&path).err().as_deref(),
            Some(MP3_MISSING),
            "{}",
            path.display()
        );
    }
    assert_eq!(
        MP3_MISSING,
        "MP3 export needs the MP3 add-on, which is missing from this copy of NOTE."
    );
    // A file that is not the add-on is refused in words, not loaded.
    let fake = dir.join(mp3::FILE);
    fs::write(&fake, b"not a library").unwrap();
    let refused = Mp3Addon::load(&fake).err().unwrap();
    assert!(
        refused.starts_with("The MP3 add-on in this copy of NOTE could not be loaded"),
        "{refused}"
    );
    // The app looks beside its executable, in ../Frameworks, and nowhere else.
    if std::env::var_os("NOTE_MP3_DYLIB").is_none() {
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert_eq!(
            mp3::addon_path().unwrap(),
            exe.parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("Frameworks/libnote_mp3.dylib")
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

/// MP3 through the add-on, from the same render as the WAV: ffprobe reads
/// MPEG audio layer 3 at 48 kHz, stereo, 320 kbps; the Xing/LAME tag frame
/// leads the file, so it plays as long as the WAV (within 24 ms; decoded with
/// the tag's delay and padding removed) and as loud (within 0.5 LU). Then
/// `write_audio` publishes one atomically from a bounce of its own.
#[test]
fn mp3_export_is_320k_cbr_as_long_and_as_loud_as_the_wav() {
    let Some(addon) = mp3_addon() else { return };
    assert!(
        addon.version().starts_with("4.0"),
        "LAME {}",
        addon.version()
    );
    let dir = scratch("mp3");
    let (song, setup) = fixture(&dir, 4);
    let (frames, rendered) = bounce(&song, &setup);
    let seconds = rendered.frames as f64 / f64::from(RATE);
    let wav = dir.join("song.wav");
    let mp3 = dir.join("song.mp3");
    publish(&wav, |file| {
        let mut w = WavFile::new(file, Format::Pcm24, RATE)?;
        for chunk in frames.chunks(1000) {
            w.write(chunk)?;
        }
        Ok(((), w.finish()?))
    })
    .unwrap();
    publish(&mp3, |file| {
        let mut w = Mp3File::new(addon, file, RATE)?;
        for chunk in frames.chunks(1000) {
            w.write(chunk)?;
        }
        Ok(((), w.finish()?))
    })
    .unwrap();
    // The first frame is the tag: MPEG-1 Layer III, 320 kbps, 48 kHz, "Info"
    // (a constant-bit-rate stream's Xing frame), then LAME's own fields.
    let bytes = fs::read(&mp3).unwrap();
    assert_eq!(&bytes[..3], &[0xFF, 0xFB, 0xE4], "{:02x?}", &bytes[..4]);
    assert_eq!(&bytes[36..40], b"Info");
    assert_eq!(&bytes[156..160], b"LAME");
    // 320 kbps: the file is the song at 40 000 bytes a second, give or take a frame or two.
    let expected = seconds * 40_000.0;
    assert!(
        (bytes.len() as f64 - expected).abs() < 4.0 * 960.0,
        "{} bytes, {expected} expected",
        bytes.len()
    );
    let Some(_) = probe(&wav) else {
        println!("ffprobe is not installed: the MP3 was written, not checked");
        fs::remove_dir_all(dir).unwrap();
        return;
    };
    let (name, rate, channels, duration) = probe(&mp3).unwrap();
    let out = tool(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "stream=bit_rate",
            "-of",
            "default=nw=1:nk=1",
            mp3.to_str().unwrap(),
        ],
    )
    .unwrap();
    let bit_rate: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
    let pcm = decoded(&wav).unwrap();
    let decoded_frames = decoded(&mp3).unwrap().len() / 8;
    let loud = (integrated(&wav).unwrap(), integrated(&mp3).unwrap());
    println!(
        "mp3: {name} {rate} Hz {channels} ch {bit_rate} bit/s, {duration:.4} s (WAV {seconds:.4} s), decoded {decoded_frames} frames (WAV {}), {:.2} LUFS (WAV {:.2}), {} bytes",
        pcm.len() / 8,
        loud.1,
        loud.0,
        bytes.len()
    );
    assert_eq!((name.as_str(), rate, channels), ("mp3", RATE, 2));
    assert!((bit_rate - 320_000.0).abs() <= 1_000.0, "{bit_rate} bit/s");
    assert!(
        (duration - seconds).abs() <= 0.024,
        "{duration} s, the WAV {seconds} s"
    );
    assert!(
        (decoded_frames as f64 - rendered.frames as f64).abs() <= 0.024 * f64::from(RATE),
        "{decoded_frames} frames, the WAV {}",
        rendered.frames
    );
    assert!(
        (loud.1 - loud.0).abs() <= 0.5,
        "{} LUFS, the WAV {}",
        loud.1,
        loud.0
    );
    // Published from a bounce of its own.
    let path = dir.join("published.mp3");
    let again = write_audio(song.clone(), &setup, Codec::Mp3, &path, &mut |_| {}).unwrap();
    assert_eq!(Codec::Mp3.extension(), "mp3");
    let (name, rate, channels, duration) = probe(&path).unwrap();
    assert_eq!((name.as_str(), rate, channels), ("mp3", RATE, 2));
    assert!((duration - again.seconds()).abs() <= 0.024, "{duration}");
    assert_eq!(
        fs::read(&path).unwrap(),
        bytes,
        "the same song encodes to the same bytes"
    );
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "nothing is left behind");
    fs::remove_dir_all(dir).unwrap();
}

/// A small overshoot from a free loop drag adds a spurious seventeenth
/// bar to the saved file. Both the session and file export should snap
/// the loop to bar 16 and include only the tail afterwards.
#[test]
fn the_synthetic_song_loops_and_exports_sixteen_bars_and_its_tail() {
    let value: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../native-window/src/persistence/fixtures/synthetic-song-mode-loop.json"
    ))
    .unwrap();
    assert_eq!(value["length"], 68.0, "saved with the extra bar");
    let document: looper::Document =
        loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
            .unwrap()
            .into();
    let (_renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    assert!(matches!(
        host.loop_command(Command::Load(document, String::new()))
            .unwrap(),
        looper::Response::Bool(true)
    ));
    let view = host.snapshot().looper.unwrap();
    // The session plays 16 bars and loops there.
    assert_eq!(view.state.beats, 64.0, "the session's song is 16 bars");
    let open = Song::from_session(&view, settings(), Choice::Builtin(Instrument::Glass)).unwrap();
    let ends: Vec<Option<f64>> = open.document.layers.iter().map(|l| l.loop_end).collect();
    assert_eq!(ends[0], Some(64.0), "the loop ends on bar 16");
    assert_eq!(ends[1], value["layers"][1]["loopEnd"].as_f64(), "under bar 16: as saved");
    assert_eq!(open.document.length, 64.0);
    // From its file (another song is open), the same song.
    let saved = Song::from_saved(&value, &view, settings(), Choice::Builtin(Instrument::Glass)).unwrap();
    assert_eq!(saved.document.length, 64.0);
    assert_eq!(saved.document.layers, open.document.layers);
    // The bounce: 16 bars at 114 BPM, then the tail.
    let setup = Setup {
        rate: RATE,
        instruments: Instruments::new(),
        library: None,
        takes: None,
        clip_budget: None,
    };
    let (frames, rendered) = bounce(&saved, &setup);
    let bars16 = 64.0 * 60.0 / 114.0 * f64::from(RATE);
    assert!(
        (rendered.song_frames as f64 - bars16).abs() <= 1.0,
        "the song's frames are 16 bars: {} vs {bars16}",
        rendered.song_frames
    );
    assert!(rendered.frames > rendered.song_frames, "a tail follows");
    assert!(rendered.frames < rendered.song_frames + (TAIL_CAP_SECONDS * f64::from(RATE)) as u64);
    assert!(rms(&frames[..rendered.song_frames as usize]) > 1e-3, "the music is there");
}

/// What a directory holds, by name (no macOS sidecar files).
fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with("._"))
        .collect();
    out.sort();
    out
}

/// An export's progress: the fraction rises, never goes back, ends at 1, and
/// the file's finish follows it; the file is there once it is whole.
#[test]
fn an_export_reports_its_fraction_to_one_then_its_finish() {
    let dir = scratch("progress");
    let (song, setup) = fixture(&dir, 2);
    let path = dir.join("song.flac");
    let mut heard = Vec::new();
    let stop: Stop = Arc::new(AtomicBool::new(false));
    write_audio_stoppable(song, &setup, Codec::Flac, &path, Some(stop), &mut |stage| heard.push(stage)).unwrap();
    let fractions: Vec<f64> = heard
        .iter()
        .filter_map(|s| match s {
            Stage::Rendering(f) => Some(*f),
            Stage::Finishing => None,
        })
        .collect();
    assert!(fractions.len() >= 50, "about 1 % steps: {}", fractions.len());
    assert!(fractions.windows(2).all(|w| w[1] > w[0]), "it never goes back: {fractions:?}");
    assert!(fractions[0] >= 0.0 && *fractions.last().unwrap() == 1.0, "0 to 1: {fractions:?}");
    assert_eq!(heard.last(), Some(&Stage::Finishing), "the finish after 1");
    assert_eq!(heard.iter().filter(|s| **s == Stage::Finishing).count(), 1);
    assert!(path.is_file());
    fs::remove_dir_all(dir).unwrap();
}

/// Stop during the render: it ends at once with STOPPED, and nothing is left:
/// no file, no temporary file.
#[test]
fn a_stop_during_the_render_leaves_nothing() {
    let dir = scratch("stop-render");
    let (song, setup) = fixture(&dir, 8);
    let before = names(&dir);
    let path = dir.join("song.wav");
    let stop: Stop = Arc::new(AtomicBool::new(false));
    let (asked, mut at) = (stop.clone(), None);
    let mut after = 0;
    let started = Instant::now();
    let result = write_audio_stoppable(song, &setup, Codec::Wav(Format::Pcm24), &path, Some(stop), &mut |stage| {
        if let Stage::Rendering(f) = stage {
            if f >= 0.3 && at.is_none() {
                at = Some(Instant::now());
                asked.store(true, Ordering::Release);
            } else if at.is_some() {
                after += 1;
            }
        }
    });
    assert_eq!(result.err().as_deref(), Some(STOPPED));
    assert_eq!(after, 0, "no more progress once stopped");
    assert!(at.unwrap().elapsed() < Duration::from_secs(5), "promptly ({:?} in all)", started.elapsed());
    assert_eq!(names(&dir), before, "no file and no temporary file");
    fs::remove_dir_all(dir).unwrap();
}

/// Stop during the preparation (asked before it starts, or from another
/// thread while it loads): STOPPED, promptly, and nothing written.
#[test]
fn a_stop_during_the_preparation_ends_it() {
    let dir = scratch("stop-prepare");
    let (song, setup) = fixture(&dir, 2);
    let stop: Stop = Arc::new(AtomicBool::new(true));
    let started = Instant::now();
    assert_eq!(Bounce::prepare_stoppable(song.clone(), &setup, Some(stop)).err().as_deref(), Some(STOPPED));
    assert!(started.elapsed() < Duration::from_secs(5));
    // From another thread, while it prepares: it ends there (or, if the
    // preparation won the race, at the render's first pull).
    let before = names(&dir);
    let stop: Stop = Arc::new(AtomicBool::new(false));
    let asker = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(2));
            stop.store(true, Ordering::Release);
            Instant::now()
        })
    };
    let mut rendered = 0;
    let result = write_audio_stoppable(song, &setup, Codec::Aiff, &dir.join("song.aiff"), Some(stop), &mut |s| {
        if matches!(s, Stage::Rendering(_)) {
            rendered += 1;
        }
    });
    let asked = asker.join().unwrap();
    assert_eq!(result.err().as_deref(), Some(STOPPED));
    assert!(asked.elapsed() < Duration::from_secs(5), "promptly");
    assert!(rendered <= 1, "it did not go on rendering: {rendered}");
    assert_eq!(names(&dir), before, "nothing written");
    fs::remove_dir_all(dir).unwrap();
}

/// The sampler's audible proof: a two-bar drums-only song whose kick is a
/// recorded, decaying 100 Hz sine burst (made here, imported like a
/// user's file) and whose hats are the kit's synthesized ones, bounced
/// offline. Written to `artifacts/drum-sampler/proof.wav` (float32) with
/// its peak, RMS and the kick's measured fundamental: 100 Hz is the
/// sample (the kit's kick sits far lower).
#[test]
fn a_sampled_kick_with_synthesized_hats_renders_a_proof() {
    use note_core::drum_machine::{DrumEdit, DrumMachine, PadSample};
    let dir = scratch("proof");
    let store = dir.join(crate::drum_sample::SAMPLES_DIR);
    let burst = crate::drum_sample::Audio {
        rate: 44100,
        planes: vec![(0..(0.4 * 44100.0) as usize)
            .map(|i| {
                let t = i as f64 / 44100.0;
                (0.9 * (-t * 10.0).exp() * (std::f64::consts::TAU * 100.0 * t).sin()) as f32
            })
            .collect()],
    };
    fs::write(dir.join("Kick 100 Hz.wav"), crate::drum_sample::encode(&burst)).unwrap();
    let kick = crate::drum_sample::import(&dir.join("Kick 100 Hz.wav"), &store, RATE).unwrap();
    let mut m = DrumMachine::default();
    for (voice, steps) in [(0u8, vec![0, 4, 8, 12]), (4, vec![2, 6, 10, 14])] {
        m.apply(&DrumEdit::Paint {
            pattern: 0,
            voice,
            steps,
            on: true,
            velocity: None,
        })
        .unwrap();
    }
    m.apply(&DrumEdit::SetSample {
        voice: 0,
        sample: Some(PadSample::new(&kick.hash, &kick.name).unwrap()),
    })
    .unwrap();
    let value = json!({"version": 5, "length": 8, "layers": [], "drums": m});
    let document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a drums-only song")
        .into();
    let song = Song {
        document,
        tempo: TEMPO,
        settings: settings(),
        range: None,
        fallback: Choice::Builtin(Instrument::Glass),
    };
    let setup = Setup {
        rate: RATE,
        instruments: instruments(),
        library: None,
        takes: Some(dir.clone()),
        clip_budget: None,
    };
    let (out, rendered) = bounce(&song, &setup);
    assert_eq!(rendered.song_frames, (8.0 * 0.5 * f64::from(RATE)) as u64);
    let peak = out.iter().fold(0.0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
    let level = rms(&out);
    // The kick alone: the first 0.2 s (the first hat is at 0.25 s). The
    // strongest frequency from 30 to 300 Hz, by correlation every 0.25 Hz.
    let kick_only: Vec<f64> = out[..(0.2 * f64::from(RATE)) as usize]
        .iter()
        .map(|f| f64::from(f[0] + f[1]))
        .collect();
    let power = |hz: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, x) in kick_only.iter().enumerate() {
            let p = std::f64::consts::TAU * hz * i as f64 / f64::from(RATE);
            re += x * p.cos();
            im += x * p.sin();
        }
        re * re + im * im
    };
    let fundamental = (120..1200)
        .map(|k| f64::from(k) * 0.25)
        .max_by(|a, b| power(*a).total_cmp(&power(*b)))
        .unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/drum-sampler/proof.wav");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let planes = vec![
        out.iter().map(|f| f[0]).collect(),
        out.iter().map(|f| f[1]).collect(),
    ];
    fs::write(
        &path,
        crate::drum_sample::encode(&crate::drum_sample::Audio { rate: RATE, planes }),
    )
    .unwrap();
    println!(
        "proof: {} frames ({:.2} s) at {RATE} Hz, peak {peak:.4} ({:.1} dBFS), rms {level:.4} ({:.1} dBFS), kick fundamental {fundamental:.2} Hz -> {}",
        out.len(),
        out.len() as f64 / f64::from(RATE),
        20.0 * f64::from(peak).log10(),
        20.0 * level.log10(),
        path.display()
    );
    assert!((fundamental - 100.0).abs() < 2.0, "the kick is the 100 Hz sample: {fundamental}");
    assert!(peak > 0.05 && peak < 1.0, "{peak}");
    fs::remove_dir_all(dir).unwrap();
}

/// Bounce a drums-only song of `beats` beats with machine `m` (its samples
/// in `dir`'s store); write it to `artifacts/drum-sampler/<name>`.
fn drum_proof(dir: &Path, m: note_core::drum_machine::DrumMachine, beats: u32, name: &str) -> Vec<[f32; 2]> {
    let value = json!({"version": 5, "length": beats, "layers": [], "drums": m});
    let document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a drums-only song")
        .into();
    let song = Song {
        document,
        tempo: TEMPO,
        settings: settings(),
        range: None,
        fallback: Choice::Builtin(Instrument::Glass),
    };
    let setup = Setup {
        rate: RATE,
        instruments: instruments(),
        library: None,
        takes: Some(dir.to_path_buf()),
        clip_budget: None,
    };
    let (out, _) = bounce(&song, &setup);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/drum-sampler").join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let planes = vec![
        out.iter().map(|f| f[0]).collect(),
        out.iter().map(|f| f[1]).collect(),
    ];
    fs::write(
        &path,
        crate::drum_sample::encode(&crate::drum_sample::Audio { rate: RATE, planes }),
    )
    .unwrap();
    out
}
/// The strongest frequency from `lo` to `hi` Hz in `s` (every 0.25 Hz).
fn strongest(s: &[f64], lo: f64, hi: f64) -> f64 {
    let power = |hz: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, x) in s.iter().enumerate() {
            let p = std::f64::consts::TAU * hz * i as f64 / f64::from(RATE);
            re += x * p.cos();
            im += x * p.sin();
        }
        re * re + im * im
    };
    ((lo * 4.0) as u32..(hi * 4.0) as u32)
        .map(|k| f64::from(k) * 0.25)
        .max_by(|a, b| power(*a).total_cmp(&power(*b)))
        .unwrap()
}

/// Stereo proof: a recording whose sound is all in its left channel stays
/// on the left (the pad at centre); tune proof: the same sampled hit at
/// -12, 0 and +12 semitones (step locks), each an octave apart.
#[test]
fn sampled_pads_render_stereo_and_tuned_proofs() {
    use note_core::drum_machine::{DrumEdit, DrumMachine, LockParam, PadSample, PatternChange};
    let dir = scratch("proofs");
    let store = dir.join(crate::drum_sample::SAMPLES_DIR);
    let import = |name: &str, planes: Vec<Vec<f32>>| {
        let audio = crate::drum_sample::Audio { rate: 44100, planes };
        fs::write(dir.join(name), crate::drum_sample::encode(&audio)).unwrap();
        let imported = crate::drum_sample::import(&dir.join(name), &store, RATE).unwrap();
        PadSample::new(&imported.hash, &imported.name).unwrap()
    };
    let burst = |hz: f64, seconds: f64| -> Vec<f32> {
        (0..(seconds * 44100.0) as usize)
            .map(|i| {
                let t = i as f64 / 44100.0;
                (0.8 * (-t * 6.0).exp() * (std::f64::consts::TAU * hz * t).sin()) as f32
            })
            .collect()
    };
    // Stereo: a clap-like 300 Hz burst, hard left in the file.
    let left = burst(300.0, 0.5);
    let silent = vec![0.0f32; left.len()];
    let stereo = import("Left clap.wav", vec![left, silent]);
    let mut m = DrumMachine::default();
    m.apply(&DrumEdit::Paint { pattern: 0, voice: 3, steps: vec![0, 8], on: true, velocity: Some(1.0) })
        .unwrap();
    m.apply(&DrumEdit::SetSample { voice: 3, sample: Some(stereo) }).unwrap();
    let out = drum_proof(&dir, m, 4, "proof-stereo.wav");
    let energy = |c: usize| out.iter().map(|f| f64::from(f[c]).powi(2)).sum::<f64>().sqrt();
    let (l, r) = (energy(0), energy(1));
    // The dry hit is all left; what reaches the right later is the room's
    // reverb return (the session's mix), so the first 10 ms tell.
    let first = |c: usize| out[..480].iter().fold(0.0f32, |m, f| m.max(f[c].abs()));
    let (dry_l, dry_r) = (first(0), first(1));
    println!(
        "proof-stereo: first 10 ms peak left {dry_l:.4}, right {dry_r:.2e}; whole hit energy left {l:.2}, right {r:.2} ({:.1} dB below, the room's return)",
        20.0 * (l / r.max(1e-30)).log10()
    );
    assert!(dry_l > 0.05 && dry_r < dry_l * 1e-3, "{dry_l} {dry_r}");
    assert!(r < l / 4.0, "left {l}, right {r}");

    // Tune: a 100 Hz burst at -12, 0, +12 (one hit a second).
    let kick = import("Kick 100.wav", vec![burst(100.0, 0.6)]);
    let mut m = DrumMachine::default();
    m.apply(&DrumEdit::SetPattern { pattern: 0, change: PatternChange { length: Some(32), ..Default::default() } })
        .unwrap();
    m.apply(&DrumEdit::Paint { pattern: 0, voice: 0, steps: vec![0, 8, 16], on: true, velocity: Some(1.0) })
        .unwrap();
    m.apply(&DrumEdit::SetSample { voice: 0, sample: Some(kick) }).unwrap();
    for (step, tune) in [(0u8, -12.0), (16, 12.0)] {
        m.apply(&DrumEdit::SetLock { pattern: 0, voice: 0, steps: vec![step], param: LockParam::Tune, value: Some(tune) })
            .unwrap();
    }
    let out = drum_proof(&dir, m, 8, "proof-tune.wav");
    let found: Vec<f64> = (0..3)
        .map(|k| {
            let at = k * RATE as usize + 480;
            let s: Vec<f64> = out[at..at + 9600].iter().map(|f| f64::from(f[0] + f[1])).collect();
            strongest(&s, 30.0, 400.0)
        })
        .collect();
    println!("proof-tune: fundamentals {found:?} Hz (-12, 0, +12)");
    for (f, want) in found.iter().zip([50.0, 100.0, 200.0]) {
        assert!((f - want).abs() < 1.0, "{found:?}");
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A three-track song (the Electric piano on Track 1, `middle` on Track 2,
/// the old Organ with a worn-cassette attitude on Track 3), its mixer's
/// strips told apart.
fn three_tracks(middle: bool) -> serde_json::Value {
    let line = |base: i32, start: f64| (0..8).map(|i| json!({"id": base + i, "midi": 60 + (i * 5) % 12 - base / 100, "beat": start + f64::from(i) * 0.5, "duration": 0.45, "velocity": 0.7})).collect::<Vec<_>>();
    let mut layers = vec![json!({"track": 0, "notes": line(1, 0.0)})];
    if middle {
        layers.push(json!({"track": 1, "notes": line(101, 1.0)}));
    }
    layers.push(json!({"track": 2, "notes": line(201, 2.0)}));
    json!({"version": 6, "length": 8, "tracks": 3, "kinds": ["midi", "midi", "midi"],
        "instruments": ["note-electric-piano", "glass", "organ"],
        "quantize": [0, 0, 0.25], "muted": [false, false, false], "soloed": [false, false, false],
        "layers": layers,
        "sound": {"tracks": [{}, {}, {"attitude": {"character": "worn-cassette", "axes": [0.4, 0.6]}}]}})
}

/// Removing a track from the middle leaves every other track sounding as it
/// did: the song bounced after removing an empty middle track is the song
/// bounced before, bit for bit (the later track's mixer strip goes with it);
/// and removing a middle track with a part is the song built without it.
#[test]
fn removing_a_middle_track_leaves_the_others_sounding_as_they_did() {
    use note_core::mixer::Key;
    let dir = scratch("remove-middle");
    let setup = Setup { rate: RATE, instruments: instruments(), library: None, takes: Some(dir.clone()), clip_budget: None };
    let removed = |middle: bool| {
        let song = song_of(three_tracks(middle), None);
        let (_renderer, mut host) = session(&song, &dir);
        // Each place's strip its own: Track 3 down 6 dB and panned left.
        host.set_mixer(1, Key::Level, -3.0).unwrap();
        host.set_mixer(2, Key::Level, -6.0).unwrap();
        host.set_mixer(2, Key::Pan, -0.5).unwrap();
        let before = Song { settings: host.music_settings(), ..song.clone() };
        assert!(matches!(host.loop_command(Command::RemoveTrackAt(1.0)).unwrap(), looper::Response::Bool(true)));
        let view = host.snapshot().looper.unwrap();
        let after = Song::from_session(&view, host.music_settings(), song.fallback.clone()).unwrap();
        let strips = host.music_settings().mixer;
        // Undo puts the strips back where they were.
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(host.music_settings().mixer, before.settings.mixer, "undo puts the strips back");
        (before, after, strips)
    };
    // An empty middle track: the same song, bit for bit.
    let (before, after, strips) = removed(false);
    assert_eq!(after.document.tracks, Some(2));
    let s = |m: &note_core::mixer::MixerState, t: usize| m.strips()[t];
    assert_eq!(s(&strips, 1), s(&before.settings.mixer, 2), "Track 3's strip moved with it");
    assert_eq!(s(&strips, 2), note_core::mixer::Strip::defaults(false), "the place left empty is a new track's");
    let (a, _) = bounce(&before, &setup);
    let (b, _) = bounce(&after, &setup);
    assert!(rms(&a) > 1e-4, "the song sounds");
    assert!(same_bytes(&a, &b), "bit for bit: max difference {}", a.iter().zip(&b).map(|(x, y)| (x[0] - y[0]).abs().max((x[1] - y[1]).abs())).fold(0.0, f32::max));
    // A middle track with a part: the song as it would be built without it.
    let (_, after, _) = removed(true);
    let mut without = three_tracks(false);
    without["tracks"] = json!(2);
    for key in ["kinds", "instruments", "quantize", "muted", "soloed"] {
        without[key].as_array_mut().unwrap().remove(1);
    }
    without["sound"]["tracks"].as_array_mut().unwrap().remove(1);
    without["layers"][1]["track"] = json!(1); // Track 3's part, now Track 2's
    let mut built = song_of(without, None);
    built.settings = after.settings.clone();
    let (c, _) = bounce(&after, &setup);
    let (d, _) = bounce(&built, &setup);
    assert!(same_bytes(&c, &d), "the song less its middle track is the song built without it");
}

/// Removing a middle track while the song plays and notes are held: Track 1
/// (the Electric piano) and Track 3 (the Organ, its strip 6 dB down and
/// panned left) each hold a long note across the removal, Track 2 is empty,
/// and Track 3 plays more notes after it (as Track 2 by then). Rendered the
/// way the device does (512-frame callbacks, the host pumped after each):
/// no fault, no NaN or infinity, no click at the removal, the held notes
/// sound on through it, and the moved track's later notes sound through its
/// own (moved) strip, at its level and pan rather than a new track's. The
/// play is not the play without the removal sample for sample: the moved
/// track's held note plays on where it started (re-addressed, not struck
/// again: `removing_an_earlier_track_never_strikes_a_held_note_again`), and
/// the moved track plays on its new place's instrument, whose running state
/// (an organ's rotary, a tremolo) is that place's. The numbers are printed.
#[test]
fn removing_a_middle_track_while_notes_sound_keeps_them_sounding() {
    use note_core::mixer::Key;
    let dir = scratch("remove-while-sounding");
    let setup = Setup { rate: RATE, instruments: instruments(), library: None, takes: Some(dir.clone()), clip_budget: None };
    let held = |id: i32, midi: i32| json!({"id": id, "midi": midi, "beat": 0.0, "duration": 7.0, "velocity": 0.7});
    let mut late: Vec<_> = (0..8).map(|i| json!({"id": 300 + i, "midi": 67 + (i * 3) % 7, "beat": 4.0 + f64::from(i) * 0.5, "duration": 0.45, "velocity": 0.8})).collect();
    late.push(held(299, 55));
    let value = json!({"version": 6, "length": 8, "tracks": 3, "kinds": ["midi", "midi", "midi"],
        "instruments": ["note-electric-piano", "glass", "organ"],
        "quantize": [0, 0, 0], "muted": [false, false, false], "soloed": [false, false, false],
        "layers": [{"track": 0, "notes": [held(1, 48), held(2, 64)]}, {"track": 2, "notes": late}]});
    let song = |strips: bool| {
        let song = song_of(value.clone(), None);
        let (_renderer, mut host) = session(&song, &dir);
        host.set_mixer(1, Key::Level, -3.0).unwrap();
        if strips {
            host.set_mixer(2, Key::Level, -6.0).unwrap();
            host.set_mixer(2, Key::Pan, -0.5).unwrap();
        }
        Song { settings: host.music_settings(), ..song }
    };
    let rate = f64::from(RATE);
    // Play from beat 0 (120 BPM: a beat is half a second) through the song
    // and a second of tail; remove Track 2 at `remove` seconds after Play.
    let play = |song: &Song, remove: Option<f64>| -> (Vec<[f32; 2]>, usize, Option<note_core::mixer::MixerState>, usize) {
        let mut live = Bounce::prepare(song.clone(), &setup).unwrap();
        live.preroll(512).unwrap();
        let span = live.play().unwrap();
        let mut heard = Vec::new();
        let at = remove.map(|s| span.start + (s * rate) as u64);
        let mut removed_at = 0;
        let mut mixer = None;
        while live.frame < span.end + RATE as u64 {
            if at.is_some_and(|a| live.frame >= a) && mixer.is_none() {
                removed_at = (live.frame - span.start) as usize;
                assert!(matches!(live.host.loop_command(Command::RemoveTrackAt(1.0)).unwrap(), looper::Response::Bool(true)));
                live.host.pump(live.frame as f64 / rate).unwrap();
                mixer = Some(live.host.music_settings().mixer);
            }
            heard.extend(live.pull(512).unwrap());
        }
        let strikes = live.host.events.iter().filter(|e| e["kind"] == "loop-note-on" && e["midi"] == 55.0).count();
        let first = (span.start - (live.frame - heard.len() as u64)) as usize;
        (heard[first..].to_vec(), removed_at, mixer, strikes)
    };
    let (reference, _, _, _) = play(&song(true), None);
    let (cut, removed_at, mixer, strikes) = play(&song(true), Some(1.5));
    let (wrong, _, _, _) = play(&song(false), None);
    let n = reference.len().min(cut.len()).min(wrong.len());
    let diff = |a: &[[f32; 2]], b: &[[f32; 2]], from: usize, to: usize| {
        a[from..to].iter().zip(&b[from..to]).map(|(x, y)| (x[0] - y[0]).abs().max((x[1] - y[1]).abs())).fold(0.0f32, f32::max)
    };
    let step = |a: &[[f32; 2]], from: usize, to: usize| {
        a[from.max(1)..to].iter().zip(&a[from.max(1) - 1..to - 1]).map(|(x, y)| (x[0] - y[0]).abs().max((x[1] - y[1]).abs())).fold(0.0f32, f32::max)
    };
    let db = |a: &[[f32; 2]], b: &[[f32; 2]]| 20.0 * (rms(a) / rms(b)).log10();
    let side = |a: &[[f32; 2]], c: usize| (a.iter().map(|f| f64::from(f[c]).powi(2)).sum::<f64>() / a.len() as f64).sqrt();
    let balance = |a: &[[f32; 2]]| 20.0 * (side(a, 0) / side(a, 1)).log10();
    assert!(cut.iter().all(|f| f[0].is_finite() && f[1].is_finite()), "no NaN or infinity");
    let mixer = mixer.unwrap();
    // (With the room amount Track 3 was hearing, now its own.)
    let moved = note_core::mixer::Strip { reverb: None, ..mixer.strips()[1] };
    assert_eq!(moved, song(true).settings.mixer.strips()[2], "Track 3's strip moved to Track 2");
    let near = removed_at.saturating_sub(2048)..(removed_at + 2048).min(n);
    let late = (4.0 * 0.5 * rate) as usize..(8.0 * 0.5 * rate) as usize;
    let (cut_late, ref_late, wrong_late) = (&cut[late.clone()], &reference[late.clone()], &wrong[late.clone()]);
    println!(
        "removal at frame {removed_at} ({:.2} s): largest sample step around it {:.4} (without the removal {:.4}); \
         max |difference| from the play without it {:.3e} (around the removal {:.3e}); held note struck {strikes} times; \
         later notes: level {:+.2} dB and balance {:+.2} dB against the play without the removal \
         (a new track's strip would be {:+.2} dB and {:+.2} dB)",
        removed_at as f64 / rate, step(&cut, near.start, near.end), step(&reference, near.start, near.end),
        diff(&cut, &reference, 0, n), diff(&cut, &reference, near.start, near.end),
        db(cut_late, ref_late), balance(cut_late) - balance(ref_late), db(wrong_late, ref_late), balance(wrong_late) - balance(ref_late)
    );
    assert!(rms(&cut[removed_at - 4096..removed_at]) > 1e-3 && rms(&cut[removed_at..removed_at + 4096]) > 1e-3, "the held notes sound across the removal");
    assert!(step(&cut, near.start, near.end) < 0.05, "no click at the removal");
    assert!(rms(cut_late) > 1e-3, "the moved track's later notes sound");
    // Its own strip, not a new track's: level and balance nearer the play
    // without the removal than a default strip would be.
    assert!(db(cut_late, ref_late).abs() < db(wrong_late, ref_late).abs() / 2.0, "the moved track keeps its level");
    assert!((balance(cut_late) - balance(ref_late)).abs() < (balance(wrong_late) - balance(ref_late)).abs() / 2.0, "the moved track keeps its pan");
    fs::remove_dir_all(dir).unwrap();
}

/// Removing Track 1 of four while it and Tracks 3 and 4 hold long notes
/// (the song plays, the device's way: 512-frame callbacks, the host pumped
/// after each). Track 1's note stops at the removal. Tracks 3 and 4 move up
/// to Tracks 2 and 3 and their held notes play on: the looper re-addresses
/// them (`MoveTracks`), so no second note-on reaches their instrument, and
/// each still ends at its own key-up, named on its new place.
#[test]
fn removing_an_earlier_track_never_strikes_a_held_note_again() {
    let dir = scratch("remove-held");
    let setup = Setup { rate: RATE, instruments: instruments(), library: None, takes: Some(dir.clone()), clip_budget: None };
    let held = |id: i32, midi: i32| json!({"id": id, "midi": midi, "beat": 0.0, "duration": 7.0, "velocity": 0.7});
    let value = json!({"version": 6, "length": 8, "tracks": 4, "kinds": ["midi", "midi", "midi", "midi"],
        "instruments": ["note-electric-piano", "glass", "note-electric-piano", "note-electric-piano"],
        "quantize": [0, 0, 0, 0], "muted": [false, false, false, false], "soloed": [false, false, false, false],
        "layers": [{"track": 0, "notes": [held(1, 50)]}, {"track": 2, "notes": [held(2, 60)]}, {"track": 3, "notes": [held(3, 64)]}]});
    let song = song_of(value, None);
    let rate = f64::from(RATE);
    let mut live = Bounce::prepare(song, &setup).unwrap();
    live.preroll(512).unwrap();
    let span = live.play().unwrap();
    // 120 BPM: the notes end at beat 7, 3.5 s after Play; Track 1 goes at 1.5 s.
    let remove = span.start + (1.5 * rate) as u64;
    let mut removed = None;
    while live.frame < span.end + RATE as u64 {
        if live.frame >= remove && removed.is_none() {
            assert!(matches!(live.host.loop_command(Command::RemoveTrackAt(0.0)).unwrap(), looper::Response::Bool(true)));
            live.host.pump(live.frame as f64 / rate).unwrap();
            removed = Some(live.host.now());
        }
        let _ = live.pull(512).unwrap();
    }
    let removed = removed.unwrap();
    let events = &live.host.events;
    let count = |kind: &str, midi: f64| events.iter().filter(|e| e["kind"] == kind && e["midi"] == midi).count();
    let times = |kind: &str, midi: f64| -> Vec<f64> {
        events.iter().filter(|e| e["kind"] == kind && e["midi"] == midi).map(|e| e["audioTime"].as_f64().unwrap()).collect()
    };
    let tracks = |kind: &str, midi: f64| -> Vec<u64> {
        events.iter().filter(|e| e["kind"] == kind && e["midi"] == midi).map(|e| e["track"].as_u64().unwrap()).collect()
    };
    println!(
        "removal at {removed:.3} s: moves {:?}; note 60 on {:?} off {:?} voice-off {:?}; note 64 on {:?} off {:?} voice-off {:?}; note 50 off {:?} voice-off {:?}",
        events.iter().filter(|e| e["kind"] == "loop-move-tracks").map(|e| e["moves"].clone()).collect::<Vec<_>>(),
        tracks("loop-note-on", 60.0), tracks("loop-note-off", 60.0), times("voice-off", 60.0),
        tracks("loop-note-on", 64.0), tracks("loop-note-off", 64.0), times("voice-off", 64.0),
        tracks("loop-note-off", 50.0), times("voice-off", 50.0),
    );
    // The moved tracks' held notes: one strike each, before the removal.
    for midi in [60.0, 64.0] {
        assert_eq!(count("loop-note-on", midi), 1, "{midi}: one note-on from the looper");
        assert_eq!(count("voice-on", midi), 1, "{midi}: its instrument struck once");
    }
    assert_eq!(
        events.iter().filter(|e| e["kind"] == "loop-move-tracks").count(),
        1,
        "the held notes were re-addressed"
    );
    // Each ends once, at its key-up (beat 7), named on its new place, and
    // that key-up releases its voice.
    let end = removed + 2.0 - 0.1;
    assert_eq!(tracks("loop-note-off", 60.0), vec![1], "Track 3's note ends on Track 2");
    assert_eq!(tracks("loop-note-off", 64.0), vec![2], "Track 4's note ends on Track 3");
    for midi in [60.0, 64.0] {
        let off = times("voice-off", midi);
        assert_eq!(off.len(), 1, "{midi}: its voice released once");
        assert!(off[0] > end, "{midi}: released at its key-up, not at the removal ({} s)", off[0]);
    }
    // The removed track's held note stops at the removal.
    assert_eq!(tracks("loop-note-off", 50.0), vec![0], "Track 1's note ends on its own place");
    let off = times("voice-off", 50.0);
    assert_eq!(off.len(), 1, "Track 1's voice released");
    assert!(off[0] < removed + 0.1, "Track 1's note stops at the removal ({} s)", off[0]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn volume_lanes_duck_and_fade_the_render_with_effects() {
    let dir = scratch("volume-lanes");
    let (mut song, setup) = fixture(&dir, 3);
    let (plain, _) = bounce(&song, &setup);
    song.document.version = 8;
    let lane = vec![[0., 0.], [1., 0.], [2., 1.], [4., 1.], [5., 0.25], [7., 0.25], [9., 0.], [12., 0.]];
    song.document.racks.get_or_insert_with(Default::default).volume.insert("master".into(), lane);
    let (out, _) = bounce(&song, &setup);
    let level = |beat: usize| {
        let i = beat * RATE as usize / 2 + 4800;
        let range = i..i+12000;
        let base = rms(&plain[range.clone()]);
        assert!(base > 0.00001);
        rms(&out[range]) / base
    };
    for (beat, target) in [(0, 0.), (3, 1.), (6, 0.25), (10, 0.)] {
        let ratio = level(beat);
        assert!((ratio - target).abs() < 0.02, "beat {beat} measured {ratio}");
    }
    assert!(rms(&out[5 * RATE as usize..]) < 1e-6);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn volume_lanes_reach_the_instrument_take_and_drum_strips() {
    let dir = scratch("volume-strips");
    let (mut song, setup) = fixture(&dir, 2);
    with_drums(&mut song);
    song.document.version = 8;
    for strip in ["track0", "track1", "drums"] {
        song.document.racks.get_or_insert_with(Default::default).volume.insert(strip.into(), vec![[0., 0.]]);
    }
    let (quiet, _) = bounce(&song, &setup);
    assert!(rms(&quiet) < 1e-6, "muted lanes {}", rms(&quiet));
    for strip in ["track0", "track1", "drums"] {
        let mut solo = song.clone();
        solo.document.racks.as_mut().unwrap().volume.remove(strip);
        let (out, _) = bounce(&solo, &setup);
        assert!(rms(&out) > 1e-4, "{strip} alone");
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_dip_inside_a_single_host_pull_is_rendered() {
    let document = loop_format::sanitize_audio(&json!({
        "version":2,"length":4,"instruments":["glass","glass"],
        "layers":[{"track":0,"notes":[{"id":1,"midi":60,"beat":0,"velocity":0.7,"duration":3.5}]}]
    }), note_core::config::TRACK_COUNT).unwrap().into();
    let mut song = Song { document, tempo:TEMPO, settings:settings(), range:None, fallback:Choice::Builtin(Instrument::Glass) };
    let setup = Setup { rate:RATE, instruments:Instruments::new(), library:None, takes:None, clip_budget:None };
    let (plain, _) = bounce(&song, &setup);
    song.document.version = 8;
    for width in [0.01, 0.02] {
        let points = vec![[1.,1.], [1. + width/2.,0.], [1. + width,1.]];
        song.document.racks.get_or_insert_with(Default::default).volume.insert("master".into(), points);
        let (duck, _) = bounce(&song, &setup);
        let range = 23200..24900;
        let changes = plain[range.clone()].iter().zip(&duck[range])
            .filter(|(a,b)| a != b).count();
        assert!(changes > 100, "dip lasting {width} beats changed {changes} frames");
        assert_eq!(plain[..22000], duck[..22000]);
    }
}

/// A strip's low cut is heard in the bounce, on a track and on the drums,
/// and off it is as if it had never been.
#[test]
fn a_low_cut_is_in_the_bounce_and_off_changes_nothing() {
    use note_core::mixer::Strip;
    let dir = scratch("low-cut");
    let (mut song, setup) = fixture(&dir, 1);
    with_drums(&mut song);
    let (plain, _) = bounce(&song, &setup);
    let level = |samples: &[[f32; 2]]| rms(samples);
    for track in 0..2 {
        song.settings.mixer.set_strip(track, Strip { low_cut: 400.0, ..Strip::defaults(false) });
    }
    let (tracks, _) = bounce(&song, &setup);
    assert!(level(&tracks) < level(&plain) * 0.97, "{} {}", level(&tracks), level(&plain));
    for track in 0..2 {
        song.settings.mixer.set_strip(track, Strip::defaults(false));
    }
    assert!(same_bytes(&bounce(&song, &setup).0, &plain));
    let beat = song.document.drums.as_mut().unwrap();
    beat.strip.low_cut = 400.0;
    let (drums, _) = bounce(&song, &setup);
    assert!(!same_bytes(&drums, &plain));
    assert!(level(&drums) < level(&plain), "{} {}", level(&drums), level(&plain));
    let _ = fs::remove_dir_all(dir);
}

/// A recorded track keeps its room whatever instrument is selected.
#[test]
fn selecting_an_instrument_leaves_a_recorded_tracks_room_alone() {
    let dir = scratch("room-selection");
    let (mut song, setup) = fixture(&dir, 2);
    // Only the takes, straight into the song's room.
    let value = json!({
        "version": 3, "length": 8, "instruments": ["note-electric-piano", null], "kinds": ["midi", "audio"],
        "layers": [{"track": 1, "notes": [], "span": [0, 4], "audio": {"id": "take-1", "at": 0}}]
    });
    song.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid song")
        .into();
    song.settings.sound.reverb = 0.1;
    let mut other = song.settings.sound;
    other.reverb = 0.6;
    song.settings.sounds.insert(Instrument::Rhodes.id().to_owned(), other);
    let render = |select: Option<Instrument>| {
        let mut bounce = Bounce::prepare(song.clone(), &setup).unwrap();
        if let Some(instrument) = select {
            bounce.host.select_instrument(Choice::Builtin(instrument)).unwrap();
        }
        let mut out = Vec::new();
        bounce
            .render(
                &mut |frames| {
                    out.extend_from_slice(frames);
                    Ok(())
                },
                &mut |_| {},
            )
            .unwrap();
        out
    };
    let (before, after) = (render(None), render(Some(Instrument::Rhodes)));
    assert!(rms(&before) > 1e-3, "the take sounds");
    assert!(same_bytes(&before, &after), "selecting an instrument changed the recorded track");
}

/// A take with no amount of its own bounces, plays and exports as a stem in
/// the room the song was saved in, not the first track's instrument's.
#[test]
fn a_take_bounces_in_the_room_the_song_was_saved_in() {
    let dir = scratch("room-saved");
    let (mut song, setup) = fixture(&dir, 2);
    let value = json!({
        "version": 3, "length": 8, "instruments": ["note-bells", null], "kinds": ["midi", "audio"],
        "layers": [
            {"track": 0, "notes": [{"id": 1, "midi": 60, "beat": 0, "duration": 2, "velocity": 0.8}]},
            {"track": 1, "notes": [], "span": [0, 4], "audio": {"id": "take-1", "at": 0}}
        ]
    });
    song.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid song")
        .into();
    // Saved with the Piano played last (0.08), the Bells at 0.3.
    song.settings.sound.reverb = 0.08;
    let mut bells = song.settings.sound;
    bells.reverb = 0.3;
    song.settings.sounds.insert("note-bells".to_owned(), bells);
    let at = |amount: f64| {
        let mut song = song.clone();
        assert!(song.settings.mixer.set_room(1, Some(amount), false));
        song
    };
    let stem = |song: &Song| {
        let keep = note_dsp::mixer::Mix { isolate: Some(1), master: false, space: true, shared: None };
        let mut out = Vec::new();
        Bounce::prepare_mix(song.clone(), &setup, None, keep)
            .unwrap()
            .render_exact(u64::from(RATE) * 4, &mut |f| { out.extend_from_slice(f); Ok(()) }, &mut |_| {})
            .unwrap();
        out
    };
    let (bounced, _) = bounce(&song, &setup);
    assert!(same_bytes(&bounced, &bounce(&at(0.08), &setup).0), "the bounce is in the saved room");
    assert!(!same_bytes(&bounced, &bounce(&at(0.3), &setup).0));
    drums_play_as_bounced(&song, &setup, &bounced);
    assert!(same_bytes(&stem(&song), &stem(&at(0.08))), "and so is its stem");
    fs::remove_dir_all(dir).unwrap();
}

/// Each track sends its own amount into the one room: heard the same live
/// and bounced, and one track's amount leaves another's stem as it was.
#[test]
fn each_tracks_room_is_its_own_live_bounced_and_in_stems() {
    let dir = scratch("room-sends");
    let (mut song, setup) = fixture(&dir, 2);
    let value = json!({
        "version": 3, "length": 8, "instruments": ["note-electric-piano", null], "kinds": ["midi", "audio"],
        "layers": [
            {"track": 0, "notes": [{"id": 1, "midi": 60, "beat": 0, "duration": 2, "velocity": 0.8}]},
            {"track": 1, "notes": [], "span": [0, 4], "audio": {"id": "take-1", "at": 0}}
        ]
    });
    song.document = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT)
        .expect("a valid song")
        .into();
    with_drums(&mut song);
    let stem = |song: &Song, track: usize| {
        let keep = note_dsp::mixer::Mix { isolate: Some(track), master: false, space: true, shared: None };
        let mut out = Vec::new();
        Bounce::prepare_mix(song.clone(), &setup, None, keep)
            .unwrap()
            .render_exact(u64::from(RATE) * 4, &mut |f| { out.extend_from_slice(f); Ok(()) }, &mut |_| {})
            .unwrap();
        out
    };
    let set = |song: &mut Song, track: usize, amount: f64, added: bool| {
        assert!(song.settings.mixer.set_room(track, Some(amount), added));
    };
    // Every track dry, the drums too.
    for track in 0..note_core::config::TRACK_COUNT {
        set(&mut song, track, 0.0, false);
    }
    let dry = [stem(&song, 0), stem(&song, 1), stem(&song, crate::render::TRACKS as usize)];
    // The audio take's room alone.
    let mut one = song.clone();
    set(&mut one, 1, 0.5, false);
    assert!(same_bytes(&stem(&one, 0), &dry[0]), "the MIDI track is as it was");
    assert!(same_bytes(&stem(&one, crate::render::TRACKS as usize), &dry[2]), "the drums are as they were");
    assert!(!same_bytes(&stem(&one, 1), &dry[1]), "the take takes the room");
    // A track in its instrument's own room sends only an amount set by hand.
    let mut own = song.clone();
    set(&mut own, 0, 0.5, false);
    assert!(same_bytes(&stem(&own, 0), &dry[0]), "the instrument's Reverb never reached its own room");
    set(&mut own, 0, 0.5, true);
    assert!(!same_bytes(&stem(&own, 0), &dry[0]), "the strip's Reverb does");
    // The drums' own strip.
    let mut drums = song.clone();
    drums.document.drums.as_mut().unwrap().strip.reverb = 0.4;
    assert!(!same_bytes(&stem(&drums, crate::render::TRACKS as usize), &dry[2]));
    assert!(same_bytes(&stem(&drums, 1), &dry[1]));
    // All of it together, as a real-time play hears it.
    set(&mut drums, 0, 0.3, true);
    set(&mut drums, 1, 0.6, false);
    let (bounced, _) = bounce(&drums, &setup);
    drums_play_as_bounced(&drums, &setup, &bounced);
    fs::remove_dir_all(dir).unwrap();
}
