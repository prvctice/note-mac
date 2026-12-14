// Play with drums alone (2026-11-08), on the real desktop page and the fake desktop host (the shared Rust looper from
// the WASM build): muted headless Chrome, its own $TMPDIR profile, no app window, no sound, no mic.
//   1. An empty song: ▶ is dim and says "Nothing to play yet: record, or write a beat in Drums"; Space and ▶ send no
//      Play; the drum panel's Play is dim with the same words, and the empty pattern says how to start.
//   2. A step written: the hint goes, ▶ and the panel's Play are enabled (the looper's published `playable`, nothing
//      worked out from the layer count), and Space plays the drums alone: the time runs, the step under the playhead
//      lights, and the panel's Play reads Stop.
//   3. The panel's Play is the same transport: it stops and plays the song, and ▶ follows.
//   4. The floating window: its Play asks the main window (the shared store), mirrors the transport, and is dim while
//      the song has nothing to play.
//   STILLS=<dir> node tests/desktop-ui/drums-play.mjs   (needs a build: npm run build) writes two stills there.
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const NOTHING = 'Nothing to play yet: record, or write a beat in Drums', HINT = 'Click steps to write a beat, then press Play';
const STILLS = process.env.STILLS || null;
if (STILLS) mkdirSync(STILLS, {recursive: true});
const failures = [];
const check = async (name, fn) => {
  try { await fn(); console.log('ok', name); } catch (error) { failures.push(name); console.log('FAIL', name + ':', error.message.split('\n')[0]); }
};
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const still = async name => {
    if (!STILLS) return;
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(join(STILLS, name), Buffer.from(data, 'base64'));
  };
  const phase = () => read(`NoteDesktop.snapshot().audio?.loop?.state?.phase ?? 'empty'`);
  const plays = async () => (await fake.messages('loop')).filter(m => m.action === 'play').length;
  const cap = () => read(`(() => { const b = document.getElementById('display-play'); return {label: b.getAttribute('aria-label'), description: b.getAttribute('aria-description'), disabled: b.getAttribute('aria-disabled'), title: b.title}; })()`);
  const word = () => read(`(() => { const b = document.querySelector('#side-panel .dm-play'); return b && {text: b.textContent, label: b.getAttribute('aria-label'), description: b.getAttribute('aria-description'), disabled: b.getAttribute('aria-disabled'), title: b.title, running: b.classList.contains('running')}; })()`);
  // The hint is the panel's display's (its words as text: #side-panel-status).
  const hint = () => read(`(t => ({text: t.includes(${JSON.stringify(HINT)}) ? ${JSON.stringify(HINT)} : t, empty: t.includes(${JSON.stringify(HINT)})}))(document.getElementById('side-panel-status')?.textContent || '')`);
  await sleep(1200);
  await page.clickOn('#kb-collapse'); await sleep(600);

  await check('1. an empty song: ▶ is dim and says why; Space and ▶ send no Play', async () => {
    assert.equal(await read(`NoteDesktop.snapshot().audio?.loop?.state?.playable`), false, 'the looper publishes nothing to play');
    const c = await cap();
    assert.equal(c.disabled, 'true');
    assert.equal(c.title, NOTHING);
    assert.equal(c.label, 'Play');
    assert.equal(c.description, NOTHING, 'its accessible description says why');
    await fake.clearCommands();
    await page.clickOn('#display-play'); await sleep(200);
    await read(`document.activeElement?.blur?.(), true`);
    await page.key(' '); await sleep(300);
    assert.equal(await plays(), 0, 'no Play was sent');
    assert.equal(await phase(), 'empty');
  });

  await page.clickOn('#drums-toggle');
  await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid') && !document.querySelector('#side-panel.side-leaving')`, {what: 'the drum panel'});
  await sleep(700);

  await check('1b. the drum panel: Play is dim with the same words; the empty pattern says how to start', async () => {
    const w = await word();
    assert.ok(w, 'the panel has a Play');
    assert.equal(w.text, 'Play');
    assert.equal(w.disabled, 'true');
    assert.equal(w.title, NOTHING);
    assert.equal(w.label, 'Play'); assert.equal(w.description, NOTHING);
    const h = await hint();
    assert.deepEqual(h, {text: HINT, empty: true});
    await fake.clearCommands();
    await page.clickOn('#side-panel .dm-play'); await sleep(300);
    assert.equal(await plays(), 0, 'a dim Play sends nothing');
    await still('drums-empty-pattern-hint.png');
  });

  await check('2. a step written: the hint goes, Play is enabled, and Space plays the drums alone', async () => {
    for (const col of [0, 4, 8, 12]) { await page.clickOn(`#dm-cell-0-${col}`); await sleep(120); }
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.playable === true`, {what: 'the looper says playable'});
    await sleep(300);
    const h = await hint();
    assert.equal(h.empty, false, 'the hint went: ' + h.text);
    assert.notEqual(h.text, HINT);
    assert.equal(await read(`NoteDesktop.snapshot().audio?.loop?.state?.layers`), 0, 'no notes: drums alone');
    const c = await cap();
    assert.equal(c.disabled, 'false'); assert.equal(c.title, 'Play (Space)'); assert.equal(c.label, 'Play'); assert.equal(c.description, null);
    const w = await word();
    assert.equal(w.disabled, 'false'); assert.equal(w.title, 'Play (Space)'); assert.equal(w.description, null);
    await fake.clearCommands();
    await read(`document.activeElement?.blur?.(), true`);
    await page.key(' ');
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'playing'`, {what: 'playing'});
    assert.equal(await plays(), 1, 'one Play');
    const p0 = await read(`NoteDesktop.snapshot().audio.loop.position`); await sleep(700);
    const p1 = await read(`NoteDesktop.snapshot().audio.loop.position`);
    assert.ok(p1 !== p0, 'the time runs: ' + p0 + ' → ' + p1);
    assert.equal(await read(`NoteDesktop.snapshot().audio.loop.state.beats`), 4, 'the song is the pattern\'s bar');
    await page.waitFor(`!!document.querySelector('#side-panel .dm-rest.now')`, {what: 'the step under the playhead lit'});
    await page.waitFor(`document.querySelector('#side-panel .dm-play')?.textContent === 'Stop'`, {what: 'the panel reads Stop'});
    const w2 = await word();
    assert.equal(w2.running, true); assert.equal(w2.label, 'Stop'); assert.equal(w2.title, 'Stop (Space)');
    assert.equal((await cap()).label, 'Stop', '▶ reads Stop too');
    await sleep(250);
    await still('drums-alone-playing-panel-stop.png');
  });

  await check('3. the panel\'s Play is the same transport: Stop, then Play again', async () => {
    await fake.clearCommands();
    await page.clickOn('#side-panel .dm-play');
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'paused'`, {what: 'stopped'});
    assert.equal((await fake.messages('loop')).filter(m => m.action === 'stop').length, 1, 'one Stop, through the one transport');
    await page.waitFor(`document.querySelector('#side-panel .dm-play')?.textContent === 'Play'`, {what: 'the panel reads Play'});
    await sleep(500); // past ▶'s quick second press (which goes to the start)
    await page.clickOn('#side-panel .dm-play');
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'playing'`, {what: 'playing again'});
    assert.equal((await cap()).label, 'Stop');
    await page.clickOn('#display-play');
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.phase === 'paused'`, {what: 'stopped by ▶'});
    await page.waitFor(`document.querySelector('#side-panel .dm-play')?.textContent === 'Play'`, {what: 'the panel follows ▶'});
  });

  await check('3b. erasing the last step: nothing to play again, the hint is back', async () => {
    // (A click on a hit selects it; the edit itself, as a sideways drag or Delete sends it.)
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: false}, gesture: null});
    await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.playable === false`, {what: 'the looper says nothing to play'});
    await sleep(300);
    assert.deepEqual(await hint(), {text: HINT, empty: true});
    assert.equal((await cap()).disabled, 'true');
    assert.equal((await word()).disabled, 'true');
  });

  await check('4. the floating window: its Play asks the main window, mirrors the transport, and is dim when empty', async () => {
    // The main window runs what the floating one asks (a storage event): ▶'s own press.
    const ran = await read(`(() => { const got = []; document.getElementById('display-play').addEventListener('click', () => got.push('play'), {once: true});
      window.dispatchEvent(new StorageEvent('storage', {key: 'note.panel-transport.v1', newValue: JSON.stringify({name: 'playStop', at: 2})})); return got; })()`);
    assert.deepEqual(ran, ['play']);
    await read(`__vizi.sidePanel.popOut()`); await sleep(300);
    await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
    await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .dm .dm-grid')`, {what: 'the floating drum machine'});
    await sleep(500);
    assert.equal((await word()).disabled, 'true', 'nothing to play yet');
    assert.deepEqual(await hint(), {text: HINT, empty: true});
    await read(`localStorage.removeItem('note.panel-transport.v1'), true`);
    await page.clickOn('#side-panel .dm-play'); await sleep(200);
    assert.equal(await read(`localStorage.getItem('note.panel-transport.v1')`), null, 'a dim Play asks nothing');
    await page.clickOn('#dm-cell-0-0');
    await page.waitFor(`document.querySelector('#side-panel .dm-play')?.getAttribute('aria-disabled') === 'false'`, {what: 'Play enabled'});
    await page.clickOn('#side-panel .dm-play'); await sleep(200);
    assert.equal(JSON.parse(await read(`localStorage.getItem('note.panel-transport.v1')`))?.name, 'playStop', 'Play asks the main window');
    // The transport plays (the main window ran it): the floating Play reads Stop.
    await fake.send({type: 'loop', action: 'play', track: null, value: null, ticket: null});
    await page.waitFor(`document.querySelector('#side-panel .dm-play')?.textContent === 'Stop'`, {what: 'the floating Play mirrors the transport'});
    await page.waitFor(`!!document.querySelector('#side-panel .dm-rest.now')`, {what: 'the step under the playhead lit'});
    await fake.send({type: 'loop', action: 'stop', track: null, value: null, ticket: null});
    await page.waitFor(`document.querySelector('#side-panel .dm-play')?.textContent === 'Play'`, {what: 'and Play again once stopped'});
  });

  assert.deepEqual(failures, [], 'failed: ' + failures.join('; '));
  assert.deepEqual(errors, [], 'no page errors');
}, {scene: 'passage'});
console.log('PASS drums play: empty songs refuse play and say why, drums alone play, the panel\'s Play is the one transport, docked and floating');
