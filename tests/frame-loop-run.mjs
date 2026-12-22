// The main loop's run state (src/core/frame-loop.ts, docs/architecture.md, "State and phases"): stopped, running {token}
// or held, owned by the loop. Exactly one chain of animation-frame callbacks runs while it runs; a callback from an
// earlier chain (one asked for before a hold) does nothing; start() while running is a no-op; a film holds the loop and
// releases it. Before: a film that ended between its cover and its first real wait (the export cancelled during the
// cover, the presentation refusing, "No visual is showing") restarted the loop while the live loop's last callback was
// still queued, and both chains ran from then on: two scene frames every refresh on a 60 Hz screen until reload.
// The real film stage (src/core/film.ts) and frame loop, wired as main.ts wires them, on a fake rAF and a fake DOM.
// Pure Node.
//   node tests/frame-loop-run.mjs
import assert from 'node:assert/strict';
import {createFrameLoop} from '../src/core/frame-loop.js';
import {createFilmStage} from '../src/core/film.js';

// A browser's animation frames: callbacks asked for before a refresh run at it, in order.
let queue = [], t = 0;
globalThis.requestAnimationFrame = f => { queue.push(f); return queue.length; };
const refresh = () => { t += 1000 / 60; const run = queue; queue = []; for (const f of run) f(t); };
// The bits of the DOM the film's cover uses.
const el = () => ({id: '', style: {cssText: ''}, width: 0, height: 0, setAttribute() {}, remove() {}, getContext: () => ({fillRect() {}, drawImage() {}}),
  getBoundingClientRect: () => ({left: 0, top: 0, width: 0, height: 0})});
globalThis.document = {createElement: el, body: {append() {}}};
globalThis.getComputedStyle = () => ({clipPath: 'none'});
globalThis.innerWidth = 1440; globalThis.innerHeight = 900;
globalThis.window = globalThis;

let film = null, frameLoop = null, sceneFrames = 0;
const presentation = {fail: true, begin() { if (this.fail) throw Error('The scenes could not be handed to the film.'); }, feed() {}, end() {}};
film = createFilmStage({frameLoop: () => frameLoop, sceneHost: {drawing: () => ({id: 'a'}), active: () => ({id: 'a', label: 'A'}), sync() {}, dispose() {}, loaded: () => null},
  settings: () => ({ground: 'a'}), canvasOf: () => null, presentation: () => presentation, holdQuality() {}, background: () => '#000'});
// main.ts's options (src/core/main.ts createFrameLoop).
frameLoop = createFrameLoop({
  requestFrame: callback => { if (!film.active) requestAnimationFrame(callback); },
  halted: () => film.active && !film.driving,
  before() {}, resize() {}, expression() {}, scene: () => { sceneFrames++; }, stats() {}, after: () => film.afterFrame(),
});
frameLoop.start();
for (let i = 0; i < 10; i++) refresh();
const perRefresh = () => { sceneFrames = 0; for (let i = 0; i < 10; i++) refresh(); return sceneFrames / 10; };
assert.equal(perRefresh(), 1, 'one scene frame a refresh at 60 Hz');

// A film that fails right after its cover (here: the presentation refuses): the loop must be one chain after it.
const ran = film.run({width: 1920, height: 1080, fps: 30, frames: 2, events: []}, {draw() {}, async next() {}});
refresh(); // the live frame the still is taken from
await assert.rejects(ran, /handed to the film/);
assert.equal(film.active, false);
refresh(); // a restarted loop's first callback measures the refresh (it draws from the next)
assert.equal(frameLoop.run.phase, 'running');
assert.equal(perRefresh(), 1, 'after a film that failed at once, still one scene frame a refresh (not two chains)');

// start() while running is a no-op.
frameLoop.start(); refresh();
assert.equal(perRefresh(), 1, 'a second start() does not start a second chain');
// The run state's transitions: hold stops the chain (a callback asked for before it does nothing), release restarts it.
frameLoop.hold(); assert.equal(frameLoop.run.phase, 'held');
assert.equal(perRefresh(), 0, 'held: no live frame');
frameLoop.release(); refresh(); assert.equal(perRefresh(), 1, 'released: one chain again');
const token = frameLoop.run.token; frameLoop.release(); assert.equal(frameLoop.run.token, token, 'release while running changes nothing');
console.log('PASS the main loop runs one chain: a film that fails at once, or a second start(), never doubles it');
