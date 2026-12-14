//! The pinned golden renders of `rust/dsp/tests/*_golden.rs`, produced by
//! engines prepared and started from the compiled built-in definitions, the
//! way the app's hosts start them (`note_instrument::Builtins`). The
//! scenarios, host behavior and pinned hashes are the golden suites' own
//! (`rust/dsp/tests/golden/`); only preparation and voice start differ.
#[path = "../../dsp/tests/golden/organ.rs"]
mod organ;
#[path = "../../dsp/tests/golden/piano.rs"]
mod piano;
#[path = "../../dsp/tests/golden/rhodes_ice.rs"]
mod rhodes_ice;

use note_dsp::instrument::Instrument;
use note_instrument::builtins::{self, Builtins, Start};
use note_instrument::KeyContext;

fn instruments() -> Builtins {
    Builtins::compile().unwrap()
}

#[test]
fn compiled_piano_and_felt_render_the_pinned_bits() {
    let b = instruments();
    let mut hashes = Vec::new();
    for rate in [48000.0, 44100.0] {
        for instrument in [Instrument::Piano, Instrument::Felt] {
            let samples = piano::render_with(rate, |engine, id, params, pending| {
                let start = if pending {
                    Start::Pending
                } else {
                    Start::Ready
                };
                b.start(engine, id, instrument, params, start, 0).unwrap()
            });
            hashes.push(piano::fnv(&samples));
        }
    }
    assert_eq!(hashes, piano::PINNED);
}

#[test]
fn compiled_rhodes_and_ice_render_the_pinned_bits() {
    let b = instruments();
    let mut hashes = Vec::new();
    for rate in [48000.0, 44100.0] {
        for instrument in [Instrument::Rhodes, Instrument::Ice] {
            let def = b.get(instrument);
            let samples = rhodes_ice::render_with(
                instrument,
                rate,
                |engine| {
                    let uniforms = rhodes_ice::uniforms(rate);
                    let noise = &uniforms[..def.noise_frames(rate)];
                    def.prepare(engine, noise).unwrap()
                },
                |engine, id, params| {
                    b.start(engine, id, instrument, params, Start::Ready, 0)
                        .unwrap()
                },
            );
            hashes.push(rhodes_ice::fnv(&samples));
        }
    }
    assert_eq!(hashes, rhodes_ice::PINNED);
}

#[test]
fn compiled_organ_renders_the_pinned_bits() {
    let b = instruments();
    let def = b.get(Instrument::Organ);
    let bus = builtins::bus(Instrument::Organ);
    let hashes = organ::hashes(
        &mut |engine, id, params, options, cabinet| match cabinet {
            Some(destination) => b
                .start(
                    engine,
                    id,
                    Instrument::Organ,
                    params,
                    Start::Organ(options),
                    destination,
                )
                .unwrap(),
            // A dry voice: the same note-start decisions, no cabinet.
            None => def
                .start_keyed(
                    engine,
                    id,
                    params,
                    b.registration(options.registration),
                    KeyContext {
                        first_key: options.percussion,
                        trigger: None,
                        destination: None,
                    },
                    builtins::route(Instrument::Organ, 0),
                )
                .unwrap(),
        },
        &|engine| def.prepare_organ(engine, 2, bus).unwrap(),
    );
    let hashes: Vec<u64> = hashes.iter().map(|(_, _, hash)| *hash).collect();
    assert_eq!(hashes, organ::PINNED);
}
