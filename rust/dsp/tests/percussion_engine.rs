//! Synthesized percussion as an engine family: a hit is struck in the pool
//! voice of its slot; it is one-shot (a key up changes nothing); a new hit
//! of the same pad, or of its choke group, fades the earlier one out over
//! 3-5 ms at its own onset (even when queued out of order); a stop fades;
//! a note outside the pad map ends at once; an unprepared engine refuses a
//! hit; renders repeat bit for bit.
use note_dsp::percussion::{Body, Click, Metal, Noise, PadParams, Variation};
use note_dsp::percussion_voice::PercussionProfile;
use note_dsp::{Command, Error, InstrumentEngine, Route, VoiceId, VoiceParams};

const RATE: f64 = 48000.0;

fn kick() -> PadParams {
    PadParams {
        body: Body {
            level: 1.0,
            hz: 52.0,
            decay: 0.5,
            sweep: 24.0,
            sweep_time: 0.025,
            ..Body::OFF
        },
        click: Click {
            level: 0.2,
            ..Click::OFF
        },
        ..PadParams::SILENT
    }
}
fn hat(decay: f32) -> PadParams {
    PadParams {
        metal: Metal {
            level: 1.2,
            decay,
            ..Metal::OFF
        },
        noise: Noise {
            level: 0.2,
            decay,
            highpass: 7000.0,
            ..Noise::OFF
        },
        ..PadParams::SILENT
    }
}
fn profile(pad: u8, choke: u8, sound: Option<PadParams>) -> PercussionProfile {
    PercussionProfile {
        attack: 1e-6,
        level: 1.0,
        release: 12.0,
        velocity: 0.9,
        pad,
        choke,
        sound,
        sample: None,
    }
}
fn params(midi: f64, start: f64) -> VoiceParams {
    VoiceParams {
        midi,
        velocity: 0.9,
        start_time: start,
        ..Default::default()
    }
}
fn engine<const N: usize>() -> Box<InstrumentEngine<N>> {
    let mut e = Box::new(InstrumentEngine::<N>::new(RATE).unwrap());
    e.prepare_percussion_voices().unwrap();
    e
}
/// Per voice id (1-based, up to 8), `frames` frames of each voice's left
/// channel.
fn render_voices<const N: usize>(e: &mut InstrumentEngine<N>, frames: usize) -> Vec<Vec<f32>> {
    let mut out: Vec<Vec<f32>> = (0..9).map(|_| Vec::with_capacity(frames)).collect();
    for _ in 0..frames {
        let mut frame = [0.0f32; 9];
        e.render_routed_voices(|id, _, _, s| {
            if let Some(VoiceId(i)) = id {
                frame[i as usize] += s[0];
            }
        })
        .unwrap();
        for (o, f) in out.iter_mut().zip(frame) {
            o.push(f);
        }
    }
    out
}
/// The largest second difference: a click is a kink, which a smooth fade
/// (however steep for a low drum) does not make.
fn largest_kink(s: &[f32]) -> f32 {
    s.windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn an_unprepared_engine_refuses_a_hit() {
    let mut e = Box::new(InstrumentEngine::<4>::new(RATE).unwrap());
    assert_eq!(
        e.start_percussion(
            VoiceId(1),
            params(36.0, 0.0),
            profile(36, 0, Some(kick())),
            Route::default()
        ),
        Err(Error::NotPrepared)
    );
}

#[test]
fn a_key_up_does_not_cut_the_tail() {
    let mut held = engine::<4>();
    let mut up = engine::<4>();
    for e in [&mut held, &mut up] {
        e.start_percussion(
            VoiceId(1),
            params(36.0, 0.001),
            profile(36, 0, Some(kick())),
            Route::default(),
        )
        .unwrap();
    }
    up.command(Command::Release {
        id: VoiceId(1),
        at: Some(0.002),
    })
    .unwrap();
    let a = render_voices(&mut held, 24000);
    let b = render_voices(&mut up, 24000);
    assert_eq!(a[1], b[1]);
    // The kick rings well past the key up.
    assert!(a[1][12000].abs() > 0.0);
}

#[test]
fn a_hit_ends_by_itself_and_reports_its_source_ended() {
    let mut e = engine::<4>();
    e.start_percussion(
        VoiceId(1),
        params(42.0, 0.0),
        profile(42, 1, Some(hat(0.05))),
        Route::default(),
    )
    .unwrap();
    render_voices(&mut e, 2400);
    assert!(!e.state(VoiceId(1)).unwrap().source_ended);
    render_voices(&mut e, 24000);
    assert!(e.state(VoiceId(1)).unwrap().source_ended);
}

#[test]
fn a_note_outside_the_pad_map_is_silent_and_ends_at_once() {
    let mut e = engine::<4>();
    e.start_percussion(
        VoiceId(1),
        params(60.0, 0.0),
        profile(60, 0, None),
        Route::default(),
    )
    .unwrap();
    let out = render_voices(&mut e, 64);
    assert!(out[1].iter().all(|s| *s == 0.0));
    assert!(e.state(VoiceId(1)).unwrap().source_ended);
}

#[test]
fn a_retrigger_of_the_same_pad_fades_the_earlier_hit_without_a_click() {
    let mut e = engine::<8>();
    let second = 0.1;
    e.start_percussion(
        VoiceId(1),
        params(36.0, 0.0),
        profile(36, 0, Some(kick())),
        Route::default(),
    )
    .unwrap();
    e.start_percussion(
        VoiceId(2),
        params(36.0, second),
        profile(36, 0, Some(kick())),
        Route::default(),
    )
    .unwrap();
    let out = render_voices(&mut e, 9600);
    let onset = (second * RATE) as usize;
    let first = &out[1];
    // Before the second hit the first plays on; 5 ms after it, silence.
    assert!(first[onset - 1].abs() > 0.01);
    let fade = (0.005 * RATE) as usize;
    assert!(first[onset + fade..].iter().all(|s| *s == 0.0));
    assert!(first[onset + (0.003 * RATE) as usize - 1].abs() > 0.0);
    // The fade is smooth: no kink much sharper than the kick's own.
    let own = largest_kink(&first[onset - 2400..onset]);
    let kink = largest_kink(&first[onset - 2..onset + fade]);
    assert!(kink <= own * 2.0, "{kink} vs {own}");
    assert!(e.state(VoiceId(1)).unwrap().source_ended);
}

#[test]
fn a_closed_hat_chokes_the_open_hat_but_not_the_kick() {
    let mut e = engine::<8>();
    e.start_percussion(
        VoiceId(1),
        params(46.0, 0.0),
        profile(46, 1, Some(hat(0.8))),
        Route::default(),
    )
    .unwrap();
    e.start_percussion(
        VoiceId(2),
        params(36.0, 0.0),
        profile(36, 0, Some(kick())),
        Route::default(),
    )
    .unwrap();
    e.start_percussion(
        VoiceId(3),
        params(42.0, 0.05),
        profile(42, 1, Some(hat(0.05))),
        Route::default(),
    )
    .unwrap();
    let out = render_voices(&mut e, 9600);
    let onset = (0.05 * RATE) as usize;
    let fade = (0.005 * RATE) as usize;
    assert!(out[1][onset - 1].abs() > 0.0);
    assert!(out[1][onset + fade..].iter().all(|s| *s == 0.0));
    assert!(out[2][onset + fade..onset + 2 * fade]
        .iter()
        .any(|s| s.abs() > 0.01));
}

#[test]
fn a_hit_queued_ahead_of_an_earlier_one_still_chokes_it_at_its_onset() {
    let mut e = engine::<8>();
    // The later hit is admitted first.
    e.start_percussion(
        VoiceId(2),
        params(42.0, 0.05),
        profile(42, 1, Some(hat(0.05))),
        Route::default(),
    )
    .unwrap();
    e.start_percussion(
        VoiceId(1),
        params(46.0, 0.0),
        profile(46, 1, Some(hat(0.8))),
        Route::default(),
    )
    .unwrap();
    let out = render_voices(&mut e, 9600);
    let onset = (0.05 * RATE) as usize;
    assert!(out[1][onset - 1].abs() > 0.0);
    assert!(out[1][onset + (0.005 * RATE) as usize..]
        .iter()
        .all(|s| *s == 0.0));
    assert!(out[2][onset..onset + 480].iter().any(|s| s.abs() > 0.01));
}

#[test]
fn other_buses_and_destinations_do_not_choke() {
    let mut e = engine::<8>();
    e.prepare_routing(2).unwrap();
    e.start_percussion(
        VoiceId(1),
        params(36.0, 0.0),
        profile(36, 0, Some(kick())),
        Route::default(),
    )
    .unwrap();
    e.start_percussion(
        VoiceId(2),
        params(36.0, 0.02),
        profile(36, 0, Some(kick())),
        Route {
            destination: 1,
            bus: 0,
        },
    )
    .unwrap();
    e.start_percussion(
        VoiceId(3),
        params(36.0, 0.02),
        profile(36, 0, Some(kick())),
        Route {
            destination: 0,
            bus: 1,
        },
    )
    .unwrap();
    let out = render_voices(&mut e, 4800);
    assert!(out[1][(0.05 * RATE) as usize].abs() > 0.0);
}

#[test]
fn a_stop_fades_and_ends_the_hit() {
    let mut e = engine::<4>();
    e.start_percussion(
        VoiceId(1),
        params(46.0, 0.0),
        profile(46, 1, Some(hat(1.0))),
        Route::default(),
    )
    .unwrap();
    render_voices(&mut e, 480);
    e.command(Command::Stop { id: VoiceId(1) }).unwrap();
    let out = render_voices(&mut e, 4800);
    assert!(out[1][(0.04 * RATE) as usize..].iter().all(|s| *s == 0.0));
    assert!(e.state(VoiceId(1)).unwrap().source_ended);
}

#[test]
fn renders_repeat_bit_for_bit_whatever_the_slot_played_before() {
    let run = |warm: bool| {
        let mut e = engine::<4>();
        let mut id = 1;
        if warm {
            e.start_percussion(
                VoiceId(8),
                params(38.0, 0.0),
                profile(38, 0, Some(hat(0.3))),
                Route::default(),
            )
            .unwrap();
            render_voices(&mut e, 48000);
            e.command(Command::Clean { id: VoiceId(8) }).unwrap();
            id = 1;
        }
        let at = e.current_time() + 0.01;
        let mut sound = kick();
        sound.variation = Variation::DEFAULT;
        e.start_percussion(
            VoiceId(id),
            params(36.0, at),
            profile(36, 0, Some(sound)),
            Route::default(),
        )
        .unwrap();
        render_voices(&mut e, 4800)[1].clone()
    };
    let cold = run(false);
    // Another slot history, the same onset frame relative to its engine:
    // the seed follows the absolute onset frame, so compare two warm runs.
    assert_eq!(run(true), run(true));
    assert_eq!(cold, run(false));
}

#[test]
fn the_controllers_release_envelope_keeps_the_tail_and_a_short_one_fades() {
    use note_dsp::RenderCommand;
    let run = |duration: f64| {
        let mut e = engine::<4>();
        e.start_percussion(
            VoiceId(1),
            params(36.0, 0.0),
            profile(36, 0, Some(kick())),
            Route::default(),
        )
        .unwrap();
        render_voices(&mut e, 480);
        e.render_command(
            VoiceId(1),
            RenderCommand::Envelope {
                at: 0.01,
                held: 1.0,
                duration,
            },
        )
        .unwrap();
        render_voices(&mut e, 9600)[1].clone()
    };
    let mut untouched = engine::<4>();
    untouched
        .start_percussion(
            VoiceId(1),
            params(36.0, 0.0),
            profile(36, 0, Some(kick())),
            Route::default(),
        )
        .unwrap();
    let full = render_voices(&mut untouched, 480 + 9600)[1][480..].to_vec();
    // The logical release (the profile's 12 s backstop) changes nothing.
    assert_eq!(run(12.0), full);
    // A steal's short ramp fades the hit out.
    let stolen = run(0.01);
    assert!(stolen[(0.05 * RATE) as usize..].iter().all(|s| *s == 0.0));
}

#[test]
fn a_withdrawn_hit_never_chokes() {
    // The closed hat is built ahead, then withdrawn (a Cancel or a Stop)
    // before its onset: the open hat rings on through that moment, and
    // the withdrawn hit never sounds.
    let mut e = engine::<8>();
    e.start_percussion(
        VoiceId(1),
        params(46.0, 0.0),
        profile(46, 1, Some(hat(0.8))),
        Route::default(),
    )
    .unwrap();
    e.start_percussion(
        VoiceId(2),
        params(42.0, 0.05),
        profile(42, 1, Some(hat(0.05))),
        Route::default(),
    )
    .unwrap();
    // A second open hat on the same pad, also withdrawn: monophony is
    // decided at onsets too.
    e.start_percussion(
        VoiceId(3),
        params(46.0, 0.06),
        profile(46, 1, Some(hat(0.8))),
        Route::default(),
    )
    .unwrap();
    let mut out = render_voices(&mut e, 480);
    e.command(Command::Stop { id: VoiceId(2) }).unwrap();
    e.command(Command::Stop { id: VoiceId(3) }).unwrap();
    let rest = render_voices(&mut e, 9600 - 480);
    for (o, r) in out.iter_mut().zip(rest) {
        o.extend(r);
    }
    let onset = (0.05 * RATE) as usize;
    let fade = (0.005 * RATE) as usize;
    assert!(
        out[1][onset + 2 * fade..onset + 4 * fade]
            .iter()
            .any(|s| s.abs() > 0.01),
        "the open hat rings on"
    );
    assert!(out[1][(0.06 * RATE) as usize + fade..]
        .iter()
        .any(|s| s.abs() > 0.01));
    assert!(out[2].iter().all(|s| *s == 0.0), "the closed hat never sounds");
    assert!(out[3].iter().all(|s| *s == 0.0));
}

#[test]
fn hits_struck_at_the_same_frame_keep_the_later_admitted() {
    let mut e = engine::<8>();
    for id in [1, 2] {
        e.start_percussion(
            VoiceId(id),
            params(36.0, 0.01),
            profile(36, 0, Some(kick())),
            Route::default(),
        )
        .unwrap();
    }
    let out = render_voices(&mut e, 4800);
    assert!(out[1][(0.02 * RATE) as usize..].iter().all(|s| *s == 0.0));
    assert!(out[2][(0.02 * RATE) as usize..(0.03 * RATE) as usize]
        .iter()
        .any(|s| s.abs() > 0.01));
}
