# Native audio devices and playback

The production callback now lives in [note-audio-render](../audio-render/README.md),
shared by native and WebAssembly builds. This crate supplies CPAL conversion,
platform entropy and native OS/control services. See the
[shared renderer verification](../../docs/rust/SHARED-RENDERER.md).

The desktop app plays the [eleven stock instruments](../instrument/suite/) through the
shared Rust audio graph. See [native mixer integration](../../docs/rust/NATIVE-MIXER.md)
for the signal flow. The single-instrument device tests below cover earlier development milestones.
[Native Rhodes](src/control/rhodes_host.rs) reuses the shared Rhodes lifecycle, prepares OS entropy
before device startup and reads actual generation-stamped gain feedback. Its callback allocation test
joins the existing ownership and clock checks. The finite CLI history below keeps its original scope.

The shared library now also supports the window's continuous session: reusable score Play/Stop, retained
player input, a recent 2,048-frame PCM window and capped diagnostic traces. Explicit monitoring is smoothed
independently of pre-monitor music capture, and `--silent` hard-locks output off. The CLI described below remains a finite
capture tool. See continuous native verification.

This isolated executable takes a real NOTE score through the shared Rust music systems and Glass renderer, opens the default native output device, and saves its pre-monitor stereo music plus a lifecycle report. It is a device integration slice, not the finished desktop app. It does not change the website.

The default device signal is silence. Rendering and capture continue independently, so verification exercises an actual stream without playing speakers. `--audible` is the explicit playback opt-in; it uses the shared global monitor gain. Capture retains float samples after room/master processing and before monitor volume/click. The finite CLI has no window or live-input controls.

The crate has compiled and passed nine unit fixtures and strict Clippy. The device boundary is now a reusable library shared with the native audition window. After that extraction, two fresh real-device runs on the MacBook Pro Speakers output at 48 kHz passed with silence sent to the device: a complete Aquarium score and an explicit stop after 0.3 seconds. The separately captured PCM contains the rendered music. This proves the native device boundary and cleanup; it is not an audible listening review or a hardware loopback recording. The window validation log lists these post-extraction checks separately from the original device milestone below.

```mermaid
flowchart LR
  Score[Score JSON] --> Sequence[Shared Sequencer]
  subgraph Control[Native control thread]
    Sequence --> Transport[Shared transport queue]
    Transport --> Bus[Shared note bus]
    Bus --> Logical[Shared VoiceControl]
    Timer[Wall-clock timers] --> Logical
    Lease[Generation-safe leases]
  end
  Logical -->|bounded typed effects| Render[Shared Glass renderer]
  Render -->|render-clock frame counter| Sequence
  Render -->|matching retirement acknowledgment| Lease
  Render -->|bounded float PCM blocks| Capture[WAV capture]
  Render --> Gate[Silent by default / explicit audible gain]
  Gate --> Device[CPAL output device]
```

Only the shared `Sequencer` traverses a performance. The input loop checks and converts JSON; it does not schedule notes. `TransportQueue` orders due callbacks, `NoteBus` owns notes, and `VoiceControl` decides release, stop and cleanup. The host executes each yielded effect. `GlassProfile` supplies instrument construction values, and `RenderCommand::Envelope` receives the controller's authoritative held level and duration. Per-mode stop and clean operations retain their individual identities.

The audio callback owns the fixed-capacity renderer. It uses preallocated, bounded queues with copyable command, acknowledgment and PCM values. It does no file I/O, logging, locking or application callbacks. A full queue becomes a reported failure, never a successful truncated capture. CPAL callback sizes need not match the internal 256-frame processing block.

Logical ending and renderer reclamation are separate. Wall timers can finish a logical voice while the device clock is suspended. A lease is reusable only after the renderer acknowledges the same slot and generation. A late cleanup message for an old generation cannot touch a replacement voice. Normal completion drains note ownership, callbacks, timers, logical voices, render voices and leases before dropping the device. Device failures force teardown only after the callback's renderer owner has been dropped, and the report marks that as a failure rather than a successful tail drain.

The control thread reads the renderer's frame counter. Future onsets retain their requested times. Immediate voices use the website's shared `LEAD` value (`transport::TIMING[2]`, currently 12 ms). Every acknowledgment records its requested time and applied frame. A start that reaches the renderer after its requested onset is rejected and counted in `clock.lateStarts`; it is never silently moved to a different onset. This is not a claim of zero scheduling latency or sample-identical playback timing between operating systems. The report contains the score emissions and the exact render-effect parameters for subsequent comparison or replay.

## Verification and execution

Run the portable verification from the repository root. It checks formatting, runs the tests and strict Clippy, and builds the release executable. It does not open an audio device.

```sh
npm run test:native-audio
```

The unit fixtures exercise a complete shared score, independent wall-clock cleanup, failure teardown, silent output with nonzero capture, stale generations, rejected late starts, and bounded capture overflow. The integration log records the native test and Clippy results.

The build driver uses `nativeAudioTarget` and `nativeAudioExecutable` from `scripts/rust-target.mjs`, keeping compiler output in the checkout-specific temporary directory. Obtain that exact executable path before an explicit device run:

```sh
NOTE_NATIVE_AUDIO_BIN=$(node --input-type=module -e 'import {nativeAudioExecutable} from "./scripts/rust-target.mjs"; console.log(nativeAudioExecutable)')

"$NOTE_NATIVE_AUDIO_BIN" \
  --score rust/native-window/fixtures/aquarium.json --max-seconds 45 \
  --capture /tmp/note-native-finite.wav \
  --report /tmp/note-native-finite.json

"$NOTE_NATIVE_AUDIO_BIN" \
  --score rust/native-window/fixtures/aquarium.json --max-seconds 45 --stop-after 0.3 \
  --capture /tmp/note-native-stop.wav \
  --report /tmp/note-native-stop.json
```

These explicit runs remain silent unless `--audible` is present. The automated verification never adds that flag.

The read-only artifact verifier independently parses RIFF chunk sizes and float samples, calculates the PCM fingerprint, peak and RMS, checks stereo channel energy and the silent tail, and checks resource ownership. It also compares complete scheduled notes—or the stopped prefix—with the frozen browser sequencer. It does not launch Cargo, a device, or the native executable.

```sh
node tests/dsp/native-device-report.mjs \
  --report artifacts/native-audio/finite-v1.json \
  --wav artifacts/native-audio/finite-v1.wav \
  --score rust/native-window/fixtures/aquarium.json --expect finished

node tests/dsp/native-device-report.mjs \
  --report artifacts/native-audio/stop-v1.json \
  --wav artifacts/native-audio/stop-v1.wav \
  --score rust/native-window/fixtures/aquarium.json --expect user-stop
```

Both recorded runs passed that independent verifier:

| Evidence | Complete Aquarium | Explicit stop |
| --- | ---: | ---: |
| Captured stereo frames | 1,502,720 | 18,944 |
| Device callbacks | 2,935 | 37 |
| Allocated / logically ended / renderer retired voices | 48 / 48 / 48 | 1 / 1 / 1 |
| Sent / acknowledged render commands | 528 / 528 | 16 / 16 |
| Nonzero device samples, late starts, callback faults | 0 / 0 / 0 | 0 / 0 / 0 |
| Retained resources / forced lease teardown | 0 / 0 | 0 / 0 |
| Float PCM FNV-1a64 | `1a8beadade0a5561` | `b2faea4e4201f8b9` |

The full score is about 31.31 seconds of captured audio, including cleanup. Its complete note order and scheduled times match the frozen browser sequencer. Both reports confirm tail drain before device destruction: finite report and stop report. The device validation record binds the source and artifact hashes. The capture is the dry renderer signal before the device mute/gain gate; it does not measure speaker output.

Press Enter to request a normal stop with tail drain. EOF on redirected stdin is ignored so automated runs can finish. `--stop-after` supplies the same request deterministically. A hard process kill is not a graceful drain. Existing output files are rejected; the program writes only the two explicit output paths, after the stream has closed. The default maximum run/capture duration is 120 seconds; `--max-seconds` accepts 2–300 and must leave room for score tails. Supported default device sample formats are f32, i16 and u16, with 1–32 channels at 8–192 kHz; unsupported defaults fail explicitly.

Acceptance should check `success: true`, a positive callback count and nonzero capture RMS, `device.nonzeroOutputSamples: 0`, `tailsDrainedBeforeDeviceDrop: true`, zero late starts, retained resources and forced teardown, equal allocated/logical-ended/render-retired voice counts, and equal sent/acknowledged command counts. An intentionally early stop can produce zero capture if it precedes the first onset; finite-score acceptance should include audible notes in the independent capture.

## Dependency choices

The host pins CPAL 0.18.2. Its device API returns fallible stream creation and its streams start paused, allowing the shared sequencer to prepare before `play()`. Its normal 25 ms timer then runs the first lookahead tick. See the primary [CPAL device API](https://docs.rs/cpal/0.18.2/cpal/traits/trait.DeviceTrait.html) and [stream lifecycle API](https://docs.rs/cpal/0.18.2/cpal/traits/trait.StreamTrait.html).

The queue dependency is pinned to rtrb 0.4.1. Its single-producer/single-consumer queues allocate a fixed capacity at construction and return immediately on full or empty buffers. Each endpoint has one thread owner. See the primary [rtrb documentation](https://docs.rs/rtrb/latest/rtrb/).

These dependencies are isolated from the browser build and from `note-core` and `note-dsp`. The native audition window reuses the same control host and device boundary; it does not require a second music implementation.
