# Audio tracks

Each of the two tracks is `midi` or `audio` (capture plan, decision 8). An
audio track records the chosen input only while it is the record target and
Record is on, plays its takes in sync with the transport through its normal
track strip, and draws them as flat poster-ink waveforms. Desktop only; the
website shows nothing new (`desktopCapabilities.audioTracks`).

```mermaid
flowchart LR
  Mic[CPAL input stream / file stand-in] -->|InputProcessor, lock-free rings| Rec[note-audio-takes thread]
  Mic -->|monitor ring| Mon[MonitorResampler]
  Rec -->|take-N.wav + take-N.json| Store[(data dir /audio)]
  Store --> Load[note-audio-load thread: read, resample, peaks]
  Load -->|install| Clips[ClipPlayer]
  Looper[Shared Looper: kinds, audio layers, takes] -->|AudioRecord / AudioStop / Clip / Cancel| Host[Host AudioTracks]
  Host --> Rec
  Host --> Clips
  Clips --> Bus[track input bus = attitude slot]
  Mon --> Bus
  Bus --> Strip[track strip: level, pan, EQ, meter] --> Room[shared song environment] --> Master
```

## Model (rust/src)

- Loop format **version 3** adds `kinds` and audio layers
  `{"track":1,"notes":[],"span":[s,e],"audio":{"id":"take-7","at":-4}}`:
  `at` is the song beat of the file's first sample, `span` what sounds.
  v1/v2 documents load and save unchanged (a document without audio is
  still written as v2); invalid audio layers refuse the document. The
  website's reader (`sanitize`) still refuses v3; audio hosts use
  `sanitize_audio`.
- Audio layers use the MIDI take model: one take per pass, cycle passes
  become takes of one recording (one file, `at` one loop apart), undo/redo,
  take choice, move, split, duplicate, delete and a new `RegionTrim`. Loop,
  copy/paste and note tools refuse audio parts; parts never cross kinds.
- The Looper schedules clips like notes (`Effect::Clip` within the
  lookahead, resync on locate/edits, `Cancel` withdraws) and asks the host to
  `AudioRecord` / `AudioStop`. `Config::audio` gates all of it; the browser
  host leaves it off.

## Native (rust/native-audio)

- `audio_input`: input lease and rings, clock anchors and rate estimation,
  monitor resampler (adaptive PI, drift-compensating), offline sinc
  resampler, streaming WAV, take writer and recorder thread, clip player,
  virtual file input. Callback paths never allocate, free or lock.
- `render.rs`: the output callback fills each track's input bus from the
  clip player and the monitored input and anchors the renderer clock to the
  stream's playback timestamp.
- `control/audio_tracks.rs`: the input device, takes on disk, loading, clip
  voices. **Latency**: file sample 0 is the sound captured when the
  performer heard renderer frame `when` plus the mixer delay (bus
  look-ahead + output guard), via the output anchor; the input's capture
  timestamps give its side. A manual trim (`AudioOffset`) is added. Drift
  between devices is measured during the take (`take-N.json` `drift`) and
  corrected when the take is loaded.
- Mixer (rust/dsp, rust/audio-render): two audio-input buses after the
  instrument and custom buses. An audio track's sound enters its own strip
  there, so meters, level, pan, EQ and the room send apply and a sidechain
  key `{"track": n}` can read the track like any other.

## Sound: attitude, environment, sidechain

- An audio track's sound is the chain builder's `Chain` on its input bus:
  `Host::set_track_sound(track, attitude, environment)` takes character ids,
  compiles them together (`note_instrument::chain::compile_track_sound`) and
  installs the chain with `CommandPort::set_input_chain` (old chains retire
  off the audio thread). Until then the bus is unity with the shared
  look-ahead (`input_profile`).
- Without an environment the track sends to the shared song environment
  (the room, or the song environment chain); an environment section is the
  track's own override, the same rule instruments follow.
- The input bus feeds its track's sidechain key sum after its chain, so a
  `{"track": n}` key hears a sung audio track like any instrument:
  `make-room-for-the-voice` on the piano dips the presence band while the
  voice sings (`tests/audio_track_sidechain.rs`).
- The protocol reports `attitude` and `environment` per track (`null` = song
  default). The sound fields now own this seam for every track, MIDI or audio
  (`control/sound.rs`, protocol v17's `soundFields`, the Tracks band's sound
  page).
- Vocal characters for a sung track: the attitudes `intimate-vocal`,
  `soul-vocal-70s`, `modern-pop-vocal`, `lofi-vocal` and `radio-vocal` (each
  with a de-esser, voice-speed compression and a true-peak limiter) and the
  environments `vocal-plate` and `slap-room`. The instrument lab renders tracks offline with `render_song`.

## Files

Takes are `<data dir>/audio/take-N.wav` (float32 at the input rate) with a
timing sidecar; the loop references them by id. A missing file is reported
(`missing`) and plays silence. Without a data dir takes go to a temp folder.

## Testing without a microphone

`NOTE_DESKTOP_INPUT_FILE=<wav>` replaces the microphone with a file
(`NOTE_DESKTOP_INPUT_LATENCY_MS`, `NOTE_DESKTOP_INPUT_PPM`). The end-to-end
tests in `control/audio_tracks_e2e.rs` drive the real host on a simulated
clock: recorded clicks land on the beat (0.000 ms at 48 kHz; 0.36 ms at
44.1 kHz on an 80 ppm clock), play back on the beat and reload.
