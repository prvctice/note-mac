# Native session host

The desktop app uses this crate as a library, with `default-features = false`. It runs the control thread between the interface and the audio engine: the session, commands, song and preference persistence, songs, MIDI input and output, Ableton Link and export. See the [architecture guide](../../docs/architecture.md) and [native audio](../native-audio/README.md).

## Development tools

The `ui` feature, on by default, also builds `note-native-window`, an older egui window. It is a test harness for the native engine, not the product interface: the app shows the interface in `index.html`.

- `examples/`, `fixtures/` and `assets/` are used by the harness and its tests.
- The `verify-*.mjs` scripts check the reports and recordings from harness runs (`--qa <name> --interactive --silent --data-dir <directory>`).

Run the crate's tests with `cargo test --manifest-path rust/native-window/Cargo.toml`.
