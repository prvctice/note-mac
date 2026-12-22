//! Made-up library instruments, in a scratch library of their own.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const RECORDED: &str = "tape-bell";

pub fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("note-plugin-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

pub fn write(root: &Path, file: &str, bytes: &[u8]) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A 16-bit tone that dies away.
pub fn wav(rate: u32, channels: u16, frames: usize, hz: f64) -> Vec<u8> {
    let data: Vec<u8> = (0..frames)
        .flat_map(|i| {
            let t = i as f64 / f64::from(rate);
            let x = (t * hz * std::f64::consts::TAU).sin() * (-t * 3.).exp() * 0.6;
            std::iter::repeat_n(((x * 32767.) as i16).to_le_bytes(), channels.into()).flatten()
        })
        .collect();
    let align = channels * 2;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * u32::from(align)).to_le_bytes());
    b.extend(align.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    b
}

/// `definition` as the library instrument `id`.
pub fn copy_of(root: &Path, id: &str, definition: &str) {
    let mut d: Value = serde_json::from_str(definition).unwrap();
    d["id"] = json!(id);
    write(
        root,
        &format!("instruments/{id}/definition.json"),
        d.to_string().as_bytes(),
    );
}

/// A stock definition for every family but the recorded one.
pub fn families() -> [(&'static str, &'static str); 6] {
    use note_instrument::{bundled, kit, suite};
    [
        ("family-modal", suite("note-synth").unwrap()),
        ("family-tonewheel", suite("note-organ").unwrap()),
        ("family-tine", suite("note-electric-piano").unwrap()),
        ("family-strings", bundled("ice").unwrap()),
        ("family-resonator", suite("note-piano").unwrap()),
        ("family-percussion", kit("note-kit-basement").unwrap()),
    ]
}

/// Two recordings, and a room that is an impulse file.
pub fn recorded(root: &Path) {
    let mut d: Value = serde_json::from_str(note_instrument::bundled("piano").unwrap()).unwrap();
    d["name"] = json!("Tape Bell");
    d["voice"]["sources"] = json!([{"type": "samples", "zones": [
        {"file": "samples/low.wav", "root_key": 48, "keys": {"lowest": 0, "highest": 63}},
        {"file": "samples/high.wav", "root_key": 76, "keys": {"lowest": 64, "highest": 127}},
    ]}]);
    d["voice"]["chain"] = json!([]);
    copy_of(root, RECORDED, &d.to_string());
    let folder = format!("instruments/{RECORDED}");
    write(
        root,
        &format!("{folder}/samples/low.wav"),
        &wav(44_100, 2, 44_100, 130.8),
    );
    write(
        root,
        &format!("{folder}/samples/high.wav"),
        &wav(48_000, 1, 48_000, 659.3),
    );
    write(
        root,
        &format!("{folder}/ir.wav"),
        &wav(48_000, 2, 9600, 220.),
    );
    let room = json!({"format": "note.character/1", "field": "environment", "id": "tin-room",
        "name": "Tin room", "description": "A made-up room.", "words": ["small"],
        "axes": {"x": 0.5, "y": 0.5},
        "chain": [{"type": "reverb", "id": "room", "algorithm": "impulse",
                   "impulse": {"path": "ir.wav"}, "mix": 0.4}]});
    write(
        root,
        &format!("{folder}/environment.json"),
        room.to_string().as_bytes(),
    );
}
