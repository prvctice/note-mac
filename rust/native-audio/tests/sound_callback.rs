//! The native output callback while the sound fields change under sounding
//! notes: every attitude and environment chosen on both tracks (MIDI and
//! audio kinds), the song's environment replaced, axes dragged every block,
//! knobs set and reset, the beat grid following a running loop. The host
//! prepares and drops every chain on this thread between callbacks; only the
//! callback is watched, by a per-thread counter that counts only while this
//! thread runs it (the harness's own threads never count). It neither
//! allocates nor frees, nor faults, and the chains sound. Every swap is
//! live: the outgoing chains ring out in the mixer's drain slots inside the
//! watched callback, a burst of rapid choices fills them (the oldest fade
//! to make room), and the rung-out chains come back to this thread.
use note_core::loop_format::TrackKind;
use note_instrument::chain::Field;
use note_native_audio::control::sound::{SoundAction, SoundTarget};
use note_native_audio::control::{Host, Instrument};
use note_native_audio::render::{Renderer, BLOCK};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::Ordering;

struct Counter;
thread_local! {
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn counted() {
    // `try_with`: the allocator also runs while thread locals are torn down.
    let _ = WATCHING.try_with(|w| {
        if w.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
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

const ATTITUDES: [&str; 6] = [
    "worn-cassette",
    "dusty-vinyl",
    "warm-tube-studio",
    "lofi-sampler-pump",
    "clean-studio",
    "make-room-for-the-voice",
];
const ENVIRONMENTS: [&str; 5] = [
    "seventies-plate",
    "small-wood-room",
    "big-hall",
    "close-and-dry",
    "cathedral",
];

#[test]
fn the_callback_never_allocates_while_sound_fields_change() {
    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, None).unwrap();
    host.set_loop_tempo(110.0).unwrap();
    host.select_instrument(Instrument::Rhodes).unwrap();
    let mut output = [0.0f32; BLOCK * 2];
    let mut loud = 0usize;
    let mut callbacks = 0usize;
    let (mut most_draining, mut draining_blocks) = (0u32, 0usize);
    let sound = |host: &mut Host, action: SoundAction| {
        host.sound(action).unwrap();
    };
    for block in 0..2400usize {
        // The control side, unwatched: notes, choices, drags, knobs.
        let t = block % 400;
        if t == 0 {
            host.player_on(48 + (block / 400) as u8 * 3, 0.8).unwrap();
            host.player_on(55 + (block / 400) as u8 * 3, 0.7).unwrap();
        }
        if t == 300 {
            host.player_off(48 + (block / 400) as u8 * 3).unwrap();
            host.player_off(55 + (block / 400) as u8 * 3).unwrap();
        }
        // A burst of rapid choices (auditioning): every few blocks.
        let burst = (2000..2200).contains(&block) && block % 4 == 0;
        if block % 120 == 10 || burst {
            let k = if burst { block / 4 } else { block / 120 };
            // make-room listens to track 2, so only track 1 takes it.
            let attitude = ATTITUDES[k % ATTITUDES.len()];
            sound(
                &mut host,
                SoundAction::Choose {
                    target: SoundTarget::Track(0),
                    field: Field::Attitude,
                    character: Some(attitude.into()),
                },
            );
            sound(
                &mut host,
                SoundAction::Choose {
                    target: SoundTarget::Track(1),
                    field: Field::Attitude,
                    character: (k % 3 != 2).then(|| ATTITUDES[(k + 1) % 5].into()),
                },
            );
            sound(
                &mut host,
                SoundAction::Choose {
                    target: SoundTarget::Track(k % 2),
                    field: Field::Environment,
                    character: (k % 4 != 3).then(|| ENVIRONMENTS[k % 5].into()),
                },
            );
            sound(
                &mut host,
                SoundAction::Choose {
                    target: SoundTarget::Song,
                    field: Field::Environment,
                    character: (k % 5 != 4).then(|| ENVIRONMENTS[(k + 2) % 5].into()),
                },
            );
        }
        // Drag the attitude's dot every block, the song's every other.
        let phase = block as f64 / 97.0;
        let chosen = host.sound_snapshot().song.tracks[0].attitude.is_some();
        if chosen {
            sound(
                &mut host,
                SoundAction::Axes {
                    target: SoundTarget::Track(0),
                    field: Field::Attitude,
                    x: 0.5 + 0.5 * phase.sin(),
                    y: 0.5 + 0.5 * (phase * 1.3).cos(),
                },
            );
        }
        if block % 2 == 0 && host.sound_snapshot().song.environment.is_some() {
            sound(
                &mut host,
                SoundAction::Axes {
                    target: SoundTarget::Song,
                    field: Field::Environment,
                    x: 0.5 + 0.4 * (phase * 0.7).sin(),
                    y: 0.5 + 0.4 * (phase * 0.9).cos(),
                },
            );
        }
        // A knob turned and given back.
        if chosen && block % 30 == 15 {
            let view = host
                .sound(SoundAction::Describe {
                    target: SoundTarget::Track(0),
                })
                .unwrap();
            let p = &view.parameters[block % view.parameters.len()].state;
            let id = p.id.clone();
            let value = p.min + (p.max - p.min) * 0.7;
            sound(
                &mut host,
                SoundAction::Set {
                    target: SoundTarget::Track(0),
                    id: id.clone(),
                    value,
                },
            );
            if block % 60 == 45 {
                sound(
                    &mut host,
                    SoundAction::Reset {
                        target: SoundTarget::Track(0),
                        id: Some(id),
                        field: None,
                    },
                );
            }
        }
        // Track 2 becomes an audio track and back (its slot follows).
        if block == 900 {
            assert!(host.set_track_kind(1, TrackKind::Audio).unwrap());
        }
        if block == 1500 {
            assert!(host.set_track_kind(1, TrackKind::Midi).unwrap());
        }
        // The loop runs for a while: the beat grid follows it.
        if block == 600 {
            host.loop_command(note_core::looper::Command::Record)
                .unwrap();
        }
        if block == 1700 {
            host.loop_command(note_core::looper::Command::Stop(String::new()))
                .unwrap();
        }
        // The callback, watched.
        WATCHING.with(|w| w.set(true));
        renderer.output(&mut output, 2, false);
        WATCHING.with(|w| w.set(false));
        callbacks += 1;
        let draining = host.port.shared.sound_drains.load(Ordering::Relaxed);
        most_draining = most_draining.max(draining);
        draining_blocks += usize::from(draining > 0);
        host.pump(host.now()).unwrap();
        // The music tap (the device buffer stays silent: audible is off).
        loud += usize::from(host.capture.recent_peak() > 1e-3);
        assert_eq!(
            host.port.shared.fault.load(Ordering::Acquire),
            0,
            "block {block}"
        );
    }
    let counted = COUNT.with(|c| c.get());
    let published = host
        .commands
        .iter()
        .filter(|c| c["intent"]["operation"] == "input-chain")
        .count();
    let batches = host
        .commands
        .iter()
        .filter(|c| c["intent"]["operation"] == "track-params")
        .count();
    let beats = host
        .commands
        .iter()
        .filter(|c| c["intent"]["operation"] == "beat")
        .count();
    println!(
        "{callbacks} callbacks, {published} slot publications, {batches} parameter batches, \
         {beats} beat grids, {loud} sounding blocks, {counted} allocations; drain slots busy \
         in {draining_blocks} blocks, at most {most_draining} at once"
    );
    assert!(
        draining_blocks > 600 && most_draining >= 5,
        "the outgoing chains rang out in the callback"
    );
    assert!(
        published >= 40 && batches >= 2000 && beats >= 2,
        "the fields moved"
    );
    assert!(loud > 1500, "the chains sound");
    assert_eq!(counted, 0, "the callback allocated or freed");
    host.stop("test").unwrap();
}
