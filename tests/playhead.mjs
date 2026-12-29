// The drawn playhead (src/desktop/playhead.ts), in Node (needs the TypeScript build: npm run build:ts): an engine with
// a 30 ms output delay and a clock that drifts against the page's, read over two lanes as the app reads them (the
// heard clock about every 25 ms, the position about every 100 ms, both late and bunched at times), drawn at 60 frames
// a second. "Before" is the last position as received, which is what was drawn until the playhead had its own clock.
//   node tests/playhead.mjs
import assert from 'node:assert/strict';
import {createPlayhead} from '../src/desktop/playhead.js';

const LATENCY = .03, DRIFT = 2e-4, ORIGIN = 5000;
let seed = 1;
const random = () => (seed = seed * 48271 % 2147483647) / 2147483647;
/** Renderer seconds at page time `ms`. */
const engineAt = ms => (ms - ORIGIN) / 1000 * (1 + DRIFT);
const mod = (x, n) => ((x % n) + n) % n;

/** The engine: stretches of steady motion, each {from: page ms, beat, tempo, rest}; a cycle of `len` beats (0: none). */
function transport(changes, len) {
  const stretches = [];
  for (const c of changes) {
    const was = stretches.at(-1), T = engineAt(c.from);
    const beat = c.beat ?? (was ? was.rest ? was.beat : was.beat + (T - was.T) * was.rate : 0);
    stretches.push({T, beat, rate: (c.tempo ?? 120) / 60, rest: !!c.rest, seek: c.beat != null});
  }
  const of = T => { let s = stretches[0]; for (const x of stretches) if (x.T <= T) s = x; return s; };
  const wrap = b => len ? mod(b, len) : b;
  return {of, position: T => { const s = of(T); return wrap(s.rest ? s.beat : s.beat + (T - s.T) * s.rate); }};
}

/** Draw `seconds` of it. `stall`: [from, to] ms in which nothing is answered. */
function run({changes, len = 0, seconds = 8, state = 100, events = 25, stall}) {
  seed = 7;
  const engine = transport(changes, len), head = createPlayhead(), arrivals = [];
  const lane = (every, make) => {
    let sent = ORIGIN;
    while (sent < ORIGIN + seconds * 1000) {
      // Mostly a few ms there and back; one in twelve is held up, and the next ones then come close behind it.
      const rtt = random() < 1 / 12 ? 40 + random() * 80 : 1 + random() * 8, read = sent + rtt * random();
      if (!stall || sent < stall[0] || sent > stall[1]) arrivals.push({at: sent + rtt, apply: make(read, sent, sent + rtt)});
      sent += rtt + every;
    }
  };
  lane(events, (read, sent, received) => { const heard = engineAt(read) - LATENCY; return () => head.clock(heard, sent, received); });
  let received = 0;
  lane(state, read => {
    // Published at 60 a second: up to a frame old.
    const T = engineAt(read - random() * 16), s = engine.of(T), position = engine.position(T);
    return () => {
      received = position;
      head.anchor({position, at: s.rest ? 0 : T, rate: s.rest ? 0 : s.rate, lo: 0, len, end: Infinity});
    };
  });
  arrivals.sort((a, b) => a.at - b.at);
  const frames = [];
  for (let n = 0, now = ORIGIN + 500; now < ORIGIN + seconds * 1000; now = ORIGIN + 500 + ++n * 1000 / 60) {
    while (arrivals.length && arrivals[0].at <= now) arrivals.shift().apply();
    const T = engineAt(now) - LATENCY;
    frames.push({now, drawn: head.read(now), received, truth: engine.position(T), s: engine.of(T)});
  }
  return frames;
}

/** Worst frame-to-frame step error (ms of music) and the backward steps, away from seeks (`skip` ms around each). */
function measure(frames, key, {len = 0, changes, skip = 250}) {
  const seeks = changes.slice(1).filter(c => c.beat != null || c.tempo == null || c.rest != null).map(c => c.from);
  const near = now => seeks.some(at => now > at - 20 && now < at + skip);
  const turn = d => len ? mod(d + len / 2, len) - len / 2 : d;
  let worst = 0, off = 0, back = 0;
  for (let i = 1; i < frames.length; i++) {
    const a = frames[i - 1], b = frames[i];
    if (near(b.now) || b.s.rest) continue;
    const step = turn(b[key] - a[key]);
    worst = Math.max(worst, Math.abs(step - turn(b.truth - a.truth)) / b.s.rate * 1000);
    off = Math.max(off, Math.abs(turn(b[key] - b.truth)) / b.s.rate * 1000);
    if (step < -1e-9) back++;
  }
  return {worst, off, back};
}

const report = (name, o) => {
  const frames = run(o), before = measure(frames, 'received', o), after = measure(frames, 'drawn', o);
  console.log(`${name.padEnd(28)} step error ${before.worst.toFixed(1).padStart(6)} -> ${after.worst.toFixed(1).padStart(4)} ms,`
    + ` from what is heard ${before.off.toFixed(1).padStart(6)} -> ${after.off.toFixed(1).padStart(4)} ms`);
  return {frames, after};
};
const play = [{from: ORIGIN, beat: 0}];
for (const [name, o] of [
  ['state every 100 ms', {changes: play}],
  ['state every 25 ms', {changes: play, state: 25}],
  ['loop wrapping every 2 s', {changes: play, len: 4}],
  ['two minutes of drift', {changes: play, len: 8, seconds: 120}],
]) {
  const {after} = report(name, o);
  assert.ok(after.worst < 6, `${name}: ${after.worst} ms between frames`);
  assert.ok(after.off < 15, `${name}: ${after.off} ms from what is heard`);
  assert.equal(after.back, 0, `${name}: moved backwards`);
}

// A new tempo is heard before the page has the word (the frames until it arrives run at the old speed, which going
// down to 70 is the large step); the difference is then worked off, not stepped.
{
  const {after} = report('tempo 120 to 174 and to 70',
    {changes: [...play, {from: ORIGIN + 2500, tempo: 174}, {from: ORIGIN + 5000, tempo: 70}], len: 16});
  assert.ok(after.worst < 30, `tempo: ${after.worst} ms between frames`);
  assert.ok(after.off < 120, `tempo: ${after.off} ms from what is heard`);
  assert.equal(after.back, 0, 'tempo: moved backwards');
}

// A seek while playing, forward and back: there at once, and steady after it.
for (const [to, name] of [[24, 'seek forward'], [1, 'seek back']]) {
  const o = {changes: [...play, {from: ORIGIN + 4000, beat: to}]};
  const {frames, after} = report(name, o);
  assert.equal(after.back, 0);
  assert.ok(after.worst < 6 && after.off < 15, name);
  const landed = frames.find(f => Math.abs(f.drawn - f.truth) < .05 && f.now > ORIGIN + 4000 && f.truth >= to - .1);
  assert.ok(landed.now - (ORIGIN + 4000) < 250, `${name}: took ${landed.now - ORIGIN - 4000} ms`);
  assert.equal(frames.filter((f, i) => i && Math.abs(f.drawn - frames[i - 1].drawn) > .5).length, 1, `${name}: one jump`);
}

// Pause rests on the engine's exact position; play leaves from there without going back.
{
  const changes = [...play, {from: ORIGIN + 3000, rest: true}, {from: ORIGIN + 5000}];
  const frames = run({changes});
  for (const f of frames.filter(f => f.now > ORIGIN + 3400 && f.now < ORIGIN + 4900)) assert.equal(f.drawn, f.received, 'paused');
  const after = frames.filter(f => f.now > ORIGIN + 4900);
  assert.ok(after.every((f, i) => !i || f.drawn >= after[i - 1].drawn), 'resumed backwards');
}

// Nothing answering (a stall, a device change): it runs on a quarter second at most and waits, then carries on.
{
  const stall = [ORIGIN + 3000, ORIGIN + 5000], frames = run({changes: play, stall});
  const held = frames.filter(f => f.now > stall[0] + 500 && f.now < stall[1]);
  assert.ok(held.every(f => f.drawn === held[0].drawn), 'kept running with nothing to go on');
  assert.ok(held[0].drawn / 2 - engineAt(stall[0]) < .3, 'ran too far');
  assert.ok(frames.every((f, i) => !i || f.drawn >= frames[i - 1].drawn), 'went backwards');
  assert.ok(Math.abs(frames.at(-1).drawn - frames.at(-1).truth) < .05, 'did not catch up');
}

// The window hidden for a minute and shown again: the first frame after the next answers is right.
{
  const head = createPlayhead();
  head.clock(1, 1000, 1000); head.anchor({position: 2, at: 1, rate: 2, lo: 0, len: 0, end: Infinity});
  head.read(1000);
  assert.ok(head.read(61000) <= 2 + .25 * 2, 'stale: bounded');
  head.clock(61, 61000, 61000); head.anchor({position: 122, at: 61, rate: 2, lo: 0, len: 0, end: Infinity});
  assert.ok(Math.abs(head.read(61000) - 122) < 1e-9);
}
console.log('playhead: ok');
