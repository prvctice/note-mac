//! Piano (`note-piano`, version 9): the definition conforms to the schema,
//! compiles as the resonator piano over the bundled grand's tables, fits
//! the voice and bus budgets and keeps the suite's pad and knobs (ids,
//! labels and resting values, so songs carry over); the pad's open side is
//! the bare fitted grand and its muffled side a felt; the knobs map to the
//! hammer's voicing, the damper's lift and the cassette; the old pianos'
//! migrations land where they sounded; at rest the attitude and room
//! leave the tested voice nearly as it is; profile evaluation does not
//! allocate.
mod common;
use common::schema::validate;
use note_dsp::VoiceParams;
use note_instrument::chain::bus_cost;
use note_instrument::{compile, cost, Family};
use serde_json::Value;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

const PIANO: &str = include_str!("../suite/note-piano.json");

struct Counter;
thread_local! {
    // Per thread, so the other tests running beside this one don't count.
    static WATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn watching() -> bool {
    WATCH.try_with(|w| w.get()).unwrap_or(false)
}
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if watching() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if watching() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if watching() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

fn note(key: f64, velocity: f64, start: f64) -> VoiceParams {
    VoiceParams {
        midi: key,
        velocity,
        start_time: start,
        ..Default::default()
    }
}
fn at(
    compiled: &note_instrument::CompiledInstrument,
    macros: &[(&str, f64)],
    key: f64,
    velocity: f64,
) -> note_dsp::resonator_voice::ResonatorProfile {
    let mut controls = compiled.default_controls();
    for (name, value) in macros {
        compiled.set_macro(&mut controls, name, *value).unwrap();
    }
    compiled
        .resonator_profile(48000.0, &note(key, velocity, 0.0), &controls)
        .unwrap()
}

#[test]
fn piano_conforms_compiles_and_fits_the_budgets() {
    let doc: Value = serde_json::from_str(PIANO).unwrap();
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    assert_eq!(doc["version"], 9);
    assert_eq!(doc["license"], "NOTE stock instrument");
    let compiled = compile(PIANO).unwrap();
    assert_eq!(compiled.id(), "note-piano");
    assert_eq!(compiled.family(), Family::Resonator);
    assert_eq!(compiled.piano_tables(), Some("note-grand"));
    assert_eq!(compiled.sample_set(), None);
    assert!(
        compiled.cost() <= cost::MAX_VOICE,
        "voice {}",
        compiled.cost()
    );
    let chain = compiled.chain().expect("an attitude and an environment");
    assert!(chain.cost() <= bus_cost::MAX_BUS, "bus {}", chain.cost());
    // The suite's controls, as version 2 had them.
    let names: Vec<&str> = compiled.macros().iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["pad_x", "pad_y", "k1", "k2", "k3"]);
    let labels: Vec<&str> = compiled.macros().iter().map(|m| m.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Muffled to open",
            "Small room to big room",
            "Hammer",
            "Pedal",
            "Tape"
        ]
    );
    let rest: Vec<f64> = compiled.macros().iter().map(|m| m.default).collect();
    assert_eq!(rest, [0.5, 0.5, 0.45, 0.4, 0.4]);
}

/// A light strip at the centre gives way to the original fitted hammer
/// three quarters across, then a brighter strike at the open end.
#[test]
fn the_pad_runs_from_a_felt_piano_through_the_grand_to_the_open_lid() {
    let compiled = compile(PIANO).unwrap();
    // At rest a middle strike is warmer than the bare fitted grand.
    let rest = at(&compiled, &[], 60.0, 0.6);
    assert!((-1.0..-0.87).contains(&rest.hardness));
    assert!((0.18..0.21).contains(&rest.felt));
    let bare = at(&compiled, &[("pad_x", 0.75)], 60.0, 0.6);
    assert_eq!((bare.hardness, bare.felt), (0.0, 0.0));
    assert!(rest.lowpass.is_none());
    assert!(rest.attack < 0.001);
    // The open end: a harder hammer, still no strip.
    let open = at(&compiled, &[("pad_x", 1.0)], 60.0, 0.6);
    assert!((open.hardness - 0.5).abs() < 1e-9, "{}", open.hardness);
    assert_eq!(open.felt, 0.0);
    // The far left keeps the full strip with the fitted hammer.
    let most = at(&compiled, &[("pad_x", 0.0)], 60.0, 0.6);
    assert_eq!(most.felt, 1.0);
    assert_eq!(most.hardness, 0.0);
    assert!(most.lowpass.is_none());
    assert!(most.attack < 0.001);
    assert_eq!(most.lift, rest.lift);
    // The strip eases out continuously toward the open end.
    let mut previous = 1.0;
    for i in 0..=100 {
        let x = f64::from(i) / 100.0;
        let p = at(&compiled, &[("pad_x", x)], 60.0, 0.6);
        if x < 0.75 {
            assert!(p.felt > 0.0 && p.felt <= previous && previous - p.felt < 0.03);
        } else {
            assert_eq!(p.felt, 0.0);
        }
        previous = p.felt;
        assert!(p.lowpass.is_none(), "{x}");
        let b = at(&compiled, &[("pad_x", x)], 36.0, 0.7);
        assert!(b.shelf.is_none(), "{x}");
        assert!(b.centre >= 120.0, "{x}");
    }
}

#[test]
fn the_knobs_voice_the_hammer_lift_the_damper_and_drive_the_tape() {
    let compiled = compile(PIANO).unwrap();
    // Hammer: the felt's voicing, in octaves of its stiffness (a quarter as
    // stiff to four times, LIVE.md pass 10), softer in the middle. The
    // tables hold the fundamental's loudness by construction, so the voice
    // takes no make-up gain across the knob.
    let rest = at(&compiled, &[], 60.0, 0.6);
    let soft = at(&compiled, &[("k1", 0.0)], 60.0, 0.6);
    let hard = at(&compiled, &[("k1", 1.0)], 60.0, 0.6);
    assert!(soft.hardness < rest.hardness && rest.hardness < hard.hardness);
    assert_eq!((soft.hardness, hard.hardness), (-2.0, 2.0));
    // Hammer opens the felt at the hard end without raising the note level.
    assert!(soft.felt > rest.felt && rest.felt > hard.felt);
    assert!(hard.level == rest.level && rest.level == soft.level);
    // Pedal: the damper's lift, 0 (the felt as fitted) to 1 (the strings
    // ring on), a little at rest.
    assert_eq!(at(&compiled, &[("k2", 0.0)], 60.0, 0.6).lift, 0.0);
    assert!((0.05..0.15).contains(&rest.lift), "{}", rest.lift);
    assert_eq!(at(&compiled, &[("k2", 1.0)], 60.0, 0.6).lift, 1.0);
    // The voice's release is its damper: the logical release is the
    // backstop, long enough for an undamped key to ring out.
    assert_eq!(
        rest.release,
        note_instrument::compile::RESONATOR_TAIL_SECONDS
    );
    // Tape: the cassette's drive, wow and hiss follow k3 (the attitude).
    let chain = compiled.chain().unwrap();
    let drive = |k3: f64| {
        let mut inputs = chain.default_inputs();
        inputs.macros[4] = k3;
        chain
            .parameter("attitude.record.drive_db")
            .unwrap()
            .evaluate(48000.0, &inputs)
    };
    assert!(drive(1.0) > drive(0.4) && drive(0.4) > drive(0.0));
}

#[test]
fn the_grand_yields_to_a_light_hand_and_leaves_space_for_the_bass() {
    let piano = compile(PIANO).unwrap();
    let soft = at(&piano, &[], 60.0, 0.23);
    let firm = at(&piano, &[], 60.0, 0.93);
    let bass = at(&piano, &[], 33.0, 0.23);
    let treble = at(&piano, &[], 84.0, 0.23);
    assert!(soft.felt > firm.felt * 1.8 && soft.hardness < firm.hardness);
    assert!(soft.hardness < bass.hardness && soft.hardness < treble.hardness);
    assert!(bass.felt > soft.felt && soft.felt > treble.felt);
    assert!(bass.level < soft.level && bass.lift > treble.lift);
    assert!(bass.lift < 0.15 && (0.4..0.5).contains(&soft.sympathy));
}

#[test]
fn the_old_pianos_sit_where_they_sounded() {
    let compiled = compile(PIANO).unwrap();
    let migrated = |old: &str, key: f64, velocity: f64| {
        let m = note_instrument::migrate(old).unwrap();
        assert_eq!(m.to, "note-piano");
        at(&compiled, m.controls, key, velocity)
    };
    // The old Piano follows the lightly felted factory default.
    assert!(note_instrument::migrate("piano").unwrap().controls.is_empty());
    let grand = migrated("piano", 60.0, 0.6);
    assert!(grand.lowpass.is_none());
    assert!((0.18..0.21).contains(&grand.felt));
    assert!((-1.0..-0.87).contains(&grand.hardness));
    // The Felt and the bedroom felt at the muffled side: most of the felt
    // strip in (pass 10: the strip is the felt side, no lowpass), the
    // hammer near its fitted felt.
    for old in ["lofi", "bedroom-felt"] {
        let p = migrated(old, 60.0, 0.6);
        assert!(p.felt > 0.6, "{old}: {}", p.felt);
        assert!(p.lowpass.is_none_or(|(c, _)| c >= 0.45 * 48000.0), "{old}");
        assert!(p.hardness.abs() < 0.25, "{old}: {}", p.hardness);
    }
}

#[test]
fn evaluating_piano_notes_does_not_allocate() {
    let compiled = compile(PIANO).unwrap();
    let mut controls = compiled.default_controls();
    compiled.set_macro(&mut controls, "pad_x", 0.2).unwrap();
    WATCH.with(|w| w.set(true));
    let mut sum = 0.0;
    for i in 0..256 {
        let params = note(
            21.0 + f64::from(i % 88),
            0.1 + 0.0035 * f64::from(i),
            0.01 * f64::from(i),
        );
        let p = compiled
            .resonator_profile(48000.0, &params, &controls)
            .unwrap();
        let (envelope, _) = compiled
            .voice_envelope(48000.0, &params, &controls, false)
            .unwrap();
        sum += p.felt + p.damper + p.hardness + envelope.release;
    }
    WATCH.with(|w| w.set(false));
    assert!(sum.is_finite());
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
}

#[test]
fn the_bundled_tables_are_the_shipped_bake() {
    // The bytes compiled in are the bake PROVENANCE.md names, all 88 keys,
    // every one with its damper.
    let bytes = include_bytes!("../tables/note-grand.json");
    assert_eq!(
        sha1(bytes),
        note_instrument::piano_tables::NOTE_GRAND_SHA1,
        "rust/instrument/tables/note-grand.json"
    );
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let keys: Vec<u8> = tables.keys().iter().map(|k| k.midi).collect();
    assert_eq!(keys, (21..=108).collect::<Vec<u8>>());
    assert!(tables.keys().iter().all(|k| !k.damper.is_empty()));
    assert!(tables.keys().iter().filter(|k| k.damper.damped).count() >= 60);
    // Prepared once: the audio thread's lookup is the same tables.
    assert!(std::ptr::eq(
        note_instrument::piano_tables::get("note-grand").unwrap(),
        tables
    ));
    assert!(note_instrument::piano_tables::get("other").is_none());
}

/// SHA-1 (FIPS 180-4), for the provenance pin.
fn sha1(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// The chain keeps the blind-tested room from versions 4 and 5. Nothing
/// doubles the voice's own strings, board or image (no
/// open-strings bank, no soundboard, no widening: the image block only
/// keeps the low end in the middle), the cassette all but off, no glue to
/// speak of. Version 5's room is the website's (`docs/piano/M10.md`): about
/// its Grand's at rest, deeper toward Muffled as its Felt's, a hall at the
/// top, a small room at the bottom, and none of the low end.
#[test]
fn at_rest_it_is_the_tested_voice_in_the_websites_rooms() {
    let compiled = compile(PIANO).unwrap();
    let doc: Value = serde_json::from_str(PIANO).unwrap();
    let blocks = doc["attitude"]["chain"].as_array().unwrap();
    let types: Vec<&str> = blocks.iter().map(|b| b["type"].as_str().unwrap()).collect();
    for gone in ["string_resonance", "soundboard"] {
        assert!(!types.contains(&gone), "{gone} in {types:?}");
    }
    for b in blocks.iter().filter(|b| b["type"] == "width") {
        assert_eq!(b["width"], 1, "no widening");
        assert!(b["bass_mono"].as_f64().unwrap() >= 100.0);
    }
    let chain = compiled.chain().expect("an attitude and an environment");
    let at = |id: &str, changes: &[(usize, f64)]| {
        let mut inputs = chain.default_inputs();
        for (i, v) in changes {
            inputs.macros[*i] = *v;
        }
        chain
            .parameter(id)
            .unwrap_or_else(|| panic!("no parameter {id}"))
            .evaluate(48000.0, &inputs)
    };
    // The cassette at rest (Tape 0.4): under 1 dB of drive, wow and
    // flutter far under audible, no glue; at the top a worn deck.
    assert!(at("attitude.record.drive_db", &[]) < 1.0);
    assert!(at("attitude.deck.wow", &[]) < 0.03);
    assert!(at("attitude.glue.ratio", &[]) < 1.1);
    assert!(at("attitude.record.drive_db", &[(4, 1.0)]) >= 12.0);
    assert!(at("attitude.deck.wow", &[(4, 1.0)]) >= 0.3);
    assert!(at("attitude.glue.ratio", &[(4, 1.0)]) >= 2.5);
    // The room (night-10, the coordinator's shape after the owner's "it's
    // just a dry piano"): a small, tight room at the bottom (about 0.5 s), a
    // live room at rest you hear without listening for it (a little over a
    // second), a big room at the top (near 3 s), its level rising with the
    // pad (LIVE.md 13's quieter room was masked by the piano's own release).
    let decay = at("environment.room.decay", &[]);
    let mix = at("environment.room.mix", &[]);
    assert!((1.0..1.4).contains(&decay), "{decay}");
    assert!((0.35..0.5).contains(&mix), "{mix}");
    assert!(at("environment.room.mix", &[(0, 0.0), (1, 1.0)]) <= 0.7);
    // Even along the pad: size, predelay and the early taps stand still (moving
    // them made the room's level jump between neighbouring pad positions);
    // its length and level carry the axis, both rising.
    for name in ["size", "predelay", "early"] {
        let id = format!("environment.room.{name}");
        let rest = at(&id, &[]);
        for y in [0.0, 0.25, 0.75, 1.0] {
            assert_eq!(at(&id, &[(1, y)]), rest, "{id} at pad y {y}");
        }
    }
    for name in ["decay", "mix"] {
        let id = format!("environment.room.{name}");
        let along: Vec<f64> = (0..=20).map(|i| at(&id, &[(1, 0.05 * f64::from(i))])).collect();
        assert!(along.windows(2).all(|w| w[1] >= w[0]), "{id} rises along the pad: {along:?}");
    }
    // The room depends on pad y only (LIVE.md 15): the felt is a strip of
    // wool between hammer and string, which does not change the room, so
    // every room parameter at every pad x is its value at x 0.5 (version 6
    // made the room deeper toward the felt side and drier at the edge, as
    // part of faking the felt).
    for name in [
        "size", "decay", "predelay", "early", "diffusion", "damping", "damping_hz", "modulation",
        "low_cut", "mono_below", "bass_ratio", "high_cut", "mix", "width",
    ] {
        let id = format!("environment.room.{name}");
        for y in [0.0, 0.25, 0.44, 0.5, 0.75, 1.0] {
            let bare = at(&id, &[(0, 0.5), (1, y)]);
            for i in 0..=20 {
                let x = 0.05 * f64::from(i);
                let v = at(&id, &[(0, x), (1, y)]);
                assert!((v - bare).abs() <= 1e-9 * bare.abs().max(1.0), "{id} at pad ({x}, {y}): {v}, at x 0.5 {bare}");
            }
        }
    }
    // A big room's decay at the top (near 3 s), a small room's at the bottom
    // (about 0.5 s).
    assert!((2.6..3.4).contains(&at("environment.room.decay", &[(1, 1.0)])));
    assert!((0.4..0.6).contains(&at("environment.room.decay", &[(1, 0.0)])));
    // The room's lows: the deepest notes (under about 110 Hz) stay out of it,
    // so the Pedal held through his Nov 7 song does not drive the guard
    // (with no cut it peaked at -0.5 dBFS); above them its low end is kept,
    // centred: the wet sound mono below 200 Hz and up.
    assert!(at("environment.room.low_cut", &[]) <= 120.0);
    assert!(at("environment.room.mono_below", &[]) >= 200.0);
    // The open side's presence: none up to rest, a lift at the open end.
    let id = "attitude.warmth.bands.1.gain_db";
    assert_eq!(at(id, &[(0, 0.0)]), 0.0);
    assert_eq!(at(id, &[]), 0.0);
    assert!(at(id, &[(0, 1.0)]) > 1.0);
}

#[test]
fn felt_strip_has_no_extreme_gain_on_the_top_keys_or_c_sharp_four() {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let width = note_dsp::resonator_piano::STRIP_NODES;
    for key in tables.keys() {
        let index = match key.midi {
            61 => 13,
            96..=108 => 0,
            _ => continue,
        };
        let row = &key.strip[index * width..(index + 1) * width];
        assert!(row.iter().all(|&v| v <= 9.0), "key {}: {row:?}", key.midi);
    }
}
