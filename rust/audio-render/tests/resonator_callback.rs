//! The stock Piano (the resonator piano) in the shared renderer's
//! callback: its plan is installed, custom notes start across the keyboard
//! (a chord stacking up to the voice limit), come up (the controller's
//! release envelope: the damper lands), report their source ended and are
//! cleaned, and are stolen with a stop fade. Every note has ended within
//! the logical release time after the last key up. The callback neither
//! allocates nor frees, nothing faults, and the notes sound.
#![cfg(feature = "bundled-piano")]
use note_audio_render::{Ack, Applied, Control, Message, PlanStatus, Renderer, BLOCK, VOICES};
use note_dsp::voice_control::{EndKind, Ending};
use note_dsp::{live_timing::VoiceToken, RenderCommand, VoiceParams};
use note_instrument::InstrumentSet;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::Ordering;

struct Counter;
thread_local! {
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn counted() {
    if WATCHING.try_with(|w| w.get()).unwrap_or(false) {
        COUNT.with(|c| c.set(c.get() + 1));
    }
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        counted();
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        counted();
        unsafe { System.realloc(p, layout, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        counted();
        unsafe { System.dealloc(p, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

const RATE: u32 = 48000;

#[test]
fn the_stock_piano_plays_comes_up_and_ends_in_the_callback_without_allocating() {
    let (mut renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    let mut set = InstrumentSet::new();
    set.put("note-piano", note_instrument::suite("note-piano").unwrap())
        .unwrap();
    let compiled = set.custom("note-piano").unwrap().compiled().clone();
    assert_eq!(compiled.family(), note_instrument::Family::Resonator);
    port.commands
        .install_plan(set.plan("note-piano", f64::from(RATE), &[]).unwrap())
        .unwrap();
    let controls = compiled.default_controls();
    let mut output = [0.0f32; BLOCK * 2];
    let mut generation = None;
    // (token, release block, released)
    let mut held: Vec<(VoiceToken, u64, bool)> = Vec::with_capacity(4096);
    let mut cleaned: Vec<VoiceToken> = Vec::with_capacity(4096);
    // Slots whose voice has not retired yet.
    let mut live: Vec<u32> = Vec::with_capacity(4096);
    let (mut next_slot, mut voice_generation) = (1u32, 1u32);
    let (mut started, mut ended, mut retired, mut stolen, mut loud) = (0, 0, 0, 0, 0usize);
    let mut peak = 0.0f32;
    // Notes are played and measured for the first `PLAYING` blocks. The
    // callback then runs on until every slot is back, for at most the logical
    // release: the last key comes up before block `LAST_UP`.
    const PLAYING: u64 = 3000;
    const LAST_UP: u64 = 2400 + 50 + 230;
    let tail = (note_instrument::compile::RESONATOR_TAIL_SECONDS * f64::from(RATE) / BLOCK as f64)
        .ceil() as u64;
    for block in 0..LAST_UP + tail + BLOCK as u64 {
        if block >= PLAYING && live.is_empty() {
            break;
        }
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / f64::from(RATE);
        if let Some(generation) = generation {
            // A note every other block (about 11 ms), across the keyboard.
            if block % 2 == 0 && block < 2400 {
                let token = VoiceToken {
                    slot: next_slot,
                    generation: voice_generation,
                };
                if !live.contains(&token.slot) {
                    live.push(token.slot);
                    let key = 21.0 + ((block / 2) * 7 % 88) as f64;
                    port.commands
                        .push(Message {
                            token,
                            control: Control::StartCustom {
                                slot: 0,
                                generation,
                                params: VoiceParams {
                                    midi: key,
                                    velocity: 0.3 + 0.6 * ((block / 2) % 5) as f64 / 4.0,
                                    start_time: now + 0.01,
                                    ..VoiceParams::default()
                                },
                                controls,
                                adjust: note_instrument::PadAdjust::NONE,
                                pending: false,
                                destination: 0,
                            },
                        })
                        .unwrap();
                    // Most come up after 0.3-1.5 s; every ninth is stolen.
                    held.push((token, block + 50 + (block * 13) % 230, false));
                }
                // The next note takes the next slot (a busy one is skipped).
                next_slot += 1;
                if next_slot > VOICES as u32 {
                    next_slot = 1;
                    voice_generation += 1;
                }
            }
            for (token, until, released) in held.iter_mut() {
                if block == *until && !*released {
                    *released = true;
                    let steal = token.slot % 9 == 0;
                    let ending = Ending {
                        kind: if steal {
                            EndKind::Stop
                        } else {
                            EndKind::Release
                        },
                        requested_at: now,
                        at: now,
                        held: 0.8,
                        duration: if steal {
                            0.008
                        } else {
                            note_instrument::compile::RESONATOR_TAIL_SECONDS
                        },
                    };
                    stolen += usize::from(steal);
                    port.commands
                        .push(Message {
                            token: *token,
                            control: Control::Envelope(ending),
                        })
                        .unwrap();
                }
            }
        }
        // The host cleans what reported its source ended.
        for token in cleaned.drain(..) {
            port.commands
                .push(Message {
                    token,
                    control: Control::Render(RenderCommand::Disconnect),
                })
                .unwrap();
        }
        WATCHING.with(|w| w.set(true));
        renderer.output(&mut output, 2, false);
        WATCHING.with(|w| w.set(false));
        while let Ok(pcm) = port.capture.pop() {
            for v in &pcm.left[..pcm.len] {
                assert!(v.is_finite());
                peak = peak.max(v.abs());
                loud += usize::from(block < PLAYING && v.abs() > 1e-3);
            }
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    generation: g,
                    status,
                    ..
                } => match status {
                    PlanStatus::Bound { .. } => generation = Some(g),
                    PlanStatus::Refused(error) => panic!("refused plan: {error}"),
                    _ => {}
                },
                Ack::SourceEnded { token, .. } => {
                    ended += 1;
                    if let Some(i) = held.iter().position(|(t, ..)| *t == token) {
                        held.swap_remove(i);
                        cleaned.push(token);
                    }
                }
                Ack::Retired(token) => {
                    retired += 1;
                    live.retain(|s| *s != token.slot);
                    held.retain(|(t, ..)| *t != token);
                }
                Ack::Command {
                    status, message, ..
                } => {
                    if matches!(message.control, Control::StartCustom { .. }) {
                        assert_eq!(status, Applied::Ok, "a start was refused");
                        started += 1;
                    }
                }
                _ => {}
            }
        }
        port.collect_retired_plans();
    }
    assert_eq!(
        COUNT.with(|c| c.get()),
        0,
        "the callback allocated or freed"
    );
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    println!(
        "{started} notes, {ended} ended, {retired} retired, {stolen} stolen, {loud} loud samples, peak {peak}"
    );
    // The voice limit (64 here) paces the notes: each holds its slot until it
    // retires, so how many start depends on how long the piano rings. All that
    // started have retired, and each one not stolen reported its source ended.
    assert!(started > 300 && stolen > 30);
    assert_eq!(retired, started, "a voice outlived the logical release");
    assert!(
        ended <= started && ended >= started - stolen,
        "{ended} of {started} ended, {stolen} stolen"
    );
    // The left channel sounds almost throughout (768,000 frames played).
    assert!(loud > 600_000 && peak < 1.0, "{loud} {peak}");
}
