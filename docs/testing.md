# Testing NOTE

> **The test facade needs `?test`.** `window.__vizi` (src/core/test-facade.ts: the instrument's API, the test readings
> such as `recordingState`, `preMaster`, `glStats`, `sceneStats(id)`, `lastTakeStats`, and the parts the harnesses
> drive: `__vizi.store`, `storage`, `bus`, `library`, `looper`, `looperHost`, `takes`, `shell`, `timeline`, `display`,
> `menus`, `welcome`) exists only when the page URL has `?test`; src/app.ts publishes it after making the interface.
> Every harness, smoke, ui-shots and browser test loads `index.html?mute=1&test…`; a page loaded without `?test` has no
> `__vizi` (and no other app globals: see docs/architecture.md). Always keep `?mute=1` too. `__vizi` keeps its old
> name on purpose: it is the one legacy name in the code.

## Which check when

Three commands, none of which makes a sound (Node 22; the browser one needs Google Chrome). The app has no runtime
dependencies; the one dev dependency is TypeScript, so run `npm install` once per checkout.

| command | what | when | time |
|---|---|---|---|
| `npm run test:quick` | the page's side (pure Node), the sound against its baseline, the engine's goldens and audio-thread safety, record / overdub / bounce / export / MIDI export, notes on time, songs saved and reopened | before every build that goes to the owner, and after any change to sound, recording, saving or timing | minutes when warm |
| `npm run test:full` | every kept test that needs no browser, each once: all node tests (Cumulus's two-hour run too), the bridge's and the web host's node tests, `cargo test` of every crate | before merging a branch, or overnight | long (the audio crates) |
| `npm run test:browser` | the browser suites: `test:ui` (the desktop interface on the fake host), `test:dsp`, `test:browser-audio` | only when the owner is away from the Mac (it starts Chrome many times) | long |

`npm test` is the node part alone (`scripts/test.mjs`, seconds), and `npm run test:sound` the sound part alone.
No command opens a window: the real-app workflows (`test:desktop-*`) launch the packaged app and are run by hand, only
with nobody at the Mac.

**The quick check** (`scripts/test-quick.mjs`) proves, in order: the page's side (desktop and web note timing, the
session phases, the export and song-list state machines, song and settings formats and their migrations, the looper's
record / overdub / cycle / part spans, off-grid notes kept through save and reload, drums, the web host's boot, engine
queue and key ages, the scene host, the native bridge, the website's save rules); the sound (every shipped sound
renders the same samples as `tests/fixtures/render-hashes.txt`: `scripts/sound-hashes.mjs` names each sound that
changed); the engine (note-dsp's and note-instrument's goldens, no allocation on the audio thread, record and overdub
end to end, bounce and export, MIDI export, notes arriving on time, the piano callback, audio input); songs on disk
(note-core's song format, note-file, the desktop's songs folder). `--node` runs the first part only.

**A sound change you meant**: run `node scripts/sound-hashes.mjs --update` and commit the new baseline with the change,
saying in the commit which sounds changed and why. Any other change must leave it alone.

**Rust test builds are optimised.** Each audio crate's `Cargo.toml` sets `[profile.test] opt-level = 2` (and for its
dependencies): `cargo test` renders at speed with debug assertions and overflow checks still on. Release builds are
untouched.

**Adding tests.** Do not add a new test file for every fix: extend the behaviour test that already covers that part,
or rely on a broader one (the quick check's). Never test code structure (source text, call counts of internals, file
layout): test what a player can see, hear or keep. A new file is right only for behaviour no test reaches yet, and then
it goes in the quick check if it guards sound, recording, saving, timing or the audio thread.

## Layout and TypeScript

The URL root holds only `index.html`, `help.html`, `sw.js` and `manifest.webmanifest`. Page scripts live in
`src/core` (main.js, startup, scene catalog and registry), `src/audio`, `src/input`, `src/record` (takes,
library, exports, looper) and `src/ui`; stylesheets in `styles/`; every scene in `scenes/<name>/` (`ink`, `prism`,
`walk` = the Nature/Dance Floor host, `trek` = Nature, `overflow` = Dance Floor, `shared-pool` = Pool with its ducks,
`systems` = the shared water solver, and the module scenes `aquarium`, `constellation`, `living-garden`,
`night-passage`, `signal`, and `galaxy`, the instrument's own fluid light, which main.js imports).

`index.html` loads one module, `src/app.js` (it imports the page's modules in their order; docs/architecture.md),
after the two classic `<head>` scripts (`startup.js`, `scene-catalog.js`). Modules import each other;
the only globals left are in `src/globals.d.ts`. `package.json` says `"type": "module"`, so Node loads every emitted
`.js` as an ES module: node tests `require()` a module (one instance per process) or, when it needs globals of its own
(fake timers, a fake indexedDB, a worklet scope) or a fresh copy, run it in a `node:vm` context with
`tests/lib/modules.cjs`: `run(files, context, {url, use})` links each file and the modules it imports into that context
(each once per context, as the page shares them), sets `import.meta.url` (`url` overrides it) and returns the files'
exports; `use` links a module the test already has instead of a context copy (objects that must compare deep-equal with
the test's). `tests/lib/audio-record.cjs` wraps it for the audio and record modules (`load()` requires each one's API,
`run()` is `modules.cjs`'s), `tests/lib/page-script.cjs` is its one-file form. The three classic scripts are read as
text and run in `node:vm` (`tests/lib/catalog.cjs`, `startup-details.cjs`). Tests that check a
source's text read its `.ts`: the emitted `.js` is TypeScript's reprint.

TypeScript compiles file for file: each `src/**/*.ts` and `scenes/**/*.ts` becomes the `.js` beside it (no bundling),
so pages and the release builder use the `.js` as before. Emitted files are listed in `.gitignore` by the build.

```
npm run build    # node scripts/build-ts.mjs: type-check (strict for .ts; .js not checked) and emit
npm run check    # type-check only
npm run dev      # build in watch mode + the local server (scripts/preview-server.mjs) on 127.0.0.1:8882
npm test         # node scripts/test.mjs, which runs the build first
```

## Unit tests

```
node scripts/test.mjs            # every node test in tests/ (*.cjs, *.mjs), in parallel, seconds
node scripts/test.mjs --slow     # also the SLOW list: Cumulus through two simulated hours (~2 min without the bake)
node scripts/test.mjs looper     # only tests whose file name contains a word
node scripts/test.mjs --list     # show what runs, what is slow, and why
```

Each test runs as `node tests/<file>` from the repo root, with the compiled Rust backends installed behind the page's
facades (`tests/lib/rust-test-backend.cjs`), and passes on exit 0. Options: `--jobs N` (default min(cpus, 6)),
`--timeout s` (default 60; slow tests get 300), `--verbose`. The run prints a table and exits 1 on any failure or
timeout. `tests/*.js` and `tests/*.html` are browser harness pages and helpers; this command does not run them. No node
test starts Chrome.

The tests are behaviour tests on stand-ins, never main.js text: `tests/lib/fake-dom.cjs` (a small DOM),
`tests/lib/scene-table.cjs` (the app's real scene table on the real host), `tests/lib/galaxy.cjs`,
`tests/lib/web-host-rig.mjs` (the web host on stand-ins), `tests/lib/node-desktop.mjs`. Settings and song formats have
goldens and migration corpora (`settings-golden.cjs`, `settings-migrations.cjs`, `rust-settings.mjs`,
`rust-loop-format.mjs`, `native-loop-files.mjs`); the looper's behaviour is `note-looper.cjs`,
`rust-looper-workflow.mjs`, `rust-looper-cycle.mjs` and the `rust-timeline-*` / `rust-region-*` files; the state
machines (docs/state-machines) have one file each (`desktop-lifecycle.mjs`, `export-voice.mjs`, `songs-watch.mjs`,
`message-line.mjs`, ...).

The old website (the page with no host, before 2026-11-19) and its tests were deleted on 2026-11-23: no test drives
`index.html` without a host any more.

## Interface pixel baseline

```
node scripts/ui-shots.mjs --out artifacts/ui --label mine --viewports 1440,390 --dom   # every surface, two widths
node scripts/ui-shots.mjs --out artifacts/ui --label base --root <clean export>         # the same from another build
node scripts/ui-shots.mjs --out artifacts/ui --compare base mine                       # pixels, rects, a11y, DOM
node scripts/ui-shots.mjs --out artifacts/ui --label s --styles --surfaces rest,sound  # + computed styles (large)
```

Every surface of the interface (the header of `scripts/ui-shots.mjs` lists them: rest and the first-run hint, Sound
with each instrument and the Sampler, Play's three sections, Library empty and with a seeded take, Audio & MIDI, the
Mixer, the record menu, the Tracks band empty and with a seeded loop and its menus, About, the tray on a scene of each
group, the metronome on and armed, recovery, help.html, and Phase 4's loop-save notice) at every width in its
`VIEWPORTS` (1440, 1280, 1000, 800, 768, 390, 375 at 3x, 360 at 3x, 320; `--viewports` picks some) is shot at zero tolerance on Ink with the
scene canvases hidden, `?deal=0`, reduced motion and a seeded `Math.random`, and each shot waits for the readout to
settle (a note's name stays 1.2 s after the note: "note C4" vs "key C" was machine load, not the build), so two runs of
the same build match pixel for pixel. Builds before 8bee224 print the Display at 1x at the phone widths here (CDP's emulated pixel ratio leaves the
canvas's device-pixel box in CSS px; the Display now checks it against the CSS box), so their phone shots show only the
time code and the caps: compare phone shots across that commit by eye. Compare a full run against a full run: surfaces inherit state from the ones before
them. Against a build from before Phase 5b (no `?test` facade), run that commit's own `scripts/ui-shots.mjs` with
`--root` (its page expressions name the old globals); builds from 5b on are shot by this checkout's (it reaches the
recovery screen as NoteRecovery or, before Phase 6b, ViziRecovery). `--compare` writes `compare-A-vs-B/index.html` (each shot beside its diff) and exits 1 on any differing
pixel; `--dom` adds each surface's markup and `-dom.diff` files, `--styles` every element's computed style (to prove a
CSS deletion dead). The system pass keeps `artifacts/ui/baseline` (a clean `git archive 79bd1ed`) as the gate.

## The desktop UI, headless (no app window)

```
npm run test:ui-desktop-headless                  # tests/desktop-ui/smoke.mjs: ten desktop states and their aria states, ~30 s
npm run shots:desktop-ui -- <out-dir> [--pro]     # scripts/desktop-ui-shots.mjs: the same ten states as PNGs
node tests/desktop-ui/songs.mjs [--shots <dir>]   # Library → Songs: new, open, rename, delete + Undo/⌘Z, Clear all + ⌘Z
node tests/desktop-ui/record-ui.mjs               # recording with ⌘R and an audio track in 3 clicks
node tests/desktop-ui/meters.mjs [--shots <dir>]  # the input's hold tick, clip latch, recovered and cut-short takes,
                                                  # the input pairs, and the scene line's contrast on Ink and Galaxy
```

These show the real desktop UI (`index.html?desktop=1`, the desktop entry: ● records the tracks directly, Arm and the
input level on audio-track headers, the stock suite in Sound, the desktop Library) in muted headless Chrome with its own
`$TMPDIR` profile, without the packaged app: nothing opens a window on the Mac, so they are safe while someone works.
They are not the `test:desktop-*` suites, which launch the app. Both need a build (`npm run build`).

`tests/lib/fake-desktop.mjs` is the host: a fake `window.__TAURI__.core.invoke` (and `__TAURI_INTERNALS__`, as Tauri
defines it) installed before any page script. It runs the shared Rust looper from the website WASM
(`assets/wasm/note_core.wasm` through `src/record/rust-looper.js`) behind `loop`, `edit`, `on`/`off`, `captureLoop` and
`loadLoop`, and publishes it as the native host does: the three polled lanes (`desktop_events`, `desktop_state` with
revisions and deltas, `desktop_meters`) in the generated protocol's shapes. It keeps the Library's songs in memory
behind `desktop_songs` (the open song's music is the looper's; seed others with `set({songs: …})`). Audio tracks (with a moving input level while
the input is open), sound fields, the instrument library (the stock suite and the shipped characters, read from
`rust/instrument`), output, storage and MIDI are fabricated, not run. Use it from any headless test:

```js
import {launch} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
const {page, close} = await launch({root});
const fake = await installFakeDesktop(page);            // before the first navigation
await fake.boot({mute: false});                          // the desktop page, booted on the fake (see desktopPath)
await fake.set({audioTracks: {input: {armed: true, open: true}}, levels: [null, -12]}); // inject state; arrays replace
await fake.set({holds: [null, -3], audioTracks: {recovered: [{id: 'take-4', seconds: 42}]}}); // peak holds, a recovered take
await fake.set({loop: {version: 2, length: 16, layers: [...], ...}});                    // a loop document into the looper
await fake.send({type: 'trackKind', track: 1, kind: 'audio'});                          // run a command as the page would
await fake.messages('loop');                             // the desktop_command messages the UI sent, by type
await fake.state();                                      // the fabricated state, the looper's publication, its loop view
```

`window.__fakeDesktop` is the same handle in the page (and `__fakeDesktop.looper` the looper itself). The shots drop
`?mute=1` so the page looks as the app does (sound on): still silent, since the desktop page builds no AudioContext (the
smoke asserts it), the fake plays nothing, and Chrome runs with `--mute-audio`. Not simulated: recording an audio take
(the website looper has no audio tracks; inject `audioTracks.takes`/`recording` to show one), real latency, MIDI
devices and the backing player. Timeline edits run on the WASM looper as the native host runs them (region trim and
delete take included); an edit it cannot run answers `accepted: false` and is listed in `state().unsupported`.

## Scene smoke and visual baseline

```
node scripts/smoke.mjs --label mine                    # every scene x every look, 1440x900
node scripts/smoke.mjs --label mine --scenes pool,ink  # some scenes (ids or aliases)
node scripts/smoke.mjs --label quick --looks first     # default look only (~3 min)
node scripts/smoke.mjs --label phone --mobile          # 390x844 @3x with touch emulation
node scripts/smoke.mjs --label base --root <export>   # serve another build (e.g. verify-same's export of a commit)
node scripts/smoke.mjs --compare system-baseline mine  # side-by-side gallery + difference metric
```

The script serves the repo on `--port` (default 8711, with Range support so Signal can seek its
footage; CDP uses port + 1000) or tests `--url`. Use a different port per concurrent agent. Chrome runs
headless (`--headless=new --mute-audio --autoplay-policy=no-user-gesture-required`; on Apple silicon
headless Chrome renders WebGL 2 on the real GPU through ANGLE Metal, no GPU flags needed). `--headful`
uses an offscreen window instead, still muted.

For each scene and look it clears storage, loads `index.html?mute=1&test&scene=<id>`, waits until
`__vizi.inputReady`, the intro has lifted and every canvas that reports `data-ready` is ready, applies
the look through `__vizi.applySceneSettings` (the `src/core/scene-catalog.js` contract), settles 3 s, measures
5 s idle, screenshots, then plays 50 notes over 5 s through the `__vizi.noteOn/noteOff` test hooks
while measuring again and screenshots midway. Measurements are rAF frame intervals (median, p95,
p99, frames over 33 ms, long tasks) and renderer main-thread task time per frame (`cpu`), which is the
more sensitive number on a fast Mac where frames sit at 16.7 ms. Console errors, exceptions, failed
requests and WebGL warnings are recorded per scene. `Math.random` is seeded so random choices such as Signal's
first shot repeat; `--no-seed` turns that off.

Finally one page steps through every scene with the scene shell's step and counts canvases and live
WebGL contexts after each step (`report.cycle`). This is the baseline for context teardown work.
Contexts created inside workers are not counted.

Output goes to `artifacts/smoke/<label>/` (gitignored): `report.json`, `gallery.html` and
`<scene>-<look>-{idle,stress}.png`. `--compare A B` writes `artifacts/smoke/compare-A-vs-B/index.html`
and `compare.json`. Frames never match exactly because the scenes animate, so the metric (mean absolute
luma difference on 96 px thumbnails, plus mean colour shift) flags rows to look at; it is not a gate.
Defaults flag a diff over 0.06 or a colour shift over 0.04 (`--flag-mad`, `--flag-shift`). Two runs of
the same code (`system-baseline` vs `system-baseline-repeat`) stay at or below 0.03 everywhere except Signal,
whose footage, shot cuts and glitch strobes vary by up to 0.4; Signal rows are marked "volatile" and
not counted as flags, so check them by eye.

The system pass's baseline of the scenes is `artifacts/smoke/system-baseline` (and `system-baseline-phone`) in the main
checkout, from a clean export of master 79bd1ed, with `system-baseline-repeat` as its noise reference. To compare your
branch against it, copy it into your checkout's `artifacts/smoke/` first.

Signal footage (`scenes/signal/assets/**/*.mp4`) is gitignored. Restore it with
`node scripts/fetch-signal-media.mjs`, or copy it from another checkout; without it Signal is marked
"footage missing" and the run continues.

## Looks the same: npm run verify:same

```
npm run verify:same -- --against <commit>              # UI shots (1440 and 390) and the scene smoke, both builds
npm run verify:same -- --against <commit> --mobile     # also the phone smoke
npm run verify:same -- --against <commit> --only ui    # or --only smoke
npm run verify:same -- --against <commit> --base-only  # capture the commit now ...
npm run verify:same -- --against <commit> --reuse      # ... and compare the working tree to that capture later
```

`scripts/verify-same.mjs` makes "the app looks the same as <commit>" reproducible: it exports the commit with
`git archive` into `dist/verify-same/<short>` (gitignored, on the repo's drive; one export at a time), copies in the
gitignored Signal footage from the working tree, builds both with this checkout's TypeScript, runs this checkout's
`ui-shots.mjs` (`--root` the export, then the working tree; labels `same-<short>` and `same-work-<short>` under
`artifacts/ui/`) and `smoke.mjs` (the same labels under `artifacts/smoke/`), compares each pair, prints one summary
(UI shots differing at zero tolerance, with rect, a11y and DOM changes; smoke rows flagged outside the volatile Signal
rows; live WebGL contexts after the scene cycle) and deletes the export, also when a step fails or the run is
interrupted (`--keep` leaves it). Exit 0 when nothing differs or is flagged. The commit must have the `?test` facade
(Phase 5b on). Two runs of the same build differ only in scene canvases' timing attributes in the DOM dumps. Sound is
compared against its baseline by `npm run test:sound` (`tests/fixtures/render-hashes.txt`), which needs no export.

## Still manual

- Real devices: iPhone/iPad Safari, Android Chrome, touch feel, thermal throttling, low-power GPUs.
  `--mobile` only emulates viewport, DPR, touch and user agent on desktop Chrome.
- Physical MIDI controllers and microphone or line input (Web MIDI and getUserMedia need hardware).
- Listening: tone, balance, clicks, latency and anything else heard through speakers. Automated audio
  checks only measure `__vizi.preMaster` through an AnalyserNode.
- The browser harness pages in `tests/*.html` other than the two recording ones (release, passage, signal, etc.)
  are opened by hand in a muted browser.
- Judging whether a flagged visual difference is a regression.
