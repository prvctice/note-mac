# Waves (`note-waves`)

A warm string-machine and poly-synth pad: two detuned saws, a triangle and a
sub through a slow-opening filter, with a chorus ensemble, oscillators that
never quite sit still, 2-inch tape and a steel plate. It is an invented
instrument, judged against what good analog pads do, not one recording.
Definition: [note-waves.json](../../rust/instrument/suite/note-waves.json).

## Controls

| control | label | 0 → 1 | rest | what it moves |
| --- | --- | --- | ---: | --- |
| `pad_x` | Glow | warm → glowing | 0.25 | the filter opens and upper partials bloom in |
| `pad_y` | Motion | still → evolving | 0.4 | an outer unison pair (±11 to 19 cents), a wandering filter and image, the ensemble |
| `k1` | Swell | | 0.45 | how slowly it opens and lets go |
| `k2` | Drift | | 0.2 | each oscillator's own wander, detune per key, tape wobble and wear |
| `k3` | Space | | 0.45 | the plate's length and level, and a faint echo |
| `glide` | Glide (one note at a time) | | 0 | above 0, one note at a time: a held note slides to the next key over 0 to 0.4 s, its filter and level moving with it |

Glow is the first thing wanted from a pad, how much it shines. Motion takes it
from a steady analog pad to one that never sits still. Swell is how it answers
the hands. Drift is the worn tape and analog wobble. Space is depth.

Each note also varies: the saw pair's detune by ±1.25 cents and the glow
layers' times by ±20-25 %. Old Waves songs open at Glow 0.35, Motion 0,
Swell 0, Drift 0, Space 0.25.

## Measured (app path, `suite_live`)

- Aliasing: none measurable. Energy off the harmonic series on held notes:
  C6 -87 dB re the total, C7 -100, G7 -105, C8 -106.
- No zipper while controls move: each swept 0 → 1 → 0 over 8 s under a held
  chord leaves the content above 8 kHz at -80 to -92 dBFS, moving as still.
- Voice stealing is smooth: 28 keys 80 ms apart, no frame above 12 kHz more
  than 15 dB over its surroundings.
- Velocity sets level and the filter's cutoff over the note, so a softer note
  is darker as well as quieter.

## Level across the keyboard

The voice holds one spectral shape at every pitch (the filter tracks the note
fully), so at one RMS level high notes move into frequencies the ear weighs
more: K-weighting (ITU-R BS.1770) reads C7 6.4 dB louder than C2. Changing the
filter's key tracking does nothing to that (100 %, 70 %, 50 % and 35 % were
within 0.6 dB), because the energy is in the lowest harmonics. So the voice's
level falls 1.8 dB an octave above C4 and rises as much below
(`pow(261.63 / hz, 0.3)`), held inside C1-C8.

K-weighted, held, v 0.7 (measured before the 1977 settings):

| | C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 |
|---|---|---|---|---|---|---|---|---|
| voice alone, flat level | -31.6 | -28.6 | -25.1 | -25.1 | -25.9 | -24.5 | -22.2 | |
| voice alone, with the law | -26.4 | -26.3 | -24.4 | -25.4 | -27.6 | -27.9 | -27.3 | -28.6 |
| app, flat level | -34.3 | -28.8 | -26.0 | -25.1 | -22.1 | -21.9 | -19.3 | |
| app, with the law | -29.7 | -27.1 | -25.4 | -25.4 | -24.4 | -24.4 | -22.9 | -28.6 |

What rises in the app path is the moving resonant filter lifting C5-C7; it is
the attitude's character. C1's fundamental and sub (16 Hz) sit under the
speakers' high-pass.

## Drift per voice

Drift on the tape and ensemble alone moves every voice together; an analog
polysynth's oscillators wander each on their own. The modal voice takes
`drift` (cents RMS, bandwidth): every oscillator of every note follows its own
seeded random walk (white noise through two one-pole lowpasses, stepped every
64 frames and glided, started in its stationary spread). The Waves use
`lerp(0.5, 4, k2)` cents at 0.3 Hz; a held C4's sub measures 0.64, 1.77 and
4.08 cents RMS at Drift 0, 0.35 and 1. The shared tape wow is on top. Cost:
about 25 multiply-adds per note per 64 frames.

## Engine blocks

- **Attitude**, "Ensemble and two-inch tape": `motion`
  (`rust/dsp/src/chain/motion.rs`: a lowpass per channel whose cutoff moves by
  up to `depth` octaves, a sine blending into random wander through `drift`,
  the right channel behind the left, and a drifting pan), the ensemble chorus,
  EQ, a transformer console stage, a levelling amp, a 15 ips tape whose wear
  grows with Drift (wow 0.03-0.38 %, top 18 to 7.5 kHz, hiss -90 to -80 dB),
  and width.
- **Environment**, "Plate": a tape echo and the `plate` block.

### The plate

`rust/dsp/src/chain/plate.rs`. A steel plate is not a room: its bending waves
travel faster at higher frequencies, so highs reach the pickups first (for
0.5 mm steel over 1.5 m, 150 Hz arrives about 25 ms after 6 kHz); it has no
early reflections and dense echoes from the start, and a damping pad sets its
decay. The block: mono drive cut below `low_cut` and above 12 kHz, predelay,
first-order all-passes fitted to the plate's `f^(-1/2)` group-delay law
(within 2 % from 150 Hz to 6 kHz), eight copies on the drive and one in each
of eight loops (7-21 ms, Hadamard-mixed), a damping shelf per loop, and two
pickups as two sign patterns. A loop holds only a fraction of one crossing's
dispersion: the full law in each would cost eight times as much, and after a
few passes the tail is as smeared either way. Cost 75 ns a frame.

Decay is `lerp(1.2, 4.5, Space)` s (2.7 s at rest), predelay 25 ms, damping
above 5 kHz, send cut at 150 Hz. Tests in `chain_blocks.rs`: the dispersion
law within 2.5 %, decay within 12 %, damping, level within 0.1 dB of the
room reverb's at the same decay and mix, no clicks.

## 1977

The rest position is a string-machine and poly-synth pad as a 1977 session had
it: dark and slow to open, the ensemble clearly on, sent to a plate rather
than a hall. The ensemble's wet signal carries no bass (180 Hz high-pass) and
the plate's send is cut at 150 Hz, which keeps the low end clean under a full
arrangement.

At rest (app path) the first note C4 at 0.7 is -32.3 LUFS with a 338 Hz
centroid; a mixed phrase is -27.1 LUFS with -15.6 dBFS peak. The tape's
saturation and the console stage take 0.7 and 0.5 dB off the peaks.

### Velocity and the front of the note

The measure is defined in [the analog synth's
page](analog-synth.md#velocity-and-the-front-of-the-note): front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB.

The pad has no hard front at any velocity (the first 150 ms sit 5 dB under the
held note). C4: velocity 127 -5.6 / 110 / 573 / -29.7; 32 -4.6 / 104 / 682 /
-34.9; computer keys (0.7) -5.4 / 104 / 592 / -31.4. Lower velocities read
brighter in the first 30 ms only because tape hiss sits under the quiet swell;
without hiss C4 reads 387 / 339 / 329 / 293 Hz at 127 / 96 / 64 / 32. The rise
reading covers the first 150 ms only, so it does not show the swell.

## Limits

- A sustained modal mode (no `decay`) ignores its `attack`
  (`Mode::amplitude` in `rust/dsp/src/lib.rs`), so velocity cannot slow the
  oscillators' own attacks, and the written attacks of the outer pair and the
  glow layers are not heard. Fixing it would change the pad at rest.
- The room averages the moving filter and the voice's lowpass limits the upper
  band, so the motion is modest. Bigger motion needs a per-voice filter LFO,
  which the modal family cannot express.

## Tests

`rust/instrument/tests/stock_waves.rs` (the level law, Drift's cents).
