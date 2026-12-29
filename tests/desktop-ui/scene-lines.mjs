// The scene's status line while the band is closed, headless: the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), in muted headless Chrome with its own $TMPDIR profile. No app window, no sound.
//   1. News (a toast: a copy) keeps its moment while a take records: the transport's state, said anew every bar
//      ("Recording Track 1 · bar 3"), is spoken and printed nowhere, and never cuts the toast short.
//   2. A held line (sound breaking up, work not read yet) stays while passing ones come and go.
//
//   node tests/desktop-ui/scene-lines.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, ARRANGE} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const status = () => read(`(window.__noteLast?.() ?? '')`);
  await sleep(800);
  // 200 BPM: a bar every 1.2 s, well inside a passing line's 3.2 s.
  await fake.set({tempo: 200, loop: ARRANGE});
  assert.notEqual(await read(`document.querySelector('#tracks-toggle').getAttribute('aria-expanded')`), 'true', 'the band is closed');
  await fake.send({type: 'loop', action: 'record'});
  await page.waitFor(`window.__fakeDesktop.state().publication?.state === 'overdubbing' && !window.__fakeDesktop.state().publication?.countIn`, {timeout: 8000, what: 'an overdub past its count-in'});
  await page.waitFor(`/bar/.test((window.__noteLast?.() ?? ''))`, {timeout: 4000, what: 'the transport\'s bar line'});
  const words = 'Copied 2 notes';
  await read(`__vizi.shell.say(${J(words)})`);
  // News is a toast of its own (notify.ts): the recording's state, said anew every bar, is spoken, printed nowhere, and
  // never cuts the toast short.
  const shown = () => read(`[...document.querySelectorAll('#note-toasts .note-toast:not(.leaving)')].map(t => t.textContent).join('|')`);
  const seen = new Set();
  for (let t = 0; t < 2600; t += 100) { seen.add(await shown()); await sleep(100); }
  assert.deepEqual([...seen], [words], 'the toast stays its moment over two bars: ' + J([...seen]));
  assert.ok(await read(`(window.__noteSaid || []).filter(e => e.kind === 'state' && /bar/.test(e.text)).length >= 2`), 'the bar states went on meanwhile');
  // A held line says what is still so: passing ones never push it out (two of them, then the newest beside it).
  await read(`import('/src/ui/notify.js').then(m => { m.toast('still so', {key: 'held-test', hold: true}); for (const t of ['one', 'two', 'three']) m.toast(t); return true; })`);
  await sleep(400);
  assert.equal(await shown(), 'still so|three', 'the held line stays');
  await read(`import('/src/ui/notify.js').then(m => (m.dismiss('held-test'), true))`);
  console.log('ok 1. "' + words + '" stays a toast over two bars of the overdub; the bar states are spoken, not printed: ' + J(await status()));
  await fake.send({type: 'loop', action: 'stop'});
  assert.deepEqual(errors, []);
  console.log(J({accepted: true}));
});
