//! A known instrument, attitude and room for the fit's known-answer tests,
//! all rendered through `render_phrase` (the app's engine path) with
//! explicit block parameters, so every fitted parameter has a true value.
use note_instrument_lab::phrase::{Controls, Note, Phrase};
use note_instrument_lab::{render_phrase, Audio, Definition, Options};
use serde_json::{json, Value};

/// A modal "plucked string": four harmonic modes (1, 2, 3, 4 at 0, -40,
/// -46 and -52 dB) that all decay at one rate, so a held note's decay is a
/// straight line in dB (what the compression and saturation analyses
/// read), and a pick's click of three inharmonic modes gone within 40 ms. The bus head keeps its preset compressor 6 dB
/// under its threshold (gain 0.1) and the trim restores a full level.
pub fn instrument() -> Value {
    let mut modes: Vec<Value> = [(1.0, 1.0), (2.0, 0.01), (3.0, 0.005), (4.0, 0.0025)]
        .iter()
        .map(
            |(ratio, level)| json!({"ratio": ratio, "level": level, "attack": 0.003, "decay": 2.5}),
        )
        .collect();
    // A pick's click: three inharmonic modes gone within 40 ms.
    for (ratio, level, decay) in [(5.83, 0.25, 0.035), (8.9, 0.2, 0.025), (12.4, 0.15, 0.02)] {
        modes.push(json!({"ratio": ratio, "level": level, "attack": 0.001, "decay": decay}));
    }
    json!({
        "format": "note.instrument/1", "id": "known-string", "version": 1, "name": "Known string",
        "gm_program": 25, "tags": ["test"], "license": "test",
        "description": "A known modal test instrument: four harmonic modes with one decay.",
        "voice": {
            "velocity": {"min": 0.01, "max": 1},
            "sources": [{"type": "modal", "waveform": "sine",
                         "drop_above": {"fraction_of_sr": 0.42, "at_limit": "drop"},
                         "if_empty": "reject", "modes": modes}],
            "chain": [{"type": "lowpass", "q": 0.707, "cutoff": "0.45 * sr"}],
            "envelope": {"curve": "linear", "level": "0.9 * pow(10, (v - 1) * 2)"},
            "ends": "release"
        },
        "controls": {"shown": ["release"], "attack": {"seconds": 0.003},
                     "release": {"seconds": 0.03, "inverse": "heard"}},
        "bus": [{"type": "gain", "value": 0.1}, {"type": "compressor", "preset": "suite"},
                {"type": "trim", "balance_db": 24, "gain": 1.6}],
        "environment": {"chain": []}
    })
}

/// The known attitude: a cassette-like chain with every parameter set.
pub const THRESHOLD_DB: f64 = -20.0;
pub const RATIO: f64 = 3.0;
pub const DRIVE_DB: f64 = 6.0;
pub const WOW: f64 = 0.3;
pub const WOW_RATE: f64 = 0.7;
pub const FLUTTER: f64 = 0.1;
pub const FLUTTER_RATE: f64 = 9.0;
pub const HF_LOSS: f64 = 7000.0;
pub const HISS_DB: f64 = -64.0;
pub fn attitude() -> Value {
    json!({"chain": [saturation(), tape(), compressor()]})
}
pub fn saturation() -> Value {
    json!({"type": "saturation", "id": "drive", "curve": "tape", "oversampling": 2, "drive_db": DRIVE_DB, "bias": 0})
}
pub fn tape() -> Value {
    json!({"type": "tape", "id": "deck", "wow": WOW, "wow_rate": WOW_RATE, "flutter": FLUTTER,
           "flutter_rate": FLUTTER_RATE, "drift": 0, "bump_db": 0, "hf_loss": HF_LOSS, "hiss_db": HISS_DB, "age": 0})
}
/// A quiet, always-on noise floor (-70 dBFS white hiss), as any real take
/// has, so the analysis never reads digital silence.
pub fn floor() -> Value {
    json!({"type": "noise_floor", "id": "floor", "hiss_db": -70, "hiss_tone": 20000, "follow": 0})
}
pub fn compressor() -> Value {
    json!({"type": "compressor", "id": "glue", "detector": "peak", "threshold_db": THRESHOLD_DB,
           "ratio": RATIO, "knee_db": 6, "attack": 0.005, "release": 0.15})
}
/// The known room: the same FDN the fit writes.
pub const DECAY: f64 = 1.1;
pub const PREDELAY: f64 = 0.02;
pub const MIX: f64 = 0.3;
pub fn environment() -> Value {
    json!({"chain": [
        {"type": "reverb", "id": "room", "algorithm": "fdn", "size": 0.45, "decay": DECAY,
         "predelay": PREDELAY, "damping": 0.3, "damping_hz": 3000, "diffusion": 0.75,
         "modulation": 0.15, "width": 1.0, "early": 0.3, "low_cut": 40, "high_cut": 16000, "mix": MIX}
    ]})
}
/// The known instrument with the known attitude and/or room.
pub fn treated(attitude: bool, room: bool) -> Value {
    let mut d = instrument();
    if attitude {
        d["attitude"] = self::attitude();
    }
    if room {
        d["environment"] = environment();
    }
    d
}

/// A guided capture: three held notes at three levels (decays for the
/// compressor and saturation, 3 s holds for wow and flutter), then four
/// short notes stopped sharply with 1.4 s gaps for the room (under the
/// tape hiss's 1.5 s hold, so the hiss never fades).
pub fn phrase() -> Phrase {
    let notes = [
        (45.0, 1.0, 0.5, 3.0),
        (52.0, 0.85, 4.0, 3.0),
        (57.0, 0.7, 7.5, 3.0),
        (60.0, 0.95, 11.0, 0.5),
        (67.0, 0.8, 12.9, 0.5),
        (64.0, 0.9, 14.8, 0.5),
        (69.0, 0.6, 16.7, 0.5),
    ];
    Phrase {
        rate: 48000,
        tail: 1.3,
        notes: notes
            .iter()
            .map(|&(key, velocity, start, duration)| Note {
                key,
                velocity,
                start,
                duration,
            })
            .collect(),
        pedal: Vec::new(),
        controls: Controls::default(),
        beat: None,
        automation: Vec::new(),
    }
}

/// The known instrument sustained (its modes ring 8 times longer), so a
/// note stopped after half a second stops loud: a capture for the room.
pub fn sustained() -> Value {
    let mut d = instrument();
    for m in d["voice"]["sources"][0]["modes"].as_array_mut().unwrap() {
        if m["decay"] == json!(2.5) {
            m["decay"] = json!(20.0);
        }
    }
    d
}
/// A capture for the room: seven short notes stopped sharply, each with
/// 2 s to ring out ("stop a note sharply and leave a second of silence").
pub fn room_phrase() -> Phrase {
    let notes = [
        (45.0, 1.0),
        (52.0, 0.8),
        (57.0, 0.9),
        (60.0, 0.7),
        (64.0, 0.95),
        (67.0, 0.75),
        (69.0, 0.85),
    ];
    Phrase {
        rate: 48000,
        tail: 2.0,
        notes: notes
            .iter()
            .enumerate()
            .map(|(i, &(key, velocity))| Note {
                key,
                velocity,
                start: 0.5 + 2.5 * i as f64,
                duration: 0.5,
            })
            .collect(),
        pedal: Vec::new(),
        controls: Controls::default(),
        beat: None,
        automation: Vec::new(),
    }
}

pub fn render(definition: &Value, phrase: &Phrase, folder: Option<&std::path::Path>) -> Audio {
    let options = Options {
        folder: folder.map(|p| p.to_path_buf()),
        ..Options::default()
    };
    render_phrase(&Definition::Json(definition.to_string()), phrase, &options)
        .unwrap()
        .audio
}
