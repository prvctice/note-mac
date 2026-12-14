# The stock suite's Organ and Waves

**Built on branch `suite/organ-waves` (from capture/main 6c5a156, with `suite/contract`
merged); not pushed.** Two of the six stock instruments, `note-organ` and `note-waves`
(`rust/instrument/suite/`), with the engine work they needed. Both rest at the basement-tape
demo position (warm, worn, a real room, a little tape); users move the pad and three knobs.

| | pad across | pad up | k1 | k2 | k3 |
| --- | --- | --- | --- | --- | --- |
| Organ | soft drawbars ↔ full | rotor slow ↔ fast | Percussion | Drive | Room |
| Waves | warm ↔ glowing | still ↔ evolving | Swell | Drift | Space |

Why the Waves controls: **Glow** is the first thing you want from a pad, how much it shines (the
filter opens and upper octaves bloom in). **Motion** is what makes it a showcase: from a steady
analog pad to one whose filter, image and unison never sit still. **Swell** is how it answers
your hands (how slowly it blooms in and lets go). **Drift** is its character, the worn tape and
analog wobble the basement sound starts from. **Space** is its depth, from a close room to a long
dark hall with a faint echo.

## Organ

Voice (tonewheel family): nine drawbars at **equal-tempered tonewheel pitches** (the 5⅓′, 2⅔′
and 1⅓′ are tempered fifths, and the 1⅗′ is a tempered third 13.7 cents sharp of the fifth
harmonic, which gives a full registration its beating shimmer; the old Organ used exact
harmonics). Steps are 3 dB per drawbar step. The pad across is a journey through five
registrations, each bar interpolated in drawbar steps: flute ballad `00 8400 000`, soft trio
`60 8500 000`, the classic three `88 8000 000`, blues `88 8630 004` and full gospel
`88 8888 888`. Loudness holds within 1.2 dB, so full registrations drive the amp harder.
**The drawbars move under held notes**, as a real organ's do (its drawbars set busbars, not
keys): the voice's bars play at unit level, and the body's `drawbars` block carries the
nine busbar levels and a master level, which the pad sets live.
**Key contacts** (new): each drawbar switches on at its own contact time (0–3.5 ms), bounces
once and switches off within 2.5 ms of the key up. That is the key click, coloured by the
registration. **Every press differs** (per-note variation, merged from `suite/keys-clav`
7f8fd27):
- each wheel is caught at its own phase (`phase` per bar from `rand`, `rand2`, `rand3`: a
  tonewheel never stops turning);
- the contacts' times come from the note's uniforms (`note_uniforms`), with the whole spread
  ±30 % per press (`vary`), so the click is sharper on some presses and softer on others.

**Percussion** (k1): third harmonic, single trigger,
from soft and fast to loud and slow, and it takes the 1′ busbar as on the real organ. Velocity
is ignored.

**Body** (new: the instrument's own processing, first on its bus, not a field): busbar
`drawbars` → tube amp (Drive k2: 1 → 24 dB, bias for even harmonics) → **`rotary`** (new).
Attitude: desk EQ → worn tape (wow 0.06 %, hiss −82 dBFS, 12 kHz top) → glue. Environment:
a wooden basement room (Room k3: 0.45 → 2.2 s, mix 6 → 34 %). Replacing the attitude with
any character keeps the body (tested).

## Waves

The old pad is kept exactly as its core: two saws ±5 cents, a triangle and a sub, through the
key-tracked low-pass that opens over the first moments. Added on top:

- an outer unison pair (±11–18 cents) that grows with Motion;
- three glow layers (an octave triangle, an octave saw, a twelfth) that bloom in 0.5–4.5 s
  after the note;
- per-key analog detune from Drift, and a stronger velocity response (cutoff and level);
- per note (`rand`): the saw pair's detune moves ±1.25 cents and the glow layers bloom
  ±20–25 % sooner or later, so repeated chords never sound pasted.

Attitude: **`motion`** (new) → ensemble → tape saturation → tape (Drift) → EQ → width → glue.
Environment: echo and hall (Space).

## New engine pieces

- **`rotary` chain block** (`rust/dsp/src/chain/rotary.rs`, attitude). A two-rotor cabinet split
  at 800 Hz (Linkwitz-Riley 4). The horn and the drum each have their own first-order inertia,
  with separate rise and fall time constants (horn 0.3/0.6 s, drum 1.7/2.2 s).
  - **Speed:** `speed` is a switch with hysteresis (fast above 0.55, slow below 0.45).
  - **Doppler:** each microphone reads a delay line at `2 + R(1 − cos(θ − φ))` frames, from the
    horn mouth's 0.15 m radius and the drum scoop's 0.10 m.
  - **Beaming:** the horn's gain is `0.25 + 0.75((1 + cos)/2)²`, and it gets duller as the mouth
    turns away. The drum's scoop gives a 6 dB swing.
  - **Cabinet and microphones:** a wall reflection 1.1 ms later carries the opposite Doppler
    shift; two microphones spread by `width`; the horn driver rolls off at 5.5 kHz.
  - **Level:** each rotor is normalized by its RMS gain, so speed and reflection do not change
    the level.
  - Meter: `Chain::rotor_rates`.
- **`motion` chain block** (`rust/dsp/src/chain/motion.rs`, attitude). A trapezoidal SVF
  low-pass per channel whose cutoff moves by up to `depth` octaves.
  - **Path:** a sine at `rate` blends into band-limited random wander through `drift`.
  - **Spread:** the right channel runs `spread/2` of a cycle behind, with its own wander.
  - **Pan:** a constant-power drift of the image.
  - Meter: `Chain::motion_cutoffs`.
- **`drawbars` chain block** (`rust/dsp/src/chain/drawbars.rs`). It carries a tonewheel bus's
  nine live busbar levels and a master `level` as chain parameters, so the pad reaches it the
  way it reaches every chain parameter; the sound passes through. Each block the renderer
  hands `Chain::drawbar_levels` to `InstrumentEngine::set_bus_drawbars`
  (`audio-render` `sync_drawbars`).
  - The engine glides each bus's levels with a 10 ms one-pole while notes sound, and takes
    them at once on a quiet bus.
  - Tonewheel voices multiply bar `i` by level `i` while they sound.
  - A bus never set (the built-in Organ) plays as before, bit for bit.
  - The levels are cleared when a bus is rebound.
- **`body` section** (format). `body: {description?, chain}` is the instrument's own
  processing, compiled first into the plan's bus chain. It is not a field, so no character
  replaces it and no field lists it; parameter ids are `body.<block>.<name>`; expressions
  read the macros.
- **Tonewheel key contacts** (`organ::Contacts`, carried by `InstrumentProfile::with_contacts`;
  format: `drawbars.contacts { spread, bounce_after, bounce, release, ramp, vary }`), and a
  `phase` per drawbar (0..1, an expression: it reads `rand`). The built-in Organ has neither:
  golden hashes unchanged.
- **Live tonewheel plans.** A tonewheel definition without the built-in Organ's bus cabinets
  (`scanner_chorus`, `rotary_cabinet`) now plays on a custom bus:
  - its plan prepares its click burst, which the bus holds (`rebind_bus`), and Organ voices
    read the bus's burst before the bank's;
  - single-trigger percussion is decided by the engine from the keys held on that bus and
    destination (`InstrumentEngine::organ_key_held`, using each voice's new release time);
  - the built-in Organ keeps its hosts' key ledger.
  - Definitions with the cabinet blocks are still refused, and the message now says to use a
    `rotary` block (`live::TONEWHEEL_UNSUPPORTED`). The set, the library check, the logical
    controller (`prepare_custom`) and the MCP advice follow.
- Macros: 4 → 8 (identical to `suite/contract`).

Shared-file changes are additive: new `Kind`/`Block` variants and meters in `chain/mod.rs`, a
new optional `contacts` on the drawbars, a `released_at` field on the voice, and the click
buffer read through a slice.

## Measured (`examples/organ_waves.rs`, see `artifacts/organ-waves/measurements.json`)

### Organ, against B-3X, B-3 V, NI Vintage Organs and the C2D

Drawbars under a held note (`instrument-lab/tests/organ_live_drawbars.rs`): with the pad
dragged from the ballad to full gospel, the 2⅔′ against the 8′ goes from −32 dB (the amp's
own third harmonic) to within 1 dB of its new level in about 30 ms. The band above 8 kHz does
not jump while it moves. The built-in Organ, and B-3X, B-3 V and the C2D, all change sounding
notes as the drawbars move.

| behaviour | references (published behaviour) | old Organ | new Organ |
| --- | --- | --- | --- |
| rotor rates | horn ≈ 0.8 / 6.7 Hz, drum ≈ 0.7 / 5.7 Hz | 0.82 / 6.7, 0.65 / 5.2 | 0.8 / 6.73, 0.67 / 5.68 (fast measured) |
| wind-up, 90 % | horn under ~1 s, drum several s; separate | horn τ 0.35 s, drum τ 0.7 s (≈ 0.8 / 1.6 s), same up and down | horn 0.8 s, drum 3.9 s (up); 1.2 s, 4.4 s (down) |
| horn / drum beating, held chord, slow | deep horn throb, softer drum | 7.9 / 6.7 dB | 13.7 / 10.1 dB |
| stereo (L/R correlation, side/mid) | two mics, wide | 0.96, −16.5 dB | 0.80, −9.5 dB |
| key click, > 2.5 kHz re the note | per contact, varies per press | −37.6 dB (jazz), identical every press; none on Original | −33.8 dB, 1.2 dB press to press, every registration |
| percussion, third harmonic to −40 dB | fast ≈ quarter second, slow ≈ second | 0.03 s (a tick) | 0.24 s (k1 0.2) → 0.78 s (k1 1) |
| 1⅗′ pitch | tempered (+13.7 c re 5th harmonic) | 5.000 | 5.040 |
| drive: power off the partials, 1 note → 4 notes | more keys, more grit | n/a | −35 → −18 dB (k2 0), −26 → −11 (0.4), −14 → −6 (1) |

The rotary block's own known answers (`dsp/tests/chain_rotary_motion.rs`, 44.1–192 kHz):
- rotor rates one time constant in, within 1 %;
- Doppler ±1.85 % at 6.75 Hz, within 12 %;
- drum beating 6.02 ± 0.3 dB;
- horn beating equal to the beam and dulling formula ± 0.5 dB;
- width 0 is exactly mono;
- level within 1 dB at every speed and reflection.

### Waves, against Omnisphere, Pigments and Spitfire's evolving pads

Those are praised for movement that never repeats (many slow modulators), wide images,
deep spaces and velocity that changes the timbre.

| behaviour | old Waves | new, rest | new, motion 1 |
| --- | --- | --- | --- |
| upper band (1–6 kHz) movement, held chord | 0.78 dB | 1.09 dB | 1.53 dB |
| image movement | 0.27 dB | 0.80 dB | 1.19 dB |
| L/R correlation, side/mid | 0.99, −20.8 dB | 0.72, −7.9 dB | 0.41, −3.8 dB |
| velocity: brightness hard/soft, level | ×1.10, 4.4 dB | ×1.24, 5.2 dB | |
| tail to −40 dB after key up | 0.7 s | 2.3 s (k3 0.45); 1.2–5.0 s over Space | |
| rise 10–90 % (glow and room included) | 0.11 s | 1.15 s; 1.98 s at Swell 1 | |

## Old sounds on the pad (`suite::MIGRATIONS`)

- `organ` → `note-organ`: drawbars 0.3, rotor 0.1, percussion 0.2, drive 0.15.
- `waves` → `note-waves`: glow 0.35, motion 0, swell 0, drift 0, space 0.25.

## Gaps not closed

- **Leakage and crosstalk.** The voice's 11 slots are full (9 bars, percussion, click), so
  there is no room for leak tones. It wants either a cheaper leakage source in `organ::State`
  (quiet rotating-phasor tones at nearby wheels, about −50 dB) or a bus leakage generator.
- **Tonewheel waveform and gear-ratio tuning.** The wheels are pure sines. Gear-ratio
  deviations (under 1 cent) need a per-pitch-class table, which expressions cannot index.
- **Scanner vibrato and chorus**: built for the stock Organ as the `scanner` chain block
  (on C3 at rest; docs/instruments/organ.md, "1977").
- **Waves' movement is modest.** The hall averages the moving filter away and the voice's own
  low-pass limits the upper band. Bigger motion wants a voice-level modulated filter (a
  per-voice LFO on the cutoff), which the modal family cannot express.
- **A track sound would drop the body.** When a host plays a MIDI track's voices through a
  track sound slot (`set_track_sound`), the slot's chain is composed from characters only, so
  the body is not there. The drawbars still work on that path, because voices keep their plan
  bus, but the amp and cabinet would be missing. The host should prepend the instrument's
  body blocks to that chain (`native-audio/src/control/sound.rs`, the contract's code). Users
  do not choose track sounds for the stock suite, so this is latent.
- Tuned by measurement, not by ear.

## Commands

```sh
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/organ-waves"
cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example organ_waves -- artifacts/organ-waves
python3 rust/instrument/suite/note-organ.py rust/instrument/suite/note-organ.json   # regenerate the Organ
```

Per-note variation (`instrument/tests/suite_variation.rs`): the same press repeats exactly.
Another press catches the wheels at other phases (covering the turn over 64 presses), and its
contacts' spread varies by more than 1.4×. Waves' saw detune and bloom times differ per note,
within their bounds.

Tests (release):
- note-dsp 308 pass, including the unchanged organ, piano and Rhodes/Ice goldens;
- note-instrument 146 pass (with `suite_variation`), including `live_tonewheel` (4: plays live, single-trigger percussion, the live drawbars' 10 ms glide,
  cabinet refusal, allocation-free swaps and notes);
- audio-control 29 and audio-render 32 pass;
- the lab: 111 pass (including `organ_live_drawbars`: a held note follows the pad within 50 ms with no click, and the cabinet survives an attitude swap), 5 fail, the same capture and character tests that fail at the contract
  commit 98d3c8c (wow-rate fits, cathedral loudness, chorus echo, church hall), unrelated;
- clippy is clean for dsp and fmt for all. After the keys-clav merge, note-instrument's clippy stops at `compile/blocks.rs:420` (a needless borrow on a November 4 line, not this branch's), and audio-render's at `large_enum_variant` on `Control` (the contract's larger `ControlValues`).

I did not build native-audio or note-mcp on this branch (one MCP string changed).

A private target directory is used because the shared one (`capture-analysis`) is keyed by
relative path: sibling worktrees' builds of note-dsp were linked into this one's tests.
