//! Seeded native Reed 71 MIDI listening test. No device, user library or MIDI port.
//! cargo run --release --example reed_touch -- clip.wav dry|plate|stock [definition.json]
//! Both comparison modes bypass the built-in room in memory. Plate then adds
//! the factory Seventies plate rack. Stock leaves the selected patch untouched.
use note_core::{loop_format::RackStrip, rack::RackAction};
use note_native_audio::{
    audio_input::WavWriter,
    control::{Choice, Host, MidiPlayer},
    render::{Renderer, SeededEntropy},
};
use std::path::Path;

const RATE: u32 = 48_000;
const ID: &str = "note-reed-71";

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert!(
        matches!(args.len(), 2 | 3),
        "OUT.wav dry|plate|stock [note-reed-71.json]"
    );
    let mode = args[1].as_str();
    assert!(matches!(mode, "dry" | "plate" | "stock"));
    let mut patch = args
        .get(2)
        .map(|p| std::fs::read_to_string(p).unwrap())
        .unwrap_or_else(|| note_instrument::suite(ID).unwrap().to_owned());
    if mode != "stock" {
        let mut doc: serde_json::Value = serde_json::from_str(&patch).unwrap();
        doc.as_object_mut().unwrap().remove("environment");
        doc["controls"]["defaults"]["reverb"] = 0.0.into();
        patch = doc.to_string();
    }
    let _seed = SeededEntropy::enter(71);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let shared = port.shared.clone();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    host.put_instrument(ID, &patch).unwrap();
    host.select_instrument(Choice::Custom(ID.into())).unwrap();
    if mode != "stock" {
        let mut settings = host.snapshot().sound;
        settings.reverb = 0.0;
        host.set_sound(settings).unwrap();
    }
    if mode == "plate" {
        host.rack(
            RackAction::Load {
                strip: RackStrip::Track(0),
                chain: "seventies-plate".into(),
            },
            None,
        )
        .unwrap();
    }
    let mut midi = MidiPlayer::default();
    let mut messages = Vec::new();
    let mut note = |at: usize, key, velocity, duration| {
        messages.push((at, [0x90, key, velocity]));
        messages.push((at + duration, [0x80, key, 0]));
    };
    // MIDI velocities and times (ms) stay identical across renders.
    // The same C with three touches, then two attacks on the same Am9.
    for (i, velocity) in [35, 73, 112].into_iter().enumerate() {
        note(150 + i * 700, 60, velocity, 475);
    }
    for (at, velocity) in [(2250, 44), (3450, 103)] {
        for key in [45, 52, 55, 60, 64, 71] {
            note(at, key, velocity, 810);
        }
    }
    // Climb out of Fmaj9 into a firm Cmaj9 and let the tails settle.
    for (i, key) in [41, 48, 52, 57, 60, 64, 67, 71].into_iter().enumerate() {
        note(4650 + i * 180, key, 32 + 11 * i as u8, 300);
    }
    for key in [48, 55, 59, 62, 64, 67] {
        note(6250, key, 98, 870);
    }
    messages.sort_by_key(|&(at, _)| at);

    let mut pcm = Vec::new();
    let mut render = |host: &mut Host, ms: usize| {
        let mut frames = ms * RATE as usize / 1000;
        while frames != 0 {
            let n = frames.min(240);
            let mut block = [0.0f32; 480];
            renderer.output(&mut block[..2 * n], 2, true);
            host.pump(host.now()).unwrap();
            assert!(shared.fault().is_none());
            pcm.extend_from_slice(&block[..2 * n]);
            frames -= n;
        }
    };
    render(&mut host, 500);
    let mut previous = 0;
    for (at, packet) in messages {
        render(&mut host, at - previous);
        midi.packet(&mut host, &packet).unwrap();
        previous = at;
    }
    render(&mut host, 8400 - previous);
    assert!(midi.held().is_empty() && midi.pedalled().is_empty());
    assert_eq!(host.cleanup()["refusedVoiceStarts"], 0);
    let pcm = &pcm[RATE as usize..]; // omit 500 ms stereo setup
    assert!(pcm.iter().all(|x| x.is_finite() && x.abs() < 0.9999));
    assert!(pcm.iter().any(|x| x.abs() > 0.01));
    let mut file = WavWriter::create(Path::new(&args[0]), RATE, 2).unwrap();
    file.write_frames(pcm).unwrap();
    assert_eq!(file.finish().unwrap(), 403_200);
}
