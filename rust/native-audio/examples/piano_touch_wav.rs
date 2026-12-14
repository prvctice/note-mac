//! A Piano definition played as computer keys play it (the live host,
//! `positioned_on` at the computer keys' velocity 0.7, key-ups as typed),
//! rendered through the device callback to a WAV. Nothing is played.
//! `piano_touch_wav <definition.json> <out.wav>`
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, SeededEntropy};

const RATE: u32 = 48000;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let json = std::fs::read_to_string(&args[0]).unwrap();
    let _seeded = SeededEntropy::enter(7);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    port.shared.monitor_enabled.store(true, std::sync::atomic::Ordering::Release);
    let mut host = Host::interactive(port, RATE, Some(40.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters()).unwrap();
    host.put_instrument("note-piano", &json).unwrap();
    let mut out: Vec<f32> = Vec::new();
    let mut buffer = vec![0.0f32; 512];
    let mut until = |host: &mut Host, renderer: &mut Renderer, out: &mut Vec<f32>, t: f64| {
        while host.now() < t {
            renderer.output_to_device(&mut buffer, 2);
            out.extend_from_slice(&buffer);
            let now = host.now();
            host.pump(now).unwrap();
        }
    };
    until(&mut host, &mut renderer, &mut out, 0.05);
    host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
    until(&mut host, &mut renderer, &mut out, 0.5);
    let skip = out.len();
    // (key, seconds from the start, seconds held)
    let mut notes: Vec<(u8, f64, f64)> = Vec::new();
    for (i, key) in [45u8, 57, 69, 81].iter().enumerate() {
        notes.push((*key, 0.6 + 1.6 * i as f64, 0.6));
    }
    for (i, key) in [60u8, 62, 64, 67, 64, 62, 60, 55, 60].iter().enumerate() {
        notes.push((*key, 7.4 + 0.65 * i as f64, 0.5));
    }
    for (i, key) in [67u8, 64, 60, 64, 67, 72, 67, 64].iter().enumerate() {
        notes.push((*key, 14.0 + 0.4 * i as f64, 0.12));
    }
    let mut events: Vec<(f64, u8, bool)> = notes
        .iter()
        .flat_map(|&(k, s, h)| [(s, k, true), (s + h, k, false)])
        .collect();
    events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    for (t, key, on) in events {
        until(&mut host, &mut renderer, &mut out, 0.5 + t);
        if on {
            host.positioned_on(key, 0.7, None, None).unwrap();
        } else {
            host.player_off(key).unwrap();
        }
    }
    until(&mut host, &mut renderer, &mut out, 0.5 + 20.0);
    let _ = host.stop("piano touch wav");
    let x = &out[skip..];
    let (l, r): (Vec<f32>, Vec<f32>) = x.chunks(2).map(|s| (s[0], s[1])).unzip();
    let bytes = note_native_audio_wav(&l, &r);
    std::fs::write(&args[1], bytes).unwrap();
}

/// 32-bit float stereo WAV.
fn note_native_audio_wav(l: &[f32], r: &[f32]) -> Vec<u8> {
    let n = l.len() as u32;
    let data = n * 8;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 8).to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for (a, c) in l.iter().zip(r) {
        b.extend_from_slice(&a.to_le_bytes());
        b.extend_from_slice(&c.to_le_bytes());
    }
    b
}
