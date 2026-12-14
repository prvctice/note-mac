// Real .notesong downloads and picker selections on the web host, in a private, muted Chrome profile.
// Build TypeScript and the web WASM assets before running: node tests/web/song-files-ui.mjs
import assert from 'node:assert/strict';
import {mkdtemp, readFile, readdir, rename, rm, truncate, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {launch, sleep} from '../lib/browser.mjs';

const dir = await mkdtemp(join(tmpdir(), 'note-song-files-ui-'));
const keep = process.argv.includes('--keep');
const browser = await launch({root: process.cwd()});
const {page} = browser;
try {
  await page.send('Browser.setDownloadBehavior', {behavior: 'allow', downloadPath: dir});
  await page.send('Page.setInterceptFileChooserDialog', {enabled: true});
  await page.goto(page.url('index.html?engine=web&test&mute=1&midi=0&welcome=0'));
  await page.waitFor("document.getElementById('web-open-song-file') && globalThis.NoteDesktop?.snapshot()?.audio?.loop", {timeout: 45000});
  await page.waitFor("!!window.__vizi && !document.documentElement.classList.contains('note-loading')");
  await page.eval("window.__vizi.welcome?.current?.stop?.(); true");
  const leaveWarns = () => page.eval("!window.dispatchEvent(new Event('beforeunload', {cancelable: true}))");
  const status = () => page.eval("__NOTE_WEB_HOST__.core.invoke('web_song_file_status')");
  const setTempo = bpm => page.eval("import('/src/desktop/client.js').then(c => c.desktopSend({type:'tempo',bpm:" + bpm + '}))');
  const tempo = bpm => page.waitFor('NoteDesktop.snapshot().audio?.loop?.tempo === ' + bpm);
  const rail = text => page.waitFor("document.getElementById('web-unsaved').textContent === " + JSON.stringify(text));
  async function menu(label) {
    await page.clickOn('#tracks-band .tracks-song');
    const selector = '.kit-pop [role=menu] [data-label=' + JSON.stringify(label) + ']';
    await page.waitFor('!!document.querySelector(' + JSON.stringify(selector) + ')');
    await page.clickOn(selector);
  }
  async function pick(files, fromMenu = false) {
    const chooser = page.once('Page.fileChooserOpened', 7000);
    if (fromMenu) await menu('Open song file…'); else await page.key('o', 2);
    const {backendNodeId} = await chooser;
    await page.send('DOM.setFileInputFiles', {backendNodeId, files});
  }
  async function downloads(count) {
    for (let i = 0; i < 80; i++) {
      const files = (await readdir(dir)).filter(f => f.endsWith('.notesong') && !f.startsWith('broken'));
      if (files.length === count) return files.map(f => join(dir, f));
      await sleep(100);
    }
    throw Error('Expected ' + count + ' completed .notesong downloads');
  }
  const dialog = '.note-alert[open]';
  const decide = async (which, action) => {
    await page.waitFor('document.querySelector(' + JSON.stringify(dialog + ' .note-alert-keys button:' + which + '-child') + ')?.textContent.trim() === ' + JSON.stringify(action));
    await page.clickOn(dialog + ' .note-alert-keys button:' + which + '-child');
    await page.waitFor('!Array.from(document.querySelectorAll(' + JSON.stringify('.note-alert button') + ')).some(b => b.textContent.trim() === ' + JSON.stringify(action) + ')');
  };

  assert.deepEqual(await status(), {dirty: false, title: null});
  assert.equal(await leaveWarns(), false);
  await page.eval("import('/src/desktop/client.js').then(c => c.desktopDrum({kind:'paint',pattern:0,voice:0,steps:[0,6,8],on:true,velocity:0.85}))");
  await setTempo(94); await tempo(94); await rail('Not saved');
  assert.equal(await leaveWarns(), true);
  if (!await page.eval("document.body.classList.contains('tracks-open')")) await page.clickOn('#tracks-toggle');
  await page.waitFor("document.body.classList.contains('tracks-open')");
  await sleep(400);
  await menu('Save song as file…');
  const [downloaded] = await downloads(1);
  const first = join(dir, 'Original copy.notesong');
  await rename(downloaded, first);
  const original = await readFile(first);
  assert.equal(original.subarray(0, 2).toString(), 'PK');
  await rail('Saved');
  assert.equal(await leaveWarns(), false);

  await setTempo(117); await tempo(117); await rail('Not saved');
  await pick([], true);
  assert.equal((await status()).dirty, true);
  await pick([first]);
  await decide('first', 'Cancel');
  await tempo(117);
  assert.equal(await leaveWarns(), true);

  const broken = join(dir, 'broken.notesong');
  await writeFile(broken, 'not a NOTE archive');
  await pick([broken]);
  await decide('last', 'Open song');
  await decide('last', 'OK');
  await tempo(117);
  assert.equal((await status()).dirty, true);

  const oversized = join(dir, 'oversized.tmp');
  await writeFile(oversized, '');
  await truncate(oversized, 64 * 1024 * 1024 + 1);
  await pick([oversized]);
  await decide('last', 'OK');
  await tempo(117);
  assert.equal((await status()).dirty, true);

  await pick([first], true);
  await decide('last', 'Open song');
  await tempo(94); await rail('Saved');
  assert.equal(await leaveWarns(), false);
  await setTempo(106); await tempo(106); await rail('Not saved');
  await page.eval("globalThis.nativeObjectURL = URL.createObjectURL; URL.createObjectURL = () => {throw Error('Download unavailable.')}; true");
  await page.key('s', 10);
  await decide('last', 'OK');
  assert.equal(await leaveWarns(), true);
  await page.eval('URL.createObjectURL = globalThis.nativeObjectURL; true');
  await page.key('s', 10);
  const second = (await downloads(2)).find(file => file !== first);
  if (keep) console.log('Edited .notesong download:', second);
  await rail('Saved');
  assert.equal(await leaveWarns(), false);
  assert.deepEqual(await readFile(first), original);
  console.log('Passed: menu and shortcut, downloaded archives, local file chooser, cancel, corrupt file, dirty state and reopened tempo.');
} finally {
  await browser.close();
  if (!keep) await rm(dir, {recursive: true, force: true});
}
