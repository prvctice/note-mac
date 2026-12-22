# Bells (`note-bells`)

Mallet bars that can bloom into a pad. At rest it is a vibraphone with soft
yarn mallets and the motor turning slowly, miked close in a wooden room, on
2-inch tape at 15 ips. Along the pad it becomes celesta and glass bars, then
slow detuned glass partials (the bloom). One instrument stands where Glass,
Vibraphone, Ice and Dream Glass did; the old ids stay compiled for old songs.
Definition: [note-bells.json](../../rust/instrument/suite/note-bells.json).

## Controls

| control | label | 0 → 1 | rest | what it moves |
| --- | --- | --- | ---: | --- |
| `pad_x` | Struck to bloom | struck → bloom | 0.12 | the bar's material (vibraphone 1 : 4 : 9.92, fully celesta/glass free bar 1 : 2.756 : 5.404 : 8.933 by 0.36), the bloom partials (from 0.3), the motor's depth (gone by 0.36), the damper (90 ms struck to 1.8 s bloom), the bloom's filter darkening |
| `pad_y` | Close to shimmer | close → shimmer | 0.15 | EQ, the motor (3.6 to 6.4 Hz), a slow chorus, width, the bloom's detune (4 to 7 cents), the voices' stereo spread |
| `k1` | Mallet | soft → hard | 0.25 | upper-mode levels and their response to velocity, attack 4.5 to 1.2 ms, the voice lowpass, a contact tick at 15.7 times the note |
| `k2` | Decay | short → long | 0.5 | every mode's decay and the release |
| `k3` | Space | room → hall | 0.35 | reverb size, decay (0.6 to 3 s), predelay, early reflections and mix, and a faint echo |

The mallet partials vary with each strike (the fundamental ±0.4 dB, the upper
partials ±1.2 dB, the contact tick ±2.5 dB), so repeated notes are never
copies.

Old songs open at these positions (`suite::MIGRATIONS`, as `pad_x`, `pad_y`,
`k1`, `k2`, `k3`): vibraphone (0, 0.35, 0.45, 0.45, 0.3), glass (0.36, 0.2,
0.6, 0.4, 0.35), ice (0.9, 0.15, 0.2, 0.7, 0.5), dream-glass (0.85, 0.75,
0.45, 0.75, 0.8).

## Reference

University of Iowa Musical Instrument Samples, vibraphone (Andrew
Thierauf, 2013, anechoic chamber, 24-bit 44.1 kHz stereo), "sustain" at
pp, mf and ff, one note per semitone: <https://theremin.music.uiowa.edu/MISvibraphone.html>.
Terms: "freely available on this website and may be downloaded and used
for any projects, without restrictions." Used for measurement only. Notes
were split at the onset where a narrow band round the fundamental rises
15 dB in 30 ms within 12 dB of its maximum. A3 (57) to F6 (89) segmented
cleanly; the low file did not and is not used. The recordings have no motor
(the fundamental's level swings 0.1-0.8 dB with no period). No celesta or
glass recordings were used, so that end of the pad is not judged against one.

## Decay

The fundamental's decay is the measured one, `3 + 0.05 (key - 57)` dB/s (at
least 2.5), and the 4x overtone's `7 + 1.4 (key - 57)` rising to D5 and
`- 2.2` per key above E5, both at the Decay knob's middle. The knob scales
the time from x0.24 to x1.76. A bar's damping does not depend on the strike:
pp and ff agree within 0.5 dB/s.

Fundamental decay, dB/s, least squares over 0.3-5 s, voice alone, v 0.7:

| key | A3 | D4 | F4 | A4 | D5 | F5 | A5 | D6 | F6 |
|---|---|---|---|---|---|---|---|---|---|
| vibraphone (mf) | -3.2 | -3.7 | -2.4 | -3.6 | -5.8 | -9.2 | -4.5 | -4.0 | -5.3 |
| pad x 0 | -3.0 | -3.2 | -3.3 | -3.6 | -3.8 | -3.9 | -4.2 | -4.4 | -4.7 |
| rest (x 0.12) | -4.1 | -4.4 | -4.5 | -5.0 | -5.3 | -5.4 | -5.8 | -6.1 | -6.4 |

The rest position is a third of the way to the celesta, so it rings a little
shorter than the pure vibraphone. The tuned overtone two octaves up (4.00x on
every bar) falls at 7 dB/s at A3, 20-35 at A4-F5 and 4-9 at C6-F6 on the
instrument; at pad x 0 the voice falls 7.9 (A3), 13.7 (D4), 23 (A4), 29
(D5-F5), 22 (A5), 12 (D6) and 5 (F6).

Decay laws not set from a recording made a held note last 4-8 s where the bar
rings for 20-30 s. Test: `stock_bells.rs`
`the_vibraphone_rings_as_long_as_a_vibraphone` (pad x 0, A3-F6: the
fundamental 2.4-5 dB/s, the 4x 4-40 dB/s).

## Modes and velocity

- The tuned overtone is 4.00x on every bar, as measured. The third mode is
  9.92x at pad x 0 and 9.59x at rest (measured 9.25-10.40, most near 10.0).
- Velocity changes level and brightness (the 4x at 30 ms: -21, -14, -9 dB re
  the fundamental for v 0.35, 0.7, 1.0) but not decay, as on the instrument.
- Pitch is within 0.8 cents from F3 to C8 at every pad position, and there is
  no measurable aliasing (-89 dB, C7 and C8 at 48 against 96 kHz).

## The motor

On a vibraphone a motor turns a disc at the mouth of the tube under each bar,
all on one shaft. The tube is tuned to the bar's fundamental, so each bar's
fundamental swells and fades whatever its pitch, and its tuned overtones do
not.

In the engine a modal mode can be carried by a tube (`tube` 0..1; the
fundamental has 1). The `motor` chain block
(`rust/dsp/src/chain/motor.rs`) with `per_bar` 1 leaves the sound alone and
hands its shaft (turn, speed with its inertia, depth) to the engine once per
block. Every voice on the bus scales its tube modes by
`1 - depth * tube * (1 - cos 2 pi turn) / 2`, so all notes share one rotation.
The shaft is mono.

Rejected: modulating the summed bus, split at a crossover. No split frequency
can separate a low bar's overtone from a high bar's fundamental. Swing at
4.4 Hz, dB peak to peak, no room, pad x 0:

| bar | fundamental, bus split | per bar | 4x, bus split | per bar |
|---|---|---|---|---|
| F3 (175 Hz) | 5.2 | 5.6 | 1.3 | 0.4 |
| D4 (294 Hz) | 5.2 | 4.8 | 1.4 | 0.6 |
| D5 (587 Hz) | 3.5 | 5.1 | 0.8 | 0.9 |
| D6 (1175 Hz) | 0.9 | 6.7 | 1.4 | 0.8 |

The 0.4-0.9 dB left on the overtone is the attitude's tape and chorus; the
voice's own overtone moves under 0.6 dB. Test: `stock_bells_motor.rs` (F3 and
D6: the fundamental swings 4-8 dB at the shaft's rate, the 4x under 0.6 dB).

## The mallet's knock

In its first 30 ms a recording carries a broadband knock (yarn mallet on bar)
about as strong as the fundamental. Measured from the strike (the first 1 ms
frame within 20 dB of the loudest in the first 0.4 s), energy away from the
bar's modes in the first 5 ms is 15-24 dB stronger on the instrument than in
a voice made of modes alone.

So the modal source has a `knock`: white noise through a broad band (flat
from 400 Hz to its `hz`, 6 dB an octave outside), falling by 1/e every
`decay` seconds from the onset, seeded per note (`dsp` `Knock`). The Bells'
is `0.3 v^2` at 3.5 kHz, 6 ms. Off-mode energy re the total in the 1, 2, 4
and 8 kHz octaves (A3, D4, A4, D5, A5; voice and attitude, no room):

| | 0-5 ms | 5-15 ms | 15-40 ms |
|---|---|---|---|
| Iowa mf | -29 -37 -37 -43 | -41 -45 -41 -48 | -28 -41 -37 -42 |
| Bells v 0.6 | -33 -29 -36 -50 | -38 -41 -45 -60 | -48 -53 -59 -65 |
| Iowa ff | -26 -32 -37 -40 | -36 -37 -37 -46 | -32 -31 -34 -44 |
| Bells v 0.85 | -29 -24 -29 -42 | -35 -36 -38 -53 | -45 -49 -57 -67 |

The knock is within 3-8 dB of the recording in the first 15 ms and gone by
40 ms. The 2 kHz octave reads high because the voice's upper modes count as
off-mode here; the 8 kHz octave is 7 dB under (a yarn mallet's contact is
shorter than 6 ms). The recording's 15-40 ms level is its room and noise
floor. Test: `stock_bells_knock.rs` (A4).

## 1977

The rest position is a vibraphone as a 1977 session had it. The attitude,
"Motor and two-inch tape", runs shape EQ, motor, a transformer console stage,
a levelling amp, a 15 ips tape (wow 0.03 %, hiss -86 dB, bump +1.5 dB at
55 Hz, flat to 18 kHz, oxide saturating at -11 dBFS, about 15 dB over the
bars' loudest level), two slow choruses and width.

- Mallet rests at 0.25: softer yarn, less upper mode and knock.
- Close to shimmer rests at 0.15, keeping the motor slow (about 4 Hz).
- Space rests at 0.35: at 0.3 the room took 3.6 dB off C4's held note, whose
  tail carries much of a sustained bar's level.

At rest (`suite_live`, the app path): the first note C4 at 0.7 is -37.0 LUFS
with a 283 Hz centroid; a mixed phrase is -31.2 LUFS with -18.3 dBFS peak.
The tape's saturation takes 2.1 dB off the mallets' peaks; the console stage
adds nothing measurable.

### Velocity and the front of the note

The measure is defined in [the analog synth's
page](analog-synth.md#velocity-and-the-front-of-the-note): front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB.

The mallet already follows velocity. C4: velocity 127 3.5 / 4.3 / 927 /
-30.0; 96 3.5 / 72 / 736 / -33.0; 64 3.5 / 81 / 567 / -38.1; 32 3.5 / 81 /
510 / -45.4; computer keys (0.7) 3.5 / 81 / 694 / -34.0. At C2 and velocity
32 the first 30 ms read brighter than at 64 only because tape hiss sits under
a front at -48 dB; without hiss the brightness falls at every step.

## Limits

- The motor does not change decay. An open tube takes energy from the bar
  faster, so the fundamental should decay a little faster while the disc is
  open; no measurement with the motor running was available to set it.
- The register below A3 is unmeasured, and so is the room.
- The knock is one noise burst; there is no damper-bar thump, pedal noise or
  dead stroke. The damper is the release fade shaped by the pad, and
  half-pedal is the host's sustain pedal only.
- The motor freezes while the bus is idle, so after silence it starts where
  it stopped. Inaudible.
- Celesta has no wooden resonator box or action noise; it is a free bar with
  a hard mallet.
- Shimmer is chorus, width, air and a faster motor, not an octave-up reverb.

## Tests

- `rust/instrument/tests/stock_bells.rs`, `stock_bells_motor.rs`,
  `stock_bells_knock.rs`: schema, budgets, controls and rest, decay, motor,
  knock, allocation-free note starts.
- `rust/instrument-lab/tests/bells.rs`: pitch and release over the range, no
  aliasing, bar ratios, Decay and Mallet, the motor's weighting, rate and
  shared phase, the damper, Space and shimmer, a loud chord under -1 dBTP.
- `rust/dsp/tests/chain_blocks.rs` (`motor_*`) and `chain_allocations.rs`.
