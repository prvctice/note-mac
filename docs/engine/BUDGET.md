# The engine's real-time budget (2026-11-16)

The whole engine (every voice family, the tracks' chains, the racks, the
mixer) made cheaper per callback without changing a sample. Branch
`engine/block-render`, on `tracks/four-ui` 1946efab. The piano-only pass
before it is `docs/piano/BUDGET.md`; its measuring method is the one used
here.

## How to measure

`rust/native-audio/examples/callback_cost.rs`, release build, always with a
workgroup (without one the figures read about 3.3 times too slow; see the
piano budget):

```text
cargo build --release --manifest-path rust/native-audio/Cargo.toml --example callback_cost
B=$CARGO_TARGET_DIR/release/examples/callback_cost
PACED=1 RT=1 WORKGROUP=1 FRAMES=256 PATTERN=repeated $B pianos 4 stock 15
PACED=1 RT=1 WORKGROUP=1 FRAMES=256 $B band 15                  # four tracks + drums, no racks
PACED=1 RT=1 WORKGROUP=1 FRAMES=256 RACKS=max $B band 15        # every rack full
PACED=1 RT=1 WORKGROUP=1 FRAMES=256 PATTERN=dense $B pianos 1 solo:note-organ 15
```

- `band` (new): four tracks of non-piano stock instruments and the drums
  at 100 bpm: Electric piano chords every half bar, Strings chords a bar
  long, a Bass line in eighths, an Analog synth line in sixteenths, the
  kit's kick, hat and snare. `RACKS=max` fills every strip (four tracks,
  drums, master) with its share of the session ceiling, dearest units
  first: amp, saturation, spring and delay on each, 480 of 480.
- `pianos 1 solo:<suite id>` (new): the dense pattern on one track of any
  stock instrument.
- Each figure: three 15-second runs, median and 99.9 % averaged, worst the
  worst of the three; 1-minute load under 6 (noted).
- `HASH=1` (new, unpaced): seeds the host's noise and prints a hash of
  every output sample's bits. Comparing two builds' hashes on the same
  songs is how this pass proved itself in the callback path (49 songs and
  settings: every rack unit type alone, racks max / full / full-off /
  typical, meters and spectrum on, the four buffer sizes 97, 128, 256 and
  512 frames, every stock instrument alone, library pianos, all identical).
- For comparing two builds' cost, unpaced runs back to back are far
  steadier than paced shares (the scheduler moves the clock with the
  slack): `FRAMES=256 $B band 8`, its mean ms per callback, alternating the
  two builds three times each. Every change below was kept or dropped on
  that comparison.
- Where the time goes: `sample <pid> 12` on a paced run, the callback
  thread's self time per function; build once with the chain units'
  `process` marked `#[inline(never)]` to see them separately, and with
  `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` plus `atos -i` on the
  sampled addresses for lines inside inlined code.

## Where the time went (before)

Share of the callback thread's busy time, 256 frames.

Four Pianos, repeated chords:

| Part | Share |
|---|---|
| Resonator strings (mode loops) | 34 % |
| Resonator knock | 17 % |
| The engine's frame loop (most of it the open strings: every bank's resonators each frame) | 17 % |
| Tracks' chains (saturation 2x, reverb, tape, compressor, EQ) | 15 % |
| Mixer, strips, bus compressors, volume targets | 7 % |

Four tracks + drums, every rack full:

| Part | Share |
|---|---|
| Saturation (chains and racks), its 2x and 4x oversampling convolutions | 29 % |
| Voices: Electric piano tines 7 %, Bass/Synth oscillators 10 %, Strings 5 % | 22 % |
| Amp, spring, reverb, delay units | 18 % |
| Volume / strip targets (`Target::value`) | 3 % |
| `powf`, `exp10`, `fmod`, `sin`, `log` called per frame on values that had not changed | about 6 % |

## What changed (all bit-identical)

`render_hashes` prints the same 152 lines; the 49 `HASH=1` songs above are
identical; the unit tests below null each change against the code it
replaced.

1. **Oversampling convolutions in pairs** (`waveshaper.rs`). Each 2x stage
   is two 128-tap convolutions per sample; the loop was bound by its two
   accumulator chains' latency. `History::convolve_many` runs two to four
   independent convolutions side by side (NEON on Apple silicon, the old
   loop elsewhere) with the taps widened to f64 once instead of every
   time. Same products, same four sums in the same order, same final
   grouping. Independence: a decimator's odd history holds only earlier
   frames' samples (its push of the previous odd sample moves before the
   frame's work), and the 4x shaper's first inner stage reads the outer
   stage's centre tap. Stereo pairs share loops (`Shaper2x::process_pair`,
   `Shaper4x::process_pair`; saturation, amp, the output guard). Null test
   `the_shapers_with_their_convolutions_together_are_bit_for_bit_one_at_a_time`.
   Gain: band + racks -12 %, band -9 % (mean per callback).
2. **Nothing recomputed that has not changed.** A level's `db_to_gain`
   (`DbGain`), an equal-power mix's `sin_cos`, the bus compressor's warp
   and its dB, a strip's pan gains, a tine's detune `exp2f` and pan
   `cos`/`sin`, a modal source's detune `exp2f`, the tape's dropout glide
   coefficient: each remembered with the value it came from and recomputed
   only when that value's bits change. The same function of the same value
   gives the same bits. Tests `a_remembered_gain_is_the_gain_bit_for_bit`
   and the work bound `a_settled_level_is_converted_once`. Gain: band +
   racks -4 %, band -3 %.
3. **A resting target answers inline** (`Target::value`): not pending and
   not gliding, the full evaluation would change nothing but its last
   frame. Test `a_resting_target_is_evaluated_as_a_moving_one`.
4. **Phase wraps without `fmod`** (`waveform.rs`): a phase one step past
   the table's end is `x - size` (exact there), which is what `fmod` gives;
   anything further out still goes through `rem_euclid`. Test
   `the_phase_wrap_is_rem_euclid_bit_for_bit`. Gain (3 and 4 together):
   pianos -1.5 %, band + racks -3 %, band -5 %.

Tried and dropped (bit-identical, but slower): rendering each resonator
voice's final output ahead in blocks (envelope, volume, routing; it was the
same work moved, +3 % on four Pianos: the frame loop's cost is the open
strings, not the voices' bookkeeping); interleaving convolutions in a
plain Rust loop (the compiler scattered it, +10 %); widened kernels without
explicit vector code (+3 %); an indexed open-strings loop (no change).

## Before and after

Share of the callback's real-time duration with a workgroup (median / 99.9
% / worst). Before: 1946efab. After: engine/block-render. Load averages
0.8-5.6 before, 0.8-3.0 after.

| Pattern | Frames | Before | After |
|---|---|---|---|
| Piano dense, 1 | 128 | 14.5 / 25.2 / 26.7 | 13.9 / 24.5 / 25.7 |
| Piano dense, 4 | 128 | 37.7 / 74.7 / 81.0 | 35.8 / 72.8 / 77.1 |
| Piano ballad, 1 | 128 | 12.9 / 19.8 / 21.8 | 12.3 / 19.2 / 20.6 |
| Piano ballad, 4 | 128 | 37.5 / 55.3 / 65.0 | 36.8 / 55.8 / 63.8 |
| Piano repeated, 1 | 128 | 19.1 / 32.6 / 34.0 | 18.4 / 31.8 / 32.9 |
| Piano repeated, 4 | 128 | 45.6 / 84.6 / 90.0 | 43.7 / 81.4 / 87.0 |
| Band, no racks | 128 | 39.3 / 51.0 / 56.0 | 37.6 / 46.1 / 48.8 |
| Band, racks max | 128 | 67.4 / 80.5 / 85.4 | 54.2 / 66.7 / 72.4 |
| Piano dense, 1 | 256 | 19.5 / 33.7 / 37.3 | 18.4 / 32.7 / 35.7 |
| Piano dense, 4 | 256 | 35.2 / 63.2 / 67.9 | 34.7 / 63.7 / 72.0 |
| Piano ballad, 1 | 256 | 17.3 / 26.8 / 30.5 | 16.2 / 25.5 / 29.0 |
| Piano ballad, 4 | 256 | 37.5 / 52.3 / 63.4 | 37.0 / 51.7 / 66.0 |
| Piano repeated, 1 | 256 | 27.5 / 45.0 / 47.8 | 24.5 / 44.0 / 45.8 |
| Piano repeated, 4 | 256 | 44.6 / 80.3 / 84.2 | 42.9 / 77.0 / 81.5 |
| Band, no racks | 256 | 38.5 / 48.5 / 49.0 | 37.7 / 46.2 / 47.9 |
| Band, racks max | 256 | 65.5 / 77.7 / 78.7 | 52.2 / 62.2 / 65.2 |

Each stock instrument alone, dense, 128 / 256 frames (worst before → after):
Piano 26.6 → 25.5 / 36.8 → 36.0; Electric piano 45.0 → 42.4 / 46.9 → 45.2;
Organ 27.8 → 22.4 / 38.9 → 30.7; Clav 28.7 → 25.3 / 40.8 → 34.5; Bells
25.2 → 22.0 / 34.3 → 29.6; Waves 44.8 → 39.1 / 41.7 → 41.4; Bass 19.9 →
19.0 / 25.0 → 22.5; Analog synth 28.0 → 24.8 / 38.5 → 32.6; Strings 24.0 →
21.6 / 29.9 → 26.9; Phase 77 35.5 → 30.4 / 46.8 → 40.7.

The two worst-callback figures that read higher after (four Pianos dense
and ballad at 256) are single callbacks; their medians and 99.9 % are the
same or lower, and the unpaced comparison of the two builds is lower on
every song.

## Against the targets

- Four Pianos repeated, under 85 %: 256 frames 81.5 % (met); 128 frames
  87.0 % (not met; 90.0 before).
- Four tracks + drums, every rack full, under 60 %: 65.2 % at 256 and
  72.4 % at 128 (not met; 78.7 and 85.4 before). Without racks 47.9 / 48.8 %.

What the rest is made of, and why it does not go bit-identically:

- Four Pianos: the resonator strings and knock (over half the callback,
  already vectorised in the piano pass), and the open strings (every
  bank's resonators every frame while any string sounds: about 13 %).
  Their arithmetic is the sound; it can only be reordered where the order
  is free, and it is not (each resonator's recursion, each lane's sum).
- Band + racks: the oversampling convolutions are still about a fifth (128
  taps, each product and sum fixed), then the voices (tines, oscillators,
  bowed strings: per-sample recursions), then the amp, spring, reverb and
  delay units, each per-sample recursive.

## Options for the owner's ears (not done)

None was tried in this pass: each changes samples, so each needs
listening, not a hash.

1. A shorter or true half-band oversampling kernel (every other tap zero:
   half the convolution work; a different filter, so different aliasing
   and a different latency).
2. Fused multiply-adds in the convolutions and resonators (one rounding
   instead of two per tap: residual around -140 dBFS, inaudible, but not a
   null).
3. Sleeping the open strings while the bank is far below audibility instead
   of at exact silence.

## Unverified

Nobody has listened: every change is bit-identical (hashes, the songs'
output hashes, the unit nulls). The app was not opened. Measurements are on
this Mac only.
