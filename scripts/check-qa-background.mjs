#!/usr/bin/env node
// One-time check that a QA launch of NOTE stays in the background on macOS
// (src-tauri/src/background.rs, docs/rust/QA-BACKGROUND.md).
//
// It LAUNCHES `NOTE QA.app` once, exactly as the test-desktop drivers do (the
// bundle's executable, spawned directly, with a private NOTE_DESKTOP_QA_DIR),
// so run it only when nobody minds a launch. It then checks, for about 5 seconds:
//   - the frontmost app never changes (and is never NOTE QA);
//   - NOTE QA has no Dock tile (LaunchServices type UIElement, not Foreground);
//   - the WebView keeps rendering behind other windows (animation frames
//     reported by tests/desktop/probe.js keep advancing) and has no keyboard focus.
// It quits the app (SIGTERM; nothing in the temporary QA directory is kept),
// prints PASS or FAIL and exits 0 / 1 (2: inconclusive, the user switched apps).
//
//   node scripts/check-qa-background.mjs [--app=<path to NOTE QA.app>] [--autorun]
//
// --autorun also sets NOTE_DESKTOP_QA_AUTORUN, as every driver does (the window
// then ignores the pointer too); the default scenario quits by itself.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawn, spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

if (process.platform !== 'darwin') {console.log('SKIP: macOS only'); process.exit(0);}
const root = fileURLToPath(new URL('../', import.meta.url));
const option = (name, fallback) => process.argv.find(v => v.startsWith(name + '='))?.slice(name.length + 1) || fallback;
const app = path.resolve(root, option('--app', 'artifacts/desktop/NOTE QA.app'));
const autorun = process.argv.includes('--autorun');
const executable = path.join(app, 'Contents/MacOS/note-desktop');
const QA_ID = 'com.prvctice.note.qa';
const failures = [], notes = [];
const fail = message => failures.push(message);
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const lsappinfo = (...args) => spawnSync('lsappinfo', args, {encoding: 'utf8'}).stdout?.trim() || '';
const field = (text, key) => text.match(new RegExp(`"${key}"="?([^"\\n]*)"?`))?.[1] ?? null;
const describe = asn => {
  const info = lsappinfo('info', '-only', 'name,bundleid,pid,applicationtype', asn);
  return {asn, name: field(info, 'LSDisplayName'), bundle: field(info, 'CFBundleIdentifier'),
    pid: Number(field(info, 'pid')) || null, type: field(info, 'ApplicationType')};
};
const front = () => describe(lsappinfo('front'));

// Static checks first: nothing launches unless this is a background-capable QA build.
const plistPath = path.join(app, 'Contents/Info.plist');
if (!fs.existsSync(executable) || !fs.existsSync(plistPath)) {
  console.log(`FAIL: ${app} is not a packaged QA bundle. Build it: node scripts/package-desktop.mjs --qa --out=<dir under artifacts>`);
  process.exit(1);
}
const plist = fs.readFileSync(plistPath, 'utf8');
if (!plist.includes(`<string>${QA_ID}</string>`)) {console.log(`FAIL: ${app} is not the QA bundle (${QA_ID}); refusing to launch it.`); process.exit(1);}
if (!/<key>LSUIElement<\/key>\s*<true\/>/.test(plist)) fail('Info.plist has no LSUIElement: repackage with this checkout\'s package-desktop.mjs --qa');
if (!fs.readFileSync(executable).includes(Buffer.from('_setWindowOcclusionDetectionEnabled:')))
  fail('the executable predates the background QA window (src-tauri/src/background.rs): rebuild note-desktop');
if (failures.length) {for (const f of failures) console.log('FAIL: ' + f); process.exit(1);}
if (lsappinfo('find', `bundleid=${QA_ID}`)) {console.log('FAIL: a NOTE QA process is already running; quit it first.'); process.exit(1);}

const before = front();
console.log(`frontmost before launch: ${before.name} (${before.bundle})`);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'note-qa-background-'));
const data = path.join(dir, 'session-data');
fs.mkdirSync(data);
const env = {...process.env, NOTE_LIBRARY_DIR: '', NOTE_DESKTOP_SILENT: '1', NOTE_DESKTOP_QA_DIR: dir, NOTE_DESKTOP_DATA_DIR: data};
delete env.NOTE_DESKTOP_QA_FOCUS; // the one opt-in that takes the keyboard
if (autorun) env.NOTE_DESKTOP_QA_AUTORUN = '1'; else delete env.NOTE_DESKTOP_QA_AUTORUN;
const log = fs.openSync(path.join(dir, 'app.log'), 'w');
const child = spawn(executable, [], {cwd: '/private/tmp', env, stdio: ['ignore', log, log]});
let exited = null;
child.on('exit', (code, signal) => {exited = {code, signal};});

const readProbe = () => {try {return JSON.parse(fs.readFileSync(path.join(dir, 'frontend.json'), 'utf8'));} catch {return null;}};
const fronts = new Map(), types = new Set();
let firstProbe = null, lastProbe = null, firstProbeAt = 0;
const started = Date.now();
// About 5 s of observation once the page reports, at most 20 s in all.
while (Date.now() - started < 20000 && !(exited && autorun)) {
  const now = front();
  fronts.set(now.asn, now);
  if (now.bundle === QA_ID || now.pid === child.pid) fail(`NOTE QA became the frontmost app after ${Date.now() - started} ms`);
  const asn = lsappinfo('find', `pid=${child.pid}`);
  if (asn) types.add(describe(asn).type);
  const probe = readProbe();
  if (probe && !firstProbe) {firstProbe = probe; firstProbeAt = Date.now();}
  if (probe) lastProbe = probe;
  if (exited && !autorun) break;
  if (firstProbe && Date.now() - firstProbeAt >= 5000 && Date.now() - started >= 5000) break;
  await sleep(250);
}
if (exited && !autorun) fail(`NOTE QA exited early (${JSON.stringify(exited)}); see ${path.join(dir, 'app.log')}`);
if (!types.size) fail('NOTE QA never registered with LaunchServices');
if (types.has('Foreground')) fail('NOTE QA had a Dock tile (ApplicationType Foreground)');
if (!firstProbe) fail('the WebView never reported (no frontend.json): it did not load or render');
else {
  const frames = (lastProbe.frames ?? 0) - (firstProbe.frames ?? 0);
  const seconds = (Date.now() - firstProbeAt) / 1000;
  notes.push(`animation frames: ${frames} in ~${seconds.toFixed(1)} s; visibility ${lastProbe.visibility}; keyboard focus ${lastProbe.hasFocus}`);
  if (!(frames > 10 * Math.max(1, seconds - 1.5))) fail('animation frames stalled while the window was behind other windows');
  if (lastProbe.visibility !== 'visible') fail(`the page reported visibility "${lastProbe.visibility}"`);
  if (lastProbe.hasFocus) fail('the QA page had keyboard focus');
}

// Quit. Nothing in the temporary QA directory needs saving.
if (!exited) {
  child.kill('SIGTERM');
  for (let i = 0; i < 20 && !exited; i++) await sleep(250);
  if (!exited) {child.kill('SIGKILL'); notes.push('needed SIGKILL to quit'); for (let i = 0; i < 8 && !exited; i++) await sleep(250);}
}
fs.closeSync(log);
const after = front();
const others = [...fronts.values()].filter(a => a.asn !== before.asn && a.bundle !== QA_ID);
console.log(`ApplicationType seen: ${[...types].join(', ') || 'none'}`);
for (const note of notes) console.log(note);
console.log(`frontmost after quit: ${after.name} (${after.bundle})`);
if (failures.length) {
  for (const f of failures) console.log('FAIL: ' + f);
  console.log(`FAIL (kept ${dir} for inspection)`);
  process.exit(1);
}
fs.rmSync(dir, {recursive: true, force: true});
if (others.length || after.asn !== before.asn) {
  console.log(`INCONCLUSIVE: the frontmost app changed to ${others.map(a => a.name).join(', ') || after.name}, not NOTE QA. Rerun without switching apps.`);
  process.exit(2);
}
console.log('PASS: NOTE QA ran in the background (frontmost app unchanged, no Dock tile, rendering continued)');
