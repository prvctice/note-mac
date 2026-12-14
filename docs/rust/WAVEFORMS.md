# Prepared Rust oscillator tables

This records the primitive-only checkpoint at `9419874`. The later native Waves composition
uses these tables in the shared instrument engine and verifies actual WASM execution. The historical scope
and measurements below remain those of the original primitive checkpoint.

The shared DSP crate now has band-limited sine, square, sawtooth and triangle tables and source-owned
oscillator phase. These are the next primitives for Waves and the other synthesized instruments. The
current native catalog remains Glass/Wurlitzer/Vibraphone. Waves' moving filter, envelope controls and
engine/selection integration remain work; this checkpoint does not activate Waves or a website backend.

`WaveTable::new` prepares immutable, normalized Fourier tables off the audio thread. A small independent
radix-two inverse transform builds the tables without a new dependency. Each source borrows the table and
retains its own `Oscillator`; it does not duplicate table storage per voice. The caller supplies the source's
fractional starting phase and absolute audio frame. Sampling performs no allocation, I/O, locks or host calls.
The table sizes are 2,048/4,096/16,384 at the reference's sample-rate boundaries, with three bands per octave.

Playback retains the original numerical boundaries: float32 coefficients, table samples and parameter values;
double continuation phase; linear crossfades between neighboring harmonic bands; and three/five-point
interpolation at small phase increments. Steady playback uses four float32 phase lanes within each 128-frame
audio quantum, then reconciles its double continuation. The first parameter quantum uses its audio-rate path.
The host's output-buffer boundaries do not determine those quantum boundaries.

This follows the observable conventions in Chromium's primary sources:
[table construction](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/periodic_wave_handler.cc),
[oscillator processing](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/oscillator_handler.cc)
and [ARM phase arithmetic](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/third_party/blink/renderer/modules/webaudio/cpu/arm/oscillator_kernel_neon.cc).
The Rust transform, table preparation and scalar state machine are independently written. These links explain
the conventions; measured PCM from the installed browser is the comparison oracle.

## Verification boundary

The offline `wave-render` example and `tests/dsp/waveform-compare.mjs` compare complete unfiltered mono PCM
with actual muted Chrome oscillators. Cases cover all four waveforms at 24, 44.1, 48 and 96 kHz, all three
table sizes, zero/slow/negative/high frequencies, static detuning and fractional onsets. Every sample is compared
at its original frame, without alignment, level fitting or normalization in the comparison. The gates remain
maximum absolute error `1e-5` and minimum signal-to-error ratio `80 dB`; silent cases must remain silent.

The first 48-case run failed 16 square/saw cases. Implementing the steady-playback phase arithmetic reduced
that to two first-quantum square cases. Preserving the oracle's frame-zero parameter events fixed those;
all 48 then passed. Adding slow-frequency interpolation and expanding to the other table sizes passes all
176 cases. Earlier binaries, source snapshots, PCM and failed reports remain retained separately.

Native unit/integration checks include prepared-table validity, invalid-rate refusal before allocation and
sampling inside the existing allocation counter with mixed instruments, clicks, leases and changing phase paths.
The regular DSP command now builds the offline example and runs the oscillator comparisons.

This proves native primitive equivalence for the measured static-source cases on this macOS browser. It does
not yet prove changing-pitch automation, suspension, actual WASM oscillator execution, a full Waves voice,
audible listening, performance or cross-browser/OS equivalence. The existing three-instrument app checkpoint
and accepted website package remain unchanged.

Bound evidence · [Audio host map](AUDIO-HOST.md) ·
Current native instruments
