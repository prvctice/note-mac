# Shared audio control and rendering

The [shared instrument catalog](INSTRUMENT-CATALOG.md) now supplies both hosts' instrument metadata,
minimums and control declarations; Rust owns website release conversions and per-voice sound resolution.
All nine instruments are registered in that catalog. Seven currently have the shared native DSP below.

The later [native Organ integration](../../rust/native-audio/src/control/organ_host.rs) connects shared prepared destinations and key ownership.
The next [sample source](SAMPLE-SOURCE.md) passes native/WASM/browser PCM comparisons; complete Piano/Felt
voices, decoding, resource loading and application adoption remain work.

The Ice checkpoint composes its nine-source voice, shared tape clock, deterministic strike,
decaying gain/filter graph and [2x tape shaper](WAVESHAPER.md) through the existing renderer and owner.
The [shared filter kernel](FILTERS.md) serves the voices and the remaining mixer/effect work. Complete DSP
regressions and a native Ice/Vibraphone record/save/reopen/held-close workflow pass.

The website still plays its existing Web Audio instruments. Native output now supports Glass, Wurlitzer,
Vibraphone, Waves, Ice, Rhodes and Organ, with per-track selection and sound stashes through the same shared policy.
Full effects, website audio integration and the complete desktop experience remain work.

The website's [Rhodes lifecycle](RHODES-CONTROL.md) now runs through a separate shared Rust controller.
It preserves Rhodes-specific release, forced-stop, source iteration, error handling and cleanup semantics;
the existing Web Audio graph remains selected. Its typed API now also drives the native Rhodes
host, while the browser executes ordered Web Audio resource effects.

The subsequent [Rhodes sound graph](RHODES-DSP.md) passes 82 complete native/WASM/browser comparisons
through the shared renderer, including FM, noise, nonlinear processing, chorus and stereo modulation.
The [native Rhodes integration](../../rust/native-audio/src/control/rhodes_host.rs) adds its ordered effect/entropy bridge, generation-stamped
actual gain feedback and selectable record/save/reopen workflow. The selected website synthesis backend is unchanged.

The earlier [prepared oscillator primitives](WAVEFORMS.md) retain their 176 native/browser comparisons across
all three table sizes. The later Waves composition adds 62 cases at 44.1/48 kHz, including changing pitch and
attack/release controls. Neither checkpoint changes the selected website audio backend.

The native device library now supports continuous window sessions, bounded recent PCM
and diagnostics, nonterminal backing Stop/replay and smoothed explicit monitoring. Finite recording retains its
prior behavior. This does not select a different website audio backend.

The separate prepared Rust click packaged trial now
passes warmed real website controls at 44.1 and 48 kHz, including actual recording,
count-in and backing-grid requests. It retains exact source timestamps and verifies
silent recorder outputs with positive instrument input. Cold first-input readiness
remains unresolved; this local experiment does not select Rust synthesis in the website.

The later initial-admission protocol passes native and controlled WASM checks
for a synchronous construction receipt followed by measured confirmation. It reuses the existing renderer
and ownership systems. Its native-only record is complemented by the separate browser result below; default cold first-input readiness remains unaccepted.

The initial host composition now passes 18 controlled actual-WASM groups,
48 exact original source doubles and 19,169,280 exact sample bits, plus the eight unchanged running-host
checks. It covers Arm publication, early cancellation, delayed natural completion and retained teardown
ownership. The subsequent actual-browser initial Arm result passes the fixed
V2 matrix at both rates: 18 positive, 11 unarmed-negative and five constructor-observation gates each.
It verifies five suspended-frame-zero native calls, early cancellation, independent paired PCM, exact
confirmation and complete teardown. Context preconstruction before the gesture is test-only; both
trusted-constructor observations instead found running contexts and refused initial admission. Default
cold first input, owned engine adoption and website activation remain unaccepted. V1 remains failed.

```mermaid
flowchart LR
    MUSIC["Shared Rust music systems<br/>Notes · scheduled times · controls"]
    CONTROL["Rust logical voice control<br/>Release · bend · cleanup"]
    HOST["Platform effect adapter<br/>Clocks · timers · resources"]
    LEASE["Rust render reservations<br/>Slot + generation"]
    DSP["Rust instrument sample renderer<br/>Seven hosted instruments including Organ<br/>Prepared tables · shared filters · fixed voice storage · audio clock"]
    SHAPER["Prepared Rust tape/tube shaping<br/>Curve + streaming 2x resampler<br/>Used by Ice and Rhodes"]
    WEB["Browser AudioWorklet<br/>Verified isolated SuiteVoice bridge"]
    OS["Native audio device<br/>Continuous input · backing · Tracks · sound selection"]
    APP["Website audio engine<br/>Existing voices remain active"]
    MUSIC -->|native player, backing and loops| CONTROL
    APP -.->|full application integration remains| CONTROL
    CONTROL <-->|ordered effects and replies| HOST
    HOST -->|reserve before publishing| LEASE
    HOST -->|typed envelope and per-source effects| DSP
    DSP -->|matching retirement acknowledgment| LEASE
    DSP --> WEB
    DSP --> OS
    SHAPER -->|Ice| DSP
```

There are two lifetimes. The logical voice follows the application's observable API: `release` takes effect
synchronously, `ended` changes at cleanup, and cleanup callbacks run once. A rendering slot remains reserved until
the audio thread confirms it has stopped using that slot. An old timer or acknowledgment cannot control a new
voice that reused the slot. Rust generation tokens enforce that distinction.

There are also distinct clocks. Scheduled notes retain their requested audio-clock onset. Immediate controls carry
the caller's requested time and report the audio frame when applied. Cleanup timers remain host wall-clock effects,
so suspending an audio context preserves the existing logical API's lifetime. The control state and callback
protocol stay off the real-time sample-rendering path.

`voice_control.rs` exposes typed operations and effects to native callers and a scalar WASM boundary to browser
adapters. The logical model passes 113 original-envelope differential traces and 100 disposal cycles. The complete
staged SuiteVoice bridge adds 38 differential traces and 36 actual AudioWorklet/frozen Web Audio comparisons,
including per-source bend reentry, authoritative release envelopes and source cleanup. The original 80
native/browser and 80 actual Worklet comparisons still pass their unchanged sound gates. The shared renderer
passes 19 native tests, strict Clippy and an allocation check.

The prepared browser render host passes 23 lifecycle checks and 48 deadline trials at each of 44.1 and 48 kHz.
These include 12 ms and 2.1 ms leads, a later route prepared at a nonzero audio clock, shared-sink disposal and
explicit rejection of late publication without retiming. These timings use raw rendering handles; trusted first
input through the complete SuiteVoice bridge is the next gate. They are muted automated Chromium measurements,
not physical device latency or cross-browser guarantees. Evidence and exact source hashes are in
`suite-audio-host-validation.json`; the earlier foundation remains in
`live-audio-host-validation.json`.

The native device host connects the shared sequencer, transport, note bus, logical voice control and renderer.
A bounded lock-free queue carries commands to the device callback and acknowledgments back. The callback renders
into fixed storage and sends PCM to a separate capture queue; it does no file I/O or domain callbacks. The tested
48 kHz macOS device run completed Aquarium's 48 voices with no late starts, all 528 commands acknowledged and zero
retained resources. A separate early-stop run drained cleanly. Speaker output was exactly silent while independent
float WAV capture contained the generated signal. This validates native device execution, not listening acceptance.
That original finite-score device slice had no mixer, room graph, live input, bends or window.
The current native instrument host adds a real window, live keys, backing,
Tracks and persisted instrument assignments; the full mixer and room graph remain separate work.
See [NATIVE.md](NATIVE.md) for the earlier device foundation.

Before website activation, prove complete application capacity and trusted-first-input timing, then preserve the
exact mixer/reverb/recording destinations and startup ordering. The tested 64-slot limit is explicit admission
behavior, not proof that 64 slots cover held notes, release tails and every future scheduled voice. Remaining
instruments, effects and the desktop window are separate work.

```sh
npm run test:dsp
node tests/dsp/glass-runtime-host.mjs
npm run test:native-audio
```

The first command compiles and verifies the shared renderer/control and sound comparisons. The second uses that
built WASM for isolated live browser measurements. The third checks and builds the native host without opening
a device. Explicit device verification commands are documented in [the native host README](../../rust/native-audio/README.md).
None of these commands activates Rust synthesis in the website or deploys a release.
