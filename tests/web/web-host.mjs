// The web host (src/web/host.js, docs/web/WEB-HOST.md) in the private test Chrome: the desktop interface boots on it
// (index.html?engine=web), every control a person can see works on it (nothing the host lacks is shown, no shortcut
// reaches a feature it lacks), the Display shows only what is true there, a key plays Studio Piano, the Electric piano is
// chosen in the Sound panel and plays, a pad move changes its sound, the Phase 77's Sound square moves its sound (and,
// as on the desktop, another instrument chosen in the panel gives its fields back), nothing logs an error. Audio is measured at the host's tap (an
// AnalyserNode before the monitor); the page runs muted (?mute=1) in a Chrome launched with --mute-audio: nothing reaches
// a speaker.
//   node tests/web/web-host.mjs <note_browser_audio.wasm (feature desktop)> [screenshots dir]
//   node tests/web/web-host.mjs --play=<play build folder> [screenshots dir] [--download=<url>]   the play build
//     (build-release.mjs --play [--download=<url>]), served under its declared base path (otherwise /play/), where the web
//     engine is the default; --download: the address its Get the app key must carry
import assert from 'node:assert/strict';
import {copyFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {launch, serve} from '../lib/browser.mjs';

const play = process.argv.find(a => a.startsWith('--play='))?.slice(7);
// The address the play build was given for its Get the app key (build-release.mjs --download=); none: "coming soon".
const download = process.argv.find(a => a.startsWith('--download='))?.slice(11) || null;
const args = process.argv.slice(2).filter(a => !a.startsWith('--'));
// node tests/web/web-host.mjs [wasm] [out] | --play=<folder> [out]; with neither, the engine npm run build makes.
const wasm = play ? null : args[0] || 'assets/wasm/note_engine.wasm';
const out = resolve(args[play ? 0 : 1] || mkdtempSync(join(tmpdir(), 'note-web-host-')));
mkdirSync(out, {recursive: true});
if (wasm) copyFileSync(wasm, join(out, 'engine.wasm'));
const sleep = ms => new Promise(r => setTimeout(r, ms));
const prefix = (play && readFileSync(join(play, 'index.html'), 'utf8').match(/<base href="(\/(?:[a-zA-Z0-9_-]+\/)+)"/)?.[1]) || '/play/';
const report = {page: play ? 'play build under ' + prefix : 'dev page, ?engine=web'};
// The controls a person may see on the web, by id (the on-screen keys and the panels' own rows are checked apart).
const RAIL = ['about-toggle', 'scene-browse', 'audio-toggle', 'hud', 'sound-toggle', 'web-download', 'kb-collapse', 'kb-restore', 'oct-down', 'oct-up', 'drums-toggle', 'rail-recall', 'mixer-toggle', 'rail-metronome', 'display-record', 'display-play', 'display-loop', 'tracks-toggle'];
// What the web host lacks: none of these may show.
// The Tracks band, the rail's metronome, ▶ and ↻ are on the web (tracks: docs/web/WEB-TIMELINE.md), including the MIDI record button.
// The Mixer is on the web too, without its effects racks (docs/web/WEB-MIXER.md).
const ABSENT = ['record-menu', 'library-toggle',
  'home-key', 'play-toggle', 'tap-tempo', 'metro-toggle', 'bpm-display'];
let browser, server, playServer;
try {
  if (play) playServer = await serve(resolve(play), 0, {prefix});
  else server = await serve(out, 0, {headers: {'Access-Control-Allow-Origin': '*'}});
  browser = await launch({root: play ? null : process.cwd(), width: 1440, height: 868, flags: ['--autoplay-policy=document-user-activation-required']});
  const page = browser.page, problems = [];
  await page.send('Runtime.enable');
  await page.send('Log.enable'); // failed loads (a file the build left out, a 404) are logged here
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') problems.push('exception: ' + (m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text));
    if (m.method === 'Runtime.consoleAPICalled' && process.env.WEB_HOST_DEBUG) console.log('[page]', m.params.type, m.params.args.map(a => a.value ?? a.description).join(' '));
    // A source copy may lack the films, an optional download (npm run fetch:media); a finished website may not.
    const film = !play && /\/scenes\/[^/]+\/assets\/.*\.mp4$/.test(m.params.entry?.url || '');
    if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error' && !film) problems.push('log: ' + m.params.entry.text + ' ' + (m.params.entry.url || ''));
    if (m.method === 'Runtime.consoleAPICalled' && (m.params.type === 'error' || m.params.type === 'assert'))
      problems.push('console.' + m.params.type + ': ' + m.params.args.map(a => a.value ?? a.description).join(' '));
  });
  const shot = async name => {
    const r = await page.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(join(out, name), Buffer.from(r.data, 'base64'));
    return join(out, name);
  };
  const query = 'test&mute=1&welcome=0&midi=0';
  await page.goto(play ? playServer.base + 'index.html?' + query : page.url('index.html?engine=web&' + query + '&wasm=' + encodeURIComponent(server.base + 'engine.wasm')));
  await page.waitFor('!!window.__vizi && !!window.__NOTE_WEB_HOST__', {timeout: 60000, what: 'the page booted on the web host'});
  const host = 'window.__NOTE_WEB_HOST__.ready()';
  const levels = () => page.eval(host + '.then(h => h.levels())');
  const refused = () => page.eval(host + '.then(h => JSON.stringify(h.refused))').then(JSON.parse);
  const instrument = () => page.eval('NoteDesktop.snapshot().audio?.instrument');
  async function choose(id) {
    const selector = 'button.main[data-value=' + JSON.stringify(id) + ']';
    await page.eval('document.querySelector(' + JSON.stringify(selector) + ').scrollIntoView({block: "center"})');
    await page.clickOn(selector, id);
  }
  const visible = id => page.eval(`(() => { const e = document.getElementById(${JSON.stringify(id)}); if (!e) return false; const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden'; })()`);
  // Every visible button-like control on the page, outside the side panel and the on-screen keys.
  const shown = () => page.eval(`JSON.stringify([...document.querySelectorAll('button,a[href],input,select,[role=button]')].filter(e => {
    if (e.closest('#side-panel,#keyboard,.kit-pop,#about-overlay,#about')) return false;
    const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden' && r.bottom > 0 && r.top < innerHeight;
  }).map(e => e.id || e.getAttribute('aria-label') || e.textContent.trim()))`).then(JSON.parse);
  // A held key's sound: samples of the tap between 150 and 450 ms into the note.
  async function hold(key = 'a') {
    await page.keyDown(key);
    await sleep(150);
    const samples = [];
    for (let i = 0; i < 6; i++) { samples.push(await levels()); await sleep(50); }
    await page.keyUp(key);
    // Its tail: the room and the release, 250-450 ms after the key came up.
    await sleep(250);
    const tail = [];
    for (let i = 0; i < 4; i++) { tail.push((await levels()).rms); await sleep(50); }
    await sleep(600);
    const mean = f => samples.reduce((a, s) => a + s[f], 0) / samples.length;
    return {peak: Math.max(...samples.map(s => s.peak)), rms: mean('rms'), centroid: mean('centroid'), tail: tail.reduce((a, b) => a + b, 0) / tail.length};
  }
  /** The Phase 77's phaser swings a single note's level twofold by where its slow turn is: the mean of several. */
  async function holds(key) {
    const notes = [];
    for (let i = 0; i < 8; i++) notes.push(await hold(key));
    return Object.fromEntries(Object.keys(notes[0]).map(k => [k, notes.reduce((a, n) => a + n[k], 0) / notes.length]));
  }

  // ===== What shows: the rail and the Display.
  await sleep(1500); // the opening scene and the Display's first layout
  // A first visit says that sound starts on the first key or click (browsers keep a page silent until then).
  report.soundHint = JSON.parse(await page.eval(`(e => JSON.stringify(e && {shown: e.getBoundingClientRect().width > 0, text: e.textContent.trim(), box: e.getBoundingClientRect()}))(document.getElementById('web-sound-hint'))`));
  assert(report.soundHint?.shown && /sound starts/i.test(report.soundHint.text), 'a first visit says when sound starts: ' + JSON.stringify(report.soundHint));
  report.boot = await shot('web-host-1-boot.png');
  for (const id of ABSENT) assert.equal(await visible(id), false, '#' + id + ' is not shown on the web');
  report.controls = await shown();
  const extra = report.controls.filter(id => !RAIL.includes(id));
  assert.deepEqual(extra, [], 'only controls that work on the web are shown: ' + JSON.stringify(report.controls));
  // The Display exposes the tracks transport, time and tempo on the web.
  report.display = JSON.parse(await page.eval(`JSON.stringify({zones: Object.keys(__vizi.display.zones()), fit: document.querySelector('#rail-display .note-display').dataset.fit,
    label: document.querySelector('#rail-display .note-display').getAttribute('aria-label'), width: document.getElementById('rail-display').getBoundingClientRect().width})`));
  assert.deepEqual(report.display.zones, ['about', 'scene', 'sound', 'time', 'tempo', 'click', 'rec', 'play', 'loop', 'out'], 'the Display\'s web parts: ' + JSON.stringify(report.display));
  assert(/0:00/.test(report.display.label) && /100 BPM/.test(report.display.label), 'the Display names the starting time and tempo: ' + report.display.label);
  // Every scene is on the web, Signal included (the play build ships its footage).
  report.scenes = JSON.parse(await page.eval('JSON.stringify(NoteScenes.list.map(s => s.id))'));
  assert(report.scenes.includes('signal'), (play ? 'the play build' : 'the dev page') + ' lists Signal');
  assert(report.scenes.includes('static'), 'the scene browser lists Static');
  assert(report.scenes.includes('halation'), 'the scene browser lists Halation');
  assert.deepEqual(report.scenes.filter(id => id === 'open-water' || id === 'blue-hour'), ['blue-hour'], 'the scene browser lists only Blue Hour for the ocean');
  assert(report.scenes.includes('murmuration'), 'the scene browser lists Murmuration');
  assert(await visible('rail-recall'), 'Recall is visible without opening Tracks');
  // The keys' key keeps its place at the rail's right.
  report.keysKey = JSON.parse(await page.eval(`JSON.stringify(document.getElementById('kb-collapse').getBoundingClientRect())`));
  assert(report.keysKey.right > 1440 - 60, 'the keys\' key is at the rail\'s right: ' + JSON.stringify(report.keysKey));
  report.silence = (await levels()).peak;
  assert.equal(await instrument(), 'note-overtone');

  // A trusted key starts audio. Desktop-only Home and Settings shortcuts stay unavailable.
  await page.key('a');
  await page.key('h', 12);
  for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key: ',', code: 'Comma', modifiers: 4, windowsVirtualKeyCode: 188});
  assert.deepEqual(await refused(), [], 'no shortcut reached a feature the web lacks');
  // The sound line goes once the host says sound runs (its audio unlock), a poll or two after the first key.
  await page.waitFor(`!document.getElementById('web-sound-hint')`, {timeout: 5000, what: 'sound started and the sound line went'});

  // ===== Playing: Studio Piano, then the Electric piano chosen in the Sound panel, then its pad.
  await page.waitFor(host + '.then(h => (h.levels().state || [])[5] === 15)', {timeout: 30000, what: 'the fifteen instruments bound'});
  report.piano = await hold();
  assert(report.piano.peak > 1e-3, 'Studio Piano sounds: ' + JSON.stringify(report.piano));
  await page.clickOn('#rail-recall');
  await page.waitFor("document.querySelector('.recall-summary')?.textContent.includes('Piano')", {what: 'Recall finds the keys played before recording'});
  await page.key('Escape');
  await page.waitFor("!document.querySelector('.recall-summary')", {what: 'Recall closes'});
  await page.clickOn('#audio-toggle');
  await page.waitFor(`!!document.querySelector('button.main[data-value="note-electric-piano"]')`, {what: 'the Sound panel lists the stock instruments'});
  await sleep(800); // the panel's opening travel
  report.soundPanel = (await page.eval(`JSON.stringify([...document.querySelectorAll('#side-panel button')].filter(b => b.getClientRects().length).map(b => b.getAttribute('aria-label') || b.textContent.trim()))`));
  // The folders on the web: System and Builder (no Custom); Builder's line says where to build your own and carries Download.
  report.soundFolders = JSON.parse(await page.eval(`JSON.stringify((b => ({folders: [...document.querySelectorAll('#side-panel .sound-folder-group')].map(g => g.dataset.folder),
    empty: b?.querySelector('.sound-folder-empty')?.textContent || '', key: b?.querySelector('.sound-folder-head .sound-get')?.textContent.trim() || ''}))(document.querySelector('#side-panel .sound-folder-group[data-folder="builder"]')))`));
  assert.deepEqual(report.soundFolders, {folders: ['system', 'builder'], empty: 'Build your own with an assistant in the desktop app.', key: 'Download'}, 'Sound on the web: System and Builder, Builder with Download: ' + JSON.stringify(report.soundFolders));
  assert.deepEqual(JSON.parse(report.soundPanel).filter(label => /^(Studio )?Piano$/.test(label)), ['Studio Piano', 'Piano']);
  assert.deepEqual(JSON.parse(report.soundPanel).filter(label => /^(Reed 71|Pocket Bass|Parlor Poly)$/.test(label)), ['Reed 71', 'Pocket Bass', 'Parlor Poly']);
  await choose('note-piano');
  await page.waitFor("NoteDesktop.snapshot().audio?.instrument === 'note-piano'", {what: 'the original Piano chosen'});
  report.originalPiano = await hold();
  assert(report.originalPiano.peak > 1e-3, 'the original Piano sounds');
  await choose('note-electric-piano');
  await page.waitFor(`NoteDesktop.snapshot().audio?.instrument === 'note-electric-piano'`, {what: 'the Electric piano chosen'});
  await sleep(300);
  report.electricPiano = await hold();
  assert(report.electricPiano.peak > 1e-3, 'the Electric piano sounds: ' + JSON.stringify(report.electricPiano));
  report.panel = await shot('web-host-2-electric-piano.png');
  // The pad: dragged from its home to the top right corner (its x and y move together).
  const box = await page.box('#sound-pad-surface');
  const [x0, y0] = [box.x, box.y];
  const r = JSON.parse(await page.eval(`JSON.stringify(document.querySelector('#sound-pad-surface').getBoundingClientRect())`)), [x1, y1] = [r.right - 4, r.top + 4];
  await page.mouse('mouseMoved', x0, y0);
  await page.mouse('mousePressed', x0, y0);
  for (let i = 1; i <= 10; i++) { await page.mouse('mouseMoved', x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, {held: true}); await sleep(16); }
  await page.mouse('mouseReleased', x1, y1);
  await sleep(500);
  report.padControls = await page.eval('JSON.stringify(NoteDesktop.snapshot().soundFields?.tracks?.[0]?.controls || null)');
  assert(report.padControls && JSON.parse(report.padControls).values.pad_x > 0.8, 'the pad move reached the host: ' + report.padControls);
  report.moved = await hold();
  const brighter = report.moved.centroid / report.electricPiano.centroid, louder = report.moved.rms / report.electricPiano.rms;
  report.change = {centroidRatio: brighter, rmsRatio: louder};
  assert(Math.abs(Math.log(brighter)) > Math.log(1.1) || Math.abs(Math.log(louder)) > Math.log(1.25), 'the pad move changed the sound: ' + JSON.stringify(report.change));

  // ===== The Sound square: the Phase 77 (no pad: the square in its place). A held chord, the square dragged to the top
  // right: the sound changes and the fields are chosen; then another instrument and back: the fields are kept.
  await choose('note-phase-77');
  await page.waitFor(`NoteDesktop.snapshot().audio?.instrument === 'note-phase-77'`, {what: 'the Phase 77 chosen'});
  await page.waitFor(`!document.getElementById('sound-square').hidden`, {what: 'the Sound square shows for the Phase 77'});
  await sleep(400);
  report.asMade = await holds('d');
  const sq = JSON.parse(await page.eval(`JSON.stringify(document.getElementById('sound-square-plane').getBoundingClientRect())`));
  const [sx0, sy0, sx1, sy1] = [sq.left + sq.width * 0.3, sq.top + sq.height * 0.7, sq.right - 3, sq.top + 3];
  await page.keyDown('d');
  await sleep(150);
  await page.mouse('mouseMoved', sx0, sy0);
  await page.mouse('mousePressed', sx0, sy0);
  for (let i = 1; i <= 12; i++) { await page.mouse('mouseMoved', sx0 + (sx1 - sx0) * i / 12, sy0 + (sy1 - sy0) * i / 12, {held: true}); await sleep(20); }
  await page.mouse('mouseReleased', sx1, sy1);
  await sleep(300);
  report.squareShot = await shot('web-host-3-sound-square.png');
  await page.keyUp('d');
  await sleep(600);
  const fields = () => page.eval(`JSON.stringify(NoteDesktop.snapshot().soundFields?.tracks?.[0] || null)`).then(JSON.parse);
  // (On a busy machine the page may still be choosing the fields: the square follows them.)
  await page.waitFor(`(NoteDesktop.snapshot().soundFields?.tracks?.[0]?.environment?.axes[0] || 0) > 0.9`, {what: 'the square at the top right'});
  report.squareFields = await fields();
  assert(report.squareFields?.attitude && report.squareFields?.environment, 'the square chose the fields: ' + JSON.stringify(report.squareFields));
  assert(report.squareFields.attitude.axes[0] > 0.9 && report.squareFields.environment.axes[0] > 0.9, 'the square moved to the top right: ' + JSON.stringify(report.squareFields));
  report.squared = await holds('d');
  // Worn and far: the tape's wear and a bigger room's longer tail.
  const squareChange = {centroidRatio: report.squared.centroid / report.asMade.centroid, rmsRatio: report.squared.rms / report.asMade.rms, tailRatio: report.squared.tail / report.asMade.tail};
  report.squareChange = squareChange;
  // (The Phase 77's own sections move modestly: the brightness, the level and the tail together, summed as log ratios.)
  squareChange.distance = [squareChange.centroidRatio, squareChange.rmsRatio, squareChange.tailRatio].reduce((a, v) => a + Math.abs(Math.log(v)), 0);
  assert(squareChange.distance > 0.2, 'the square changed the sound: ' + JSON.stringify(squareChange));
  await choose('note-bells');
  await page.waitFor(`NoteDesktop.snapshot().audio?.instrument === 'note-bells'`, {what: 'the Bells chosen'});
  await sleep(300);
  report.bells = await hold('d');
  assert(report.bells.peak > 1e-3, 'the Bells sound: ' + JSON.stringify(report.bells));
  await choose('note-phase-77');
  await page.waitFor(`NoteDesktop.snapshot().audio?.instrument === 'note-phase-77'`, {what: 'the Phase 77 again'});
  await sleep(400);
  // An instrument chosen by hand opens as itself, at its own starting position, as on the desktop (hand_instrument in
  // rust/src/web_control/settings_undo.rs); a choice that restores one keeps the track's fields (the web session's
  // select, proven against the desktop host in rust/native-audio/tests/web_session_parity.rs).
  const kept = await fields();
  assert(!kept?.attitude && !kept?.environment, 'the instrument opened as itself, as on the desktop: ' + JSON.stringify(kept));
  // Nothing is recorded, and ⌘Z still brings the earlier instruments back, the Phase 77 with its square and pad.
  const step = async (key, modifiers, instrument) => {
    await page.key(key, modifiers);
    await page.waitFor(`NoteDesktop.snapshot().audio?.instrument === '${instrument}'`, {what: instrument + ' by ' + key});
    await sleep(300);
    return fields();
  };
  await step('z', 4, 'note-bells');
  assert.deepEqual((await step('z', 4, 'note-phase-77')).attitude, report.squareFields.attitude, 'undone, the square is back');
  await step('Z', 12, 'note-bells');
  assert(!(await step('Z', 12, 'note-phase-77'))?.attitude, 'redone, it is as it was made');
  report.back = await holds('d');
  // Back on the Phase 77 it plays as it was made.
  const distance = (a, b) => Math.abs(Math.log(a.centroid / b.centroid)) + Math.abs(Math.log(a.rms / b.rms)) + Math.abs(Math.log(a.tail / b.tail));
  report.backChange = {toSquared: distance(report.back, report.squared), toAsMade: distance(report.back, report.asMade)};
  assert(report.backChange.toAsMade < report.backChange.toSquared, 'back on the Phase 77 it plays as it was made: ' + JSON.stringify(report.backChange));
  // Its Release knob (an instrument without a pad shows the panel's Release and Tone): turned, it reaches the engine (the
  // web session's set_sound, proven against the desktop host's in web_session_parity.rs).
  const soundSent = () => page.eval(host + '.then(h => h.sent.sound || 0)');
  const before = await soundSent();
  await page.eval(`document.querySelector('#side-panel [role=slider][aria-label="Release"]').focus()`);
  await page.key('End');
  await sleep(300);
  report.release = {knob: await page.eval(`document.querySelector('#side-panel [role=slider][aria-label="Release"]').getAttribute('aria-valuetext')`), sent: await soundSent() - before};
  assert(report.release.sent > 0, 'the Release knob reaches the engine: ' + JSON.stringify(report.release));

  // ===== The other doors: Play (the key alone), the Visual panel, About. Nothing they show reaches the host's "not
  // available".
  await page.clickOn('#hud');
  await sleep(800);
  report.playPanel = await page.eval(`JSON.stringify([...document.querySelectorAll('#side-panel button')].filter(b => b.getClientRects().length).map(b => b.getAttribute('aria-label') || b.textContent.trim()))`);
  for (const id of ['tap-tempo', 'metro-toggle', 'bpm-display', 'metronome-volume']) assert.equal(await visible(id), true, 'Play shows #' + id);
  // Set the monitor mute without starting the metronome. Its value must survive the small-window reload below.
  assert.equal(await page.eval('NoteDesktop.snapshot().audio.click.volume'), 25);
  await page.clickOn('#metronome-volume .dial');
  await page.key('Home');
  await page.waitFor(`__vizi.metronomeVolume === 0 && NoteDesktop.snapshot().audio.click.volume === 0
    && __vizi.store.get().settings.metronomeVolume === 0 && !NoteDesktop.snapshot().audio.click.enabled`,
    {what: 'the volume dial mutes the click before the first beat'});
  // MIDI follows the key as on the desktop (its MIDI policy: rust/src/midi_input.rs, note_quantize): free, a note is
  // moved to the root; In key, it bends into the scale; a key-up releases the pitch its note-on sounded.
  const midiRun = async () => {
    const notes = Array.from({length: 12}, (_, i) => 60 + i);
    return JSON.parse(await page.eval(host + `.then(async h => {
      const out = [];
      for (const n of ${JSON.stringify(notes)}) { h.midiMessage([0x90, n, 90]); out.push(h.played[h.played.length - 1]); h.midiMessage([0x80, n, 0]); }
      const held = (await h.invoke('desktop_events', {})).clock.held;
      return JSON.stringify({out, held});
    })`));
  };
  const keyMarks = () => page.eval(`JSON.stringify([...document.querySelectorAll('#side-panel .kit-oct > .kit-key')].map((b, pc) => b.classList.contains('in-key') ? pc : -1).filter(pc => pc >= 0))`).then(JSON.parse);
  const modeButton = label => page.eval(`(() => { const b = [...document.querySelectorAll('#side-panel button')].find(b => b.getClientRects().length && (b.getAttribute('aria-label') || b.textContent.trim()) === ${JSON.stringify(label)}); if (b) b.click(); return !!b; })()`);
  assert(await modeButton('Free'), 'Play shows Free');
  await sleep(300);
  report.midiFree = await midiRun();
  const offset = report.midiFree.out[0] - 60;
  assert(report.midiFree.out.every((m, i) => m === 60 + i + offset), 'free, MIDI notes keep their steps (moved to the root): ' + JSON.stringify(report.midiFree));
  assert.equal(report.midiFree.held, 0, 'every MIDI key-up released its note');
  // A scale chosen (Major; choosing one turns In key on), as a person does in the scale's Menu.
  await page.clickOn('#side-panel [data-kit=picker][aria-label^="Scale:"]');
  await sleep(250);
  const major = JSON.parse(await page.eval(`JSON.stringify((r => r && {x: r.left + r.width / 2, y: r.top + r.height / 2})([...document.querySelectorAll('.kit-pop [role=menuitemradio]')].find(e => e.dataset.label === 'Major')?.getBoundingClientRect()))`));
  assert(major, 'the scale Menu offers Major');
  await page.click(major.x, major.y);
  await sleep(400);
  report.keySettings = JSON.parse(await page.eval(`JSON.stringify((s => [s.scaleMode, s.root, s.scale])(__vizi.store.get().settings))`));
  assert.deepEqual([report.keySettings[0], report.keySettings[2]], ['scale', 'major'], 'In key, Major: ' + JSON.stringify(report.keySettings));
  report.inKey = await keyMarks();
  report.midiInKey = await midiRun();
  assert.equal(report.inKey.length, 7, 'In key marks the major scale: ' + JSON.stringify(report.inKey));
  assert(report.midiInKey.out.every(m => report.inKey.includes(m % 12)), 'In key, every MIDI note sounds in the scale: ' + JSON.stringify(report.midiInKey));
  assert(report.midiInKey.out.some((m, i) => m !== report.midiFree.out[i]), 'In key moved some MIDI notes');
  assert.equal(report.midiInKey.held, 0, 'every MIDI key-up released the pitch it sounded');
  assert(await modeButton('Free'), 'back to Free');
  await sleep(200);
  await page.clickOn('#scene-browse');
  await sleep(800);
  const previousScene = await page.eval('__vizi.sceneWorld');
  report.videoSources = {};
  for (const name of ['shimmer', 'signal']) {
    await page.eval(`__vizi.shell.visual.choose('${name}'), true`);
    await page.waitFor(`__vizi.sceneWorld === '${name}' && __vizi.shell.visual.state().camera?.available`);
    const sources = await page.eval(`[...document.querySelectorAll('.vis-source [role=radio]')].map(b => b.textContent.trim())`);
    report.videoSources[name] = sources;
    assert.equal(await page.eval(`document.querySelector('.vis-shuffle').textContent.trim()`), 'Shuffle');
    const live = await page.eval(`document.querySelector('meta[name="note-live-cameras"]')?.content !== 'off'`);
    assert.deepEqual(sources, live ? ['Clips', 'Camera', 'Live'] : ['Clips', 'Camera']);
    assert.equal(await page.eval(`!!document.querySelector('.vis-files, .vis-folder, .vis-folder-info, input[webkitdirectory]')`), false);
    assert.equal(await page.eval(`(() => {
      const visual = __vizi.shell.visual;
      visual.folder([new File(['test'], 'clip.mp4', {type: 'video/mp4'})]);
      return !!visual.state().camera.hasFolder;
    })()`), false, 'web cannot start a video folder through the scene API');
  }
  await page.eval(`__vizi.shell.visual.choose(${JSON.stringify(previousScene)}), true`);
  await page.waitFor(`__vizi.sceneWorld === ${JSON.stringify(previousScene)}`);
  await page.clickOn('#scene-browse');
  await sleep(600);

  // ===== The NOTE mark: on the web it opens "NOTE on the web" (src/ui/web-about.ts): what the page
  // is, what the desktop app adds, what to expect, and Get the app (the play build's address, or "coming soon").
  await page.clickOn('#about-toggle');
  await page.waitFor(`(e => e && !e.hidden && e.getBoundingClientRect().width > 0)(document.getElementById('web-about'))`, {what: 'NOTE on the web'});
  await sleep(500);
  const plate = () => page.eval(`JSON.stringify((e => ({title: e.querySelector('h2').textContent, text: document.getElementById('web-about-text').textContent,
    get: (g => ({tag: g.tagName, text: g.textContent.trim(), href: g.getAttribute('href'), target: g.getAttribute('target'), disabled: !!g.disabled}))(document.getElementById('web-about-get')),
    box: e.getBoundingClientRect().toJSON(), view: [innerWidth, innerHeight], size: e.className}))(document.getElementById('web-about')))`).then(JSON.parse);
  report.about = await plate();
  assert.equal(report.about.title, 'NOTE on the web');
  for (const words of ['the same instruments', 'the same sound engine', 'recording', 'your own drum sounds', 'effects on the mixer', 'a song library',
    'export: audio, stems, video', 'your own instruments', 'MIDI and audio settings', 'the assistant connection', 'Chrome or Edge', 'a fast computer', 'press any key or click'])
    assert(report.about.text.includes(words), 'the plate says ' + JSON.stringify(words) + ': ' + report.about.text);
  if (download) assert.deepEqual([report.about.get.tag, report.about.get.text, report.about.get.href, report.about.get.target], ['A', 'Get the app', download, '_blank'], 'Get the app opens the address in a new tab: ' + JSON.stringify(report.about.get));
  else assert.deepEqual([report.about.get.tag, report.about.get.text, report.about.get.href, report.about.get.disabled], ['BUTTON', 'Mac app: coming soon', null, true], 'without an address the key is inert: ' + JSON.stringify(report.about.get));
  const inside = b => b.box.left >= 0 && b.box.top >= 0 && b.box.right <= b.view[0] && b.box.bottom <= b.view[1];
  assert(inside(report.about), 'the plate is on screen: ' + JSON.stringify(report.about));
  report.aboutShot = await shot('web-about-1440.png');
  // The small window: laid out again (the smaller pitch), still whole on screen.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 960, height: 640, deviceScaleFactor: 1, mobile: false});
  await sleep(700);
  report.aboutSmall = await plate();
  assert(/\bsmall\b/.test(report.aboutSmall.size) && inside(report.aboutSmall), 'at 960 x 640 the plate is the small one, whole on screen: ' + JSON.stringify(report.aboutSmall));
  report.aboutSmallShot = await shot('web-about-960.png');
  await page.send('Emulation.clearDeviceMetricsOverride');
  await sleep(500);
  await page.key('Escape');
  await sleep(300);
  assert.equal(await page.eval(`document.getElementById('web-about').hidden`), true, 'Escape puts the plate away');

  // ===== Playing while the scene answers.
  for (const k of ['a', 'd', 'g']) await page.keyDown(k);
  await sleep(250);
  report.playing = await shot('web-host-4-playing.png');
  for (const k of ['a', 'd', 'g']) await page.keyUp(k);
  await sleep(300);
  report.refused = await refused();
  assert.deepEqual(report.refused, [], 'nothing on the page asked for a feature the web lacks');
  report.problems = problems;
  assert.deepEqual(problems, [], 'no console errors');
  // The first-visit line at the small window (a first visit again: its memory cleared, the page loaded again).
  await page.eval(`localStorage.removeItem('note.web.sound-hint.v1')`);
  await page.send('Emulation.setDeviceMetricsOverride', {width: 960, height: 640, deviceScaleFactor: 1, mobile: false});
  await page.reload();
  await page.waitFor(`!!document.getElementById('web-sound-hint')`, {timeout: 60000, what: 'the sound line again'});
  await sleep(1500);
  await page.waitFor(`window.__vizi && NoteDesktop.snapshot().audio?.initialized && NoteDesktop.snapshot().audio.click.volume === 0
    && __vizi.metronomeVolume === 0 && !NoteDesktop.snapshot().audio.click.enabled`, {what: 'the muted click level restored on reload'});
  report.soundHintSmall = JSON.parse(await page.eval(`JSON.stringify(document.getElementById('web-sound-hint').getBoundingClientRect())`));
  assert(report.soundHintSmall.left >= 0 && report.soundHintSmall.right <= 960, 'the sound line fits the small window: ' + JSON.stringify(report.soundHintSmall));
  report.soundHintShot = await shot('web-sound-hint-960.png');
  console.log('PASS web host: ' + JSON.stringify(report, null, 1));
} finally {
  writeFileSync(join(out, 'report.json'), JSON.stringify(report, null, 2) + '\n');
  if (browser) await browser.close();
  for (const s of [server, playServer]) if (s) await new Promise(r => s.server.close(r));
}
