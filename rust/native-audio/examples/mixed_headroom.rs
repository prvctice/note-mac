//! A musical companion to voice_capacity. From rust/native-audio run
//! cargo run --release --example mixed_headroom [-- --backing-only]
//!
//! Export both arrangements, with and without the player, to a new folder
//! cargo run --release --example mixed_headroom -- --midi ./scores
//!
//! For each pair the complete stereo PCM is compared bit-for-bit.
//! pcm_hash uses callback_cost's FNV-1a on little-endian f32 sample bits
//! for cross-build comparisons. It is computed outside the timed section.
//! Cargo examples may include web-suite's extra plan slots via dev
//! dependencies. Each row reports the actual bus and voice limits.
//! Eight JSON lines compare the same four bars at both buffer sizes, with
//! and without render helpers. The six-part mix adds strings and bells to
//! the four-part rhythm section. Live piano enters halfway through.
//! Only Renderer::output is timed. These unpaced offline callback costs
//! exclude the host pump, UI and device scheduling; an over-budget block
//! is a risk indicator, not a measured device dropout.

#[path = "mixed_headroom/midi.rs"]
mod midi;

use note_core::{
    config::TRACK_COUNT,
    drum_machine::DrumEdit,
    loop_format::{self, RackStrip},
    looper::Command,
    note_bus::Owner,
    rack::RackAction,
};
use note_native_audio::{
    control::{Choice, Host, VisualEventKind},
    note_instrument,
    render::{Renderer, SeededEntropy, DRAIN_SECONDS, VOICES},
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{atomic::Ordering, mpsc::sync_channel},
    time::Instant,
};

const RATE: u32 = 48_000;
const BPM: usize = 120;
const BEAT: usize = RATE as usize * 60 / BPM;
const BARS: usize = 4;
const PARTS: [&str; 6] = [
    "note-overtone",
    "note-pocket-bass",
    "note-reed-71",
    "note-parlor-poly",
    "note-strings",
    "note-bells",
];

#[derive(Serialize)]
struct Note {
    id: usize,
    midi: u8,
    velocity: f64,
    beat: f64,
    duration: f64,
}

fn frames(beats: f64) -> usize {
    (beats * BEAT as f64).round() as usize
}

// Am9, Fmaj9, Cmaj9, G13. The last row is the player, never a seventh track.
fn score(tracks: usize, live: bool) -> Vec<Vec<Note>> {
    let mut parts: Vec<Vec<Note>> = (0..=tracks).map(|_| Vec::new()).collect();
    let mut id = 0;
    let chords = [
        [48, 55, 59, 64],
        [48, 55, 57, 64],
        [47, 50, 55, 64],
        [47, 53, 57, 64],
    ];
    for (bar, chord) in chords.into_iter().enumerate() {
        let mut add = |part: usize, midi, velocity, beat: f64, duration| {
            id += 1;
            parts[part].push(Note {
                id,
                midi,
                velocity,
                beat: 4. * bar as f64 + beat,
                duration,
            });
        };
        for key in chord {
            add(0, key, 0.72, 0., 1.875);
            add(0, key, 0.54, 2.5, 1.125);
            add(2, key + 12, 0.47, 0.75, 0.375);
            add(2, key + 12, 0.56, 2., 0.625);
        }
        let root = [33, 29, 36, 31][bar];
        for (at, step, len) in [
            (0., 0, 0.875),
            (1.25, 7, 0.375),
            (1.75, 12, 0.625),
            (2.75, 0, 0.625),
            (3.5, 7, 0.375),
        ] {
            add(1, root + step, 0.78, at, len);
        }
        for i in 0..8 {
            add(
                3,
                chord[[0, 2, 1, 3][i % 4]] + 12,
                0.44,
                i as f64 * 0.5,
                if i == 7 { 0.375 } else { 0.625 },
            );
        }
        if tracks == 6 {
            // Overlap voicings across the barline without restriking a held key.
            for key in chord {
                add(
                    4,
                    key + 12 * (bar % 2) as u8,
                    0.48,
                    0.,
                    if bar + 1 == BARS { 3.75 } else { 4.25 },
                );
            }
            for (key, at) in [(2, 0.5), (3, 1.5), (1, 2.25), (2, 3.25)] {
                add(5, chord[key] + 24, 0.45, at, 0.375);
            }
        }
        if live && bar >= 2 {
            for key in [chord[1] + 24, chord[2] + 24, chord[3] + 24] {
                add(tracks, key, 0.72, 0., 1.75);
                add(tracks, key, 0.62, 2., 1.5);
            }
        }
    }
    for part in &mut parts {
        part.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    }
    parts
}

fn groove() -> [DrumEdit; 3] {
    [
        (0, vec![0, 6, 8]),
        (1, vec![4, 12]),
        (4, vec![0, 2, 4, 6, 8, 10, 12, 14]),
    ]
    .map(|(voice, steps)| DrumEdit::Paint {
        pattern: 0,
        voice,
        steps,
        on: true,
        velocity: None,
    })
}

fn prepare(host: &mut Host, parts: &[Vec<Note>]) {
    let tracks = parts.len() - 1;
    let layers: Vec<_> = parts[..tracks]
        .iter()
        .enumerate()
        .map(|(track, notes)| json!({"track":track,"notes":notes}))
        .collect();
    // Leave room beyond the last bar so the transport never queues a repeat.
    let song = json!({"version":6,"length":4*(BARS+1),"tracks":tracks,
        "instruments":&PARTS[..tracks],"layers":layers,"bpm":BPM});
    let doc = loop_format::sanitize_audio(&song, TRACK_COUNT).unwrap();
    host.select_instrument(Choice::Custom(PARTS[0].into()))
        .unwrap();
    host.loop_command(Command::Load(doc.into(), String::new()))
        .unwrap();
    host.set_loop_tempo(BPM as f64).unwrap();
    for edit in groove() {
        host.drum_edit(edit, None).unwrap();
    }
    // Same two factory chains as callback_cost's typical rack load.
    for (strip, chain) in [
        (RackStrip::Track(0), "phased-seventies"),
        (RackStrip::Master, "master-tape-glue"),
    ] {
        host.rack(
            RackAction::Load {
                strip,
                chain: chain.into(),
            },
            None,
        )
        .unwrap();
    }
}

#[derive(Serialize, Default)]
struct Counts {
    source: &'static str,
    requested: usize,
    started: usize,
    refused: usize,
    early: usize,
}

fn costs(slice: &[f64], budget: f64) -> Value {
    let mut t = slice.to_vec();
    t.sort_by(f64::total_cmp);
    let pct =
        |p: f64| (1000. * t[((t.len() - 1) as f64 * p).round() as usize] / budget).round() / 10.;
    json!({"callbacks": t.len(), "over_budget": t.iter().filter(|&&s| s>budget).count(),
        "median_pct": pct(0.5), "p99_pct": pct(0.99), "p999_pct": pct(0.999), "max_pct": pct(1.)})
}

fn measure(tracks: usize, block: usize, workers: bool, live: bool) -> (Value, Vec<u32>) {
    let _seed = SeededEntropy::enter(77);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    if workers {
        renderer.enable_track_workers();
    }
    let mut host = Host::interactive(port, RATE, None).unwrap();
    host.port
        .shared
        .callback_frames
        .store(block as u32, Ordering::Relaxed);
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.ready_drum_pads().unwrap();
    for id in &PARTS[..tracks] {
        host.put_instrument(id, note_instrument::suite(id).unwrap())
            .unwrap();
    }
    let mut pcm = vec![0f32; block * 2];
    let render = |host: &mut Host, renderer: &mut Renderer, pcm: &mut [f32]| {
        let begin = Instant::now();
        renderer.output(pcm, 2, true);
        let elapsed = begin.elapsed().as_secs_f64();
        assert!(host.port.shared.fault().is_none());
        host.pump(host.now()).unwrap();
        elapsed
    };
    let parts = score(tracks, live);
    while host.now() < 0.3 {
        render(&mut host, &mut renderer, &mut pcm);
    }
    prepare(&mut host, &parts);
    while host.now() < 0.6 {
        render(&mut host, &mut renderer, &mut pcm);
    }
    assert!(host.used_instruments_bound());
    let mut expected = BTreeMap::<(usize, u8), VecDeque<usize>>::new();
    let mut counts = Vec::new();
    for (i, notes) in parts.iter().enumerate() {
        counts.push(Counts {
            source: if i == tracks { "player" } else { PARTS[i] },
            requested: notes.len(),
            ..Counts::default()
        });
        for n in notes {
            expected
                .entry((i, n.midi))
                .or_default()
                .push_back(frames(n.duration));
        }
    }
    let mut keys = Vec::new();
    for n in &parts[tracks] {
        keys.push((frames(n.beat), n.midi, Some(n.velocity)));
        keys.push((frames(n.beat + n.duration), n.midi, None));
    }
    keys.sort_by_key(|e| e.0);
    let mut keys = keys.into_iter().peekable();
    let (tx, edges) = sync_channel(512);
    host.attach_visual_events(tx).unwrap();
    let mut held = BTreeMap::new();
    let (mut peak_held, mut peak_leases, mut hits, mut drum_refused) = (0, 0, 0, 0);
    let track0 = renderer.track_render_stats();
    let mix0 = renderer.mix_render_stats();
    host.events.clear();
    host.commands.clear();
    host.loop_command(Command::Play).unwrap();
    let total = BARS * 4 * BEAT;
    let mut times = Vec::with_capacity(total / block);
    let mut samples = Vec::with_capacity(total * 2);
    for frame in (0..total).step_by(block) {
        // Lift the piano pedal briefly before each chord change.
        host.set_sustain(frame % (4 * BEAT) < frames(3.75)).unwrap();
        while keys.peek().is_some_and(|k| k.0 <= frame) {
            let (_, midi, on) = keys.next().unwrap();
            match on {
                Some(v) => host.positioned_on(midi, v, None, None).unwrap(),
                None => host.player_off(midi).unwrap(),
            }
        }
        times.push(render(&mut host, &mut renderer, &mut pcm));
        for &v in &pcm {
            assert!(v.is_finite());
            samples.push(v.to_bits());
        }
        for e in edges.try_iter() {
            // Match each key in score order, consuming refusals as well
            // so a repeated pitch is never paired with the wrong gate.
            let mut attack = |owner, midi: f64| {
                let lane = match owner {
                    Owner::Loop(Some(t)) => t as usize,
                    Owner::Player => tracks,
                    _ => panic!("unexpected note owner {owner:?}"),
                };
                let duration = expected
                    .get_mut(&(lane, midi as u8))
                    .unwrap()
                    .pop_front()
                    .unwrap();
                (lane, duration as u64)
            };
            match e.kind {
                VisualEventKind::VoiceOn {
                    voice, midi, owner, ..
                } => {
                    let (i, duration) = attack(owner, midi);
                    counts[i].started += 1;
                    assert!(held.insert(voice, (i, e.audio_frame + duration)).is_none());
                    peak_held = peak_held.max(held.len());
                }
                VisualEventKind::VoiceRefused { midi, owner } => {
                    let (i, _) = attack(owner, midi);
                    counts[i].refused += 1;
                }
                VisualEventKind::VoiceOff { voice, .. } => {
                    let (i, end) = held.remove(&voice).unwrap();
                    // The visual edge clock rounds to the callback in which a key is seen.
                    counts[i].early += usize::from(e.audio_frame + (block as u64) < end);
                }
                VisualEventKind::Hit { .. } => hits += 1,
                VisualEventKind::Reset { .. } => panic!("lost voice observations"),
                _ => {}
            }
        }
        drum_refused += host
            .events
            .drain(..)
            .filter(|e| e["kind"] == "drum-refused")
            .count();
        host.commands.clear();
        peak_leases = peak_leases.max(host.cleanup()["leases"].as_u64().unwrap());
    }
    assert!(
        keys.next().is_none() && held.is_empty(),
        "unreleased keys {held:?}"
    );
    assert!(
        expected.values().all(VecDeque::is_empty),
        "score events missing"
    );
    let state = host.cleanup();
    let starts: usize = counts.iter().map(|c| c.started).sum();
    let refused: usize = counts.iter().map(|c| c.refused).sum();
    assert_eq!(state["refusedVoiceStarts"], refused);
    assert_eq!(hits, 13 * BARS, "incomplete drum pattern");
    // The scheduler may already have prebuilt a hit for the fifth bar.
    assert!(state["allocatedVoices"].as_u64().unwrap() as usize + drum_refused >= starts + hits);
    assert!(
        samples.iter().any(|&v| f32::from_bits(v).abs() > 1e-4),
        "silent mix"
    );
    let late = host.port.shared.late_starts.load(Ordering::Relaxed);
    let (tb, tj) = renderer.track_render_stats();
    let (mb, mj) = renderer.mix_render_stats();
    host.stop("mixed headroom").unwrap();
    for _ in 0..(DRAIN_SECONDS * f64::from(RATE) / block as f64).ceil() as usize {
        if host.drained_but_tails() {
            break;
        }
        render(&mut host, &mut renderer, &mut pcm);
    }
    assert!(host.drained_but_tails());
    let budget = block as f64 / f64::from(RATE);
    let intact =
        refused == 0 && drum_refused == 0 && late == 0 && counts.iter().all(|c| c.early == 0);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for sample in &samples {
        for byte in sample.to_le_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    let report = json!({
        "pcm_hash":format!("{hash:016x}"),
        "tracks":tracks, "frames":block, "rate":RATE, "workers":workers, "live":live,
        "custom_buses":note_instrument::live::CUSTOM_BUSES, "plan_slots":note_instrument::live::SLOTS, "voice_slots":VOICES, "intact":intact,
        "callback":costs(&times,budget), "second_half":costs(&times[times.len()/2..],budget),
        "peak_held":peak_held, "peak_leases":peak_leases, "late_starts":late,
        "stopped_release_tails":state["stoppedReleaseTails"], "parts":counts,
        "drum_hits":hits, "drum_refusals":drum_refused,
        "track_blocks":tb-track0.0, "track_jobs":tj-track0.1,
        "mix_blocks":mb-mix0.0, "mix_jobs":mj-mix0.1
    });
    (report, samples)
}

fn main() {
    let live = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => true,
        [arg] if arg == "--backing-only" => false,
        [arg, path] if arg == "--midi" => {
            return midi::export(std::path::Path::new(path))
                .expect("create a new MIDI score folder")
        }
        _ => panic!("usage: mixed_headroom [--backing-only | --midi NEW_FOLDER]"),
    };
    for block in [128, 256] {
        for tracks in [4, 6] {
            let (serial, reference) = measure(tracks, block, false, live);
            let (parallel, rendered) = measure(tracks, block, true, live);
            assert!(
                reference == rendered,
                "workers changed the {tracks}-track render at {block} frames"
            );
            println!("{serial}");
            println!("{parallel}");
        }
    }
}
