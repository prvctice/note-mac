# Provenance of the stock Piano's tables

The version 3 stock Piano used the damper bake in `off-plain-damper/tables.json`. The public copy normalizes the analysis filename. The two steps below reproduce that historical base. The current version 7 stock Piano plays `rust/instrument/tables/note-grand.json`, which includes the subsequent voicing and decay edits.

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
