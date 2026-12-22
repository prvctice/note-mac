use super::*;
use note_core::drum_machine::{DrumMachine, PadSample};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-drum-sample-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn sine(rate: u32, hz: f64, seconds: f64, amp: f64) -> Vec<f32> {
    (0..(seconds * f64::from(rate)) as usize)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin()) as f32)
        .collect()
}
/// A PCM WAV of `planes` at `bits` (16 or 24).
fn pcm_wav(rate: u32, bits: u16, planes: &[Vec<f32>]) -> Vec<u8> {
    let channels = planes.len() as u16;
    let width = u32::from(bits / 8);
    let frames = planes[0].len() as u32;
    let data = frames * width * u32::from(channels);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * width * u32::from(channels)).to_le_bytes());
    out.extend_from_slice(&((width as u16) * channels).to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames as usize {
        for p in planes {
            let v = (f64::from(p[i]) * f64::from(1u32 << (bits - 1))).round() as i32;
            out.extend_from_slice(&v.to_le_bytes()[..width as usize]);
        }
    }
    out
}
/// A 16-bit AIFF of mono `samples` at 44.1 kHz.
fn aiff16(samples: &[f32]) -> Vec<u8> {
    let mut comm = Vec::new();
    comm.extend_from_slice(&1u16.to_be_bytes());
    comm.extend_from_slice(&(samples.len() as u32).to_be_bytes());
    comm.extend_from_slice(&16u16.to_be_bytes());
    comm.extend_from_slice(&[0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0]);
    let mut body = b"AIFFCOMM".to_vec();
    body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
    body.extend_from_slice(&comm);
    body.extend_from_slice(b"SSND");
    body.extend_from_slice(&((samples.len() * 2 + 8) as u32).to_be_bytes());
    body.extend_from_slice(&[0; 8]);
    for s in samples {
        body.extend_from_slice(&((f64::from(*s) * 32768.0).round() as i16).to_be_bytes());
    }
    let mut out = b"FORM".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}
/// Cycles per second between the first and last upward zero crossing
/// (interpolated).
fn frequency(s: &[f32], rate: f64) -> f64 {
    let ups: Vec<f64> = s
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] <= 0.0 && w[1] > 0.0)
        .map(|(i, w)| i as f64 + f64::from(-w[0] / (w[1] - w[0])))
        .collect();
    (ups.len() - 1) as f64 * rate / (ups[ups.len() - 1] - ups[0])
}
fn rms(s: &[f32]) -> f64 {
    (s.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
}

#[test]
fn a_sine_survives_44_1_to_48_khz_mono_and_stereo() {
    let left = sine(44100, 1000.0, 0.5, 0.5);
    let right = sine(44100, 500.0, 0.5, 0.25);
    for (bytes, stereo) in [
        (pcm_wav(44100, 16, &[left.clone()]), false),
        (pcm_wav(44100, 24, &[left.clone(), right.clone()]), true),
        (aiff16(&left), false),
    ] {
        let audio = decode(&bytes).unwrap();
        assert_eq!((audio.rate, audio.planes.len()), (44100, 1 + stereo as usize));
        let pcm = to_engine(&audio, 48000).unwrap();
        let info = pcm.info();
        assert_eq!(info.rate, 48000.0);
        assert_eq!(info.frames, (22050.0f64 * 48000.0 / 44100.0).round() as usize);
        assert_eq!(info.channels, 1 + stereo as usize);
        let l = &pcm.channel(0).unwrap()[2400..21600];
        assert!((frequency(l, 48000.0) - 1000.0).abs() < 0.1);
        assert!((rms(l) - 0.5 / 2f64.sqrt()).abs() < 0.002, "{}", rms(l));
        if stereo {
            let r = &pcm.channel(1).unwrap()[2400..21600];
            assert!(
                (frequency(r, 48000.0) - 500.0).abs() < 0.1,
                "{} {}",
                frequency(r, 48000.0),
                rms(r)
            );
            assert!((rms(r) - 0.25 / 2f64.sqrt()).abs() < 0.002);
        }
    }
    let audio = decode(include_bytes!("../../../audio-assets/tests/fixtures/stereo24-4097.flac")).unwrap();
    assert_eq!((audio.rate, audio.frames()), (48000, 4097));
}

#[test]
fn other_formats_and_odd_files_are_refused_in_plain_words() {
    let mp3 = decode(b"ID3\x04\0\0\0\0\0\0 an mp3").unwrap_err();
    assert!(mp3.starts_with("MP3 files can't go on a pad"), "{mp3}");
    let m4a = decode(b"\0\0\0\x20ftypM4A \0\0\0\0").unwrap_err();
    assert!(m4a.starts_with("M4A or AAC files"), "{m4a}");
    assert!(decode(b"hello").unwrap_err().contains("WAV, AIFF or FLAC"));
    let quad = pcm_wav(48000, 16, &vec![vec![0.0; 100]; 4]);
    assert!(decode(&quad).unwrap_err().contains("4 channels"));
    let dir = scratch("refused");
    let gone = import(&dir.join("Gone.wav"), &dir.join("samples"), 48000).unwrap_err();
    assert!(gone.contains("moved or deleted"), "{gone}");
    std::fs::write(dir.join("Loop.mp3"), b"ID3\x04 not really").unwrap();
    let refused = import(&dir.join("Loop.mp3"), &dir.join("samples"), 48000).unwrap_err();
    assert!(refused.starts_with("Loop.mp3: MP3 files"), "{refused}");
    assert!(!dir.join("samples").exists(), "nothing stored");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_long_recording_is_trimmed_with_a_fade_not_refused() {
    let dir = scratch("trim");
    let rate = 8000;
    std::fs::write(
        dir.join("Swell.wav"),
        pcm_wav(rate, 16, &[vec![0.5; 25 * rate as usize]]),
    )
    .unwrap();
    let imported = import(&dir.join("Swell.wav"), &dir.join("samples"), rate).unwrap();
    assert!(imported.trimmed);
    let left = imported.pcm.channel(0).unwrap();
    assert_eq!(left.len(), 15 * rate as usize);
    assert_eq!(*left.last().unwrap(), 0.0, "faded to nothing");
    assert!((left[left.len() - 81] - 0.5).abs() < 1e-3, "full until the fade");
    assert!(left[left.len() - 40] < 0.4, "fading");
    let stored = decode(&std::fs::read(stored_path(&dir.join("samples"), &imported.hash)).unwrap())
        .unwrap();
    assert_eq!(stored.frames(), 15 * rate as usize);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_store_keeps_one_copy_of_each_recording() {
    let dir = scratch("store");
    let store = dir.join("samples");
    let tone = sine(44100, 100.0, 0.3, 0.8);
    std::fs::write(dir.join("Kick.wav"), pcm_wav(44100, 16, &[tone.clone()])).unwrap();
    std::fs::write(dir.join("Kick copy.wav"), pcm_wav(44100, 16, &[tone.clone()])).unwrap();
    // The same sound as a 16-bit AIFF is the same recording too.
    std::fs::write(dir.join("Kick.aif"), aiff16(&tone)).unwrap();
    let a = import(&dir.join("Kick.wav"), &store, 48000).unwrap();
    let b = import(&dir.join("Kick copy.wav"), &store, 48000).unwrap();
    let c = import(&dir.join("Kick.aif"), &store, 48000).unwrap();
    assert!(!a.existed && b.existed && c.existed);
    assert_eq!((a.hash == b.hash, b.hash == c.hash), (true, true));
    assert_eq!((a.name.as_str(), b.name.as_str()), ("Kick.wav", "Kick copy.wav"));
    let files: Vec<_> = std::fs::read_dir(&store)
        .unwrap()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert_eq!(files.len(), 1, "one stored copy");
    // The stored file is named by its own bytes' hash.
    assert_eq!(sha256(&std::fs::read(files[0].path()).unwrap()), a.hash);
    // A different sound is another copy.
    std::fs::write(dir.join("Snare.wav"), pcm_wav(44100, 16, &[sine(44100, 200.0, 0.2, 0.5)]))
        .unwrap();
    let d = import(&dir.join("Snare.wav"), &store, 48000).unwrap();
    assert_ne!(d.hash, a.hash);
    // The original moved away: the stored sample still loads.
    std::fs::remove_file(dir.join("Kick.wav")).unwrap();
    let pcm = load(&store, &a.hash, 48000).unwrap();
    assert_eq!(pcm.info().frames, a.pcm.info().frames);
    assert_eq!(pcm.channel(0), a.pcm.channel(0));
    assert!(load(&store, &"0".repeat(64), 48000)
        .err()
        .unwrap()
        .contains("missing"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn user_kits_save_list_load_rename_and_delete() {
    let dir = scratch("kits");
    let kits = Kits::new(dir.join("drum-kits"));
    assert!(kits.list().is_empty());
    let mut machine = DrumMachine::default();
    machine
        .apply(&note_core::drum_machine::DrumEdit::SetSample {
            voice: 0,
            sample: Some(PadSample::new(&"cd".repeat(32), "Kick 7.wav").unwrap()),
        })
        .unwrap();
    let sound = machine.kit_sound();
    let a = kits.save("  My   kit ", sound.clone()).unwrap();
    assert_eq!((a.id.as_str(), a.name.as_str()), ("user-1", "My kit"));
    let b = kits.save("Dusty", DrumMachine::default().kit_sound()).unwrap();
    assert_eq!(b.id, "user-2");
    assert!(kits.save("   ", sound.clone()).is_err());
    let listed = kits.list();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0], a);
    assert_eq!(kits.get("user-1").unwrap().sound, sound);
    kits.rename("user-1", "Boom room").unwrap();
    assert_eq!(kits.get("user-1").unwrap().name, "Boom room");
    let trash = |file: &Path| crate::trash::move_to_trash(file, Some(&dir.join("bin")));
    assert!(kits.delete("user-2", |_| Err(std::io::Error::other("no Trash"))).is_err());
    assert!(kits.get("user-2").is_some(), "the Trash refused: the kit stays");
    kits.delete("user-2", trash).unwrap();
    assert_eq!(kits.delete("user-1", trash).unwrap(), "Boom room");
    assert!(kits.list().is_empty());
    assert!(kits.delete("user-1", trash).is_err());
    assert!(dir.join("bin/user-1.json").is_file(), "in the Trash");
    // Ids are never reused, not even when the highest is in the Trash; and a
    // kit put back from there is listed again.
    assert_eq!(kits.save("Again", sound).unwrap().id, "user-3");
    std::fs::rename(dir.join("bin/user-1.json"), dir.join("drum-kits/user-1.json")).unwrap();
    assert_eq!(kits.get("user-1").unwrap().name, "Boom room");
    assert!(!valid_user_kit("note-kit-dust") && !valid_user_kit("user-") && valid_user_kit("user-12"));
    // A broken file is skipped, not fatal.
    std::fs::write(dir.join("drum-kits/user-9.json"), "{nope").unwrap();
    assert_eq!(kits.list().len(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A kit from a kit file: the kept kit with that sound is the answer
/// (whatever it is called now); another sound under a kept name gets the
/// next free name; nothing kept is changed.
#[test]
fn an_adopted_kit_is_the_kept_one_or_a_new_one_with_a_free_name() {
    let dir = scratch("adopt");
    let kits = Kits::new(dir.join("drum-kits"));
    let mut machine = DrumMachine::default();
    machine
        .apply(&note_core::drum_machine::DrumEdit::SetSample {
            voice: 0,
            sample: Some(PadSample::new(&"ab".repeat(32), "Kick.wav").unwrap()),
        })
        .unwrap();
    let sampled = machine.kit_sound();
    let (first, existed) = kits.adopt("Basement", sampled.clone()).unwrap();
    assert_eq!((first.id.as_str(), first.name.as_str(), existed), ("user-1", "Basement", false));
    kits.rename("user-1", "Mine now").unwrap();
    let (again, existed) = kits.adopt("Basement", sampled.clone()).unwrap();
    assert_eq!((again.id.as_str(), again.name.as_str(), existed), ("user-1", "Mine now", true));
    let plain = DrumMachine::default().kit_sound();
    kits.save("Basement", plain.clone()).unwrap();
    let (other, existed) = kits.adopt("Basement", {
        let mut s = plain.clone();
        s.voices[3].level = 0.33;
        s
    })
    .unwrap();
    assert_eq!((other.name.as_str(), existed), ("Basement 2", false));
    assert_eq!(kits.get("user-2").unwrap().sound, plain, "the kept kit is untouched");
    assert_eq!(kits.list().len(), 3);
    assert!(kits.adopt("   ", plain).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
