// Exercise the same synchronous choice notification as a panel page change.
const assert = require('node:assert/strict');
const {frameEase} = require('../src/ui/frame-motion.js');
const {selector} = require('../src/ui/kit.js');
const {toast, dismiss} = require('../src/ui/notify.js');
const {document, El} = require('./lib/fake-dom.cjs')();
let reduced = false;
Object.assign(globalThis, {document, window: globalThis, addEventListener() {},
  getComputedStyle: () => ({borderRadius: '4px'}), matchMedia: () => ({matches: reduced})});
Object.assign(El.prototype, {offsetWidth: 48, offsetHeight: 20, offsetTop: 0, offsetLeft: 0});
Object.getPrototypeOf(document.body.style).removeProperty = function(k) { delete this[k]; };
let page = 0;
const pages = selector({label: 'Page', options: [{label: 'Play', value: 0}, {label: 'Backing', value: 1}],
  value: () => page, choose(v) { page = v; pages.sync(); }});
const [a, b, plate] = pages.el.children;
b.offsetLeft = 48;
const transitions = [];
Object.defineProperty(plate.style, 'transition', {get: () => '', set: value => transitions.push(value)});
b.click(); a.click(); b.click();
assert.equal(plate.style.left, '48px');
assert.equal(b.getAttribute('aria-checked'), 'true');
assert.deepEqual(transitions, [], 'reentrant sync never cancels the glide');
for (let step = 0; step <= 100; step++) {
  const u = step / 100, t = 1 - u;
  const x = 3*t*t*u*.22 + 3*t*u*u*.22 + u**3;
  const y = 3*t*t*u*.75 + 3*t*u*u + u**3;
  assert.ok(Math.abs(frameEase(x) - y) < 1e-6);
}
console.log('PASS selector reversals and painted lane easing');
let times = 0;
const offer = () => toast('Removed', {hold: true, key: 'track', action: {label: 'Undo', run() { times++; }}});
offer();
const undo = document.body.querySelector('.note-toast-key'), old = undo.parent;
dismiss('track');
assert.equal(old.inert, true);
undo.click();
assert.equal(times, 0);
reduced = true;
offer();
const fresh = document.body.querySelectorAll('.note-toast-key').at(-1);
const next = fresh.parent;
fresh.click(); fresh.click();
assert.equal(times, 1);
assert.ok(!document.body.contains(next));
console.log('PASS dismissed Undo is inert and reduced-motion Undo disappears immediately');
