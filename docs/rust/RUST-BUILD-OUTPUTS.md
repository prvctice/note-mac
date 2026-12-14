# One core, explicit platform outputs

`note-core` defaults to a normal Rust `rlib` for native consumers. The browser driver explicitly runs
`cargo rustc --lib --crate-type cdylib --release --target wasm32-unknown-unknown` and copies the resulting
validated WebAssembly module into the website. Both platforms retain the same source and shared cache.
Cargo documents that the command's [crate-type option overrides the manifest list](https://doc.rust-lang.org/cargo/commands/cargo-rustc.html).

Previously the core manifest requested both `cdylib` and `rlib` for every build. Native builds produced an
unused dynamic library and unversioned dependency outputs. Reusing those across the root and desktop
manifests was the likely source of incompatible cached `serde_json::Value` identities despite one dependency version.
Scoped cache cleanup recovered builds temporarily. Native consumers now use hashed Rust libraries,
keeping different dependency resolutions separate without creating another target directory.

The verified build order is root core/tests/WebAssembly, native audio tests/build, native window tests/build,
then root tests again. All pass in the same cache without an intervening cleanup. The subsequent complete
website build/test run also passes. This establishes the tested manifests on the current toolchain; it is
not a claim about every possible cross-platform build configuration.

The core's WebAssembly payload changes from **2,822,114** bytes in the previous validated package to
**2,490,642** bytes in this package. All **639 export names and kinds** remain available, with no imports;
enumeration order changes. Required backend, application, media and offline checks pass. Payload size
is measured directly; a launch-time or runtime performance benchmark is not claimed.

Four obsolete native `libnote_core.rlib`/`libnote_core.dylib` outputs were hash-checked and removed.
Current hashed libraries, native executables, WebAssembly, source, saved data, release packages and accepted
bundles were preserved. The cleanup record contains available-space measurements and dynamic-link checks.

The DSP crate retains its existing build setup and validation. This change specifically addresses the shared
application core and its native dependency types; it does not activate Rust synthesis in the website.

[Cycle checkpoint and bound evidence](CYCLE-RECORDING.md)
