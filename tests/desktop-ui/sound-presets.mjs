// Real Sound panel on the isolated desktop test host. No output or user data.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const browser = await launch({root: resolve(fileURLToPath(new URL('../../', import.meta.url))), width: 1440, height: 900});
const {page} = browser;
const slot = i => '#sound-presets [data-slot="' + i + '"]';
const wait = (selector, p = page) => p.waitFor(`!!document.querySelector(${JSON.stringify(selector)})?.offsetWidth`);
const action = async (label, p = page) => {
  await p.clickOn('#sound-presets [aria-haspopup]');
  const item = '.kit-pop [data-label="' + label + '"]';
  await wait(item, p);
  await p.clickOn(item);
};
const occupied = () => page.eval(`[...document.querySelectorAll('#sound-presets [data-slot]:not(.empty)')].map(b => +b.dataset.slot)`);
const bank = () => page.eval(`JSON.parse(localStorage.getItem('note.sound-presets.v1'))`);
const choose = async id => {
  const selector = '#instrument-buttons button[data-value="' + id + '"]';
  await page.eval(`(() => {
    const row = document.querySelector(${JSON.stringify(selector)});
    row.closest('.family-group')?.querySelector('.family-name[aria-expanded=false]')?.click();
    row.scrollIntoView({block: 'nearest'});
  })()`);
  await sleep(200);
  await page.clickOn(selector);
  await page.waitFor(`window.NoteDesktop.snapshot().audio.instrument === '${id}'`);
  await sleep(250);
};
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny'});
  await sleep(1000);
  if (!await page.eval("__vizi.sidePanel.shows('sound')")) await page.clickOn('#audio-toggle');
  await sleep(450);
  await wait(slot(1));
  await sleep(400);
  const level = () => page.eval("__vizi.mixer.get('track0').level");
  const original = await level();
  assert.deepEqual(await occupied(), []);
  for (const i of [1, 2, 3]) {
    await page.clickOn('#sound-pad-surface');
    await page.key('ArrowRight');
    await page.key('ArrowUp');
    await page.eval(`document.querySelector('#set-k1').closest('.panel-row').querySelector('[role=slider]').focus()`);
    for (let j = 0; j < i; j++) await page.key('ArrowRight');
    await sleep(250);
    await page.clickOn(slot(i));
    await wait(slot(i) + '.lit');
  }
  const piano = (await bank())['note-overtone'];
  assert.equal(new Set(piano.map(c => c.k1)).size, 3);
  assert.deepEqual(Object.keys(piano[0]).sort(), ['k1', 'k2', 'k3', 'pad_x', 'pad_y']);
  await action('Factory sound');
  await page.waitFor("!document.querySelector('#sound-presets .lit')");
  assert.deepEqual((await bank())['note-overtone'], piano);
  await choose('note-bells');
  assert.deepEqual(await occupied(), []);
  await page.clickOn(slot(1));
  await wait(slot(1) + '.lit');
  // A preset saved before Star Saw had Glide is still there, and recalls with Glide at rest.
  await page.eval(`(() => { const all = JSON.parse(localStorage.getItem('note.sound-presets.v1'));
    all['note-star-saw'] = [{pad_x: .6, pad_y: .4, k1: .2, k2: .3, k3: .5}, null, null];
    localStorage.setItem('note.sound-presets.v1', JSON.stringify(all)); window.dispatchEvent(new StorageEvent('storage', {key: 'note.sound-presets.v1'})); })()`);
  await choose('note-star-saw');
  assert.deepEqual(await occupied(), [1]);
  await page.clickOn(slot(1));
  await wait(slot(1) + '.lit');
  assert.deepEqual((await fake.messages('soundFields')).filter(m => m.action.kind === 'controls').at(-1).action.values,
    {pad_x: .6, pad_y: .4, k1: .2, k2: .3, k3: .5, glide: 0});
  await choose('note-piano');
  assert.deepEqual(await occupied(), [], 'the original Piano has a separate preset bank');
  await choose('note-overtone');
  assert.deepEqual(await occupied(), [1, 2, 3]);
  await fake.boot({query: 'deal=sunny'});
  await sleep(1000);
  await sleep(450);
  await wait(slot(1));
  await sleep(400);
  for (const i of [2, 1, 3]) {
    await page.clickOn(slot(i));
    await wait(slot(i) + '.lit');
    await sleep(250);
    const sent = (await fake.messages('soundFields')).filter(m => m.action.kind === 'controls').at(-1);
    assert.deepEqual(sent.action.values, piano[i-1], 'all controls recalled in one edit');
    assert.equal(sent.action.track, 0);
    assert.equal(await level(), original);
  }
  // Replace and Clear act at once; the toast's Undo puts the old preset back, unless the slot was written again since.
  const undo = '#note-toasts .note-toast:not(.leaving) .note-toast-key';
  const said = text => page.waitFor(`document.querySelector('#note-toasts .note-toast:not(.leaving) .note-toast-text')?.textContent === ${JSON.stringify(text)}`, {what: 'the toast: ' + text});
  await action('Replace 1');
  assert.deepEqual((await bank())['note-overtone'][0], piano[2]);
  await said('Preset 1 replaced');
  await page.clickOn(undo);
  assert.deepEqual((await bank())['note-overtone'], piano, 'Undo puts the replaced preset back');
  await action('Clear 1');
  await said('Preset 1 cleared');
  assert.deepEqual(await occupied(), [2, 3]);
  await page.clickOn(undo);
  assert.deepEqual((await bank())['note-overtone'], piano, 'and a cleared one');
  await page.waitFor("!document.querySelector('#note-toasts .note-toast:not(.leaving)')");
  await action('Clear 1');
  await said('Preset 1 cleared');
  await page.clickOn(slot(1));
  await wait(slot(1) + '.lit');
  assert.equal(await page.eval(`document.querySelector('#note-toasts .note-toast:not(.leaving)')`), null, 'a slot written again ends the offer');
  await action('Clear 1');
  assert.deepEqual(await occupied(), [2, 3]);
  assert.ok((await bank())['note-bells'][0]);
  await page.clickOn('#side-panel-pop-out');
  await page.waitFor("__vizi.sidePanel.shows('sound') === 'floating'");
  const pop = await fake.openWindow(browser, 'sound');
  await wait(slot(1) + '.empty', pop);
  await pop.clickOn(slot(2));
  await wait(slot(2) + '.lit', pop);
  await action('Clear 3', pop);
  await pop.clickOn('#side-panel-put-back');
  await page.waitFor("__vizi.sidePanel.shows('sound') === 'docked'");
  pop.close();
  assert.deepEqual(await occupied(), [2]);
  await page.send('Emulation.setDeviceMetricsOverride', {width: 900, height: 900, deviceScaleFactor: 1, mobile: false});
  await sleep(800);
  await action('Save to 1');
  assert.deepEqual(await occupied(), [1, 2]);
  await action('Recall 2');
  await page.waitFor(`document.querySelector('${slot(2)}').getAttribute('aria-pressed') === 'true'`);
  assert.equal(await level(), original);
  console.log('ok three independent instrument slots, reload, recall, level, factory, replace, clear, floating and narrow Sound');
} finally {
  browser.close();
}
