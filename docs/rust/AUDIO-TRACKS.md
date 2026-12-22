# Audio tracks

Each of the six tracks is `midi` or `audio`. An
audio track records the chosen input only while it is the record target and
Record is on, plays its takes in sync with the transport through its normal
track strip, and draws them as flat waveforms. Mac app only
(`desktopCapabilities.audioTracks`).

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

- Loop format **version 3** and later add `kinds` and audio layers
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
  timestamps give its side. `device/timing.rs` makes both from Core Audio's
  host time (when the hardware has a buffer's first frame) and the device's
  and its stream's latency, read when a stream opens and again when the
  route, rate or buffer moves. A manual trim (`AudioOffset`) is added. Drift
  between devices is measured during the take (`take-N.json` `drift`) and
  corrected when the take is loaded.
  **Opening** the input runs on its own thread (`open`, `opened`): the
  control thread plays the song and must never wait for a device. Record,
  or an Arm that begins a take, waits for it (`await_input`).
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
  default). The sound fields own this seam for every track, MIDI or audio
  (`control/sound.rs`, the protocol's `soundFields`, the Tracks band's sound
  page).
- Vocal characters for a sung track: the attitudes `intimate-vocal`,
  `soul-vocal-70s`, `modern-pop-vocal`, `lofi-vocal` and `radio-vocal` (each
  with a de-esser, voice-speed compression and a true-peak limiter) and the
  environments `vocal-plate` and `slap-room`. The instrument lab renders tracks offline with `render_song`.

## Files

Takes are `<data dir>/audio/take-N.wav` (float32 at the input rate) with a
timing sidecar; the loop references them by id. A missing file is reported
(`missing`) and plays silence. Without a data dir takes go to a temp folder.

## Files brought in (`audio_import`)

`audio_import::import` turns a WAV, AIFF, AIFF-C, FLAC, MP3, M4A/AAC or CAF
file into an ordinary take at the engine's rate, through Core Audio, in
chunks. The original is only read and the take never refers back to it. It
also guesses the tempo and first downbeat, and says nothing when a recording
keeps no clear pulse. `stretch_take` writes a new take at another tempo
(0.75 to 4/3 of the old) with the pitch unchanged (Signalsmith Stretch,
`vendor/`). Both are offline work for a worker thread. A take is written as
`take-N.wav.import` and renamed when whole; a cancel or failure removes it,
and one a crash left behind is swept up at the next start (a `.wav.partial`
is a recording, and is recovered).
Raw `.aac` streams and MP3s without a LAME header keep the encoder's own
few milliseconds of silence, because the file does not say how long it is.

### Onto a track

A file comes in by being dragged onto a lane (the page names the lane and the
beat, `desktop_drop_target`; the path stays native) or through File → Import
audio file… / the Song menu. `Host::import_audio` takes the asked lane unless
it holds notes, else the first empty track; further files take the tracks
below. The files are read by one worker thread and placed together once all
are in (`Command::ImportAudio`, one undo step; after the pass when one is
running). The page shows each on its lane from `AudioState::imports`, with a
cancel. The first sample lands on the dropped beat: nothing is trimmed or
shifted.

When a placed file's tempo differs from the song's by more than 1%, and is
within the stretch range, `AudioState::tempo_offer` asks once, never during
playback or a take. "Match the song" makes the part follow the song's tempo
(below; `Command::RetimeAudio`, its own undo step), "Use its tempo" gives the
song the file's (one undo step: the tempo and the part's new length), "Keep as
is" leaves it at its own speed until its menu says otherwise. A file at the song's tempo follows
it from the start.

## Following the song's tempo

An audio part whose take has a known tempo keeps its place and its length in
beats when the song's tempo changes, at the same pitch. A take's sidecar states
`tempo`: the song's when recorded (none if the tempo moved during the pass), the
file's own when imported. The part's menu has **Follow tempo** (`audioFollow`,
one undo step, every take of a group).

- The song always names the take as it was recorded or brought in, never a
  stretched file. `AudioClip.tempo` is absent (count the beats at the take's
  tempo, so follow), 0 (keep its own speed) or the tempo the part counts at. A
  song that says one is version 9. A file at half or double the song's tempo is
  counted at the nearest one, once, when it starts to follow.
- `audio_follow.rs` says which file a part plays at a tempo (`Plan`): the take
  itself at its own tempo; past 0.75 to 4/3 of it, the take at its own speed
  from where the part starts, with a notice; else a version, stretched from the
  take. A song tempo is therefore no edit of the parts: its undo step holds the
  tempo alone, and undo, splits, trims, loops and duplicates need nothing of it.
- Versions are `<data dir>/audio/versions/<take>-x<speed>.wav`, one per take and
  speed whatever the number of parts and songs. They can be deleted at any time:
  a missing one is made again. Each time one is made, those of its take that no
  open part plays go, but for the two last played; a start clears those
  unplayed for 30 days and those whose take is gone.
- `control/audio_tracks_follow.rs` reads the tempo every pump. Clips that sound
  carry on in the file they have, with new ends; once the tempo has rested for
  0.3 s the import's worker makes the versions (`AudioState::imports`,
  `matching`), they load, and each clip hands over to its new file at the same
  beat in a 15 ms crossfade. A recording holds the work until it ends. A version
  that does not fit in memory loads when the files the others took over from have
  left it.
- A bounce, stems, a film and a DAWproject export play the same files and wait
  for (or make) those that are missing. A `.notesong` holds the takes only.

## Testing without a microphone

`NOTE_DESKTOP_INPUT_FILE=<wav>` replaces the microphone with a file
(`NOTE_DESKTOP_INPUT_LATENCY_MS`, `NOTE_DESKTOP_INPUT_PPM`). The end-to-end
tests in `control/audio_tracks_e2e.rs` drive the real host on a simulated
clock: recorded clicks land on the beat (0.000 ms at 48 kHz; 0.36 ms at
44.1 kHz on an 80 ppm clock), play back on the beat and reload.
