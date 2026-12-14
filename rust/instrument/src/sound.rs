//! Which standard sound controls (attack, release, brightness) a note of a
//! definition plays with. One rule for every host: the live audition and
//! the offline `render_phrase` start their notes from the same function.
use crate::compile::CompiledInstrument;
use note_dsp::VoiceParams;

/// The unit of `VoiceParams::brightness`: a brightness in Hz (a
/// definition's sound defaults, the app's settings) over this.
pub const BRIGHTNESS_HZ: f64 = 8500.0;

/// Standard sound controls a request sets explicitly, in voice units:
/// seconds, and brightness over [`BRIGHTNESS_HZ`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundOverrides {
    pub attack: Option<f64>,
    pub release: Option<f64>,
    pub brightness: Option<f64>,
}

/// The voice parameters a note of `compiled` plays with. Each standard
/// control is the explicit override, else the definition's sound default
/// (`controls.defaults`), else `base`'s: the host's sound (the app's current
/// settings live, its defaults offline). Pitch, velocity, onset and volume
/// are `base`'s. This is how the app starts a sound it has no saved tuning
/// for.
pub fn voice_params(
    compiled: &CompiledInstrument,
    base: VoiceParams,
    overrides: SoundOverrides,
) -> VoiceParams {
    let defaults = compiled.sound_defaults();
    VoiceParams {
        attack: overrides
            .attack
            .unwrap_or(defaults.map_or(base.attack, |d| d.attack_ms / 1000.0)),
        release: overrides
            .release
            .unwrap_or(defaults.map_or(base.release, |d| d.release_ms / 1000.0)),
        brightness: overrides
            .brightness
            .unwrap_or(defaults.map_or(base.brightness, |d| d.brightness / BRIGHTNESS_HZ)),
        ..base
    }
}
