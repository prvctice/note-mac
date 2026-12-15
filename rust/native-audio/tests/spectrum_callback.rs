//! The Mixer display's live spectrum (docs/ui-pass/DIRECTION.md, The Mixer's live levels) through the real renderer
//! and host: a strip asked for is analysed while metering and published with the meters; another strip, master, and
//! none follow; the callback never allocates or frees doing it; and the analyser is a tap: the sound is bit-identical
//! with and without it. No audio device is opened.
use note_native_audio::{
    control::Host,
    render::{Renderer, BLOCK, TRACKS},
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counter;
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

/// One block through the callback (watched), then the host's pump (not the callback: unwatched).
fn block(renderer: &mut Renderer, host: &mut Host, out: &mut [f32]) {
    WATCH.with(|w| w.set(true));
    renderer.output(out, 2, false);
    WATCH.with(|w| w.set(false));
    host.pump(host.now()).unwrap();
}

#[test]
fn the_asked_strip_is_analysed_while_metering_without_allocating() {
    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(3.0)).unwrap();
    let mut out = [0.0_f32; BLOCK * 2];
    for _ in 0..8 {
        block(&mut renderer, &mut host, &mut out);
    }
    host.player_on_normalized(45, 0.8).unwrap(); // A2, 110 Hz
    let spectrum = |host: &Host| host.snapshot().mixer_meters.and_then(|m| m.spectrum);
    // Metering without a strip asked for: no spectrum. A strip asked for without metering: none either.
    host.set_metering(true);
    for _ in 0..40 {
        block(&mut renderer, &mut host, &mut out);
    }
    assert!(spectrum(&host).is_none());
    host.set_metering(false);
    host.set_spectrum(Some(0));
    for _ in 0..40 {
        block(&mut renderer, &mut host, &mut out);
    }
    assert!(spectrum(&host).is_none());
    // Both: Track 1's bands, the note's fundamental and its harmonics in the low and middle bands.
    host.set_metering(true);
    let mut seen = None;
    for _ in 0..120 {
        block(&mut renderer, &mut host, &mut out);
        if let Some(s) = spectrum(&host) {
            seen = Some(s);
        }
    }
    let s = seen.expect("Track 1's spectrum while metering");
    assert_eq!(s.strip, 0);
    let loudest = (0..s.bands.len()).max_by(|&i, &j| s.bands[i].total_cmp(&s.bands[j])).unwrap();
    let centre = note_native_audio::render::SPECTRUM_CENTRES[loudest];
    assert!((80.0..=2000.0).contains(&centre), "A2's loudest band at {centre} Hz: {:?}", s.bands);
    assert!(s.bands[loudest] > -60.0, "{:?}", s.bands);
    // The master, then none.
    host.set_spectrum(Some(TRACKS as usize));
    for _ in 0..60 {
        block(&mut renderer, &mut host, &mut out);
    }
    assert_eq!(spectrum(&host).map(|s| s.strip), Some(TRACKS as u8));
    host.set_spectrum(None);
    for _ in 0..60 {
        block(&mut renderer, &mut host, &mut out);
    }
    assert!(spectrum(&host).is_none(), "none asked for: none published");
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0, "the callback allocated");
    assert_eq!(FREES.load(Ordering::SeqCst), 0, "the callback freed");
}

#[test]
fn the_analyser_is_a_tap_the_sound_is_bit_identical_with_it() {
    let render = |analyse: bool| {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, Some(3.0)).unwrap();
        let mut out = [0.0_f32; BLOCK * 2];
        let mut heard = Vec::new();
        host.set_metering(analyse);
        host.set_spectrum(analyse.then_some(0));
        for i in 0..400 {
            if i == 4 {
                host.player_on_normalized(52, 0.9).unwrap();
            }
            if i == 120 {
                host.player_on_normalized(64, 0.6).unwrap();
            }
            if i == 160 && analyse {
                host.set_spectrum(Some(TRACKS as usize));
            }
            renderer.output(&mut out, 2, true);
            heard.extend_from_slice(&out);
            host.pump(host.now()).unwrap();
        }
        heard
    };
    let plain = render(false);
    let tapped = render(true);
    assert!(plain.iter().any(|v| v.abs() > 1e-4), "the notes sound");
    assert!(plain.iter().zip(&tapped).all(|(a, b)| a.to_bits() == b.to_bits()), "the analyzer changed the sound");
}
