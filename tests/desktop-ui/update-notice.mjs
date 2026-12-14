// The update notice (src/ui/update-notice.ts; rules in src/desktop/update-check.ts) on the real desktop page and the fake
// host: muted headless Chrome, its own $TMPDIR profile, no app window, no sound. The version file comes from a second
// local server on another port, so every fetch is cross-origin, as the app's is (tauri://localhost to prvctice.com).
//   - Nothing is fetched by itself under ?test, and nothing at all unless the native side says this is a release build.
//   - A newer version: one quiet line in the title strip, just before the Home key ("NOTE 0.9.1 is out", Copy, close);
//     the same day nothing is fetched again and it still shows; Update shows a signed offer before installing.
//   - The same, an older, a broken, a missing, or a CORS-less answer: nothing shows, nothing is said, no error.
//   - Dismissed: gone, and not back for that version; a newer one shows again.
//   - Settings → General → Updates ("Check for updates", on by default) turns it off (the notice goes) and back on.
//   - Every request is a plain GET with no query string and no cookie.
//   Saves artifacts/release-review/update-notice.png (the strip with the notice) and update-settings.png.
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

const DAY = 864e5, T = Date.UTC(2026, 11, 9, 10);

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
  next: e.nextElementSibling?.className ?? null, inStrip: e.parentElement?.id ?? null})(document.getElementById('update-notice'))`);
const run = (name, now = T) => read(`__noteUpdate.run({url: ${J(FILE(name))}, now: ${now}}).then(() => true)`);
const memory = () => read(`JSON.parse(localStorage.getItem('note.update.v1') || 'null')`);
const forget = () => read(`localStorage.removeItem('note.update.v1'), true`);
const said = () => read(`(window.__noteSaid || []).length`);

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

  // ===== A release build.
  await fake.set({settings: {about: {name: 'NOTE', version: '0.9.0', release: true}}});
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
  ok('a newer version: "NOTE 0.9.1 is out", Update and close in the strip before Home');

  // The same day: not asked again, still shown (from memory), whatever the file says now.
  await run('older', T + DAY / 2);
  assert.equal(seen.length, 1, 'the same day: no second request');
  assert.equal((await notice()).words, 'NOTE 0.9.1 is out', 'the same day: still shown');
  ok('at most once a day');

  // The mock bridge offers a newer version. Cancel leaves the installation untouched.
  await read(`window.__testUpdateCalls = []; window.__originalInvoke = window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = async (cmd, args) => {
      if(cmd === 'desktop_update') {
        window.__testUpdateCalls.push(args.request.action);
        return {latest: '0.9.1', available:true, bytes:10000, digest:'aa', notes:'Fades on every track.', location:'/Applications/NOTE.app'};
      }
      if(cmd === 'desktop_alert') {window.__testUpdateQuestion = args.request; return false;}
      return window.__originalInvoke(cmd,args);
    };true`);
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
  await run('newer', T + DAY);
  assert.equal((await notice()).hidden, true, 'a day later, 0.9.1 again: still dismissed');
  await run('newest', T + 2 * DAY);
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
  await forget(); await run('newest', T + 5 * DAY);
  assert.equal(seen.length, asked, 'off: nothing is fetched');
  assert.equal((await notice()).hidden, true, 'off: nothing shows');
  await win.clickOn('#settings-update-checks'); await sleep(600);
  assert.equal((await latch()).pressed, 'true', 'back on');
  await run('newest', T + 5 * DAY);
  assert.equal((await notice()).words, 'NOTE 0.9.2 is out', 'on: it checks and shows again');
  ok('Settings → General → Updates turns it off and on');

  // Nothing newer, or any failure: nothing shows, nothing is said, no error.
  for (const name of ['same', 'older', 'broken', 'missing', 'nocors']) {
    await forget(); const s = await said();
    await run(name, T + 10 * DAY);
    assert.equal((await notice()).hidden, true, name + ': nothing shows');
    assert.equal(await said(), s, name + ': nothing is said');
    assert.equal((await memory()).checkedAt, T + 10 * DAY, name + ': the check counts for the day');
  }
  ok('the same, older, broken, missing and CORS-less answers are silent');

  assert.ok(seen.every(r => r.method === 'GET' && !r.url.includes('?') && r.cookie == null), 'plain GETs, no query, no cookie ' + J(seen));
  ok('every request a plain GET with no query string and no cookie');
  // A failed fetch (404, no CORS) is logged by Chrome itself as a network error, not by the page: those are allowed.
  const real = errors.filter(e => !/Failed to load resource|CORS|Access-Control|net::ERR_FAILED/.test(e));
  assert.deepEqual(real, [], 'no page errors');
  ok('no page errors');
} finally {
  files.close(); await launched.close();
}
