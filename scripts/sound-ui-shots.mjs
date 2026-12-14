#!/usr/bin/env node
/* The sound page's concept screenshots (docs/capture/sound-ui/), silently, against the real engine.

   node scripts/sound-ui-shots.mjs                      the pro sound page's states at 1440×900, 2x (the page with the
                                                        hidden pro flag, pro=1, as NOTE_PRO=1 gives the app)
   node scripts/sound-ui-shots.mjs --simple --site artifacts/desktop-frontend/site
                                                        what everyone else sees (no pro flag): the Sound panel with a
                                                        library instrument, and an audio track's own menu (simple-*.png)
   node scripts/sound-ui-shots.mjs --make --site artifacts/desktop-frontend/site
                                                        make your own (myo-*.png): the Sound panel's square, the line
                                                        while a dropped recording is captured, the new instrument
                                                        selected, and the square moved
   node scripts/sound-ui-shots.mjs --suite           the Sound panel with the stock suite (suite-*.png): Piano chosen and its
                                                        pad mid-drag, then Organ; the suite's listing and every pad and knob
                                                        value are the engine's (the bridge installs the suite as the app's
                                                        library does)
   node scripts/sound-ui-shots.mjs --suite --pick "Electric piano,Organ" --prefix suite-big-900
                                                        the same for the instruments named, as <prefix>-<n>-<name>.png
   node scripts/sound-ui-shots.mjs --out <dir> --width 1280 --height 800 --dpr 1 --scene pool --keep
   node scripts/sound-ui-shots.mjs --out artifacts/shots-600 --height 600 --dpr 1 --sweep   every attitude and environment
                                                        page checked whole (fits.json); exits 1 if anything is cut

   The page is the desktop frontend (index.html) with a stand-in for Tauri's IPC: its sound fields go to the dev sound
   bridge (rust/native-audio/examples/sound_bridge.rs: the native host on a simulated clock, through the same wire
   mapping as the app, src-tauri/src/sound.rs), so every word, value, range and default on the page is the engine's.
   The rest of the native state is a small fixed session (two tracks, the second an audio track named for a voice).
   SILENCE: Chrome runs with --mute-audio and the page with ?mute=1; the bridge opens no device. Its profile is
   removed however the run ends (tests/lib/chrome-profile.mjs). */
import {spawn, spawnSync} from 'node:child_process';
import {createServer} from 'node:http';
import {createReadStream, mkdirSync, statSync, writeFileSync} from 'node:fs';
import {extname, join, normalize, sep, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {homedir} from 'node:os';
import {chromeProfile} from '../tests/lib/chrome-profile.mjs';
import {testChrome} from '../tests/lib/test-chrome.mjs';
import {rustTarget} from './rust-target.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const arg = (name, fallback) => { const i = process.argv.indexOf('--' + name); return i > 0 ? process.argv[i + 1] : fallback; };
const OUT = join(ROOT, arg('out', 'docs/capture/sound-ui'));
// The page's files: the checkout (after npm run build and npm run build:rust), or a built frontend such as the
// packaged app's (--site artifacts/desktop-frontend/site, from node scripts/build-release.mjs --desktop).
const SITE = join(ROOT, arg('site', '.'));
const W = +arg('width', 1440), H = +arg('height', 900), DPR = +arg('dpr', 2), SCENE = arg('scene', 'pool');
const PORT = +arg('port', 8871), CDP = PORT + 1000;
const CHROME = arg('chrome', testChrome());
const sleep = ms => new Promise(r => setTimeout(r, ms));
const MIME = {'.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm',
  '.png': 'image/png', '.jpg': 'image/jpeg', '.webp': 'image/webp', '.svg': 'image/svg+xml', '.mp4': 'video/mp4', '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json'};

// ---------- The dev sound bridge (the real engine), one JSON line per request ----------
const cargo = join(process.env.CARGO_HOME || join(homedir(), '.cargo'), 'bin', 'cargo');
const env = {...process.env, CARGO_TARGET_DIR: process.env.CARGO_TARGET_DIR || rustTarget, CARGO_INCREMENTAL: '0'};
// Release, the profile the tests build (one profile in the shared target folder).
const built = spawnSync(cargo, ['build', '--release', '--manifest-path', 'rust/native-audio/Cargo.toml', '--example', 'sound_bridge'], {cwd: ROOT, env, stdio: 'inherit'});
if (built.status !== 0) throw Error('The sound bridge did not build.');
const bridge = spawn(join(env.CARGO_TARGET_DIR, 'release', 'examples', 'sound_bridge'), [], {cwd: ROOT, stdio: ['pipe', 'pipe', 'inherit']});
let nextId = 1, buffer = '';
const waiting = new Map();
bridge.stdout.on('data', chunk => {
  buffer += chunk;
  for (let i; (i = buffer.indexOf('\n')) >= 0;) {
    const line = buffer.slice(0, i); buffer = buffer.slice(i + 1);
    const reply = JSON.parse(line); waiting.get(reply.id)?.(reply); waiting.delete(reply.id);
  }
});
const ask = request => new Promise(ok => { const id = nextId++; waiting.set(id, ok); bridge.stdin.write(JSON.stringify({...request, id}) + '\n'); });

// ---------- The page's files and the bridge's door ----------
const server = createServer(async (req, res) => {
  const path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  if (path === '/__sound' && req.method === 'POST') {
    let body = ''; for await (const c of req) body += c;
    const reply = await ask(JSON.parse(body));
    res.writeHead(200, {'Content-Type': 'application/json'}).end(JSON.stringify(reply)); return;
  }
  const file = normalize(join(SITE, path.endsWith('/') ? path + 'index.html' : path));
  if (!file.startsWith(SITE + sep)) { res.writeHead(403).end(); return; }
  let st; try { st = statSync(file); } catch { res.writeHead(404).end(); return; }
  if (!st.isFile()) { res.writeHead(404).end(); return; }
  res.writeHead(200, {'Content-Type': MIME[extname(file)] || 'application/octet-stream', 'Content-Length': st.size, 'Cache-Control': 'no-store'});
  createReadStream(file).pipe(res);
});
await new Promise(ok => server.listen(PORT, '127.0.0.1', ok));

// ---------- The stand-in for Tauri's IPC (runs in the page before its scripts) ----------
const MOCK = `(() => {
  const version = 19, started = performance.now();
  const post = request => fetch('/__sound', {method: 'POST', body: JSON.stringify(request)}).then(r => r.json());
  const SUITE = __SUITE__;
  let revision = 1, sound = null, instruments = SUITE ? ['note-piano', 'note-organ'] : ['rhodes', 'piano'], kinds = ['midi', 'audio'];
  const refresh = () => post({state: true}).then(r => { if (r.state) { sound = r.state; revision++; } });
  refresh();
  const health = () => ({ready: true, done: false, error: null, monitor: false, hardMuted: true});
  const notes = [0, 1, 2, 3, 4, 5, 6, 7].map(i => ({id: i + 1, beat: i * 2, duration: 1.5, midi: 60 + [0, 4, 7, 12, 7, 4, 2, 5][i], velocity: .62, track: 0, layer: 0}));
  const loop = () => ({revision: 3, notes, regions: [{track: 0, layer: 0, start: 0, end: 16}], takes: [[], []], instruments, quantize: [0, 0],
    document: {version: 3, length: 16, layers: [{track: 0, span: [0, 16], notes}], muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments, kinds}});
  const transport = () => ({state: {state: 'paused', layers: 1, beats: 16, beat: 0, cycle: {start: 0, end: 16}, waiting: false, countIn: false, message: '', armed: 0, loop: true,
    tracks: [{notes: 8, layers: 1, muted: false, soloed: false, kind: kinds[0]}, {notes: 0, layers: 0, muted: false, soloed: false, kind: kinds[1]}]},
    position: 0, tempo: 96, pass: [], canUndo: false, canRedo: false});
  const audioTracks = () => ({tracks: kinds.map((kind, t) => ({kind, source: 'mono1', monitor: false, attitude: sound?.tracks[t]?.attitude?.character ?? null, environment: sound?.tracks[t]?.environment?.character ?? null})),
    input: {devices: [{id: 'qa', name: 'Studio microphone', systemDefault: true}], selected: null, armed: false, open: false, name: null, sampleRate: null, channels: null, simulated: true, error: null, xruns: 0, droppedFrames: 0},
    latency: {inputMs: null, outputMs: null, mixerMs: 5.3, offsetMs: 0, compensationMs: null}, takes: [], recording: null, notice: null});
  const state = after => ({version, revision, baseRevision: after, full: true, changes: [
    {type: 'health', value: health()},
    {type: 'configuration', value: {tracks: 2, mixerStrips: ['track0', 'track1', 'master'], masterStrip: 2}},
    {type: 'storage', value: {label: 'Saved', error: null, loading: false, pending: false, needsDecision: false, canRetry: false}},
    {type: 'output', value: {name: 'Built-in output', sampleRate: 48000, channels: 2, sampleFormat: 'f32', deviceId: null, available: true, changing: false, error: null}},
    {type: 'music', value: {initialized: true, revision: 1, instrument: instruments[0], preferences: {instrument: instruments[0]}, piano: {queued: 0, preparing: 0, pending: 0, cached: 0, loaded: 0, error: null}}},
    {type: 'click', value: {enabled: false, state: 'off', beat: null, countIn: 0}},
    {type: 'loop', value: loop()}, {type: 'transport', value: transport()},
    {type: 'audioTracks', value: audioTracks()}, {type: 'soundFields', value: sound}, {type: 'library', value: library},
    ...(capture ? [{type: 'instrumentCapture', value: capture}] : [])]});
  // A dropped recording becoming an instrument (--make sets it as the app's worker would).
  let capture = null;
  // One library instrument, as the packaged library workflow installs it (a sampled pluck from its own recordings).
  let library = {revision: 1, root: '/tmp/note-shots/instruments', characters: [], bytes: 0, instrumentBudget: 1, libraryBudget: 1, instruments: [
    {id: 'plucked', name: 'Plucked test', description: 'A plucked test instrument from its own recordings.', words: ['plucked', 'test'], family: 'sampled',
      status: 'ready', playing: true, errors: [], warnings: [], generation: 1, zones: 2, bytes: 0, loadSeconds: 0.1}]};
  // With --suite the library is the stock suite, listed by the bridge from the real definitions.
  if (SUITE) post({library: true}).then(r => { library = r.library; revision++; });
  const clock = () => ({time: (performance.now() - started) / 1000, sampleRate: 48000, held: 0, leases: 0});
  window.__TAURI__ = {core: {async invoke(name, args = {}) {
    if (name === 'desktop_events') return {version, closeRequest: null, health: health(), clock: clock(), events: [], receipts: {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null}};
    if (name === 'desktop_state') return state(args.afterRevision || 0);
    if (name === 'desktop_meters') return {version, audioTime: clock().time, peak: 0, rms: 0, strips: null, inputs: null};
    if (name !== 'desktop_command') return null;
    const m = args.message;
    if (m.type === 'soundFields') { const r = await post({action: m.action}); await refresh(); if (r.error) throw r.error; return r.reply; }
    if (m.type === 'trackInstrument') { instruments[m.track] = m.id; await post({instrument: {track: m.track, id: m.id}}); await refresh(); revision++; return null; }
    if (m.type === 'instrument') { instruments[0] = m.id; if (SUITE) { await post({instrument: {track: 0, id: m.id}}); await refresh(); } revision++; return null; }
    if (m.type === 'trackKind') { kinds[m.track] = m.kind; await post({trackKind: {track: m.track, kind: m.kind}}); await refresh(); return null; }
    return null;
  }}};
  window.__soundShots = {post, refresh, kinds, instruments,
    setCapture(c) { capture = c; revision++; },
    addInstrument(entry) { library = {...library, revision: library.revision + 1, instruments: [...library.instruments, entry]}; revision++; },
    onlyBuiltIns() { library = {...library, revision: library.revision + 1, instruments: []}; revision++; }};
})();`;

// ---------- Chrome (headless, muted) over CDP ----------
const profile = chromeProfile('note-sound-shots-');
const chrome = profile.own(spawn(CHROME, ['--headless=new', '--disable-features=MacAppCodeSignClone', '--mute-audio', `--remote-debugging-port=${CDP}`, `--user-data-dir=${profile.dir}`, '--no-first-run',
  '--no-default-browser-check', '--hide-scrollbars', '--force-color-profile=srgb',
  // --gpu: the Mac's own GPU (Metal), so the scene renders at a real frame rate (the pad's trail lives 1.4 s; software
  // rendering takes over a second a frame at 2x). Otherwise the software renderer, the same on every machine.
  ...(process.argv.includes('--gpu') ? ['--use-angle=metal'] : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader']), `--window-size=${W},${H}`, 'about:blank'], {stdio: 'ignore'}));
const cleanup = () => { try { bridge.kill(); } catch (_) {} profile.remove(); server.close(); };
process.on('exit', cleanup);
let wsUrl;
for (let i = 0; i < 100 && !wsUrl; i++) { try { wsUrl = (await (await fetch(`http://127.0.0.1:${CDP}/json/list`)).json()).find(t => t.type === 'page')?.webSocketDebuggerUrl; } catch (_) {} if (!wsUrl) await sleep(150); }
if (!wsUrl) throw Error('Chrome did not start');
const ws = new WebSocket(wsUrl); await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = fail; });
let id = 0; const pending = new Map(), errors = [];
ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id && pending.has(m.id)) { const [ok, fail] = pending.get(m.id); pending.delete(m.id); m.error ? fail(Error(m.error.message)) : ok(m.result); }
  else if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text);
  else if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push(m.params.args.map(a => a.value ?? a.description).join(' ')); };
const send = (method, params = {}) => new Promise((ok, fail) => { const i = ++id; pending.set(i, [ok, fail]); ws.send(JSON.stringify({id: i, method, params})); });
for (const d of ['Page', 'Runtime']) await send(d + '.enable');
await send('Emulation.setDeviceMetricsOverride', {width: W, height: H, deviceScaleFactor: DPR, mobile: false});
const SUITE = process.argv.includes('--suite');
await send('Page.addScriptToEvaluateOnNewDocument', {source: MOCK.replace('__SUITE__', String(SUITE))});
const evaluate = async (expression, awaitPromise = true) => { const r = await send('Runtime.evaluate', {expression, awaitPromise, returnByValue: true});
  if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
const until = async (expression, label, ms = 30000) => { const t0 = Date.now(); while (!(await evaluate(expression).catch(() => false))) { if (Date.now() - t0 > ms) throw Error('Timeout: ' + label + '\n' + errors.join('\n')); await sleep(100); } };
// Every shot is also checked: whatever the page shows is whole (no knob, block, word or the field cut by the band or
// the keys, and no preset word wrapped to a second line).
const fits = [];
const fit = name => evaluate(`(() => {
  const page = document.querySelector('#sound-page'); if (!page) return {name: '', cut: [], sceneOpening: Math.round(document.querySelector('#instrument-rail').getBoundingClientRect().top)};
  const band = page.getBoundingClientRect(), cut = [];
  const shown = n => n.getClientRects().length && !n.closest('[hidden]');
  for (const n of page.querySelectorAll('.sound-knob,.sound-block-name,.sound-preset,.sound-field-word,.sound-plane,.sound-pole,.sound-back,.sound-page-word,.sound-summary-line,.sound-input :is(.kit-key,.kit-picker,.kit-win),.sound-description')) {
    if (!shown(n)) continue; const r = n.getBoundingClientRect();
    if (r.top < band.top - .5 || r.bottom > band.bottom + .5 || r.left < band.left - .5 || r.right > band.right + .5) cut.push((n.className || n.tagName) + ' ' + (n.textContent || '').trim().slice(0, 24));
  }
  const words = [...page.querySelectorAll('.sound-preset')].filter(shown), tops = new Set(words.map(w => Math.round(w.getBoundingClientRect().top)));
  if (tops.size > 1) cut.push('preset words on ' + tops.size + ' lines');
  const scene = document.querySelector('#instrument-rail').getBoundingClientRect().top;
  return {name: ${JSON.stringify('')} , cut, sceneOpening: Math.round(scene)};
})()`).then(r => { r.name = name; fits.push(r); if (r.cut.length) console.log('CUT', name, r.cut.join(' | ')); });
const shot = async name => { await sleep(500); await fit(name); const png = Buffer.from((await send('Page.captureScreenshot', {format: 'png'})).data, 'base64'); writeFileSync(join(OUT, name + '.png'), png); console.log('shot', name); };
const mouse = (type, x, y) => send('Input.dispatchMouseEvent', {type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1});
const center = async selector => evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2, r.width, r.height, r.left, r.top]; })()`);
const click = selector => evaluate(`(document.querySelector(${JSON.stringify(selector)}).click(), true)`);
const clickWord = (selector, text) => evaluate(`(() => { const b = [...document.querySelectorAll(${JSON.stringify(selector)})].find(b => b.textContent.trim() === ${JSON.stringify(text)}); if (!b) throw Error('no ' + ${JSON.stringify(text)}); b.click(); return true; })()`);
const settled = () => sleep(900);

mkdirSync(OUT, {recursive: true});
const SIMPLE = process.argv.includes('--simple');
const PLAIN = SIMPLE || SUITE || process.argv.includes('--make');
await send('Page.navigate', {url: `http://127.0.0.1:${PORT}/index.html?mute=1&test&scene=${SCENE}${PLAIN ? '' : '&pro=1'}`});
await until(`!!(window.__vizi && window.__vizi.inputReady && document.getElementById('tracks-toggle'))`, 'the app');
await until(`!!(window.NoteDesktop && window.NoteDesktop.snapshot().soundFields)`, 'the sound fields');
await evaluate(`document.documentElement.classList.contains('note-loading') ? new Promise(r => setTimeout(r, 2500)) : true`);
if (SIMPLE) {
  // What a first-time player meets: the Display's sound word docks the Sound panel (the instruments and the library's,
  // the chosen one's name, its pad and three knobs); a track's instrument word opens its
  // own menu (MIDI · Audio, then an audio track's input). Nothing of the sound fields shows.
  const facts = {};
  await sleep(4000); // the opening scene's name and fade have passed
  facts.soundPage = await evaluate(`!!document.querySelector('#sound-page,.sound-page')`);
  const [sx, sy] = await center('#audio-toggle');
  await mouse('mousePressed', sx, sy); await mouse('mouseReleased', sx, sy); await sleep(900);
  facts.docked = await evaluate(`document.getElementById('audio-toggle').getAttribute('aria-expanded') === 'true' && !!document.getElementById('instrument-buttons').closest('#side-panel')`);
  facts.instruments = await evaluate(`[...document.querySelectorAll('#instrument-buttons button')].map(b => b.getAttribute('aria-label') + (b.closest('.is-library') ? ' (library)' : ''))`);
  await shot('simple-1-sound-panel');
  const [lx, ly] = await center('#instrument-buttons .is-library button');
  await mouse('mousePressed', lx, ly); await mouse('mouseReleased', lx, ly); await sleep(900);
  facts.chosen = await evaluate(`[document.querySelector('#side-panel .instrument-editor .space-subtitle').textContent, document.getElementById('instrument-description').textContent]`);
  await shot('simple-2-sound-panel-library');
  await click('#audio-toggle'); await sleep(600);
  await click('#tracks-toggle');
  // The band slides open: the word is measured once it has stopped moving.
  let ix = -1, iy = -1;
  for (let i = 0; i < 60; i++) {
    await sleep(150); [ix, iy] = await center('.tracks-head[data-track="1"] .tracks-instrument');
    // ...and nothing (the rail, rising with it) is over it any more.
    if (await evaluate(`!!document.elementFromPoint(${ix}, ${iy})?.closest('.tracks-head[data-track="1"] .tracks-instrument')`)) break;
  }
  await sleep(300);
  facts.hit = await evaluate(`(() => { const n = document.elementFromPoint(${ix}, ${iy}); return n ? n.className + ' ' + n.textContent.trim().slice(0, 20) : null; })()`);
  await mouse('mousePressed', ix, iy); await mouse('mouseReleased', ix, iy); await sleep(900);
  facts.audioMenu = await evaluate(`(() => { const m = document.querySelector('.tracks-sheet') || document.querySelector('.kit-pop [role=menu]'); return {open: !!m, role: m?.getAttribute('role'), label: m?.getAttribute('aria-label'),
    kind: [...(m?.querySelectorAll('.tracks-kind [role=radio], [role=menuitemradio][data-label=MIDI], [role=menuitemradio][data-label=Audio]') || [])].map(b => b.textContent.trim()), input: !!m?.querySelector('.tracks-input'), arm: !!document.querySelector('.tracks-head[data-track="1"] .tracks-arm:not([hidden])')}; })()`);
  await shot('simple-3-audio-track-menu');
  writeFileSync(join(OUT, 'simple-shots.json'), JSON.stringify({width: W, height: H, dpr: DPR, scene: SCENE, facts, fits, errors}, null, 1) + '\n');
  console.log(JSON.stringify(facts, null, 1), errors.length ? '\nPage errors:\n' + errors.join('\n') : '');
  ws.close(); cleanup(); process.exit(errors.length ? 1 : 0);
}
if (SUITE) {
  // The stock suite: the Sound panel lists the six (and the player's own in their column), and the chosen one shows its
  // own pad and three knobs. Each shot is taken mid-drag, so the point and its trail are seen as a player sees them.
  const facts = {};
  await until(`window.NoteDesktop.snapshot().library?.instruments?.length === 6`, 'the suite listing');
  await sleep(4000); // the opening scene's name and fade have passed
  const [sx, sy] = await center('#audio-toggle');
  await mouse('mousePressed', sx, sy); await mouse('mouseReleased', sx, sy); await sleep(900);
  const frames = [];
  const drag = async (name, path) => {
    await clickWord('#instrument-buttons button', name); await sleep(1500);
    // Every on-screen hint has faded (a tip's overlay takes the pointer until it does).
    await until(`!document.elementFromPoint(...(() => { const r = document.getElementById('sound-pad-surface').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })())?.matches('#panel-overlay')`, 'the pad, uncovered', 15000).catch(() => {});
    // The panel has stopped moving, and the press lands on the pad.
    let box = await center('#sound-pad-surface');
    for (let i = 0; i < 40; i++) { await sleep(100); const again = await center('#sound-pad-surface'); if (JSON.stringify(again) === JSON.stringify(box)) break; box = again; }
    const [, , w, h, l, t] = box;
    // Where each part of the panel stands (for the layout's own checks: the scene's opening, the chrome, the editor).
    const layout = await evaluate(`(() => { const r = s => { const n = document.querySelector(s); if (!n) return null; const b = n.getBoundingClientRect(); return [Math.round(b.left), Math.round(b.top), Math.round(b.width), Math.round(b.height)]; };
      return {opening: r('#side-panel'), stage: r('#side-panel .kit-shell'), header: r('#side-panel .kit-shell > .head'), content: r('#side-panel .kit-shell > .body'), display: r('#side-panel .display-row'),
        list: r('#instrument-buttons'), editor: r('#side-panel .instrument-editor'), pad: r('#sound-pad'), surface: r('#sound-pad-surface'), knobs: r('#side-panel .sound-dials'),
        level: r('#side-panel .sound-level')}; })()`);
    console.log('layout', name, JSON.stringify(layout));
    const hit = await evaluate(`!!document.elementFromPoint(${l + w * path[0][0]}, ${t + h * (1 - path[0][1])})?.closest('#sound-pad-surface')`);
    if (!hit) throw Error('the press would miss the pad: ' + await evaluate(`(() => { const n = document.elementFromPoint(${l + w * path[0][0]}, ${t + h * (1 - path[0][1])}); return n ? n.outerHTML.slice(0, 120) : 'nothing'; })()`));
    const at = (x, y) => [l + x * w, t + (1 - y) * h];
    // The drag runs inside the page at a hand's pace (a pointer event every 16 ms): over the debugging protocol each
    // move waits for a software-rendered frame, far slower than a hand, and the trail would fade before the picture.
    frames.push(await evaluate(`new Promise(r => { const t = []; const f = n => { t.push(n); if (t.length < 6) requestAnimationFrame(f); else r(Math.round((t[5] - t[0]) / 5)); }; requestAnimationFrame(f); })`));
    const points = path.map(p => at(...p));
    await evaluate(`(async () => { const s = document.getElementById('sound-pad-surface'), pts = ${JSON.stringify(points)};
      const fire = (type, [x, y]) => s.dispatchEvent(new PointerEvent(type, {bubbles: true, clientX: x, clientY: y, button: 0, buttons: 1, pointerId: 7, pointerType: 'mouse'}));
      fire('pointerdown', pts[0]); for (const p of pts.slice(1)) { await new Promise(r => setTimeout(r, 16)); fire('pointermove', p); } return true; })()`);
    facts[name] = await evaluate(`(() => ({instruments: [...document.querySelectorAll('#instrument-buttons button')].map(b => b.getAttribute('aria-label') + (b.closest('.is-library') ? ' (library)' : '')),
      poles: [...document.querySelectorAll('#sound-pad .sound-pad-pole')].map(p => p.textContent),
      knobs: [...document.querySelectorAll('.sound-pad-knob:not([hidden])')].map(k => k.querySelector('label').textContent + ' ' + k.querySelector('[id$="-val"]').textContent),
      generic: ['set-release', 'set-brightness', 'set-reverb'].filter(id => !document.getElementById(id).closest('.panel-row').hidden),
      square: !document.getElementById('sound-square').hidden,
      track: window.NoteDesktop.snapshot().soundFields.tracks[0].controls ?? null,
      panel: document.getElementById('side-panel').getBoundingClientRect().toJSON(),
      pad: document.getElementById('sound-pad-surface').getBoundingClientRect().toJSON(),
      // Whatever the editor shows is whole: inside the panel's scroll box, nothing scrolled out of sight.
      cut: (() => { const box = document.querySelector('#side-panel .kit-shell > .body > .scroll'), b = box.getBoundingClientRect(), out = [];
        if (box.scrollHeight > box.clientHeight + 1) out.push('the panel scrolls ' + (box.scrollHeight - box.clientHeight) + 'px');
        for (const n of document.querySelectorAll('#side-panel .instrument-editor :is(.sound-pad-pole,.sound-pad-surface,.sound-pad-knob,.sound-level)')) {
          if (!n.getClientRects().length || n.closest('[hidden]')) continue; const r = n.getBoundingClientRect();
          if (r.top < b.top - .5 || r.bottom > b.bottom + .5 || r.left < b.left - .5 || r.right > b.right + .5) out.push(n.className + ' ' + n.textContent.trim().slice(0, 20)); }
        return out; })()}))()`);
    if (facts[name].cut.length) console.log('CUT', name, facts[name].cut.join(' | '));
    const png = Buffer.from((await send('Page.captureScreenshot', {format: 'png'})).data, 'base64');
    facts[name].frameMs = frames.at(-1); facts[name].layout = layout;
    const file = arg('prefix', 'suite') + '-' + (Object.keys(facts).length) + '-' + name.toLowerCase().replace(/ /g, '-') + '.png';
    writeFileSync(join(OUT, file), png); console.log('shot', file);
    await evaluate(`(document.getElementById('sound-pad-surface').dispatchEvent(new PointerEvent('pointerup', {bubbles: true, pointerId: 7})), true)`); await sleep(800);
  };
  // Piano: from its resting position toward the open grand and the room.
  const curve = (from, to, n, bend) => Array.from({length: n + 1}, (_, i) => { const u = i / n; return [from[0] + (to[0] - from[0]) * u, from[1] + (to[1] - from[1]) * u + Math.sin(u * Math.PI) * bend]; });
  const paths = {Piano: curve([0.3, 0.35], [0.62, 0.58], 18, 0.12),
    // Electric piano: from mellow toward bite, the tremolo coming in.
    'Electric piano': curve([0.28, 0.3], [0.7, 0.62], 18, 0.1),
    // Organ: drawbars pulled out, the Leslie spinning up.
    Organ: curve([0.36, 0.22], [0.78, 0.7], 18, -0.1)};
  for (const name of arg('pick', 'Piano,Organ').split(',')) await drag(name, paths[name] || paths.Piano);
  if (process.argv.includes('--fallback')) {
    // A captured instrument with no player controls of its own: the square and Release, Tone and Reverb.
    await evaluate(`(window.__soundShots.addInstrument({id: 'porch-pluck', name: 'Porch pluck', description: 'A plucked guitar captured on the porch, with its room.', words: ['plucked', 'porch'],
      family: 'sampled', status: 'ready', playing: true, errors: [], warnings: [], generation: 1, zones: 2, bytes: 0, loadSeconds: 0.1}), true)`);
    await until(`[...document.querySelectorAll('#instrument-buttons button')].some(b => b.textContent.trim() === 'Porch pluck')`, 'the captured instrument listed');
    await clickWord('#instrument-buttons button', 'Porch pluck'); await sleep(1500);
    facts['Porch pluck'] = await evaluate(`({square: !document.getElementById('sound-square').hidden, pad: !document.getElementById('sound-pad').hidden,
      generic: ['set-release', 'set-brightness', 'set-reverb'].filter(id => !document.getElementById(id).closest('.panel-row').hidden),
      panel: document.getElementById('side-panel').getBoundingClientRect().toJSON()})`);
    const file = arg('prefix', 'suite') + '-' + (Object.keys(facts).length) + '-porch-pluck.png';
    writeFileSync(join(OUT, file), Buffer.from((await send('Page.captureScreenshot', {format: 'png'})).data, 'base64')); console.log('shot', file);
  }
  writeFileSync(join(OUT, arg('prefix', 'suite') + '-shots.json'), JSON.stringify({width: W, height: H, dpr: DPR, scene: SCENE, facts, errors}, null, 1) + '\n');
  console.log(JSON.stringify(facts, null, 1), errors.length ? '\nPage errors:\n' + errors.join('\n') : '');
  ws.close(); cleanup(); process.exit(errors.length ? 1 : 0);
}
if (process.argv.includes('--make')) {
  // Make your own: what a player meets. A built-in chosen, the Sound panel with its square; a recording dropped (the
  // app's worker publishes the line as the state lane would; the line is a toast now, read from notify.ts's log, as no
  // line is laid out on the scene); the new instrument selected and the panel open on it; then the square moved toward
  // Worn · Far.
  const facts = {};
  await evaluate(`window.__soundShots.onlyBuiltIns(), true`);
  await sleep(4000);
  const [sx, sy] = await center('#audio-toggle');
  await mouse('mousePressed', sx, sy); await mouse('mouseReleased', sx, sy); await sleep(900);
  await clickWord('#instrument-buttons button', 'Rhodes'); await sleep(1200);
  facts.square = await evaluate(`(() => { const q = document.getElementById('sound-square'); return {shown: !q.hidden, words: [...q.querySelectorAll('.sound-pole')].map(w => w.textContent), rect: q.getBoundingClientRect().toJSON()}; })()`);
  await shot('myo-1-sound-panel-square');
  await click('#audio-toggle'); await sleep(700);
  await evaluate(`window.__soundShots.setCapture({revision: 1, working: true, line: 'Capturing Porch pluck…', instrument: null}), true`);
  await sleep(600);
  facts.working = await evaluate(`(window.__noteLast?.() ?? '')`);
  await shot('myo-2-capturing');
  await evaluate(`window.__soundShots.addInstrument({id: 'porch-pluck', name: 'Porch pluck', description: 'Made from porch_pluck.wav, sampled from 5 notes.', words: ['worn', 'dark', 'captured'], family: 'sampled', status: 'ready', playing: true, errors: [], warnings: [], generation: 1, zones: 5, bytes: 0, loadSeconds: 0.01}), true`);
  await sleep(300);
  await evaluate(`window.__soundShots.setCapture({revision: 2, working: false, line: 'Captured · Porch pluck', instrument: 'porch-pluck'}), true`);
  await until(`window.NoteDesktop.snapshot().audio.instrument === 'porch-pluck' && (window.__noteLast?.() ?? '') === 'Captured · Porch pluck'`, 'the new instrument, selected');
  await sleep(900);
  facts.line = await evaluate(`(window.__noteLast?.() ?? '')`);
  await shot('myo-3-captured');
  await mouse('mousePressed', sx, sy); await mouse('mouseReleased', sx, sy); await sleep(900);
  facts.done = await evaluate(`[document.querySelector('#instrument-buttons button[aria-pressed=true]').getAttribute('aria-label'), document.getElementById('instrument-description').textContent]`);
  await shot('myo-4-new-instrument-selected');
  const [, , qw, qh, ql, qt] = await center('#sound-square-plane');
  const on = (x, y) => [ql + x * qw, qt + (1 - y) * qh];
  await mouse('mousePressed', ...on(0.5, 0.4));
  for (let i = 1; i <= 10; i++) { await mouse('mouseMoved', ...on(0.5 + i * 0.03, 0.4 + i * 0.035)); await sleep(40); }
  await mouse('mouseReleased', ...on(0.8, 0.75)); await sleep(1200);
  facts.moved = await evaluate(`(() => { const s = window.NoteDesktop.snapshot().soundFields.tracks[0]; return {sound: s, reverbShown: !document.getElementById('set-reverb').closest('.panel-row').hidden}; })()`);
  await shot('myo-5-square-moved');
  writeFileSync(join(OUT, 'myo-shots.json'), JSON.stringify({width: W, height: H, dpr: DPR, scene: SCENE, facts, fits, errors}, null, 1) + '\n');
  console.log(JSON.stringify(facts, null, 1), errors.length ? '\nPage errors:\n' + errors.join('\n') : '');
  ws.close(); cleanup(); process.exit(errors.length ? 1 : 0);
}
// The band, then Track 1's sound page.
await click('#tracks-toggle'); await sleep(700);
await click('.tracks-head[data-track="0"] .tracks-instrument'); await sleep(2500);
await shot('sound-0-instrument');

// 1. A worn cassette, mid-drag: the knobs under the field move with the point.
await clickWord('.sound-field-word', 'Attitude'); await settled();
await clickWord('.sound-preset', 'Worn cassette'); await settled();
const [, , pw, ph, pl, pt] = await center('.sound-plane');
const at = (x, y) => [pl + x * pw, pt + (1 - y) * ph];
await mouse('mousePressed', ...at(0.5, 0.35));
for (let i = 1; i <= 12; i++) { await mouse('mouseMoved', ...at(0.5 + i * 0.025, 0.35 + i * 0.015)); await sleep(40); }
await settled();
await shot('sound-1-worn-cassette-mid-drag');
await mouse('mouseReleased', ...at(0.8, 0.53)); await settled();

// 2. Every knob, one turned by hand (the tape's top end opened up), the field moved after it: it stays.
const [kx, ky] = await center('.sound-knob[data-id="attitude.deck.hf_loss"] .field-dial');
await mouse('mousePressed', kx, ky); for (let i = 1; i <= 8; i++) { await mouse('mouseMoved', kx, ky - i * 9); await sleep(30); } await mouse('mouseReleased', kx, ky - 72);
await settled();
await mouse('mousePressed', ...at(0.62, 0.45)); await mouse('mouseMoved', ...at(0.66, 0.42)); await mouse('mouseReleased', ...at(0.66, 0.42));
await settled();
await shot('sound-2-knobs-one-overridden');

// 3. Track 2, a sung voice on an audio track: its Environment is the song's (a seventies plate for everyone).
await click('.tracks-head[data-track="1"] .tracks-instrument'); await settled();
await clickWord('.sound-field-word', 'Attitude'); await settled();
await clickWord('.sound-preset', 'Warm tube studio'); await settled();
await clickWord('.sound-field-word', 'Environment'); await settled();
await clickWord('.sound-scope-word', 'Song'); await settled();
await clickWord('.sound-preset', 'Seventies plate'); await settled();
await shot('sound-3-voice-environment-song');

// The page's own account of what it shows (for NOTES.md and the report).
const facts = await evaluate(`(() => { const s = window.NoteDesktop.snapshot().soundFields; return {song: s.song, tracks: s.tracks,
  knobs: document.querySelectorAll('.sound-knob').length, overridden: [...document.querySelectorAll('.sound-knob.is-overridden')].map(k => k.dataset.id)}; })()`);
const fitsFile = () => writeFileSync(join(OUT, 'fits.json'), JSON.stringify(fits, null, 1) + '\n');
writeFileSync(join(OUT, 'shots.json'), JSON.stringify({width: W, height: H, dpr: DPR, scene: SCENE, facts, errors}, null, 1) + '\n');
console.log(JSON.stringify(facts), errors.length ? '\nPage errors:\n' + errors.join('\n') : '');
// 4. The same audio track's Instrument: MIDI · Audio beside the fields, and its input in the instruments' place.
await clickWord('.sound-field-word', 'Instrument'); await settled();
await shot('sound-4-audio-input');
// --sweep: every attitude and every environment on Track 1, every page of its knobs and of the words, checked whole.
if (process.argv.includes('--sweep')) {
  await click('.tracks-head[data-track="0"] .tracks-instrument'); await settled();
  if (await evaluate(`document.querySelector('#sound-page').hidden`)) { await click('.tracks-head[data-track="0"] .tracks-instrument'); await settled(); }
  for (const f of ['Attitude', 'Environment']) {
    await clickWord('.sound-field-word', f); await settled();
    if (f === 'Environment') { await clickWord('.sound-scope-word', 'Song'); await settled(); }
    const names = await evaluate(`[...document.querySelectorAll('#sound-page .sound-preset')].map(b => b.textContent.trim())`);
    for (const name of names) {
      // The word may be on another page of words: arrows turn to it, so does choosing it here.
      await evaluate(`(() => { const b = [...document.querySelectorAll('#sound-page .sound-preset')].find(b => b.textContent.trim() === ${JSON.stringify(name)}); b.click(); return true; })()`);
      await settled();
      const chosenShown = await evaluate(`(() => { const b = document.querySelector('#sound-page .sound-preset[aria-pressed=true]'); return !!b && !b.hidden && b.getClientRects().length > 0; })()`);
      if (!chosenShown) fits.push({name: f + ' ' + name, cut: ['the chosen word is not on the shown page']});
      for (let p = 0; p < 6; p++) {
        await fit(f + ' ' + name + ' page ' + (p + 1));
        const more = await evaluate(`(() => { const n = [...document.querySelectorAll('#sound-page .sound-pager .sound-page-word')].find(b => !b.hidden && b.textContent.endsWith('›')); if (!n) return false; n.click(); return true; })()`);
        if (!more) break; await sleep(250);
      }
    }
  }
  console.log('swept', fits.length, 'pages;', fits.filter(f => f.cut.length).length, 'cut');
}
fitsFile();
const cutShots = fits.filter(f => f.cut.length).length;
ws.close(); cleanup(); process.exit(errors.length || cutShots ? 1 : 0);
