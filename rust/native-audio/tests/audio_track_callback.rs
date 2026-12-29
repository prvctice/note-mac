//! The composed native output callback with audio tracks (clip playback,
//! monitored live input through the resampler, both tracks' input buses
//! into the mixer) and the input callback never allocate or free.
//! In-memory buffers only; no device is opened.
use note_native_audio::render::{AudioRoute, MixerControl, Renderer, BLOCK};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Counter;
// Watched on the test's own thread only (the test binary runs its tests in
// parallel: a process-wide flag counted other tests' allocations, and a
// real one on the audio path could hide behind "it only fails in company").
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, layout, size)
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, layout)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

#[test]
fn audio_track_callbacks_never_allocate_or_free() {
    let (mut renderer, mut port) = Renderer::new(48000).unwrap();
    let mut tracks = renderer.take_tracks().unwrap();
    for track in 0..2 {
        port.commands.mixer(MixerControl::Input { track }).unwrap();
    }
    let stereo: Box<[f32]> = (0..96000)
        .map(|i| ((i % 97) as f32 / 97.0 - 0.5) * 0.4)
        .collect();
    let mono: Box<[f32]> = (0..24000)
        .map(|i| ((i % 53) as f32 / 53.0 - 0.5) * 0.4)
        .collect();
    let a = tracks.clips.install(stereo, 2).unwrap();
    let b = tracks.clips.install(mono, 1).unwrap();
    let mut processor = tracks.processor;
    processor.attach(44100, 1);
    tracks.input.monitoring.store(true, Ordering::Release);
    tracks.routes[1].store(AudioRoute::Mono1 as u8, Ordering::Release);
    let input: Vec<f32> = (0..235).map(|i| (i as f32 * 0.07).sin() * 0.3).collect();
    let mut output = [0.0f32; BLOCK * 2];
    let mut long = vec![0.0f32; 1024 * 2];
    let mut heard = false;
    let mut ns = 1_000_000_000u64;
    for block in 0..600u64 {
        let frame = block * BLOCK as u64;
        // Ordinary-thread control between callbacks.
        match block {
            2 => tracks
                .clips
                .play(note_native_audio::audio_input::PlayRequest {
                    key: 1,
                    handle: a,
                    track: 0,
                    origin_frame: 0,
                    start_frame: frame + 100,
                    end_frame: frame + 40000,
                    fade_in: 0,
                    shape: Default::default(),
                })
                .unwrap(),
            5 => tracks
                .clips
                .play(note_native_audio::audio_input::PlayRequest {
                    key: 2,
                    handle: b,
                    track: 1,
                    origin_frame: frame as i64 - 1000,
                    start_frame: frame,
                    end_frame: frame + 20000,
                    fade_in: 0,
                    shape: Default::default(),
                })
                .unwrap(),
            90 => tracks.clips.stop(1, frame + 10).unwrap(),
            200 => tracks.clips.unload(b).unwrap(),
            _ => {}
        }
        if block == 300 {
            tracks.input.monitoring.store(false, Ordering::Release);
        }
        if block == 320 {
            tracks.input.monitoring.store(true, Ordering::Release);
        }
        WATCH.with(|w| w.set(true));
        processor.process(&input, 1, ns);
        if block % 7 == 3 {
            renderer.output_to_device_at(&mut long, 2, Some((ns + 5_000_000, ns)));
        } else {
            renderer.output_to_device_at(&mut output, 2, Some((ns + 5_000_000, ns)));
        }
        WATCH.with(|w| w.set(false));
        ns += 5_333_333;
        while let Ok(pcm) = port.capture.pop() {
            heard |= pcm.left[..pcm.len].iter().any(|s| *s != 0.0);
        }
        while port.acknowledgments.pop().is_ok() {}
        tracks.clips.collect();
    }
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0, "callback allocations");
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "callback frees");
    assert!(heard, "audio tracks reach the mix");
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
}
