//! An audio track feeds sidechain keys like any track: a sung take, read
//! from a WAV file, enters track 2's audio-input bus exactly as the
//! renderer routes it (unity preset), while the piano on track 1 carries
//! the `make-room-for-the-voice` attitude keyed `{"track": 1}`. The
//! piano's 1-4 kHz presence band dips while the voice sings and recovers
//! when it rests. The piano's own output is isolated by rendering the
//! voice alone and subtracting (everything after the buses is linear here).
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{input_bus, COUNT};
use note_dsp::mixer::{Configuration, Mixer, Monitor};
use note_dsp::strip::{Band, Parameters};
use note_instrument::chain::{character, compile_character, NoFiles};
use note_native_audio::audio_input::{read_wav, WavWriter};
use note_native_audio::render::input_profile;
use std::f64::consts::TAU;

const RATE: f64 = 48000.0;

fn mixer() -> Mixer {
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let band = |kind, frequency, q| Band { kind, frequency, q };
    Mixer::with_buses(
        Configuration {
            rate: RATE,
            frame: 0,
            bands: [
                band(FilterKind::Lowshelf, 120.0, 1.0),
                band(FilterKind::Peaking, 1000.0, 0.8),
                band(FilterKind::Highshelf, 6000.0, 1.0),
            ],
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.0,
            monitor: Monitor {
                volume: 1.0,
                muted: true,
            },
        },
        room,
        &note_audio_render::instruments().unwrap().bus_profiles(),
    )
    .unwrap()
}
fn singing(t: f64) -> bool {
    (0.5..1.5).contains(&t) || (2.5..3.0).contains(&t)
}
/// A vowel-ish voice: 220 Hz with formants near 700 Hz and 2.4 kHz.
fn voice(t: f64) -> f32 {
    if !singing(t) {
        return 0.0;
    }
    let f0 = 220.0 * (1.0 + 0.004 * (TAU * 5.5 * t).sin());
    let mut v = 0.0;
    for k in 1..=14 {
        let f = f0 * k as f64;
        let formant = (-((f - 700.0) / 300.0).powi(2)).exp()
            + 0.6 * (-((f - 2400.0) / 500.0).powi(2)).exp()
            + 0.05;
        v += formant * (TAU * f * t).sin() / k as f64;
    }
    (0.08 * v) as f32
}
fn piano(t: f64) -> f32 {
    (0.05 * (TAU * 200.0 * t).sin()
        + 0.03 * (TAU * 2500.0 * t).sin()
        + 0.02 * (TAU * 8000.0 * t).sin()) as f32
}
fn amplitude(x: &[f64], hz: f64) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for (n, v) in x.iter().enumerate() {
        let (a, b) = (TAU * hz * n as f64 / RATE).sin_cos();
        s += v * a;
        c += v * b;
    }
    2.0 * s.hypot(c) / x.len() as f64
}

#[test]
fn the_piano_makes_room_for_a_sung_audio_track() {
    let n = (4.2 * RATE) as usize;
    // The take on disk, as the recorder writes it, and read back.
    let dir = std::env::temp_dir().join(format!("note-sidechain-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("take-1.wav");
    let _ = std::fs::remove_file(&path);
    let mut wav = WavWriter::create(&path, RATE as u32, 1).unwrap();
    let samples: Vec<f32> = (0..n).map(|i| voice(i as f64 / RATE)).collect();
    wav.write_frames(&samples).unwrap();
    wav.finish().unwrap();
    let take = read_wav(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    let room = compile_character(character("make-room-for-the-voice").unwrap()).unwrap();
    let piano_bus = COUNT;
    let voice_bus = input_bus(1);
    let render = |with_piano: bool| -> Vec<f64> {
        let mut m = mixer();
        let chain = room.prepare(RATE, room.info().axes, &NoFiles).unwrap();
        m.configure_bus(
            piano_bus,
            note_audio_render::instruments().unwrap().bus_profiles()[7],
            Some(chain),
        )
        .unwrap();
        // The audio track's input bus as the renderer prepares it.
        m.configure_bus(voice_bus, input_profile(), None).unwrap();
        m.activate(0, piano_bus).unwrap();
        m.activate(1, voice_bus).unwrap();
        let mut out = Vec::with_capacity(n);
        for (i, v) in take.samples.iter().enumerate() {
            let t = i as f64 / RATE;
            if with_piano {
                let p = piano(t);
                m.add(0, piano_bus, [p, p]).unwrap();
            }
            m.add(1, voice_bus, [*v, *v]).unwrap();
            out.push(f64::from(
                m.process([0.0; 2], [0.0; 2]).unwrap().master_strip[0],
            ));
        }
        assert_eq!(
            m.key_cycles(),
            0,
            "the voice track's bus runs before its key"
        );
        out
    };
    let both = render(true);
    let alone = render(false);
    let piano_out: Vec<f64> = both.iter().zip(&alone).map(|(a, b)| a - b).collect();
    let level = |t0: f64, t1: f64, hz: f64| {
        20.0 * amplitude(&piano_out[(t0 * RATE) as usize..(t1 * RATE) as usize], hz).log10()
    };
    let dip = |hz: f64, w: (f64, f64)| level(w.0, w.1, hz) - level(0.2, 0.45, hz);
    let sung = (0.9, 1.4);
    let (low, presence, air) = (dip(200.0, sung), dip(2500.0, sung), dip(8000.0, sung));
    println!(
        "voice on the audio track: 200 Hz {low:.2} dB, 2.5 kHz {presence:.2} dB, 8 kHz {air:.2} dB"
    );
    assert!(
        presence < low - 1.5,
        "presence band dips: {presence} vs {low}"
    );
    assert!(presence < -2.0, "the presence band makes room: {presence}");
    for hz in [200.0, 2500.0, 8000.0] {
        let rested = dip(hz, (2.3, 2.48));
        assert!(
            rested.abs() < 0.3,
            "{hz} Hz recovers when the voice rests: {rested}"
        );
    }
}
