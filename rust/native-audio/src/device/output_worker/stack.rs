//! The output callback's stack budget. CoreAudio (through CPAL) runs the
//! output callback on its own IO thread, whose stack is far smaller than an
//! ordinary Rust thread's 2 MiB (512 KiB is common). The callback must stay
//! well inside it in debug and release builds alike.
//!
//! The heaviest realistic session runs here on a thread spawned with exactly
//! [`BUDGET`] of stack, through the real device callback
//! (`Callback::output`): it adopts the renderer lease, renders, mixes the
//! output test tone and finally drops the lease (some backends destroy the
//! callback on their delivery thread). Built-ins of every synthesized family
//! (modal, tine, strings, waves, tonewheel with its cabinets) play on every
//! track and the backing; custom plans on every custom bus carry
//! attitude chains (oversampled saturation and the rest) and environments
//! with algorithmic and impulse reverbs, one of them a file-zone sampled
//! instrument installed and replaced live the way the library host does it
//! (zones published by token ahead of each version, old recordings retired
//! once the new version binds); every track has a sound slot (attitude and
//! environment, the tracks' built-in voices playing through it); a song
//! environment is set; track, song and plan chain parameters and axes move
//! throughout; the beat grid runs; every track also plays clips and monitors
//! live input; meters are on. Overflowing the budget aborts the test binary
//! ("has overflowed its stack"). On macOS the thread's stack is also painted
//! and the high-water mark is reported and checked against the budget.
use super::*;
use crate::audio_input::PlayRequest;
use crate::render::{
    Ack, Applied, AudioRoute, Control, Message, MixerControl, OrganControl, PlanStatus,
};
use note_dsp::chain::ParamSet;
use note_dsp::mixer::BeatGrid;
use note_dsp::{
    instrument::Instrument,
    live_timing::VoiceToken,
    piano::{Bindings, Key, PreparedSample, SampleToken},
    sample::Pcm,
    RenderCommand, VoiceParams,
};
use note_instrument::chain::{
    character_section, compile_character, compile_track_sound, ChainControls, CompiledChain, Field,
    NoFiles,
};
use note_instrument::{apply_character, bundled, ApplyMode, InstrumentSet};
use std::sync::atomic::AtomicU64;

/// The output callback's whole stack, thread start included. macOS gives a
/// secondary thread 512 KiB by default and CoreAudio's IO thread is of that
/// order, part of it the host's own frames. Release (what ships) gets a
/// quarter of it, about three times the measured high-water mark (42 KiB).
/// Unoptimized builds keep every temporary in its own stack slot, so the
/// same code needs about three times as much (144 KiB measured); `cargo
/// tauri dev` still runs it on the real IO thread, so it gets half.
#[cfg(not(debug_assertions))]
const BUDGET: usize = 128 * 1024;
#[cfg(debug_assertions)]
const BUDGET: usize = 256 * 1024;
const RATE: u32 = 48000;
/// Every track has a sound slot, each its own instrument's bus head.
const SLOT_INSTRUMENTS: [Instrument; TRACKS] = {
    let all = [
        Instrument::Rhodes,
        Instrument::Glass,
        Instrument::Ice,
        Instrument::Waves,
    ];
    let mut out = [Instrument::Rhodes; TRACKS];
    let mut i = 0;
    while i < TRACKS {
        out[i] = all[i % all.len()];
        i += 1;
    }
    out
};
/// The engine's tracks: the heaviest session plays on every one.
const TRACKS: usize = note_audio_render::TRACKS as usize;
/// The plan slot of the library (file-zone) instrument.
const LIBRARY: usize = 6;
/// The plan slot of the drum kit whose pads play user samples.
const KIT: usize = 7;
const BLOCKS: u64 = 600;
#[cfg(target_os = "macos")]
use crate::stack_paint::{high_water, paint_below_caller};

fn tone(frames: usize, step: f32, scale: f32) -> Box<[f32]> {
    (0..frames)
        .map(|i| (i as f32 * step).sin() * scale)
        .collect()
}

/// The everything attitude (oversampled saturation among the rest), keyed by
/// `key`.
fn attitude(key: &str, oversampling: u32) -> String {
    format!(
        r#"{{"format": "note.character/1", "field": "attitude", "id": "everything", "name": "Everything",
        "description": "every attitude block", "words": ["test"],
        "chain": [
          {{"type": "eq", "bands": [{{"shape": "highpass", "slope": 24, "frequency": 40}}, {{"shape": "peak", "gain_db": "2 * x"}}]}},
          {{"type": "dynamic_eq", "key": {key}, "bands": [{{"shape": "peak", "frequency": 2500, "threshold_db": -40}}]}},
          {{"type": "compressor", "key": {key}, "threshold_db": "-20 - 10 * y", "ratio": 4}},
          {{"type": "saturation", "curve": "tube", "oversampling": {oversampling}, "mix": 0.8}},
          {{"type": "tape", "age": "0.5 * x", "hiss_db": -72}},
          {{"type": "noise_floor", "crackle": 10, "hum_db": -80, "hiss_db": -80}},
          {{"type": "ensemble", "mix": 0.3}},
          {{"type": "chorus", "mix": 0.2}},
          {{"type": "width", "bass_mono": 120}},
          {{"type": "gain", "gain_db": -1}}
        ]}}"#
    )
}

/// A room with an algorithmic reverb and, with `impulse`, an impulse one.
fn environment(impulse: bool) -> String {
    let ir: Vec<String> = (0..2400)
        .map(|i| {
            format!(
                "{:.5}",
                (i as f64 * 0.31).sin() * (-(i as f64) / 500.0).exp()
            )
        })
        .collect();
    let impulse = if impulse {
        format!(
            r#",{{"type": "reverb", "algorithm": "impulse", "impulse": {{"rate": 44100, "left": [{}]}}, "mix": 0.2}}"#,
            ir.join(",")
        )
    } else {
        String::new()
    };
    format!(
        r#"{{"format": "note.character/1", "field": "environment", "id": "space", "name": "Space",
        "description": "every environment block", "words": ["test"],
        "chain": [
          {{"type": "delay", "time": "0.1 + 0.2 * x", "feedback": 0.4, "mix": 0.2}},
          {{"type": "reverb", "decay": "lerp(0.8, 3, y)", "modulation": 0.5, "mix": 0.3}}{impulse},
          {{"type": "width", "width": 1.2}}
        ]}}"#
    )
}

/// A file-zone sampled instrument: three zones, each key in exactly one.
/// `version` retunes the middle zone (a library edit).
fn zoned(version: u32) -> String {
    let mut doc: serde_json::Value = serde_json::from_str(bundled("piano").unwrap()).unwrap();
    doc["id"] = "captured".into();
    doc["voice"]["sources"] = serde_json::json!([{
        "type": "samples",
        "crossfade": "none",
        "zones": [
            { "file": "samples/40.wav", "root_key": 40, "keys": { "lowest": 21, "highest": 52 } },
            { "file": "samples/60.wav", "root_key": 60, "cents": -8.0 + f64::from(version), "keys": { "lowest": 53, "highest": 72 } },
            { "file": "samples/84.wav", "root_key": 84, "keys": { "lowest": 73, "highest": 108 },
              "loop": { "start": 0.02, "end": 0.06, "crossfade": 0.005 } }
        ]
    }]);
    doc.to_string()
}

/// What the control side keeps for one custom plan slot.
struct Slot {
    generation: Option<u64>,
    controls: note_instrument::ControlValues,
    sampled: Option<note_instrument::CompiledInstrument>,
    /// A library instrument's versions: (plan generation, zone tokens).
    versions: Vec<(u64, Vec<SampleToken>)>,
    /// How many chain parameters the plan's bus chain has.
    params: usize,
}

/// Publish a library version's zone recordings, owned by fresh tokens and
/// queued ahead of its plan (as the library host does).
fn publish_zones(port: &mut crate::render::Port, version: u32) -> Vec<SampleToken> {
    (0..3u8)
        .map(|zone| {
            let token = port.commands.reserve_piano_sample().unwrap();
            let step = 0.05 + f32::from(zone) * 0.01 + version as f32 * 0.002;
            let pcm = Pcm::new(
                f64::from(RATE),
                tone(RATE as usize / 4, step, 0.2),
                Some(tone(RATE as usize / 4, 0.03, 0.1)),
            )
            .unwrap();
            port.commands
                .publish_piano_sample(PreparedSample {
                    token,
                    key: Key::zone(zone),
                    pcm,
                })
                .map_err(|_| "sample queue")
                .unwrap();
            token
        })
        .collect()
}

/// A track's sound: an attitude and an environment, as the sound page
/// composes them, with its live controls.
fn track_sound(oversampling: u32) -> (CompiledChain, ChainControls) {
    let section = |json: &str| character_section(&serde_json::from_str(json).unwrap()).unwrap();
    let chain = compile_track_sound(&serde_json::json!({
        "attitude": section(&attitude("\"notes\"", oversampling)),
        "environment": section(&environment(false)),
    }))
    .unwrap()
    .unwrap();
    let controls = ChainControls::new(&chain, f64::from(RATE));
    (chain, controls)
}

/// Voice tokens: a slot is reused only after the renderer retires it.
struct Voices {
    live: [bool; crate::render::VOICES],
    next: usize,
    generation: u32,
    /// (token, block to release at)
    held: Vec<(VoiceToken, u64)>,
}
impl Default for Voices {
    fn default() -> Self {
        Self {
            live: [false; crate::render::VOICES],
            next: 0,
            generation: 1,
            held: Vec::with_capacity(crate::render::VOICES),
        }
    }
}
impl Voices {
    fn start(&mut self, release_at: u64) -> Option<VoiceToken> {
        let free = (0..self.live.len())
            .map(|i| (self.next + i) % self.live.len())
            .find(|i| !self.live[*i])?;
        self.live[free] = true;
        self.next = free + 1;
        if self.next == self.live.len() {
            self.next = 0;
            self.generation += 1;
        }
        let token = VoiceToken {
            slot: free as u32 + 1,
            generation: self.generation,
        };
        self.held.push((token, release_at));
        Some(token)
    }
    fn releases(&mut self, block: u64) -> Vec<VoiceToken> {
        let due = self.held.iter().filter(|(_, at)| *at == block);
        let due: Vec<_> = due.map(|(token, _)| *token).collect();
        self.held.retain(|(_, at)| *at != block);
        due
    }
    fn retired(&mut self, token: VoiceToken) {
        self.live[token.slot as usize - 1] = false;
    }
}

#[test]
fn the_heaviest_output_callback_fits_its_stack_budget() {
    let (mut renderer, mut port) = Renderer::new(RATE).unwrap();
    renderer.enable_track_workers();
    let shared = port.shared.clone();
    shared.monitor_enabled.store(true, Ordering::Release);
    shared.meters_requested.store(true, Ordering::Release);
    let rate = f64::from(RATE);

    // Audio tracks: clips on both, live input monitored onto both.
    let mut tracks = renderer.take_tracks().unwrap();
    let stereo = tracks
        .clips
        .install(tone(RATE as usize * 8, 0.031, 0.3), 2)
        .unwrap();
    let mono = tracks
        .clips
        .install(tone(RATE as usize * 4, 0.017, 0.3), 1)
        .unwrap();
    let mut processor = tracks.processor;
    processor.attach(44100, 2);
    tracks.input.monitoring.store(true, Ordering::Release);
    for (track, slot) in tracks.routes.iter().enumerate() {
        let route = [AudioRoute::Stereo, AudioRoute::Mono2, AudioRoute::Mono1][track % 3];
        slot.store(route as u8, Ordering::Release);
    }
    let input: Vec<f32> = (0..470).map(|i| (i as f32 * 0.07).sin() * 0.3).collect();
    // Both tracks' sound slots: the track's instrument's bus head, its
    // built-in voices playing through an attitude and its own environment
    // (and the track's audio input entering the same slot).
    let heads = note_audio_render::instruments().unwrap().bus_profiles();
    let mut sounds = Vec::new();
    for (track, instrument) in SLOT_INSTRUMENTS.into_iter().enumerate()
    {
        port.commands.mixer(MixerControl::Input { track }).unwrap();
        let (chain, controls) = track_sound(2);
        let prepared = chain
            .prepare_values(rate, controls.values(), &NoFiles)
            .unwrap();
        port.commands
            .set_track_sound(
                track,
                crate::render::TrackSound {
                    profile: heads[instrument.code() as usize],
                    voices: true,
                    wake_on_voice: false,
                    layout: 1,
                    chain: Some(prepared),
                },
            )
            .map_err(|_| "track sound queue")
            .unwrap();
        sounds.push((chain, controls));
    }
    let song = compile_character(&environment(true)).unwrap();
    let mut song_controls = ChainControls::new(song.chain(), rate);
    port.commands
        .set_environment(
            1,
            Some(
                song.chain()
                    .prepare_values(rate, song_controls.values(), &NoFiles)
                    .unwrap(),
            ),
        )
        .map_err(|_| "environment queue")
        .unwrap();
    // Every strip's rack full (rack_host.rs): eight units on each track,
    // the drums' fader and the master.
    {
        use note_dsp::mixer::RackPlace;
        let kinds = ["phaser", "tape", "compressor", "plate", "chorus", "delay", "flanger", "spring"];
        let mut units: Vec<note_instrument::rack::Unit> = Vec::new();
        for kind in kinds {
            let unit = note_instrument::rack::new_unit(kind, units.iter().map(|u| u.id.as_str())).unwrap();
            units.push(unit);
        }
        let rack = note_instrument::rack::compile_rack(&units).unwrap();
        let places = (0..crate::render::TRACKS as usize)
            .map(RackPlace::Track)
            .chain([RackPlace::Fader, RackPlace::Master]);
        for place in places {
            let chain = rack
                .chain
                .as_ref()
                .unwrap()
                .prepare_values(rate, &rack.values(), &NoFiles)
                .unwrap();
            port.commands
                .set_rack(place, 1, Some(chain))
                .map_err(|_| "rack queue")
                .unwrap();
        }
    }

    // Seven custom plans, every one chained; the last plays file zones.
    // The library edit takes the eighth custom bus while the old version
    // rings out on its own.
    let mut set = InstrumentSet::new();
    let keys = ["\"self\"", "\"notes\"", "\"beat\"", "{\"track\": 1}"];
    let bases = [
        "glass",
        "rhodes",
        "ice",
        "wurlitzer",
        "vibraphone",
        "waves",
        "captured",
    ];
    let mut slots = Vec::new();
    for (k, base) in bases.iter().enumerate() {
        let id = format!("heavy-{k}");
        let source = if *base == "captured" {
            zoned(0)
        } else {
            bundled(base).unwrap().to_owned()
        };
        let definition = source.replacen(
            &format!("\"id\": \"{base}\""),
            &format!("\"id\": \"{id}\""),
            1,
        );
        let definition = definition.replacen("\"id\":\"captured\"", &format!("\"id\":\"{id}\""), 1);
        let worn =
            apply_character(&definition, &attitude(keys[k % 4], 2), ApplyMode::Replace).unwrap();
        let placed = apply_character(&worn, &environment(k % 2 == 0), ApplyMode::Replace).unwrap();
        set.put(&id, &placed).unwrap();
        let compiled = set.custom(&id).unwrap().compiled().clone();
        let noise: Vec<f64> = (0..compiled.noise_frames(rate))
            .map(|i| ((i * 7 + k) as f64 * 0.618_034).fract())
            .collect();
        let sampled = compiled.sample_zones().map(|_| compiled.clone());
        let versions = if sampled.is_some() {
            vec![(0, publish_zones(&mut port, 0))]
        } else {
            Vec::new()
        };
        let plan = set.plan(&id, rate, &noise).unwrap();
        let mut versions = versions;
        if let Some(version) = versions.first_mut() {
            version.0 = plan.generation();
        }
        port.commands
            .install_plan(plan)
            .map_err(|_| "plan queue")
            .unwrap();
        slots.push(Slot {
            generation: None,
            controls: compiled.default_controls(),
            sampled,
            versions,
            params: compiled.chain().map_or(0, |c| c.parameters().len()),
        });
    }
    assert!(slots[LIBRARY].sampled.is_some());
    // A drum kit whose hats and kick play user samples (the sampler): one
    // recording published now, a new one at the library edit while hits
    // still read the old, which then retires.
    let kit_id = note_instrument::DEFAULT_KIT;
    set.put(kit_id, note_instrument::kit(kit_id).unwrap()).unwrap();
    let kit = set.custom(kit_id).unwrap().compiled().clone();
    let noise: Vec<f64> = (0..kit.noise_frames(rate))
        .map(|i| (i as f64 * 0.302_775).fract())
        .collect();
    let plan = set.plan(kit_id, rate, &noise).unwrap();
    port.commands
        .install_plan(plan)
        .map_err(|_| "plan queue")
        .unwrap();
    assert_eq!(slots.len(), KIT);
    slots.push(Slot {
        generation: None,
        controls: kit.default_controls(),
        sampled: None,
        versions: Vec::new(),
        params: 0,
    });
    let drum_sample = |port: &mut crate::render::Port, step: f32| {
        let token = port.commands.reserve_piano_sample().unwrap();
        let pcm = Pcm::new(
            f64::from(RATE),
            tone(RATE as usize / 2, step, 0.4),
            Some(tone(RATE as usize / 2, step * 1.5, 0.3)),
        )
        .unwrap();
        port.commands
            .publish_piano_sample(PreparedSample {
                token,
                key: Key::zone(255),
                pcm,
            })
            .map_err(|_| "sample queue")
            .unwrap();
        token
    };
    let mut drum_token = drum_sample(&mut port, 0.02);
    let mut drum_hits = 0;
    let placed_library = |definition: String| {
        let worn =
            apply_character(&definition, &attitude("\"beat\"", 2), ApplyMode::Replace).unwrap();
        // The same chain as the first version (its parameter batches stay
        // valid across the edit): `keys[LIBRARY % 4]`, with the impulse.
        apply_character(&worn, &environment(true), ApplyMode::Replace).unwrap()
    };

    // The device side: the real callback, adopting the lease from its ring.
    let output_control = Lifecycle::default();
    let signal = Arc::new(super::super::test_sound::Signal::new(RATE, false));
    let (mut incoming, receiver) = RingBuffer::new(1);
    let callback = Callback {
        renderer: None,
        incoming: receiver,
        release: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        notices: Arc::new(super::super::StreamNotices::default()),
        rate: RATE,
        shared: shared.clone(),
        guard: crate::device::output_guard::OutputGuard::new(output_control.clone()),
        interactive: true,
        audible: true,
        diagnostic: Some(super::super::test_sound::Diagnostic::new(
            signal.clone(),
            shared.clone(),
            output_control.clone(),
        )),
    };
    let (lease, mut returned) = renderer_owner::lend(renderer);
    if incoming.push(lease).is_err() {
        panic!("lease ring");
    }
    // Lockstep: the control side finishes block `n`'s commands and sets
    // `go` to n + 1; the callback renders it and sets `done` to n + 1.
    let go = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicU64::new(0));
    let device = {
        let (go, done) = (go.clone(), done.clone());
        thread::Builder::new()
            .name("note-output-callback-budget".into())
            .stack_size(BUDGET)
            .spawn(move || {
                #[cfg(target_os = "macos")]
                let floor = paint_below_caller();
                let mut callback = callback;
                let mut short = [0.0f32; crate::render::BLOCK * 2];
                let mut long = [0.0f32; 1024 * 2];
                // The smallest Buffer step: half a render block.
                let mut tiny = [0.0f32; 128 * 2];
                let mut ns = 1_000_000_000u64;
                for block in 0..BLOCKS {
                    while go.load(Ordering::Acquire) <= block {
                        thread::yield_now();
                    }
                    let stamp = Some((ns + 5_000_000, ns));
                    if block % 5 == 2 {
                        callback.output(&mut long, 2, stamp);
                        ns += 21_333_333;
                    } else if block % 5 == 4 {
                        callback.output(&mut tiny, 2, stamp);
                        ns += 2_666_667;
                    } else {
                        callback.output(&mut short, 2, stamp);
                        ns += 5_333_333;
                    }
                    done.store(block + 1, Ordering::Release);
                }
                // Teardown on this thread returns the renderer.
                drop(callback);
                #[cfg(target_os = "macos")]
                return Some(high_water(floor));
                #[cfg(not(target_os = "macos"))]
                None::<usize>
            })
            .unwrap()
    };

    let mut voices = Voices::default();
    let (mut bound, mut started, mut sampled, mut attached, mut loud) = (0, 0, 0, 0, 0usize);
    let mut chains = 0;
    let mut drains = 0;
    let (mut swapped, mut retired_zones, mut returned_zones, mut moved) = (false, 0, 0, 0);
    for block in 0..BLOCKS {
        let frame = shared.frame.load(Ordering::Acquire);
        let now = frame as f64 / rate;
        let at = now + 0.03;
        match block {
            3 => {
                tracks
                    .clips
                    .play(PlayRequest {
                        key: 1,
                        handle: stereo,
                        track: 0,
                        origin_frame: 0,
                        start_frame: frame + 64,
                        end_frame: frame + u64::from(RATE) * 8,
                    })
                    .unwrap();
                tracks
                    .clips
                    .play(PlayRequest {
                        key: 2,
                        handle: mono,
                        track: 1,
                        origin_frame: frame as i64 - 100,
                        start_frame: frame,
                        end_frame: frame + u64::from(RATE) * 4,
                    })
                    .unwrap();
                // The later tracks play them too.
                for track in 2..TRACKS {
                    tracks
                        .clips
                        .play(PlayRequest {
                            key: 1 + track as u64,
                            handle: if track % 2 == 0 { stereo } else { mono },
                            track,
                            origin_frame: frame as i64 - 50 * track as i64,
                            start_frame: frame + 32 * track as u64,
                            end_frame: frame + u64::from(RATE) * 4,
                        })
                        .unwrap();
                }
            }
            50 | 400 => {
                // This stack stress test can miss a real-time deadline on
                // a busy builder. Verify that the safety mute refuses the
                // tone, then simulate explicitly enabling this in-memory
                // monitor again to exercise the full tone callback stack.
                if let Some(notice) = output_control.monitor_notice() {
                    assert_eq!(notice, "Sound muted after a long audio delay");
                    assert!(signal.request(&shared, &output_control).is_err());
                    assert!(!shared.monitor_enabled.load(Ordering::Acquire));
                    signal.cancel();
                    output_control.clear_monitor_trip();
                    shared.monitor_enabled.store(true, Ordering::Release);
                }
                signal.request(&shared, &output_control).unwrap();
            }
            _ => {}
        }
        // Both sound slots and the song environment republished under the
        // notes: the outgoing chains ring out in the mixer's drain slots
        // for the rest of the run.
        if block == 200 {
            for (track, instrument) in SLOT_INSTRUMENTS.into_iter().enumerate()
            {
                let (chain, controls) = &sounds[track];
                port.commands
                    .set_track_sound(
                        track,
                        crate::render::TrackSound {
                            profile: heads[instrument.code() as usize],
                            voices: true,
                            wake_on_voice: false,
                            layout: 1,
                            chain: Some(
                                chain
                                    .prepare_values(rate, controls.values(), &NoFiles)
                                    .unwrap(),
                            ),
                        },
                    )
                    .map_err(|_| "track sound queue")
                    .unwrap();
            }
            port.commands
                .set_environment(
                    1,
                    Some(
                        song.chain()
                            .prepare_values(rate, song_controls.values(), &NoFiles)
                            .unwrap(),
                    ),
                )
                .map_err(|_| "environment queue")
                .unwrap();
        }
        // The beat grid follows a tempo that keeps changing.
        if block % 150 == 1 {
            let grid = BeatGrid::new(rate, 84.0 + block as f64 / 10.0, frame as f64);
            port.commands.mixer(MixerControl::Beat(grid)).unwrap();
        }
        // Axis moves on both tracks' sounds and the song environment, and
        // direct parameter batches on every bound plan's chain.
        if block % 5 == 3 {
            let (x, y) = (
                (block as f64 * 0.013).sin() * 0.5 + 0.5,
                (block as f64 * 0.007).cos() * 0.5 + 0.5,
            );
            for (track, (chain, controls)) in sounds.iter_mut().enumerate() {
                let field = [Field::Attitude, Field::Environment][(block / 5 % 2) as usize];
                controls.set_axes(chain, field, x, y);
                controls.take_updates(|set| {
                    port.commands
                        .mixer(MixerControl::TrackParams {
                            track,
                            layout: 1,
                            set,
                        })
                        .unwrap();
                });
            }
            song_controls.set_axes(song.chain(), Field::Environment, y, x);
            song_controls.take_updates(|set| {
                port.commands
                    .mixer(MixerControl::EnvironmentParams { layout: 1, set })
                    .unwrap();
            });
            for (slot, plan) in slots.iter().enumerate() {
                if let (Some(generation), true) = (plan.generation, plan.params > 0) {
                    let mut set = ParamSet::default();
                    for k in 0..4 {
                        set.push(
                            (block as usize * 3 + k * 7) % plan.params,
                            x * k as f64 / 4.0,
                        );
                    }
                    port.commands
                        .mixer(MixerControl::Chain {
                            slot,
                            generation,
                            set,
                        })
                        .unwrap();
                }
            }
        }
        // A library edit: the new version's zones are published by token
        // ahead of its plan; the old version's retire once it binds.
        if block == 300 {
            let definition = zoned(1).replacen("\"id\":\"captured\"", "\"id\":\"heavy-6\"", 1);
            set.put("heavy-6", &placed_library(definition)).unwrap();
            let compiled = set.custom("heavy-6").unwrap().compiled().clone();
            let tokens = publish_zones(&mut port, 1);
            let noise: Vec<f64> = (0..compiled.noise_frames(rate))
                .map(|i| (i as f64 * 0.414_213).fract())
                .collect();
            let plan = set.plan("heavy-6", rate, &noise).unwrap();
            slots[LIBRARY].versions.push((plan.generation(), tokens));
            slots[LIBRARY].sampled = Some(compiled);
            port.commands
                .install_plan(plan)
                .map_err(|_| "plan queue")
                .unwrap();
            swapped = true;
            // The pads' new recording, then the old one retires.
            let old = drum_token;
            drum_token = drum_sample(&mut port, 0.035);
            port.commands.retire_piano_sample(old).unwrap();
        }
        // Sampled pads: a ratchet of hats (choking each other) and kicks.
        if let (Some(generation), true) = (slots[KIT].generation, block % 2 == 1) {
            for (k, pad) in [42.0, 46.0, 36.0].into_iter().enumerate() {
                let Some(token) = voices.start(block + 20) else {
                    continue;
                };
                port.commands
                    .push(Message {
                        token,
                        control: Control::StartCustom {
                            slot: KIT,
                            generation,
                            params: VoiceParams {
                                midi: pad,
                                velocity: 0.9,
                                start_time: at + 0.001 * k as f64,
                                ..VoiceParams::default()
                            },
                            controls: slots[KIT].controls,
                            adjust: note_instrument::PadAdjust {
                                tune: k as f64 * 5.0 - 5.0,
                                decay: -0.2,
                                tone: 0.2,
                                drive: 0.4,
                                choke: Some(if pad == 36.0 { 0 } else { 1 }),
                                sample: Some(drum_token),
                                ..note_instrument::PadAdjust::NONE
                            },
                            pending: false,
                            destination: note_audio_render::TRACKS as usize,
                        },
                    })
                    .unwrap();
                drum_hits += 1;
            }
        }
        if block % 16 == 1 {
            let _ = port.commands.organ(OrganControl {
                speed: Some(note_dsp::organ_cabinet::Speed::Fast),
                chorus: None,
                requested_at: now,
            });
        }
        // The built-ins on every track and the backing destination.
        if block % 6 == 0 {
            let destination = block as usize / 6 % (TRACKS + 1);
            let midi = 48.0 + (block / 6 % 24) as f64;
            let params = VoiceParams {
                midi,
                velocity: 0.7,
                start_time: at,
                ..VoiceParams::default()
            };
            for instrument in [
                Instrument::Glass,
                Instrument::Rhodes,
                Instrument::Ice,
                Instrument::Waves,
            ] {
                let Some(token) = voices.start(block + 40) else {
                    continue;
                };
                port.commands
                    .push(Message {
                        token,
                        control: Control::StartInstrument {
                            destination,
                            instrument,
                            params,
                        },
                    })
                    .unwrap();
            }
            if let Some(token) = voices.start(block + 40) {
                port.commands
                    .push(Message {
                        token,
                        control: Control::StartOrgan {
                            params,
                            options: note_dsp::organ::Options::default(),
                            destination,
                        },
                    })
                    .unwrap();
            }
        }
        // Every custom plan, the file zones attached as a host would.
        if block % 4 == 2 {
            let midi = 36.0 + (block / 4 % 48) as f64;
            for (slot, plan) in slots.iter().enumerate() {
                let Some(plan_generation) = plan.generation else {
                    continue;
                };
                let Some(token) = voices.start(block + 30) else {
                    continue;
                };
                let params = VoiceParams {
                    midi,
                    velocity: 0.8,
                    start_time: at,
                    ..VoiceParams::default()
                };
                port.commands
                    .push(Message {
                        token,
                        control: Control::StartCustom {
                            slot,
                            generation: plan_generation,
                            params,
                            controls: plan.controls,
                            adjust: note_instrument::PadAdjust::NONE,
                            pending: plan.sampled.is_some(),
                            destination: slot % (TRACKS + 1),
                        },
                    })
                    .unwrap();
                if let Some(compiled) = &plan.sampled {
                    let zones = &plan
                        .versions
                        .iter()
                        .find(|(g, _)| *g == plan_generation)
                        .expect("the bound version's recordings")
                        .1;
                    let profile = compiled
                        .sampled_profile(rate, &params, &plan.controls)
                        .unwrap();
                    let mut bindings = [None; 2];
                    for (i, layer) in profile.plan.layers[..profile.plan.required]
                        .iter()
                        .enumerate()
                    {
                        bindings[i] = Some(zones[usize::from(layer.velocity)]);
                    }
                    port.commands
                        .push(Message {
                            token,
                            control: Control::AttachPiano {
                                bindings: Bindings(bindings),
                                semitones: 0.0,
                            },
                        })
                        .unwrap();
                    sampled += 1;
                }
            }
        }
        for token in voices.releases(block) {
            port.commands
                .push(Message {
                    token,
                    control: Control::Render(RenderCommand::Disconnect),
                })
                .unwrap();
        }
        processor.process(&input, 2, 1_000_000_000 + block * 5_333_333);
        go.store(block + 1, Ordering::Release);
        while done.load(Ordering::Acquire) <= block {
            thread::yield_now();
        }
        port.collect_retired_plans();
        while port.take_returned_piano_sample().is_some() {
            returned_zones += 1;
        }
        tracks.clips.collect();
        while let Ok(pcm) = port.capture.pop() {
            loud += pcm.left[..pcm.len]
                .iter()
                .filter(|v| v.abs() > 1e-3)
                .count();
        }
        while let Ok(ack) = port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    slot,
                    generation,
                    status,
                    ..
                } => match status {
                    PlanStatus::Bound { .. } => {
                        bound += 1;
                        slots[slot].generation = Some(generation);
                        // Recordings only older versions used are retired.
                        let versions = &mut slots[slot].versions;
                        for (_, tokens) in versions.iter().filter(|(g, _)| *g < generation) {
                            for token in tokens {
                                port.commands.retire_piano_sample(*token).unwrap();
                                retired_zones += 1;
                            }
                        }
                        versions.retain(|(g, _)| *g >= generation);
                    }
                    PlanStatus::Refused(error) => panic!("refused plan: {error}"),
                    _ => {}
                },
                Ack::Command {
                    status: Applied::Ok,
                    message,
                    ..
                } => match message.control {
                    Control::AttachPiano { .. } => attached += 1,
                    Control::Render(_) | Control::Envelope(_) => {}
                    _ => started += 1,
                },
                Ack::Retired(token) => voices.retired(token),
                Ack::Command {
                    status: Applied::Rejected,
                    message,
                    ..
                } => panic!("rejected at block {block}: {message:?}"),
                Ack::Mixer {
                    status: Applied::Rejected,
                    control,
                    ..
                } => panic!("rejected at block {block}: {control:?}"),
                Ack::Organ {
                    status: Applied::Rejected,
                    control,
                    ..
                } => panic!("rejected at block {block}: {control:?}"),
                Ack::Mixer {
                    control: MixerControl::InputChain { .. } | MixerControl::Environment,
                    status,
                    ..
                } => {
                    assert_eq!(status, Applied::Ok);
                    chains += 1;
                }
                Ack::Mixer {
                    control:
                        MixerControl::TrackParams { .. }
                        | MixerControl::EnvironmentParams { .. }
                        | MixerControl::Chain { .. }
                        | MixerControl::Beat(_),
                    status: Applied::Ok,
                    ..
                } => moved += 1,
                _ => {}
            }
        }
        assert_eq!(
            shared.fault.load(Ordering::Acquire),
            0,
            "a fault would end the callback early (block {block})"
        );
        drains = drains.max(shared.sound_drains.load(Ordering::Relaxed));
    }
    let used = device.join().unwrap();
    drop(returned.reclaim().unwrap());
    println!(
        "{bound} plans bound, {chains} chains set, {moved} parameter batches and grids, \
         {started} notes, {sampled} zoned notes ({attached} attached), {retired_zones} zone \
         recordings retired ({returned_zones} returned), {loud} loud samples"
    );
    assert!(swapped);
    assert_eq!(
        bound,
        bases.len() + 2,
        "every plan, the kit and the library edit bound"
    );
    assert!(drum_hits > 400, "sampled pads played: {drum_hits}");
    println!("{drum_hits} sampled drum hits; {returned_zones} recordings came back");
    assert_eq!(returned_zones, 4, "the old zones and the old pad recording came back");
    // Every track's slot and the song's environment, set and set again.
    assert_eq!(chains, 2 * TRACKS + 2);
    assert_eq!(drains as usize, TRACKS + 1, "every slot and the song rang out in drain slots");
    assert_eq!(retired_zones, 3);
    assert!(moved > 500);
    assert!(started > 1200 && attached > 50 && attached * 10 >= sampled * 9);
    assert!(loud > 100_000);
    if let Some(used) = used {
        println!(
            "output callback stack high-water mark: {used} bytes ({} KiB) of {} KiB",
            used.div_ceil(1024),
            BUDGET / 1024
        );
        assert!(used < BUDGET);
    }
}

#[test]
fn the_device_callback_moves_its_renderer_as_a_handle() {
    // Lending, adopting (a ring pop on the audio thread) and returning the
    // renderer move these by value. The graph itself (tens of KiB) stays
    // in its preparation-time box.
    assert!(std::mem::size_of::<Renderer>() <= 64);
    assert!(std::mem::size_of::<renderer_owner::Lease>() <= 128);
    assert!(std::mem::size_of::<Callback>() <= 256);
}
