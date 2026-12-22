//! One bar of callback_cost's repeated eighth-note chords with five and
//! six parts, followed by silence so no future chord is prebuilt at cutoff.
//! Render serially into memory. Print one JSON record per case. The
//! per-track arrays follow the song order, starting with track one.
//! From rust/native-audio run
//! cargo run --release --example voice_capacity [-- --strict]
//! Strict mode fails after reporting all cases if any score attacks were
//! refused, shifted or released early. Tail trimming is reported separately.
mod repeated;

use note_core::{config::TRACK_COUNT, loop_format, looper::Command, note_bus::Owner};
use note_native_audio::{
    control::{Choice, Host, VisualEventKind},
    note_instrument,
    render::{Renderer, SeededEntropy, DRAIN_SECONDS, VOICES},
};
use serde_json::json;
use std::{collections::BTreeMap, sync::mpsc::sync_channel};

const RATE: u32 = 48_000;

fn measure(id: &str, tracks: usize, frames: usize) -> bool {
    let _seed = SeededEntropy::enter(77);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    let (sender, edges) = sync_channel(512);
    host.attach_visual_events(sender).unwrap();
    host.put_instrument(id, note_instrument::suite(id).unwrap())
        .unwrap();
    let mut pcm = vec![0.0_f32; frames * 2];
    let mut render = |host: &mut Host| {
        let previous = host.now();
        renderer.output(&mut pcm, 2, true);
        assert!(pcm.iter().all(|v| v.is_finite()));
        assert!(host.now() > previous, "stalled audio clock");
        host.pump(host.now()).unwrap();
        assert!(host.port.shared.fault().is_none());
    };
    while host.now() < 0.3 {
        render(&mut host);
    }
    host.select_instrument(Choice::Custom(id.into())).unwrap();
    let layers = repeated::layers(tracks, 1);
    let expected: usize = layers
        .iter()
        .map(|l| l["notes"].as_array().unwrap().len())
        .sum();
    let song = json!({"version": 6, "length": 8, "tracks": tracks,
        "instruments": vec![id; tracks], "layers": layers});
    let doc = loop_format::sanitize_audio(&song, TRACK_COUNT).unwrap();
    host.loop_command(Command::Load(doc.into(), String::new()))
        .unwrap();
    host.set_loop_tempo(f64::from(repeated::BPM)).unwrap();
    while host.now() < 0.6 {
        render(&mut host);
    }

    let mut held = BTreeMap::new();
    let mut early = vec![0; tracks];
    let mut released_at_onset = 0;
    let mut refused = vec![0; tracks];
    let (mut max_held, mut max_leases, mut started) = (0, 0, 0);
    let (mut capacity, mut custom, mut shifted, mut max_shift) = (0, 0, 0, 0);
    let as_frame = |t: f64| (t * f64::from(RATE)).round() as u64;
    let duration = as_frame(repeated::HELD_BEATS * 60.0 / f64::from(repeated::BPM));
    // This bar repeats one chord, so all instances of a given track/key
    // share its eighth-note grid. Match each admitted start to the closest
    // outstanding score event, even if its predecessor was refused.
    let mut score = Vec::new();
    host.events.clear();
    host.commands.clear();
    host.loop_command(Command::Play).unwrap();
    let end = host.now() + 2.0;
    while host.now() < end {
        render(&mut host);
        for e in host.events.drain(..) {
            match e["kind"].as_str() {
                Some("loop-note-on") => score.push((
                    e["track"].as_u64().unwrap(),
                    e["midi"].as_f64().unwrap(),
                    as_frame(e["when"].as_f64().unwrap()),
                )),
                Some("voice-capacity") => capacity += 1,
                Some("custom-note-refused") => custom += 1,
                _ => {}
            }
        }
        for c in host.commands.drain(..) {
            let start = &c["intent"];
            if start["kind"] != "start-custom" {
                continue;
            }
            let track = start["destination"].as_u64().unwrap();
            let key = start["midi"].as_f64().unwrap();
            // An early command waits for its requested time. A late command
            // starts no sooner than the block in which the renderer saw it.
            let at = as_frame(start["requestedTime"].as_f64().unwrap())
                .max(c["appliedFrame"].as_u64().unwrap());
            let i = score
                .iter()
                .enumerate()
                .filter(|(_, &(t, k, _))| t == track && k == key)
                .min_by_key(|(_, &(_, _, when))| when.abs_diff(at))
                .expect("start missing from the score")
                .0;
            let delta = score.swap_remove(i).2.abs_diff(at);
            shifted += usize::from(delta != 0);
            max_shift = max_shift.max(delta);
        }
        for e in edges.try_iter() {
            match e.kind {
                VisualEventKind::VoiceOn { voice, .. } => {
                    assert!(held.insert(voice, e.audio_frame).is_none());
                    started += 1;
                }
                VisualEventKind::VoiceOff {
                    voice,
                    owner: Owner::Loop(Some(t)),
                    ..
                } => {
                    let held_frames = e.audio_frame - held.remove(&voice).unwrap();
                    // A held-key eviction can release an admitted voice in
                    // its very first frame. Allow one block of observation
                    // error when comparing a key-up with its written length.
                    released_at_onset += usize::from(held_frames == 0);
                    if held_frames + (frames as u64) < duration {
                        early[t as usize] += 1;
                    }
                }
                VisualEventKind::VoiceRefused {
                    owner: Owner::Loop(Some(t)),
                    ..
                } => {
                    refused[t as usize] += 1;
                }
                VisualEventKind::Reset { .. } => panic!("lost voice observations"),
                _ => {}
            }
        }
        let state = host.cleanup();
        max_held = max_held.max(state["heldVoices"].as_u64().unwrap());
        max_leases = max_leases.max(state["leases"].as_u64().unwrap());
    }
    let state = host.cleanup();
    assert!(held.is_empty());
    assert_eq!(state["refusedVoiceStarts"], capacity + custom);
    assert_eq!(refused.iter().sum::<usize>(), capacity + custom);
    assert_eq!(score.len(), capacity + custom);
    assert_eq!(started + capacity + custom, expected);
    assert_eq!(state["allocatedVoices"], started);
    host.stop("voice capacity").unwrap();
    for _ in 0..(DRAIN_SECONDS * f64::from(RATE) / frames as f64).ceil() as usize {
        if host.drained_but_tails() {
            break;
        }
        render(&mut host);
    }
    assert!(host.drained_but_tails(), "{}", host.cleanup());
    let intact = started == expected && shifted == 0 && early.iter().all(|&n| n == 0);
    println!(
        "{}",
        json!({
            "instrument": id, "tracks": tracks, "frames": frames, "intact": intact,
            "requested": expected, "started": started, "capacity_refusals": capacity,
            "instrument_refusals": custom, "refused_by_track": refused, "early_by_track": early,
            "released_at_onset": released_at_onset, "shifted_starts": shifted,
            "max_shift_frames": max_shift, "peak_held": max_held,
            "peak_leases": max_leases, "voice_slots": VOICES,
            "stopped_release_tails": state["stoppedReleaseTails"]
        })
    );
    intact
}

fn main() {
    let mut args = std::env::args().skip(1);
    let strict = match args.next().as_deref() {
        None => false,
        Some("--strict") if args.next().is_none() => true,
        _ => {
            eprintln!("usage: voice_capacity [--strict]");
            std::process::exit(2);
        }
    };
    let mut intact = true;
    for id in [
        "note-pocket-bass",
        "note-parlor-poly",
        "note-reed-71",
        "note-overtone",
    ] {
        for frames in [128, 256] {
            for tracks in [5, 6] {
                intact &= measure(id, tracks, frames);
            }
        }
    }
    if strict && !intact {
        std::process::exit(1);
    }
}
