// The web host's song control (src/web/host.js, docs/architecture.md, "State and phases"): one phase, running {due, timer}
// or failed {error}. A control that throws (its WebAssembly trapped, a panic under panic=abort; here: freed) moves to
// failed once: its timer stops, the failure is published in health (phase 'failed', the reason) so the page's recovery
// screen shows, the state lane keeps answering, and commands are refused with the reason. Without this a failed pump
// re-arms itself every 2 ms (an endless timer loop logging "the song control failed", one more per engine state
// message), every desktop_state poll rejects, and health still says ready.
// Pure Node on stand-ins (tests/lib/web-host-rig.mjs): no browser, nothing plays.
//   node tests/web-host-control.mjs
import assert from 'node:assert/strict';
import {DESKTOP_BRIDGE_VERSION as BRIDGE, ENGINE_TRACK_COUNT as TRACKS} from '../src/platform/protocol.generated.js';
import {installWebHostRig, hostModule} from './lib/web-host-rig.mjs';

const {createWebHost} = await hostModule();
const sleep = ms => new Promise(r => setTimeout(r, ms));
const rig = installWebHostRig();
const host = await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
const context = rig.context();
// The master follows every track. The drum and spectrum offsets must move with it.
const master = 6 + 2 * TRACKS;
const meters = Array(master + 5 + 29).fill(0);
meters[master] = -6;
meters[master + 2] = -12;
meters[master + 4] = TRACKS;
meters[master + 5] = -18;
rig.node().port.deliver({type: 'state', state: meters});
const mix = await host.invoke('desktop_meters');
assert.equal(mix.strips.length, TRACKS + 1);
assert.equal(mix.strips[TRACKS].peak, -6);
assert.equal(mix.drums.peak, -12);
assert.equal(mix.spectrum.strip, TRACKS);
assert.equal(mix.spectrum.bands[0], -18);
const command = message => host.invoke('desktop_command', {version: BRIDGE, message});
// The browser's saved click level reaches both the page and the processor before a click can sound.
const click = async () => (await host.invoke('desktop_state', {afterRevision: 0})).changes.find(c => c.type === 'click').value;
assert.equal((await click()).volume, 25);
await command({type: 'initialize', settings: {metronomeVolume: 0, metronomeOn: true}});
assert.equal((await click()).volume, 0);
assert.equal((await click()).enabled, false);
await command({type: 'clickVolume', percent: 38});
assert.equal((await click()).volume, 38);
await assert.rejects(command({type: 'clickVolume', percent: 101}), /Invalid/);
assert.equal((await click()).volume, 38);
const levels = rig.posted.flatMap(m => m.ops || []).filter(op => op.type === 'clickVolume');
assert.deepEqual(levels.map(op => op.percent), [0, 38]);
// The click on: the control has a timer due from now on.
await command({type: 'click'});
context.currentTime = 1; // the renderer's clock moved past the click's first timer
await sleep(20);
assert.equal((await host.invoke('desktop_events')).health.phase, 'ready');

const errors = []; const was = console.error; console.error = (...a) => errors.push(a.map(String).join(' '));
host.control.free(); // the control's instance is gone: every call throws from here on
context.currentTime = 2;
rig.node().port.deliver({type: 'state', state: []}); // the engine's beat pumps the due control
await sleep(60);
for (let i = 0; i < 5; i++) rig.node().port.deliver({type: 'state', state: []});
await sleep(20);
console.error = was;
assert.ok(errors.length >= 1, 'the failure is logged');
assert.ok(errors.length <= 1, 'once, not on every re-armed timer and engine beat (' + errors.length + ' lines)');
const events = await host.invoke('desktop_events');
assert.equal(events.health.phase, 'failed', 'health says the song control failed');
assert.match(events.health.error, /song control/i);
const state = await host.invoke('desktop_state', {afterRevision: 0});
assert.equal(state.changes.find(c => c.type === 'health').value.phase, 'failed', 'the state lane still answers, with the failure');
await assert.rejects(command({type: 'tempo', bpm: 100}), /song control/i, 'a song command is refused with the reason');
// The player's keys still reach the engine (they do not go through the control).
await command({type: 'on', midi: 60, velocity: .8});
assert.equal(rig.posted.filter(m => m.type === 'on').length, 1);
console.log('PASS a failed song control stops its timer, logs once, and is published in health while the lanes keep answering');
