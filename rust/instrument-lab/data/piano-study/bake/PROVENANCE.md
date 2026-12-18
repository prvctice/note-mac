# Provenance of the stock Piano's tables

The version 3 stock Piano used the damper bake in `off-plain-damper/tables.json`. The public copy normalizes the analysis filename. The two steps below reproduce that historical base. The current version 9 stock Piano plays `rust/instrument/tables/note-grand.json`, which includes the subsequent voicing and decay edits.

To repeat the reference-based fits below, set `NOTE_PIANO_ASSETS` to the external recording directory. The shipped instrument only needs the model tables.

## Inputs

| File | What | sha256 | sha1 |
|---|---|---|---|
| `analysis.json` | The Salamander analysis (120 notes, M4) | `6e2206d7e8d43bcaf254c82652719002f88fbff9c66126aaa4b744f6e259e745` | `983010a3f4b09c36eff526d460b3c9cf2d3e23de` |
| `modes.json` | The fitted modes per note (M2) | `3929ced60f7a98e775e3fb81cd3b5cdce47565e3675af73814c9dd0741453592` | `f23bde58553d91dc076307891a3bb5b1dfbcf311` |

## Step 1: BASS2's plain bake (character off)

```text
piano-study fit --analysis analysis.json --modes modes.json --character off --bass-levels off --out off-plain
```

- Public table `off-plain/tables.json` has SHA-1 `e0ade2a79430e293563ce58a36e64175008ece13` and SHA-256 `ceb296c721d265c5b3f8b6f9c67057ebdd121c6ad1ca6de3600687dc44c2db2f`.
- Also written: `off-plain/laws.json` and `off-plain/fit.md`.
- **Checked.** Rebuilt on piano/app at the merge of piano/engine 70b33926 (`piano-study` release build).
  - `laws.json` and `fit.md` came out byte for byte.
  - `tables.json` came out key for key. Its only difference is `source.analysis`, the path string given to `--analysis`.
  - All public copies use the portable filename `analysis.json`. The private build path was removed without changing any instrument values.

## Step 2: the dampers (M5)

```text
piano-study damper --tables off-plain/tables.json --out off-plain-damper
```

- Public table `off-plain-damper/tables.json` has SHA-1 `5497778d39652700608efb7c58cee4ae08fdac4f` and SHA-256 `0c49c5b8028bde4a9dc75b731816a18f8ba0b0801dec11eeb55fd23f4a90b3f0`.
- Also written: `off-plain-damper/damper.md`, the damper laws' report.
- **What it changes.** It sets M5's damper laws into every key's entry (`damper`: felt rates per partial and body mode, delay, landing, buzz and thump; keys 89 and up have no damper and ring on) and nothing else. The name becomes "Salamander-fitted grand (M5, no character)".
- **Checked.** This was built with piano/engine fe6710d5. A full `fit` (with dampers, the default since M5) from the inputs above writes the same keys, key for key: `piano-study fit --analysis analysis.json --modes modes.json --character off --bass-levels off --out <dir>`.

## Use

- `note-instrument` (feature `bundled-piano`) compiles in `tables/note-grand.json`. It pins the sha1 as `piano_tables::NOTE_GRAND_SHA1`, and a test checks it.
- The lab's `bundled_piano_tables` tests check the current table against the historical base field by field, allowing the documented voicing edits. They reproduce the original damper step and, with the external bank, can rerun the plain bake in `the_plain_bake_rebakes_from_its_inputs`.

## Felt voicing for hard strikes

The source table had SHA-1 `6b6e2845a7efb382af4d8a0d03be5cc5a68e70f1`. Its felt model added 21–23 dB to
C♯4's fourteenth partial near 3991 Hz on the hardest strike. The same
model produced abrupt level changes on the top keys. The correction is
in the table, before rendering. There is no filter across the instrument.

To reproduce it, use the following MIDI key, partial (one-based) and
velocity node (one-based) triples in the original table. For each of
the four felt thicknesses, replace that one strip gain by the mean in
dB of the two adjacent keys at the same partial, thickness and velocity.
Round to hundredths, ties away from zero. Keep the lower gain if the
original was already lower.

- C♯4 (61, 14, 4)
- D7 (98, 1, 1)
- F7 (101, 1, 2)
- G♯7 (104, 1, 3)

For A7 through C8 (105–108), limit the fourth velocity node of the
fundamental to +5 dB at each thickness. This keeps the top octave's
rise while removing the jump near A♯7. Leave all other bytes unchanged.
The resulting SHA-1 is `d71d7a71e4987178e5e682ddbcef93288e49cf47`.

## Stereo and level voicing for the listening preview

The input to [hearing-bake.py](../live/hearing-bake.py) is the felt-corrected table above, as shipped in commit `9337929`. Reproduce the table from the repository root in an empty scratch directory.

```sh
git show 9337929:rust/instrument/tables/note-grand.json > "$TMPDIR/base-grand.json"
python3 rust/instrument-lab/data/piano-study/live/hearing-bake.py "$TMPDIR/base-grand.json" "$TMPDIR/voiced-grand.json"
cmp "$TMPDIR/voiced-grand.json" rust/instrument/tables/note-grand.json
```

The new table SHA-1 is `a684aca04a4e8bba82b48971b64c6c86f74c1e81`. The Piano definition also takes the room return's width from 0.85 to 0.65, keeping its decay, mix, dry width and controls.

- We measured each key's 700 ms held sound in a fresh engine instance with the stock controls. The gain on each key's string partials follows its loudness relative to a five-key neighborhood clipped to the keyboard. Estimates from 35%, 70% and 100% touch contribute in a 1:2:1 ratio. We correct about 72% of the difference, leave deviations under 0.7 LU alone and cap upward corrections at 3.2 dB or 2.6 dB in the low bass. C♯4 and F♯5 received separate level trims after checking the stereo changes. The same gain applies at every touch. This keeps each string's velocity response, felt strip, modal tuning and decay intact.
- For notes with high side energy and more than 2 LU of loss in mono, the bake draws the left and right phases of the first six partials closer together, stopping at 6.4 kHz. Each pair rotates around its mean along the shorter arc. The weights account for the sound of the room as well as the strings. On F♯5 an equal-power rebalance also reduces cancellation. The table holds all corrections, adding no processing to the audio thread.
- The mean absolute step in integrated loudness at 70% touch fell from 2.63 to 1.21 LU over the 87 adjacent pairs at 48 kHz. C♯4 lost 2.41 LU in mono, down from 4.44 LU. The largest mono loss among all 264 strikes fell from 5.64 to 3.03 LU. We measured mono by averaging the channels and feeding that average to both inputs of the same loudness meter.
- At 44.1 kHz with fresh 45%, 60% and 85% touches, the mean absolute step declined from 2.70, 2.68 and 2.54 LU to 1.36, 1.35 and 1.25 LU respectively. Some jumps remain, especially near the ends of the keyboard. These measurements describe isolated notes in the default voicing. Listen to held chords, moving parts, and other pad positions separately.
