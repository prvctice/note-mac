// Escape goes to what is in front (second state-machine pass A7): Home registers with the one layer stack
// (src/ui/layer.ts), so with notes selected in the Tracks band and Home open, Esc closes Home and leaves the selection.
// The band's Esc rule is stood in for by its exact test (transport-ui.ts: defaultPrevented, then "no open layer" before
// deselect), registered before Home as app.ts registers it. Headless, on the Rust layer controller.
//   node -r ./tests/lib/rust-test-backend.cjs tests/home-escape.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {createLayers} from '../src/ui/layer.js';
import {connectHome} from '../src/ui/home/home.js';

const listeners = [];
const node = () => ({hidden: true, style: {}, offsetWidth: 0, offsetHeight: 0, contains: () => false, querySelector: () => null, focus() {}});
const document = {
  addEventListener(type, fn, capture) { listeners.push({type, fn, capture: !!capture}); },
  removeEventListener() {},
  body: {append() {}, focus() {}, classList: {add() {}, remove() {}}},
  activeElement: null, getElementById: () => null,
};
const window = {innerWidth: 1440, innerHeight: 868, location: {search: ''}, addEventListener() {}};
const key = k => {
  const e = {type: 'keydown', key: k, target: null, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, stopPropagation() {}};
  for (const l of listeners) if (l.type === 'keydown') l.fn(e);
  return e;
};
const flush = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };

const layers = createLayers({document, store: null});
// The Tracks band (created before Home in app.ts): Esc deselects when no layer is open and notes are selected.
let selected = 3;
document.addEventListener('keydown', event => {
  if (event.defaultPrevented) return;
  if (event.key === 'Escape' && !layers.layers().some(l => l.isOpen()) && selected) { selected = 0; event.preventDefault(); }
});
const home = connectHome({document, window, songs: null, bus: {subscribe() {}}, titleStrip: false,
  actions: {newSong() {}, songFile: null, guide() {}, help() {}, settings() {}, assistant() {}}, openSong() {}, library() {},
  layer: spec => layers.register(spec),
  plate: () => ({el: node(), size: null, updates: node(), showUpdates() {}, mark: {greet() {}, stop() {}}, songs: {render() {}}})});

home.open(); await flush();
assert.equal(home.isOpen, true);
const stack = layers.layers().map(l => l.id);
const e = key('Escape'); await flush();
assert.equal(selected, 3, 'Esc leaves the notes selected behind Home (A7)');
assert.equal(home.isOpen, false, 'and closes Home, the thing in front');
assert.deepEqual(stack, ['home'], 'Home is in the layer stack while open');
assert.ok(e.defaultPrevented);
assert.deepEqual(layers.layers(), [], 'closed: out of the stack');
// Home closed: the band's Esc is the band's again.
key('Escape'); assert.equal(selected, 0, 'with nothing in front Esc deselects');
console.log('ok Esc closes Home before the band deselects behind it; closed, Esc is the band\'s again');
layers.dispose?.();
