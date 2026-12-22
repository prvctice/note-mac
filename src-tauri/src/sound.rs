//! Sound fields between the wire and the native host: actions in, the
//! addressed chain's description back, and the published state.
use note_desktop_protocol::sound as wire;
use note_native_audio::control::sound::{
    Field, SoundAction, SoundSnapshot, SoundTarget, SoundView, AXIS_NAMES,
};

fn field(f: wire::SoundField) -> Field {
    match f {
        wire::SoundField::Attitude => Field::Attitude,
        wire::SoundField::Environment => Field::Environment,
    }
}
fn wire_field(f: Field) -> wire::SoundField {
    match f {
        Field::Attitude => wire::SoundField::Attitude,
        Field::Environment => wire::SoundField::Environment,
    }
}
fn target(track: Option<u8>) -> Result<SoundTarget, String> {
    match track {
        None => Ok(SoundTarget::Song),
        Some(t) if usize::from(t) < note_core::config::TRACK_COUNT => {
            Ok(SoundTarget::Track(usize::from(t)))
        }
        Some(_) => Err("There is no such track.".into()),
    }
}
fn id(id: String) -> Result<String, String> {
    note_core::loop_format::valid_parameter_id(&id)
        .then_some(id)
        .ok_or_else(|| "Invalid parameter.".into())
}
/// Check a wire action before it reaches the music thread.
pub fn action(action: wire::SoundAction) -> Result<SoundAction, String> {
    Ok(match action {
        wire::SoundAction::Choose {
            track,
            field: f,
            character,
        } => {
            if character
                .as_ref()
                .is_some_and(|c| !note_core::loop_format::valid_character_id(c))
            {
                return Err("Invalid character.".into());
            }
            SoundAction::Choose {
                target: target(track)?,
                field: field(f),
                character,
            }
        }
        wire::SoundAction::Own { track, field: f } => SoundAction::Own {
            target: target(Some(track))?,
            field: field(f),
        },
        wire::SoundAction::Axes {
            track,
            field: f,
            x,
            y,
        } if x.is_finite() && y.is_finite() => SoundAction::Axes {
            target: target(track)?,
            field: field(f),
            x,
            y,
        },
        wire::SoundAction::Set {
            track,
            id: i,
            value,
        } if value.is_finite() => SoundAction::Set {
            target: target(track)?,
            id: id(i)?,
            value,
        },
        wire::SoundAction::Reset {
            track,
            id: i,
            field: f,
        } => SoundAction::Reset {
            target: target(track)?,
            id: i.map(id).transpose()?,
            field: f.map(field),
        },
        wire::SoundAction::Describe { track } => SoundAction::Describe {
            target: target(track)?,
        },
        wire::SoundAction::LetGo { track, gesture } => SoundAction::LetGo {
            target: target(Some(track))?,
            gesture,
        },
        wire::SoundAction::Controls {
            track,
            values,
            gesture,
        } if values.len() <= note_core::loop_format::MAX_TRACK_CONTROLS
            && values.values().all(|v| v.is_finite()) =>
        {
            if !values
                .keys()
                .all(|n| note_instrument::CONTROL_NAMES.contains(&n.as_str()))
            {
                return Err("Invalid control.".into());
            }
            let target = target(Some(track))?;
            let values = values.into_iter().collect();
            match gesture {
                Some(gesture) => SoundAction::Drag {
                    target,
                    values,
                    gesture,
                },
                None => SoundAction::Controls { target, values },
            }
        }
        _ => return Err("Invalid sound action.".into()),
    })
}
fn track(target: SoundTarget) -> Option<u8> {
    match target {
        SoundTarget::Track(t) => u8::try_from(t).ok(),
        SoundTarget::Song => None,
    }
}
pub fn description(view: SoundView) -> wire::SoundDescription {
    wire::SoundDescription {
        track: track(view.target),
        revision: view.revision,
        layout: view.layout,
        fields: view
            .fields
            .into_iter()
            .map(|f| wire::SoundFieldView {
                field: wire_field(f.field),
                character: f.character,
                name: f.name,
                description: f.description,
                words: f.words,
                axes: f.axes,
                home: f.home,
            })
            .collect(),
        parameters: view
            .parameters
            .into_iter()
            .map(|p| wire::SoundParameter {
                field: wire_field(p.state.field),
                block: p.state.block_id,
                block_type: p.state.block_type.into(),
                band: p.state.band,
                name: p.state.name.into(),
                unit: p.state.unit.into(),
                min: p.state.min,
                max: p.state.max,
                default: p.state.default,
                value: p.state.value,
                field_value: p.field_value,
                mapped: p.state.mapped,
                overridden: p.state.overridden,
                id: p.state.id,
            })
            .collect(),
    }
}
fn poles(f: Field) -> [String; 4] {
    let names = AXIS_NAMES.iter().find(|(n, _)| *n == f).unwrap().1;
    // The house writes words in sentence case ("Close", "Far"), never lowercase-only.
    let sentence = |w: &str| {
        let w = w.trim();
        let mut chars = w.chars();
        chars
            .next()
            .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
    };
    let split = |axis: &str| {
        let mut words = axis.split('↔').map(sentence);
        [
            words.next().unwrap_or_default(),
            words.next().unwrap_or_default(),
        ]
    };
    let [x0, x1] = split(names[0]);
    let [y0, y1] = split(names[1]);
    [x0, x1, y0, y1]
}
pub fn state(s: &SoundSnapshot) -> wire::SoundState {
    wire::SoundState {
        revision: s.revision,
        characters: s
            .characters
            .iter()
            .map(|c| wire::SoundCharacter {
                id: c.id.clone(),
                field: wire_field(c.field),
                name: c.name.clone(),
                description: c.description.clone(),
                words: c.words.clone(),
                axes: c.axes,
                builtin: c.builtin,
            })
            .collect(),
        song: s.song.environment.clone(),
        tracks: s.song.tracks.clone(),
        layouts: s.layouts.to_vec(),
        song_layout: s.song_layout,
        notice: s.notice.clone(),
        moving: if s.moving.iter().all(std::collections::BTreeMap::is_empty) {
            Vec::new()
        } else {
            s.moving.clone()
        },
        poles: wire::SoundPoles {
            attitude: poles(Field::Attitude),
            environment: poles(Field::Environment),
        },
        instrument_fields: s
            .instrument_fields
            .iter()
            .map(|f| wire::InstrumentFields {
                instrument: f.instrument.clone(),
                attitude: f.attitude,
                environment: f.environment,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn wire_actions_are_checked_before_the_music_thread() {
        let read = |v: serde_json::Value| {
            serde_json::from_value::<wire::SoundAction>(v)
                .map_err(|e| e.to_string())
                .and_then(action)
        };
        assert_eq!(
            read(json!({"kind":"axes","track":1,"field":"attitude","x":0.2,"y":0.9})).unwrap(),
            SoundAction::Axes {
                target: SoundTarget::Track(1),
                field: Field::Attitude,
                x: 0.2,
                y: 0.9
            }
        );
        assert_eq!(
            read(
                json!({"kind":"choose","track":null,"field":"environment","character":"big-hall"})
            )
            .unwrap(),
            SoundAction::Choose {
                target: SoundTarget::Song,
                field: Field::Environment,
                character: Some("big-hall".into())
            }
        );
        assert!(read(json!({"kind":"axes","track":9,"field":"attitude","x":0,"y":0})).is_err());
        assert!(read(json!({"kind":"set","track":0,"id":"../x","value":1})).is_err());
        assert!(
            read(json!({"kind":"choose","track":0,"field":"attitude","character":"Big Hall"}))
                .is_err()
        );
        assert!(read(json!({"kind":"reset","track":0,"extra":1})).is_err());
        assert!(read(json!({"kind":"reset","track":0})).is_ok());
        assert_eq!(
            read(json!({"kind":"own","track":2,"field":"attitude"})).unwrap(),
            SoundAction::Own {
                target: SoundTarget::Track(2),
                field: Field::Attitude
            }
        );
        assert!(read(json!({"kind":"own","track":null,"field":"attitude"})).is_err());
        assert_eq!(
            poles(Field::Environment),
            ["Close", "Far", "Small", "Vast"].map(String::from)
        );
    }
}
