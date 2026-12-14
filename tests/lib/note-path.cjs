// The real note path for node tests: the normalizer and the note bus (src/core/note-normalizer.ts, note-bus.ts; their
// emitted .js, which scripts/test.mjs builds first) with fake voices, settings and on-screen keys, and a destination
// that records what reaches it.
//
//   const {bus, normalizer, settings, voices, heard} = require('./lib/note-path.cjs')({settings: {root: 2}});
//   bus.on({source: 'midi', note: 60, velocity: 100});
//   heard.map(e => e.hook)            // ['request', 'press', 'voiceOn', 'lightOn']
//
// Options: settings (merged over root 0, scale chromatic, scaleMode chromatic), keys (pitch -> {left, width}, as
// main.js's keyElements' bounds), width (viewport px, 1000), compact (true), ready (() => true), maxVoices, timers.
// Voices record their releases and bends: {midi, velocity, owner, released, bends}.
const rust = require('./rust-test-backend.cjs').loadRustTestBackend();
const normalizerModule = rust.normalizer;
const busModule = rust.bus;

const HOOKS = ['request', 'press', 'release', 'voiceOn', 'voiceOff', 'lightOn', 'lightOff', 'drag', 'bend', 'move', 'keyUp', 'pedal', 'control', 'pulseOn', 'pulseCut', 'pulseOff'];

function notePath({settings = {}, keys = new Map(), width = 1000, compact = true, ready = () => true, maxVoices, timers} = {}) {
  const live = Object.assign({root: 0, scale: 'chromatic', scaleMode: 'chromatic'}, settings);
  const normalizer = normalizerModule.createNoteNormalizer({settings: () => live, keyBounds: pitch => keys.get(pitch), viewportWidth: () => width, compact: () => compact});
  normalizer.rebuild();
  const voices = [];
  const bus = busModule.createNoteBus({normalizer, ready, maxVoices, timers,
    voice: ({midi, velocity, owner}) => {
      const v = {midi, velocity, owner, released: false, bends: [], release() { this.released = true; }, setPitchBend(b) { this.bends.push(b); }};
      voices.push(v); return v;
    }});
  // Every hook's call, in order: {hook, args}.
  const heard = [];
  const recorder = {name: 'recorder'};
  for (const hook of HOOKS) recorder[hook] = (...args) => heard.push({hook, args});
  bus.subscribe(recorder);
  return {bus, normalizer, settings: live, voices, heard, keys, hooks: () => heard.map(e => e.hook)};
}
module.exports = Object.assign(notePath, {normalizer: normalizerModule, bus: busModule, HOOKS});
