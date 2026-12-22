// Exercise a packaged Play build on a private simulated Web MIDI input.
// node tests/web/midi-response.mjs [play build folder]; with none, it makes one after npm run build.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, serve} from '../lib/browser.mjs';

let site = process.argv[2], built = null;
if (!site) {
  built = mkdtempSync(join(tmpdir(), 'note-midi-response-'));
  execFileSync(process.execPath, [fileURLToPath(new URL('../../scripts/build-release.mjs', import.meta.url)),
    '--play', '--base=/note/', '--without-media', '--out=' + built], {stdio: 'inherit'});
  site = join(built, 'site');
}
const server = await serve(resolve(site), 0, {prefix: '/note/'});
let browser;
try {
  browser = await launch({root: null, width: 1280, height: 800});
  const page = browser.page;
  await page.send('Page.addScriptToEvaluateOnNewDocument', {source: `
    window.keys = {id:'mini', name:'Minilab37 MIDI', type:'input', state:'connected'};
    window.access = {inputs:[keys]};
    Object.defineProperty(navigator,'requestMIDIAccess',{value:async()=>access});
  `});
  const start = async () => {
    await page.goto(server.base + 'index.html?test&mute=1&welcome=0');
    await page.waitFor('!!window.__vizi && !!window.__NOTE_WEB_HOST__', {timeout: 30000});
    await page.key('a');
    await page.waitFor('!!keys.onmidimessage');
    // The Sound panel can reopen automatically on the second visit.
    if (!await page.eval("!!document.querySelector('#sound-midi-response')")) await page.clickOn('#audio-toggle');
    await page.waitFor("!!document.querySelector('#sound-midi-response')?.offsetWidth");
    await page.waitFor(`(() => {
      const key = document.querySelector('#sound-midi-response');
      if (!key || key.getAnimations({subtree: false}).length) return false;
      const box = key.getBoundingClientRect();
      return key.contains(document.elementFromPoint(box.x+box.width/2, box.y+box.height/2));
    })()`);
    await page.eval("document.querySelector('#sound-midi-response').click()");
    await page.waitFor("!!document.querySelector('[role=menuitemradio]')");
  };
  const item = label => '[role=menuitemradio][data-label="'+label+'"]';
  await start();
  assert.equal(await page.eval(`document.querySelector('${item('Normal')}').getAttribute('aria-checked')`), 'true');
  await page.clickOn(item('Custom…'));
  await page.waitFor("!!document.querySelector('dialog[open] #custom-amount')");
  await page.eval('keys.onmidimessage({data:[144,60,98]});keys.onmidimessage({data:[128,60,0]});true');
  await page.waitFor("document.querySelector('.response-live')?.textContent === 'Keyboard 98 → Played 75'");
  await page.eval("document.querySelector('dialog[open]').close();true");
  await page.clickOn('#sound-midi-response');
  await page.clickOn(item('Soft'));
  await page.waitFor("!document.querySelector('[role=menuitemradio]')");
  await start();
  assert.equal(await page.eval(`document.querySelector('${item('Soft')}').getAttribute('aria-checked')`), 'true');
  await page.eval("keys.state='disconnected';access.onstatechange({port:keys});true");
  await page.waitFor("document.querySelector('#sound-midi-response').hidden");
  console.log('PASS web MIDI default, live response graph, saved preset and disconnect');
} finally {
  if (browser) await browser.close();
  await new Promise(r => server.server.close(r));
  if (built) rmSync(built, {recursive: true, force: true});
}
