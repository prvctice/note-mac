//! The finishes on a quiet, a loud and a drum-heavy song: each lands on its
//! loudness (the loud one, already above both, stays about where it was) and
//! under its ceiling at 44.1 and 48 kHz; As is is the bounce
//! untouched; Listen…'s excerpts are matched; Stop leaves nothing.
use super::tests::{fixture, scratch, with_drums};
use super::*;
use crate::audio_input::read_wav;
use note_core::mixer::Patch;
use note_dsp::loudness::{Loudness, TruePeak};
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(super) enum Material {
    Quiet,
    Loud,
    Drums,
}
pub(super) const MATERIALS: [Material; 3] = [Material::Quiet, Material::Loud, Material::Drums];

pub(super) fn material(dir: &Path, kind: Material, rate: u32, bars: usize) -> (Song, Setup) {
    let (mut song, mut setup) = fixture(dir, bars);
    setup.rate = rate;
    let mut level = |strip: &str, level: f64| {
        let patch = Patch {
            level: Some(level),
            ..Default::default()
        };
        song.settings.mixer.set(strip, &patch).unwrap();
    };
    match kind {
        Material::Quiet => level("master", -20.0),
        Material::Loud => {
            level("master", 6.0);
            level("track0", 6.0);
            with_drums(&mut song);
        }
        Material::Drums => {
            level("track0", -24.0);
            level("track1", -24.0);
            level("master", 3.0);
            with_drums(&mut song);
        }
    }
    (song, setup)
}

fn export(song: &Song, setup: &Setup, finish: Finish, path: &Path) -> Vec<[f32; 2]> {
    write_audio_finished(
        song.clone(),
        setup,
        Codec::Wav(Format::Float32),
        finish,
        path,
        None,
        &mut |_| {},
    )
    .unwrap();
    let wav = read_wav(path).unwrap();
    assert_eq!(wav.rate, setup.rate);
    wav.samples.chunks(2).map(|f| [f[0], f[1]]).collect()
}
/// Loudness (LUFS) and true peak (dBTP).
fn levels(frames: &[[f32; 2]], rate: u32) -> (f64, f64) {
    let (mut loudness, mut peak) = (Loudness::new(f64::from(rate)), TruePeak::new());
    for f in frames {
        loudness.push(f[0], f[1]);
        peak.push(f[0], f[1]);
    }
    (loudness.integrated().unwrap(), peak.db())
}

#[test]
fn finished_exports_land_on_their_loudness_under_the_ceiling_and_never_turn_a_song_down() {
    for rate in [44_100, 48_000] {
        for kind in MATERIALS {
            let dir = scratch(&format!("finish-{rate}-{kind:?}"));
            let (song, setup) = material(&dir, kind, rate, 4);
            let plain = export(&song, &setup, Finish::AsIs, &dir.join("asis.wav"));
            let (before, _) = levels(&plain, rate);
            for finish in [Finish::Warm, Finish::Loud] {
                let done = export(&song, &setup, finish, &dir.join(format!("{finish:?}.wav")));
                assert_eq!(done.len(), plain.len(), "the same length, the same timing");
                let (lufs, dbtp) = levels(&done, rate);
                let target = finish.target_lufs().unwrap();
                eprintln!(
                    "{rate} {kind:?} {finish:?}: {before:.2} -> {lufs:.2} LUFS, {dbtp:.2} dBTP"
                );
                if matches!(kind, Material::Loud) {
                    assert!(before > -9.0, "louder than both feels: {before:.2}");
                    assert!(
                        lufs >= before - 1.2 && lufs <= before + 0.2,
                        "{rate} {finish:?}: {before:.2} -> {lufs:.2} LUFS"
                    );
                } else {
                    assert!(
                        (lufs - target).abs() <= 0.5,
                        "{rate} {kind:?} {finish:?}: {lufs:.2} LUFS"
                    );
                }
                assert!(
                    dbtp <= CEILING_DBTP,
                    "{rate} {kind:?} {finish:?}: {dbtp:.3} dBTP"
                );
            }
            fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// The receipt's loudness is the written file's.
#[test]
fn an_audio_export_reports_the_loudness_of_its_file() {
    let dir = scratch("finish-reading");
    let (song, setup) = material(&dir, Material::Drums, 48_000, 2);
    let path = dir.join("song.wav");
    let rendered = write_audio_finished(song, &setup, Codec::Wav(Format::Float32), Finish::AsIs, &path, None, &mut |_| {}).unwrap();
    let wav = read_wav(&path).unwrap();
    let frames: Vec<[f32; 2]> = wav.samples.chunks(2).map(|f| [f[0], f[1]]).collect();
    let (lufs, dbtp) = levels(&frames, 48_000);
    assert!((f64::from(rendered.loudness.unwrap()) - lufs).abs() < 0.01, "{lufs}");
    assert!((f64::from(rendered.true_peak.unwrap()) - dbtp).abs() < 0.01, "{dbtp}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn as_is_is_the_export_byte_for_byte_and_a_stop_leaves_nothing() {
    let dir = scratch("finish-asis");
    let (song, setup) = material(&dir, Material::Drums, 48_000, 2);
    for codec in [Codec::Wav(Format::Pcm24), Codec::Flac, Codec::Aiff] {
        write_audio(song.clone(), &setup, codec, &dir.join("plain"), &mut |_| {}).unwrap();
        write_audio_finished(
            song.clone(),
            &setup,
            codec,
            Finish::AsIs,
            &dir.join("asis"),
            None,
            &mut |_| {},
        )
        .unwrap();
        assert!(
            fs::read(dir.join("plain")).unwrap() == fs::read(dir.join("asis")).unwrap(),
            "{codec:?}"
        );
    }
    // Stopped as the render ends, inside the mastering passes.
    let stop: Stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let path = dir.join("stopped.wav");
    let error = write_audio_finished(
        song,
        &setup,
        Codec::Wav(Format::Pcm24),
        Finish::Loud,
        &path,
        Some(stop),
        &mut |stage| {
            if matches!(stage, Stage::Rendering(done) if done >= 0.8) {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
        },
    )
    .unwrap_err();
    assert_eq!(error, STOPPED);
    assert!(!path.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn warm_tilts_to_the_lows_and_loud_takes_the_peaks_down() {
    let dir = scratch("finish-character");
    let (song, setup) = material(&dir, Material::Drums, 48_000, 4);
    // Each at unit energy, so only the balance is compared.
    let tilt = |frames: &[[f32; 2]]| {
        use note_dsp::biquad::{Biquad, Coefficients, Kind};
        let energy = |kind, hz| {
            let mut f = Biquad::new(Coefficients::new(kind, 48_000.0, hz, 0.0, 0.0).unwrap());
            frames
                .iter()
                .map(|x| f64::from(f.process(x[0])).powi(2))
                .sum::<f64>()
        };
        10.0 * (energy(Kind::Lowpass, 250.0) / energy(Kind::Highpass, 4000.0)).log10()
    };
    let crest = |frames: &[[f32; 2]]| {
        let peak = frames
            .iter()
            .fold(0f32, |p, f| p.max(f[0].abs()).max(f[1].abs()));
        let rms = (frames.iter().map(|f| f64::from(f[0]).powi(2)).sum::<f64>()
            / frames.len() as f64)
            .sqrt();
        20.0 * (f64::from(peak) / rms).log10()
    };
    let plain = export(&song, &setup, Finish::AsIs, &dir.join("a.wav"));
    let warm = export(&song, &setup, Finish::Warm, &dir.join("w.wav"));
    let loud = export(&song, &setup, Finish::Loud, &dir.join("l.wav"));
    eprintln!(
        "tilt {:.2} -> {:.2}, crest {:.2} -> {:.2}",
        tilt(&plain),
        tilt(&warm),
        crest(&plain),
        crest(&loud)
    );
    let lift = tilt(&warm) - tilt(&plain);
    assert!(
        lift > 0.5 && lift < 4.0,
        "Warm leans low, gently: {lift:.2} dB"
    );
    assert!(crest(&loud) < crest(&plain) - 2.0, "Loud is denser");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn listen_plays_the_same_stretch_at_matched_loudness() {
    let dir = scratch("finish-listen");
    // 16 bars at 120 BPM: longer than the excerpt.
    let (song, setup) = material(&dir, Material::Loud, 44_100, 16);
    let excerpts = previews(song, &setup, None, &mut |_| {}).unwrap();
    let frames = (EXCERPT_SECONDS * 44_100.0) as usize;
    let measured: Vec<(f64, f64)> = excerpts
        .clips
        .iter()
        .map(|clip| {
            assert_eq!(clip.len(), frames * 2);
            let frames: Vec<_> = clip.chunks(2).map(|f| [f[0], f[1]]).collect();
            levels(&frames, 44_100)
        })
        .collect();
    for (lufs, dbtp) in &measured {
        assert!((lufs - measured[0].0).abs() <= 0.2, "{measured:?}");
        assert!(*dbtp <= CEILING_DBTP, "{measured:?}");
    }
    assert!(excerpts.clips[0] != excerpts.clips[1] && excerpts.clips[1] != excerpts.clips[2]);
    fs::remove_dir_all(dir).unwrap();
}
