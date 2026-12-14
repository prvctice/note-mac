# Organ (`note-organ`)

Branch `inst/suite`. A tonewheel organ through a spinning two-rotor cabinet
(a Hammond and a Leslie): drawbars across the pad (flute ballad, soft trio,
classic three, blues, full gospel), rotor speed up the pad, percussion
(k1), tube drive (k2), room (k3). Written by
`rust/instrument/suite/note-organ.py`.

## Reference

None usable. Searched: the sfzinstruments organisation (no tonewheel set),
Freesound CC0 (24 "hammond" sounds: loops, effects, emulations; the one
single note, an M100 "flute C", turned out to be a three-drawbar
registration starting mid-sound, and only a lossy preview is downloadable
without an account), and web searches for CC0 / CC BY B3 multisamples (none
with a clear licence). So the organ is judged against the physics of the
instrument and published figures:

- tonewheels at equal-tempered pitch (91 wheels, the top near 5.9 kHz), the
  drawbar footages' fifths and third tempered, bars above the top wheel
  folding back an octave;
- the percussion: the 2nd or 3rd harmonic taken from the busbar of the
  9th (1') drawbar, which it silences; one decaying envelope for the
  manual, struck when a key goes down with none held, not restruck until
  all keys are up ("single trigger");
- the cabinet: horn about 0.8 Hz slow / 6.7 Hz fast, drum about 0.7 / 5.7
  Hz, the light horn reaching speed in about a second, the heavy drum in
  several; 800 Hz crossover.

## What was checked, with numbers (app path, `suite_live`)

- Key-to-key level, C2 to C7, rest pad, dry: -30.3 to -32.5 dB (even).
- Pad x (drawbars): level within 0.6 dB over the travel, centroid
  200-750 Hz, monotonic from the classic three upward (the soft end's
  16' makes the low middle darker than the flute: as registered).
- Pad y (Leslie): measured through the app's command path, the horn's
  amplitude modulation goes 0.78 Hz → 6.74 Hz within about 1 s of crossing
  the switch point, the drum's 0.6 → 5.4 Hz over about 5 s; winding down,
  the horn is back under 1.7 Hz in 1 s and the drum takes about 2.5 s more.
  The axis is a two-position switch with hysteresis (0.45 / 0.55), as the
  real cabinet's switch is; it is not a continuous speed control by design.
- Drive (k2): level -11.0 → -15.9 dB as the loudness gain compensates,
  centroid +20 %, monotonic.
- Percussion (k1), single note C4: the 3rd harmonic 7 dB over the
  fundamental at onset, falling about 65 dB/s at the rest setting (1.4 s
  to the floor): between the B3's fast and slow.

## What was wrong

### 1. A chord sounded the percussion on one note only

C3 G3 C4 E4 struck together, percussion on: the 3rd harmonic of each note
at 50 ms was -38 / -66 / -75 / -80 dB (C4 alone with percussion: -43;
without: -76). Only the first key the host started got the percussion.

Cause: the percussion was modelled as each key's own envelope, given only
to a key pressed with no other held (`when: "first_key"`, from the
destination ledger). Keys of a struck chord arrive one after another in
the same instant, so the second and later saw a key held and got none. On
the instrument the percussion is one envelope on one busbar: every key down
when it is struck sounds it, and a key added while it decays sounds it at
its decayed level.

Fix (engine, `rust/dsp`, `rust/instrument`): a new percussion `when`,
`"shared"`. The engine tells the host when the envelope of the keys held
on a destination was struck (`InstrumentEngine::organ_held_trigger`: each
organ voice keeps the strike time of the group it joined); a joining key's
percussion starts at the envelope's level at its age and ends when the
envelope does. `"first_key"` is unchanged (the built-in Organ and the
parity tests use it). The stock Organ now uses `"shared"`. After: the
chord's notes at 50 ms -37 / -44 / -43 / -45 dB (all sounding, as C4
alone). Test: `live_tonewheel.rs` (a chord's second note sounds it within
0.5 dB of a lone key; a legato key 90 ms later sounds it 1.5-4.5 dB down;
it used to assert the legato key got nothing at all).

A first version of this fix stopped the session: the app's shared voice
controller works out each note's sources without knowing the envelope
(it is told neither a first key nor a strike time), and it counted a
percussion source the renderer had not built (a key that joined an
envelope that had already died), then asked the renderer to stop it: a
rejected command. Now, as with `first_key`, a note the controller cannot
place has no percussion source in its view. Guard:
`player_controls_tests::the_organ_plays_chords_and_repeats_through_the_host`
(chords with repeated keys and fast repeats through the real host; it
fails on the first version).

### 2. The percussion did not fold back at the top

The drawbars fold back above 5.9 kHz (the top wheel); the percussion was
clamped at 0.42 x the sample rate, so on B6-C7 its 3rd harmonic played
6.2-6.3 kHz where the organ plays it an octave down (from the same
wheels). Now the same fold-back limit as the drawbars.

## Open

1. **Key click level is not checked against anything.** The contact model
   (nine contacts closing over 3.5 ms with bounce, a 0.4 ms ramp each) puts
   the click 35 dB under the note above 2 kHz on C2 at the rest
   registration. A real contact closes in microseconds; whether the 0.4 ms
   ramp makes the click too polite needs a recording of a B3 key going
   down. None with a usable licence was found.
2. **No tonewheel leakage.** The real generator's crosstalk (other wheels
   faintly under every note, roughly 40-60 dB down) is not modelled. It is
   part of the instrument's "air"; adding it is an engine feature
   (a few extra quiet partials per key from the neighbouring wheels and
   the filter transformers), not a definition change. Not done tonight.
3. The percussion's level drop of the drawbars ("normal" percussion
   lowers the organ's volume on the B3) is not modelled.
4. The room (k3) separated: not measured in detail for this instrument;
   the shared reverb is being reworked elsewhere.

## Second pass

### The key click: contacts that switch in one sample (fixed)

The voice already played the click as what it is: each of the nine
drawbar busbars has its own contact under the key, they close at slightly
different instants (spread 3.5 ms, per-press random) and each bounces
once, and each drawbar's tone switches in at whatever phase its wheel is
in. But each switching was a 0.4 ms linear ramp. A key contact is a
wire touching a live busbar and switches in microseconds; the ramp
softened every step. Now one sample (the format's least, 0.02 ms). Energy
above 2 kHz in the first 8 ms, re the held note, rest registration, slow
cabinet, voice and body only: C2 -37 → -25 dB, C4 -35 → -26, C6 -9 → -9
(the high note's own partials dominate there). setBfree's model (the
open B3 emulation's documented defaults: random contact bounces, bursts of
0.6-2.9 ms) agrees in kind; there is no recording here to set the level
against, so the level is the physics of a step, not a fit. Test:
`stock_organ.rs`.

### Tonewheel leakage: the generator (built)

Published figures are a model's, not a measurement: setBfree's
documented defaults (from its author's study of the B3's generator) put
-40 dB (0.01) of crosstalk on each wheel from its compartment partner
(the wheel four octaves away on the same shaft) and from its two
neighbours on the terminal strip (and -40 dB of wiring crosstalk between
one key's busbar wires, not modelled).

Leakage is a property of the generator, not of a key: 91 wheels always
turning, each carrying a little of its neighbours, every key and every
busbar picking from the same wheels. In this engine a key was a voice
with its own nine sines started at a random phase per press, so it could
neither leak nor share a wheel's phase with another key.

Engine (`organ::Wheels`): one generator per engine, prepared with the
Organ bank: 91 recursive sine oscillators (C1 32.7 Hz to F#8 5.9 kHz,
equal temperament, each at its own phase), turning frame by frame while
any key is on them, each with its leakage sum (two neighbours and the
partner). A tonewheel definition whose drawbars source has `leakage`
plays from it: each drawbar's and the percussion's tone is the wheel
nearest its pitch plus `leakage` times that wheel's leakage; the click and
the contacts are unchanged; two keys sharing a wheel (C4's 4' and C5's
8') now hear the same wheel at the same phase, as on the organ. The
stock Organ uses 0.01. The built-in Organ (no `leakage`) keeps its own
oscillators: parity unchanged. Cost: about 1,000 multiply-adds per frame
while the Organ sounds, none when silent. The bars' per-press `phase`
expressions are now unused by the stock Organ (the wheel has the phase).

C4 with the 8' and 4' (pad 0), the peaks within 75 dB of C4, held:
before, B3 and C#4 at -71 and below (the voice's own sines, nothing
else); after, B3 -39 and C#4 -38 (the 8' wheel's neighbours), B4 and C#5
-52 (the 4''s, scaled by its drawbar). Test: `stock_organ.rs` (C4's
neighbours 33-45 dB under it).

### The chorus-vibrato scanner (built: see "1977")

Until the 1977 pass the scanner existed only in the built-in Organ's bus
cabinet (`organ_cabinet::Scanner`, a sine-swept delay). The stock Organ now
has its own, the `scanner` chain block, described below.

### The rotor speeds, a second look

setBfree's defaults for the Leslie: horn 40 / 423 rpm (0.67 / 7.06 Hz),
drum 36 / 357 rpm (0.6 / 5.96 Hz), horn time constants 0.16 s up and
0.32 down, drum 4.1 s up and 1.4 s down. The engine's: horn 0.8 / 6.75
Hz, 0.3 / 0.6 s; drum 0.67 / 5.7 Hz, 1.7 / 2.2 s. The drum is the
difference that matters: setBfree's spins up much slower than it spins
down; ours the other way round. setBfree's numbers are a model's
defaults, not a measurement, so nothing was changed; a recording of a
Leslie 122 switching speed would settle it.

## 1977

**The rest sound.** A B3 as a 1977 session had it: drawbars at 888000000
(the classic three: 16', 5 1/3', 8') with the third-harmonic percussion
on, soft; the chorus-vibrato on C3; a Leslie 122 on slow, its tube amp
just breaking up; a dynamic close on the horn and one on the drum in a
wooden live room; to 2-inch tape at 15 ips. That sentence, without the
brand names, is the definition's description.

**What changed** (`note-organ.py` writes the definition):

- **The scanner, built** (`rust/dsp/src/chain/scanner.rs`, a body block
  between the busbars and the amp, where the B3 has it). The B3's line is
  a ladder of 16 LC sections; a capacitive rotor driven at about 7 Hz picks
  the taps off in turn, forward and back, so the delay rises and falls as
  a triangle whose corners are rounded (the rotor's plate spans
  neighbouring stator plates). The block reads `MIN + depth (1 + s)`, `s`
  the triangle's first two harmonics, peak +-1: its pitch is a rounded
  square, the scanner's flat-then-sharp. `depth` is half the swing (V3
  0.65 ms: 2.4 % peak pitch, 41 cents, at 7 Hz); `mix` 1 is V, 0.5 is C,
  the scanned signal mixed equally with the line's undelayed input, a comb
  whose notches move (first near 770 Hz). Moving the depth never bends the
  pitch (it moves at most 0.5 ms a second). Not modelled: the LC line's own
  top-end loss, for want of a measured figure. Tests (`chain_blocks.rs`):
  `scanner_sweeps_the_line_as_a_rounded_triangle` (the delay from the
  first tap to 2 x depth and back, 7 sweeps a second, the steepest slope
  within 5 % of 0.849 x 2 pi x rate x depth, level kept),
  `scanner_chorus_mixes_the_undelayed_input` (mix 0 bit for bit; at depth
  0 the C comb is the first tap's), `scanner_depth_arrives_without_bending_the_pitch`;
  no allocation (`chain_allocations.rs`). Cost 9.7 ns a frame (1.55
  units, priced 2.5).
- **Drawbars at 888** (pad x 0.4 -> 0.5, the journey's own third stop).
  The percussion (k1 0.45), the Leslie on slow (pad y 0.25), the drive
  (k2 0.4, about 10 dB into the tube curve) and the room (k3 0.4) stay.
- **The attitude, "Two-inch tape"**, in place of "Worn desk" (a worn
  cassette's 0.06 % wow, hiss at -82 and age 0.3 are gone), in signal order:
  - the desk's channel EQ (high-pass 30 Hz, +1 dB at 160 Hz, -1 dB at 420
    Hz; the 7.5 kHz shelf's -2 dB is gone: the tape does the softening now);
  - the console's line amplifier, a transformer stage (`saturation`,
    transformer curve, 4 dB of drive, 2x);
  - the levelling amp before the tape (the same slow RMS compressor, now
    on the way to the tape, not after it);
  - the tape at 15 ips: wow 0.03 %, flutter 0.02 %, head bump +1.5 dB at
    55 Hz, flat to 18 kHz, hiss -86 dBFS (follows the music), age 0.1, and
    **its oxide saturating** at 0 dBFS (`saturation_db`, new: see below),
    about 13 dB over the organ's level into it (a hot 456 reaches 3 %
    distortion about 9 dB over 0 VU);
  - the loudness trim, +0.6 dB (`lerp(1.6, -3.4, k2)`) to hold the
    Organ's place in the suite.
- **The tape's saturation, built** (`rust/dsp/src/chain/tape.rs`,
  `saturation_db`, default 30 = out of the path, so every other tape is
  unchanged): the record amplifier's NAB pre-emphasis (first order from
  3183 Hz, 50 us, levelled 16.4 dB up at 21 kHz), `tanh(x / s) * s`, then
  the exact inverse. Small signals come back unchanged; at the saturation
  level a 1 kHz tone is compressed 2.0 dB with its third harmonic at -25
  dBc and no even ones, a 10 kHz tone 8-10 dB: the high-frequency
  compression against level of a hot tape. 1x: a 5 kHz tone 6 dB under
  saturation folds its 7th harmonic back at -74 dBc (44.1 kHz), -78 (48).
  Test `tape_saturates_its_top_end_first`; cost 48.6 ns a frame
  saturating (7.8 units, priced 8.5; 38.3 ns without).

**Before and after, at rest** (`suite_live`, the app path, 48 kHz; the
phrase is `suite_live phrase`, chords and repeats at 0.7):

| | LUFS | peak dBFS | crest dB | centroid Hz | octaves 63 / 125 / 250 / 500 / 1k re total |
|---|---|---|---|---|---|
| first note C4 0.7, before | -21.7 | -15.8 | 10.4 | 229 | -39 -5 -2 -13 -23 |
| first note C4 0.7, after | -21.9 | -15.8 | 10.6 | 221 | -38 -3 -5 -8 -22 |
| phrase, before | -21.2 | -8.2 | 15.3 | 245 | -11 -5 -4 -8 -18 |
| phrase, after | -21.3 | -11.2 | 12.3 | 221 | -10 -4 -5 -10 -15 |

Each stage at rest, on the phrase: the scanner keeps the level (C3 thins
the first note's 250 Hz and lifts its 500: centroid 253 -> 221 Hz with it
in); the console stage takes 0.9 dB off the peaks (crest 13.2 -> 12.3
with it), the tape's saturation 0.2-0.8 dB (peaks -11.0 -> -11.2 at the
same LUFS after the trim; nothing at the first note, which stays 8 dB
and more under it); the levelling amp before the tape rather than after
it. The loudness is where it was (-21.3 against -21.2); the low end is the
888's 16' (63 Hz -10 re total, was -11), the tape bump at 55 Hz rather
than 80, under the 30 Hz high-pass.

**In plain words.** The first note is the 888 with its percussion tick,
shimmering (the C3's moving comb under the slow rotors), a little rounder
and less bright than before, with no tape wobble or hiss; played hard in
chords, the peaks round off rather than poke out.

### Velocity (2026-11-13)

**The choice.** A tonewheel organ has no velocity: a key is nine switches.
Until now the stock Organ ignored it (`voice.velocity.response:
ignored`), so a note edited softer in the timeline sounded the same, which
is what the owner ran into on his export ("there's no real way to fix
that if I want to edit that note later in post"). What a softer note can
honestly mean on it is a slower press, and only below what he plays at:

- **From 0.69 up nothing moves.** The computer keys send 0.7 (MIDI 88
  and above likewise); every note he has recorded plays sample for sample
  as before (`velocity_attack dump`, `DUMP_LOUD`: the Organ at 0.7, 0.75,
  0.85 and 1.0, before and after, byte-identical). The level never
  follows velocity (the drawbars' level reads no `v`).
- **Below 0.69 the key travels slower** (`contacts.press`, built in
  `compile/tonewheel.rs`; the schema documents it): the nine contacts
  close one after another in drawbar order, from the 16' up, the last up
  to 30 ms after its own closing, and each switches over up to 2 ms
  instead of 20 µs, both in proportion to `1 - v / 0.69`. The bars come in
  from the bottom over the key's travel and the click is rounded off.
- **The percussion is struck lighter**: its level times
  `1 - 0.7 (1 - v / 0.69)` below 0.69 (0.3 of it at velocity 0).

**Before and after** (`velocity_attack`, app path; front dB / rise ms /
first 30 ms Hz / level dB). Before, every velocity gave the 127 row. The
front here is mostly the slow Leslie's swing, not the key:

| | 127, 96, keys 0.7 | 64 | 32 |
|---|---|---|---|
| C4 | 6.7 / 6.1 / 380 / -19.8 | 6.5 / 8.2 / 364 / -19.8 | 6.1 / 8.1 / 341 / -19.8 |
| C2 | 4.6 / 8.3 / 145 / -16.2 | 3.9 / 8.8 / 135 / -16.2 | 3.8 / 8.9 / 136 / -16.2 |
| C6 | 3.8 / 4.3 / 1323 / -22.9 | 3.7 / 3.5 / 1234 / -22.9 | 3.6 / 7.8 / 1142 / -22.9 |

At 0.1, C4's first 30 ms are at 330 Hz (0.2 octaves duller) and it rises
in 10.8 ms. The rise is uneven from step to step (the bars' phases), so
`velocity_attack.rs` holds the brightness at every step and the rise end
to end.

**In plain words.** Played from the computer keys nothing changes. Pull a
note's velocity down in the timeline and it comes in a little rounder:
less click and percussion, the low drawbars first. It is still an organ:
never quieter, never a fade.
