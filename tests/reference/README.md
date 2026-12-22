# Frozen migration references

These JavaScript snapshots preserve the behavior of the verified browser implementation for differential tests.
They are test fixtures, not an alternate application backend. Application code must never import this directory;
the release scanner rejects everything under `tests/`.

The initial pitch, note-bus and transport snapshots were taken from the checked, emitted sources on October 31,
2026, before retiring their TypeScript runtime implementations. Transport includes the migration's factory wrapper.

Do not regenerate them on ordinary builds or update them to make a Rust mismatch disappear. An intentional behavior
change needs an explicit expectation and regression case independent of the reference.
