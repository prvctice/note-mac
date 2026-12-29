//! DAWproject 1.0 export. The active audio strips carry NOTE's actual sounds;
//! parallel muted source tracks expose the notes and original audio for editing.
//! A muted stereo reference preserves the sound of the NOTE master chain.
mod xml;

use super::stems::{any_solo, check_stop, strip_flags};
use super::{
    publish_new, stems, Bounce, Format, Rendered, Result, Setup, Song, Stop, Strip, STOPPED,
};
use crate::audio_follow::{self, Plan, Sound};
use crate::audio_input::{gain, WavWriter};
use crate::control::audio_tracks::take_path;
use note_core::loop_format::{self, AudioClip};

use note_file::container::{self, Body, Crc32, Item};
use note_instrument::library::wav;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

struct Media {
    entry: String,
    file: PathBuf,
    channels: u16,
    rate: u32,
    seconds: f64,
}

impl Media {
    fn wav(entry: String, file: PathBuf) -> Result<Self> {
        let info = wav::info(&file).map_err(|e| e.message)?;
        Ok(Self {
            entry,
            file,
            channels: info.channels,
            rate: info.rate,
            seconds: info.seconds(),
        })
    }

    /// Stored ZIP headers need the size and CRC before the content. The ZIP
    /// writer verifies both again while copying, including for original takes.
    fn item(&self, stop: Option<&Stop>) -> Result<Item<'_>> {
        let mut input = File::open(&self.file).map_err(|e| e.to_string())?;
        let mut crc = Crc32::new();
        let mut bytes = 0;
        let mut buffer = vec![0; 64 * 1024];
        loop {
            check_stop(stop)?;
            let n = input.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            crc.update(&buffer[..n]);
            bytes += n as u64;
        }
        Ok(Item {
            name: self.entry.clone(),
            body: Body::Stream {
                bytes,
                crc: crc.value(),
                open: Box::new(|| Ok(Box::new(File::open(&self.file)?))),
            },
        })
    }
}

struct StripMedia {
    strip: Strip,
    sound: Media,
}

struct StoppableWriter<'a> {
    file: &'a mut File,
    stop: Option<&'a Stop>,
}
impl Write for StoppableWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.stop.is_some_and(|s| s.load(Ordering::Acquire)) {
            return Err(io::Error::other(STOPPED));
        }
        self.file.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// The files the song's audio parts play at its tempo, and which each part
/// plays. DAWproject has fades on a clip but no volume, so a part turned up or
/// down plays a copy of its take at that volume (parts alike share one).
struct Recordings {
    files: BTreeMap<(Sound, u64), Media>,
    plans: Vec<Option<Plan>>,
}
impl Recordings {
    /// The file `clip` plays: its sound, and its volume in dB as bits.
    fn key(plan: &Plan, clip: &AudioClip) -> (Sound, u64) {
        // (Adding 0 makes -0 the same as 0.)
        (plan.sound.clone(), (clip.gain + 0.0).to_bits())
    }
}

/// Write the take `source` at `gain` to `target`, in float: a part turned up
/// past full scale is not clipped.
fn at_volume(source: &Path, target: &Path, gain: f32, stop: Option<&Stop>) -> Result<()> {
    let info = wav::info(source).map_err(|e| e.message)?;
    let mut input = File::open(source).map_err(|e| e.to_string())?;
    input.seek(SeekFrom::Start(info.data_at)).map_err(|e| e.to_string())?;
    let mut output = WavWriter::create(target, info.rate, info.channels)?;
    let frame = usize::from(info.channels) * usize::from(info.bits / 8);
    let mut bytes = vec![0; 16 * 1024 * frame];
    let mut left = info.data_len as usize;
    while left > 0 {
        check_stop(stop)?;
        let bytes = &mut bytes[..left.min(16 * 1024 * frame)];
        input.read_exact(bytes).map_err(|e| e.to_string())?;
        let mut samples = wav::samples(&info, bytes);
        samples.iter_mut().for_each(|x| *x *= gain);
        output.write_frames(&samples)?;
        left -= bytes.len();
    }
    output.finish().map(|_| ())
}

fn recordings(song: &Song, setup: &Setup, dir: &Path, stop: Option<&Stop>) -> Result<Recordings> {
    let mut files = BTreeMap::new();
    let mut plans = Vec::new();
    for layer in &song.document.layers {
        let Some(take) = &layer.audio else {
            plans.push(None);
            continue;
        };
        if !loop_format::valid_audio_id(&take.id) {
            return Err("Invalid recording identifier.".into());
        }
        let takes = setup
            .takes
            .as_ref()
            .ok_or("The song's recordings folder is missing.")?;
        if !take_path(takes, &take.id).try_exists().map_err(|e| e.to_string())? {
            return Err(format!("Recording {} is missing from this song.", take.id));
        }
        let source = audio_follow::source_of(takes, &take.id);
        let plan = Plan::new(&take.id, &source, take.tempo, song.tempo);
        let key = Recordings::key(&plan, take);
        if !files.contains_key(&key) {
            if !plan.sound.is_own() {
                // The bounces above made what plays; a take left aside may
                // still be missing its own.
                audio_follow::make(takes, &plan.sound, &mut |_| check_stop(stop).is_ok())
                    .map_err(|e| check_stop(stop).err().unwrap_or(e.to_string()))?;
            }
            let name = format!("recording-{}.wav", files.len() + 1);
            let mut file = plan.sound.files(takes).0;
            if take.gain != 0.0 {
                let copy = dir.join(&name);
                at_volume(&file, &copy, gain::linear(take.gain), stop)?;
                file = copy;
            }
            files.insert(key, Media::wav(format!("audio/{name}"), file)?);
        }
        plans.push(Some(plan));
    }
    Ok(Recordings { files, plans })
}

/// Bounce each strip, collect the editable score and recordings and publish
/// one self-contained project under an unused name.
pub fn write_dawproject(
    song: Song,
    setup: &Setup,
    title: &str,
    path: &Path,
    stop: Option<Stop>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Rendered> {
    check_stop(stop.as_ref())?;
    const OCCUPIED: &str =
        "A file already exists here. Choose another name for the editable project.";
    match std::fs::symlink_metadata(path) {
        Ok(_) => return Err(OCCUPIED.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let dir = stems::Staging::new(path)?;
    let strips = stems::strips(&song.document);
    let total = strips.len() + 2; // reference, strips, archive
    progress(0, total);
    let reference_path = dir.0.join("mix.wav");
    // As stems: rendered in float, made 24-bit if nothing goes over.
    let mut peak = 0.0f32;
    let mut reference = stems::render_into(&reference_path, Format::Float32, setup.rate, |sink| {
        Bounce::prepare_stoppable(song.clone(), setup, stop.clone())?.render(&mut stems::heard(sink, &mut peak), &mut |_| {})
    })?;
    progress(1, total);
    let all_parts = stems::unmuted(song.clone());
    let mut rendered = Vec::new();
    for strip in strips {
        let name = match strip {
            Strip::Track(i) => format!("track-{}", i + 1),
            Strip::Drums => "drums".to_owned(),
            Strip::Shared(id) => format!("shared-{id}"),
        };
        let file = dir.0.join(format!("{name}.wav"));
        stems::render_into(&file, Format::Float32, setup.rate, |sink| {
            let sink = &mut stems::heard(sink, &mut peak);
            let source = strip.source(&song, &all_parts).clone();
            let bounce = Bounce::prepare_mix(source, setup, stop.clone(), strip.alone(true))?;
            if stems::silent(&song, strip) {
                // A muted or solo-excluded part may outlast the audible reference.
                bounce.render(sink, &mut |_| {})
            } else {
                // Identical to an ordinary as-heard stem, right through the
                // shared ring-out of the full mix.
                bounce.render_exact(reference.frames, sink, &mut |_| {})
            }
        })?;
        rendered.push((strip, name, file));
        progress(rendered.len() + 1, total);
    }
    let paths: Vec<&Path> = std::iter::once(reference_path.as_path())
        .chain(rendered.iter().map(|(_, _, file)| file.as_path()))
        .collect();
    let format = stems::settle_depth(&paths, Format::Pcm24, peak, setup.rate, stop.as_ref())?;
    reference.float_for_headroom = format == Format::Float32;
    let mix = Media::wav("audio/mix.wav".into(), reference_path)?;
    let mut sounds = Vec::new();
    for (strip, name, file) in rendered {
        sounds.push(StripMedia {
            strip,
            sound: Media::wav(format!("audio/{name}.wav"), file)?,
        });
    }
    let recordings = recordings(&song, setup, &dir.0, stop.as_ref())?;
    let project = xml::project(&song, setup, &sounds, &recordings, &mix);
    let mut items = vec![
        Item {
            name: "project.xml".into(),
            body: Body::Bytes(project.into_bytes()),
        },
        Item {
            name: "metadata.xml".into(),
            body: Body::Bytes(xml::metadata(title).into_bytes()),
        },
    ];
    for media in std::iter::once(&mix)
        .chain(sounds.iter().map(|track| &track.sound))
        .chain(recordings.files.values())
    {
        items.push(media.item(stop.as_ref())?);
    }
    let archived = dir.0.join("project.dawproject");
    let mut file = File::create_new(&archived).map_err(|e| e.to_string())?;
    let result = container::write_zip(
        &mut StoppableWriter {
            file: &mut file,
            stop: stop.as_ref(),
        },
        &items,
    );
    check_stop(stop.as_ref())?;
    result.map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    check_stop(stop.as_ref())?;
    publish_new(&archived, path, || {
        check_stop(stop.as_ref()).map_err(io::Error::other)
    })
    .map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            OCCUPIED.into()
        } else {
            e.to_string()
        }
    })?;
    progress(total, total);
    Ok(reference)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounce::tests::{fixture, scratch};
    use std::{
        collections::HashMap,
        fs,
        sync::{atomic::AtomicBool, Arc},
    };

    // Read the stored local entries independently of the NOTE-specific
    // manifest reader: a DAWproject deliberately has no NOTE manifest.
    fn entries(bytes: &[u8]) -> HashMap<&str, &[u8]> {
        let mut entries = HashMap::new();
        let mut p = 0;
        while bytes[p..].starts_with(b"PK\x03\x04") {
            let u16_at =
                |offset| u16::from_le_bytes(bytes[p + offset..p + offset + 2].try_into().unwrap());
            let u32_at =
                |offset| u32::from_le_bytes(bytes[p + offset..p + offset + 4].try_into().unwrap());
            assert_eq!(u16_at(8), 0);
            let size = u32_at(18) as usize;
            let name_end = p + 30 + u16_at(26) as usize;
            let start = name_end + u16_at(28) as usize;
            let name = std::str::from_utf8(&bytes[p + 30..name_end]).unwrap();
            let entry = &bytes[start..start + size];
            assert_eq!(container::crc32(entry), u32_at(14));
            assert!(entries.insert(name, entry).is_none());
            p = start + size;
        }
        assert!(bytes[p..].starts_with(b"PK\x01\x02"));
        entries
    }

    #[test]
    fn renders_and_aligns_editable_notes_takes_and_reference_in_one_archive() {
        let dir = scratch("dawproject");
        let (mut song, setup) = fixture(&dir, 1);
        song.document.names = vec![Some("Bass & Keys".into()), Some("Voice".into())];
        song.document.layers[2].span = Some([2.5, 4.]);
        let path = dir.join("export.dawproject");
        let rendered =
            write_dawproject(song, &setup, "Take <2>", &path, None, &mut |_, _| {}).unwrap();
        let bytes = fs::read(&path).unwrap();
        let files = entries(&bytes);
        assert!(std::str::from_utf8(files["metadata.xml"])
            .unwrap()
            .contains("Take &lt;2&gt;"));
        let xml = std::str::from_utf8(files["project.xml"]).unwrap();
        assert!(xml.contains("Bass &amp; Keys (notes)"));
        assert!(xml.contains(r#"time="0.5" duration="0.4" key="72""#));
        assert!(
            xml.contains(r#"time="2.5" duration="1.5" playStart="0.25" contentTimeUnit="seconds""#)
        );
        assert!(xml
            .contains(r#"destination="master" audioChannels="2" solo="false"><Mute value="true""#));
        assert_eq!(xml.matches("<Track ").count(), 6);
        assert_eq!(
            files["audio/recording-2.wav"],
            fs::read(dir.join("take-2.wav")).unwrap()
        );
        for (name, data) in files.iter().filter(|(name, _)| name.ends_with(".wav")) {
            assert!(xml.contains(&format!("path=\"{name}\"")));
            let wav = note_instrument::library::wav::info_of(data).unwrap();
            assert!(wav.frames > 0);
            if *name == "audio/mix.wav" {
                assert_eq!(wav.frames as u64, rendered.frames);
            }
            if name.starts_with("audio/track-") {
                assert_eq!(wav.frames as u64, rendered.frames);
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_part_that_follows_the_tempo_takes_the_file_it_plays() {
        let dir = scratch("dawproject-follow");
        let (mut song, setup) = fixture(&dir, 1);
        // Trimmed: it starts half a beat into the take.
        song.document.layers[2].span = Some([2.5, 4.]);
        let counted_at = |tempo: f64| {
            let notes = format!(r#"{{"tempo":{tempo}}}"#);
            fs::write(dir.join("take-2.json"), notes).unwrap();
        };
        let write = |name: &str| {
            let path = dir.join(name);
            write_dawproject(song.clone(), &setup, "Song", &path, None, &mut |_, _| {}).unwrap();
            fs::read(path).unwrap()
        };
        counted_at(song.tempo / 1.25);
        let bytes = write("follows.dawproject");
        let files = entries(&bytes);
        let source = audio_follow::source_of(&dir, "take-2");
        let version = Plan::new("take-2", &source, None, song.tempo).sound;
        assert_eq!(version.speed(), 1.25);
        let made = fs::read(version.files(&dir).0).unwrap();
        assert!(files["audio/recording-2.wav"] == made);
        // Half a beat is a quarter of a second at the song's tempo, 120.
        let xml = std::str::from_utf8(files["project.xml"]).unwrap();
        let clip = r#"time="2.5" duration="1.1" playStart="0.25" contentTimeUnit="seconds""#;
        assert!(xml.contains(clip), "{xml}");

        // Too far to follow: the take itself, from where the part starts.
        counted_at(song.tempo / 2.0);
        let bytes = write("far.dawproject");
        let files = entries(&bytes);
        assert!(files["audio/recording-2.wav"] == fs::read(dir.join("take-2.wav")).unwrap());
        let xml = std::str::from_utf8(files["project.xml"]).unwrap();
        let clip = r#"time="2.5" duration="1" playStart="0.5" contentTimeUnit="seconds""#;
        assert!(xml.contains(clip), "{xml}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_recorded_part_keeps_its_volume() {
        let dir = scratch("dawproject-gain");
        let (mut song, setup) = fixture(&dir, 1);
        // One take in three parts: up past full scale, as it was, and down;
        // and another part turned down as much.
        let part = |span: [f64; 2], gain: f64| {
            let mut layer = song.document.layers[1].clone();
            layer.span = Some(span);
            layer.audio.as_mut().unwrap().gain = gain;
            layer
        };
        let parts = [part([0., 0.5], 12.), part([0.5, 1.], 0.), part([1., 1.5], -6.), part([1.5, 2.], -6.)];
        song.document.layers.splice(1..2, parts);
        let path = dir.join("export.dawproject");
        write_dawproject(song, &setup, "Song", &path, None, &mut |_, _| {}).unwrap();
        let bytes = fs::read(&path).unwrap();
        let files = entries(&bytes);
        let xml = std::str::from_utf8(files["project.xml"]).unwrap();
        let take = fs::read(dir.join("take-1.wav")).unwrap();
        let original = wav::parse(&take).unwrap();
        for (at, name, gain) in [("0", 1, 12.0), ("0.5", 2, 0.0), ("1", 3, -6.0), ("1.5", 3, -6.0)] {
            let clip = xml
                .lines()
                .find(|l| l.starts_with(&format!("<Clip time=\"{at}\" duration=\"0.5\"")) && l.contains("recording-"))
                .unwrap_or_else(|| panic!("no part at {at}: {xml}"));
            let entry = format!("audio/recording-{name}.wav");
            assert!(clip.contains(&entry), "{clip}");
            let heard = wav::parse(files[entry.as_str()]).unwrap();
            assert_eq!((heard.rate, heard.channels, heard.frames), (original.rate, original.channels, original.frames));
            let level = gain::linear(gain);
            assert!(heard.samples.iter().zip(&original.samples).all(|(a, b)| (a - b * level).abs() < 1e-6));
        }
        // Left as it was, it is the take itself.
        assert!(files["audio/recording-2.wav"] == take);
        // The three of take 1 and the other part's take.
        assert_eq!(files.keys().filter(|n| n.starts_with("audio/recording-")).count(), 4);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancellation_preserves_the_existing_project() {
        let dir = scratch("dawproject-stop");
        let (song, setup) = fixture(&dir, 1);
        let path = dir.join("saved.dawproject");
        let stop = Arc::new(AtomicBool::new(false));
        let result = write_dawproject(
            song,
            &setup,
            "Song",
            &path,
            Some(stop.clone()),
            &mut |done, _| {
                if done == 1 {
                    fs::write(&path, b"previous project").unwrap();
                    stop.store(true, Ordering::Release);
                }
            },
        );
        assert_eq!(result, Err(STOPPED.into()));
        assert_eq!(fs::read(path).unwrap(), b"previous project");
        assert!(!fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|f| f.file_name().to_string_lossy().starts_with(".note-")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_occupied_name_or_a_missing_recording_cannot_replace_another_file() {
        let dir = scratch("dawproject-collision");
        let (song, setup) = fixture(&dir, 1);
        let path = dir.join("existing.dawproject");
        let export = |progress: &mut dyn FnMut(usize, usize)| {
            write_dawproject(song.clone(), &setup, "Song", &path, None, progress).unwrap_err()
        };
        // Another writer wins the name after the initial check, during a
        // successful render. Both this export and the immediate retry refuse it.
        assert!(export(&mut |done, _| {
            if done == 1 {
                fs::write(&path, b"another project").unwrap();
            }
        })
        .contains("already exists"));
        assert!(
            export(&mut |_, _| panic!("rendered over an occupied name")).contains("already exists")
        );
        assert_eq!(fs::read(&path).unwrap(), b"another project");
        fs::remove_file(dir.join("take-2.wav")).unwrap();
        let missing = dir.join("missing.dawproject");
        let error =
            write_dawproject(song, &setup, "Song", &missing, None, &mut |_, _| {}).unwrap_err();
        assert!(
            error.contains("take-2") && error.contains("missing"),
            "{error}"
        );
        assert!(!missing.exists());
        assert_eq!(fs::read(&path).unwrap(), b"another project");
        fs::remove_dir_all(dir).unwrap();
    }
}
