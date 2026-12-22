#!/usr/bin/env node
// Screenshots of the real desktop UI, headless: index.html with the desktop entry on the fake desktop host
// (tests/lib/fake-desktop.mjs), in muted headless Chrome with its own profile under $TMPDIR (removed afterwards). No
// packaged app, no window on screen, no sound. Needs a build (npm run build: the emitted .js and assets/wasm).
//
//   node scripts/desktop-ui-shots.mjs <out-dir> [--pro] [--scene ink] [--width 1440 --height 900]
//
// Writes one PNG per state, in this order (STATES, then ARRANGE_STATES):
//   01-desktop-rest, 02-tracks-open, 03-armed, 04-count-in, 05-recording, 06-overdub, 07-audio-armed-level,
//   08-takes-menu, 09-sound-panel, 10-library, 11-arrange-selected-audio, 12-arrange-butted, 13-arrange-loop-drag,
//   14-arrange-looped, 15-arrange-grid-fine, 16-arrange-grid-coarse.
// Every state is reached through the page's own controls where the page has one (trusted clicks and keys: ● ▶, the
// band's caps, the headers, computer keys A–K, the Sound and Library doors); the fake only holds the native side
// (the looper runs from the website WASM; audio inputs, the library and sound fields are fabricated).
//
// tests/desktop-ui/smoke.mjs runs the same states (runDesktopStates) and asserts their aria states.
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../tests/lib/browser.mjs';
import {installFakeDesktop} from '../tests/lib/fake-desktop.mjs';

export const ROOT = fileURLToPath(new URL('../', import.meta.url)).replace(/[\/]+$/, '');
export const STATES = ['desktop-rest', 'tracks-open', 'armed', 'count-in', 'recording', 'overdub', 'audio-armed-level', 'takes-menu', 'sound-panel', 'library'];

// Two tracks, four bars: an arpeggio on Track 1, long bass notes on Track 2.
const notes = (list, at = 0) => list.map(([beat, duration, midi, velocity = .7]) => ({beat: beat + at, duration, midi, velocity}));
export const SONG = {version: 2, length: 16, muted: [false, false], soloed: [false, false], quantize: [0, .25], instruments: ['note-electric-piano', 'note-bells'],
  layers: [
    {track: 0, notes: notes([0, 1, 2, 3, 4, 5, 6, 7].map(i => [i * 2, 1.5, 60 + [0, 4, 7, 12, 7, 4, 2, 5][i], .5 + i * .05]))},
    {track: 1, notes: notes([0, 1, 2, 3].map(i => [i * 4, 3, 48 + [0, 5, 7, 3][i]]))},
  ]};
// Track 1 holds a take group of two passes over the loop (take 2 plays), Track 2 one part.
export const TAKES = {version: 2, length: 16, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', 'note-bells'],
  layers: [
    {track: 0, group: 1, take: 1, active: false, span: [0, 16], notes: notes([0, 2, 4, 6, 8, 10, 12, 14].map(b => [b, 1.5, 62 + (b % 5)]))},
    {track: 0, group: 1, take: 2, active: true, span: [0, 16], notes: notes([0, 3, 6, 9, 12].map(b => [b, 2, 64 + (b % 7)]))},
    {track: 1, notes: notes([0, 1, 2, 3].map(i => [i * 4, 3, 48 + [0, 5, 7, 3][i]]))},
  ]};
// Two MIDI parts on Track 1 (the first from the middle of bar 1) and an audio part on Track 2 (a version 3 song: the fake's
// looper holds real audio parts). tests/desktop-ui/arrange.mjs edits it; the arrange shots show it.
export const ARRANGE = {version: 3, length: 32, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['note-electric-piano', null],
  kinds: ['midi', 'audio'],
  layers: [
    {track: 0, span: [2, 6], notes: notes([[2, .5, 60], [3, .5, 64], [4, .5, 67], [5, .5, 72]])},
    {track: 0, span: [12, 16], notes: notes([[12, 1, 62], [13, 1, 65], [14, 1, 69], [15, .5, 72]])},
    {track: 1, span: [4, 10], notes: [], audio: {id: 'take-3', at: 4}},
  ]};

/** Page-side helpers, evaluated once per call. */
const Q = sel => JSON.stringify(sel);
const attr = (page, sel, name) => page.eval(`document.querySelector(${Q(sel)})?.getAttribute(${Q(name)}) ?? null`);

/** Run every state in STATES order; `visit(name)` is called once per state, after it has settled. */
export async function runDesktopStates({page, fake, visit, log = () => {}}) {
  const settle = (ms = 700) => sleep(ms);
  const publication = () => page.eval(`window.__fakeDesktop.state().publication`);
  const waitPub = (test, what) => page.waitFor(`(p => ${test})(window.__fakeDesktop.state().publication || {})`, {timeout: 10000, what});
  const clickOn = sel => page.clickOn(sel);
  const closeBand = async () => { if (await attr(page, '#tracks-toggle', 'aria-expanded') === 'true') await clickOn('#tracks-toggle'); await settle(400); };
  const openBand = async () => { if (await attr(page, '#tracks-toggle', 'aria-expanded') !== 'true') await clickOn('#tracks-toggle'); await page.waitFor(`document.querySelector('#tracks-toggle').getAttribute('aria-expanded') === 'true'`); await settle(800); };
  const countIn = async label => {
    for (let i = 0; i < 4 && await attr(page, '.tracks-count-in', 'aria-label') !== label; i++) { await clickOn('.tracks-count-in'); await settle(150); }
    if (await attr(page, '.tracks-count-in', 'aria-label') !== label) throw Error('count-in did not reach ' + label);
  };
  const clear = async () => { await fake.send({type: 'loop', action: 'clear'}); await waitPub(`p.state === 'empty' && !p.layers`, 'an empty loop'); await settle(300); };
  const escape = async () => { await page.key('Escape'); await settle(300); };

  // 01 The desktop at rest: the scene, the Display, the keys.
  log('desktop-rest'); await settle(1200); await visit('desktop-rest');
  // 02 The Tracks band open, empty.
  log('tracks-open'); await openBand(); await visit('tracks-open');
  // 03 Armed: count-in off, ● on an empty loop waits for the first note.
  log('armed'); await countIn('Count-in: off');
  await clickOn('#display-record'); await waitPub(`p.waiting === true`, 'the looper waiting for the first note'); await settle(500);
  await visit('armed');
  // 05 Recording: the first note (computer key A) starts the take; a few more fill the live region.
  log('recording');
  for (const k of ['a', 's', 'd', 'f', 'g', 'h']) await page.key(k, 0, 260);
  await page.keyDown('j'); await settle(350);
  if ((await publication()).state !== 'recording') throw Error('the first note did not start recording');
  await visit('recording');
  await page.keyUp('j');
  await clickOn('#display-record'); await waitPub(`p.state === 'paused' || p.state === 'playing'`, 'the first take kept');
  if ((await publication()).state === 'playing') { await clickOn('#display-play'); await waitPub(`p.state === 'paused'`, 'stopped'); }
  // 04 Count-in: a bar of the click before the first take of an empty loop.
  log('count-in'); await clear(); await countIn('Count-in: 1 bar');
  await clickOn('#display-record'); await waitPub(`p.countIn === true`, 'the count-in'); await settle(700);
  await visit('count-in');
  await waitPub(`p.countIn === false`, 'the count-in ending');
  await clickOn('#display-record'); await settle(300);
  await clear(); await countIn('Count-in: off');
  // 06 Overdub: a two-track song playing, Track 2 selected, ● adds to it while it plays.
  log('overdub'); await fake.set({loop: SONG}); await waitPub(`p.layers === 2`, 'the song loaded'); await settle(500);
  await clickOn('.tracks-head[data-track="1"] .tracks-name');
  await clickOn('#display-play'); await waitPub(`p.state === 'playing'`, 'the song playing'); await settle(400);
  await clickOn('#display-record'); await waitPub(`p.state === 'overdubbing'`, 'overdubbing');
  for (const k of ['k', 'h', 'g', 'f']) await page.key(k, 0, 300);
  await page.keyDown('d'); await settle(300);
  await visit('overdub');
  await page.keyUp('d');
  await clickOn('#display-record'); await settle(300);
  if ((await publication()).state === 'playing') await clickOn('#display-play');
  await waitPub(`p.state === 'paused'`, 'stopped after the overdub');
  // 08 The takes menu: a take group on Track 1; its badge opens the take list.
  log('takes-menu'); await fake.set({loop: TAKES}); await waitPub(`p.layers === 3`, 'the takes loaded'); await settle(800);
  const badge = await page.eval(`(() => {
    const view = window.__vizi.timeline, canvas = document.querySelector('.note-timeline-canvas'); if (!view || !canvas) return null;
    const r = canvas.getBoundingClientRect();
    for (let y = 0; y < r.height; y += 2) for (let x = 0; x < r.width; x += 4) {
      const h = view.hit(x, y); if (h && h.region != null && h.track === 0 && h.x0 != null) return {x: r.left + Math.max(h.x0, 0) + 12, y: r.top + h.y0 + 7};
    }
    return null; })()`);
  if (!badge) throw Error('no take badge on Track 1');
  await page.click(badge.x, badge.y);
  await page.waitFor(`[...document.querySelectorAll('[role=menu]')].some(m => !m.hidden && /^Takes/.test(m.getAttribute('aria-label') || ''))`, {what: 'the takes menu'});
  await settle(500); await visit('takes-menu');
  await escape(); await clear();
  // 07 An audio track armed: Track 2's word → Audio → Arm (three clicks); the input opens and its level moves.
  log('audio-armed-level');
  // A cleared song has one track: Track 2 comes from Add track (it arrives armed; Track 1 is armed again, as before).
  if (await page.eval(`__vizi.looper.tracksInUse < 2`)) {
    await clickOn('#tracks-band .tracks-add'); await page.waitFor(`__vizi.looper.tracksInUse === 2`, {what: 'Track 2 added'});
    await page.eval(`__vizi.looper.arm(0), true`); await settle(300);
  }
  await clickOn('.tracks-head[data-track="1"] .tracks-instrument');
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu] [data-label=Audio]')`, {what: 'the instrument Menu, MIDI · Audio first'});
  await clickOn('.kit-pop [role=menu] [data-label=Audio]');
  await page.waitFor(`window.__fakeDesktop.state().audioTracks.tracks[1].kind === 'audio'`, {what: 'Track 2 an audio track'});
  await page.waitFor(`(b => b && !b.hidden)(document.querySelector('.tracks-head[data-track="1"] .tracks-arm'))`, {what: 'Arm on Track 2'});
  await clickOn('.tracks-head[data-track="1"] .tracks-arm');
  await page.waitFor(`window.__fakeDesktop.state().audioTracks.input.open === true`, {what: 'the input open'});
  await page.waitFor(`+document.querySelector('.tracks-head[data-track="1"] .tracks-level').getAttribute('aria-valuenow') > -40`, {what: 'a moving input level'});
  await settle(400); await visit('audio-armed-level');
  await clickOn('.tracks-head[data-track="1"] .tracks-arm'); await settle(300);
  await fake.send({type: 'trackKind', track: 1, kind: 'midi'}); await fake.send({type: 'loop', action: 'arm', track: 0}); await settle(300);
  // 09 The Sound panel (the Display's sound door, docked in the split view): the suite, the pad and its three knobs.
  log('sound-panel'); await closeBand(); await fake.set({loop: SONG}); await settle(300);
  await clickOn('#audio-toggle'); await page.waitFor(`document.querySelector('#audio-toggle').getAttribute('aria-expanded') === 'true'`, {what: 'the Sound panel'});
  await settle(900); await visit('sound-panel');
  // The Sound panel is docked in the split view: its door closes it (Esc only leaves it for the scene).
  await clickOn('#audio-toggle'); await page.waitFor(`document.querySelector('#audio-toggle').getAttribute('aria-expanded') === 'false'`, {what: 'the Sound panel closed'});
  await settle(400);
  // 10 The Library (the rail's door, docked in the split view): its door closes it again (Esc only leaves it).
  log('library'); await clickOn('#library-toggle'); await page.waitFor(`document.querySelector('#library-toggle').getAttribute('aria-expanded') === 'true'`, {what: 'the Library'});
  await settle(900); await visit('library');
  await clickOn('#library-toggle'); await page.waitFor(`document.querySelector('#library-toggle').getAttribute('aria-expanded') === 'false'`, {what: 'the Library closed'});
  await settle(400);
}

/** Part editing on the page: the song's parts as the looper lists them, each part as drawn (its block x0–x1, its
    visible end x2, y0–y1: page CSS px, from the view's own hit test), a part's pixels per beat, and a trusted drag. */
export function arrangeKit(page) {
  const regions = () => page.eval(`__vizi.looper.regions().filter(r => !r.live).map(r => ({layer: r.layer, key: r.key, track: r.track, start: r.start, end: r.end, loopEnd: r.loopEnd ?? null, audio: !!r.audio}))`);
  const parts = () => page.eval(`(() => { const view = __vizi.timeline, c = document.querySelector('.note-timeline-canvas'), r = c.getBoundingClientRect(), out = {};
    for (let y = 0; y < r.height; y += 3) for (let x = 0; x < r.width; x += 2) { const h = view.hit(x, y); if (h && h.region != null && !out[h.region]) out[h.region] = {layer: h.region, track: h.track, x0: r.left + h.x0, x1: r.left + h.x1, x2: r.left + h.x2, y0: r.top + h.y0, y1: r.top + h.y1}; }
    return out; })()`);
  const ppbOf = async layer => { const p = (await parts())[layer], r = (await regions()).find(q => q.layer === layer); return (p.x1 - p.x0) / (r.end - r.start); };
  // Press, travel in steps (modifiers held throughout: 1 ⌥, 8 ⇧), and release (`hold`: before releasing, while the
  // pointer is still down, e.g. to take a screenshot of the gesture's preview).
  async function drag(x, y, dx, dy = 0, modifiers = 0, steps = 8, hold = null) {
    await page.mouse('mouseMoved', x, y, {modifiers}); await page.mouse('mousePressed', x, y, {modifiers});
    for (let i = 1; i <= steps; i++) { await page.mouse('mouseMoved', x + dx * i / steps, y + dy * i / steps, {modifiers, held: true}); await sleep(16); }
    if (hold) { await sleep(120); await hold(); }
    await page.mouse('mouseReleased', x + dx, y + dy, {modifiers}); await sleep(80);
  }
  return {regions, parts, ppbOf, drag};
}

/** The arrangement states (ARRANGE_STATES): a selected audio part, a loop being dragged (its ×n), looped parts with
    their repeats, the grid at two zooms, and butted parts. Through the page's own pointer and keys. */
export const ARRANGE_STATES = ['arrange-selected-audio', 'arrange-butted', 'arrange-loop-drag', 'arrange-looped', 'arrange-grid-fine', 'arrange-grid-coarse'];
export async function runArrangeStates({page, fake, visit, log = () => {}}) {
  const {regions, parts, ppbOf, drag} = arrangeKit(page), META = 4;
  const settle = (ms = 500) => sleep(ms);
  const until = (test, what) => page.waitFor(`(rs => ${test})(__vizi.looper.regions().filter(r => !r.live))`, {timeout: 8000, what});
  if (await attr(page, '#tracks-toggle', 'aria-expanded') !== 'true') await page.clickOn('#tracks-toggle');
  await page.waitFor(`document.querySelector('#tracks-toggle').getAttribute('aria-expanded') === 'true'`);
  await fake.send({type: 'loop', action: 'clear'}); await fake.set({tempo: 100, loop: ARRANGE}); await settle(1200);
  await page.key('0', META); await settle(600); // zoom to fit the song
  const [first, second, take] = (await regions()).map(r => r.layer);
  // A selected audio part: a click on its body.
  log('arrange-selected-audio');
  let p = (await parts())[take]; await page.click(p.x0 + 60, (p.y0 + p.y1) / 2); await settle(); await visit('arrange-selected-audio');
  // Butted: the later MIDI part dragged against the first (a few px short: the magnet pulls it flush).
  log('arrange-butted');
  p = (await parts())[second]; let ppb = await ppbOf(second);
  await drag(p.x0 + 20, p.y0 + 6, -(12 - 6) * ppb - 4);
  await until(`rs.some(r => r.track === 0 && r.start === 6)`, 'the parts butted'); await settle(); await visit('arrange-butted');
  // A loop being dragged: the first MIDI part's loop grip to ×3, shot while the pointer is down.
  log('arrange-loop-drag');
  p = (await parts())[first]; ppb = await ppbOf(first);
  // The first part is now butted against the second at beat 6: move the second on so the loop has room.
  const q = (await parts())[second]; await drag(q.x0 + 20, q.y0 + 6, 10 * ppb); await until(`rs.some(r => r.track === 0 && r.start === 16)`, 'room after the first part'); await settle();
  p = (await parts())[first];
  await drag(p.x2 - 6, p.y0 + 6, 2 * 4 * ppb + 3, 0, 0, 8, () => visit('arrange-loop-drag'));
  await until(`rs.some(r => r.track === 0 && r.loopEnd === 14)`, 'the loop at ×3');
  // Looped parts: the MIDI part's repeats with their notes, and the audio part's repeated waveform.
  log('arrange-looped');
  p = (await parts())[take]; ppb = await ppbOf(take);
  await drag(p.x2 - 6, p.y0 + 6, 6 * ppb + 3); await until(`rs.some(r => r.audio && r.loopEnd === 16)`, 'the audio part at ×2');
  await page.click(p.x0 + 60, (p.y0 + p.y1) / 2); await settle(); await visit('arrange-looped');
  // The grid at two zooms: zoomed in (sixteenths), and all the way out (beats or bars).
  log('arrange-grid-fine');
  for (let i = 0; i < 4; i++) { await page.key('=', META); await sleep(150); }
  await settle(); await visit('arrange-grid-fine');
  log('arrange-grid-coarse');
  for (let i = 0; i < 7; i++) { await page.key('-', META); await sleep(150); }
  await settle(); await visit('arrange-grid-coarse');
}

/** Answer the sheet that asks which part of the song to export: the whole song. */
export async function acceptWholeSong(page) {
  await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'the export range'});
  await page.clickOn('.export-presets button[value=song]');
  await page.clickOn('dialog.export-range button.primary');
}

/** Launch Chrome, boot the desktop page on the fake and run the states; resolves what `visit` returned per state. */
export async function withDesktopPage(fn, {width = 1440, height = 900, scene = 'cloud', pro = false, mute = false} = {}) {
  const launched = await launch({root: ROOT, width, height}), {page, close} = launched;
  const errors = [], warnings = [];
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'warning') warnings.push(m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
  try {
    // Count AudioContexts: the desktop page must build none (the native host owns sound).
    await page.send('Page.addScriptToEvaluateOnNewDocument', {source: `(() => { window.__audioContexts = 0; for (const name of ['AudioContext', 'webkitAudioContext', 'OfflineAudioContext']) { const C = window[name]; if (C) window[name] = class extends C { constructor(...a) { super(...a); window.__audioContexts++; } }; } })();`});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene, pro, mute});
    return await fn({page, fake, errors, warnings, launched});
  } catch (error) {
    if (errors.length) error.message += '\npage errors:\n  ' + errors.join('\n  ');
    throw error;
  } finally { await close(); }
}

async function main() {
  const args = process.argv.slice(2), flag = name => { const i = args.indexOf('--' + name); return i >= 0 ? args.splice(i, 2)[1] : undefined; };
  const pro = args.includes('--pro'); if (pro) args.splice(args.indexOf('--pro'), 1);
  const scene = flag('scene') || 'cloud', width = +(flag('width') || 1440), height = +(flag('height') || 900);
  const out = args[0];
  if (!out) { console.error('usage: node scripts/desktop-ui-shots.mjs <out-dir> [--pro] [--scene ink] [--width 1440 --height 900]'); process.exit(2); }
  const dir = resolve(out); mkdirSync(dir, {recursive: true});
  const written = await withDesktopPage(async ({page, fake, errors}) => {
    const files = [];
    const all = [...STATES, ...ARRANGE_STATES];
    const visit = async name => {
      const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
      const file = resolve(dir, String(all.indexOf(name) + 1).padStart(2, '0') + '-' + name + '.png');
      writeFileSync(file, Buffer.from(data, 'base64')); files.push(file);
    };
    await runDesktopStates({page, fake, log: name => console.log('·', name), visit});
    await runArrangeStates({page, fake, log: name => console.log('·', name), visit});
    if (errors.length) console.log('page errors:\n  ' + errors.join('\n  '));
    return files.sort();
  }, {width, height, scene, pro});
  console.log(written.join('\n'));
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main().catch(error => { console.error(error); process.exit(1); });
