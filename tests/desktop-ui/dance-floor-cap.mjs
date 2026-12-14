// Dance Floor at its cap (DIRECTION.md, The visuals' choices; the owner, 2026-11-14: "the dance floor note is right", the
// decision "fix the behaviour at the cap so every note shows"): on the real desktop page and the fake host, muted
// headless Chrome, no app window, no sound.
//   - Dancers (Tim): the floor holds 36; past that every note still drops a new dancer at once (the oldest one standing
//     tumbles off), and the count stays bounded (36 standing, at most 12 rolling away).
//   - Disco balls: every note drops a ball, bounded by 128 on the floor and at most 16 shrinking away (the oldest leaves
//     past the cap; balls roll off and age out, so a person's pace does not reach it).
//   node tests/desktop-ui/dance-floor-cap.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const ok = t => console.log('ok', t);
const {page, close} = await launch({root: ROOT, width: 1280, height: 800});
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
const read = e => page.eval(e);
const STATS = `(__vizi.sceneStats('skate') || {})`;
const KEYS = ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k'];
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'overflow'}); await sleep(1500);
  await page.clickOn('#kb-collapse').catch(() => {}); await sleep(300);
  await page.waitFor(`__vizi.sceneWorld === 'overflow' && ${STATS}.mode === 'overflow'`, {what: 'Dance Floor running', timeout: 30000});

  // A note: one key held for a few frames (the scene reads the held notes each frame), then released.
  const note = async i => { await page.key(KEYS[i % KEYS.length], 0, 70); await sleep(40); };
  const run = async ({subject, cap, most, notes, count}) => {
    await read(`__vizi.shell.applySubject(${JSON.stringify(subject)}), true`); await sleep(800);
    if (subject === 'tim') await page.waitFor(`${STATS}.castReady === true`, {what: 'the dancers loaded', timeout: 30000});
    let peak = 0;
    for (let i = 0; i < notes; i++) {
      const before = await read(`${STATS}.${count} || 0`);
      await note(i);
      await page.waitFor(`(${STATS}.${count} || 0) === ${before + 1}`, {what: `note ${i + 1} (${subject}) drops a new one (${before} before)`, timeout: 3000});
      peak = Math.max(peak, await read(`${STATS}.objects`));
    }
    const s = await read(STATS);
    assert.ok(peak <= most, `${subject}: the count stays bounded (${peak} at most ${most})`);
    if (cap) assert.ok(peak >= cap, `${subject}: the floor reached its cap (${peak} of ${cap})`);
    return {peak, s};
  };
  // Dancers: 80 notes, well past a cap of 36 (landings topple neighbours off, so the floor fills slower than a note a dancer); every one lands.
  let r = await run({subject: 'tim', cap: 36, most: 36 + 12 + 1, notes: 80, count: 'attacks'});
  assert.equal(r.s.queued, 0, 'no note waits in a queue');
  ok(`dancers: 80 notes, 80 new dancers, at most ${r.peak} on screen (36 standing, the oldest tumbling off)`);
  // Disco balls: every one of 140 notes drops a ball, the count bounded by 128 and its 16 leavers. (Balls roll off the
  // floor's edge and age out, so played at a person's pace the floor holds a few dozen: the cap is the guard.)
  r = await run({subject: 'balls', cap: 0, most: 128 + 16, notes: 140, count: 'spawned'});
  ok(`disco balls: 140 notes, 140 new balls, at most ${r.peak} on screen`);
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS dance floor cap: every note shows a new dancer or ball past the cap; the count stays bounded');
} finally { close(); }
