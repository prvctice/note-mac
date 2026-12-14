// A visual taken out (Ink, 2026-11-14; DIRECTION.md, The visuals' choices) and the two visuals without choices, on the
// website page (muted headless Chrome, its own profile, no window):
//   - a stored "Ink" (or its old name "Paper") opens the default visual, Murmuration, with no error; ?scene=ink too;
//   - a Signal or Living Garden look saved before plays as its one look (Liquid, Breeze).
//   node tests/desktop-ui/visual-retired.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const ok = t => console.log('ok', t);
const {page, close} = await launch({root: ROOT, width: 1280, height: 800});
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
const read = e => page.eval(e);
const open = async query => {
  await page.goto(page.url('index.html?test&mute=1&welcome=0' + query));
  await page.waitFor(`!!window.__vizi?.sceneWorld && !document.documentElement.classList.contains('note-loading')`, {what: 'the page', timeout: 30000});
  await sleep(800);
};
try {
  await open('&scene=prism');
  for (const old of ['ink', 'paper']) {
    // A save from before, its visual Ink (the settings' own key, written as the app writes it).
    await read(`(() => { const k = 'note.settings', s = JSON.parse(localStorage.getItem(k) || '{}'), v = s.value || s;
      v.world = ${JSON.stringify(old)}; v.ground = ${JSON.stringify(old)}; v.worlds = {...(v.worlds || {}), ink: {inkMotion: 2}};
      localStorage.setItem(k, JSON.stringify(s.value ? {...s, value: v} : v)); return true; })()`);
    await open('');
    assert.equal(await read(`__vizi.sceneWorld`), 'murmuration', `a stored "${old}" opens the default visual`);
    ok(`a stored "${old}" opens Constellation`);
  }
  await open('&scene=ink');
  assert.notEqual(await read(`__vizi.sceneWorld`), 'ink', '?scene=ink opens no Ink');
  assert.equal(await read(`NoteScenes.byId('ink')`), null, 'Ink is not in the catalog');
  ok('?scene=ink opens ' + await read(`__vizi.sceneWorld`));
  // Signal and Living Garden: a look saved before plays as the one look.
  await read(`__vizi.applySceneSettings('signal', {...__vizi.getSceneSettings('signal'), signalMode: 'rupture', signalBreakup: .95, signalMemory: .45, signalMotion: .85, signalTape: .35}), true`);
  await read(`__vizi.applySceneSettings('garden', {...__vizi.getSceneSettings('garden'), gardenRain: 1, gardenSoftness: .45, gardenBreeze: 1}), true`);
  await sleep(600);
  await open('&scene=signal');
  assert.deepEqual(await read(`(s => [s.signalMode, s.signalBreakup, s.signalMemory, s.signalMotion, s.signalTape])(__vizi.getSceneSettings('signal'))`), ['flow', .78, .78, .65, .6], 'Signal plays Liquid');
  await open('&scene=garden');
  assert.deepEqual(await read(`(s => [s.gardenRain, s.gardenSoftness, s.gardenBreeze])(__vizi.getSceneSettings('garden'))`), [.16, .14, .75], 'Living Garden plays Breeze');
  ok('a saved Rupture or Monsoon plays as Liquid and Breeze');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS retired visuals: a stored Ink opens the default visual; Signal and Living Garden play their one look');
} finally { close(); }
