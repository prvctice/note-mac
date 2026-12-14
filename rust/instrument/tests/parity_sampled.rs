//! The sampled family (Grand piano `piano`, Felt `lofi`): hand-written
//! construction versus compiled definitions.
//!
//! Two levels of evidence, as for the modal family: every `SampledProfile`
//! field is bit-identical over a dense input grid, and a phrase set renders
//! on both paths at 48 kHz and nulls (threshold -90 dB). The renders play
//! original generated stereo notes, decoded by the
//! app's own decoder (`note_audio_assets::decode_flac`). The test acts as
//! the host: it loads the recordings each path's plan asks for, attaches
//! pending starts, bends, releases (deferred while the pedal is down) and
//! cleans a voice when it reports that its samples ended.
mod common;
use common::{definition, null_db, Note, RATE, THRESHOLD_DB};
#[path = "../../audio-assets/tests/support/piano_bank.rs"]
mod piano_bank;
use note_dsp::instrument::{Instrument, InstrumentProfile};
use note_dsp::piano::{Key, Plan, SampledProfile};
use note_dsp::sample::Pcm;
use note_dsp::{Command, Error, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{bundled, CompiledInstrument, Family};
use std::collections::VecDeque;

const KINDS: [(&str, Instrument); 2] = [("piano", Instrument::Piano), ("lofi", Instrument::Felt)];

fn hand(kind: Instrument, rate: f64, p: VoiceParams) -> Result<SampledProfile, Error> {
    // The engine's gate first (as `ModalVoice::construct` does), then the plan.
    InstrumentProfile::new(kind, rate, p)?;
    SampledProfile::new(rate, p, kind == Instrument::Felt)
}

fn same(a: &SampledProfile, b: &SampledProfile) -> Result<(), String> {
    let f = |name: &str, x: f64, y: f64| {
        if x.to_bits() == y.to_bits() {
            Ok(())
        } else {
            Err(format!("{name}: {x:?} != {y:?}"))
        }
    };
    let (p, q) = (&a.plan, &b.plan);
    if p.root != q.root || p.required != q.required {
        return Err(format!(
            "root/required {}/{} != {}/{}",
            p.root, p.required, q.root, q.required
        ));
    }
    // Both slots, including the unused second slot of a single layer.
    for i in 0..2 {
        if p.layers[i].velocity != q.layers[i].velocity {
            return Err(format!("layers[{i}].velocity"));
        }
        f(
            &format!("layers[{i}].gain"),
            p.layers[i].gain,
            q.layers[i].gain,
        )?;
    }
    if p.playback_rate.to_bits() != q.playback_rate.to_bits() {
        return Err(format!(
            "playback_rate {} != {}",
            p.playback_rate, q.playback_rate
        ));
    }
    f("attack", p.attack, q.attack)?;
    f("level", p.level, q.level)?;
    f("release", p.release, q.release)?;
    f("lowpass", p.lowpass, q.lowpass)?;
    f("body_gain", p.body_gain, q.body_gain)?;
    f("lowpass_q", a.lowpass_q, b.lowpass_q)?;
    f("shelf_frequency", a.shelf_frequency, b.shelf_frequency)?;
    f("shelf_q", a.shelf_q, b.shelf_q)?;
    f("offset", a.offset, b.offset)?;
    // The voice-envelope side the engine derives from it.
    let (x, y) = (
        InstrumentProfile::sampled(a).parts(),
        InstrumentProfile::sampled(b).parts(),
    );
    if x.mode_mask != y.mode_mask {
        return Err("envelope profile mode_mask".into());
    }
    Ok(())
}

fn compare_profile(kind: Instrument, def: &CompiledInstrument, rate: f64, p: VoiceParams) {
    let compiled = def.sampled_profile(rate, &p, &def.default_controls());
    match (hand(kind, rate, p), compiled) {
        (Ok(a), Ok(b)) => {
            if let Err(e) = same(&a, &b) {
                panic!("{kind:?} at rate {rate}, {p:?}: {e}");
            }
            // The engine-side envelope profile is the hand-written one too.
            let modal = InstrumentProfile::new(kind, rate, p).unwrap().parts();
            let ours = InstrumentProfile::sampled(&b).parts();
            assert_eq!(
                [
                    modal.attack,
                    modal.level,
                    modal.release,
                    modal.cutoff,
                    modal.q
                ]
                .map(f64::to_bits),
                [ours.attack, ours.level, ours.release, ours.cutoff, ours.q].map(f64::to_bits),
                "{kind:?} {p:?}"
            );
            assert_eq!(modal.mode_mask, ours.mode_mask);
            assert!(ours.pan.is_none() && ours.tremolo.is_none() && !ours.notify_source_end);
        }
        (Err(a), Err(b)) => assert_eq!(a, b, "{kind:?} at rate {rate}, {p:?}"),
        (a, b) => panic!(
            "{kind:?} at rate {rate}, {p:?}: hand {:?} vs compiled {:?}",
            a.err(),
            b.err()
        ),
    }
}

/// Velocities on and around every layer center and crossfade boundary.
const VELOCITIES: [f64; 18] = [
    0.0, 0.005, 0.01, 0.1, 0.1875, 0.25, 0.3125, 0.43725, 0.4372501, 0.4375, 0.5, 0.6875, 0.8, 0.9,
    0.9375, 0.95, 1.0, 1.2,
];

#[test]
fn sampled_profiles_are_bit_identical_over_a_dense_grid() {
    let mut cases = 0u64;
    for (id, kind) in KINDS {
        let def = definition(id);
        assert_eq!(def.id(), kind.id());
        assert_eq!(def.family(), Family::Sampled);
        assert_eq!(def.sample_set(), Some("salamander-grand"));
        for rate in [
            8000.0, 32000.0, 44100.0, 48000.0, 88200.0, 96000.0, 192000.0, 384000.0,
        ] {
            let mut keys: Vec<f64> = (0..=254).map(|k| k as f64 * 0.5).collect();
            // Zone midpoints and their neighbors in the last bit.
            for midpoint in [22.5, 61.5, 106.5] {
                keys.extend([
                    f64::from_bits(f64::to_bits(midpoint) - 1),
                    f64::from_bits(f64::to_bits(midpoint) + 1),
                    midpoint - 1e-9,
                    midpoint + 1e-9,
                ]);
            }
            keys.extend([-12.0, 140.0]);
            for &midi in &keys {
                for velocity in VELOCITIES {
                    for brightness in [0.0, 0.05, 0.4, 1.0, 1.6, 3.0] {
                        compare_profile(
                            kind,
                            &def,
                            rate,
                            VoiceParams {
                                midi,
                                velocity,
                                brightness,
                                ..VoiceParams::default()
                            },
                        );
                        cases += 1;
                    }
                }
            }
            for midi in [21.0, 60.0, 108.0] {
                for release in [0.0, 0.05, 0.3, 0.615, 0.7, 2.0, 10.0] {
                    for attack in [0.0, 0.016, 0.12, 1.0] {
                        compare_profile(
                            kind,
                            &def,
                            rate,
                            VoiceParams {
                                midi,
                                release,
                                attack,
                                ..VoiceParams::default()
                            },
                        );
                        cases += 1;
                    }
                }
            }
        }
        // Invalid inputs fail the same way on both paths.
        for (rate, p) in [
            (0.0, VoiceParams::default()),
            (-48000.0, VoiceParams::default()),
            (f64::NAN, VoiceParams::default()),
            (7999.0, VoiceParams::default()),
            (400000.0, VoiceParams::default()),
            (
                RATE,
                VoiceParams {
                    midi: f64::NAN,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    velocity: f64::INFINITY,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    brightness: f64::NAN,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    release: -1.0,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    volume: 1e300,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    attack: f64::NAN,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    midi: 1e6,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    midi: 2000.0,
                    ..Default::default()
                },
            ),
        ] {
            compare_profile(kind, &def, rate, p);
            cases += 1;
        }
    }
    eprintln!("sampled profile grid: {cases} cases bit-identical");
}

#[test]
fn sampled_bus_profiles_and_controls_match_the_hand_written_instruments() {
    for (id, kind) in KINDS {
        let def = definition(id);
        let a = kind.bus_profile();
        let b = def.bus_profile();
        assert_eq!(a.input_gain.to_bits(), b.input_gain.to_bits(), "{id}");
        assert_eq!(
            a.lowpass.map(f64::to_bits),
            b.lowpass.map(f64::to_bits),
            "{id}"
        );
        assert_eq!(a.compressor, b.compressor, "{id}");
        assert_eq!(a.output_gain.to_bits(), b.output_gain.to_bits(), "{id}");
        // `rust/src/instrument_catalog.rs`: Piano 0.12 + 0.2 r, Felt 0.22 + 0.2 r.
        let offset = if kind == Instrument::Felt { 0.22 } else { 0.12 };
        for i in 0..=2000 {
            let r = i as f64 * 0.005;
            let heard = def.heard_release(r).unwrap();
            assert_eq!(heard.to_bits(), (offset + r * 0.2).to_bits(), "{id} r={r}");
            let ms = r * 1000.0;
            assert_eq!(
                def.release_time(ms).unwrap().to_bits(),
                (offset + (ms / 1000.0).max(0.05) * 0.2).to_bits()
            );
            let setting = def.release_setting(heard).unwrap();
            assert!((setting - r).abs() <= 1e-12 * r.max(1.0), "{id} r={r}");
            let seconds = 0.12 + i as f64 * 0.003;
            assert_eq!(
                def.release_from_display(seconds).unwrap().to_bits(),
                ((seconds - offset) / 0.2 * 1000.0).to_bits()
            );
        }
        let attack = if kind == Instrument::Felt {
            0.006
        } else {
            0.0015
        };
        assert_eq!(def.heard_attack(1.0), Some(attack));
        assert_eq!(def.min_attack_ms(), 0.0);
        assert_eq!(
            def.shown_controls(),
            [note_instrument::StandardControl::Release]
        );
        assert_eq!(def.metadata().gm_program, 0);
        assert!(!def.needs_waveforms());
    }
    // Felt carries the catalog's soft defaults (SOFT); Grand piano has none.
    let felt = definition("lofi").sound_defaults().unwrap();
    assert_eq!(
        (
            felt.attack_ms,
            felt.release_ms,
            felt.brightness,
            felt.reverb
        ),
        (8.0, 900.0, 6200.0, 0.52)
    );
    assert!(definition("piano").sound_defaults().is_none());
}

/// One decoded recording: (root, layer), left and optional right channel.
type Decoded = ((u8, u8), Vec<f32>, Option<Vec<f32>>);

/// Generated recordings, read on demand and kept in a small cache.
struct Recordings {
    root: std::path::PathBuf,
    cache: VecDeque<Decoded>,
    decoded: usize,
}
impl Recordings {
    fn new() -> Self {
        Self {
            root: piano_bank::directory(),
            cache: VecDeque::new(),
            decoded: 0,
        }
    }
    fn pcm(&mut self, key: Key) -> Pcm {
        let id = (key.root, key.layer);
        if !self.cache.iter().any(|(k, _, _)| *k == id) {
            let file = note_audio_assets::cache::file_name(key).unwrap();
            let bytes = std::fs::read(self.root.join(file)).unwrap();
            let pcm = note_audio_assets::decode_flac(&bytes, RATE).unwrap();
            self.decoded += 1;
            let left = pcm.channel(0).unwrap().to_vec();
            let right = pcm.channel(1).map(<[f32]>::to_vec);
            if self.cache.len() == 24 {
                self.cache.pop_front();
            }
            self.cache.push_back((id, left, right));
        }
        let (_, left, right) = self.cache.iter().find(|(k, _, _)| *k == id).unwrap();
        Pcm::new(
            RATE,
            left.clone().into_boxed_slice(),
            right.clone().map(Vec::into_boxed_slice),
        )
        .unwrap()
    }
}

/// A played note with its host events (times relative to the case start).
#[derive(Clone, Copy, Debug)]
struct Played {
    note: Note,
    /// Start pending and attach the recordings at this time.
    attach_at: Option<f64>,
    bend: Option<(f64, f64)>,
}
fn played(note: Note) -> Played {
    Played {
        note,
        attach_at: None,
        bend: None,
    }
}

/// The recordings a plan asks the host to load.
fn keys(plan: &Plan) -> impl Iterator<Item = Key> + '_ {
    plan.layers[..plan.required].iter().map(|l| Key {
        root: plan.root,
        layer: l.velocity,
    })
}

/// Render on one engine; `compiled` selects the definition path. Returns
/// the samples and, per note, the frame at which the host cleaned it.
fn render(
    kind: Instrument,
    def: &CompiledInstrument,
    notes: &[Played],
    compiled: bool,
    recordings: &mut Recordings,
) -> (Vec<f32>, Vec<Option<usize>>) {
    let mut engine = InstrumentEngine::<16>::new(RATE).unwrap();
    let controls = def.default_controls();
    // Load what each path's own plan asks for.
    let mut loaded = Vec::new();
    for n in notes {
        let plan = if compiled {
            def.sampled_profile(RATE, &n.note.params, &controls)
                .unwrap()
                .plan
        } else {
            Plan::new(RATE, n.note.params, kind == Instrument::Felt).unwrap()
        };
        for key in keys(&plan) {
            if !loaded.contains(&key) {
                engine
                    .prepare_piano_sample(key, recordings.pcm(key))
                    .unwrap();
                loaded.push(key);
            }
        }
    }
    let id = |i: usize| VoiceId(i as u32 + 1);
    let n = notes.len();
    let (mut started, mut attached, mut bent, mut released) = (
        vec![false; n],
        vec![false; n],
        vec![false; n],
        vec![false; n],
    );
    let mut cleaned = vec![None; n];
    let mut out = Vec::new();
    let (mut left, mut right) = ([0.0f32; 128], [0.0f32; 128]);
    let mut frame = 0usize;
    // Every note ends with its samples; stop one block after the last clean.
    while cleaned.iter().any(Option::is_none) {
        assert!(frame < 60 * RATE as usize, "notes never ended");
        let block_end = (frame + 128) as f64 / RATE;
        for (i, p) in notes.iter().enumerate() {
            let params = p.note.params;
            if !started[i] && params.start_time < block_end + 0.02 {
                let pending = p.attach_at.is_some();
                if compiled {
                    if pending {
                        def.start_pending(&mut engine, id(i), params, &controls, common::on(def))
                    } else {
                        def.start(&mut engine, id(i), params, &controls, common::on(def))
                    }
                    .unwrap();
                } else {
                    let command = if pending {
                        Command::StartPendingPiano {
                            id: id(i),
                            instrument: kind,
                            params,
                        }
                    } else {
                        Command::StartInstrument {
                            id: id(i),
                            instrument: kind,
                            params,
                        }
                    };
                    engine.command(command).unwrap();
                }
                started[i] = true;
            }
            if let Some(at) = p.attach_at {
                if started[i] && !attached[i] && at < block_end {
                    // A voice released before its recordings arrive stays silent.
                    let attach = engine.attach_cached_piano_sources(id(i)).unwrap();
                    assert_eq!(attach, !released[i]);
                    attached[i] = true;
                }
            }
            if let Some((at, semitones)) = p.bend {
                if started[i] && !bent[i] && at < block_end {
                    engine
                        .command(Command::PitchBend {
                            id: id(i),
                            semitones,
                        })
                        .unwrap();
                    bent[i] = true;
                }
            }
            if started[i] && !released[i] && cleaned[i].is_none() && p.note.release_at < block_end {
                engine
                    .command(Command::Release {
                        id: id(i),
                        at: Some(p.note.release_at.max(engine.current_time())),
                    })
                    .unwrap();
                released[i] = true;
            }
        }
        engine.process(&mut left, &mut right).unwrap();
        for (l, r) in left.iter().zip(&right) {
            out.push(*l);
            out.push(*r);
        }
        frame += 128;
        for (i, clean) in cleaned.iter_mut().enumerate() {
            if clean.is_none()
                && started[i]
                && engine
                    .state(id(i))
                    .is_some_and(|s| s.source_ended && !s.ended)
            {
                engine.command(Command::Clean { id: id(i) }).unwrap();
                *clean = Some(frame);
            }
        }
        // A pending voice released before it attached never plays; the host
        // retires it.
        for (i, p) in notes.iter().enumerate() {
            if p.attach_at.is_some()
                && attached[i]
                && released[i]
                && cleaned[i].is_none()
                && engine.state(id(i)).is_some_and(|s| s.mode_count == 0)
            {
                engine.command(Command::Clean { id: id(i) }).unwrap();
                cleaned[i] = Some(frame);
            }
        }
    }
    (out, cleaned)
}

const START: f64 = 0.0103; // between samples

fn note(midi: f64, velocity: f64, at: f64, hold: f64) -> Note {
    Note {
        params: VoiceParams {
            midi,
            velocity,
            start_time: START + at,
            ..VoiceParams::default()
        },
        release_at: START + at + hold,
    }
}

fn phrase_cases() -> Vec<(String, Vec<Played>)> {
    let mut cases = Vec::new();
    let one = |label: String, n: Note| (label, vec![played(n)]);
    // Velocity layers: centers, crossfade halves and the zero-weight neighbors.
    for velocity in [
        0.01, 0.1, 0.1875, 0.25, 0.3125, 0.43725, 0.4375, 0.5, 0.6875, 0.8, 0.9375, 1.0,
    ] {
        for (label, hold) in [("short", 0.2), ("held", 1.5)] {
            cases.push(one(
                format!("v={velocity} key=60 {label}"),
                note(60.0, velocity, 0.0, hold),
            ));
        }
    }
    // Every key of the bank, the keys outside it and the zone midpoints.
    let mut keys: Vec<f64> = (21..=108).map(f64::from).collect();
    keys.extend([0.0, 20.0, 109.0, 127.0, 22.4999, 22.5, 61.5, 107.5]);
    for midi in keys {
        cases.push(one(format!("key={midi}"), note(midi, 0.6, 0.0, 0.25)));
    }
    for brightness in [0.05, 0.4, 1.6, 3.0] {
        for midi in [36.0, 60.0, 96.0] {
            for velocity in [0.4, 1.0] {
                let mut n = note(midi, velocity, 0.0, 0.6);
                n.params.brightness = brightness;
                cases.push(one(format!("b={brightness} v={velocity} key={midi}"), n));
            }
        }
    }
    for release in [0.05, 2.0, 5.0, 10.0] {
        for midi in [48.0, 84.0] {
            for (label, hold) in [("short", 0.15), ("held", 1.5)] {
                let mut n = note(midi, 0.8, 0.0, hold);
                n.params.release = release;
                cases.push(one(format!("release={release} key={midi} {label}"), n));
            }
        }
    }
    // Held until the recordings end (tails are at most 18 s).
    for midi in [21.0, 33.0, 48.0, 60.0, 72.0, 96.0, 108.0] {
        for velocity in [0.3, 1.0] {
            cases.push(one(
                format!("v={velocity} key={midi} held until the samples end"),
                note(midi, velocity, 0.0, 25.0),
            ));
        }
    }
    // Pedal: the host defers every release to the pedal lift at 3 s; key 60
    // is struck again while the pedal holds its first voice.
    let pedal_up = 3.0;
    let pedalled = [
        (48.0, 0.6, 0.0, 0.4),
        (52.0, 0.5, 0.0, 0.4),
        (55.0, 0.55, 0.01, 0.4),
        (60.0, 0.7, 0.5, 0.2),
        (64.0, 0.8, 0.8, 0.2),
        (60.0, 0.9, 1.6, 0.2),
        (67.0, 1.0, 2.2, 1.5),
    ]
    .map(|(midi, velocity, at, hold)| {
        let mut n = note(midi, velocity, at, hold);
        n.release_at = n.release_at.max(START + pedal_up);
        played(n)
    });
    cases.push((
        "sustain pedal with a re-struck key".into(),
        pedalled.to_vec(),
    ));
    // Pending starts: recordings attach 30 ms late; one note is released
    // before they arrive. A bend while held, and one before attach.
    let mut late = played(note(62.0, 0.7, 0.0, 0.8));
    late.attach_at = Some(START + 0.03);
    let mut gone = played(note(65.0, 0.5, 0.05, 0.02));
    gone.attach_at = Some(START + 0.2);
    let mut bent = played(note(57.0, 0.8, 0.1, 1.0));
    bent.bend = Some((START + 0.5, 1.5));
    let mut early_bend = played(note(69.0, 0.6, 0.15, 0.7));
    early_bend.attach_at = Some(START + 0.25);
    early_bend.bend = Some((START + 0.18, -2.0));
    cases.push((
        "pending starts and pitch bend".into(),
        vec![late, gone, bent, early_bend],
    ));
    // A short overlapping phrase: chord, melody, a staccato top note.
    let phrase = [
        (48.0, 0.6, 0.0, 1.6),
        (55.0, 0.5, 0.0, 1.6),
        (64.0, 0.7, 0.02, 1.2),
        (67.0, 0.9, 0.4, 0.5),
        (72.0, 1.0, 0.8, 0.12),
        (108.0, 0.8, 1.0, 0.3),
    ]
    .map(|(midi, velocity, at, hold)| {
        let mut n = note(midi, velocity, at, hold);
        n.params.brightness = 0.9;
        played(n)
    });
    cases.push(("polyphonic phrase".into(), phrase.to_vec()));
    cases
}

#[test]
fn sampled_phrase_set_renders_null_against_hand_written_voices() {
    let mut recordings = Recordings::new();
    let cases = phrase_cases();
    for (id, kind) in KINDS {
        let def = definition(id);
        let mut worst = (f64::NEG_INFINITY, String::new());
        let mut exact = 0;
        let mut seconds = 0.0;
        let mut ended_by_samples = 0;
        for (label, notes) in &cases {
            let (hand, hand_clean) = render(kind, &def, notes, false, &mut recordings);
            let (compiled, compiled_clean) = render(kind, &def, notes, true, &mut recordings);
            assert_eq!(hand_clean, compiled_clean, "{id} {label}: samples end");
            if label.ends_with("held until the samples end") {
                // Cleaned while the key is still down: the recording ran out.
                let frame = hand_clean[0].unwrap() as f64;
                assert!(frame < notes[0].note.release_at * RATE, "{id} {label}");
                ended_by_samples += 1;
            }
            seconds += hand.len() as f64 / 2.0 / RATE;
            let db = null_db(&hand, &compiled);
            if db == f64::NEG_INFINITY {
                exact += 1;
            }
            if db > worst.0 || worst.1.is_empty() {
                worst = (db, label.clone());
            }
            assert!(db < THRESHOLD_DB, "{id} {label}: null {db:.1} dB");
        }
        eprintln!(
            "{id}: {} cases, {seconds:.1} s rendered per path, {exact} bit-exact, worst null {} dB ({}), {ended_by_samples} held notes ended by their samples",
            cases.len(),
            worst.0,
            worst.1
        );
        assert_eq!(ended_by_samples, 14, "{id}");
    }
    eprintln!("generated recordings decoded: {}", recordings.decoded);
}

#[test]
fn sampled_null_measurement_detects_small_definition_changes() {
    // Negative controls: a 0.01% level change (Grand piano) and a 0.001 dB
    // body-shelf change (Felt) must not pass as nulls.
    let mut recordings = Recordings::new();
    let notes = [played(note(60.0, 0.8, 0.0, 0.5))];
    for (id, kind, pointer, value, label) in [
        (
            "piano",
            Instrument::Piano,
            "/voice/envelope/level",
            serde_json::json!("0.8201 * (0.5 + 0.5 * v)"),
            "Grand level 0.82 -> 0.8201",
        ),
        (
            "lofi",
            Instrument::Felt,
            "/voice/chain/1/gain_db",
            serde_json::json!(1.501),
            "Felt shelf 1.5 -> 1.501 dB",
        ),
    ] {
        let mut doc: serde_json::Value = serde_json::from_str(bundled(id).unwrap()).unwrap();
        *doc.pointer_mut(pointer).unwrap() = value;
        let changed = note_instrument::compile_value(&doc).unwrap();
        let hand = render(kind, &definition(id), &notes, false, &mut recordings).0;
        let db = null_db(
            &hand,
            &render(kind, &changed, &notes, true, &mut recordings).0,
        );
        eprintln!("sampled negative control ({label}): {db:.1} dB");
        assert!(db > THRESHOLD_DB && db < -40.0, "{label}: {db}");
    }
}
