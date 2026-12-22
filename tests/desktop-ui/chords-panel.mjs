// The Chords panel's bass (src/ui/chords.ts buildChordsPage; the engine's side: rust/src/chords/bass.rs) on the real
// desktop page and the fake desktop host, then on the website: muted headless Chrome, its own $TMPDIR profile, no
// window, no sound.
//   - Off by default: a Bass row (Off, Root, Fifth, Walking) under the MIDI keyboard's low octave, no Sound row, and
//     the engine told `bass: 'off'`.
//   - A choice reaches the engine at once with every other chord setting as it was, brings the Sound row (Bass, Pocket
//     Bass), shows in the display, and is kept across a reload; Off takes the Sound row away and keeps the sound chosen.
//   - Nothing else in the panel moves when it is chosen, and no control is cut off, at 1440 x 868 and 1024 x 640.
//   - Settings saved by an earlier version, or holding nonsense, open with the bass off.
//   - The website has no Chords panel, and so no bass row.
//   node tests/desktop-ui/chords-panel.mjs        (needs the TypeScript build; SHOTS=<dir> keeps the pictures)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const SHOTS = process.env.SHOTS;
const J = JSON.stringify;
const ok = text => console.log('ok', text);
let page, close, fake;
const errors = [];
async function browser(width, height) {
  close?.();
  ({page, close} = await launch({root: ROOT, width, height}));
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
}
const read = expression => page.eval(expression);
const shot = async name => {
  if (!SHOTS) return;
  mkdirSync(SHOTS, {recursive: true});
  const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
  writeFileSync(resolve(SHOTS, name + '.png'), Buffer.from(data, 'base64'));
};
const group = name => `document.querySelector('#side-panel [role=radiogroup][aria-label=${J(name)}]')`;
const chosen = name => read(`${group(name)}.querySelector('[aria-checked=true]').textContent`);
const visible = name => read(`!!${group(name)}?.getClientRects().length`);
const choose = async (name, option) => {
  const at = await read(`(b => { b.scrollIntoView({block: 'nearest'}); const r = b.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; })([...${group(name)}.querySelectorAll('[role=radio]')].find(b => b.textContent === ${J(option)}))`);
  await page.click(at.x, at.y); await sleep(400);
};
const sent = async () => (await fake.messages('chords')).at(-1).settings;
const status = () => read(`document.getElementById('side-panel-status').textContent`);
const open = async () => {
  await fake.boot({query: 'deal=sunny'}); await sleep(1200);
  await page.waitFor(`!!document.getElementById('chords-edit')`, {what: 'the plate\'s Edit key'});
  // A reload opens the panel that was open.
  if (await read(`__vizi.sidePanel.shows('chords')`) !== 'docked') { await page.clickOn('#chords-edit'); await sleep(600); }
  assert.equal(await read(`__vizi.sidePanel.shows('chords')`), 'docked', 'the Edit key opens the Chords panel');
};
/** Every control's place in the panel's page, the bass row's own apart, from the page's top left. */
const places = () => read(`(el => { const o = el.getBoundingClientRect(); return [...el.querySelectorAll('.kit-key, .sh, .lab, .fall')].filter(n => n.getClientRects().length && !n.closest('.bass-zone')).map(n => { const r = n.getBoundingClientRect(); return [n.textContent, Math.round(r.left - o.left), Math.round(r.top - o.top), Math.round(r.width), Math.round(r.height)]; }); })(document.querySelector('#side-panel .chords-page'))`);
/** Keys whose words do not fit them, and keys the panel's body cannot bring into view. */
const cutOff = () => read(`(() => { const page = document.querySelector('#side-panel .chords-page'); let body = page; while (body && !/auto|scroll/.test(getComputedStyle(body).overflowY)) body = body.parentElement;
  const wide = [...page.querySelectorAll('.kit-key')].filter(b => b.getClientRects().length && (b.scrollWidth > b.clientWidth + 1 || b.getBoundingClientRect().right > page.getBoundingClientRect().right + 1)).map(b => b.textContent);
  return {wide, scrolls: body ? body.scrollHeight - body.clientHeight : 0, reach: body ? page.getBoundingClientRect().bottom - body.getBoundingClientRect().top + body.scrollTop - body.scrollHeight : 0}; })()`);

try {
  for (const [width, height] of [[1440, 868], [1024, 640]]) {
    const size = width + 'x' + height;
    await browser(width, height);
    fake = await installFakeDesktop(page);
    await open();
    assert.equal(await chosen('Bass'), 'Off', size + ': off by default');
    assert.equal(await visible('Bass sound'), false, size + ': no sound to choose while it is off');
    assert.deepEqual([(await sent()).bass, (await sent()).bassSound], ['off', 'bass'], size + ': the engine is told');
    assert.doesNotMatch(await status(), /bass/, size + ': the display says nothing of it');
    const before = await places(), first = await sent();
    await shot(`chords-${size}-off`);

    for (const [word, value] of [['Root', 'root'], ['Fifth', 'fifth'], ['Walking', 'walking']]) {
      await choose('Bass', word);
      assert.equal(await chosen('Bass'), word);
      assert.deepEqual(await sent(), {...first, bass: value}, `${size}: ${word} reaches the engine, nothing else with it`);
      assert.equal(await visible('Bass sound'), true, size + ': its sound');
    }
    assert.deepEqual(await places(), before, size + ': nothing else in the panel moves');
    const cut = await cutOff();
    assert.deepEqual(cut.wide, [], size + ': every key shows its whole name');
    assert.ok(cut.reach <= 1, size + ': the last row can be reached: ' + J(cut));
    await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 40, 200); await sleep(300);
    assert.match(await status(), /bass walking/, size + ': the display names it');
    await read(`${group('Bass sound')}.scrollIntoView({block: 'nearest'}), true`); await sleep(200);
    await shot(`chords-${size}-walking`);
    await choose('Bass sound', 'Pocket Bass');
    assert.deepEqual(await sent(), {...first, bass: 'walking', bassSound: 'pocketBass'});
    await choose('Bass', 'Off');
    assert.equal(await visible('Bass sound'), false);
    assert.deepEqual(await sent(), {...first, bassSound: 'pocketBass'}, size + ': Off keeps the sound chosen');
    ok(`${size}: Off, Root, Fifth and Walking, its sound only while it plays, nothing else moves` + (cut.scrolls > 0 ? ` (the panel scrolls ${Math.round(cut.scrolls)} px)` : ''));
  }

  // The keyboard moves the choice as in every selector.
  await choose('Bass', 'Root');
  await page.key('ArrowRight'); await sleep(300);
  assert.equal(await chosen('Bass'), 'Fifth', 'an arrow key moves the choice');

  // Kept across a reload.
  await sleep(600);
  await open();
  assert.equal(await chosen('Bass'), 'Fifth'); assert.equal(await chosen('Bass sound'), 'Pocket Bass');
  assert.deepEqual([(await sent()).bass, (await sent()).bassSound], ['fifth', 'pocketBass'], 'the engine is told at the start');
  ok('an arrow key moves it; kept across a reload, and sent at the start');

  // Settings of an earlier version, and nonsense.
  for (const chords of [{performance: 'arp', latch: true}, {performance: 'arp', latch: true, bass: 'slap', bassSound: 7}]) {
    await read(`(s => { s.settings.chords = ${J(chords)}; __vizi.store.commitSettings({now: true}); return true; })(__vizi.store.get())`); await sleep(700);
    await open();
    const s = await sent();
    assert.deepEqual([s.performance, s.latch, s.bass, s.bassSound], ['arp', true, 'off', 'bass'], 'opens with the bass off: ' + J(chords));
  }
  ok('settings of an earlier version, and nonsense in them, open with the bass off');

  // The website.
  await browser(1440, 868);
  await page.goto(page.url('index.html?test&mute=1&welcome=0&scene=cloud'));
  await page.waitFor(`!!window.__vizi?.sidePanel`, {what: 'the website', timeout: 30000}); await sleep(500);
  assert.equal(await read(`!!document.getElementById('chords-edit') || !!document.querySelector('.chords-page') || !!document.querySelector('[aria-label="Bass sound"]')`), false, 'the website has no chords, and no bass row');
  ok('the website leaves it out');

  assert.deepEqual(errors, [], 'no errors on the page');
  console.log('PASS the Chords panel\'s bass');
} finally { close?.(); }
