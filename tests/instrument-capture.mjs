// The instrument capture as the main window follows it (src/desktop/make.ts; second state-machine pass A1): a capture
// is made once, on the edge from running to made, whatever the native side bumps afterwards (the instrument window
// opening or closing moves its revision). Headless: the real client on a fake bridge (tests/lib/node-desktop.mjs).
//   node tests/instrument-capture.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {nodeDesktop} from './lib/node-desktop.mjs';

const answer = {};
const desk = await nodeDesktop({answer});
const {desktopInstrumentCapture, captureCarrierOf, stepCapture} = await import('../src/desktop/make.js');
const feed = desktopInstrumentCapture();
const made = [], lines = [];
feed.onMade(id => made.push(id));
feed.onLine((line, working, kind) => lines.push([line, working, kind]));

let revision = 0;
const base = {working: false, line: '', instrument: null, name: '', step: null, started: null, outcome: null, made: null, window: false};
let c = {...base};
const put = async (change) => { c = {...c, ...change, revision: ++revision}; await desk.publish([{type: 'instrumentCapture', value: c}]); };
const begin = (started, name) => put({working: true, line: `Capturing ${name}…`, instrument: null, name, step: 'reading', started, outcome: null, made: null});
const endMade = (id, name) => put({working: false, step: null, line: `Captured · ${name}`, instrument: id, outcome: 'made', made: name});
const endFailed = line => put({working: false, step: null, line, instrument: null, outcome: 'failed', made: null});
const win = open => put({window: open});

// History: the first state this page sees, nothing running.
await put({});
assert.deepEqual([made, lines], [[], []], 'history says nothing');

// ---- A capture ends while its window is open (the normal case), then the person presses Done.
await begin(1000, 'Porch guitar');
assert.equal(desk.calls('desktop_panel').length, 1, 'the instrument window is asked to open');
await win(true);
await put({step: 'fitting'});
await endMade('user-1', 'Porch guitar');
assert.deepEqual(made, ['user-1'], 'made once, on the edge to made');
const said = lines.length;
await win(false);   // Done: the window closes, native bumps the revision with the instrument still set
assert.deepEqual(made, ['user-1'], 'closing the window does not select the captured instrument again (A1)');
assert.equal(lines.length, said, 'nor says "Captured" a second time');
// The carrier is published: an assistant or a test reads which capture this page handled and how.
assert.deepEqual(captureCarrierOf(), {kind: 'ended', started: 1000, outcome: 'made', said: false, selected: true});
console.log('ok a capture ended with its window open: made once; Done neither re-selects nor re-says');

// ---- A hint line after it (files over the window) is still said, and does not select anything.
await put({line: 'Drop to make an instrument from Take 2.wav', instrument: null});
assert.deepEqual(lines.at(-1), ['Drop to make an instrument from Take 2.wav', false, 'toast']);
assert.deepEqual(made, ['user-1']);
console.log('ok a later hint line is said and selects nothing');

// ---- A capture carried by the voice (its window closed while it runs): its running line, then its end once.
await begin(2000, 'Cello');
await win(true); await win(false);
assert.match(lines.at(-1)[0], /^Capturing Cello/, 'the voice carries it while its window is closed');
assert.equal(lines.at(-1)[1], true);
await endMade('user-2', 'Cello');
assert.deepEqual(made, ['user-1', 'user-2']);
assert.deepEqual(lines.at(-1), ['Captured · Cello', false, 'toast'], 'its end is said once');
const n = lines.length;
await win(true); await win(false);
assert.deepEqual(made, ['user-1', 'user-2'], 'a window opened and closed after the end changes nothing');
assert.equal(lines.length, n);
console.log('ok a carried capture: its line, its end once; later window moves change nothing');

// ---- A capture that ends before its window opened: the late window(true) is no second "made".
await begin(3000, 'Bells');
await endMade('user-3', 'Bells');
await win(true); await win(false);
assert.deepEqual(made, ['user-1', 'user-2', 'user-3'], 'made once even when the window opens after the end');
console.log('ok a capture ending before its window opened is made once');

// ---- A failed capture selects nothing; with its window closed its line is an alert, once.
await begin(4000, 'Noise');
await win(true); await win(false);
await endFailed('That recording has no notes to learn from.');
assert.deepEqual(lines.at(-1), ['That recording has no notes to learn from.', false, 'alert']);
assert.deepEqual(made.length, 3);
assert.deepEqual(captureCarrierOf(), {kind: 'ended', started: 4000, outcome: 'failed', said: true, selected: false});
console.log('ok a failed capture: an alert once, nothing selected');

// ---- The window cannot open: the voice carries the capture from the start.
answer.desktop_panel = () => { throw Error('no window'); };
await begin(5000, 'Harp');
await desk.settle();
assert.match(lines.at(-1)[0], /^Capturing Harp/, 'an instrument window that could not open: the voice carries it');
assert.deepEqual(captureCarrierOf(), {kind: 'running', started: 5000, window: 'failed'});
delete answer.desktop_panel;
console.log('ok a window that could not open: the voice carries the capture');

// ---- The transition alone: what may not happen.
{
  const cap = (more = {}) => ({...base, revision: 1, ...more});
  const madeCap = cap({started: 7, instrument: 'user-9', outcome: 'made', made: 'X', line: 'Captured · X', name: 'X'});
  const ended = {kind: 'ended', started: 7, outcome: 'made', said: false, selected: true};
  let r = stepCapture(ended, {kind: 'state', capture: madeCap, first: false}, {...madeCap, window: true}, '', madeCap);
  assert.deepEqual([r.made, r.line, r.carrier], [null, null, ended], 'ended → the same capture again: no second made, no line');
  r = stepCapture({kind: 'none'}, {kind: 'state', capture: madeCap, first: true}, madeCap, '', null);
  assert.deepEqual([r.made, r.line, r.carrier.kind], [null, null, 'none'], 'a capture made before this page loaded is history');
  const running = {kind: 'running', started: 8, window: 'seen'};
  r = stepCapture(running, {kind: 'openFailed', started: 7}, cap({working: true, started: 8, name: 'Y', step: 'reading', window: true}), '', null);
  assert.deepEqual(r.carrier, running, "an earlier capture's window failing does not make this one carried");
  r = stepCapture({kind: 'none'}, {kind: 'state', capture: madeCap, first: false}, cap({working: true, started: 9, name: 'Z', step: 'reading'}), '', null);
  assert.deepEqual([r.open, r.carrier], [true, {kind: 'running', started: 9, window: 'asked'}], 'none → running opens its window once');
  console.log('ok stepCapture refuses the illegal edges: ended→made again, history→made, another capture\'s failed window');
}
process.exit(0);
