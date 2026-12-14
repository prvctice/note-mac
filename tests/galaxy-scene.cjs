// Galaxy (scenes/galaxy, emitted beside each .ts) on a stand-in WebGL 2 that records its calls: what it builds at
// boot, its note light on the real note bus (strike, 70 ms sustain, swirl, drag, pulses), what it skips while another
// scene shows and what it still does (colour dealing, sustain intervals, the swirl's random draws), its frame and its
// resize. Nothing renders; the counts are the calls Galaxy makes.
const assert = require('node:assert/strict');
const notePath = require('./lib/note-path.cjs');
const {createGalaxy, SUSTAIN_MS, PRESETS} = require('./lib/galaxy.cjs');
globalThis.window = {innerWidth: 1440, innerHeight: 900, devicePixelRatio: 1};

// A WebGL 2 stand-in: constants are numbers, objects are tokens, queries answer "fine", draws are counted.
function fakeGL({float = true} = {}) {
  const calls = {draws: 0, programs: 0, shaders: [], deleted: 0}, constants = new Map();
  const target = {
    getExtension: name => (name === 'EXT_color_buffer_float' && !float ? null : {}),
    getShaderParameter: () => true, getProgramParameter: (p, what) => (what === gl.ACTIVE_UNIFORMS ? 0 : true),
    checkFramebufferStatus: () => gl.FRAMEBUFFER_COMPLETE,
    shaderSource: (sh, src) => calls.shaders.push(src),
    createProgram: () => { calls.programs++; return {}; },
    drawArrays: () => { calls.draws++; },
    deleteTexture: () => { calls.deleted++; },
  };
  const gl = new Proxy(target, {get(t, k) {
    if (k in t) return t[k];
    if (typeof k === 'string' && /^[A-Z0-9_]+$/.test(k)) { if (!constants.has(k)) constants.set(k, 1000 + constants.size); return constants.get(k); }
    return () => ({});
  }});
  return {gl, calls};
}
function make({settings: patch = {}, showing = () => true, float = true, poolView = false, held = new Map(), onDucks} = {}) {
  const {gl, calls} = fakeGL({float});
  const canvas = {width: 300, height: 150, getContext: type => (type === 'webgl2' ? gl : null)};
  const settings = Object.assign({ground: 'dark', preset: 'flow', colorMode: 'primary', colorDepth: .4, colorRange: 1, exposure: 2.6, trails: .42, size: 2,
    drift: .1, grain: .06, print: .07, cloud: 2, trace: .2, weather: 'still', weatherIntensity: 0}, patch);
  const intervals = new Map(); let nextId = 1, now = 0, clock = {now: 0, dt: 0};
  const timers = {setInterval: (fn, ms) => { intervals.set(nextId, {fn, ms}); return nextId++; }, clearInterval: id => { intervals.delete(id); }, now: () => now};
  const draws = [];
  const galaxy = createGalaxy({canvas, fatal: m => { throw new Error('fatal: ' + m); }, settings: () => settings, showing, clock: () => clock,
    held: () => held, poolView, onDucks, random: () => { draws.push('random'); return .5; }, timers});
  return {galaxy, gl, calls, canvas, settings, intervals, draws, setNow: t => { now = t; }, setClock: c => { clock = c; }};
}

// Boot: the context and both required extensions, 16 programs, the particles' two MRTs and the fields at the
// surface's size (the counts __vizi.glStats reports in the page: 19 textures, 17 framebuffers, one allocation).
{
  const {galaxy, calls, canvas} = make();
  assert.equal(calls.programs, 16, 'every program is compiled at boot');
  assert.deepEqual(galaxy.glStats, {textures: 19, fbos: 17, allocs: 1, draws: 0});
  assert.deepEqual([canvas.width, canvas.height], [Math.round(1440 * .85), Math.round(900 * .85)], 'the surface takes the window at 0.85 of its pixel ratio');
  assert.throws(() => make({float: false}), /fatal: NOTE needs floating-point render targets/);
  const none = {width: 2, height: 2, getContext: () => null};
  assert.throws(() => createGalaxy({canvas: none, fatal: m => { throw new Error('fatal: ' + m); }, settings: () => ({}), showing: () => true,
    clock: () => ({now: 0, dt: 0}), held: () => new Map(), poolView: false}), /fatal: NOTE needs WebGL2/);
  assert.ok(PRESETS.some(p => p.id === 'pop') && PRESETS.some(p => p.id === 'trip'));
  console.log('PASS Galaxy builds its context, 16 programs, the particle state and the fields at boot (no WebGL 2 or float targets: recovery)');
}

// The note light on the real bus: a strike splats light, a current and a ripple; the held note breathes every 70 ms;
// lifting it swirls (two random draws) and stops the breathing.
{
  const {galaxy, calls, intervals, draws, setNow} = make();
  const {bus} = notePath(); bus.subscribe(galaxy.noteLight);
  const before = calls.draws;
  bus.on({source: 'facade', midi: 60, velocity: .7});
  assert.equal(calls.draws - before, 3, 'the strike: light, a current and a ripple');
  assert.equal(intervals.size, 1); const [id, sustain] = [...intervals][0];
  assert.equal(sustain.ms, SUSTAIN_MS); assert.equal(bus.held.get(60).intervalId, id); assert.ok(bus.held.get(60).hsv, 'the note keeps its ink');
  setNow(1000); const mid = calls.draws; sustain.fn();
  assert.equal(calls.draws - mid, 2, 'each sustain beat splats light and a current'); assert.deepEqual(draws, ['random', 'random'], 'jittered by two draws');
  draws.length = 0; const lift = calls.draws; bus.off({source: 'facade', midi: 60});
  assert.equal(intervals.size, 0, 'lifting stops the breathing'); assert.deepEqual(draws, ['random', 'random']); assert.equal(calls.draws - lift, 1, 'and swirls');
  const dragged = calls.draws; galaxy.noteLight.drag({x: .5, y: .5, dx: .01, dy: 0}); assert.equal(calls.draws - dragged, 1, 'a drag is a current');
  const pulse = {}, pulsed = calls.draws; galaxy.noteLight.pulseOn(pulse, {x: .4, y: .6, band: 2, velocity: .5});
  assert.equal(calls.draws - pulsed, 3); assert.ok(pulse.hsv, 'an audio pulse splashes, in its band\'s ink');
  console.log('PASS the note light: strike, 70 ms sustain, the swirl on release, drag currents and pulses');
}

// While another scene shows, nothing is drawn, but the light still deals its inks, keeps its sustain intervals and
// draws the swirl's random numbers, exactly as before (the order of random draws is part of every scene's picture).
{
  let shown = false;
  const hidden = make({showing: () => shown});
  const visible = make();
  const a = notePath().bus, b = notePath().bus; a.subscribe(hidden.galaxy.noteLight); b.subscribe(visible.galaxy.noteLight);
  for (const m of [60, 62, 64]) { a.on({source: 'facade', midi: m, velocity: .6}); b.on({source: 'facade', midi: m, velocity: .6}); }
  assert.equal(hidden.calls.draws, 0, 'nothing reaches the water while another scene shows');
  assert.equal(hidden.intervals.size, 3, 'the sustain intervals still run');
  for (const {fn} of hidden.intervals.values()) fn();
  assert.equal(hidden.calls.draws, 0); assert.deepEqual(hidden.draws, [], 'a hidden sustain beat draws nothing (not even its jitter)');
  for (const m of [60, 62, 64]) a.off({source: 'facade', midi: m});
  assert.deepEqual(hidden.draws, Array(6).fill('random'), 'the swirl draws its randoms while hidden');
  // Rotation colours are dealt across scenes: the next note on Galaxy takes the next ink, as if it had shown all along.
  shown = true;
  a.on({source: 'facade', midi: 67, velocity: .6}); b.on({source: 'facade', midi: 67, velocity: .6});
  assert.deepEqual(a.held.get(67).hsv, b.held.get(67).hsv, 'the ink dealer advanced while hidden');
  console.log('PASS hidden: no draws, but inks are dealt, sustains run and the swirl draws its randoms, as before');
}

// A frame: weather, the water, the particles, the cloud light and the camera, on the main loop's clock.
{
  const {galaxy, calls, setClock, canvas} = make({settings: {weather: 'rain', weatherIntensity: 1}});
  setClock({now: 16, dt: 0}); const before = calls.draws; galaxy.scene.frame(.016);
  const one = calls.draws - before; assert.ok(one > 25, 'a frame runs the solver, the particles and the display (' + one + ' draws)');
  setClock({now: 32, dt: 1 / 60}); galaxy.scene.frame(.016); assert.ok(calls.draws - before - one >= one - 2);
  // Resize: the surface follows the window; the fields reallocate once it settles (150 ms).
  window.innerWidth = 800; galaxy.resize(); galaxy.resize();
  assert.equal(canvas.width, Math.round(800 * .85)); assert.equal(galaxy.glStats.allocs, 1, 'not yet');
  setTimeout(() => {
    assert.equal(galaxy.glStats.allocs, 2, 'one reallocation after the size settles');
    assert.deepEqual([galaxy.glStats.textures, galaxy.glStats.fbos], [19, 17], 'the old fields are freed');
    window.innerWidth = 1440;
    console.log('PASS a frame steps weather, water, particles and the camera; a resize reallocates once, freeing the old fields');
  }, 220);
}

// Without the simple Pool view (Pool is its own scene), Galaxy never offers a toy to drag.
{
  const told = [], {galaxy} = make({settings: {ground: 'pool', ducks: true, pet: 'ducks'}, onDucks: state => told.push(state)});
  galaxy.ensureDucks(); assert.equal(galaxy.duckAt(.5, .5), null);
  setTimeout(() => {
    assert.deepEqual(told, [], 'no toy was loaded (it would report ready or failed)');
    console.log('PASS the simple Pool view\'s toys load only when Galaxy draws the Pool ground');
  }, 50);
}
