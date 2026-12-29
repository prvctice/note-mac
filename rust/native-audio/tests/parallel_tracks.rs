//! Frame reference, local batches and worker batches play through the same host.
//! Count allocations on the callback's thread and its helpers only: the test
//! harness allocates on its own thread while a slow run renders.
use note_core::{
    drum_machine::DrumEdit, loop_format::RackStrip, looper::Command, rack::RackAction,
};
use note_native_audio::{
    control::Host,
    note_instrument,
    render::{PlanStatus, Renderer, SeededEntropy},
};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

struct CallbackAllocator;
static RENDERING: AtomicBool = AtomicBool::new(false);
static HEAP_OPERATIONS: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: CallbackAllocator = CallbackAllocator;
thread_local!(static CALLBACK: Cell<bool> = const { Cell::new(false) });
extern "C" {
    fn pthread_self() -> usize;
    fn pthread_getname_np(thread: usize, name: *mut u8, len: usize) -> i32;
}

/// This thread is the callback's, or one of its track helpers (by the name
/// the renderer gives them). Reading either allocates nothing.
fn renders() -> bool {
    if CALLBACK.get() {
        return true;
    }
    let mut name = [0u8; 64];
    let read = unsafe { pthread_getname_np(pthread_self(), name.as_mut_ptr(), name.len()) };
    read == 0 && name.starts_with(b"note-render-")
}

fn count() {
    if RENDERING.load(Ordering::Relaxed) && renders() {
        HEAP_OPERATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for CallbackAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[derive(Clone, Copy, Debug)]
enum Song<'a> {
    Tracks(&'a [&'a str], usize),
    EditedLibraryInstrument,
    Band,
    Drums,
}

const LIBRARY_ID: &str = "players-own-keys";
const KEYED_BELLS: &str = "my-ducking-bells";
const KEYED_PIANO: &str = "my-ducking-grand";

fn install_keyed_instrument(host: &mut Host, id: &str, source: &str) {
    let mut definition: serde_json::Value =
        serde_json::from_str(note_instrument::suite(source).unwrap()).unwrap();
    definition["id"] = json!(id);
    let compressor = definition["attitude"]["chain"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|unit| unit["type"] == "compressor")
        .unwrap();
    compressor["key"] = json!({"track": 2});
    compressor["threshold_db"] = json!(-40);
    compressor["ratio"] = json!(10);
    host.put_instrument(id, &definition.to_string()).unwrap();
}

fn install_edited_instrument(host: &mut Host, base: &str) {
    // The user keeps the same library id while replacing the voice graph.
    let mut definition: serde_json::Value =
        serde_json::from_str(note_instrument::suite(base).unwrap()).unwrap();
    definition["id"] = json!(LIBRARY_ID);
    definition["name"] = json!("My keys");
    definition["voice"]["velocity"]["min"] = json!(0.13);
    host.put_instrument(LIBRARY_ID, &definition.to_string())
        .unwrap();
}

#[derive(Clone, Copy)]
enum Mode {
    Reference,
    Local,
    Parallel,
}

fn session(mode: Mode, program: Song) -> (Vec<u32>, (u64, u64), (u64, u64)) {
    let (sounds, chord): (&[&str], usize) = match program {
        Song::Tracks(sounds, chord) => (sounds, chord),
        Song::EditedLibraryInstrument => (&[LIBRARY_ID, LIBRARY_ID], 12),
        Song::Band => (
            &[
                KEYED_BELLS,
                KEYED_PIANO,
                "note-electric-piano",
                "note-organ",
            ],
            8,
        ),
        Song::Drums => (&["note-piano"], 0),
    };
    let _noise = SeededEntropy::enter(77);
    let (mut renderer, port) = Renderer::new(48_000).unwrap();
    match mode {
        Mode::Reference => renderer.set_render_ahead(false),
        Mode::Local => {}
        Mode::Parallel => renderer.enable_track_workers(),
    }
    port.shared.monitor_enabled.store(true, Ordering::Release);
    let mut host = Host::interactive(port, 48_000, Some(4.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    let unique: std::collections::BTreeSet<_> = sounds.iter().copied().collect();
    for id in unique {
        if id == LIBRARY_ID {
            install_edited_instrument(&mut host, "note-bells");
        } else if id == KEYED_BELLS {
            install_keyed_instrument(&mut host, id, "note-bells");
        } else if id == KEYED_PIANO {
            install_keyed_instrument(&mut host, id, "note-piano");
        } else {
            host.put_instrument(id, note_instrument::suite(id).unwrap())
                .unwrap();
        }
    }
    let mut output = [0.0f32; 1024];
    let mut pump = |host: &mut Host, count: usize, pcm: &mut Vec<u32>| {
        let chunk = &mut output[..count * 2];
        CALLBACK.set(true);
        RENDERING.store(true, Ordering::SeqCst);
        renderer.output_to_device(chunk, 2);
        RENDERING.store(false, Ordering::SeqCst);
        CALLBACK.set(false);
        pcm.extend(chunk.iter().map(|s| s.to_bits()));
        host.pump(host.now()).unwrap();
    };

    let mut pcm = Vec::new();
    while host.now() < 0.3 {
        pump(&mut host, 256, &mut pcm);
    }
    let layers: Vec<_> = (0..sounds.len())
        .map(|track| {
            let mut notes: Vec<_> = (0..2 * chord)
                .map(|i| {
                    json!({
                        "id": 1 + 2 * chord * track + i, "midi": 37 + 5 * track + (i % chord),
                        "velocity": 0.65, "beat": (i / chord) as f64 * 0.5, "duration": 0.75
                    })
                })
                .collect();
            if matches!(program, Song::Drums) {
                // A saved song needs one note. This one falls after the transport stops.
                notes.push(
                    json!({"id": 1, "midi": 36, "beat": 3.75, "duration": 0.1, "velocity": 0.75}),
                );
            }
            json!({"track": track, "notes": notes})
        })
        .collect();
    let song = json!({"version": 6, "tracks": sounds.len(), "length": 4, "bpm": 120, "layers": layers,
        "instruments": sounds, "muted": vec![false; sounds.len()], "soloed": vec![false; sounds.len()],
        "quantize": vec![0; sounds.len()]});
    let doc = note_core::loop_format::sanitize_audio(&song, note_core::config::TRACK_COUNT)
        .unwrap()
        .into();
    host.loop_command(Command::Load(doc, String::new()))
        .unwrap();
    if matches!(program, Song::Band | Song::Drums) {
        for voice in 0..12 {
            let edit: DrumEdit = serde_json::from_value(json!({
                "kind": "paint", "pattern": 0, "voice": voice,
                "steps": [0, 1, 2, 3, 4, 5, 6, 7], "on": true
            }))
            .unwrap();
            host.drum_edit(edit, None).unwrap();
        }
    }
    if matches!(program, Song::Band) {
        host.rack(
            RackAction::Load {
                strip: RackStrip::Track(3),
                chain: "phased-seventies".into(),
            },
            None,
        )
        .unwrap();
        host.rack(
            RackAction::Load {
                strip: RackStrip::Master,
                chain: "master-tape-glue".into(),
            },
            None,
        )
        .unwrap();
    }
    while host.now() < 0.6 {
        pump(&mut host, 128, &mut pcm);
    }
    for (track, id) in sounds.iter().enumerate() {
        assert_eq!(host.track_instrument(track).unwrap().id(), *id);
        assert!(
            matches!(
                host.custom_status(id),
                Some((PlanStatus::Bound { .. }, true))
            ),
            "the compiled definition for {id} must be bound"
        );
    }
    host.loop_command(Command::Play).unwrap();
    for block in 0..240 {
        if block == 24 && matches!(program, Song::EditedLibraryInstrument) {
            // Still-held notes own their old bell motor; the next chord uses the tine graph.
            install_edited_instrument(&mut host, "note-electric-piano");
        }
        if block == 75 && matches!(program, Song::Band) {
            // The graph and its draining phaser change while notes are still held.
            host.rack(
                RackAction::Load {
                    strip: RackStrip::Track(3),
                    chain: "master-tape-glue".into(),
                },
                None,
            )
            .unwrap();
        }
        if block == 190 {
            host.loop_command(Command::Stop(String::new())).unwrap();
        }
        // Also split on uneven frame counts, both sides of the internal 256-frame chunk.
        pump(&mut host, [128, 256, 129, 37, 511][block % 5], &mut pcm);
    }
    if matches!(program, Song::EditedLibraryInstrument) {
        assert!(
            matches!(
                host.custom_status(LIBRARY_ID),
                Some((PlanStatus::Bound { .. }, true))
            ),
            "the replacement must have reached the device"
        );
    }
    assert!(host.port.shared.fault().is_none());
    (
        pcm,
        renderer.track_render_stats(),
        renderer.mix_render_stats(),
    )
}

#[test]
fn track_workers_preserve_live_device_samples_without_callback_heap_operations() {
    // The count is of the render threads' own work: a helper's allocation
    // while rendering counts, any other thread's does not.
    for (name, counted) in [("note-render-9", true), ("something-else", false)] {
        let before = HEAP_OPERATIONS.load(Ordering::Relaxed);
        let thread = std::thread::Builder::new().name(name.into());
        let thread = thread.spawn(|| {
            RENDERING.store(true, Ordering::SeqCst);
            drop(std::hint::black_box(Vec::<u8>::with_capacity(64)));
            RENDERING.store(false, Ordering::SeqCst);
        });
        thread.unwrap().join().unwrap();
        assert_eq!(HEAP_OPERATIONS.load(Ordering::Relaxed) > before, counted, "{name}");
    }
    HEAP_OPERATIONS.store(0, Ordering::Relaxed);
    let mixed = [
        "note-waves",
        "note-synth",
        "note-waves",
        "note-electric-piano",
    ];
    let multicore = std::thread::available_parallelism().is_ok_and(|n| n.get() > 1);
    let verify = |program: Song| {
        let (expected, _, _) = session(Mode::Reference, program);
        let (local, track_stats, mix_stats) = session(Mode::Local, program);
        assert_eq!(track_stats, (0, 0), "local work counted as parallel tracks");
        assert_eq!(mix_stats, (0, 0), "local work counted as parallel mixes");
        assert_eq!(local.len(), expected.len());
        assert_eq!(
            local.iter().zip(&expected).position(|(a, b)| a != b),
            None,
            "first differing single-threaded stereo sample for {program:?}"
        );
        let (pcm, (parallel_blocks, helper_jobs), (mix_blocks, mix_jobs)) =
            session(Mode::Parallel, program);
        assert!(
            expected
                .iter()
                .any(|&sample| f32::from_bits(sample).abs() > 0.001),
            "{program:?} must produce audible output"
        );
        assert_eq!(pcm.len(), expected.len());
        assert_eq!(
            pcm.iter().zip(expected).position(|(a, b)| *a != b),
            None,
            "first differing stereo sample for {program:?}"
        );
        if multicore {
            assert!(
                parallel_blocks > 0 && helper_jobs > 0,
                "no helper participated for {program:?}"
            );
            if matches!(program, Song::Band) {
                assert!(
                    mix_blocks > 0 && mix_jobs > 0,
                    "the separate mixer scheduling path must also run"
                );
            }
        }
        eprintln!("{program:?}: {parallel_blocks} parallel voice blocks, {helper_jobs} helper voice jobs, {mix_blocks} parallel mix blocks, {mix_jobs} helper mix jobs");
    };
    for (id, _) in note_instrument::SUITE {
        verify(Song::Tracks(&[id, id], 8));
        verify(Song::Tracks(&[id], 40));
    }
    verify(Song::Tracks(&mixed, 8));
    verify(Song::Tracks(
        &[
            "note-overtone",
            "note-pocket-bass",
            "note-reed-71",
            "note-parlor-poly",
            "note-strings",
            "note-bells",
        ],
        4,
    ));
    verify(Song::EditedLibraryInstrument);
    verify(Song::Band);
    verify(Song::Drums);
    assert_eq!(HEAP_OPERATIONS.load(Ordering::Relaxed), 0);
}
