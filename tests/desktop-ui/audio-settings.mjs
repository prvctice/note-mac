// Settings → Audio → Buffer and an audio track's input Gain, headless: the real desktop page (and Settings' own window)
// on the fake desktop host (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR profile. No app
// window, no sound, no input.
//   - Buffer is a picker of four steps, each its frames and milliseconds at the open rate (128 · 2.7 ms … 1024 · 21.3 ms
//     at 48 kHz; 256 · 2.7 ms … at 96 kHz). Choosing one sends outputBuffer; the display reads out the buffer in use;
//     the choice is remembered (note.output-buffer.v1) and asked for again once on the next start; a stored value that
//     is not a step reads as 256. A device that refuses the size: the display reads the size it really runs and its
//     line says so. While a take records, Buffer cannot change.
//   - Gain sits in the input sheet beside Monitor and Latency trim (the kit's window, minus and plus, in dB, −24 to
//     +24): its keys send audioInput {gainDb}; the engine keeps it (the sheet opened again shows it, and follows the
//     engine's value). The clip lamp says which clip it is (after Gain, or at the interface).
//   - Pair and side, gain and trim are kept across launches (note.audio-inputs.v1) and asked for once at the next launch;
//     a pair the device no longer has, or a field out of range, falls back alone. Monitor is never kept: it starts off.
//   - The input device is kept (note.input-device.v1) and chosen again first, then the setup on it; one unplugged is
//     not asked for and stays kept; System default is kept as such.
//   - No console errors.
//   node tests/desktop-ui/audio-settings.mjs [--shots <dir>]      (needs the TypeScript build and the wasm core)
import assert from 'node:assert/strict';
import {ENGINE_TRACK_COUNT} from '../../src/platform/protocol.generated.js';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';
import {CHECK} from '../../scripts/usability-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const args = process.argv.slice(2), shotsAt = args.indexOf('--shots');
const shots = shotsAt >= 0 ? resolve(args[shotsAt + 1]) : null;
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify;
const ok = text => console.log('ok', text);
const PAGES = [{name: '1440x900', width: 1440, height: 900}, {name: '960x680', width: 960, height: 680}];
const errors = [];
const listen = p => p.on(m => {
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
});
async function shoot(page, name, clip = null) {
  if (!shots) return;
  const {data} = await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})});
  const file = resolve(shots, name + '.png'); writeFileSync(file, Buffer.from(data, 'base64')); console.log('  shot', file);
}
/** The layout check (scripts/usability-shots.mjs CHECK) over the page: what is clipped, cut off,
    overlapping or scrolling sideways; `scope` keeps the findings inside one element (by their `where`). */
async function layout(page, scope) {
  const c = await page.eval(CHECK).catch(e => ({error: e.message}));
  if (c.error) return {error: c.error};
  const inside = list => (list || []).filter(x => !scope || J(x).includes(scope));
  return {clipped: inside(c.clipped), truncated: inside(c.truncated), overlaps: inside(c.overlaps), hscroll: c.hscroll};
}
let close;
try {
  // ===== Buffer, in Settings' own window.
  const launched = await launch({root: ROOT, width: 1440, height: 900}); close = launched.close;
  const page = launched.page; listen(page);
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny'}); await sleep(1000);
  await page.eval(`__vizi.sidePanel.setPage('settings', 'audio'), true`).catch(() => {});
  await page.eval(`window.NoteDesktop.menu('settings'), true`); await sleep(400);
  const open = async (size = {width: 720, height: 760}) => {
    const w = await openPanelWindow(launched, 'settings', size, {}, `!!document.querySelector('#side-panel:not([hidden]) .settings-view')`);
    listen(w); await sleep(500); return w;
  };
  let win = await open();
  const read = e => win.eval(e);
  const rest = () => read(`document.getElementById('side-panel-status').textContent`);
  const displayText = () => read(`document.querySelector('#side-panel .kit-display')?.textContent || ''`);
  const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await win.mouse('mouseMoved', 700, 200); await sleep(250); };
  const items = async () => {
    await win.clickOn('#settings-buffer'); await sleep(250);
    const words = await read(`[...document.querySelectorAll('[role=menu] [role^=menuitem]')].map(b => b.textContent.trim())`);
    await win.key('Escape'); await sleep(200); await untouched(); return words;
  };
  const pick = async words => {
    await win.clickOn('#settings-buffer'); await sleep(250);
    const all = await read(`[...document.querySelectorAll('[role=menu] [role^=menuitem]')].map(b => b.textContent.trim())`);
    const at = all.indexOf(words); assert.ok(at >= 0, words + ' in ' + J(all));
    await read(`[...document.querySelectorAll('[role=menu] [role^=menuitem]')][${at}].click(), true`); await sleep(450); await untouched();
  };
  await untouched();
  assert.equal(await read(`document.querySelector('.settings-page[data-page=audio] .kit-section')?.textContent.includes('Buffer')`), true, 'Buffer in Output');
  assert.deepEqual(await items(), ['128 · 2.7 ms', '256 · 5.3 ms', '512 · 10.7 ms', '1024 · 21.3 ms'], 'four steps at 48 kHz');
  assert.match(await read(`document.getElementById('settings-buffer').getAttribute('aria-label')`), /256 · 5\.3 ms/, 'the default chosen');
  assert.equal(await rest(), 'output MacBook Pro Speakers, rate 48 kHz, buffer 256 · 5.3 ms');
  assert.match(await read(`document.querySelector('.settings-page[data-page=audio]').textContent`), /Smaller feels tighter; larger stops crackles\./, 'one plain hint');
  if (shots) for (const p of PAGES) {
    const w = await open({width: p.width, height: p.height}); await w.eval(`document.activeElement?.blur?.(), true`);
    await w.waitFor(`!document.getElementById('settings-buffer').disabled`, {what: 'Buffer ready'}); await sleep(300);
    const check = await layout(w, null);
    console.log('  settings audio at ' + p.name + ': ' + J(check));
    await shoot(w, 'settings-audio-' + p.name);
    await w.close?.();
  }
  ok('Buffer: four steps, each frames · ms at 48 kHz, 256 chosen; the display reads the buffer; one hint');

  await fake.clearCommands();
  await pick('512 · 10.7 ms');
  assert.deepEqual(await fake.messages('outputBuffer'), [{type: 'outputBuffer', step: 512}], 'outputBuffer sent');
  await untouched();
  await win.waitFor(`document.getElementById('side-panel-status').textContent.endsWith('buffer 512 · 10.7 ms')`, {what: 'the display follows'});
  await page.waitFor(`localStorage.getItem('note.output-buffer.v1') === '512'`, {what: 'the step remembered'});
  ok('Choosing 512 sends outputBuffer, the display reads 512 · 10.7 ms, the step is remembered');

  // A device that refuses fixed sizes: the real size, and the line says so.
  await fake.set({settings: {deviceBuffer: 1024}});
  await pick('128 · 2.7 ms'); await untouched();
  await win.waitFor(`document.getElementById('side-panel-status').textContent.includes('buffer 1024 · 21.3 ms')`, {what: 'the real size in use'}).catch(async e => { console.log('status:', await rest(), '| display:', await displayText()); throw e; });
  const said = await displayText();
  assert.match(said, /runs at 1024/, 'the line says the device runs another size: ' + said);
  assert.match(await read(`document.getElementById('settings-buffer').getAttribute('aria-label')`), /128 · 2\.7 ms/, 'the choice stays as chosen');
  if (shots) await shoot(win, 'settings-audio-refused');
  await fake.set({settings: {deviceBuffer: null}});
  ok('A device that refuses the size: the display reads 1024 · 21.3 ms in use and the line says it runs at 1024');

  // At 96 kHz the steps scale to the same milliseconds.
  await fake.set({output: {sampleRate: 96000}}); await sleep(400);
  assert.deepEqual(await items(), ['256 · 2.7 ms', '512 · 5.3 ms', '1024 · 10.7 ms', '2048 · 21.3 ms'], 'the same milliseconds at 96 kHz');
  await fake.set({output: {sampleRate: 48000}}); await sleep(300);
  // While a take records: held.
  await fake.set({audioTracks: {recording: 'take-9'}});
  await win.waitFor(`document.getElementById('settings-buffer').disabled || document.getElementById('settings-buffer').getAttribute('aria-disabled') === 'true'`, {what: 'Buffer held while recording'});
  await fake.set({audioTracks: {recording: null}});
  await win.waitFor(`!document.getElementById('settings-buffer').disabled`, {what: 'Buffer free again'});
  ok('At 96 kHz the steps read 256 · 2.7 ms … 2048 · 21.3 ms; Buffer is held while a take records');

  // Remembered and asked for again on start; a stored value that is not a step reads as the default.
  await pick('1024 · 21.3 ms');
  await page.waitFor(`localStorage.getItem('note.output-buffer.v1') === '1024'`, {what: '1024 remembered'});
  // A new launch: the engine starts at the default (the page follows it, so the choice is put back after).
  await fake.set({output: {buffer: 256, bufferFrames: 256, bufferRequested: 256}}); await sleep(600);
  await page.eval(`localStorage.setItem('note.output-buffer.v1', '1024'), true`);
  await fake.clearCommands();
  await page.reload();
  await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a reload'});
  await page.waitFor(`__fakeDesktop.messages('outputBuffer').length > 0`, {what: 'the remembered step asked for'});
  assert.deepEqual(await fake.messages('outputBuffer'), [{type: 'outputBuffer', step: 1024}], 'once, the remembered step');
  await page.waitFor(`window.NoteDesktop.snapshot().output?.buffer === 1024`, {what: 'the engine at 1024'}); await sleep(600);
  await page.eval(`localStorage.setItem('note.output-buffer.v1', 'banana'), true`);
  await fake.clearCommands();
  await page.reload();
  await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a reload'});
  // The fake engine starts again at 256 on a reload: a stored value that is not a step is the default, so nothing is
  // asked for (a wrong value is never sent, and the engine stays at 256).
  await sleep(1500);
  assert.deepEqual(await fake.messages('outputBuffer'), [], 'not a step: the default, already open');
  assert.equal(await page.eval(`window.NoteDesktop.snapshot().output.buffer`), 256);
  ok('The step is asked for again once on start (1024); a stored value that is not a step reads as 256');

  // ===== Gain, in the audio track's input sheet (the main page).
  const head = t => `.tracks-head[data-track="${t}"]`, SHEET = '.tracks-sheet[role=dialog]', GAIN = SHEET + ' .tracks-input-gain [role=spinbutton]';
  const main = e => page.eval(e);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(800);
  // A new song shows one track: the band's Add track key puts Track 2 in use first.
  await page.clickOn('#tracks-band .tracks-add');
  await page.waitFor(`__vizi.looper.tracksInUse === 2 && !document.querySelector(${J(head(1))}).hidden`, {what: 'Track 2 added'});
  await fake.send({type: 'trackKind', track: 1, kind: 'audio'});
  await page.waitFor(`document.querySelector(${J(head(1))}).dataset.kind === 'audio'`, {what: 'Track 2 audio'});
  const openSheet = async () => {
    await page.clickOn(head(1) + ' .tracks-instrument');
    await page.waitFor(`!!document.querySelector(${J(GAIN)})`, {what: 'the input sheet with Gain'}); await sleep(300);
  };
  await openSheet();
  const sheet = await main(`(s => ({sections: [...s.querySelectorAll('.kit-section')].map(x => x.querySelector('.kit-section-label, h3, [class*=label]')?.textContent?.trim() || ''),
    windows: [...s.querySelectorAll('[role=spinbutton]')].map(w => w.getAttribute('aria-label')), gain: s.querySelector('.tracks-input-gain [role=spinbutton]').getAttribute('aria-valuetext'),
    steps: [...s.querySelectorAll('.tracks-input-gain [data-kit=step]')].map(b => b.getAttribute('aria-label'))}))(document.querySelector(${J(SHEET)}))`);
  assert.deepEqual(sheet.windows, ['Gain', 'Latency trim'], 'Gain beside Latency trim, the same kit window: ' + J(sheet));
  assert.equal(sheet.gain, '0.0 dB', 'at 0 dB by default');
  assert.deepEqual(sheet.steps, ['Lower gain', 'Raise gain']);
  await fake.clearCommands();
  await page.clickOn(GAIN);
  for (let i = 0; i < 12; i++) await page.key('ArrowUp');
  await sleep(300);
  const sent = (await fake.messages('audioInput')).filter(m => m.gainDb != null);
  assert.ok(sent.length >= 1 && sent.every(m => m.track === 1), J(sent));
  assert.equal(sent.at(-1).gainDb, 6, '+6 dB reached the engine');
  assert.equal((await fake.state()).audioTracks.tracks[1].gainDb, 6);
  await page.clickOn(SHEET + ' .tracks-input-gain [data-kit=step][aria-label="Raise gain"]'); await sleep(250);
  assert.equal((await fake.messages('audioInput')).at(-1).gainDb, 6.5, 'plus: half a dB');
  await main(`document.querySelector(${J(GAIN)}).focus(), true`);
  await page.key('End'); await sleep(200);
  assert.equal((await fake.messages('audioInput')).at(-1).gainDb, 24, 'End: the most, +24 dB');
  await page.key('Home'); await sleep(200);
  assert.equal((await fake.messages('audioInput')).at(-1).gainDb, -24, 'Home: the least, −24 dB');
  // Typed: Enter, the value, Enter.
  await page.key('Enter'); await sleep(150);
  await main(`(f => { f.value = '-3.5'; f.dispatchEvent(new Event('input')); return true; })(document.querySelector('.tracks-input-gain .kit-entry'))`);
  await page.key('Enter'); await sleep(300);
  assert.equal((await fake.messages('audioInput')).at(-1).gainDb, -3.5, 'typed −3.5');
  ok('Gain: the kit window beside Latency trim; arrows, plus, Home/End and typing send audioInput {track 1, gainDb}');

  if (shots) {
    await main(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 700, 120); await sleep(300);
    const clip = await main(`(r => ({x: Math.max(0, r.x - 24), y: Math.max(0, r.y - 24), width: Math.min(innerWidth - Math.max(0, r.x - 24), r.width + 48), height: Math.min(innerHeight - Math.max(0, r.y - 24), r.height + 48)}))(document.querySelector(${J(SHEET)}).getBoundingClientRect())`);
    const check = await layout(page, 'tracks-sheet');
    console.log('  input sheet at 1440x900: ' + J(check));
    await shoot(page, 'input-sheet-1440x900'); await shoot(page, 'input-sheet-1440x900-close', clip);
  }

  // Kept: closed and opened again, the sheet shows the engine's gain.
  await page.key('Escape'); await sleep(200); await page.key('Escape');
  await page.waitFor(`!document.querySelector(${J(SHEET)})`, {what: 'the sheet closed'});
  await openSheet();
  assert.equal(await main(`document.querySelector(${J(GAIN)}).getAttribute('aria-valuetext')`), '-3.5 dB', 'opened again: −3.5 dB');
  // The engine's value is what the sheet shows: changed there (another window, the MCP), the sheet follows.
  await fake.send({type: 'audioInput', track: 1, gainDb: 9});
  await page.waitFor(`document.querySelector(${J(GAIN)}).getAttribute('aria-valuetext') === '+9.0 dB'`, {what: 'the sheet follows the engine'});
  await page.key('Escape'); await sleep(300);
  ok('Gain is kept by the engine: the sheet opened again shows −3.5 dB, and follows the engine to +9 dB');

  // The clip lamp says which clip.
  const tracks = (await fake.state()).audioTracks.tracks;
  await fake.set({audioTracks: {tracks: tracks.map((t, i) => i === 1 ? {...t, clipped: true, inputClipped: false} : t)}});
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-clip')}).dataset.at === 'gain'`, {what: 'a clip after Gain'});
  assert.match(await main(`document.querySelector(${J(head(1) + ' .tracks-clip')}).title`), /turn Gain down/);
  await fake.set({audioTracks: {tracks: tracks.map((t, i) => i === 1 ? {...t, clipped: true, inputClipped: true} : t)}});
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-clip')}).dataset.at === 'device'`, {what: 'a clip at the interface'});
  assert.match(await main(`document.querySelector(${J(head(1) + ' .tracks-clip')}).getAttribute('aria-label')`), /clipped at the interface/);
  await fake.clearCommands(); await page.clickOn(head(1) + ' .tracks-clip');
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-clip')}).dataset.lit === 'false'`, {what: 'cleared'});
  assert.equal((await fake.state()).audioTracks.tracks[1].inputClipped, false);
  ok('The clip lamp says which clip: after Gain (turn Gain down) or at the interface; a press clears both');

  // ===== Kept across launches (note.audio-inputs.v1): pair and side, gain, trim; never Monitor. A reload stands for a
  // restart: the fake engine starts again from its defaults ('fake-desktop:next-launch' says which device it opens).
  await fake.send({type: 'audioInput', track: 1, source: 'stereo', firstChannel: 2});
  await fake.send({type: 'audioOffset', ms: -3});
  await fake.send({type: 'audioInput', track: 1, monitor: true});
  const kept = () => main(`JSON.parse(localStorage.getItem('note.audio-inputs.v1') || 'null')`);
  await page.waitFor(`(k => k && k.trimMs === -3 && k.tracks[1].firstChannel === 2 && k.tracks[1].gainDb === 9)(JSON.parse(localStorage.getItem('note.audio-inputs.v1') || 'null'))`, {what: 'the setup kept'});
  // Every engine track is kept, including the later tracks still at their defaults.
  const keptNow = await kept();
  assert.deepEqual({...keptNow, tracks: keptNow.tracks.slice(0, 2)}, {trimMs: -3, tracks: [{firstChannel: 0, source: 'mono1', gainDb: 0}, {firstChannel: 2, source: 'stereo', gainDb: 9}]}, 'kept, Monitor not among it');
  assert.deepEqual(keptNow.tracks.slice(2), Array.from({length: ENGINE_TRACK_COUNT - 2}, () => ({firstChannel: 0, source: 'mono1', gainDb: 0})), 'the later tracks at their defaults');
  // The device too (note.input-device.v1): a four-input interface chosen.
  const DEVICES = [{id: 'builtin', name: 'MacBook Pro Microphone', systemDefault: true, channels: 1}, {id: 'studio', name: 'Studio interface', systemDefault: false, channels: 4}];
  await fake.set({audioTracks: {input: {devices: DEVICES}}});
  await fake.send({type: 'audioDevice', deviceId: 'studio'});
  await page.waitFor(`localStorage.getItem('note.input-device.v1') === 'studio'`, {what: 'the input device kept'});
  // A launch: the engine opens the system default, with the interface connected.
  const PLUGGED = {audioTracks: {input: {devices: DEVICES, selected: null}}};
  const restart = async next => {
    await main(`sessionStorage.setItem('fake-desktop:next-launch', ${J(J(next))}), true`);
    await page.reload();
    await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a restart'});
    await sleep(1500);
  };
  const order = async () => (await fake.commands()).filter(c => c.name === 'desktop_command' && ['audioDevice', 'audioInput', 'audioOffset'].includes(c.args.message.type)).map(c => c.args.message.type);
  await restart(PLUGGED);
  let st = (await fake.state()).audioTracks;
  assert.equal(st.input.selected, 'studio', 'the interface chosen again');
  assert.deepEqual([st.tracks[1].firstChannel, st.tracks[1].source, st.tracks[1].gainDb, st.latency.offsetMs], [2, 'stereo', 9, -3], 'pair (on the restored four-input device), side, gain and trim restored');
  assert.equal(st.tracks[1].monitor, false, 'Monitor starts off');
  assert.ok((await fake.messages('audioInput')).every(m => m.monitor == null), 'Monitor is never asked for at launch');
  assert.deepEqual(await order(), ['audioDevice', 'audioInput', 'audioOffset'], 'the device first, then the setup on it');
  assert.deepEqual((await fake.messages('audioInput')).map(m => [m.track, m.firstChannel, m.source, m.gainDb]), [[1, 2, 'stereo', 9]], 'one restore for Track 2 (Track 1 is at its defaults)');
  ok('A restart chooses the Studio interface first, then restores Track 2\'s inputs 3–4 stereo on it, +9 dB and the −3 ms trim; Monitor starts off and is never asked for');
  // The interface unplugged at the next launch: the system default, the choice kept; the pair falls back alone.
  await restart({});
  st = (await fake.state()).audioTracks;
  assert.equal(st.input.selected, null, 'on the system default');
  assert.deepEqual(await fake.messages('audioDevice'), [], 'an absent device is not asked for');
  assert.equal(await main(`localStorage.getItem('note.input-device.v1')`), 'studio', 'and stays kept for when it is back');
  assert.deepEqual([st.tracks[1].firstChannel, st.tracks[1].source, st.tracks[1].gainDb, st.latency.offsetMs], [0, 'mono1', 9, -3], 'the pair alone falls back');
  ok('The interface unplugged: the system default, the choice kept; only the pair falls back (gain and trim restored)');
  // A stored field out of range is its default alone (the interface back: chosen again, the pair on it).
  await main(`localStorage.setItem('note.audio-inputs.v1', JSON.stringify({trimMs: 400, tracks: [{}, {firstChannel: 2, source: 'stereo', gainDb: 99}]})), true`);
  await restart(PLUGGED);
  st = (await fake.state()).audioTracks;
  assert.equal(st.input.selected, 'studio', 'back when plugged in');
  assert.deepEqual([st.tracks[1].firstChannel, st.tracks[1].source, st.tracks[1].gainDb, st.latency.offsetMs], [2, 'stereo', 0, 0], 'gain 99 and trim 400 read as their defaults; the pair stays');
  ok('Out-of-range fields read as their defaults alone; the interface plugged back in is chosen again');
  // System default chosen: kept as such.
  await fake.send({type: 'audioDevice', deviceId: null});
  await page.waitFor(`localStorage.getItem('note.input-device.v1') === ''`, {what: 'the system default kept'});
  await restart(PLUGGED);
  assert.equal((await fake.state()).audioTracks.input.selected, null);
  assert.deepEqual(await fake.messages('audioDevice'), [], 'the system default needs no choice');
  ok('System default chosen is kept as such');
  close(); close = null;

  // ===== The sheet at the smallest window.
  if (shots) {
    const small = await launch({root: ROOT, width: 960, height: 680}); close = small.close; listen(small.page);
    const f2 = await installFakeDesktop(small.page); await f2.boot({query: 'deal=sunny'}); await sleep(1000);
    const p2 = small.page;
    await p2.clickOn('#tracks-toggle'); await p2.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(800);
    await f2.send({type: 'trackKind', track: 1, kind: 'audio'});
    await f2.send({type: 'audioInput', track: 1, gainDb: 6});
    await p2.waitFor(`document.querySelector(${J(head(1))}).dataset.kind === 'audio'`, {what: 'Track 2 audio'});
    await p2.clickOn(head(1) + ' .tracks-instrument');
    await p2.waitFor(`!!document.querySelector(${J(GAIN)})`, {what: 'the input sheet'}); await sleep(400);
    await p2.mouse('mouseMoved', 500, 60); await sleep(250);
    const check = await layout(p2, 'tracks-sheet');
    console.log('  input sheet at 960x680: ' + J(check));
    await shoot(p2, 'input-sheet-960x680');
    close(); close = null;
  }
  assert.deepEqual(errors, [], 'no console errors');
  console.log('PASS audio settings: Buffer steps, the size in use, remembered; input Gain in the sheet, kept; which clip');
} catch (error) {
  console.error(error); if (errors.length) console.error('console errors:', errors);
  process.exitCode = 1;
} finally {
  close?.();
}
