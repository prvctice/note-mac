# Strings (`note-strings`)

A bowed string section: cellos and basses at the bottom, violas in the
middle, violins at the top, three players to a note at rest. New in the
stock suite (branch `inst/suite`), General MIDI program 48 (0-based, as
every stock definition stores it: String Ensemble 1, number 49 in
the 1-based list). Not a string machine: no note is a sum of steady partials
with an envelope; every player's string is set going by a bow.

## The decision: simulate the stick-slip

The behaviours a listener hears in a real section were measured first on
recordings (VSCO-2 Community Edition violin, viola and cello section
sustains, CC0 1.0 by the repository's LICENSE, recorded by Versilian
Studios; 75 files, in `artifacts/strings-reference/`, never committed,
for measurement only):

- the first 40-160 ms are noise against the harmonics (the bow catching
  and scratching before Helmholtz motion settles), about 20 dB noisier
  than the held note;
- soft notes take hundreds of milliseconds to build, firm ones tens;
- each harmonic wavers 3-6 dB from 25 ms to 25 ms, the pitch 3-20 cents
  (vibrato through the body's resonances, players beating);
- the left and right channels are far from identical;
- the tone follows the bow (soft notes darker);
- low violin and viola notes have weak fundamentals (under the body's
  air mode).

A partial bank would have to invent the first two and the force
dependence as envelopes: the "string machine with better filters". So
each player's string is simulated: a digital waveguide driven by a bow's
friction (`dsp::bowed`, engine new in this phase).

## Engine: `dsp::bowed`

- **The string**: velocity waves from the bow to the bridge and back (the
  bow's position `beta` of the period) and to the finger and back, each
  inverted at its end; the bridge loses 2 % of every wave and its high
  frequencies (a one-pole low-pass at 16 harmonics of the note), the
  finger a third as much. The finger's line is read at a fractional delay
  (third-order Lagrange), so vibrato moves it smoothly; the low-pass's
  phase delay is taken off so the note is in tune. Strings shorter than
  96 or 48 samples a period run at 2x or 4x.
- **The bow** (McIntyre, Schumacher & Woodhouse 1983; Smith 1986): each
  sample the waves arriving at the bow give the string's velocity without
  it; the bow holds the string to its own velocity (sticking) while
  static friction allows, else the string slips against kinetic friction
  falling hyperbolically with the slip velocity (rosin: 0.8 to 0.3 over
  0.1 m/s). The slip velocity is a root of a quadratic; a slipping string
  keeps slipping while a slip balances the friction (Friedlander's
  hysteresis, which is also why a hard bow flattens a note a few cents).
  Nothing about the motion is prescribed: Helmholtz motion, the scratch
  before it, double slipping and the noise of a rough start come from
  the string.
- **The force** sits inside Schelleng's range for the bow's speed and
  position (maximum `v / (beta dmu)`, minimum `v (1 - r) / (8 beta^2 dmu)`
  times 12, the model's own floor once its high-frequency loss is
  counted); `pressure` places it 0.27-0.67 of the way on a log scale. It
  rises with the bow's speed as the bow accelerates (the range moves with
  the speed) from a 15 % grip at the first moment, plus a `bite` at the
  start; `settle` makes it arrive later than the speed (a soft player
  draws the bow before leaning on it: 2 attacks later at the softest).
- **Rosin's roughness**: the friction carries a band-limited noise
  (`noise`, 10 % of the force at the reference force, a larger share as
  the force falls: as the force to -0.25), twice as rough while the string
  slips as while it grips, so a start or a light bow, which slips more,
  is noisier. One slip ratio could not put both soft and firm notes on
  the recordings' medians (a ratio of 3 made firm held notes 5 dB too
  noisy and soft starts too clean against the soft medians); the force's
  share is what separates them.
- **The hair gives** (the step that brings the dynamics of tone): the
  bow does not pass the friction's changes to the string at once but
  through its hair, over 3 samples at the reference force and longer as
  the force falls (inversely; a first-order lag on what each contact
  point passes, at the string's rate). A lightly pressed bow rounds the
  Helmholtz corner, a pressed one keeps it sharp: soft notes darker,
  firm ones brighter where the ear hears it. Part of the hair's delay
  comes off the loop (0.4 of its square root, measured so every pressure
  and register stays in tune).
- **The bow's width** (built and measured, not used): the format's
  `width` spreads the bow over three contact points, each with its share
  of the force and the string between them. A centimetre of hair on a
  violin string spans about five samples at G3, so it rounds only the
  harmonics above the thirtieth; and three junctions made firm held notes
  5 dB noisier than the recordings. The stock Strings play with the hair's
  give and a point contact.
- **The corner**: the bridge's low-pass (16 harmonics of the note at the
  reference force) follows the bow's force per unit of speed against the
  force at beta 0.1, pressure 0.5, to the power 0.5 (half to twice):
  pressed or near the bridge, the corner the string keeps is sharper;
  the minimum force follows it (a rounder corner loses more).
- **The bow's speed** rises over `attack`, wavers 4 % at under a hertz,
  turns round through zero every 2.3-3.8 s (bow changes, each player at
  their own time), and at the key up falls to rest over `release`; then
  the bow lifts and the string rings out.
- **The section**: up to four players a note, each its own string, tuning
  (within `detune` cents), start (within `stagger` s), vibrato (rate,
  depth, phase, coming in after a delay), speed and force (10 and 15 %).
- **The bodies**: two (even players left, odd right), each a parallel
  bank of 20 two-pole resonators: the violin's signature modes (A0
  275 Hz, CBR 405, B1- 470, B1+ 540; Jansson 2002, Bissinger 2008) and 16
  more from 650 Hz to 6 kHz (Q 14, overlapping as a violin's are) under a
  bridge hill (+6 dB about 2.5 kHz), a quarter of the bridge's own motion
  over the air mode's high-pass, all
  scaled by the body's size (0.3 a bass to 1 a violin, from the note);
  the section's width is their difference at 0.4 of their sum.
- Cost: sixteen voices of three players, 2 s of audio, 7.0 % of one core
  from MIDI 33 up and 11.8 % from MIDI 66 up (one contact point takes its
  own path, with no per-point arrays; the rosin's force share is worked
  out per control period; a live glide stops once it lands) (the oversampled short
  strings); nothing allocates (`no_alloc_partials.rs`).

Unit tests (`bowed::tests`): a steady bow makes Helmholtz motion (one
slip a period, moving with the bow about 1 - beta of the time, a little less with a light bow) at three positions and
notes; over 528 cases (bow positions 0.08-0.12, a quick and a slow
attack, 65-880 Hz, every pressure) 98.9 % settle into Helmholtz motion,
at least 93 % required (98.9 % now); in tune within 5 cents from 65 Hz to 2637 Hz,
and a harder bow flattens (never sharpens).

## Controls (why these)

What a string player changes, and the section's own two:

- Pad x, **Fingerboard to bridge**: the bow's position, 0.15 to 0.055 of
  the string (softer bows play further out). Toward the bridge Schelleng
  asks for more force: the bow bites (G3 firm, 40-120 ms HNR 3 dB or more
  down), the string's top octaves brighten and the noise rises (power
  above 2 kHz -13.8 to -8.9 dB, most of it noise). The harmonics under
  2 kHz barely move (see Open).
- Pad y, **Light to heavy bow**: the bow's speed and force together (the
  dynamic a player bows): G3 -36.8 to -25.6 dB, the attack grittier
  (HNR in the first 40 ms +2 to -8 dB).
- **Vibrato** (k1): depth 0 to 25 cents (more on firm notes), 5.5 Hz,
  each player's own; G3 pitch waver 4.5 to 27 cents.
- **Section** (k2): one player to four, with their spread in tuning (to
  8 cents) and timing (to 50 ms): h2's waver 1.6 to 4.9 dB, the
  channels' correlation 0.6 to 0.3.
- **Attack** (k3): the bow's acceleration, 0.5 to 0.05 s (times
  3.2 to 0.35 from soft to firm), and its bite: G3 rise 490 to 50 ms.
- The app's release: how fast the bow stops.

## Live: a held note follows the pad

The bow's `speed`, `pressure` and `position` are `live`: moving the pad
on a held note changes how it is bowed (the bow's speed and force glide
over 20 ms; the bridge's corner and the minimum force follow; the bow
point moves along the string). Through the app, Light to heavy bow
swept 0-1-0 over 3 s on a held G3: -34 to -24 to -31 dB, no zipper
(the top octave's frame-to-frame jumps 3.2 dB moving against 4.0 still).

## Against the references

Medians [10th, 90th percentile] over the references (37 soft, 37 loud
notes, cellos C2 to violins D6) and the instrument through the app path
(16 notes C2 to D6, v 0.35 and 0.85, held 2.5 s), as of the third pass
(the hair's give, rosin's roughness with the force):

| | rise ms | HNR 0-40 ms | HNR 40-80 | HNR 80-160 | HNR held | harmonic waver dB | pitch waver cents | L/R corr | h5-h10 re strongest |
|---|---|---|---|---|---|---|---|---|---|
| sections, soft | 490 [250 704] | -1.3 [-7.8 2.2] | 0.4 | 1.4 | 20.0 [14 26] | 5.3 | 6.2 | 0.5 | -20.1 |
| Strings, soft | 440 [335 600] | -1.2 [-3.9 0.4] | 2.4 | 2.7 | 22.0 [19 26] | 5.4 | 6.8 | 0.3 | -19.3 |
| sections, loud | 100 [40 458] | -2.6 [-8.3 2.5] | -0.1 | 1.4 | 16.8 [11 25] | 5.1 | 9.6 | 0.5 | -15.0 |
| Strings, loud | 135 [95 225] | -0.4 [-3.6 2.7] | 2.2 | 2.8 | 16.5 [8 23] | 5.0 | 8.6 | 0.4 | -15.0 |

Within the references' spread, most on their medians: the build-up,
soft and firm; the scratch of a soft start (-1.2 against -1.3 dB); the
held note's noise, firm (16.5 against 16.8; soft 22.0 against 20.0); the
harmonics' waver; the pitch waver; the width. A firm start is cleaner
than recorded (-0.4 against -2.6), and every note settles a little sooner
(80-160 ms).

**Tone with dynamics.** Harmonics 5-10 against 1-3 (a measure less swayed
by the body), held: the sections -11.6 dB soft and -8.2 loud (3.4 dB);
the Strings now -9.7 to -10.0 soft and -6.6 to -8.1 loud over three
renders (1.6 to 3.4 dB; 16 notes each, the players' seeds differ). Before
the hair's give: -6.0 soft and -6.5 loud, no change. Soft notes are still
1.6 to 2 dB brighter than the recordings'.

**The top.** The first pass fell 5-7 dB from G5 to E6 against the middle;
VSCO-2 CE's violin section does not fall there (D6 -25 dB raw against
-27 to -29 in the middle, v2). The cause was the model's body: its upper
modes were sharp (Q 25) and sparse, so fundamentals of 0.8-1.3 kHz fell
between them. With overlapping modes (Q 14) and more of the bridge's own
motion, C2 to C7 read within 3 LU (C6 2.6 under C4). Not the string's
loss: a Helmholtz string's amplitude does not depend on it.

## Rest sound and level

Rest: pad (0.4, 0.45), Vibrato 0.5, Section 0.67 (three players), Attack
0.4: a note that catches, swells in about a quarter of a second and
sings with a moving, wide section sound. K-weighted over 2 s held, v 0.7,
app path: C2 -22.4, C3 -21.5, C4 -21.4, C5 -21.8, G5 -23.0, C6 -24.7,
E6 -23.4, C7 -21.4 dB (the Piano: C3 -25.4, C4 -22.0, C5 -24.9; the
Organ -16.8 sustained). 40-120 Hz at C2 -29.5 dB, under the kicks and
the Bass. Velocity 0.2 to 1.0: -34.0
to -21.5 dB (C4), 12.5 dB of dynamics, with the attack's speed and grit.
Room: a moderate hall (size 0.6, decay 1.6 s, predelay 20 ms, mix 0.2),
lows kept and centred (`low_cut` 20, `mono_below` 120, `bass_ratio`
1.1). House character: room microphones onto the basement tape (30 Hz
high-pass, -2 dB above 8 kHz, tape, gentle glue).

## Tests

`stock_strings.rs` (the voice alone): the bow catches before the string
sings (C4 firm: held HNR more than 10 dB over the first 40 ms', and over
10 dB); soft notes build slowly (rise at v 0.35 more than 0.1 s over
v 0.85); in tune within 10 cents C2-C6; players are never together (four
players' h2 wavers 1 dB more than one's); toward the bridge is brighter
(G3 firm, 40-120 ms HNR at least 3 dB under the fingerboard's, the held
note no cleaner); firm notes are brighter than soft (harmonics 5-10
against 1-3 over G3, C4, G4, at least 1.5 dB; 2.2 now). `no_alloc_partials.rs`, `suite.rs`,
`player_controls_tests.rs` and the JS suite lists include it.

## Open

- **Brightness with position.** The hair's give follows the force, so
  near the bridge (more force) the note is a little brighter, but the
  geometric Helmholtz spectrum at the bridge does not depend on the bow's
  position: Fingerboard to bridge is still more bite and noise than
  sul ponticello's glassy top. Torsion (the string's twist under the bow)
  is the next step if it matters.
- **Double-slip pockets.** 1.1 % of the 528 test cases (with the hair's
  give; 2.3 % with the corner following the force alone, 4.9 % before) settle into double slipping
  (surface sound) instead of Helmholtz motion; a real string has fewer.
  A player's "lean in when it whistles" loop was tried and destabilised
  the pitch; not kept.
- Every note settles a little sooner than recorded (80-160 ms).
- The partial bank's older `bow` excitation (`partials`, Bowed) is no
  longer used by any stock instrument.

## 1977

**The rest sound.** A small string section as a 1977 session had it: a
few players a part (three at rest) in the studio's medium live room,
bowing over the fingerboard with a moderate vibrato and an unhurried
attack, a pair of microphones over them, onto 2-inch tape at 15 ips. That
is the definition's description.

**What changed:**

- Rest controls: Fingerboard to bridge 0.4 -> 0.3 (the bow nearer the
  fingerboard: contact at 0.107 of the string from the bridge at 0.7, was
  0.097; the tone softer and rounder), Attack
  0.4 -> 0.3 (the bow's speed rises over a longer time: the slower
  attack). Light to heavy bow 0.45, Vibrato 0.5 (12.5 cents x 0.9 at 0.7)
  and Section 0.67 (three players) stay.
- Attitude "Room mics and two-inch tape": the desk EQ (unchanged), the
  console's transformer stage (4 dB), the levelling amp (now before the
  tape), the 15 ips tape (wow 0.04 -> 0.03 %, bump +1.5 dB at 55 Hz, flat
  to 18 kHz, hiss -86, age 0.25 -> 0.1, oxide saturating at -3 dBFS),
  the trim +0.5 dB.
- Environment "Hall" -> "Live room": a medium room with wood on the walls
  rather than a hall (size 0.6, decay 1.6 -> 1.1 s, predelay 20 -> 15 ms,
  early reflections 0.45 -> 0.55, damping above 5 kHz instead of 6). A
  smaller room (size 0.45) was tried first and rejected: it added 5.7 dB
  in the 63 Hz octave over the dry phrase (its sparse low modes ringing on
  the cellos' held notes); at size 0.6 the room adds 1 dB there.

**Before and after, at rest** (`suite_live`, app path; the bowed voice
varies from render to render by about a dB):

| | LUFS | peak dBFS | crest dB | centroid Hz | octaves 63 / 125 / 250 / 500 / 1k / 2k re total |
|---|---|---|---|---|---|
| first note C4 0.7, before | -27.0 | -15.1 | 16.9 | 739 | -42 -34 -3 -7 -9 -8 |
| first note C4 0.7, after | -26.0 | -16.9 | 13.9 | 569 | -42 -34 -2 -12 -9 -10 |
| C3 G3 E4 C5, before | -23.3 | -13.0 | 14.8 | 660 | -40 -7 -5 -8 -8 -10 |
| C3 G3 E4 C5, after | -22.7 | -13.4 | 13.9 | 627 | -40 -7 -5 -7 -8 -11 |
| phrase, before | -23.4 | -9.4 | 17.3 | 794 | -22 -9 -5 -7 -7 -9 |
| phrase, after | -23.4 | -11.9 | 14.7 | 705 | -15 -10 -5 -7 -7 -10 |

Each new stage on the phrase: the tape's saturation 0.6 dB off the peaks,
the console stage 2.4 dB (crest 18.9 with neither, 14.7 with both). The
low end: the 63 Hz octave's share is 7 dB up on the phrase (-22 -> -15).
That is the phrase's low notes (the section's cellos and basses on C2)
heard as the dry voice has them (-18) plus the tape's bump and the room's
1 dB; the old hall had pulled them under the dry voice. It is real low
end, not boom, but it sits in the bass guitar's octave: in a full
arrangement, a songwriter with both playing low will hear it.

**In plain words.** Softer and rounder (the bow over the fingerboard),
the notes swelling in a little more slowly, in a wooden room instead of a
hall: closer, warmer, shorter tail.

### The low end under a full arrangement (measured; nothing changed)

The 1977 pass raised the 63 Hz octave's share of the Strings' phrase 7 dB.
Whether that masks a bass line was measured through the app path
(`suite_live`, every instrument at its rest, each event rendered and the
tracks summed, the master's headroom included): four bars at 100 bpm of C,
Am, F, G; the Bass on quarter-note roots (F1 to C2, the third beat an
octave up) at 0.75; the Dust kit (kick on 1 and 3, snare on 2 and 4,
eighth hats); the Strings held through each bar at 0.7, voiced two ways:
from C3 up (the usual) and with the cellos and basses doubling the bass's
roots an octave below (F1 to C2, the worst case). Third-octave bands over
the passage, the Strings against the Bass, dB:

| band, Hz | 40 | 50 | 63 | 80 | 100 | 125 | 160 | 200 | 250 | 315 |
|---|---|---|---|---|---|---|---|---|---|---|
| Strings from C3 | -32.6 | -39.0 | -31.6 | -9.7 | -11.2 | -11.2 | -6.3 | -7.0 | +1.2 | +7.7 |
| Strings doubling the roots | -9.2 | -11.1 | -10.7 | -9.2 | -9.9 | -10.8 | -5.4 | -6.3 | -0.8 | +5.9 |

In the bands where the bass's fundamentals and second harmonics sit (40 to
125 Hz), the Strings are 9 to 39 dB under the Bass even doubling its
roots: they do not mask it (the Bass partly covers the section's lowest
notes, as it does in a real arrangement). From 250 Hz up the Strings lead,
as they should. The measurement does not call for a high-pass on the
Strings' path, so none was added.

### Velocity and the front of the note (2026-11-13)

Measured with `instrument-lab`'s `attack` (the measure is defined there
and in docs/instruments/analog-synth.md, "Velocity and the front of the
note"): one note held through the app's engine path; front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB, at
velocity 127, 96, 64, 32 and the computer keys' 0.7.

Unchanged: velocity already sets the bow's speed, pressure, contact point
and attack time (`lerp(3.2, 0.35, v)`), so a softer note starts slower and
much quieter against the held note. C4: 127 2.4 / 77 / 2145 / -22.2; 96
-9.5 / 128 / 2450 / -25.3; 64 -12.7 / 68 / 2306 / -32.4; 32 -12.7 / 142 /
2475 / -39.2; keys -9.6 / 131 / 2435 / -26.0. The first 30 ms are not
duller at lower velocities (the light bow's noise before the string is
caught, at -40 to -50 dB, and the tape's hiss under it): a soft note is a
slower, quieter swell rather than a darker one. The 10-90 % rise reads
only the first 150 ms and saturates there for a bowed note.
