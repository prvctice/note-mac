//! Measured renders of live sound swaps on the shared renderer: choosing an
//! attitude or environment (or republishing the same one, as a song reopen
//! or an instrument change does) under a sounding note must not mute, click
//! or cut it, nor the reverb tail behind it. Each render is compared with
//! the same render without the swap, window by window (10 ms RMS).
use note_audio_render::{
    Ack, Applied, Control, InputBuses, Message, MixerControl, Port, Renderer, TrackSound, BLOCK,
};
use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Field, Kind, ParamSet};
use note_dsp::instrument::Instrument;
use note_dsp::{live_timing::VoiceToken, RenderCommand, VoiceParams};
use std::sync::atomic::Ordering;

const RATE: u32 = 48000;
/// 10 ms.
const WINDOW: usize = 480;

fn prepared(blocks: Vec<BlockSpec>) -> Box<Chain> {
    Box::new(Chain::prepare(&ChainSpec { blocks, seed: 7 }, f64::from(RATE)).unwrap())
}
/// An attitude: a gain stage (`gain_db`).
fn attitude(db: f64) -> Box<Chain> {
    prepared(vec![BlockSpec::new(Kind::Gain, Field::Attitude)
        .with("gain_db", None, db)
        .unwrap()])
}
/// A long hall (an environment block).
fn hall(decay: f64) -> Box<Chain> {
    prepared(vec![BlockSpec::new(Kind::Reverb, Field::Environment)
        .with("decay", None, decay)
        .unwrap()
        .with("mix", None, 0.5)
        .unwrap()])
}
/// A small dry room (another environment).
fn booth() -> Box<Chain> {
    prepared(vec![BlockSpec::new(Kind::Reverb, Field::Environment)
        .with("decay", None, 0.2)
        .unwrap()
        .with("size", None, 0.1)
        .unwrap()
        .with("mix", None, 0.1)
        .unwrap()])
}
fn slot(layout: u64, voices: bool, chain: Option<Box<Chain>>) -> TrackSound {
    let profile = if voices {
        note_audio_render::instruments().unwrap().bus_profiles()[Instrument::Glass.code() as usize]
    } else {
        note_audio_render::input_profile()
    };
    TrackSound {
        profile,
        voices,
        wake_on_voice: false,
        layout,
        chain,
    }
}
fn set_sound(port: &mut Port, track: usize, sound: TrackSound) {
    port.commands.set_track_sound(track, sound).unwrap();
}
fn set_environment(port: &mut Port, layout: u64, chain: Option<Box<Chain>>) {
    port.commands.set_environment(layout, chain).unwrap();
}
/// A renderer with track 0 an audio track.
fn audio_rig() -> (Renderer, Port) {
    let (renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    port.commands
        .mixer(MixerControl::Input { track: 0 })
        .unwrap();
    (renderer, port)
}
/// Render `blocks` blocks of the music tap (left), with `input` on track
/// 0's audio input and `at(block, port)` run before each block.
fn render(
    renderer: &mut Renderer,
    port: &mut Port,
    blocks: usize,
    input: impl Fn(usize) -> f32,
    mut at: impl FnMut(usize, &mut Port),
) -> Vec<f32> {
    let mut out = Vec::with_capacity(blocks * BLOCK);
    let mut device = [0.0f32; BLOCK * 2];
    let mut bus = [[0.0f32; 2]; BLOCK];
    for block in 0..blocks {
        at(block, port);
        for (i, x) in bus.iter_mut().enumerate() {
            let v = input(block * BLOCK + i);
            *x = [v, v];
        }
        let mut inputs = InputBuses::default();
        inputs.tracks[0] = &bus;
        renderer.output_to_bus(&mut device, 2, inputs);
        while let Ok(pcm) = port.capture.pop() {
            out.extend_from_slice(&pcm.left[..pcm.len]);
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            if let Ack::Mixer {
                status: Applied::Rejected,
                control,
                ..
            } = ack
            {
                panic!("rejected {control:?}");
            }
        }
        port.collect_retired_plans();
        assert_eq!(
            port.shared.fault.load(Ordering::Acquire),
            0,
            "fault at block {block}"
        );
    }
    out
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}
fn db(a: f32, b: f32) -> f32 {
    20.0 * (a.max(1e-12) / b.max(1e-12)).log10()
}
/// The worst per-window level difference (dB) of `swapped` against `base`
/// from `from` to `to` (frames), over windows where the base is audible.
fn worst(base: &[f32], swapped: &[f32], from: usize, to: usize) -> (f32, usize) {
    let mut worst = (0.0f32, from);
    for w in (from..to).step_by(WINDOW) {
        let (a, b) = (rms(&base[w..w + WINDOW]), rms(&swapped[w..w + WINDOW]));
        if a < 1e-4 {
            continue;
        }
        let d = db(b, a).abs();
        if d > worst.0 {
            worst = (d, w);
        }
    }
    worst
}
fn tone(i: usize) -> f32 {
    0.3 * (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin()
}
const SWAP: usize = 94; // about 0.5 s
/// A change made just before block `SWAP`.
type Swap = Box<dyn Fn(&mut Port)>;

#[test]
fn a_sustained_tone_keeps_its_level_through_an_attitude_swap() {
    let blocks = 190;
    let run = |swap: Option<Swap>| {
        let (mut renderer, mut port) = audio_rig();
        set_sound(&mut port, 0, slot(1, false, Some(attitude(0.0))));
        render(&mut renderer, &mut port, blocks, tone, |block, port| {
            if block == SWAP {
                if let Some(swap) = &swap {
                    swap(port);
                }
            }
        })
    };
    let base = run(None);
    // The same attitude republished (a reopened song, an instrument change).
    let same = run(Some(Box::new(|port: &mut Port| {
        set_sound(port, 0, slot(2, false, Some(attitude(0.0))))
    })));
    // Another attitude, half a decibel down.
    let other = run(Some(Box::new(|port: &mut Port| {
        set_sound(
            port,
            0,
            slot(
                2,
                false,
                Some(prepared(vec![
                    BlockSpec::new(Kind::Gain, Field::Attitude)
                        .with("gain_db", None, -0.5)
                        .unwrap(),
                    BlockSpec::new(Kind::Width, Field::Attitude)
                        .with("width", None, 1.3)
                        .unwrap(),
                ])),
            ),
        )
    })));
    let from = SWAP * BLOCK - 4 * WINDOW;
    let to = blocks * BLOCK - WINDOW;
    let (a, at_a) = worst(&base, &same, from, to);
    let (b, at_b) = worst(&base, &other, from, to);
    println!("republish: worst {a:.2} dB at {at_a}; another attitude: worst {b:.2} dB at {at_b}");
    assert!(
        a < 1.0,
        "republishing the attitude moved the level {a:.2} dB at {at_a}"
    );
    assert!(
        b < 1.0,
        "another attitude moved the level {b:.2} dB at {at_b}"
    );
    // No gap: no sample of the swapped render falls silent while the tone plays.
    let zeros = (from..to)
        .filter(|&i| same[i] == 0.0 && base[i].abs() > 1e-3)
        .count();
    assert_eq!(zeros, 0, "zeroed samples");
}

#[test]
fn a_reverb_tail_rings_through_a_republish_and_a_different_environment() {
    let blocks = 190;
    // The tone stops at 0.3 s; the slot changes at 0.5 s.
    let input = |i: usize| if i < 14400 { tone(i) } else { 0.0 };
    let run = |next: Option<fn() -> Option<Box<Chain>>>| {
        let (mut renderer, mut port) = audio_rig();
        set_sound(&mut port, 0, slot(1, false, Some(hall(4.0))));
        render(&mut renderer, &mut port, blocks, input, |block, port| {
            if block == SWAP {
                if let Some(next) = next {
                    set_sound(port, 0, slot(2, false, next()));
                }
            }
        })
    };
    let base = run(None);
    let republished = run(Some(|| Some(hall(4.0))));
    let other = run(Some(|| Some(booth())));
    let none = run(Some(|| None));
    let from = SWAP * BLOCK;
    let to = blocks * BLOCK - WINDOW;
    for (name, render) in [
        ("republished", &republished),
        ("a different environment", &other),
        ("no environment", &none),
    ] {
        let (d, at) = worst(&base, render, from, to);
        println!(
            "{name}: tail rms 0.50-0.55 s base {:.5} swapped {:.5}; worst {d:.2} dB at {at}",
            rms(&base[from..from + 2400]),
            rms(&render[from..from + 2400])
        );
        assert!(d < 1.0, "{name}: the tail moved {d:.2} dB at {at}");
    }
}

#[test]
fn a_song_environment_swap_keeps_the_old_tail() {
    let blocks = 190;
    let input = |i: usize| if i < 14400 { tone(i) } else { 0.0 };
    let run = |next: Option<fn() -> Option<Box<Chain>>>| {
        let (mut renderer, mut port) = audio_rig();
        set_environment(&mut port, 1, Some(hall(4.0)));
        render(&mut renderer, &mut port, blocks, input, |block, port| {
            if block == SWAP {
                if let Some(next) = next {
                    set_environment(port, 2, next());
                }
            }
        })
    };
    let base = run(None);
    let from = SWAP * BLOCK;
    let to = blocks * BLOCK - WINDOW;
    for (name, next) in [
        (
            "republished",
            (|| Some(hall(4.0))) as fn() -> Option<Box<Chain>>,
        ),
        ("a different environment", || Some(booth())),
        ("the room", || None),
    ] {
        let swapped = run(Some(next));
        let (d, at) = worst(&base, &swapped, from, to);
        println!(
            "song {name}: tail rms 0.50-0.55 s base {:.5} swapped {:.5}; worst {d:.2} dB at {at}",
            rms(&base[from..from + 2400]),
            rms(&swapped[from..from + 2400])
        );
        assert!(d < 1.0, "song {name}: the tail moved {d:.2} dB at {at}");
    }
}

#[test]
fn midi_voices_sounding_at_a_swap_glide_onto_the_slot_without_a_gap() {
    let blocks = 190;
    let note = |port: &mut Port, slot: u32, at: f64| {
        port.commands
            .push(Message {
                token: VoiceToken {
                    slot,
                    generation: 1,
                },
                control: Control::StartInstrument {
                    destination: 0,
                    instrument: Instrument::Glass,
                    params: VoiceParams {
                        start_time: at,
                        midi: 64.0,
                        ..VoiceParams::default()
                    },
                },
            })
            .unwrap();
    };
    let later = (SWAP + 30) * BLOCK;
    // A held note; the track takes a sound at `SWAP` (its voices through
    // the slot: the instrument's head and `attitude`); another note later.
    let run = |attitude: Option<f64>| {
        let (mut renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
        // The room off: only the voices themselves are measured.
        port.commands
            .mixer(MixerControl::Sound {
                volume: 0.5,
                reverb: 0.0,
            })
            .unwrap();
        render(
            &mut renderer,
            &mut port,
            blocks,
            |_| 0.0,
            |block, port| {
                if block == 4 {
                    note(port, 1, 4.0 * BLOCK as f64 / f64::from(RATE) + 0.002);
                }
                if block == SWAP {
                    if let Some(db) = attitude {
                        set_sound(port, 0, slot(1, true, Some(self::attitude(db))));
                    }
                }
                if block == SWAP + 29 {
                    note(port, 2, later as f64 / f64::from(RATE));
                }
            },
        )
    };
    let base = run(None);
    // A neutral attitude: the sounding note carries on at its level.
    let neutral = run(Some(0.0));
    let (d, at) = worst(
        &base,
        &neutral,
        SWAP * BLOCK - 4 * WINDOW,
        blocks * BLOCK - WINDOW,
    );
    println!("the sounding note under a neutral attitude: worst {d:.2} dB at {at}");
    assert!(d < 1.0, "the sounding note moved {d:.2} dB at {at}");
    let zeros = (SWAP * BLOCK..later)
        .filter(|&i| neutral[i] == 0.0 && base[i].abs() > 1e-3)
        .count();
    assert_eq!(zeros, 0, "zeroed samples");
    // A very quiet attitude: the held note takes it (it glides onto the
    // slot) and so does the next note.
    let quiet = run(Some(-40.0));
    let held = SWAP * BLOCK + 10 * WINDOW;
    let next = later + 4 * WINDOW;
    let (h, n) = (
        db(
            rms(&quiet[held..held + 4 * WINDOW]),
            rms(&base[held..held + 4 * WINDOW]),
        ),
        db(
            rms(&quiet[next..next + 20 * WINDOW]),
            rms(&base[next..next + 20 * WINDOW]),
        ),
    );
    println!("a -40 dB attitude: the held note {h:.1} dB, the next note {n:.1} dB");
    assert!(h < -10.0 && n < -10.0, "both notes play through the slot");
}

#[test]
fn a_stale_parameter_batch_is_acknowledged_stale_and_the_renderer_plays_on() {
    let (mut renderer, mut port) = audio_rig();
    // Layout 1 runs: one gain block (three parameters).
    set_sound(&mut port, 0, slot(1, false, Some(attitude(0.0))));
    // Layout 2 is refused by the renderer (prepared at another rate), so
    // layout 1 keeps running.
    let wrong = Box::new(
        Chain::prepare(
            &ChainSpec {
                blocks: vec![
                    BlockSpec::new(Kind::Gain, Field::Attitude),
                    BlockSpec::new(Kind::Width, Field::Attitude),
                ],
                seed: 1,
            },
            44100.0,
        )
        .unwrap(),
    );
    port.commands
        .set_track_sound(0, slot(2, false, Some(wrong)))
        .unwrap();
    // The control side drives layout 2: parameter 4 is not in layout 1.
    let mut set = ParamSet::default();
    set.push(4, 0.5);
    port.commands
        .mixer(MixerControl::TrackParams {
            track: 0,
            layout: 2,
            set,
        })
        .unwrap();
    let mut device = [0.0f32; BLOCK * 2];
    let mut statuses = Vec::new();
    for _ in 0..4 {
        renderer.output(&mut device, 2, false);
        while let Ok(ack) = port.acknowledgments.pop() {
            if let Ack::Mixer {
                control, status, ..
            } = ack
            {
                statuses.push((format!("{control:?}"), status));
            }
        }
        port.collect_retired_plans();
        while port.capture.pop().is_ok() {}
    }
    println!("{statuses:?}");
    assert_eq!(
        port.shared.fault.load(Ordering::Acquire),
        0,
        "the renderer faulted"
    );
    assert!(statuses
        .iter()
        .any(|(c, s)| c.starts_with("TrackParams") && *s == Applied::Stale));
    // A batch for the running layout still applies.
    let mut set = ParamSet::default();
    set.push(0, -6.0);
    port.commands
        .mixer(MixerControl::TrackParams {
            track: 0,
            layout: 1,
            set,
        })
        .unwrap();
    renderer.output(&mut device, 2, false);
    assert!(matches!(
        port.acknowledgments.pop(),
        Ok(Ack::Mixer {
            control: MixerControl::TrackParams { .. },
            status: Applied::Ok,
            ..
        })
    ));
    let _ = RenderCommand::Disconnect;
}

#[test]
fn a_non_finite_audio_track_sample_plays_as_silence_and_the_renderer_plays_on() {
    let (mut renderer, mut port) = audio_rig();
    let bad = |i: usize| match i {
        300 => f32::NAN,
        301 => f32::INFINITY,
        302 => 1e30,
        _ => tone(i),
    };
    // `render` asserts no fault after every block.
    let out = render(&mut renderer, &mut port, 40, bad, |_, _| {});
    assert!(out.iter().all(|s| s.is_finite()));
    assert!(
        rms(&out[out.len() - 2 * WINDOW..]) > 0.05,
        "the track plays on"
    );
}
