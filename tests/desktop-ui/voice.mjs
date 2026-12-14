// Alerts and toasts (docs/ui-pass/DIRECTION.md, Alerts and toasts; usability stage H): on the real desktop page and the
// fake desktop host, muted headless Chrome. With the Tracks band open and with it closed:
//   - a refusal is a native alert (desktop_alert) attached to the window that asked, its sentence and what to do next:
//     File → Export audio… with nothing recorded; Arm with the input in use by another app;
//   - news is a toast (#note-toasts .note-toast): in the page's top layer at the top centre of the scene, over neither the
//     panel nor the band nor the keys, the casing with a hairline and a shadow; it holds about 4 s (longer while the pointer
//     is over it) and goes; at most two stack: a track clear (⋯ → Clear Track 1), an undo from the menu bar;
//   - no line is laid out in the band or on the scene any more (no .tracks-held, #scene-status never visible).
// Pictures: a toast, and the alert the page asks the native side for, in artifacts/usability/final/messages/.
//   node tests/desktop-ui/voice.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {STRIP} from '../lib/page-sizes.mjs';

// The song with Track 2 empty (an audio track needs an empty track).
const ONE = {...SONG, layers: SONG.layers.filter(l => l.track === 0)};
const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const SHOTS = resolve(ROOT, 'artifacts/usability/final/messages'); mkdirSync(SHOTS, {recursive: true});
const J = JSON.stringify;
const ok = t => console.log('ok', t);
const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
const read = e => page.eval(e);
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud'}); await sleep(1200);
  const shoot = async name => { const {data} = await page.send('Page.captureScreenshot', {format: 'png'}); writeFileSync(resolve(SHOTS, name + '.png'), Buffer.from(data, 'base64')); };
  /** Every visible element on the page whose own text holds the phrase, except toasts (the place news goes). */
  const inLayout = phrase => read(`(() => { const out = [];
    for (const e of document.querySelectorAll('body *')) {
      if (e.closest('#note-toasts, .kit-sr, .note-sr, .tracks-status') || ![...e.childNodes].some(n => n.nodeType === 3 && n.textContent.includes(${J(phrase)}))) continue;
      const r = e.getBoundingClientRect(), s = getComputedStyle(e);
      if (!r.width || !r.height || s.visibility === 'hidden' || +s.opacity === 0 || e.closest('[hidden]')) continue;
      out.push(e.id ? '#' + e.id : '.' + [...e.classList].join('.'));
    }
    return out; })()`);
  const alerts = async () => (await fake.state()).alerts;
  const alerted = async (re, what) => {
    let list = [];
    for (let i = 0; i < 60; i++) { list = await alerts(); if (list.some(a => re.test(a.message + ' ' + (a.detail || '')))) break; await sleep(50); }
    const a = list.find(x => re.test(x.message + ' ' + (x.detail || '')));
    assert.ok(a, what + ': a native alert ' + J(list));
    return a;
  };
  const toasted = async (re, what) => {
    await page.waitFor(`[...document.querySelectorAll('#note-toasts .note-toast')].some(t => ${re}.test(t.textContent))`, {what: what + ': a toast'});
    return read(`(() => { const t = [...document.querySelectorAll('#note-toasts .note-toast')].find(t => ${re}.test(t.textContent)), r = t.getBoundingClientRect(), s = getComputedStyle(t);
      const layer = document.getElementById('note-toasts'), box = id => { const e = document.querySelector(id); if (!e || e.hidden) return null; const b = e.getBoundingClientRect(); return b.width && b.height ? b : null; };
      const over = b => b && r.left < b.right && r.right > b.left && r.top < b.bottom && r.bottom > b.top;
      return {text: t.textContent, top: layer.matches(':popover-open'), box: [Math.round(r.left), Math.round(r.top), Math.round(r.right), Math.round(r.bottom)],
        shadow: s.boxShadow, overPanel: over(box('#side-panel')), overBand: over(box('#tracks-band')), overRail: over(box('#instrument-rail')), overKeys: over(box('#console'))}; })()`);
  };
  const floats = (t, what) => {
    assert.ok(t.top, what + ': in the top layer');
    assert.match(t.shadow, /rgba\(0, 0, 0/, what + ': it casts a shadow (it floats)');
    assert.ok(!t.overPanel && !t.overBand && !t.overRail && !t.overKeys, what + ': over the scene only ' + J(t));
    assert.ok(t.box[1] >= STRIP && t.box[1] <= STRIP + 24, what + ': at the top, under the title strip ' + J(t.box));
  };
  const band = async on => {
    for (let i = 0; i < 3 && await read(`document.body.classList.contains('tracks-open')`) !== on; i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    assert.equal(await read(`document.body.classList.contains('tracks-open')`), on);
  };
  const gone = () => page.waitFor(`!document.querySelector('#note-toasts .note-toast')`, {what: 'every toast gone', timeout: 12000});
  assert.equal(await read(`!!document.querySelector('.tracks-held')`), false, 'no line laid out in the band');
  await read(`__vizi.sidePanel.show('play'), true`); await sleep(800);
  for (const open of [true, false]) {
    const tag = open ? 'band open' : 'band closed';
    // ---- The menu bar's refusal: export with nothing recorded.
    await read(`__vizi.looper.clear(), true`).catch(() => {}); await sleep(600);
    await gone(); await band(open);
    const before = (await alerts()).length;
    await read(`window.NoteDesktop.menu('export-audio'), true`);
    const a = await alerted(/Record something before exporting/, tag + ': the export refusal');
    assert.equal(a.from, 'main', 'attached to the window that asked');
    assert.deepEqual(await inLayout('Record something'), [], tag + ': nothing laid out in the page');
    ok(tag + ': File → Export audio… with nothing recorded is a native alert: ' + J(a));
    // ---- The arm refusal: the input is in use by another app; it says what to do.
    await fake.set({loop: ONE}); await sleep(800);
    await fake.send({type: 'trackKind', track: 1, kind: 'audio'}); await sleep(500);
    await fake.set({armFails: {error: 'The input is in use by another app.'}});
    if (open) {
      await page.waitFor(`!document.querySelector('.tracks-head[data-track="1"] .tracks-arm').hidden`, {what: 'Arm on Track 2'});
      await page.clickOn('.tracks-head[data-track="1"] .tracks-arm');
    } else {
      await read(`__vizi.looper.arm(1), true`); await sleep(300);
      await page.clickOn('#display-record');
    }
    const arm = await alerted(/in use by another app/, tag + ': the arm refusal');
    assert.equal(arm.message, 'The input is in use by another app.', 'the sentence as the message');
    assert.equal(arm.detail, 'Close it there, then Arm again.', 'what to do next as the informative text');
    assert.deepEqual(await inLayout('in use by another app'), [], tag + ': nothing laid out in the page');
    ok(tag + ': the arm refusal is a native alert with what to do next');
    if (open && before === 0) {
      // A picture of what the page asks the native side for (the request, as the alert's two lines).
      writeFileSync(resolve(SHOTS, 'alert-request.json'), J({command: 'desktop_alert', request: {message: arm.message, detail: arm.detail, kind: arm.kind}}, null, 2) + '\n');
    }
    await fake.set({armFails: null, audioTracks: {input: {armed: false, open: false, error: null}}});
    if (!open && await read(`document.getElementById('display-record').getAttribute('aria-label')`) !== 'Record') await page.clickOn('#display-record');
    await fake.send({type: 'trackKind', track: 1, kind: 'midi'}); await sleep(400);
    await gone();
    // ---- News: a track clear (band open: ⋯ → Clear Track 1); band closed: its undo from the menu bar.
    if (open) {
      await page.clickOn('.tracks-head[data-track="0"] .tracks-more');
      await page.waitFor(`!!document.querySelector('.kit-pop [role=menu] [data-label="Clear Track 1"]')`, {what: 'Clear Track 1'});
      await page.clickOn('.kit-pop [role=menu] [data-label="Clear Track 1"]');
      const t = await toasted('/Track 1 cleared/', tag + ': the track clear');
      floats(t, tag + ' clear'); await sleep(250); await shoot('toast-band-open');
      assert.deepEqual(await inLayout('Track 1 cleared'), [], tag + ': nothing laid out in the page');
      // It holds while the pointer is over it, then goes about 4 s after it shows.
      const c = await read(`(r => [r.left + r.width / 2, r.top + r.height / 2])(document.querySelector('#note-toasts .note-toast').getBoundingClientRect())`);
      await page.mouse('mouseMoved', c[0], c[1]); await sleep(5000);
      assert.equal(await read(`!!document.querySelector('#note-toasts .note-toast')`), true, 'it stays while the pointer is over it');
      await page.mouse('mouseMoved', 1300, 500); await gone();
      ok(tag + ': Clear Track 1 is a toast over the scene\'s top, floating; it stays under the pointer, then goes');
    } else {
      await read(`window.NoteDesktop.menu('undo'), true`);
      const t = await toasted('/./', tag + ': the undo');
      floats(t, tag + ' undo'); await shoot('toast-band-closed');
      assert.deepEqual(await inLayout(t.text.slice(0, 12)), [], tag + ': nothing laid out in the page');
      // At most two stack.
      for (const n of [1, 2, 3]) await read(`import('/src/ui/notify.js').then(m => m.toast('News ' + ${n}))`);
      await sleep(300);
      assert.equal(await read(`document.querySelectorAll('#note-toasts .note-toast:not(.leaving)').length`), 2, 'at most two stack');
      await gone();
      ok(tag + ': Edit → Undo is a toast: ' + J(t.text) + '; at most two stack');
    }
  }
  assert.equal(await read(`(e => !e || e.hidden || e.classList.contains('note-sr'))(document.getElementById('scene-status'))`), true, 'the scene has no visible line');
  console.log('PASS alerts and toasts: refusals are native alerts with what to do next, news is a floating toast over the scene, nothing laid out in the band or on the scene');
} finally { close(); }
