//! The resonator piano as an engine family: a note is struck in the
//! pool voice of its slot, plays under the controller's envelope, lands its
//! damper at the key up (no fade), ends when its modes have died, fades on
//! a stop, is refused on an unprepared engine, and starts and renders on a
//! thread with a CoreAudio-sized stack.
#[path = "golden/resonator_piano.rs"]
mod golden;
use golden::*;
use note_dsp::resonator_voice::ResonatorProfile;
use note_dsp::{Error, InstrumentEngine, RenderCommand, Route, VoiceId, VoiceParams};

const RATE: f64 = 48000.0;

pub fn profile(velocity: f64) -> ResonatorProfile {
    ResonatorProfile {
        attack: 0.001,
        level: 1.0,
        release: 20.0,
        velocity,
        balance_chords: false,
        damper_time: 1.0,
        damper: 0.15,
        lift: 0.0,
        hardness: 0.0,
        felt: 0.0,
        centre: 0.0,
        lowpass: Some((9000.0, 0.707)),
        shelf: Some((200.0, 0.707, 2.0)),
        sympathy: 0.0,
    }
}
fn params(midi: f64, start: f64) -> VoiceParams {
    VoiceParams {
        midi,
        velocity: 0.7,
        start_time: start,
        ..Default::default()
    }
}
fn engine<const N: usize>() -> Box<InstrumentEngine<N>> {
    let mut e = Box::new(InstrumentEngine::<N>::new(RATE).unwrap());
    e.prepare_resonator_voices().unwrap();
    e
}
/// `frames` frames summed over voices, interleaved.
fn render<const N: usize>(e: &mut InstrumentEngine<N>, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(2 * frames);
    for _ in 0..frames {
        let mut sum = [0.0f32; 2];
        e.render_routed(|_, _, s| {
            sum[0] += s[0];
            sum[1] += s[1];
        })
        .unwrap();
        out.extend_from_slice(&sum);
    }
    out
}
fn peak(s: &[f32]) -> f32 {
    s.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}
fn rms(s: &[f32]) -> f64 {
    (s.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / s.len().max(1) as f64).sqrt()
}

#[test]
fn an_unprepared_engine_refuses_and_a_bad_profile_is_invalid() {
    let tables = image_tables();
    let mut e = Box::new(InstrumentEngine::<4>::new(RATE).unwrap());
    let route = Route::default();
    assert_eq!(
        e.start_resonator(VoiceId(1), params(60.0, 0.0), profile(0.6), &tables, route),
        Err(Error::NotPrepared)
    );
    e.prepare_resonator_voices().unwrap();
    let bad = ResonatorProfile {
        damper: 0.0,
        ..profile(0.6)
    };
    assert_eq!(
        e.start_resonator(VoiceId(1), params(60.0, 0.0), bad, &tables, route),
        Err(Error::InvalidParameter)
    );
    // Preparation closes once rendering starts.
    let mut late = Box::new(InstrumentEngine::<4>::new(RATE).unwrap());
    render(&mut late, 1);
    assert_eq!(
        late.prepare_resonator_voices(),
        Err(Error::PreparationAfterStart)
    );
}

#[test]
fn a_note_sounds_lands_its_damper_on_the_key_up_and_ends() {
    let tables = with_damper(&image_tables());
    let mut e = engine::<4>();
    e.start_resonator(
        VoiceId(1),
        params(60.0, 0.01),
        profile(0.7),
        &tables,
        Route::default(),
    )
    .unwrap();
    // Silent until its onset, then it sounds.
    let before = render(&mut e, 480);
    assert_eq!(peak(&before), 0.0);
    let held = render(&mut e, 4800);
    assert!(peak(&held) > 1e-3, "{}", peak(&held));
    assert!(held.iter().all(|v| v.is_finite()));
    // The controller's release (its logical release, 20 s) is the key up:
    // no fade, the damper lands and the note dies well before 20 s.
    let now = e.current_time();
    e.render_command(
        VoiceId(1),
        RenderCommand::Envelope {
            at: now,
            held: 1.0,
            duration: 20.0,
        },
    )
    .unwrap();
    let state = e.state(VoiceId(1)).unwrap();
    assert!(state.released && !state.ended && !state.source_ended);
    let first = render(&mut e, 48);
    // No fade: the first frames after the key up are as loud as before it.
    assert!(rms(&first) > 0.3 * rms(&held[held.len() - 96..]));
    let mut ended_at = None;
    for second in 0..8 {
        render(&mut e, 48000);
        if e.state(VoiceId(1)).unwrap().source_ended {
            ended_at = Some(second);
            break;
        }
    }
    assert!(ended_at.is_some(), "the damped note never ended");
    // The host cleans it.
    e.render_command(VoiceId(1), RenderCommand::Disconnect)
        .unwrap();
    render(&mut e, 1);
    assert!(e.state(VoiceId(1)).unwrap().ended);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn a_stop_fades_and_ends_the_source() {
    let tables = image_tables();
    let mut e = engine::<4>();
    e.start_resonator(
        VoiceId(7),
        params(28.0, 0.0),
        profile(0.9),
        &tables,
        Route::default(),
    )
    .unwrap();
    render(&mut e, 2400);
    let now = e.current_time();
    e.render_command(
        VoiceId(7),
        RenderCommand::Envelope {
            at: now,
            held: 1.0,
            duration: 0.008,
        },
    )
    .unwrap();
    // An 8 ms fade (384 frames), then silence.
    let fade = render(&mut e, 480);
    assert!(peak(&fade[..64]) > 0.01);
    assert_eq!(peak(&fade[2 * 400..]), 0.0, "faded to silence");
    assert!(e.state(VoiceId(7)).unwrap().source_ended);
}

#[test]
fn a_key_the_tables_lack_ends_at_once() {
    let tables = image_tables();
    let mut e = engine::<4>();
    e.start_resonator(
        VoiceId(3),
        params(10.0, 0.0),
        profile(0.6),
        &tables,
        Route::default(),
    )
    .unwrap();
    let out = render(&mut e, 64);
    assert_eq!(peak(&out), 0.0);
    assert!(e.state(VoiceId(3)).unwrap().source_ended);
}

#[test]
fn the_engine_plays_the_voices_frames_through_its_chain() {
    // Without a voice chain or envelope ramp, the engine's frames are the
    // voice's own: struck with the profile's hardness and the seed of its
    // onset frame and key, at the pool's floor, a frame at a time (which
    // is the block render in blocks of FRAME_CULL, bit for bit).
    use note_dsp::resonator_piano::{Voicing, FRAME_CULL};
    use note_dsp::resonator_voice::{seed, FLOOR_DB};
    let tables = with_damper(&image_tables());
    let mut e = engine::<2>();
    let bare = ResonatorProfile {
        attack: 1e-9,
        hardness: 0.5,
        felt: 0.0,
        centre: 0.0,
        lowpass: None,
        shelf: None,
        sympathy: 0.0,
        ..profile(0.8)
    };
    e.start_resonator(
        VoiceId(1),
        params(96.0, 0.0),
        bare,
        &tables,
        Route::default(),
    )
    .unwrap();
    let got = render(&mut e, 48000);
    let mut v = Voice::new(RATE as f32).unwrap();
    v.set_floor(FLOOR_DB);
    v.start_with(
        &tables,
        96,
        0.8,
        Voicing {
            hardness: 0.5,
            felt: 0.0,
            centre_hz: 0.0,
        },
        Some(seed(0, 96)),
    );
    let n = FRAME_CULL as usize;
    let (mut l, mut r) = (vec![0.0f32; 48000], vec![0.0f32; 48000]);
    for (l, r) in l.chunks_mut(n).zip(r.chunks_mut(n)) {
        v.render_add_stereo(l, r);
    }
    let want: Vec<f32> = l.iter().zip(&r).flat_map(|(l, r)| [*l, *r]).collect();
    // The first frame is under the envelope's onset (zero).
    assert_eq!(got[2..], want[2..], "bit for bit");
}

#[test]
fn a_pitch_bend_bends_a_held_note() {
    let tables = image_tables();
    let mut e = engine::<2>();
    e.start_resonator(
        VoiceId(1),
        params(60.0, 0.0),
        profile(0.7),
        &tables,
        Route::default(),
    )
    .unwrap();
    let plain = render(&mut e, 9600);
    e.command(note_dsp::Command::PitchBend {
        id: VoiceId(1),
        semitones: 2.0,
    })
    .unwrap();
    let bent = render(&mut e, 9600);
    assert!(bent.iter().all(|v| v.is_finite()));
    assert_eq!(e.state(VoiceId(1)).unwrap().pitch_bend, 2.0);
    // The bend reached the voice: the late frames differ from an unbent
    // copy's.
    let mut f = engine::<2>();
    f.start_resonator(
        VoiceId(1),
        params(60.0, 0.0),
        profile(0.7),
        &tables,
        Route::default(),
    )
    .unwrap();
    assert_eq!(render(&mut f, 9600), plain);
    assert_ne!(render(&mut f, 9600)[9000..], bent[9000..]);
}

#[test]
fn notes_start_and_render_on_a_coreaudio_sized_stack() {
    // Prepared on an ordinary thread, then played on a 512 KiB one (a
    // CoreAudio IO thread's stack): admission strikes the pool voice in
    // place and nothing large crosses the stack.
    let tables = std::sync::Arc::new(with_damper(&image_tables()));
    let mut e = engine::<96>();
    let t = tables.clone();
    let handle = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            for i in 0..96u32 {
                let midi = [28.0, 60.0, 96.0][i as usize % 3];
                e.start_resonator(
                    VoiceId(i + 1),
                    params(midi, 0.0),
                    profile(0.7),
                    &t,
                    Route::default(),
                )
                .unwrap();
            }
            let out = render(&mut e, 2048);
            for i in 0..96u32 {
                let now = e.current_time();
                e.render_command(
                    VoiceId(i + 1),
                    RenderCommand::Envelope {
                        at: now,
                        held: 1.0,
                        duration: 20.0,
                    },
                )
                .unwrap();
            }
            let out2 = render(&mut e, 2048);
            (peak(&out), out2.iter().all(|v| v.is_finite()))
        })
        .unwrap();
    let (loud, finite) = handle.join().unwrap();
    assert!(loud > 1e-3 && finite);
}

/// The family's own golden (no existing golden is touched): three notes
/// through the engine, one struck harder than fitted, one released (its
/// damper lifted part way), one bent, one stolen; both channels,
/// interleaved, hashed. Pinned in release builds, where the voice's goldens
/// are pinned.
// The second note's key up at lift 0.4 is the raised felt's grip (`felt_grip`).
// Pinned with poles held inside their radius
// at the strike (`resonator_piano::inside`), on the merged voice.
// Pinned with the test tables' powers by plain multiplication
// (`golden::power`, not `powi`), so this pin now holds in debug and release
// alike and is checked in both.
const ENGINE_PINNED: [(u32, u64); 2] = [(48000, 0xf103097ef1cb3431), (44100, 0xbb10fffce7d0406e)];

fn engine_render(rate: f64) -> Vec<f32> {
    engine_render_voiced(rate, 0.0, 0.0)
}

/// [`engine_render`] with the first two notes through a felt strip and
/// their low end centred.
fn engine_render_voiced(rate: f64, felt: f64, centre: f64) -> Vec<f32> {
    let tables = with_damper(&image_tables());
    let mut e = Box::new(InstrumentEngine::<4>::new(rate).unwrap());
    e.prepare_resonator_voices().unwrap();
    let start = |e: &mut InstrumentEngine<4>, id: u32, midi: f64, at: f64, p: ResonatorProfile| {
        e.start_resonator(VoiceId(id), params(midi, at), p, &tables, Route::default())
            .unwrap();
    };
    start(
        &mut e,
        1,
        28.0,
        0.0,
        ResonatorProfile {
            hardness: 0.7,
            felt,
            centre,
            ..profile(0.9)
        },
    );
    start(
        &mut e,
        2,
        60.0,
        0.013,
        ResonatorProfile {
            lift: 0.4,
            felt,
            centre,
            ..profile(0.6)
        },
    );
    start(&mut e, 3, 96.0, 0.021, profile(0.8));
    let frames = (rate * 1.5) as usize;
    let mut out = Vec::with_capacity(2 * frames);
    for f in 0..frames {
        let now = f as f64 / rate;
        if f == (0.4 * rate) as usize {
            e.render_command(
                VoiceId(2),
                RenderCommand::Envelope {
                    at: now,
                    held: 1.0,
                    duration: 20.0,
                },
            )
            .unwrap();
        }
        if f == (0.5 * rate) as usize {
            e.command(note_dsp::Command::PitchBend {
                id: VoiceId(3),
                semitones: -1.5,
            })
            .unwrap();
        }
        if f == (1.0 * rate) as usize {
            e.render_command(
                VoiceId(1),
                RenderCommand::Envelope {
                    at: now,
                    held: 1.0,
                    duration: 0.008,
                },
            )
            .unwrap();
        }
        let mut sum = [0.0f32; 2];
        e.render_routed(|_, _, s| {
            sum[0] += s[0];
            sum[1] += s[1];
        })
        .unwrap();
        out.extend_from_slice(&sum);
    }
    out
}

#[test]
fn the_engine_familys_render_is_pinned() {
    let mut got = Vec::new();
    for (rate, _) in ENGINE_PINNED {
        let out = engine_render(f64::from(rate));
        assert!(out.iter().all(|v| v.is_finite()));
        assert!(peak(&out) > 0.05);
        assert_eq!(fnv(&out), fnv(&engine_render(f64::from(rate))), "repeats");
        got.push((rate, fnv(&out)));
    }
    eprintln!("{got:x?}");
    for ((rate, hash), (_, pinned)) in got.iter().zip(ENGINE_PINNED) {
        assert_eq!(*hash, pinned, "resonator engine family at {rate} Hz");
    }
}

/// The felt strip's and the centred low end's own golden: the
/// family's golden render with its first two notes through a strip at 0.8
/// and centred under 150 Hz. The family's golden above is untouched.
const ENGINE_FELT_PINNED: [(u32, u64); 2] =
    [(48000, 0x8b5a87002a0d685c), (44100, 0x18275818e388fcb3)];

#[test]
fn the_engine_familys_felt_and_centred_render_is_pinned() {
    let mut got = Vec::new();
    for (rate, _) in ENGINE_FELT_PINNED {
        let out = engine_render_voiced(f64::from(rate), 0.8, 150.0);
        assert!(out.iter().all(|v| v.is_finite()));
        assert!(peak(&out) > 0.05);
        assert_ne!(
            fnv(&out),
            fnv(&engine_render(f64::from(rate))),
            "the voicing is heard"
        );
        assert_eq!(
            fnv(&out),
            fnv(&engine_render_voiced(f64::from(rate), 0.8, 150.0)),
            "repeats"
        );
        got.push((rate, fnv(&out)));
    }
    eprintln!("{got:x?}");
    for ((rate, hash), (_, pinned)) in got.iter().zip(ENGINE_FELT_PINNED) {
        assert_eq!(
            *hash, pinned,
            "resonator engine family, felt and centred, at {rate} Hz"
        );
    }
}

#[test]
fn open_strings_keep_their_bus_after_the_last_key_disconnects() {
    let tables = with_damper(&image_tables());
    let mut e = engine::<4>();
    let bus = note_dsp::instrument::COUNT;
    e.set_sustain(true);
    e.start_resonator(
        VoiceId(1),
        params(60.0, 0.0),
        ResonatorProfile {
            sympathy: 0.3,
            ..profile(0.7)
        },
        &tables,
        Route {
            destination: 0,
            bus,
        },
    )
    .unwrap();
    render(&mut e, 4800);
    e.render_command(VoiceId(1), RenderCommand::Disconnect)
        .unwrap();
    assert_eq!(e.active_voices(), 0);
    // Beyond the mixer's quiet interval, a piano can still be sending
    // audio. Reusing its bus now would send that audio into a new patch.
    render(&mut e, 6000);
    assert!(peak(&render(&mut e, 512)) > 0.0);
    assert!(e.active_buses()[bus]);
    assert!(matches!(
        e.rebind_bus(bus, None),
        Err((Error::PreparationAfterStart, _))
    ));
    e.set_sustain(false);
    for _ in 0..100 {
        if !e.bus_active(bus) {
            break;
        }
        render(&mut e, 4800);
    }
    assert!(!e.active_buses()[bus]);
    e.rebind_bus(bus, None).unwrap();
}

/// The open strings: a note with `sympathy` makes the
/// strings whose dampers are off ring with it. With the pedal down a
/// staccato note leaves the bank ringing (re the same render at sympathy
/// 0); with the pedal up (and keys with dampers) far less does.
#[test]
fn the_open_strings_ring_with_the_pedal_and_not_without() {
    let tables = with_damper(&image_tables());
    let render = |sympathy: f64, pedal: bool| {
        let mut e = Box::new(InstrumentEngine::<16>::new(48000.0).unwrap());
        e.prepare_resonator_voices().unwrap();
        e.set_sustain(pedal);
        let params = VoiceParams {
            midi: 60.0,
            velocity: 0.7,
            start_time: 0.0,
            ..Default::default()
        };
        e.start_resonator(
            VoiceId(1),
            params,
            ResonatorProfile {
                sympathy,
                ..profile(0.7)
            },
            &tables,
            Route::default(),
        )
        .unwrap();
        // A staccato note: its key comes up at 0.1 s.
        e.render_command(
            VoiceId(1),
            RenderCommand::Envelope {
                at: 0.1,
                held: 0.1,
                duration: 20.0,
            },
        )
        .unwrap();
        let mut out = Vec::new();
        for _ in 0..(48000 * 2) {
            let mut s = [0.0f32; 2];
            e.render_routed(|_, _, x| {
                s[0] += x[0];
                s[1] += x[1];
            })
            .unwrap();
            out.push(s);
        }
        out
    };
    let level = |o: &[[f32; 2]], a: f64, b: f64| {
        let (a, b) = ((a * 48000.0) as usize, (b * 48000.0) as usize);
        let e: f64 = o[a..b]
            .iter()
            .map(|s| f64::from(s[0]).powi(2) + f64::from(s[1]).powi(2))
            .sum();
        10.0 * (e / (b - a) as f64 + 1e-30).log10()
    };
    // With the pedal down the note's own damper stays off its strings too: the key up lands nothing until the pedal lifts.
    let (none_up, none_down) = (render(0.0, false), render(0.0, true));
    assert!(
        level(&none_down, 0.5, 1.5) > level(&none_up, 0.5, 1.5) + 20.0,
        "the pedal holds the released note"
    );
    let free = render(0.3, true);
    let damped = render(0.3, false);
    let halo = |o: &[[f32; 2]], none: &[[f32; 2]]| {
        let d: Vec<[f32; 2]> = o
            .iter()
            .zip(none)
            .map(|(a, b)| [a[0] - b[0], a[1] - b[1]])
            .collect();
        level(&d, 0.5, 1.5)
    };
    let (h_free, h_damped) = (halo(&free, &none_down), halo(&damped, &none_up));
    assert!(h_free > -120.0, "{h_free}");
    assert!(h_free > h_damped + 10.0, "pedal {h_free:.1} dB, no pedal {h_damped:.1} dB");
}

/// A restrike: a key struck again while its
/// string still sounds is the same string. The first strike's motion,
/// part damped by its key up, rings on at its free rate under the second
/// strike (the key going down lifts the damper), and the second key up
/// lands the damper on both.
#[test]
fn a_restruck_string_keeps_its_motion_and_the_new_key_up_damps_it() {
    let tables = with_damper(&image_tables());
    let render = |first: bool| {
        let mut e = Box::new(InstrumentEngine::<16>::new(48000.0).unwrap());
        e.prepare_resonator_voices().unwrap();
        let strike = |e: &mut InstrumentEngine<16>, id: u32, at: f64, up: f64| {
            e.start_resonator(
                VoiceId(id),
                VoiceParams {
                    midi: 60.0,
                    velocity: 0.6,
                    start_time: at,
                    ..Default::default()
                },
                profile(0.6),
                &tables,
                Route::default(),
            )
            .unwrap();
            e.render_command(
                VoiceId(id),
                RenderCommand::Envelope {
                    at: up,
                    held: up - at,
                    duration: 20.0,
                },
            )
            .unwrap();
        };
        let mut out = Vec::new();
        if first {
            strike(&mut e, 1, 0.0, 0.1);
        }
        for f in 0..(48000 * 2) {
            if f == 7200 {
                // 50 ms after the first key up, the key goes down again.
                strike(&mut e, 2, 0.15, 1.0);
            }
            let mut s = 0.0f32;
            e.render_routed(|_, _, x| s += x[0] + x[1]).unwrap();
            out.push(s);
        }
        out
    };
    let both = render(true);
    let second = render(false);
    let old: Vec<f32> = both.iter().zip(&second).map(|(a, b)| a - b).collect();
    let level_of = |x: &[f32], a: f64, b: f64| {
        let (a, b) = ((a * 48000.0) as usize, (b * 48000.0) as usize);
        10.0 * (x[a..b].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / (b - a) as f64 + 1e-30)
            .log10()
    };
    let level = |a: f64, b: f64| level_of(&old, a, b);
    // Between the strikes the damper works (a drop over 0.1-0.15 s);
    // after the second strike the old motion falls at its free rate
    // (slow), then at the damper's again after the second key up.
    let (held1, held2) = (level(0.3, 0.5), level(0.7, 0.9));
    let (damped1, damped2) = (level(1.1, 1.2), level(1.3, 1.4));
    assert!(held1 > -200.0, "{held1}");
    assert!(held1 - held2 < 12.0, "free under the second strike: {held1:.1} -> {held2:.1} dB");
    // As fast as the second strike's own damped fall over the same time.
    let own = level_of(&second, 1.1, 1.2) - level_of(&second, 1.3, 1.4);
    assert!(
        damped1 - damped2 > 0.7 * own && own > 6.0,
        "damped by the second key up: {damped1:.1} -> {damped2:.1} dB (its own fall {own:.1} dB)"
    );
}

#[test]
fn recycling_a_restrike_id_does_not_move_a_ringing_string_to_a_different_key() {
    let tables = with_damper(&image_tables());
    let play = |next_id| {
        let mut e = engine::<4>();
        for id in [1, 2] {
            e.start_resonator(
                VoiceId(id),
                params(60.0, e.current_time()),
                profile(0.7),
                &tables,
                Route::default(),
            )
            .unwrap();
            render(&mut e, 128);
        }
        // Steal the second strike before the first has folded into it.
        e.render_command(VoiceId(2), RenderCommand::Disconnect)
            .unwrap();
        e.start_resonator(
            VoiceId(next_id),
            params(96.0, e.current_time()),
            profile(0.7),
            &tables,
            Route::default(),
        )
        .unwrap();
        e.set_render_end(e.frame() + 4096);
        render(&mut e, 4096)
    };
    assert!(play(2) == play(3), "id reuse changed the ringing notes");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_restrikes_keep_each_bridge_fold_damper_and_sample_in_order() {
    use note_dsp::track_render::TrackBlockCache;
    let mut serial = engine::<32>();
    let mut scheduled = engine::<32>();
    let tables = with_damper(&image_tables());
    let mut cache = TrackBlockCache::<32, 191>::new();
    for engine in [&mut serial, &mut scheduled] {
        engine.prepare_routing(4).unwrap();
    }
    let mut second_strike_jobs = 0;
    for pass in 0..32 {
        let frames = [128, 65, 191][pass % 3];
        for e in [&mut serial, &mut scheduled] {
            let frame = e.frame();
            if pass == 0 || pass == 3 {
                let now = frame as f64 / RATE;
                for track in 0..4 {
                    for (key, midi) in [28.0, 60.0, 96.0].into_iter().enumerate() {
                        let id =
                            VoiceId((if pass == 0 { 1 } else { 15 }) + (track * 3 + key) as u32);
                        let mut voice = profile(0.74);
                        voice.sympathy = 0.8;
                        // Move Pedal while one track repeats its keys.
                        if track == 1 {
                            voice.damper_time = if pass == 0 { 0.55 } else { 2.0 };
                        }
                        e.start_resonator(
                            id,
                            params(midi, now),
                            voice,
                            &tables,
                            Route {
                                destination: track,
                                bus: 0,
                            },
                        )
                        .unwrap();
                        if pass == 3 {
                            let at = now + (370 + 43 * key) as f64 / RATE;
                            e.render_command(
                                id,
                                RenderCommand::Envelope {
                                    at,
                                    held: at - now,
                                    duration: 20.0,
                                },
                            )
                            .unwrap();
                        }
                    }
                }
            }
            e.set_render_end(frame + frames as u64);
        }
        let jobs = scheduled.prepare_track_block_with_limit(&mut cache, frames, 4, |j| {
            for job in j.iter_mut().rev() {
                job.render();
            }
        });
        if pass == 3 {
            second_strike_jobs = jobs;
        }
        for _ in 0..frames {
            let mut expected = Vec::new();
            let mut actual = Vec::new();
            serial
                .render_routed_voices(|i, t, b, s| expected.push((i, t, b, s.map(f32::to_bits))))
                .unwrap();
            let emit = |i, t, b, s: [f32; 2]| actual.push((i, t, b, s.map(f32::to_bits)));
            if jobs == 0 {
                scheduled.render_routed_voices(emit).unwrap();
            } else {
                scheduled.render_cached_routed_voices(&cache, emit).unwrap();
            }
            assert_eq!(actual, expected, "frame {}", serial.frame());
        }
    }
    assert!(
        second_strike_jobs >= 2,
        "the restruck keys distributed across lanes"
    );
}

#[test]
fn chord_balance_only_trims_the_one_strong_key_on_its_own_bridge() {
    let tables = tables();
    let play = |balance, notes: &[(u8, u8, f64, usize)]| {
        let mut e = engine::<8>();
        e.prepare_routing(2).unwrap();
        let mut out = vec![Vec::new(); notes.len()];
        for (i, &(key, velocity, at, destination)) in notes.iter().enumerate() {
            let mut p = profile(f64::from(velocity) / 127.);
            p.balance_chords = balance;
            e.start_resonator(
                VoiceId(i as u32 + 1),
                params(f64::from(key), at),
                p,
                &tables,
                Route {
                    destination,
                    bus: 0,
                },
            )
            .unwrap();
        }
        for _ in 0..4800 {
            e.render_routed_voices(|id, _, _, s| {
                if let Some(id) = id {
                    out[id.0 as usize - 1].extend(s);
                }
            })
            .unwrap();
        }
        out
    };
    // A held single note, a dyad, a different track, a repeated key, a
    // missing key, a roll, normal voicing and a loud chord are unchanged.
    let top = (60, 127, 0., 0);
    let low = (28, 55, 0., 0);
    let high = (96, 60, 0., 0);
    for notes in [
        vec![top],
        vec![top, low],
        vec![top, low, (96, 60, 0., 1)],
        vec![top, low, low],
        vec![top, low, (61, 60, 0., 0)],
        vec![top, low, (96, 60, 0.055, 0)],
        vec![(60, 81, 0., 0), low, high],
        vec![top, (28, 120, 0., 0), high],
    ] {
        assert!(play(true, &notes) == play(false, &notes), "{notes:?}");
    }
    for notes in [[top, low, high], [low, top, high], [low, high, top]] {
        let dry = play(false, &notes);
        let balanced = play(true, &notes);
        for (i, note) in notes.iter().enumerate() {
            if *note == top {
                let db = 20.0 * (rms(&balanced[i]) / rms(&dry[i])).log10();
                assert!((db + 4.5).abs() < 0.001, "{db} dB");
            } else {
                assert!(balanced[i] == dry[i]);
            }
        }
    }
    // A strong first note already sounding must not anticipate a future
    // third strike. Its level eases down once that key joins the chord.
    let staggered = [top, low, (96, 60, 0.025, 0)];
    let dry = play(false, &staggered);
    let balanced = play(true, &staggered);
    assert!(dry[0][..2400] == balanced[0][..2400]);
    assert!(rms(&balanced[0][3000..]) < rms(&dry[0][3000..]) * 0.61);
}

#[test]
fn a_later_strong_key_cancels_the_trim_only_when_it_sounds() {
    use note_dsp::track_render::TrackBlockCache;
    let t = tables();
    let mut keys = t.keys().to_vec();
    let mut extra = keys[1].clone();
    extra.midi = 97;
    keys.push(extra);
    let tables = Tables::new(t.reference_velocity(), keys).unwrap();
    let render = |ahead: bool, workers: bool, balance: bool| {
        let mut e = engine::<8>();
        // Two tracks, eight voices, so the worker case actually dispatches.
        // Both changes in the chord land in its first block.
        e.prepare_routing(2).unwrap();
        let mut cache = TrackBlockCache::<8, 2048>::new();
        let chord = [
            (60., 127., 0),
            (28., 55., 0),
            (96., 60., 480),
            (97., 120., 1680),
        ];
        let mut out = Vec::new();
        let mut parallel = false;
        while e.frame() < 4096 {
            let start = e.frame();
            for (i, &(key, v, at)) in chord.iter().enumerate().rev() {
                if (ahead && start == 0) || (!ahead && at == start) {
                    let mut p = profile(v / 127.);
                    p.balance_chords = balance;
                    for destination in 0..2 {
                        e.start_resonator(
                            VoiceId((i + 4 * destination) as u32 + 1),
                            params(key, at as f64 / RATE),
                            p,
                            &tables,
                            Route { destination, bus: 0 },
                        )
                        .unwrap();
                    }
                }
            }
            let frames = if workers { 2048 } else { 1 };
            e.set_render_end(start + frames as u64);
            let jobs = e.prepare_track_block_with_limit(&mut cache, frames, 4, |_| {});
            parallel |= jobs > 0;
            for _ in 0..frames {
                let emit = |id, _, _, sample: [f32; 2]| {
                    if id == Some(VoiceId(1)) {
                        out.push(sample[0])
                    }
                };
                if jobs > 0 {
                    e.render_cached_routed_voices(&cache, emit).unwrap();
                } else {
                    e.render_routed_voices(emit).unwrap();
                }
            }
        }
        assert_eq!(parallel, workers);
        out
    };
    let live = render(false, false, true);
    let dry = render(false, false, false);
    assert!(live[..480] == dry[..480]);
    assert!(rms(&live[800..1680]) < rms(&dry[800..1680]) * 0.61);
    assert!(live[2000..] == dry[2000..]);
    assert!(live == render(true, false, true));
    assert!(live == render(true, true, true));
}
