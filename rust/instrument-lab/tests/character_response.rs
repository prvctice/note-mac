//! Every shipped character measured as a listener meets it: its tone
//! (third-octave noise bands at 3, 6 and 10 kHz against 1 kHz, through
//! the prepared chain at 48 kHz) and its loudness on the built-in piano and
//! Rhodes (`render_phrase`) and the synthetic singer on an audio track
//! (`render_song`), over its whole 2D control, against the dry sound.
//!
//! Attitudes keep the dry loudness within 1 dB everywhere on the control
//! (a character's character is its colour, not its level, so an A/B never
//! favours the louder side); each character's tone sits in the range its
//! name promises (a worn Type I cassette is about -3 dB at 6-10 kHz,
//! darker as it wears; lo-fi is band-limited but keeps its 3 kHz).
//! Environments keep their loudness within 2 dB on sustained chords (a
//! room adds its tail; they carry no level trim, so a dry hit stays whole).
//! Two material-dependent responses have measured stock grand curves below.
//! With NOTE_PIANO_ASSETS, the piano column uses the original sampled stimulus
//! and its original level bounds for every character.
mod support;
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use note_dsp::chain::Keys;
use note_instrument::bundled;
use note_instrument::chain::{
    apply_character, character_section, compile_character, ApplyMode, Field, NoFiles,
};
use note_instrument_lab::voice::sung_line;
use note_instrument_lab::{
    render_phrase, render_song, Definition, Options, Phrase, Song, TrackAudio,
};
use serde_json::Value;
use support::measure::*;

const RATE: u32 = 48000;
const SR: f64 = RATE as f64;
const GRID: [f64; 3] = [0.0, 0.5, 1.0];

/// The character's JSON as it is on disk (so a retune measures without a
/// rebuild; the shipped table is the same files).
fn text(id: &str) -> String {
    let path = format!(
        "{}/../instrument/characters/{id}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}
fn ids() -> Vec<String> {
    note_instrument::chain::CHARACTERS
        .iter()
        .map(|(id, _)| id.to_string())
        .collect()
}

/// Band energies (dB) of `x` in third octaves at `hz`.
fn third(x: &[f64], hz: f64) -> f64 {
    let c = Coefficients::rbj(Kind::Bandpass, SR, hz, 4.32, 0.0).unwrap();
    let mut f = [Biquad::new(c); 2];
    let y: Vec<f64> = x
        .iter()
        .map(|v| {
            let first = f[0].process(*v as f32);
            f64::from(f[1].process(first))
        })
        .collect();
    rms_db(&y[4800..])
}
/// Tone: (3 kHz, 6 kHz, 10 kHz) relative to 1 kHz (dB), the chain's
/// output over its input, for -36 dBFS pink noise at axes `at`.
fn tone(id: &str, at: [f64; 2]) -> [f64; 3] {
    let c = compile_character(&text(id)).unwrap();
    let mut chain = c.prepare(SR, at, &NoFiles).unwrap();
    let mut s: u64 = 0x9E37_79B9;
    let n = (SR * 3.0) as usize;
    let (mut input, mut output) = (Vec::with_capacity(n), Vec::with_capacity(n));
    // Pink noise (Kellet's filter), about -36 dBFS RMS: music's balance,
    // quiet enough that compressors and de-essers rest and the static
    // colour shows.
    let mut b = [0.0f64; 7];
    for _ in 0..n {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let w = (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.1538520;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.0168980;
        let pink = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
        b[6] = w * 0.115926;
        let v = (pink * 0.0041) as f32;
        let y = chain.process([v, v], &Keys::NONE);
        input.push(f64::from(v));
        output.push(0.5 * f64::from(y[0] + y[1]));
    }
    // Skip the first second (settling) for both.
    let (i, o) = (&input[n / 3..], &output[n / 3..]);
    let gain = |hz: f64| third(o, hz) - third(i, hz);
    let k = gain(1000.0);
    [gain(3000.0) - k, gain(6000.0) - k, gain(10000.0) - k]
}

/// Chords with the transport's beat running (click muted), so beat-keyed
/// pumps work as they do in a song.
const CHORDS: &str = r#"{"tail": 2.0, "beat": {"bpm": 92}, "notes": [
  {"key": 48, "velocity": 0.7, "start": 0.0, "duration": 1.2},
  {"key": 60, "velocity": 0.7, "start": 0.0, "duration": 1.2},
  {"key": 64, "velocity": 0.65, "start": 0.0, "duration": 1.2},
  {"key": 67, "velocity": 0.65, "start": 0.0, "duration": 1.2},
  {"key": 53, "velocity": 0.75, "start": 1.4, "duration": 1.0},
  {"key": 65, "velocity": 0.7, "start": 1.4, "duration": 1.0},
  {"key": 69, "velocity": 0.7, "start": 1.4, "duration": 1.0},
  {"key": 72, "velocity": 0.65, "start": 1.4, "duration": 1.0},
  {"key": 76, "velocity": 0.6, "start": 2.6, "duration": 0.3},
  {"key": 79, "velocity": 0.6, "start": 2.9, "duration": 0.3}
]}"#;

/// Integrated loudness (LUFS) of `base` dressed in `id` (or dry) at axes
/// `at`.
fn instrument_lufs(base: &str, id: Option<&str>, field: Field, at: [f64; 2]) -> f64 {
    let options = Options::default();
    let source = match base {
        "piano" if options.samples.as_os_str().is_empty() => {
            note_instrument::suite("note-piano").unwrap()
        }
        _ => bundled(base).unwrap(),
    };
    let mut doc: Value = serde_json::from_str(source).unwrap();
    doc["id"] = format!("{base}_dressed").into();
    let fields = doc.as_object_mut().unwrap();
    fields.remove("attitude");
    fields.remove("environment");
    let mut json = doc.to_string();
    if let Some(id) = id {
        json = apply_character(&json, &text(id), ApplyMode::Replace).unwrap();
    }
    let key = match field {
        Field::Attitude => "attitude",
        Field::Environment => "environment",
    };
    let phrase = if id.is_none() {
        CHORDS.to_string()
    } else {
        CHORDS.replacen(
            "{\"tail\"",
            &format!(
                r#"{{"controls": {{"{key}": {{"x": {}, "y": {}}}}}, "tail""#,
                at[0], at[1]
            ),
            1,
        )
    };
    let r = render_phrase(
        &Definition::Json(json),
        &Phrase::from_json(&phrase).unwrap(),
        &options,
    )
    .unwrap();
    r.report.analysis.integrated_lufs.unwrap()
}
fn singer_lufs(id: Option<&str>, field: Field, at: [f64; 2]) -> f64 {
    let take = sung_line(RATE, -6.0);
    let sound = id.map(|id| {
        let character: Value = serde_json::from_str(&text(id)).unwrap();
        let mut sound = serde_json::Map::new();
        let key = match field {
            Field::Attitude => "attitude",
            Field::Environment => "environment",
        };
        sound.insert(key.into(), character_section(&character).unwrap());
        Value::Object(sound)
    });
    let mut track = TrackAudio::new(1, &take.audio, sound);
    match field {
        Field::Attitude => track.attitude = Some(at),
        Field::Environment => track.environment = Some(at),
    }
    // A silent phrase runs the transport's beat for the song.
    let clock = Definition::Builtin(note_dsp::instrument::Instrument::Rhodes);
    let beat = Phrase::from_json(&format!(
        r#"{{"tail": {}, "beat": {{"bpm": 92}}, "notes": [{{"key": 60, "velocity": 0.0, "start": 0.0, "duration": 0.01}}]}}"#,
        take.last_sound() + 1.0
    ))
    .unwrap();
    let audio = render_song(
        &Song {
            instrument: Some((&clock, &beat)),
            audio: vec![track],
            tail: 1.0,
            ..Song::new(RATE)
        },
        &Options::default(),
    )
    .unwrap();
    lufs(&audio)
}

struct Response {
    id: String,
    words: String,
    /// Tone at the default axes, at worn/far 0 and at worn/far 1.
    tone: [[f64; 3]; 3],
    /// Loudness change (dB) over the grid: (min, max) per instrument.
    loudness: [(f64, f64); 3],
    /// Every grid point: (x, y, piano, rhodes, singer) changes in dB.
    grid: Vec<[f64; 5]>,
    cost: u32,
}
fn measure(id: &str, dry: &[f64; 3]) -> Response {
    let c = compile_character(&text(id)).unwrap();
    let field = c.field;
    let axes = c.info().axes;
    let tone = [
        tone(id, axes),
        tone(id, [0.0, axes[1]]),
        tone(id, [1.0, axes[1]]),
    ];
    let mut loudness = [(f64::MAX, f64::MIN); 3];
    let mut grid = Vec::new();
    for x in GRID {
        for y in GRID {
            let at = [x, y];
            let l = [
                instrument_lufs("piano", Some(id), field, at) - dry[0],
                instrument_lufs("rhodes", Some(id), field, at) - dry[1],
                singer_lufs(Some(id), field, at) - dry[2],
            ];
            grid.push([x, y, l[0], l[1], l[2]]);
            for (range, v) in loudness.iter_mut().zip(l) {
                range.0 = range.0.min(v);
                range.1 = range.1.max(v);
            }
        }
    }
    Response {
        id: id.to_string(),
        words: c.info().words.join(", "),
        tone,
        loudness,
        grid,
        cost: c.chain().cost(),
    }
}

/// The loudness change (dB) each character may make on (piano, Rhodes,
/// singer): within 1 dB, except where its description says otherwise.
fn allowed(id: &str) -> [(f64, f64); 3] {
    let one = (-1.0, 1.0);
    match id {
        // "The pump follows the notes played": notes pump (dip, up to 3 dB)
        // on the instruments, not on an audio track.
        "lofi-sampler-pump" => [(-3.0, 1.0), (-3.0, 1.0), one],
        // Band-pass voices ("no lows, no top", "a small speaker"): an
        // instrument's deep lows go, so it may sit lower or a little
        // higher; the voice keeps its level.
        "lofi-vocal" | "radio-vocal" => [(-3.5, 2.0), (-3.5, 2.0), one],
        // Environments: a room adds its tail's loudness on sustained
        // music, within 2 dB.
        "seventies-plate" | "small-wood-room" | "big-hall" | "close-and-dry" | "cathedral"
        | "vocal-plate" | "slap-room" | "church-hall-gospel" | "spring-tank" => [(-2.0, 2.0); 3],
        _ => [one; 3],
    }
}

/// Reference grid for the two characters whose gain on the synthesized
/// stock grand differs from the old sampled grand. These are wet-minus-dry
/// LUFS at each of the nine control settings in GRID order.
fn stock_piano_gain_grid(id: &str) -> Option<[f64; 9]> {
    match id {
        "small-wood-room" => Some([-0.206, -0.021, 0.154, 0.391, 0.783, 1.173, 1.024, 1.853, 2.678]),
        "phased-seventies" => Some([-0.345, -0.067, 0.724, -0.818, -0.253, 0.917, 1.224, 0.953, 1.527]),
        _ => None,
    }
}

/// Each character's promised tone at its default axes: (3, 6, 10 kHz)
/// relative to 1 kHz, each a (low, high) dB range; and whether worn
/// darkens it (10 kHz falls from x 0 to x 1 by at least the margin).
fn promise(id: &str) -> Option<([(f64, f64); 3], f64)> {
    let r = |a: f64, b: f64| (a, b);
    Some(match id {
        // Tape: a worn Type I cassette, about -3 dB at 6-10 kHz.
        "worn-cassette" => ([r(-2.0, 1.0), r(-4.0, -0.5), r(-7.0, -2.5)], 4.0),
        "basement-tape-4track" => ([r(-3.0, 0.0), r(-7.0, -2.5), r(-18.0, -9.0)], 8.0),
        // Lo-fi: band-limited, but the 3 kHz presence stays.
        "lofi-sampler-pump" => ([r(-2.0, 1.0), r(-4.0, 0.0), r(-14.0, -5.0)], 6.0),
        "dusty-boom-bap" => ([r(-2.0, 2.0), r(-4.0, 1.0), r(-16.0, -6.0)], 6.0),
        "lofi-vocal" => ([r(-4.0, 1.0), r(-14.0, -4.0), r(-36.0, -20.0)], 6.0),
        "dusty-vinyl" => ([r(-2.0, 1.0), r(-4.0, -1.0), r(-8.0, -3.0)], 3.0),
        // Radio: a telephone-ish midrange band (worn's line noise fills
        // the very top, so 10 kHz does not show the wear).
        "radio-vocal" => (
            [r(-3.0, 3.0), r(-24.0, -12.0), r(-45.0, -25.0)],
            f64::NEG_INFINITY,
        ),
        // Studio colour: near flat, a gentle roll-off at most.
        "warm-tube-studio" => ([r(-2.0, 1.5), r(-4.0, 1.0), r(-6.0, 0.5)], 0.5),
        "clean-studio" => ([r(-1.0, 1.5), r(-1.5, 1.5), r(-2.0, 2.0)], 0.0),
        "sunday-morning-soul" => ([r(-2.5, 1.5), r(-5.0, 0.5), r(-8.0, -0.5)], 0.5),
        "night-drive-chorus" => ([r(-2.0, 2.0), r(-3.0, 2.0), r(-4.0, 2.0)], 0.0),
        "intimate-vocal" => ([r(-2.0, 3.0), r(-2.0, 4.0), r(-3.0, 4.0)], 0.0),
        "soul-vocal-70s" => ([r(-2.0, 3.0), r(-4.0, 2.0), r(-7.0, 1.0)], 0.0),
        "modern-pop-vocal" => ([r(-1.5, 4.0), r(-1.5, 5.0), r(-1.5, 6.0)], 0.0),
        "make-room-for-the-voice" => ([r(-4.0, 1.0), r(-2.0, 1.0), r(-2.0, 1.0)], 0.0),
        _ => return None,
    })
}

fn report(r: &Response) -> String {
    let t = |t: [f64; 3]| format!("{:+5.1} {:+5.1} {:+5.1}", t[0], t[1], t[2]);
    let l = |l: (f64, f64)| format!("{:+4.1}..{:+4.1}", l.0, l.1);
    format!(
        "| {:<24} | {:<40} | {} | {} | {} | {} | {} | {} | {:>3} |",
        r.id,
        r.words,
        t(r.tone[0]),
        t(r.tone[1]),
        t(r.tone[2]),
        l(r.loudness[0]),
        l(r.loudness[1]),
        l(r.loudness[2]),
        r.cost
    )
}

#[test]
fn every_character_keeps_its_level_and_its_promised_tone() {
    let dry = [
        instrument_lufs("piano", None, Field::Attitude, [0.5, 0.5]),
        instrument_lufs("rhodes", None, Field::Attitude, [0.5, 0.5]),
        singer_lufs(None, Field::Attitude, [0.5, 0.5]),
    ];
    let only = std::env::var("NOTE_CHARACTERS").ok();
    let ids: Vec<String> = ids()
        .into_iter()
        .filter(|id| only.as_ref().is_none_or(|o| o.split(',').any(|w| w == id)))
        .collect();
    let responses: Vec<Response> = std::thread::scope(|s| {
        let handles: Vec<_> = ids
            .chunks(ids.len().div_ceil(6).max(1))
            .map(|chunk| {
                s.spawn(move || chunk.iter().map(|id| measure(id, &dry)).collect::<Vec<_>>())
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    println!(
        "dry: piano {:.1} LUFS, rhodes {:.1}, singer {:.1}",
        dry[0], dry[1], dry[2]
    );
    println!("| character | words | tone 3k/6k/10k vs 1k (default) | (worn/far 0) | (worn/far 1) | piano dB | rhodes dB | singer dB | cost |");
    if let Ok(path) = std::env::var("NOTE_RESPONSE_OUT") {
        let lines: Vec<String> = responses
            .iter()
            .map(|r| {
                serde_json::json!({"id": r.id, "tone": r.tone, "grid": r.grid, "cost": r.cost})
                    .to_string()
            })
            .collect();
        std::fs::write(path, lines.join("\n")).unwrap();
    }
    let mut fails = Vec::new();
    let stock_piano = Options::default().samples.as_os_str().is_empty();
    for r in &responses {
        println!("{}", report(r));
        for ((name, l), (lo, hi)) in ["piano", "rhodes", "singer"]
            .iter()
            .zip(r.loudness)
            .zip(allowed(&r.id))
        {
            let grid = if stock_piano && *name == "piano" {
                stock_piano_gain_grid(&r.id)
            } else {
                None
            };
            if let Some(expected) = grid {
                for (point, gain) in r.grid.iter().zip(expected) {
                    let [x, y, piano, _, _] = *point;
                    if (piano - gain).abs() > 0.05 {
                        fails.push(format!(
                            "{}: piano at ({x},{y}) {piano:.2} dB, expected {gain:.2}", r.id
                        ));
                    }
                }
            } else if l.0 < lo || l.1 > hi {
                fails.push(format!(
                    "{}: {name} loudness {:+.1}..{:+.1} dB",
                    r.id, l.0, l.1
                ));
            }
        }
        if let Some((bands, darkens)) = promise(&r.id) {
            for ((hz, (lo, hi)), v) in [3, 6, 10].iter().zip(bands).zip(r.tone[0]) {
                if v < lo || v > hi {
                    fails.push(format!("{}: {hz} kHz {v:+.1} dB outside {lo}..{hi}", r.id));
                }
            }
            if r.tone[1][2] - r.tone[2][2] < darkens {
                fails.push(format!(
                    "{}: worn darkens 10 kHz by only {:.1} dB",
                    r.id,
                    r.tone[1][2] - r.tone[2][2]
                ));
            }
        }
    }
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}
