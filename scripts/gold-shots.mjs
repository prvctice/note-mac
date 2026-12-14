#!/usr/bin/env node
// The approved examples (docs/ui-pass/gold/, DIRECTION.md How we work): the pictures a builder holds their work beside,
// regenerated headless from today's app on the fake desktop host (muted headless Chrome, its own $TMPDIR profile; no app
// window, no sound). Each is a tight crop or a single window, kept small (the folder about 3 MB).
//
//   node scripts/gold-shots.mjs [--only menu,toast,…]       (needs npm run build:ts)
//
// Writes docs/ui-pass/gold/<name>.png: menu, drums-popped-out, export-window, settings-window, toast, instrument-window,
// rail-sound; and the good halves of the pairs, docs/ui-pass/gold/pairs/<pair>-good.png. The bad halves come from history
// (README.md says how each was made) and are not regenerated here.
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {sleep} from '../tests/lib/browser.mjs';
import {openExportWindow, openPanelWindow} from '../tests/lib/fake-desktop.mjs';
import {SONG, TAKES, withDesktopPage} from './desktop-ui-shots.mjs';
import {pageOf} from '../tests/lib/page-sizes.mjs';

const ROOT = fileURLToPath(new URL('../', import.meta.url)).replace(/[\/]+$/, '');
export const GOLD = resolve(ROOT, 'docs/ui-pass/gold'), PAIRS = resolve(GOLD, 'pairs');
const J = JSON.stringify, PAGE = pageOf('1440x900');
const args = process.argv.slice(2), at = args.indexOf('--only'), only = at >= 0 ? args[at + 1].split(',') : null;
const want = name => !only || only.includes(name);
mkdirSync(PAIRS, {recursive: true});

const png = async (p, file, clip = null, scale = 1) => {
  const {data} = await p.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale}} : {})});
  writeFileSync(file, Buffer.from(data, 'base64')); console.log('wrote', file.slice(ROOT.length + 1));
};
/** An element's box with `m` px of what is around it, held inside the page. */
const around = (p, sel, m = 24) => p.eval(`(r => r && (({l, t, r2, b}) => ({x: l, y: t, width: r2 - l, height: b - t}))({l: Math.max(0, r.left - ${m}), t: Math.max(0, r.top - ${m}), r2: Math.min(innerWidth, r.right + ${m}), b: Math.min(innerHeight, r.bottom + ${m})}))(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
/** Two pictures side by side (or one above the other) with a caption each, as one PNG: drawn in a page of their own. */
async function compose(launched, file, parts, {column = false} = {}) {
  const p = await launched.newPage({width: 2400, height: 1400});
  try {
    await p.send('Emulation.setDeviceMetricsOverride', {width: 2400, height: 1400, deviceScaleFactor: 1, mobile: false});
    const html = `<body style="margin:0;padding:16px;background:#0d0d0c;color:#bdbab3;font:12px/16px Helvetica Neue,Helvetica,sans-serif;display:inline-flex;flex-direction:${column ? 'column' : 'row'};gap:16px">${parts.map(([src, cap, w]) => `<figure style="margin:0"><img src="${src}" style="display:block;${w ? 'width:' + w + 'px' : ''}"><figcaption style="margin-top:6px">${cap}</figcaption></figure>`).join('')}</body>`;
    await p.send('Page.navigate', {url: 'about:blank'}); await sleep(200);
    await p.eval(`document.open(); document.write(${J(html)}); document.close(); new Promise(r => Promise.all([...document.images].map(i => i.decode())).then(r, r))`);
    await sleep(200);
    const box = await p.eval(`(r => ({x: 0, y: 0, width: Math.ceil(r.width), height: Math.ceil(r.height)}))(document.body.getBoundingClientRect())`);
    await png(p, file, box);
  } finally { await p.close(); }
}
const dataUrl = data => 'data:image/png;base64,' + data;
const grab = async (p, clip = null) => (await p.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})})).data;

await withDesktopPage(async ({page, fake, launched}) => {
  const read = e => page.eval(e);
  await sleep(1500);

  if (want('menu')) {
    // The track's ⋯ Menu: its group of takes, shortcut hints, a disabled item last, the red destructive item.
    await page.clickOn('#kb-collapse'); await sleep(400);
    await fake.set({tempo: 100, loop: TAKES});
    await page.waitFor(`__vizi.looper.takes(0)[0]?.takes.length >= 2`, {what: 'takes on Track 1'});
    await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);
    await read(`__vizi.timeline.zoomFit(), true`); await sleep(300);
    await page.clickOn('.tracks-head[data-track="0"] .tracks-more'); await sleep(500);
    await page.send('Emulation.setDeviceMetricsOverride', {width: PAGE.width, height: PAGE.height, deviceScaleFactor: 2, mobile: false}); await sleep(400);
    await png(page, resolve(GOLD, 'menu.png'), await around(page, '.kit-pop', 20));
    await page.send('Emulation.setDeviceMetricsOverride', {width: PAGE.width, height: PAGE.height, deviceScaleFactor: 1, mobile: false});
    await page.key('Escape'); await sleep(300);
    await page.clickOn('#tracks-toggle'); await sleep(800);
    await page.clickOn('#kb-restore').catch(() => {}); await sleep(300);
  }

  if (want('toast')) {
    await read(`__vizi.shell.say('Track 1 cleared · ⌘Z to undo'), true`); await sleep(500);
    await png(page, resolve(GOLD, 'toast.png'), await around(page, '#note-toasts .note-toast', 48));
    // The pair's good half: the same message as a floating toast over the scene, the band open and unchanged.
    await page.clickOn('#tracks-toggle'); await sleep(900);
    await read(`__vizi.shell.say('Track 1 cleared · ⌘Z to undo'), true`); await sleep(500);
    await png(page, resolve(PAIRS, 'message-good.png'));
    await page.clickOn('#tracks-toggle'); await sleep(800);
  }

  if (want('rail-sound')) {
    // Sound off and on, the Display beside the transport; one above the other.
    const rail = await around(page, '#rail-display', 6);
    await page.clickOn('#sound-toggle'); await page.waitFor(`document.getElementById('sound-toggle').getAttribute('aria-pressed') === 'false'`); await sleep(700);
    const off = await grab(page, rail);
    await page.clickOn('#sound-toggle'); await page.waitFor(`document.getElementById('sound-toggle').getAttribute('aria-pressed') === 'true'`); await sleep(700);
    const on = await grab(page, rail);
    await compose(launched, resolve(GOLD, 'rail-sound.png'), [[dataUrl(off), 'Sound off: the struck speaker on its attention face; the Display says so'], [dataUrl(on), 'Sound on']], {column: true});
  }

  if (want('drums-popped-out')) {
    await read(`__vizi.sidePanel.show('drums'), true`); await page.waitFor(`__vizi.sidePanel.shows('drums') === 'docked'`); await sleep(900);
    await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('drums') === 'floating'`);
    const w = await openPanelWindow(launched, 'drums', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-shell')`); await sleep(1200);
    await png(w, resolve(GOLD, 'drums-popped-out.png'));
    await w.clickOn('#side-panel-put-back'); await page.waitFor(`__vizi.sidePanel.shows('drums') === 'docked'`); await w.close();
    await read(`__vizi.sidePanel.close(), true`); await sleep(700);
  }

  if (want('sound-window')) {
    // The fourth pair's good half: Sound in its own window using its room.
    await read(`__vizi.sidePanel.show('sound'), true`); await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`); await sleep(900);
    await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('sound') === 'floating'`);
    const w = await openPanelWindow(launched, 'sound', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-shell')`); await sleep(1200);
    await png(w, resolve(PAIRS, 'popped-out-good.png'));
    await w.clickOn('#side-panel-put-back'); await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`); await w.close();
    await read(`__vizi.sidePanel.close(), true`); await sleep(700);
  }

  if (want('settings-window')) {
    const w = await openPanelWindow(launched, 'settings', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .settings-view')`); await sleep(1200);
    await png(w, resolve(GOLD, 'settings-window.png'));
    await w.close();
  }

  if (want('instrument-window')) {
    await fake.set({make: {chosen: true, name: 'Porch guitar', ms: 4000, hold: 'fitting', fail: null}});
    await read(`__vizi.sidePanel.show('sound'), true`); await sleep(900);
    await read(`document.querySelector('.sound-folder-group[data-folder=custom] .sound-add').click(), true`);
    await page.waitFor(`__fakeDesktop.state().dialogs.instrument?.open === true`, {what: 'the instrument window asked for'});
    const w = await openPanelWindow(launched, 'instrument', {width: 460, height: 264}, {}, `!!document.getElementById('instrument-screen')`);
    await w.send('Page.bringToFront'); await sleep(1500);
    await png(w, resolve(GOLD, 'instrument-window.png'));
    // The first pair's good half: New instrument… opened its own progress window; the main window keeps Sound docked.
    await page.send('Page.bringToFront');
    const main = await grab(page), small = await grab(w);
    await compose(launched, resolve(PAIRS, 'task-window-good.png'), [[dataUrl(small), 'New instrument… opens its own window'], [dataUrl(main), 'the main window unchanged', 960]]);
    await fake.set({make: {chosen: true, name: 'Porch guitar', ms: 0, hold: null, fail: null}});
    await w.close(); await read(`__vizi.sidePanel.close(), true`); await sleep(700);
  }

  if (want('export-window')) {
    await fake.set({tempo: 100, loop: SONG}); await sleep(800);
    await page.clickOn('#tracks-toggle'); await sleep(900);
    await page.clickOn('#library-toggle'); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'library'`); await sleep(1200);
    await fake.set({exportMs: 6000, exportHold: .42, exportSheetMs: 0});
    await read(`window.NoteDesktop.menu('export-audio'), true`);
    await page.waitFor(`(d => !!d && d.open)(__fakeDesktop.state().dialogs.export)`, {what: 'the Export window asked for', timeout: 10000});
    let win = await openExportWindow(launched); await win.send('Page.bringToFront');
    await win.waitFor(`document.getElementById('export-screen')?.dataset.percent === '42%'`, {what: 'rendering 42 %', timeout: 10000}); await sleep(900);
    const running = await grab(win);
    await page.send('Page.bringToFront'); const main = await grab(page);
    await compose(launched, resolve(PAIRS, 'export-good.png'), [[dataUrl(running), 'The Export window, rendering 42 %'], [dataUrl(main), 'the main window unchanged: the Library stays docked', 960]]);
    await fake.set({exportHold: null, exportMs: 0});
    await win.waitFor(`document.getElementById('export-screen')?.dataset.state === 'finished'`, {what: 'finished', timeout: 10000}); await win.send('Page.bringToFront'); await sleep(900);
    const finished = await grab(win);
    await compose(launched, resolve(GOLD, 'export-window.png'), [[dataUrl(running), 'Rendering 42 %'], [dataUrl(finished), 'Finished']]);
    await win.clickOn('#export-done'); await win.close();
  }
}, {width: PAGE.width, height: PAGE.height});
