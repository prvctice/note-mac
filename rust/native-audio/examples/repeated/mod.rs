//! The repeated-chord score shared by callback_cost and voice_capacity.
use serde_json::{json, Value};

pub const BPM: i32 = 140;
pub const HELD_BEATS: f64 = 0.33;

pub fn layers(tracks: usize, bars: usize) -> Vec<Value> {
    let voicings = [
        [0, 12, 24, 28, 31, 36],
        [-3, 9, 21, 24, 28, 33],
        [-7, 5, 17, 21, 24, 29],
        [-5, 7, 19, 23, 26, 31],
    ];
    let mut layers = Vec::new();
    let mut id = 1;
    for t in 0..tracks {
        let root = [36, 38, 33, 41, 31, 43][t];
        let mut notes = Vec::new();
        for (bar, chord) in voicings[..bars].iter().enumerate() {
            for e in 0..8 {
                let accent = if e % 2 == 0 { 0.1 } else { 0.0 };
                for (k, step) in chord.iter().enumerate() {
                    let velocity = 0.6 + accent + 0.02 * k as f64;
                    let beat = (bar * 4) as f64 + e as f64 * 0.5;
                    notes.push(json!({"id": id, "midi": root + step, "velocity": velocity,
                        "beat": beat, "duration": HELD_BEATS}));
                    id += 1;
                }
            }
        }
        layers.push(json!({"track": t, "notes": notes}));
    }
    layers
}
