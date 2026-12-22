// The sound key on the rail, and a scene that says nothing about itself (The scene says
// nothing about itself), on the real desktop pages (the 960 × 680 and 1440 × 900 windows' pages,
// tests/lib/page-sizes.mjs) and the fake desktop host, headless, muted, no app window.
//   1. Sound on / off (#sound-toggle) is a key on the rail beside the transport's caps (after loop, in the rail's Tab
//      order), named "Sound", its state aria-pressed; nothing about sound stands over the scene.
//   2. Pressed off: the key prints the struck speaker on a face of the attention ink, and the Display's sound part says
//      that sound is off, in forms, for as long as it is; pressed on again, both go back.
//   3. Nothing over the scene describes a scene or how to play it: no first-run prompt, no how-to line on a change of
//      scene, no tour line.
//   4. While the armed track cannot be heard (master or its fader at the floor, muted, soloed out), the Display's sound
//      part says why in the attention ink and the rail's Mixer key turns to it, named with the reason, until it is put
//      right; "sound off" comes first; nothing on the rail moves. Playing into it says one line, again after 20 s; the
//      player's own Mute says none (src/ui/unheard-notice.ts).
// Pictures of the rail, on and off, in artifacts/usability/final/rail-sound/.
//   node tests/desktop-ui/rail-sound.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {pageOf, windowName} from '../lib/page-sizes.mjs';
import {unheard, songUnheard} from '../../src/ui/unheard.js';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const SHOTS = resolve(ROOT, 'artifacts/usability/final/rail-sound'); mkdirSync(SHOTS, {recursive: true});
const J = JSON.stringify, ok = t => console.log('ok', t);

// ---- Why a strip cannot be heard (src/ui/unheard.ts).
{
  const strip = (o = {}) => ({level: 0, muted: false, soloed: false, music: false, ...o});
  const mix = (tracks, o = {}) => ({master: 0, tracks, drums: null, floor: -60, ...o});
  const why = (m, id = 0) => unheard(m, id)?.cause ?? null;
  assert.equal(why(mix([strip(), strip()])), null, 'nothing wrong');
  assert.equal(why(mix([strip({level: -59.9})])), null, 'quiet is not off');
  assert.equal(why(mix([strip({level: -60, muted: true})], {master: -60})), 'master', 'the master first');
  assert.equal(why(mix([strip({level: -60, muted: true})])), 'level', 'then the fader');
  assert.equal(why(mix([strip({muted: true}), strip({soloed: true})])), 'muted', 'then mute');
  assert.deepEqual(unheard(mix([strip(), strip({soloed: true})]), 0), {cause: 'solo', strip: 0, by: [1]}, 'soloed out');
  assert.equal(why(mix([strip({soloed: true}), strip({soloed: true})])), null, 'soloed itself');
  assert.deepEqual(unheard(mix([strip()], {drums: strip({soloed: true})}), 0).by, ['drums'], 'the drums\' solo');
  assert.equal(why(mix([strip({soloed: true})], {drums: strip()}), 'drums'), 'solo', 'and the drums under a track\'s');
  assert.equal(songUnheard(mix([strip(), strip()], {master: -60})), false, 'an empty song');
  assert.equal(songUnheard(mix([strip({music: true, muted: true}), strip({music: true})])), false, 'one part still plays');
  assert.equal(songUnheard(mix([strip({music: true, muted: true}), strip()], {drums: strip({music: true, level: -60})})), true, 'every part silent');
  ok('the reasons: master, fader, mute, solo, in that order; the song silent only when every part is');
}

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
    assert.equal(await read("document.getElementById('audio-toggle').getAttribute('aria-label')"), 'Sound panel', 'instrument settings and sound output have distinct names');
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
// ---- 4. What is played cannot be heard.
for (const size of ['960x680', '1440x900']) {
  const pg = pageOf(size), name = windowName(pg);
  await withDesktopPage(async ({page, fake, errors}) => {
    const read = e => page.eval(e);
    await sleep(1500);
    const one = {version: 2, length: 16, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', 'note-bells'],
      layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}]}, {track: 1, notes: [{beat: 4, duration: 1, midi: 48, velocity: .7}]}]};
    await fake.set({loop: one}); await sleep(600);
    const shown = () => read(`document.querySelector('#rail-display .note-display').dataset.soundShown || ''`);
    const label = () => read(`document.getElementById('mixer-toggle').getAttribute('aria-label')`);
    const lines = () => read(`(window.__noteSaid || []).filter(s => s.kind === 'toast' && /silent|no volume|is muted/.test(s.text)).map(s => s.text)`);
    const rail = () => read(`[...document.querySelectorAll('#instrument-rail button')].map(b => { const r = b.getBoundingClientRect(); return [b.id, Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)]; })`);
    // The reddest pixel of the Mixer key's face, near its corner, and whether its glyph holds the attention ink.
    const keyInk = () => read(`(() => { const c = document.querySelector('#mixer-toggle canvas'); const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let red = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 200 && d[i + 1] > 60 && d[i + 1] < 160 && d[i + 2] > 50 && d[i + 2] < 150) red++; return red; })()`);
    const play = async () => { await read(`__vizi.bus.on({source: 'facade', midi: 60, velocity: .7}), true`); await sleep(120); await read(`__vizi.bus.off({source: 'facade', midi: 60}), true`); await sleep(120); };
    const mixer = async patch => { await read(`__vizi.mixer.set(${J(patch[0])}, ${J(patch[1])}), true`); await sleep(500); };
    const fine = async what => {
      await page.waitFor(`!document.querySelector('#rail-display .note-display').dataset.soundShown && !document.getElementById('mixer-toggle').hasAttribute('aria-label')`, {what: name + ': ' + what + ': back to the instrument'});
      await sleep(400); assert.equal(await keyInk(), 0, name + ': ' + what + ': the Mixer key is itself again');
    };
    const says = async (word, key, what) => {
      await page.waitFor(`document.getElementById('mixer-toggle').getAttribute('aria-label') === ${J(key)}`, {what: name + ': ' + what});
      await sleep(400);
      const s = await shown(); assert.ok(s === word || s.startsWith(word + ' · '), name + ': ' + what + ': the sound part says ' + J(word) + ': ' + J(s));
      assert.ok(await keyInk() > 4, name + ': ' + what + ': the Mixer key in the attention ink');
      assert.deepEqual(await rail(), laid, name + ': ' + what + ': nothing on the rail moves');
    };
    await fine('as opened');
    const laid = await rail();
    await play();
    assert.deepEqual(await lines(), [], name + ': a track that can be heard says nothing');

    await mixer(['track0', {level: -60}]);
    await says('no volume', 'Mixer: Track 1 has no volume', 'the fader at the floor');
    assert.deepEqual(await lines(), [], name + ': no line before the player plays');
    await play(); await play(); await play();
    assert.deepEqual(await lines(), ['Track 1 has no volume. Raise its fader in the Mixer.'], name + ': one line, not one a note');
    await read(`(() => { const real = performance.now.bind(performance); window.__later = () => { performance.now = () => real() + 21000; }; window.__now = () => { performance.now = real; }; window.__later(); })()`);
    await play(); await read(`window.__now(), true`);
    assert.equal((await lines()).length, 2, name + ': still playing into it 20 s on, it is said again');

    // Sound off comes first.
    await page.clickOn('#sound-toggle'); await sleep(500);
    assert.match(await shown(), /^(sound off$|off)/, name + ': sound off comes first');
    await play(); assert.equal((await lines()).length, 2, name + ': and says so itself');
    await page.clickOn('#sound-toggle'); await sleep(500);
    assert.match(await shown(), /^no volume/, name + ': on again, the reason is back');

    // Open, the key keeps its open face and its red glyph.
    await page.clickOn('#mixer-toggle'); await sleep(600);
    assert.equal(await read(`document.getElementById('mixer-toggle').getAttribute('aria-expanded')`), 'true');
    assert.ok(await keyInk() > 4, name + ': open, the key still reads red');
    await page.clickOn('#mixer-toggle'); await sleep(600);
    await mixer(['track0', {level: 0}]); await fine('the fader raised');

    await mixer(['master', {level: -60}]);
    await says('no volume', 'Mixer: the master has no volume', 'the master at the floor');
    await play(); assert.equal((await lines()).at(-1), 'The master has no volume. Raise its fader in the Mixer.');
    await mixer(['master', {level: 0}]); await fine('the master raised');

    await read(`__vizi.looper.mute(0, true), true`);
    await says('muted', 'Mixer: Track 1 is muted', 'muted');
    await play(); assert.equal((await lines()).at(-1), 'Track 1 is muted. Turn off Mute on the track to hear it.');
    await read(`__vizi.looper.mute(0, false), true`); await fine('unmuted');

    await read(`__vizi.looper.solo(1, true), true`);
    await says('solo on', 'Mixer: Track 2 is soloed, Track 1 is silent', 'soloed out');
    await play(); assert.equal((await lines()).at(-1), 'Track 2 is soloed, so Track 1 is silent. Turn off Solo on Track 2 to hear both.');
    await read(`__vizi.looper.solo(1, false), true`); await fine('solo off');

    // Another track muted is ordinary; every part silent is not, though the armed (empty) track can be heard.
    await read(`__vizi.looper.mute(1, true), true`); await sleep(600); await fine('another track muted');
    await fake.set({loop: {...one, muted: [true, false], layers: [one.layers[0]]}}); await read(`__vizi.looper.arm(1), true`); await sleep(800);
    assert.equal(await shown(), '', name + ': the armed track can be heard');
    assert.equal(await label(), 'Mixer: nothing in the song can be heard', name + ': every part silent');
    assert.ok(await keyInk() > 4, name + ': the Mixer key says it');

    // A song opened muted shows it at once, with no line until played.
    const before = (await lines()).length;
    await read(`__vizi.looper.arm(0), true`); await fake.set({loop: {...one, muted: [true, false]}});
    await says('muted', 'Mixer: Track 1 is muted', 'a song that opens muted');
    assert.equal((await lines()).length, before, name + ': no line until the player plays');
    await read(`__vizi.looper.mute(0, false), true`); await fine('unmuted again');

    // The player's own Mute in the Mixer: shown, never said.
    await page.clickOn('#mixer-toggle'); await sleep(600);
    await page.clickOn('#side-panel button[aria-label="Track 1 mute"]'); await sleep(500);
    assert.match(await shown(), /^muted/, name + ': their own Mute shows');
    await play(); assert.equal((await lines()).length, before, name + ': and is not said back to them');
    assert.deepEqual(errors, [], name + ': no page errors');
    ok(name + ': no volume, master, muted and solo on the Display and the Mixer key; sound off first; one line when played; their own Mute quiet');
  }, {width: pg.width, height: pg.height});
}
console.log('PASS rail sound: the sound key on the rail at the 960 × 680 and 1440 × 900 windows, unmistakable when off; no words over the scene; pictures in ' + SHOTS);
