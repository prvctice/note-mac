// The Export window fits its fixed size (src/ui/export-window.ts), headless:
// muted headless Chrome, the fake desktop host, no app window, no sound. The main page exports (the menu bar's Export
// audio…) and the Export window's page opens as the native side opens it, at 460 x 264 (src-tauri/src/panels.rs
// EXPORT_WIDTH, EXPORT_HEIGHT), in each of its states: preparing, rendering held at 42 %, stopped, finished and failed,
// for a short song name and a long one. In each: nothing scrolls, nothing lies outside the window, the keys stand on
// one line with their words whole, the display is at least its one line tall and above the keys, its readings in lamps
// (to read at a glance), and its line prints a whole form or none (never an ellipsis).
//   node tests/desktop-ui/export-window-fit.mjs     (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify;
const failures = [], table = [];
const launched = await launch({root: ROOT, width: 1440, height: 900}), {page} = launched;
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0]); });
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud'}); await sleep(800);
  await fake.set({tempo: 100, loop: SONG}); await sleep(600);
  /** The fit, in the window's page. */
  const fit = win => win.eval(`(() => {
    const W = innerWidth, H = innerHeight, root = document.querySelector('.export-window'), out = [];
    const shown = e => !e.closest('[hidden]') && e.getClientRects().length > 0;
    const doc = document.documentElement;
    if (doc.scrollWidth > W || doc.scrollHeight > H || document.body.scrollHeight > H) out.push('it scrolls ' + doc.scrollWidth + 'x' + doc.scrollHeight);
    for (const e of root.querySelectorAll('*')) { if (!shown(e) || e.classList.contains('kit-sr')) continue; const r = e.getBoundingClientRect();
      if (r.left < -.5 || r.top < -.5 || r.right > W + .5 || r.bottom > H + .5) out.push('outside the window: ' + (e.id || e.className) + ' ' + [r.left, r.top, r.right, r.bottom].map(Math.round)); }
    const keys = [...root.querySelectorAll('.export-keys > .kit-key')].filter(shown), tops = new Set(keys.map(k => Math.round(k.getBoundingClientRect().top)));
    if (tops.size > 1) out.push('the keys wrap');
    for (const k of keys) { const l = k.querySelector('.kit-label'), r = k.getBoundingClientRect();
      if (l.scrollWidth > l.clientWidth + .5 || getComputedStyle(l).whiteSpace !== 'nowrap' && l.getClientRects().length > 1) out.push('a key cut: ' + k.textContent);
      if (Math.round(r.height) !== 36) out.push('a key not 36 tall: ' + k.textContent + ' ' + r.height); }
    const d = root.querySelector('.kit-display'), dr = d.getBoundingClientRect(), kr = keys[0]?.getBoundingClientRect();
    if (dr.height < 51) out.push('the display under one line: ' + dr.height);
    if (kr && dr.bottom > kr.top) out.push('the display over the keys');
    if (!/ lamps$/.test(d.dataset.graphic || '')) out.push('the readings not in lamps: ' + d.dataset.graphic);
    if ((d.dataset.hintShown || '').includes('…')) out.push('an ellipsis on its line: ' + d.dataset.hintShown);
    return {bad: out, keys: keys.map(k => k.textContent), display: Math.round(dr.width) + 'x' + Math.round(dr.height), graphic: d.dataset.graphic, line: d.dataset.hintShown};
  })()`);
  for (const name of ['Song', 'A long name for a song about the night drive home']) {
    if (name !== 'Song') await fake.songs({kind: 'rename', id: (await fake.state()).songs.current, name});
    await sleep(400);
    let asked = (await fake.state()).dialogs.export?.asked ?? 0, win = null;
    const open = async () => {
      await page.eval(`window.NoteDesktop.menu('export-audio'), true`);
      await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'export range'});
      await page.clickOn('.export-presets button[value=song]');
      await page.clickOn('dialog.export-range button.primary');
      await page.waitFor(`(d => !!d && d.asked > ${asked} && d.open)(__fakeDesktop.state().dialogs.export)`, {what: 'the Export window asked for', timeout: 10000});
      asked++;
      win = await fake.exportWindow(launched);
    };
    const at = async (state, test, what) => {
      await win.waitFor(`(e => !!e && (${test}))(document.getElementById('export-screen'))`, {what, timeout: 10000});
      await sleep(500);
      const f = await fit(win), tag = `${name.length > 10 ? 'long name' : 'short name'} ${state}`;
      table.push({at: tag, keys: f.keys.join(' · '), display: f.display, graphic: f.graphic, line: f.line, fail: f.bad.length});
      for (const b of f.bad) failures.push(tag + ': ' + b);
    };
    const close = async () => {
      await win.clickOn('#export-done');
      await page.waitFor(`!__fakeDesktop.state().dialogs.export.open`, {what: 'Done closes it'});
      await win.close(); win = null;
    };
    try {
      await fake.set({exportMs: 4000, exportHold: 'preparing', exportSheetMs: 0});
      await open();
      await at('preparing', `e.dataset.phase === 'preparing'`, 'preparing');
      await fake.set({exportHold: .42});
      await at('rendering', `e.dataset.percent === '42%'`, 'rendering at 42 %');
      await win.clickOn('#export-stop');
      await at('stopped', `e.dataset.state === 'stopped'`, 'stopped');
      await close();
      await fake.set({exportHold: null, exportMs: 0});
      await open();
      await at('finished', `e.dataset.state === 'finished'`, 'finished');
      { const shot = await win.send('Page.captureScreenshot', {format: 'png'}); if (process.env.SHOT) (await import('node:fs')).writeFileSync(process.env.SHOT, Buffer.from(shot.data ?? shot.result.data, 'base64')); }
      await close();
      await fake.set({exportMs: 300, exportFail: 'The file could not be written: the disk is full.'});
      await open();
      await at('failed', `e.dataset.state === 'failed'`, 'failed');
      await close();
    } catch (error) { failures.push(`${name}: ${error.message.split('\n')[0]}`); }
    finally { await fake.set({exportMs: 0, exportHold: null, exportFail: null}); if (win) await win.close(); }
  }
  if (errors.length) failures.push('page errors ' + J([...new Set(errors)]));
} finally { launched.close(); }
console.table(table);
if (failures.length) console.error(failures.join('\n'));
assert.deepEqual(failures, [], 'the Export window fits its size in every state');
console.log('PASS export window fit: preparing, rendering at 42 %, stopped, finished and failed, a short name and a long one, at 460 x 264: nothing scrolls or leaves the window, the keys on one line and whole, the display above them in lamps, no ellipsis on its line');
