// A lane shows any control of its strip, chosen from its name: one edit a gesture, a dot for what has points, and the
// Mixer's own knob follows its lane.
import assert from 'node:assert/strict';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {sleep} from '../lib/browser.mjs';

const note = (id, beat) => ({id, midi: 60, beat, duration: 1, velocity: .7});
const SONG = {version: 6, length: 16, tracks: 3, muted: Array(3).fill(false), soloed: Array(3).fill(false), quantize: Array(3).fill(0),
  instruments: ['note-electric-piano', 'note-organ', 'note-bells'], layers: [0, 1, 2].map(track => ({track, notes: [note(track * 10 + 1, 0), note(track * 10 + 2, 8)]}))};
await withDesktopPage(async ({page, fake, errors}) => {
  const read = e => page.eval(e);
  const rack = a => read(`NoteDesktop.rack(${JSON.stringify(a)}).then(() => true)`);
  await fake.set({loop: SONG}); await sleep(600);
  if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
  await rack({kind: 'shared', edit: {kind: 'add'}});
  await rack({kind: 'shared', edit: {kind: 'rename', id: 1, name: 'Echo'}});
  await rack({kind: 'add', strip: {kind: 'track', track: 0}, type: 'phaser'});
  await sleep(300);
  await page.clickOn('.volume-toggle'); await page.waitFor(`document.querySelectorAll('.volume-row').length === 6`);
  assert.deepEqual(await read(`Array.from(document.querySelectorAll('.volume-row'), r => r.dataset.strip)`), ['track0', 'track1', 'track2', 'drums', 'shared1', 'master']);
  const row = strip => `.volume-row[data-strip=${strip}]`;
  const lanes = () => read(`NoteDesktop.snapshot().audio.loop.document.racks?.lanes ?? {}`);
  const edits = async () => (await fake.messages('rack')).map(m => m.action).filter(a => a.kind === 'lane' || a.kind === 'volume');
  const open = async strip => {
    await read(`document.querySelector('${row(strip)}').scrollIntoView({block: 'nearest'}), true`); await sleep(120);
    await page.clickOn(row(strip) + ' .volume-identity'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`);
  };
  const items = () => read(`Array.from(document.querySelectorAll('.kit-pop [role^=menuitem]'), e => e.dataset.label)`);
  const pick = async (strip, label) => { await open(strip); await page.clickOn(`.kit-pop [data-label="${label}"]`); await sleep(200); };
  const words = strip => read(`document.querySelector('${row(strip)} .volume-identity b').textContent`);
  const value = strip => read(`document.querySelector('${row(strip)} output').value`);
  const box = strip => read(`document.querySelector('${row(strip)} canvas').getBoundingClientRect().toJSON()`);
  const option = async (strip, label) => { await page.clickOn(row(strip) + ' .volume-more'); await sleep(150); await page.clickOn(`.kit-pop [data-label="${label}"]`); await sleep(300); };

  // Each strip offers what it has.
  await open('track0');
  const all = await items();
  assert.deepEqual(all.slice(0, 5), ['Volume', 'Pan', 'Reverb', 'Low cut', 'Echo']);
  const phaser = await read(`NoteDesktop.snapshot().racks.strips.find(s => s.strip.track === 0 && s.strip.kind === 'track').units[0].params.map(p => p.label)`);
  assert.deepEqual(all.slice(5), ['Phaser…']);
  await page.clickOn('.kit-pop [data-label="Phaser…"]'); await sleep(200);
  assert.deepEqual(await items(), phaser);
  await page.key('Escape');
  for (const [strip, has] of [['drums', ['Volume', 'Pan', 'Reverb', 'Low cut', 'Echo']], ['shared1', ['Volume', 'Pan', 'Low cut']], ['master', ['Volume', 'Low cut']]]) {
    await open(strip); assert.deepEqual(await items(), has, strip); await page.key('Escape');
  }

  // Pan: it lies at the knob's own place until a point is drawn, and a drag is one edit.
  await pick('track0', 'Pan');
  assert.equal(await words('track0'), 'Pan'); assert.equal(await value('track0'), 'C');
  await read(`document.querySelector('${row('track0')}').scrollIntoView({block: 'nearest'}), true`); await sleep(120);
  const r = await box('track0'), x = r.x + r.width * .4, top = r.y + 9;
  await page.mouse('mousePressed', x, r.y + r.height / 2);
  for (let i = 1; i <= 8; i++) await page.mouse('mouseMoved', x, r.y + r.height / 2 - i * 3, {buttons: 1});
  assert.equal((await edits()).length, 0);
  await page.mouse('mouseMoved', x, top, {buttons: 1}); await page.mouse('mouseReleased', x, top); await sleep(300);
  const [edit, ...more] = await edits();
  assert.equal(more.length, 0);
  assert.deepEqual([edit.kind, edit.to, edit.strip], ['lane', 'pan', {kind: 'track', track: 0}]);
  assert.deepEqual([edit.points.length, edit.points[0], edit.points[1][1], edit.points[2]], [3, [0, .5], 1, [16, .5]]);
  assert.equal(await value('track0'), 'R 100');

  // A dot for what has points: in the menu, and by the name while something else shows.
  await open('track0');
  assert.deepEqual(await read(`Array.from(document.querySelectorAll('.kit-pop [aria-description="Has points"]'), e => e.dataset.label)`), ['Pan']);
  await page.clickOn(`.kit-pop [data-label="Volume"]`); await sleep(200);
  assert.equal(await words('track0'), 'Volume');
  assert.ok(await read(`!document.querySelector('${row('track0')} .volume-identity i').hidden`));
  assert.ok(await read(`document.querySelector('${row('track1')} .volume-identity i').hidden`));

  // A send that is off everywhere fades from nothing to all of it; a pan at its middle has nothing to fade.
  await pick('track1', 'Echo');
  assert.equal(await words('track1'), 'To Echo'); assert.equal(await value('track1'), '0%');
  await option('track1', 'Fade in');
  assert.deepEqual((await lanes())['track1:send1'], [[0, 0], [4, 1]]);
  await pick('track2', 'Pan');
  await page.clickOn(row('track2') + ' .volume-more'); await sleep(150);
  assert.equal(await read(`document.querySelector('.kit-pop [data-label="Duck"]').getAttribute('aria-disabled')`), 'true');
  await page.key('Escape');

  // An effect's parameter, along its knob's own travel; a shared channel's volume.
  const pickRate = async () => { await pick('track0', 'Phaser…'); await page.clickOn(`.kit-pop [data-label="${phaser[0]}"]`); await sleep(200); };
  await pickRate();
  assert.equal(await words('track0'), 'Phaser ' + phaser[0].toLowerCase());
  await option('track0', 'Fade out');
  const fx = Object.keys(await lanes()).find(k => k.startsWith('track0:fx:phaser.'));
  assert.ok(fx);
  await read(`document.querySelector('${row('shared1')}').scrollIntoView({block: 'nearest'}), true`); await sleep(120);
  await option('shared1', 'Duck');
  assert.deepEqual((await edits()).at(-1).strip, {kind: 'shared', track: 1});

  // The Mixer's knobs follow: marked, at the lane's place, and still under a hand.
  await read(`__vizi.sidePanel.show('mixer'), true`); await sleep(900);
  const pan = '#mixer-track0-pan', state = q => read(`(e => ({follows: e.classList.contains('follows'), text: e.querySelector('.val').textContent, said: e.getAttribute('aria-valuetext')}))(document.querySelector('${q}'))`);
  assert.ok(await read(`!!document.querySelector('${pan}')`), 'the first track\'s pan');
  assert.deepEqual(await state(pan), {follows: true, text: 'C', said: 'C, automated'});
  await fake.send({type: 'loop', action: 'locate', value: edit.points[1][0]}); await sleep(400);
  assert.equal((await state(pan)).text, 'R 100');
  const sent = async () => (await fake.messages('mixer')).length, before = await sent();
  const k = await read(`document.querySelector('${pan} .dial').getBoundingClientRect().toJSON()`);
  await page.mouse('mousePressed', k.x + 18, k.y + 18); await page.mouse('mouseMoved', k.x + 18, k.y + 60, {buttons: 1}); await page.mouse('mouseReleased', k.x + 18, k.y + 60); await sleep(200);
  assert.equal(await sent(), before); assert.equal((await state(pan)).text, 'R 100');
  await page.mouse('mouseMoved', k.x + 18, k.y + 18); await sleep(200);
  assert.match(await read(`document.querySelector('#side-panel .kit-display').textContent`), /pan.*automat/i);
  assert.equal((await state('#mixer-track1-pan')).follows, false);
  // The Sound panel's Reverb is the armed track's own in the Mixer: it follows too, and lets go with the lane.
  await rack({kind: 'lane', strip: {kind: 'track', track: 0}, to: 'reverb', points: [[0, .6]], revision: await read(`NoteDesktop.snapshot().audio.loop.revision`)}); await sleep(300);
  assert.deepEqual(await state('#mixer-track0-reverb'), {follows: true, text: '60%', said: '60%, automated'});
  await read(`__vizi.sidePanel.show('sound'), true`); await sleep(900);
  const room = '.sound-dial .kit-knob:has(#set-reverb)';
  assert.deepEqual(await state(room), {follows: true, text: '60%', said: '60%, automated'});
  await rack({kind: 'lane', strip: {kind: 'track', track: 0}, to: 'reverb', points: [], revision: await read(`NoteDesktop.snapshot().audio.loop.revision`)}); await sleep(300);
  assert.equal((await state(room)).follows, false);
  await read(`__vizi.sidePanel.show('mixer'), true`); await sleep(900);
  // Without its points the knob is its own again.
  await pick('track0', 'Pan'); await option('track0', 'Clear curve'); await sleep(200);
  assert.deepEqual(await state(pan), {follows: false, text: 'C', said: 'C'});
  // An effect that goes takes its lane off the row.
  await pickRate();
  await rack({kind: 'remove', strip: {kind: 'track', track: 0}, unit: 'phaser'}); await sleep(400);
  assert.equal(await words('track0'), 'Volume');
  assert.deepEqual(errors, []);
  console.log('PASS lanes of every control: menu, dots, one edit a drag, fades, shared channels, knobs that follow');
}, {width: 1440, height: 868});
