//! The drum machine's kits in the shared renderer's callback: a stock kit's
//! plan is installed and dense hits start on the non-track destination
//! (the drums' path past the track strips), with the drum machine's
//! offsets to each pad (`PadAdjust`: tune, decay, level, pan, choke). Hats
//! choke each other, ratchets retrigger the same pad, hits are released at
//! once (one-shot) and cleaned when their source ends. The drums' strip
//! (the bus fader on the kit's bus, with its meter) moves while they play.
//! The callback neither allocates nor frees, nothing faults, and the hits
//! sound.
use note_audio_render::{
    Ack, Applied, Control, Message, MixerControl, PlanStatus, Renderer, BLOCK, TRACKS, VOICES,
};
use note_dsp::voice_control::{EndKind, Ending};
use note_dsp::{live_timing::VoiceToken, RenderCommand, VoiceParams};
use note_instrument::{InstrumentSet, PadAdjust};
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
fn drum_kit_hits_play_choke_and_end_in_the_callback_without_allocating() {
    #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
    for (id, _) in note_instrument::KITS {
        let serial = render_kit(id, false);
        let parallel = render_kit(id, true);
        assert!(!serial.is_empty());
        assert_eq!(serial.len(), parallel.len());
        assert_eq!(
            serial.iter().zip(parallel).position(|(a, b)| *a != b),
            None,
            "{id} parallel and serial first different stereo frame"
        );
    }
    #[cfg(not(all(feature = "native-headroom", not(target_arch = "wasm32"))))]
    assert!(!render_kit(note_instrument::DEFAULT_KIT, false).is_empty());
}

fn render_kit(id: &str, _parallel: bool) -> Vec<[u32; 2]> {
    let (mut renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
    if _parallel {
        renderer.enable_track_workers();
    }
    let mut samples = Vec::with_capacity(2400 * BLOCK);
    let mut set = InstrumentSet::new();
    set.put(id, note_instrument::kit(id).unwrap()).unwrap();
    let compiled = set.custom(id).unwrap().compiled().clone();
    assert_eq!(compiled.family(), note_instrument::Family::Percussion);
    port.commands
        .install_plan(set.plan(id, f64::from(RATE), &[]).unwrap())
        .unwrap();
    let controls = compiled.default_controls();
    // Hat ratchets followed by the full kit, including long cymbal tails.
    let pads = [
        36.0, 42.0, 38.0, 42.0, 46.0, 42.0, 42.0, 51.0, 49.0, 45.0, 41.0, 39.0, 75.0, 56.0, 37.0,
        51.0,
    ];
    let mut output = [0.0f32; BLOCK * 2];
    let mut generation = None;
    let mut cleaned: Vec<VoiceToken> = Vec::with_capacity(4096);
    let mut live: Vec<u32> = Vec::with_capacity(4096);
    let (mut next_slot, mut voice_generation) = (1u32, 1u32);
    let (mut started, mut ended, mut retired, mut loud, mut most) = (0, 0, 0, 0usize, 0usize);
    let mut peak = 0.0f32;
    port.shared.meters_requested.store(true, Ordering::Release);
    let mut faders = 0;
    for block in 0..2400u64 {
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / f64::from(RATE);
        if let Some(generation) = generation {
            // The drums' strip moves: down and left, then back toward unity.
            if block % 400 == 0 {
                let (gain, pan) = [(0.5, -0.3), (1.0, 0.0), (0.8, 0.6)][(block / 400 % 3) as usize];
                port.commands
                    .mixer(MixerControl::BusFader {
                        plan: Some((0, generation)),
                        gain,
                        pan,
                        cut: 0.0,
                    })
                    .unwrap();
                faders += 1;
            }
            // A hit every block (5.3 ms: a 32nd-note ratchet at 350 bpm).
            if block < 2000 {
                let token = VoiceToken {
                    slot: next_slot,
                    generation: voice_generation,
                };
                if !live.contains(&token.slot) {
                    live.push(token.slot);
                    let pad = pads[(block % pads.len() as u64) as usize];
                    port.commands
                        .push(Message {
                            token,
                            control: Control::StartCustom {
                                slot: 0,
                                generation,
                                params: VoiceParams {
                                    midi: pad,
                                    velocity: 0.4 + 0.5 * (block % 3) as f64 / 2.0,
                                    start_time: now + 0.01,
                                    ..VoiceParams::default()
                                },
                                controls,
                                adjust: PadAdjust {
                                    tune: (block % 5) as f64 - 2.0,
                                    decay: 0.1,
                                    level_db: -2.0,
                                    pan: 0.3,
                                    choke: Some(if pad == 42.0 || pad == 46.0 { 1 } else { 0 }),
                                    ..PadAdjust::NONE
                                },
                                pending: false,
                                // The drums' path: past the track strips.
                                destination: TRACKS as usize,
                            },
                        })
                        .unwrap();
                    // One-shot: the key is up at once.
                    port.commands
                        .push(Message {
                            token,
                            control: Control::Envelope(Ending {
                                kind: EndKind::Release,
                                requested_at: now,
                                at: now + 0.01,
                                held: 0.0,
                                duration: 15.0,
                            }),
                        })
                        .unwrap();
                }
                next_slot += 1;
                if next_slot > VOICES as u32 {
                    next_slot = 1;
                    voice_generation += 1;
                }
            }
        }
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
            samples.extend(
                pcm.left[..pcm.len]
                    .iter()
                    .zip(&pcm.right[..pcm.len])
                    .map(|(a, b)| [a.to_bits(), b.to_bits()]),
            );
            for v in &pcm.left[..pcm.len] {
                assert!(v.is_finite());
                peak = peak.max(v.abs());
                loud += usize::from(v.abs() > 1e-3);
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
                    cleaned.push(token);
                }
                Ack::Retired(token) => {
                    retired += 1;
                    live.retain(|s| *s != token.slot);
                }
                Ack::Mixer { status, .. } => assert_eq!(status, Applied::Ok, "the fader applies"),
                Ack::Command {
                    status, message, ..
                } => {
                    if matches!(message.control, Control::StartCustom { .. }) {
                        assert_eq!(status, Applied::Ok, "a hit was refused");
                        started += 1;
                    }
                }
                _ => {}
            }
        }
        most = most.max(live.len());
        port.collect_retired_plans();
    }
    assert_eq!(
        COUNT.with(|c| c.get()),
        0,
        "the callback allocated or freed"
    );
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    println!(
        "{started} hits, {ended} ended, {retired} retired, {loud} loud samples, peak {peak}, at most {most} voices"
    );
    assert!(started > 1500, "the hits started: {started}");
    assert!(
        ended > 1000 && retired > 1000,
        "and ended: {ended}, {retired}"
    );
    assert!(loud > 10_000, "they sound: {loud}");
    assert!(faders >= 5, "the strip moved: {faders}");
    assert!(peak < 4.0, "and stay in range: {peak}");
    // Monophony per pad and the hat choke keep the pool from filling: a
    // hit every 5 ms never holds every voice.
    assert!(most < VOICES, "the pool never fills: {most}");
    #[cfg(all(feature = "native-headroom", not(target_arch = "wasm32")))]
    if _parallel && std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
        assert!(
            port.shared.helper_track_jobs.load(Ordering::Relaxed) > 0,
            "the kit used a render helper"
        );
    }
    samples
}
