//! Shared names and chord recognition for music UI. This is the single authored
//! root/scale/chord catalog; browser exports are installed from this data. Pitch
//! normalization remains in `pitch`, and number spelling reuses the existing
//! session formatter. Native callers need no browser values or object bridge.
use serde::Serialize;
use std::{cell::RefCell, collections::BTreeMap};

pub const ROOT_NAMES: [&str; 12] = [
    "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
];
pub const SCALE_LABELS: [(&str, &str); 5] = [
    ("minorPentatonic", "Min pent"),
    ("majorPentatonic", "Maj pent"),
    ("naturalMinor", "Minor"),
    ("major", "Major"),
    ("chromatic", "Chrom"),
];
pub const KEY_SCALE_NAMES: [(&str, &str); 5] = [
    ("minorPentatonic", "min pent"),
    ("majorPentatonic", "maj pent"),
    ("naturalMinor", "minor"),
    ("major", "major"),
    ("chromatic", ""),
];
pub const SCALE_KEY_MODE: [(&str, &str); 4] = [
    ("major", "major"),
    ("majorPentatonic", "major"),
    ("naturalMinor", "minor"),
    ("minorPentatonic", "minor"),
];
pub const CHORD_SHAPES: [(&[f64], &str); 22] = [
    (&[0.0, 4.0, 7.0], ""),
    (&[0.0, 3.0, 7.0], "m"),
    (&[0.0, 3.0, 6.0], "dim"),
    (&[0.0, 4.0, 8.0], "aug"),
    (&[0.0, 5.0, 7.0], "sus4"),
    (&[0.0, 2.0, 7.0], "sus2"),
    (&[0.0, 4.0, 10.0], "7"),
    (&[0.0, 3.0, 10.0], "m7"),
    (&[0.0, 4.0, 11.0], "maj7"),
    (&[0.0, 4.0, 7.0, 10.0], "7"),
    (&[0.0, 4.0, 7.0, 11.0], "maj7"),
    (&[0.0, 3.0, 7.0, 10.0], "m7"),
    (&[0.0, 3.0, 7.0, 11.0], "mMaj7"),
    (&[0.0, 3.0, 6.0, 10.0], "m7♭5"),
    (&[0.0, 3.0, 6.0, 9.0], "dim7"),
    (&[0.0, 4.0, 7.0, 9.0], "6"),
    (&[0.0, 3.0, 7.0, 9.0], "m6"),
    (&[0.0, 2.0, 4.0, 7.0], "add9"),
    (&[0.0, 2.0, 3.0, 7.0], "madd9"),
    (&[0.0, 2.0, 4.0, 7.0, 10.0], "9"),
    (&[0.0, 2.0, 4.0, 7.0, 11.0], "maj9"),
    (&[0.0, 2.0, 3.0, 7.0, 10.0], "m9"),
];

pub fn pitch_class(note: f64) -> f64 {
    ((note % 12.0) + 12.0) % 12.0
}
fn root_name(root: f64) -> Option<&'static str> {
    if root.is_finite() && root.fract() == 0.0 {
        ROOT_NAMES.get(root as usize).copied()
    } else {
        None
    }
}

/// Invalid/fractional pitch classes produced JavaScript NaN in the old note
/// helper (undefined + octave), rather than the text "undefined4".
pub fn note_name(note: f64) -> Option<String> {
    root_name(pitch_class(note)).map(|root| {
        format!(
            "{root}{}",
            crate::session::number_text((note / 12.0).floor() - 1.0)
        )
    })
}
pub fn key_name(root: f64, scale_mode: bool, scale: &str) -> String {
    let suffix = if scale_mode {
        KEY_SCALE_NAMES
            .iter()
            .find(|(name, _)| *name == scale)
            .map_or("", |(_, value)| *value)
    } else {
        ""
    };
    let root = if root == 0.0 || root.is_nan() {
        0.0
    } else {
        root
    };
    let base = root_name(pitch_class(root)).unwrap_or("undefined");
    if suffix.is_empty() {
        base.into()
    } else {
        format!("{base} {suffix}")
    }
}
/// Browser catalog access/coercion is observable. The host supplies its captured
/// suffix after those effects; the same native naming rule owns composition.
pub fn key_name_with_suffix(root: f64, suffix: &[u16]) -> Vec<u16> {
    let root = if root == 0.0 || root.is_nan() {
        0.0
    } else {
        root
    };
    let mut name: Vec<u16> = root_name(pitch_class(root))
        .unwrap_or("undefined")
        .encode_utf16()
        .collect();
    if !suffix.is_empty() {
        name.push(32);
        name.extend_from_slice(suffix);
    }
    name
}

fn minimum(notes: &[f64]) -> f64 {
    notes.iter().copied().fold(f64::INFINITY, |min, note| {
        if min.is_nan() || note.is_nan() {
            f64::NAN
        } else {
            min.min(note)
        }
    })
}
pub fn chord_name(notes: &[f64]) -> Option<String> {
    chord_name_with_bass(notes, notes)
}
/// A normal array supplies the same notes twice. The split preserves browser
/// spread iteration followed by its separately looked-up forEach callback.
pub fn chord_name_with_bass(bass_notes: &[f64], notes: &[f64]) -> Option<String> {
    let bass = pitch_class(minimum(bass_notes));
    let mut pcs = Vec::new();
    for note in notes {
        let pc = pitch_class(*note);
        if !pcs.contains(&pc) {
            pcs.push(pc);
        }
    }
    if pcs.len() < 3 {
        return None;
    }
    // No authored shape contains a non-finite interval. This also preserves
    // the original NaN/indexOf distinction without sorting an invalid order.
    if pcs.iter().any(|pc| !pc.is_finite()) {
        return None;
    }
    let mut best: Option<(f64, &str, usize)> = None;
    for root in &pcs {
        let mut intervals: Vec<_> = pcs.iter().map(|pc| pitch_class(pc - root)).collect();
        intervals.sort_by(f64::total_cmp);
        for (rank, (shape, suffix)) in CHORD_SHAPES.iter().enumerate() {
            if *shape != intervals {
                continue;
            }
            if *root == bass {
                return Some(format!(
                    "{}{suffix}",
                    root_name(*root).unwrap_or("undefined")
                ));
            }
            if best.is_none_or(|(_, _, previous_rank)| rank < previous_rank) {
                best = Some((*root, suffix, rank));
            }
            break;
        }
    }
    best.map(|(root, suffix, _)| {
        format!(
            "{}{suffix}/{}",
            root_name(root).unwrap_or("undefined"),
            root_name(bass).unwrap_or("undefined")
        )
    })
}

/// Insertion order is strike order. One or two notes use the last pitch; three
/// or more prefer the chord, with the same last-pitch fallback.
pub fn sounding_name(notes: &[f64]) -> Option<String> {
    let Some(last) = notes.last() else {
        return Some(String::new());
    };
    if notes.len() >= 3 {
        if let Some(name) = chord_name(notes) {
            return Some(name);
        }
    }
    note_name(*last)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    roots: &'static [&'static str],
    scale_labels: &'static [(&'static str, &'static str)],
    key_scales: &'static [(&'static str, &'static str)],
    key_modes: &'static [(&'static str, &'static str)],
    chords: &'static [(&'static [f64], &'static str)],
}
enum Output {
    Text(Vec<u16>),
    Null,
    InvalidNumber,
}
struct Request {
    kind: u32,
    value: f64,
    bass: Vec<f64>,
    notes: Vec<f64>,
    text: Vec<u16>,
    output: Output,
}
#[derive(Default)]
struct Registry {
    next: u32,
    requests: BTreeMap<u32, Request>,
}
thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }

#[no_mangle]
pub extern "C" fn note_music_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_music_chord_needed(length: f64) -> u32 {
    u32::from(length >= 3.0 || length.is_nan())
}
#[no_mangle]
pub extern "C" fn note_music_new(kind: u32, value: f64) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.next.checked_add(1) else {
            return 0;
        };
        r.next = id;
        r.requests.insert(
            id,
            Request {
                kind,
                value,
                bass: Vec::new(),
                notes: Vec::new(),
                text: Vec::new(),
                output: Output::Null,
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_music_push(id: u32, lane: u32, value: f64) {
    REGISTRY.with(|r| {
        if let Some(request) = r.borrow_mut().requests.get_mut(&id) {
            match lane {
                0 => request.bass.push(value),
                1 => request.notes.push(value),
                2 => request.text.push(value as u16),
                _ => {}
            }
        }
    });
}
#[no_mangle]
pub extern "C" fn note_music_finish(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(request) = r.requests.get_mut(&id) else {
            return 0;
        };
        request.output = match request.kind {
            0 => note_name(request.value).map_or(Output::InvalidNumber, |name| {
                Output::Text(name.encode_utf16().collect())
            }),
            1 => Output::Text(key_name_with_suffix(request.value, &request.text)),
            2 => chord_name_with_bass(&request.bass, &request.notes).map_or(Output::Null, |name| {
                Output::Text(name.encode_utf16().collect())
            }),
            3 => sounding_name(&request.notes).map_or(Output::InvalidNumber, |name| {
                Output::Text(name.encode_utf16().collect())
            }),
            4 => Output::Text(
                serde_json::to_string(&Catalog {
                    roots: &ROOT_NAMES,
                    scale_labels: &SCALE_LABELS,
                    key_scales: &KEY_SCALE_NAMES,
                    key_modes: &SCALE_KEY_MODE,
                    chords: &CHORD_SHAPES,
                })
                .unwrap()
                .encode_utf16()
                .collect(),
            ),
            // The chords of a key (Chords mode's key labels): the root, then
            // lane 1 holds minor (0/1) and the extension bits.
            5 => Output::Text(
                crate::chords::key_chords_json(
                    request.value.clamp(0.0, 11.0) as u8,
                    request.notes.first().is_some_and(|m| *m != 0.0),
                    request.notes.get(1).map_or(0, |e| e.clamp(0.0, 15.0) as u8),
                )
                .encode_utf16()
                .collect(),
            ),
            // Play → Chords' screen: the settings' JSON in the text lane, the tempo as the value.
            6 => Output::Text(
                crate::chords::preview_json(&String::from_utf16_lossy(&request.text), request.value)
                    .encode_utf16()
                    .collect(),
            ),
            _ => return 0,
        };
        match request.output {
            Output::Text(_) => 1,
            Output::Null => 2,
            Output::InvalidNumber => 3,
        }
    })
}
#[no_mangle]
pub extern "C" fn note_music_length(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow().requests.get(&id).map_or(0, |request| {
            if let Output::Text(text) = &request.output {
                text.len() as u32
            } else {
                0
            }
        })
    })
}
#[no_mangle]
pub extern "C" fn note_music_unit(id: u32, index: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow().requests.get(&id).map_or(0, |request| {
            if let Output::Text(text) = &request.output {
                text.get(index as usize).map_or(0, |u| u32::from(*u))
            } else {
                0
            }
        })
    })
}
#[no_mangle]
pub extern "C" fn note_music_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().requests.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_music_live() -> u32 {
    REGISTRY.with(|r| r.borrow().requests.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_root_normalization_are_shared() {
        assert_eq!(note_name(61.0).as_deref(), Some("C♯4"));
        assert_eq!(note_name(-1.0).as_deref(), Some("B-2"));
        assert_eq!(note_name(60.5), None);
        assert_eq!(key_name(9.0, true, "minorPentatonic"), "A min pent");
        assert_eq!(key_name(14.0, true, "chromatic"), "D");
        assert_eq!(key_name(f64::NAN, false, "major"), "C");
    }
    #[test]
    fn inversions_and_shape_ranking_match_the_music_readout() {
        for (notes, name) in [
            (vec![60.0, 64.0, 67.0], "C"),
            (vec![64.0, 67.0, 72.0], "C/E"),
            (vec![62.0, 67.0, 72.0], "Gsus4/D"),
            (vec![60.0, 62.0, 67.0], "Csus2"),
            (vec![60.0, 63.0, 66.0, 69.0], "Cdim7"),
            (vec![60.0, 64.0, 67.0, 71.0, 74.0], "Cmaj9"),
        ] {
            assert_eq!(chord_name(&notes).as_deref(), Some(name));
        }
        assert_eq!(chord_name(&[60.0, 72.0, 84.0]), None);
        assert_eq!(chord_name(&[60.0, f64::NAN, 67.0]), None);
        assert_eq!(
            chord_name(&[60.5, 64.5, 67.5]).as_deref(),
            Some("undefined")
        );
    }
    #[test]
    fn sounding_name_follows_strike_order_and_last_pitch_fallback() {
        assert_eq!(sounding_name(&[]).as_deref(), Some(""));
        assert_eq!(sounding_name(&[64.0, 60.0]).as_deref(), Some("C4"));
        assert_eq!(sounding_name(&[60.0, 64.0, 67.0]).as_deref(), Some("C"));
        assert_eq!(sounding_name(&[60.0, 61.0, 62.0]).as_deref(), Some("D4"));
    }
}
