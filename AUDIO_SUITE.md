# NOTE Audio

NOTE Audio is the Rust audio engine we built for NOTE. It synthesizes each voice, processes the sound of the instrument and mixes the tracks. On Mac it runs natively. In the browser it runs as WebAssembly.

The [stock suite](rust/instrument/suite/) contains eleven instruments. The Mac app, web player, [NOTE Instruments](plugins/instrument/README.md) and the [NOTE Audio JavaScript module](packages/audio/README.md) draw on the same instrument definitions.

| Family | Instruments |
| --- | --- |
| Keys | Piano, Phase 77, Electric piano, Organ, Clav |
| Melodic and sustained voices | Bells, Waves, Bass, Analog synth, Strings, [Star Saw](docs/instruments/star-saw.md) |

## Rendering

The [instrument crate](rust/instrument/README.md) prepares voices. [DSP](rust/dsp/README.md) implements synthesis and processing. The [renderer](rust/audio-render/README.md) combines the app's tracks, drum part and master output. The six track strips are followed by the master. The drum meter is reported separately.

The Mac app sends the mix to your audio device. In the browser, an AudioWorklet hosts [the playback session](rust/web-session/). The [DAW plug-in](rust/note-plugin/src/lib.rs) uses the instrument code from NOTE Audio and leaves track and master processing to the DAW. The JavaScript module can also render a phrase offline.

The Mac listening level changes what you hear without changing the exported mix. The metronome is for monitoring. See [gain staging](docs/gain-staging.md) for output levels.

## Piano synthesis

The stock piano uses a [resonator model](docs/rust/STOCK-PIANO.md) fitted to measurements of the [Salamander reference recordings](docs/piano/reference-bank/README.md). The recordings are not bundled.

## Verification

`npm run test:quick` compares renders against [the reference hashes](tests/fixtures/render-hashes.txt) and checks recording, playback, export and file recovery. The [toolkit tests](packages/README.md) cover audio at 44.1 and 48 kHz. Test real devices and host applications separately.

## Earlier audio implementation

<details>
<summary>Historical voices, routing, comparisons and listening notes</summary>

These notes describe earlier instruments and the original two-track mixer. Use the links above for current signal paths.

- **Grand piano:** NOTE's fitted resonator piano synthesizes the strings, body and hammer strike.
- **Felt:** the softer voicing of the same synthesized grand.
- **Rhodes:** the approved FM/tine/hammer voice and its original tone/compression
  path are preserved. All voices use the updated shared room and output guard.
- **Organ:** nine additive drawbar partials with high-register foldback, brief
  percussion, independent low/high rotary motion, and Still/Slow/Fast controls.
- **Waves:** detuned saw/triangle/sub pad, opening filter and soft attack.
- **Glass:** struck sine partials with independent decays.

The acoustic/sustained bus has lighter compression than the Rhodes bus. A
stereo damped room replaces the white-noise impulse. An oversampled soft output
guard provides overload protection after dry/wet summing. It is **not** a
certified true-peak limiter. The metronome remains outside the recorded bus.

**The click** (`metronome.js`) works like a DAW's: the metronome control enables it, and it sounds only
while a transport runs, phase-locked to that transport's grid. The tracks hand every whole beat they run
through to it (note-looper.js's `click` option, on the same look-ahead as their notes and canceled with
them), with the accent on the loop's bar lines (position 0 is bar 1), across wraps, resumes, locates and
tempo changes; with the tracks stopped, it is
silent. Recording a first take with the click enabled starts at once with a one-bar count-in (clicks only;
the time code holds 0:00.0, the tracks' status says "Count-in", ● shows a ring) and records from bar 1;
with the click off the take still starts on its first note. The Display's metronome swings only while
the click sounds (`__vizi.clickBeat`, below 0 in a count-in), and is lit but still when enabled and stopped.
Monitor mute and volume do not change recorded levels.

## Signal chain and gain staging

```
Rhodes voice (rhodes-voice.js)             Suite voices (audio-suite.js): grand, felt,
FM/tine/hammer → drive → shaper → dcBlock  organ, waves, glass, wurlitzer, vibraphone, ice
→ post → tone stack → pan → out            → voice envelope `out`
→ noteVolume (live 1, backing 0–3×, def. 1.5)  → noteVolume (same)
        │                                   │  organ only: → rotary in .65 → drum/horn pan
        │                                   │  (one cabinet per organ path: Track 1, Track 2, backing)
        ▼                                   ▼
TRACK STRIP (loop track t → strip t; live play → the armed track's; the backing has none)
  stereo in → low shelf 120 Hz → peak 1 kHz Q .8 → high shelf 6 kHz (±12 dB) → pan → level (−60 off … +6 dB)
  one set of nodes per instrument playing on the track, all moved together
        ▼                                   ▼
voiceBus .6 → lowpass 8.5 kHz              per suite instrument: bus .8
→ compressor −12 dB knee 12, 4:1, 1 ms     → compressor −14 dB knee 12, 2:1, 25 ms
→ rhodesHeadroom .6 × trim(rhodes)         → trim(that instrument), fixed
        └───────────────┬───────────────────┘   (trims: NoteAudioSuite.trims, in dB)
                        ├→ dryGain (1 − reverb) ──────────────────┐
                        └→ convolver 2.4 s room → wetGain (reverb) ┤
sampler pads / song → level → analyzer → externalBus ──────────────┤
                                                                    ▼
              MASTER STRIP: stereo in → the same 3 bands → level      ▼  "pre-limiter"
              outputGuard: unity to −3.1 dBFS, tanh knee, ceiling −1.17 dBFS, 4× oversampled
                                                                    ▼
              preMaster ──→ PCM AudioWorklet → encodeWav (24-bit WAV take)
                  │     └─→ MediaStreamDestination (compressed take)
                  │     mic/interface → recordingInput ─→ (both recorders; never the guard)
                  ▼
              masterGain (volume, def. .85; 0 when muted) ← metroGain .5 (metronome, never recorded)
                  ▼
              destination
```

Trims sit after each compressor, so compression, tone, envelopes and velocity
response are exactly as voiced; only the level after the compressor moves.
Several instruments can sound at once (live play and the backing in the
selected one, each loop track in its own), so every instrument has its own
bus, compressor and trim; those in use are built ahead of their first note (a
compressor made at a note's onset starts from rest and would duck it slightly).
Takes record preMaster (after the master strip); the monitor hears preMaster × volume.

### Channel mixer (Track 1, Track 2, Master)

`settings.mixer = {track0:{level, pan, low, mid, high}, track1:{…}, master:{level, low, mid, high}}`
(dB; pan −1…1; level −60 is off) is the one source, saved with the settings so
setups carry it; missing means flat. `main.js` is its one writer
(`__vizi.mixer.get/set/reset/meter`, a `note-mixer` event per change);
`audio-engine.js` has its shape (`NoteAudioEngine.mixer`) and moves the graph,
each parameter gliding over ~20 ms. All flat at 0 dB, the strips are a pass-through:
the golden renders are identical.

A track strip sits in front of its instrument's bus compressor, which every
channel shares, as the gain staging was measured: a forte chord over the
backing is compressed together exactly as before. The cost: on a loud passage
a fader move is partly taken up by that compressor, and two tracks on one
instrument meet there (their EQ, pan and level stay their own). The backing
reaches the room and the master strip only; the click bypasses the master strip
(monitoring only, never recorded). Each strip's meter (`mixer.meter(channel)`,
peak/RMS dBFS, post-fader) makes its analyzer on the first read. Loop mute and
solo still silence notes in the looper; the mixer level is separate. See [docs/gain-staging.md](docs/gain-staging.md) for the
measurements and the silent harness.

WAV capture now runs in an AudioWorklet, with a flushed partial final block.
Exports are stereo 24-bit PCM with TPDF dither, at the browser AudioContext's
sample rate. Compressed media requests 256 kbps audio; browser encoder support
still determines the actual format and bitrate. Modern AudioWorklet and FLAC
support are required (localhost or HTTPS for the worklet).

Takes log every note with its source (Played, or a loop track with
the instrument it sounded in), sustain pedal
(CC64) and canvas pitch bend on the audio clock. The worklet reports the frame
of its first captured block, so on stop each event is placed on the WAV's own
sample grid, shifted by the bus delay (compressor look-ahead plus the
oversampled guard, measured offline per sample rate: 480 frames at 48 kHz in
Chrome). MID exports a type-1 file (tempo track, then one track per source:
Played, and one per NOTE track, named "Track 1 — Rhodes" with a General
MIDI program near its instrument, so the two tracks' notes never merge).
**Session** (`note-session.js`, `note-zip.js`) zips the 24-bit mix WAV, that
MIDI, `session.json` and a README; when a loop or a first take's bar 1 set a
grid, both files are padded at the front so bar 1 is that grid's downbeat.
`node tests/daw-export.cjs` covers the ZIP, MIDI and manifest.

## Thanks

Thank you to [stagebench](https://github.com/wustep/stagebench) by wustep, an
independent benchmark for recreating a stage keyboard as a browser instrument,
which helped fine-tune the instruments.

## Piano synthesis

Native and web playback use the stock piano definition and its bundled parameter table. The [piano design](docs/rust/STOCK-PIANO.md) describes how the resonators work and the [measurement credits](docs/piano/reference-bank/README.md) identify the source of the calibration data.

## Verification

- `node tests/audio-output.cjs`: 24-bit WAV header/interleaving/sign/saturation;
  audio-thread PCM frame count, channel ordering and partial-block flush.
- `/tests/audio-suite.html`: offline renders of soft/hard notes, eight-note
  chords and rapid releases for all five new voices; finite values, velocity
  response, DC, released tails and 8x overload at 44.1/48 kHz.
- `/tests/audio-integration.html`: actual application, audio bus and worklet
  capture with twelve-note chords and rapid taps, including Rhodes. Last run
  captured 48 kHz stereo with peaks 0.875 (Grand), 0.875 (Rhodes), 0.735 (Organ),
  and zero held/releasing voices after each test.
- Playable preview: instrument selection, rotary Fast, piano take creation and
  WAV export control verified without browser errors.

These checks establish technical behavior; the final tonal balance still needs
listening on the user's headphones/speakers. No hardware MIDI controller or
Safari/iOS device was available for this pass.

## Local sampler and song playback

`Sound` now includes a microphone/file sampler (eight editable slices, up to
60 seconds / 25 MB) and a song transport (local audio files up to 300 MB).
With sampling enabled, screen taps and drags or computer keys 1–8 play slices.
The numbered pads follow the piano keyboard's show/hide control. The piano and
MIDI input still play the selected instrument alongside samples and songs.
Files are session-only and are released on clear/reload; microphone tracks stop
on completion, cancellation, page hiding, or capture failure. No upload occurs.

`sound-playground.js` routes both sources through per-source level/analyzer nodes
into the existing output guard, before the recording and volume/mute taps. Song
playback uses a media element and object URL; only short samples are fully decoded.
Sample edges use short fades. RMS and spectral energy drive the existing scene
gestures without adding synth sound or fictitious notes to MIDI exports.

`/tests/sound-playground.html` checks file errors, editable boundaries, rapid
retriggering, 1–8 shortcuts, synchronized keyboard/pad visibility, song transport,
sample/song/mixed PCM recordings, all three scenes, synthetic microphone capture,
permission cancellation/denial, a 390px layout, and film capture/playback. The
combined mix peaked below 0.89 with no held or releasing notes after stopping.
Physical microphone quality and Safari/iPhone hardware remain unverified.


</details>
