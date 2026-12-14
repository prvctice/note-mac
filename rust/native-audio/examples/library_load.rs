//! Measure loading a typical sampled library instrument (release build):
//! `cargo run --release --example library_load -- [zones] [seconds] [rate]`.
//! Writes 24-bit stereo WAVs (default 30 zones of 4 s at 44.1 kHz, like a
//! multisampled keyboard: a root every minor third, one velocity layer) into
//! a temporary folder, loads it for a 48 kHz engine and prints the time and
//! memory. Removes the folder afterwards.
use note_native_audio::library::{load_instrument, mib, Budget};
use std::time::Instant;

fn wav24(rate: u32, frames: usize, hz: f64) -> Vec<u8> {
    let mut data = Vec::with_capacity(frames * 6);
    for i in 0..frames {
        let t = i as f64 / f64::from(rate);
        let x = 0.4 * (-t / 1.5).exp() * (std::f64::consts::TAU * hz * t).sin();
        for c in 0..2 {
            let v = ((x * if c == 1 { 0.9 } else { 1.0 }) * 8_388_607.0) as i32;
            data.extend_from_slice(&v.to_le_bytes()[..3]);
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 6).to_le_bytes());
    out.extend_from_slice(&6u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let zones: usize = args.first().and_then(|a| a.parse().ok()).unwrap_or(30);
    let seconds: f64 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(4.0);
    let rate: u32 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(44100);
    let dir = std::env::temp_dir()
        .join(format!("note-library-measure-{}", std::process::id()))
        .join("keys");
    std::fs::create_dir_all(dir.join("samples")).unwrap();
    let mut doc: serde_json::Value =
        serde_json::from_str(note_instrument::bundled("piano").unwrap()).unwrap();
    doc["id"] = "keys".into();
    doc["license"] = "generated".into();
    let mut list = Vec::new();
    let mut disk = 0usize;
    let step = (87 / zones.max(1)).clamp(1, 3);
    for z in 0..zones {
        let root = (21 + step * z).min(127) as u8;
        let file = format!("samples/{root}-1.wav");
        let hz = 440.0 * 2f64.powf((f64::from(root) - 69.0) / 12.0);
        let bytes = wav24(rate, (seconds * f64::from(rate)) as usize, hz);
        disk += bytes.len();
        std::fs::write(dir.join(&file), bytes).unwrap();
        let lo = if z == 0 {
            0
        } else {
            root - (step as u8 - 1) / 2
        };
        let hi = if z + 1 == zones {
            127
        } else {
            root + (step as u8) / 2
        };
        list.push(serde_json::json!({"file": file, "root_key": root, "keys": {"lowest": lo, "highest": hi}}));
    }
    doc["voice"]["sources"] = serde_json::json!([{"type": "samples", "zones": list}]);
    doc["voice"]["chain"] = serde_json::json!([]);
    std::fs::write(dir.join("definition.json"), doc.to_string()).unwrap();
    let mut times = Vec::new();
    let mut bytes = 0;
    for _ in 0..3 {
        let start = Instant::now();
        let prepared = load_instrument(&dir, 48000, Budget::DEFAULT, usize::MAX).unwrap();
        times.push(start.elapsed().as_secs_f64());
        bytes = prepared.bytes();
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{zones} zones x {seconds} s stereo 24-bit at {rate} Hz ({} MiB on disk) -> 48 kHz: \
         {} MiB resident, load {:.0} ms (best of 3; worst {:.0} ms)",
        mib(disk),
        mib(bytes),
        times[0] * 1000.0,
        times[2] * 1000.0
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
