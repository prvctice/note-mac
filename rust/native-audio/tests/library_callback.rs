//! The native callback under library swaps: sampled library instruments
//! (file zones in the renderer's bank) installed, replaced (recordings kept
//! or loaded fresh), refused-and-restored and removed through the real
//! host while their notes sound on the player and on a looping track;
//! recordings retire and come back. Only the callback is watched, on its
//! own thread's counter: the host prepares and publishes everything on the
//! control side and drops what comes back. The callback neither allocates
//! nor frees.
use note_dsp::sample::Pcm;
use note_native_audio::control::{Choice, Host, LibraryOutcome};
use note_native_audio::library::{FileIdentity, Info, Prepared, PreparedZone};
use note_native_audio::render::{Renderer, BLOCK};
use serde_json::{json, Value};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Counts allocations and frees the callback's thread makes while it runs
/// the callback. Per thread: libtest's own threads allocate too (its
/// "running for over 60 seconds" notice), and must not count. Those are
/// tallied apart for the record.
struct Counter;
static ELSEWHERE: AtomicUsize = AtomicUsize::new(0);
static WINDOW: AtomicBool = AtomicBool::new(false);
static FIRST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
thread_local! {
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TRACING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn allocations() -> usize {
    COUNT.with(|c| c.get())
}
fn watch(on: bool) {
    WATCHING.with(|w| w.set(on));
    WINDOW.store(on, Ordering::SeqCst);
}
fn counted() {
    if TRACING.with(|t| t.get()) {
        return;
    }
    if !WATCHING.with(|w| w.get()) {
        if WINDOW.load(Ordering::Relaxed) {
            ELSEWHERE.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    let n = COUNT.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    if n == 1 {
        TRACING.with(|t| t.set(true));
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        *FIRST.lock().unwrap() = Some(format!("thread {thread}:\n{trace}"));
        TRACING.with(|t| t.set(false));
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

/// A decaying tone at the engine rate.
fn recording(hz: f64, seconds: f64, stereo: bool) -> Pcm {
    let frames = (seconds * f64::from(RATE)) as usize;
    let left: Vec<f32> = (0..frames)
        .map(|i| {
            let t = i as f64 / f64::from(RATE);
            (0.4 * (-t / 0.8).exp() * (std::f64::consts::TAU * hz * t).sin()) as f32
        })
        .collect();
    let right = stereo.then(|| {
        left.iter()
            .map(|v| v * 0.7)
            .collect::<Vec<_>>()
            .into_boxed_slice()
    });
    Pcm::new(f64::from(RATE), left.into_boxed_slice(), right).unwrap()
}
/// A library instrument of `zones` zones; `version` changes the definition
/// (and, when `fresh`, its recordings).
fn instrument(id: &str, zones: usize, version: usize, fresh: bool) -> Prepared {
    let mut doc: Value = serde_json::from_str(note_instrument::bundled("piano").unwrap()).unwrap();
    doc["id"] = id.into();
    doc["name"] = format!("{id} v{version}").into();
    doc["license"] = "generated".into();
    let span = 120 / zones;
    let mut list = Vec::new();
    let mut prepared = Vec::new();
    for z in 0..zones {
        let lo = z * span;
        let hi = if z + 1 == zones { 127 } else { lo + span - 1 };
        let root = (lo + span / 2) as u8;
        let file = format!("samples/z{z}.wav");
        list.push(
            json!({"file": file, "root_key": root, "keys": {"lowest": lo, "highest": hi},
            "gain_db": -((version % 4) as f64)}),
        );
        let take = if fresh { version } else { 0 };
        let hz = 440.0 * 2f64.powf((f64::from(root) - 69.0) / 12.0);
        prepared.push(PreparedZone {
            identity: FileIdentity {
                file,
                bytes: 1000 + z as u64,
                hash: (take * 977 + z) as u64,
            },
            pcm: recording(hz * (1.0 + take as f64 * 0.001), 0.6, z % 2 == 1),
        });
    }
    doc["voice"]["sources"] = json!([{"type": "samples", "zones": list}]);
    doc["voice"]["chain"] = json!([]);
    Prepared {
        id: id.into(),
        folder: std::path::PathBuf::from("/nonexistent/library").join(id),
        info: Info {
            id: id.into(),
            name: format!("{id} v{version}"),
            description: String::new(),
            words: Vec::new(),
            family: "sampled",
            controls: Vec::new(),
            origin: "import",
        },
        source: doc.to_string(),
        rate: RATE,
        zones: prepared,
        impulses: Default::default(),
        warnings: Vec::new(),
        load_seconds: 0.0,
        parked: false,
    }
}

#[test]
fn library_swaps_never_allocate_or_free_on_the_callback() {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    let ids = ["guitar", "harp", "kalimba"];
    let mut version = [0usize; 3];
    for (i, id) in ids.iter().enumerate() {
        host.put_library(instrument(id, 3 + i, 0, true)).unwrap();
    }
    let mut output = [0.0f32; BLOCK * 2];
    let mut blocks = 0u64;
    let mut render = |renderer: &mut Renderer, host: &mut Host, n: usize, heard: &mut usize| {
        for _ in 0..n {
            watch(true);
            renderer.output(&mut output, 2, false);
            watch(false);
            while let Ok(pcm) = host.port.capture.pop() {
                *heard += pcm.left[..pcm.len]
                    .iter()
                    .filter(|v| v.abs() > 1e-4)
                    .count();
            }
            let now = host.now();
            host.pump(now).unwrap();
        }
    };
    let mut heard = 0usize;
    let mut held: Vec<(u8, u64)> = Vec::new();
    let (mut puts, mut kept, mut removals, mut restorations) = (0, 0, 0, 0);
    // A looping track plays the second instrument while the player plays.
    let notes: Vec<Value> = (0..8)
        .map(|i| json!({"id": i + 1, "midi": 50 + i * 3, "velocity": 0.7, "beat": i as f64 * 0.5, "duration": 0.4}))
        .collect();
    let song = json!({"version": 2, "length": 4, "layers": [{"track": 1, "notes": notes}],
        "instruments": [null, "harp"]});
    let document: note_core::looper::Document =
        note_core::loop_format::sanitize(&song, 2).unwrap().into();
    host.loop_command(note_core::looper::Command::Load(document, String::new()))
        .unwrap();
    host.loop_command(note_core::looper::Command::SetLoop(true))
        .unwrap();
    host.loop_command(note_core::looper::Command::Play).unwrap();
    for round in 0..1600u64 {
        if round % 40 == 0 {
            let which = (round / 40) as usize % 3;
            let id = ids[which];
            version[which] += 1;
            let fresh = version[which] % 3 == 0;
            kept += usize::from(!fresh);
            if host.library_ids().iter().any(|i| i == id) || round % 400 != 200 {
                let mut prepared = instrument(id, 3 + which, version[which], fresh);
                if version[which] % 7 == 0 && host.library_playing(id) {
                    // A recording the renderer rejects (wrong rate): the
                    // version is refused and the previous one restored.
                    prepared.zones[0].pcm =
                        Pcm::new(44100.0, vec![0.1; 4410].into_boxed_slice(), None).unwrap();
                    prepared.zones[0].identity.hash ^= 0xffff;
                    restorations += 1;
                }
                if host.put_library(prepared).is_ok() {
                    puts += 1;
                }
            }
        }
        if round % 400 == 300 {
            let id = ids[(round / 400) as usize % 3];
            if host.remove_library(id).is_ok() {
                removals += 1;
            }
        }
        if round % 6 == 0 {
            let id = ids[(round / 6) as usize % 3];
            if host.library_playing(id) {
                host.select_instrument(Choice::Custom(id.into())).unwrap();
            }
            let midi = 40 + (round / 6 % 40) as u8;
            if !held.iter().any(|(m, _)| *m == midi) {
                host.player_on(midi, 0.8).unwrap();
                held.push((midi, round + 20));
            }
        }
        for (midi, until) in &held {
            if *until == round {
                host.player_off(*midi).unwrap();
            }
        }
        held.retain(|(_, until)| *until > round);
        render(&mut renderer, &mut host, 1, &mut heard);
        blocks += 1;
    }
    for (midi, _) in held {
        host.player_off(midi).unwrap();
    }
    render(&mut renderer, &mut host, 800, &mut heard);
    let refused = ids
        .iter()
        .filter(|id| matches!(host.library_outcome(id), LibraryOutcome::Refused { .. }))
        .count();
    let report = host.library_report();
    let starts = host
        .commands
        .iter()
        .filter(|row| row["intent"]["kind"] == "start-custom" && row["status"] == "Ok")
        .count();
    println!(
        "{blocks} blocks: {puts} puts ({kept} kept recordings), {removals} removals, \
         {restorations} refused-and-restored, {starts} custom notes, {heard} audible samples, \
         returned {}, live {}, {} allocations elsewhere",
        report["returned"],
        report["live"],
        ELSEWHERE.load(Ordering::SeqCst)
    );
    if allocations() != 0 {
        panic!(
            "the callback allocated or freed {} times; first:\n{}",
            allocations(),
            FIRST.lock().unwrap().clone().unwrap_or_default()
        );
    }
    assert_eq!(host.port.shared.fault.load(Ordering::Acquire), 0);
    assert!(
        puts >= 35 && removals >= 3 && restorations >= 2,
        "{puts} {removals} {restorations}"
    );
    assert!(starts > 200 && heard > 50_000, "{starts} {heard}");
    assert!(report["returned"].as_u64().unwrap() > 20, "{report}");
    let _ = refused;
}
