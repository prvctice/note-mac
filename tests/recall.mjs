// Tests the real Recall sheet and command ordering without a window or MIDI device.
// Run after npm run build:ts with node tests/recall.mjs.
import assert from 'node:assert/strict';
import fakeDom from './lib/fake-dom.cjs';
import {nodeDesktop} from './lib/node-desktop.mjs';

const commands = [], messages = [];
let next = 0, track = 1, save, deferOpen, opening;
const desk = await nodeDesktop({answer: {desktop_command({message}) {
  if (message.type !== 'recall') { commands.push(message); return; }
  const a = message.action;
  commands.push(a);
  if (a.kind === 'midi') return new Promise(resolve => { save = resolve; });
  if (a.kind === 'open' && deferOpen) return new Promise(resolve => { opening = resolve; });
  if (['open', 'select', 'keep'].includes(a.kind))
    return {token: a.token ?? ++next, track, at: 0, instrument: 'Piano', seconds: 2, count: 2,
      marks: [[0, 1, 60], [1, 2, 64]], range: a.range || 'fifteen'};
  return null;
}}});
const {document, El, find, findAll, text} = fakeDom();
globalThis.document = document;
globalThis.matchMedia = () => ({matches: true});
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
await click('Listen');
await click('Stop');
assert.equal(commands.at(-1).kind, 'stop');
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

