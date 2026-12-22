//! Deterministic in-memory MIDI performance. Run before and after with
//! cargo run --release --example piano_pedal -- out.wav factory note-overtone
//! Use factory or the Pedal position (0..1) as the second argument. No audio device, external MIDI port or user library.
use note_native_audio::{
    audio_input::WavWriter,
    control::{
        sound::{SoundAction, SoundTarget},
        Choice, Host, MidiPlayer,
    },
    render::{Renderer, SeededEntropy},
};
use std::path::Path;

const RATE: u32 = 48_000;

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let id = args.get(2).map_or("note-overtone", String::as_str);
    assert!(matches!(id, "note-overtone" | "note-piano"));
    let _seed = SeededEntropy::enter(73);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let shared = port.shared.clone();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    host.put_instrument(id, note_instrument::suite(id).unwrap())
        .unwrap();
    host.select_instrument(Choice::Custom(id.into())).unwrap();
    if args[1] != "factory" {
        let pedal: f64 = args[1].parse().unwrap();
        assert!((0.0..=1.0).contains(&pedal));
        host.sound(SoundAction::Controls {
            target: SoundTarget::Track(0),
            values: vec![("k2".to_owned(), pedal)],
        })
        .unwrap();
    }
    let mut midi = MidiPlayer::default();
    let mut messages = Vec::new();
    let mut note = |at: usize, key, velocity, duration| {
        messages.push((at, [0x90, key, velocity]));
        messages.push((at + duration, [0x80, key, 0]));
    };
    // A held C, separated melody, connected thirds, and the same hand
    // landing on a pedal change. Times in milliseconds, no quantization.
    note(200, 60, 88, 650);
    for (i, key) in [55, 62, 67, 71, 69, 64, 60, 55].into_iter().enumerate() {
        note(2100 + i * 250, key, [86, 66, 74, 82][i % 4], 82);
    }
    for (i, (low, high)) in [(48, 64), (50, 65), (52, 67), (55, 71)]
        .into_iter()
        .enumerate()
    {
        note(4300 + i * 425, low, 60, 365);
        note(4315 + i * 425, high, 84, 372);
    }
    for (i, key) in [41, 48, 57, 60, 64, 67].into_iter().enumerate() {
        note(6300 + 75 * i, key, [73, 61, 59, 66, 75, 87][i], 180);
    }
    messages.extend([(6250, [0xb0, 64, 127]), (7340, [0xb0, 64, 0])]);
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
    render(&mut host, 9200 - previous);
    assert!(midi.held().is_empty() && midi.pedalled().is_empty());
    assert_eq!(host.cleanup()["refusedVoiceStarts"], 0);
    let pcm = &pcm[RATE as usize..]; // omit 500 ms stereo setup
    assert!(pcm.iter().all(|x| x.is_finite() && x.abs() < 0.9999));
    assert!(pcm.iter().any(|x| x.abs() > 0.01));
    let mut file = WavWriter::create(Path::new(&args[0]), RATE, 2).unwrap();
    file.write_frames(pcm).unwrap();
    assert_eq!(file.finish().unwrap(), 441_600);
}
