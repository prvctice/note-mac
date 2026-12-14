# Implicit state machines: TypeScript UI (`src/`), audit

Scope: all `.ts` under `src/` (ui, desktop, core, record, audio glue, input, platform). Read-only. Paths are relative to
`src`. "Confirmed" = verified by reading the code.
"Suspected" = a plausible scenario, not run.

Count: 19 implicit machines (6 high, 8 medium, 5 low), plus 11 explicit ones.

---------------------------------------------------------------------------------------------------------------------

## HIGH

### 1. Tempo ownership (the known bug, plus its siblings)
- **Location:** `desktop/click.ts:7-35` (`showTempo`, `setTempo`, `projectedTempo`, native subscribe); `ui/sound-controls.ts:266-291`
  (drag machine `bpmDrag`); `ui/field-ui.ts:217-239` (direct entry `tempoInput`); `ui/release-ui.ts:78` (arrow keys);
  `core/main.ts:271,281,286,370` (`settings.bpm`, `readout.publish({bpm})`); `audio/rust-click-controller.ts:122,130,139,19x` (the web writer of `#bpm-num`).
- **States:** idle · dragging (moved or not) · typing a value · tapping · "native confirmed".
- **Representation:** at least six copies of one number:
  1. native `snapshot.audio.loop.tempo` (the truth on desktop);
  2. `settings.bpm` (TS, saved by `host.save()`);
  3. `projectedTempo` (a closure cache in `desktop/click.ts`, used to detect native changes);
  4. the Display's `bpm` via `note-readout` (`readout.publish`);
  5. `#bpm-num` text (the Tempo panel's figure, `index.html:233`);
  6. `#bpm-display[aria-valuenow]` (the spinbutton's value);
  plus `session.readout.bpm`.
- **Transitions:**
  - UI → native: drag move → `settings.bpm=` → `host.click.showTempo()` → `desktopSend({type:'tempo'})` only if `canWritePreferences()` and `bpm !== loop.tempo`. Direct entry and arrows call `setTempo` → `settings.bpm=` → `save()` → `showTempo()`.
  - Native → UI: the `subscribe` callback in `desktop/click.ts:20-27` sets `settings.bpm` and calls `host.showBpm`.
  - Tap: `tapTempo` sends `control('tapTempo')` only. The result arrives only through the projection.
- **Writers of the Tempo panel:** on the web, only the Rust click controller writes `#bpm-num` and `aria-valuenow` (`rust-click-controller.ts` effects 14, 17, 19-kind-1). `desktop/click.ts` never touches either element; `showBpm` goes to the Display only.
- **Bugs:**
  - **Confirmed:** on desktop the Tempo panel figure stays "100" and its `aria-valuenow` is never set. Tap, drag, native tempo change and song open all leave it stale.
  - **Confirmed:** the native → UI projection (`click.ts:24`) writes `settings.bpm` but does not `save()`. The persisted settings tempo lags the engine until some unrelated save.
  - **Suspected:** during a fast drag, a state snapshot carrying an intermediate native tempo passes the `bpm !== projectedTempo` test. It rewrites `settings.bpm` under the user's finger and makes the Display flicker. The next move wins, so the visual glitch is brief.
  - **Suspected:** `showTempo()` compares against `loop?.tempo`. When `loop` is null (before the first state) `bpm !== undefined` is true, so a tempo is sent as soon as `canWritePreferences()` flips.
- **Risk:** HIGH. The user already hit it; the number a musician trusts is shown in two places that disagree.
- **Fix:** one tempo value in the store (`session.tempo` or `settings.bpm` as a pure projection of native on desktop). Every readout subscribes to it: the Display, `#bpm-num`, the aria value, the band's count-in estimate. Make `desktop/click.ts` the only writer and have it write the DOM too. Or move the panel figure into the Display's readout path so there is only one render function.

### 2. Desktop session lifecycle: "can I send, can I play" derived in many places
- **Location:** `desktop/client.ts:16-30` (`snapshot`, `stopped`, `closeRequest`, `opened`), `:111-117` (`request` gate), `:227-228` (`desktopReady`, `desktopAcceptingInput`), `:245-280` (`acceptHealth`, `acceptEvents` close-request freeze), `:322` (version mismatch → `stopped`); consumers in `desktop/audio.ts:95,101`, `desktop/bus.ts:98`, `desktop/devices.ts:21-27`, `platform/index.ts:shouldEnableSound`.
- **States (never named):** connecting (storage loading or audio not initialized) · ready · output unavailable · closing (frozen, waiting for fence) · close-ready sent · cancelled ("Keep open") · done/error · stopped (sticky, from backlog overflow or version mismatch).
- **Representation:** `snapshot.ready/done/error`, `snapshot.storage.loading`, `snapshot.audio.initialized`, `snapshot.output.available`, `closeRequest: number|null`, `stopped`, `opened`, `bodyInertBeforeClose`, `pendingCommands`.
- **Transitions:**
  - `acceptEvents` (`client.ts:251`) enters and leaves closing by token compare. It sets `document.body.inert`, clears coalescing, takes the fence and sends `desktop_close_ready`.
  - `acceptHealth` forces `ready=false` while closing.
  - `request()` rejects everything but `off`/`release` while closing or stopped.
  - `stopped = true` at `client.ts:124` (backlog) and `:322` (version).
- **Invalid or inconsistent combinations:**
  - **Confirmed:** `shouldEnableSound` uses `desktopReady()` (no `stopped`, no `output.available`), while `desktopAcceptingInput()` adds both. `desktopLoadLoop` and the note bus use the stricter one. The sound toggle can say "on" while notes are refused.
  - **Confirmed:** `desktopChooseOutput`, `desktopTestOutput`, `desktopSelectOutput`, `desktopAudioPeaks`, `desktopLoadLoop` bypass `request()` and so the closing freeze. They only `await chain` (`desktopLoadLoop` also checks `desktopAcceptingInput()`; `desktopCaptureLoop` goes through `request()`).
  - **Suspected:** `stopped` is one-way and keeps polling. `pollLane` never stops after `stopped`, so error toasts repeat and nothing re-enables. This is intended ("Reload NOTE"), but the recovery overlay appears only through `recovery()` when `snapshot.error || receipts.fault` is set. A pure `stopped` from backlog shows no overlay.
- **Duplicated ownership:** `snapshot.ready/done` (native) vs `stopped`/`closeRequest` (TS).
- **Risk:** HIGH (everything gates on it) but mostly correct today.
- **Fix:** `type Session = 'connecting'|'ready'|'outputLost'|'closing'|'stopped'|'failed'` computed once in `client.ts` from the inputs and exposed as `desktopPhase()`. `desktopReady`/`desktopAcceptingInput` become views of it. The bypass calls check it.

### 3. Transport intents are fire-and-forget; decisions read the polled snapshot
- **Location:** `ui/transport-ui.ts:621-647` (`capRecord`, `capPlay`, `capLoop`), `:735-751` (`trackRecording`, `syncTransport`), `:158` (`selectTrack`); `desktop/tracks.ts:45` (`command()`), `:76` (`arm`, `targets`), `:100-106` (getters read `state()`), `:110-127` (`publish` dedupe).
- **States (implicit):** idle · record-requested · counting in · waiting for first note · recording · overdubbing · playing · paused · stop-requested. The first and last have no representation.
- **Representation:** only the native `LoopView.state` strings + `waiting` + `countIn` booleans, read back through the state lane (polled every 100 ms; events 25 ms), plus `capStoppedAt`, `capPlaying` generation, `audioUi.prepared`.
- **Transitions:** click `●` → `looper.record()` → `command('record')` → IPC → native → next `desktop_state` poll (≤100 ms + coalescing).
- **Bugs:**
  - **Confirmed by reading:** `capRecord` decides Record vs Stop from `trackRecording()` = snapshot flags. A second click, or a key repeat that is not `⌘R`, inside the ~100-125 ms before the snapshot catches up sends `record` twice. The UI cannot know it already asked. Same for `capLoop`: `const on = !looper.loop; setLoop(on)` flips to the same value twice, so the second click is lost.
  - **Confirmed:** `capPlay` while a `preparePlaying()` is awaiting: a Stop click sees `RUNNING.includes(looper.state)` false and starts another Play (`capPlaying` generation bumped). The stop never cancels the pending play.
  - **Confirmed:** `selectTrack` → `looper.arm(t)` (async) then `●` immediately: `prepareRecord(looper.armed, …)` and `looper.armed` read the stale track. `settlePrepared` later ends with "record target changed", silently, with no message.
  - **Confirmed:** the Loop cap writes `tracksLoop` to local storage (`transport-ui.ts:647`). On desktop `createDesktopLooperHost` never reads `o.loopOn()` (`desktop/tracks.ts` has no `loopOn`; `initial.loop = true`). The remembered value is write-only. Whether the loop survives restart depends on native persistence.
  - **Confirmed:** the "pass is in progress" predicate exists three times: `transport-ui.ts:735 trackRecording()`, `songs.ts:86 passing()`, `tracks.ts:35 stateKey`. Plus a fourth in `voice()` (`:806`). They can disagree on the `audioUi.preparing()` leg.
  - **Suspected:** `publish()` dedupes on `JSON.stringify(state)` where state includes `beat`, so it fires on every beat change. Harmless, but it is the cause of per-frame re-render.
- **Risk:** HIGH (the user's core control surface) though most races are ≤125 ms.
- **Fix:** add an `intent: null | 'record' | 'play' | 'stop' | 'arm'` field to the desktop looper host, cleared when the snapshot's `state` or revision changes (or 1 s). `trackRecording()` reads `intent`. Single `transportPhase()` function that returns the enum, used by `syncTransport`, `voice`, `songs.passing`.

### 4. "Voice": what-the-looper-is-doing narration (count-in / waiting / recording)
- **Location:** `ui/transport-ui.ts:759-823` (`phase`, `held`, `voiceBar`, `voiceTake`, `saidTake`, `countFrom`, `countBeats`, `echoUntil`, `stateWords`), `:368-385` (`heldFade`, `holdLine`, `releaseLine`), `ui/scene-shell.ts:~130` (`say`, `statusTimer`).
- **States:** idle · opening input · count-in · waiting for first note · recording (band closed) · recording (band open) · "ended, say result".
- **Representation:** `phase` string, `held: {text, where}|null`, a pile of "already said" counters, `countFrom` wall-clock timestamps.
- **Transitions:** `voice()` is called from `render()` (every publish) **and** from `update()` every Display frame. `phase` is updated on the way.
- **Bugs:**
  - **Confirmed:** `line()` returns early when `held.text === text` (`:782`). The scene status line (`scene-shell.say`) has several other writers (loop save failures, scene guard, instrument capture, 3.2 s default timers). If one overwrites the held scene line ("Waiting for your first note", whose text never changes), the hold is never re-said until the phase changes. The user sees a blank status while the looper waits.
  - **Confirmed:** count-in beats left come from `looper.beat/position` when `p - b > 1e-3`, otherwise from `performance.now() - countFrom` and `host.tempo`. A tempo change during the count-in desyncs the second estimate. `AUDIO_COUNT_IN_BARS = 1` duplicates Rust's `Config::audio_count_in` rule.
  - **Suspected:** `voiceBar` is derived from `looper.position`, which can wrap on a loop pass. The "Take n" line then fires on every wrap.
- **Risk:** MEDIUM-HIGH (cosmetic but it is the only feedback during record/count-in).
- **Fix:** derive `phase` from the shared `transportPhase()` of item 3; make the scene line owned by a small priority queue (`hold(owner, text)` / `release(owner)`) instead of last-writer-wins with a 10 min timer.

### 5. Audio input / Arm / Connect / record-prepare
- **Location:** `ui/audio-track-ui.ts:370-434` (`head`, `syncHeads`), `:457-487` (`prepared`, `prepareRecord`, `giveUp`, `settlePrepared`), `:179-181` (`reasons`), `:490-513` (`sync`, `unmonitoring`, `alerted`, `heardTakes`); `desktop/devices.ts:35-58` (Devices-panel Connect); `desktop/audio-tracks.ts`.
- **States (engine input):** closed · armed (opening) · open · error · recording; (UI) preparing for record · gave up · cancelled.
- **Representation:** engine `AudioState.input.{armed,open,error}`, `AudioState.recording`, `looper.armed`, `looper.withAudio`; UI-only `prepared {t,start,armed,error,cleared,timer}`; many "said once" sets that never shrink.
- **Transitions:** Arm click, `●` on an audio target, Devices "Connect input", selecting a MIDI track (engine closes), `giveUp` after 8 s, `settlePrepared` on every `sync`.
- **Bugs:**
  - **Confirmed:** the Devices panel computes the target as `loop.state.armed` only (`devices.ts:44`). The track header uses `looper.withAudio ?? looper.armed` (`audio-track-ui.ts:145`). With a MIDI track armed and an audio track armed alongside (`withAudio`), the header Arm works but Devices "Connect" is disabled and says "Select an audio track in Tracks".
  - **Confirmed:** `prepared.start()` is `looper.record()`, called from inside `sync()` on a snapshot. Between the click and `i.open` nothing prevents `●` being pressed on a different target; `settlePrepared` just drops the take silently.
  - **Confirmed:** three different surfaces (header Arm, `●`, Devices Connect) send the same `audioArm`. Each re-derives "lit" from `i.armed||i.open` plus a different target. `presses` of Arm for `withAudio` use `looper.arm(looper.armed)` and conditional `audio.arm(false)`, a mini-state-machine inline in a click handler (`:375-387`).
  - **Suspected:** `heardTakes`/`alerted`/`reasons` grow without bound; a recovered take id is never re-announced after being "set aside" by any later take, even if the user wanted the notice again.
- **Risk:** MEDIUM-HIGH.
- **Fix:** one `inputPhase(track)` function in `desktop/audio-tracks.ts` returning `'off'|'opening'|'open'|'error'|'recording'` plus `target()`, used by the header, Devices panel and `prepareRecord`. Make "preparing" part of the looper host's intent (item 3).

### 6. Songs: open / delete / clear-all undo / export
- **Location:** `desktop/songs.ts:68` (`list`, `busy`, `pending`), `:101-127` (`loadDocument`, `openSong`), `:128-141` (`exclusive`, `offerUndo`), `:224-247` (`pendingValid`, `undoesFirst`, `watch`: `hadMusic`, `seenRevision`, `relist`, `expiry` timers); `ui/session-ui.ts:182-186,233` (`exporting`, `editing`, `closeChoice`, `drawn`, `deferred`); `desktop/tracks.ts:30-43` (`hint {label,at,spent}`).
- **States:** idle · opening (busy) · open done · undo available (delete 30 s / clear until revision moves) · undo consumed · exporting · editing a name / export chooser open.
- **Representation:** `busy`, `pending {kind,revision|null,before,expires}`, UI-local `exporting`, `editing`, `closeChoice`, native `beginOpen`/`finishOpen`/`abortOpen` protocol phases with no TS representation.
- **Transitions:** `open` = `refuseDuringPass` → `desktopSave` → `beginOpen` → capture/load → `desktopSave` → `finishOpen`. A failed or partial load decides on `revisionNow() === before` (`songs.ts:121`).
- **Bugs:**
  - **Confirmed:** `refuseDuringPass()` runs once at the start (`:114`). Nothing blocks record/play during the `await`s that follow. `transport-ui` never reads `songs.busy`. The engine's load guard (`revision`/`settingsRevision`) rejects the load, but the state between `beginOpen` and `abortOpen` is only protected by that guard.
  - **Confirmed:** `exporting` is a boolean in the song-shelf UI closure (`session-ui.ts:182`). It does not block editing, recording, or opening another song during a multi-second bounce of "the open song as the session holds it". The only guard is whatever the engine rejects.
  - **Suspected:** if the page reloads between `beginOpen` and `finishOpen`, the backend is left in an "opening" phase that TS never reads back (no `getOpenState` on connect).
  - **Confirmed (by design but fragile):** `pending.revision == null` is a state meaning "clear not yet published", resolved from the `watch` subscriber. If the clear is a no-op (nothing published), the undo never becomes valid and `⌘Z` falls to the looper silently.
- **Risk:** HIGH for data (songs on disk) but protected by native guards; MEDIUM as UI state.
- **Fix:** `type SongPhase = {kind:'idle'} | {kind:'opening',id} | {kind:'exporting',id} | ...` owned by `songs.ts`; transport and record controls read `songs.phase`; `beginOpen` phase returned by native on connect.

---------------------------------------------------------------------------------------------------------------------

## MEDIUM

### 7. Timeline gestures: TS `drag` + `nativePending` + selection mirrors Rust
- **Location:** `ui/note-timeline.ts:224-236` (`DragKind`), `:284-292` (`nativePending`, `trimShown`, `drag`), `:327` (`sel`, `selKind`, `selLayer`, `selTrack`), `:826-832` (reconciliation in `observeNotes`), `:912-927` (`applyEditorAction`), `:1043-1060` (`begin`, `cancel`, `end`), `:1089-1260` (`onDown`…`onLost`, `onBlur`); `ui/rust-timeline-notes.ts` (Rust note/region/range gesture state: `dragging`, `pending`, `moved`).
- **States:** idle · locate · cycle/length · split · pan · pinch · marquee · region/loop · move/resize (velocity or fine) · trim · "committing" (`nativePending`).
- **Representation:** `drag` is a proper discriminated union (explicit-ish). But the same gesture also lives in Rust (`notes.state.dragging`, `regions.dragging`, `ranges.dragging`) and the two are reconciled by polling in `observeNotes`: `if(drag&&…&&!notes.state.dragging)cancel(false)`. `nativePending` is a separate boolean that overlaps the end of a gesture and every keyboard command.
- **Transitions:** pointer events; `end()` → `applyEditorAction` → `commitTimeline` (IPC, then poll `revision` up to 15 s) → `finally { nativePending = false }`.
- **Bugs:**
  - **Confirmed:** while `nativePending`, pointer presses (`onDown:1089`), `run()` (`:963`), `can()` (`:889`), double click (`:1248`) all silently return. Keyboard Delete/arrows/⌘C/⌘V pressed in that window do nothing and give no message, but `transport-ui` still `preventDefault`s them (`event.preventDefault(); command(name)`), so the key is swallowed.
  - **Confirmed:** edits reach the engine on two paths. The timeline path is guarded by `nativePending` and carries a receipt. The looper path in `desktop/tracks.ts` (`editNotes`, `deleteNotes`, `chooseTake`, `regionMove`, ..., `submit()`) is not guarded and not serialised with it; `clearTrack`, undo and redo in the band also bypass it. Two revisions race and the loser shows "This part changed while you were editing."
  - **Confirmed:** ranges (cycle/length drag) are enabled when `looper.state !== 'recording'` (`:978`), so they are allowed while `'overdubbing'`; note edits (`editable()`) check no looper state at all.
  - **Confirmed:** selection kind is TS-only (`selKind/selLayer/selTrack`) while note ids and the region layer are in Rust. `selectTrack` writes the TS side only; `select()` clears the Rust side. They are re-synced by `observedSelection()` calls scattered through the code.
  - **Suspected:** `trimShown` outlives a failed trim until `nativePending` becomes false; a rejected trim flashes the old span.
- **Risk:** MEDIUM (user-visible edits; the worst outcome is a dropped keystroke or rejected edit, not data loss).
- **Fix:** one `editState: 'idle'|'gesture'|'committing'` in the timeline, owned by Rust; the host forwards pointer events and renders. Route all edits through `commitTimeline` and queue (not drop) a key pressed while committing.

### 8. Note bus mirror (desktop): request → pending → voice → held
- **Location:** `desktop/bus.ts:5-259` (`pending`, `proxies`, `voices`, `held`, `lightSources`, `nativeInputs`, `resyncVoices`).
- **States of a note:** requested (pending) · refused · sounding (voice id bound) · released-by-user (`released` true) · off receipt.
- **Representation:** per-midi FIFO of pending requests, a WeakMap of `{id, at, drag, released}`, `voices` by native id, `held` by midi.
- **Bugs:**
  - **Confirmed:** `on()` pushes the pending entry and sends `desktopSend(...).catch(fail)` (`:105-108`). If the send is rejected (stopped mid-queue, IPC error) the entry is never removed. The next real `voiceOn` for that pitch shifts the stale request, binds the wrong proxy and records a wrong latency. Only `releaseAll`, `reset` and `done/error` clear it.
  - **Suspected:** `drag()` on a voice without an id stores `state.drag` once; only the last movement is replayed on `voiceOn`.
- **Risk:** MEDIUM-LOW (rare IPC failure) but it is the most intricate TS-side protocol.
- **Fix:** `.catch` should call `refuse(midi, voice)`; give each pending entry a sequence number matched to the receipt.

### 9. Desktop backing player
- **Location:** `desktop/backing.ts:9-60` (`generation`, `loading`, `stopping: false|'idle'|'finished'`, `loadError`, `requestId`, `last`, `disposed`).
- **States:** idle · loading · playing · stopping(idle/finished) · error.
- **Representation:** five flags + native `backing.state`; `state` getter: `loading ? 'loading' : stopping || view()?.state || 'idle'`.
- **Bugs:**
  - **Confirmed:** after the 15 s "did not start" error, `loadError` is set and the native-subscribe callback returns early (`:20`). If native starts playing late, the UI stays "idle" while audio plays. `toggle()` then starts a second play instead of stopping.
  - Impossible by assignment: `loading && stopping`. Representable: `loadError && playing`.
- **Risk:** MEDIUM-LOW.
- **Fix:** one `phase` string plus `requestId`; the native state replaces `loadError` (an error is a phase, not a latch).

### 10. Panels and layers: DOM class as the open flag, stack kept elsewhere
- **Location:** `ui/field-ui.ts:48-160` (panel: `group`, `selected`, `returnFocus`, `quiet`, `wasOpen`, `isOpen = audio.classList.contains('open')`); `ui/design-system.ts:30-85` (record menu: `.open` class, `wasOpen`); `ui/transport-ui.ts:419-432,194-318` (`open`, `menuFor`, `menuAudio`, `soundPage`); `ui/scene-shell.ts` (tray `strip.hidden`); `ui/release-ui.ts` (About dialog `.open`, player `.open`); `ui/layer.ts` + `ui/rust-layers.ts` (stack).
- **States:** each surface open/closed; panel group ∈ sound/play/library/devices/mixer × section; band open × sound page open × menu kind.
- **Representation:** every surface's own DOM (class, `hidden`, `dialog.open`) is the truth. The Rust layer stack only stores order and calls `isOpen()` at `sync()`. `session.panel` is derived. Each surface must remember to call `layer.changed()`.
- **Bugs:**
  - **Confirmed:** `Tracks.setOpen(false)` closes the menu and sound page as side effects; the keydown handler tests `soundPage?.isOpen()` and `open` separately; Esc routing combines `timeline.cancel()` + `NoteUI.layers().some(isOpen)` + `timeline.can('deselect')` (three sources).
  - **Suspected:** `field-ui.openGroup` calls `$('audio-toggle').click()` to open (re-entering the toggle handler, which calls `setGroup('sound')` then `setOpen`), then `setGroup(next)`. A second path that opens without going through `setOpen` would leave `wasOpen` false and skip focus entry.
  - **Suspected:** `closeOptions()` (details elements) and the song-shelf `closeChoice`/`editing` defer re-rendering (`deferred`) with no layer registration, so Esc inside them is each element's own handler.
- **Risk:** MEDIUM (stale stack only shows up as an Esc that does nothing).
- **Fix:** surfaces report open state to the layer controller (`layer.open()/close()`), rather than the controller polling DOM; derive classes from the controller's state.

### 11. Mute / monitor / hard mute
- **Location:** `desktop/audio.ts:9-23,55-65,91-95` (`muted`, `silenced`), `core/main.ts:208`, `platform/index.ts:shouldEnableSound`.
- **Representation:** `muted` closure; `snapshot.monitor` (native); `host.hardMute`; `snapshot.hardMuted`; `session.muted`; `#sound-toggle[aria-pressed]`.
- **Bug:**
  - **Confirmed:** `setMuted()` sets the local `muted` immediately, then the subscribe callback overwrites `muted = !s.monitor` from the next snapshot. A snapshot that left native before the command applied reverts the toggle for up to a poll, then flips back.
  - **Confirmed:** `refreshSoundControl` uses `desktopReady()`, not `desktopAcceptingInput()` (see item 2).
- **Risk:** MEDIUM-LOW. **Fix:** treat native as truth with a short "requested" overlay (like item 3).

### 12. Sound square / pad / fields page: optimistic edits with stale replies
- **Location:** `desktop/square.ts:35-70` (`choosing`, `latest`); `desktop/pad.ts:13-47` (`pending`, `pendingFor`, `inFlight`, `queued`); `ui/sound-fields.ts:195-260,452-460,530-545` (`revision`, `current`, `pending` per knob, `axesPending`, `dragging`).
- **States:** idle · dragging · choosing a character first · in flight · settled.
- **Bugs:**
  - **Confirmed:** `square.move()` returns early while `choosing` and only stores `latest`. The `finally` clears `choosing` without re-checking `latest`. A move that arrives during the final `send` of that first drag is never sent; the square rests off the last position.
  - **Confirmed:** `pad.flush(track)` captures `track` at call; a later `set` after the armed track changed, while a flush is in flight, is sent to the old track.
  - **Suspected:** `sound-fields.accept()` drops replies with `reply.revision < revision`; `choose`/`open` reset `revision = -1`, so a stale in-flight reply for the same target is accepted after a reset.
- **Risk:** MEDIUM-LOW (sound page is behind the pro flag; the square is not).
- **Fix:** one `LatestWins<T>` helper (send, remember latest, re-send until settled) shared by the three.

### 13. Command lanes and state resync (client)
- **Location:** `desktop/client.ts:52-140` (lanes, coalescing, `pendingCommands`, `chain`), `:173-202` (`activeLoad`), `:281-312` (`stateRevision`, delta/full resync).
- **States:** per lane: empty · sending · backlog; per state stream: in sync · desynced (reset to 0) · full pending.
- **Representation:** `lane.sending`, `lane.queue`, `lane.coalescing: Map`, `pendingCommands`, `stateRevision`, `loopData`, `transport`, `takeGroups`.
- **Bugs:**
  - **Confirmed:** `acceptState` reassigns `audio().loop = {...loopData, ...transport, takes}` on every call, even with no changes, so `snapshot.audio.loop` identity changes every poll. Code that dedups by identity (the notes cache keys on `view()?.notes`, which is preserved) is fine, but any identity check on `loop` is useless.
  - **Confirmed:** after `stateRevision = 0` (desync) the snapshot keeps the stale `loopData`/`transport` for a poll without any "stale" marker; commands issued then read stale `revision` (`submit` uses `view()?.revision||0` at call time).
  - **Suspected:** coalescing key by `message.type` for `'tempo'`, `'sound'`, `'countIn'` etc. is cleared by any keyless command (`lane.coalescing.clear()`), which is the intended barrier, but an in-flight previous entry is no longer in the map, so a following same-key message queues behind it as a separate command (fine) yet two `tempo` can be queued when interleaved with notes.
- **Risk:** MEDIUM-LOW. **Fix:** expose `snapshot.sync: 'ok'|'stale'` so edit paths wait for a fresh revision.

### 14. Preferences projection (two-way mirror)
- **Location:** `desktop/client.ts:220-225` (`projectingPreferences`, `preferencesProjected`), `desktop/audio.ts:9-52,76` (key caches `soundKey/organKey/countInKey/mixerKey/backingKey`), `desktop/instruments.ts:20-45` (`project`, `selected`, `preferencesKey`).
- **States:** unprojected (writes dropped) · projecting (writes suppressed) · live.
- **Bugs:**
  - **Confirmed:** until the first projection `canWritePreferences()` is false and `sound()`/`setMixer()` return silently. A slider moved in that window is lost, never replayed.
  - **Confirmed:** the key caches record what TS last *sent*, not what native confirmed, so after native projects a new value TS re-sends it on the next unrelated change. Harmless but means "no change" detection is wrong.
  - **Suspected:** `project()` early-returns when `selected === audio.instrument && preferencesKey === key`; a preference changed natively to a value equal in JSON but different in object identity is fine, but a change that reverts to a prior key within one poll is missed.
- **Count-in specifically:** the count-in setting is TS-owned (`settings.countIn`, `core/main.ts:276`; sent via `desktop/audio.ts:30`). Native `ClickState.countIn` is published but never read back, so a native change (MCP, song load) never reaches the band's Count-in cap. The cap reads `host.countIn`. **Confirmed.**
- **Risk:** MEDIUM. **Fix:** treat native as source, TS settings as cache; send on change with replay once `preferencesProjected`.

### 15. Metronome state through the DOM
- **Location:** `desktop/click.ts:26-34` (writes `settings.metronomeOn`, `session.metronomeOn`, `.on`, `aria-pressed` on two buttons); `ui/transport-ui.ts:828` (`clickOn()` reads `metro.getAttribute('aria-pressed')`), `:857-859` (`showClick` via store subscribe); `ui/design-system.ts:14` (click → `toggleMetronome`).
- **States:** off · armed · sounding (native `ClickState.state`), plus `enabled`.
- **Representation:** native `click.enabled/state` → `settings.metronomeOn` → `session.metronomeOn` → DOM aria → `clickOn()` used for the Display clock and `moving()`.
- **Bug:** **Confirmed:** the Display's click beat and the frame loop's `moving()` depend on a DOM attribute written by a different module. Anything that toggles `aria-pressed` outside `desktop/click.ts` changes the Display's clock. Also `state()` ('armed' vs 'sounding') is lost: the Display only knows on/off.
- **Risk:** MEDIUM-LOW. **Fix:** read `session.metronomeOn` / click state, not the attribute.

---------------------------------------------------------------------------------------------------------------------

## LOW

### 16. Capability gating by MutationObserver
- `desktop/capabilities.ts:60-98`: `blocked` set, `held(id)`, `nativeInputOn()`, one-way `released`, observers on `disabled` that re-disable controls. The Devices panel (`desktop/devices.ts`) sets `connect.disabled` itself. They co-own the same buttons; order matters. `released` never re-latches if audio tracks go null. Risk LOW. Fix: one owner per control.

### 17. Startup recovery / ready flags
- `core/startup.ts:`(`timer`, `slow`, `api.active`), `core/main.ts:208-210,299`, `core/scene-wiring.ts:101`: `inputReady` is written in three places and also computed live by `instrument.inputReady`; the recovery overlay can be dismissed ("Return to download takes") while `active` stays true. Risk LOW.

### 18. Status text surfaces
- `desktop/client.ts:31-44` (`desktopStatus`/`fail` write the same text to `#instrument-status` and `#audio-status`; only another call clears it); `ui/scene-shell.ts` `say`; `transport-ui.ts` `status`, `toast`, `heldEl`; `audio-track-ui.ts` note line; `session-ui.ts` song line. Five "last message wins" lines, each with its own timer. Stale errors persist until the next message. Risk LOW (cosmetic).

### 19. Small request-token and "seen" latches
- `desktop/instruments.ts` `request` token (a second choice makes the first return `false` even though native applied it); `desktop/make.ts` `seen`; `desktop/library.ts` `revision`; `ui/welcome-scenes.ts` (`stopped`, `timer`, `nextAt`, wall-clock `Date.now()+30000`); `desktop/midi.ts` (`attached`, `disposed`, four last-value caches, `timer`). Each is fine alone. Risk LOW.

---------------------------------------------------------------------------------------------------------------------

## Explicit state machines (done right, one line each)
- Rust recorder: `RecordingState = 'idle'|'starting'|'recording'|'stopping'` (`record/rust-recorder.ts:197`, `core/store.ts:27`), web path.
- Rust looper (web WASM): command/effect loop (`record/rust-looper.ts`), state strings published through `onState`; desktop mirrors native.
- Rust layer stack (`ui/rust-layers.ts`): op/effect protocol, though the open flags are external (item 10).
- Rust click controller (`audio/rust-click-controller.ts`): `ClickState = 'off'|'armed'|'sounding'`.
- Rust timeline viewport / notes / regions / ranges (`ui/rust-timeline-*.ts`): gesture state in Rust (but see item 7).
- Rust computer keys, key activation, canvas touch, keyboard input (`input/rust-*.ts`): held-key machines owned by Rust.
- `DragKind` discriminated union in `ui/note-timeline.ts:225-236`: explicit, with `Exclusive<>` typing (the TS half of item 7).
- Songs `Pending.kind: 'delete'|'clear'` (`desktop/songs.ts:19`): explicit but with `revision: number|null` as a hidden second phase.
- Command lanes with an explicit FIFO (`desktop/client.ts:55`).
- Welcome tour handle (`ui/welcome-scenes.ts`): `stopped` + `nextAt`, small and closed.
- `RecordingState`, `LooperState.state` strings: enumerated by convention, not by type.

---------------------------------------------------------------------------------------------------------------------

## Cross-area duplications (state in this area that also lives elsewhere)
1. **Tempo:** native `loop.tempo` (Rust) vs `settings.bpm` (TS, saved) vs Display vs `#bpm-num`/aria (DOM). The Rust engine's `Config` tempo and the song document's tempo (`desktopLoadLoop(..., tempo, ...)`) are the same value again.
2. **Count-in:** `settings.countIn` (TS) vs native `click.countIn` (published, unread) vs Rust `Config::audio_count_in` (floor of 1 bar for audio, repeated as `AUDIO_COUNT_IN_BARS` in `transport-ui.ts:774`).
3. **"A pass is in progress" predicate:** `waiting || countIn || recording || overdubbing || audio preparing` appears in `transport-ui.ts:735`, `songs.ts:86`, `tracks.ts:35`, `transport-ui.ts:806`; native has the real one (the engine refuses song changes during a pass).
4. **Loop on/off:** `tracksLoop` local storage (written by the cap, ignored by the desktop looper host) vs native `loop`.
5. **Metronome on:** native `click.enabled` → `settings.metronomeOn` → `session.metronomeOn` → DOM `aria-pressed`.
6. **Armed track / withAudio:** native `loop.state.armed/withAudio` read in `audio-track-ui.ts`, `devices.ts` (missing `withAudio`), `pad.ts`/`square.ts` (armed only), `instruments.ts` (`followArmedTrack`).
7. **Instrument selection and preferences:** native `audio.instrument`/`preferences`/`loop.instruments` ↔ `settings.*` (`desktop/instruments.ts project()`), `session.readout.sound`.
8. **Timeline gestures and selection:** TS `drag`/`sel*` ↔ Rust `NotesSnapshot`/`RegionsSnapshot`/`RangesSnapshot` (`ui/rust-timeline-notes.ts`) ↔ engine revision (`view().revision`).
9. **Session readiness:** TS `stopped`/`closeRequest`/`opened` ↔ native `Health.ready/done/error` ↔ `StorageState.loading` ↔ `OutputState.available`.
10. **Song open phases:** `beginOpen`/`finishOpen`/`abortOpen` protocol held in Rust `songs.rs`, mirrored only by `busy` in `songs.ts`.
11. **Mute:** `snapshot.monitor` vs `muted` closure vs `session.muted` vs `hardMute` (`?mute=1`).
12. **`session.transport`** (written by `looper-host.ts:64` and `desktop/tracks.ts:124`) is a write-only mirror of the looper state; nothing in `src/` reads it.

---------------------------------------------------------------------------------------------------------------------

## Second pass, 2026-11-22

Branch `sm/second-pass` from `ff3af7f2`, TypeScript only (no Rust was built). The audit acted on is the second audit of
the desktop UI (18 machines, A1–A18). Each fix has a headless node test that failed for the stated reason first, unless
the line says otherwise. New node harness: `tests/lib/node-desktop.mjs` (the real `src/desktop/client.ts` on a fake
bridge whose state lane a test publishes to; no browser).

| # | Machine | Status | Commit | What happened |
|---|---|---|---|---|
| A1 | Instrument capture's "made" latch | done | `118360a9` | One `CaptureCarrier` (none · running{window asked/seen/failed} · ended{outcome, said, selected}) keyed by the native `started`, one transition `stepCapture`. "Made" fires on the running → made edge only, so Done (the window closing) no longer re-selects the captured instrument or says "Captured" twice; a window that fails to open marks only its own capture as carried. `captureCarrierOf()` publishes it. Test `tests/instrument-capture.mjs`. |
| A2 | "Your kit" kept by the panel | done | `824fa6cf` | Done as specified below, on the Rust side and in the panel: `DrumMachine.kitSource` (`{kind: 'stock', soundHash}` | `{kind: 'saved', id, soundHash}`), set by `SetKit`, `LoadKit {id}` and `KeepKit` (SaveKit/UpdateKit; no undo step of its own), undone with the drums; `DrumState.kitChanged` (protocol 41). The panel dropped `held`, `storedKit`, `kitMoved`, `onStore` and the `note.drums-kit.v1` key. The panel itself was not seen in a window. |
| A3 | Track count requests and the removal's Undo | done | `b6c3d754` | `src/ui/track-count.ts`: `TrackAsk` (none · adding · removing, with the looper host's ticket), `settleTrackAsk` ends it when the engine answers the ticket and reads the outcome from the count; no 3 s timer. The removal toast's Undo runs only while the loop's revision is the removal's, and the toast goes on the first later change. A second press while a request stands asks nothing (the +2 case). Published as `data-track-ask` on the band. Test `tests/track-count-ask.mjs` covers the transition only; the band itself needs a browser and was not run. |
| A4 | Export run and who says it | partly done | `765741cb` | The main window's voice is one `ExportCarry` (unknown · idle{ended, said} · running{started, window unseen/seen/failed}) stepped by `stepExportCarry` from the state lane alone, so an export started in a popped-out Library is carried once its Export window was seen and closed, and its end is said once. The module-wide `seenOpen`/`failedOpen`/`carryEnd` latches are gone; the Library reads `exportRun.busy`. Left: an Export window that fails to open for another window's export is known only there; needs native to publish it (e.g. `SongsState.exportWindowFailed` for the running export). Test `tests/export-voice.mjs` (failed on a clean export of `ff3af7f2`). |
| A5 | Songs list follower | done | `cbfd4d40` | `SongsWatch` (unknown · idle · opening), `stepSongsWatch`: the list is read again only on opening → idle; an export's progress no longer runs `desktop_songs list` per step. Test `tests/songs-watch.mjs`. |
| A6 | Guide's Record step read `state` | done | `5aa4d499` | `src/ui/guide-record.ts` `recordStep` reads `phaseOf`: any capturing phase is a take (an overdub too), the count-in and the wait already say "Play, then press ⌘R.". Test `tests/guide-record.mjs` (the old rule gave `['', '', '']` on an overdub). |
| A7 | Escape across surfaces | partly done | `c4fc5602` | Home registers with the layer stack (not exclusive, its own press-outside kept); Esc with notes selected and Home open now closes Home first. Test `tests/home-escape.mjs` (the band's Esc rule stood in for). Left: the guide (no Esc today; registering it would make Esc end it, a behaviour change), the rack sheet and kit Menus (each takes Esc on its own focused element before any document listener; no fault found). |
| A8 | Requested instrument held twice | left: finding not reproduced | | Suspected only. Reading suggests the engine publishes the chosen id in the command's own control turn (`instrument_host.rs`: native `Prepare` is a no-op), well inside the pad's 2 s overlay; samples load after. Not verified on a running engine; nothing changed. |
| A9 | Side panel DOM and window watch | left | | Suspected only; seam not opened. |
| A10 | Drum panel mode rebuild | left | | Cosmetic; drum panel needs a DOM to test; seam not opened. |
| A11 | Audio input/output kept across launches | left | | Narrow; seam not opened. |
| A12 | File operations' busy latches | left | | The Library's `act()` silent refusal is real; a stated refusal needs the panel (DOM) to test and the shared `FileJob` module; not done. |
| A13 | Panel display lines with own timers | left | | Duplication only; seam not opened in this pass. |
| A14 | Settings → Assistant link | left | | Better owned natively (`needsRestart`); seam not opened. |
| A15 | Mixer rack drag by index | left | | Suspected; protocol change (move by unit id). |
| A16 | Song scene report | left | | Suspected only. |
| A17 | Track kind request on a timer | left | | Suspected; wants an engine answer (ticket). |
| A18 | Metering asked once per page | left | | Suspected; wants the engine to publish `metering`. |

What a person notices: closing the instrument window after a capture keeps their instrument choice and says nothing
twice; a removed track's Undo either undoes the removal or is gone; the guide's Record step completes on a song that has
music and says "Play, then press ⌘R." through the count-in; Esc closes Home before anything behind it; a bounce started
from a popped-out Library is reported in the main window once its Export window is closed. Nothing changed in look.
