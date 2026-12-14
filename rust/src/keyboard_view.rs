//! Portable on-screen keyboard layout. The host projects these descriptors to
//! accessible DOM or native widgets, and supplies the existing pitch normalizer.
//! No clock, transposition, quantization, number-to-string rounding or UI handles
//! belong to this model. White-note metadata comes from the shared pitch module.
use std::cell::RefCell;
use std::collections::BTreeMap;

pub const OCTAVE_MIN: f64 = 24.0;
pub const OCTAVE_MAX: f64 = 60.0;
pub const ONE_OCTAVE_BELOW: f64 = 700.0;
pub const SPOKEN: [&str; 12] = [
    "C", "C sharp", "D", "D sharp", "E", "F", "F sharp", "G", "G sharp", "A", "A sharp", "B",
];

pub fn pitch_class(pitch: f64) -> f64 {
    ((pitch % 12.0) + 12.0) % 12.0
}

fn is_white(pitch: f64) -> bool {
    let pc = pitch_class(pitch);
    (0..crate::pitch::note_scale_len(3)).any(|i| crate::pitch::note_scale_pc(3, i, 0.0) == pc)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    White,
    Black,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyGeometry {
    pub midi: f64,
    pub kind: KeyKind,
    /// Percent of the keyboard's width, before the host applies its CSS gutter.
    pub left: f64,
    pub width: f64,
    pub octave_label: bool,
    pub first: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyboardLayout {
    pub low: f64,
    pub high: f64,
    pub down_disabled: bool,
    pub up_disabled: bool,
    // White keys followed by black keys is the established stacking/DOM order.
    keys: Vec<KeyGeometry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    NonProgressingRange,
}

impl KeyboardLayout {
    pub fn new(low: f64, viewport_width: f64) -> Result<Self, LayoutError> {
        let high = low
            + if viewport_width < ONE_OCTAVE_BELOW {
                12.0
            } else {
                24.0
            };
        let mut pitches = Vec::with_capacity(25);
        let mut pitch = low;
        while pitch <= high {
            // Invalid values that made the old UI loop forever fail explicitly;
            // NaN retains the original empty layout and normalizer range.
            if pitches.len() == 25 || pitch + 1.0 <= pitch {
                return Err(LayoutError::NonProgressingRange);
            }
            pitches.push(pitch);
            pitch += 1.0;
        }
        let whites: Vec<_> = pitches.iter().copied().filter(|p| is_white(*p)).collect();
        let count = whites.len() as f64;
        let mut keys = Vec::with_capacity(pitches.len());
        for (index, midi) in whites.iter().copied().enumerate() {
            keys.push(KeyGeometry {
                midi,
                kind: KeyKind::White,
                left: (index as f64 / count) * 100.0,
                width: (1.0 / count) * 100.0,
                octave_label: pitch_class(midi) == 0.0,
                first: midi == low,
            });
        }
        for midi in pitches.into_iter().filter(|p| !is_white(*p)) {
            let lower_white = whites.iter().filter(|w| **w < midi).count() as f64 - 1.0;
            let white_width = 100.0 / count;
            let centre = (lower_white + 1.0) * white_width;
            let width = white_width * 0.62;
            keys.push(KeyGeometry {
                midi,
                kind: KeyKind::Black,
                left: centre - width / 2.0,
                width,
                octave_label: false,
                first: midi == low,
            });
        }
        Ok(Self {
            low,
            high,
            down_disabled: low <= OCTAVE_MIN,
            up_disabled: low >= OCTAVE_MAX,
            keys,
        })
    }

    pub fn keys(&self) -> &[KeyGeometry] {
        &self.keys
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpokenNote {
    pub pitch_name: Option<&'static str>,
    pub octave: f64,
}

impl SpokenNote {
    pub fn new(pitch: f64) -> Self {
        let pc = pitch_class(pitch);
        Self {
            pitch_name: if pc.is_finite() && pc.fract() == 0.0 {
                SPOKEN.get(pc as usize).copied()
            } else {
                None
            },
            octave: (pitch / 12.0).floor() - 1.0,
        }
    }
}

pub fn shift_octave(base: f64, delta: f64) -> f64 {
    let next = base + delta * 12.0;
    if next.is_nan() {
        next
    } else {
        next.clamp(OCTAVE_MIN, OCTAVE_MAX)
    }
}

/// The normalizer's membership operation remains a host callback; no scale or
/// quantization table is copied into the keyboard view.
pub fn scale_dim(locked: bool, membership_index: f64) -> bool {
    locked && membership_index == -1.0
}

/// The browser retains toFixed(2), avoiding a second decimal-rounding policy.
pub fn pressed_level(velocity: f64) -> f64 {
    if velocity.is_nan() {
        velocity
    } else if velocity <= 0.0 {
        0.0
    } else {
        velocity.min(1.0)
    }
}

#[derive(Default)]
struct Registry {
    next: u32,
    layouts: BTreeMap<u32, KeyboardLayout>,
}
impl Registry {
    fn insert(&mut self, layout: KeyboardLayout) -> u32 {
        let Some(id) = self.next.checked_add(1) else {
            return 0;
        };
        self.next = id;
        self.layouts.insert(id, layout);
        id
    }
}
thread_local! { static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default()); }

#[no_mangle]
pub extern "C" fn note_keyboard_view_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_limit(index: u32) -> f64 {
    [OCTAVE_MIN, OCTAVE_MAX, ONE_OCTAVE_BELOW]
        .get(index as usize)
        .copied()
        .unwrap_or(f64::NAN)
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_new(low: f64, width: f64) -> u32 {
    KeyboardLayout::new(low, width)
        .map_or(0, |layout| REGISTRY.with(|r| r.borrow_mut().insert(layout)))
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().layouts.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_live() -> u32 {
    REGISTRY.with(|r| r.borrow().layouts.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_layout(id: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .layouts
            .get(&id)
            .map_or(f64::NAN, |layout| match field {
                0 => layout.high,
                1 => f64::from(u8::from(layout.down_disabled)),
                2 => f64::from(u8::from(layout.up_disabled)),
                3 => layout.keys.len() as f64,
                _ => f64::NAN,
            })
    })
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_key(id: u32, index: u32, field: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .layouts
            .get(&id)
            .and_then(|layout| layout.keys.get(index as usize))
            .map_or(f64::NAN, |key| match field {
                0 => key.midi,
                1 => f64::from(u8::from(key.kind == KeyKind::Black)),
                2 => key.left,
                3 => key.width,
                4 => f64::from(u8::from(key.octave_label)),
                5 => f64::from(u8::from(key.first)),
                _ => f64::NAN,
            })
    })
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_pc(pitch: f64) -> f64 {
    pitch_class(pitch)
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_octave(pitch: f64) -> f64 {
    SpokenNote::new(pitch).octave
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_spoken(index: u32, byte: u32) -> u32 {
    SPOKEN
        .get(index as usize)
        .and_then(|name| name.as_bytes().get(byte as usize))
        .map_or(0, |b| u32::from(*b))
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_shift(base: f64, delta: f64) -> f64 {
    shift_octave(base, delta)
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_dim(locked: u32, index: f64) -> u32 {
    u32::from(scale_dim(locked != 0, index))
}
#[no_mangle]
pub extern "C" fn note_keyboard_view_level(velocity: f64) -> f64 {
    pressed_level(velocity)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_layout_has_exact_geometry_and_stacking() {
        let layout = KeyboardLayout::new(48.0, 1000.0).unwrap();
        assert_eq!(layout.high, 72.0);
        assert_eq!(layout.keys.len(), 25);
        assert_eq!(
            layout.keys[..15].iter().filter(|k| k.octave_label).count(),
            3
        );
        assert!(layout.keys[..15].iter().all(|k| k.kind == KeyKind::White));
        assert!(layout.keys[15..].iter().all(|k| k.kind == KeyKind::Black));
        assert_eq!(layout.keys[0].width, (1.0 / 15.0) * 100.0);
        assert_eq!(
            layout.keys[15].left,
            100.0 / 15.0 - (100.0 / 15.0 * 0.62) / 2.0
        );
        assert_eq!(layout.keys.iter().filter(|k| k.first).count(), 1);
    }
    #[test]
    fn compact_boundary_and_unusual_bases_preserve_descriptors() {
        assert_eq!(KeyboardLayout::new(48.0, 699.999).unwrap().keys.len(), 13);
        assert_eq!(KeyboardLayout::new(48.0, 700.0).unwrap().keys.len(), 25);
        let sharp = KeyboardLayout::new(49.0, 400.0).unwrap();
        assert_eq!(
            sharp.keys.iter().find(|k| k.first).unwrap().kind,
            KeyKind::Black
        );
        let fractional = KeyboardLayout::new(48.5, 400.0).unwrap();
        assert_eq!(fractional.keys.len(), 13);
        assert!(fractional
            .keys
            .iter()
            .all(|k| k.kind == KeyKind::Black && k.left.is_nan() && k.width.is_infinite()));
        assert!(KeyboardLayout::new(f64::NAN, 400.0)
            .unwrap()
            .keys
            .is_empty());
        assert_eq!(
            KeyboardLayout::new(f64::INFINITY, 400.0),
            Err(LayoutError::NonProgressingRange)
        );
        assert_eq!(
            KeyboardLayout::new(1e20, 400.0),
            Err(LayoutError::NonProgressingRange)
        );
    }
    #[test]
    fn shift_spoken_names_and_glow_use_shared_rules() {
        assert_eq!(shift_octave(60.0, 1.0), 60.0);
        assert_eq!(shift_octave(36.0, -1.0), 24.0);
        assert_eq!(shift_octave(48.0, 0.5), 54.0);
        assert!(shift_octave(48.0, f64::NAN).is_nan());
        assert_eq!(
            SpokenNote::new(61.0),
            SpokenNote {
                pitch_name: Some("C sharp"),
                octave: 4.0
            }
        );
        assert_eq!(
            SpokenNote::new(-1.0),
            SpokenNote {
                pitch_name: Some("B"),
                octave: -2.0
            }
        );
        assert_eq!(SpokenNote::new(61.5).pitch_name, None);
        assert_eq!(pressed_level(-0.0).to_bits(), 0.0_f64.to_bits());
        assert_eq!(pressed_level(f64::INFINITY), 1.0);
        assert!(pressed_level(f64::NAN).is_nan());
        assert!(!scale_dim(false, -1.0));
        assert!(scale_dim(true, -1.0));
        assert!(!scale_dim(true, f64::NAN));
    }
    #[test]
    fn independent_layouts_and_exhaustion_never_reuse_handles() {
        let mut registry = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        let id = registry.insert(KeyboardLayout::new(24.0, 400.0).unwrap());
        assert_eq!(id, u32::MAX);
        assert_eq!(
            registry.insert(KeyboardLayout::new(60.0, 900.0).unwrap()),
            0
        );
        registry.layouts.remove(&id);
        assert_eq!(
            registry.insert(KeyboardLayout::new(60.0, 900.0).unwrap()),
            0
        );
    }
}
