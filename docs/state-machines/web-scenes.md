# State machines: web host, shared core and scenes

## Second pass, 2026-11-22: web host and scenes

Branch `sm/second-web`. Acting on the second audit's area B (nine machines, B1–B9). Every fix has a headless Node
test that failed for the audit's stated reason before the change and passes after it; all of them run in the default
suite (`node scripts/test.mjs`, top-level `tests/`). None of this has been seen in a real browser: no browser, Chrome or
sound was run in this pass.

| | Machine | Status | Test |
|---|---|---|---|
| B1 | Web audio unlock | done (host; the first-visit hint followed on 2026-11-22) | `tests/web-host-audio.mjs`, `tests/web-sound-hint.mjs` |
| B2 | Web host boot and its failure | done | `tests/web-host-boot.mjs` |
| B3 | Song control pump and its failure | done | `tests/web-host-control.mjs` |
| B4 | Engine processor gate and fault | done (the Rust pending/refused split `dfa77a31`; both waits bounded at 10 s) | `tests/web-engine-processor.mjs`, `rust/web-session` `bound_tests` |
| B5 | Lost WebGL context: who recovers which canvas | done | `tests/scene-context-owner.mjs` |
| B6 | Frame loop run state and the film hold | done | `tests/frame-loop-run.mjs` |
| B7 | Clip sequencing (Shimmer, Signal) | Shimmer done; Signal partly (skip, no phase type) | `tests/scene-clip-deck.mjs` |
| B8 | Web session drum-kit install | done in Rust `a15f04ee` (the page shows the failure only on the console) | `rust/web-session` `kit_tests` |
| B9 | Retired visuals repaired in two languages | done: the core's scenes step owns it (`73e83081`); main.ts's lines went with the WASM rebuild | `scene_catalog` `a_save_on_a_retired_visual_…`, `tests/visualizer-persistence.cjs`, `tests/settings-golden.cjs` |

Shared rigs: `tests/lib/web-host-rig.mjs` (the web host and its hook in Node: a fake AudioContext whose resume the test
allows or refuses, a fake worklet node whose processor the test speaks for, gesture listeners, a fetch over the
repository; the interface core runs for real) and `tests/lib/fake-media.mjs` (a WebGL 2 context that takes every call,
`<video>` and images the test loads or fails).

### B1. Web audio unlock — done (host)

`src/web/host.js` `audioUnlockStep(state, event, contextState)` is the one transition function: phases `locked` (never
ran), `unlocking {from}` (a resume asked), `running`, `interrupted` (ran, then the browser suspended it); events `ask`
(a gesture or a note the page sends), `settled` (a resume answered: the context's state decides, not the promise),
`statechange`. Every gesture asks again until the context runs, and after an interruption; the `started` latch is gone.
The AudioContext and the gesture listeners now exist before the host's data and engine load. Health publishes
`audioUnlock` beside `ready` (engine built) on the events and state lanes. Illegal events and phases throw (tested).

Done on 2026-11-22 (the picture cost pass, docs/web/WEB-SPEED.md section 7): `soundStartHint` now follows the host's
snapshot and goes, storing its flag, only when `audioUnlock` is 'running'; `audioUnlock` is on the snapshot type. Not
done: showing the line again while `interrupted`. What was left read: `soundStartHint` still goes, and stores `soundHint = '1'`, on
the first pointer/key/touch whatever the host did. The change: instead of the gesture listeners, subscribe to the
desktop snapshot (src/desktop/client.ts event listeners) and call `gone()` when `snapshot.audioUnlock === 'running'`
(the field comes through `acceptHealth`'s `Object.assign`; add `audioUnlock?: 'locked' | 'unlocking' | 'running' |
'interrupted'` to the snapshot type). While it is `interrupted` the page could show the same line again ("sound starts
when you press a key"). The field is deliberately not called `audio`: `Object.assign(snapshot, health)` would overwrite
the snapshot's `audio` view.

### B2. Web host boot — done

`src/web/host-hook.js` owns `boot`: `loading {pending}` → `ready {host}` | `failed {error, at}`, changed only by
`enter()` (any other move throws). A failed boot (the host data, the engine's download or compile, the core, the worklet
module, the processor's own start) answers every lane in the bridge version: `desktop_events` and `desktop_state` carry
health `{phase: 'failed', ready: false, error}`, so the page's existing recovery screen shows with Reload;
`desktop_restart` reloads the page (the retry); commands are refused with the reason. A failed boot closes its
AudioContext and removes its gesture listeners. `__NOTE_WEB_HOST__.boot` publishes `{phase, error}`.

Done on 2026-11-22: on the web (`desktopApp` false) the recovery screen says "Sound stopped in this browser. Reload
the page to start again." (`src/desktop/client.ts` `recoveryWords`, `tests/web-recovery-words.mjs`). What was left read:
the recovery screen's words are the desktop's ("Native audio stopped. Reload NOTE to reconnect.",
src/desktop/client.ts `recovery()`), with the reason in the details. Web wording needs a change there (for example
"NOTE could not start in this browser. Reload to try again." when `hostCapabilities?.desktopApp === false`). A boot that
hangs (a fetch that never answers) still shows "starting" for good: the 25 s slow-loading screen is cleared when
main.js boots, before the web host does.

### B3. Song control — done

`src/web/host.js` `song = {phase: 'running', due, timer} | {phase: 'failed', error}` replaces the loose `due` /
`pumpTimer` pair. Every call on the control goes through `call()`: a throw fails the control once (timer stopped,
health failed with the reason, song commands refused with it, the state lane keeps the last lanes). A pump's or
capture's `out.error` is now logged once per distinct reason (it was dropped). The test frees the control to make
its calls throw; a real trap (a Rust panic in the core) was not produced.

### B4. Engine processor — done in JS, pending plans need Rust

`src/web/engine-processor.js` `phase`: `building` → `binding` → `ready`, any → `faulted`, changed only by `enter()`
(illegal moves throw), replacing the `allBound` latch. The gate holds a key only while some instrument is still waiting
(`bound` = -1); an instrument reported -2 no longer holds every message behind the first key forever. A faulted
processor empties its queue and keeps nothing sent to it. `src/web/host.js` listens for `processorerror` (a throw out of
`process()`, a panic under `panic=abort`) and sets health failed; a posted engine error now also clears `ready`.

Not verified: `tests/web/engine-worklet.mjs` (byte parity, Chrome and the web engine build) was not run. The gate's
behaviour is unchanged when every instrument binds, which is the parity script's case.

Needs Rust: a plan waiting for a free bus (`PlanStatus::Pending`) reads -2, the same as refused, so its keys are now
refused by the engine instead of waiting. The change, in `rust/web-session/src/lib.rs` `WebSession::bound`:
`Some(Some(PlanStatus::Pending)) | Some(None) => Err(true)` (still waiting, -1), `_ => Err(false)` (refused, removed:
-2). Then the processor waits for a pending plan and plays everything else.

### B5. Lost WebGL context — done

Owner table: the scene host owns the context of every canvas it makes (it marks the entry Stale and revives it on a
fresh canvas); Galaxy owns the playing surface (it rebuilds in place). `NoteRecovery.recovers` asks only these.
`src/core/rust-scene-registry.ts` `makeCanvas` now listens on every canvas it makes; the entry's `gl` flag only says
whether it counts in the warm set. Pool (`gl: false, keep: true`) is therefore recovered like every other scene,
whether its context is lost while it shows or (hidden, kept) in a GPU reset after it was visited: no more recovery
screen, halted loop or stopped take. Per canvas, the phase is the registry entry's (live, Stale = lost, loading again =
restoring, failed after the revival budget), Galaxy's own `lost`/`failed` for the surface.

The load host now says `contexts: 'replace'`, so Shimmer and Cumulus do not also rebuild themselves in place when the
browser restores a hidden canvas the registry will replace anyway (Shimmer opened a new clip video in the background);
on their study pages (no `contexts`) they still rebuild in place, now letting the old GL ledger, its listeners and the
old clips go first (Shimmer made a second ledger on the same canvas and never closed the old video).
`tests/reference/scene-registry.mjs` (the frozen reference the Rust host is compared with) was changed in the same
place, marked as the B5 contract. `tests/galaxy-restore.mjs`'s "gl: false is not owned" became "is owned".

Left: the audit's suspected Galaxy pool-toy load failing on a lost context and turning the toys off (`main.ts:212`)
was not reproduced or changed.

### B6. Frame loop run state — done

`src/core/frame-loop.ts` owns `run: stopped | running {token} | held`, changed only by `enter(start | hold | release)`.
Every requested callback carries its run's token; a stale one does nothing. `start()` while running is a no-op;
`frame(now)` (the film's own drawing) never asks for a callback. `src/core/film.ts` holds the loop right after its cover
and releases it at the end (it called `start()` while the live loop's last callback was still queued: a film that
failed right after its cover left two chains for the rest of the session). main.ts's `halted`/`requestFrame` film
conditions are unchanged and now redundant.

### B7. Clip sequencing — Shimmer done, Signal partly

Shimmer (`scenes/shimmer/app-scene.ts`): `clipState.phase: playing | preloading | jumping | dissolving` (replacing the
`dissolve === JUMP_DISSOLVE` flag), changed only by `stepFootage` and the clip action, published in
`stats.clipPhase`. A next clip whose video errors, or has no picture 5 s after it was due, is closed and the one after
opened (`stats.skipped`). Signal (`scenes/signal/app-scene.ts`): a next shot whose video errors is stepped over for the
one after, up to three in a row (past that the footage is missing as a whole and the current shot stays on screen, as
before); `canvas.dataset.skipped` counts them. Signal's shot sequencing was not given its own phase type (its
`requested`/`pending` pair stays): partly done. Nothing changes while every clip loads.

Left: the suspected WebKit stall from Signal copying a just-started shot every frame (needs WebKit to check).

### B8. Web session drum-kit install — left, needs Rust

No JS-level test is possible without the web engine build (`note_browser_audio.wasm`). The change, in
`rust/web-session/src/lib.rs`:
1. `KitPort::failed` records the failure for the page instead of doing nothing: give `KitPort` a
   `notice: &'a mut Option<String>` and set `Some(format!("The {kit} kit could not load: {error}"))`; publish it with
   the state message (a `STATE_DRUM_KIT_FAILED` slot = 1.0, read by src/web/host.js into the drums lane's notice).
2. Back off a failing install instead of retrying it every quantum in `service`: add `retry_at: u64` to `Drums`; in
   `service`, skip `sync_drum_kit()` while `matches!(&self.drums.failed, Some((id, _)) if Some(*id) == wanted)` and the
   session frame is before `retry_at`; after a failed sync set `retry_at = frame + 2 * rate` (two seconds).
3. In `KitPort::put`, a commit that parks the kit (`put.slot` is None, "a kit was parked") removes it from the set
   (`self.set.remove(id)`) before returning the error, so the next `has()` does not read it as installed.
Tests: a scripted failing kit in `rust/web-session/tests/session.rs` and `allocations.rs` (no per-quantum allocation
while it fails); the web parity tests must stay byte-identical.

### B9. Retired visuals — done

Done on `sm/second-pass`: the Rust step below is `73e83081`; with `assets/wasm/note_core.wasm` rebuilt from it,
`main.ts`'s `retiredVisual` read and its `delete settings.worlds.ink` went, and `tests/reference/scene-catalog.mjs` gained
the matching step. The scenes step is an every-load normalization (`rust/src/settings.rs` `STEPS`), so it covers every
save main.ts's raw read did. The plan as written:

Move Ink/Paper's repair from `src/core/main.ts` (`retiredVisual`, read from raw storage before `settingsModel.load()`,
and `delete settings.worlds.ink`) into `rust/src/scene_catalog.rs` beside Nature's: after the `skate` block,
`for id in ["ink", "paper"] { if self.is(&m, "ground", id).await? || self.is(&m, "world", id).await? { self.retire(&m,
&d).await?; } if self.flag(&m, "worlds").await? { let worlds = self.get(m.clone(), text("worlds")).await?;
self.delete(worlds, id).await?; } }`, with a test like the `skate` one (line ~1224) for both ids; then remove the
main.ts lines once the core is rebuilt. Check first that this repair step runs on every load (as `skate`'s does), since
main.ts's version reads the raw save before the loader.

### What a person will notice (not seen in a browser)

- Web: a key or click that did not start sound (pressed while loading, Escape first, Safari) is no longer the end: the
  next one starts it; sound that the browser stops later comes back on the next key or click.
- Web: a failed start-up (old browser, no WebAssembly SIMD or AudioWorklet, a failed 8 MB download) shows the recovery
  screen with its reason and Reload, instead of "starting" forever with a flickering error line.
- Web: a broken song control or an engine processor the browser stopped shows the recovery screen instead of a page
  that looks healthy and is silent.
- Desktop and web: a lost graphics context after Pool was visited no longer ends the session on "Graphics were
  interrupted"; Pool reloads when it next shows.
- Desktop: after a cancelled or refused video export the scenes no longer draw twice a refresh.
- Shimmer (desktop and web) and Signal (desktop): one clip that will not load is skipped instead of the picture stopping
  on a still.

## Web audio fixes, 2026-11-23

Branch `sm/second-pass`, from the web audio audit (`docs/web/WEB-SPEED.md` section 8). Headless only.

| | Machine | Status | Test |
|---|---|---|---|
| B10 | The engine's housekeeping (`service`) health | done | `tests/web-engine-processor.mjs` |
| B11 | The audio's strain: the picture gives way, then voices | done | `tests/web-audio-strain.mjs`, `tests/picture-governor.cjs`, `tests/picture-pressure.mjs` |

### B10. Engine service health — done

`src/web/service-health.js`, owned by the processor (`engine-processor.js` `this.service`), changed only by
`serviceStep`, published in each state message (`service: {phase, failures, recovered}`): `healthy` → `retrying` (a
service after a rendered block failed; the next quanta try again) → `healthy` (it worked: `recovered` counts it), or →
`gaveUp` after `SERVICE_RETRIES` (64, about 0.17 s) failures in a row, final: the processor faults and posts "its
housekeeping failed 64 times in a row" (health failed, the recovery screen with Reload). A renderer fault (the pull's
code) is still final at once. The host logs a retry and a recovery once each. Before: any `service` error was a
permanent fault. Not built: restarting the session in place (it would lose what the page holds; Reload is the restart).

### B11. The audio's strain — done

Corrected 2026-11-23: `GRACE_SECONDS` is 0. Voices are shed as soon as the strain begins; the picture steps at the same time. See docs/web/WEB-SPEED.md section 8.

Was W1 and W7 in the web audio audit: relief's `on` flag and the picture's reading of it, two timings that did not
know about each other (relief shed in about 0.1 s; the governor stepped after about 2 s). Now `src/web/relief.js`
`phase`, changed only by `relieve`: `clear` → `strained` (mean over 90 % of the quantum, `since` that quantum) →
`relieving` (still strained after `GRACE_SECONDS`, 2 s; `engaged` counts it) → `clear` (under 75 %, from either; a new
strain waits its own grace); an unknown phase throws. Published in the processor's state message (`relief.phase`), in
health as `audioPressure.strain` (the old boolean `relief` is gone), read by `picture-pressure.ts` (strained or
relieving: strained audio), which the governor answers on its first strained window (`stepsStrained` 1). The grace is
chosen against the governor's window; `tests/web-audio-strain.mjs` checks the picture's step lands first.
