// Recorded knob movement on the desktop page, headless: the real page on the fake desktop host, in muted headless
// Chrome. No app window, no sound. Trusted pointer and key events only.
//   1. A part that has movement offers Clear movement on a right-click; a part without it does not.
//   2. Clear movement takes it off the part; Undo brings it back.
//   3. A drag on the pad or a knob carries a gesture and ends with letGo; a key does not.
//   4. A Mixer drag, and a Reset, are one gesture each (one undo step), and the faders follow an undone value.
//
//   node tests/desktop-ui/movement.mjs        (needs a build: npm run build)
//   SHOTS=<folder> also writes the menu at both window sizes.
import assert from 'node:assert/strict';
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify;
const notes = list => list.map(([beat, duration, midi]) => ({beat, duration, midi, velocity: .8}));
const SONG = {version: 9, length: 16, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', null],
  layers: [
    {track: 0, span: [0, 4], notes: notes([[0, 1, 60], [2, 1, 64]]), moves: [{to: 'k1', points: [[0, .2], [2, .8]]}]},
    {track: 0, span: [8, 12], notes: notes([[8, 1, 62], [10, 1, 65]])},
  ]};

for (const [width, height] of [[1440, 868], [1024, 640]]) await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const {regions, parts} = arrangeKit(page);
  await sleep(800);
  await fake.set({tempo: 100, loop: SONG});
  if (!(await read(`document.body.classList.contains('tracks-open')`))) await page.clickOn('#tracks-toggle');
  await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(1200);
  const moving = () => read(`__vizi.looper.regions().filter(r => !r.live).map(r => !!r.movement)`);
  assert.deepEqual(await moving(), [true, false]);

  const rightClick = async index => {
    const layer = (await regions())[index].layer, p = (await parts())[layer];
    const x = p.x0 + 24, y = p.y0 + 6;
    await page.mouse('mouseMoved', x, y);
    await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x, y, button: 'right', buttons: 2, clickCount: 1});
    await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x, y, button: 'right', buttons: 0, clickCount: 1});
    await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the part\'s menu'}); await sleep(300);
  };
  const item = '.kit-pop [role=menu] [data-label="Clear movement"]';
  const closed = () => page.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'the menu closed'});

  await rightClick(1);
  assert.equal(await read(`!!document.querySelector(${J(item)})`), false, 'a part without movement offers no Clear movement');
  await page.key('Escape'); await closed();
  await rightClick(0);
  assert.equal(await read(`!!document.querySelector(${J(item)})`), true, 'a part with movement offers Clear movement');
  const box = await read(`(r => ({top: r.top, left: r.left, right: r.right, bottom: r.bottom}))(document.querySelector('.kit-pop [role=menu]').getBoundingClientRect())`);
  assert.ok(box.top >= 0 && box.left >= 0 && box.right <= width && box.bottom <= height, 'the menu is in the window ' + J(box));
  if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, `clear-movement-${width}x${height}.png`), Buffer.from((await page.send('Page.captureScreenshot', {format: 'png'})).data, 'base64'));
  await page.clickOn(item); await closed();
  await page.waitFor(`__vizi.looper.regions().every(r => !r.movement)`, {what: 'the movement off'});
  assert.equal((await regions()).length, 2);
  await fake.send({type: 'loop', action: 'undo'});
  await page.waitFor(`__vizi.looper.regions().some(r => r.movement)`, {what: 'Undo brought it back'});
  ok(`${width}×${height}: Clear movement on the part that has it, and Undo`);

  // ---- The hand: a drag says when it lets go.
  await read(`__vizi.sidePanel.open('sound'), true`);
  await page.waitFor(`!!document.querySelector('#sound-pad-surface')?.offsetWidth`, {what: 'the pad'}); await sleep(600);
  const sent = async () => (await fake.messages('soundFields')).map(m => m.action).filter(a => a.kind === 'controls' || a.kind === 'letGo');
  await read(`document.querySelector('#sound-pad-surface').scrollIntoView({block: 'nearest'}), true`); await sleep(200);
  const pad = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width}))(document.querySelector('#sound-pad-surface').getBoundingClientRect())`);
  let before = (await sent()).length;
  await page.mouse('mouseMoved', pad.x + pad.w / 4, pad.y); await page.mouse('mousePressed', pad.x + pad.w / 4, pad.y);
  for (let i = 1; i <= 4; i++) { await page.mouse('mouseMoved', pad.x + pad.w / 4 - i * 6, pad.y, {held: true}); await sleep(30); }
  await page.mouse('mouseReleased', pad.x + pad.w / 4 - 24, pad.y); await sleep(400);
  let got = (await sent()).slice(before);
  assert.equal(got.at(-1).kind, 'letGo', J(got));
  assert.ok(got.length > 1 && got.slice(0, -1).every(a => a.kind === 'controls' && a.gesture === got.at(-1).gesture), J(got));
  before = (await sent()).length;
  await read(`document.querySelector('#sound-pad-surface').focus(), true`); await page.key('ArrowRight'); await sleep(300);
  got = (await sent()).slice(before);
  assert.ok(got.length === 1 && got[0].kind === 'controls' && got[0].gesture === undefined, J(got));
  ok(`${width}×${height}: a pad drag carries one gesture and ends with letGo; a key carries none`);

  const knob = await read(`(() => { const row = document.getElementById('set-k1').closest('.panel-row'), k = row.querySelector('.kit-knob') || row; k.scrollIntoView({block: 'nearest'}); const r = k.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; })()`);
  await sleep(200); before = (await sent()).length;
  await page.mouse('mouseMoved', knob.x, knob.y); await page.mouse('mousePressed', knob.x, knob.y);
  for (let i = 1; i <= 4; i++) { await page.mouse('mouseMoved', knob.x, knob.y - i * 8, {held: true}); await sleep(30); }
  await page.mouse('mouseReleased', knob.x, knob.y - 32); await sleep(400);
  got = (await sent()).slice(before);
  assert.equal(got.at(-1)?.kind, 'letGo', J(got));
  assert.ok(got.slice(0, -1).every(a => a.gesture === got.at(-1).gesture), J(got));
  ok(`${width}×${height}: a knob drag the same`);

  // ---- The Mixer: what one press changes carries one gesture, and a value the engine puts back shows.
  await read(`__vizi.sidePanel.open('mixer'), true`);
  const lane = '#side-panel .mx-strip[data-channel=track0] .lane';
  await page.waitFor(`!!document.querySelector(${J(lane)})?.offsetHeight`, {what: 'the Mixer'}); await sleep(600);
  const mixed = async () => fake.messages('mixer');
  await read(`document.querySelector(${J(lane)}).scrollIntoView({block: 'nearest'}), true`); await sleep(200);
  const at = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(document.querySelector(${J(lane)}).getBoundingClientRect())`);
  before = (await mixed()).length;
  await page.mouse('mouseMoved', at.x, at.y); await page.mouse('mousePressed', at.x, at.y);
  for (let i = 1; i <= 4; i++) { await page.mouse('mouseMoved', at.x, at.y + i * 8, {held: true}); await sleep(30); }
  await page.mouse('mouseReleased', at.x, at.y + 32); await sleep(400);
  const drag = (await mixed()).slice(before);
  assert.ok(drag.length && drag.every(m => m.gesture != null && m.gesture === drag[0].gesture), J(drag));
  before = (await mixed()).length;
  // The short window's readout stays over the foot for a moment after a drag.
  await page.mouse('mouseMoved', 5, 5);
  await page.waitFor(`(b => { b.scrollIntoView({block: 'nearest'}); const r = b.getBoundingClientRect(); return b.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })(document.querySelector('#side-panel button[aria-label="Reset Track 1"]'))`, {what: 'Reset in reach'});
  await page.clickOn('#side-panel button[aria-label="Reset Track 1"]'); await sleep(400);
  const reset = (await mixed()).slice(before);
  assert.ok(reset.length && reset.every(m => m.gesture != null && m.gesture === reset[0].gesture && m.gesture !== drag[0].gesture), J(reset));
  const level = () => read(`document.querySelector('#side-panel .mx-strip[data-channel=track0] [role=slider][aria-label*=evel]')?.getAttribute('aria-valuetext')`);
  const flat = await level();
  before = (await mixed()).length;
  // As an Undo in the engine: its preferences come back with another level.
  await fake.send({type: 'mixer', strip: 0, key: 'level', value: -18});
  await fake.set({music: {preferences: {mixer: {track0: {level: -18}}}, revision: 1e6}});
  await page.waitFor(`document.querySelector('#side-panel .mx-strip[data-channel=track0] [role=slider][aria-label*=evel]')?.getAttribute('aria-valuetext') !== ${J(flat)}`, {what: 'the fader following the engine'});
  await sleep(500);
  assert.equal((await mixed()).length, before, 'nothing echoed back to the engine');
  ok(`${width}×${height}: a Mixer drag and a Reset are a gesture each; the fader follows the engine`);
  assert.deepEqual(errors, []);
}, {width, height});
