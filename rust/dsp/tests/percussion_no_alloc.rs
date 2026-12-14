//! Percussion on the audio thread: the voice's start, render, choke,
//! retrigger and stop, and the engine's admission (striking a pool voice
//! and choking earlier hits), rendering, key up, stop, clean and a restrike
//! in a reused slot never allocate or free.
use note_dsp::percussion::{
    Body, Click, Metal, Noise, PadParams, PercussionVoice, Variation, METAL_808,
};
use note_dsp::percussion_voice::PercussionProfile;
use note_dsp::{Command, InstrumentEngine, Route, VoiceId, VoiceParams};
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

/// Every layer on, with drive and a highpass: the heaviest pad.
fn everything() -> PadParams {
    PadParams {
        body: Body {
            level: 0.8,
            hz: 180.0,
            decay: 0.3,
            sweep: 7.0,
            sweep_time: 0.01,
            strike: 0.001,
            partials: [
                note_dsp::percussion::Partial {
                    ratio: 1.8,
                    level: 0.4,
                    decay: 0.2,
                },
                note_dsp::percussion::Partial {
                    ratio: 2.7,
                    level: 0.2,
                    decay: 0.1,
                },
            ],
        },
        noise: Noise {
            level: 0.6,
            decay: 0.3,
            highpass: 800.0,
            bandpass: 2500.0,
            lowpass: 11000.0,
            q: 1.2,
            bursts: 4,
            spacing: 0.01,
            burst_decay: 0.03,
            ..Noise::OFF
        },
        metal: Metal {
            level: 0.5,
            ratios: METAL_808,
            low_level: 0.3,
            ..Metal::OFF
        },
        click: Click {
            level: 0.3,
            ..Click::OFF
        },
        drive: 0.6,
        bias: 0.1,
        highpass: 60.0,
        wires: 0.8,
        variation: Variation::DEFAULT,
        ..PadParams::SILENT
    }
}

#[test]
fn the_voice_never_allocates_or_frees() {
    let mut v = PercussionVoice::new(48000.0).unwrap();
    let pad = everything();
    let mut sum = 0.0f32;
    WATCHING.with(|w| w.set(true));
    for hit in 0..50u32 {
        v.start(&pad, 0.3 + 0.014 * hit as f32, hit);
        for _ in 0..600 {
            sum += v.next_frame()[0];
        }
        if hit % 3 == 0 {
            v.choke();
        }
        if hit % 7 == 0 {
            v.stop();
        }
        for _ in 0..300 {
            sum += v.next_frame()[1];
        }
        let _ = v.is_active();
    }
    WATCHING.with(|w| w.set(false));
    assert!(sum.is_finite());
    assert_eq!(ALLOCS.load(Ordering::Relaxed), 0);
    assert_eq!(FREES.load(Ordering::Relaxed), 0);
}

#[test]
fn the_engine_family_never_allocates_or_frees() {
    let mut e = Box::new(InstrumentEngine::<16>::new(48000.0).unwrap());
    e.prepare_percussion_voices().unwrap();
    let pad = everything();
    let mut next = 1u32;
    let mut live: Vec<u32> = Vec::with_capacity(256);
    let mut sum = 0.0f32;
    // Before watching: the counters are process-wide only while watching.
    ALLOCS.store(0, Ordering::Relaxed);
    FREES.store(0, Ordering::Relaxed);
    WATCHING.with(|w| w.set(true));
    for block in 0..600u32 {
        if block % 5 == 0 {
            // A ratchet on one pad and its choke-group partner, and a hit
            // built well ahead (withdrawn below, before its onset).
            for k in 0..3u8 {
                let id = next;
                next += 1;
                let start = e.current_time() + [0.0, 0.002, 0.05][k as usize];
                let profile = PercussionProfile {
                    attack: 1e-6,
                    level: 1.0,
                    release: 12.0,
                    velocity: 0.7,
                    pad: [42, 46, 42][k as usize],
                    choke: 1,
                    sound: Some(pad),
                    sample: None,
                };
                let params = VoiceParams {
                    midi: f64::from(profile.pad),
                    velocity: 0.7,
                    start_time: start,
                    ..Default::default()
                };
                if e.start_percussion(VoiceId(id), params, profile, Route::default())
                    .is_ok()
                {
                    live.push(id);
                }
            }
        }
        for _ in 0..128 {
            e.render_routed(|_, _, s| sum += s[0]).unwrap();
        }
        if block % 5 == 1 {
            // Withdraw the hit built ahead: it is never struck.
            if let Some(id) = live.last().copied() {
                let _ = e.command(Command::Stop { id: VoiceId(id) });
            }
        }
        if block % 11 == 0 {
            if let Some(id) = live.first().copied() {
                let _ = e.command(Command::Release {
                    id: VoiceId(id),
                    at: None,
                });
                let _ = e.command(Command::Stop { id: VoiceId(id) });
            }
        }
        // Clean ended voices, as the host does.
        live.retain(|id| {
            let ended = e
                .state(VoiceId(*id))
                .is_some_and(|s| s.source_ended || s.ended);
            if ended {
                let _ = e.command(Command::Clean { id: VoiceId(*id) });
            }
            !ended
        });
    }
    WATCHING.with(|w| w.set(false));
    assert!(sum.is_finite());
    assert!(next > 200);
    assert_eq!(ALLOCS.load(Ordering::Relaxed), 0);
    assert_eq!(FREES.load(Ordering::Relaxed), 0);
}

/// A sampled pad (the drum machine's sampler) ratcheting while a new
/// recording is installed and the old one retired, all on the audio
/// thread: installation moves the prepared recording in, retirement only
/// marks it, and the hand-back moves it out (dropped here, unwatched).
#[test]
fn a_sampled_pad_playing_while_a_recording_is_installed_never_allocates() {
    use note_dsp::percussion::SampleParams;
    use note_dsp::piano::{Key, PreparedSample, SampleToken};
    use note_dsp::sample::Pcm;
    let recording = |slot: u16, hz: f32| {
        let left: Vec<f32> = (0..24000)
            .map(|i| (i as f32 * hz / 48000.0 * std::f32::consts::TAU).sin() * 0.5)
            .collect();
        let right = left.iter().map(|x| 0.5 * x).collect::<Vec<_>>();
        PreparedSample {
            token: SampleToken {
                slot,
                generation: 1,
            },
            key: Key::zone(255),
            pcm: Pcm::new(48000.0, left.into_boxed_slice(), Some(right.into_boxed_slice()))
                .unwrap(),
        }
    };
    let mut e = Box::new(InstrumentEngine::<16>::new(48000.0).unwrap());
    e.prepare_percussion_voices().unwrap();
    e.prepare_piano_resources().unwrap();
    let first = recording(1, 200.0);
    let token = first.token;
    e.install_piano_sample(first).unwrap();
    let mut second = Some(recording(2, 300.0));
    let mut tokens = [token, SampleToken { slot: 2, generation: 1 }];
    let mut returned = Vec::with_capacity(4);
    let pad = everything();
    let mut next = 1u32;
    let mut live: Vec<u32> = Vec::with_capacity(256);
    let mut sum = 0.0f32;
    ALLOCS.store(0, Ordering::Relaxed);
    FREES.store(0, Ordering::Relaxed);
    WATCHING.with(|w| w.set(true));
    for block in 0..400u32 {
        if block == 100 {
            // The new recording arrives and the old one retires while
            // hits still read it.
            e.install_piano_sample(second.take().unwrap()).unwrap();
            e.retire_piano_sample(tokens[0]).unwrap();
            tokens.swap(0, 1);
        }
        if block % 3 == 0 {
            for k in 0..2u8 {
                let id = next;
                next += 1;
                let profile = PercussionProfile {
                    attack: 1e-6,
                    level: 1.0,
                    release: 12.0,
                    velocity: 0.8,
                    pad: [46, 42][k as usize],
                    choke: 1,
                    // Driven (oversampled) and clean (output rate).
                    sound: Some(if k == 0 {
                        pad
                    } else {
                        PadParams { drive: 0.0, ..pad }
                    }),
                    sample: Some(SampleParams::from_controls(
                        tokens[0],
                        f32::from(k) * 3.0,
                        0.3,
                        0.2 + 0.6 * f32::from(k),
                        1.5,
                    )),
                };
                let params = VoiceParams {
                    midi: f64::from(profile.pad),
                    velocity: 0.8,
                    start_time: e.current_time() + 0.001 * f64::from(k),
                    ..Default::default()
                };
                if e.start_percussion(VoiceId(id), params, profile, Route::default())
                    .is_ok()
                {
                    live.push(id);
                }
            }
        }
        for _ in 0..128 {
            e.render_routed(|_, _, s| sum += s[0]).unwrap();
        }
        live.retain(|id| {
            let ended = e
                .state(VoiceId(*id))
                .is_some_and(|s| s.source_ended || s.ended);
            if ended {
                let _ = e.command(Command::Clean { id: VoiceId(*id) });
            }
            !ended
        });
        if let Some(back) = e.take_retired_piano_sample() {
            returned.push(back);
        }
    }
    WATCHING.with(|w| w.set(false));
    assert!(sum.is_finite() && sum.abs() > 0.0);
    assert_eq!(returned.len(), 1, "the old recording came back once unread");
    assert_eq!(ALLOCS.load(Ordering::Relaxed), 0);
    assert_eq!(FREES.load(Ordering::Relaxed), 0);
}
