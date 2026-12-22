// The Sound panel's square on an instrument with fields of its own (mcp/feedback-1): a library definition's attitude
// and environment are what the square starts from and moves ({kind: 'own'}), never Worn cassette or Small wood room;
// the Reset key in the panel's head (and a double-click on the square) gives the instrument's own sound back, also for
// a track a song saved with shipped characters in it. The real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR profile. No app window, no sound.
//
//   node tests/desktop-ui/sound-square-own.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {ENGINE_TRACK_COUNT} from '../../src/platform/protocol.generated.js';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const key = (name, shift = true) => read(`document.getElementById('sound-square-plane').dispatchEvent(new KeyboardEvent('keydown', {key: '${name}', shiftKey: ${shift}, bubbles: true})), true`);
  const sounds = async () => (await fake.messages('soundFields')).map(m => m.action).filter(a => a.kind !== 'describe');
  await page.waitFor(`!!document.getElementById('sound-square-plane') && !!window.NoteDesktop.snapshot().soundFields`, {what: 'the square'});
  await read(`document.getElementById('audio-toggle').click(), true`);
  await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked' && !!document.getElementById('sound-square-plane').closest('#side-panel')`, {what: 'the square in the Sound panel'});
  // A hand-built library instrument (no pad or knobs of its own: the square shows) on Track 1; it has an attitude and
  // an environment of its own.
  const lib = await read(`window.NoteDesktop.snapshot().library`);
  await fake.set({library: {revision: lib.revision + 1, instruments: [...lib.instruments, {...lib.instruments[0], id: 'lullaby-test', name: 'Lullaby test', bundled: false, origin: 'builder', controls: [], description: 'A reed piano.'}]}});
  await page.waitFor(`!!document.querySelector('#instrument-buttons button.main[data-value="lullaby-test"]')`, {what: 'the library instrument listed'});
  await read(`document.querySelector('#instrument-buttons button.main[data-value="lullaby-test"]').click(), true`);
  await page.waitFor(`(s => (s.audio?.loop?.instruments?.[0] || s.audio?.instrument) === 'lullaby-test')(window.NoteDesktop.snapshot()) && !document.getElementById('sound-square').hidden`, {what: 'Track 1 on the library instrument, the square shown'});
  const instrument = 'lullaby-test';
  const fields = Array.from({length: ENGINE_TRACK_COUNT}, (_, t) => t === 0 ? {instrument, attitude: [.2, .3], environment: [.4, .6]} : {instrument: null, attitude: null, environment: null});
  await fake.set({soundFields: {instrumentFields: fields}});
  await page.waitFor(`(e => !!e && Math.abs(parseFloat(e.style.left) - 20) < 1e-6 && Math.abs(parseFloat(e.style.top) - 60) < 1e-6)(document.querySelector('#sound-square-plane .sound-dot'))`, {what: 'the point at the instrument\'s own axes'});
  assert.equal(await read(`document.getElementById('sound-square-reset').hidden`), true, 'nothing moved yet: no Reset');
  console.log('ok the square starts where the instrument\'s own fields are');

  await fake.clearCommands();
  await key('ArrowRight');
  await page.waitFor(`(t => !!t.attitude && !!t.environment)(window.NoteDesktop.snapshot().soundFields.tracks[0])`, {what: 'the track\'s fields'});
  await sleep(600);
  const sent = await sounds();
  assert.ok(!sent.some(a => a.kind === 'choose'), 'no character chosen: ' + JSON.stringify(sent));
  assert.deepEqual(sent.filter(a => a.kind === 'own').map(a => [a.track, a.field]), [[0, 'attitude'], [0, 'environment']], 'both fields are the instrument\'s own');
  const attitude = sent.filter(a => a.kind === 'axes' && a.field === 'attitude').at(-1);
  assert.ok(Math.abs(attitude.x - .3) < 1e-9 && Math.abs(attitude.y - .3) < 1e-9, 'the square moved the instrument\'s own attitude from its own axes: ' + JSON.stringify(attitude));
  const track = await read(`window.NoteDesktop.snapshot().soundFields.tracks[0]`);
  assert.equal(track.attitude.own, true); assert.equal(track.attitude.character, instrument);
  console.log('ok the first move takes the instrument\'s own attitude and environment and moves them, no shipped character');

  // Moved: Reset shows in the panel's head; pressed, the track's fields go (the instrument plays as it was made).
  await page.waitFor(`!document.getElementById('sound-square-reset').hidden && !!document.getElementById('sound-square-reset').closest('#side-panel')`, {what: 'Reset shown in the panel'});
  await fake.clearCommands();
  await read(`document.getElementById('sound-square-reset').click(), true`);
  await page.waitFor(`(t => !t.attitude && !t.environment)(window.NoteDesktop.snapshot().soundFields.tracks[0])`, {what: 'the fields given back'});
  assert.deepEqual((await sounds()).map(a => [a.kind, a.field, a.character]), [['choose', 'attitude', null], ['choose', 'environment', null]]);
  await page.waitFor(`document.getElementById('sound-square-reset').hidden`, {what: 'Reset gone again'});
  console.log('ok Reset gives the instrument\'s own sound back');

  // A song saved before the fix: the track holds Worn cassette and Small wood room. Reset is there; a double-click on
  // the square does the same.
  const saved = {attitude: {character: 'worn-cassette', axes: [.274, .35]}, environment: {character: 'small-wood-room', axes: [.559, .4]}};
  await fake.set({soundFields: {tracks: Array.from({length: ENGINE_TRACK_COUNT}, (_, t) => t === 0 ? saved : {})}});
  await page.waitFor(`!document.getElementById('sound-square-reset').hidden`, {what: 'Reset for the saved song'});
  await fake.clearCommands();
  await read(`document.getElementById('sound-square-plane').dispatchEvent(new MouseEvent('dblclick', {bubbles: true})), true`);
  await page.waitFor(`(t => !t.attitude && !t.environment)(window.NoteDesktop.snapshot().soundFields.tracks[0])`, {what: 'the shipped characters gone'});
  console.log('ok a saved track on Worn cassette comes back to the instrument\'s own sound (double-click)');

  // An instrument with no field of its own still starts from the shipped defaults.
  await fake.set({soundFields: {instrumentFields: Array.from({length: ENGINE_TRACK_COUNT}, () => ({instrument: null, attitude: null, environment: null}))}});
  await sleep(300); await fake.clearCommands();
  await key('ArrowRight');
  await page.waitFor(`!!window.NoteDesktop.snapshot().soundFields.tracks[0].attitude`, {what: 'the fields chosen'});
  const chosen = (await sounds()).filter(a => a.kind === 'choose').map(a => a.character);
  assert.ok(chosen.includes('worn-cassette'), 'shipped default for an instrument without fields: ' + JSON.stringify(chosen));
  console.log('ok an instrument without fields of its own keeps the shipped defaults');
  console.log(JSON.stringify({accepted: true}));
});
