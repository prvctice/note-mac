//! The player controls: the pad (`pad_x`, `pad_y`), three knobs (`k1`,
//! `k2`, `k3`) and a synth's `glide` a definition declares as macros
//! (`note_instrument::CONTROL_NAMES`), and a track's values for them
//! ([`TrackControls`], kept in the song's sound for the instrument they were
//! set on). A note reads them at its start; a track whose instrument has
//! changed plays the new one at its resting position (its defaults).
use note_core::loop_format::TrackControls;
use note_instrument::{CompiledInstrument, ControlValues};

/// One player control of an instrument, as the Sound panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerControl {
    pub name: String,
    pub label: String,
    pub default: f64,
    pub poles: Option<[String; 2]>,
    pub readout: Option<note_instrument::Readout>,
    /// Where the track has it now.
    pub value: f64,
}

/// An instrument's declared player controls, in `CONTROL_NAMES` order.
pub fn player_controls(compiled: &CompiledInstrument) -> Vec<PlayerControl> {
    note_instrument::CONTROL_NAMES
        .iter()
        .filter_map(|name| compiled.macros().iter().find(|m| m.name == *name && m.is_player_control()))
        .map(|m| PlayerControl {
            name: m.name.clone(),
            label: m.label.clone(),
            default: m.default,
            poles: m.poles.clone(),
            readout: m.readout.clone(),
            value: m.default,
        })
        .collect()
}

/// `compiled`'s controls (definition `id`) with a track's player controls
/// (`own`) on top, when they were set on this instrument.
pub fn controls_on_track(
    id: &str,
    compiled: &CompiledInstrument,
    own: Option<&TrackControls>,
) -> ControlValues {
    let mut controls = compiled.default_controls();
    if let Some(own) = own {
        if own.instrument == id {
            for (name, value) in &own.values {
                // A name the definition no longer declares is ignored.
                let _ = compiled.set_macro(&mut controls, name, *value);
            }
        }
    }
    controls
}

/// A track's player controls (`own`, for whatever instrument they were set
/// on) after a move of some of definition `id`'s (names from
/// `CONTROL_NAMES`, values clamped to 0..1). Refused, with nothing changed,
/// for an instrument without a pad or knobs, a name it does not declare or
/// a value that is not a number.
pub fn moved_controls(
    id: &str,
    compiled: &CompiledInstrument,
    own: Option<&TrackControls>,
    values: &[(String, f64)],
) -> Result<TrackControls, String> {
    let declared = player_controls(compiled);
    if declared.is_empty() {
        return Err(format!("{} has no pad or knobs.", compiled.metadata().name));
    }
    let mut own = match own {
        Some(c) if c.instrument == id => c.clone(),
        _ => TrackControls {
            instrument: id.to_owned(),
            values: Default::default(),
        },
    };
    for (name, value) in values {
        if !declared.iter().any(|c| c.name == *name) {
            return Err(format!(
                "{} has no control called {name}.",
                compiled.metadata().name
            ));
        }
        if !value.is_finite() {
            return Err(format!("{name} is not a number."));
        }
        own.values.insert(name.clone(), value.clamp(0.0, 1.0));
    }
    Ok(own)
}
