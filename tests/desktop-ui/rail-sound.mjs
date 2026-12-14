// The sound key on the rail, and a scene that says nothing about itself (DIRECTION.md, The sound key; The scene says
// nothing about itself; both 2026-11-11), on the real desktop pages (the 960 × 680 and 1440 × 900 windows' pages,
// tests/lib/page-sizes.mjs) and the fake desktop host, headless, muted, no app window.
//   1. Sound on / off (#sound-toggle) is a key on the rail beside the transport's caps (after loop, in the rail's Tab
//      order), named "Sound", its state aria-pressed; nothing about sound stands over the scene.
//   2. Pressed off: the key prints the struck speaker on a face of the attention ink, and the Display's sound part says
//      that sound is off, in forms, for as long as it is; pressed on again, both go back.
//   3. Nothing over the scene describes a scene or how to play it: no first-run prompt, no how-to line on a change of
//      scene, no tour line.
// Pictures of the rail, on and off, in artifacts/usability/final/rail-sound/.
//   node tests/desktop-ui/rail-sound.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {pageOf, windowName} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const SHOTS = resolve(ROOT, 'artifacts/usability/final/rail-sound'); mkdirSync(SHOTS, {recursive: true});
const J = JSON.stringify, ok = t => console.log('ok', t);

for (const size of ['960x680', '1440x900']) {
  const pg = pageOf(size), name = windowName(pg);
  await withDesktopPage(async ({page, errors}) => {
    const read = e => page.eval(e);
    await sleep(1500);
    const shootRail = async file => {
      const r = await read(`(r => ({x: r.left, y: r.top, width: r.width, height: r.height}))(document.getElementById('instrument-rail').getBoundingClientRect())`);
      const {data} = await page.send('Page.captureScreenshot', {format: 'png', clip: {...r, scale: 1}});
      writeFileSync(resolve(SHOTS, `${pg.window}-${file}.png`), Buffer.from(data, 'base64'));
    };
    const key = () => read(`(b => { const r = b.getBoundingClientRect(), d = document.getElementById('rail-display').getBoundingClientRect();
      return {inRail: !!b.closest('#instrument-rail'), onScene: !!b.closest('#playback-controls'), label: b.getAttribute('aria-label'), pressed: b.getAttribute('aria-pressed'),
        laid: !b.classList.contains('rail-word'), box: [r.left, r.top, r.width, r.height].map(Math.round), inDisplay: r.left >= d.left - 1 && r.right <= d.right + 1 && r.top >= d.top - 1 && r.bottom <= d.bottom + 1}; })(document.getElementById('sound-toggle'))`);
    const display = () => read(`(d => ({shown: d.dataset.soundShown || '', label: d.getAttribute('aria-label') || ''}))(document.querySelector('#rail-display .note-display'))`);
    // The face of the key, sampled inside its corner (the glyph sits in the middle): [r, g, b].
    const face = () => read(`(() => { const c = document.querySelector('#rail-display canvas'), b = document.getElementById('sound-toggle').getBoundingClientRect(), d = c.getBoundingClientRect();
      const k = c.width / d.width, x = Math.round((b.left + b.width / 2 - d.left) * k), y = Math.round((b.top + 6 - d.top) * k);
      // The cap is 36 wide inside its 44 zone: its face is a few px in from the zone's middle column, near the top of the cap.
      const ctx = c.getContext('2d'); let best = [0, 0, 0];
      for (let dy = 0; dy < 10 * k; dy++) { const p = ctx.getImageData(x - Math.round(14 * k), y + dy, 1, 1).data; if (p[0] + p[1] + p[2] > best[0] + best[1] + best[2]) best = [p[0], p[1], p[2]]; }
      return best; })()`);

    // ---- 1. On the rail, beside the transport, in its Tab order; nothing about sound over the scene.
    await page.waitFor(`document.getElementById('sound-toggle')?.getAttribute('aria-pressed') === 'true'`, {what: 'sound on as the app opens'});
    const k = await key();
    assert.equal(k.inRail, true, name + ': the sound key is on the rail');
    assert.equal(k.onScene, false, name + ': not on the scene');
    assert.equal(k.label, 'Sound', name + ': named Sound');
    assert.equal(k.laid, true, name + ': laid over its cap in the Display (never dropped to the rail\'s words)');
    assert.equal(k.inDisplay, true, name + ': inside the Display: ' + J(k));
    assert.ok(k.box[2] >= 44, name + ': a 44 px target: ' + J(k.box));
    assert.equal(await read(`(() => { const all = [...document.querySelectorAll('#instrument-rail button')].filter(b => b.offsetParent && b.tabIndex >= 0); const i = all.indexOf(document.getElementById('display-loop')); return all[i + 1]?.id; })()`), 'sound-toggle', name + ': after loop in the rail\'s order');
    await read(`document.getElementById('display-loop').focus(), true`); await page.key('Tab');
    assert.equal(await read(`document.activeElement?.id`), 'sound-toggle', name + ': Tab from loop reaches it');
    await read(`document.activeElement.blur(), true`);
    const loopBox = await read(`(r => [r.left, r.right])(document.getElementById('display-loop').getBoundingClientRect())`);
    assert.ok(k.box[0] >= loopBox[1] - 1, name + ': at loop\'s right');
    const overScene = await read(`[...document.querySelectorAll('body *')].filter(e => e.childElementCount === 0 && /sound (on|off)/i.test(e.textContent) && e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden' && !e.closest('#instrument-rail, #side-panel, .kit-sr, .note-sr, [aria-hidden=true]')).map(e => e.id || e.className || e.tagName)`);
    assert.deepEqual(overScene, [], name + ': no words about sound over the scene');
    assert.equal(await read(`!!document.querySelector('#playback-controls #sound-toggle, #playback-controls svg')`), false, name + ': the scene\'s corner holds no sound control');
    assert.equal((await display()).shown, '', name + ': on: the Display names the instrument');
    const onFace = await face();
    await shootRail('on');

    // ---- 2. Off: the struck speaker on the attention face; the Display says so, in forms, while it lasts.
    { const b = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(document.getElementById('sound-toggle').getBoundingClientRect())`); await page.click(b.x, b.y); }
    await page.waitFor(`document.getElementById('sound-toggle').getAttribute('aria-pressed') === 'false'`, {what: name + ': pressed off'});
    await page.waitFor(`!!document.querySelector('#rail-display .note-display').dataset.soundShown`, {what: name + ': the Display says sound is off'});
    await sleep(500);
    const off = await display();
    assert.ok(['sound off', 'off'].includes(off.shown) || /^off · /.test(off.shown), name + ': the sound part\'s words: ' + J(off.shown));
    assert.match(off.label, /Sound off/, name + ': and the Display\'s name says it');
    const offFace = await face();
    await shootRail('off');
    assert.ok(offFace[0] > offFace[1] * 1.4 && offFace[0] > offFace[2] * 1.4, name + ': the key\'s face is the attention ink, red: ' + J(offFace) + ' (on: ' + J(onFace) + ')');
    assert.notDeepEqual(offFace, onFace, name + ': unlike its face while on');
    await sleep(1500);
    assert.equal((await display()).shown, off.shown, name + ': it lasts while sound is off');
    await shootRail('off');
    { const b = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(document.getElementById('sound-toggle').getBoundingClientRect())`); await page.click(b.x, b.y); }
    await page.waitFor(`document.getElementById('sound-toggle').getAttribute('aria-pressed') === 'true'`, {what: name + ': pressed on again'});
    await page.waitFor(`!document.querySelector('#rail-display .note-display').dataset.soundShown`, {what: name + ': the Display names the instrument again'});

    // ---- 3. The scene says nothing about itself.
    assert.equal(await read(`!!document.getElementById('hint') || !!document.getElementById('scene-tour')`), false, name + ': no first-run prompt or tour line');
    const before = await read(`__vizi.store.get().session.scene`);
    await read(`__vizi.shell.step(1), true`);
    await page.waitFor(`__vizi.store.get().session.scene !== ${J(before)}`, {what: name + ': another scene'});
    for (let t = 0; t < 1200; t += 200) {
      assert.equal(await read(`(l => l ? (l.classList.contains('is-showing') ? l.textContent : '') : '')(document.getElementById('scene-howto'))`), '', name + ': no how-to line on a change of scene');
      await sleep(200);
    }
    const howTos = await read(`window.NoteScenes.list.map(s => s.howTo)`);
    const shownText = await read(`[...document.querySelectorAll('body *')].filter(e => e.childElementCount === 0 && e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden' && +getComputedStyle(e).opacity > 0 && !e.closest('.kit-sr, .note-sr, .scene-sr, [aria-hidden=true]')).map(e => e.textContent.trim()).filter(Boolean)`);
    for (const line of [...howTos, 'Play A–K or touch the scene', 'Play A–K', 'Play the keys or touch the scene', 'Stay here']) assert.ok(!shownText.includes(line), name + ': not shown: ' + line);
    assert.deepEqual(errors, [], name + ': no page errors');
    ok(name + ': the sound key on the rail after loop, lit on; off, the attention face and "' + off.shown + '" on the Display; the scene says nothing about itself');
  }, {width: pg.width, height: pg.height});
}
console.log('PASS rail sound: the sound key on the rail at the 960 × 680 and 1440 × 900 windows, unmistakable when off; no words over the scene; pictures in ' + SHOTS);
