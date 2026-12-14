# Rhodes control in shared Rust

The website now requires `note_core::rhodes_control` for Rhodes note ownership, release and forced-stop
planning, per-source bend and volume effects, timer admission and cleanup. The original TypeScript
lifecycle implementation has been removed from the shipped voice factory. Its Web Audio synthesis graph
still supplies the sound. Native NOTE continues to support Glass, Wurlitzer, Vibraphone, Waves and Ice;
this checkpoint does not add native Rhodes synthesis.

The validated local website package is `e645cd8e4b45ccdf` (544 files). The existing preview on port 8803
and the user's browser were left unchanged. Nothing was pushed or deployed.

```mermaid
flowchart TB
    INPUT["Existing website controls<br/>Keyboard · MIDI · tracks · transport"] --> VOICE["Existing Rhodes voice factory<br/>Original graph construction"]
    VOICE --> CORE["Shared Rust Rhodes control<br/>Note state · guards · release / stop plans<br/>Source iteration · cleanup ordering"]
    CORE -->|ordered effects| ADAPTER["Small browser adapter<br/>Web Audio references · property conversion<br/>Audio clock · wall timers · callbacks"]
    ADAPTER -->|results or errors| CORE
    ADAPTER --> GRAPH["Original Web Audio graph<br/>Tone · FM tine · bell · noise<br/>Tube shaping · filters · chorus · stereo tremolo"]
    GRAPH --> MIX["Existing instrument bus / mixer / master"]
    CORE -.-> FUTURE["Next: native Rhodes host and Rust synthesis<br/>FM · noise preparation · moving delay · panning<br/>Shared modulation clock · native track workflow"]
```

Rust owns observable state and decides which effect happens next. The adapter retains browser objects,
performs their property reads and conversions at the requested stage, and returns values or errors.
No Rust borrow crosses a host effect or application callback. Typed native callers use the same `Control`,
`Operation`, `Effect` and `Reply` types without the WASM registry.

Rhodes keeps its own original semantics rather than inheriting the Suite voice envelope. Release changes
state before reading the clock, schedules the original exponential damper, and permits later bends.
Forced Stop has its original grouped envelope error handling and short fade. Cleanup ends the logical
voice before disconnects and the callback. Per-node failures, shared detach failures, nested calls,
live-array edits, separate coercions and repeat cleanup retain their original order and behavior.

WASM IDs are monotonic and never reused. Operations hold their owner while active; ended owners retire
after the last operation unwinds. A tiny terminal state preserves the original post-cleanup API without
retaining Rust models or browser nodes in a global table. Browser references belong to each short-lived
operation. This control path runs outside the audio callback.

## Verification

- **205 exact differential cases** compare the actual frozen original Rhodes factory with the Rust-backed
  factory. They include release/stop timing, pitch and volume after release or stop, reentry, property and
  method order, coercion and error identity, source-array mutation, multiple cleanup timers, stale IDs,
  pending cancellation and complete model/operation reclamation.
- **32 actual-browser comparisons** render the complete original Rhodes graph with original versus Rust
  control at 44.1 and 48 kHz. Observable states, timer delays and callback counts match exactly. Maximum
  PCM error is `3.577e-7`; minimum finite SNR is `124.67 dB`. The existing gates remain `1e-5` and `80 dB`,
  with no alignment or gain fitting. This is control parity, not Rust synthesis parity.
- All **41 existing golden audio cases** pass their unchanged `-120 dB` tolerance; largest block deviation
  is `-139.4 dB`. The existing browser release-continuity harness passes all 20 cases.
- The packaged website passes trusted Rhodes key/chord input, independent Rust owners, complete release
  cleanup, visible startup refusal for a missing required ABI, and normal reload recovery. The packaged
  end-to-end test also passes real recording, WAV/MIDI/Session exports, persistent re-export, restored loop
  playback and offline startup through its own service worker.
- Ten desktop/phone UI pairs compare at **zero differing pixels**, with unchanged geometry and accessible
  controls. Scene canvases are hidden by this established UI harness; it does not establish scene-renderer
  parity or subjective listening acceptance.
- The shared core passes 298 native tests, 119 visual tests, six visual integration tests and its existing WASM comparisons. The
  default regression has 151 passing cases and one initial failure caused by the newly added backend
  diagnostic field; its expected diagnostic list was updated, and the end-to-end case then passed both
  directly and on the package. The current 45 original fixture suites also require their real Rust adapters.
- Native audio and window checks pass 37 and 67 + 8 + 8 tests, formatting, strict Clippy and release builds.
  These checks open no window or audio device. The existing accepted native bundle was preserved.

The standalone core-test command also now composes its existing required test backends before running
ES modules. Earlier attempts exposed a missing catalog preload and then duplicate initialization; both
failed logs remain. The final bootstrap reuses the same composition as the default runner.

## Remaining work

The later [Rhodes DSP checkpoint](RHODES-DSP.md) now supplies its FM voice, prepared hammer noise, chorus
delay/panning and shared modulation clock. Native control/render integration, platform entropy and a real
record/save/reopen workflow remain.
Piano, Felt, Organ, full effects, website Rust synthesis activation, remaining native UI/scenes/media and
full product verification remain part of the active rewrite. Five native dry instruments and this website
control port do not establish full web/native parity.

Bound evidence · [Audio systems](AUDIO-HOST.md) · [Overall architecture](../ARCHITECTURE-MAP.md)
