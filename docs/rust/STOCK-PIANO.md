# Piano (`note-piano`)

## Version 9 · Pedal decay and Hammer range

Reducing the pitch-dependent damper lift from 0.026 to 0.020 shortens the low strings’ ring. The stock four-bar export now decays below the existing threshold before the ten-second cap. Hammer also varies felt thickness because hardness alone reaches its limits. The felt multiplier stays at 1 at the default 45% setting and ranges from 2.1 at the soft end to 0.35 at the hard end.

## Version 8 · Tape, Pedal and felt

The default 40% setting and the range below it keep their previous values. Above 40%, the compressor releases faster and the threshold rises as the ratio increases. Less makeup gain keeps soft notes from jumping forward. The cap on tape age limits short dropouts. Drive, bias, head bump, filtering, wow, flutter, drift and hiss keep their existing curves.

Pedal opens the dampers more gradually through the middle of its first 40%. The amount of lift at 40% and above stays the same. The felt thins a little earlier when moving away from Muffled. The existing pad volume curve stays in place.

The native test `piano_tape_preserves_chords_during_a_turn_and_on_return` compares the same repeated strikes with Tape at rest and moving on Track 2. It covers a soft single note, a chord in a large room and a hard six-note chord. Each comparison measures the stereo energy 150–320 ms after the strike. The test also checks the first strike as Tape returns to its default.

Before version 9, the stock Piano phrase in `the_stock_piano_bounces_finite_at_its_level` reached the ten-second tail cap. The previous Piano and the revised Tape settings produced the same last-second RMS of −71.9 dBFS and peak of −62.9 dBFS in that test.

## Version 6: the most muted end (November 8, 2026)

Version 5 applied full felt at pad x 0.1. The last tenth of the pad added room sound without further muting the piano.

Version 6 mutes the voice further below pad x 0.15, by `D = ((0.15 - pad_x) / 0.15)^2`, and draws the room in below 0.25, by `R = ((0.25 - pad_x) / 0.25)^2`. Both are 0 at 0.25 and to the right of it, so rest and the open side are bit-identical. The reference felt setting (0.17, 0.44) plays the same voice. The test song at 0.10 is within about 1.5 dB of version 5 over 2 kHz.

- **The hammer** `0.8 D` softer (hardness about -1.1 at the edge): the strings' upper partials and the knock's contact.
- **The felt's lowpass** `0.85 D` octaves lower (a C4 at 0.7: 2.3 kHz to 1.3 kHz), Q 0.707 to 0.66.
- **The onset** `7 D` ms slower (8.5 to 15.5 ms).
- **The level** `+1.5 D` dB, so the edge plays as loud as pad x 0.2 (within about 1 LU) in its drier room.
- **The room** closer: the felt's extra mix and decay give way (`mix × (1 + 0.5 F - 0.6 R)`, `decay × (1 + 0.2 F - 0.3 R)`). At pad y 0.5 the edge's room is mix 0.25 and 1.35 s (version 5: 0.42 and 1.8 s). From 0.17 to the edge it never rises over the room at 0.17 (within 1 %).

Through the host's live-keys path, a C4 at 0.7 at the edge against x 0.25: 2-8 kHz 22 dB lower (version 5: 6), the top of its first 30 ms 21 dB lower, its first 10 ms 4 dB softer, its room's tail 8 dB lower; body (100-400 Hz) within 1 dB and peak no higher. Test: `rust/native-audio/tests/stock_piano_muted.rs`.

## Version 5: the felt side, the website's rooms and a centred low end (November 7, 2026, after Tim played version 4)

Tim found version 4's muted side rough and distorted. He missed the website's "dreamy reverb and rounded muted sound", and his exported song's low end was "out of control" on headphones. Measured against prvctice.com's own Felt and Grand piano, rendered offline from the deployed code (`docs/piano/M10.md`, `tools/site-piano`):

- **The distortion** was the app's output guard. The felt's bass boost (+4 dB shelf at 200 Hz, +2.5 dB at 180 Hz) made bass music about 4 dB hotter at the same LUFS. On his song under his master, the guard's worst 50 ms came within 22 dB of the music.
- **The low end** was the recordings' spaced pair: wide and out of phase.

Version 5 keeps the controls, the resting voice and the migrations:

- **Toward Muffled:**
  - a felt strip in the voice: the knock softer and 9 dB quieter;
  - the site Felt's lowpass;
  - a gentler key up (the damper lifted 0.35 more);
  - no bass boost anywhere.
- **Toward Open:** a harder hammer and +2 dB at 3.5 kHz.
- **The low end:** the voice's partials under 150 Hz are centred in phase, at the same power.
- **The room:**
  - the site Grand's at rest (1.5 s, mix 0.28);
  - the site Felt's toward Muffled (1.8 s, mix 0.42);
  - a hall at the top;
  - low cut 250 Hz.

On his song: no guard, 17 dB more top, side 17 dB under mid below 150 Hz, and a balance within about 3 dB of the site Felt's.

## Version 4: the tested voice in a light room (November 7, 2026, after Tim played it)

Tim heard version 3 as twangy, hard and muddled, with too much reverb. Measured stage by stage (`docs/piano/M9.md`, `render-phrase piano stages`), version 2's chain buried the voice he had blind-tested:

- the open-strings bank rang a halo 5-7 dB under every note and undid the dampers;
- a 2.4 s room sat on top of it;
- the glue rode 2.5-6 dB;
- tape wow and drive wobbled and gritted at rest.

Version 4 keeps the voice, the controls and the migrations, and changes what follows the voice:

- no open strings, soundboard or widener;
- the felt's EQ only below pad_x 0.4;
- Tape cubic: nearly off at rest, a worn deck at the top;
- a light 0.76 s room at rest, a 4 s hall at the top.

The sections below describe version 3's voice, which is unchanged, and version 2.

## Version 3: the synthesized grand (November 7, 2026)

The Piano now plays the fitted resonator piano (`docs/piano/M8.md`). Nothing recorded plays: every key is synthesized from tables fitted to the Salamander recordings, which the owner could not tell from the recordings in blind tests.

- **The tables.** The bundled grand, `rust/instrument/tables/note-grand.json`: BASS2's plain bake with M5's dampers, provenance in `rust/instrument-lab/data/piano-study/bake/PROVENANCE.md`. Native builds only (feature `bundled-piano`).
- **Same controls.** Ids, labels and resting values are unchanged, so songs carry over. Version 2 is kept as `rust/instrument-lab/data/note-piano-v2.json` for A/B.
- **The mapping.**
  - Pad x: the bare grand from 0.5 up; v2's felt below 0.4.
  - Pad y: the room.
  - Hammer: the hammer's hardness, not loudness.
  - Pedal: the damper's lift at the key up, and the open strings.
  - Tape: the cassette.
- **The ends of the pad.** Loudness at rest is within 0.3 dB of v2, and within about 1 dB at the pad's ends.
- **Migrations.** The Felt and Bedroom Felt migrate to pad x 0.15 and 0.14. The old Piano opens on the Piano at rest (November 8, 2026). It used to open at the open end with a hard hammer (pad x 1.0, Hammer 0.7), which Tim heard as a harpsichord. Songs that already keep controls keep them.
- **Cost.** The voice is 35/48 units, measured on the heaviest key's onset. 96 pedalled voices take at most 83 % of a 128-frame callback (p99 56 %).
- **Compare.** `render-phrase piano compare` measures v3 against v2 at rest and at every control's ends.

The sections below describe version 2 (sampled) and version 1.

## Version 2: moody, never clean (November 5, 2026, after Tim played it)

Version 2 changes the instrument and engine to give individual notes more body and variation. The following sections also document the earlier sampled family.

**Engine:** a new `soundboard` chain block (`rust/dsp/src/chain/soundboard.rs`, either field): 16
two-pole body modes a third of an octave apart (85 Hz-3.4 kHz at size 0.5; x1.35 for an upright,
x0.75 for a concert grand), T60 `decay` shortened above 1 kHz, a `tone` tilt of ±9 dB, modes
alternating between the channels by `width`; plus six early reflections a side (1.5-9 ms at
`room` 0, the lid and floor, out to 7-55 ms at 1), crossed between channels and absorbed above
6 kHz. Output is the input plus body and reflections, so `mix` 0 is bit for bit the input. Known
answers in `chain_blocks.rs`; in the allocation proof; priced 9 bus units.

**Instrument:**
- Pad across is now Muffled ↔ Open, with sentence-case pole words. The voice lowpass runs from
  `300 + 1500 v² + 0.6 f0` (a deep felt mute: about 1 kHz at mezzo-forte) to
  `500 + 20000 v² + 0.5 f0` (wide open when hit hard, dark when soft). There is up to 4 dB of
  low shelf and Q 0.9 at the muffled end. The attack runs from 12 ms to 1 ms. The hammer runs
  from a 260 Hz thump to an 1.8 kHz knock growing with v². Velocity has more range at the open
  end. The body grows from an upright to a grand, and the compression eases toward the open end.
- Pad up is now Small room ↔ Big room. It runs from a boxy room (a 450 Hz bump, 0.55 s,
  strong early reflections) to a hall (4.2 s, 35 ms predelay).
- The open strings are always on: `string_resonance` at -10 dB even with Pedal at 0, and the
  Pedal knob reaches -3 dB. Pedal also lifts the dampers up to 7x.
- Tape never goes to zero: at least 2 dB of drive, a breath of wow and hiss. Tape at 1 is a worn
  cassette.
- There is always low-mid warmth (+1-2.5 dB at 180 Hz) and the image is wider.
- The resting position is the middle of the pad.

Measured with `render-phrase piano moody`: the whole instrument with its own chains, no shared
room. Air is the energy between a held C4's partials, 0.05-0.7 s. Ring is a pedalled staccato
C4's tail against its head. Velocity colour is harmonics 3-8 against the fundamental, velocity 1
minus 0.2.

| setting | air | ring | L/R correlation | velocity colour | velocity level |
| --- | ---: | ---: | ---: | ---: | ---: |
| version 1 at rest | -37.5 dB | -11.7 dB | 0.74 | +4.8 dB | 11.9 dB |
| version 1, cleanest (grand, close, no pedal or tape) | -35.6 | -14.6 | 0.72 | +5.3 | 14.4 |
| old Grand piano | -31.8 | -15.3 | 0.52 | +5.2 | 16.5 |
| **version 2 at rest** | -32.3 | -1.7 | 0.40 | +15.9 | 11.6 |
| muffled, small room | -35.1 | -7.1 | 0.87 | +28.9 | 7.4 |
| open, small room | -35.5 | -6.4 | 0.81 | +6.5 | 17.5 |
| muffled, big room | -23.8 | +0.2 | 0.46 | +26.9 | 9.3 |
| open, big room | -29.0 | +2.7 | 0.37 | +5.8 | 18.5 |
| cleanest (open, small, Pedal 0, Tape 0) | -38.4 | -10.7 | 0.79 | +5.7 | 21.2 |

**Still open:**
- **Between-partial air in a close, small room barely moves.** A body or reflection is a linear
  filter, so it cannot put steady energy between a held note's partials. Only the room's tail,
  the tape's wow and the noises do. The cleanest corner's air is -38 dB against version 1's -36,
  but it rings 4 dB longer. The voice's own width stays narrow (0.22-0.4) because the C5 recording is out of phase; the width comes from the body's modes, the reflections and the room.
- **The open end's colour change by velocity is modest** (+6 dB) beside the muffled end's
  (+27-29 dB). A two-pole lowpass is gentle above the partials that matter at C4. A steeper or
  dynamic tone filter in the voice would widen it.
- **Velocity level range** at rest is 11.5 dB, against the old Grand's 16.5. Tape and
  compression take some of it; the open end reaches 17-21 dB.

Migration: `lofi` → (0.47, 0.55), Hammer 0.5, Pedal 0.3, Tape 0.1, where the Felt's own cutoff
lands at mezzo-forte. `bedroom-felt` → (0.26, 0.3), Tape 0.6. `piano` → (1, 0.55), Hammer 0.7,
Tape 0.05. A test checks that the Felt and Grand cutoffs land within 25 %.

Demos (`artifacts/piano/`):
- the rest;
- the four corners;
- a slow drag across and a slow drag up;
- version 1 at rest, for A/B;
- the knob sweeps.

**Built on branch `suite/piano-bells`; not pushed.** One dynamic piano that replaces Grand piano
(`piano`), Felt (`lofi`) and Bedroom Felt (`bedroom-felt`), over the Salamander Grand recordings
the old ones play. Definition: `rust/instrument/suite/note-piano.json`. The old ids stay compiled
for old songs and open here through `note_instrument::migrate`.

| control | what it does | rest |
| --- | --- | ---: |
| pad across, felt ↔ open grand | the hammer's felt: the tone lowpass moves geometrically from the old Felt's `(1700 + 2600 v²)` to the Grand's `(6500 + 12000 v²)`; body shelf 1.5 → 0 dB, attack 6 → 1.5 ms, hammer thump louder and lower at the felt end, the image wider and the strings' ring longer at the grand end | 0.22 |
| pad up, close ↔ room | the room: size, decay, predelay, early reflections and send | 0.38 |
| Hammer (k1) | hardness: ±0.8 octave of brightness and more strike noise | 0.42 |
| Pedal (k2) | how far the dampers lift (half-pedal: the damper time constant ×1 to ×3.5) and how much the open strings sing (the `string_resonance` block's send, decay and mix) | 0.40 |
| Tape (k3) | a cassette: saturation, wow and flutter, head bump, top loss, hiss, glue | 0.32 |

The resting position is the basement-tape demo: a felt-leaning upright, close, in a small wooden
room, through a little tape. The felt end at Hammer 0.5 is the old Felt's voice (the test
`the_felt_end_keeps_the_old_felts_tone_and_the_grand_end_the_grands`).

**Migration** (`suite::MIGRATIONS`): `lofi` → pad (0, 0.6), Hammer 0.5, Pedal 0.3, Tape 0 (its tone, its deep
room); `bedroom-felt` → (0, 0.3), Hammer 0.25, Pedal 0.35, Tape 0.6; `piano` → (1, 0.45), Hammer 0.5,
Pedal 0.3, Tape 0.

## The references and what they are praised for

- **Keyscape** (Spectrasonics): enormous multisampling of real instruments, release samples and
  pedal noise per instrument, felt and upright pianos with their mechanics recorded.
- **Pianoteq** (Modartt): physical modelling, so no velocity steps, true sympathetic resonance and
  half-pedal, una corda, key-tracked dampers, zero latency and no repetition.
- **Spitfire Soft Piano / Felt Piano** (Spitfire LABS, Originals): intimacy close up, the felt and
  the mechanical noise as part of the sound, a narrow, honest image.
- **Logic's Steinway Grand / Studio Piano**: a clean, balanced stereo image across the keyboard,
  release samples, pedal-down resonance.
- **Arturia Piano V**: modelled; praised for sympathetic resonance, hammer hardness and mic
  positions as controls.

What that makes measurable here, and what we measured (`render-phrase piano measure`, voices dry;
the old built-ins on the same phrases):

| behaviour | the old Felt / Grand | Piano | |
| --- | --- | --- | --- |
| crescendo seams: the largest fall in level as velocity rises (39 velocities, C4 / C2) | 3.9 / 5.5 dB | 1.0 / 0.7 dB | closed (engine) |
| crescendo range (C4) | 16.2 dB | 18.8 dB | |
| latency: attack median across the range | 15 ms | 14 ms | pre-roll aligned (engine) |
| repetition: 5 strikes of one key alike, similarity of each to the first (1 = a copy) | 1.000 every strike | 0.83-0.996 between roots, 0.982-0.987 on a root key; level within 0.8-1 dB | closed (engine) |
| dampers: fall 250-350 ms after the key up, C2 / C4 / C6 / C7 | -14 / -13 / -11 / -14 dB (one linear fade for every key) | -16 / -23 / -59 / -6 dB (bass slower, treble faster, the top undamped) | closed (engine) |
| half-pedal: C4's fall at Pedal 0 / 1 | - | -28 / -9 dB | closed (engine) |
| open strings with the pedal down: C4's tail 0.5-2 s against its head, Pedal 0 / 1 | -15.3 dB | -14.7 / -8.6 dB | closed (new block) |
| hammer noise against the note, 0-40 ms (felt / grand end) | none | -22 to -25 / -34 to -37 dB | closed (engine) |
| damper felt landing against the note at the key up | none | -28 to -42 dB | closed (engine) |
| release click (energy above 8 kHz jumping at the key up) | -0.8 dB | 0.0 dB | |
| stereo: worst L/R correlation across the keyboard (11 keys) | -0.71 (C5 is out of phase) | 0.48 at rest (C5), 0.62 at the felt end | mostly closed (engine) |
| stereo: balance, bass left of treble | erratic (+6, -3, +3 dB between neighbours) | bass +4 to +6 dB left, treble -1 to -4 dB right, C5 still -8 dB | partly |

## Engine (the sampled family)

All in `note-dsp` `piano.rs` and `note-instrument` `compile/sampled.rs`; a built-in profile carries
`Mechanics::NONE` and renders bit for bit as before (the pinned golden hashes are unchanged).

- **`layers.crossfade: "equal_power"`** (and for file zones): cos/sin layer gains. Two recordings
  add as uncorrelated signals, so a linear blend dips 3 dB at its middle.
- **`mechanics.align`** (seconds): each recording starts that long before its own attack,
  measured once when the recording is prepared (`sample::Pcm::onset`: the first frame within 5 % of
  the opening peak). The Salamander layers of one note differ by 2-6 ms of pre-roll, which
  cancelled their low partials in a blend (the 4-5 dB dips) and added about 10 ms of latency.
- **`variation`**: per-strike tuning (±1.6 cents), level (±0.8 dB), tone (±10 %), start (+1.5 ms)
  and, on about half the strikes, the neighbouring root on the key's other side within 2 semitones
  (another string's recording). Seeded like `rand` (onset frame and key), so renders repeat.
- **`mechanics`**: `hammer` and `damper_noise` bursts (seeded white noise through a one-pole
  low-pass and a bandpass, exponential decay, through the voice's tone filters so a felt voice's
  thump is as dark as its notes); `damper` (seconds: after the key up the strings fall exp(-t /
  damper); key-tracked in the definition, 40 s above key 89, lifted by Pedal); `width` and `pan`
  (the recordings' side scaled, then an equal-power pan by key). The key up reaches the voice
  through the controller's release envelope (`RenderCommand::Envelope`), so it follows the
  sustain pedal as the release does. A damped voice reports its sources ended once 100 dB down,
  and the host cleans it.
- **`string_resonance`** chain block (`rust/dsp/src/chain/string_resonance.rs`, either field): 48
  tuned harmonic string resonators (E1-D#5), Hermite-tuned to 0.07 cent, key-tracked T60, loss
  filters solved per string; 23.2 bus units. A played note excites the strings whose partials it
  shares, as a piano's undamped strings do.

Costs: voice 4/48 units (as Felt; the action is priced at two stereo filters, `cost::ACTION`), bus 78/160.

## Open

- **Real release samples** are not in the 120-file set; key-up is modelled (damper fall plus felt
  noise), not recorded.
- **The resonance follows the Pedal knob, not the sustain pedal.** Chains do not see CC64; the
  sustain pedal holds notes (and their own ring) as before. A pedal-driven key into the block
  would close it.
- **Una corda** is the felt end's tone, not a recorded or modelled two-string strike.
- **Round robin** is the neighbouring root plus micro-variation; a key on a root (one in three)
  has no second recording within 2 semitones (similarity 0.98-0.99), and an alternate root can be
  up to 3 dB louder or softer than its neighbour (the recordings' own levels; seen as a 0.9-1 dB
  spread over five strikes).
- **Stereo** is narrowed and panned, not re-imaged: a recording whose own balance is off (C5,
  -8 dB) stays off. Measuring each recording's balance at preparation would let the voice correct
  it.
- **The lab host keeps every recording it loads (at most 64)**, so a demo phrase must use fewer
  zones; the app's hosts evict by LRU.
- **Loudness across the keyboard** spreads 9.0 dB at mezzo-forte (the old Felt 7.3 dB); a key-tracked level would even it.
- **Tuned by measurement, not by ear.** Listen first to the hammer thump at the felt end, the
  Pedal knob's ring, and the alternate-root repeats.

## Demos

`render-phrase piano --out artifacts/piano`: the default, the four pad corners, a sweep of each
control, and the same song on Felt, Grand piano and Bedroom Felt for A/B, each matched to
-16 LUFS (quieter where a peak would pass -1 dBTP), with `index.md`, `index.json` and
`measurements.json`.

## Tests

- `dsp`: `piano::tests` (mechanics inactive by default; damper falls by its time constant to
  silence; hammer at the onset and felt at the key up, seeded; placement keeps power),
  `piano_mechanics_no_alloc.rs` (starts, key-ups, damping to the reported end, cleanup: no
  allocation), `string_resonance` known answers in `chain_blocks.rs`, the pinned goldens.
- `instrument/tests/stock_piano.rs`: schema, compile, budgets, controls; the felt and grand ends
  are the old tones; equal-power blend; eight strikes differ within limits and repeat exactly;
  the action follows the key and the Pedal knob; profile evaluation does not allocate.
- `instrument-lab/tests/piano.rs`: on the real recordings, the crescendo seams, eight repeated
  strikes that differ and keep their character, dampers by key and Pedal, the open strings, the
  image.
