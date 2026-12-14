// Control-thread proof only. Root wires voice_control into note-dsp before running.
// No app routing, AudioContext, AudioWorklet or native device is selected here.
import assert from 'node:assert/strict';
import {existsSync, readFileSync} from 'node:fs';
import {join} from 'node:path';
import {dspTarget} from '../../scripts/rust-target.mjs';
import {referenceEnvelope} from './voice-envelope-reference.mjs';
const path = process.env.NOTE_DSP_WASM || join(dspTarget, 'wasm32-unknown-unknown/release/note_dsp.wasm');
assert(existsSync(path), 'Build the standalone DSP WASM with voice_control enabled before this fixture');
const module = new WebAssembly.Module(readFileSync(path));
assert.deepEqual(WebAssembly.Module.imports(module), []);
const {exports: core} = new WebAssembly.Instance(module);
assert.equal(core.note_voice_control_version(), 1);
let cases = 0;
const resources = () => [core.note_voice_control_live(), core.note_voice_control_live_operations()];

// This test-only host executes exactly the same AudioParam/resource effects as
// the reference. A production processor bridge is intentionally not installed.
function rustEnvelope(host) {
  let id = core.note_voice_control_new(host.now, host.attack, host.level, host.release,
    (host.detach ? 1 : 0) | (host.onEnded ? 2 : 0));
  assert(id);
  let terminal = null, disposed = false;
  const refs = new Map(), byId = new Map(); let next = 0;
  function ref(value) { if (!refs.has(value)) { refs.set(value, ++next); byId.set(next, value); } return refs.get(value); }
  function state() {
    if (terminal) return terminal;
    const bits = core.note_voice_control_state(id);
    return {released: !!(bits & 2), ended: !!(bits & 4), pitchBend: core.note_voice_control_bend(id)};
  }
  let api;
  function run(code, value = 0, explicit = 0) {
    if (disposed) throw Error('disposed voice control');
    const op = id ? core.note_voice_control_operation(id, code, value, explicit)
      : core.note_voice_control_terminal(terminal.pitchBend, code, value, explicit);
    assert(op, 'operation id'); assert.equal(core.note_voice_control_command(op, 0), code, 'typed operation intent'); let reply = [0,0,0], failure;
    try {
      for (;;) {
        const effect = core.note_voice_control_advance(op, ...reply);
        if (!effect) return;
        if (effect === 19) throw failure;
        assert.notEqual(effect, 20, 'valid native reply');
        const f = index => core.note_voice_control_value(op, index);
        try {
          reply = [0,0,0];
          switch (effect) {
            case 1: reply = [1, host.ctx.currentTime, 0]; break;
            case 2: host.output.gain.setValueAtTime(0, f(0)); host.output.gain.linearRampToValueAtTime(f(2), f(0) + f(1)); break;
            case 3: host.output.gain.cancelAndHoldAtTime(f(2)); host.output.gain.setValueAtTime(f(3), f(2)); host.output.gain.linearRampToValueAtTime(0, f(2) + f(4)); break;
            case 4: reply = [2, host.sources.length, 0]; break;
            case 5: {
              const index = f(0), source = host.sources[index];
              reply = [3, index in host.sources ? ref(source) : 0, index in host.sources && f(1) === 0 && !!source.detune ? 1 : 0]; break;
            }
            case 6: reply = [1, byId.get(f(0)).detune.value, 0]; break;
            case 7: byId.get(f(0)).detune.setTargetAtTime(f(1), f(2), f(3)); break;
            case 8: reply = [4, host.output.noteVolume ? ref(host.output.noteVolume.gain) : 0, 0]; break;
            case 9: byId.get(f(0)).setTargetAtTime(f(1), f(2), f(3)); break;
            case 10: byId.get(f(0)).stop(f(1)); break;
            case 11: host.clearTimeout(f(1) ? f(0) : undefined); break;
            case 12: reply = [5, host.setTimeout(() => api.clean(), f(0)), 0]; break;
            case 13: { const source = byId.get(f(0)); source.stop(); source.disconnect(); break; }
            case 14: reply = [2, host.nodes.length, 0]; break;
            case 15: { const index = f(0); reply = [4, index in host.nodes ? ref(host.nodes[index]) : 0, 0]; break; }
            case 16: byId.get(f(0)).disconnect(); break;
            case 17: host.detach(); break;
            case 18: host.onEnded(api); break;
            default: throw Error('unknown effect ' + effect);
          }
        } catch (error) { failure = error; reply = [6,0,0]; }
      }
    } finally {
      core.note_voice_control_operation_free(op);
      if (id) {
        const snapshot = state();
        if (core.note_voice_control_retire(id)) { terminal = snapshot; id = 0; refs.clear(); byId.clear(); }
      }
    }
  }
  api = {
    release(at) { run(1, at, at === undefined ? 0 : 1); }, stop() { run(2); },
    setPitchBend(value) { run(3, value); }, setVolume(value) { run(4, value); }, clean() { run(5); },
    get ended() { return state().ended; }, get released() { return state().released; }, get pitchBend() { return state().pitchBend; },
    dispose() { if (disposed) return; disposed = true; if (id) core.note_voice_control_free(id); id = 0; refs.clear(); byId.clear(); },
  };
  try { run(0); } catch (error) { api.dispose(); throw error; }
  return api;
}
function world(create, config = {}) {
  const w = {time: config.time ?? 1, wall: 0, log: [], hooks: {}, counts: {}, api: null, timers: new Map(), endedCount: 0, nextTimer: 0};
  w.snapshot = () => w.api ? {ended: w.api.ended, released: w.api.released, pitchBend: w.api.pitchBend} : null;
  w.call = (name, args = []) => { w.log.push([name, ...args, w.snapshot()]); const count = w.counts[name] = (w.counts[name] || 0) + 1; w.hooks[name]?.(count, w); };
  function param(label, value = 0) {
    return {value, setValueAtTime(...args) { w.call(label + '.set', args); },
      linearRampToValueAtTime(...args) { w.call(label + '.ramp', args); },
      cancelAndHoldAtTime(...args) { w.call(label + '.hold', args); },
      setTargetAtTime(...args) { w.call(label + '.target', args); }};
  }
  w.source = (id, detune = 0) => ({...(detune === null ? {} : {detune: param('s' + id + '.detune', detune)}),
    stop(...args) { w.call('s' + id + '.stop', args); }, disconnect() { w.call('s' + id + '.disconnect'); }});
  w.node = id => ({disconnect() { w.call('n' + id + '.disconnect'); }});
  const host = {ctx: {get currentTime() { w.call('clock'); return w.time; }},
    now: config.start ?? 1, attack: config.attack ?? .1, level: config.level ?? .5, release: config.release ?? .4,
    sources: [w.source(1, -3), w.source(2, 5), w.source(3, null)], nodes: [w.node(1), w.node(2)],
    output: {gain: param('envelope'), ...(config.volume === false ? {} : {noteVolume: {gain: param('volume', 1)}})},
    setTimeout(callback, delay) { w.call('timer.set', [delay]); const id = ++w.nextTimer; w.timers.set(id, {callback, at: w.wall + Math.max(0, delay || 0)}); return id; },
    clearTimeout(id) { w.call('timer.clear', [id]); w.timers.delete(id); },
    detach: config.detach === false ? undefined : () => w.call('detach'),
    onEnded: config.onEnded === false ? undefined : api => { assert.equal(api, w.api); w.endedCount++; w.call('onEnded'); },
  };
  w.host = host;
  w.fire = id => { const timer = w.timers.get(id); if (timer) { w.timers.delete(id); timer.callback(); } };
  w.advanceWall = amount => { w.wall += amount; for (const [id, timer] of [...w.timers]) if (timer.at <= w.wall) w.fire(id); };
  w.api = create(host); return w;
}
function outcome(w) { return {trace: w.log, state: w.snapshot(), ended: w.endedCount,
  timers: [...w.timers].map(([id, timer]) => [id, timer.at])}; }
function error(fn) { try { fn(); return null; } catch (e) { return [e.constructor.name, e.message]; } }
function paired(name, fn, config) {
  function execute(create) { const w = world(create, config); try { return fn(w); } finally { w.api.dispose?.(); } }
  const expected = execute(referenceEnvelope), actual = execute(rustEnvelope);
  assert.deepEqual(actual, expected, name); assert.deepEqual(resources(), [0,0], name + ': no logical registry leak'); cases++;
}
for (const at of [undefined, -1, .5, 1, 1.025, 1.05, 1.1, 2, 10, NaN, Infinity, -Infinity]) {
  paired('release and controls at ' + at, w => {
    w.api.setPitchBend(.75); w.api.release(at);
    assert(w.api.released); assert(!w.api.ended);
    w.api.setPitchBend(-1); w.api.setVolume(.2); w.api.release(at);
    w.api.clean(); w.api.clean(); w.api.setVolume(.9); w.api.setPitchBend(2); w.api.release(); w.api.stop();
    return outcome(w);
  });
}
for (const time of [0, 1, 1.025, 1.1, 2]) for (const gap of [0, .001, .004, .008, .02, 1]) {
  paired(`repeat stop ${time} ${gap}`, w => { w.time = time; w.api.stop(); w.time += gap; w.api.stop(); w.api.setVolume(.4); return outcome(w); });
}
for (const bend of [-Infinity, -3, -2, -0, 0, .5, 2, 9, Infinity, NaN]) paired('bend ' + bend, w => {
  w.api.setPitchBend(bend); w.host.sources[0].detune.value = 99; w.api.setPitchBend(-.5);
  w.host.sources.push(w.source(4, 17)); w.api.setPitchBend(1); return outcome(w);
});
for (const config of [{volume:false}, {detach:false}, {onEnded:false}, {attack:0}, {release:0}, {start:4}]) paired('configuration ' + JSON.stringify(config), w => {
  w.api.setVolume(.5); w.api.release(); w.api.stop(); w.api.clean(); return outcome(w);
}, config);
paired('suspended audio clock still reaches wall-clock cleanup', w => {
  w.api.release(2); const time = w.time; w.advanceWall(5000);
  assert.equal(w.time, time); assert(w.api.ended); assert.equal(w.endedCount, 1); return outcome(w);
});
paired('audio time advancing or renderer retirement never ends logical API early', w => {
  w.api.release(); w.time = 1000;
  assert(!w.api.ended); w.api.setVolume(.6); assert(!w.api.ended);
  w.advanceWall(5000); return outcome(w);
});
paired('live source mutation uses a captured forEach length', w => {
  w.hooks['s1.detune.target'] = () => { delete w.host.sources[1]; w.host.sources.push(w.source(4)); };
  w.api.setPitchBend(1); w.api.clean(); return outcome(w);
});
paired('cleanup discovers nodes added while cleaning sources', w => {
  w.hooks['s1.stop'] = () => { delete w.hooks['s1.stop']; w.host.nodes.push(w.node(3)); };
  w.api.clean(); return outcome(w);
});
for (const point of ['envelope.hold','envelope.set','envelope.ramp','s1.stop','timer.clear','clock','timer.set',
  's1.detune.target','volume.target','s1.disconnect','n1.disconnect','detach','onEnded']) {
  paired('failure ' + point, w => {
    const failure = Error('failure at ' + point); w.hooks[point] = () => { throw failure; };
    const errors = [error(() => w.api.setPitchBend(1)), error(() => w.api.setVolume(.3)), error(() => w.api.release()),
      error(() => w.api.stop()), error(() => w.api.clean()), error(() => w.api.clean())];
    return {errors, ...outcome(w)};
  });
}
for (const point of ['envelope.hold','envelope.set','envelope.ramp','s1.stop','timer.clear','clock','timer.set','s1.detune.target','volume.target','detach','onEnded']) {
  for (const method of ['clean','stop','release']) paired(`reentry ${point} ${method}`, w => {
    w.hooks[point] = () => { delete w.hooks[point]; w.api[method](); };
    const errors = [error(() => w.api.setPitchBend(1)), error(() => w.api.setVolume(.3)), error(() => w.api.release(2)), error(() => w.api.stop()), error(() => w.api.clean())];
    return {errors, ...outcome(w)};
  });
}
paired('nested bend changes remaining source targets', w => {
  w.hooks['s1.detune.target'] = () => { delete w.hooks['s1.detune.target']; w.api.setPitchBend(-1.25); };
  w.api.setPitchBend(.5); return outcome(w);
});
paired('clock reentry preserves already-computed target', w => {
  w.hooks.clock = () => { delete w.hooks.clock; w.api.setPitchBend(-2); };
  w.api.setPitchBend(1); return outcome(w);
});
paired('nested fade is overwritten only after successful outer envelope effect', w => {
  w.hooks['envelope.set'] = () => { delete w.hooks['envelope.set']; w.time = 1.05; w.api.stop(); };
  w.api.release(2); w.time = 2.1; w.api.stop(); return outcome(w);
});
paired('late timer callback after clean is harmless', w => {
  w.api.release(); const callback = [...w.timers.values()][0].callback; w.api.clean(); callback();
  assert.equal(w.endedCount, 1); return outcome(w);
});
paired('repeated stop changes the cleanup timer while retaining prior level', w => {
  w.time = 1.05; w.api.stop(); const old = [...w.timers.values()][0].callback;
  w.time = 1.054; w.api.stop(); old(); assert(w.api.ended); return outcome(w);
});
// A retired registry ID must never route a stale callback to a later voice.
const old = core.note_voice_control_new(0, .004, .5, .2, 0); core.note_voice_control_free(old);
const fresh = core.note_voice_control_new(0, .004, .5, .2, 0);
assert.notEqual(old, fresh); assert.equal(core.note_voice_control_operation(old, 5, 0, 0), 0);
assert.equal(core.note_voice_control_state(fresh), 1); core.note_voice_control_free(fresh);
for (let i = 0; i < 100; i++) { const w = world(rustEnvelope); w.api.release(); w.api.clean();
  assert.deepEqual(resources(), [0,0], 'ended wrapper uses a terminal snapshot, not a retained registry entry');
  w.api.release(); w.api.stop(); w.api.dispose(); w.api.dispose(); }
assert.deepEqual(resources(), [0,0]);
console.log(`PASS Rust logical voice control: ${cases} envelope/state/timer/error/reentry traces, independent audio and wall clocks, terminal snapshots and stale-ID cleanup`);
