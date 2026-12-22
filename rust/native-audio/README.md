# Native audio devices and playback

The audio callback is [note-audio-render](../audio-render/README.md), shared with the web player. This crate supplies the devices (CPAL), platform entropy, the control thread's services, recording and audio tracks, the instrument library, sample workers and export. The desktop app plays the [fifteen stock instruments](../instrument/suite/) through the [shared audio graph](../../docs/rust/SHARED-RENDERER.md).

## The command-line capture tool

`note-native-audio` plays a score through the default output device and saves the pre-monitor stereo music and a lifecycle report. The device signal is silent unless `--audible` is given.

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
node scripts/test-native-audio.mjs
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

Press Enter for a normal stop with tail drain; end of file on stdin is ignored. `--stop-after` does the same at a set time. Existing output files are refused. The default maximum run is 120 seconds; `--max-seconds` takes 2 to 300. Default device formats f32, i16 and u16 with 1 to 32 channels at 8 to 192 kHz are supported.

A good run reports `success: true`, a positive callback count, nonzero capture level, no nonzero device samples unless audible, drained tails, no late starts or retained resources, and matching voice and command counts.

## Dependency choices

The host pins CPAL 0.18.2. Its device API returns fallible stream creation and its streams start paused, allowing the shared sequencer to prepare before `play()`. Its normal 25 ms timer then runs the first lookahead tick. See the primary [CPAL device API](https://docs.rs/cpal/0.18.2/cpal/traits/trait.DeviceTrait.html) and [stream lifecycle API](https://docs.rs/cpal/0.18.2/cpal/traits/trait.StreamTrait.html).

The queue dependency is pinned to rtrb 0.4.1. Its single-producer/single-consumer queues allocate a fixed capacity at construction and return immediately on full or empty buffers. Each endpoint has one thread owner. See the primary [rtrb documentation](https://docs.rs/rtrb/latest/rtrb/).

These dependencies are isolated from the browser build and from `note-core` and `note-dsp`.
