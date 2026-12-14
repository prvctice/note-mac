//! Shared parity helpers: bundled definitions, notes and the null measure.
#![allow(dead_code)]
pub mod host;
pub mod schema;
use note_dsp::{instrument::Instrument, Route, VoiceParams};
use note_instrument::{bundled, compile, CompiledInstrument, Family};

/// Parity renders run at 48 kHz.
pub const RATE: f64 = 48000.0;
/// A render passes when it nulls below this depth (bit-exact is expected).
pub const THRESHOLD_DB: f64 = -90.0;

pub fn definition(id: &str) -> CompiledInstrument {
    compile(bundled(id).unwrap()).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The bus the hand-written kind with this definition's id plays on (its
/// code); other ids take their family's built-in, as the hand-written
/// engine routed them. The tests compare against that engine, so they keep
/// its routing.
pub fn on(def: &CompiledInstrument) -> Route {
    let kind = Instrument::from_id(def.id()).unwrap_or(match def.family() {
        // No hand-written kit: drums play on the first bus.
        Family::Modal | Family::Percussion => Instrument::Glass,
        Family::Sampled | Family::Resonator => Instrument::Piano,
        Family::Tonewheel => Instrument::Organ,
        Family::Tine => Instrument::Rhodes,
        Family::Strings => Instrument::Ice,
    });
    Route {
        destination: 0,
        bus: kind.into(),
    }
}
/// A keyed (tonewheel) start's route: a cabinet voice routes to its cabinet.
pub fn keyed(def: &CompiledInstrument, key: note_instrument::KeyContext) -> Route {
    Route {
        destination: key.destination.unwrap_or(0),
        ..on(def)
    }
}
/// The hand-written kind's route (destination 0, its bus).
pub fn kind_route(kind: Instrument) -> Route {
    Route {
        destination: 0,
        bus: kind.into(),
    }
}
/// The Organ's bus id.
pub const ORGAN_BUS: usize = 6;

/// One played note: start parameters and when the key is let go.
#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub params: VoiceParams,
    pub release_at: f64,
}

/// Null depth in dB: RMS of the difference relative to the reference RMS.
/// Negative infinity is a bit-exact match.
pub fn null_db(reference: &[f32], other: &[f32]) -> f64 {
    assert_eq!(reference.len(), other.len());
    let (mut signal, mut residue) = (0.0f64, 0.0f64);
    for (a, b) in reference.iter().zip(other) {
        signal += (*a as f64).powi(2);
        residue += (*a as f64 - *b as f64).powi(2);
    }
    assert!(signal > 0.0, "reference render is silent");
    if residue == 0.0 {
        f64::NEG_INFINITY
    } else {
        10.0 * (residue / signal).log10()
    }
}
