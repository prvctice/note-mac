// The update notice (src/ui/update-notice.ts; rules in src/desktop/update-check.ts) on the real desktop page and the fake
// host: muted headless Chrome, its own $TMPDIR profile, no app window, no sound. The version file comes from a second
// local server on another port, so every fetch is cross-origin, as the app's is (tauri://localhost to prvctice.com).
//   - Nothing is fetched by itself under ?test, and nothing at all unless the native side says this is a release build.
//   - A newer version: one quiet line in the title strip, just before the Home key ("NOTE 0.9.1 is out", Update, close);
//     for four hours nothing is fetched again and it still shows; Update shows a signed offer before installing.
//   - The same, an older, a broken, a missing, or a CORS-less answer: nothing shows, nothing is said, no error.
//   - Dismissed: gone, and not back for that version; a newer one shows again.
//   - Settings → General → Updates ("Check for updates", on by default) turns it off (the notice goes) and back on.
//   - Either window can start an update. Progress replaces the offer through restart, even with automatic checks off.
//   - Downloads by itself (the native side fakes the release): nothing in the strip until it is ready, Settings says
//     how far; one click installs; release notes behind their own key; dismissed until the next launch; "is out" when
//     the native side will not fetch it; each switch off stops it. The strip never moves what is beside it.
//   - Every request is a plain GET with no query string and no cookie.
//   Saves artifacts/release-review/update-*.png (the strip with nothing, ready and out, and Settings, at two sizes).
//   node tests/desktop-ui/update-notice.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {mkdirSync, writeFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {join, resolve} from 'node:path';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const SHOTS = join(ROOT, 'artifacts/release-review');
const J = JSON.stringify, ok = t => console.log('ok', t);

const HOUR = 36e5, T = Date.UTC(2026, 11, 9, 10);

// ===== The version files.
const FILES = {
  '/newer.json': {version: '0.9.1'}, '/newest.json': {version: '0.9.2'}, '/same.json': {version: '0.9.0'}, '/older.json': {version: '0.8.4'},
  '/broken.json': '{"version": ', '/nocors.json': {version: '0.9.1'},
};
const seen = [];
const files = createServer((req, res) => {
  seen.push({url: req.url, method: req.method, cookie: req.headers.cookie ?? null, origin: req.headers.origin ?? null});
  const body = FILES[req.url];
  if (body === undefined) { res.writeHead(404, {'Access-Control-Allow-Origin': '*'}).end('not found'); return; }
  res.writeHead(200, {'Content-Type': 'application/json', ...(req.url === '/nocors.json' ? {} : {'Access-Control-Allow-Origin': '*'})})
    .end(typeof body === 'string' ? body : J({name: 'NOTE', ...body, date: '2026-12-09'}));
});
await new Promise(r => files.listen(0, '127.0.0.1', r));
const FILE = name => `http://127.0.0.1:${files.address().port}/${name}.json`;

const launched = await launch({root: ROOT, width: 1440, height: 868}), {page} = launched;
const errors = [];
const listen = p => p.on(m => {
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
});
listen(page);
const read = e => page.eval(e);
const notice = () => read(`(e => e && {hidden: e.hidden, words: e.querySelector('.update-notice-words').textContent, version: e.dataset.version ?? null,
  next: [...e.parentElement.children].slice([...e.parentElement.children].indexOf(e) + 1).find(x => !x.hidden)?.className ?? null, inStrip: e.parentElement?.id ?? null})(document.getElementById('update-notice'))`);
const run = (name, now = T) => read(`__noteUpdate.run({url: ${J(FILE(name))}, now: ${now}}).then(() => true)`);
const memory = () => read(`JSON.parse(localStorage.getItem('note.update.v1') || 'null')`);
const forget = () => read(`localStorage.removeItem('note.update.v1'), true`);
const said = () => read(`(window.__noteSaid || []).length`);

// ===== Downloads by itself, as a release build with a native side that fetches.
async function downloadsByItself() {
  await read(`localStorage.clear(), true`);
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', query: 'deal=sunny'});
  await fake.set({settings: {about: {name: 'NOTE', version: '0.9.0', release: true}}});
  await sleep(800);
  const native = target => target.eval(`window.__calls = []; window.__latest = '0.9.1'; window.__asked = null;
    window.__originalInvoke ??= window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = async (cmd, args) => {
      if (cmd === 'desktop_update') {
        const {action, ...rest} = args.request;
        window.__calls.push([action, rest]);
        if (action === 'check') return {latest: window.__latest, available: true, bytes: 10000, digest: 'aa', notes: 'Fades on every track.', location: '/Applications/NOTE.app', downloaded: false};
        if (action === 'progress') return {phase: 'idle'};
        if (action === 'install') return {scheduled: true};
        return null;
      }
      if (cmd === 'desktop_alert') { window.__asked = args.request; return false; }
      return window.__originalInvoke(cmd, args);
    }; true`);
  const calls = () => read('__calls');
  const names = async () => (await calls()).map(c => c[0]);
  const say = (detail, target = page) => target.eval(`window.dispatchEvent(new CustomEvent('note-update-progress', {detail: ${J(detail)}})), true`);
  const turn = () => read(`__noteUpdate.run().then(() => true)`);
  const visible = () => read(`['update-now', 'update-notes', 'update-dismiss'].filter(id => document.getElementById(id).offsetWidth > 0)`);
  const places = () => read(`[...document.getElementById('title-strip').querySelectorAll('button, [role=button]')]
    .filter(b => b.offsetWidth && !b.closest('#update-notice')).map(b => { const r = b.getBoundingClientRect(); return [b.id || b.textContent.trim(), r.left, r.top, r.width]; })`);
  const strip = async name => {
    await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 500, 400); await sleep(300);
    for (const [width, height] of [[1440, 868], [1024, 640]]) {
      await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 2, mobile: false}); await sleep(400);
      writeFileSync(join(SHOTS, `update-strip-${name}-${width}.png`), Buffer.from((await page.send('Page.captureScreenshot', {format: 'png', clip: {x: 0, y: 0, width, height: 64, scale: 1}})).data, 'base64'));
      const fit = await read(`(e => !e || e.hidden || (r => r.left >= 0 && r.right <= innerWidth && r.bottom <= 32)(e.getBoundingClientRect()))(document.getElementById('update-notice'))`);
      assert.ok(fit, name + ' fits the strip at ' + width);
    }
    await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 868, deviceScaleFactor: 2, mobile: false}); await sleep(400);
  };
  await native(page);
  const before = await places();
  await strip('nothing');

  await turn();
  assert.deepEqual(await calls(), [['check', {}], ['fetch', {version: '0.9.1', digest: 'aa'}]], 'found, then fetched by itself');
  assert.equal((await notice()).hidden, true, 'nothing shows for finding it');
  const win = await openPanelWindow(launched, 'settings', {width: 720, height: 760}, {}, `!!document.querySelector('#side-panel:not([hidden]) .settings-view')`);
  listen(win);
  await win.eval(`[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Settings pages"] [role=radio]')].find(b => b.textContent.toLowerCase() === 'general').click(), true`);
  await sleep(500);
  const state = () => win.eval(`document.getElementById('settings-update-state').textContent`);
  await say({phase: 'fetching', version: '0.9.1', percent: 42, paused: false});
  await say({phase: 'fetching', version: '0.9.1', percent: 42, paused: false}, win);
  assert.equal((await notice()).hidden, true, 'nothing in the strip while it arrives');
  assert.match(await state(), /^Last checked .+ · Downloading 42%$/, 'Settings says how far');
  await say({phase: 'fetching', version: '0.9.1', percent: 42, paused: true}, win);
  assert.match(await state(), /Paused at 42%$/);
  ok('a new release is fetched with nothing in the strip; Settings shows the progress');

  // The hourly tick: no new request inside four hours, and nothing asked of a running download.
  await turn();
  assert.deepEqual(await names(), ['check', 'fetch']);

  const ready = {phase: 'ready', version: '0.9.1', digest: 'aa', notes: 'Fades on every track.'};
  await say(ready); await say(ready, win);
  assert.equal((await notice()).words, 'NOTE 0.9.1 is ready');
  assert.deepEqual(await visible(), ['update-now', 'update-notes', 'update-dismiss']);
  assert.match(await state(), /NOTE 0\.9\.1 is ready$/);
  assert.deepEqual(await places(), before, 'the strip\'s other keys did not move');
  await strip('ready');
  ok('ready: "NOTE 0.9.1 is ready" with Update, release notes and close');

  await page.clickOn('#update-notes'); await sleep(250);
  assert.ok(await read(`__asked.detail.includes('Fades on every track.') && __asked.confirm === 'Update & Restart'`), 'the notes before restarting');
  assert.ok(!(await names()).includes('install'), 'saying no installs nothing');
  await page.clickOn('#update-now'); await sleep(250);
  assert.deepEqual((await calls()).at(-1), ['install', {version: '0.9.1', digest: 'aa'}], 'one click installs');
  assert.equal(await read(`__calls.filter(c => c[0] === 'check').length`), 1, 'without asking again');
  ok('one click on Update installs; the release notes have their own key');

  await page.clickOn('#update-dismiss'); await sleep(150);
  assert.equal((await notice()).hidden, true);
  await say(ready);
  assert.equal((await notice()).hidden, true, 'stays closed for this launch');
  assert.equal((await memory()).dismissed, null, 'and is not kept: the next launch shows it');
  await say({...ready, version: '0.9.2'});
  assert.equal((await notice()).words, 'NOTE 0.9.2 is ready', 'a newer one shows');
  ok('a ready update closes until the next launch');

  await say({phase: 'out', version: '0.9.1'});
  assert.equal((await notice()).words, 'NOTE 0.9.1 is out');
  assert.deepEqual(await visible(), ['update-now', 'update-dismiss']);
  await strip('out');
  await page.clickOn('#update-now'); await sleep(250);
  assert.equal(await read('__asked.confirm'), 'Update & Restart', 'reviewed before anything is downloaded');
  assert.equal(await read(`__calls.filter(c => c[0] === 'install').length`), 1);
  ok('where it may not fetch by itself: "is out", and Update asks first');

  const downloads = () => win.eval(`(b => [b.getAttribute('aria-pressed'), b.disabled])(document.getElementById('settings-update-downloads'))`);
  assert.deepEqual(await downloads(), ['true', false], 'on by default');
  for (const [width, height] of [[1440, 868], [1024, 640]]) {
    await win.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 2, mobile: false}); await sleep(500);
    writeFileSync(join(SHOTS, `update-settings-${width}.png`), Buffer.from((await win.send('Page.captureScreenshot', {format: 'png'})).data, 'base64'));
  }
  await read('__calls.length = 0, true');
  await win.clickOn('#settings-update-downloads'); await sleep(600);
  assert.equal(await read(`localStorage.getItem('note.update-downloads.v1')`), '0');
  assert.deepEqual((await calls()).filter(c => c[0] !== 'progress'), [['stop', {discard: false}]], 'downloads off: stop, keep what arrived');
  assert.equal((await notice()).words, 'NOTE 0.9.1 is out');
  await win.clickOn('#settings-update-downloads'); await sleep(600);
  assert.ok((await names()).includes('fetch'), 'on again: fetches');
  await read('__calls.length = 0, true');
  await win.clickOn('#settings-update-checks'); await sleep(600);
  assert.deepEqual((await calls()).filter(c => c[0] !== 'progress'), [['stop', {discard: true}]], 'checks off: stop and drop');
  assert.deepEqual(await downloads(), ['false', true], 'off and dimmed');
  assert.equal((await notice()).hidden, true);
  ok('each switch off stops the download; downloads are dimmed while checks are off');
  await win.close();
}

try {
  // At a Retina Mac's scale, as the app shows it (the screenshots too).
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 868, deviceScaleFactor: 2, mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', query: 'deal=sunny'});
  await sleep(800);

  // ===== Not a release build (the fake's About, as every development and QA build answers): never asks.
  assert.ok(await read(`!!window.__noteUpdate`), 'the notice is connected in the main window');
  await run('newer');
  assert.equal((await notice()).hidden, true, 'not a release build: nothing shows');
  assert.equal(seen.length, 0, 'not a release build: nothing is fetched');
  assert.equal(await memory(), null, 'not a release build: nothing remembered');
  ok('development builds never check (and ?test leaves the timers off: nothing was fetched by itself)');

  // ===== A release build. First with downloads off: "is out", and nothing fetched until Update (the automatic
  // path is downloadsByItself, below).
  await fake.set({settings: {about: {name: 'NOTE', version: '0.9.0', release: true}}});
  await read(`localStorage.setItem('note.update-downloads.v1', '0'), true`);
  const before = await said();
  await run('newer');
  let n = await notice();
  assert.deepEqual(n, {hidden: false, words: 'NOTE 0.9.1 is out', version: '0.9.1', next: 'kit home-key-root', inStrip: 'title-strip'}, 'newer: one line in the strip before Home ' + J(n));
  assert.equal(seen.length, 1, 'one request');
  assert.ok(seen[0].origin, 'the request was cross-origin (its Origin sent), as the app\'s is');
  assert.deepEqual(await memory(), {checkedAt: T, latest: '0.9.1', dismissed: null}, 'remembered');
  assert.equal(await said(), before, 'no toast or alert');
  const box = await read(`(r => ({t: r.top, b: r.bottom, l: r.left, r: r.right}))(document.getElementById('update-notice').getBoundingClientRect())`);
  const home = await read(`(r => ({l: r.left}))(document.getElementById('home-key').getBoundingClientRect())`);
  assert.ok(box.t >= 0 && box.b <= 32 && box.r < home.l, 'inside the 32 px strip, left of the Home key ' + J({box, home}));
  mkdirSync(SHOTS, {recursive: true});
  await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 700, 400); await sleep(300);
  const shot = async (file, clip) => writeFileSync(join(SHOTS, file), Buffer.from((await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})})).data, 'base64'));
  await shot('update-notice.png', {x: 0, y: 0, width: 1440, height: 120});
  await shot('update-notice-window.png');
  // It lies on the case, so its words are read against the case's color, dark and light.
  const worn = await read(`(() => { const r = document.documentElement, was = [r.dataset.case, r.dataset.shade], out = {};
    const lum = c => { const p = document.createElement('canvas').getContext('2d'); p.fillStyle = c; p.fillRect(0, 0, 1, 1);
      const [x, y, z] = [...p.getImageData(0, 0, 1, 1).data].map(v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * x + .7152 * y + .0722 * z; };
    const names = [...document.styleSheets].flatMap(s => [...s.cssRules]).flatMap(q => [...(q.selectorText ?? '').matchAll(/\\[data-case="?(\\w+)"?\\]/g)].map(m => m[1]));
    for (const c of new Set(names)) for (const shade of ['dark', 'light']) { r.dataset.case = c; r.dataset.shade = shade;
      const a = lum(getComputedStyle(document.querySelector('.update-notice-words')).color), b = lum(getComputedStyle(document.getElementById('title-strip')).backgroundColor);
      out[c + ' ' + shade] = +((Math.max(a, b) + .05) / (Math.min(a, b) + .05)).toFixed(2); }
    for (const [k, v] of [['case', was[0]], ['shade', was[1]]]) if (v === undefined) delete r.dataset[k]; else r.dataset[k] = v;
    return out; })()`);
  console.log('   contrast ' + J(worn));
  assert.ok(Object.keys(worn).length >= 14 && Object.values(worn).every(x => x >= 4.5), 'readable on every case ' + J(worn));
  ok('a newer version: "NOTE 0.9.1 is out", Update and close in the strip before Home');

  // Within four hours: not asked again, still shown (from memory), whatever the file says now.
  await run('older', T + 3 * HOUR);
  assert.equal(seen.length, 1, 'three hours later: no second request');
  assert.equal((await notice()).words, 'NOTE 0.9.1 is out', 'three hours later: still shown');
  await run('newer', T + 4 * HOUR);
  assert.equal(seen.length, 2, 'four hours later: asked again');
  ok('every four hours');

  // Hold the native install open so the two windows can receive progress before and after the reply.
  const mockUpdate = (target, latest, approve) => target.eval(`window.__testUpdateCalls = []; window.__originalInvoke = window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = async (cmd, args) => {
      if (cmd === 'desktop_update') {
        window.__testUpdateCalls.push(args.request.action);
        if (args.request.action === 'install') return new Promise((resolve, reject) => { window.__testInstall = {resolve, reject}; });
        return {latest: ${J(latest)}, available:true, bytes:10000, digest:'aa', notes:'Fades on every track.', location:'/Applications/NOTE.app'};
      }
      if (cmd === 'desktop_alert') {window.__testUpdateQuestion = args.request; return ${approve};}
      return window.__originalInvoke(cmd,args);
    };true`);

  // Cancel leaves the installation untouched.
  await mockUpdate(page, '0.9.1', false);
  await page.clickOn('#update-now'); await sleep(250);
  assert.deepEqual(await read('__testUpdateCalls'), ['check']);
  assert.equal(await read('__testUpdateQuestion.confirm'), 'Update & Restart');
  assert.ok(await read('__testUpdateQuestion.detail.includes("Fades on every track.")'));
  await read(`window.__TAURI__.core.invoke=window.__originalInvoke; localStorage.setItem('note.update.v1', JSON.stringify({checkedAt:${T},latest:'0.9.1',dismissed:null}));true`);
  ok('a signed offer shows version notes and waits for approval');

  // Dismissed: gone, and not back for 0.9.1, not even a day later; 0.9.2 shows again.
  await page.clickOn('#update-dismiss'); await sleep(150);
  assert.equal((await notice()).hidden, true, 'dismissed: gone');
  assert.equal((await memory()).dismissed, '0.9.1', 'remembered as dismissed');
  await run('newer', T + 24 * HOUR);
  assert.equal((await notice()).hidden, true, 'a day later, 0.9.1 again: still dismissed');
  await run('newest', T + 2 * 24 * HOUR);
  assert.equal((await notice()).words, 'NOTE 0.9.2 is out', 'a newer one than the dismissed: shown');
  ok('dismissed for that version only');

  // Settings → General → Updates: off hides it and stops the checks; on brings it back. In Settings' own window.
  const win = await openPanelWindow(launched, 'settings', {width: 720, height: 760}, {}, `!!document.querySelector('#side-panel:not([hidden]) .settings-view')`);
  listen(win);
  await win.eval(`[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Settings pages"] [role=radio]')].find(b => b.textContent.toLowerCase() === 'general').click(), true`);
  await sleep(500);
  const latch = () => win.eval(`(b => b && {pressed: b.getAttribute('aria-pressed'), label: b.textContent.trim(), shown: !!b.offsetWidth})(document.getElementById('settings-update-checks'))`);
  assert.deepEqual(await latch(), {pressed: 'true', label: 'Check for updates', shown: true}, 'Check for updates, on by default');
  await win.eval(`document.activeElement?.blur?.(), true`); await win.mouse('mouseMoved', 700, 100); await sleep(250);
  writeFileSync(join(SHOTS, 'update-settings.png'), Buffer.from((await win.send('Page.captureScreenshot', {format: 'png'})).data, 'base64'));
  await win.clickOn('#settings-update-checks'); await sleep(400);
  assert.equal((await latch()).pressed, 'false', 'turned off');
  assert.equal(await read(`localStorage.getItem('note.update-checks.v1')`), '0', 'kept');
  assert.equal((await notice()).hidden, true, 'off: the notice in the main window goes (a storage event)');
  const asked = seen.length;
  await forget(); await run('newest', T + 5 * 24 * HOUR);
  assert.equal(seen.length, asked, 'off: nothing is fetched');
  assert.equal((await notice()).hidden, true, 'off: nothing shows');

  // Model the native events to each WebView. A manual update is visible even with automatic checks off.
  const progress = (phase, percent, targets = [page, win]) => Promise.all(targets.map(target => target.eval(
    `window.dispatchEvent(new CustomEvent('note-update-progress', {detail: ${J({phase, percent})}}))`)));
  const active = async words => {
    assert.equal((await notice()).words, words);
    assert.ok(await read(`document.querySelectorAll('#title-strip #update-notice').length === 1 &&
      document.querySelector('#update-notice').offsetWidth > 0 &&
      !document.querySelector('#update-now').offsetWidth && !document.querySelector('#update-dismiss').offsetWidth`),
      'one visible status replaces both actions during ' + words);
  };
  const checkButton = () => win.eval(`(b => [b.disabled, b.textContent.trim()])(document.getElementById('settings-check-now'))`);
  await mockUpdate(win, '0.9.2', true);
  await win.clickOn('#settings-check-now');
  await win.waitFor('!!window.__testInstall');
  await progress('preparing');
  await active('Preparing update…');
  await progress('downloading', 42);
  await run('newest', T + 5 * 24 * HOUR);
  await active('Downloading 42%');
  assert.deepEqual(await checkButton(), [true, 'Downloading 42%']);
  assert.ok(await read(`(bar => bar?.offsetWidth > 0 && bar.getAttribute('aria-valuenow') === '42')
    (document.querySelector('#update-notice [role=progressbar], #update-notice[role=progressbar]'))`), 'visible progress bar reflects the download');
  await shot('update-progress.png', {x: 1020, y: 0, width: 420, height: 64});
  await win.clickOn('#settings-check-now');
  assert.deepEqual(await win.eval('__testUpdateCalls'), ['check', 'install'], 'no second install');
  await progress('idle');
  await win.eval(`__testInstall.reject(Error('Download interrupted')), true`);
  await win.waitFor(`!document.getElementById('settings-check-now').disabled && __testUpdateQuestion.detail === 'Download interrupted'`);
  assert.deepEqual(await checkButton(), [false, 'Check now']);
  assert.equal((await notice()).hidden, true, 'failed download resets the strip with checks off');
  ok('Settings update shows progress in both windows, survives a notice refresh, and resets on failure');

  await win.clickOn('#settings-update-checks'); await sleep(600);
  assert.equal((await latch()).pressed, 'true', 'back on');
  await run('newest', T + 5 * 24 * HOUR);
  assert.equal((await notice()).words, 'NOTE 0.9.2 is out', 'on: it checks and shows again');
  ok('Settings → General → Updates turns it off and on');

  // The download finished while playing: no message, only the strip's own words, until the player is ready.
  await mockUpdate(page, '0.9.2', true);
  await page.clickOn('#update-now');
  await page.waitFor('!!window.__testInstall');
  await progress('verifying');
  await read(`window.__testUpdateQuestion = null, window.dispatchEvent(new CustomEvent('note-update-progress', {detail: {phase: 'ready', version: '0.9.2'}})), __testInstall.resolve({scheduled: false}), true`);
  await page.waitFor(`document.getElementById('update-now').offsetWidth > 0`);
  await run('newest', T + 5 * 24 * HOUR);
  assert.equal((await notice()).words, 'NOTE 0.9.2 is ready', 'the download waits in the strip');
  assert.equal(await read('__testUpdateQuestion'), null, 'nothing interrupts the player');
  await read('window.__TAURI__.core.invoke = window.__originalInvoke, true');
  ok('a download that finishes while playing waits for the player');

  // The install reply schedules the save. Keep the strip occupied until native cancellation or restart.
  await mockUpdate(page, '0.9.2', true);
  await page.clickOn('#update-now');
  await page.waitFor('!!window.__testInstall');
  await progress('downloading', 68);
  await active('Downloading 68%');
  assert.deepEqual(await checkButton(), [true, 'Downloading 68%'], 'a title strip update also locks Settings');
  await progress('verifying');
  await active('Verifying update…');
  await progress('saving');
  await read(`__testInstall.resolve({scheduled: true}), true`);
  await win.close();
  await active('Saving…');
  await progress('backup', undefined, [page]);
  await active('Backing up…');
  await progress('restarting', undefined, [page]);
  await active('Restarting…');
  assert.deepEqual(await read('__testUpdateCalls'), ['install'], 'a ready update is not asked for again');
  await read('window.__TAURI__.core.invoke = window.__originalInvoke, true');
  // A cancelled save: the native side says the update is still ready.
  await read(`window.dispatchEvent(new CustomEvent('note-update-progress', {detail: {phase: 'ready', version: '0.9.2'}})), true`);
  await page.waitFor(`document.getElementById('update-now').offsetWidth > 0 && document.getElementById('update-dismiss').offsetWidth > 0`);
  assert.equal((await notice()).words, 'NOTE 0.9.2 is ready', 'the offer returns when the update is cancelled');
  await page.clickOn('#update-dismiss'); await sleep(150);
  assert.equal((await notice()).hidden, true, 'a waiting download can be dismissed too');
  ok('scheduled update keeps progress beside Home after Settings closes');

  // Nothing newer, or any failure: nothing shows, nothing is said, no error.
  for (const name of ['same', 'older', 'broken', 'missing', 'nocors']) {
    await forget(); const s = await said();
    await run(name, T + 10 * 24 * HOUR);
    assert.equal((await notice()).hidden, true, name + ': nothing shows');
    assert.equal(await said(), s, name + ': nothing is said');
    assert.equal((await memory()).checkedAt, T + 10 * 24 * HOUR, name + ': the check counts');
  }
  ok('the same, older, broken, missing and CORS-less answers are silent');

  await downloadsByItself();

  assert.ok(seen.every(r => r.method === 'GET' && !r.url.includes('?') && r.cookie == null), 'plain GETs, no query, no cookie ' + J(seen));
  ok('every request a plain GET with no query string and no cookie');
  // A failed fetch (404, no CORS) is logged by Chrome itself as a network error, not by the page: those are allowed.
  const real = errors.filter(e => !/Failed to load resource|CORS|Access-Control|net::ERR_FAILED/.test(e));
  assert.deepEqual(real, [], 'no page errors');
  ok('no page errors');
} finally {
  files.close(); await launched.close();
}
