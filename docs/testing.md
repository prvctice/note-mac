# Testing NOTE

## Set up

Use Node.js 22 or later and Rust (see [the source setup](../README.md#build-from-source)), then run `npm ci` once.
The browser tests also need Google Chrome.

## The commands

| Command | What it does | When |
|---|---|---|
| `npm run check` | Types, third-party notices and the desktop protocol. No tests. | Every edit |
| `npm test` | Builds, then the Node tests, the sound hashes, songs, the engine's recording, devices, library and export, and the desktop session. About five minutes once the builds are warm. | Every build |
| `npm run test:ui -- [words]` | Builds, then the browser tests in headless Chrome. Words pick files by path: `-- mixer drums`. | After interface work |
| `npm run test:full` | Everything above, every Rust crate, the slow tests, the web engine, the toolkit and the plug-ins. Hours from cold. | Before a release, or overnight |
| `npm run test:app -- <suite>` | Drives the packaged app. It takes over the Mac. Run it without a suite to list them. | When the Mac is free |
| `npm run test:sound` | The sound hashes alone. | After audio work |

`npm test` and `npm run test:full` run every step and list the failures at the end.
`npm test -- --node` runs only the Node tests.

Headless Chrome is started once per browser test, which can raise keychain prompts. Run `test:ui` and `test:full`
when nobody is using the Mac.

## When a sound changes

Every shipped sound must render the same samples as `tests/fixtures/render-hashes.txt`. If a change in sound is
intended, run `npm run test:sound -- --update` and commit the new baseline in the same commit, saying which sounds
changed and why. Any other change must leave it alone. The same applies to the Rust goldens and to limits that depend
on a sound, such as how long a note rings.

## Where tests live

| Folder | Run by |
|---|---|
| `tests/*.{cjs,mjs}`, `tests/desktop/`, `tests/web/` | `npm test` |
| `tests/desktop-ui/`, and any test that imports `tests/lib/browser.mjs` | `npm run test:ui` |
| `rust/*/tests/` and each crate's own modules | `cargo test`, in `npm test` or `npm run test:full` |

Both runners find files by folder ([test-files.mjs](../scripts/test-files.mjs)), so a new file needs no list.
One Node test alone: `node scripts/test.mjs looper`, or `node tests/<file>` after `npm run build`.

The interface tests run the desktop page on a pretend host, [fake-desktop.mjs](../tests/lib/fake-desktop.mjs), whose
header says how to use it. Nothing opens a window.

The page exposes `window.__vizi` to tests only when its URL has `?test`. Load test pages with `?mute=1&test`.

## Writing a test

- Extend the test that already covers the behavior. Add a file only for behavior no test reaches.
- Test what a player can see, hear or keep, not source text or internal call counts.
- Do not assert wall-clock speed or wait a fixed time. Wait for the thing itself.
- A Rust test that guards sound, recording, saving, timing or the audio thread belongs in `scripts/test-quick.mjs`.

## Hardware tests

These need a real Mac, devices or an app bundle, so no command runs them.

| Test | Needs |
|---|---|
| `cargo test --manifest-path rust/native-window/Cargo.toml -- --ignored midi` | macOS MIDI service and virtual ports |
| `cargo test --manifest-path rust/native-audio/Cargo.toml --lib -- --ignored workgroup this_macs_latencies` | A multi-core Mac with audio devices |
| `python3 scripts/test-desktop-held-notes.py <NOTE.app>` | A QA build |
| `python3 scripts/test-desktop-link.py <NOTE.app> <link_peer>` | A network with no other Link session |
| `python3 scripts/test-desktop-midi-hotplug.py <NOTE.app>` | A QA build |

By hand: iPhone, iPad and Android browsers, physical MIDI controllers, microphone and line input, and listening.

## Comparing pictures

These are tools for looking, not gates. Each script's header lists its options.

- [ui-shots.mjs](../scripts/ui-shots.mjs): every surface of the interface, compared pixel for pixel.
- [smoke.mjs](../scripts/smoke.mjs): every scene and look, with frame timings.
- `npm run verify:same -- --against <commit>`: both of the above, this tree against a commit.
- `node tests/picture-scratch.mjs`: what each renderer allocates; `NOTE_PICTURE_BASELINE` compares frames.
