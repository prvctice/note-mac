const fs = require('node:fs'), assert = require('node:assert/strict');
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const suite = fs.readFileSync('src/audio/audio-suite.js', 'utf8');
function param(value = 0) {
  return {value, setValueAtTime() {}, linearRampToValueAtTime() {},
    setTargetAtTime(value, time, smoothing) { this.value = value; this.smoothing = smoothing; }};
}
const envelopeCode = suite.slice(suite.indexOf('    function voiceEnvelope('), suite.indexOf('    function piano('));
const envelope = new Function('ctx', 'clamp', 'onEnded', envelopeCode + ';return voiceEnvelope;')({currentTime: 1}, clamp, () => {});
const sources = [{detune: param(-5)}, {detune: param(5)}];
const voice = envelope(0, .01, 1, .1, sources, [], {gain: param()});
voice.setPitchBend(1);
assert.deepEqual(sources.map(s => s.detune.value), [95, 105]);
voice.setPitchBend(9);
assert.deepEqual(sources.map(s => s.detune.value), [195, 205]);
voice.setPitchBend(-9);
assert.deepEqual(sources.map(s => s.detune.value), [-205, -195]);
voice.setPitchBend(0);
assert.deepEqual(sources.map(s => s.detune.value), [-5, 5]);
assert.equal(sources[0].detune.smoothing, .025);
const pendingSources = [], pendingVoice = envelope(0, .01, 1, .1, pendingSources, [], {gain: param()});
pendingVoice.setPitchBend(1.5);
pendingSources.push({detune: param()});
pendingVoice.setPitchBend(pendingVoice.pitchBend);
assert.equal(pendingSources[0].detune.value, 150, 'late piano samples inherit the held bend');
assert.equal(sources[0].detune.value, -5, 'other voices stay in tune');

// The canvas drag (src/input/canvas-touch.ts) on the real note path: dragging bends the note it holds, ±2 semitones
// over a quarter of the screen (at most 160 px), right and up raise it; a released or cancelled pointer bends nothing.
const notePath = require('./lib/note-path.cjs'), {attachCanvas} = require('../src/input/canvas-touch.js');
const {bus, voices} = notePath(), handlers = {};
const canvas = {style: {}, addEventListener(name, fn) { handlers[name] = fn; }, setPointerCapture() {}, hasPointerCapture() { return true; }, releasePointerCapture() {}};
const touch = attachCanvas(canvas, bus, {ensureAudio() {}, viewport: () => ({width: 800, height: 600}), claim: () => null, duck: () => null, tag() {}, released() {}});
const bent = () => { const b = voices[voices.length - 1].bends; return b.length ? clamp(b[b.length - 1], -2, 2) : 0; };
const event = (x, y) => ({pointerId: 1, pointerType: 'touch', clientX: x, clientY: y, preventDefault() {}});
handlers.pointerdown(event(400, 300));
for (const [x, y, expected] of [[480,300,1], [320,300,-1], [400,220,1], [400,380,-1], [480,220,2], [320,380,-2], [400,300,0]]) {
  handlers.pointermove(event(x, y));
  assert.equal(bent(), expected);
}
handlers.pointerup(event(400, 300));
assert.equal(bus.held.size, 0); assert.equal(touch.pointers, 0);
handlers.pointermove(event(480, 300));
assert.equal(bent(), 0, 'released pointers cannot bend notes');
handlers.pointerdown(event(400, 300));
handlers.pointercancel(event(400, 300));
assert.equal(bus.held.size, 0); assert.equal(touch.pointers, 0);
console.log('PASS pitch limits, tuning offsets, smoothing, delayed samples, independent voices, all drag directions, return to origin and release/cancel');
