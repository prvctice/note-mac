//! A resting chain is the running chain, bit for bit (note_dsp::chain,
//! `Chain::process`, "Resting"). Every stock instrument's bus chain, every
//! stock kit's, every stock character's, and hand-built chains for the
//! blocks and options the stock ones leave out, each run twice from the
//! same preparation through the same scripted session: once allowed to
//! rest, once kept running in full (`set_resting(false)`). Sessions mix
//! long silences (past every tail), single impulses, quiet and loud
//! bursts, signed zeros, parameter moves in silence and in sound (the
//! Sound square's kind), switches on and off and resets. Every output
//! sample must be identical, and the chains must actually rest.
use note_dsp::chain::{
    set_resting, BlockSpec, Chain, ChainSpec, ChorusMode, Detector, EnvelopeShape, Field, Keys,
    KeySource, Kind, SaturationCurve,
};
use note_instrument::chain::{character, character_section, compile_track_sound_for, NoFiles, CHARACTERS};
use note_instrument::{compile, KITS, SUITE};

const RATE: f64 = 48000.0;

/// A small deterministic generator (xorshift64*).
struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// One step of a session.
#[derive(Clone, Debug)]
enum Step {
    /// Exact silence for this many frames (`negative`: as -0.0).
    Silence(usize, bool),
    /// A burst: frames, level, a tone's frequency (0: noise).
    Sound(usize, f32, f64),
    /// One frame of sound.
    Impulse(f32),
    /// A parameter moved by hand (flat index, value in its range).
    Set(usize, f64),
    /// A block switched on or off.
    Enable(usize, bool),
    Reset,
}

fn session(seed: u64, spec: &ChainSpec, seconds: f64) -> Vec<Step> {
    let mut r = Random(seed | 1);
    let params = spec.params();
    let blocks = spec.blocks.len();
    // A fresh chain first hears silence (long enough for those that settle
    // to rest), then the session.
    let mut steps = vec![Step::Silence((RATE * (1.5 + 2.0 * r.unit())) as usize, false)];
    let mut frames = 0usize;
    while (frames as f64) < seconds * RATE {
        let step = match r.below(20) {
            0..=6 => Step::Silence((RATE * 4.0 * r.unit().powi(2)) as usize + 1, r.below(4) == 0),
            7..=10 => {
                let level = [1e-6, 1e-3, 0.05, 0.3, 1.0][r.below(5)];
                let hz = if r.below(3) == 0 { 0.0 } else { 40.0 + 4000.0 * r.unit() };
                Step::Sound((RATE * 0.3 * r.unit()) as usize + 1, level, hz)
            }
            11 => Step::Impulse([1e-7, 0.01, 0.8][r.below(3)]),
            12..=16 => {
                let i = r.below(params.len());
                let p = params[i].1.param;
                Step::Set(i, p.min + (p.max - p.min) * r.unit())
            }
            17 | 18 => Step::Enable(r.below(blocks), r.below(3) != 0),
            // A reset is rare.
            _ if r.below(4) != 0 => Step::Silence(64, false),
            _ => Step::Reset,
        };
        frames += match &step {
            Step::Silence(n, _) | Step::Sound(n, _, _) => *n,
            Step::Impulse(_) => 1,
            _ => 0,
        };
        steps.push(step);
    }
    // Every block back on, then a last sound after a long silence: what
    // the slow clocks reached shows in it.
    for b in 0..blocks {
        steps.push(Step::Enable(b, true));
    }
    steps.push(Step::Silence((RATE * 6.0) as usize, false));
    steps.push(Step::Sound((RATE * 0.25) as usize, 0.3, 220.0));
    steps.push(Step::Silence((RATE * 1.0) as usize, false));
    steps
}

/// The output bits of `steps` through a fresh chain, and the frames it
/// rested.
fn render(spec: &ChainSpec, steps: &[Step], resting: bool, seed: u64) -> (Vec<u32>, usize) {
    let mut chain = Chain::prepare(spec, RATE).unwrap();
    let mut out = Vec::new();
    let mut rested = 0;
    let mut noise = Random(seed ^ 0x9E37_79B9);
    let mut phase = 0.0f64;
    let mut frame = 0u64;
    let mut run = |chain: &mut Chain, x: [f32; 2], out: &mut Vec<u32>, frame: &mut u64| {
        // Beats and note pulses for keyed blocks (others do not read them).
        let beat = if *frame % 24000 == 0 { 1.0 } else { 0.0 };
        let notes = if *frame % 37000 == 5 { 0.8 } else { 0.0 };
        let tracks = [[x[1] * 0.5, x[0]]; 2];
        let keys = Keys { notes, beat, tracks: &tracks };
        set_resting(resting);
        let y = chain.process(x, &keys);
        if chain.resting() {
            rested += 1;
        }
        out.push(y[0].to_bits());
        out.push(y[1].to_bits());
        *frame += 1;
    };
    for step in steps {
        match *step {
            Step::Silence(n, negative) => {
                let z = if negative { -0.0 } else { 0.0 };
                for _ in 0..n {
                    run(&mut chain, [z, z], &mut out, &mut frame);
                }
            }
            Step::Sound(n, level, hz) => {
                for i in 0..n {
                    let fade = (1.0 - i as f32 / n as f32).powi(2);
                    let v = if hz == 0.0 {
                        (noise.unit() * 2.0 - 1.0) as f32
                    } else {
                        phase += hz / RATE;
                        (std::f64::consts::TAU * phase).sin() as f32
                    };
                    run(&mut chain, [v * level * fade, v * level * fade * 0.7], &mut out, &mut frame);
                }
            }
            Step::Impulse(level) => run(&mut chain, [level, 0.0], &mut out, &mut frame),
            Step::Set(i, v) => chain.set(i, v).unwrap(),
            Step::Enable(b, on) => chain.set_enabled(b, on).unwrap(),
            Step::Reset => chain.reset(),
        }
    }
    set_resting(true);
    (out, rested)
}

/// Run `spec` both ways through a few sessions; the share of frames it
/// rested.
fn same_either_way(name: &str, spec: &ChainSpec, sessions: u64, seconds: f64) -> f64 {
    let (mut rested, mut total) = (0, 0);
    for s in 0..sessions {
        let seed = 0x5EED_0000 + s * 7919 + name.len() as u64;
        let steps = session(seed, spec, seconds);
        let (a, n) = render(spec, &steps, true, seed);
        let (b, _) = render(spec, &steps, false, seed);
        assert_eq!(a.len(), b.len());
        if let Some(i) = a.iter().zip(&b).position(|(x, y)| x != y) {
            panic!(
                "{name} (session {s}): resting differs from running at frame {} ({} s): {} vs {}",
                i / 2,
                (i / 2) as f64 / RATE,
                f32::from_bits(a[i]),
                f32::from_bits(b[i])
            );
        }
        rested += n;
        total += a.len() / 2;
    }
    rested as f64 / total as f64
}

/// The stock chains: each instrument's bus chain, each kit's, each
/// character alone (its field), at their default inputs.
fn stock() -> Vec<(String, ChainSpec)> {
    let mut out = Vec::new();
    let spec = |chain: &note_instrument::chain::CompiledChain| {
        let values = chain.values(RATE, &chain.default_inputs());
        chain.spec(&values, &NoFiles).unwrap()
    };
    for (id, json) in SUITE.iter().chain(KITS.iter()) {
        let def = compile(json).unwrap_or_else(|e| panic!("{id}: {e}"));
        out.push((id.to_string(), spec(def.chain().expect("a bus chain"))));
    }
    for (id, _) in CHARACTERS {
        let doc: serde_json::Value = serde_json::from_str(character(id).unwrap()).unwrap();
        let field = doc["field"].as_str().unwrap().to_string();
        let chain = compile_track_sound_for(&serde_json::json!({ field: character_section(&doc).unwrap() }), None)
            .unwrap()
            .unwrap();
        out.push((format!("character {id}"), spec(&chain)));
    }
    out
}

/// Blocks and options the stock chains leave out.
fn built() -> Vec<(String, ChainSpec)> {
    let block = |kind: Kind| BlockSpec::new(kind, Field::Attitude);
    let chain = |blocks: Vec<BlockSpec>| ChainSpec { blocks, seed: 77 };
    let sat = |curve, oversampling| block(Kind::Saturation { curve, oversampling });
    vec![
        (
            "saturation 1x and 4x, biased".into(),
            chain(vec![
                sat(SaturationCurve::Tube, 1).with("bias", None, 0.3).unwrap(),
                sat(SaturationCurve::Tape, 4).with("bias", None, -0.2).unwrap().with("tone", None, 6000.0).unwrap(),
                sat(SaturationCurve::Transformer, 2).with("drive_db", None, 20.0).unwrap(),
            ]),
        ),
        (
            "motor, chorus, envelope, tremolo, phaser 8".into(),
            chain(vec![
                block(Kind::Motor),
                block(Kind::Chorus { mode: ChorusMode::Chorus }).with("feedback", None, -0.5).unwrap(),
                block(Kind::EnvelopeFilter { shape: EnvelopeShape::Bandpass }),
                block(Kind::Tremolo).with("shape", None, 0.7).unwrap(),
                block(Kind::Phaser { stages: 8 }).with("feedback", None, 0.6).unwrap(),
            ]),
        ),
        (
            "keyed compressors (never rest)".into(),
            chain(vec![
                block(Kind::Compressor { key: KeySource::Beat, detector: Detector::Peak }),
                block(Kind::Compressor { key: KeySource::Track(1), detector: Detector::Rms }),
            ]),
        ),
        (
            "rooms: plate, delay, reverb fully used".into(),
            chain(vec![
                block(Kind::Transient),
                block(Kind::Delay).with("feedback", None, 0.8).unwrap(),
                block(Kind::Plate).with("decay", None, 1.0).unwrap(),
                block(Kind::Reverb)
                    .with("mono_below", None, 200.0)
                    .unwrap()
                    .with("bass_ratio", None, 1.5)
                    .unwrap()
                    .with("high_cut", None, 8000.0)
                    .unwrap()
                    .with("decay", None, 0.6)
                    .unwrap(),
            ]),
        ),
        (
            "organ body".into(),
            chain(vec![block(Kind::Drawbars), block(Kind::Scanner), block(Kind::Rotary), block(Kind::Motion)]),
        ),
    ]
}

/// When a fresh chain hearing nothing first rests (frames), within `limit`.
fn fresh_rest(spec: &ChainSpec, limit: usize) -> Option<usize> {
    let mut chain = Chain::prepare(spec, RATE).unwrap();
    (0..limit).find(|_| {
        chain.process([0.0; 2], &Keys::NONE);
        chain.resting()
    })
}

/// Only one test in this file switches the process-wide resting switch.
#[test]
fn a_resting_chain_plays_bit_for_bit_as_the_running_chain() {
    let quick = std::env::var("NOTE_REST_QUICK").is_ok();
    for (name, spec) in stock().into_iter().chain(built()) {
        let fresh = fresh_rest(&spec, (RATE * 30.0) as usize);
        let share = same_either_way(&name, &spec, if quick { 1 } else { 3 }, 16.0);
        println!(
            "{name}: fresh, rests after {}; in the sessions rested {:.0} % of the frames",
            fresh.map_or("more than 30 s".into(), |f| format!("{:.3} s", f as f64 / RATE)),
            100.0 * share
        );
        // Every session starts with at least 1.5 s of silence.
        if fresh.is_some_and(|f| f < (RATE * 1.4) as usize) {
            assert!(share > 0.0, "{name} never rested");
        }
        if name.contains("never rest") {
            assert!(fresh.is_none() && share == 0.0, "{name}");
        }
    }
}
