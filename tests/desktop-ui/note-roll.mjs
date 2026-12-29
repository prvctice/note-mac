// One track's notes close up (src/ui/note-roll.ts, the roll mode of note-timeline.ts), headless: the real desktop page on
// the fake desktop host, muted headless Chrome. Trusted pointer and key events only.
//   node tests/desktop-ui/note-roll.mjs [--shots <dir>] [--only <text>]        (needs a build: node scripts/build-ts.mjs)
// Open and close by each route, add, move, resize, marquee, velocity on one and several, one undo a gesture, pitch
// scroll and row height, audition, playing, a track that goes, a short and a tall band, three window sizes, and a 5,000
// note part's frame times.
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, META = 4, ALT = 1, SHIFT = 8;
const arg = name => { const i = process.argv.indexOf(name); return i < 0 ? null : process.argv[i + 1]; };
const shots = arg('--shots'), only = arg('--only');
if (shots) mkdirSync(shots, {recursive: true});
const SLOW = +(process.env.NOTE_TEST_SLOW || 1);

const melody = [60, 64, 67, 72, 67, 64, 62, 65].map((midi, i) => ({id: i + 1, beat: 4 + i * 1.5, duration: 1, midi, velocity: .4 + i * .07}));
const chords = [];
for (let b = 0; b < 4; b++) for (const m of [48, 52, 55, 59, 64, 67]) chords.push({id: 100 + chords.length, beat: 16 + b * 2, duration: 1.8, midi: m + (b % 2) * 2, velocity: .5 + (m % 5) * .08});
const bass = [0, 1, 2, 3].map(i => ({id: 500 + i, beat: i * 4, duration: 3, midi: 40 + i, velocity: .7}));
const song = (layers, extra = {}) => ({version: 2, length: 32, muted: [false, false], soloed: [false, false], quantize: [0, 0],
  instruments: ['note-electric-piano', 'note-bells'], layers, ...extra});
const SONG = song([{track: 0, span: [4, 16], notes: melody}, {track: 0, span: [16, 24], notes: chords}, {track: 1, span: [0, 16], notes: bass}]);
// Drum-like: hits spread over five octaves.
const hits = [];
for (let i = 0; i < 64; i++) for (const m of [36, ...(i % 2 ? [38] : []), ...(i % 4 === 3 ? [96] : []), ...(i % 3 === 0 ? [70] : [])]) hits.push({id: 1000 + hits.length, beat: i / 2, duration: .2, midi: m, velocity: .35 + (i * 7 + m) % 60 / 100});
const WIDE = song([{track: 0, span: [0, 32], notes: hits}]);

let failed = 0;
async function run(name, size, fn) {
  if (only && !name.includes(only)) return;
  try {
    await withDesktopPage(async ({page, fake, errors}) => {
      const read = e => page.eval(e); const mouse = page.mouse; page.mouse = (...a) => mouse.apply(page, a).catch(e => { throw Error(e.message + ' ' + JSON.stringify(a) + ' ' + new Error().stack.split('\n').filter(l => l.includes('note-roll.mjs')).join(' ')); });
      await sleep(700);
      await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(700);
      const t = {page, fake, read, errors, ...arrangeKit(page)};
      t.load = async doc => {
        await fake.set({tempo: 100, loop: doc});
        await page.waitFor(`__vizi.looper.notes(false).length === ${doc.layers.reduce((n, l) => n + l.notes.length, 0)}`, {what: 'the song'});
        await sleep(400); await read(`__vizi.timeline.zoomFit(), true`); await sleep(500);
      };
      t.open = async (track = 0) => { await read(`__vizi.timeline.closeRoll(), true`); assert.equal(await read(`__vizi.timeline.openRoll(${track})`), true); await sleep(500); };
      t.track = () => read(`__vizi.timeline.rollTrack`);
      t.notes = () => read(`__vizi.looper.notes(false).map(n => ({id: n.id, track: n.track, beat: n.beat, duration: n.duration, midi: n.midi, velocity: n.velocity})).sort((a, b) => a.id - b.id)`);
      t.note = async id => (await t.notes()).find(n => n.id === id);
      t.rect = id => read(`(r => r && {x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top})(__vizi.timeline.noteRect(${id}))`);
      t.canvas = () => read(`(r => ({x: r.left, y: r.top, w: r.width, h: r.height}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
      t.selected = () => read(`(s => s.kind === 'notes' ? [...s.ids].sort((a, b) => a - b) : s.kind)(__vizi.timeline.selection())`);
      t.select = ids => read(`__vizi.timeline.select({kind: 'notes', ids: ${J(ids)}}), true`);
      t.stems = () => read(`__vizi.timeline.rollStems()`);
      t.stem = async id => (await t.stems()).find(s => s.id === id);
      t.undo = async () => { await page.key('z', META); await sleep(350); };
      t.wheel = async (x, y, deltaX, deltaY, modifiers = 0) => { await page.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x, y, deltaX, deltaY, modifiers}); await sleep(150); };
      t.shot = async file => {
        if (!shots) return;
        await sleep(300);
        const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
        writeFileSync(`${shots}/${file}.png`, Buffer.from(data, 'base64'));
      };
      await fn(t);
      assert.deepEqual(errors, [], 'page errors');
      const fatal = await read(`(o => o && getComputedStyle(o).display !== 'none' ? o.textContent : null)(document.getElementById('fatal-overlay'))`);
      assert.equal(fatal, null);
    }, size);
    console.log('ok', name);
  } catch (error) { failed++; console.log('FAIL', name, '\n  ', error.message, error.stack.split('\n').slice(1, 6).join(' | ')); }
}

const WIDEST = {width: 1440, height: 900};
const menuItem = async (page, text) => {
  const find = `[...document.querySelectorAll('[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"]')].find(e => e.textContent.startsWith(${J(text)}) && e.getBoundingClientRect().width)`;
  return page.eval(`(e => e ? (r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(e.getBoundingClientRect()) : null)(${find})`);
};

await run('open from the track menu and a part\'s menu, close by the Done key: the lanes as they were', WIDEST, async t => {
  const {page, read} = t;
  await t.load(SONG);
  await read(`__vizi.timeline.zoomBy(2.5), true`); await sleep(300);
  const c = await t.canvas();
  await t.wheel(c.x + 300, c.y + 80, 90, 0); await sleep(400);
  const part = (await t.parts());
  const layer = Object.values(part).find(p => p.track === 0).layer;
  await read(`__vizi.timeline.select({kind: 'region', layer: ${layer}}), true`); await sleep(300);
  const before = await read(`({view: {zoom: __vizi.timeline.zoom, scroll: __vizi.timeline.beatAt(0)}, sel: __vizi.timeline.selection()})`);
  await page.clickOn('.tracks-head[data-track="0"] .tracks-more'); await sleep(300);
  let item = await menuItem(page, 'Edit notes'); assert.ok(item, 'Edit notes in the track menu');
  await page.click(item.x, item.y); await sleep(600);
  assert.equal(await t.track(), 0);
  assert.equal(await read(`document.activeElement?.classList.contains('tracks-well')`), true, 'the canvas holds the keys');
  assert.equal(await read(`document.querySelector('.tracks-well').getAttribute('aria-label')`), 'Notes of Track 1');
  await page.clickOn('.roll-back'); await sleep(600);
  assert.equal(await t.track(), null);
  const after = await read(`({view: {zoom: __vizi.timeline.zoom, scroll: __vizi.timeline.beatAt(0)}, sel: __vizi.timeline.selection()})`);
  assert.ok(Math.abs(after.view.zoom - before.view.zoom) < 1e-6 && Math.abs(after.view.scroll - before.view.scroll) < 1e-6, 'zoom and scroll: ' + J([before.view, after.view]));
  assert.deepEqual(after.sel, before.sel, 'the selection');
  assert.equal(await read(`document.querySelector('.roll-column, .roll-back')`), null);
  // The right-click menu on the part.
  const p = (await t.parts())[layer];
  const x = Math.max(p.x0, c.x) + 30;
  await page.mouse('mouseMoved', x, p.y0 + 8); await page.mouse('mousePressed', x, p.y0 + 8, {button: 'right', buttons: 2}); await page.mouse('mouseReleased', x, p.y0 + 8, {button: 'right'}); await sleep(400);
  item = await menuItem(page, 'Edit notes'); assert.ok(item, 'Edit notes in the right-click menu');
  await page.click(item.x, item.y); await sleep(600);
  assert.equal(await t.track(), 0);
});

await run('Return opens a selected MIDI part, Esc lets go of the notes then closes; an audio track has no Edit notes', WIDEST, async t => {
  const {page, fake, read} = t;
  await t.load(SONG);
  const layer = Object.values(await t.parts()).find(p => p.track === 1).layer, p = (await t.parts())[layer];
  await page.click((p.x0 + p.x1) / 2, p.y0 + 8); await sleep(300);
  assert.equal(await read(`__vizi.timeline.selection().kind`), 'region');
  await page.key('Enter'); await sleep(600);
  assert.equal(await t.track(), 1, 'Return opened Track 2');
  await t.select([500]); await sleep(200);
  await page.key('Escape'); await sleep(200);
  assert.equal(await t.track(), 1); assert.equal(await t.selected(), null, 'the first Esc lets go of the note');
  await page.key('Escape'); await sleep(400);
  assert.equal(await t.track(), null, 'the next closes');
  // Without a part selected Return keeps its old job.
  await read(`__vizi.timeline.select(null), __vizi.looper.locate(8), true`); await sleep(200);
  await page.key('Enter'); await sleep(300);
  assert.equal(await t.track(), null); assert.equal(await read(`__vizi.looper.position`), 0, 'Return still goes to the start');
  // Audio.
  await fake.set({loop: {version: 3, length: 16, kinds: ['midi', 'audio'], muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-piano', 'note-piano'], layers: [{track: 0, span: [0, 8], notes: melody.slice(0, 2)}]}});
  await sleep(700);
  await page.clickOn('.tracks-head[data-track="1"] .tracks-more'); await sleep(300);
  assert.equal(await menuItem(page, 'Edit notes'), null, 'none on an audio track');
  await page.key('Escape'); await sleep(200);
  assert.equal(await read(`__vizi.timeline.openRoll(1)`), false);
});

await run('add, move in pitch and time, resize, marquee, delete and nudge, each one undo', WIDEST, async t => {
  const {page, drag} = t;
  await t.load(SONG); await t.open(0);
  const start = await t.notes();
  const row = (await t.rect(1)).height, c = await t.canvas();
  // Double-click an empty row: a note at that pitch. Note 1 is C4; three rows up from it.
  const r1 = await t.rect(1), r2 = await t.rect(2);
  const x = r2.x + r2.width / 2, y = r1.y + r1.height / 2 - 9 * await t.read(`__vizi.timeline.rows(0).height`);
  await page.click(x, y); await sleep(60);
  await page.mouse('mousePressed', x, y, {clickCount: 2}); await page.mouse('mouseReleased', x, y, {clickCount: 2}); await sleep(500);
  const added = (await t.notes()).filter(n => !start.some(o => o.id === n.id));
  assert.equal(added.length, 1, 'one note added: ' + J(added)); assert.equal(added[0].midi, 69, 'at the row\'s pitch'); assert.equal(added[0].track, 0);
  await t.undo(); assert.deepEqual(await t.notes(), start, 'one undo takes it away');
  const h = await t.read(`__vizi.timeline.rows(0).height`), ppb = ((await t.rect(2)).x - (await t.rect(1)).x) / 1.5;
  // Move: two rows up, a beat later.
  let r = await t.rect(1);
  await drag(r.x + r.width / 2, r.y + r.height / 2, ppb, -2 * h); await sleep(300);
  let n = await t.note(1);
  assert.equal(n.midi, 62, 'two rows up'); assert.ok(Math.abs(n.beat - 5) < .26, 'a beat later: ' + n.beat);
  await t.undo(); assert.deepEqual(await t.notes(), start);
  // Resize by the right edge.
  r = await t.rect(2);
  await drag(r.x + r.width - 2, r.y + r.height / 2, ppb, 0); await sleep(300);
  n = await t.note(2); assert.ok(n.duration > 1.6 && n.midi === 64 && Math.abs(n.beat - 5.5) < 1e-6, 'longer: ' + J(n));
  await t.undo(); assert.deepEqual(await t.notes(), start);
  // Marquee over the first three notes, then move them together and delete them.
  const [a, b] = [await t.rect(1), await t.rect(3)];
  await drag(a.x - 12, b.y - 10, b.x + b.width - a.x + 14, a.y + a.height + 4 - (b.y - 10));
  assert.deepEqual(await t.selected(), [1, 2, 3], 'the marquee');
  r = await t.rect(2);
  await drag(r.x + r.width / 2, r.y + r.height / 2, 0, h); await sleep(300);
  assert.deepEqual([(await t.note(1)).midi, (await t.note(2)).midi, (await t.note(3)).midi], [59, 63, 66], 'all a row down');
  await t.undo(); assert.deepEqual(await t.notes(), start);
  // Arrows nudge pitch and time.
  await t.select([1]); await page.key('ArrowUp'); await sleep(300); assert.equal((await t.note(1)).midi, 61);
  await page.key('ArrowUp', SHIFT); await sleep(300); assert.equal((await t.note(1)).midi, 73, 'an octave');
  const nudged = await t.rect(1); assert.ok(nudged && nudged.y >= c.y + 36 - 1, 'the nudged note stays in view: ' + J(nudged));
  await page.key('ArrowRight'); await sleep(300); assert.ok((await t.note(1)).beat > 4);
  await t.undo(); await t.undo(); await t.undo(); assert.deepEqual(await t.notes(), start);
  await t.select([1, 2]); await page.key('Backspace'); await sleep(400);
  assert.equal((await t.notes()).length, start.length - 2);
  await t.undo(); assert.deepEqual(await t.notes(), start);
  // ⌘A takes this track's notes only; Delete with nothing selected does nothing.
  await t.select([]); await page.key('Backspace'); await sleep(300); assert.deepEqual(await t.notes(), start, 'nothing cleared');
  await page.key('a', META); await sleep(200);
  assert.deepEqual(await t.selected(), start.filter(q => q.track === 0).map(q => q.id));
  assert.ok(row > 0);
});

await run('velocity: a chord is one bar, a selected note its own', WIDEST, async t => {
  // Two chords by hand, a few ms apart, and a note after them.
  const chord = [[1, 4, 60, .5], [2, 4.02, 64, .8], [3, 4.05, 67, .4], [4, 6, 62, .7], [5, 6.03, 65, .5], [6, 8, 72, .6]].map(([id, beat, midi, velocity]) => ({id, beat, midi, velocity, duration: 1.5}));
  await t.load(song([{track: 0, span: [4, 12], notes: chord}])); await t.open(0);
  const start = await t.notes(), v = (list, id) => list.find(n => n.id === id).velocity;
  await t.shot('velocity-chords');
  let s = await t.stem(2);
  await t.drag(s.x, s.y, 0, 14); await sleep(300);
  let now = await t.notes();
  assert.deepEqual(await t.selected(), [1, 2, 3], 'its notes show which chord');
  assert.ok(v(now, 2) < v(start, 2) - .1, 'softer');
  for (const id of [1, 3]) assert.ok(Math.abs(v(now, id) / v(now, 2) - v(start, id) / v(start, 2)) < .02, 'the balance kept');
  assert.deepEqual(now.filter(n => n.id > 3), start.filter(n => n.id > 3), 'only that chord');
  await t.undo(); assert.deepEqual(await t.notes(), start);
  await t.select([3]); await sleep(200); await t.shot('velocity-chord-note');
  s = await t.stem(3); await t.drag(s.x, s.y, 0, -14); await sleep(300);
  now = await t.notes();
  assert.ok(v(now, 3) > v(start, 3) + .1, 'louder'); assert.deepEqual(now.filter(n => n.id !== 3), start.filter(n => n.id !== 3), 'only that note');
});
await run('velocity: one stem, several drawn across, selected together; one undo each', WIDEST, async t => {
  const {page, drag} = t;
  await t.load(SONG); await t.open(0);
  const start = await t.notes(), ids = melody.map(n => n.id);
  let s = await t.stem(3);
  await drag(s.x, s.y, 0, -12); await sleep(300);
  let now = await t.notes();
  assert.ok(now.find(n => n.id === 3).velocity > start.find(n => n.id === 3).velocity + .1, 'louder');
  assert.deepEqual(now.filter(n => n.id !== 3), start.filter(n => n.id !== 3), 'only that note');
  await t.shot('velocity-one');
  await t.undo(); assert.deepEqual(await t.notes(), start);
  // A click only selects.
  s = await t.stem(4); await page.click(s.x, s.y); await sleep(300);
  assert.deepEqual(await t.selected(), [4]); assert.deepEqual(await t.notes(), start);
  // Selected together: each moves by what the pressed one moves.
  await t.select([1, 2, 3]); await sleep(200);
  s = await t.stem(2);
  await drag(s.x, s.y, 0, -10); await sleep(300);
  now = await t.notes();
  const by = [1, 2, 3].map(id => now.find(n => n.id === id).velocity - start.find(n => n.id === id).velocity);
  assert.ok(by[0] > .05 && Math.abs(by[0] - by[1]) < .011 && Math.abs(by[1] - by[2]) < .011, 'moved together: ' + J(by));
  await t.undo(); assert.deepEqual(await t.notes(), start);
  // Drawn across: the stems passed take the height under the pointer.
  await t.select([]); await sleep(200);
  const first = await t.stem(1), last = await t.stem(6), c = await t.canvas();
  const y = first.y - 4;
  await drag(first.x - 14, y, last.x - first.x + 16, 0, 0, 20); await sleep(300);
  now = await t.notes();
  const set = ids.slice(0, 6).map(id => now.find(n => n.id === id).velocity);
  assert.ok(Math.max(...set) - Math.min(...set) < .02, 'one value across: ' + J(set));
  assert.equal(now.find(n => n.id === 7).velocity, start.find(n => n.id === 7).velocity, 'none past the end');
  await t.undo(); assert.deepEqual(await t.notes(), start, 'one undo for the sweep');
  assert.ok(c.h > 0);
});

await run('pitch scroll, row height, the keyboard auditions, an edge drag scrolls', WIDEST, async t => {
  const {page, fake, read, drag} = t;
  await t.load(SONG); await t.open(0);
  const c = await t.canvas();
  const y0 = (await t.rect(2)).y;
  await t.wheel(c.x + 400, c.y + 100, 0, -60);
  assert.ok(Math.abs((await t.rect(2)).y - y0 - 60) < 1.5, 'the wheel scrolls pitch');
  const beat = await read(`__vizi.timeline.beatAt(0)`);
  await t.wheel(c.x + 400, c.y + 100, 0, 2000); await t.shot('scrolled-low');
  await t.wheel(c.x + 400, c.y + 100, 0, -4000); await t.shot('scrolled-high');
  assert.equal(await read(`__vizi.timeline.beatAt(0)`), beat, 'time did not move');
  await t.wheel(c.x + 400, c.y + 100, 0, 2000);
  await t.load(SONG); await t.open(0);
  const h0 = await read(`__vizi.timeline.rows(0).height`);
  await t.wheel(c.x + 400, c.y + 100, 0, -40, ALT);
  const h1 = await read(`__vizi.timeline.rows(0).height`);
  assert.ok(h1 > h0 && h1 <= 22, 'taller rows: ' + J([h0, h1]));
  await t.shot('tall-rows');
  await t.wheel(c.x + 400, c.y + 100, 0, 400, ALT);
  assert.equal(await read(`__vizi.timeline.rows(0).height`), 12, 'never under 12');
  // Keys: press, slide, let go.
  const k = await read(`(r => ({x: r.right - 10, y: r.top, h: r.height}))(document.querySelector('.roll-keys').getBoundingClientRect())`);
  await fake.clearCommands?.();
  await read(`__fakeDesktop.clearCommands(), true`);
  await page.mouse('mouseMoved', k.x, k.y + 40); await page.mouse('mousePressed', k.x, k.y + 40); await sleep(300);
  await page.mouse('mouseMoved', k.x, k.y + 64, {held: true}); await sleep(300);
  await t.shot('key-pressed');
  await page.mouse('mouseReleased', k.x, k.y + 64); await sleep(500);
  const on = await read(`__fakeDesktop.messages('auditionOn')`), off = await read(`__fakeDesktop.messages('auditionOff')`);
  assert.equal(on.length, 2, 'two pitches: ' + J(on)); assert.ok(on[0].midi > on[1].midi && on.every(m => m.track === 0)); assert.ok(off.length >= 1, 'let go');
  // A note carried to the bottom edge scrolls the pitches and lands lower than the view held.
  await t.load(SONG); await t.open(0);
  const r = await t.rect(1), bottom = await read(`(r => r.bottom)(document.querySelector('.roll-keys').getBoundingClientRect())`);
  await drag(r.x + r.width / 2, r.y + r.height / 2, 0, bottom - 2 - (r.y + r.height / 2), 0, 8, () => sleep(700));
  await sleep(300);
  assert.ok((await t.note(1)).midi < 55, 'carried past the view: ' + (await t.note(1)).midi);
  await t.undo(); assert.equal((await t.note(1)).midi, 60);
});

await run('playing and looping: the playhead moves, keys and edits go on', WIDEST, async t => {
  const {page, fake, read, drag} = t;
  await t.load(SONG); await t.open(0);
  await fake.send({type: 'loop', action: 'locate', value: 4}); await fake.send({type: 'loop', action: 'play'});
  await page.waitFor(`__vizi.looper.state === 'playing'`); await sleep(500);
  const p0 = await read(`__vizi.looper.position`); await sleep(400);
  assert.ok(await read(`__vizi.looper.position`) > p0);
  await t.shot('playing');
  const r = await t.rect(8), h = await read(`__vizi.timeline.rows(0).height`);
  await drag(r.x + r.width / 2, r.y + r.height / 2, 0, -h); await sleep(400);
  assert.equal((await t.note(8)).midi, 66, 'an edit while it plays');
  assert.equal(await t.track(), 0);
  await fake.send({type: 'loop', action: 'stop'});
});

await run('a track removed, cleared or another song: back to the lanes', WIDEST, async t => {
  const {page, fake, read} = t;
  await t.load(SONG); await t.open(1);
  await fake.send({type: 'loop', action: 'removeTrack', track: 1}); await sleep(900);
  assert.equal(await t.track(), null, 'removed');
  assert.equal(await read(`document.querySelector('.roll-column')`), null);
  await t.load(SONG); await t.open(0);
  // Cleared (the track menu's Clear track), then another song.
  await fake.send({type: 'loop', action: 'clear'}); await sleep(600);
  await t.load(SONG); await t.open(0);
  await fake.songs({kind: 'new'}); await sleep(1800);
  assert.equal(await t.track(), null, 'another song');
});

for (const [width, height] of [[1440, 900], [1280, 800], [960, 680]]) {
  await run(`pictures and layout at ${width}×${height}`, {width, height}, async t => {
    const {page, read} = t;
    await t.load(SONG); await t.open(0);
    await t.shot(`melody-${width}x${height}`);
    const boxes = await read(`(() => { const box = s => { const e = document.querySelector(s); if (!e || e.hidden) return null; const r = e.getBoundingClientRect(); return {x: r.left, y: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height}; };
      return {band: box('#tracks-band'), back: box('.roll-back'), who: box('.roll-who'), keys: box('.roll-keys'), word: box('.roll-velocity-word'), canvas: box('.note-timeline-canvas'), heads: box('.tracks-heads')}; })()`);
    assert.ok(boxes.back.w > 30 && boxes.back.r <= boxes.canvas.x + 1, 'the Tracks key left of the notes: ' + J(boxes));
    assert.ok(boxes.who.r <= boxes.keys.x, 'the name clear of the keys: ' + J(boxes));
    assert.ok(boxes.keys.r <= boxes.canvas.x + 1 && boxes.keys.b <= boxes.band.b + 1, 'the keys beside the notes');
    assert.ok(Math.abs(boxes.keys.y - (boxes.canvas.y + 36)) < 1.5, 'a key meets its row: ' + J([boxes.keys.y, boxes.canvas.y]));
    await read(`__vizi.timeline.select({kind: 'notes', ids: [100, 101, 102, 103]}), true`);
    await read(`__vizi.timeline.closeRoll(), true`); await sleep(300);
    await read(`__vizi.timeline.openRoll(0, __vizi.looper.regions().find(r => r.track === 0 && r.start === 16).layer), true`); await sleep(500);
    await t.shot(`chords-${width}x${height}`);
    await t.load(WIDE); await t.open(0);
    await t.shot(`wide-${width}x${height}`);
    // Short band, then tall.
    await t.load(SONG); await t.open(0);
    const grip = () => read(`(e => e ? (r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(e.getBoundingClientRect()) : null)(document.querySelector('.tracks-resize, .tracks-grip, [role="separator"][aria-label*="racks"]'))`);
    let g = await grip(); assert.ok(g, 'the band\'s height handle');
    await t.drag(g.x, g.y, 0, 600, 0, 12); await sleep(600);
    await t.shot(`short-${width}x${height}`);
    const short = await read(`({h: document.querySelector('.note-timeline-canvas').clientHeight, word: document.querySelector('.roll-velocity-word').hidden})`);
    if (short.h - 36 < 96 + 36 + 6) assert.equal(short.word, true, 'the velocity lane gives way: ' + J(short));
    g = await grip(); await t.drag(g.x, g.y, 0, -600, 0, 12); await sleep(600);
    await t.shot(`tall-${width}x${height}`);
    assert.ok(await read(`document.querySelector('.note-timeline-canvas').clientHeight`) > short.h);
    assert.equal(await page.eval(`document.querySelector('.roll-velocity-word').hidden`), false);
    assert.equal(await t.track(), 0);
  });
}

await run('black, white and colored cases: the keys light as the playing ones do', WIDEST, async t => {
  const {page, fake, read} = t;
  await t.load(SONG); await t.open(0);
  const pixel = (x, y) => read(`(() => { const c = document.querySelector('.roll-keys'), d = devicePixelRatio || 1; return [...c.getContext('2d').getImageData(${x} * d, ${y} * d, 1, 1).data]; })()`);
  for (const [name, shade] of [['black', 'dark'], ['white', 'dark'], ['white', 'light'], ['blue', 'dark'], ['yellow', 'light'], ['green', 'dark']]) {
    await read(`(localStorage.setItem('note.case.v1', ${J(name)}), localStorage.setItem('note.case-shade.v1', ${J(shade)}), dispatchEvent(new StorageEvent('storage', {key: 'note.case.v1'})), true)`);
    await sleep(600);
    assert.equal(await read(`document.documentElement.dataset.case || 'black'`), name);
    await t.select([2, 3]); await sleep(200);
    // A black key's row and a white key's, away from any edge or name.
    const at = await read(`(() => { const h = __vizi.timeline.rows(0).height, k = document.querySelector('.roll-keys').getBoundingClientRect(), c = document.querySelector('.note-timeline-canvas').getBoundingClientRect(), y = __vizi.timeline.rows(0).y; return {black: c.top + y(63) - k.top, white: c.top + y(62) - k.top}; })()`);
    const b = await pixel(20, at.black + 2), w = await pixel(20, at.white + 2);
    assert.ok(b.slice(0, 3).reduce((n, v, i) => n + Math.abs(v - w[i]), 0) > 60, `${name} ${shade}: black and white keys apart ${J([b, w])}`);
    await t.shot(`case-${name}-${shade}`);
  }
  await read(`(localStorage.removeItem('note.case.v1'), localStorage.removeItem('note.case-shade.v1'), dispatchEvent(new StorageEvent('storage', {key: 'note.case.v1'})), true)`);
  await sleep(400);
  // Playing: the keys of the sounding notes light.
  const r = await read(`__vizi.timeline.rows(0).y(64) + document.querySelector('.note-timeline-canvas').getBoundingClientRect().top - document.querySelector('.roll-keys').getBoundingClientRect().top`);
  const rest = await pixel(70, r);
  await fake.send({type: 'loop', action: 'locate', value: 5.6}); await sleep(100); await fake.send({type: 'loop', action: 'play'}); await sleep(120);
  const lit = await pixel(70, r); await t.shot('sounding-black');
  await fake.send({type: 'loop', action: 'stop'});
  assert.ok(lit[0] > rest[0] + 60, 'the sounding key is lit: ' + J([rest, lit]));
});

await run('5,000 notes: scrolling and dragging draw under 8 ms (p95)', WIDEST, async t => {
  const {page, read} = t;
  const notes = [];
  for (let i = 0; notes.length < 5000; i++) for (const m of [0, 4, 7, 11]) notes.push({id: notes.length + 1, beat: i / 8, duration: .11, midi: 48 + (i * 5) % 24 + m, velocity: .3 + (i % 60) / 100});
  await t.load(song([{track: 0, span: [0, 160], notes}], {length: 160}));
  await t.open(0);
  await read(`(() => { const c = document.querySelector('.note-timeline-canvas'), ctx = c.getContext('2d'), clear = ctx.clearRect, request = window.requestAnimationFrame.bind(window);
    let drawn = 0; ctx.clearRect = function (...a) { drawn++; return clear.apply(this, a); };
    window.framesMs = [];
    window.requestAnimationFrame = f => !String(f).includes('edgeScroll') ? request(f) : request(at => { const before = drawn, s = performance.now(); f(at); if (drawn !== before) framesMs.push(performance.now() - s); }); return true; })()`);
  const c = await t.canvas();
  async function measure(label, act) {
    await read('framesMs.length = 0, true');
    await act();
    const times = (await read('framesMs.slice()')).sort((a, b) => a - b);
    assert.ok(times.length >= 20, label + ' drew frames: ' + times.length);
    const at = p => +times[Math.floor(times.length * p)].toFixed(2);
    console.log('   ' + label + ': ' + times.length + ' frames, p50 ' + at(.5) + ' · p95 ' + at(.95) + ' · max ' + times.at(-1).toFixed(2) + ' ms');
    return at(.95);
  }
  const results = [];
  const scroll = async (zoom) => {
    for (let i = 0; i < 40; i++) { await page.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: c.x + 400, y: c.y + 100, deltaX: i % 2 ? 60 : 0, deltaY: i % 2 ? 0 : i % 20 < 10 ? 24 : -24}); await sleep(20); }
  };
  results.push(['scroll, whole part in view', await measure('scroll, whole part in view', scroll)]);
  await t.shot('dense-5000');
  await read(`__vizi.timeline.zoomBy(8), true`); await sleep(500);
  results.push(['scroll, zoomed in', await measure('scroll, zoomed in', scroll)]);
  const dragOne = async () => {
    const id = await read(`(c => __vizi.looper.notes(false).find(n => { const r = __vizi.timeline.noteRect(n.id); return r && r.left > c.x + 200 && r.left < c.x + 700 && r.top > c.y + 60 && r.bottom < c.y + c.h - 100; })?.id)(${J(c)})`);
    const r = await t.rect(id); assert.ok(r, 'a note to drag');
    await read('framesMs.length = 0, true');
    await page.mouse('mouseMoved', r.x + r.width / 2, r.y + r.height / 2); await page.mouse('mousePressed', r.x + r.width / 2, r.y + r.height / 2);
    for (let i = 1; i <= 40; i++) { await page.mouse('mouseMoved', r.x + r.width / 2 + i * 4, r.y + r.height / 2 + (i % 8) * 6, {held: true}); await sleep(20); }
    await page.mouse('mouseReleased', r.x + r.width / 2 + 160, r.y + r.height / 2); await sleep(300);
  };
  results.push(['drag one note', await measure('drag one note', dragOne)]);
  await page.key('a', META); await sleep(500);
  assert.equal((await t.selected()).length, 5000);
  results.push(['drag all 5,000', await measure('drag all 5,000', dragOne)]);
  await t.undo(); await read(`__vizi.timeline.select(null), true`); await sleep(400);
  const stems = async () => {
    const s = (await t.stems()).filter(q => q.x > c.x + 100 && q.x < c.x + 200)[0];
    await page.mouse('mouseMoved', s.x, s.y); await page.mouse('mousePressed', s.x, s.y);
    for (let i = 1; i <= 40; i++) { await page.mouse('mouseMoved', s.x + i * 12, s.y - (i % 6) * 3, {held: true}); await sleep(20); }
    await page.mouse('mouseReleased', s.x + 480, s.y); await sleep(300);
  };
  results.push(['draw velocities', await measure('draw velocities', stems)]);
  for (const [label, p95] of results) assert.ok(p95 < 8 * SLOW, label + ': p95 ' + p95 + ' ms');
});

if (failed) { console.log(failed + ' failed'); process.exit(1); }
console.log('note-roll: all passed');
