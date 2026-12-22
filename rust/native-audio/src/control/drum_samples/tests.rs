use super::*;
use crate::render::{Renderer, BLOCK};
use note_core::looper::Command;
use std::path::Path;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-drum-host-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn fixture(dir: &Path) -> (Renderer, Host) {
    let (renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(8.0)).unwrap();
    host.set_loop_tempo(120.0).unwrap();
    host.set_drum_sample_store(dir.join("audio").join("samples"));
    host.set_drum_kit_directory(dir.join("drum-kits"));
    (renderer, host)
}
/// Render and pump for `seconds`: the output's left channel.
fn step(renderer: &mut Renderer, host: &mut Host, seconds: f64) -> Vec<f32> {
    let end = host.now() + seconds;
    let mut output = [0.0f32; BLOCK * 2];
    let mut heard = vec![];
    while host.now() < end {
        renderer.output(&mut output, 2, true);
        heard.extend(output.iter().step_by(2));
        host.pump(host.now()).unwrap();
    }
    heard
}
/// Pump until `done`. A sample loads on its own thread, which a busy Mac
/// may leave waiting: at most 60 s of audio, and at least 6 s of waiting.
fn until(renderer: &mut Renderer, host: &mut Host, done: impl Fn(&Host) -> bool) {
    for _ in 0..6000 {
        if done(host) {
            return;
        }
        step(renderer, host, 0.01);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("never ready");
}
/// A 16-bit mono WAV: a decaying `hz` sine burst.
fn burst(path: &Path, hz: f64) {
    let rate = 44100u32;
    let samples: Vec<i16> = (0..rate as usize / 2)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            (0.8 * (-t * 8.0).exp() * (std::f64::consts::TAU * hz * t).sin() * 32767.0) as i16
        })
        .collect();
    let data = samples.len() as u32 * 2;
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, out).unwrap();
}
fn machine(host: &Host) -> drum_machine::DrumMachine {
    host.song_drums().cloned().unwrap_or_default()
}
fn kick_pattern(host: &mut Host) {
    host.drum_edit(
        DrumEdit::Paint {
            pattern: 0,
            voice: 0,
            steps: vec![0, 8],
            on: true,
            velocity: None,
        },
        None,
    )
    .unwrap();
}
fn rms(s: &[f32]) -> f32 {
    (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
}

#[test]
fn a_file_goes_on_a_pad_plays_undoes_and_clears_back_to_the_kit() {
    let dir = scratch("import");
    let (mut renderer, mut host) = fixture(&dir);
    kick_pattern(&mut host);
    step(&mut renderer, &mut host, 0.1);
    burst(&dir.join("Big Kick.wav"), 100.0);
    host.drum_sample_action(DrumSampleAction::SetPadSample {
        voice: 0,
        path: dir.join("Big Kick.wav"),
    })
    .unwrap();
    assert_eq!(host.drum_imports(), vec![0]);
    until(&mut renderer, &mut host, |h| h.drum_imports().is_empty());
    let m = machine(&host);
    let sample = m.voice_sample(0).cloned().expect("on the pad");
    assert_eq!(sample.name, "Big Kick.wav");
    assert!(dir.join("audio/samples").join(format!("{}.wav", sample.hash)).is_file());
    assert!(host.drum_sample_token(&sample.hash).is_some(), "resident");
    let snapshot = host.drum_sample_snapshot();
    assert_eq!(
        snapshot.pads[0],
        PadSource::Sample {
            name: "Big Kick.wav".into(),
            missing: false,
            loading: false
        }
    );
    assert_eq!(snapshot.pads[1], PadSource::Synth);
    // It plays: the pattern with the sample differs from the kit's.
    host.loop_command(Command::Play).unwrap();
    let sampled = step(&mut renderer, &mut host, 1.0);
    host.loop_command(Command::Stop(String::new())).unwrap();
    step(&mut renderer, &mut host, 0.5);
    assert!(rms(&sampled) > 0.01, "it sounds: {}", rms(&sampled));
    // Undo takes it off the pad; Redo puts it back.
    host.loop_command(Command::Undo).unwrap();
    assert_eq!(machine(&host).voice_sample(0), None);
    host.loop_command(Command::Redo).unwrap();
    assert_eq!(machine(&host).voice_sample(0), Some(&sample));
    // Clearing goes back to the kit, and the recording is handed back.
    host.drum_sample_action(DrumSampleAction::ClearPadSample { voice: 0 })
        .unwrap();
    assert_eq!(machine(&host).voice_sample(0), None);
    assert!(!machine(&host).uses_samples());
    until(&mut renderer, &mut host, |h| h.drum_samples_live() == 0);
    host.loop_command(Command::Play).unwrap();
    let kit = step(&mut renderer, &mut host, 1.0);
    host.loop_command(Command::Stop(String::new())).unwrap();
    step(&mut renderer, &mut host, 0.3);
    let n = sampled.len().min(kit.len());
    let diff: Vec<f32> = sampled[..n].iter().zip(&kit[..n]).map(|(a, b)| a - b).collect();
    assert!(rms(&diff) > 0.005, "the sample is not the kit's kick");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_refused_file_leaves_the_pad_and_says_why() {
    let dir = scratch("refused");
    let (mut renderer, mut host) = fixture(&dir);
    kick_pattern(&mut host);
    std::fs::write(dir.join("Loop.mp3"), b"ID3\x04 not audio").unwrap();
    host.drum_sample_action(DrumSampleAction::SetPadSample {
        voice: 2,
        path: dir.join("Loop.mp3"),
    })
    .unwrap();
    until(&mut renderer, &mut host, |h| h.drum_imports().is_empty());
    let notice = host.drum_sample_snapshot().notice.unwrap();
    assert!(notice.contains("MP3 files can't go on a pad"), "{notice}");
    assert_eq!(machine(&host).voice_sample(2), None);
    assert!(host
        .drum_sample_action(DrumSampleAction::SetPadSample {
            voice: 12,
            path: dir.join("x.wav"),
        })
        .is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_sample_plays_the_kit_and_is_reported_once() {
    let dir = scratch("missing");
    let (mut renderer, mut host) = fixture(&dir);
    kick_pattern(&mut host);
    let ghost = PadSample::new(&"ef".repeat(32), "Gone.wav").unwrap();
    host.drum_edit(
        DrumEdit::SetSample {
            voice: 0,
            sample: Some(ghost.clone()),
        },
        None,
    )
    .unwrap();
    until(&mut renderer, &mut host, |h| h.drum_samples_ready());
    assert_eq!(
        host.drum_sample_snapshot().pads[0],
        PadSource::Sample {
            name: "Gone.wav".into(),
            missing: true,
            loading: false
        }
    );
    assert!(host.drum_sample_snapshot().notice.unwrap().contains("Gone.wav"));
    host.loop_command(Command::Play).unwrap();
    let heard = step(&mut renderer, &mut host, 1.0);
    host.loop_command(Command::Stop(String::new())).unwrap();
    step(&mut renderer, &mut host, 0.3);
    assert!(rms(&heard) > 0.01, "the kit's kick plays");
    let reports = host
        .events
        .iter()
        .filter(|e| e["kind"] == "drum-sample-missing")
        .count();
    assert_eq!(reports, 1, "reported once");
    // The song is unchanged: it still names its sample.
    assert_eq!(machine(&host).voice_sample(0), Some(&ghost));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn user_kits_save_load_with_their_samples_and_deleting_one_breaks_no_song() {
    let dir = scratch("kits");
    let (mut renderer, mut host) = fixture(&dir);
    kick_pattern(&mut host);
    burst(&dir.join("Snare.wav"), 220.0);
    host.drum_sample_action(DrumSampleAction::SetPadSample {
        voice: 2,
        path: dir.join("Snare.wav"),
    })
    .unwrap();
    until(&mut renderer, &mut host, |h| h.drum_imports().is_empty());
    host.drum_edit(
        DrumEdit::SetVoice {
            voice: 2,
            change: drum_machine::VoiceChange {
                tune: Some(5.0),
                ..Default::default()
            },
        },
        None,
    )
    .unwrap();
    let saved = host
        .drum_sample_action(DrumSampleAction::SaveKit {
            name: "Basement samples".into(),
        })
        .unwrap()
        .kit
        .unwrap();
    // The song's drums are that kit now, unchanged since (A2).
    assert_eq!(machine(&host).saved_kit(), Some(saved.as_str()));
    assert!(!machine(&host).kit_changed());
    let kits = host.drum_kit_list();
    assert_eq!(kits.len(), note_instrument::KITS.len() + 1);
    assert_eq!(
        kits.last().unwrap(),
        &KitEntry {
            id: saved.clone(),
            name: "Basement samples".into(),
            user: true
        }
    );
    let snare = machine(&host).voice_sample(2).cloned().unwrap();
    // Back to a plain stock kit, then the user kit again.
    host.drum_sample_action(DrumSampleAction::ClearPadSample { voice: 2 })
        .unwrap();
    host.drum_sample_action(DrumSampleAction::LoadKit {
        id: "note-kit-dust".into(),
    })
    .unwrap();
    assert_eq!(machine(&host).kit, "note-kit-dust");
    assert_eq!(machine(&host).saved_kit(), None, "a stock kit names none of yours");
    host.drum_sample_action(DrumSampleAction::LoadKit { id: saved.clone() })
        .unwrap();
    let m = machine(&host);
    assert_eq!(m.saved_kit(), Some(saved.as_str()));
    assert!(!m.kit_changed());
    assert_eq!(m.voice_sample(2), Some(&snare));
    assert_eq!(m.voices[2].tune, 5.0);
    assert_eq!(m.kit, note_instrument::DEFAULT_KIT, "the kit under its samples");
    until(&mut renderer, &mut host, |h| h.drum_samples_ready());
    assert!(host.drum_sample_token(&snare.hash).is_some());
    // Loading a kit is one undo step.
    host.loop_command(Command::Undo).unwrap();
    assert_eq!(machine(&host).voice_sample(2), None);
    host.loop_command(Command::Redo).unwrap();
    // Rename, then delete: the song keeps its sample.
    host.drum_sample_action(DrumSampleAction::RenameKit {
        id: saved.clone(),
        name: "Snares".into(),
    })
    .unwrap();
    assert_eq!(host.drum_kit_list().last().unwrap().name, "Snares");
    crate::drum_sample::Kits::new(dir.join("drum-kits"))
        .delete(&saved, |file| crate::trash::move_to_trash(file, Some(&dir.join("bin"))))
        .unwrap();
    host.drum_sample_action(DrumSampleAction::ReadKits).unwrap();
    assert_eq!(host.drum_kit_list().len(), note_instrument::KITS.len());
    assert_eq!(machine(&host).voice_sample(2), Some(&snare));
    assert!(host
        .drum_sample_action(DrumSampleAction::LoadKit { id: saved })
        .is_err());
    // Stock kits are never touched.
    assert!(host.drum_kit_list().iter().all(|k| !k.user));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn save_kit_updates_a_user_kit_in_place_and_songs_keep_their_sounds() {
    let dir = scratch("update");
    let (mut renderer, mut host) = fixture(&dir);
    kick_pattern(&mut host);
    burst(&dir.join("Snare.wav"), 220.0);
    host.drum_sample_action(DrumSampleAction::SetPadSample { voice: 2, path: dir.join("Snare.wav") }).unwrap();
    until(&mut renderer, &mut host, |h| h.drum_imports().is_empty());
    let first = machine(&host).voice_sample(2).cloned().unwrap();
    let id = host.drum_sample_action(DrumSampleAction::SaveKit { name: "Garage tape".into() }).unwrap().kit.unwrap();
    let file = dir.join("drum-kits").join(format!("{id}.json"));
    let listed = host.drum_kit_list().len();
    // The song's pads change: another snare, a tune.
    burst(&dir.join("Snare 2.wav"), 330.0);
    host.drum_sample_action(DrumSampleAction::SetPadSample { voice: 2, path: dir.join("Snare 2.wav") }).unwrap();
    until(&mut renderer, &mut host, |h| h.drum_imports().is_empty());
    host.drum_edit(DrumEdit::SetVoice { voice: 2, change: drum_machine::VoiceChange { tune: Some(-3.0), ..Default::default() } }, None).unwrap();
    let second = machine(&host).voice_sample(2).cloned().unwrap();
    assert_ne!(first, second);
    let revision = host.loop_revision();
    let receipt = host.drum_sample_action(DrumSampleAction::UpdateKit { id: id.clone() }).unwrap();
    assert_eq!(receipt.kit.as_deref(), Some(id.as_str()), "the same kit");
    assert_eq!(host.drum_kit_list().len(), listed, "no new kit");
    assert_eq!(host.drum_kit_list().last().unwrap().name, "Garage tape", "its name stays");
    // Saving names the kit in the song (A2: its revision moves) but is no
    // undo step: the two undos below reach the earlier sound.
    assert!(host.loop_revision() > revision, "the song names the kit it was saved as");
    assert_eq!(machine(&host).saved_kit(), Some(id.as_str()));
    assert!(!machine(&host).kit_changed());
    assert!(file.exists(), "its file stays");
    // Back to the first sound on the pad (an earlier song's state): it keeps playing its own sample.
    host.loop_command(Command::Undo).unwrap();
    host.loop_command(Command::Undo).unwrap();
    assert_eq!(machine(&host).voice_sample(2), Some(&first), "a song that used the kit's earlier sound keeps it");
    until(&mut renderer, &mut host, |h| h.drum_samples_ready());
    assert!(host.drum_sample_token(&first.hash).is_some(), "and it is still playable");
    // Loading the kit now gives its new sound.
    host.drum_sample_action(DrumSampleAction::LoadKit { id: id.clone() }).unwrap();
    assert_eq!(machine(&host).voice_sample(2), Some(&second));
    assert_eq!(machine(&host).voices[2].tune, -3.0);
    // A stock kit is never overwritten; nor a kit that is gone.
    let refused = host.drum_sample_action(DrumSampleAction::UpdateKit { id: note_instrument::DEFAULT_KIT.into() }).unwrap_err();
    assert!(refused.to_string().contains("Built-in kits can't be changed"), "{refused}");
    assert!(host.drum_sample_action(DrumSampleAction::UpdateKit { id: "user-999".into() }).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// A kit saved in one data folder, exported as a kit file and imported in
/// another while the music plays: the same kit, its samples on its pads;
/// the same file again is the kit already there; a kit of the same name and
/// another sound is never touched (the import is "… 2").
#[test]
fn a_kit_file_imported_elsewhere_is_the_same_kit_and_never_overwrites() {
    let (a, b) = (scratch("kit-file-a"), scratch("kit-file-b"));
    let (mut ra, mut ha) = fixture(&a);
    burst(&a.join("Snare.wav"), 220.0);
    ha.drum_sample_action(DrumSampleAction::SetPadSample { voice: 2, path: a.join("Snare.wav") })
        .unwrap();
    until(&mut ra, &mut ha, |h| h.drum_imports().is_empty());
    let saved = ha
        .drum_sample_action(DrumSampleAction::SaveKit { name: "Basement samples".into() })
        .unwrap()
        .kit
        .unwrap();
    let kit = crate::drum_sample::Kits::new(a.join("drum-kits")).get(&saved).unwrap();
    let file = a.join("Basement samples.notekit");
    let about = note_file::About { title: kit.name.clone(), app_version: "test".into() };
    note_file::pack_kit(&kit.name, &kit.sound, &note_file::DataDir::new(&a), &about, &mut std::fs::File::create(&file).unwrap())
        .unwrap();

    // B: the music plays; B has a kit of that name with another sound.
    let (mut rb, mut hb) = fixture(&b);
    kick_pattern(&mut hb);
    step(&mut rb, &mut hb, 0.1);
    hb.loop_command(Command::Play).unwrap();
    hb.drum_sample_action(DrumSampleAction::SaveKit { name: "Basement samples".into() }).unwrap();
    let theirs = std::fs::read(b.join("drum-kits/user-1.json")).unwrap();
    let import = |hb: &mut Host| {
        let mut store = note_file::DataDir::new(&b);
        let mut opened = note_file::inspect_kit(std::fs::File::open(&file).unwrap()).unwrap();
        opened.verify().unwrap();
        let plan = note_file::plan_import(&opened, &store).unwrap();
        let done = note_file::apply_import(&mut opened, &plan, &mut store).unwrap();
        let carried = note_file::kit_of(&opened).unwrap().clone();
        let receipt = hb
            .drum_sample_action(DrumSampleAction::AdoptKit { name: carried.name, sound: carried.sound })
            .unwrap();
        (receipt, done.installed)
    };
    let before = step(&mut rb, &mut hb, 0.5);
    let (first, written) = import(&mut hb);
    assert_eq!((first.kit.as_deref(), first.existed, written), (Some("user-2"), false, 1));
    let listed = hb.drum_kit_list();
    assert_eq!(listed.last().unwrap().name, "Basement samples 2", "a new name, theirs untouched");
    assert_eq!(std::fs::read(b.join("drum-kits/user-1.json")).unwrap(), theirs);
    // The same file again: the kit already there, nothing added.
    let (again, written) = import(&mut hb);
    assert_eq!((again.kit.as_deref(), again.existed, written), (Some("user-2"), true, 0));
    assert_eq!(hb.drum_kit_list(), listed);
    // It loads with its sample, the very bytes kept in A.
    hb.drum_sample_action(DrumSampleAction::LoadKit { id: "user-2".into() }).unwrap();
    let snare = machine(&hb).voice_sample(2).cloned().unwrap();
    assert_eq!(snare.hash, kit.sound.voices[2].sample.as_ref().unwrap().hash);
    until(&mut rb, &mut hb, |h| h.drum_samples_ready());
    assert!(hb.drum_sample_token(&snare.hash).is_some());
    assert_eq!(
        std::fs::read(crate::drum_sample::stored_path(&b.join("audio/samples"), &snare.hash)).unwrap(),
        std::fs::read(crate::drum_sample::stored_path(&a.join("audio/samples"), &snare.hash)).unwrap()
    );
    // The music never stopped.
    let after = step(&mut rb, &mut hb, 1.0);
    assert!(rms(&before) > 1e-4 && rms(&after) > 1e-4, "{} {}", rms(&before), rms(&after));
    std::fs::remove_dir_all(a).unwrap();
    std::fs::remove_dir_all(b).unwrap();
}
