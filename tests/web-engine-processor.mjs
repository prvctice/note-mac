// The web engine's processor (src/web/engine-processor.js, docs/architecture.md, "State and phases"), its lifecycle on a
// stand-in session: the queue's gate holds a key only while an instrument is genuinely waiting to bind (-1); one the
// engine reports not bound for good (-2: refused, removed) no longer holds every message behind the first key forever; a processor whose engine faulted posts its error
// once and keeps nothing it is sent; and the host (src/web/host.js) hears a processor the browser stopped
// (processorerror: a throw out of process(), a Rust panic under panic=abort) and says failed in health.
// Pure Node: the processor's module runs in a node:vm worklet scope; no browser, nothing plays.
//   node tests/web-engine-processor.mjs
import assert from 'node:assert/strict';
import vm from 'node:vm';
import {createRequire} from 'node:module';
import {installWebHostRig, hostModule} from './lib/web-host-rig.mjs';
const require = createRequire(import.meta.url);
const {run} = require('./lib/modules.cjs');

function worklet(bound, {renderCode = () => 0, clock = null, realRelief = false, session: extra = {}} = {}) {
  const posted = [], applied = [];
  let Processor = null;
  const context = vm.createContext({
    sampleRate: 48000, currentFrame: 0, Date: clock ? {now: () => clock.ms} : Date, console,
    WebAssembly: {Instance: function () { return {}; }},
    AudioWorkletProcessor: class { constructor() { this.port = {postMessage: m => posted.push(structuredClone(m)), onmessage: null}; } },
    registerProcessor: (_, c) => { Processor = c; },
  });
  class FakeSession {
    constructor() { this.instruments = bound.map((_, i) => ({id: 'i' + i})); this.kits = []; this.block = 128; this.refused = 0; }
    bound(i) { return bound[i]; }
    frame() { return 0; } latency() { return 0; }
    apply(m) { applied.push(m.type + (m.key ?? '')); return true; }
    render() { return renderCode(); }
    capturesInto() { return false; } hitsInto() { return false; } stateInto() {} prepare() { return extra.prepare ? extra.prepare() : false; }
    shed() { return 0; } reliefLevel() { return 0; }
  }
  const use = {'src/web/engine-session.js': {EngineSession: FakeSession}};
  if (!realRelief) use['src/web/relief.js'] = {createRelief: () => null, relieve: () => true};
  run('src/web/engine-processor.js', context, {use});
  const p = new Processor({processorOptions: {module: {}, relief: realRelief}});
  const out = [[new Float32Array(128), new Float32Array(128)]];
  return {p, posted, applied, context, send: m => p.port.onmessage({data: m}), quantum: () => p.process([], out)};
}

// An instrument still binding (-1) holds the first key and what follows it, as before (the context's first quanta).
{
  const w = worklet([0, -1, 1]);
  w.send({type: 'on', key: 60}); w.send({type: 'off', key: 60});
  w.quantum(); assert.deepEqual(w.applied, [], 'a key waits while an instrument is still binding');
  w.p.session.bound = i => [0, 3, 1][i];
  w.quantum(); assert.deepEqual(w.applied, ['on60', 'off60'], 'and plays once every instrument answered');
}
// An instrument the engine will not bind (-2) does not hold the queue: the key and everything behind it apply.
{
  const w = worklet([0, -2, 1]);
  w.send({type: 'on', key: 60}); w.send({type: 'off', key: 60}); w.send({type: 'select', track: 0, index: 2});
  w.quantum();
  assert.deepEqual(w.applied, ['on60', 'off60', 'select'], 'an instrument that cannot bind holds nothing');
}
// A plan that stays pending (-1: waiting for a bus that never frees) holds the keys for ten seconds at most, as the
// engine's own wait_bound does (rust/web-session), never for good.
{
  const w = worklet([0, -1]);
  w.send({type: 'on', key: 60});
  w.context.currentFrame = 48000 * 9.9; w.quantum();
  assert.deepEqual(w.applied, [], 'still waiting within the bound');
  w.context.currentFrame = 48000 * 10; w.quantum();
  assert.deepEqual(w.applied, ['on60'], 'past it the keys play');
  assert.equal(w.p.phase, 'ready');
}
console.log('PASS the processor holds keys only while an instrument is still binding');

// A faulted engine: its error posted once, silence, and nothing it is sent is kept.
{
  let code = 0;
  const w = worklet([0, 1], {renderCode: () => code});
  w.quantum(); code = 7; w.quantum();
  assert.equal(w.posted.filter(m => m.type === 'error').length, 1);
  for (let i = 0; i < 100; i++) w.send({type: 'on', key: 60});
  w.quantum();
  assert.equal(w.p.queue.length, 0, 'a faulted processor keeps none of the messages sent to it');
  assert.equal(w.posted.filter(m => m.type === 'error').length, 1, 'its error is posted once');
  // Faulted is final: no phase follows it.
  for (const phase of ['building', 'binding', 'ready', 'faulted']) assert.throws(() => w.p.enter(phase), /cannot become/);
}
// Nor does any phase go back.
{
  const w = worklet([0]);
  assert.equal(w.p.phase, 'binding');
  assert.throws(() => w.p.enter('building'), /cannot become/);
  w.quantum(); w.send({type: 'on', key: 1}); w.quantum(); assert.equal(w.p.phase, 'ready');
  assert.throws(() => w.p.enter('binding'), /cannot become/);
}
console.log('PASS a faulted processor posts its error once and keeps nothing more');

// The engine's housekeeping after a block (`service`: answered plans, the song's due notes, ended voices) failing is
// not the end (docs/architecture.md, "State and phases"). The block itself rendered; the processor retries the
// housekeeping on the next quanta ('retrying'), and goes back to 'healthy' when it works again, the error said once in
// its state message. Only SERVICE_RETRIES failures in a row give up: the processor faults and posts the reason, as for
// any fault. A fault of the renderer itself (a pull's code) is still final at once. Before: any service error was a
// permanent fault, silence until reload.
{
  const SERVICE_FAILED = 4;
  let code = 0;
  const w = worklet([0, 1], {renderCode: () => code});
  w.quantum();
  code = SERVICE_FAILED; w.quantum(); w.quantum();
  assert.equal(w.posted.filter(m => m.type === 'error').length, 0, 'a failed service is retried, not a fault');
  assert.notEqual(w.p.phase, 'faulted');
  assert.equal(w.p.service.phase, 'retrying');
  code = 0; w.quantum();
  assert.equal(w.p.service.phase, 'healthy', 'it works again');
  assert.equal(w.p.service.recovered, 1);
  w.send({type: 'report'});
  const state = w.posted.filter(m => m.type === 'state').at(-1);
  assert.deepEqual({...state.service}, {phase: 'healthy', failures: 0, recovered: 1}, 'published with the state');
  // Keys still play after a recovery.
  w.send({type: 'on', key: 64}); w.quantum(); assert.ok(w.applied.includes('on64'));
  // Failing every quantum: it gives up after SERVICE_RETRIES and reports why.
  code = SERVICE_FAILED;
  for (let q = 0; q < 1000 && w.p.phase !== 'faulted'; q++) w.quantum();
  assert.equal(w.p.phase, 'faulted', 'a service that keeps failing gives up');
  assert.equal(w.p.service.phase, 'gaveUp');
  const errors = w.posted.filter(m => m.type === 'error');
  assert.equal(errors.length, 1, 'once');
  assert.match(errors[0].error, /housekeeping/);
}
{
  // A renderer fault is not retried.
  let code = 0;
  const w = worklet([0], {renderCode: () => code});
  w.quantum(); code = 2; w.quantum();
  assert.equal(w.p.phase, 'faulted');
  assert.equal(w.posted.filter(m => m.type === 'error').length, 1);
}
// The host says it once each way.
{
  const {createWebHost} = await hostModule();
  const rig = installWebHostRig();
  await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
  const said = [], warn = console.warn, info = console.info;
  console.warn = m => said.push(m); console.info = m => said.push(m);
  for (const service of [{phase: 'retrying', failures: 1, recovered: 0}, {phase: 'retrying', failures: 17, recovered: 0}, {phase: 'healthy', failures: 0, recovered: 1}, {phase: 'healthy', failures: 0, recovered: 1}])
    rig.node().port.deliver({type: 'state', state: null, relief: null, service});
  console.warn = warn; console.info = info;
  assert.deepEqual(said, ["NOTE: the engine's housekeeping failed; trying again.", "NOTE: the engine's housekeeping works again."]);
}
console.log('PASS a failed service is retried and recovers; one that keeps failing gives up and says so; a renderer fault is final');

// The Sound square's preparation (session.prepare(), between quanta while there is room) is timed with the quantum it
// runs in: relief's mean sees its cost. Before, the time was taken before it ran, so a quantum read as cheap however
// long the preparation took, and the gate kept letting it run (docs/web/WEB-SPEED.md, "Square preparation").
{
  const clock = {ms: 0};
  let prepared = 0;
  // Rendering costs nothing here; one preparation step costs 2 ms (most of the 2.67 ms quantum).
  const w = worklet([0], {clock, realRelief: true, renderCode: () => 0, session: {prepare: () => { clock.ms += 2; prepared++; return true; }}});
  for (let q = 0; q < 64; q++) w.quantum();
  assert.ok(prepared > 0, 'the processor prepared while there was room');
  assert.ok(w.p.relief.load > 0.1, `relief's mean counts the preparation's time (load ${w.p.relief.load.toFixed(3)} ms after ${prepared} steps of 2 ms)`);
}
console.log('PASS the square\'s preparation is timed with the quantum it runs in');

// One short stall can trigger relief and subside between two reports.
{
  const clock = {ms: 0};
  let ticks = 0;
  const w = worklet([0], {clock, realRelief: true, renderCode: () => { if (++ticks === 17) clock.ms += 90; return 0; }});
  for (let i=0;i<48;i++) w.quantum();
  const state = w.posted.filter(m=>m.type==='state').at(-1);
  assert.equal(state.peakLoad,90/32);
  assert.ok(state.relief.load < state.peakLoad);
}
// The host hears a processor the browser stopped.
{
  const {createWebHost} = await hostModule();
  const rig = installWebHostRig();
  const host = await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
  assert.equal((await host.invoke('desktop_events')).health.phase, 'ready');
  const was = console.error; console.error = () => {};
  rig.node().crash();
  console.error = was;
  const health = (await host.invoke('desktop_events')).health;
  assert.equal(health.phase, 'failed', 'a processor the browser stopped is a failed health (the page\'s recovery screen)');
  assert.match(health.error, /engine stopped/i);
}
console.log('PASS the host says failed when the browser stops the engine\'s processor');
