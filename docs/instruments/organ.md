# Organ (`note-organ`)

A tonewheel organ through a spinning two-rotor cabinet (a Hammond and a
Leslie). The definition is
[note-organ.json](../../rust/instrument/suite/note-organ.json), written by
`rust/instrument/suite/note-organ.py`.

## Controls

| control | label | 0 → 1 | rest | what it moves |
| --- | --- | --- | ---: | --- |
| `pad_x` | Drawbars | soft → full | 0.5 | five registrations: flute ballad `00 8400 000`, soft trio `60 8500 000`, classic three `88 8000 000`, blues `88 8630 004`, full gospel `88 8888 888` |
| `pad_y` | Rotary | slow → fast | 0.25 | the cabinet's speed, a two-position switch |
| `k1` | Percussion | | 0.45 | third harmonic, from soft and fast to loud and slow; above zero it silences the 1′ bar |
| `k2` | Drive | | 0.4 | the tube amp, 1 to 24 dB |
| `k3` | Room | | 0.4 | a low wooden room: decay 0.45 to 1.6 s, mix 6 to 24 % |

Drawbar steps are 3 dB; each bar is interpolated between registrations, and
full registrations drive the amp harder. Old Organ songs open at Drawbars 0.3,
Rotary 0.1, Percussion 0.2, Drive 0.15.

## Reference

None usable. No tonewheel multisample with a clear CC0 or CC BY license was
found (the one CC0 single note was a three-drawbar registration starting
mid-sound, with only a lossy preview). So the organ is judged against the
physics of the instrument and published figures:

- tonewheels at equal-tempered pitch (91 wheels, the top near 5.9 kHz), the
  drawbar footages' fifths and third tempered, bars above the top wheel
  folding back an octave;
- percussion: the 2nd or 3rd harmonic taken from the busbar of the 1′
  drawbar, which it silences; one decaying envelope for the manual, struck
  when a key goes down with none held and not restruck until all keys are up;
- cabinet: horn about 0.8 Hz slow and 6.7 Hz fast, drum about 0.7 and 5.7 Hz,
  the light horn reaching speed in about a second, the heavy drum in several;
  800 Hz crossover.

## The voice

- **Drawbars** at tonewheel pitches. The 1⅗′ is a tempered third 13.7 cents
  sharp of the fifth harmonic, which gives full registrations their shimmer.
- **Drawbars move under held notes**, as on the organ (its drawbars set
  busbars, not keys): the voice's bars play at unit level and the body's
  `drawbars` block carries the nine busbar levels and a master level. Each
  block the renderer hands them to the engine, which glides them over 10 ms.
  A dragged bar is within 1 dB of its new level in about 30 ms
  (`rust/instrument-lab/tests/organ_live_drawbars.rs`).
- **Key contacts.** Each drawbar switches on at its own contact time (spread
  over 3.5 ms), bounces once and switches off within 2.5 ms of the key up, at
  whatever phase its wheel is in. That is the key click, colored by the
  registration, and every press differs (`vary` ±30 %). A contact is a wire
  touching a live busbar, so each switches in one sample. Rejected: a 0.4 ms
  ramp, which softened every step (energy above 2 kHz in the first 8 ms re the
  held note: C2 -37 dB with the ramp, -25 without; C4 -35, -26). setBfree's
  documented defaults (random bounces, bursts of 0.6-2.9 ms) agree in kind.
- **Leakage.** The generator (`organ::Wheels`) is one bank of 91 sine
  oscillators, each leaking -40 dB of its two neighbors and of its shaft
  partner four octaves away (`leakage: 0.01`, from setBfree's defaults: a
  model's figure, not a measurement). Two keys that share a wheel hear it at
  the same phase. On C4 the neighbors sit 38-39 dB under it
  (`stock_organ.rs`). Cost: about 1,000 multiply-adds a frame while sounding.
  The built-in Organ keeps its own oscillators.
- **Percussion** is one shared envelope (`when: "shared"`): every key down
  when it is struck sounds it, and a key added while it decays joins at its
  decayed level. Giving it only to the first key left a struck chord with
  percussion on one note, because keys arrive one after another. It folds back
  above 5.9 kHz with the drawbars, since it comes from the same wheels.

## The body

The instrument's own processing is the definition's `body` section: compiled
first into its bus chain, not a field, so no character replaces it. In order:

1. `drawbars`: the live busbars.
2. `scanner` (`rust/dsp/src/chain/scanner.rs`), the chorus-vibrato on C3. The
   B3's line is a ladder of 16 LC sections read by a capacitive rotor at about
   7 Hz, forward and back, so the delay is a rounded triangle and the pitch a
   rounded square. `depth` is half the swing (0.65 ms: 2.4 % peak pitch,
   41 cents); `mix` 1 is V, 0.5 is C, a comb whose first notch is near 770 Hz.
   The LC line's own top-end loss is not modeled, for want of a measured
   figure. Cost 9.7 ns a frame.
3. A tube amp (Drive).
4. `rotary` (`rust/dsp/src/chain/rotary.rs`): a horn and drum split at 800 Hz,
   each with its own inertia; Doppler from delay lines (horn radius 0.15 m,
   drum 0.10 m); beaming (the horn duller as it turns away, the drum's 6 dB
   swing); one wall reflection; two microphones; the horn driver's roll-off at
   5.5 kHz; each rotor normalized so speed does not change level. `speed` is a
   switch with hysteresis (fast above 0.55, slow below 0.45), as the cabinet's
   is. The block's rotor rates are 0.8/6.75 Hz (horn) and 0.67/5.7 Hz (drum);
   the Organ sets the slow ones to 0.72 and 0.57. The drum takes 1.7 s up and
   2.2 s down.

setBfree's Leslie defaults are horn 0.67/7.06 Hz, drum 0.6/5.96 Hz, with a
drum that spins up far slower (4.1 s) than it spins down (1.4 s), the reverse
of the block. Those are a model's defaults, so nothing was changed; a
recording of a Leslie 122 switching speed would settle it.

## Measured (app path, `suite_live`)

- C2 to C7, rest, dry: -30.3 to -32.5 dB.
- Across the drawbars the level holds within 0.6 dB and the centroid rises
  from 200 to 750 Hz, monotonic from the classic three upward (the soft end's
  16′ makes its low middle darker than the flute, as registered).
- Switching the rotors: the horn goes from 0.78 to 6.74 Hz within about 1 s,
  the drum from 0.6 to 5.4 Hz over about 5 s (block default slow rates).
- Drive: centroid +20 %, level held by the loudness trim.
- Percussion on C4: the 3rd harmonic 7 dB over the fundamental at onset,
  falling about 65 dB/s at rest (1.4 s to the floor), between the B3's fast
  and slow.
- The rotary block's Doppler is within 12 % of ±1.85 % at 6.75 Hz (`rust/dsp/tests/chain_rotary_motion.rs`).

## 1977

The rest position is a B3 as a 1977 session had it: 888000000 with soft third
percussion, the scanner on C3, a Leslie 122 on slow with its amp just breaking
up, in a wooden live room, on 2-inch tape at 15 ips. The attitude, "Two-inch
tape", in order: desk EQ (high-pass 30 Hz, -0.5 dB at 160 Hz, -1 dB at
420 Hz), a transformer console stage, a slow levelling amp, a 15 ips tape
(wow 0.03 %, flutter 0.02 %, bump +1.5 dB at 55 Hz, flat to 18 kHz, hiss
-86 dBFS) and a loudness trim.

The tape's oxide saturates at 0 dBFS (`saturation_db`), about 13 dB over the
organ's level (a hot 456 reaches 3 % distortion about 9 dB over 0 VU). In
`rust/dsp/src/chain/tape.rs`: NAB record pre-emphasis, `tanh`, then the exact
inverse, so small signals are unchanged and the top compresses first (at the
saturation level 1 kHz loses 2 dB with its third harmonic at -25 dBc; 10 kHz
loses 8-10 dB). A `saturation_db` of 30, the default, takes it out of the
path. At 1x, a 5 kHz tone 6 dB under saturation folds back at -74 dBc.

At rest the first note C4 at 0.7 is -21.9 LUFS with a 221 Hz centroid; a mixed
phrase is -21.3 LUFS with -11.2 dBFS peak. The console stage takes 0.9 dB off
the peaks and the tape 0.2-0.8 dB.

### Velocity

A tonewheel organ has no velocity: a key is nine switches. But a note edited
softer in the timeline has to sound different, so a softer note is a slower
press:

- **From 0.69 up nothing changes.** The computer keys send 0.7. Level never
  follows velocity.
- **Below 0.69 the key travels slower** (`contacts.press`): the contacts close
  in drawbar order from the 16′ up, the last up to 30 ms late, each switching
  over up to 2 ms, both in proportion to `1 - v / 0.69`.
- **Percussion is struck lighter**, down to 0.3 of its level at velocity 0.

Front dB / rise ms / first 30 ms Hz / level dB (`velocity_attack`; the measure
is defined in [the analog synth's
page](analog-synth.md#velocity-and-the-front-of-the-note)); the front here is
mostly the slow Leslie's swing:

| | 127, 96, keys 0.7 | 64 | 32 |
|---|---|---|---|
| C4 | 6.7 / 6.1 / 380 / -19.8 | 6.5 / 8.2 / 364 / -19.8 | 6.1 / 8.1 / 341 / -19.8 |
| C2 | 4.6 / 8.3 / 145 / -16.2 | 3.9 / 8.8 / 135 / -16.2 | 3.8 / 8.9 / 136 / -16.2 |
| C6 | 3.8 / 4.3 / 1323 / -22.9 | 3.7 / 3.5 / 1234 / -22.9 | 3.6 / 7.8 / 1142 / -22.9 |

The rise is uneven from step to step (the bars' phases), so
`velocity_attack.rs` holds brightness at every step and the rise end to end.

## Limits

- The key click's level has no recording to set it against; it is the physics
  of a step.
- Wiring crosstalk between a key's busbar wires is not modeled.
- The wheels are pure sines, with no gear-ratio tuning deviations (under a
  cent).
- The B3's "normal" percussion also lowers the organ's volume; not modeled.
- A host that plays a MIDI track through a track sound slot composes the chain
  from characters only, so the body would be missing. The stock suite offers
  no track sounds.

## Tests

`rust/instrument/tests/stock_organ.rs`, `live_tonewheel.rs` (live playing,
single-trigger percussion, drawbar glide, allocation-free notes),
`suite_variation.rs` (each press differs, the same press repeats);
`rust/dsp/tests/chain_blocks.rs` (the scanner and tape) and
`chain_allocations.rs`.
