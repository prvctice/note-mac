// Tests the real Recall sheet and command ordering without a window or MIDI device.
// Run after npm run build:ts with node tests/recall.mjs.
import assert from 'node:assert/strict';
import fakeDom from './lib/fake-dom.cjs';
import {nodeDesktop} from './lib/node-desktop.mjs';

const commands = [], messages = [];
let next = 0, track = 1, save, deferOpen, opening, alternative = false, rejectTrim = false;
let selection, animation;
const view = () => ({token: next, track, at: 0, instrument: 'Piano', duration: 2, ...selection,
  seconds: selection.to - selection.from, count: selection.from >= 1 ? 1 : 2, alternative, marks: [[0, .5, 60], [1, 2, 64]]});
const desk = await nodeDesktop({answer: {desktop_command({message}) {
  if (message.type !== 'recall') { commands.push(message); return; }
  const a = message.action;
  commands.push(a);
  if (a.kind === 'midi') return new Promise(resolve => { save = resolve; });
  if (a.kind === 'open' && deferOpen) return new Promise(resolve => { opening = resolve; });
  if (a.kind === 'open') next++;
  if (a.kind === 'open' || a.kind === 'select') selection = {from: 0, to: 2, range: a.range || 'fifteen'};
  if (a.kind === 'trim') {
    if (rejectTrim) throw Error('No notes in this section.');
    selection = {...selection, from: a.from, to: a.to};
  }
  if (a.kind === 'listen') return {...view(), waitSeconds: .75};
  if (['open', 'select', 'keep', 'take', 'trim'].includes(a.kind)) return view();
  return null;
}}});
const {document, El, find, findAll, text} = fakeDom();
globalThis.document = document;
globalThis.matchMedia = () => ({matches: false});
El.prototype.setPointerCapture = () => {};
El.prototype.animate = (frames, timing) => { animation = {frames, timing}; };
document.createElementNS = (_, name) => document.createElement(name);
Object.getPrototypeOf(document.body.style).removeProperty = function(k) { delete this[k]; };
const append = El.prototype.append;
El.prototype.append = function(...kids) {
  for (const child of kids) {
    if (typeof child === 'string') this.textContent += child;
    else append.call(this, child);
  }
};
const {recallSheet} = await import('../src/ui/recall.js');
const make = () => recallSheet(s => messages.push(s), '⌘Z');
const sheet = make();
const button = (s, label) => findAll(s.el, 'button').find(b => text(b) === label);
const click = async label => { button(sheet, label).click(); await desk.settle(); };
await desk.settle();
assert.equal(find(sheet.el, '.recall-controls').hidden, false);
assert.match(find(sheet.el, 'path').getAttribute('d'), /^M/);
await click('3 min');
assert.deepEqual(commands.at(-1), {kind: 'select', range: 'threeMinutes', token: 1});
await click('1 min');
assert.equal(commands.at(-1).range, 'minute');
await click('15 sec');
assert.deepEqual(commands.at(-1), {kind: 'select', range: 'fifteen', token: 1});
const lane = find(sheet.el, '.recall-lane'), score = find(sheet.el, '.recall-score');
const start = find(lane, '.from'), end = find(lane, '.to');
lane.rect = {left: 40, width: 200};
const pointer = (kind, clientX, target = lane, pointerId = 1) =>
  score.fire('pointer' + kind, {clientX, target, pointerId, button: 0});
const count = commands.length;
pointer('down', 26, start);
pointer('move', 126);
assert.equal(start.getAttribute('aria-valuenow'), '1');
pointer('up', 126, start, 2);
pointer('cancel', 126);
assert.equal(start.getAttribute('aria-valuenow'), '0');
assert.equal(commands.length, count, 'no host traffic on drag, second pointer or cancellation');
pointer('down', 26, start);
pointer('up', 126);
await desk.settle();
assert.deepEqual(commands.at(-1), {kind: 'trim', token: 1, from: 1, to: 2});
assert.equal(text(find(sheet.el, '.recall-summary')), 'Piano · 1 note · 1.00 s');
end.fire('keydown', {key: 'ArrowLeft', shiftKey: true});
await desk.settle();
assert.deepEqual(commands.at(-1), {kind: 'trim', token: 1, from: 1, to: 1.5});
await click('Listen');
assert.deepEqual(animation, {frames: [{left: '50%', opacity: 1}, {left: '75%', opacity: 1}], timing: {duration: 500, delay: 750}});
assert.match(text(find(sheet.el, '.recall-status')), /Waiting/);
await click('Stop');
assert.equal(commands.at(-1).kind, 'stop');
start.fire('keydown', {key: 'ArrowLeft'});
await desk.settle();
assert.deepEqual(commands.at(-1), {kind: 'trim', token: 1, from: 0, to: 1.5}, 'expand past a rest to the previous note');
pointer('down', 220);
pointer('up', 60);
await desk.settle();
assert.deepEqual(commands.at(-1), {kind: 'trim', token: 1, from: .2, to: 1.8}, 'drag across the notes backwards');
rejectTrim = true;
start.fire('keydown', {key: 'ArrowRight'});
await desk.settle();
assert.equal(start.getAttribute('aria-valuenow'), '0.2', 'a rejected trim restores the accepted bounds');
assert.match(text(find(sheet.el, '.recall-status')), /No notes/);
rejectTrim = false;
await click('All notes');
assert.deepEqual(commands.at(-1), {kind: 'trim', token: 1, from: 0, to: 2});
assert.ok(button(sheet, 'All notes').disabled);
await click('Save MIDI…');
assert.equal(typeof save, 'function');
// The chooser can stay open without delaying a live key release.
await desk.client.desktopSend({type: 'off', midi: 60});
assert.equal(commands.at(-1).type, 'off');
save(null);
await desk.settle();
const keep = button(sheet, 'Keep on track 2');
keep.click(); keep.click();
await desk.settle();
assert.equal(commands.filter(c => c.kind === 'keep').length, 1);
assert.deepEqual(messages, ['Kept on track 2 · ⌘Z to undo']);
sheet.dispose();

alternative = true;
const take = make();
await desk.settle();
assert.match(text(find(take.el, '.recall-status')), /current take stays active/);
button(take, 'Keep as take on track 2').click();
await desk.settle();
assert.deepEqual(commands.at(-1), {kind: 'take', token: 2});
assert.equal(messages.at(-1), 'New take on track 2 · ⌘Z to undo');
take.dispose();
alternative = false;
track = null;
const full = make();
await desk.settle();
assert.equal(button(full, 'Keep').disabled, true);
assert.equal(button(full, 'Save MIDI…').disabled, false);
button(full, 'Forget').click();
assert.equal(commands.at(-1).kind, 'open');
button(full, 'Forget all?').click();
await desk.settle();
assert.equal(commands.at(-1).kind, 'forget');
full.dispose();

deferOpen = true;
const transient = make();
transient.dispose();
await desk.settle();
opening({token: 77});
await desk.settle();
assert.deepEqual(commands.at(-1), {kind: 'close', token: 77});
console.log('Recall controls, command ordering and cleanup passed.');

