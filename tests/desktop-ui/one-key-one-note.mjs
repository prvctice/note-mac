// One key press is one note: exactly one note-on and one note-off reach the native session (the owner, 2026-11-16, a
// "da dum" he heard on the Piano: it was his headphones, but nothing checked that a press sends one note).
// Headless, on the real desktop page and the fake desktop host (muted, no app window):
//   - a computer key tapped (40 ms), held (600 ms) and held with the system's key repeat (repeated keyDown events with
//     `autoRepeat`, as macOS sends them): one 'on' and one 'off' each, the same pitch, the off after the on;
//   - the same key tapped five times quickly: five of each, paired;
//   - the on-screen keys, one pointer press and release: one 'on' and one 'off';
//   - and the engine (the fake's voices) starts one voice per press.
//   node tests/desktop-ui/one-key-one-note.mjs      (needs npm run build:ts and the WASM core)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const {page, close} = await launch({root: ROOT, width: 1440, height: 868});
const read = e => page.eval(e);
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
let failures = 0;
const check = async (name, fn) => {
  try { await fn(); console.log('ok', name); } catch (e) { failures++; console.log('FAIL', name, '\n  ', e.message); }
};
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud'}); await sleep(1200);
  const notes = async () => ({
    on: (await fake.messages('on')).map(m => m.midi),
    off: (await fake.messages('off')).map(m => m.midi),
    order: (await fake.messages()).filter(m => m.type === 'on' || m.type === 'off').map(m => m.type),
    voices: (await fake.voicesOn()).filter(v => v.owner === 'player').length,
  });
  const reset = async () => { await read(`document.activeElement?.blur?.(), true`); await fake.clearCommands(); await fake.clearVoices(); };
  const one = (n, presses = 1) => {
    assert.equal(n.on.length, presses, 'note-ons: ' + JSON.stringify(n));
    assert.equal(n.off.length, presses, 'note-offs: ' + JSON.stringify(n));
    assert.deepEqual(n.off, n.on, 'each off is its on\'s pitch');
    assert.deepEqual(n.order, Array.from({length: presses}, () => ['on', 'off']).flat(), 'on then off, press by press');
    assert.equal(n.voices, presses, 'one voice per press');
  };

  for (const [name, hold] of [['tapped', 40], ['held', 600]]) {
    await check(`a computer key ${name} sends one note-on and one note-off`, async () => {
      await reset();
      await page.key('a', 0, hold); await sleep(400);
      one(await notes());
    });
  }

  await check('a computer key held through the key repeat sends one note-on and one note-off', async () => {
    await reset();
    await page.keyDown('a'); await sleep(250);
    for (let i = 0; i < 8; i++) {
      await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: 'a', code: 'KeyA', windowsVirtualKeyCode: 65, autoRepeat: true, text: 'a', unmodifiedText: 'a'});
      await sleep(35);
    }
    await page.keyUp('a'); await sleep(400);
    one(await notes());
  });

  await check('five quick taps send five note-ons and five note-offs, paired', async () => {
    await reset();
    for (let i = 0; i < 5; i++) { await page.key('a', 0, 30); await sleep(60); }
    await sleep(400);
    one(await notes(), 5);
  });

  await check('an on-screen key pressed and released sends one note-on and one note-off', async () => {
    await reset();
    const b = await page.box('#keyboard');
    assert.ok(b, 'the on-screen keys show');
    const x = b.x, y = b.y + b.h * 0.3;
    await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y); await sleep(300);
    await page.mouse('mouseReleased', x, y); await sleep(400);
    one(await notes());
  });

  await check('no page errors', async () => assert.deepEqual(errors, []));
} finally {
  await close();
}
if (failures) { console.log(`${failures} failed`); process.exit(1); }
console.log('one key press is one note: all passed');
