// A 24-bar cycle inside a 49-bar timeline. Exercise the real desktop page on
// a muted fixture host. Only the render request should change during export.
import assert from 'node:assert/strict';
import {writeFileSync} from 'node:fs';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const song = {version: 7, length: 196, endSet: true, cycle: [0, 96],
  instruments: ['note-organ'], kinds: ['midi'], muted: [false], soloed: [false], quantize: [0],
  layers: [{track: 0, span: [0, 16], loopEnd: 108, notes: [{beat: 0, duration: 1, midi: 65, velocity: .65}]}]};
await withDesktopPage(async ({page, fake, errors}) => {
  const read = s => page.eval(s);
  const shot = async name => {
    if (!process.env.NOTE_SHOTS) return;
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(process.env.NOTE_SHOTS + '/' + name + '.png', Buffer.from(data, 'base64'));
  };
  await fake.set({loop: song, tempo: 120, exportSheet: 'cancel'});
  await page.waitFor('__vizi.looper.length === 196', {what: 'a 49-bar song'});
  await sleep(800);
  await page.clickOn('#tracks-toggle'); await sleep(800);
  await read('__vizi.timeline.zoomFit(), true'); await sleep(300);
  const initial = await read('__vizi.looper.snapshot()');
  const start = async () => {
    await read("window.NoteDesktop.menu('export-audio'), true");
    await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'range dialog'});
  };
  const values = () => read("[...document.querySelectorAll('.export-bars input')].map(e => +e.value)");
  const requests = async () => (await fake.commands()).filter(c => c.name === 'desktop_export').map(c => c.args.request);
  await start(); await shot('range');
  assert.ok(await read("Math.abs(document.querySelector('.export-range').getBoundingClientRect().left + document.querySelector('.export-range').offsetWidth / 2 - innerWidth / 2) < 2"));
  assert.deepEqual(await values(), [1, 24]);
  assert.match(await read("document.querySelector('.export-range .note-alert-detail').textContent"), /^0:48 /);
  await page.clickOn('.export-presets button[value="1-27"]');
  assert.deepEqual(await values(), [1, 27]);
  await page.key('Escape'); await sleep(200);
  assert.equal((await requests()).length, 0);
  await start();
  await page.clickOn('.export-range button.primary'); await sleep(700);
  assert.deepEqual((await requests()).at(-1).range, [0, 96]);
  await start();
  const change = v => read("((e) => {e.value='" + v + "'; e.dispatchEvent(new Event('input'));return true})(document.querySelector('.export-bars input'))");
  await change(25); assert.equal(await read("document.querySelector('.export-range button.primary').disabled"), true);
  await change(5); await page.clickOn('.export-range button.primary'); await sleep(700);
  assert.deepEqual((await requests()).at(-1).range, [16, 96]);
  assert.deepEqual(await read('__vizi.looper.snapshot()'), initial);
  console.log('PASS loop, last part, cancel, custom range, invalid range and unchanged arrangement');
  const c = await read("document.querySelector('.note-timeline-canvas').getBoundingClientRect().toJSON()");
  const ppb = 200 / (await read('__vizi.timeline.hit(202,25).beat - __vizi.timeline.hit(2,25).beat'));
  const at = b => c.left + 2 + b * ppb;
  const y = c.top + 26;
  await shot('timeline');
  await page.mouse('mouseMoved', at(196), y); await page.mouse('mousePressed', at(196), y);
  await page.mouse('mouseMoved', at(120), y, {held: true}); await sleep(200);
  await page.mouse('mouseReleased', at(120), y); await sleep(500);
  assert.equal(await read('__vizi.looper.length'), 120);
  assert.equal(await read('__vizi.looper.cycle.end'), 96);
  await page.clickOn('#tracks-band .tracks-song'); await sleep(200);
  await page.clickOn('.kit-pop [data-label="Add 8 bars"]'); await sleep(400);
  assert.equal(await read('__vizi.looper.length'), 152);
  console.log('PASS separate end grip and adding eight bars');
  await page.clickOn('#audio-toggle'); await sleep(800);
  await shot('output');
  const level = await read("__vizi.mixer.get('track0').level");
  for (const [label, db] of [['−12 dB', -12], ['Match export · 0 dB', 0]]) {
    await page.clickOn('#restore-monitor'); await sleep(250);
    await page.clickOn('.kit-pop [data-label="' + label + '"]'); await sleep(400);
    assert.ok(Math.abs(await read('__vizi.store.get().settings.volume') - 10 ** (db / 20)) < .0001);
    assert.equal(await read("__vizi.mixer.get('track0').level"), level);
    assert.equal(await read("document.querySelector('#restore-monitor').textContent"), 'Output ' + (db ? '−12' : '0') + ' dB');
  }
  assert.deepEqual(errors, []);
  console.log('PASS listening levels including unity without changing track gain');
});
