import assert from 'node:assert/strict';
import {lightingSequence, openingGain} from '../scenes/halation/sequence.js';

// The host provides a fresh live seed and a repeatable film seed. Exercise
// long playback, including the seam between adjacent shuffled sets.
const orders = new Set();
for (let seed = 1; seed <= 24; seed++) {
  const show = lightingSequence(seed * 31667), film = lightingSequence(seed * 31667);
  const order = [];
  let prev;
  for (let i = 0; i < 3000; i++) {
    const w = show(i / 10, 'shuffle');
    if (i % 29 === 0) assert.deepEqual(w, film(i / 10, 'shuffle'), 'the same cue regardless of frame cadence');
    const weights = [1 - w.reduce((a, b) => a + b, 0), ...w];
    assert(weights.every(x => x >= -1e-6 && x <= 1));
    if (prev) assert(weights.every((x, j) => Math.abs(x - prev[j]) < .057));
    prev = weights;
    const light = weights.indexOf(1);
    if (light >= 0 && light !== order.at(-1)) order.push(light);
  }
  assert(order.length >= 25);
  for (let k = 0; k < 25; k += 5) assert.equal(new Set(order.slice(k, k + 5)).size, 5);
  orders.add(order.join());
}
assert.equal(orders.size, 24);
const show = lightingSequence(1925);
for (const [i, light] of ['foil', 'rays', 'prism', 'silver', 'spray'].entries()) {
  const mix = show(0, light);
  assert.deepEqual(mix, [1, 2, 3, 4].map(n => Number(n === i)));
  assert.deepEqual(show(15, light), mix);
  assert(openingGain(0, 1, mix) < openingGain(0, 0, mix), 'trim peaks more than the lingering light');
  assert(openingGain(.33, 1, mix) > .5);
  const gains = Array.from({length: 480}, (_, f) => openingGain(f / 60, 1, mix));
  assert(gains.every((v, j) => j === 0 || (v >= gains[j - 1] && v - gains[j - 1] < .005)));
  for (const t of [6.5, 8, 30, 60, 120]) assert.equal(openingGain(t, 1, mix), 1);
}
assert.deepEqual(show(0, 'all'), show(60, 'all'));
assert.deepEqual(show(12, 'all'), show(0, 'rays'));
assert.deepEqual(show(18, 'all'), show(0, 'prism'));
assert.deepEqual(show(25, 'all'), show(0, 'silver'));
assert.deepEqual(show(45, 'all'), show(0, 'spray'));
console.log('PASS Halation shuffle, transitions, held lights, original timeline and opening exposure');
