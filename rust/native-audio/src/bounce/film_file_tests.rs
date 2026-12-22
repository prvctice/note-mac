//! A whole film file from real encoder output: three 64 x 64 frames from
//! the H.264 encoder the page uses (WebKit's WebCodecs on macOS, captured
//! once as this fixture) and a fifth of a second of the song's sound through
//! [`super::aac`], boxed by [`super::mp4`]. Read back by the boxes and, where
//! ffprobe is installed, by it: one H.264 track at the size and rate, one AAC
//! track, the length of the sound.
use super::aac::{audio_specific_config, AacEncoder, BIT_RATE};
use super::mp4::tests::{boxes, find};
use super::mp4::{Mp4Writer, Picture, Sound};
use std::process::Command;

const AVCC: &str = "0164000bffe100162764000bac13143430de0418466a0404040f0804236001000428ee3cb0fdf8f800";
const FRAMES: [&str; 3] = [
    "0000005225b80040008fff9f812cef8fccad94ba860b2f076b9fda65f28f1e3ed1800490e1ed0cfe430d226635b9ef809cbde2dc243b35c70fd247fb3bbf87a07dd8000e3d20b0176c1af3463191f5257b216d3a4b80",
    "0000003721e0020012567589fffc7603497b7fff1c1fd68f03d98c7e662c8388512afb5125249fa0f26f52837aecf19e80ec6d1a4005c92f104920",
    "0000003b21e0040025a24a43bc23ff9f10c50704fffc416dace6f03e159d3601132a103739745764ffb0140ba21532f3b10c2420538f3bb18c00a2f9dce281",
];
fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn a_film_of_real_encoder_output_reads_back_whole() {
    let rate = 48_000;
    let path = std::env::temp_dir().join(format!("note-film-file-{}.mp4", std::process::id()));
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
    let mut film = Mp4Writer::create(file).unwrap();
    let mut aac = AacEncoder::new(rate).unwrap();
    let sound: Vec<[f32; 2]> = (0..rate / 10).map(|i| [((i % 100) as f32 / 100.0 - 0.5) * 0.2; 2]).collect();
    let mut packets = Vec::new();
    aac.write(&sound, &mut |p| { packets.push(p.to_vec()); Ok(()) }).unwrap();
    let priming = aac.priming();
    let frames = aac.frames();
    aac.finish(&mut |p| { packets.push(p.to_vec()); Ok(()) }).unwrap();
    for p in &packets {
        film.sound(p).unwrap();
    }
    for (i, f) in FRAMES.iter().enumerate() {
        film.video(&bytes(f), i == 0).unwrap();
    }
    let picture = Picture { width: 64, height: 64, fps: 30, avcc: bytes(AVCC) };
    let sound = Sound { rate, priming, frames, config: audio_specific_config(rate).unwrap(), bit_rate: BIT_RATE };
    film.finish(&picture, &sound).unwrap();
    let data = std::fs::read(&path).unwrap();
    let kinds: Vec<[u8; 4]> = boxes(&data).iter().map(|(k, _)| *k).collect();
    assert_eq!(kinds, [*b"ftyp", *b"mdat", *b"moov"]);
    assert!(find(&data, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"]).is_some());
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name,width,height,r_frame_rate,nb_frames,duration,sample_rate,channels", "-of", "json"])
        .arg(&path)
        .output();
    match probe {
        Ok(out) if out.status.success() => {
            let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            let streams = v["streams"].as_array().unwrap();
            assert_eq!(streams.len(), 2, "{v}");
            let video = streams.iter().find(|s| s["codec_name"] == "h264").expect("an H.264 track");
            assert_eq!((video["width"].as_u64(), video["height"].as_u64()), (Some(64), Some(64)));
            assert_eq!(video["r_frame_rate"], "30/1");
            assert_eq!(video["nb_frames"], "3");
            let audio = streams.iter().find(|s| s["codec_name"] == "aac").expect("an AAC track");
            assert_eq!((audio["sample_rate"].as_str(), audio["channels"].as_u64()), (Some("48000"), Some(2)));
            let seconds: f64 = audio["duration"].as_str().unwrap().parse().unwrap();
            assert!((seconds - 0.1).abs() < 0.002, "the sound plays {seconds} s, not its priming");
            // It decodes without an error.
            let decode = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&path).args(["-f", "null", "-"]).output().unwrap();
            assert!(decode.status.success() && decode.stderr.is_empty(), "{}", String::from_utf8_lossy(&decode.stderr));
        }
        _ => eprintln!("ffprobe is not installed: the film was read back by its boxes only"),
    }
    let _ = std::fs::remove_file(&path);
}

/// A picture of the fixture's key frame, over and over (each one decodes on
/// its own), that may stop the export after some frames or send them out of
/// order.
struct Fixture {
    frames: u32,
    sent: u32,
    events: usize,
    stop_after: Option<(u32, super::Stop)>,
    skip: bool,
}
impl super::FilmPicture for Fixture {
    fn start(&mut self, plan: &super::FilmPlan) -> super::Result<()> {
        self.frames = plan.frames;
        self.events = plan.events.len();
        Ok(())
    }
    fn next(&mut self) -> super::Result<super::FilmBatch> {
        if let Some((after, stop)) = &self.stop_after {
            if self.sent >= *after {
                stop.store(true, std::sync::atomic::Ordering::Release);
            }
        }
        if self.sent >= self.frames {
            return Ok(super::FilmBatch::Done { avcc: bytes(AVCC) });
        }
        let n = 7.min(self.frames - self.sent);
        let batch = (0..n)
            .map(|i| super::FilmFrame { index: self.sent + i + u32::from(self.skip && self.sent > 0), key: true, data: bytes(FRAMES[0]) })
            .collect();
        self.sent += n;
        Ok(super::FilmBatch::Frames(batch))
    }
}
fn leftovers(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(".note-export")).collect()
}

/// The song's film: its picture is as long as its sound (to the frame),
/// its sound the song's bounce; progress goes up to 1 and the file appears
/// whole.
#[test]
fn a_song_films_to_a_whole_file_as_long_as_its_sound() {
    let dir = super::tests::scratch("film-write");
    let (mut song, setup) = super::tests::fixture(&dir, 1);
    super::tests::with_drums(&mut song);
    let path = dir.join("Song.mp4");
    let mut picture = Fixture { frames: 0, sent: 0, events: 0, stop_after: None, skip: false };
    let mut last = 0.0;
    let rendered = super::write_film(song, &setup, super::FilmSize { width: 64, height: 64, fps: 30 }, &path, None, &mut picture, &mut |stage| {
        if let super::Stage::Rendering(f) = stage {
            assert!(f >= last, "progress only goes forward");
            last = f;
        }
    })
    .unwrap();
    assert_eq!(last, 1.0);
    assert!(picture.events > 0, "the picture plays the song's events");
    assert_eq!(picture.frames, super::film_frames(rendered.frames, setup.rate, 30));
    assert!(leftovers(&dir).is_empty());
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name,nb_frames,duration", "-of", "json"])
        .arg(&path)
        .output();
    if let Some(out) = probe.ok().filter(|o| o.status.success()) {
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let s = v["streams"].as_array().unwrap();
        let video = s.iter().find(|s| s["codec_name"] == "h264").unwrap();
        let audio = s.iter().find(|s| s["codec_name"] == "aac").unwrap();
        let (vd, ad): (f64, f64) = (video["duration"].as_str().unwrap().parse().unwrap(), audio["duration"].as_str().unwrap().parse().unwrap());
        assert_eq!(video["nb_frames"].as_str().unwrap().parse::<u32>().unwrap(), picture.frames);
        assert!((ad - rendered.seconds()).abs() < 0.001, "the sound plays {ad} s of {} s", rendered.seconds());
        assert!((vd - ad).abs() <= 1.0 / 30.0, "picture {vd} s, sound {ad} s");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Stopped while it films, or sent a frame out of order: it ends in words
/// and nothing is left, not even its temporary file.
#[test]
fn a_stopped_or_broken_film_leaves_nothing() {
    let dir = super::tests::scratch("film-stop");
    let (song, setup) = super::tests::fixture(&dir, 1);
    let path = dir.join("Song.mp4");
    let stop: super::Stop = Default::default();
    let mut picture = Fixture { frames: 0, sent: 0, events: 0, stop_after: Some((14, stop.clone())), skip: false };
    let size = super::FilmSize { width: 64, height: 64, fps: 30 };
    let err = super::write_film(song.clone(), &setup, size, &path, Some(stop), &mut picture, &mut |_| {}).unwrap_err();
    assert_eq!(err, super::STOPPED);
    assert!(!path.exists() && leftovers(&dir).is_empty());
    let mut picture = Fixture { frames: 0, sent: 0, events: 0, stop_after: None, skip: true };
    let err = super::write_film(song, &setup, size, &path, None, &mut picture, &mut |_| {}).unwrap_err();
    assert!(err.contains("out of order"), "{err}");
    assert!(!path.exists() && leftovers(&dir).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// A finished film's sound is the finished M4A's: the same master into the
/// same encoder.
#[test]
fn a_finished_film_sounds_as_its_audio_export_does() {
    let dir = super::tests::scratch("film-finish");
    let (mut song, setup) = super::tests::fixture(&dir, 1);
    super::tests::with_drums(&mut song);
    let (film, audio) = (dir.join("Song.mp4"), dir.join("Song.m4a"));
    let mut picture = Fixture { frames: 0, sent: 0, events: 0, stop_after: None, skip: false };
    let size = super::FilmSize { width: 64, height: 64, fps: 30 };
    super::write_film_finished(song.clone(), &setup, size, super::Finish::Loud, &film, None, &mut picture, &mut |_| {}).unwrap();
    super::write_audio_finished(song, &setup, super::Codec::M4a, super::Finish::Loud, &audio, None, &mut |_| {}).unwrap();
    let decode = |path: &std::path::Path| {
        Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(path).args(["-vn", "-f", "f32le", "-"]).output().ok().filter(|o| o.status.success()).map(|o| o.stdout)
    };
    match (decode(&film), decode(&audio)) {
        (Some(film), Some(audio)) => {
            assert!(!audio.is_empty() && film.len() == audio.len(), "{} and {} bytes", film.len(), audio.len());
            let samples = |bytes: &[u8]| -> Vec<f32> { bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect() };
            // Both encoders are handed the same samples, but macOS's AAC is not
            // the same to the last bit from one caller to the next: 0.0003 of
            // full scale apart has been measured. A thousandth (-60 dB) is far
            // under any other master, level or start.
            let worst = samples(&film).iter().zip(samples(&audio)).map(|(f, a)| (f - a).abs()).fold(0.0, f32::max);
            assert!(worst < 0.001, "the film's sound is not the M4A's: samples differ by up to {worst}");
        }
        _ => eprintln!("ffmpeg is not installed: the film's sound was not compared"),
    }
    std::fs::remove_dir_all(dir).unwrap();
}
