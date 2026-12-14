//! A definition's sound settings (attack, release, Tone, room send; the
//! Sound panel's sliders) and the voice parameters a note plays with.
use note_core::music_settings::Sound;
use note_dsp::VoiceParams;
use note_instrument::CompiledInstrument;

/// A definition's starting sound: `current` (the sound playing now) under
/// the definition's own sound defaults (`note_instrument::voice_params`'s
/// rule), as a built-in starts from its catalog defaults. Its Tone is its
/// own: the definition's, else `b = 1` (what `render_phrase` measures),
/// never the previous instrument's knob. A definition may start outside the
/// settings the preferences admit (the Organ's release is 12 ms; it hears a
/// fixed key-off whatever the setting): its setting is the nearest admitted
/// one, so the preferences stay valid while it is selected.
pub fn starting_sound(current: Sound, compiled: Option<&CompiledInstrument>) -> Sound {
    let mut sound = current;
    sound.brightness = 1.0;
    if let Some(defaults) = compiled.and_then(|c| c.sound_defaults()) {
        sound.attack = defaults.attack_ms / 1000.0;
        sound.release = defaults.release_ms / 1000.0;
        sound.brightness = defaults.brightness / note_instrument::BRIGHTNESS_HZ;
        sound.reverb = defaults.reverb;
    }
    sound.admitted()
}

/// The voice parameters a note of a definition plays with: key `midi` at
/// `velocity` from engine time `at`, with `sound`'s attack, release and
/// Tone, at voice `volume` (1, except a backing part's).
pub fn note_params(sound: Sound, midi: f64, velocity: f64, at: f64, volume: f64) -> VoiceParams {
    VoiceParams {
        midi,
        velocity,
        start_time: at,
        release: sound.release,
        brightness: sound.brightness,
        volume,
        attack: sound.attack,
    }
}
