// The web host's audio unlock (src/web/host.js, docs/architecture.md, "State and phases"): one phase that follows the
// AudioContext's real state, locked → unlocking → running, and interrupted when the browser suspends a running context
// later. A resume the browser refuses (a key pressed while the engine loaded, a first key that is not a user
// activation, Safari outside a gesture) is asked again on the next gesture; a context the browser interrupts is
// resumed on the next gesture too. Published in health (`audioUnlock`), beside `ready` (the engine is built), so the
// page and anything reading the state lane can tell "tap to start" from "playing".
// Before: `started` latched on the first gesture whatever resume() answered, no statechange was handled, and health said
// only ready: a refused resume left the page silent for the visit.
// Pure Node on stand-ins (tests/lib/web-host-rig.mjs): no browser, nothing plays.
//   node tests/web-host-audio.mjs
import assert from 'node:assert/strict';
import {DESKTOP_BRIDGE_VERSION as BRIDGE} from '../src/platform/protocol.generated.js';
import {installWebHostRig, hostModule} from './lib/web-host-rig.mjs';

const {createWebHost, audioUnlockStep} = await hostModule();
const health = async host => (await host.invoke('desktop_events')).health;

{
  const rig = installWebHostRig();
  const host = await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
  const context = rig.context();
  let h = await health(host);
  assert.equal(h.ready, true, 'the engine is built');
  assert.equal(h.audioUnlock, 'locked', 'but sound waits for a gesture, and health says so');
  // The first gesture asks; the browser refuses.
  rig.gesture('keydown'); assert.equal(context.resumes.length, 1, 'a gesture asks the context to resume');
  assert.equal((await health(host)).audioUnlock, 'unlocking');
  rig.refuse(); await rig.settle();
  assert.equal(context.state, 'suspended');
  assert.equal((await health(host)).audioUnlock, 'locked', 'a refused resume goes back to waiting for a gesture');
  // A note the page sends (outside the gesture) asks too; the next gesture asks again.
  await host.invoke('desktop_command', {version: BRIDGE, message: {type: 'on', midi: 60, velocity: .8}});
  assert.equal(context.resumes.length, 1, 'a note asks for sound');
  rig.refuse(); await rig.settle();
  rig.gesture('pointerdown');
  assert.equal(context.resumes.length, 1, 'the next gesture asks again (it was refused before)');
  rig.allow(); await rig.settle();
  assert.equal((await health(host)).audioUnlock, 'running');
  rig.gesture('pointerdown'); assert.equal(context.resumes.length, 0, 'a running context is not asked again');
  // The browser interrupts it later (a device change, another app): health says so; the next gesture resumes.
  context.become('suspended'); await rig.settle();
  assert.equal((await health(host)).audioUnlock, 'interrupted');
  rig.gesture('touchstart'); assert.equal(context.resumes.length, 1, 'an interrupted context is resumed on the next gesture');
  rig.refuse(); await rig.settle();
  assert.equal((await health(host)).audioUnlock, 'interrupted', 'a refused resume of an interrupted context stays interrupted');
  rig.gesture('pointerdown'); rig.allow(); await rig.settle();
  assert.equal((await health(host)).audioUnlock, 'running');
  // The browser resumes it by itself: running without a gesture.
  context.become('interrupted'); await rig.settle(); assert.equal((await health(host)).audioUnlock, 'interrupted');
  context.become('running'); await rig.settle(); assert.equal((await health(host)).audioUnlock, 'running');
  // The state lane carries the same health.
  const state = await host.invoke('desktop_state', {afterRevision: 0});
  assert.equal(state.changes.find(c => c.type === 'health').value.audioUnlock, 'running');
}
console.log('PASS the audio unlock follows the context: a refused or interrupted context is asked again on the next gesture, and health says which');

// The transitions, in one function: every phase and event, and what may not happen.
{
  const s = phase => ({phase});
  const step = (state, event, contextState) => audioUnlockStep(state, event, contextState);
  // ask: resume unless running.
  assert.deepEqual(step(s('locked'), 'ask', 'suspended'), {state: {phase: 'unlocking', from: 'locked'}, resume: true});
  assert.deepEqual(step(s('interrupted'), 'ask', 'suspended'), {state: {phase: 'unlocking', from: 'interrupted'}, resume: true});
  assert.deepEqual(step({phase: 'unlocking', from: 'locked'}, 'ask', 'suspended'), {state: {phase: 'unlocking', from: 'locked'}, resume: true},
    'a gesture while a resume hangs (Safari) asks again, without forgetting where it came from');
  assert.deepEqual(step(s('running'), 'ask', 'running'), {state: {phase: 'running'}, resume: false}, 'a running context is never asked');
  assert.deepEqual(step(s('locked'), 'ask', 'running'), {state: {phase: 'running'}, resume: false}, 'a context already running is running');
  // settled: the resume's answer is the context's state, not the promise's.
  assert.deepEqual(step({phase: 'unlocking', from: 'locked'}, 'settled', 'running'), {state: {phase: 'running'}, resume: false});
  assert.deepEqual(step({phase: 'unlocking', from: 'locked'}, 'settled', 'suspended'), {state: {phase: 'locked'}, resume: false});
  assert.deepEqual(step({phase: 'unlocking', from: 'interrupted'}, 'settled', 'suspended'), {state: {phase: 'interrupted'}, resume: false});
  assert.deepEqual(step(s('running'), 'settled', 'running'), {state: {phase: 'running'}, resume: false}, 'a late answer changes nothing');
  assert.deepEqual(step(s('locked'), 'settled', 'suspended'), {state: {phase: 'locked'}, resume: false});
  // statechange.
  assert.deepEqual(step(s('running'), 'statechange', 'suspended'), {state: {phase: 'interrupted'}, resume: false});
  assert.deepEqual(step(s('running'), 'statechange', 'interrupted'), {state: {phase: 'interrupted'}, resume: false});
  assert.deepEqual(step(s('locked'), 'statechange', 'suspended'), {state: {phase: 'locked'}, resume: false}, 'never ran: still locked, not interrupted');
  assert.deepEqual(step(s('interrupted'), 'statechange', 'running'), {state: {phase: 'running'}, resume: false});
  // Unknown events and phases are refused.
  assert.throws(() => step(s('locked'), 'tap', 'suspended'), /audio unlock/);
  assert.throws(() => step(s('playing'), 'ask', 'suspended'), /audio unlock/);
}
console.log('PASS the audio unlock\'s transitions are one function, and it refuses what is not one');
