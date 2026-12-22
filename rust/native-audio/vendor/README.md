# Vendored C++ headers

Only the headers NOTE compiles, and their licences. Nothing is modified.

| Folder | Project | Version | From | Licence |
|---|---|---|---|---|
| `signalsmith-stretch/` | Signalsmith Stretch | 1.4.0 | https://github.com/Signalsmith-Audio/signalsmith-stretch | MIT |
| `signalsmith-linear/` | Signalsmith Linear | 0.6.4 | https://github.com/Signalsmith-Audio/linear | MIT |

The 1.4.0 release of Stretch still reports `version` 1.3.2 in its header.

`../stretch.cpp` wraps them for `src/audio_import/stretch.rs`; `../build.rs` compiles it.
