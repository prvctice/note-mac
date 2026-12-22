//! Audio tracks enter the shared mixer as normal track strips on their own
//! audio-input buses: meters, strip controls and the room/master path apply,
//! and the track's strip carries the take unchanged (to f32 rounding) at
//! unity settings.
use note_audio_render::{input_profile, Ack, Applied, InputBuses, MixerControl, Renderer, TRACKS};
use note_dsp::{
    biquad::Kind,
    convolver::{Convolver, Impulse, Prepared},
    instrument::{input_bus, BUSES, COUNT, CUSTOM_BUSES, INPUT_BUSES},
    mixer::{Configuration, Mixer, Monitor},
    strip::{Band, Parameters},
};
use std::sync::atomic::Ordering;

fn take(frames: usize) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|i| {
            let x = ((i * 7919) % 1000) as f32 / 1000.0 - 0.5;
            [x * 0.5, -x * 0.25]
        })
        .collect()
}

#[test]
fn input_buses_follow_the_instrument_and_custom_buses() {
    assert_eq!(INPUT_BUSES, TRACKS as usize);
    assert_eq!(input_bus(0), COUNT + CUSTOM_BUSES);
    assert_eq!(input_bus(INPUT_BUSES - 1), BUSES - 1);
}

// The host's parity tests also enable the web suite. Verify the native
// layout here with just native-headroom, without that feature unification.
#[cfg(feature = "native-headroom")]
#[test]
fn the_stock_suite_and_two_kit_generations_fit_below_the_audio_inputs() {
    assert_eq!(note_instrument::live::SLOTS, 12);
    assert!(input_bus(0) >= COUNT + note_instrument::SUITE.len() + 2);
    assert!(input_bus(INPUT_BUSES - 1) < u32::BITS as usize);
}

#[test]
fn a_routed_audio_track_reaches_its_meter_and_the_mix_and_an_unrouted_one_is_ignored() {
    check_route(0);
}

#[test]
fn the_last_audio_input_reaches_the_mix_without_crossing_into_rack_bits() {
    check_route(INPUT_BUSES - 1);
}

fn check_route(track: usize) {
    let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
    port.shared.meters_requested.store(true, Ordering::Release);
    port.commands.mixer(MixerControl::Input { track }).unwrap();
    let signal = take(256);
    let mut heard = false;
    let mut meter = f64::NEG_INFINITY;
    let mut other = f64::NEG_INFINITY;
    for _ in 0..40 {
        let mut output = [0.0f32; 512];
        renderer.output_to_bus(
            &mut output,
            2,
            InputBuses {
                tracks: [&signal[..]; TRACKS as usize],
                ..Default::default()
            },
        );
        while let Ok(pcm) = port.capture.pop() {
            heard |= pcm.left[..pcm.len].iter().any(|s| *s != 0.0);
            if let Some(m) = pcm.meters {
                meter = meter.max(m.strips[track].peak);
                other = other.max(m.strips[1].peak);
            }
        }
    }
    assert!(heard, "the take reaches the recording tap");
    assert!(meter > -40.0, "track {track} meter reads the take: {meter}");
    assert!(other < -100.0, "an unrouted track hears nothing: {other}");
    let mut routed = false;
    while let Ok(ack) = port.acknowledgments.pop() {
        if let Ack::Mixer {
            control: MixerControl::Input { track: t },
            status,
            ..
        } = ack
        {
            routed = t == track && status == Applied::Ok;
        }
    }
    assert!(routed);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    // Out-of-range tracks are refused.
    port.commands
        .mixer(MixerControl::Input {
            track: TRACKS as usize,
        })
        .unwrap();
    let mut output = [0.0f32; 512];
    renderer.output_to_bus(&mut output, 2, InputBuses::default());
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 2);
}

#[test]
fn the_track_strip_carries_a_take_unchanged_at_unity_settings() {
    let rate = 48000.0;
    let bands = note_core::mixer::BANDS.map(|b| Band {
        kind: match b.kind {
            "lowshelf" => Kind::Lowshelf,
            "peaking" => Kind::Peaking,
            _ => Kind::Highshelf,
        },
        frequency: b.frequency,
        q: b.q.unwrap_or(1.0),
    });
    let room = Convolver::new(Prepared::new(Impulse::room(rate, true).unwrap()).unwrap()).unwrap();
    let profiles = note_audio_render::instruments().unwrap().bus_profiles();
    let mut mixer = Mixer::with_buses(
        Configuration {
            rate,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.0,
            monitor: Monitor {
                volume: 1.0,
                muted: false,
            },
        },
        room,
        &profiles,
    )
    .unwrap();
    mixer
        .configure_bus(input_bus(1), input_profile(), None)
        .unwrap();
    mixer.activate(1, input_bus(1)).unwrap();
    let signal = take(4800);
    let mut exact = 0;
    let mut worst = 0.0f32;
    for x in &signal {
        mixer.add(1, input_bus(1), *x).unwrap();
        mixer.process([0.0; 2], [0.0; 2]).unwrap();
        let y = mixer.track_sample(1).unwrap();
        exact += usize::from(y == *x);
        worst = worst.max((y[0] - x[0]).abs()).max((y[1] - x[1]).abs());
    }
    println!("strip: {exact}/{} exact, worst {worst:e}", signal.len());
    // Only a few samples differ, at the level of f32 rounding in the strip's
    // filters (about 1e-14).
    assert!(exact * 100 >= signal.len() * 99);
    assert!(worst < 1e-12, "unity strip changes the take by {worst:e}");
}
