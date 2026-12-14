// A library instrument whose newer version on disk was refused (an edit that does not validate) while the last good
// one plays on (native-audio library: status error, playing): the Sound panel's row stays playable and says "Last
// good", its title naming the problem and its JSON path, so the person and the assistant see it (mcp/feedback-1). The
// real desktop page on the fake desktop host (tests/lib/fake-desktop.mjs), muted headless Chrome. No window, no sound.
//
//   node tests/desktop-ui/library-last-good.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  await page.waitFor(`!!window.NoteDesktop.snapshot().library`, {what: 'the library'});
  await read(`document.getElementById('audio-toggle').click(), true`);
  await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`, {what: 'the Sound panel'});
  const lib = await read(`window.NoteDesktop.snapshot().library`);
  const base = {...lib.instruments[0], bundled: false, origin: 'builder', controls: [], description: 'A reed piano.'};
  await fake.set({library: {revision: lib.revision + 1, instruments: [...lib.instruments,
    {...base, id: 'kept-reed', name: 'Kept reed', status: 'error', playing: true,
     errors: [{file: 'definition.json', path: '$.attitude.chain[0].wow', message: 'evaluates to 3 at x = 1, above the maximum 1'}]},
    {...base, id: 'gone-reed', name: 'Gone reed', status: 'error', playing: false,
     errors: [{file: 'definition.json', path: '$.voice', message: 'missing'}]}]}});
  const row = id => `document.querySelector('#instrument-buttons button.main[data-value="${id}"]')`;
  await page.waitFor(`!!${row('kept-reed')} && !!${row('gone-reed')}`, {what: 'both rows'});
  const kept = await read(`(b => ({disabled: b.disabled, title: b.getAttribute('title') || '', text: b.closest('.kit-row').textContent}))(${row('kept-reed')})`);
  assert.equal(kept.disabled, false, 'the last good version still plays: choosable');
  assert.match(kept.text, /Last good/);
  assert.match(kept.title, /\$\.attitude\.chain\[0\]\.wow/);
  const gone = await read(`(b => ({disabled: b.disabled, text: b.closest('.kit-row').textContent}))(${row('gone-reed')})`);
  assert.equal(gone.disabled, true);
  assert.match(gone.text, /Not playing/);
  console.log('ok a refused edit says Last good with its problem; the last good version stays playable');
  console.log(JSON.stringify({accepted: true}));
});
