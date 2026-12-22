//! The resonator piano family on the audio thread: admission (striking the
//! slot's pool voice), rendering, the key up at its frame, a bend, a
//! steal's fade, a clean and a restrike in a reused slot never allocate or
//! free.
#[path = "golden/resonator_piano.rs"]
mod golden;
use golden::*;
use note_dsp::resonator_voice::ResonatorProfile;
use note_dsp::{Command, InstrumentEngine, RenderCommand, Route, VoiceId, VoiceParams};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counter;
thread_local! {
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}
fn watching() -> bool {
    WATCHING.try_with(|w| w.get()).unwrap_or(false)
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if watching() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if watching() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if watching() {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, l)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

fn profile(velocity: f64) -> ResonatorProfile {
    ResonatorProfile {
        attack: 0.002,
        level: 0.8,
        release: 20.0,
        velocity,
        balance_chords: true,
        damper_time: 1.0,
        damper: 0.2,
        lift: 0.0,
        hardness: 0.0,
        felt: 0.0,
        centre: 0.0,
        lowpass: Some((6000.0, 0.8)),
        shelf: Some((200.0, 0.707, 3.0)),
        sympathy: 0.0,
    }
}

#[test]
fn start_key_up_bend_steal_clean_and_restrike_never_allocate_or_free() {
    let tables = with_damper(&image_tables());
    let mut e = Box::new(InstrumentEngine::<16>::new(48000.0).unwrap());
    e.prepare_resonator_voices().unwrap();
    let mut next = 1u32;
    let mut live: Vec<u32> = Vec::with_capacity(64);
    let mut sum = 0.0f64;
    WATCHING.with(|w| w.set(true));
    for block in 0..400u32 {
        // The pedal goes down and up (every string free, then damped).
        e.set_sustain(block % 100 < 50);
        if block % 25 == 0 {
            for k in 0..4 {
                let id = next;
                next += 1;
                let midi = [28.0, 60.0, 96.0, 61.0][k];
                let start = e.current_time() + 0.001 * k as f64;
                let params = VoiceParams {
                    midi,
                    velocity: 0.5,
                    start_time: start,
                    ..Default::default()
                };
                if e.start_resonator(
                    VoiceId(id),
                    params,
                    // Every other strike through a felt strip with its low
                    // end centred.
                    ResonatorProfile {
                        felt: if block % 50 == 0 { 0.8 } else { 0.0 },
                        centre: if block % 50 == 0 { 150.0 } else { 0.0 },
                        // The open strings: tuned at the first
                        // strike, driven and radiated on every frame.
                        sympathy: 0.3,
                        damper_time: [0.55, 1.0, 1.5, 2.0][k],
                        ..profile([0.4, 0.95, 0.48, 0.45][k])
                    },
                    &tables,
                    Route::default(),
                )
                .is_ok()
                {
                    live.push(id);
                }
            }
        }
        let now = e.current_time();
        for (i, id) in live.iter().enumerate() {
            let id = VoiceId(*id);
            match (block % 25, i % 4) {
                // The key up, inside the next block.
                (5, 1) => {
                    let _ = e.render_command(
                        id,
                        RenderCommand::Envelope {
                            at: now + 0.0007,
                            held: 0.8,
                            duration: 20.0,
                        },
                    );
                }
                (8, 0) => {
                    let _ = e.command(Command::PitchBend { id, semitones: 1.5 });
                    let _ = e.render_command(
                        id,
                        RenderCommand::Detune {
                            mode: 0,
                            cents: -80.0,
                            requested_at: now,
                            tau: 0.02,
                        },
                    );
                }
                // A steal: the short fade, then the source's stop.
                (12, 2) => {
                    let _ = e.render_command(
                        id,
                        RenderCommand::Envelope {
                            at: now,
                            held: 0.8,
                            duration: 0.008,
                        },
                    );
                    let _ = e.render_command(
                        id,
                        RenderCommand::StopMode {
                            mode: 0,
                            at: now + 0.03,
                        },
                    );
                }
                _ => {}
            }
        }
        // The host cleans what has ended (as on a source-ended ack).
        live.retain(|id| match e.state(VoiceId(*id)) {
            Some(s) if s.source_ended || block % 25 == 24 => {
                let _ = e.render_command(VoiceId(*id), RenderCommand::CleanMode { mode: 0 });
                let _ = e.render_command(VoiceId(*id), RenderCommand::Disconnect);
                false
            }
            Some(s) => !s.ended,
            None => false,
        });
        for _ in 0..128 {
            e.render_routed(|_, _, s| sum += f64::from(s[0].abs() + s[1].abs()))
                .unwrap();
        }
    }
    WATCHING.with(|w| w.set(false));
    assert_eq!(ALLOCS.load(Ordering::Relaxed), 0, "allocations");
    assert_eq!(FREES.load(Ordering::Relaxed), 0, "frees");
    assert!(sum.is_finite() && sum > 1.0, "{sum}");
    assert!(next > 60);
}
