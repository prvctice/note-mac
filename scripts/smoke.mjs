#!/usr/bin/env node
/* Headless scene smoke + visual baseline for NOTE. No dependencies (Node 22 global WebSocket + fetch).

   node scripts/smoke.mjs --label baseline-live          every scene x every look, desktop 1440x900
   node scripts/smoke.mjs --label mine --scenes pool,ink  only some scenes (ids or aliases)
   node scripts/smoke.mjs --label quick --looks first     only each scene's default look
   node scripts/smoke.mjs --label phone --mobile          390x844 @3x, touch emulation, mobile UA
   node scripts/smoke.mjs --label prod --url https://example.com/   test a running site instead of serving
   node scripts/smoke.mjs --compare baseline-live mine    side-by-side gallery + coarse difference metric

   Options: --port 8711 (static server; CDP uses port+1000) --cdp <port> --idle 5 --stress 5 --notes 50
   --settle 3 (seconds) --no-cycle (skip the context-count cycle) --headful (offscreen window, still muted)
   --no-seed (keep the real Math.random) --chrome <path>.

   SILENCE: Chrome always runs with --mute-audio and the page always gets ?mute=1 (master gain 0); the
   harness also calls __vizi.setMuted(true). Notes are played with the __vizi.noteOn/noteOff test hooks.

   Per scene/look: fresh profile storage, load index.html?mute=1&scene=<id>, wait for ready, apply the look
   with __vizi.applySceneSettings (the scene-catalog.js contract), settle, measure rAF frame intervals over
   --idle s, screenshot, then play --notes notes over --stress s while measuring again, screenshot midway.
   Then one page cycles every scene with the scene shell's step and counts canvases and live WebGL contexts.
   Output: artifacts/smoke/<label>/{report.json,gallery.html,*.png}. Math.random is seeded per page so
   random choices (e.g. Signal's first shot) repeat between runs; animation still makes frames differ, so
   --compare is a red-flag detector, not a gate. */
import {spawn, execFileSync} from 'node:child_process';
import {createServer} from 'node:http';
import {createReadStream, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync} from 'node:fs';
import {dirname, extname, join, normalize, relative, sep} from 'node:path';
import {fileURLToPath} from 'node:url';
import {inflateSync} from 'node:zlib';
import vm from 'node:vm';
import {chromeProfile} from '../tests/lib/chrome-profile.mjs';
import {testChrome} from '../tests/lib/test-chrome.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const SMOKE = join(ROOT, 'artifacts', 'smoke');
// What is served: this checkout, or --root <dir> (another build, e.g. scripts/verify-same.mjs's export of a commit).
let SERVE = ROOT;
const sleep = ms => new Promise(r => setTimeout(r, ms));
// Known, harmless noise: kept in report.json under `expected`, left out of error counts.
const EXPECTED = [];
// Scenes whose frames legitimately differ run to run (baseline-live vs a repeat of itself): flags are shown, not counted.
const VOLATILE = {signal: 'live footage plays on, hard chords cut shots and glitch strobes follow note timing; repeat runs differ by up to 0.4'};
const expectedWhy = e => EXPECTED.find(([re]) => re.test(e.url || ''))?.[1];

// ---------- options
const argv = process.argv.slice(2), opt = {port: 8711, cdp: 0, idle: 5, stress: 5, notes: 50, settle: 3, looks: 'all', scenes: null,
  mobile: false, cycle: true, headful: false, seed: true, url: null, label: null, compare: null,
  chrome: testChrome(), flagMad: 0.06, flagShift: 0.04};
for (let i = 0; i < argv.length; i++) {
  const a = argv[i], v = () => argv[++i];
  if (a === '--compare') opt.compare = [v(), v()];
  else if (a === '--label') opt.label = v();
  else if (a === '--url') opt.url = v();
  else if (a === '--root') SERVE = v().replace(/\/$/, '');
  else if (a === '--scenes') opt.scenes = v().split(',').filter(Boolean);
  else if (a === '--looks') opt.looks = v();
  else if (a === '--mobile') opt.mobile = true;
  else if (a === '--no-cycle') opt.cycle = false;
  else if (a === '--headful') opt.headful = true;
  else if (a === '--no-seed') opt.seed = false;
  else if (a === '--chrome') opt.chrome = v();
  else if (a === '--flag-mad') opt.flagMad = Number(v());
  else if (a === '--flag-shift') opt.flagShift = Number(v());
  else if (['--port', '--cdp', '--idle', '--stress', '--notes', '--settle'].includes(a)) opt[a.slice(2)] = Number(v());
  else { console.error(`unknown option ${a}; see the header of scripts/smoke.mjs`); process.exit(2); }
}
opt.cdp = opt.cdp || opt.port + 1000;

// ---------- PNG decode + image metrics (8-bit, non-interlaced, as Chrome writes them)
function decodePNG(buf) {
  let p = 8, w, h, ct, idat = [];
  while (p < buf.length) {
    const len = buf.readUInt32BE(p), type = buf.toString('ascii', p + 4, p + 8), d = buf.subarray(p + 8, p + 8 + len);
    if (type === 'IHDR') { w = d.readUInt32BE(0); h = d.readUInt32BE(4); ct = d[9]; if (d[8] !== 8 || d[12]) throw Error('unsupported PNG'); }
    else if (type === 'IDAT') idat.push(d); else if (type === 'IEND') break;
    p += 12 + len;
  }
  const ch = {0: 1, 2: 3, 4: 2, 6: 4}[ct], raw = inflateSync(Buffer.concat(idat)), stride = w * ch, out = Buffer.alloc(h * stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)], src = y * (stride + 1) + 1, o = y * stride;
    for (let x = 0; x < stride; x++) {
      const a = x >= ch ? out[o + x - ch] : 0, b = y ? out[o - stride + x] : 0, c = x >= ch && y ? out[o - stride + x - ch] : 0;
      let r = raw[src + x];
      if (f === 1) r += a; else if (f === 2) r += b; else if (f === 3) r += (a + b) >> 1;
      else if (f === 4) { const pp = a + b - c, pa = Math.abs(pp - a), pb = Math.abs(pp - b), pc = Math.abs(pp - c); r += pa <= pb && pa <= pc ? a : pb <= pc ? b : c; }
      out[o + x] = r & 255;
    }
  }
  return {w, h, ch, data: out};
}
// Box-downscale to `tw` columns; returns normalised RGB planes.
function thumb(file, tw = 96) {
  const img = decodePNG(readFileSync(file)), th = Math.max(1, Math.round(img.h * tw / img.w));
  const r = new Float64Array(tw * th), g = new Float64Array(tw * th), b = new Float64Array(tw * th), n = new Float64Array(tw * th);
  for (let y = 0; y < img.h; y++) for (let x = 0; x < img.w; x++) {
    const i = Math.min(th - 1, (y * th / img.h) | 0) * tw + Math.min(tw - 1, (x * tw / img.w) | 0), o = (y * img.w + x) * img.ch;
    if (img.ch >= 3) { r[i] += img.data[o]; g[i] += img.data[o + 1]; b[i] += img.data[o + 2]; } else { r[i] += img.data[o]; g[i] += img.data[o]; b[i] += img.data[o]; }
    n[i]++;
  }
  for (let i = 0; i < n.length; i++) { r[i] /= n[i] * 255; g[i] /= n[i] * 255; b[i] /= n[i] * 255; }
  return {tw, th, r, g, b};
}
const luma = (t, i) => 0.2126 * t.r[i] + 0.7152 * t.g[i] + 0.0722 * t.b[i];
const mean = a => a.reduce((s, v) => s + v, 0) / (a.length || 1);
function imageStats(file) {
  const t = thumb(file), L = Array.from(t.r, (_, i) => luma(t, i)), m = mean(L), sd = Math.sqrt(mean(L.map(v => (v - m) ** 2)));
  return {meanLuma: +m.toFixed(4), stdLuma: +sd.toFixed(4), meanRGB: [mean(t.r), mean(t.g), mean(t.b)].map(v => +v.toFixed(4)), blank: sd < 0.01};
}
function diff(fa, fb) {
  const a = thumb(fa), b = thumb(fb);
  if (a.tw !== b.tw || a.th !== b.th) return {error: 'size mismatch'};
  let mad = 0; for (let i = 0; i < a.r.length; i++) mad += Math.abs(luma(a, i) - luma(b, i));
  const ma = [mean(a.r), mean(a.g), mean(a.b)], mb = [mean(b.r), mean(b.g), mean(b.b)];
  const shift = Math.hypot(ma[0] - mb[0], ma[1] - mb[1], ma[2] - mb[2]);
  return {mad: +(mad / a.r.length).toFixed(4), colourShift: +shift.toFixed(4), lumaShift: +(mean(Array.from(a.r, (_, i) => luma(a, i))) - mean(Array.from(b.r, (_, i) => luma(b, i)))).toFixed(4)};
}

// ---------- shared HTML bits
const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'})[c]);
const CSS = `:root{color-scheme:dark}body{margin:0;padding:16px;background:#0b0b0c;color:#ddd;font:14px/1.4 "Helvetica Neue",Helvetica,Arial,sans-serif}
h1{font-size:18px;font-weight:500;margin:0 0 4px}p{margin:0 0 12px;color:#999}table{border-collapse:collapse;width:100%}
td,th{padding:6px;vertical-align:top;text-align:left;border-top:1px solid #222;font-weight:400}th{color:#888;font-size:12px}
img{width:100%;display:block;background:#000}td.m{font-size:12px;color:#aaa;width:260px}.bad{color:#ff7a6b}.warn{color:#e8c46a}.ok{color:#8fd18f}
a{color:inherit}`;

// ---------- compare mode
if (opt.compare) {
  const [A, B] = opt.compare, ra = JSON.parse(readFileSync(join(SMOKE, A, 'report.json'), 'utf8')), rb = JSON.parse(readFileSync(join(SMOKE, B, 'report.json'), 'utf8'));
  const key = r => `${r.scene}-${r.look}`, byB = new Map(rb.results.map(r => [key(r), r]));
  const rows = [], out = join(SMOKE, `compare-${A}-vs-${B}`);
  mkdirSync(out, {recursive: true});
  for (const r of ra.results) {
    const s = byB.get(key(r));
    for (const phase of ['idle', 'stress']) {
      const fa = r.shots?.[phase] && join(SMOKE, A, r.shots[phase]), fb = s?.shots?.[phase] && join(SMOKE, B, s.shots[phase]);
      const d = fa && fb && existsSync(fa) && existsSync(fb) ? diff(fa, fb) : {error: s ? 'missing image' : `missing in ${B}`};
      const flag = !!(d.error || d.mad > opt.flagMad || d.colourShift > opt.flagShift), volatile = flag && !d.error && !!VOLATILE[r.scene];
      rows.push({scene: r.scene, look: r.look, phase, ...d, flag: flag && !volatile, volatile, a: fa && relative(out, fa), b: fb && relative(out, fb),
        frameA: r[phase]?.median, frameB: s?.[phase]?.median, p95A: r[phase]?.p95, p95B: s?.[phase]?.p95, errA: r.errors?.length ?? 0, errB: s?.errors?.length ?? 0});
    }
  }
  const ctxA = ra.cycle?.end?.webglLive, ctxB = rb.cycle?.end?.webglLive;
  writeFileSync(join(out, 'compare.json'), JSON.stringify({a: A, b: B, thresholds: {mad: opt.flagMad, colourShift: opt.flagShift}, contextsAfterCycle: {a: ctxA, b: ctxB}, rows}, null, 1));
  const f = v => v == null ? '–' : v.toFixed ? v.toFixed(1) : v;
  writeFileSync(join(out, 'index.html'), `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Smoke compare</title><style>${CSS}</style></head><body>
<h1>${esc(A)} vs ${esc(B)}</h1><p>Mean abs luma diff on 96 px thumbnails (flag &gt; ${opt.flagMad}) and mean colour shift (flag &gt; ${opt.flagShift}). Animation means frames never match exactly; red rows deserve a look, not a verdict. Live WebGL contexts after a full scene cycle: ${esc(ctxA)} → ${esc(ctxB)}.</p>
<table><tr><th>${esc(A)}</th><th>${esc(B)}</th><th>metrics</th></tr>${rows.map(r => `<tr><td>${r.a ? `<a href="${esc(r.a)}"><img loading="lazy" src="${esc(r.a)}"></a>` : ''}</td><td>${r.b ? `<a href="${esc(r.b)}"><img loading="lazy" src="${esc(r.b)}"></a>` : ''}</td>
<td class="m"><b>${esc(r.scene)} · ${esc(r.look)} · ${r.phase}</b><br><span class="${r.flag ? 'bad' : r.volatile ? 'warn' : 'ok'}">${r.error ? esc(r.error) : `diff ${r.mad} · colour ${r.colourShift} · luma ${r.lumaShift}`}${r.volatile ? ' · volatile scene' : ''}</span><br>frame median ${f(r.frameA)} → ${f(r.frameB)} ms<br>p95 ${f(r.p95A)} → ${f(r.p95B)} ms<br>errors ${r.errA} → ${r.errB}</td></tr>`).join('\n')}</table></body></html>`);
  const flagged = rows.filter(r => r.flag);
  for (const r of rows) console.log(`${(r.flag ? 'FLAG' : r.volatile ? 'vol' : 'ok').padEnd(4)} ${`${r.scene}-${r.look}-${r.phase}`.padEnd(34)} ${r.error || `diff ${r.mad.toFixed(3)}  colour ${r.colourShift.toFixed(3)}`}`);
  console.log(`\n${flagged.length}/${rows.length} flagged (${rows.filter(r => r.volatile).length} more on volatile scenes: ${Object.keys(VOLATILE).join(', ')}) · contexts after cycle ${ctxA} → ${ctxB}\n${join(out, 'index.html')}`);
  process.exit(0);
}

// ---------- static server with Range support (Signal seeks its footage)
const MIME = {'.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json',
  '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.svg': 'image/svg+xml', '.webp': 'image/webp', '.mp4': 'video/mp4', '.m4a': 'audio/mp4',
  '.mp3': 'audio/mpeg', '.wav': 'audio/wav', '.ogg': 'audio/ogg', '.glb': 'model/gltf-binary', '.gltf': 'model/gltf+json', '.woff2': 'font/woff2',
  '.ttf': 'font/ttf', '.bin': 'application/octet-stream', '.ktx2': 'image/ktx2', '.hdr': 'application/octet-stream', '.txt': 'text/plain', '.wasm': 'application/wasm'};
function serve(port) {
  const server = createServer((req, res) => {
    let path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    if (path.endsWith('/')) path += 'index.html';
    const file = normalize(join(SERVE, path));
    if (!file.startsWith(SERVE + sep) && file !== SERVE) { res.writeHead(403).end(); return; }
    let st; try { st = statSync(file); } catch { res.writeHead(404).end('not found'); return; }
    if (!st.isFile()) { res.writeHead(404).end(); return; }
    const head = {'Content-Type': MIME[extname(file).toLowerCase()] || 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Cache-Control': 'no-cache', 'Last-Modified': st.mtime.toUTCString()};
    if (req.headers['if-modified-since'] && new Date(req.headers['if-modified-since']) >= new Date(st.mtime.toUTCString())) { res.writeHead(304, head).end(); return; }
    const m = /bytes=(\d*)-(\d*)/.exec(req.headers.range || '');
    if (m) {
      let start = m[1] ? +m[1] : st.size - +m[2], end = m[1] && m[2] ? +m[2] : st.size - 1;
      if (start >= st.size || start > end) { res.writeHead(416, {'Content-Range': `bytes */${st.size}`}).end(); return; }
      end = Math.min(end, st.size - 1);
      res.writeHead(206, {...head, 'Content-Range': `bytes ${start}-${end}/${st.size}`, 'Content-Length': end - start + 1});
      createReadStream(file, {start, end}).pipe(res);
    } else { res.writeHead(200, {...head, 'Content-Length': st.size}); req.method === 'HEAD' ? res.end() : createReadStream(file).pipe(res); }
  });
  return new Promise((ok, fail) => { server.on('error', fail); server.listen(port, '127.0.0.1', () => ok(server)); });
}

// ---------- CDP
function cdp(ws) {
  let id = 0; const pending = new Map(), listeners = [];
  ws.onmessage = e => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) { const [ok, fail] = pending.get(m.id); pending.delete(m.id); m.error ? fail(Error(m.error.message)) : ok(m.result); }
    else if (m.method) for (const l of [...listeners]) l(m);
  };
  const send = (method, params = {}) => new Promise((ok, fail) => { const i = ++id; pending.set(i, [ok, fail]); ws.send(JSON.stringify({id: i, method, params})); });
  const on = fn => { listeners.push(fn); return () => listeners.splice(listeners.indexOf(fn), 1); };
  const once = (method, ms = 60000) => new Promise((ok, fail) => { const t = setTimeout(() => { off(); fail(Error('timeout waiting for ' + method)); }, ms); const off = on(m => { if (m.method === method) { clearTimeout(t); off(); ok(m.params); } }); });
  return {send, on, once};
}

// Injected before any page script: context tracking, seeded Math.random, rAF timing and the note stress.
const INIT = seed => `(() => {
  ${seed ? `let s = ${seed} >>> 0; Math.random = () => { s = (s + 0x6D2B79F5) >>> 0; let t = s; t = Math.imul(t ^ t >>> 15, t | 1); t ^= t + Math.imul(t ^ t >>> 7, t | 61); return ((t ^ t >>> 14) >>> 0) / 4294967296; };` : ''}
  const list = [];
  const wrap = (proto, kind) => { const orig = proto.getContext; proto.getContext = function (type, ...a) { const c = orig.call(this, type, ...a);
    if (c) { const seen = this.__smokeSeen || (this.__smokeSeen = new Set()); if (!seen.has(type)) { seen.add(type); list.push({type, kind, id: this.id || '', ref: new WeakRef(c), cref: new WeakRef(this)}); } } return c; }; };
  wrap(HTMLCanvasElement.prototype, 'canvas'); if (self.OffscreenCanvas) wrap(OffscreenCanvas.prototype, 'offscreen');
  const q = (a, p) => { const s = [...a].sort((x, y) => x - y); return s.length ? s[Math.min(s.length - 1, Math.floor(p * s.length))] : 0; };
  window.__smoke = {
    count() {
      const gl = list.filter(e => /webgl/.test(e.type)), state = e => { const c = e.ref.deref(); return !c ? 'collected' : c.isContextLost() ? 'lost' : 'live'; };
      const canvases = [...document.querySelectorAll('canvas')], vis = c => c.width > 0 && c.getBoundingClientRect().width > 0 && c.checkVisibility({opacityProperty: true, visibilityProperty: true});
      return {webglCreated: gl.length, webglLive: gl.filter(e => state(e) === 'live').length, webglLost: gl.filter(e => state(e) === 'lost').length,
        webglCollected: gl.filter(e => state(e) === 'collected').length, ctx2dCreated: list.filter(e => e.type === '2d').length,
        canvasesInDom: canvases.length, canvasesVisible: canvases.filter(vis).length,
        live: gl.filter(e => state(e) === 'live').map(e => { const c = e.cref.deref(); return {type: e.type, kind: e.kind, id: e.id, cls: c?.className || '', inDom: !!c?.isConnected, visible: !!c?.isConnected && c.tagName === 'CANVAS' && vis(c), size: c ? c.width + 'x' + c.height : ''}; })};
    },
    measure(ms) { return new Promise(done => { const d = []; let last = 0, t0 = 0, long = 0, po;
      try { po = new PerformanceObserver(l => long += l.getEntries().length); po.observe({type: 'longtask'}); } catch (_) {}
      const f = t => { if (!t0) t0 = last = t; else { d.push(t - last); last = t; } if (t - t0 < ms) requestAnimationFrame(f); else { po?.disconnect();
        done({frames: d.length, fps: +(d.length / ((t - t0) / 1000)).toFixed(1), median: +q(d, .5).toFixed(2), p95: +q(d, .95).toFixed(2), p99: +q(d, .99).toFixed(2), max: +Math.max(0, ...d).toFixed(1), over33: d.filter(v => v > 33.4).length, longTasks: long}); } };
      requestAnimationFrame(f); }); },
    stress(count, ms) { const v = window.__vizi, played = [];
      for (let i = 0; i < count; i++) { const m = 48 + (i * 7) % 37, vel = 0.45 + ((i * 13) % 10) / 20, at = i * ms / count, hold = 220 + (i % 4) * 160;
        setTimeout(() => { v.noteOn(m, vel); played.push(m); }, at); setTimeout(() => v.noteOff(m), Math.min(ms - 50, at + hold)); }
      return new Promise(done => setTimeout(() => { v.releaseAllNotes(); done(played.length); }, ms + 20)); }
  };
})();`;

async function main() {
  const label = opt.label || `run-${new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19)}`, out = join(SMOKE, label);
  mkdirSync(out, {recursive: true});
  const git = (...a) => { try { return execFileSync('git', a, {cwd: SERVE, encoding: 'utf8'}).trim(); } catch { return null; } };
  let server = null, base = opt.url;
  if (!base) { server = await serve(opt.port); base = `http://127.0.0.1:${opt.port}/`; }
  base = base.replace(/\/?$/, '/');
  const catalogCtx = {}; catalogCtx.globalThis = catalogCtx;
  vm.runInNewContext(await (await fetch(new URL('src/core/scene-catalog.js', base))).text(), catalogCtx);
  const catalog = catalogCtx.NoteScenes.list;
  const wanted = opt.scenes ? opt.scenes.map(s => catalogCtx.NoteScenes.resolve(s)?.id || s) : catalog.map(s => s.id);
  const plan = [];
  for (const s of catalog) if (wanted.includes(s.id)) {
    const looks = s.looks.length ? s.looks : [{id: 'default', name: 'Default', values: null}];
    for (const l of opt.looks === 'first' ? looks.slice(0, 1) : looks) plan.push({scene: s.id, sceneName: s.name, look: l.id, lookName: l.name, values: l.values});
  }
  const footageDir = join(SERVE, 'scenes/signal/assets'), footage = !opt.url && existsSync(footageDir)
    ? readdirSync(footageDir, {recursive: true}).filter(f => /\.mp4$/.test(f) && !/(^|\/)\._/.test(f)).length : null;

  // ---- Chrome
  // The profile is removed when the run ends, however it ends (tests/lib/chrome-profile.mjs).
  const temp = chromeProfile('note-smoke-'), profile = temp.dir;
  const flags = [opt.headful ? '--window-position=-3000,0' : '--headless=new', '--disable-features=MacAppCodeSignClone', '--mute-audio', `--remote-debugging-port=${opt.cdp}`, `--user-data-dir=${profile}`,
    '--no-first-run', '--no-default-browser-check', '--autoplay-policy=no-user-gesture-required', '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--hide-scrollbars', `--window-size=${opt.mobile ? '390,844' : '1440,900'}`, 'about:blank'];
  const chrome = temp.own(spawn(opt.chrome, flags, {stdio: 'ignore'}));
  const cleanup = () => { temp.remove(); server?.close(); };
  process.on('SIGINT', () => { cleanup(); process.exit(130); });
  let wsUrl;
  for (let i = 0; i < 100 && !wsUrl; i++) { try { wsUrl = (await (await fetch(`http://127.0.0.1:${opt.cdp}/json/list`)).json()).find(t => t.type === 'page')?.webSocketDebuggerUrl; } catch (_) {} if (!wsUrl) await sleep(150); }
  if (!wsUrl) throw Error('Chrome did not expose a page on CDP port ' + opt.cdp);
  const ws = new WebSocket(wsUrl); await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = fail; });
  const {send, on, once} = cdp(ws);
  for (const d of ['Page', 'Runtime', 'Log', 'Network', 'Performance']) await send(d + '.enable');
  // Main-thread cost per frame: rAF intervals sit at vsync on a fast machine, task time does not.
  const metrics = async () => Object.fromEntries((await send('Performance.getMetrics')).metrics.map(m => [m.name, m.value]));
  const cost = (a, b, x) => Object.assign(x, {taskMsPerFrame: +((b.TaskDuration - a.TaskDuration) * 1000 / (x.frames || 1)).toFixed(2), scriptMsPerFrame: +((b.ScriptDuration - a.ScriptDuration) * 1000 / (x.frames || 1)).toFixed(2), jsHeapMB: +(b.JSHeapUsedSize / 1048576).toFixed(1)});
  const [W, H] = opt.mobile ? [390, 844] : [1440, 900];
  await send('Emulation.setDeviceMetricsOverride', {width: W, height: H, deviceScaleFactor: opt.mobile ? 3 : 1, mobile: opt.mobile});
  if (opt.mobile) {
    await send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 5});
    await send('Emulation.setUserAgentOverride', {userAgent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36'});
  }
  await send('Emulation.setFocusEmulationEnabled', {enabled: true});
  let initId = null;
  const eval_ = async (expression, awaitPromise = false) => { const r = await send('Runtime.evaluate', {expression, awaitPromise, returnByValue: true});
    if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
  const version = (await send('Browser.getVersion')).product;

  // Console / exception / network capture into the current bucket.
  let bucket = []; const urls = new Map();
  on(m => {
    const p = m.params, push = e => bucket.push(e);
    if (m.method === 'Runtime.consoleAPICalled' && (p.type === 'error' || p.type === 'warning' || p.type === 'assert'))
      push({kind: p.type === 'warning' ? 'warning' : 'error', source: 'console', text: p.args.map(a => a.value ?? a.description ?? a.type).join(' ').slice(0, 500), url: p.stackTrace?.callFrames?.[0]?.url});
    else if (m.method === 'Runtime.exceptionThrown') push({kind: 'error', source: 'exception', text: (p.exceptionDetails.exception?.description || p.exceptionDetails.text).slice(0, 500), url: p.exceptionDetails.url});
    else if (m.method === 'Log.entryAdded' && (p.entry.level === 'error' || p.entry.level === 'warning')) push({kind: p.entry.level === 'warning' ? 'warning' : 'error', source: 'log:' + p.entry.source, text: p.entry.text.slice(0, 500), url: p.entry.url});
    else if (m.method === 'Network.responseReceived' && p.response.status >= 400) push({kind: 'error', source: 'network', text: `HTTP ${p.response.status}`, url: p.response.url});
    else if (m.method === 'Network.requestWillBeSent') urls.set(p.requestId, p.request.url);
    else if (m.method === 'Network.loadingFailed' && !p.canceled && p.errorText !== 'net::ERR_ABORTED') push({kind: 'error', source: 'network', text: p.errorText, url: urls.get(p.requestId)});
  });

  async function freshLoad(sceneId) {
    if (initId) await send('Page.removeScriptToEvaluateOnNewDocument', {identifier: initId});
    initId = (await send('Page.addScriptToEvaluateOnNewDocument', {source: INIT(opt.seed ? 0x5eed : 0)})).identifier;
    await send('Page.navigate', {url: 'about:blank'}); await sleep(100);
    const origin = new URL(base).origin;
    await send('Storage.clearDataForOrigin', {origin, storageTypes: 'local_storage,indexeddb,cookies,service_workers,cache_storage'}).catch(() => {});
    bucket = [];
    const t0 = Date.now(), loaded = once('Page.loadEventFired', 60000);
    await send('Page.navigate', {url: new URL(`index.html?mute=1&test&scene=${sceneId}`, base).href});
    await loaded.catch(e => bucket.push({kind: 'error', source: 'harness', text: e.message}));
    return waitReady(sceneId, t0);
  }
  // Ready: the host is up, the intro has lifted, the world is ours, and any canvas that reports readiness says so.
  async function waitReady(sceneId, t0, limit = 45000) {
    const probe = `(() => { const v = window.__vizi; if (!v) return 'no host'; if (!v.inputReady) return 'input';
      if (document.documentElement.classList.contains('note-loading')) return 'intro'; if (v.sceneWorld !== ${JSON.stringify(sceneId)}) return 'world ' + v.sceneWorld;
      const c = [...document.querySelectorAll('canvas[data-ready], canvas[data-error]')].find(c => c.dataset.ready !== 'true' && !c.dataset.error); if (c) return 'canvas ' + (c.id || c.className);
      const lost = [...document.querySelectorAll('canvas')].filter(c => c.dataset.error).map(c => c.dataset.error); return lost.length ? 'error:' + lost.join('; ') : 'ready'; })()`;
    let state = '';
    while (Date.now() - t0 < limit) { state = await eval_(probe).catch(e => 'eval ' + e.message); if (state === 'ready' || state.startsWith('error:')) break; await sleep(200); }
    return {ms: Date.now() - t0, state, timedOut: state !== 'ready' && !state.startsWith('error:')};
  }
  const shot = async name => { const r = await send('Page.captureScreenshot', {format: 'png', captureBeyondViewport: false}); writeFileSync(join(out, name), Buffer.from(r.data, 'base64')); return name; };
  const gc = () => send('HeapProfiler.collectGarbage').catch(() => {});

  const renderer = await eval_(`(() => { const g = document.createElement('canvas').getContext('webgl2'); if (!g) return null; const e = g.getExtension('WEBGL_debug_renderer_info'); const r = e ? g.getParameter(e.UNMASKED_RENDERER_WEBGL) : g.getParameter(g.RENDERER); g.getExtension('WEBGL_lose_context')?.loseContext(); return r; })()`);
  const report = {label, date: new Date().toISOString(), commit: git('rev-parse', '--short', 'HEAD'), branch: git('rev-parse', '--abbrev-ref', 'HEAD'),
    dirty: opt.url ? null : !!git('status', '--porcelain', '--untracked-files=no'), url: base, served: !opt.url, chrome: version, renderer, flags: flags.slice(0, -1),
    viewport: {width: W, height: H, dpr: opt.mobile ? 3 : 1, mobile: opt.mobile}, timing: {settle: opt.settle, idle: opt.idle, stress: opt.stress, notes: opt.notes},
    seededRandom: opt.seed, signalFootageFiles: footage, results: [], cycle: null};
  console.log(`smoke ${label}: ${plan.length} scene/looks on ${base} · ${renderer}`);
  if (footage === 0) console.log('Signal footage missing (scenes/signal/assets/*.mp4); Signal will be marked "footage missing".');

  for (const item of plan) {
    const t = Date.now(), name = `${item.scene}-${item.look}`, r = {...item, values: undefined};
    try {
      r.ready = await freshLoad(item.scene);
      await eval_('window.__vizi.setMuted(true), window.__vizi.muted').then(m => r.muted = m);
      if (item.values) {
        r.lookApplied = await eval_(`(() => { const v = window.__vizi, id = ${JSON.stringify(item.scene)}; v.applySceneSettings(id, Object.assign({}, v.getSceneSettings(id), ${JSON.stringify(item.values)}));
          return window.NoteScenes.lookFor(id, v.getSceneSettings(id)); })()`);
      }
      await sleep(opt.settle * 1000);
      let m0 = await metrics();
      r.idle = await eval_(`__smoke.measure(${opt.idle * 1000})`, true); cost(m0, await metrics(), r.idle);
      r.shots = {idle: await shot(`${name}-idle.png`)};
      m0 = await metrics();
      const stress = eval_(`Promise.all([__smoke.measure(${opt.stress * 1000}), __smoke.stress(${opt.notes}, ${opt.stress * 1000})])`, true);
      await sleep(opt.stress * 500); r.shots.stress = await shot(`${name}-stress.png`);
      [r.stress, r.notesPlayed] = await stress; cost(m0, await metrics(), r.stress);
      await gc(); r.gl = await eval_('__smoke.count()');
      r.glOk = r.gl.live.some(c => c.visible);
      r.image = {idle: imageStats(join(out, r.shots.idle)), stress: imageStats(join(out, r.shots.stress))};
    } catch (e) { r.harnessError = e.message; }
    [r.errors, r.warnings, r.expected] = split(bucket);
    if (item.scene === 'signal' && footage === 0) r.footageMissing = true;
    report.results.push(r);
    const f = x => x ? `${x.median}/${x.p95} (cpu ${x.taskMsPerFrame})` : '–';
    console.log(`${name.padEnd(28)} ready ${String(r.ready?.ms ?? '–').padStart(5)}ms ${r.ready?.state !== 'ready' ? '(' + r.ready?.state + ') ' : ''}idle ${f(r.idle)} stress ${f(r.stress)} ms · gl ${r.gl?.webglLive ?? '–'} live${r.glOk ? '' : ' (NO VISIBLE GL)'} · ${r.errors.length} err ${r.warnings.length} warn${r.image?.idle.blank ? ' · BLANK' : ''}${r.harnessError ? ' · HARNESS ' + r.harnessError : ''} · ${((Date.now() - t) / 1000).toFixed(0)}s`);
  }

  // ---- context baseline: one page, every scene via the scene shell's step, back to the start.
  if (opt.cycle) {
    const first = catalog[0].id, steps = [];
    const ready = await freshLoad(first);
    await sleep(1500); await gc();
    const start = await eval_('__smoke.count()');
    let world = first;
    for (let i = 0; i < catalog.length; i++) {
      // No computer key changes the scene any more (the keys are the instrument's): the shell's own step, as the tray does.
      if (!await eval_('window.__vizi.shell.step(1)')) throw Error('the scene shell would not step');
      world = catalogCtx.NoteScenes.step(world, 1).id;
      const r = await waitReady(world, Date.now(), 30000);
      await sleep(2500); await gc();
      const c = await eval_('__smoke.count()');
      steps.push({world, ready: r.state, ms: r.ms, webglLive: c.webglLive, webglCreated: c.webglCreated, webglLost: c.webglLost, canvasesInDom: c.canvasesInDom, canvasesVisible: c.canvasesVisible});
      console.log(`cycle → ${world.padEnd(14)} ${r.state.padEnd(6)} live GL ${c.webglLive} (created ${c.webglCreated}, lost ${c.webglLost}) canvases ${c.canvasesInDom} (${c.canvasesVisible} visible)`);
    }
    await sleep(1000); await gc();
    const end = await eval_('__smoke.count()');
    const [errors, warnings, expected] = split(bucket);
    report.cycle = {start: {...start, live: undefined}, startReady: ready.state, steps, end, errors, warnings, expected};
    console.log(`after full cycle: ${end.webglLive} live WebGL contexts (${end.webglCreated} created, ${end.webglLost} lost), ${end.canvasesInDom} canvases in DOM`);
  }

  writeFileSync(join(out, 'report.json'), JSON.stringify(report, null, 1));
  writeFileSync(join(out, 'gallery.html'), gallery(report));
  ws.close(); cleanup();
  await sleep(300);
  try { execFileSync('rm', ['-rf', profile]); } catch (_) {}
  const bad = report.results.filter(r => r.harnessError || r.ready?.timedOut || !r.glOk);
  console.log(`\n${report.results.length} scene/looks · ${bad.length} problems · ${report.results.reduce((n, r) => n + r.errors.length, 0)} console/network errors\n${join(out, 'gallery.html')}`);
}

function split(list) {
  const expected = list.filter(expectedWhy).map(e => ({...e, why: expectedWhy(e)})), rest = list.filter(e => !expectedWhy(e));
  return [rest.filter(e => e.kind === 'error'), rest.filter(e => e.kind === 'warning'), expected];
}
function gallery(r) {
  const f = x => x ? `${x.median} / ${x.p95} ms · cpu ${x.taskMsPerFrame} ms/frame` : '–';
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Smoke ${esc(r.label)}</title><style>${CSS}</style></head><body>
<h1>Smoke · ${esc(r.label)}</h1><p>${esc(r.commit)} on ${esc(r.branch)}${r.dirty ? ' (dirty)' : ''} · ${esc(r.date)} · ${r.viewport.width}x${r.viewport.height}@${r.viewport.dpr} · ${esc(r.renderer)} · ${esc(r.chrome)}${r.cycle ? ` · after a full scene cycle: ${r.cycle.end.webglLive} live WebGL contexts, ${r.cycle.end.canvasesInDom} canvases` : ''}</p>
<table><tr><th>idle</th><th>stress</th><th>scene</th></tr>${r.results.map(x => `<tr><td>${x.shots?.idle ? `<a href="${esc(x.shots.idle)}"><img loading="lazy" src="${esc(x.shots.idle)}"></a>` : ''}</td><td>${x.shots?.stress ? `<a href="${esc(x.shots.stress)}"><img loading="lazy" src="${esc(x.shots.stress)}"></a>` : ''}</td>
<td class="m"><b>${esc(x.sceneName)} · ${esc(x.lookName)}</b><br>ready ${x.ready?.ms ?? '–'} ms ${x.ready?.state === 'ready' ? '' : `<span class="bad">${esc(x.ready?.state)}</span>`}<br>idle ${f(x.idle)}<br>stress ${f(x.stress)}<br>
<span class="${x.glOk ? 'ok' : 'bad'}">WebGL ${x.gl?.webglLive ?? '–'} live${x.glOk ? '' : ', none visible'}</span><br><span class="${x.errors.length ? 'bad' : 'ok'}">${x.errors.length} errors</span> · ${x.warnings.length} warnings
${x.errors.slice(0, 4).map(e => `<br><span class="bad">${esc(e.text.slice(0, 120))}</span>`).join('')}${x.footageMissing ? '<br><span class="bad">footage missing</span>' : ''}${x.harnessError ? `<br><span class="bad">${esc(x.harnessError)}</span>` : ''}</td></tr>`).join('\n')}</table></body></html>`;
}

main().catch(e => { console.error(e); process.exit(1); });
