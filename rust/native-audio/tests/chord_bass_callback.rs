//! Six tracks, the drums, the chord player and its bass in one callback: no
//! memory taken or given back while it renders, every note within the voices
//! there are, the player's chords the same with the bass on and off, and what
//! the bass adds to the callback's time (printed; `--nocapture`).
//! A single test: the count covers the callback and its helpers alone.
use note_core::{
    chords::{
        bass::{Mode, Sound},
        Performance, Rate, Settings,
    },
    drum_machine::DrumEdit,
    looper::Command,
    note_bus::Owner,
};
use note_native_audio::{
    control::{Choice, Host, VisualEventKind},
    note_instrument,
    render::{Renderer, SeededEntropy, VOICES},
};
use serde_json::json;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};

struct CallbackAllocator;
static RENDERING: AtomicBool = AtomicBool::new(false);
static HEAP_OPERATIONS: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: CallbackAllocator = CallbackAllocator;
unsafe impl GlobalAlloc for CallbackAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if RENDERING.load(Ordering::Relaxed) {
            HEAP_OPERATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if RENDERING.load(Ordering::Relaxed) {
            HEAP_OPERATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

const RATE: u32 = 48_000;
const BPM: f64 = 100.0;
const BEAT: f64 = 60.0 / BPM;
/// The six-part mix of `mixed_headroom`, a bass among its tracks: `line`.
fn parts(line: Sound) -> [&'static str; 6] {
    ["note-overtone", line.instrument(), "note-reed-71", "note-parlor-poly", "note-strings", "note-bells"]
}

struct Heard {
    /// The player's chord notes and the bass's, as they sounded.
    player: Vec<(u64, u32)>,
    bass: Vec<(u64, u32)>,
    /// The most voices sounding or ending at once.
    voices: u64,
    late: u64,
    /// Every callback's time while the song played, shortest first, in
    /// microseconds.
    times: Vec<f64>,
}

fn session(bass: Mode, sound: Sound, line: Sound, frames: usize) -> Heard {
    let parts = parts(line);
    let _noise = SeededEntropy::enter(77);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    renderer.enable_track_workers();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    let (sender, events) = std::sync::mpsc::sync_channel(100_000);
    host.attach_visual_events(sender).unwrap();
    host.set_library_characters(note_instrument::signature_characters()).unwrap();
    for id in parts {
        host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
    }
    let mut pcm = vec![0.0f32; frames * 2];
    let mut render = |host: &mut Host| {
        let began = Instant::now();
        RENDERING.store(true, Ordering::SeqCst);
        renderer.output(&mut pcm, 2, true);
        RENDERING.store(false, Ordering::SeqCst);
        let took = began.elapsed().as_secs_f64() * 1e6;
        host.pump(host.now()).unwrap();
        assert!(host.port.shared.fault().is_none());
        took
    };
    while host.now() < 0.3 {
        render(&mut host);
    }
    host.select_instrument(Choice::Custom(parts[0].into())).unwrap();
    // Four bars: a held chord on every track, the second a bass line.
    let mut id = 0;
    let layers: Vec<_> = (0..parts.len())
        .map(|track| {
            let mut notes = vec![];
            for bar in 0..4 {
                let root = [36, 33, 29, 31][bar];
                let mut add = |midi: i32, beat: f64, duration: f64| {
                    id += 1;
                    notes.push(json!({"id": id, "midi": midi, "velocity": 0.6, "beat": 4.0 * bar as f64 + beat, "duration": duration}));
                };
                if track == 1 {
                    (0..8).for_each(|i| add(root, f64::from(i) / 2.0, 0.45));
                } else {
                    for step in [12, 19, 28, 36] {
                        add(root + step, 0.0, 1.9);
                        add(root + step, 2.0, 1.9);
                    }
                }
            }
            json!({"track": track, "notes": notes})
        })
        .collect();
    let song = json!({"version": 6, "tracks": parts.len(), "length": 16, "bpm": BPM, "layers": layers, "instruments": parts,
        "muted": vec![false; 6], "soloed": vec![false; 6], "quantize": vec![0; 6]});
    let doc = note_core::loop_format::sanitize_audio(&song, note_core::config::TRACK_COUNT).unwrap();
    host.loop_command(Command::Load(doc.into(), String::new())).unwrap();
    host.set_loop_tempo(BPM).unwrap();
    for (voice, steps) in [(0, vec![0, 6, 8]), (1, vec![4, 12]), (2, (0..16).collect::<Vec<_>>())] {
        let edit: DrumEdit = serde_json::from_value(json!({"kind": "paint", "pattern": 0, "voice": voice, "steps": steps, "on": true})).unwrap();
        host.drum_edit(edit, None).unwrap();
    }
    host.ready_drum_pads().unwrap();
    host.configure_chords(Settings {
        shown: true,
        key_mode: true,
        performance: Performance::Arp,
        rate: Rate::Sixteenth,
        range: 2,
        bass,
        bass_sound: sound,
        ..Settings::default()
    })
    .unwrap();
    while host.now() < 1.2 {
        render(&mut host);
    }
    events.try_iter().for_each(drop);
    let late = host.port.shared.late_starts.load(Ordering::Relaxed);
    host.loop_command(Command::Play).unwrap();
    let start = host.now();
    let (mut times, mut voices, mut bar) = (vec![], 0, 0);
    let keys = [60, 69, 65, 67];
    while host.now() < start + 32.0 * BEAT {
        let now = ((host.now() - start) / (4.0 * BEAT)) as usize;
        if bar < now.min(7) + 1 {
            if bar > 0 {
                host.player_off(keys[(bar - 1) % 4]).unwrap();
            }
            host.player_on(keys[bar % 4], 0.8).unwrap();
            bar += 1;
        }
        times.push(render(&mut host));
        host.commands.clear();
        voices = voices.max(host.cleanup()["leases"].as_u64().unwrap());
    }
    let (mut player, mut under) = (vec![], vec![]);
    for e in events.try_iter() {
        if let VisualEventKind::VoiceOn { midi, owner, .. } = e.kind {
            match owner {
                Owner::Bass => under.push((e.audio_frame, midi as u32)),
                Owner::Loop(_) => {}
                _ => player.push((e.audio_frame, midi as u32)),
            }
        }
    }
    let late = host.port.shared.late_starts.load(Ordering::Relaxed) - late;
    host.stop("test-close").unwrap();
    times.sort_by(f64::total_cmp);
    Heard { player, bass: under, voices, late, times }
}

#[test]
fn six_tracks_drums_chords_and_the_bass_share_one_callback() {
    println!("callback  bass / the song's     voices  median us    p99 us    max us   (budget)  late starts");
    for frames in [128, 512] {
        let budget = frames as f64 / f64::from(RATE) * 1e6;
        let mut without: Option<Heard> = None;
        for (mode, sound, line) in [
            (Mode::Off, Sound::Bass, Sound::PocketBass),
            (Mode::Walking, Sound::Bass, Sound::PocketBass),
            (Mode::Walking, Sound::PocketBass, Sound::Bass),
            (Mode::Walking, Sound::Bass, Sound::Bass),
        ] {
            let heard = session(mode, sound, line, frames);
            let at = |q: f64| heard.times[((heard.times.len() - 1) as f64 * q) as usize];
            println!(
                "{frames:8}  {:23} {:4}  {:9.0} {:9.0} {:9.0}   ({budget:.0})  {}",
                format!("{mode:?} {sound:?}/{line:?}"),
                heard.voices,
                at(0.5),
                at(0.99),
                at(1.0),
                heard.late
            );
            assert!(heard.voices <= VOICES as u64, "{} voices", heard.voices);
            assert!(!heard.player.is_empty());
            match &without {
                None => {
                    assert_eq!(heard.bass, []);
                    without = Some(heard);
                }
                Some(off) => {
                    let notes: Vec<_> = heard.bass.iter().map(|n| n.1).collect();
                    if sound == line {
                        assert!(notes.is_empty(), "the song's own bass plays it");
                    } else {
                        let round = [36, 31, 33, 35, 33, 40, 36, 35, 29, 36, 33, 31, 31, 38, 35, 33];
                        assert_eq!(notes, [round, round].concat(), "every note of the bass sounded");
                    }
                    assert_eq!(heard.player, off.player, "the player's chords start as they did");
                    assert!(at(0.5) < budget, "half the callbacks took longer than they last");
                }
            }
        }
    }
    assert_eq!(HEAP_OPERATIONS.load(Ordering::Relaxed), 0, "memory taken or given back in the callback");
}
