# Implicit state machines: rust/src core (non-recording area)

Scope: scenes, ink/paper visuals, input, settings/store/setup, readout/demo/rhodes, instruments, plus loop_persistence, metronome, expression, constellation_voices, mixer_controls. Files are in rust/src unless a path says otherwise. Read-only audit. "Confirmed" means seen in the code; "suspected" means it depends on how a host calls in.

Common shape. Nearly every module here is a Command/Effect/Reply/Advance driver around an async fn. The host runs one effect at a time and the Rust future resumes after each. Each await is a hidden state of the operation. Any shared field (flag, Option, counter) mutated across awaits is an implicit machine, because other operations can interleave between the awaits.

## Ranked implicit machines

### 1. Scene entry lifecycle (HIGH) - scene_registry.rs:339-351, 600-1130
- Owner: `Entry` inside `State.data`. Eleven fields: `scene`, `loading`, `failed`, `stale`, `revived`, `on`, `attached`, `element`, `abort`, `governor`, plus `object`.
- Real states: Unmounted (no element), Mounted-idle, Loading (`loading` set, no scene), Loaded-not-attached (awaiting ready), Live (scene and attached), Failed (while shown, retried automatically after 2 s, 6 s and 20 s of frames on a fresh canvas; then paused until the user returns, which starts a fresh set; a 60 s healthy run also earns them back), Stale/context-lost, Reviving (up to 3 times), Retiring (old scene/element parked in `State.retiring` tokens), Warm-evicted. `on` is an overlay on any of these.
- Transitions:
  - `Mount` (1327), `sync` (1055-1130), `frame` (1131), `load` (960), `revive` (991), `reset` (875), `fail` (747).
  - `guard` (799) moves Live to Failed on any scene-call error.
  - `ContextLost` (1563), `LoadResolved`/`LoadAttached`/`LoadRejected`/`WatchRejected` (1576-1618).
  - `Shutdown` (1165).
- Representable but wrong combinations:
  - `failed && scene` is reachable, via `guard`. The scene stays alive and is ignored until reset.
  - `loading` is never cleared when a load resolves (LoadResolved sets `scene` only). The `State` snapshot masks this with `loading && !scene && !failed`. `sync` and `frame` use "`!scene && !loading && !failed`" as "needs load", so a stale `loading` also blocks reload until `reset`.
  - `stale && failed`, `on && !element`, `attached && !scene`.
- Duplicated ownership:
  - "Active scene" is derived on demand from the ground setting (`active()`, `Effect::MatchesGround`). `Entry.on` is a stored copy refreshed only in `sync`. Between a settings write and the next `Sync`, `frame()` draws the new scene while the old one has not had `setActive(false)` and the new one has not had `setActive(true)` or replay. Suspected.
  - The TS `scene-registry.ts:138` mirrors the same fields. Native keeps `Effect::Commit` mirrors in sync by hand (`set()` at 659 writes Rust and then commits to the host).
- Bugs:
  - `revived` is never reset (confirmed, test `context_retry_budget_is_retained_across_resets` at 2030 makes it deliberate). Three context losses over a whole session, even hours apart, permanently fail the scene until the user leaves and returns. Low-medium.
  - `fail()` returns early if already failed, so a later, different error is dropped. Low.
  - `reset` is not atomic. It nulls fields one `set` at a time, with awaits between. The `retiring` map exists to survive an interruption; `invalidate()` (437) clears it without disposing. Suspected leak on reentrant teardown.
- Risk: high. Biggest machine, most fields, host-driven interleaving.
- Fix: `enum Phase { Unmounted, Idle, Loading(Pending), Loaded(Scene), Live(Scene), Failed(Where), Stale{n} }` plus a separate `on: bool`. One `transition(phase, event)` function; `set()` becomes private to it.

### 2. Scene switch and settings world swap (HIGH) - app_settings.rs:315-382 (`switch_world`, `Apply`, `GetScene`); scene_catalog.rs:326-515 (migrations)
- Representation: `settings.world`, `settings.ground`, `settings.walkMode` and `VisualWorld` (what is rendering) must agree. Per-scene looks live in `settings.worlds[id]`. The current scene's values live at the top level of settings and are copied into `worlds[...]` only when you leave it.
- Transitions: `switch_world` is about 15 awaited steps. It stashes the current snapshot, assigns the incoming snapshot over settings, sets `ground` (cloud becomes "dark"), `world`, and `walkMode` (overflow or nature), then calls Save, ApplyGround, Refresh.
- Invalid combinations: `world != ground` (except cloud/dark), `walkMode == overflow` with a different world, `ground` in the retired set (spectrum, liquid, shapes, paper, sketch, daydream, skate, water). Past bugs of exactly this kind are why scene_catalog migrates them (e.g. lines 338-405), and `KnownGround` repairs them on load.
- Not atomic (confirmed). A host throw after the stash but before `ground`/`world` are set leaves settings holding the new scene's values and the old world id. Two concurrent Switch operations (user tap and welcome-cycle) both read `current` before either writes, and the second stashes the first's half-applied state. Suspected.
- Also: Welcome auto-cycle (`Effect::Welcome`/`StopWelcome`) is a TS-owned mode flag.
- Risk: high.
- Fix: one `SceneSelection { world }` with ground and walkMode derived from it, never stored. Switch as a single synchronous Rust transaction, with host effects (Save, ApplyGround) after.

### 3. Settings store batching (MEDIUM) - store.rs:225-236, 419-440, 698-760
- Flags: `dirty`, `scheduled`, `seen: Option<snapshot>`, `changed` list, `version`, `settings_at`.
- `queue()` sets `scheduled = true` and then awaits `Effect::Schedule`. If that effect fails, `scheduled` stays true forever and all later notifications are suppressed (confirmed).
- `notify()` clears `dirty` and `scheduled` and takes `changed` before the awaits. If `settings_changes` or a subscriber fails midway, the change list is lost and the other subscribers never hear it (confirmed).
- `seen` lifecycle: it is None until a subscriber wants settings keys. `Unsubscribe` clears it when none remain. A subscription made between the clear and the next dirty gets a snapshot from a different baseline. Suspected, low.
- `SessionState` (store.rs:16-100) holds mirrored app state with stringly typed fields: `recording.state: &'static str`, `backing.state`, `transport.state`, plus `armed`, `waiting`, `count_in`, `record_status: String`, `loading`, `played`, `input_ready`, `panel: Option<String>`. These are copies of recorder, looper and backing state kept in sync by hand (see cross-area).
- Risk: medium.
- Fix: `enum Delivery { Idle, Scheduled, Delivering }` with failure transitions back to Idle. Make session mirrors typed enums derived from the engine snapshot, not set separately.

### 4. Instrument selection and armed-track follow (MEDIUM) - instrument_selection.rs:158-163, 388-475, 566-590
- State: `request: u64` generation counter, `follow_pending: bool`, plus looper per-track instrument ids and `settings.instrument`.
- `select` is about 20 awaited effects: release, keep outgoing for unarmed tracks, stash outgoing sound values, load incoming, select setting, set track, engine select, sample prepare. `request` is checked only for the status text. A newer select does not cancel or order the sample `Prepare` of an older one, and two selects interleave their stash/write of attack/release/brightness/reverb. A stash can capture the other selection's half-written values (suspected).
- `follow_pending` is set before `QueueFollow`. If the host never runs `FollowNow`, follow is disabled forever (suspected, low).
- Dual ownership: the selected instrument lives in `settings.instrument` and in the looper's per-track assignment, reconciled by `keep`, `SetTrack` and `Follow`. Setup restore (setup.rs) re-syncs it again.
- Risk: medium.
- Fix: one `Selecting{target, generation}` state. A superseded select returns early after each await.

### 5. Setup capture/apply/restore saga (MEDIUM) - setup.rs:384-545
- Phases: Capture previous, collect tracks, Apply new (about 20 host calls), await instrument readiness, then either commit or rollback (re-apply previous, clear loop, restore tracks).
- No mutual exclusion in the non-transactional path. The header says concurrent restores keep independent completion order. Two overlapping restores each capture a "previous" that may include the other's partial state, so rollback can restore a hybrid (suspected, web path; the native `transactional()` path delegates to host revision checks).
- The Recording guard (`Failure::Recording`) is checked once at the start and not during the awaits, so recording can begin mid-restore (suspected).
- Risk: medium.
- Fix: a `Restoring{id}` guard in the controller. Reject or queue a second restore.

### 6. Backing sequencer (MEDIUM) - demo.rs:30-36, 179-199, 389-440, 480-560
- `State {Idle, Loading, Playing, Finished}` is a real enum, but transitions are scattered across step handlers (`Load`, `LastClock`, `Failed`, `StopDone`). Companion fields: `timer: Option<TimerId>`, `generation`, `score: Option`, `held`, `queued`, `index`, `cycle`, `last_tick`, `last_second`.
- `Prepared` failing with `MissingLoopBoundary` (demo.rs:390) returns `Action::Fail` and leaves `state == Loading` with no score. Native pre-validates via `validate()` (backing_host.rs:70), so unreachable there. The WASM path is exposed. In native, `start()` refuses when state is Loading or Playing, so a Loading wedge would block restarts (latent).
- `Tick` does not check `state == Playing`. Correctness relies on `ClearTimer` having run. `Prepared` does not check generation, since the host must call `is_current` (suspected).
- A gap above 0.5 s between ticks becomes `Stop(false)` (by design), but the stop publishes Idle, indistinguishable from a user stop.
- `Playing` implies `timer.is_some()` is not enforced (`Reply::Timer(None)` is accepted).
- Risk: medium.
- Fix: make `State` own its data: `Playing{timer, ...}`, `Loading{generation}`. A single `fn transition` that every step calls.

### 7. Loop persistence (MEDIUM) - loop_persistence.rs:29-110
- Five booleans: `ready`, `pending`, `restoring`, `unreadable`, `timer`, plus a ticket queue.
- States: Booting (changes deferred), Restoring (changes ignored), Idle, Debounce-armed, Writing, Unreadable (sticky, never autosaves again).
- `restoring` is deliberately a boolean. A nested load's `load_finished` clears it while the outer load continues, so changes during the outer load get scheduled (confirmed by the comment at 98).
- `ready` is set only by `restore_finished`. If restore throws before the host calls it, autosave is deferred forever (suspected).
- Fix: `enum Persist { Booting, Restoring(depth), Ready, Unreadable }` with a depth counter instead of a boolean.

### 8. Pointer / key hold maps (MEDIUM, repeated four times) - canvas_input.rs:126-175, 413-590; keyboard_input.rs:98-150, 348-420; key_activation.rs:59-130, 255-290; computer_keys.rs:138-340
- Each keeps its own `held` set, mapping pointer, key or binding to midi, and calls the shared note bus. canvas_input also has `scene: Option<ClaimedPointer>`, `duck: Option<ClaimedPointer>`, and capture tokens. A pointer is in one of: scene-claim, duck-claim, note, or nothing. `down` decides by checking claim slots in order.
- Confirmed bug (keyboard_input.rs:392, key_activation.rs:236): when the normalized note has `midi: None`, a held entry is stored but `Release`/`up` only deletes entries whose midi is `Some`. The entry stays forever. In key_activation `Press` returns early for that key, so the on-screen key is dead until dispose.
- `Reset` in all three clears the map without sending note-off. It relies on the host having released the notes first, an implied ordering contract.
- canvas_input: the scene claim is set before `capture()` and `Cursor(true)`. A throw there leaves the claim set, so no other pointer can claim the scene until that pointer's up (suspected, low).
- Risk: medium.
- Fix: one `PointerRegistry<Role>` with `enum Role { Scene, Duck, Note{midi}, Pending }`, shared across canvas and keyboard input.

### 9. Constellation voice ring (MEDIUM) - constellation_voices.rs:61-140
- 16 slots, `next_voice` cursor, `held` maps id to slot. The header concedes that an old key's release can hit a reused slot (confirmed). After 16 note-ons, releasing an old held key cuts a newer note's visual voice. Repeated ids replace their mapping without releasing the earlier slot.
- Fix: slot generation ids, or release by slot only if the slot still holds that note.

### 10. Ink and Paper scene controllers (MEDIUM) - rust/visuals/src/ink_controller.rs:554-760 (wrapped by rust/src/ink_controller.rs); rust/visuals/src/paper.rs:338-420, 1592-1720
- Ink: `active`, `started`, `ready` booleans plus `film_time` whose sign encodes a phase (below zero is the intro countdown, otherwise looping playback). `clear()` resets `started` and `film_time`. `active_finish(false)` clears held but not `started`.
- `film_time` advances by `dt * motion * flow`, so with no notes (`flow == 0`) an intro in progress stalls indefinitely (by design, but an implicit phase).
- Paper: `active`, `started`, `has_drawing`, `drag: Option`, `held`, `touches`, morph/split floats, `construction: Kind`, `transformations`. Phases are: no drawing, dwelling, morphing, released-easing, expressed only through `age`/`dwell`/`morph` thresholds (`age > 2.8 && phrase_work > 7.0 && age > dwell + 0.7`).
- Both ignore `note_on` while inactive but still process `note_off`. Notes held while the scene is off are lost for that scene, and the scene shows nothing if you come back while the key is still down. Low.
- Risk: medium-low.
- Fix: `enum Film { Idle, Intro{t}, Playing{t} }`, `enum Drawing { None, Dwell, Morph{p} }`.

### 11. Render quality governor (LOW-MEDIUM) - rust/visuals/src/quality.rs:143-470 (wrapper scene_quality.rs)
- Fields: `warmup`, `seconds`, `frames`, `fast_windows`, `slow_windows`, `engaged: bool`, `refresh`, `intervals`.
- Phases: Warmup, Measuring-not-engaged (counts slow windows), Engaged-adjusting (steps scale down on slow windows, up after fast windows). `engaged` latches true and only `Restart`/`Initialize` clear it. Hysteresis is all in counters. `Stage` is an explicit enum for the operation, but the governor's mode is not.
- `scene_registry` creates one governor per entry, and `dispose_quality()` takes a `disposing_quality` flag that suppresses `governor()` during the dispose pass (a third flag).
- Fix: `enum Mode { Warmup(t), Watching{slow}, Engaged{fast} }`.

### 12. Readout debounce (LOW-MEDIUM) - readout.rs:89-130, 156-400
- Fields: `readout_timer: Option<Timer>`, `silence_timer: Option<Timer>`, `note`, `key`, `sound`, `hidden`.
- Phases: Silent, Settling (60 ms paint debounce), Showing, Silence-countdown (1200 ms). A timer id is stored only after `StartTimer` returns. A timer that fires between the start and the reply is lost (suspected).
- `Paint` with nothing sounding leaves the old `note` showing until the silence timer clears it. Intentional, but implicit.
- `hidden` (first-note hint) is a one-way latch.
- Fix: `enum Readout { Silent, Settling(timer), Showing{name}, Decaying(timer) }`.

### 13. Rhodes voice (LOW-MEDIUM) - rhodes_control.rs:7-12, 142-200, 253-300
- `State { ended, released, stopped }` is three booleans for a lifecycle Held, Released, Stopped, Ended. `state()` derives released from ended. `Release` sets `released = true` before the first host effect, so a host error at the first Clock/Compare effect leaves `released == true` with no envelope applied. A later `Release` is a no-op, and only `Stop` recovers it (confirmed).
- Fix: `enum Voice { Held, Releasing, Stopping, Ended }` set after the effects succeed.

### 14. Mixer fader drag (LOW) - mixer_controls.rs:63-145
- `drag: Option<Drag>` with pointer id. `begin` refuses a second drag, `end` ignores other pointers, `cancel` restores the start value. Escape is the only cancel path. A lost pointer-up (focus loss) leaves `dragging()` true, so `begin` returns None for every later press. Suspected; cleared by TS pointercancel if wired.
- Fix: explicit `enum Fader { Idle, Dragging }` plus a host "blur" cancel.

### 15. Metronome (LOW) - metronome.rs:23-85
- `running` and `free` booleans plus cursor. `select_mode` sets `free` before the timer exists, so `free && !running` is representable and masked by `free()`. Low.

### 16. Settings schema migrations (LOW) - settings.rs:14-90, 270-420; scene_catalog.rs:330-515
- Two mechanisms: a numeric `schemaVersion` and per-step flags (`poolOpeningV1`, `roomLightV2`, `flowColorV1`, ...). `pending(step)` reads the flag from Saved for some steps and Merged for FeltTape/IceVoice. Flags are set inside the step. The scene_catalog pool-opening block (476-485) reads `poolOpeningV1` from the saved record but never sets it. settings.rs:515 sets it afterwards. This is correct only while the two always run in that order (suspected fragility).
- `MetronomeOff` forces metronomeOn false on every load (normalization, not migration).

## Explicit state machines (done right, no deep analysis)
- demo::State {Idle, Loading, Playing, Finished} - explicit enum, but see #6.
- settings::Step, an ordered migration table (STEPS) with versions.
- Per-operation step enums: computer_keys::Step, readout::Step, rhodes_control::Step, demo::Step, quality::Stage, setup/scene_registry async-fn operations.
- The shared Command/Effect/Reply/Advance driver in scene_registry, scene_catalog, store, settings, app_settings, setup, canvas_input, keyboard_input, key_activation, instrument_selection.
- ink_controller Phase {Hold, Morph}; keyboard_view::KeyKind; visuals ink_transition Side/FillKind/MaterialMode; rhodes_control Purpose.
- transport::TransportQueue (ordered cancellation tokens) and loop_persistence write tickets (ordered queue).

## Cross-area duplications
1. Held-note sets exist in at least ten places, each synced by note on/off calls: canvas_input, keyboard_input, key_activation, computer_keys (rust/src); expression.rs; ink Controller.held and Paper.held (visuals); constellation_voices; demo.held; and note_bus (other agent, the stated authority). A missed off in any layer leaves a stuck visual or voice.
2. `store::SessionState` mirrors recording, transport, backing and looper state as strings and booleans. The real owners are recorder/looper/backing (other agent), and the native window UI has its own copies (tempo, panel) - the known tempo bug is this pattern.
3. Selected instrument lives in `settings.instrument`, the looper's per-track assignment, and the engine voice, reconciled by instrument_selection and setup.
4. Active scene exists as a derived value (settings.ground), `Entry.on`, `VisualWorld`, and the TS scene-registry mirror.
5. Backing playback state lives in demo::Sequencer, `Publication` in the native backing snapshot, `SessionState.backing`, and the click controller's FollowBacking.
6. Loop autosave flags (loop_persistence) mirror the looper's own loading/restoring state.
