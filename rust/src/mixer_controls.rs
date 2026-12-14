//! NOTE's mixer gestures and taper. Hosts supply logical pointer coordinates,
//! focus/capture, key names and wheel units; musical values stay in the model.
use crate::mixer::Key;
pub const METER_HZ: u32 = 20;
pub fn meter_position(db: f64) -> f64 {
    if db.is_finite() {
        level_position(db.min(6.0)) / 1000.0
    } else {
        0.0
    }
}
const UNITY: f64 = 750.0;
const DETENT: f64 = 12.0;
const CAP: f64 = 12.0;
fn round_js(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 || value.abs() >= 4503599627370496.0 {
        return value;
    }
    if (-0.5..0.0).contains(&value) {
        -0.0
    } else {
        (value + 0.5).floor()
    }
}
pub fn level_position(db: f64) -> f64 {
    if db.is_nan() || db <= -60.0 {
        0.0
    } else if db >= 0.0 {
        UNITY + db.min(6.0) / 6.0 * (1000.0 - UNITY)
    } else {
        UNITY - UNITY * (db / -60.0).sqrt()
    }
}
pub fn level_at(raw: f64) -> f64 {
    let p = raw.clamp(0.0, 1000.0);
    if (p - UNITY).abs() <= DETENT {
        0.0
    } else if p >= UNITY {
        (p - UNITY) / (1000.0 - UNITY) * 6.0
    } else {
        -60.0 * ((UNITY - p) / UNITY).powi(2)
    }
}
pub fn knob_value(start: f64, dx: f64, dy: f64, min: f64, max: f64, step: f64, fine: bool) -> f64 {
    if start.is_nan() || min.is_nan() || max.is_nan() {
        return f64::NAN;
    }
    let dx = if dx.is_nan() { 0.0 } else { dx };
    let dy = if dy.is_nan() { 0.0 } else { dy };
    let raw = start + (dx - dy) * (max - min) / if fine { 1600.0 } else { 160.0 };
    if raw.is_nan() {
        return raw;
    }
    let raw = raw.min(max).max(min);
    let snapped = if step == 0.0 || step.is_nan() {
        raw
    } else {
        min + round_js((raw - min) / step) * step
    };
    snapped.min(max).max(min)
}
#[derive(Clone, Copy, Debug)]
struct Drag {
    pointer: u64,
    y: f64,
    raw: f64,
    start: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Fader {
    db: f64,
    drag: Option<Drag>,
}
impl Fader {
    pub fn value(&self) -> f64 {
        self.db
    }
    pub fn position(&self) -> f64 {
        level_position(self.db)
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn sync(&mut self, db: f64) {
        if db.is_finite() {
            self.db = db.clamp(-60.0, 6.0);
        }
    }
    pub fn commit(&mut self, db: f64) -> Option<f64> {
        let db = if db.is_finite() {
            db.clamp(-60.0, 6.0)
        } else if db > 0.0 {
            6.0
        } else {
            -60.0
        };
        let next = round_js(db * 10.0) / 10.0;
        if next == self.db {
            None
        } else {
            self.db = next;
            Some(next)
        }
    }
    pub fn begin(&mut self, pointer: u64, y: f64, bottom: f64, height: f64) -> Option<f64> {
        if self.drag.is_some() || !y.is_finite() || !bottom.is_finite() || !height.is_finite() {
            return None;
        }
        let travel = (height - CAP).max(1.0);
        let pos = self.position();
        let centre = bottom - CAP / 2.0 - pos / 1000.0 * travel;
        self.drag = Some(Drag {
            pointer,
            y,
            raw: pos,
            start: self.db,
        });
        if (y - centre).abs() <= CAP / 2.0 + 4.0 {
            return None;
        }
        let raw = (bottom - CAP / 2.0 - y) / travel * 1000.0;
        self.drag.as_mut().unwrap().raw = raw;
        self.commit(level_at(raw))
    }
    pub fn motion(&mut self, pointer: u64, y: f64, height: f64, fine: bool) -> Option<f64> {
        let drag = self.drag.as_mut()?;
        if drag.pointer != pointer || !y.is_finite() || !height.is_finite() {
            return None;
        }
        drag.raw = (drag.raw
            - (y - drag.y) / (height - CAP).max(1.0) * 1000.0 * if fine { 0.1 } else { 1.0 })
        .clamp(-40.0, 1040.0);
        drag.y = y;
        let raw = drag.raw;
        self.commit(level_at(raw))
    }
    pub fn end(&mut self, pointer: u64) {
        if self.drag.is_some_and(|d| d.pointer == pointer) {
            self.drag = None;
        }
    }
    pub fn cancel(&mut self) -> Option<f64> {
        let drag = self.drag.take()?;
        self.commit(drag.start)
    }
    pub fn wheel(&mut self, delta_y: f64, line_mode: bool, fine: bool) -> Option<f64> {
        if !delta_y.is_finite() {
            return None;
        }
        self.commit(level_at(
            self.position()
                - delta_y * if line_mode { 16.0 } else { 1.0 } * if fine { 0.1 } else { 0.8 },
        ))
    }
    pub fn key(&mut self, key: &str) -> (bool, Option<f64>) {
        let next = match key {
            "ArrowUp" | "ArrowRight" => self.db + 0.5,
            "ArrowDown" | "ArrowLeft" => self.db - 0.5,
            "PageUp" => self.db + 3.0,
            "PageDown" => self.db - 3.0,
            "Home" => 6.0,
            "End" => -60.0,
            "0" => 0.0,
            "Escape" if self.dragging() => return (true, self.cancel()),
            _ => return (false, None),
        };
        (true, self.commit(next))
    }
}
pub fn knob_spec(key: Key) -> (f64, f64, f64) {
    let (min, max) = key.range();
    (min, max, if key == Key::Pan { 0.01 } else { 0.5 })
}
pub fn pan_label(value: f64) -> String {
    if value.abs() < 0.005 {
        "C".into()
    } else {
        format!(
            "{}{:.0}",
            if value < 0.0 { "L" } else { "R" },
            round_js(value.abs() * 100.0)
        )
    }
}
/// The monitor Level's floor: the control's travel is even in decibels
/// from here (just above its bottom, which is off) to 0 dB at the top
/// (gain staging, 2026-11-12).
pub const MONITOR_LEVEL_FLOOR_DB: f64 = -40.0;
/// The monitor gain (the `volume` setting, linear 0..1, saved as it always
/// was) at Level control position `position` (0..1): off at 0, then
/// [`MONITOR_LEVEL_FLOOR_DB`] to 0 dB. The website's and the desktop's
/// Level (`src/ui/sound-controls.ts` `levelGain`) and the native window's.
pub fn monitor_level_gain(position: f64) -> f64 {
    if position > 0.0 {
        10f64.powf(MONITOR_LEVEL_FLOOR_DB * (1.0 - position.min(1.0)) / 20.0)
    } else {
        0.0
    }
}
/// Where monitor gain `gain` sits on the Level control (0..1): a saved
/// value keeps its loudness (0.71 sits at -3 dB, the old default 0.85 at
/// -1.4 dB); only its place on the control changes.
pub fn monitor_level_position(gain: f64) -> f64 {
    if gain > 0.0 {
        (1.0 - 20.0 * gain.log10() / MONITOR_LEVEL_FLOOR_DB).clamp(0.0, 1.0)
    } else {
        0.0
    }
}
/// Monitor gain `gain` as the Level's readout prints it: "Off", or
/// decibels (whole ones within 0.05 dB), with a true minus.
pub fn monitor_level_text(gain: f64) -> String {
    if !(gain > 0.0) {
        return "Off".into();
    }
    let db = round_js(20.0 * gain.log10() * 10.0) / 10.0;
    let text = if (db - db.round()).abs() < 0.05 {
        format!("{}", db.round().abs())
    } else {
        format!("{:.1}", db.abs())
    };
    if db < 0.0 {
        format!("\u{2212}{text} dB")
    } else {
        format!("{text} dB")
    }
}
/// A typed Level as a control position: decibels ("-6", "-6 dB", with a
/// true minus too; above 0 dB is 0 dB), "off", or a percent of the gain
/// ("50%", what the readout used to print). None when it is none of those.
pub fn monitor_level_parse(text: &str) -> Option<f64> {
    let text = text.trim().to_ascii_lowercase().replace('\u{2212}', "-");
    if text == "off" {
        return Some(0.0);
    }
    let (number, percent) = if let Some(n) = text.strip_suffix('%') {
        (n.trim(), true)
    } else if let Some(n) = text.strip_suffix("db") {
        (n.trim(), false)
    } else {
        (text.as_str(), false)
    };
    if number.is_empty()
        || number
            .chars()
            .any(|c| !c.is_ascii_digit() && !matches!(c, '.' | '+' | '-'))
    {
        return None;
    }
    let value = number.parse::<f64>().ok().filter(|v| v.is_finite())?;
    Some(if percent {
        monitor_level_position(value / 100.0)
    } else {
        monitor_level_position(10f64.powf(value.min(0.0) / 20.0))
    })
}
#[cfg(test)]
mod monitor_level_tests {
    use super::*;
    #[test]
    fn the_monitor_level_is_even_in_decibels_and_keeps_saved_gains() {
        assert_eq!(monitor_level_gain(0.0), 0.0);
        assert_eq!(monitor_level_gain(1.0), 1.0);
        assert!((20.0 * monitor_level_gain(0.5).log10() + 20.0).abs() < 1e-9);
        assert!((20.0 * monitor_level_gain(0.025).log10() + 39.0).abs() < 1e-9);
        // Saved gains keep their loudness: a round trip through the control.
        for gain in [0.71, 0.85, 0.4, 1.0, 0.05] {
            assert!((monitor_level_gain(monitor_level_position(gain)) - gain).abs() < 1e-12, "{gain}");
        }
        assert!((monitor_level_position(0.71) - (1.0 - 2.974_4 / 40.0)).abs() < 1e-4);
        assert_eq!(monitor_level_text(1.0), "0 dB");
        assert_eq!(monitor_level_text(0.71), "\u{2212}3 dB");
        assert_eq!(monitor_level_text(0.85), "\u{2212}1.4 dB");
        assert_eq!(monitor_level_text(0.0), "Off");
        assert_eq!(monitor_level_parse("-6"), Some(monitor_level_position(10f64.powf(-0.3))));
        assert_eq!(monitor_level_parse("\u{2212}6 dB"), monitor_level_parse("-6"));
        assert_eq!(monitor_level_parse("off"), Some(0.0));
        assert_eq!(monitor_level_parse("+3"), Some(1.0));
        assert_eq!(monitor_level_parse("50%"), Some(monitor_level_position(0.5)));
        assert_eq!(monitor_level_parse("loud"), None);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cap_grab_has_no_jump_track_press_jumps_and_escape_restores() {
        let mut f = Fader::default();
        let bottom = 220.0;
        let height = 180.0;
        let centre = bottom - CAP / 2.0 - f.position() / 1000.0 * (height - CAP);
        assert_eq!(f.begin(1, centre + 3.0, bottom, height), None);
        assert!(f.motion(2, centre - 30.0, height, false).is_none());
        assert_eq!(f.motion(1, centre - 27.0, height, false), Some(4.3));
        assert_eq!(f.key("Escape"), (true, Some(0.0)));
        assert!(!f.dragging());
        assert_eq!(f.begin(2, bottom - CAP / 2.0, bottom, height), Some(-60.0));
        f.end(1);
        assert!(f.dragging());
        f.end(2);
        assert!(!f.dragging());
    }
    #[test]
    fn fine_motion_accumulates_before_rounding_and_keyboard_and_wheel_keep_the_taper() {
        let mut f = Fader::default();
        f.sync(-12.0);
        let centre = 200.0 - CAP / 2.0 - f.position() / 1000.0 * 168.0;
        f.begin(7, centre, 200.0, 180.0);
        for n in 1..=100 {
            f.motion(7, centre - n as f64 * 0.1, 180.0, true);
        }
        assert!(f.value() > -12.0 && f.value() < -10.0);
        f.end(7);
        assert_eq!(f.key("Home"), (true, Some(6.0)));
        assert_eq!(f.key("PageDown"), (true, Some(3.0)));
        assert_eq!(f.key("End"), (true, Some(-60.0)));
        assert_eq!(f.key("0"), (true, Some(0.0)));
        assert_eq!(f.wheel(10000.0, false, false), Some(-60.0));
        assert_eq!(knob_value(0.0, 40.0, 0.0, -12.0, 12.0, 0.5, false), 6.0);
        assert_eq!(knob_value(0.0, 40.0, 0.0, -12.0, 12.0, 0.5, true), 0.5);
        assert_eq!(pan_label(-0.3), "L30");
        assert_eq!(pan_label(0.0), "C");
    }
}

/// Mixer readouts use one decimal and the website's positive-half rounding on
/// the exact binary number (multiplying by ten first changes values like 0.15).
pub fn db_label(db: f64) -> String {
    if db.is_nan() || db <= -60.0 {
        return "−∞".into();
    }
    let value = db.abs();
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 2047) as i32 - 1023 - 52;
    let mantissa =
        u128::from((bits & ((1u64 << 52) - 1)) | if value == 0.0 { 0 } else { 1u64 << 52 }) * 10;
    let rounded = if exponent >= 0 {
        mantissa << exponent.min(64)
    } else {
        let shift = (-exponent) as u32;
        if shift >= 128 {
            0
        } else {
            let whole = mantissa >> shift;
            let remainder = mantissa - (whole << shift);
            whole + u128::from(remainder >= (1u128 << (shift - 1)))
        }
    };
    format!(
        "{}{}.{}",
        if db > 0.0 {
            "+"
        } else if db < 0.0 {
            "−"
        } else {
            ""
        },
        rounded / 10,
        rounded % 10
    )
}
fn number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0.0);
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return u128::from_str_radix(digits, radix).ok().map(|n| n as f64);
        }
    }
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}
pub fn parse_value(key: Key, text: &str) -> Option<f64> {
    if key == Key::Pan {
        let text = text.trim().to_uppercase();
        if text == "C" || text == "0" {
            return Some(0.0);
        }
        if text.starts_with(['L', 'R']) {
            let digits = text[1..].trim_start();
            let parts = digits.split('.').collect::<Vec<_>>();
            if parts.len() > 2
                || parts
                    .iter()
                    .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
            {
                return None;
            }
            let value = number(digits)?.min(100.0) / 100.0;
            return Some(if text.starts_with('L') { -value } else { value });
        }
        let value = number(&text)?;
        return Some(
            (if value.abs() > 1.0 {
                value / 100.0
            } else {
                value
            })
            .clamp(-1.0, 1.0),
        );
    }
    let text = text.trim().replacen('−', "-", 1);
    let mut text = text.as_str();
    if text.to_ascii_lowercase().ends_with("db") {
        text = text[..text.len() - 2].trim_end();
    }
    if ["inf", "-inf", "∞", "-∞"]
        .iter()
        .any(|off| text.eq_ignore_ascii_case(off))
    {
        return Some(-60.0);
    }
    number(text)
}

#[cfg(test)]
mod readout_tests {
    use super::*;
    #[test]
    fn readout_rounding_and_text_entry_match_mixer_units() {
        for (value, label) in [
            (0.0, "0.0"),
            (-0.0, "0.0"),
            (0.15, "+0.1"),
            (0.25, "+0.3"),
            (-0.25, "−0.3"),
            (-60.0, "−∞"),
        ] {
            assert_eq!(db_label(value), label);
        }
        for (text, value) in [
            ("−∞ dB", -60.0),
            ("-inf", -60.0),
            (" +3.5dB ", 3.5),
            ("", 0.0),
            ("0x10", 16.0),
        ] {
            assert_eq!(parse_value(Key::Level, text), Some(value));
        }
        for (text, value) in [
            ("C", 0.0),
            ("L35", -0.35),
            ("R 120", 1.0),
            ("35", 0.35),
            ("-0.5", -0.5),
        ] {
            assert_eq!(parse_value(Key::Pan, text), Some(value));
        }
        for text in ["L-30", "R1e2", "L.5", "R30.", "Infinity"] {
            assert_eq!(parse_value(Key::Pan, text), None);
        }
    }
}
