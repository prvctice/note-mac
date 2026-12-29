// The page reads the session's one lifecycle value through one predicate per
// question: can play, can edit, can open a device. Headless: a fake Tauri
// bridge publishes each phase and the close token; nothing opens a window.
// Run after `npm run build:ts`: node tests/desktop-lifecycle.mjs (part of npm test)
import assert from 'node:assert/strict';
import {DESKTOP_BRIDGE_VERSION as version} from '../src/platform/protocol.generated.js';

const timers = new Map([[25, []], [50, []], [100, []]]), nativeTimeout = globalThis.setTimeout;
const invoked = [], closeAcks = [];
let releases = 0, panics = 0, block = null;
const native = {phase: 'starting', closeRequest: null, version};
const health = () => ({phase: native.phase, ready: native.phase === 'ready' || native.phase === 'degraded', done: false, error: null, monitor: true, hardMuted: false});
globalThis.location = {search: ''};
globalThis.window = {addEventListener() {}};
globalThis.document = {body: {inert: false}, getElementById() { return null; }, addEventListener() {}};
globalThis.setTimeout = (fn, delay, ...args) => timers.has(delay) ? timers.get(delay).push(fn) : nativeTimeout(fn, delay, ...args);
globalThis.__TAURI__ = {core: {async invoke(name, args) {
  if (name === 'desktop_release') { releases++; return; }
  if (name === 'desktop_panic') { panics++; return; }
  if (name === 'desktop_close_ready') { closeAcks.push(args.token); return; }
  if (name === 'desktop_events') return {version: native.version, closeRequest: native.closeRequest, health: health(), clock: null, events: [], receipts: {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null}};
  // One full state, then quiet deltas (health also arrives on the event lane every turn).
  if (name === 'desktop_state') return args.afterRevision === 1
    ? {version: native.version, revision: 1, baseRevision: 1, full: false, changes: []}
    : {version: native.version, revision: 1, baseRevision: args.afterRevision, full: true, changes: [{type: 'health', value: health()},
      {type: 'loop', value: {revision: 0, notes: [], regions: [], takes: [[], []], quantize: [0, 0], document: null}}, {type: 'transport', value: {state: {state: 'empty'}, position: 0, tempo: 100}}]};
  if (name === 'desktop_meters') return {version: native.version, audioTime: 0, peak: 0, rms: 0, strips: null};
  if (name === 'desktop_command') {
    invoked.push(args.message.type);
    if (block) await block;
    if (args.message.type === 'audioPeaks') return {id: args.message.id, bucketsPerSecond: 1, seconds: 0, min: [], max: []};
    if (args.message.type === 'loadLoop') return {requestId: args.message.requestId, revision: 1, settingsRevision: 1, tempo: 100};
    return null;
  }
}}};
const settle = async () => { for (let n = 0; n < 12; n++) await Promise.resolve(); };
// One turn of each polling lane: events (25 ms), state (100 ms), meters (50 ms).
const poll = async () => { for (const delay of [25, 100, 50]) { const fn = timers.get(delay).shift(); assert.ok(fn, `lane ${delay}`); fn(); } await settle(); };
const client = await import('../src/desktop/client.js');
await settle();
const answers = () => ({play: client.desktopCanPlay(), edit: client.desktopCanEdit(), device: client.desktopCanOpenDevice()});
const refused = async (call, pattern, why) => { const before = invoked.length; await assert.rejects(call(), pattern, why); assert.equal(invoked.length, before, `${why}: nothing reached the native side`); };

// Starting: the device, the song or the preferences are still loading.
assert.equal(client.desktopPhase(), 'starting');
assert.deepEqual(answers(), {play: false, edit: false, device: false});
await client.desktopSend({type: 'ensure'});
assert.equal(invoked.at(-1), 'ensure', 'Starting still admits the commands that open the session');
await refused(() => client.desktopSelectOutput(null), /still loading/, 'No output change before the device opens');
await refused(() => client.desktopLoadLoop({}, 100, {revision: 0, settingsRevision: 0}), /not ready/, 'No arrangement load while starting');

// Ready: everything works.
native.phase = 'ready'; await poll();
// Quiet state polls keep the loop object (rebuilding it on every poll would make identity checks meaningless).
const loop = client.snapshot.audio.loop; assert.ok(loop); await poll(); await poll();
assert.equal(client.snapshot.audio.loop, loop, 'A quiet poll keeps the loop object');
assert.equal(client.desktopPhase(), 'ready');
assert.deepEqual(answers(), {play: true, edit: true, device: true});
await client.desktopSelectOutput(null);await client.desktopTestOutput();
assert.deepEqual(invoked.slice(-2), ['selectOutput', 'testOutput']);
assert.equal((await client.desktopAudioPeaks('take-1')).id, 'take-1');

// A window that loses focus lets go only the notes it started itself: a MIDI key held meanwhile is the native side's.
const {createDesktopBus} = await import('../src/desktop/bus.js');
const bus = createDesktopBus({ready: () => true, normalizer: {normalize: raw => raw, position: () => ({x: 0, y: 0})}});
bus.on({source: 'computer', midi: 60, velocity: .7}); bus.on({source: 'computer', midi: 62, velocity: .7});
bus.off({source: 'computer', midi: 60}); await settle();
const sent = invoked.length;
bus.releaseOwn(); await settle();
assert.deepEqual(invoked.slice(sent), ['off'], 'one note of its own still down');
bus.releaseOwn(); await settle();
assert.equal(invoked.length, sent + 1, 'nothing left to release, and no release of every note');

// Degraded: no output works. Edit and choose an output; no playing.
native.phase = 'degraded'; await poll();
assert.deepEqual(answers(), {play: false, edit: true, device: true});
await client.desktopSelectOutput('usb');
assert.equal(invoked.at(-1), 'selectOutput', 'Choosing an output is exactly what a degraded session needs');
await refused(() => client.desktopLoadLoop({}, 100, {revision: 0, settingsRevision: 0}), /not ready/, 'No arrangement load without an output');
native.phase = 'ready'; await poll();

// Closing: the close token freezes every path, including the calls that bypass the gesture FIFO, even while a
// lagging state response still says ready.
native.closeRequest = 4; await poll();
assert.equal(client.desktopPhase(), 'closing');
assert.equal(client.snapshot.phase, 'ready', 'the state lane lags');
assert.deepEqual(answers(), {play: false, edit: false, device: false});
assert.deepEqual(closeAcks, [4], 'The page acknowledges the close once its commands drained');
for (const [call, why] of [
  [() => client.desktopChooseOutput(0, 0), 'chooseOutput'], [() => client.desktopTestOutput(), 'testOutput'],
  [() => client.desktopSelectOutput(null), 'selectOutput'], [() => client.desktopAudioPeaks('take-1'), 'audioPeaks'],
  [() => client.desktopLoadLoop({}, 100, {revision: 0, settingsRevision: 0}), 'loadLoop'], [() => client.desktopSend({type: 'tempo', bpm: 120}), 'tempo'],
]) await refused(call, /close|not ready/, `${why} is frozen while closing`);
await client.desktopSend({type: 'off', midi: 60});
assert.equal(invoked.at(-1), 'off', 'A note-off still ends its sound while closing');
// Keep open.
native.closeRequest = null; await poll();
assert.deepEqual(answers(), {play: true, edit: true, device: true});

// A busy moment: the backlog fills, a new change is refused with a reason, a note-off releases through the
// independent lane, and the session is still ready once it drains rather than stopping for good.
let unblock; block = new Promise(resolve => { unblock = resolve; });
const pending = []; for (let n = 0; n < 128; n++) pending.push(client.desktopSend({type: 'off', midi: 60}));
await assert.rejects(client.desktopSend({type: 'on', midi: 64, velocity: .7}), /busy/);
const releasesBefore = releases; await client.desktopSend({type: 'off', midi: 64});
assert.equal(releases, releasesBefore + 1);
assert.equal(panics, 0, 'A busy moment never ends the session');
assert.equal(client.desktopPhase(), 'ready');
block = null; unblock(); await Promise.all(pending);
await client.desktopSend({type: 'on', midi: 64, velocity: .7});
assert.equal(invoked.at(-1), 'on', 'Input resumes once the backlog drains');

// Failed and closed: nothing is admitted; the phase says why.
native.phase = 'failed'; await poll();
assert.deepEqual(answers(), {play: false, edit: false, device: false});
await refused(() => client.desktopSend({type: 'tempo', bpm: 120}), /stopped/, 'A failed session admits nothing');
await refused(() => client.desktopAudioPeaks('take-1'), /stopped/, 'Not even a read');
native.phase = 'closed'; await poll();
assert.deepEqual(answers(), {play: false, edit: false, device: false});

// A bridge that speaks another version fails on the page, whatever the native side says.
native.phase = 'ready'; native.version = version + 1; await poll();
assert.equal(client.desktopPhase(), 'failed');
assert.deepEqual(answers(), {play: false, edit: false, device: false});
console.log('Desktop lifecycle: one phase, one predicate per question (play, edit, open a device), close freeze on every path and a recoverable backlog passed.');
process.exit(0);
