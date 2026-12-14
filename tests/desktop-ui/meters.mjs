// The audio-track meters and notices on the desktop, headless: the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR profile. No app window, no sound, no input.
//   - The header level carries a thin flat tick at the engine's peak hold (meters lane inputHolds); no hold, no tick.
//   - The engine's clip latch (audioTracks.tracks[t].clipped) is a flat vermilion mark on the level's end; pressing it
//     sends audioClearClip for that track and the mark goes.
//   - A take recovered from the last session is said once with which take, when it was recorded and where it is now
//     ("Recovered take 4 from Nov 6, 11:41 PM (0:42), back on Track 2"; one the engine could not put back: "…, saved in
//     the audio folder"; two takes are both named; no time known: "from your last session"), and stands in the input
//     sheet's line until the next take; a take the disk cut short says so, shortly.
//   - The input sheet (kit controls, not a Menu) lists the device's pairs in its Channels picker (Inputs 1–2, Inputs 3–4
//     on a four-input device; nine on a large one, in the picker's Menu, the sheet keeping its size), then the pair's
//     side (a selector: Stereo · Left only · Right only); choosing Inputs 3–4, then Stereo, sends the pair (firstChannel
//     2), its display reads the input and the header says it. Esc closes the picker's Menu, then the sheet. No second door.
//   - The scene's status line is 14/400, flat (no halo), and reads at 4.5:1 or more on the Prism scene and on the
//     dark Galaxy scene (Ink, the pale one, was taken out 2026-11-14) (measured against the scene's own pixels behind it).
//
//   node tests/desktop-ui/meters.mjs [--shots <dir>]      (needs a build: npm run build)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, ROOT} from '../../scripts/desktop-ui-shots.mjs';

const args = process.argv.slice(2), shotsAt = args.indexOf('--shots');
const shots = shotsAt >= 0 ? resolve(args[shotsAt + 1]) : null;
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify;
const ok = text => console.log('ok', text);

// WCAG relative luminance and contrast of #rrggbb / rgb() colours.
const channel = v => { v /= 255; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; };
const luminance = ([r, g, b]) => .2126 * channel(r) + .7152 * channel(g) + .0722 * channel(b);
const contrast = (a, b) => { const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p); return (x + .05) / (y + .05); };
const rgbOf = css => css.match(/[\d.]+/g).slice(0, 3).map(Number);

await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const head = t => `.tracks-head[data-track="${t}"]`;
  const shot = async (name, clip) => {
    if (!shots) return;
    const {data} = await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})});
    const file = resolve(shots, name + '.png'); writeFileSync(file, Buffer.from(data, 'base64')); console.log('  shot', file);
  };
  const headerClip = async () => {
    const r = await read(`(r => ({x: r.x, y: r.y, width: r.width, height: r.height}))(document.querySelector('#tracks-band .tracks-heads').getBoundingClientRect())`);
    return {x: Math.max(0, r.x - 8), y: Math.max(0, r.y - 8), width: r.width + 420, height: r.height + 16};
  };
  const tracks = async patch => {
    const now = (await fake.state()).audioTracks.tracks;
    return now.map((t, i) => ({...t, ...(patch[i] || {})}));
  };

  // ---- Track 2 becomes an audio track and is armed (a four-input interface is chosen).
  await sleep(1200);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);
  await fake.set({audioTracks: {input: {devices: [
    {id: 'builtin', name: 'MacBook Pro Microphone', systemDefault: true, channels: 1},
    {id: 'usb-2i2', name: 'Scarlett 2i2 USB', systemDefault: false, channels: 2},
    {id: 'studio', name: 'Studio interface', systemDefault: false, channels: 4}], selected: 'studio'}}});
  // A new song shows one track: the band's Add track key puts Track 2 in use first.
  await page.clickOn('#tracks-band .tracks-add');
  await page.waitFor(`__vizi.looper.tracksInUse === 2 && !document.querySelector(${J(head(1))}).hidden`, {what: 'Track 2 added'});
  await fake.send({type: 'trackKind', track: 1, kind: 'audio'});
  await page.waitFor(`!document.querySelector(${J(head(1) + ' .tracks-arm')}).hidden`, {what: 'Arm on Track 2'});
  await page.clickOn(head(1) + ' .tracks-arm');
  await page.waitFor(`window.NoteDesktop.snapshot().audioTracks?.input.open`, {what: 'the input open'});
  assert.deepEqual((await fake.messages('audioArm')).map(m => m.enabled), [true]);

  // ---- The meter (stage C, finding 14): dots 8 px tall under the input's key, the hold a column of the track's ink.
  await fake.set({levels: [null, -30], holds: [null, -6]});
  await page.waitFor(`Math.abs(+document.querySelector(${J(head(1) + ' .tracks-level')}).dataset.hold - .9) < .04`, {what: 'the hold at -6 dB'});
  const meter = await read(`(m => { const r = m.getBoundingClientRect(); return {h: Math.round(r.height), level: +m.dataset.level, hold: +m.dataset.hold}; })(document.querySelector(${J(head(1) + ' .tracks-level')}))`);
  assert.ok(meter.h >= 8, 'at least 8 px tall: ' + J(meter));
  assert.ok(meter.level > 0, 'the level lit: ' + J(meter));
  ok('The meter is 8 px of dots with the hold at the engine’s hold (' + J(meter) + ')');
  await shot('header-hold', await headerClip());
  await fake.set({holds: [null, null]});
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-level')}).dataset.hold === ''`, {what: 'no hold'});
  ok('No hold, no column');

  // ---- The clip lamp: unlit until the engine's latch; then record's vermilion until a press on it (or the next Arm).
  const lamp = () => read(`(c => { const s = getComputedStyle(c, '::before'); return {lit: c.dataset.lit, hidden: c.hidden, colour: s.backgroundColor, opacity: s.opacity, record: getComputedStyle(c).getPropertyValue('--rec-ink').trim(), label: c.getAttribute('aria-label')}; })(document.querySelector(${J(head(1) + ' .tracks-clip')}))`);
  const off = await lamp();
  assert.equal(off.hidden, false, 'the lamp stands on an audio track'); assert.equal(off.lit, 'false');
  await fake.set({holds: [null, -0.05], levels: [null, -18], audioTracks: {tracks: await tracks({1: {clipped: true}})}});
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-clip')}).dataset.lit === 'true'`, {what: 'the clip lamp lit'});
  const mark = await lamp();
  assert.deepEqual(rgbOf(mark.colour), rgbOf(await read(`(e => { e.style.color = ${J(mark.record)}; document.body.append(e); const c = getComputedStyle(e).color; e.remove(); return c; })(document.createElement('i'))`)), 'record’s vermilion');
  assert.equal(+mark.opacity, 1);
  ok('The clip lamp lights in record’s vermilion (' + J(mark) + ')');
  await shot('header-clip', await headerClip());
  await fake.clearCommands();
  await page.clickOn(head(1) + ' .tracks-clip');
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-clip')}).dataset.lit === 'false'`, {what: 'the clip lamp to go out'});
  assert.deepEqual(await fake.messages('audioClearClip'), [{type: 'audioClearClip', track: 1}]);
  assert.equal((await fake.state()).audioTracks.tracks[1].clipped, false);
  ok('Pressing the lamp sends audioClearClip for Track 2 and it goes out');

  // ---- The input sheet (a dialog of kit controls, not a Menu): its Channels picker lists the device's pairs (Inputs 3–4
  // on a four-input device), then the pair's side (a selector: Stereo · Left only · Right only).
  const SHEET = '.tracks-sheet[role=dialog]';
  await page.clickOn(head(1) + ' .tracks-instrument');
  await page.waitFor(`!!document.querySelector(${J(SHEET)})`, {what: 'the input sheet'}); await sleep(300);
  assert.equal(await read(`document.querySelector(${J(SHEET)}).getAttribute('aria-label')`), 'Track 2 input');
  assert.equal(await read(`document.querySelectorAll('.kit-pop [role=menu]').length`), 0, 'a sheet, not a Menu');
  const pairPicker = `${SHEET} [data-kit=picker][aria-label^="Input pair"]`;
  const menuItems = () => read(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].map(i => i.dataset.label)`);
  await page.clickOn(pairPicker);
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu][aria-label="Input pair"]')`, {what: 'the pairs Menu'});
  const words = await menuItems();
  await page.key('Escape'); await sleep(200);
  assert.equal(await read(`!!document.querySelector(${J(SHEET)})`), true, 'Esc closes the picker’s Menu, not the sheet');
  const sides = await read(`[...document.querySelectorAll(${J(SHEET + ' [role=radiogroup][aria-label="From the pair"] [role=radio]')})].map(b => b.textContent)`);
  assert.deepEqual(words, ['Inputs 1–2', 'Inputs 3–4']); assert.deepEqual(sides, ['Stereo', 'Left only', 'Right only']);
  await fake.clearCommands();
  const pickPair = async text => {
    await page.clickOn(pairPicker);
    await page.waitFor(`!!document.querySelector(${J('.kit-pop [role=menu] [data-label="' + text + '"]')})`, {what: 'the pair ' + text});
    await page.clickOn(`.kit-pop [role=menu] [data-label="${text}"]`);
    await page.waitFor(`document.querySelector(${J(pairPicker)})?.getAttribute('aria-label') === ${J('Input pair: ' + text)}`, {what: text + ' chosen'});
  };
  const pickSide = async text => {
    const radio = `[...document.querySelectorAll(${J(SHEET + ' [role=radiogroup][aria-label="From the pair"] [role=radio]')})].find(b => b.textContent === ${J(text)})`;
    const at = await read(`(b => { const r = b.getBoundingClientRect(); return {x: r.x + r.width / 2, y: r.y + r.height / 2}; })(${radio})`);
    await page.click(at.x, at.y);
    await page.waitFor(`${radio}?.getAttribute('aria-checked') === 'true'`, {what: text + ' chosen'});
  };
  await pickPair('Inputs 3–4');
  assert.deepEqual(await fake.messages('audioInput'), [{type: 'audioInput', track: 1, source: 'mono1', firstChannel: 2}], 'the pair keeps the side (Left only: Mono 3)');
  await pickSide('Stereo');
  assert.deepEqual((await fake.messages('audioInput')).at(-1), {type: 'audioInput', track: 1, source: 'stereo', firstChannel: 2});
  assert.deepEqual((await fake.state()).audioTracks.input.pair, [2, 3], 'the open input records the pair');
  const noteOf = () => read(`document.querySelector(${J(SHEET + ' .tracks-input-note')}).textContent`);
  const note = await noteOf();
  assert.match(note, /inputs 3–4/, 'the line names the pair: ' + note);
  // The display at rest (a touched control names itself there: the pointer off it, nothing focused).
  await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1400, 120); await sleep(250);
  const screen = await read(`document.querySelector(${J(SHEET + ' .kit-display')})?.textContent`);
  assert.match(screen, /input Studio interface/, 'the display reads the input: ' + screen);
  ok('The input sheet’s pairs are ' + words.join(' · ') + ' then ' + sides.join(' · ') + '; Inputs 3–4 and Stereo send firstChannel 2; its line says ' + J(note) + ' and its display ' + J(screen));
  // A large interface: its pairs in the picker's Menu; the sheet keeps its size (no wall of words).
  const sheetH = await read(`document.querySelector(${J(SHEET)}).getBoundingClientRect().height`);
  await fake.set({audioTracks: {input: {devices: [{id: 'big', name: 'Studio 18i20', systemDefault: false, channels: 18}], selected: 'big', channels: 18}}}); await sleep(500);
  await page.clickOn(pairPicker);
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu][aria-label="Input pair"]')`, {what: 'the pairs Menu'});
  const big = {pairs: (await menuItems()).length, sheet: Math.round(await read(`document.querySelector(${J(SHEET)}).getBoundingClientRect().height`))};
  assert.equal(big.pairs, 9, '18 inputs: nine pairs'); assert.ok(Math.abs(big.sheet - sheetH) < 2, 'the sheet keeps its height: ' + J({before: sheetH, ...big}));
  ok('An 18-input interface lists 9 pairs in the picker’s Menu; the sheet stays ' + big.sheet + ' px');
  await page.key('Escape'); await sleep(900); // the plate glides to its key
  await shot('input-sheet', await read(`(r => ({x: Math.max(0, r.x - 24), y: Math.max(0, r.y - 24), width: r.width + 48, height: r.height + 48}))(document.querySelector(${J(SHEET)}).getBoundingClientRect())`));
  await page.key('Escape'); await sleep(300);
  assert.equal(await read(`!!document.querySelector(${J(SHEET)})`), false, 'Esc closes the sheet');
  assert.equal(await read(`document.activeElement === document.querySelector(${J(head(1) + ' .tracks-instrument')})`), true, 'focus back on the word');
  const headerWord = await read(`(b => ({text: b.textContent, fits: b.scrollWidth <= b.clientWidth, label: b.getAttribute('aria-label')}))(document.querySelector(${J(head(1) + ' .tracks-instrument')}))`);
  assert.deepEqual(headerWord, {text: '3–4', fits: true, label: 'Track 2 input: Studio interface, Stereo 3–4'}, 'the header says the pair, whole');
  ok('The header word says the pair whole: ' + J(headerWord));

  // ---- A recovered take: one notice, words of the UI.
  const toast = () => read(`(window.__noteLast?.() ?? '')`);
  const recordedMs = Date.UTC(2026, 10, 6, 23, 41);
  const when = await read(`new Date(${recordedMs}).toLocaleString(undefined, {month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit'})`);
  const recoveredWords = 'Recovered take 4 from ' + when + ' (0:42), back on Track 2';
  await fake.set({audioTracks: {recovered: [{id: 'take-4', seconds: 42, recordedMs, track: 1}]}});
  await page.waitFor(`(window.__noteLast?.() ?? '') === ${J(recoveredWords)}`, {what: 'the recovered notice'});
  ok('A recovered take says ' + J(await toast()));
  await shot('recovered-notice', {x: 0, y: 380, width: 1440, height: 520});
  // Said once: other state changes do not say it again.
  await read(`(window.__noteSaid = [], ''), true`);
  await fake.set({audioTracks: {latency: {offsetMs: 1.5}}}); await sleep(600);
  assert.equal(await toast(), '', 'said once');
  await page.clickOn(head(1) + ' .tracks-instrument'); await sleep(400);
  assert.equal(await noteOf(), recoveredWords, 'it stands in the input’s line');
  await page.key('Escape'); await sleep(300);
  // The next take sets it aside.
  await fake.set({audioTracks: {recording: 'take-5'}}); await sleep(400);
  await fake.set({audioTracks: {recording: null}}); await sleep(400);
  await page.clickOn(head(1) + ' .tracks-instrument'); await sleep(400);
  assert.notEqual(await noteOf(), recoveredWords, 'set aside by the next take');
  await page.key('Escape'); await sleep(300);
  ok('It is said once, stands in the input’s line, and the next take sets it aside');
  // Two more: both named, each with its time (unknown: the last session).
  await fake.set({audioTracks: {recovered: [{id: 'take-4', seconds: 42, recordedMs, track: 1}, {id: 'take-7', seconds: 5, recordedMs: null, track: null}, {id: 'take-8', seconds: 61, recordedMs, track: 0}]}});
  const twoWords = 'Recovered takes 7 from your last session (0:05), saved in the audio folder; 8 from ' + when + ' (1:01), back on Track 1';
  await page.waitFor(`(window.__noteLast?.() ?? '') === ${J(twoWords)}`, {what: 'two recovered takes'});
  ok('Two recovered takes say ' + J(await toast()));
  await fake.set({audioTracks: {recording: 'take-9'}}); await sleep(400);
  await fake.set({audioTracks: {recording: null}}); await sleep(400);

  // ---- A take the disk cut short: a short notice.
  await fake.set({audioTracks: {takes: [{id: 'take-6', state: 'ready', seconds: 3.2, sampleRate: 48000, channels: 2, peaksRevision: 1, loaded: true, truncated: true, error: 'Write take-6.wav.partial: No space left on device'}]}});
  await page.waitFor(`(window.__noteLast?.() ?? '') === 'Take 6 stopped at 0:03: the disk is full'`, {what: 'the truncated notice'});
  ok('A truncated take says ' + J(await toast()));

  // ---- A toast is legible on every scene: its own plate (the casing), 14 / 400, flat type, 4.5:1 or more (notify.ts).
  const measure = async (sceneName, words) => {
    await sleep(800);
    await read(`import('/src/ui/notify.js').then(m => (m.toast(${J(words)}), true))`); await sleep(400);
    const style = await read(`(s => { const c = getComputedStyle(s); return {size: c.fontSize, weight: c.fontWeight, colour: c.color, shadow: c.textShadow, background: c.backgroundColor, transform: c.textTransform}; })(document.querySelector('#note-toasts .note-toast'))`);
    assert.equal(style.size, '14px'); assert.equal(style.weight, '400'); assert.equal(style.shadow, 'none', 'flat type: no halo');
    assert.equal(style.transform, 'none', 'sentence case'); assert.doesNotMatch(style.background, /rgba\(0, 0, 0, 0\)|transparent/, 'its own plate');
    const worst = contrast(rgbOf(style.colour), rgbOf(style.background));
    console.log(`  ${sceneName}: ${style.colour} on the plate ${style.background}: contrast ${worst.toFixed(2)}`);
    assert.ok(worst >= 4.5, `${sceneName}: the toast reads at 4.5:1 or more on its plate (${worst.toFixed(2)})`);
    return {colour: style.colour, worst};
  };
  await fake.boot({scene: 'prism'});
  await page.waitFor(`document.body.dataset.scene === 'prism'`, {what: 'Prism'}); await sleep(2500);
  const prism = await measure('prism', 'Take 2 deleted · ⌘Z to undo');
  ok('Prism: a toast is ' + prism.colour + ', contrast ' + prism.worst.toFixed(2) + ':1');
  await fake.boot({scene: 'cloud'});
  await page.waitFor(`document.body.dataset.scene === 'cloud'`, {what: 'Galaxy'}); await sleep(2500);
  const galaxy = await measure('galaxy', 'Take 2 deleted · ⌘Z to undo');
  ok('Galaxy (dark): a toast is ' + galaxy.colour + ', contrast ' + galaxy.worst.toFixed(2) + ':1');

  assert.deepEqual(errors, []);
  console.log(J({accepted: true, root: ROOT}));
});
