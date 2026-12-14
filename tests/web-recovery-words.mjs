// The recovery screen's words on the web (src/desktop/client.ts recoveryWords; docs/state-machines/web-scenes.md B2,
// left there): the website's own plain line, not the desktop's "Native audio stopped. Reload NOTE to reconnect.". The
// client runs against a stand-in web host whose health says the boot failed; the reason stays in the details.
// No browser, nothing plays.
//   node tests/web-recovery-words.mjs
import assert from 'node:assert/strict';
import {DESKTOP_BRIDGE_VERSION} from '../src/platform/protocol.generated.js';

const shown = [];
const listeners = {};
globalThis.window = globalThis;
globalThis.addEventListener = (type, fn) => { (listeners[type] ||= []).push(fn); };
globalThis.document = {addEventListener() {}, hidden: false, body: null};
globalThis.location = {search: ''};
globalThis.NoteRecovery = {show: (...args) => { shown.push(args); }};
const health = {phase: 'failed', ready: false, done: false, error: 'The engine could not load (404).', monitor: false, hardMuted: false};
globalThis.__NOTE_WEB_HOST__ = {capabilities: {desktopApp: false},
  core: {invoke: async command => command === 'desktop_events' ? {version: DESKTOP_BRIDGE_VERSION, closeRequest: null, health, clock: null, events: [], receipts: {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null}}
    : command === 'desktop_state' ? {version: DESKTOP_BRIDGE_VERSION, full: true, revision: 1, baseRevision: 0, changes: []}
    : {version: DESKTOP_BRIDGE_VERSION, rms: 0, peak: 0, strips: []}}};
const client = await import('../src/desktop/client.js');
assert.equal(client.recoveryWords({desktopApp: false}), 'Sound stopped in this browser. Reload the page to start again.');
assert.equal(client.recoveryWords(null), 'Native audio stopped. Reload NOTE to reconnect.', 'the app keeps its words');
assert.equal(client.recoveryWords({desktopApp: true}), 'Native audio stopped. Reload NOTE to reconnect.');
for (let i = 0; i < 20 && !shown.length; i++) await new Promise(r => setTimeout(r, 10));
assert.ok(shown.length, 'a failed web boot shows the recovery screen');
assert.equal(shown[0][0], 'Sound stopped in this browser. Reload the page to start again.', 'in the website\'s words');
assert.equal(shown[0][2], 'The engine could not load (404).', 'with the reason in the details');
console.log('PASS the web\'s recovery screen speaks of the browser and the page, the reason in its details');
process.exit(0); // the client's lanes poll for good
