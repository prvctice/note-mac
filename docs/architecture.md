# NOTE architecture

The Mac app and web player share an interface and [NOTE Audio](../AUDIO_SUITE.md), the Rust audio engine. The host determines how audio reaches a device, how files are saved and which controls are available. NOTE Instruments and the toolkit reuse parts of the same code without launching the app.

[Desktop diagram](ARCHITECTURE-MAP.md) · [System boundaries](SYSTEMS.md) · [Audio](../AUDIO_SUITE.md) · [Testing](testing.md) · [All documents](README.md)

## Choose an entry point

| Target | Start here | What it connects |
| --- | --- | --- |
| Mac app | [Tauri host](../src-tauri/src/) and [desktop client](../src/desktop/client.ts) | Native window, audio and MIDI devices, song library and desktop commands |
| Browser player | [Host hook](../src/web/host-hook.js) and [web host](../src/web/host.js) | The same interface with an in-page command handler, WebAssembly and Web Audio |
| Instruments plug-in | [Processor](../plugins/instrument/Processor.cpp) and [Rust library](../rust/note-plugin/src/lib.rs) | A DAW's MIDI and audio buffers, with one instrument engine per instance |
| Toolkit | [Package sources](../packages/README.md) | Standalone UI controls, color palettes and the NOTE Audio JavaScript module |

## Follow a note

1. A keyboard or pointer gesture reaches the interface through [the app entry point](../src/app.ts). The [desktop client](../src/desktop/client.ts) routes commands to Tauri or the browser host. Native MIDI can reach the Mac engine independently of the view.
2. The host passes musical intent to Rust. [Song control](../rust/src/song_control.rs) handles track edits, transport and mixing. [Instrument definitions](../rust/instrument/suite/) describe patches and controls.
3. The [renderer](../rust/audio-render/src/lib.rs) mixes instrument voices and applies processing. Mac audio goes through [native audio](../rust/native-audio/). On the web, an [AudioWorklet](../src/web/engine-processor.js) renders a [WebAssembly session](../rust/web-session/).
4. Events update the keyboard and [scenes](../scenes/). State changes update controls. Meters report levels without driving the musical clock.

## Tracks and files

The engine supports six song tracks plus drums. The [Rust configuration](../rust/src/config.rs) defines capacity. The [generated TypeScript protocol](../src/platform/protocol.generated.ts) carries it to the interface. Older documents without an explicit track count use a compatibility default.

The Mac app can record microphone and interface inputs ([audio tracks](rust/AUDIO-TRACKS.md)). The web player uses browser file selection and downloads. Some desktop features can travel through a web edit even when the browser cannot audition them. See [song interchange](../rust/src/web_control/song_file.rs) and [the file codec](../rust/note-file/).

## How the page starts

[`index.html`](../index.html) loads in this order. The `<head>` and inline scripts are classic scripts, because they run during parse, before any module.

1. [Startup recovery](../src/core/startup.ts) is armed before the first paint. It catches errors from the app's files and shows a recovery screen. A lost WebGL context that the app can restore itself does not interrupt.
   Before it, [the case's color](../src/core/case.ts) is put on the page (the Mac app only).
2. [The scene catalog](../src/core/scene-catalog.ts) defines `window.NoteScenes`, which the inline loading line reads.
3. [The web host hook](../src/web/host-hook.js) does nothing in the Mac app.
4. [`src/rust-app.ts`](../src/rust-app.ts) loads and validates the Rust WebAssembly, installs the Rust systems, then imports [`src/app.ts`](../src/app.ts). A missing backend opens recovery. There is no TypeScript fallback implementation.

`src/app.ts` is the composition root. It imports the audio and scene modules that run as they evaluate, then [`src/core/main.ts`](../src/core/main.ts), which builds the instrument, then the interface factories in order. A factory is handed what it uses. A surface made later is reached only from events. `tests/typescript-build.mjs` checks the module order.

Load a file by a script tag or by `import`, never both: in a development checkout the two URLs differ, and the module would run twice. The bytes of the inline scripts are hashed into the release's Content Security Policy, which the release builder recomputes.

The release builder, service worker and update lifecycle are described in [RELEASE.md](../RELEASE.md).

## State, storage and stored names

The app's state lives in [the store](../src/core/store.ts): `settings`, which is saved, and `session`, which lasts for the page. The interface learns state from store subscriptions rather than by watching another surface's DOM. All Web Storage goes through [`storage.ts`](../src/core/storage.ts), which lists every key; [data.md](data.md) is generated from it. [`settings.ts`](../src/core/settings.ts) turns a stored blob into settings through ordered, numbered migrations.

Persisted and external names are never renamed: `note.settings` (and its old name `vizi-light-v1`, still read and written so a rollback keeps settings), the IndexedDB `note-library`, file names and URL parameters. With `?test` in the URL, the page publishes `window.__vizi`, a test facade that nothing in the app reads.

## Notes

Every note goes through the Rust note bus ([`note-bus.ts`](../src/core/note-bus.ts), [`rust/src/note_bus.rs`](../rust/src/note_bus.rs)). Inputs only call the bus; it sounds, lights and logs the note synchronously, and every owner (the player, each loop track) keeps its own voices, so the same pitch from different owners layers. Destinations are subscribed in a fixed order in `main.ts`.

## Scenes

[The catalog](../src/core/scene-catalog.ts) is the single list of scenes: names, groups, posters, looks and settings. [`scene-registry.ts`](../src/core/scene-registry.ts) documents the contract a scene implements. [`scenes.ts`](../src/core/scenes.ts) holds one entry per renderer; module scenes are imported when first shown. Shared Rust policy owns lifecycle, activation, fallback, note routing, held-note replay and error isolation, so a scene that throws is paused without taking the instrument down. The frame loop draws at most about 60 pictures a second, and [a quality governor](../src/core/scene-quality.ts) lowers the render scale under load. See [the scene guide](../scenes/README.md).

## State and phases

A feature that moves through distinct steps keeps one named phase with one owner, rather than a set of flags that each reader combines. A value with several surfaces has one source.

| State | Owner |
| --- | --- |
| Transport | The looper publishes one phase, read through [`transport-phase.ts`](../src/record/transport-phase.ts) |
| An engine setting, such as tempo | The native engine's published value; a change shows as a pending request until the engine answers ([`engine-value.ts`](../src/desktop/engine-value.ts)) |
| What the computer keys play | [`keys-target.ts`](../src/input/keys-target.ts) |
| A line of text with several writers | [`message-line.ts`](../src/ui/message-line.ts) |
| Web start-up, audio unlock, engine processor and song control | One phase each in [`src/web/`](../src/web/), changed by one function |
| The frame loop and recovery of a lost WebGL context | [`frame-loop.ts`](../src/core/frame-loop.ts) and the scene host |

## Crates and build outputs

The desktop app uses `rust/native-window` as a library with `default-features = false`, which leaves out the older native window interface (the `ui` feature) and its graphics dependencies. The core crate builds as an `rlib` for native use; [`scripts/build-rust.mjs`](../scripts/build-rust.mjs) requests `cdylib` when it builds WebAssembly, so both share one compiler cache. Set `CARGO_TARGET_DIR` to choose where build output goes.

## Try a change

- **Control or palette.** Start with [the kit](../src/ui/kit.ts) or [palette rules](../src/ui/palette.ts). Check the gallery and the app, because they share these sources.
- **Sound.** Start with the [instrument guide](../rust/instrument/README.md). A stock instrument is a JSON definition in [`rust/instrument/suite/`](../rust/instrument/suite/), listed in [`suite.rs`](../rust/instrument/src/suite.rs). Compare deterministic renders before changing the baseline.
- **Host command.** Update [the Rust protocol](../rust/desktop-protocol/), run `npm run generate:protocol` and exercise both hosts.
- **Scene.** Add its catalog entry, write it in `scenes/<id>/` as a module exporting `create(host)`, and add one entry in `scenes.ts`. `node scripts/smoke.mjs --scenes <id>` draws it.
- **Panel or surface.** Put its markup in `index.html`, write a factory in `src/ui/`, and call it from `src/app.ts`.
- **Stored key or setting.** Add it to `storage.ts` and regenerate `data.md`, or add a numbered migration in `settings.ts`. Never edit an old migration.

See [testing](testing.md) for the checks.
