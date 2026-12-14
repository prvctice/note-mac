#!/usr/bin/env node
// The website's piano, rendered offline and silently (docs/piano/M10.md).
//
// prvctice.com plays the Salamander recordings through Web Audio: its Felt (`lofi`) and Grand piano voices
// (src/audio/audio-suite.ts on master), each through the suite bus (gain, compressor, trim), the one 2.4 s
// convolution room and the output guard (src/audio/audio-engine.ts's buildGraph). This renders those exact modules,
// fetched read-only from the deployed site (or a local copy with --modules), in headless Chrome's OfflineAudioContext
// with --mute-audio, for every phrase of a score (`render-phrase piano score`), and writes one WAV per voice and
// phrase. Nothing plays aloud, nothing is submitted.
//
//   node tools/site-piano/render.mjs --score score.json --out <dir> [--modules <dir>] --samples <reference dir>
//
// Voices, as a first selection plays them on the site (audio-instruments.ts: Felt starts from SOFT, the Grand from the
// app defaults; the room follows the selected instrument's reverb):
//   felt:      lofi,  brightness 6200, release 900 ms, reverb 0.52
//   grand:     piano, brightness 8500, release 700 ms, reverb 0.35
//   felt-dry, grand-dry: the same with the room at 0 (the voice and its bus alone).
import {spawn} from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2), arg = (name, fallback) => { const i = args.indexOf(name); return i < 0 ? fallback : args[i + 1]; };
const scorePath = arg('--score'), out = arg('--out');
if (!scorePath || !out || !arg('--samples')) { console.error('usage: render.mjs --score score.json --out <dir> [--modules <dir>] --samples <dir>'); process.exit(2); }
const samples = path.resolve(arg('--samples'));
const SITE = 'https://prvctice.com/note/';
const MODULES = ['src/audio/audio-engine.js', 'src/audio/audio-suite.js', 'src/audio/audio-instruments.js', 'src/audio/rhodes-voice.js',
  'src/audio/audio-transport.js', 'src/core/tracks.js'];
const modules = path.resolve(arg('--modules', path.join(out, 'site-modules')));
for (const m of MODULES) {
  const file = path.join(modules, m);
  if (fs.existsSync(file)) continue;
  const r = await fetch(SITE + m);
  if (!r.ok) throw Error(`${SITE + m}: ${r.status}`);
  fs.mkdirSync(path.dirname(file), {recursive: true});
  fs.writeFileSync(file, await r.text());
}
fs.mkdirSync(out, {recursive: true});
const score = fs.readFileSync(scorePath);
const types = {'.js': 'text/javascript', '.html': 'text/html', '.json': 'application/json', '.flac': 'audio/flac'};
const server = http.createServer((req, res) => {
  const url = new URL(req.url, 'http://x');
  if (req.method === 'POST' && url.pathname.startsWith('/save/')) {
    const name = url.pathname.slice(6);
    if (!/^[a-z-]+\/[a-z0-9-]+\.wav$/.test(name)) { res.writeHead(400).end(); return; }
    const chunks = [];
    req.on('data', c => chunks.push(c));
    req.on('end', () => {
      fs.mkdirSync(path.join(out, path.dirname(name)), {recursive: true});
      fs.writeFileSync(path.join(out, name), Buffer.concat(chunks));
      res.writeHead(204).end();
    });
    return;
  }
  let file;
  if (url.pathname === '/') file = path.join(here, 'page.html');
  else if (url.pathname === '/page.js') file = path.join(here, 'page.js');
  else if (url.pathname === '/score.json') { res.writeHead(200, {'content-type': types['.json']}).end(score); return; }
  else if (url.pathname.startsWith('/assets/audio/piano/')) file = path.join(samples, path.basename(url.pathname));
  else if (url.pathname.startsWith('/src/')) file = path.join(modules, path.normalize(url.pathname).slice(1));
  if (!file || !fs.existsSync(file)) { res.writeHead(404).end(); return; }
  res.writeHead(200, {'content-type': types[path.extname(file)] || 'application/octet-stream'});
  fs.createReadStream(file).pipe(res);
});
await new Promise(r => server.listen(0, '127.0.0.1', r));
const port = server.address().port, cdp = port + 1;
const chrome = process.env.CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const profile = fs.mkdtempSync(path.join(process.env.NOTE_PROFILE_DIR || os.tmpdir(), 'site-piano-'));
const browser = spawn(chrome, ['--headless=new', '--disable-features=MacAppCodeSignClone', '--mute-audio', '--no-first-run', '--no-default-browser-check',
  `--remote-debugging-port=${cdp}`, `--user-data-dir=${profile}`, 'about:blank'], {stdio: 'ignore'});
const done = code => {
  try { browser.kill('SIGKILL'); } catch (_) {}
  server.close();
  // The profile goes however the run ends.
  setTimeout(() => { fs.rmSync(profile, {recursive: true, force: true}); process.exit(code); }, 300);
};
process.on('SIGINT', () => done(130));
const sleep = ms => new Promise(r => setTimeout(r, ms));
try {
  let target;
  for (let i = 0; i < 100 && !target; i++) {
    await sleep(150);
    try { target = (await (await fetch(`http://127.0.0.1:${cdp}/json/list`)).json()).find(t => t.type === 'page'); } catch (_) {}
  }
  if (!target) throw Error('Chrome DevTools did not start');
  const ws = new WebSocket(target.webSocketDebuggerUrl), pending = new Map(); let id = 0;
  await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = reject; });
  ws.onmessage = e => { const m = JSON.parse(e.data); if (pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } };
  const send = (method, params = {}) => new Promise(r => { pending.set(++id, r); ws.send(JSON.stringify({id, method, params})); });
  const evaluate = async expression => (await send('Runtime.evaluate', {expression, returnByValue: true})).result?.result?.value;
  await send('Page.navigate', {url: `http://127.0.0.1:${port}/`});
  const started = Date.now();
  for (;;) {
    await sleep(500);
    const state = await evaluate('window.__site ? JSON.stringify(window.__site) : null');
    const s = state && JSON.parse(state);
    if (s?.error) throw Error(s.error);
    if (s?.done) { console.log(`rendered ${s.count} clips to ${out}`); break; }
    if (Date.now() - started > 30 * 60e3) throw Error('timed out');
  }
  ws.close();
  done(0);
} catch (e) {
  console.error(e.message || e);
  done(1);
}
