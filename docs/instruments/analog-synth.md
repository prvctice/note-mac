# Analog synth (`note-synth`)

A monosynth-style analog voice that speaks at once: leads, synth bass,
plucks, stabs and brass-like chords. Not a pad (the suite has Waves for
that). General MIDI program
81 (Lead 1, square: GM's first synth lead).

## What makes it an analog voice, and where each is in the engine

- **Oscillators** (a modal source, three wavetable modes and a sine):
  a sawtooth, a second sawtooth 6 cents above it, and a pulse made the way
  analog voices make one, from that saw minus a copy of itself 0.3 of a
  cycle later (pulse width 0.3: harmonic `k` of the pulse
  `sin(pi k 0.3)`, so the 2nd is strong and no harmonic is missing near
  the bottom), and a sine sub an octave down (-1 dB re the fundamental at
  C3). Each oscillator drifts (1.5 cents at 0.4 Hz, per voice), the
  instability of a voice whose oscillators are not locked.
- **The ladder** (`dsp::synth`, a `ladder` block first in the voice's
  chain): a four-pole transistor ladder, solved
  with zero-delay feedback and run at twice the sample rate. Resonance
  feeds the output back inverted: a peak at the cutoff, the lows thinning
  (gain at DC `1 / (1 + k)`), and past k about 4 it rings by itself.
  It saturates where a ladder does: the input pair (`tanh`, knee at
  `1 / drive`) and every stage (each stage's current is `tanh` of the
  difference between its input and output: a stage asked to move fast
  slews), linearized per step at the last step's operating point so the
  loop stays solvable in closed form. Its cutoff follows the key at half
  an octave per octave (`(hz / 261.63)^0.5`).
- **The filter's own envelope** (ADSR in octaves added to the cutoff;
  depth 2.5-3.5 octaves, more with velocity) and **the amplifier's**
  (ADSR), both evaluated every 8 frames (0.17 ms), the amplifier's gain
  ramped between. A pluck snaps open and shuts; brass swells.
- **Mono and legato on Glide**: at Glide 0 the synth is polyphonic (chords,
  stabs) and nothing slides. **Turning Glide up makes it a one-note-at-a-
  time instrument** (the display says so when the knob is touched): a
  note played while another is held on the same track takes that voice
  over, its envelopes running on (no retrigger), its oscillators sliding
  to the new key over the glide time (exponential, a third of it to 1/e)
  and its key-tracked filter following. It plays the most recent key still
  down: let go of the newer key while an older one is held and it slides
  back to the older one, envelopes running on (trills, hammer-ons, lines
  that roll from key to key); it stops only when the last key is let go
  (the host keeps each mono voice's keys in order on a small fixed stack).
  A note after a full release starts fresh, on its own pitch. The mode is read when a note starts, so turning Glide up while a
  chord rings never cuts it; the next note plays mono. (Engine:
  `Command::Legato`; the host keeps each mono voice and the keys it plays;
  the format's `mono` ladder field, `clamp(k2 * 1000, 0, 1)` here.)
- **The desk and tape** (the attitude, "basement tape" lightly): low cut
  at 30 Hz, +1 dB low shelf, -2 dB above 8 kHz, a tube stage the Drive
  knob pushes (16 to 34 dB; the block keeps its loudness), the tape, a
  gentle glue compressor.
- **The room**: small and close in the reverb's terms (size 0.25,
  decay 0.5 s, mix 0.10), lows kept and centered (`low_cut` 20,
  `mono_below` 140, `bass_ratio` 1.0).

## Engine: the ladder (`dsp::synth`)

`State::process(x, t, released, rate)` per frame: envelopes and the
cutoff's coefficient every 8 frames, the ladder twice per frame (2x),
the output times `output` (the voice's level, set apart from how hard the
saturation is driven). Unit tests (`synth::tests`): the DC gain is
`1 / (1 + k)` within 3 % for k 0-3; past k = 4.3 a single impulse rings
on at the cutoff (1000 Hz within 5 %, its level held by the saturation);
the cutoff swept 20 Hz-20 kHz and back every 20 ms under a full saw at
k = 4 stays finite and under 4.0.
Format (`note.instrument-1` schema, `ladder` block): `cutoff`,
`env_octaves`, `resonance` 0..4.5, `drive` 0.05..20, `output` 0..16,
`filter_env` and `amp_env` (`attack`, `decay`, `sustain`, `release`),
`glide`; every field a note expression.

**Cost**: sixteen synth voices, 2 s of audio, 17.1 % of one core
(`no_alloc_partials.rs` prints it; the Waves take 26 %, the Clav 11 % on
the same bench), about 1.1 % per voice. Starting, playing and releasing
them allocates nothing.

## Controls (why these)

What a player of a monosynth reaches for: the cutoff, the envelope's
shape, the resonance, the portamento, how hard it is driven.

- Pad x, **Dark to bright**: the cutoff, 1.5 f0 + 100 Hz x 110^x at
  middle C (tracking the key at half an octave per octave): x 0 keeps the
  fundamental and little else (a round, dark note in tune); 1 is open
  (11 kHz at middle C).
- Pad y, **Pluck to brass**: the two envelopes together. Pluck: filter
  attack 1 ms, decay 0.16 s, sustain 0; amplifier sustain 0, decay 0.5 s.
  Brass: filter attack 150 ms, decay 0.8 s, sustain 0.45; amplifier
  attack 35 ms, sustain 0.9. Between, a held note keeps more of itself
  the higher it goes.
- **Resonance** (k1): feedback 0 to 4.2 (the edge of self-oscillation).
  The ladder's thinning of the lows (up to 7 dB) is made up in its
  output (`7 k1 (2 - k1)` dB), so the knob is a ring, not a fader.
- **Glide (one note at a time)** (k2): 0 is polyphonic, no slide; above
  0 mono and legato, the slide 0 to 0.4 s (quadratic, so the first half is
  fine portamento). Why one knob: on a monosynth
  portamento and mono go together. The other synths have the same knob as
  their own control (`glide`).
- **Drive** (k3): into the ladder (drive 0.7 to 5.6: its peaks squash,
  its level made up by `8^(k3/4)` in the output) and the desk's tube
  (16 to 34 dB): grit after the filter.

Measured through the app path (C3, v 0.7, held 1.5 s; "late" 0.6-1.4 s,
share of the spectrum's power):
- Dark to bright: late power above 3 kHz -57.7 → -16.3 dB, then 8-16 kHz
  -68 → -27 dB over the top 0.4; level -21.0 ± 0.1 dB above 0.1 (x 0:
  -22.8).
- Pluck to brass: at 1.2 s the pluck is 71 dB down from its peak, the
  brass 5 dB; the brass's power above 3 kHz rises from -35.5 dB in the
  first 60 ms to -29.8 at 0.1-0.3 s (the swell); the pluck's falls from
  -30.0 to -43.7 (the snap).
- Resonance: the harmonic nearest the cutoff (h6) -20.5 → +10.5 dB re h1,
  smoothly (h5 -17.3 → +2.1); level -20.1 to -21.2 dB over the travel.
- Drive: on a dark note (x 0.15) h5 -46.5 → -25.9 dB re h1, rising from
  0.2; at rest h12 -46 → -26; level within 1.1 dB; in the voice alone the
  crest factor 6.9 → 3.8 dB.
- Glide: C3 then C4 at 0.7: the second note's pitch 152 Hz at 10 ms,
  241 Hz at 120 ms, on pitch by 0.3 s.
All monotonic, 0 and 1 accepted, no dead zone (Drive's first tenth moves
least).

## Live: a held note follows the pad and knobs

The ladder's `cutoff`, `env_octaves`, `resonance`, `drive` and `output`
are marked `live`: when the track's controls move, every held note of
the track re-evaluates them in its own context (its key, velocity) and
glides to them with a 20 ms time constant at the envelopes' control rate
(engine: `Command::Live`; the renderer keeps each custom note's start so
it can re-evaluate; the host sends `CommandPort::live` for the track). So
dragging Dark to bright on a held note sweeps its filter, Resonance rings
it up, Drive pushes it. Measured: C3 brass, Dark to bright 0.1 to 0.9 at
0.5 s, h16 re h1 up more than 10 dB and within 3 dB of a note played
there; the top octave's worst 2 ms frame through the move within 6 dB of
that note's (no click, no zipper; `stock_synth.rs`); through the app,
sweeping the pad 0-1-0 over 3 s on a held C3 the power above 1.5 kHz
runs -58 to -10 to -62 dB. Nothing allocates. A control moved with no
note held plays the next note as before.

## Rest sound and level

Rest: pad (0.35, 0.35), Resonance 0.4, Glide 0, Drive 0.25: a short
bright-then-settling note that holds at about half its attack, the kind
of patch a synth player starts from. At the laptop keyboard's velocity
the note is within 6 dB of its peak in its first 5 ms.

Level through the app at v 0.7, K-weighted over 1.5 s held and the
40-120 Hz band (dB): C2 -21.6 / -20.2, C3 -22.1 / -30.8, C4 -21.8 /
-47.1, C5 -22.2, C6 -19.9; even across the keyboard within 2.3 LU. The
Piano on the same measure: C3 -25.4, C4 -22.0, C5 -24.9; the Electric
piano -20.8, -21.7, -25.2; the Clav -26.0, -26.2, -27.4; the Organ
-16.8 (sustained). So the synth sits between the Piano and the Electric
piano, under the Organ. As synth bass (C2) its low band is -20.2 dB,
between the Basement kit's kick (-22.0) and the Boom kit's (-18.8), and
above the Bass's E1 (-23.2): a synth bass a little fuller than the
fingered one, as it should be. Velocity: 0.2 → 1.0 is 2.6 LU and
0.8 → 3.8 octaves of filter envelope at rest (a synth's velocity is mostly
brightness).
Tested for clicks and aliasing: no non-harmonic component above -58 dB
re the strongest harmonic at C6 and C7; the onset is the bright wave
itself.

## Tests

`stock_synth.rs` (the voice alone): it speaks at once (first 5 ms within
6 dB of the peak); the filter snaps (pluck: h8 re h1 falls more than
15 dB from 30 to 300 ms) or swells (brass: rises more than 3 dB from 25
to 120 ms); dark to bright opens it (h8 re h1 +20 dB dark to middle,
h16 +15 dB middle to bright); resonance rings (h3 re h1 +12 dB with the
cutoff there) within 3 dB of level; glide slides to a legato note and
arrives only for legato notes (a note after a full release starts on its
pitch); drive squashes (crest -2 dB) within 3 dB of level; a held note
follows Dark to bright with no click or zipper. Through the host
(`player_controls_tests.rs`): with Glide up a note over a held one takes
it over (C3 more than 15 dB down while both keys are held, C4 sounding,
sounding on after the first key is let go), at 0 both sound; hold C3,
add E3, let E3 go: C3 sounds again from the same voice with no new attack
(its 20 ms level never more than 6 dB under the held note's), and the
reverse order keeps E3; turning
Glide up under a ringing chord changes its level by under 3 dB.
`no_alloc_partials.rs`: no allocation, cost printed. `suite.rs`,
`player_controls_tests.rs` and the JS suite lists include it.

## Limits



- No LFO on pitch or cutoff (vibrato, wah); the drift is the only
  movement.
- Measured against nothing recorded: no clearly licensed analog-synth
  multisample was used; the ladder's behavior is the published circuit
  model's (DC gain, self-oscillation, saturation), checked by the tests.

## 1977

The rest position is an analog synth voice as a 1977 session had it: a saw, a
pulse and a sub through the transistor ladder, on the dark side with some
resonance, a warm tube drive on the way to the desk, on 2-inch tape at 15 ips.

**Glide stays at zero (chords) at rest.** The first note sounds the same
either way. With Glide just above zero the instrument is one note at a time,
and a chord quietly keeps only its last key, which on first contact reads as
broken. A mono lead or bass voice is one turn of the knob away, and poly
analog synths were in 1977 studios too.

**The rest settings.** Dark to bright 0.35 (the resting cutoff, before the
envelope, about 0.91 kHz at middle C and 0.56 kHz at C3) and Resonance 0.4:
darker, with a little more of the filter's ring. The attitude, "Desk and
two-inch tape": desk EQ, tube stage (20.5 dB at rest), transformer console
stage, levelling amp, 15 ips tape (wow 0.03 %, bump +1.5 dB at 55 Hz, flat to
18 kHz, oxide saturating at -5 dBFS), then a small wooden room.

At rest (`suite_live`) the first note C3 at 0.7 is -28.4 LUFS with a 256 Hz
centroid; a mixed phrase is -22.6 LUFS with -16.1 dBFS peak. On the phrase the
tape's saturation takes 0.7 dB off the peaks and the console stage 0.4 dB.

### Velocity and the front of the note

**The measure** (`instrument-lab` `attack`; the example `velocity_attack`
prints it): one note held 1.2 s through the app's engine path, from where it
is first heard (-40 dB of its peak): (a) the front, the peak of the one-period
RMS in the first 150 ms over the RMS from 300 to 500 ms; (b) the 10-90 % rise
of that RMS; (c) the spectral centroid of the first 30 ms, and its octaves
over the centroid at 300 ms; (d) the RMS of the first second.

**What makes a first note hard.** Measured at E3, velocity 0.7, with Dark to
bright 0.23, Pluck to brass 0.10, Resonance 0.67, Glide 0.30 and Drive 0.84:
a filter envelope opening 3.5 octaves in 2.4 ms, from a dark cutoff (0.48 kHz)
to about 5.3 kHz over a resonant ladder, the amplifier full in 1.3 ms and
falling to 0.28 of it, and the tube stage at 31 dB meeting that loudest,
widest-open moment. The front stood 8.5 dB over the note and rose in 2.6 ms.
It was not a click (the amplifier ramps from zero and glide retriggers
nothing), and not the output limiter (at most 0.45 dB of reduction).

So the definition lets velocity shape the front, as a period synth's velocity
to filter envelope does:

- the filter envelope's depth follows velocity
  (`lerp(3.5, 2.5, pad_y) * (0.15 + 1.05 v^1.45)` octaves);
- both envelopes' shortest attacks are a few milliseconds longer and slow
  down at low velocity (filter `+ 0.002 + 0.058 (1 - v)^2` s, amplifier
  `+ 0.0015 + 0.02 (1 - v)^2` s).

Front dB / rise ms / first 30 ms Hz (octaves over the note) / level dB,
measured with a slightly earlier form of the two laws (depth
`0.3 + 0.9 v^1.5`, filter attack `+ 0.003 + 0.04 (1 - v)^2`):

| | 127 | 96 | 64 | 32 | keys 0.7 |
|---|---|---|---|---|---|
| C4 rest | 7.0 / 6.7 / 2279 (+1.38) / -23.4 | 7.0 / 8.3 / 1678 (+1.10) / -24.0 | 6.6 / 12.0 / 1218 (+0.80) / -24.7 | 6.5 / 18.6 / 887 (+0.46) / -25.6 | 7.0 / 9.1 / 1564 (+1.03) / -24.1 |
| C2 rest | 4.4 / 6.9 / 870 / -20.5 | 4.0 / 9.0 / 583 / -21.1 | 3.6 / 17.0 / 388 / -21.9 | 4.1 / 24.6 / 294 / -22.8 | 3.7 / 9.9 / 540 / -21.3 |
| C6 rest | 8.0 / 6.2 / 4162 / -23.9 | 8.2 / 6.9 / 3835 / -24.5 | 8.2 / 10.5 / 2945 / -25.2 | 8.1 / 15.9 / 2368 / -26.1 | 8.2 / 8.1 / 3668 / -24.6 |
| E3, settings above | 7.9 / 2.6 / 2207 (+2.46) / -22.9 | 6.3 / 3.1 / 1991 / -23.5 | 5.8 / 11.3 / 1638 / -24.3 | 5.6 / 16.8 / 950 / -25.3 | 6.2 / 5.2 / 1916 (+2.34) / -23.7 |

Every step down in velocity is duller and slower
(`rust/instrument-lab/tests/velocity_attack.rs`). With Drive high the tube
stage, not the filter, sets most of the brightness.
