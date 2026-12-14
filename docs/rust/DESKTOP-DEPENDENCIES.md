# Desktop music host without the legacy renderer

The Tauri app now selects only the reusable native music/session library from
`rust/native-window`. Its dependency uses `default-features = false`.
The old egui/WGPU interface is retained behind the `ui` feature; CPU raster
diagnostics use `raster`. The old harness keeps `ui` enabled by default, so its
existing commands and accepted app checkpoints remain valid.

The production desktop dependency graph excludes eframe, egui, WGPU, Naga and
the old tiny-skia renderer. The interface still uses the original local
HTML/CSS/TypeScript and Three.js/Canvas renderers. This changes build ownership,
not the visible interface or the Rust music/DSP implementation.

`npm run check:desktop-deps` checks normal/build dependencies for the legacy GPU
stack. Packaging performs the same check. Use these commands for the reusable
host and retained harness respectively:

```sh
cargo test --manifest-path rust/native-window/Cargo.toml --no-default-features --lib
cargo test --manifest-path rust/native-window/Cargo.toml
```

Both pass: 33 host tests; the default harness additionally passes 122 window and
two sets of 8 raster tests. Desktop tests and clippy pass, and the lean app
passes all ten native record/close/reopen/recovery cases, including Piano and
Felt. Evidence is under `artifacts/desktop-phase2-2026-11-04/minimal-validation/`.

After those checks, Cargo removed only release build artifacts for 14 obsolete
renderer crates in this checkout's shared temporary target. It removed 621 files
(486.6 MiB). `df` showed internal free space increase from 9,338,007,552 to
9,845,682,176 bytes (about 9.17 GiB free). Source, the five protected drafts,
chat/worktree data, accepted app keepers and registry downloads were preserved.
The production host still checks successfully after that cleanup and does not
rebuild the removed renderer stack.

A later pass also removed their unused development artifacts: another 429 files
(341.7 MiB). Its separate `df` snapshot increased from 9,352,282,112 to
9,712,046,080 bytes. This is a measured snapshot, not a promise that other apps
will leave disk usage unchanged. The normal desktop dependency check still passes;
no source, registry downloads or frozen app keepers were removed.

The frozen lean candidate is
`artifacts/desktop-phase2-2026-11-04/minimal-candidate/checkpoints/7c643b979503053f/NOTE.app`.
Its binary SHA-256 is
`7682cae0771cd3d70a923d399bd641e7f99c0cfe67ecba98cdb0a976cfaba1c4`;
frontend `f8ba413f823fa409` remains unchanged with 556 resources. Package/source
identity and push status are recorded in `minimal-checkpoint.json` alongside
the run evidence. Production is untouched.
