# Frozen migration references

These JavaScript snapshots preserve the behavior of the verified browser implementation for differential tests.
They are test fixtures, not an alternate application backend. Application code must never import this directory;
the release scanner rejects everything under `tests/`.

The initial pitch, note-bus and transport snapshots were taken from the checked, emitted sources on October 31,
2026, before retiring their TypeScript runtime implementations. Their musical behavior comes from the production
baseline documented in `docs/rust/production-baseline.json`; transport includes the migration's factory wrapper.

Do not regenerate them on ordinary builds or update them to make a Rust mismatch disappear. An intentional behavior
change needs an explicit expectation and regression case independent of the reference.

`ink-scene.mjs` is the unchanged Ink implementation emitted from `4fc8c0e` using TypeScript 5.9.3. Only the
Paper import and shape asset URL are relocated for this test directory. Source, compiler, configuration and
emitted bytes are bound in `artifacts/rust-ink-controller-reference-provenance-v1.json`. Differential tests
expose private helpers only in isolated test realms; they do not replace the original numerical algorithms.
