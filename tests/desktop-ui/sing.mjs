// Sing while playing (docs/recording/PLAN.md): one pass records the keys to Track 1 and the voice to Track 2, from the
// one place that arms a track: the audio track's Arm word. The real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR profile. No app window, no sound, no mic.
//   - While Track 1 (MIDI) is the record target, Track 2's Arm arms it alongside: the page sends loop "targets" (track 1,
//     value 2) and opens the input; both headers show armed from the publication's armed and withAudio; ● says it
//     records both.
//   - ● records both: two live regions draw during the pass (the notes on Track 1, the growing waveform on Track 2); ●
//     stops it; one ⌘Z takes both back.
//   - With the band closed, ⌘R records both and the scene's line says "Recording Track 1 and audio on Track 2 · bar n".
//   - Arm again, or choosing Track 1 alone, sends "arm" and drops the alongside track; with an audio track as the
//     record target, Arm behaves as before (no "targets").
//
//   node tests/desktop-ui/sing.mjs [--shots <dir>]      (needs a build: npm run build)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const args = process.argv.slice(2), shotsAt = args.indexOf('--shots');
const shots = shotsAt >= 0 ? resolve(args[shotsAt + 1]) : null;
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify, META = 4, RECORD_KEY = process.platform === 'darwin' ? '⌘R' : 'Ctrl+R';

await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const head = t => `.tracks-head[data-track="${t}"]`;
  const scene = () => read(`(window.__noteLast?.() ?? '')`);
  const heads = () => read(`[0, 1].map(t => document.querySelector('.tracks-head[data-track="' + t + '"]').dataset.state || '')`);
  const targets = async () => (await fake.messages('loop')).filter(m => m.action === 'targets' || m.action === 'arm').map(m => [m.action, m.track, m.value]);
  // The loop's commands go one at a time through their own lane (src/desktop/client.ts): one sent with a press may reach
  // the host after the input it opened. Wait (up to 2 s) for the first of them to arrive before reading them.
  const targetsSent = async () => { for (let i = 0; i < 40 && !(await targets()).length; i++) await sleep(50); return targets(); };
  const shot = async (name, clip) => {
    if (!shots) return;
    const {data} = await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})});
    const file = resolve(shots, name + '.png'); writeFileSync(file, Buffer.from(data, 'base64')); console.log('  shot', file);
  };
  const band = async () => read(`(r => ({x: 0, y: Math.max(0, r.y - 8), width: innerWidth, height: innerHeight - Math.max(0, r.y - 8)}))(document.getElementById('tracks-band').getBoundingClientRect())`);
  await read(`__vizi.setTempo(90), true`); await fake.set({tempo: 90});
  await fake.send({type: 'trackKind', track: 1, kind: 'audio'});
  await sleep(800);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`);
  await page.waitFor(`document.querySelector(${J(head(1))}).dataset.kind === 'audio'`, {what: 'Track 2 an audio track'});
  await sleep(900);
  assert.equal(await read(`__vizi.looper.armed`), 0, 'Track 1 is the record target');

  // ---- Track 2's Arm, while Track 1 (MIDI) is the record target: alongside.
  await fake.clearCommands();
  await page.clickOn(head(1) + ' .tracks-arm');
  await page.waitFor(`__vizi.looper.withAudio === 1 && window.NoteDesktop.snapshot().audioTracks?.input.open`, {what: 'Track 2 armed alongside, its input open'});
  assert.deepEqual(await targets(), [['targets', 0, 1]], 'Arm sent loop targets: Track 1 for the keys, Track 2 for the input');
  assert.ok((await fake.messages('audioArm')).some(m => m.enabled === true), 'Arm opened the input');
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-arm')}).getAttribute('aria-pressed') === 'true'`, {what: 'Arm lit'});
  assert.deepEqual(await heads(), ['armed', 'armed'], 'both headers show armed');
  assert.equal(await read(`__vizi.looper.armed`), 0, 'Track 1 stays the record target');
  assert.equal(await read(`document.getElementById('display-record').title`), 'Record Track 1 and Track 2 (' + RECORD_KEY + ')');
  assert.equal(await read(`document.querySelectorAll('.panel.open, .kit-pop, .tracks-sheet').length`), 0, 'no panel or menu opened');
  await sleep(600);
  await shot('01-armed-alongside', await band());
  ok('Track 2\'s Arm arms it alongside Track 1 (loop targets 0, 1; input open); both headers armed; ● says ' + J(await read(`document.getElementById('display-record').title`)));

  // ---- ● records both: two live regions, then one part each; one ⌘Z takes both back.
  await page.clickOn('#display-record');
  await page.waitFor(`!__vizi.looper.countIn && __vizi.looper.state === 'recording'`, {timeout: 10000, what: '● to count in and record'});
  for (const k of ['a', 'd', 'g', 'k', 'g', 'd']) { await page.key(k, 0, 220); await sleep(160); }
  const live = `__vizi.looper.regions().filter(r => r.live).map(r => [r.track, !!r.audio]).sort()`;
  await page.waitFor(`JSON.stringify(${live}) === '[[0,false],[1,true]]'`, {what: 'a live region on each track'});
  assert.deepEqual(await heads(), ['recording', 'recording'], 'both headers show recording');
  await page.waitFor(`(id => !!id && (window.NoteDesktop.snapshot().audioTracks.takes.find(t => t.id === id)?.seconds || 0) > 1)(window.NoteDesktop.snapshot().audioTracks.recording)`, {what: 'the take growing'});
  await sleep(700); // the waveform's overview arrives
  const toast = await read(`(window.__noteLast?.() ?? '')`);
  await shot('02-recording-both', await band());
  ok('● records both: live regions ' + J(await read(live)) + ', both headers recording; the band said ' + J(toast));
  await page.clickOn('#display-record');
  await page.waitFor(`__vizi.looper.state === 'paused' && __vizi.looper.layerCount === 2`, {timeout: 8000, what: '● to stop'});
  const parts = `__vizi.looper.regions().filter(r => !r.live).map(r => [r.track, !!r.audio]).sort()`;
  await page.waitFor(`JSON.stringify(${parts}) === '[[0,false],[1,true]]'`, {what: 'a part on each track'});
  await sleep(500);
  await shot('03-after-the-pass', await band());
  ok('● stops: a part on each track ' + J(await read(parts)));
  await page.key('z', META);
  await page.waitFor(`__vizi.looper.layerCount === 0 && __vizi.looper.regions().length === 0`, {timeout: 8000, what: 'one ⌘Z to take both back'});
  assert.equal((await fake.messages('loop')).filter(m => m.action === 'undo').length, 1, 'one undo');
  assert.equal(await read(`__vizi.looper.withAudio`), 1, 'still armed alongside after the undo');
  ok('One ⌘Z takes back the notes and the take');

  // ---- With the band closed, ⌘R records both and the scene's line says so.
  await page.clickOn('#tracks-toggle'); await page.waitFor(`!document.body.classList.contains('tracks-open')`); await sleep(500);
  await page.key('r', META);
  await page.waitFor(`!__vizi.looper.countIn && __vizi.looper.state === 'recording'`, {timeout: 10000, what: '⌘R to record'});
  for (const k of ['a', 'g']) { await page.key(k, 0, 250); await sleep(200); }
  await page.waitFor(`/^Recording Track 1 and audio on Track 2 · bar [1-9]$/.test((window.__noteLast?.() ?? ''))`, {what: 'the scene line naming both'});
  const line = await scene();
  assert.equal(await read(`document.querySelectorAll('.panel.open').length`), 0, 'nothing over the scene');
  await shot('04-scene-line');
  ok('With the band closed, ⌘R records both; the scene says ' + J(line));
  await page.key('r', META);
  await page.waitFor(`__vizi.looper.state === 'paused' && __vizi.looper.layerCount === 2`, {timeout: 8000, what: '⌘R to stop'});

  // ---- Arm again drops the alongside track; choosing Track 1 alone does too.
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(700);
  await fake.clearCommands();
  await page.clickOn(head(1) + ' .tracks-arm');
  await page.waitFor(`__vizi.looper.withAudio == null && !window.NoteDesktop.snapshot().audioTracks?.input.open`, {what: 'Arm again to drop Track 2'});
  assert.deepEqual(await targets(), [['arm', 0, null]], 'Arm again sends arm Track 1');
  await page.waitFor(`JSON.stringify([0, 1].map(t => document.querySelector('.tracks-head[data-track="' + t + '"]').dataset.state || '')) === '["armed",""]'`, {what: 'only Track 1 armed'});
  assert.equal(await read(`document.getElementById('display-record').title`), 'Record Track 1 (' + RECORD_KEY + ')');
  ok('Arm again: arm Track 1; Track 2 drops (input closed), ● records Track 1');
  await page.clickOn(head(1) + ' .tracks-arm');
  await page.waitFor(`__vizi.looper.withAudio === 1`, {what: 'armed alongside again'});
  // The engine's answer, not only the request: its input open again (else a later "closed" is the old state's).
  await page.waitFor(`window.NoteDesktop.snapshot().audioTracks?.input.open === true`, {what: 'the input open again'});
  await fake.clearCommands();
  await page.clickOn(head(0) + ' .tracks-name');
  await page.waitFor(`__vizi.looper.withAudio == null`, {what: 'Track 1 chosen alone'});
  // The engine closes the input once the record target is a MIDI track (audio_tracks.rs follow; the fake host the same).
  await page.waitFor(`(i => !!i && !i.armed && !i.open)(window.NoteDesktop.snapshot().audioTracks?.input)`, {what: 'Track 2\'s input closed'});
  assert.deepEqual(await targetsSent(), [['arm', 0, null]], 'choosing Track 1 sends arm');
  ok('Choosing Track 1 alone sends arm and drops the alongside track');

  // ---- An audio track as the record target: Arm behaves as before.
  await page.clickOn(head(1) + ' .tracks-name');
  await page.waitFor(`__vizi.looper.armed === 1`, {what: 'Track 2 the record target'});
  // The headers show it (the engine answered): a press now meets the header as it stands, and no arm is still on its way.
  await page.waitFor(`JSON.stringify([0, 1].map(t => document.querySelector('.tracks-head[data-track="' + t + '"]').dataset.state || '')) === '["","armed"]'`, {what: 'Track 2\'s header armed'});
  await sleep(300);
  await fake.clearCommands();
  await page.clickOn(head(1) + ' .tracks-arm');
  await page.waitFor(`window.NoteDesktop.snapshot().audioTracks?.input.open`, {what: 'the input open'});
  assert.deepEqual(await targetsSent(), [['arm', 1, null]], 'no targets: Track 2 alone');
  assert.equal(await read(`__vizi.looper.withAudio`), null);
  assert.deepEqual(await heads(), ['', 'armed']);
  ok('With Track 2 the record target, Arm arms it alone, as before');

  assert.deepEqual(errors, []);
  console.log(J({accepted: true}));
});
