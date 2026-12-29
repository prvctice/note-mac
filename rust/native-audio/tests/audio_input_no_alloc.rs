//! The audio-callback halves of `audio_input` never allocate or free.
use note_native_audio::audio_input::{
    clip_channel, input_rings, MonitorResampler, PlayRequest, MAX_PULL, RECORD_BLOCKS, TRACKS,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counter;
// Watched on the test's own thread only (the test binary runs its tests in
// parallel: a process-wide flag counted other tests' allocations, and a
// real one on the audio path could hide behind "it only fails in company").
thread_local! {
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if WATCH.try_with(|w| w.get()).unwrap_or(false) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

#[test]
fn audio_input_callback_paths_never_allocate() {
    // Construction and warm-up may allocate.
    let (mut processor, _record, monitor, shared) = input_rings();
    processor.attach(44100, 2);
    let mut resampler = MonitorResampler::new(48000, monitor, shared.clone());
    let (mut control, mut player) = clip_channel(48000);
    let stereo = control.install(vec![0.25f32; 96000].into(), 2).unwrap();
    let mono = control.install(vec![0.5f32; 48000].into(), 1).unwrap();
    let f32_stereo: Vec<f32> = (0..512).map(|i| (i as f32 * 0.01).sin()).collect();
    let i16_mono: Vec<i16> = (0..300).map(|i| (i * 97) as i16).collect();
    let mut nasty = f32_stereo.clone();
    nasty[7] = f32::NAN;
    // Clipped runs (overs) on a 4-channel device whose pair changes live.
    let quad: Vec<f32> = (0..1024)
        .map(|i| if i % 37 < 3 { 1.0 } else { 0.1 })
        .collect();
    let mut monitor_out = vec![[0.0f32; 2]; 512];
    let mut tracks = Box::new([[[0.0f32; 2]; MAX_PULL]; TRACKS]);
    let mut used = [false; TRACKS];
    shared.takes_active.store(true, Ordering::Release);
    resampler.render(&mut monitor_out);
    player.render(0, 256, &mut tracks, &mut used);
    let _ = shared.take_peaks();

    WATCH.with(|w| w.set(true));
    let mut frame = 0u64;
    for round in 0..(RECORD_BLOCKS * 3) as u64 {
        // Input callback: f32 and i16, stereo and mono, malformed buffers,
        // and (after ~1000 rounds) a full record ring.
        let capture = round * 5_000_000;
        processor.process(&f32_stereo, 2, capture);
        processor.process(&i16_mono, 1, capture + 1);
        processor.process(&nasty, 2, capture + 2);
        processor.process(&f32_stereo[..511], 2, capture + 3);
        processor.process(&i16_mono, 0, capture + 4);
        shared.set_first_channel((round % 5) as u32);
        processor.process(&quad, 4, capture + 5);
        let _ = shared.pair();
        shared.note_xrun();
        let _ = shared.take_peaks();
        shared
            .monitoring
            .store(round % 300 < 250, Ordering::Release);
        if round == 1500 {
            processor.attach(48000, 2); // Stream switch: the monitor resets.
        }

        // Output callback: monitor plus clips, with commands applied inside render.
        resampler.render(&mut monitor_out[..(64 + round as usize % 449)]);
        match round % 97 {
            0 => control
                .play(PlayRequest {
                    key: round,
                    handle: if round % 2 == 0 || round > 2000 {
                        stereo
                    } else {
                        mono
                    },
                    track: (round % 2) as usize,
                    origin_frame: frame as i64 - 1000,
                    start_frame: frame,
                    end_frame: frame + 20_000,
                    fade_in: 0,
                    // A part with a volume and both fades.
                    shape: note_native_audio::audio_input::Shape {
                        gain: 0.5,
                        fade_in: [frame as i64, frame as i64 + 400],
                        fade_out: [frame as i64 + 10_000, frame as i64 + 20_000],
                    },
                })
                .unwrap(),
            40 => control.stop(round - 40, frame + 100).unwrap(),
            70 => control.stop_all(frame).unwrap(),
            _ => {}
        }
        if round == 2000 {
            control.unload(mono).unwrap();
        }
        let pull = 32 + (round as usize * 131) % (MAX_PULL - 32);
        player.render(frame, pull, &mut tracks, &mut used);
        frame += pull as u64;
        let _ = control.active_voices();
    }
    WATCH.with(|w| w.set(false));

    let allocations = ALLOCATIONS.load(Ordering::SeqCst);
    let frees = FREES.load(Ordering::SeqCst);
    assert_eq!(
        (allocations, frees),
        (0, 0),
        "allocations, frees on the callback paths"
    );
    assert!(
        shared.dropped_frames.load(Ordering::Relaxed) > 0,
        "record ring filled"
    );
    assert!(shared.malformed_buffers.load(Ordering::Relaxed) > 0);
    assert!(shared.overs.load(Ordering::Relaxed) > 0, "overs counted");
    assert!(resampler.stats().overruns + resampler.stats().underruns > 0);
    assert_eq!(control.collect(), 1, "unloaded buffer came back to control");
}
