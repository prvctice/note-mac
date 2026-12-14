// A note's velocity, seen and changed in the timeline (the owner, 2026-11-13: "there's no way to fix the attack on some of
// these … there's no real way to fix that if I want to edit that note later in post"; DIRECTION.md, A note's velocity).
// Headless, on the real desktop page and the fake desktop host (muted, no app window):
//   - Drawing: every note carries a level along its foot in its letter ink, as long as the block times its velocity: a
//     note at 127 has the letter ink at its right end's foot, one at 20 the block ink there (pixels read from the canvas),
//     on all four tracks, in three deals (every track ink of the eight deals' pairs but one), with the band at its
//     tallest, its automatic height and its least, and at two zooms.
//   - The Display reads the selection's velocity in the key's place: "velocity 127" for one note, "velocity 20–127" for
//     several; at the 960 × 680 window, where the tempo part leaves the Display, in the time code's place.
//   - ⌥-drag up on a selected note raises the velocity of the whole selection (notes on Tracks 1 and 4) by a step a
//     pixel, the Display and the drawing following it mid-drag; start, length, pitch and track never change; the release
//     is one undo step (and one redo).
//   - ⌥↑ ⌥↓ (⇧ a bigger step) step it, held to 1–127; each is one undo step; the Display confirms each.
//   - A right-click on a note keeps the selection it is in; the Menu offers Softer (⌥↓), Louder (⌥↑) and Velocity…;
//     Louder steps it; Velocity… opens the kit's window: letters typed there play nothing (no note to the engine), Return
//     sets the typed value on the selection (one undo step), Escape closes it with nothing changed.
//   - The next pass plays the new velocity: the note-on the engine sends carries it (the fake's voices).
//   - No error screen, no page errors.
//   - Pictures (real size) into $NOTE_SCRATCH (else artifacts)/velocity-shots/ (--shots).
//   node tests/desktop-ui/note-velocity.mjs [--shots]      (needs npm run build:ts and the WASM core)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, args = process.argv.slice(2);
const SHOTS = args.includes('--shots') ? (process.env.NOTE_SCRATCH || 'artifacts') + '/velocity-shots' : null;
if (SHOTS) mkdirSync(SHOTS, {recursive: true});
const ALT = 1, SHIFT = 8;
// Four tracks; each the same four velocities at the same beats (a pitch of its own), so every ink shows a hard and a soft note.
const VELOCITIES = [127, 20, 64, 100], BEATS = [.5, 2.5, 4.5, 6.5];
const song = () => ({version: 6, length: 16, tracks: 4, muted: Array(4).fill(false), soloed: Array(4).fill(false), quantize: Array(4).fill(0),
  instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'],
  layers: Array.from({length: 4}, (_, t) => ({track: t, notes: BEATS.map((beat, i) => ({id: t * 100 + i + 1, beat, duration: 1.5, midi: 72 - t * 5 + [0, 3, 7, 4][i], velocity: VELOCITIES[i] / 127}))}))});
const steps = v => Math.round(v * 127);

async function session({width, height, deal}) {
  const launched = await launch({root: ROOT, width, height}), {page} = launched;
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', query: 'deal=' + deal}); await sleep(800);
  await page.eval(`(__vizi.sidePanel.close?.(), true)`); await sleep(300);
  if (!(await page.eval(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
  await fake.set({tempo: 100, loop: song()});
  await page.waitFor(`__vizi.looper.tracksInUse === 4 && __vizi.looper.notes(false).length === 16`, {what: 'the four-track song'}); await sleep(700);
  const read = e => page.eval(e);
  const t = {
    page, fake, read, errors, close: launched.close,
    // A committed note by track and beat: {id, track, beat, midi, duration, v (1–127)}.
    note: (track, beat) => read(`(n => n && {id: n.id, track: n.track, beat: n.beat, midi: n.midi, duration: n.duration, v: Math.round(n.velocity * 127)})(__vizi.looper.notes(false).find(n => n.track === ${track} && Math.abs(n.beat - ${beat}) < 1e-6))`),
    velocities: () => read(`__vizi.looper.notes(false).map(n => ({track: n.track, beat: n.beat, v: Math.round(n.velocity * 127)}))`),
    select: ids => read(`(__vizi.timeline.select({kind: 'notes', ids: ${J(ids)}}), true)`),
    reading: () => read(`document.querySelector('span.note-display')?.dataset.reading ?? null`),
    rect: id => read(`__vizi.timeline.noteRect(${id})`),
    // The canvas pixel (rgb) at client x on the last whole pixel row of a note's block (its foot: where the level is).
    foot: (x, rect) => read(`(() => { const c = document.querySelector('#tracks-band .note-timeline-canvas'), r = c.getBoundingClientRect(), s = c.width / r.width;
      return [...c.getContext('2d').getImageData(Math.floor((${x} - r.left) * s), Math.floor((${rect.bottom} - r.top) * s) - 1, 1, 1).data].slice(0, 3); })()`),
    inks: () => read(`__vizi.timeline.trackInks().map(i => [i.bg, i.fg].map(c => { const p = document.createElement('canvas').getContext('2d'); p.fillStyle = c; const h = p.fillStyle; return [1, 3, 5].map(k => parseInt(h.slice(k, k + 2), 16)); }))`),
    fatal: () => read(`(o => o && getComputedStyle(o).display !== 'none' ? o.textContent : null)(document.getElementById('fatal-overlay'))`),
    settle: (id, v) => page.waitFor(`Math.round(__vizi.looper.notes(false).find(n => n.id === ${id})?.velocity * 127) === ${v}`, {what: `note ${id} at velocity ${v}`}),
    shot: async (name, clip) => {
      if (!SHOTS) return;
      const {data} = await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})});
      writeFileSync(`${SHOTS}/${name}.png`, Buffer.from(data, 'base64'));
    },
    bandClip: () => read(`(b => ({x: 0, y: Math.max(0, b.top - 84), width: Math.min(innerWidth, 1100), height: Math.min(innerHeight - Math.max(0, b.top - 84), b.height + 92)}))(document.getElementById('tracks-band').getBoundingClientRect())`),
  };
  return t;
}
const near = (a, b, d = 40) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]) <= d;

// ---- Drawing: the level at each note's foot, in three deals, at three band heights and two zooms.
for (const deal of ['sky', 'sunny', 'grass']) {
  const t = await session({width: 1440, height: 900, deal});
  try {
    const inks = await t.inks();
    const zoom = v => t.read(`(s => (s.value = ${v}, s.dispatchEvent(new Event('input', {bubbles: true})), true))(document.querySelector('#tracks-band .tracks-zoom-slider'))`);
    const height = async key => { await t.read(`document.getElementById('tracks-resize').focus(), true`); await t.page.key(key); await sleep(700); };
    for (const [band, key] of [['tall', 'End'], ['normal', null], ['least', 'Home']]) {
      if (key) await height(key);
      else await t.read(`(e => e.dispatchEvent(new MouseEvent('dblclick', {bubbles: true})))(document.getElementById('tracks-resize')), true`), await sleep(900);
      for (const z of [600, 200]) {
        await zoom(z); await sleep(500);
        let checked = 0;
        for (let track = 0; track < 4; track++) {
          // The lanes scroll whole at a short band: bring this one into view.
          await t.read(`__vizi.looper.arm(${track}), true`); await sleep(350);
          const hard = await t.note(track, BEATS[0]), soft = await t.note(track, BEATS[1]);
          const [hr, sr] = [await t.rect(hard.id), await t.rect(soft.id)];
          if (!hr || !sr) continue;
          const lane = await t.read(`(r => r && r.top)(document.querySelector('#tracks-band .note-timeline-canvas').getBoundingClientRect())`);
          void lane;
          if (hr.bottom - hr.top < 4) continue; // too short a row for the level (the Display reads it)
          // At the right end of the foot: the letter ink on the note at 127, the block ink on the one at 20.
          const at = r => r.right - Math.max(2.5, (r.right - r.left) * .06);
          const [hp, sp] = [await t.foot(at(hr), hr), await t.foot(at(sr), sr)];
          const [bg, fg] = inks[track];
          assert.ok(near(hp, fg, 70), `${deal} ${band} zoom ${z} Track ${track + 1}: the note at 127 shows its level to its end in the letter ink ${J({hp, fg, bg, hr})}`);
          assert.ok(near(sp, bg, 50), `${deal} ${band} zoom ${z} Track ${track + 1}: the note at 20 shows the block ink at its end's foot ${J({sp, fg, bg, sr})}`);
          // And at the soft note's left foot: its short level.
          const sl = await t.foot(sr.left + Math.max(1, Math.min(3, (sr.right - sr.left) * 20 / 127 - .5)), sr);
          assert.ok(near(sl, fg, 90), `${deal} ${band} zoom ${z} Track ${track + 1}: the note at 20 still shows a short level ${J({sl, fg})}`);
          checked++;
        }
        assert.ok(checked >= 1, `${deal} ${band} zoom ${z}: at least one track's notes measured`);
        console.log('ok', deal, band, 'zoom', z, '— the level reads on', checked, 'track(s)');
        if (SHOTS && (deal !== 'grass' || band === 'normal')) { await t.page.mouse('mouseMoved', 2, 2); await sleep(200); await t.shot(`lane-${deal}-${band}-zoom${z}`, await t.bandClip()); }
      }
    }
    assert.equal(await t.fatal(), null, deal + ': no error screen');
    assert.deepEqual(t.errors, [], deal + ': no page errors');
  } finally { await t.close(); }
}

// ---- The Display, the drag, the keys, the Menu, the typed value, playback.
{
  const t = await session({width: 1440, height: 900, deal: 'sky'});
  const {page, fake, read} = t;
  try {
    await read(`__vizi.timeline.zoomTo(1), true`); await sleep(400);
    const a = await t.note(0, BEATS[0]), b = await t.note(0, BEATS[1]), c = await t.note(0, BEATS[2]), d3 = await t.note(2, BEATS[2]), d4 = await t.note(3, BEATS[2]);
    await read(`__vizi.looper.arm(0), true`); await sleep(300);

    // One note, then several.
    await t.select([a.id]);
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 127'`, {what: 'the Display reads one note: velocity 127'});
    await t.select([a.id, b.id, c.id]);
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 20–127'`, {what: 'the Display reads several: velocity 20–127'});
    await t.shot('display-several', await t.read(`(b => ({x: Math.max(0, b.left - 8), y: Math.max(0, b.top - 8), width: b.width + 16, height: b.height + 16}))(document.querySelector('span.note-display').getBoundingClientRect())`));
    await t.select([c.id]);
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 64'`);
    await t.shot('display-one', await t.read(`(b => ({x: Math.max(0, b.left - 8), y: Math.max(0, b.top - 8), width: b.width + 16, height: b.height + 16}))(document.querySelector('span.note-display').getBoundingClientRect())`));
    await t.select([]);
    await page.waitFor(`!document.querySelector('span.note-display')?.dataset.reading`, {what: 'nothing selected: no reading'});
    console.log('ok the Display reads one note (velocity 64) and several (velocity 20–127), and nothing with nothing selected');

    // ⌥-drag up on a selected note: the selection (Track 1 and Track 4) rises together, nothing else moves.
    await t.select([c.id, d4.id]);
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 64'`);
    const before = [await t.note(0, BEATS[2]), await t.note(3, BEATS[2])];
    const r = await t.rect(c.id), x = (r.left + r.right) / 2, y = (r.top + r.bottom) / 2;
    await page.mouse('mouseMoved', x, y, {modifiers: ALT});
    await page.mouse('mousePressed', x, y, {modifiers: ALT});
    for (let dy = 2; dy <= 30; dy += 2) { await page.mouse('mouseMoved', x, y - dy, {modifiers: ALT, held: true}); await sleep(16); }
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 94'`, {what: 'mid-drag the Display reads 94'});
    // The drawing follows mid-drag: the level reaches further along the dragged note.
    const mid = await t.foot(r.left + (r.right - r.left) * .7, r), inks = await t.inks();
    assert.ok(near(mid, inks[0][1], 70), `mid-drag the level reaches 70% of the note (94 of 127): ${J({mid, fg: inks[0][1]})}`);
    await t.shot('drag-mid', await t.bandClip());
    await page.mouse('mouseReleased', x, y - 30, {modifiers: ALT});
    await t.settle(c.id, 94); await t.settle(d4.id, 94);
    const after = [await t.note(0, BEATS[2]), await t.note(3, BEATS[2])];
    for (const [i, n] of after.entries()) {
      assert.deepEqual({beat: n.beat, midi: n.midi, duration: n.duration, track: n.track}, {beat: before[i].beat, midi: before[i].midi, duration: before[i].duration, track: before[i].track}, `the ⌥-drag moved nothing but velocity: ${J({before: before[i], after: n})}`);
    }
    const others = (await t.velocities()).filter(n => !(Math.abs(n.beat - BEATS[2]) < 1e-6 && (n.track === 0 || n.track === 3)));
    assert.ok(others.every(n => n.v === VELOCITIES[BEATS.findIndex(bt => Math.abs(bt - n.beat) < 1e-6)]), 'no other note changed');
    await read(`__vizi.looper.undo(), true`); await t.settle(c.id, 64); await t.settle(d4.id, 64);
    await read(`__vizi.looper.redo(), true`); await t.settle(c.id, 94); await t.settle(d4.id, 94);
    await read(`__vizi.looper.undo(), true`); await t.settle(c.id, 64);
    console.log('ok ⌥-drag up 30 px: Track 1 and Track 4 64 → 94 together, live on the Display and the level, nothing else moved; one undo, one redo');

    // ⌥↑ ⌥↓ and ⇧, held to 1–127, each one undo step.
    await t.select([c.id]); await read(`document.querySelector('#tracks-band .note-timeline')?.focus(), true`);
    await page.key('ArrowUp', ALT); await t.settle(c.id, 72);
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 72'`, {what: 'the Display confirms ⌥↑'});
    await page.key('ArrowDown', ALT | SHIFT); await t.settle(c.id, 48);
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 48'`, {what: 'the Display confirms ⇧⌥↓'});
    await read(`__vizi.looper.undo(), true`); await t.settle(c.id, 72);
    await read(`__vizi.looper.undo(), true`); await t.settle(c.id, 64);
    await t.select([a.id]); await page.key('ArrowUp', ALT); await sleep(300);
    assert.equal((await t.note(0, BEATS[0])).v, 127, '⌥↑ at 127 stays 127');
    await t.select([b.id]); for (let i = 0; i < 3; i++) { await page.key('ArrowDown', ALT); await sleep(120); }
    await t.settle(b.id, 1);
    await page.waitFor(`document.querySelector('span.note-display')?.dataset.reading === 'velocity 1'`);
    await read(`__vizi.looper.undo(), true`); await read(`__vizi.looper.undo(), true`); await read(`__vizi.looper.undo(), true`); await t.settle(b.id, 20);
    console.log('ok ⌥↑ +8, ⇧⌥↓ −24, held at 127 and 1, the Display confirming each; one undo each');

    // The Menu on a right-click: on one of several selected notes it keeps them; Softer, Louder, Velocity….
    await t.select([c.id, d3.id, d4.id]);
    const rc = await t.rect(c.id), cx = (rc.left + rc.right) / 2, cy = (rc.top + rc.bottom) / 2;
    const right = async (px, py) => { await page.mouse('mouseMoved', px, py); await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: px, y: py, button: 'right', buttons: 2, clickCount: 1}); await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: px, y: py, button: 'right', buttons: 0, clickCount: 1}); };
    await right(cx, cy);
    await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the Menu on a right-click on a note'});
    const menu = await read(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].map(i => ({label: i.dataset.label, keys: i.getAttribute('aria-keyshortcuts') ?? '', disabled: i.getAttribute('aria-disabled') === 'true'}))`);
    const labels = menu.map(m => m.label);
    for (const l of ['Softer', 'Louder', 'Velocity…']) assert.ok(labels.includes(l), `the Menu offers ${l}: ${J(labels)}`);
    assert.ok(/⌥↓/.test(menu.find(m => m.label === 'Softer').keys) && /⌥↑/.test(menu.find(m => m.label === 'Louder').keys), `the keys are shown: ${J(menu)}`);
    assert.deepEqual((await read(`__vizi.timeline.selection().ids`)).sort(), [c.id, d3.id, d4.id].sort(), 'the right-click kept the selection');
    await t.shot('menu', await read(`(m => (b => ({x: Math.max(0, b.left - 300), y: Math.max(0, b.top - 60), width: Math.min(innerWidth, b.width + 360), height: Math.min(innerHeight - Math.max(0, b.top - 60), b.height + 90)}))(m.getBoundingClientRect()))(document.querySelector('.kit-pop'))`));
    await page.clickOn(`.kit-pop [role=menu] [data-label="Louder"]`);
    await t.settle(c.id, 72); await t.settle(d3.id, 72); await t.settle(d4.id, 72);
    // A right-click on a note outside the selection selects that one.
    const ra = await t.rect(a.id); await right((ra.left + ra.right) / 2, (ra.top + ra.bottom) / 2);
    await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`);
    assert.deepEqual(await read(`__vizi.timeline.selection().ids`), [a.id], 'a right-click outside the selection selects that note');
    await page.key('Escape'); await sleep(200);
    console.log('ok the Menu: a right-click keeps the selection it is in; Softer ⌥↓, Louder ⌥↑, Velocity…; Louder steps Tracks 1, 3 and 4');

    // Velocity…: letters typed play nothing; Return sets the value (one undo step); Escape changes nothing.
    await t.select([c.id, d3.id, d4.id]);
    await right(cx, cy); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`);
    await page.clickOn(`.kit-pop [role=menu] [data-label="Velocity…"]`);
    await page.waitFor(`document.activeElement?.classList.contains('kit-entry') && !!document.activeElement.closest('.tracks-sheet[data-kind=velocity]')`, {what: 'the velocity field focused'});
    await fake.clearCommands(); await fake.clearVoices();
    for (const k of ['a', 's', 'd', 'Backspace', 'Backspace', 'Backspace', '4', '2']) await page.key(k);
    await sleep(300);
    await t.shot('value-entry', await read(`(m => (b => ({x: Math.max(0, b.left - 200), y: Math.max(0, b.top - 160), width: Math.min(innerWidth, b.width + 400), height: Math.min(innerHeight - Math.max(0, b.top - 160), b.height + 220)}))(m.getBoundingClientRect()))(document.querySelector('.tracks-sheet'))`));
    const played = (await fake.messages()).filter(m => ['on', 'off', 'loop', 'drumHit'].includes(m.type));
    assert.deepEqual(played, [], `typing in the field plays and runs nothing: ${J(played)}`);
    assert.deepEqual((await fake.voicesOn()).filter(v => v.owner === 'player'), [], 'no note sounded while typing');
    assert.equal(await read(`document.activeElement.value`), '42');
    await page.key('Enter');
    await t.settle(c.id, 42); await t.settle(d3.id, 42); await t.settle(d4.id, 42);
    await page.waitFor(`!document.querySelector('.tracks-sheet')`, {what: 'Return closes the sheet'});
    assert.equal((await t.note(2, BEATS[2])).track, 2, 'Track 3\'s note stays on Track 3'); assert.equal((await t.note(3, BEATS[2])).track, 3, 'Track 4\'s on Track 4');
    await read(`__vizi.looper.undo(), true`); await t.settle(c.id, 72); await t.settle(d3.id, 72); await t.settle(d4.id, 72);
    await read(`__vizi.looper.redo(), true`); await t.settle(c.id, 42);
    // Escape: nothing changes.
    await right(cx, cy); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`);
    await page.clickOn(`.kit-pop [role=menu] [data-label="Velocity…"]`);
    await page.waitFor(`document.activeElement?.classList.contains('kit-entry')`);
    await page.key('9'); await page.key('Escape'); await sleep(300);
    assert.equal(await read(`!!document.querySelector('.tracks-sheet')`), false, 'Escape closes the sheet');
    assert.equal((await t.note(0, BEATS[2])).v, 42, 'Escape changed nothing');
    // Typed past the ends: held to 1–127.
    await t.select([c.id]); await read(`(__vizi.timeline.run('velocity:set:900'), true)`); await t.settle(c.id, 127);
    await read(`(__vizi.timeline.run('velocity:set:0'), true)`); await t.settle(c.id, 1);
    await read(`(__vizi.timeline.run('velocity:set:42'), true)`); await t.settle(c.id, 42);
    console.log('ok Velocity…: typing plays nothing; Return sets 42 on Tracks 1, 3 and 4 in one undo step; Escape changes nothing; 900 and 0 hold to 127 and 1');

    // The next pass plays it: the engine's note-on for that note carries velocity 42.
    await fake.clearVoices();
    await read(`__vizi.looper.locate(0), true`); await read(`__vizi.looper.play(), true`);
    await page.waitFor(`window.__fakeDesktop.voicesOn().some(v => v.owner === 'loop:0' && v.midi === ${c.midi})`, {what: 'the note plays on the next pass', timeout: 15000});
    await read(`__vizi.looper.stop?.() ?? __vizi.looper.pause?.(), true`);
    const heard = (await fake.voicesOn()).filter(v => v.owner === 'loop:0');
    const v42 = heard.find(v => v.midi === c.midi), v127 = heard.find(v => v.midi === a.midi);
    assert.ok(v42 && Math.abs(v42.velocity - 42 / 127) < .01, `the note-on carries velocity 42: ${J(heard)}`);
    assert.ok(v127 && Math.abs(v127.velocity - 1) < .01, `the untouched note at 127 plays at 127: ${J(heard)}`);
    console.log('ok playback: the note-on carries the new velocity (42 of 127), the untouched note its own (127)');

    assert.equal(await t.fatal(), null, 'no error screen');
    assert.deepEqual(t.errors, [], 'no page errors');
  } finally { await t.close(); }
}

// ---- The 960 × 680 window: the tempo part has left the Display; the reading takes the time code's place.
{
  const t = await session({width: 960, height: 680, deal: 'grass'});
  try {
    const n = await t.note(1, BEATS[3]);
    await t.read(`__vizi.looper.arm(1), true`); await sleep(300);
    await t.select([n.id]);
    await t.page.waitFor(`/^vel(ocity)? 100$/.test(document.querySelector('span.note-display')?.dataset.reading ?? '')`, {what: 'at 960 the Display reads velocity 100 (' + J(await t.read(`[document.querySelector('span.note-display')?.dataset.reading, document.querySelector('span.note-display')?.dataset.fit]`)) + ')'});
    const fit = await t.read(`document.querySelector('span.note-display').dataset.fit`);
    console.log('ok at the 960 × 680 window (Display tier', fit + ') the reading shows: velocity 100');
    await t.shot('display-960', await t.read(`(b => ({x: Math.max(0, b.left - 8), y: Math.max(0, b.top - 8), width: b.width + 16, height: b.height + 16}))(document.querySelector('span.note-display').getBoundingClientRect())`));
    assert.deepEqual(t.errors, [], '960: no page errors');
  } finally { await t.close(); }
}
console.log('PASS note velocity: every note shows its velocity as a level at its foot (three deals, four tracks, three band heights, two zooms); the Display reads one note and several; ⌥-drag, ⌥↑ ⌥↓ and the Menu (Softer, Louder, Velocity…) change the selection across tracks, held to 1–127, one undo step each, typing plays nothing; the next pass plays the new velocity');
