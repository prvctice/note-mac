# The Mixer on the web

The web player has the Mixer as the Mac app does: the rail's Mixer key, the panel docked, a strip for each track the song uses, the Drums strip (while the song has drums) and Master, with level, pan, the three EQ knobs, Reverb (every strip but Master), Mute and Solo, Reset, live meters and the display's live spectrum, all changing what is heard and following the song (tracks added, removed and renamed, each track's instrument, the armed track). Effects racks are the Mac app's: each strip's rack shows empty, and its Add key and saved-chain picker open "NOTE on the web".

Nothing is saved automatically. The mix starts flat on every visit; a [song file](WEB-SAVE.md) you save or open carries it, and racks in an opened song survive the round trip.

## How it runs

Control runs on the page's thread and rendering in the AudioWorklet, as for [the timeline](WEB-TIMELINE.md).

```text
the Mixer panel (mixer-panel.ts, the desktop's)   rust-mixer.ts -> desktop/audio.ts sendMixer: {type:'mixer', strip, key, value}
                                                  {type:'spectrum', strip}, {type:'metering', enabled}
  src/web/host.js                 controlMessage (mixer, spectrum, metering)
  rust/src/web_control.rs         WebControl: song_control::mixer_message (the shell's admission), mixer::strip_change
                                  (the desktop host's set_mixer), MixerState kept; strips follow their tracks
                                  (song_control::TrackPlaces, the desktop host's follow_track_moves)
       ops: Strip {strip, key, value}      one control (key: its place in mixer::KEYS)
            Strips {strips}                every strip at once (tracks moved)
            Spectrum {strip}               the strip the display analyzes (spectrum_message)
       lanes: mixer                        the strips as the desktop's preferences carry them
  src/web/engine-session.js       note_suite_strip / _stage_strip + _strips / _spectrum
  rust/web-session                WebSession::set_strip (note_audio_render::strip_control), send_strips (strip_values),
                                  set_spectrum (spectrum_request); the renderer's meter publication into the state:
                                  every strip, the drums' strip, the spectrum (spectrum_band)
  host.js                         desktop_meters: strips, drums, spectrum; music.preferences.mixer from the lane

- **Track strips' Mute and Solo** are the looper's (the Tracks band's), as on the desktop.
- **The Drums strip** (level, pan, Mute, Solo) is the drum machine's own, written by drum edits (`setStrip`) and sent to the engine as `Op::Drums` ([drums](WEB-DRUMS.md)).
- **Metering** always runs on the web; the page's `metering` message is admitted and changes nothing.
- **Preferences**: the desktop publishes its mixer in `music.preferences` and the page projects it into its settings. The web host publishes the control's strips there, and at `initialize` drops the page's own saved `mixer`.

## Reverb

Each track sends its own amount into one shared room (`Strip::reverb` in `rust/src/mixer.rs`; `Mixer::set_room_send` in `rust/dsp/src/mixer.rs`). Both hosts send it as `MixerControl::Room`; on the web it is `Strip {key: 5}`, the `reverb`/`reverbAdded` of a staged strip, and the drums' `reverb` on `Op::Drums`. Every instrument on the web brings its own room, so a track sends into the song's only what was set on its strip.

## Rules shared by both hosts

| Rule | Where |
|---|---|
| The `mixer` message's admission (a strip up to the master, a number, a key name; the refusal words) | `note_core::song_control::mixer_message` |
| The `spectrum` message (a strip up to the master, else none) | `song_control::spectrum_message` |
| A strip control: refused (no strip, NaN, the master's pan), unchanged, or the change (clamped) | `note_core::mixer::strip_change`, `MixerState::keep` |
| The control the renderer takes (level as linear gain; the field) | `note_audio_render::strip_control` |
| Every strip as the renderer takes it | `note_audio_render::strip_parameters` / `strip_values` |
| Strips (and on the desktop audio inputs) follow their tracks when one leaves from the middle; a left track's kept aside (64) for its undo | `song_control::TrackPlaces` (`follow`, `settle`), generic over what a place keeps |
| The spectrum strip request | `note_audio_render::spectrum_request` |
| A spectrum band as the page is told it (none at or under the floor) | `note_audio_render::spectrum_band` |

Stayed in the desktop host: the acknowledgment handling of a whole configuration (refused values put back with a notice), its event log, the mix saved with each song, and audio inputs.

## Proof

`rust/native-audio/tests/web_session_parity.rs` drives the desktop through what `src-tauri` runs (`mixer_message`, then `set_mixer`; `set_spectrum`; `set_metering`) and the web through `WebControl::message` and the ops applied to `WebSession`.

| Test | What | Result |
|---|---|---|
| `a_song_with_drums_mixed_while_it_plays_and_stopped_sounds_and_meters_as_on_the_desktop` | a four-track song with a groove: faders (one to off and back), pans, EQ on a track and the master, the drums' strip, mutes and solos, moved while playing and stopped; the spectrum moved | audio bit-identical; the meter publication (every strip, the drums, the spectrum) equal at every block |
| `strips_follow_their_tracks_as_on_the_desktop` | a track removed from the middle, undo, redo | the strips equal after every message |
| `mixer_refusals_are_the_desktops` | the master's pan, a strip past the master, an unknown key, a value that is not a number | refused on both with the same words |

`rust/web-session/tests/allocations.rs` `mixer_strips_meters_and_spectrum_allocate_nothing` runs 6,000 quanta of a four-track song and a groove with strip controls, whole configurations, drum-strip moves, spectrum moves and state reads, with **0 allocations**.

## Speed

`tests/web/engine-speed.mjs --skip=30` (steady state, 10 s). The `:mixer` flag puts the Mixer in use: the spectrum on the master and a fader or knob moved every 12 quanta. Budget 2.67 ms per quantum; load 3–11 on an Apple silicon Mac.

| case | engine | voices | mean | median | p99 | over budget |
|---|---|---|---|---|---|---|
| nothing playing | without the Mixer | 0 | 0.10 | 0.10 | 0.15 | 0 % |
| nothing playing | with | 0 | 0.10 | 0.10 | 0.13 | 0 % |
| nothing playing + Mixer in use | with | 0 | 0.10 | 0.10 | 0.13 | 0 % |
| dense mix | without | 50 | 1.99 | 1.98 | 2.23 | 0.1 % |
| dense mix | with | 50 | 2.03 | 2.01 | 2.41 | 0.6 % |
| dense mix + Mixer in use | with | 50 | 2.00 | 1.98 | 2.26 | 0.4 % |
| dense mix + drums | without | 59 | 2.15 | 2.14 | 2.41 | 0 % |
| dense mix + drums | with | 59 | 2.16 | 2.14 | 2.46 | 0.4 % |
| dense mix + drums + Mixer in use | with | 59 | 2.18 | 2.16 | 2.52 | 0.2 % |

The Mixer moves the steady-state cost by about **0.02 ms a quantum** (the spectrum's analysis and the strips' glides), inside run-to-run noise.

## Differences from the desktop

- **No effects**: no units, no saved chains, no effects library.
- **No pop-out Mixer** (`popOut` is off on the web).
- **A whole configuration's refusal is not handled**: on the web the strips only come from clamped state, so a refusal does not happen in practice.
- **Removing a track**: the strips follow exactly as on the desktop, but the parity test does not compare the sound there, because the places after the removed track change instrument. With notes ringing the meters differed in the last digits; removed in silence, the output differed at −169 dBFS (inaudible).

## Low cut and readings

Every strip, the Drums and Master too, has Low cut (`Strip::low_cut`), a 12 dB per octave high-pass, off until turned up; the web engine runs the same one. The loudness and peak readings on Master are the Mac app's alone.
