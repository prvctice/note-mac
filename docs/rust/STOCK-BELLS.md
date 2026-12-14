# Bells (`note-bells`)

**Built on branch `suite/piano-bells`; not pushed.** One stock instrument that replaces
Glass, Vibraphone, Ice and Dream Glass: mallet bars that can bloom into a pad. Modal family;
`rust/instrument/suite/note-bells.json`. The old ids stay compiled for old songs.

## Controls

| macro | label | 0 | 1 | rest | what it moves |
| --- | --- | --- | --- | ---: | --- |
| `pad_x` | Struck to bloom | struck | bloom | 0.12 | the bar's material (vibraphone 1:4:9.92 until 0.36, then celesta/glass free bar 1:2.756:5.404:8.933), the bloom pairs (from 0.3), the motor's depth (gone by 0.36), the damper (90 ms at struck to 1.8 s at bloom), the bloom's filter darkening |
| `pad_y` | Close to shimmer | close | shimmer | 0.3 | tape wear and drive (close) to air, chorus and width (shimmer); motor rate 3.6 to 6.4 Hz; the bloom pairs' detune 4 to 7 cents; the voice's stereo spread |
| `k1` | Mallet | soft | hard | 0.4 | upper-mode levels and their velocity response, attack 4.5 to 1.2 ms, the voice lowpass, a contact tick |
| `k2` | Decay | short | long | 0.5 | every mode's decay (fundamental x0.35 to x2.6, upper modes x0.55 to x1.5) and the release |
| `k3` | Space | room | hall | 0.35 | reverb size, decay (0.7 to 5.5 s), predelay, early reflections and mix; the roof echo |

Rest is the basement-tape position: a struck vibraphone with a touch of celesta, the motor
turning, a softish mallet, a little tape (5 dB tape drive, slow wow, -83 dB hiss), a real
wooden room.

Where the old sounds sit (for the migration table): **vibraphone** pad (0, 0.35), Mallet 0.45,
Decay 0.45, Space 0.3; **glass** pad (0.36, 0.2), Mallet 0.6, Decay 0.4, Space 0.35; **ice**
pad (0.9, 0.15), Mallet 0.2, Decay 0.7, Space 0.5; **dream-glass** pad (0.85, 0.75), Mallet
0.45, Decay 0.75, Space 0.8.

## New engine piece: the `motor` chain block

`rust/dsp/src/chain/motor.rs`, attitude field, cost 2.3 units (measured 1.8). A vibraphone's
motor turns every disc on one shaft, and a disc closing a resonator removes the resonator's
reinforcement of its bar's fundamental while the upper modes barely change. The old
Vibraphone's tremolo was a per-voice LFO restarted at every onset and applied to every partial
alike. The block runs on the bus, so every note shares one rotation; it splits at `crossover`
(12 dB/octave SVF and its exact complement) and modulates the low band by `depth` and the high
band by `depth * upper`; `rate` glides with a 0.35 s time constant (the motor's inertia), and
`spread` offsets the right channel's phase by up to a quarter turn. Parameters: `rate` 0-12 Hz,
`depth`, `crossover` 150-5000 Hz, `upper`, `spread`, `mix`. Backward compatible: a new `Kind`
variant, schema and catalog entries; no existing block changed. Known answers in
`rust/dsp/tests/chain_blocks.rs` (`motor_*`: pass-through at depth 0 within 1e-6, -8 dB swing
at depth 0.6 in the low band and -1.1 dB above it, ten minima in 2 s at 5 Hz, the same gain
whenever a note enters, a click-free glide 1 to 8 Hz, the quarter-turn spread), and it is in the
allocation proof (`chain_allocations.rs`).

## References and what they are praised for

- **Vibraphone** (the Musser M55 most libraries record; Arturia Augmented MALLETS, the tuned
  percussion in Spitfire's and Native Instruments' orchestral libraries, dedicated vibraphone
  libraries): a motor with variable speed whose throb is deep on the fundamental, soft to hard
  mallets, a damper pedal that really stops the bars, long low notes.
- **Celesta** (Spitfire's celeste, orchestral-library celestas): a music-box sparkle on a felt
  hammer strike, fast clean decays, pedal ring.
- **Glass and crystal** (glass sources in Augmented MALLETS and similar libraries), and
  Arturia's morphing of struck sources into evolving synth layers with one macro: Bells'
  struck-to-bloom axis is the same idea inside one voice.
- **Keyscape** is praised across its instruments for mechanical and release noise; that is the
  gap Bells does not close (below).

Measurable behaviours: bar mode ratios; pitch; T60 by key and its control; velocity and mallet
to spectral centroid and partial balance; motor rate, depth, band weighting and shared phase;
damper drop after the key up; stereo image; loudness across the range; aliasing.

## Measured (`render-phrase bells measure`, the voice alone unless noted)

| behaviour | Bells | the old sound |
| --- | --- | --- |
| struck partials (C4, v 1) | 1 : 4.009 (-8 dB) : 9.92 (-29 dB) | Vibraphone 1 : 4.009 (-15 dB) : 9.81 (-41 dB) |
| glass point (pad x 0.36) | 1 : 2.755 (-8 dB) : 5.397 (-21 dB) : 8.936 (-29 dB) | Glass: harmonic 1 : 2 : 4 : 6 |
| pitch, F3-C8, every pad | within 0.8 cents | |
| T60 of the fundamental, F3 / F4 / F5 / F6 | 5.9 / 4.8 / 3.6 / 2.9 s; Decay short 1.4-0.7 s, long 10.5-5.2 s | |
| brightness, hard vs soft (0-60 ms centroid) | x1.29 rest, x1.49 struck, x1.41 bloom | Vibraphone x1.08, Glass x1.00, Ice x1.01, Dream Glass x1.27 |
| level, hard vs soft | 15.4 dB | Vibraphone 6.4, Glass 4.2, Ice 8.8, Dream Glass 10.2 dB |
| Mallet soft vs hard at full velocity (C5 centroid) | 567 to 1040 Hz (x1.83) | none |
| motor, F4 at the struck end: swing on the fundamental / fourth partial | 6.2 / 2.0 dB at 4.5 Hz; 11.3 / 6.8 dB at 6.0 Hz shimmer; rest 4.2 dB | Vibraphone 4.4 dB on every partial, 5.2 Hz |
| motor phase, two notes 0.29 s apart | 0.05 cycles apart (one shaft) | Vibraphone 0.38 cycles (voice LFOs) |
| damper: 30-80 ms after the key up | struck -7.4 dB, rest -4.1, bloom -2.1 | Vibraphone -2.1 dB |
| loudness spread F3-C8 | 2.4 dB (bloom 5.1) | Ice 12.0, Glass 3.6 dB |
| stereo correlation of the ballad | 0.66 rest, 0.28 bloom + shimmer | Vibraphone 1.00, Ice 1.00, Glass 0.98 |
| aliasing (C7 and C8 at 48 vs 96 kHz) | none (-89 dB) | |
| cost | voice 31/48, bus 72/160 | |

## Gaps not closed

- **The motor's crossover is fixed** (1.1 kHz): below about F#4 a bar's fourth partial is
  under it and throbs like a fundamental. A key-tracked split needs a voice-scope band filter
  driven by the bus's phase; not built.
- **No noise in the modal family**: the mallet's contact is a short inharmonic sine (15.7 f0,
  8-18 ms), not a felt or rubber burst; no damper-bar thump, pedal noise or dead strokes.
- **The damper is the release fade**, shaped by the pad, not a modelled damper; half-pedal is
  the host's sustain pedal only.
- The motor freezes while the bus is idle (an idle chain stops), so after silence it restarts
  where it stopped rather than where a turning shaft would be. Inaudible.
- Celesta has no wooden resonator box or action noise; it is a free bar with a hard mallet.
- Shimmer is chorus, width, air and a faster motor, not an octave-up shimmer reverb.
- Tuned by measurement, not by ear.

## Demos

`render-phrase bells --out <dir>` writes 15 demos matched to -16 LUFS plus `index.md`,
`index.json` and `measurements.json`: the ballad at rest, at each pad corner and at the glass
point; a motif five times per knob (0, 0.25, 0.5, 0.75, 1); and the same ballad on vibraphone,
glass, ice and dream-glass for A/B.

## Tests

- `rust/instrument/tests/stock_bells.rs`: schema, compile, budgets, the five macros and their
  rest, every macro changes the voice or its chain, note starts at any setting do not allocate.
- `rust/instrument-lab/tests/bells.rs`: pitch and no release click over the range at three pad
  positions, no aliasing, bar ratios at both materials, Decay and Mallet, the motor's band
  weighting, rate and shared phase, the damper, Space and shimmer, a loud chord under -1 dBTP.
- `rust/dsp/tests/chain_blocks.rs` (`motor_*`) and `chain_allocations.rs`.

## Per-strike variation (merged later the same day)

The mallet partials vary per strike with `rand`, `rand2` and `rand3` (the strike position and
the mallet's contact): the fundamental ±0.4 dB, the bar's upper partials ±1.2 dB, the contact
tick ±2.5 dB, so repeated notes are never copies.
