//! Musical rules ported from `src/core/note-normalizer.ts` in production release
//! 0db4816ba06f360c. The browser bridge supplies DOM geometry and keeps rebuild
//! snapshots; this module owns the calculations. No browser or allocator ABI is
//! needed: every export takes and returns numbers.
//!
//! Scale IDs: minor pentatonic 0, major pentatonic 1, natural minor 2, major 3,
//! chromatic 4. Other IDs use minor pentatonic, as the production code does for an
//! unknown scale name. Root settings are integer semitones (0..11 in NOTE).

const MINOR_PENTATONIC: &[f64] = &[0.0, 3.0, 5.0, 7.0, 10.0];
const MAJOR_PENTATONIC: &[f64] = &[0.0, 2.0, 4.0, 7.0, 9.0];
const NATURAL_MINOR: &[f64] = &[0.0, 2.0, 3.0, 5.0, 7.0, 8.0, 10.0];
const MAJOR: &[f64] = &[0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0];
const CHROMATIC: &[f64] = &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0];
const CANVAS_HEADROOM: f64 = 12.0;

fn scale(id: u32) -> &'static [f64] {
    match id {
        1 => MAJOR_PENTATONIC,
        2 => NATURAL_MINOR,
        3 => MAJOR,
        4 => CHROMATIC,
        _ => MINOR_PENTATONIC,
    }
}

// Unlike f64::min/max, JavaScript Math.min/max propagate NaN.
fn clamp(value: f64, low: f64, high: f64) -> f64 {
    if value.is_nan() || low.is_nan() || high.is_nan() {
        f64::NAN
    } else {
        value.max(low).min(high)
    }
}

fn contains(mask: u32, pitch: f64) -> bool {
    let pc = ((pitch % 12.0) + 12.0) % 12.0;
    pc.is_finite() && pc.fract() == 0.0 && mask & (1 << pc as u32) != 0
}

fn white(pitch: f64) -> bool {
    MAJOR.contains(&(pitch % 12.0))
}

#[no_mangle]
pub extern "C" fn note_core_version() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn note_transpose(midi: f64, root: f64) -> f64 {
    clamp(midi + root, 0.0, 127.0)
}

#[no_mangle]
pub extern "C" fn note_scale_len(scale_id: u32) -> u32 {
    scale(scale_id).len() as u32
}

#[no_mangle]
pub extern "C" fn note_scale_pc(scale_id: u32, index: u32, root: f64) -> f64 {
    scale(scale_id)
        .get(index as usize)
        .map_or(f64::NAN, |step| (step + root) % 12.0)
}

/// The scale mask belongs to the most recent rebuild; the root and enabled flag
/// belong to the current settings. Keeping those separate preserves a settings
/// change between rebuilds, including the initially empty scale.
#[no_mangle]
pub extern "C" fn note_quantize(input: f64, root: f64, scale_mask: u32, enabled: u32) -> f64 {
    let midi = note_transpose(input, root);
    if enabled == 0 || scale_mask == 0 {
        return midi;
    }
    for distance in 0..=6 {
        let up = midi + f64::from(distance);
        if up <= 127.0 && contains(scale_mask, up) {
            return up;
        }
        let down = midi - f64::from(distance);
        if down >= 0.0 && contains(scale_mask, down) {
            return down;
        }
    }
    midi
}

fn canvas_notes(
    low: f64,
    high: f64,
    root: f64,
    mask: u32,
    enabled: u32,
) -> impl Iterator<Item = f64> {
    let first = note_transpose(low, root);
    let last = note_transpose(high + CANVAS_HEADROOM, root);
    // Both bounds are MIDI-clamped. This fixed upper bound also makes malformed
    // input terminate without allocating, while retaining fractional fingerings.
    (0..128)
        .map(move |offset| first + f64::from(offset))
        .take_while(move |pitch| *pitch <= last)
        .filter(move |pitch| enabled == 0 || contains(mask, *pitch))
}

#[no_mangle]
pub extern "C" fn note_canvas_len(low: f64, high: f64, root: f64, mask: u32, enabled: u32) -> u32 {
    canvas_notes(low, high, root, mask, enabled).count() as u32
}

#[no_mangle]
pub extern "C" fn note_canvas_at(
    index: u32,
    low: f64,
    high: f64,
    root: f64,
    mask: u32,
    enabled: u32,
) -> f64 {
    canvas_notes(low, high, root, mask, enabled)
        .nth(index as usize)
        .unwrap_or(f64::NAN)
}

#[no_mangle]
pub extern "C" fn note_canvas_index(x: f64, length: u32) -> u32 {
    if length == 0 {
        return 0;
    }
    let last = f64::from(length - 1);
    // Negative indices clamp to zero, so round() also preserves Math.round's
    // upward half-ties here. Adding 0.5 before floor would mis-round numbers
    // immediately below a positive half due to floating-point addition.
    clamp((x * last).round(), 0.0, last) as u32
}

/// A positive rectangle width selects a real visible key; otherwise reconstruct
/// white/black spacing for hidden keys and pitches outside the visible keyboard.
#[no_mangle]
pub extern "C" fn note_position_x(
    midi: f64,
    key_low: f64,
    key_high: f64,
    root: f64,
    viewport_width: f64,
    compact: u32,
    rect_left: f64,
    rect_width: f64,
) -> f64 {
    if rect_width > 0.0 {
        return clamp((rect_left + rect_width / 2.0) / viewport_width, 0.03, 0.97);
    }
    let base = midi - root;
    let mut count = 0_u32;
    let mut lower = 0_u32;
    let mut pitch = key_low;
    while pitch <= key_high {
        if white(pitch) {
            count += 1;
            if pitch < base {
                lower += 1;
            }
        }
        pitch += 1.0;
    }
    let unit = f64::from(lower) + if white(base) { 0.5 } else { 0.0 };
    let margin = if compact != 0 { 28.0 } else { 50.0 };
    clamp(
        (margin + unit / f64::from(count.max(1)) * (viewport_width - margin * 2.0))
            / viewport_width,
        0.03,
        0.97,
    )
}

#[no_mangle]
pub extern "C" fn note_position_y(midi: f64) -> f64 {
    let hash = (midi * 12.9898 + 78.233).sin() * 43758.5453;
    0.34 + (hash - hash.floor()) * 0.30
}

/// Source IDs: keys 0, computer 1, MIDI 2, canvas 3, a11y 4, facade 5,
/// demo 6, loop 7. The bridge supplies the facade's default when omitted.
#[no_mangle]
pub extern "C" fn note_velocity(source: u32, value: f64) -> f64 {
    match source {
        0 => clamp(0.35 + value * 0.65, 0.2, 1.0),
        1 | 4 => 0.7,
        2 => value / 127.0,
        3 => clamp(0.35 + value * 0.6, 0.2, 1.0),
        _ => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(id: u32, root: f64) -> u32 {
        (0..note_scale_len(id)).fold(0, |mask, i| mask | (1 << note_scale_pc(id, i, root) as u32))
    }

    #[test]
    fn quantization_prefers_upward_ties_and_stays_inside_midi() {
        assert_eq!(note_quantize(61.0, 0.0, mask(3, 0.0), 1), 62.0);
        assert_eq!(note_quantize(1.0, 0.0, mask(0, 0.0), 1), 0.0);
        assert_eq!(note_quantize(127.0, 0.0, mask(3, 1.0), 1), 126.0);
        assert_eq!(note_transpose(125.0, 11.0), 127.0);
        assert_eq!(note_transpose(-9.0, 0.0), 0.0);
    }

    #[test]
    fn quantization_uses_the_cached_scale_but_live_root_and_mode() {
        let cached_c_major = mask(3, 0.0);
        assert_eq!(note_quantize(60.0, 1.0, cached_c_major, 1), 62.0);
        assert_eq!(note_quantize(60.0, 1.0, cached_c_major, 0), 61.0);
        assert_eq!(note_quantize(60.0, 1.0, 0, 1), 61.0);
        assert_eq!(note_quantize(60.5, 0.0, cached_c_major, 1), 60.5);
    }

    #[test]
    fn canvas_extends_an_octave_then_snaps_to_scale() {
        assert_eq!(note_canvas_len(48.0, 72.0, 0.0, 0, 0), 37);
        assert_eq!(note_canvas_at(36, 48.0, 72.0, 0.0, 0, 0), 84.0);
        let major = mask(3, 0.0);
        assert_eq!(note_canvas_len(48.0, 72.0, 0.0, major, 1), 22);
        assert_eq!(note_canvas_at(1, 48.0, 72.0, 0.0, major, 1), 50.0);
        assert_eq!(note_canvas_at(21, 48.0, 72.0, 0.0, major, 1), 84.0);
        assert_eq!(note_canvas_len(120.0, 127.0, 11.0, 0, 0), 1);
        assert_eq!(note_canvas_index(-1.0, 37), 0);
        assert_eq!(note_canvas_index(2.0, 37), 36);
        assert_eq!(note_canvas_index(0.25, 3), 1);
        assert_eq!(note_canvas_index(0.499_999_999_999_999_94, 2), 0);
    }

    #[test]
    fn all_roots_and_scales_produce_playable_pitches() {
        for scale_id in 0..=4 {
            for root in 0..12 {
                let root = f64::from(root);
                let pcs = mask(scale_id, root);
                for input in 0..128 {
                    let pitch = note_quantize(f64::from(input), root, pcs, 1);
                    assert!((0.0..=127.0).contains(&pitch));
                    assert!(contains(pcs, pitch));
                }
            }
        }
        assert_eq!(note_scale_pc(99, 1, 0.0), 3.0);
    }

    #[test]
    fn visible_and_hidden_keys_share_the_keyboard_geometry() {
        assert_eq!(
            note_position_x(60.0, 48.0, 72.0, 0.0, 1000.0, 1, 100.0, 40.0),
            0.12
        );
        let c = note_position_x(48.0, 48.0, 72.0, 0.0, 1000.0, 1, 0.0, 0.0);
        let cs = note_position_x(49.0, 48.0, 72.0, 0.0, 1000.0, 1, 0.0, 0.0);
        let d = note_position_x(50.0, 48.0, 72.0, 0.0, 1000.0, 1, 0.0, 0.0);
        assert!((cs - (c + d) / 2.0).abs() < 1e-12);
        assert_eq!(
            note_position_x(49.0, 48.0, 72.0, 1.0, 1000.0, 1, 0.0, 0.0),
            c
        );
        assert_eq!(
            note_position_x(127.0, 48.0, 72.0, 0.0, 1000.0, 1, 0.0, 0.0),
            0.97
        );
        for pitch in 0..128 {
            let y = note_position_y(f64::from(pitch));
            assert!((0.34..0.64).contains(&y));
        }
    }

    #[test]
    fn source_velocities_preserve_the_production_curves() {
        assert_eq!(note_velocity(0, 0.0), 0.35);
        assert_eq!(note_velocity(0, -1.0), 0.2);
        assert_eq!(note_velocity(0, 1.0), 1.0);
        assert_eq!(note_velocity(1, 0.0), 0.7);
        assert_eq!(note_velocity(2, 127.0), 1.0);
        assert_eq!(note_velocity(3, 1.0), 0.95);
        assert_eq!(note_velocity(4, 0.0), 0.7);
        assert_eq!(note_velocity(5, 0.0), 0.0);
        assert_eq!(note_velocity(6, 0.31), 0.31);
        assert!(note_velocity(0, f64::NAN).is_nan());
    }
}
