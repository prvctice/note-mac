//! Both stock grands, through the compiler and the real voice pool. Keep
//! room, compression and output limiting out of the decay measurements.
use note_dsp::{InstrumentEngine, RenderCommand, Route, VoiceId, VoiceParams};
use note_instrument::{compile, suite, CompiledInstrument};

const STOCK: [&str; 2] = ["note-piano", "note-overtone"];

fn play(
    piano: &CompiledInstrument,
    rate: usize,
    key: u8,
    release: f64,
    pedal: Option<f64>,
    sustain: bool,
    reference: bool,
) -> Vec<f32> {
    let mut engine = Box::new(InstrumentEngine::<4>::new(rate as f64).unwrap());
    engine.prepare_resonator_voices().unwrap();
    let mut controls = piano.default_controls();
    if let Some(lift) = pedal {
        piano.set_macro(&mut controls, "k2", lift).unwrap();
    }
    let params = VoiceParams {
        midi: f64::from(key),
        velocity: 0.70,
        release,
        ..Default::default()
    };
    let mut profile = piano
        .resonator_profile(rate as f64, &params, &controls)
        .unwrap();
    engine.set_sustain(sustain);
    if reference {
        let tables = if piano.id() == "note-piano" {
            "note-grand"
        } else {
            "note-overtone"
        };
        profile.damper_time = 1.0;
        engine
            .start_resonator(
                VoiceId(1),
                params,
                profile,
                note_instrument::piano_tables::prepare(tables).unwrap(),
                Route::default(),
            )
            .unwrap();
    } else {
        piano
            .start(&mut engine, VoiceId(1), params, &controls, Route::default())
            .unwrap();
    }
    let mut out = Vec::with_capacity(rate * 2);
    for frame in 0..rate {
        if frame == rate / 5 {
            engine
                .render_command(
                    VoiceId(1),
                    RenderCommand::Envelope {
                        at: engine.current_time(),
                        held: 1.0,
                        duration: profile.release,
                    },
                )
                .unwrap();
        }
        if sustain && frame == rate / 2 {
            engine.set_sustain(false);
        }
        let mut sample = [0.0f32; 2];
        engine
            .render_routed(|_, _, x| {
                sample[0] += x[0];
                sample[1] += x[1];
            })
            .unwrap();
        out.extend(sample);
    }
    assert!(out.iter().all(|x| x.is_finite()));
    assert!(out.iter().any(|x| x.abs() > 1e-4));
    out
}

fn power(pcm: &[f32]) -> f64 {
    pcm.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / pcm.len() as f64
}

#[test]
fn pedal_shapes_the_tail_after_key_or_foot_lift_without_touching_the_attack() {
    for id in STOCK {
        let piano = compile(suite(id).unwrap()).unwrap();
        for (rate, sustain) in [(44100, false), (48000, true), (96000, false)] {
            for position in [0., 0.25, 0.75] {
                let strike =
                    |reference| play(&piano, rate, 60, 1.4, Some(position), sustain, reference);
                let original = strike(true);
                let voiced = strike(false);
                let landed = if sustain { rate / 2 } else { rate / 5 };
                assert!(original[..2 * landed] == voiced[..2 * landed]);
                let db = |x: &[f32]| {
                    10. * power(&x[2 * (landed + rate / 8)..2 * (landed + rate / 4)]).log10()
                };
                let change = db(&voiced) - db(&original);
                if position == 0. {
                    assert!(change < -2., "{id} {rate} dry {change} dB");
                } else if position == 0.25 {
                    assert!(change < -0.5, "{id} {rate} low pedal {change} dB");
                } else {
                    assert!(change > 0., "{id} {rate} raised pedal {change} dB");
                }
            }
        }
    }
}

#[test]
fn factory_timbre_undamped_treble_and_full_sustain_match_the_original() {
    for id in STOCK {
        let piano = compile(suite(id).unwrap()).unwrap();
        let default = piano.macro_value(&piano.default_controls(), "k2").unwrap();
        for (key, lift) in [
            (90, Some(0.0)),
            (60, Some(1.0)),
            (36, None),
            (60, Some(default)),
            (75, Some(f64::from(default as f32))),
        ] {
            let strike = |reference| play(&piano, 48000, key, 1.4, lift, false, reference);
            assert!(
                strike(false) == strike(true),
                "{id} key {key}, lift {lift:?}"
            );
        }
        for position in [0., default, 0.75] {
            let strike = |release| play(&piano, 48000, 60, release, Some(position), false, false);
            assert!(strike(0.05) == strike(3.0), "hidden Release altered {id}");
        }
    }
}

#[test]
fn pedal_response_is_continuous_and_scoped_to_the_two_stock_pianos() {
    for id in STOCK {
        let json = suite(id).unwrap();
        let piano = compile(json).unwrap();
        let copy = compile(&json.replacen(id, "personal-grand", 1)).unwrap();
        let time = |p: &CompiledInstrument, position| {
            let mut controls = p.default_controls();
            p.set_macro(&mut controls, "k2", position).unwrap();
            p.resonator_profile(48000., &VoiceParams::default(), &controls)
                .unwrap()
                .damper_time
        };
        let mut previous = time(&piano, 0.);
        for step in 1..=127 {
            let position = f64::from(step) / 127.;
            let t = time(&piano, position);
            assert!(t > previous && t - previous < 0.01 && (0.5..=2.0).contains(&t));
            assert_eq!(time(&copy, position), 1.);
            previous = t;
        }
    }
}
