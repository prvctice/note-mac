//! "Save sound as instrument…" (a track's ⋯ Menu): the track's instrument
//! as it sounds on that track now, written as a new library definition the
//! person names (`crate::saved_instrument::install` writes it; the
//! command is `src-tauri/src/library_files.rs`). The track is not changed.
//!
//! What the track plays is its definition at the track's player controls
//! (the pad and knobs, `super::player_controls`) through either the
//! definition's own chain or, once the track has sound fields of its own,
//! the definition's body and the chosen fields (`build_track_with`): its
//! own attitude or environment section, or a character's, at the track's
//! axes, with the parameters set directly. The saved definition says the
//! same in its own terms:
//!
//! - each macro's `default` is the track's value, so a track on the saved
//!   instrument at rest plays where this track's pad and knobs are;
//! - with no fields of the track's own, the definition's attitude and
//!   environment stay as they are;
//! - with fields, its `attitude` and `environment` become exactly what the
//!   track's chain holds (a field the track does not have is left out: the
//!   track played into the song's environment, and so will the instrument),
//!   each at the track's axes, every directly set parameter written into its
//!   block as a plain number.
//!
//! A Mixer rack is not part of an instrument (it is saved as a chain).
//! The saved definition is compiled here and every directly set value read
//! back from it; anything that would not come out the same is refused
//! rather than saved wrong. Its chains' random processes (tape wow, hiss,
//! a reverb's modulation) are seeded by its id, so a saved instrument with
//! them sounds the same but is not bit for bit the track; without them it is
//! the track to rounding once the track's chain has settled (the track's
//! glides from the instrument's resting values when it starts; the saved
//! instrument starts where the track is: `bounce/save_sound_tests.rs`).
use super::*;
use note_core::loop_format::FieldSound;
use note_instrument::chain::Field;
use serde_json::{json, Value};

/// A track's sound as a library definition ([`Host::saved_sound`]).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSound {
    /// The definition, its `id` and `name` still the instrument's own
    /// (`crate::saved_instrument::install` gives it its own).
    pub definition: Value,
    /// The instrument it was saved from.
    pub from: String,
    /// That instrument's name (what the name field starts from).
    pub from_name: String,
    /// It came from a library folder (its recordings and impulse files
    /// travel with it); `false` for a stock instrument (no files).
    pub library: bool,
}

/// The block of a section's chain that a parameter id names
/// (`attitude.<block>.<name>` or `attitude.<block>.bands.<n>.<name>`):
/// blocks without an `id` are named by their type, `_2` for a second one
/// (the chain builder's rule), and are given that id so the value can be
/// written in.
fn bake(section: &mut Value, field: Field, id: &str, value: f64) -> bool {
    let Some(rest) = id.strip_prefix(field.name()).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let mut parts = rest.split('.');
    let Some(block) = parts.next() else {
        return false;
    };
    let tail: Vec<&str> = parts.collect();
    let Some(chain) = section.get_mut("chain").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut named: Vec<String> = Vec::new();
    for b in chain.iter_mut() {
        let own = match b.get("id").and_then(Value::as_str) {
            Some(id) => id.to_owned(),
            None => {
                let base = b.get("type").and_then(Value::as_str).unwrap_or("block").to_owned();
                let mut id = base.clone();
                let mut n = 2;
                while named.contains(&id) {
                    id = format!("{base}_{n}");
                    n += 1;
                }
                id
            }
        };
        named.push(own.clone());
        if own != block {
            continue;
        }
        if b.get("id").is_none() {
            b["id"] = json!(own);
        }
        match tail.as_slice() {
            [name] => b[*name] = json!(value),
            ["bands", n, name] => {
                let Some(band) = n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| b.get_mut("bands")?.as_array_mut()?.get_mut(n))
                else {
                    return false;
                };
                band[*name] = json!(value);
            }
            _ => return false,
        }
        return true;
    }
    false
}

impl Host {
    /// Track `track`'s instrument as it sounds on that track now, as a
    /// library definition (see the module notes). Refused in a plain
    /// sentence for an audio track, a built-in voice, and a sound that would
    /// not come out the same.
    pub fn saved_sound(&mut self, track: usize) -> Result<SavedSound> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        if track >= TRACKS || self.looping.is_none() {
            return Err("There is no such track.".into());
        }
        let installed = self.track_installation(track)?;
        if installed.kind.is_audio() {
            return Err("An audio track has no instrument to save.".into());
        }
        let super::instrument_host::Choice::Custom(id) = installed.choice.clone() else {
            return Err(
                "This track's instrument can't be saved as one of yours. Choose an instrument from the Sound panel first."
                    .into(),
            );
        };
        let (compiled, source) = self
            .custom
            .set
            .read(|set| set.custom(&id).map(|c| (c.compiled().clone(), c.source().to_owned())))
            .ok_or("This track's instrument is still loading. Try again in a moment.")?;
        let mut definition: Value = serde_json::from_str(&source)
            .map_err(|e| format!("This track's instrument can't be read ({e})."))?;
        let from_name = definition["name"].as_str().unwrap_or(&id).to_owned();
        // The pad and knobs: each macro's default is the track's value.
        let controls = self.controls_on_track(&id, &compiled, track);
        if let Some(macros) = definition.get_mut("macros").and_then(Value::as_array_mut) {
            for m in macros.iter_mut() {
                let Some(name) = m.get("name").and_then(Value::as_str).map(str::to_owned) else {
                    continue;
                };
                if let Some(value) = compiled.macro_value(&controls, &name) {
                    m["default"] = json!(value);
                }
            }
        }
        // The fields, as the track's chain holds them (`build_track_with`).
        let sound = self.sound_fields.song.tracks[track].clone();
        let mut chosen: Vec<(Field, Value, &FieldSound)> = Vec::new();
        for (field, choice) in [
            (Field::Attitude, &sound.attitude),
            (Field::Environment, &sound.environment),
        ] {
            let Some(choice) = choice else { continue };
            let section = if choice.own {
                (choice.character == id)
                    .then(|| definition.get(field.name()).cloned())
                    .flatten()
            } else {
                let c = self.sound_fields.character(&choice.character, field)?;
                Some(super::section(&c.document)?)
            };
            if let Some(section) = section {
                chosen.push((field, section, choice));
            }
        }
        let mut overrides: Vec<(String, f64)> = Vec::new();
        if !chosen.is_empty() {
            for field in [Field::Attitude, Field::Environment] {
                if let Some(o) = definition.as_object_mut() {
                    o.remove(field.name());
                }
            }
            for (field, mut section, choice) in chosen {
                section["axes"] = json!({"x": choice.axes[0], "y": choice.axes[1]});
                for (pid, value) in &choice.parameters {
                    if !bake(&mut section, field, pid, *value) {
                        return Err("This sound has a setting that can't be saved in an instrument yet. Give the field's knobs back, then try again.".into());
                    }
                    overrides.push((pid.clone(), *value));
                }
                definition[field.name()] = section;
            }
        }
        // A copy of the player's own instrument: no maker's mark, in Custom.
        if let Some(o) = definition.as_object_mut() {
            o.remove("origin");
        }
        definition["description"] = json!(format!("Saved from {from_name}."));
        // It compiles, and every value set directly reads back the same.
        let saved = note_instrument::compile(&definition.to_string())
            .map_err(|e| format!("This sound can't be saved as an instrument: {e}."))?;
        if !overrides.is_empty() {
            let chain = saved
                .chain()
                .ok_or("This sound can't be saved as an instrument: its fields went missing.")?;
            let inputs = chain.default_inputs();
            for (pid, value) in &overrides {
                let read = chain
                    .parameter(pid)
                    .map(|p| p.evaluate(f64::from(self.rate), &inputs));
                if read.is_none_or(|v| (v - value).abs() > 1e-9 * value.abs().max(1.0)) {
                    return Err("This sound has a setting that can't be saved in an instrument yet. Give the field's knobs back, then try again.".into());
                }
            }
        }
        let library = note_instrument::suite(&id).is_none() && note_instrument::signature(&id).is_none();
        Ok(SavedSound {
            definition,
            from: id,
            from_name,
            library,
        })
    }
}
