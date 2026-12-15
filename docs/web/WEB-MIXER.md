# The Mixer on the web

The [current web player](WEB-SAVE.md) can save and reopen song files.
The implementation notes below describe the first browser mixer, before file support.

The web build has the Mixer as the desktop app has it: the rail's Mixer
key, the panel docked, a strip for each track the song uses, the Drums
strip (while the song has drums) and Master, with level, pan, the three
EQ knobs, Mute and Solo, Reset, live meters and the display's live
spectrum, all changing what is heard and following the song (tracks added,
removed and renamed, each track's instrument, the armed track). The
effects racks are the desktop app's: each strip's rack shows where the app
shows it, empty, and its Add key and saved-chain picker open "NOTE on the
web". Nothing is saved on the web: the mix starts flat on every visit and
lives with the open page. Branch `web/engine`, after cfd9d635.

## How it runs

The desktop's topology (WEB-TIMELINE.md): control on the page's thread,
rendering in the AudioWorklet.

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
```

- **Track strips' Mute and Solo** are the looper's (the Tracks band's), as
  on the desktop; already shared. **The Drums strip** (level, pan, Mute,
  Solo) is the drum machine's own, written by drum edits (`setStrip`) and
  sent to the engine as `Op::Drums` (WEB-DRUMS.md); its Mute and Solo are
  the looper's rule. Both already ran on the web; only the Mixer was hidden.
- **Metering** always runs on the web (the session asks for meters from
  its start, as it did before this stage); the page's `metering` message
  is admitted and changes nothing.
- **Preferences**: the desktop publishes its mixer in `music.preferences`
  and the page projects it into its settings. The web host publishes the
  control's strips there; at `initialize` it drops the page's own saved
  `mixer` (localStorage), so every visit starts flat.

## What moved to shared code (one copy, both hosts)

Stage (a), commit 84710913: moves, not rewrites; the desktop calls them.

| Rule | Was | Now |
|---|---|---|
| The `mixer` message's admission (a strip up to the master, a number, a key name; the refusal words) | `src-tauri` `translate` | `note_core::song_control::mixer_message` |
| The `spectrum` message (a strip up to the master, else none) | `translate` | `song_control::spectrum_message` |
| A strip control: refused (no strip, NaN, the master's pan), unchanged, or the change (clamped) | `Host::set_mixer` | `note_core::mixer::strip_change`, `MixerState::keep` |
| The control the renderer takes (level as linear gain; the field) | `Host::set_mixer` | `note_audio_render::strip_control` |
| Every strip as the renderer takes it | `mixer_host::parameters` and a copy in `follow_track_moves` | `note_audio_render::strip_parameters` / `strip_values` |
| Strips (and on the desktop audio inputs) follow their tracks when one leaves from the middle; a left track's kept aside (64) for its undo | `Host::follow_track_moves` | `song_control::TrackPlaces` (`follow`, `settle`), generic over what a place keeps |
| The spectrum strip request | `Host::set_spectrum` | `note_audio_render::spectrum_request` |
| A spectrum band as the page is told it (none at or under the floor) | `src-tauri` `delivery.rs` | `note_audio_render::spectrum_band` |

Stayed in the hosts: the desktop's acknowledgment handling of a whole
configuration (`strips_answered`: a refused before-start preparation
glides; refused values put back with a notice; on the web the strips only
ever come from clamped state and never as a preparation), its event log,
its song-mix bookkeeping (`edit_song_mix`, saving the mix with a song:
nothing is saved on the web), audio inputs.

## Proof

Output in `$NOTE_SCRATCH/tmp-ui-build/web-mixer/` (`before/`,
`stage-a/`, `after/`: `render_hashes.txt`, `test-*.txt`, `results-*.txt`,
`counts.txt`; `speed/`; `wasm-before/`, `wasm/`).

| Check | Result |
|---|---|
| `render_hashes` | **152 of 152 identical**, sha256 `7ff891bb…57a3fe`, before, after stage (a) and at the end |
| note-core | before 514 pass; after: the same + 4 new (`mixer_messages_are_admitted_…`, `a_strip_control_is_refused_kept_or_changed_…`, `track_places_carry_their_settings_…`, `the_mixer_keeps_its_strips_…`) |
| audio-control, sound-core | the same sets (28, 5), at the end |
| src-tauri | 102 pass, the same set, after stage (a) (the later stages changed no desktop code) |
| native-audio | before 474 pass, 1 fail, 12 ignored; after stage (a) the identical set (the one failure the known `bounce::tests::every_stock_kit_groove_sits_with_the_stock_piano`); after stage (b) `web_session_parity` alone: 20 pass (17 + 3 new). The whole crate was **not** re-run at the end (stopped: the internal disk fell under 13 GB); no Rust changed after stage (b) |
| web-session | before 19 pass, 1 ignored; after + 1 (`mixer_strips_meters_and_spectrum_allocate_nothing`) |
| `tests/web/web-control.mjs` (pure Node) | pass, with a Mixer section |
| `npm run check` | pass (290 files) |

### Web equals desktop (`rust/native-audio/tests/web_session_parity.rs`)

The desktop through what `src-tauri` runs (`mixer_message`, then
`edit_song_mix(set_mixer)`; `set_spectrum`; `set_metering`), the web
through `WebControl::message` and the ops applied to `WebSession`.

| Test | What | Result |
|---|---|---|
| `a_song_with_drums_mixed_while_it_plays_and_stopped_sounds_and_meters_as_on_the_desktop` | the four-track song (Piano, Electric piano, Organ, Bass) with a Basement groove, 1,500 blocks: track faders (one to off and back), pans (one clamped), EQ on a track and the master (one clamped), the master's fader, the drums' strip's level, pan, Solo and Mute, tracks muted and soloed, moved while playing and while stopped; the spectrum on a track, the master, none, a track | **bit-identical** (peak −2.5 dBFS); the meter publication (every strip, the drums, the spectrum) **equal at every block**; the strips equal after every message; checked that the moves were heard (Track 4 off reads −∞ on its strip, back after) |
| `strips_follow_their_tracks_as_on_the_desktop` | each strip set apart, Track 2 removed from the middle, undo, removed again, undo, redo | the strips equal after every message; Tracks 3 and 4 took their strips up, the new last track its default, the master stayed |
| `mixer_refusals_are_the_desktops` | the master's pan, a strip past the master, an unknown key, a value that is not a number | refused on both with the same words; nothing changed |
| the 17 earlier tests | unchanged | pass |

### Nothing allocated on the audio thread

`rust/web-session/tests/allocations.rs`
`mixer_strips_meters_and_spectrum_allocate_nothing`: 6,000 quanta of a
four-track song and a groove; a strip control every 3 quanta (every key on
every strip), every strip at once every 50, the drums' strip moved every
20, the spectrum moved between strips every 200, the meters read into the
state every 16. **0 allocations** in 2,000 strip controls, 120 whole
configurations, 300 drums-strip moves, 30 spectrum moves, 375 state reads,
6,000 pulls and 6,000 services. (The drums' strip used to allocate its
kit's id on every move: `set_drums` now keeps it when the kit is the same.)

## Speed

`tests/web/engine-speed.mjs --skip=30` (steady state, 10 s), the play
build's engine. New flag `:mixer`: the Mixer in use (the spectrum on the
master, a fader or knob moved every 12 quanta across every strip).
Budget 2.67 ms per quantum. The first pair was taken with load 3–5, the
recheck with load 5–11 (`speed/load.txt`).

| case | engine | voices | mean | median | p99 | over budget |
|---|---|---|---|---|---|---|
| nothing playing | before (cfd9d635) | 0 | 0.10 | 0.10 | 0.15 | 0 % |
| nothing playing | after | 0 | 0.10 | 0.10 | 0.13 | 0 % |
| nothing playing + Mixer in use | after | 0 | 0.10 | 0.10 | 0.13 | 0 % |
| dense mix | before | 50 | 1.99 | 1.98 | 2.23 | 0.1 % |
| dense mix | after | 50 | 2.03 | 2.01 | 2.41 | 0.6 % |
| dense mix + Mixer in use | after | 50 | 2.00 | 1.98 | 2.26 | 0.4 % |
| dense mix + drums | before | 59 | 2.15 | 2.14 | 2.41 | 0 % |
| dense mix + drums | after (recheck) | 59 | 2.16 | 2.14 | 2.46 | 0.4 % |
| dense mix + drums + Mixer in use | after (recheck) | 59 | 2.18 | 2.16 | 2.52 | 0.2 % |

So the Mixer moves the steady-state cost by about **0.02 ms a quantum**
(the spectrum's analysis and the strips' glides), inside the run-to-run
noise; nothing playing is unchanged at 0.10 ms. Runs taken while the
machine's load spiked read much worse for every case alike (a dense +
drums run without the Mixer at 9.6 ms p99): the tails are this Mac's load,
not the Mixer.

## Differences from the desktop

- **No effects**: no units, no saved chains, no effects library (the doors
  above). A song never carries racks on the web (it cannot be opened from a
  file).
- **Nothing saved**: the desktop keeps the mix in its preferences and each
  song's mix with the song; the web starts flat every visit.
- **No pop-out Mixer** (`popOut` is off on the web).
- **A whole configuration's refusal is not handled**: the desktop puts its
  mixer back and says so if the renderer refuses the strips; on the web
  the strips only come from clamped state, so a refusal cannot happen in
  practice; it is ignored.
- **Removing a track while the song sounds is not bit-identical** to the
  desktop (found while writing these tests; not caused by the Mixer): the
  strips follow their tracks exactly as on the desktop, but the places
  after the removed track change instrument, and an instrument change is
  not yet bit-identical (WEB-HOST.md, Not done). Measured with no Mixer
  move at all: removed while notes ring, the meters differ in the last
  digits from that block on; removed in silence, the output differs at
  −169 dBFS (inaudible).
  So the parity test checks the strips there, not the sound.

## Not done at the end

The final whole-crate runs of native-audio and src-tauri and the play
build (`build-release.mjs --play --out=…/play-build-next`) were not run:
the Mac's internal disk fell to 12.6 GB free (the limit is 13 GB), not
from this work's files (they are all on `$NOTE_SCRATCH`). The play
build on port 8081 is therefore still the previous one, without the
Mixer.

## Not seen in a browser

No browser was opened. On the play build
(`$NOTE_SCRATCH/tmp-ui-build/play-build-next/site`, port 8081);
(sound) marks a step that plays sound:

1. The rail shows the Mixer key between the transport words and the
   Download key; nothing overlaps at 1440 wide and at a narrow window
   (≤700 px: the rail's one row of caps may wrap); the console is clean.
2. Open the Mixer: Track 1 and Master (and Drums once the song has drums);
   add tracks: their strips appear; rename a track: its strip follows;
   change a track's instrument: the strip's second line follows.
3. Play a song (sound): the meters move; move Track 1's fader down and
   off, its pan, its High/Mid/Low: heard at once; Master's fader and EQ:
   the whole mix; double-click a knob: back to center; Reset.
4. Mute and Solo on a strip (sound): the Tracks band's headers follow and
   back again; the Drums strip's fader, pan, Mute and Solo (sound).
5. Touch a strip: the display shows its EQ curve, the live spectrum under
   it and its level (sound playing).
6. The rack under the strips (when the panel is tall enough) and the
   Effects page: "No effects on …"; Add and the saved-chain picker each
   open "NOTE on the web"; no error in the console; the plate's list reads
   "effects on the mixer".
7. Reload: the Mixer is flat again.
