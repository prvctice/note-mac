// The split view's one state (src/ui/side-panel.ts), without a DOM: {docked: {panel, width} | null, floating: [ids]}.
// Registration and restore, open/close/toggle, the width's share and its clamp (narrow windows), pop out and put back
// through the native windows, the floating windows' close, their bounds, one window per panel, swaps, pages, floats:
// false, the older stored form, and what is stored.
import assert from 'node:assert/strict';
import {createSidePanelModel, sideWidth, sideCovers, endedList, storedPlaces, SIDE_MIN_PANEL, SIDE_MIN_SCENE, SIDE_DEFAULT_SHARE} from '../src/ui/side-panel.js';
const CLOSED = {docked: null, floating: []};
const docked = (panel, width, floating = []) => ({docked: {panel, width}, floating});

const flush = () => new Promise(resolve => setTimeout(resolve, 0));
function store(initial = {}) {
  const items = {...initial}, writes = [];
  return {items, writes, read: id => items[id] ?? null, write(id, value) { items[id] = value; writes.push([id, value]); }};
}
function windows({fail = 0} = {}) {
  const calls = [];
  return {calls, fail,
    open(panel, title, bounds) { calls.push(['open', panel, title, bounds]); return this.fail-- > 0 ? Promise.reject(Error('no window')) : Promise.resolve(); },
    focus(panel) { calls.push(['focus', panel]); return Promise.resolve(); },
    close(panel, dock) { calls.push(['close', panel, dock]); return Promise.resolve(); },
    status() { return Promise.resolve({open: [], ended: null, bounds: {}}); }};
}
const panel = (id, title = 'Drums', more = {}) => ({id, title, mount() {}, unmount() {}, ...more});
let room = 1440 - 3 * 14; // the frame's inner width less the gutter at 1440
const model = (s, w = null) => createSidePanelModel({store: s, available: () => room, windows: w, warn() {}});

// ---- The width (DIRECTION.md, The frame's budget): by default 46 % of the room held to 620-760, the scene keeping 400
// (the panel 480); a dragged share within the same minimums; under 480 + 360 the panel covers the frame.
assert.deepEqual([SIDE_MIN_PANEL, SIDE_MIN_SCENE], [480, 400]);
assert.equal(sideWidth(null, 1398), Math.round(.46 * 1398), '46% at 1440 (643)');
assert.equal(sideWidth(null, 1280 - 42), 620, '1280: 46% is 569, held to 620');
assert.equal(sideWidth(null, 1728 - 42), 760, '1728: 46% is 776, held to 760');
assert.equal(sideWidth(null, 2560 - 42), 760, '2560: 760, the rest to the scene');
assert.equal(sideWidth(null, 960 - 42), 960 - 42 - SIDE_MIN_SCENE, '960 (the desktop minimum): the room less a 400 scene (518)');
assert.equal(sideWidth(null, 850), SIDE_MIN_PANEL, 'less room than 480 + 400: the panel keeps 480');
assert.equal(sideWidth(.1, 1398), SIDE_MIN_PANEL, 'a dragged share: the panel keeps its minimum');
assert.equal(sideWidth(.95, 1398), 1398 - SIDE_MIN_SCENE, 'a dragged share: the scene keeps its minimum');
assert.equal(sideWidth(.4, 1398), Math.round(.4 * 1398), 'a dragged share is honoured between them');
assert.equal(sideWidth(NaN, 1398), sideWidth(null, 1398), 'a bad share is the default');
assert.ok(!sideCovers(960 - 42) && sideCovers(800 - 42) && sideCovers(390 - 42), 'the desktop never covers; 800 and phones cover');
console.log('ok width: 46% held to 620-760 by default, 480 and 400 kept, a dragged share honoured, cover under 840 of room');

// ---- Docked: open, close, toggle, width, persistence, restore.
{
  const s = store(), m = model(s), seen = [];
  m.subscribe((next, prev) => seen.push((prev.docked?.panel || '-') + '>' + (next.docked?.panel || '-')));
  assert.deepEqual(m.state, CLOSED);
  assert.equal(m.open('drums'), false, 'an unregistered panel does not open');
  const off = m.register(panel('drums'));
  assert.throws(() => m.register(panel('drums')), /already registered/);
  assert.equal(m.canFloat, false, 'no windows: panels only dock');
  assert.equal(m.open('drums'), true);
  assert.deepEqual(m.state, docked('drums', Math.round(.46 * room)), 'the default at 1440 (643)');
  assert.equal(m.shows('drums'), 'docked');
  assert.deepEqual(JSON.parse(s.items.sidePanel), {docked: 'drums', floating: []}, 'stored');
  assert.equal(m.open('drums'), true); assert.equal(seen.length, 1, 'opening it again changes nothing');
  m.setWidth(2000); assert.equal(m.state.docked.width, room - SIDE_MIN_SCENE, 'clamped: the scene keeps 400');
  assert.equal(s.items.sidePanelWidth, undefined, 'a drag in progress is not stored');
  m.setWidth(100, true); assert.equal(m.state.docked.width, SIDE_MIN_PANEL, 'clamped: the panel keeps 480');
  assert.equal(+s.items.sidePanelWidth, +(SIDE_MIN_PANEL / room).toFixed(4), 'the share is stored when the drag ends');
  m.setWidth(700, true);
  room = 1000; m.relayout(); assert.equal(m.state.docked.width, Math.round(700 / 1398 * 1000), 'a narrower window keeps the share');
  room = 1398; m.relayout();
  assert.equal(m.popOut(), false, 'no windows: no pop out');
  assert.equal(m.toggle('drums'), true); assert.deepEqual(m.state, CLOSED, 'the rail button closes it');
  assert.equal(s.items.sidePanel, '', 'stored closed');
  assert.equal(m.toggle('drums'), true); assert.equal(m.shows('drums'), 'docked', 'and docks it again');
  // A new page (a reload) brings it back once the panel registers, at the stored width, quietly.
  const s2 = store({...s.items}), m2 = model(s2);
  m2.register(panel('drums'));
  assert.deepEqual(m2.state, docked('drums', 700));
  assert.deepEqual(s2.writes, [], 'restoring writes nothing');
  // Unregistering the panel that shows closes it.
  off(); assert.deepEqual(m.state, CLOSED);
  console.log('ok docked: open, close, toggle, the width\'s clamp and share, stored and restored');
}

// ---- Floating: pop out, the rail button focuses the window, put back, its close, one window, bounds, failures.
{
  const s = store(), w = windows(), m = model(s, w);
  m.register(panel('drums')); m.register(panel('settings', 'Settings'));
  assert.equal(m.canFloat, true);
  m.open('drums');
  assert.equal(m.popOut(), true);
  assert.deepEqual(m.state, {docked: null, floating: ['drums']}, 'floating: the main window keeps no width for it');
  assert.equal(m.shows('drums'), 'floating');
  assert.deepEqual(w.calls.at(-1), ['open', 'drums', 'Drums', null], 'its window opens (no bounds yet: centred)');
  assert.deepEqual(JSON.parse(s.items.sidePanel), {docked: null, floating: ['drums']});
  assert.equal(m.popOut(), false, 'already floating');
  // The rail button and ⌘B focus the window; they never open a second copy.
  assert.equal(m.toggle('drums'), true); assert.deepEqual(w.calls.at(-1), ['focus', 'drums']);
  assert.equal(m.open('drums'), true); assert.deepEqual(w.calls.at(-1), ['focus', 'drums']);
  assert.equal(m.shows('drums'), 'floating');
  assert.equal(w.calls.filter(c => c[0] === 'open').length, 1, 'one window');
  // The window moved: remembered and stored.
  m.remember('drums', {x: 40, y: 50, width: 700, height: 800});
  assert.deepEqual(JSON.parse(s.items.sidePanelWindow), {drums: {x: 40, y: 50, width: 700, height: 800}});
  // Another panel's ending is not this one's.
  assert.equal(m.windowEnded({panel: 'settings', outcome: 'closed', bounds: null}), false);
  // Its Put back (reported by the native side): docked again, at the stored width.
  assert.equal(m.windowEnded({panel: 'drums', outcome: 'dock', bounds: {x: 60, y: 70, width: 720, height: 760}}), true);
  assert.equal(m.shows('drums'), 'docked');
  assert.deepEqual(m.bounds('drums'), {x: 60, y: 70, width: 720, height: 760}, 'the bounds it ended with');
  // Popped out again: where it was.
  m.popOut(); assert.deepEqual(w.calls.at(-1), ['open', 'drums', 'Drums', {x: 60, y: 70, width: 720, height: 760}]);
  // Its window closed by its owner: the panel closes (and opens docked next time).
  assert.equal(m.windowEnded({panel: 'drums', outcome: 'closed', bounds: null}), true);
  assert.deepEqual(m.state, CLOSED); assert.equal(s.items.sidePanel, '');
  m.toggle('drums'); assert.equal(m.shows('drums'), 'docked', 'next time it opens docked');
  // Put back from the main window: its window closes as a dock.
  m.popOut(); assert.equal(m.putBack(), true); assert.equal(m.shows('drums'), 'docked'); assert.deepEqual(w.calls.at(-1), ['close', 'drums', true]);
  // Closing a floating panel from the main window closes its window too.
  m.popOut(); m.close(); assert.deepEqual(w.calls.at(-1), ['close', 'drums', false]); assert.deepEqual(m.state, CLOSED);
  // Opening another panel while one floats: the floating one keeps its window; the new one docks beside it.
  m.open('drums'); m.popOut(); const opens = w.calls.length; m.open('settings');
  assert.equal(w.calls.length, opens, 'the floating window is left alone');
  assert.deepEqual(m.state, docked('settings', m.state.docked.width, ['drums']));
  assert.deepEqual(JSON.parse(s.items.sidePanel), {docked: 'settings', floating: ['drums']}, 'both stored');
  // Putting the floating one back docks it and closes what was docked.
  assert.equal(m.putBack('drums'), true); assert.deepEqual(m.state, docked('drums', m.state.docked.width));
  assert.equal(m.shows('settings'), null, 'the docked one closed');
  // A window that cannot open leaves the panel docked.
  w.fail = 1; m.popOut(); assert.equal(m.shows('drums'), 'floating'); await flush(); await flush();
  assert.equal(m.shows('drums'), 'docked', 'back to docked when the window could not open');
  console.log('ok floating: pop out, focus not a copy, put back (closing what was docked), its close, bounds, one docked beside floating ones, failure');

  // A new page restores the floating panel: its window opens again where it was.
  m.open('drums'); m.popOut(); m.remember('drums', {x: 10, y: 20, width: 640, height: 700});
  const w2 = windows(), m2 = model(store({...s.items}), w2);
  m2.register(panel('drums'));
  assert.deepEqual(m2.state, {docked: null, floating: ['drums']});
  assert.deepEqual(w2.calls, [['open', 'drums', 'Drums', {x: 10, y: 20, width: 640, height: 700}]]);
  // Without windows (the website), a stored floating panel docks.
  const m3 = model(store({...s.items}), null); m3.register(panel('drums'));
  assert.equal(m3.shows('drums'), 'docked');
  // Bad stored values are ignored.
  const m4 = model(store({sidePanel: '{nope', sidePanelWidth: '7', sidePanelWindow: '{"drums":{"x":1,"y":2,"width":3,"height":4}}'}), w2);
  m4.register(panel('drums')); assert.deepEqual(m4.state, CLOSED); assert.equal(m4.share, null, 'no dragged width: the default'); assert.equal(m4.bounds('drums'), null);
  console.log('ok restore: a floating panel reopens where it was; docked without windows; bad values ignored');
}

// ---- Many panels: swaps, two floating and one docked, the windows' ends as one or a list, pages, floats: false, the
// older stored form.
{
  const s = store(), w = windows(), m = model(s, w);
  for (const id of ['drums', 'settings', 'help', 'play']) m.register(panel(id, id, id === 'settings' ? {pages: [{id: 'audio', title: 'Audio'}, {id: 'midi', title: 'MIDI'}]} : id === 'play' ? {floats: false} : {}));
  m.open('drums'); m.open('settings');
  assert.deepEqual([m.shows('drums'), m.shows('settings')], [null, 'docked'], 'opening another swaps it in');
  m.popOut(); m.open('help'); m.popOut(); m.open('drums');
  assert.deepEqual(m.state, docked('drums', m.state.docked.width, ['settings', 'help']), 'two floating and one docked');
  assert.deepEqual(w.calls.filter(c => c[0] === 'open').map(c => c[1]), ['settings', 'help']);
  // A panel that does not float: no pop out.
  m.open('play'); assert.equal(m.popOut(), false); assert.equal(m.popOut('play'), false); assert.equal(m.shows('play'), 'docked');
  // Pages: the first by default, chosen and remembered, followed; an unknown page refused.
  const heard = []; m.onPage((id, p) => heard.push(id + ':' + p));
  assert.equal(m.page('settings'), 'audio'); assert.equal(m.page('drums'), null, 'no pages: null');
  assert.equal(m.setPage('settings', 'midi'), true); assert.equal(m.setPage('settings', 'nope'), false);
  assert.deepEqual(heard, ['settings:midi']); assert.deepEqual(JSON.parse(s.items.sidePanelPages), {settings: 'midi'});
  m.close('help'); m.close('settings'); m.open('settings', {page: 'audio'}); assert.equal(m.page('settings'), 'audio', 'open at a page');
  // The windows' ends, one report or a list.
  assert.deepEqual(endedList({ended: null}), []);
  assert.deepEqual(endedList({ended: {panel: 'a', outcome: 'closed', bounds: null}}).map(e => e.panel), ['a']);
  assert.deepEqual(endedList({ended: [{panel: 'a', outcome: 'closed', bounds: null}, {panel: 'b', outcome: 'dock', bounds: null}]}).map(e => e.panel), ['a', 'b']);
  // A new page restores what showed: one docked, two floating (their windows open again).
  m.popOut('settings'); m.open('help'); m.popOut(); m.open('drums');
  const w2 = windows(), m2 = model(store({...s.items}), w2);
  for (const id of ['drums', 'settings', 'help']) m2.register(panel(id, id, id === 'settings' ? {pages: [{id: 'audio', title: 'Audio'}, {id: 'midi', title: 'MIDI'}]} : {}));
  assert.deepEqual(m2.state, docked('drums', m2.state.docked.width, ['settings', 'help']));
  assert.equal(m2.page('settings'), 'audio', 'and its page');
  // The older stored form is read.
  assert.deepEqual(storedPlaces('{"kind":"docked","panel":"drums"}'), {docked: 'drums', floating: []});
  assert.deepEqual(storedPlaces('{"kind":"floating","panel":"drums"}'), {docked: null, floating: ['drums']});
  const m3 = model(store({sidePanel: '{"kind":"docked","panel":"drums"}'})); m3.register(panel('drums'));
  assert.equal(m3.shows('drums'), 'docked', 'an older store docks it');
  // close() without an id closes everything.
  assert.equal(m.close(), true); assert.deepEqual(m.state, CLOSED);
  console.log('ok many panels: swaps, two floating beside one docked, floats: false, pages, the ends as one or a list, restore, the older form');
}
console.log('PASS side panel state: one docked and any floating, one owner, stored');
