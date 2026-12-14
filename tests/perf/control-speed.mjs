// A speed reading of the web host's periodic work on the page's main thread (not a pass/fail test): the song control
// (src/web/control.js over note_core.wasm, as src/web/host.js runs it), the host's state lane (desktop_state) and the
// page's handling of each answer (src/desktop/client.ts pollLane), timed with performance.now() around each call. Pure
// Node: no browser, no audio device, nothing plays. Node's WebAssembly and JSON are the V8 a Chromium browser runs.
// docs/web/WEB-SPEED.md ("The page's own work") has the readings.
//   node --expose-gc tests/perf/control-speed.mjs [assets/wasm/note_core.wasm] [--host=current|legacy] [--seconds=4]
//        [--beats=480] [--pass=600] [--json=<file>] [--control=<an older control.js, for a before reading>]
// --host=legacy: the host's and the page's per-poll work as they were at 418ebe00 (every lane rebuilt, parsed,
// stringified to compare, cloned when changed, stringified again by the page to count bytes; a pump every 10 ms plus
// one per engine state message); current: what src/web/state-lane.js and src/web/host.js do now.
// The song: 4 tracks, `--beats` beats at 120 bpm (480: four minutes), a part every 8 bars on every track, two notes a
// beat (about 3,800 notes), plus a drum groove. The recording cases first play `--pass` notes into the pass (half a
// beat apart, one key held at the end), then measure; recording+keys goes on playing four notes a second meanwhile
// (their captures counted with the pumps).
import {readFileSync, writeFileSync, existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {performance} from 'node:perf_hooks';
import {DESKTOP_BRIDGE_VERSION} from '../../src/platform/protocol.generated.js';

const args = process.argv.slice(2);
const option = (name, fallback) => { const a = args.find(x => x.startsWith('--' + name + '=')); return a ? a.slice(name.length + 3) : fallback; };
const corePath = args.find(a => !a.startsWith('--')) || fileURLToPath(new URL('../../assets/wasm/note_core.wasm', import.meta.url));
const HOST = option('host', existsSync(new URL('../../src/web/state-lane.js', import.meta.url)) ? 'current' : 'legacy');
const SECONDS = Number(option('seconds', 4)), BEATS = Number(option('beats', 480)), PASS = Number(option('pass', 600));
const core = (await WebAssembly.instantiate(readFileSync(corePath))).instance.exports;
// --control=<path>: another src/web/control.js (the one built with an older core, for a before reading).
const {createSongControl} = await import(option('control', null) ? new URL('file://' + option('control')) : '../../src/web/control.js');
const lane = HOST === 'current' ? await import('../../src/web/state-lane.js') : null;

// ===== The song.
function song() {
  const layers = [];
  for (let track = 0; track < 4; track++)
    for (let start = 0; start < BEATS; start += 32) {
      const notes = [];
      for (let k = 0; k < 64; k++) notes.push({beat: start + k * 0.5, midi: 40 + track * 9 + (k * 5 % 12), duration: 0.45 + (k % 3) * 0.2, velocity: 0.6 + (k % 4) * 0.08});
      layers.push({track, span: [start, start + 32], notes});
    }
  return {version: 2, length: BEATS, muted: [false, false, false, false], instruments: ['note-piano', 'note-electric-piano', 'note-organ', 'note-bass'], layers};
}
const GROOVE = [[0, [0, 3, 8, 10]], [2, [4, 12]], [4, [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 15]], [5, [7, 14]], [6, [13]], [7, [14]], [9, [0]]];

// ===== The host's state lane and the page's handling of its answer.
// The small lanes host.js keeps itself (their sizes as on the play build).
const small = {health: {phase: 'ready', ready: true, done: false, error: null, monitor: true, hardMuted: false},
  configuration: {tracks: 4, mixerStrips: ['track0', 'track1', 'track2', 'track3', 'master'], masterStrip: 4},
  storage: {label: 'Play', error: null, notice: null, loading: false, pending: false, needsDecision: false, canRetry: false},
  music: {initialized: true, revision: 3, instrument: 'note-piano', preferences: {instrument: 'note-piano'}, piano: {queued: 0, preparing: 0, cached: 0, pending: 0, loaded: 0, error: null}, scene: null, sceneOpened: 0},
  soundFields: {revision: 1, characters: Array.from({length: 24}, (_, i) => ({id: 'c' + i, field: i % 2 ? 'attitude' : 'environment', name: 'Character ' + i, description: 'A character of the shipped set, described in a sentence.', words: ['warm', 'close'], axes: [0.5, 0.5], builtin: true})), song: null, tracks: [{}, {}, {}, {}], layouts: [0, 0, 0, 0], songLayout: 0, notice: null, poles: {attitude: ['Clean', 'Worn', 'Gentle', 'Pushed'], environment: ['Close', 'Far', 'Small', 'Vast']}, instrumentFields: Array.from({length: 4}, () => ({instrument: 'note-piano', attitude: [0.5, 0.5], environment: [0.5, 0.5]}))},
  library: {revision: 1, root: '', instruments: Array.from({length: 9}, (_, i) => ({id: 'note-' + i, name: 'Instrument ' + i, description: 'A stock instrument.', words: ['keys'], family: 'modal', status: 'ready', playing: true, errors: [], warnings: [], generation: 1, zones: 0, bytes: 0, loadSeconds: 0, bundled: true, origin: 'import', controls: [{name: 'tone', label: 'Tone', default: 0.5, poles: null, readout: null}]})), characters: [], bytes: 0, instrumentBudget: 0, libraryBudget: 0, notice: null},
  drumKits: [{id: 'basement', name: 'Basement', user: false}]};

/** As host.js stateDelta and changeList were at 418ebe00, and client.ts pollLane's byte count. */
function legacyHost(control, clock) {
  let revision = 0, previousRevision = 0, lastChanges = [];
  const seen = new Map(), values = new Map();
  let preferences = {mixer: null};
  const changeList = () => {
    const lanes = control.lanes(clock());
    const mixer = JSON.stringify(lanes.mixer);
    if (mixer !== JSON.stringify(preferences.mixer)) preferences = {...preferences, mixer: lanes.mixer};
    return [['health', small.health], ['configuration', small.configuration], ['storage', small.storage], ['music', {...small.music, preferences}],
      ['soundFields', small.soundFields], ['library', small.library], ['click', lanes.click], ['loop', lanes.loop], ['transport', lanes.transport],
      ['drums', lanes.drums], ['drumKits', small.drumKits], ['audioTracks', null]].map(([type, value]) => ({type, value}));
  };
  function stateDelta(after) {
    const changes = [];
    for (const change of changeList()) {
      const key = JSON.stringify(change.value);
      if (seen.get(change.type) === key) continue;
      seen.set(change.type, key); values.set(change.type, structuredClone(change)); changes.push(structuredClone(change));
    }
    if (changes.length) { previousRevision = revision; revision++; lastChanges = changes; }
    const full = after === 0 || (after !== revision && after !== previousRevision);
    return {version: DESKTOP_BRIDGE_VERSION, revision, baseRevision: after, full, changes: full ? [...values.values()].map(c => structuredClone(c)) : after === revision ? [] : structuredClone(lastChanges)};
  }
  let at = 0;
  return {
    poll() { const value = stateDelta(at); at = value.revision; return JSON.stringify(value).length + value.changes.length * 0; },
    pumpEvery: 10,
  };
}
/** What host.js does now: src/web/state-lane.js over the control, the page counting no bytes. */
function currentHost(control, clock) {
  const lanes = lane.createControlLanes(since => control.lanesSince(since, clock()));
  let preferences = {mixer: null}, music = small.music;
  const state = lane.createStateLane({version: DESKTOP_BRIDGE_VERSION, list: () => {
    const {lanes: l, versions: v} = lanes.read();
    if (JSON.stringify(l.mixer) !== JSON.stringify(preferences.mixer)) { preferences = {...preferences, mixer: l.mixer}; music = {...small.music, preferences}; }
    return [['health', small.health], ['configuration', small.configuration], ['storage', small.storage], ['music', music],
      ['soundFields', small.soundFields], ['library', small.library], ['click', l.click, v.click], ['loop', l.loop, v.loop],
      ['transport', l.transport, v.transport], ['drums', l.drums, v.drums], ['drumKits', small.drumKits], ['audioTracks', null]];
  }});
  let at = 0;
  return {poll() { const value = state.delta(at); at = value.revision; return value.changes.length; }, pumpEvery: null};
}

// ===== A run: the song loaded and set going as the page would; then `SECONDS` of the page's periodic calls, each timed.
function run(name) {
  let now = 1;
  const clock = () => now;
  const control = createSongControl(core, {now, selection: 'note-piano'});
  const host = HOST === 'current' ? currentHost(control, clock) : legacyHost(control, clock);
  // The host's timer for the control's next due moment (current) or a 10 ms interval (legacy).
  let due = HOST === 'current' ? null : now;
  const answer = out => { if (HOST === 'current') due = out.next ?? null; return out; };
  answer(control.message({type: 'drumKits', ids: ['basement']}, now));
  if (name !== 'empty') {
    if (!answer(control.load(song(), now)).result) throw Error('the song did not load');
    for (const [voice, steps] of GROOVE) answer(control.message({type: 'drum', edit: {kind: 'paint', pattern: 0, voice, steps, on: true, velocity: null}, gesture: null}, now));
    answer(control.message({type: 'tempo', bpm: 120}, now));
  }
  const tick = () => answer(control.pump(now));
  const recording = name.startsWith('recording');
  if (name === 'playing' || recording) {
    answer(control.message({type: 'loop', action: name === 'playing' ? 'play' : 'record', ticket: 1}, now));
    if (recording) {
      // Fill the pass: PASS notes half a beat apart (a quarter of a second at 120 bpm), the page pumping meanwhile.
      for (let k = 0; k < PASS; k++) {
        const midi = 48 + (k * 7 % 24);
        answer(control.capture({on: true, midi, velocity: 0.7, heard: now}, now));
        for (let s = 0; s < 10; s++) { now += 0.01; tick(); }
        answer(control.capture({on: false, midi, velocity: 0, heard: now}, now));
        for (let s = 0; s < 15; s++) { now += 0.01; tick(); }
        if (k % 40 === 0) host.poll();
      }
      // A key held through the measurement (an open note growing with the playhead).
      answer(control.capture({on: true, midi: 60, velocity: 0.7, heard: now}, now));
    }
  }
  const transport = control.lanes(now).transport;
  host.poll();
  // The measured window: the page's calls in time order.
  const cost = {pump: [], poll: []};
  const end = now + SECONDS;
  const engineEvery = 1 / 23, pollEvery = 0.1, step = 0.001;
  let nextKey = now + 0.05, keys = 0;
  const ups = [];
  let nextEngine = now + engineEvery, nextPoll = now + pollEvery, nextInterval = HOST === 'current' ? Infinity : now + host.pumpEvery / 1000;
  if (globalThis.gc) globalThis.gc();
  while (now < end) {
    now += step;
    const timed = (kind, f) => { const t0 = performance.now(); f(); cost[kind].push(performance.now() - t0); };
    // A timer pump: every 10 ms (legacy), or at the control's next due moment (current).
    if (now >= nextInterval) { timed('pump', tick); nextInterval += host.pumpEvery / 1000; }
    if (HOST === 'current' && due !== null && now >= due) timed('pump', tick);
    // The engine's state message (about 23 a second): a pump every time (legacy), or only when a timer is due (current).
    if (now >= nextEngine) { if (HOST === 'legacy' || (due !== null && now >= due)) timed('pump', tick); nextEngine += engineEvery; }
    if (now >= nextPoll) { timed('poll', () => host.poll()); nextPoll += pollEvery; }
    // recording+keys: the player keeps playing, four notes a second (each key's down and up as the engine reports
    // them: a capture, timed with the pumps).
    if (name === 'recording+keys' && now >= nextKey) {
      const midi = 48 + (keys++ * 5 % 24);
      timed('pump', () => answer(control.capture({on: true, midi, velocity: 0.7, heard: now}, now)));
      ups.push([now + 0.12, midi]);
      nextKey += 0.25;
    }
    while (ups.length && now >= ups[0][0]) { const [, midi] = ups.shift(); timed('pump', () => answer(control.capture({on: false, midi, velocity: 0, heard: now}, now))); }
  }
  const pass = control.lanes(now).transport.pass.length;
  control.free();
  const summary = list => {
    const sorted = [...list].sort((a, b) => a - b), total = list.reduce((a, b) => a + b, 0);
    return {calls: list.length, perSecond: list.length / SECONDS, mean: list.length ? total / list.length : 0, p95: sorted[Math.floor(sorted.length * 0.95)] || 0, worst: sorted[sorted.length - 1] || 0, msPerSecond: total / SECONDS};
  };
  return {name, phase: transport?.state?.phase ?? null, pass, pump: summary(cost.pump), poll: summary(cost.poll)};
}
/** One call alone, timed many times: a pump with nothing due, a poll with nothing changed (the song loaded, stopped). */
function single() {
  let now = 1;
  const control = createSongControl(core, {now, selection: 'note-piano'});
  control.load(song(), now);
  const host = HOST === 'current' ? currentHost(control, () => now) : legacyHost(control, () => now);
  host.poll(); host.poll();
  const time = (f, n) => { for (let k = 0; k < 20; k++) f(); const t0 = performance.now(); for (let k = 0; k < n; k++) f(); return (performance.now() - t0) / n; };
  const r = {pump: time(() => control.pump(now), 2000), poll: time(() => host.poll(), 200)};
  control.free();
  return r;
}

const f = x => x.toFixed(3);
console.log(`note_core: ${corePath} (${readFileSync(corePath).length} bytes); host ${HOST}; node ${process.version}; song ${BEATS} beats, ${song().layers.reduce((n, l) => n + l.notes.length, 0)} notes; ${SECONDS} s measured`);
const one = single();
console.log(`one idle pump (nothing due): ${f(one.pump)} ms; one state poll with nothing changed: ${f(one.poll)} ms`);
console.log('| case | phase | pass notes | pumps/s | pump mean ms | pump p95 | pump worst | pumps ms/s | polls/s | poll mean ms | poll p95 | poll worst | polls ms/s | total ms/s |');
console.log('|---|---|---|---|---|---|---|---|---|---|---|---|---|---|');
const results = {host: HOST, core: corePath, single: one, cases: []};
for (const name of ['empty', 'stopped', 'playing', 'recording', 'recording+keys']) {
  const r = run(name);
  results.cases.push(r);
  console.log(`| ${name} | ${r.phase} | ${r.pass} | ${r.pump.perSecond.toFixed(0)} | ${f(r.pump.mean)} | ${f(r.pump.p95)} | ${f(r.pump.worst)} | ${f(r.pump.msPerSecond)} | ${r.poll.perSecond.toFixed(0)} | ${f(r.poll.mean)} | ${f(r.poll.p95)} | ${f(r.poll.worst)} | ${f(r.poll.msPerSecond)} | ${f(r.pump.msPerSecond + r.poll.msPerSecond)} |`);
}
const json = option('json', null);
if (json) writeFileSync(json, JSON.stringify(results, null, 1));
