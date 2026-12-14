//! The stock Organ (`note-organ`): docs/instruments/organ.md.
use note_dsp::VoiceParams;
use note_instrument::compile;

const ORGAN: &str = include_str!("../suite/note-organ.json");

/// A key contact is a wire touching a live busbar: it switches in
/// microseconds, so each drawbar's tone steps in at its wheel's phase and
/// the steps (nine contacts at slightly different instants, one bounce
/// each) are the key click. A 0.4 ms ramp per contact softened the click
/// above 2 kHz by about 10 dB (C2: -37 dB re the held note; now -25).
#[test]
fn the_contacts_switch_in_one_sample() {
    let def = compile(ORGAN).unwrap();
    let p = VoiceParams {
        midi: 60.0,
        velocity: 0.7,
        ..VoiceParams::default()
    };
    let profile = def
        .organ_profile(48000.0, &p, &def.default_controls(), true)
        .unwrap();
    let contacts = profile.contacts().expect("the stock Organ's key contacts");
    assert!(contacts.ramp <= 1.0 / 40000.0, "ramp {} s", contacts.ramp);
    // The nine contacts still close at different instants.
    let closes = &contacts.close[..9];
    let spread = closes.iter().cloned().fold(0.0f32, f32::max)
        - closes.iter().cloned().fold(1.0f32, f32::min);
    assert!(spread > 0.0005, "contacts close within {spread} s");
}

/// Tonewheel leakage: a key on the generator hears its wheels' neighbours
/// at -40 dB (setBfree's B3 model: terminal-strip neighbours and the
/// compartment partner, 0.01 each). C4 with the 8' alone: B3 and C#4 sit
/// 38-40 dB under C4 (before: nothing above -60, the voice's own clean
/// sines).
#[test]
fn a_key_hears_its_wheels_neighbours() {
    use note_dsp::{InstrumentEngine, VoiceId};
    use note_instrument::{live::Plans, Builtins, InstrumentSet};
    const RATE: f64 = 48000.0;
    let builtins = Builtins::compile().unwrap();
    let mut engine = InstrumentEngine::<16>::new(RATE).unwrap();
    let noise: Vec<f64> = (0..builtins.noise_frames(RATE))
        .map(|i| (i as f64 * 0.618_034).fract())
        .collect();
    builtins.prepare(&mut engine, &noise, 1).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(ORGAN).unwrap();
    v["id"] = "lab-organ".into();
    let mut set = InstrumentSet::new();
    set.put("lab-organ", &v.to_string()).unwrap();
    let compiled = set.custom("lab-organ").unwrap().compiled().clone();
    let plan = set.plan("lab-organ", RATE, &[]).unwrap();
    let generation = plan.generation();
    let mut plans = Plans::new(RATE);
    plans.install(&mut engine, plan, &mut |_| {});
    plans.poll(&mut engine, &mut |_| {});
    let mut controls = compiled.default_controls();
    compiled.set_macro(&mut controls, "pad_x", 0.0).unwrap();
    compiled.set_macro(&mut controls, "k1", 0.0).unwrap();
    let params = VoiceParams {
        midi: 60.0,
        velocity: 0.7,
        start_time: 0.01,
        ..VoiceParams::default()
    };
    plans
        .start(&mut engine, VoiceId(1), 0, generation, params, &controls, false, 0)
        .unwrap();
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let mut x = Vec::new();
    for _ in 0..(1.5 * RATE / 128.0) as usize {
        engine.process(&mut l, &mut r).unwrap();
        x.extend(l.iter().zip(&r).map(|(a, b)| f64::from(a + b)));
    }
    let seg = &x[(0.4 * RATE) as usize..(1.4 * RATE) as usize];
    let level = |f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in seg.iter().enumerate() {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / seg.len() as f64).cos();
            let ph = std::f64::consts::TAU * f * i as f64 / RATE;
            re += v * w * ph.cos();
            im += v * w * ph.sin();
        }
        20.0 * re.hypot(im).log10()
    };
    let c4 = level(261.6256);
    for neighbour in [246.9417, 277.1826] {
        let d = level(neighbour) - c4;
        assert!((-45.0..=-33.0).contains(&d), "{neighbour} Hz: {d:.1} dB re C4");
    }
}
