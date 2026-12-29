// Messages (src/ui/notify.ts, message-strip.ts, problems.ts) on the real desktop page and the fake host, headless: no app
// window, no sound.
//   1. A problem on the scene with its lamp and key; after its wait it moves to the title strip; its key there; the
//      Messages key only while something is unread; the Menu (now, earlier, newest first) reads them all.
//   2. A one-time problem leaves; one that ends clears its own line. An update gives a problem the strip, and the strip's
//      parts never overlap, at the smallest window too.
//   3. Work at risk: the red bar until it is saved again, never in the strip. The log hears each problem once, nameless.
//   4. A panel's own window: its news shows there, is in the main window's list, and is not shown twice.
//   In full screen, where there is no strip, a waiting problem is on the scene.
//   SHOTS=<folder> saves a picture of each.
//   node tests/desktop-ui/messages.mjs        (needs npm run build)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url))), SHOTS = process.env.SHOTS, J = JSON.stringify;
const errors = [];
async function open(size, scene = 'constellation') {
  const launched = await launch({root: ROOT, ...size}), {page} = launched;
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const fake = await installFakeDesktop(page); await fake.boot({scene, mute: false, query: 'deal=sunny'}); await sleep(1200);
  const read = e => page.eval(e);
  const shot = async name => { if (!SHOTS) return; mkdirSync(SHOTS, {recursive: true}); await sleep(350);
    writeFileSync(join(SHOTS, `${name}-${size.width}x${size.height}.png`), Buffer.from((await page.send('Page.captureScreenshot', {format: 'png'})).data, 'base64')); };
  let overruns = 1;
  /** Three dropouts a second apart: the sound breaks up. */
  const breaking = async () => { for (let i = 0; i < 3; i++) { await fake.set({health: {audioPressure: {overruns: ++overruns}}}); await sleep(1100); } };
  /** It goes on (it clears 15 s after the last one). */
  const goesOn = () => fake.set({health: {audioPressure: {overruns: ++overruns}}});
  await fake.set({health: {audioPressure: {overruns}}, output: {buffer: 256, bufferRequested: 256}}); await sleep(3300);
  return {launched, page, fake, read, shot, breaking, goesOn};
}
const LINES = `[...document.querySelectorAll('#note-toasts .note-toast:not(.leaving)')].map(t => t.dataset.level + '|' + (t.querySelector('.note-toast-text') ?? t).textContent + '|' + (t.querySelector('.note-toast-key')?.textContent ?? ''))`;
const STRIP = `(e => e.offsetWidth ? e.querySelector('.strip-problem-words').textContent + '|' + (e.querySelector('.strip-key')?.textContent ?? '') : null)(document.querySelector('.strip-problem'))`;
const KEY = `!!document.getElementById('messages-key').offsetWidth`;
/** What the strip shows, left to right, with the gaps; every part inside the window. */
const OVERLAPS = `(() => { const parts = ['.title-strip-lights', '.title-strip-name', '#update-notice', '.strip-problem', '#messages-key', '#home-key'].map(s => document.querySelector(s)).filter(e => e?.offsetWidth).map(e => e.getBoundingClientRect());
  return parts.some((r, i) => i && r.left < parts[i - 1].right - .5) || parts.at(-1).right > innerWidth; })()`;
const update = page => page.eval(`window.dispatchEvent(new CustomEvent('note-update-progress', {detail: {phase: 'ready', version: '0.12.0', digest: 'aa', notes: ''}})), true`);

{
  const size = {width: 1440, height: 868}, {launched, page, fake, read, shot, breaking, goesOn} = await open(size);
  assert.equal(await read(KEY), false, 'nothing told: no Messages key');
  await read(`import('/src/ui/notify.js').then(m => (m.toast('Track 3 removed', {key: 'x', action: {label: 'Undo', run() {}}}), true))`); await sleep(300);
  assert.deepEqual(await read(LINES), ['news|Track 3 removed|Undo']); await shot('1-news');
  await read(`import('/src/ui/notify.js').then(m => (m.dismiss('x'), true))`);

  // ---- 1. Breaking up, on the scene, then in the strip.
  await breaking();
  await page.waitFor(LINES + `.length === 1`, {what: 'the line on the scene'});
  assert.deepEqual(await read(LINES), ['attention|Sound is breaking up|Larger buffer']);
  assert.ok(await read(`document.querySelector('.note-toast .lamp').offsetWidth === 6`), 'its lamp');
  assert.deepEqual([await read(STRIP), await read(KEY)], [null, false], 'not in the strip yet'); await shot('2-attention-scene');
  await page.waitFor(STRIP + ` !== null`, {what: 'the strip', timeout: 8000}); await sleep(300);
  assert.deepEqual([await read(LINES), await read(STRIP), await read(KEY)], [[], 'Sound is breaking up|Larger buffer', true], 'moved to the strip, unread');
  assert.equal(await read(OVERLAPS), false); await shot('3-attention-strip');
  // Full screen has no strip.
  await read(`document.getElementById('title-strip').hidden = true, true`); await sleep(200);
  assert.deepEqual(await read(LINES), ['attention|Sound is breaking up|Larger buffer'], 'on the scene while there is no strip');
  await read(`document.getElementById('title-strip').hidden = false, true`); await sleep(400);
  assert.deepEqual([await read(LINES), await read(STRIP)], [[], 'Sound is breaking up|Larger buffer'], 'and back');
  console.log('ok 1. a problem on the scene, then in the strip');

  // ---- 2. A controller goes: once, then only in the list.
  await goesOn();
  const keys = {id: 'k', name: 'Keystation 49', channel: null};
  await fake.set({midi: {enabled: true, inputs: [{...keys, handle: 1, arrived: false}]}}); await sleep(400);
  assert.ok(!(await read(LINES)).some(l => l.includes('connected')), 'one there already says nothing');
  await fake.set({midi: {inputs: []}}); await sleep(200);
  const before = await read(KEY);
  await fake.set({midi: {inputs: [{...keys, handle: 2, arrived: true}]}});
  await page.waitFor(LINES + `.includes('news|Keystation 49 connected|')`, {what: 'the connected line'});
  assert.equal(await read(KEY), before, 'news never lights the Messages key');
  await page.waitFor(LINES + `.every(l => !l.includes('Keystation'))`, {what: 'it fades like other news', timeout: 9000});
  await fake.set({midi: {inputs: [], waiting: [{id: 'k', name: 'Keystation 49'}]}});
  await page.waitFor(LINES + `.includes('attention|Keystation 49 disconnected|')`, {what: 'the controller line'});
  await page.waitFor(LINES + `.length === 0`, {what: 'its line gone', timeout: 9000});
  assert.equal(await read(STRIP), 'Sound is breaking up|Larger buffer', 'one that is over does not wait in the strip');
  await goesOn(); await update(page); await sleep(200);
  assert.equal(await read(`document.getElementById('update-notice').offsetWidth`), 0, 'the update gives way');
  await page.clickOn('#messages-key'); await sleep(400);
  const menu = await read(`[...document.querySelectorAll('.kit-pop .menu-title, .kit-pop .menu-row .label')].map(e => e.textContent)`);
  assert.deepEqual(menu, ['Now', 'Sound is breaking up', 'Earlier', 'Keystation 49 disconnected', 'Keystation 49 connected', 'Track 3 removed'], 'now, then earlier, newest first');
  assert.equal(await read(KEY), true, 'the key stays under its open Menu'); await shot('4-menu');
  await page.key('Escape'); await sleep(300);
  assert.deepEqual([await read(KEY), await read(STRIP)], [false, 'Sound is breaking up|Larger buffer'], 'read: the key goes, the problem stays');
  // Its key raises the buffer; a changed output starts clean, so the line goes and the update has the strip.
  await fake.clearCommands(); await page.clickOn('.strip-problem .strip-key'); await sleep(200);
  assert.deepEqual((await fake.messages('outputBuffer')).map(m => m.step), [512]);
  assert.equal(await read(STRIP), null, 'dealt with'); assert.equal(await read(KEY), false);
  assert.ok(await read(`document.getElementById('update-notice').offsetWidth > 0`), 'the update is back');
  assert.equal(await read(OVERLAPS), false);
  console.log('ok 2. one-time, the list, its key, the update');

  // ---- 3. Not saving.
  await fake.set({storage: {label: 'Not saved', error: 'Song: No space left on device (os error 28)', canRetry: true}});
  await page.waitFor(LINES + `.length === 1`, {what: 'the red bar'});
  assert.deepEqual(await read(LINES), ['risk|Your song is not being saved. The drive is full.|Try again']); await shot('5-risk');
  assert.equal(await read(`[...document.querySelectorAll('p[role=alert]')].map(p => p.textContent).join()`), 'Your song is not being saved. The drive is full.', 'announced at once');
  await sleep(7000); assert.deepEqual([(await read(LINES)).length, await read(STRIP)], [1, null], 'it stays, never in the strip');
  await fake.clearCommands(); await page.clickOn('.note-toast-key'); await sleep(200);
  assert.ok((await fake.commands()).some(c => c.name === 'desktop_save'), 'Try again saves'); assert.equal((await read(LINES)).length, 1, 'and it stays until it is saved');
  await fake.set({storage: {label: 'Saving…', error: null, pending: true}}); await sleep(400); assert.equal((await read(LINES)).length, 1, 'while it tries');
  await fake.set({storage: {label: 'Saved locally', pending: false}}); await sleep(600); assert.deepEqual(await read(LINES), [], 'saved');
  assert.equal(await read(`(window.__noteAlerts || []).length`), 0, 'no alert');
  // A take that was not recorded: until OK, or until the next one records. A refusal is still an alert.
  const notice = text => fake.set({audioTracks: {notice: text}});
  await notice('The take could not be recorded: No space left on device (os error 28)'); await sleep(500);
  assert.deepEqual(await read(LINES), ['risk|The take could not be recorded. The drive is full.|OK']);
  await page.clickOn('.note-toast-key'); await sleep(400); assert.deepEqual([await read(LINES), await read(KEY)], [[], false], 'OK');
  await notice('Finish recording before changing the buffer.'); await sleep(500);
  assert.deepEqual([await read(LINES), await read(`(window.__noteAlerts || []).map(a => a.message)`)], [[], ['Finish recording before changing the buffer.']], 'a refusal');
  await notice(null);
  await read(`window.dispatchEvent(new CustomEvent('note-backup', {detail: {failed: true, space: true}})), true`); await sleep(300);
  assert.deepEqual(await read(LINES), ['attention|The daily backup failed. There is not enough free disk space.|']);
  await read(`window.dispatchEvent(new CustomEvent('note-backup', {detail: {failed: false, space: false}})), true`); await sleep(400);
  assert.deepEqual(await read(LINES), [], 'and worked again');
  console.log('ok 3. work at risk');

  // ---- 4. Another window's news.
  const panel = await openPanelWindow(launched, 'mixer', {width: 720, height: 600});
  await panel.eval(`import('/src/ui/notify.js').then(m => (m.toast('Chain saved'), true))`); await sleep(400);
  assert.deepEqual(await panel.eval(LINES), ['news|Chain saved|'], 'shown where it was done');
  assert.ok(await panel.eval(`(r => r.height < 60 && getComputedStyle(document.querySelector('#note-toasts')).position === 'fixed' && document.querySelector('p.note-sr').offsetWidth <= 1)(document.querySelector('.note-toast').getBoundingClientRect())`), 'as a line');
  if (SHOTS) writeFileSync(join(SHOTS, 'panel-news.png'), Buffer.from((await panel.send('Page.captureScreenshot', {format: 'png'})).data, 'base64'));
  assert.deepEqual(await read(LINES), [], 'not in the main window too');
  assert.equal(await read(`import('/src/ui/notify.js').then(m => m.messages.all[0].text)`), 'Chain saved', 'but in its list');
  await panel.eval(`import('/src/ui/notify.js').then(m => (m.attention('t', 'Something is wrong', {log: 'x'}), true))`); await sleep(400);
  assert.deepEqual([(await panel.eval(LINES)).filter(l => /wrong/.test(l)), await read(LINES)], [[], ['attention|Something is wrong|']], 'a problem is the main window’s to show');
  const told = (await fake.commands()).filter(c => c.name === 'desktop_diagnostic').map(c => c.args.value.message).filter(Boolean);
  assert.deepEqual(told, ['risk: a take was not recorded: The drive is full.', 'attention: x'], 'the log since: each once, in its own words');
  console.log('ok 4. one list for every window');
  await launched.close();
}
{
  // The smallest window (src-tauri/tauri.conf.json minWidth and minHeight).
  const size = {width: 640, height: 680}, {launched, page, fake, read, shot, breaking} = await open(size);
  await read(`import('/src/ui/notify.js').then(m => (m.toast('Track 2 cleared · ⌘Z to undo'), true))`); await shot('1-news');
  await update(page); await sleep(200); assert.equal(await read(OVERLAPS), false); await shot('0-update');
  await breaking(); await page.waitFor(LINES + `.length === 1`, {what: 'the line'}); await shot('2-attention-scene');
  await page.waitFor(STRIP + ` !== null`, {what: 'the strip', timeout: 8000}); await sleep(300);
  assert.equal(await read(OVERLAPS), false); assert.equal(await read(`document.getElementById('update-notice').offsetWidth`), 0); await shot('3-attention-strip-update-waiting');
  await page.clickOn('#messages-key'); await sleep(300);
  assert.ok(await read(`(r => r.left >= 0 && r.right <= innerWidth)(document.querySelector('.kit-pop').getBoundingClientRect())`), 'the Menu fits'); await shot('4-menu');
  await page.key('Escape');
  await fake.set({output: {error: 'gone', notice: 'A very long audio interface name (Thunderbolt) 18i20 disconnected. Sound is off.'}}); await sleep(6900);
  assert.equal(await read(OVERLAPS), false, 'the latest problem, still inside'); assert.equal(await read(STRIP), 'Sound is off|');
  await fake.set({storage: {label: 'Not saved', error: 'Song: No space left on device (os error 28)', canRetry: true}}); await page.waitFor(LINES + `.length === 1`, {what: 'the red bar'}); await shot('5-risk');
  console.log('ok 5. the smallest window');
  await launched.close();
}
assert.deepEqual(errors, []);
console.log(J({accepted: true}));
