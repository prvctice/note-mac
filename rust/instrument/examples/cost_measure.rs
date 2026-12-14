//! Measure the per-voice render time of every block the instrument format
//! prices and of the nine bundled instruments, and derive the cost units in
//! `src/compile` from it.
//!
//! ```sh
//! export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/instrument-format"
//! cargo run --release --example cost_measure
//! ```
//!
//! Method. Every case is a compiled definition (a bundled one, or one made
//! from a bundled one by changing a single block) playing `VOICES` held notes
//! on one `InstrumentEngine` at 48 kHz. Only `engine.process` is timed, over
//! one of two windows: the onset (the first `ONSET_BLOCKS` blocks, where
//! every transient block is active) and the sustain (`SUSTAIN_BLOCKS` blocks
//! from 0.25 s). The same engine with no voices is timed over the same
//! window and subtracted; the rest is divided by voices and frames, giving
//! nanoseconds per voice-sample. Each case keeps the fastest of its runs
//! (the least disturbed). A block is priced by the difference between two
//! cases that differ only in it. The mono biquad and the 2x shaper, which no
//! definition can leave out, are timed as note-dsp primitives. What a tine or
//! string voice costs beyond its priced blocks is that family's measured
//! graph unit. An instrument's figure is the larger of its two windows.
//!
//! Units: one unit is `NS_PER_UNIT` nanoseconds per voice-sample on the
//! measuring machine, so the 48-unit budget is 300 ns. Each block's unit is
//! printed in hundredths, as the compiler's constants hold it (a block that
//! measures at or below zero is free), next to the constant in use; a
//! difference of more than a quarter unit (above the run-to-run noise of
//! about 1 ns) is flagged. The constants are the mean of three runs.
//! `--modes` prints the modal probes' time for 1 to 11 modes instead.
//! `--percussion` times the percussion family's layers instead: sixteen
//! pads of one probe kit struck together, over their first 100 ms, each
//! layer priced by the difference it makes (see `percussion_costs`).
//! `--piano` times the resonator piano (the stock Piano, version 3) instead:
//! sixteen voices on one key, over its first 100 ms and over a held
//! second, on the keys with the most modes, against `cost::RESONATOR`.
//!
//! The sampled cases use generated stereo test signals.
#[path = "../../audio-assets/tests/support/piano_bank.rs"]
mod piano_bank;
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use note_dsp::piano::Key;
use note_dsp::sample::Pcm;
use note_dsp::waveshaper::{Curve, Kernel2x, Shaper2x};
use note_dsp::{InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{
    bundled, compile_value, compile_with_budget, cost, CompiledInstrument, Family,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::hint::black_box;
use std::time::Instant;

const RATE: f64 = 48000.0;
const VOICES: usize = 16;
const BLOCK: usize = 128;
/// The onset window: 8 blocks (21 ms).
const ONSET_BLOCKS: usize = 8;
/// The sustain window: 250 blocks (0.67 s) from 0.25 s.
const SUSTAIN_FROM: usize = 94;
const SUSTAIN_BLOCKS: usize = 250;
const ONSET_RUNS: usize = 41;
const SUSTAIN_RUNS: usize = 9;
/// Nanoseconds per voice-sample that one cost unit stands for.
pub const NS_PER_UNIT: f64 = 6.25;

#[derive(Clone, Copy, PartialEq)]
enum Window {
    Onset,
    Sustain,
}

fn doc(id: &str) -> Value {
    serde_json::from_str(bundled(id).unwrap()).unwrap()
}

/// Decoded left and (optional) right channels.
type Channels = (Vec<f32>, Option<Vec<f32>>);
/// Generated stereo recordings by (root, layer).
struct Recordings {
    root: std::path::PathBuf,
    cache: HashMap<(u8, u8), Channels>,
}
impl Recordings {
    fn new() -> Self {
        Self {
            root: piano_bank::directory(),
            cache: HashMap::new(),
        }
    }
    fn pcm(&mut self, key: Key) -> Pcm {
        let id = (key.root, key.layer);
        let (left, right) = self.cache.entry(id).or_insert_with(|| {
            let file = note_audio_assets::cache::file_name(key).unwrap();
            let bytes = std::fs::read(self.root.join(file)).unwrap();
            let pcm = note_audio_assets::decode_flac(&bytes, RATE).unwrap();
            (
                pcm.channel(0).unwrap().to_vec(),
                pcm.channel(1).map(<[f32]>::to_vec),
            )
        });
        Pcm::new(
            RATE,
            left.clone().into_boxed_slice(),
            right.clone().map(Vec::into_boxed_slice),
        )
        .unwrap()
    }
}

/// Deterministic host uniforms for a host noise burst.
fn uniforms(count: usize) -> Vec<f64> {
    let mut seed = 0x2545f491u32;
    (0..count)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(seed >> 8) / 16777216.0
        })
        .collect()
}

/// The held notes: keys 40..=77, every other semitone and a half.
fn key(i: usize) -> f64 {
    40.0 + (i as f64 * 2.5).round()
}
fn params(midi: f64) -> VoiceParams {
    VoiceParams {
        midi,
        velocity: 0.8,
        start_time: 0.0,
        ..VoiceParams::default()
    }
}

/// One prepared engine with `voices` notes started at 0.
fn engine(
    def: &CompiledInstrument,
    variation: Option<&str>,
    voices: usize,
    recordings: &mut Recordings,
) -> InstrumentEngine<VOICES> {
    let mut engine = InstrumentEngine::<VOICES>::new(RATE).unwrap();
    let mut controls = def.default_controls();
    if let Some(name) = variation {
        def.apply_variation(&mut controls, name).unwrap();
    }
    match def.family() {
        Family::Tonewheel => def.prepare_organ(&mut engine, 1, 0).unwrap(),
        Family::Sampled => {
            let mut loaded = Vec::new();
            for i in 0..VOICES {
                let plan = def
                    .sampled_profile(RATE, &params(key(i)), &controls)
                    .unwrap()
                    .plan;
                for layer in &plan.layers[..plan.required] {
                    let key = Key {
                        root: plan.root,
                        layer: layer.velocity,
                    };
                    if !loaded.contains(&key) {
                        engine
                            .prepare_piano_sample(key, recordings.pcm(key))
                            .unwrap();
                        loaded.push(key);
                    }
                }
            }
        }
        _ => def
            .prepare(&mut engine, &uniforms(def.noise_frames(RATE)))
            .unwrap(),
    }
    for i in 0..voices {
        def.start(
            &mut engine,
            VoiceId(i as u32 + 1),
            params(key(i)),
            &controls,
            note_dsp::Route::default(),
        )
        .unwrap();
    }
    engine
}

/// Seconds `engine.process` takes over `window`.
fn render(mut engine: InstrumentEngine<VOICES>, voices: usize, window: Window) -> f64 {
    let (mut left, mut right) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    let (skip, blocks) = match window {
        Window::Onset => (0, ONSET_BLOCKS),
        Window::Sustain => (SUSTAIN_FROM, SUSTAIN_BLOCKS),
    };
    for _ in 0..skip {
        engine.process(&mut left, &mut right).unwrap();
    }
    let start = Instant::now();
    for _ in 0..blocks {
        engine.process(&mut left, &mut right).unwrap();
        black_box((&left, &right));
    }
    let elapsed = start.elapsed().as_secs_f64();
    assert_eq!(engine.active_voices(), voices, "every voice kept sounding");
    elapsed
}

/// Nanoseconds per voice-sample of a definition over `window`.
fn measure(
    def: &CompiledInstrument,
    variation: Option<&str>,
    window: Window,
    recordings: &mut Recordings,
) -> f64 {
    let runs = match window {
        Window::Onset => ONSET_RUNS,
        Window::Sustain => SUSTAIN_RUNS,
    };
    let fastest = |voices: usize, recordings: &mut Recordings| {
        // One untimed warm-up render, then the timed runs.
        render(engine(def, variation, voices, recordings), voices, window);
        (0..runs)
            .map(|_| render(engine(def, variation, voices, recordings), voices, window))
            .fold(f64::INFINITY, f64::min)
    };
    let empty = fastest(0, recordings);
    let full = fastest(VOICES, recordings);
    let frames = BLOCK
        * match window {
            Window::Onset => ONSET_BLOCKS,
            Window::Sustain => SUSTAIN_BLOCKS,
        };
    (full - empty) * 1e9 / (VOICES * frames) as f64
}
fn ns(doc: &Value, variation: Option<&str>, window: Window, recordings: &mut Recordings) -> f64 {
    // Probes may be over the budget: they are timed, not shipped.
    let def = compile_with_budget(doc, u32::MAX).unwrap();
    measure(&def, variation, window, recordings)
}

/// Nanoseconds per sample of a primitive driven by `step`.
fn primitive(mut step: impl FnMut(f32) -> f32) -> f64 {
    let samples = 1 << 22;
    let input: Vec<f32> = uniforms(4096)
        .iter()
        .map(|u| (*u as f32) * 2.0 - 1.0)
        .collect();
    let mut run = || {
        let start = Instant::now();
        let mut acc = 0.0f32;
        for i in 0..samples {
            acc += step(input[i & 4095]);
        }
        black_box(acc);
        start.elapsed().as_secs_f64()
    };
    run();
    let fastest = (0..SUSTAIN_RUNS)
        .map(|_| run())
        .fold(f64::INFINITY, f64::min);
    fastest * 1e9 / samples as f64
}

/// A modal probe: Glass with `modes` modes of `waveform` at low ratios (none
/// is dropped), decaying over 30 s or sustained, its lowpass and nothing
/// else, then `edit`.
fn modal(modes: usize, waveform: &str, decay: bool, edit: impl Fn(&mut Value)) -> Value {
    let mut d = doc("glass");
    let source = &mut d["voice"]["sources"][0];
    source["waveform"] = json!(waveform);
    source["modes"] = Value::Array(
        (0..modes)
            .map(|i| {
                let mut m = json!({ "ratio": 1.0 + 0.37 * i as f64, "level": 0.05 });
                if decay {
                    m["decay"] = json!(30.0);
                }
                m
            })
            .collect(),
    );
    d["voice"]["chain"] = json!([{ "type": "lowpass", "q": 0.6, "cutoff": 4000 }]);
    edit(&mut d);
    d
}
fn chain_push(d: &mut Value, block: Value) {
    d["voice"]["chain"].as_array_mut().unwrap().push(block);
}

/// A derived unit, in hundredths (the compiler's constants): the measured
/// time over `NS_PER_UNIT`; a block that measures at or below zero is free.
fn units(ns: f64) -> u32 {
    (ns.max(0.0) / NS_PER_UNIT * 100.0).round() as u32
}
fn shown(hundredths: u32) -> String {
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

/// The measured blocks, by name.
struct Table(Vec<(String, f64)>);
impl Table {
    /// Record a block: its time, the unit it derives and the unit the
    /// compiler uses now.
    fn block(&mut self, name: &str, ns: f64, current: u32, how: &str) -> f64 {
        let derived = units(ns);
        let flag = if derived.abs_diff(current) <= 25 {
            ""
        } else {
            "  <- recalibrate"
        };
        println!(
            "{name:<24} {ns:>6.1} ns {:>6} units (now {:>6}){flag}  {how}",
            shown(derived),
            shown(current)
        );
        self.0.push((name.into(), ns));
        ns
    }
}

fn main() {
    use Window::{Onset, Sustain};
    let mut rec = Recordings::new();
    let mut t = Table(Vec::new());
    println!(
        "ns per voice-sample, {VOICES} held voices at {RATE} Hz, release build; 1 unit = {NS_PER_UNIT} ns\n"
    );

    // The diagnostic behind the modal fit: probe time against mode count.
    if std::env::args().any(|a| a == "--modes") {
        for w in ["sine", "sine_table", "sawtooth"] {
            for decay in [false, true] {
                let row: Vec<String> = [1, 2, 3, 4, 6, 8, 11]
                    .iter()
                    .map(|n| {
                        format!(
                            "{:.1}",
                            ns(&modal(*n, w, decay, |_| {}), None, Sustain, &mut rec)
                        )
                    })
                    .collect();
                println!(
                    "{w:<10} decay {decay:<5} n=1,2,3,4,6,8,11: {}",
                    row.join(" ")
                );
            }
        }
        return;
    }
    if std::env::args().any(|a| a == "--bus") {
        bus_costs();
        return;
    }
    if std::env::args().any(|a| a == "--piano") {
        resonator_costs();
        return;
    }
    if std::env::args().any(|a| a == "--percussion") {
        percussion_costs();
        return;
    }
    // Primitives.
    let coefficients = Coefficients::new(Kind::Lowpass, RATE, 2000.0, 0.7, 0.0).unwrap();
    let mut biquad = Biquad::new(coefficients);
    let biquad_ns = t.block(
        "biquad (mono)",
        primitive(|x| biquad.process(x)),
        cost::BIQUAD,
        "primitive Biquad::process",
    );
    let (curve, kernel, mut shaper) = (Curve::rhodes(), Kernel2x::new(), Shaper2x::default());
    let shaper_ns = t.block(
        "shaper 2x",
        primitive(|x| shaper.process(x, &curve, &kernel)),
        cost::SHAPER_2X,
        "primitive Shaper2x::process",
    );

    // Modal oscillators, decay and chain blocks (sustain window).
    // A mode's marginal time is the slope between 3 and 11 modes (below
    // three, table modes overlap and the increments are smaller); the line's
    // intercept at zero modes is the voice without its modes.
    let line = |w: &str, decay: bool, rec: &mut Recordings| {
        let three = ns(&modal(3, w, decay, |_| {}), None, Sustain, rec);
        let eleven = ns(&modal(11, w, decay, |_| {}), None, Sustain, rec);
        let slope = (eleven - three) / 8.0;
        (eleven - 11.0 * slope, slope)
    };
    let (sine_base, sine) = line("sine", false, &mut rec);
    let (table_base, table) = line("sine_table", false, &mut rec);
    let (_, sine_decaying) = line("sine", true, &mut rec);
    let (_, table_decaying) = line("sine_table", true, &mut rec);
    t.block(
        "sine oscillator",
        sine,
        cost::SINE_OSCILLATOR,
        "modal: 11 vs 3 sustained sine modes, per mode",
    );
    let table_ns = t.block(
        "table oscillator",
        table,
        cost::TABLE_OSCILLATOR,
        "modal: 11 vs 3 sustained sine_table modes, per mode",
    );
    println!(
        "  (decaying modes: sine {sine_decaying:.1} ns, table {table_decaying:.1} ns per mode)"
    );
    let decay = ((sine_decaying - sine) + (table_decaying - table)) / 2.0;
    t.block(
        "mode decay",
        decay,
        cost::MODE_DECAY,
        "modal: decaying vs sustained slopes (sine and table averaged), per mode",
    );
    let voice_ns = t.block(
        "voice + linear envelope",
        sine_base - biquad_ns,
        cost::ENVELOPE,
        "modal: the sine line at zero modes, less its lowpass",
    );
    t.block(
        "table voice",
        table_base - sine_base,
        cost::TABLE_VOICE,
        "modal: the table line at zero modes over the sine line's",
    );
    let base = ns(&modal(4, "sine", false, |_| {}), None, Sustain, &mut rec);
    let sweep = modal(4, "sine", false, |d| {
        d["voice"]["chain"][0]["sweep"] = json!({ "from": 300, "to": "cutoff", "duration": 5 });
    });
    t.block(
        "lowpass sweep",
        ns(&sweep, None, Sustain, &mut rec) - base,
        cost::SWEEP,
        "modal: a 5 s sweep vs none",
    );
    let tremolo = modal(4, "sine", false, |d| {
        chain_push(
            d,
            json!({ "type": "tremolo", "rate": 4.7, "base": 0.9, "depth": 0.1 }),
        )
    });
    t.block(
        "tremolo",
        ns(&tremolo, None, Sustain, &mut rec) - base,
        cost::TREMOLO,
        "modal: tremolo vs none",
    );
    let pan = modal(4, "sine", false, |d| {
        chain_push(d, json!({ "type": "pan", "position": 0.2 }))
    });
    t.block(
        "pan",
        ns(&pan, None, Sustain, &mut rec) - base,
        cost::PAN,
        "modal: pan vs none",
    );

    // Sampled blocks (Grand piano, sustain window).
    let piano = doc("piano");
    let piano_ns = ns(&piano, None, Sustain, &mut rec);
    let mut one_layer = piano.clone();
    one_layer["voice"]["sources"][0]["layers"]["crossfade"] = json!("none");
    t.block(
        "sample layer",
        piano_ns - ns(&one_layer, None, Sustain, &mut rec),
        cost::SAMPLE_LAYER,
        "sampled: neighbors crossfade (2 layers) vs none (1)",
    );
    // A 6 dB shelf (a 0 dB one could be skipped), then without it, then
    // without the lowpass as well: two filters' worth.
    let mut shelf = piano.clone();
    shelf["voice"]["chain"][1]["gain_db"] = json!(6);
    let mut bare = piano.clone();
    bare["voice"]["chain"] = json!([]);
    t.block(
        "stereo filter",
        (ns(&shelf, None, Sustain, &mut rec) - ns(&bare, None, Sustain, &mut rec)) / 2.0,
        cost::STEREO_FILTER,
        "sampled: lowpass and 6 dB low shelf vs neither, per filter",
    );

    // The noise source while its burst plays: the Organ click stretched to
    // a 1 s burst (playing through the sustain window), versus no click.
    let mut organ = doc("organ");
    organ["voice"]["sources"][2]["burst"]["seconds"] = json!(1.0);
    organ["voice"]["sources"][2]["burst"]["fade"] = json!({ "decay": 10 });
    let mut no_click = organ.clone();
    no_click["voice"]["sources"].as_array_mut().unwrap().pop();
    let click = ns(&organ, Some("jazz"), Sustain, &mut rec)
        - ns(&no_click, Some("jazz"), Sustain, &mut rec);
    let noise_ns = t.block(
        "noise read",
        click - biquad_ns,
        cost::NOISE,
        "tonewheel: Jazz with a 1 s click vs without, less its biquad",
    );

    // Tine and string blocks.
    let rhodes = doc("rhodes");
    let mut still = rhodes.clone();
    still["voice"]["chain"][7]["position"] = json!(0);
    let pan_ns = t.block(
        "moving pan",
        ns(&rhodes, None, Sustain, &mut rec) - ns(&still, None, Sustain, &mut rec),
        cost::MOVING_PAN,
        "tine: modulated pan vs fixed",
    );
    // Stage levels whose last stage runs past the window, versus constants.
    let mut staged = rhodes.clone();
    let mut flat = rhodes.clone();
    for i in 0..3 {
        let level = &mut staged["voice"]["sources"][i]["level"]["stages"];
        let last = level.as_array().unwrap().len() - 1;
        level[last]["end"] = json!(20);
        flat["voice"]["sources"][i]["level"] = json!(0.2);
    }
    let stage_ns = t.block(
        "stage level",
        (ns(&staged, None, Sustain, &mut rec) - ns(&flat, None, Sustain, &mut rec)) / 3.0,
        cost::STAGES,
        "tine: three running stage levels vs constants, per level",
    );
    let ice = doc("ice");
    let mut fixed = ice.clone();
    for i in 0..5 {
        fixed["voice"]["sources"][i]["detune"] = json!(0);
    }
    let detune_ns = t.block(
        "modulated detune",
        (ns(&ice, None, Sustain, &mut rec) - ns(&fixed, None, Sustain, &mut rec)) / 8.0,
        cost::MODULATED_DETUNE,
        "string: 8 tape-detuned oscillators vs fixed, per oscillator",
    );

    // The nine instruments: both windows, the larger counts.
    println!();
    let mut nine = Vec::new();
    for (id, variation) in [
        ("glass", None),
        ("waves", None),
        ("wurlitzer", None),
        ("vibraphone", None),
        ("piano", None),
        ("lofi", None),
        ("organ", Some("gospel")),
        ("rhodes", None),
        ("ice", None),
    ] {
        let def = compile_with_budget(&doc(id), u32::MAX).unwrap();
        let onset = measure(&def, variation, Onset, &mut rec);
        let sustain = measure(&def, variation, Sustain, &mut rec);
        nine.push((id, onset.max(sustain)));
        println!(
            "{id:<12} onset {onset:>6.1} ns, sustain {sustain:>6.1} ns = {:>5.1} units; compiled cost {:>2}",
            onset.max(sustain) / NS_PER_UNIT,
            def.cost()
        );
    }

    // What the tine and string graphs cost beyond their priced blocks.
    let measured = |id: &str| nine.iter().find(|(i, _)| *i == id).unwrap().1;
    println!();
    let tine_priced = voice_ns
        + 4.0 * table_ns
        + 3.0 * stage_ns
        + noise_ns
        + 5.0 * biquad_ns
        + shaper_ns
        + pan_ns;
    t.block(
        "tine graph",
        measured("rhodes") - tine_priced,
        cost::TINE_GRAPH,
        "Rhodes less its priced blocks: FM index, chorus delay, exponential envelope",
    );
    let string_priced = voice_ns
        + 8.0 * table_ns
        + 8.0 * detune_ns
        + 2.0 * stage_ns
        + noise_ns
        + 4.0 * biquad_ns
        + shaper_ns;
    let sweep_ns = t.0.iter().find(|r| r.0 == "lowpass sweep").unwrap().1;
    t.block(
        "string graph",
        measured("ice") - string_priced - sweep_ns,
        cost::STRING_GRAPH,
        "Ice less its priced blocks: the string pairs' mixing, the amp stage",
    );

    // Model check: constructed voices, measured against what they compile to
    // (the budget is bypassed so refused voices can be timed too).
    println!("\nmodel check (measured units vs compiled cost):");
    let heavy = |modes: usize, waveform: &str| {
        modal(modes, waveform, true, |d| {
            d["voice"]["chain"][0]["sweep"] = json!({ "from": 300, "to": "cutoff", "duration": 5 });
            chain_push(
                d,
                json!({ "type": "tremolo", "rate": 4.7, "base": 0.9, "depth": 0.1 }),
            );
            chain_push(d, json!({ "type": "pan", "position": 0.2 }));
        })
    };
    let cases: Vec<(&str, Value)> = vec![
        (
            "11 decaying sine_table modes",
            modal(11, "sine_table", true, |_| {}),
        ),
        (
            "11 sustained sawtooth modes",
            modal(11, "sawtooth", false, |_| {}),
        ),
        (
            "11 sustained triangle modes",
            modal(11, "triangle", false, |_| {}),
        ),
        (
            "11 sustained square modes",
            modal(11, "square", false, |_| {}),
        ),
        (
            "11 decaying sine_table + sweep, tremolo, pan",
            heavy(11, "sine_table"),
        ),
        (
            "11 decaying sawtooth + sweep, tremolo, pan",
            heavy(11, "sawtooth"),
        ),
    ];
    for (name, case) in cases {
        let measured = ns(&case, None, Sustain, &mut rec);
        let compiled = match compile_value(&case) {
            Ok(def) => format!("{} units", def.cost()),
            Err(e) => format!("refused, {}", e.message),
        };
        println!(
            "  {name:<46} {measured:>6.1} ns = {:>5.1} units; compiled: {compiled}",
            measured / NS_PER_UNIT
        );
    }
    println!("limit: {} units", cost::MAX_VOICE);
}

/// `--bus`: the bus chain blocks. Each case is a one-block attitude or
/// environment chain compiled by the format and prepared at 48 kHz,
/// processing 0.5 s of stereo music-level input (so noise gates are open,
/// compressors work and reverbs ring); only `Chain::process` is timed and
/// an empty chain's time is subtracted. Fastest of `BUS_RUNS` runs; ns per
/// bus-sample and hundredths of a unit, next to the constants in
/// `note_instrument::chain::bus_cost`. Then every shipped character,
/// measured whole against its priced cost.
fn bus_costs() {
    use note_instrument::chain::{bus_cost, compile_character, NoFiles, CHARACTERS};
    const BUS_RUNS: usize = 9;
    let frames = (RATE * 0.5) as usize;
    let input: Vec<[f32; 2]> = (0..frames)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let v = 0.12 * (std::f32::consts::TAU * 220.0 * t).sin()
                + 0.06 * (std::f32::consts::TAU * 1370.0 * t).sin();
            [v, v * 0.9]
        })
        .collect();
    let time = |field: &str, blocks: Value| -> f64 {
        let doc = json!({
            "format": "note.character/1", "field": field, "id": "probe", "name": "Probe",
            "description": "cost probe", "words": ["probe"], "chain": blocks
        });
        let character = compile_character(&doc.to_string()).unwrap();
        let mut best = f64::MAX;
        for _ in 0..BUS_RUNS {
            let mut chain = character.prepare(RATE, [0.5, 0.5], &NoFiles).unwrap();
            let keys = note_dsp::chain::Keys::NONE;
            let start = Instant::now();
            for x in &input {
                black_box(chain.process(black_box(*x), &keys));
            }
            best = best.min(start.elapsed().as_secs_f64() * 1e9 / frames as f64);
        }
        best
    };
    let empty = time("attitude", json!([]));
    let ir = |seconds: f64| -> Value {
        let n = (48000.0 * seconds) as usize;
        let left: Vec<f64> = (0..n)
            .map(|i| ((i as f64 * 0.37).sin()) * (-(i as f64) / (n as f64 / 6.0)).exp())
            .collect();
        json!({"rate": 48000, "left": left, "right": left})
    };
    let cases: Vec<(&str, &str, Value, u32)> = vec![
        (
            "eq band (12 dB)",
            "attitude",
            json!([{"type": "eq", "bands": [{"shape": "peak", "gain_db": 3}]}]),
            bus_cost::EQ + bus_cost::EQ_BAND,
        ),
        (
            "eq band (24 dB)",
            "attitude",
            json!([{"type": "eq", "bands": [{"shape": "highpass", "slope": 24}]}]),
            bus_cost::EQ + bus_cost::EQ_BAND + bus_cost::EQ_STEEP,
        ),
        (
            "eq 4 bands",
            "attitude",
            json!([{"type": "eq", "bands": [{"shape": "peak"}, {"shape": "peak"}, {"shape": "low_shelf"}, {"shape": "high_shelf"}]}]),
            bus_cost::EQ + 4 * bus_cost::EQ_BAND,
        ),
        (
            "dynamic_eq 1 band",
            "attitude",
            json!([{"type": "dynamic_eq", "bands": [{"shape": "peak"}]}]),
            bus_cost::DYNAMIC_EQ + bus_cost::DYNAMIC_BAND,
        ),
        (
            "dynamic_eq 3 bands",
            "attitude",
            json!([{"type": "dynamic_eq", "bands": [{"shape": "peak"}, {"shape": "low_shelf"}, {"shape": "high_shelf"}]}]),
            bus_cost::DYNAMIC_EQ + 3 * bus_cost::DYNAMIC_BAND,
        ),
        (
            "two 2x saturations",
            "attitude",
            json!([{"type": "saturation", "oversampling": 2}, {"type": "saturation", "curve": "tube", "oversampling": 2}]),
            2 * bus_cost::SATURATION_2X,
        ),
        (
            "compressor (rms, compressing)",
            "attitude",
            json!([{"type": "compressor", "detector": "rms", "threshold_db": -40, "makeup_db": 3}]),
            bus_cost::COMPRESSOR,
        ),
        (
            "compressor (peak)",
            "attitude",
            json!([{"type": "compressor"}]),
            bus_cost::COMPRESSOR,
        ),
        (
            "compressor (rms, key filters)",
            "attitude",
            json!([{"type": "compressor", "detector": "rms", "key_highpass": 100, "key_lowpass": 8000}]),
            bus_cost::COMPRESSOR,
        ),
        (
            "limiter (limiting)",
            "attitude",
            json!([{"type": "gain", "gain_db": 12}, {"type": "limiter", "ceiling_db": -3}]),
            bus_cost::GAIN + bus_cost::LIMITER,
        ),
        (
            "saturation 1x",
            "attitude",
            json!([{"type": "saturation", "oversampling": 1}]),
            bus_cost::SATURATION_1X,
        ),
        (
            "saturation 2x",
            "attitude",
            json!([{"type": "saturation", "oversampling": 2}]),
            bus_cost::SATURATION_2X,
        ),
        (
            "saturation 2x at 18 dB (runs 4x)",
            "attitude",
            json!([{"type": "saturation", "oversampling": 2, "drive_db": 18}]),
            bus_cost::SATURATION_4X,
        ),
        (
            "saturation 2x transformer, tone",
            "attitude",
            json!([{"type": "saturation", "curve": "transformer", "oversampling": 2, "tone": 12000, "bias": 0.1}]),
            bus_cost::SATURATION_2X,
        ),
        (
            "saturation 4x",
            "attitude",
            json!([{"type": "saturation", "oversampling": 4}]),
            bus_cost::SATURATION_4X,
        ),
        (
            "tape",
            "attitude",
            json!([{"type": "tape", "hiss_db": -70, "age": 0.5}]),
            bus_cost::TAPE,
        ),
        (
            "tape (saturating)",
            "attitude",
            json!([{"type": "tape", "hiss_db": -70, "age": 0.5, "saturation_db": -20}]),
            bus_cost::TAPE,
        ),
        (
            "plate",
            "environment",
            json!([{"type": "plate", "decay": 3.0}]),
            bus_cost::PLATE,
        ),
        (
            "scanner",
            "attitude",
            json!([{"type": "scanner", "mix": 0.5}]),
            bus_cost::SCANNER,
        ),
        (
            "noise_floor (all on)",
            "attitude",
            json!([{"type": "noise_floor", "hiss_db": -70, "hum_db": -70, "crackle": 20, "rumble_db": -70}]),
            bus_cost::NOISE_FLOOR,
        ),
        (
            "reverb (fdn)",
            "environment",
            json!([{"type": "reverb", "modulation": 0.5, "early": 0.5}]),
            bus_cost::REVERB,
        ),
        (
            "reverb (impulse 1 s)",
            "environment",
            json!([{"type": "reverb", "algorithm": "impulse", "impulse": ir(1.0)}]),
            bus_cost::IMPULSE + bus_cost::IMPULSE_PER_SECOND,
        ),
        (
            "reverb (impulse 3 s)",
            "environment",
            json!([{"type": "reverb", "algorithm": "impulse", "impulse": ir(3.0)}]),
            bus_cost::IMPULSE + 3 * bus_cost::IMPULSE_PER_SECOND,
        ),
        (
            "delay",
            "environment",
            json!([{"type": "delay", "wobble": 0.5}]),
            bus_cost::DELAY,
        ),
        (
            "chorus",
            "attitude",
            json!([{"type": "chorus"}]),
            bus_cost::CHORUS,
        ),
        (
            "ensemble",
            "attitude",
            json!([{"type": "ensemble"}]),
            bus_cost::ENSEMBLE,
        ),
        (
            "width (bass mono)",
            "attitude",
            json!([{"type": "width", "bass_mono": 120}]),
            bus_cost::WIDTH,
        ),
        (
            "gain",
            "attitude",
            json!([{"type": "gain", "gain_db": -3}]),
            bus_cost::GAIN,
        ),
        (
            "envelope_filter",
            "attitude",
            json!([{"type": "envelope_filter", "shape": "bandpass", "q": 6}]),
            bus_cost::ENVELOPE_FILTER,
        ),
        (
            "motor",
            "attitude",
            json!([{"type": "motor", "depth": 0.6}]),
            bus_cost::MOTOR,
        ),
        (
            "string_resonance (48 strings)",
            "environment",
            json!([{"type": "string_resonance", "amount": -6}]),
            bus_cost::STRING_RESONANCE_FIXED + 48 * bus_cost::STRING_RESONANCE_STRING,
        ),
        (
            "string_resonance (24, step 2)",
            "environment",
            json!([{"type": "string_resonance", "step": 2, "amount": -6}]),
            bus_cost::STRING_RESONANCE_FIXED + 24 * bus_cost::STRING_RESONANCE_STRING,
        ),
        (
            "string_resonance (1 string)",
            "environment",
            json!([{"type": "string_resonance", "lowest": 45, "highest": 45}]),
            bus_cost::STRING_RESONANCE_FIXED + bus_cost::STRING_RESONANCE_STRING,
        ),
        (
            "tremolo (shaped)",
            "attitude",
            json!([{"type": "tremolo", "depth": 0.8, "shape": 0.5}]),
            bus_cost::TREMOLO,
        ),
        (
            "transient",
            "attitude",
            json!([{"type": "transient", "attack_db": 6, "sustain_db": -3}]),
            bus_cost::TRANSIENT,
        ),
        (
            "phaser (4 stages)",
            "attitude",
            json!([{"type": "phaser", "feedback": 0.4, "rate": 2}]),
            bus_cost::PHASER,
        ),
        (
            "phaser (8 stages, spread)",
            "attitude",
            json!([{"type": "phaser", "stages": 8, "feedback": -0.6, "spread": 1, "rate": 2}]),
            bus_cost::PHASER + 4 * bus_cost::PHASER_STAGE,
        ),
        (
            "flanger",
            "attitude",
            json!([{"type": "flanger", "feedback": 0.6, "rate": 2, "tone": 6000}]),
            bus_cost::FLANGER,
        ),
        (
            "flanger (through zero)",
            "attitude",
            json!([{"type": "flanger", "through_zero": true, "feedback": 0.6, "rate": 2}]),
            bus_cost::FLANGER_THROUGH_ZERO,
        ),
        (
            "spring (2 springs)",
            "environment",
            json!([{"type": "spring", "decay": 3, "drive_db": 12}]),
            bus_cost::SPRING,
        ),
        (
            "spring (3 springs)",
            "environment",
            json!([{"type": "spring", "springs": 3, "decay": 3, "drive_db": 12}]),
            bus_cost::SPRING + bus_cost::SPRING_THIRD,
        ),
        (
            "amp (combo, moving knobs off)",
            "attitude",
            json!([{"type": "amp", "drive_db": 18, "sag": 0.6}]),
            bus_cost::AMP,
        ),
        (
            "crush",
            "attitude",
            json!([{"type": "crush", "rate": 12000, "bits": 10, "jitter": 0.3}]),
            bus_cost::CRUSH,
        ),
        (
            "crush (sampler filter)",
            "attitude",
            json!([{"type": "crush", "filter": "sampler", "rate": 12000, "bits": 10}]),
            bus_cost::CRUSH + bus_cost::CRUSH_FILTER,
        ),
        (
            "amp (bass cabinet)",
            "attitude",
            json!([{"type": "amp", "cabinet": "bass", "drive_db": 6, "bass": 0.8}]),
            bus_cost::AMP,
        ),
    ];
    println!("bus chains: ns per bus-sample at {RATE} Hz, release build; 1 unit = {NS_PER_UNIT} ns; empty chain {empty:.1} ns\n");
    println!(
        "{:<32} {:>8} {:>10} {:>10}",
        "block", "ns", "measured", "constant"
    );
    for (name, field, blocks, constant) in cases {
        let ns = (time(field, blocks) - empty).max(0.0);
        let hundredths = (ns / NS_PER_UNIT * 100.0).round() as u32;
        let flag = if (hundredths as i64 - constant as i64).abs() > 25 && hundredths > constant {
            "  <-- over"
        } else {
            ""
        };
        println!(
            "{name:<32} {ns:>8.1} {:>10} {:>10}{flag}",
            cost::shown(hundredths),
            cost::shown(constant)
        );
    }
    println!(
        "\n{:<28} {:>8} {:>10} {:>8}  (the dearest of the default axes and the four corners)",
        "character", "ns", "measured", "cost"
    );
    for (id, json) in CHARACTERS {
        let character = compile_character(json).unwrap();
        let mut dearest = 0.0f64;
        let axes = character.info().axes;
        for at in [axes, [0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
            let mut best = f64::MAX;
            for _ in 0..BUS_RUNS {
                let mut chain = character.prepare(RATE, at, &NoFiles).unwrap();
                let keys = note_dsp::chain::Keys::NONE;
                let start = Instant::now();
                for x in &input {
                    black_box(chain.process(black_box(*x), &keys));
                }
                best = best.min(start.elapsed().as_secs_f64() * 1e9 / frames as f64);
            }
            dearest = dearest.max(best);
        }
        let ns = dearest - empty;
        println!(
            "{id:<28} {ns:>8.1} {:>10} {:>8}",
            cost::shown((ns / NS_PER_UNIT * 100.0).round() as u32),
            character.chain().cost()
        );
    }
}

/// `--piano`: the stock Piano's voice (the resonator piano with its voice
/// chain and envelope), sixteen voices held on one key, timed over the
/// strike's first 100 ms and over the second after it; the empty engine is
/// subtracted. Fastest of the runs. The family's constant is the voice less
/// the envelope and filters, in hundredths of a unit.
fn resonator_costs() {
    let def = note_instrument::compile(note_instrument::suite("note-piano").unwrap()).unwrap();
    assert_eq!(def.family(), Family::Resonator);
    let controls = def.default_controls();
    let time = |midi: f64, voices: usize, skip: usize, blocks: usize| {
        let mut engine = InstrumentEngine::<VOICES>::new(RATE).unwrap();
        def.prepare(&mut engine, &[]).unwrap();
        for i in 0..voices {
            def.start(
                &mut engine,
                VoiceId(i as u32 + 1),
                params(midi),
                &controls,
                note_dsp::Route::default(),
            )
            .unwrap();
        }
        let (mut left, mut right) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
        for _ in 0..skip {
            engine.process(&mut left, &mut right).unwrap();
        }
        let start = Instant::now();
        for _ in 0..blocks {
            engine.process(&mut left, &mut right).unwrap();
            black_box((&left, &right));
        }
        start.elapsed().as_secs_f64()
    };
    let per_voice = |midi: f64, skip: usize, blocks: usize| {
        let fastest = |voices| {
            (0..9)
                .map(|_| time(midi, voices, skip, blocks))
                .fold(f64::INFINITY, f64::min)
        };
        (fastest(VOICES) - fastest(0)) * 1e9 / (VOICES * BLOCK * blocks) as f64
    };
    println!(
        "stock Piano (resonator), ns per voice-sample; compiled cost {} units, family constant {}",
        def.cost(),
        shown(cost::RESONATOR)
    );
    let mut worst: f64 = 0.0;
    for (name, midi) in [
        ("A0", 21.0),
        ("Eb1", 27.0),
        ("Eb2", 39.0),
        ("C3", 48.0),
        ("C4", 60.0),
        ("C6", 84.0),
    ] {
        let onset = per_voice(midi, 0, 38);
        let held = per_voice(midi, 38, 375);
        worst = worst.max(onset).max(held);
        println!(
            "  {name:<4} first 100 ms {onset:>6.1} ns = {:>5.1} units; next second {held:>6.1} ns = {:>5.1} units",
            onset / NS_PER_UNIT,
            held / NS_PER_UNIT
        );
    }
    println!(
        "worst {worst:.1} ns = {:.1} units (limit {} units)",
        worst / NS_PER_UNIT,
        cost::MAX_VOICE
    );
}

/// `--percussion`: a probe kit of sixteen identical pads (so no hit chokes
/// another), all struck at once, timed over their first 100 ms with the
/// empty engine subtracted; fastest of nine runs. Each probe adds one layer
/// to a one-mode body, so each layer is priced by its difference; the
/// voice's own part (oversampling, decimation, output) is the one-mode
/// probe less a body mode and the shared envelope. Then every stock kit's
/// dearest pad, against its compiled cost.
fn percussion_costs() {
    use note_instrument::compile::PERCUSSION_RECIPES;
    let kit = |base: Value, controls: Value| -> Value {
        let pads: Vec<Value> = (0..VOICES)
            .map(|i| {
                let mut p = json!({"note": 36 + i, "name": format!("p{i}"), "recipe": "kick", "base": base});
                for (k, v) in controls.as_object().unwrap() {
                    p[k] = v.clone();
                }
                p
            })
            .collect();
        json!({
            "format": "note.instrument/1", "id": "probe-kit", "name": "Probe", "gm_program": 0,
            "license": "probe",
            "voice": {"sources": [{"type": "drum_kit", "pads": pads}], "chain": [],
                      "envelope": {"level": 1}, "ends": "percussion"},
            "controls": {"attack": {"seconds": 0.00005},
                         "release": {"seconds": "release", "inverse": "heard"}},
            "bus": [{"type": "compressor", "preset": "suite"}, {"type": "trim", "balance_db": 0}]
        })
    };
    let time = |def: &CompiledInstrument, voices: usize| {
        let controls = def.default_controls();
        let mut engine = InstrumentEngine::<VOICES>::new(RATE).unwrap();
        def.prepare(&mut engine, &[]).unwrap();
        for i in 0..voices {
            def.start(
                &mut engine,
                VoiceId(i as u32 + 1),
                VoiceParams {
                    midi: 36.0 + i as f64,
                    velocity: 1.0,
                    ..Default::default()
                },
                &controls,
                note_dsp::Route::default(),
            )
            .unwrap();
        }
        let (mut left, mut right) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
        let blocks = 38;
        let start = Instant::now();
        for _ in 0..blocks {
            engine.process(&mut left, &mut right).unwrap();
            black_box((&left, &right));
        }
        let elapsed = start.elapsed().as_secs_f64();
        assert_eq!(engine.active_voices(), voices);
        elapsed
    };
    let per_voice = |doc: &Value| {
        let def = compile_with_budget(doc, u32::MAX).unwrap();
        let fastest = |voices| {
            (0..9)
                .map(|_| time(&def, voices))
                .fold(f64::INFINITY, f64::min)
        };
        (fastest(VOICES) - fastest(0)) * 1e9 / (VOICES * BLOCK * 38) as f64
    };
    let off = json!({"click": {"level": 0}});
    let body = |modes: usize| {
        let mut b = json!({"body": {"level": 1, "hz": 60, "decay": 5, "sweep": 24, "sweep_time": 0.5,
                                     "partials": []}, "click": {"level": 0}});
        if modes > 1 {
            b["body"]["partials"] = json!([{"ratio": 1.6, "level": 0.5, "decay": 5}, {"ratio": 2.3, "level": 0.3, "decay": 5}]);
        }
        b
    };
    let _ = off;
    let with = |mut b: Value, key: &str, layer: Value| {
        b[key] = layer;
        b
    };
    let one = per_voice(&kit(body(1), json!({})));
    let three = per_voice(&kit(body(3), json!({})));
    let mode = (three - one) / 2.0;
    let noise_plain = per_voice(&kit(
        with(body(1), "noise", json!({"level": 0.5, "decay": 5})),
        json!({}),
    ));
    let noise_filtered = per_voice(&kit(
        with(
            body(1),
            "noise",
            json!({"level": 0.5, "decay": 5, "highpass": 500, "bandpass": 2000, "lowpass": 9000}),
        ),
        json!({}),
    ));
    let metal6 = per_voice(&kit(
        with(
            body(1),
            "metal",
            json!({"level": 0.5, "decay": 5, "low_level": 0.3, "low_decay": 5}),
        ),
        json!({}),
    ));
    let metal2 = per_voice(&kit(
        with(
            body(1),
            "metal",
            json!({"level": 0.5, "decay": 5, "ratios": [1, 1.48], "low_level": 0.3, "low_decay": 5}),
        ),
        json!({}),
    ));
    let click = per_voice(&kit(
        with(body(1), "click", json!({"level": 0.5, "decay": 0.2})),
        json!({}),
    ));
    let drive = per_voice(&kit(body(1), json!({"drive": 0.5})));
    let highpass = per_voice(&kit(body(1), json!({"highpass": 100})));
    let envelope = cost::ENVELOPE as f64 / cost::PER_UNIT as f64 * NS_PER_UNIT;
    let square = (metal6 - metal2) / 4.0;
    let rows = [
        (
            "voice (2x, decimator, output)",
            one - mode - envelope,
            cost::percussion::VOICE,
        ),
        ("body mode", mode, cost::percussion::BODY_MODE),
        ("noise", noise_plain - one, cost::percussion::NOISE),
        (
            "noise filter",
            (noise_filtered - noise_plain) / 3.0,
            cost::percussion::NOISE_FILTER,
        ),
        (
            "metal (filters)",
            metal2 - one - 2.0 * square,
            cost::percussion::METAL,
        ),
        ("metal square", square, cost::percussion::METAL_SQUARE),
        ("click", click - one, cost::percussion::CLICK),
        ("drive", drive - one, cost::percussion::DRIVE),
        ("highpass", highpass - one, cost::percussion::HIGHPASS),
    ];
    println!("percussion layers, ns per voice-sample over the first 100 ms (16 pads):");
    for (name, ns, current) in rows {
        let measured = units(ns);
        let flag = if (measured as i64 - current as i64).abs() > 25 {
            "  <- differs"
        } else {
            ""
        };
        println!(
            "  {name:<30} {ns:>6.2} ns = {:>6} (constant {}){flag}",
            shown(measured),
            shown(current)
        );
    }
    println!("  one-mode probe {one:.1} ns; three modes {three:.1} ns");
    for (id, json) in note_instrument::KITS {
        let def = note_instrument::compile(json).unwrap();
        // Time the kit's own pads, each struck once at velocity 1.
        let controls = def.default_controls();
        let notes: Vec<u8> = def.pads().unwrap().iter().map(|p| p.note).collect();
        let timed = |voices: bool| {
            (0..9)
                .map(|_| {
                    let mut engine = InstrumentEngine::<VOICES>::new(RATE).unwrap();
                    def.prepare(&mut engine, &[]).unwrap();
                    if voices {
                        for (i, n) in notes.iter().enumerate() {
                            def.start(
                                &mut engine,
                                VoiceId(i as u32 + 1),
                                VoiceParams {
                                    midi: f64::from(*n),
                                    velocity: 1.0,
                                    ..Default::default()
                                },
                                &controls,
                                note_dsp::Route::default(),
                            )
                            .unwrap();
                        }
                    }
                    let (mut left, mut right) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
                    let start = Instant::now();
                    for _ in 0..38 {
                        engine.process(&mut left, &mut right).unwrap();
                        black_box((&left, &right));
                    }
                    start.elapsed().as_secs_f64()
                })
                .fold(f64::INFINITY, f64::min)
        };
        let ns = (timed(true) - timed(false)) * 1e9 / (notes.len() * BLOCK * 38) as f64;
        println!(
            "{id}: its pads average {ns:.1} ns = {:.1} units a voice over their first 100 ms; compiled cost (dearest pad) {} units",
            ns / NS_PER_UNIT,
            def.cost()
        );
    }
    let _ = PERCUSSION_RECIPES;
}
