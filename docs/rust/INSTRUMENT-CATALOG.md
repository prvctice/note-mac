# Original instrument catalog

This document describes the nine original built-ins. The current Sound panel uses
[twelve stock definitions](../../rust/instrument/suite/) in [suite order](../../rust/instrument/src/suite.rs).

Studio Piano (`note-overtone`) is the first instrument and the default for new tracks.
It models a hammer striking moving strings, with velocity-dependent upper partials,
shared soundboard motion and sympathetic resonance. It uses no recorded samples.
The Studio Piano II preview ID opens on Studio Piano with its track controls.
Piano (`note-piano`) remains independent for existing songs, including earlier piano migrations.

`note_core::instrument_catalog` now owns NOTE's nine authored instrument records, menu order, names/descriptions,
General MIDI programs, engine/bus choices, sample requirements, first-selection defaults, minimum attacks,
visible controls, heard-release conversions and per-voice sound-source policy. The website requires this Rust
catalog before application startup. Native selection and Sound controls read the same records.

The catalog checkpoint's validated website package is `6339b65011f642c7`; the newer
[Rhodes control checkpoint](RHODES-CONTROL.md) validates `e645cd8e4b45ccdf`. Web Audio synthesis remains selected. The native renderer
now supports Glass, Wurlitzer, Vibraphone, Waves and Ice; registering nine instruments in Rust does not implement
the other four native voices. Existing preview ports and the user's browser tab are unchanged.

```mermaid
flowchart TB
    CATALOG["Shared Rust instrument catalog<br/>Nine authored records · defaults · controls · release rules"]
    CATALOG --> WEB["Website adapter<br/>Stable frozen records · JS property reads · warnings"]
    CATALOG --> SELECT["Existing Rust selection policy<br/>Stashes · armed-track follow · track assignments"]
    CATALOG --> NATIVE["Native Sound controls<br/>Names · descriptions · minimum attack · control visibility"]
    WEB --> VOICE["Shared Rust per-voice resolution<br/>Live sound or stored/default sound · missing-key fallback"]
    VOICE --> AUDIOWEB["Existing website Web Audio engine<br/>All nine original instruments"]
    SELECT --> HOST["Native track routing + one NoteBus"]
    NATIVE --> HOST
    HOST --> DSP["Shared Rust sample renderer<br/>Glass · Wurlitzer · Vibraphone · Waves · Ice"]
```

## Ownership and compatibility

The TypeScript catalog no longer authors the records or the musical equations. Its facade keeps import identities
and refuses premature use. The browser adapter builds frozen record/control objects from Rust metadata, retains
the original shared mutable Felt/Ice defaults object, resolves opaque JS identifier identity and emits the original
warning once per unknown value. The fallback remains Rhodes. Native unsupported instruments still fail explicitly;
the native renderer's supported subset has Glass as its existing initial sound.

Rust owns release limits/inverses and the ordered sound-resolution continuation. That continuation requests actual
host reads rather than snapshotting settings. It preserves repeated getters, null/undefined fallback, attack coercion
before later fields, live organ registration, thrown objects and reentry. The host retains opaque field values and
performs JavaScript property access/conversion. This includes the original distinction between arithmetic coercion,
Math coercion, a fixed release's ignored argument and relational comparison accepting BigInt. The continuation
retains no browser object, handle, timer or request; the module prepares its finite metadata cache once.

Typed native callers use the same records, selection-policy metadata, release equations and numeric sound resolver.
Native Sound gets attack visibility and its lower bound from the record. The Looper remains the only owner of
track assignments; this migration creates neither another voice authority nor another saved format.

## Verification

- 2,232 exact comparisons run actual WASM against the unchanged pre-migration catalog. They cover metadata/property
  order, all nine release rules and caps, nonfinite values, host conversion errors, live/stashed/default sound,
  missing/null keys, opaque values, repeated getter order, thrown-object identity, reentry and warning identity.
- 295 native core tests, including three catalog cases, pass. Strict core Clippy passes. The native host passes
  36 audio tests, 66 main window tests and both eight-test raster targets, formatting, strict checks and release builds.
- The packaged application passes six browser workflow checks: exact metadata, trusted selection of all nine sounds
  with unchanged descriptions/controls, nonarmed track routing across live selection, note input/release, explicit
  refusal of a missing catalog ABI, and successful normal reload. No unexpected page errors occur.
- Ten desktop/mobile captures against accepted package `b8d46e6fa18d0854` have zero changed pixels, rectangles,
  accessibility fields or DOM content. The current Sound capture was also visually reviewed.
- Actual packaged recording/export/offline checks pass: stereo WAV 4.98 seconds, eight MIDI notes, verified Session
  ZIP and byte-identical re-export after reload, plus restored eight-note loop playback. Package verification checks
  all 543 published files and the import-free core. The default regression suite passes 150 tests, zero failures/timeouts.

The first comparison found a host BigInt conversion-error difference; explicit original operator conversion fixed
it without changing Rust musical arithmetic. A later diagnostic assertion expected an unsigned JS return from an
i32 WASM export and was corrected to its actual signed boundary. The first browser harness loaded an unversioned
second module; it now imports the exact versioned module used by the packaged app. Failed attempts remain retained.

This accepts catalog/application policy and unchanged website workflows, with native metadata/control reuse.
It does not accept the complete native product, remaining DSP/effects, native listening/OS interaction, visual
scene parity, performance or website Rust synthesis activation. The current native binary was unit/layout checked;
the earlier Waves real-window captures retain their original binary scope. No new visible window was launched.
Nothing was pushed or deployed.

Bound validation · [Architecture map](../ARCHITECTURE-MAP.md) ·
Four-instrument native audio milestone
