// The one panel system (src/ui/layer.ts): the stack, Esc, exclusivity, a press outside, and session.panel.
const assert = require('node:assert/strict');
const {createLayers} = require('../src/ui/layer.js');
const {createStore} = require('../src/core/store.js');

const listeners = {};
const document = {addEventListener(type, fn, capture) { (listeners[type + (capture ? '!' : '')] ||= []).push(fn); }};
const fire = (type, event, capture = false) => { for (const fn of listeners[type + (capture ? '!' : '')] || []) fn(event); return event; };
const key = k => fire('keydown', {key: k, defaultPrevented: false, stopped: false, preventDefault() { this.defaultPrevented = true; }, stopPropagation() { this.stopped = true; }});
const queue = []; const flush = () => { while (queue.length) queue.shift()(); };
const store = createStore({schedule: fn => fn()});
const layers = createLayers({document, store, queue: fn => queue.push(fn)});

try {
// A surface: opens and closes itself, then says so.
function surface(id, {exclusive, escape, panel, inside} = {}) {
  const s = {id, open: false, closes: []};
  s.layer = layers.register({id, isOpen: () => s.open, close: back => { s.closes.push(back); s.open = false; s.layer.changed(); }, exclusive, escape, panel: panel && (() => panel), inside});
  s.show = () => { s.open = true; s.layer.changed(); };
  s.hide = () => { s.open = false; s.layer.changed(); };
  return s;
}
const sound = surface('sound', {panel: 'sound'}), record = surface('record', {panel: 'record', inside: t => t === 'record' || t === 'rec-cap'});
const tray = surface('tray', {panel: 'tray', inside: t => t === 'tray'}), menu = surface('menu', {exclusive: false, inside: t => t === 'menu'});
const about = surface('about', {exclusive: false, escape: false, panel: 'about'});

// Opening is noticed in a microtask, as the observers it replaces were; session.panel names the one in front.
sound.show(); assert.equal(store.get().session.panel, null, 'not before the microtask'); flush();
assert.deepEqual(layers.layers().map(l => l.id), ['sound']); assert.equal(store.get().session.panel, 'sound'); assert.equal(layers.panel, 'sound');
// Exclusive: opening the record menu closes Sound quietly (close(false)).
record.show(); flush();
assert.deepEqual(sound.closes, [false]); assert.equal(sound.open, false); assert.deepEqual(layers.layers().map(l => l.id), ['record']); assert.equal(store.get().session.panel, 'record');
// Not exclusive: a band menu opens over it and Esc closes the nearest first, with close(true), then the next.
menu.show(); flush(); assert.deepEqual(layers.layers().map(l => l.id), ['record', 'menu']); assert.equal(store.get().session.panel, 'record', 'a menu names no panel');
let e = key('Escape'); flush();
assert.ok(e.defaultPrevented && e.stopped); assert.deepEqual(menu.closes, [true]); assert.equal(record.open, true);
e = key('Escape'); flush(); assert.deepEqual(record.closes, [true]); assert.equal(store.get().session.panel, null);
e = key('Escape'); assert.ok(!e.defaultPrevented, 'nothing open: Esc goes on to the instrument');
// Esc that something inside a layer already handled is left alone.
tray.show(); flush(); e = fire('keydown', {key: 'Escape', defaultPrevented: true, preventDefault() {}, stopPropagation() {}}); assert.equal(tray.open, true);
// About: in front while up (session.panel 'about'), closes nothing, and Esc is its own (a modal dialog).
about.show(); flush(); assert.equal(store.get().session.panel, 'about'); assert.equal(tray.open, true);
e = key('Escape'); flush(); assert.deepEqual(tray.closes, [true], 'Esc skips About (its dialog handles it) and closes the tray');
about.hide(); flush(); assert.equal(store.get().session.panel, null);
// A press outside closes what dismisses on one (inside() says what is in); a press inside, or on its opener, does not.
record.show(); menu.show(); flush();
fire('pointerdown', {target: 'rec-cap'}, true); assert.equal(record.open, true, 'its own cap keeps it'); assert.equal(menu.open, false, 'the press is outside the menu');
menu.show(); flush(); fire('pointerdown', {target: 'menu'}, true); assert.equal(menu.open, true, 'inside the menu'); assert.equal(record.open, false, 'outside the record menu');
record.show(); flush(); fire('pointerdown', {target: 'picture'}, true); flush(); assert.equal(record.open, false); assert.equal(menu.open, false); assert.deepEqual(record.closes.at(-1), false);
// A layer that closed without saying so leaves the stack at the next sync.
sound.show(); flush(); sound.open = false; layers.sync(); assert.deepEqual(layers.layers(), []); assert.equal(store.get().session.panel, null);
// The panel's name can change while it is open (the panel's group): changed() republishes.
let group = 'play'; const panel = layers.register({id: 'panel', isOpen: () => true, close() {}, panel: () => group}); flush();
assert.equal(store.get().session.panel, 'play'); group = 'mixer'; panel.changed(); flush(); assert.equal(store.get().session.panel, 'mixer');
console.log('PASS layers: microtask sync, exclusive closes quietly, Esc nearest first (About left to its dialog), outside presses, session.panel follows the panel in front');

} finally { layers.dispose?.(); }
