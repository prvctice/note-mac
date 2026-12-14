#!/usr/bin/env node
/* UI pixel harness for NOTE: every interface surface, scenes hidden, compared at zero tolerance. No dependencies.

   node scripts/ui-shots.mjs --label ui-before            all surfaces at every viewport (VIEWPORTS, below)
   node scripts/ui-shots.mjs --label quick --viewports 1440 --surfaces rest,sound
   node scripts/ui-shots.mjs --compare ui-before ui-after   pixel diff (exit 1 on any differing pixel) + rect/a11y diffs

   Options: --port 8861 (static server; CDP uses port+1000) --chrome <path> --settle 400 (ms between stability checks)
   --root <dir> (serve another checkout, e.g. an export of the commit before a change, to capture its baseline)
   --base /note/ (serve a built release under its configured base path)
   --eval <js> (print a page expression after each surface opens, for debugging) --styles (also save every element's
   computed style; --compare then lists changed properties, to prove a CSS deletion dead).

   SILENCE: Chrome runs with --mute-audio, the page gets ?mute=1 and the harness calls __vizi.setMuted(true).
   Canvases are hidden (the scenes), pictures decode synchronously and transitions, animations and the caret are off, so
   what remains is the interface alone. Each viewport loads the app once per scene (Aquarium, then Constellation for
   its tray), opens every surface in a fixed order by clicking its real control, waits until two screenshots match,
   and closes it again with its own close control. Per surface it writes <vp>-<surface>.png, the rects of every
   rendered element (.rects.json) and the interactive accessibility nodes (.ax.json) to artifacts/ui-shots/<label>/. */
import {spawn, execFileSync} from 'node:child_process';
import {createServer} from 'node:http';
import {createReadStream, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync} from 'node:fs';
import {dirname, extname, join, normalize, relative, sep} from 'node:path';
import {fileURLToPath} from 'node:url';
import {crc32, deflateSync, inflateSync} from 'node:zlib';
import {chromeProfile} from '../tests/lib/chrome-profile.mjs';
import {testChrome} from '../tests/lib/test-chrome.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
let OUT = join(ROOT, 'artifacts', 'ui-shots');
let SERVE = ROOT;
const sleep = ms => new Promise(r => setTimeout(r, ms));
// The default run shoots every viewport here. 1000 is a width where only the Display's sound gives way (it comes back
// to the rail as a cap beside the Mixer's); 768 a tablet, where the Display takes its own row; 375 and 360 phones at
// 3x (360 at 3x prints the time code small so the scene keeps its place, as 320 does).
const VIEWPORTS = {
  1440: {width: 1440, height: 900, dpr: 1, mobile: false},
  1280: {width: 1280, height: 800, dpr: 1, mobile: false},
  1000: {width: 1000, height: 768, dpr: 1, mobile: false},
  800: {width: 800, height: 900, dpr: 1, mobile: false},
  768: {width: 768, height: 1024, dpr: 2, mobile: false},
  390: {width: 390, height: 844, dpr: 2, mobile: true},
  375: {width: 375, height: 812, dpr: 3, mobile: true},
  360: {width: 360, height: 780, dpr: 3, mobile: true},
  320: {width: 320, height: 640, dpr: 2, mobile: true},
};
// Each surface: the scene it needs, how to open it (page JS), and the reset that follows. Order matters: panels
// remember their last section, so every run walks the same path. `seed` runs on a cleared load, then the page is
// reloaded with that storage (a saved take); `page` loads another page instead of index.html (help.html); `mask` hides
// elements whose text follows the clock. The instrument choices come last on their page: the selection is saved.
const INSTRUMENTS = ['piano', 'rhodes', 'organ', 'lofi', 'waves', 'glass', 'wurlitzer', 'vibraphone', 'ice'];
// A loop of two tracks for the band (looper.load: always paused, no history).
const LOOP = `{version:2,length:16,layers:[{track:0,notes:[0,1,2,3,4,5,6,7].map(i=>({beat:i*2,duration:1.5,midi:60+[0,4,7,12,7,4,2,5][i],velocity:.5+i*.05}))},
  {track:1,notes:[0,1,2,3].map(i=>({beat:i*4,duration:3,midi:48+[0,5,7,3][i],velocity:.7}))}],muted:[false,false],soloed:[false,false],quantize:[0,0.25],instruments:[null,'organ']}`;
// A saved take: a Sound only take with a fixed date, so its row prints the same name and time on every run.
const TAKE = `(async () => { const t = {id:'ui-shot-take', createdAt:1761300000000, name:'', scene:'cloud', mode:'audio', containerLabel:'WebM', containerExt:'.webm',
  duration:12.4, bpm:100, media:new Blob([new Uint8Array(64)], {type:'audio/webm'}), pcm:null};
  await __vizi.library.saveTake(t); return true; })()`;
const SURFACES = [
  {id: 'rest', scene: 'cloud', open: ''}, // the first-run hint shows: storage is clear
  {id: 'sound', scene: 'cloud', open: `$('audio-toggle').click()`},
  // The Sampler lost its door with the Sound card (docs/ui-pass/PLAN.md stage 6; DIRECTION.md: not rebuilt): no state.
  {id: 'play-key', scene: 'cloud', open: `$('play-toggle').click(); tab('Key & tempo')`},
  {id: 'play-song', scene: 'cloud', open: `$('play-toggle').click(); tab('Song')`},
  {id: 'hud-play', scene: 'cloud', open: `$('hud').click()`},
  {id: 'library-setups', scene: 'cloud', open: `$('library-toggle').click(); tab('Setups')`},
  {id: 'library-recordings', scene: 'cloud', open: `$('library-toggle').click(); tab('Recordings')`},
  {id: 'devices', scene: 'cloud', open: `$('library-toggle').click(); [...document.querySelectorAll('.field-footer button')].find(b => b.textContent.startsWith('Audio & MIDI')).click()`},
  {id: 'devices-midi', scene: 'cloud', open: `$('library-toggle').click(); [...document.querySelectorAll('.field-footer button')].find(b => b.textContent.startsWith('Audio & MIDI')).click(); [...document.querySelectorAll('.device-tabs button')].at(-1).click()`},
  {id: 'mixer', scene: 'cloud', open: `$('mixer-toggle').click()`},
  {id: 'record', scene: 'cloud', open: `$('display-record').click()`},
  {id: 'tracks', scene: 'cloud', open: `$('tracks-toggle').click()`},
  {id: 'tracks-notes', scene: 'cloud', open: `window.__vizi.looper.load(${LOOP}); $('tracks-toggle').click()`},
  {id: 'tracks-more', scene: 'cloud', open: `$('tracks-toggle').click(); document.querySelector('.tracks-head[data-track="0"] .tracks-more').click()`},
  {id: 'tracks-instrument', scene: 'cloud', open: `$('tracks-toggle').click(); document.querySelector('.tracks-head[data-track="1"] .tracks-instrument').click()`},
  {id: 'tracks-quantize', scene: 'cloud', open: `$('tracks-toggle').click(); document.querySelector('.tracks-head[data-track="1"] .tracks-quantize').click()`},
  {id: 'tracks-shortcuts', scene: 'cloud', open: `$('tracks-toggle').click(); document.querySelector('.tracks-head[data-track="0"] .tracks-more').click(); document.querySelector('.kit-pop [role=menu] [data-label="Keyboard shortcuts…"]').click()`},
  {id: 'about', scene: 'cloud', open: `$('about-toggle').click()`},
  {id: 'visual-galaxy', scene: 'cloud', open: `$('scene-browse').click()`},
  {id: 'key-pressed', scene: 'cloud', open: `__vizi.noteOn(60, .8)`},
  {id: 'keys-hidden', scene: 'cloud', open: `$('kb-collapse').click()`},
  // The click's weight flips its ink on each beat (reduced motion): at 40 BPM, shot early in an even beat.
  {id: 'metronome-on', scene: 'cloud', open: `__vizi.setTempo(40); $('rail-metronome').click();
    for (let i = 0; i < 400; i++) { const b = __vizi.clickBeat; if (b != null && Math.floor(b) % 2 === 0 && b - Math.floor(b) < .15) break; await new Promise(r => setTimeout(r, 10)); }`},
  // Armed (owner note 17): lit and still after ■. The click on while the tracks play, then ■; its clock stops.
  {id: 'metronome-armed', scene: 'cloud', open: `window.__vizi.looper.load(${LOOP}); $('rail-metronome').click(); $('display-play').click();
    for (let i = 0; i < 300 && __vizi.looper.state !== 'playing'; i++) await new Promise(r => setTimeout(r, 10)); $('display-play').click();
    for (let i = 0; i < 300 && (__vizi.looper.state === 'playing' || __vizi.clickBeat != null); i++) await new Promise(r => setTimeout(r, 10));`},
  ...INSTRUMENTS.map(id => ({id: 'sound-' + id, scene: 'cloud', open: `$('audio-toggle').click(); $('instrument-buttons').querySelector('button[data-value="${id}"]').click()`})),
  // The recovery screen (startup.js); ViziRecovery is its name in builds before Phase 6b, which --root can serve.
  {id: 'recovery', scene: 'cloud', open: `(window.NoteRecovery || window.ViziRecovery).show('The instrument could not finish loading or drawing. Download any available takes, then reload to retry.')`, last: true},
  // Plan fix 3 (Phase 4): a loop save the browser refuses says so while the band is closed: no line is laid out on the scene
  // any more, so the shot waits for what it said (notify.ts's log: the alert or the toast that shows it).
  {id: 'loop-save-failed', scene: 'cloud', fresh: true, last: true, open: `const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (value) { if (value && value.id === 'note:current-loop') throw new DOMException('The quota has been exceeded.', 'QuotaExceededError'); return put.apply(this, arguments); };
    window.__vizi.looper.load(${LOOP}); for (let i = 0; i < 100 && !(window.__noteLast?.() ?? ''); i++) await new Promise(r => setTimeout(r, 20));`},
  {id: 'library-take', scene: 'cloud', seed: TAKE, open: `$('library-toggle').click(); tab('Recordings')`},
  {id: 'library-take-options', scene: 'cloud', seed: TAKE, open: `$('library-toggle').click(); tab('Recordings'); document.querySelector('.take-options summary').click()`},
  {id: 'record-take', scene: 'cloud', seed: TAKE, open: `$('display-record').click()`},
  {id: 'visual-aquarium', scene: 'aquarium', open: `$('scene-browse').click()`}, // Water
  {id: 'rest-pool', scene: 'pool', open: ''}, // a pale scene: body.light-ground
  {id: 'visual-pool', scene: 'pool', open: `$('scene-browse').click()`}, // Water, a subject
  {id: 'visual-passage', scene: 'passage', open: `$('scene-browse').click()`}, // Film
  {id: 'visual-constellation', scene: 'constellation', open: `$('scene-browse').click()`}, // Light
  {id: 'help', page: 'help.html', open: ''},
];
// Close whatever is open with its own control, release notes and drop focus, so the next surface starts at rest.
const RESET = `(() => { const $ = id => document.getElementById(id);
  if ($('about-dialog')?.open) $('about-dialog').close();
  __vizi.sidePanel?.close?.();
  if ($('record-menu')?.classList.contains('open')) $('record-close').click();
  if (document.body.classList.contains('tracks-open')) $('tracks-toggle').click();
  if (document.body.classList.contains('kb-min')) $('kb-restore').click();
  for (let i = 0; i < 2 && window.__vizi?.metronomeOn; i++) $('rail-metronome').click(); // armed: a tap sounds it, the next turns it off
  if (window.__vizi && __vizi.tempo !== 100) __vizi.setTempo(100);
  window.__vizi?.releaseAllNotes(); window.__vizi?.looper?.clear?.(); document.activeElement?.blur?.(); return true; })()`;
const FREEZE = `body>canvas,#shared-pool-canvas{visibility:hidden!important}.ui-shots-mask{visibility:hidden!important}img{image-rendering:pixelated!important}
*,*::before,*::after{transition:none!important;animation:none!important;caret-color:transparent!important;scroll-behavior:auto!important}`;

const argv = process.argv.slice(2), opt = {port: 8861, base: '/', deal: '0', label: null, compare: null, viewports: Object.keys(VIEWPORTS), surfaces: null, settle: 400,
  chrome: testChrome()};
for (let i = 0; i < argv.length; i++) {
  const a = argv[i], v = () => argv[++i];
  if (a === '--label') opt.label = v();
  else if (a === '--compare') opt.compare = [v(), v()];
  else if (a === '--viewports') opt.viewports = v().split(',');
  else if (a === '--surfaces') opt.surfaces = v().split(',');
  else if (a === '--port' || a === '--settle') opt[a.slice(2)] = Number(v());
  else if (a === '--chrome') opt.chrome = v();
  else if (a === '--eval') opt.eval = v();
  else if (a === '--styles') opt.styles = true;
  else if (a === '--dom') opt.dom = true;
  else if (a === '--out') OUT = join(ROOT, v());
  else if (a === '--deal') opt.deal = v();
  else if (a === '--root') SERVE = v().replace(/\/$/, '');
  else if (a === '--base') opt.base = v();
  else { console.error(`unknown option ${a}; see the header of scripts/ui-shots.mjs`); process.exit(2); }
}
if (!/^\/(?:[a-zA-Z0-9_-]+\/)*$/.test(opt.base)) throw Error('Base must be an absolute directory path ending in /');

// ---------- PNG (8-bit RGB/RGBA, non-interlaced, as Chrome writes them)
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
function encodePNG(w, h, rgb) {
  const chunk = (type, data) => { const t = Buffer.from(type), len = Buffer.alloc(4), crc = Buffer.alloc(4); len.writeUInt32BE(data.length); crc.writeUInt32BE(crc32(Buffer.concat([t, data]))); return Buffer.concat([len, t, data, crc]); };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
  const raw = Buffer.alloc(h * (w * 3 + 1));
  for (let y = 0; y < h; y++) rgb.copy(raw, y * (w * 3 + 1) + 1, y * w * 3, (y + 1) * w * 3);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}
// Differing pixels, their bounding box, and a diff image: the A frame dimmed, differences in red.
function pixelDiff(fa, fb, diffFile) {
  const a = decodePNG(readFileSync(fa)), b = decodePNG(readFileSync(fb));
  if (a.w !== b.w || a.h !== b.h) return {error: `size ${a.w}x${a.h} vs ${b.w}x${b.h}`};
  let n = 0, max = 0, x0 = a.w, y0 = a.h, x1 = -1, y1 = -1;
  const img = Buffer.alloc(a.w * a.h * 3);
  for (let y = 0; y < a.h; y++) for (let x = 0; x < a.w; x++) {
    const i = (y * a.w + x), pa = i * a.ch, pb = i * b.ch;
    let same = true; for (let c = 0; c < 3; c++) { const d = Math.abs(a.data[pa + c] - b.data[pb + c]); if (d) { same = false; if (d > max) max = d; } }
    if (!same) { n++; if (x < x0) x0 = x; if (y < y0) y0 = y; if (x > x1) x1 = x; if (y > y1) y1 = y; img[i * 3] = 255; img[i * 3 + 1] = 0; img[i * 3 + 2] = 0; }
    else { const l = (a.data[pa] * .2126 + a.data[pa + 1] * .7152 + a.data[pa + 2] * .0722) * .35; img[i * 3] = img[i * 3 + 1] = img[i * 3 + 2] = l; }
  }
  if (n && diffFile) writeFileSync(diffFile, encodePNG(a.w, a.h, img));
  // Rasteriser noise: a few edge pixels off by one or two levels, seen between repeat runs of the same build (the rim's
  // corner on Constellation). Anything larger, or more widespread, is a difference.
  return {pixels: n, max, noise: n > 0 && max <= 2 && n <= 64, box: n ? [x0, y0, x1 - x0 + 1, y1 - y0 + 1] : null};
}
const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'})[c]);

// ---------- compare mode
if (opt.compare) {
  const [A, B] = opt.compare, da = join(OUT, A), db = join(OUT, B), out = join(OUT, `compare-${A}-vs-${B}`);
  mkdirSync(out, {recursive: true});
  const shots = readdirSync(da).filter(f => f.endsWith('.png') && !f.startsWith('._')).sort(), rows = [];
  const keyed = (list, key) => new Map(list.map(e => [key(e), e]));
  for (const f of shots) {
    const name = f.slice(0, -4), fb = join(db, f);
    if (!existsSync(fb)) { rows.push({name, missing: true, rects: [], ax: [], styles: []}); continue; } // a partial run of B
    const px = pixelDiff(join(da, f), fb, join(out, name + '-diff.png'));
    const read = (dir, ext) => { try { return JSON.parse(readFileSync(join(dir, name + ext), 'utf8')); } catch { return null; } };
    // Rects: elements by their path; report added, removed and moved/resized ones.
    const ra = read(da, '.rects.json'), rb = read(db, '.rects.json'), rects = [];
    if (ra && rb) {
      const ma = keyed(ra, e => e.path), mb = keyed(rb, e => e.path);
      for (const [k, e] of ma) { const o = mb.get(k); if (!o) rects.push('- ' + k); else if (e.r.join() !== o.r.join()) rects.push(`~ ${k} [${e.r}] -> [${o.r}]`); }
      for (const k of mb.keys()) if (!ma.has(k)) rects.push('+ ' + k);
    }
    const aa = read(da, '.ax.json'), ab = read(db, '.ax.json'), ax = [];
    if (aa && ab) {
      const line = e => `${e.role} "${e.name}"${e.state ? ' ' + e.state : ''}`, sa = new Set(aa.map(line)), sb = new Set(ab.map(line));
      for (const l of sa) if (!sb.has(l)) ax.push('- ' + l);
      for (const l of sb) if (!sa.has(l)) ax.push('+ ' + l);
    }
    const sa = read(da, '.styles.json'), sb = read(db, '.styles.json'), styles = [];
    if (sa && sb) for (const [k, v] of Object.entries(sa)) {
      const w = sb[k]; if (w === undefined) { styles.push('- ' + k); continue; } if (v === w) continue;
      // Custom properties are tokens, not rendering: only real properties count.
      const props = t => new Map(t.split(';').filter(d => !d.startsWith('--')).map(d => [d.slice(0, d.indexOf(':')), d.slice(d.indexOf(':') + 1)])), pa = props(v), pb = props(w);
      const changed = [...pa].filter(([q, x]) => pb.get(q) !== x); if (changed.length) styles.push('~ ' + k + ' ' + changed.map(([q, x]) => `${q}: ${x} -> ${pb.get(q)}`).join('; '));
    }
    if (sa && sb) for (const k of Object.keys(sb)) if (!(k in sa)) styles.push('+ ' + k);
    // --dom: the markup's differing lines (diff -u), written beside the diff image.
    let dom = 0;
    if (existsSync(join(da, name + '.dom.html')) && existsSync(join(db, name + '.dom.html'))) {
      let text = '';
      try { execFileSync('diff', ['-u', join(da, name + '.dom.html'), join(db, name + '.dom.html')], {encoding: 'utf8', maxBuffer: 1 << 28}); }
      catch (e) { text = e.stdout || ''; }
      dom = text.split('\n').filter(l => /^[-+][^-+]/.test(l)).length;
      if (dom) writeFileSync(join(out, name + '-dom.diff'), text);
    }
    rows.push({name, ...px, rects, ax, styles, dom});
  }
  const differ = rows.filter(r => r.error || (r.pixels && !r.noise)), missing = rows.filter(r => r.missing).length;
  rows.splice(0, rows.length, ...rows.filter(r => !r.missing));
  writeFileSync(join(out, 'compare.json'), JSON.stringify(rows, null, 1));
  writeFileSync(join(out, 'index.html'), `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>UI compare</title><style>body{margin:0;padding:16px;background:#0b0b0c;color:#ddd;font:14px/1.4 "Helvetica Neue",Helvetica,Arial,sans-serif}
td{vertical-align:top;padding:6px;border-top:1px solid #222}img{width:100%;display:block}td.m{width:300px;font-size:12px;color:#aaa;white-space:pre-wrap}.bad{color:#ff7a6b}.ok{color:#8fd18f}</style></head><body>
<h1 style="font-size:18px;font-weight:500">${esc(A)} vs ${esc(B)} · ${differ.length}/${rows.length} differ</h1><table>${rows.map(r => `<tr><td><img loading="lazy" src="${esc(relative(out, join(da, r.name + '.png')))}"></td><td><img loading="lazy" src="${esc(r.pixels ? r.name + '-diff.png' : relative(out, join(db, r.name + '.png')))}"></td>
<td class="m"><b>${esc(r.name)}</b>\n<span class="${r.error || (r.pixels && !r.noise) ? 'bad' : 'ok'}">${r.error ? esc(r.error) : r.pixels ? `${r.noise ? 'noise: ' : ''}${r.pixels} px differ (max ${r.max}) in [${r.box}]` : 'identical'}</span>\n${esc(r.rects.slice(0, 30).join('\n'))}${r.ax.length ? '\n' + esc(r.ax.slice(0, 20).join('\n')) : ''}</td></tr>`).join('\n')}</table></body></html>`);
  for (const r of rows) console.log(`${(r.error || (r.pixels && !r.noise) ? 'DIFF' : r.pixels ? 'noise' : 'ok').padEnd(5)} ${r.name.padEnd(30)} ${r.error || (r.pixels ? `${r.pixels} px (max ${r.max}) in [${r.box}]` : '')}${r.rects.length ? ` · ${r.rects.length} rect changes` : ''}${r.ax.length ? ` · ${r.ax.length} a11y changes` : ''}${r.styles?.length ? ` · ${r.styles.length} style changes` : ''}${r.dom ? ` · ${r.dom} dom lines` : ''}`);
  console.log(`\n${differ.length}/${rows.length} screenshots differ${missing ? ` (${missing} not in ${B})` : ''} (${rows.filter(r => r.noise).length} more with ±2 raster noise) · ${rows.filter(r => r.rects.length).length} with rect changes · ${rows.filter(r => r.ax.length).length} with a11y changes\n${join(out, 'index.html')}`);
  process.exit(differ.length ? 1 : 0);
}

// ---------- static server
const MIME = {'.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json',
  '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.svg': 'image/svg+xml', '.webp': 'image/webp', '.mp4': 'video/mp4', '.m4a': 'audio/mp4',
  '.mp3': 'audio/mpeg', '.wav': 'audio/wav', '.flac': 'audio/flac', '.glb': 'model/gltf-binary', '.gltf': 'model/gltf+json', '.woff2': 'font/woff2', '.bin': 'application/octet-stream',
  '.ktx2': 'image/ktx2', '.txt': 'text/plain', '.wasm': 'application/wasm', '.webmanifest': 'application/manifest+json'};
function serve(port) {
  const server = createServer((req, res) => {
    let path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    if (!path.startsWith(opt.base)) { res.writeHead(404).end(); return; }
    path = path.slice(opt.base.length - 1);
    if (path.endsWith('/')) path += 'index.html';
    const file = normalize(join(SERVE, path));
    if (!file.startsWith(SERVE + sep)) { res.writeHead(403).end(); return; }
    let st; try { st = statSync(file); } catch { res.writeHead(404).end('not found'); return; }
    if (!st.isFile()) { res.writeHead(404).end(); return; }
    const head = {'Content-Type': MIME[extname(file).toLowerCase()] || 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Cache-Control': 'no-store'};
    const m = /bytes=(\d*)-(\d*)/.exec(req.headers.range || '');
    if (m) {
      let start = m[1] ? +m[1] : st.size - +m[2], end = m[1] && m[2] ? Math.min(+m[2], st.size - 1) : st.size - 1;
      if (start >= st.size || start > end) { res.writeHead(416, {'Content-Range': `bytes */${st.size}`}).end(); return; }
      res.writeHead(206, {...head, 'Content-Range': `bytes ${start}-${end}/${st.size}`, 'Content-Length': end - start + 1}); createReadStream(file, {start, end}).pipe(res);
    } else { res.writeHead(200, {...head, 'Content-Length': st.size}); req.method === 'HEAD' ? res.end() : createReadStream(file).pipe(res); }
  });
  return new Promise((ok, fail) => { server.on('error', fail); server.listen(port, '127.0.0.1', () => ok(server)); });
}
function cdp(ws) {
  let id = 0; const pending = new Map(), listeners = [];
  ws.onmessage = e => { const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) { const [ok, fail] = pending.get(m.id); pending.delete(m.id); m.error ? fail(Error(m.error.message)) : ok(m.result); }
    else if (m.method) for (const l of [...listeners]) l(m); };
  const send = (method, params = {}) => new Promise((ok, fail) => { const i = ++id; pending.set(i, [ok, fail]); ws.send(JSON.stringify({id: i, method, params})); });
  const once = (method, ms = 60000) => new Promise((ok, fail) => { const off = () => listeners.splice(listeners.indexOf(fn), 1), t = setTimeout(() => { off(); fail(Error('timeout ' + method)); }, ms);
    const fn = m => { if (m.method === method) { clearTimeout(t); off(); ok(m.params); } }; listeners.push(fn); });
  const on = fn => listeners.push(fn);
  return {send, once, on};
}
// Element rects keyed by a readable path; only rendered elements (with boxes and not visibility:hidden).
const RECTS = `(() => { const out = [], seen = new Map();
  const label = el => el.tagName.toLowerCase() + (el.id ? '#' + el.id : (typeof el.className === 'string' && el.className.trim() ? '.' + el.className.trim().split(/\\s+/).sort().join('.') : ''));
  const walk = (el, path) => { for (const c of el.children) { if (['SCRIPT', 'STYLE', 'LINK', 'META'].includes(c.tagName)) continue;
    let p = path + '>' + label(c); const k = seen.get(p) || 0; seen.set(p, k + 1); if (k) p += '[' + k + ']';
    const r = c.getBoundingClientRect(), cs = getComputedStyle(c);
    if (c.getClientRects().length && cs.visibility !== 'hidden' && cs.display !== 'contents') out.push({path: p, r: [r.x, r.y, r.width, r.height].map(v => +v.toFixed(2))});
    walk(c, p); } };
  walk(document.body, 'body'); return out; })()`;
// --styles: every element's full computed style (and its ::before/::after), keyed like RECTS, for proving CSS deletions dead.
const STYLES = `(() => { const out = {}, seen = new Map();
  const label = el => el.tagName.toLowerCase() + (el.id ? '#' + el.id : (typeof el.className === 'string' && el.className.trim() ? '.' + el.className.trim().split(/\\s+/).sort().join('.') : ''));
  const dump = cs => { const o = []; for (let i = 0; i < cs.length; i++) o.push(cs[i] + ':' + cs.getPropertyValue(cs[i])); return o.join(';'); };
  const walk = (el, path) => { for (const c of el.children) { if (['SCRIPT', 'STYLE', 'LINK', 'META'].includes(c.tagName)) continue;
    let p = path + '>' + label(c); const k = seen.get(p) || 0; seen.set(p, k + 1); if (k) p += '[' + k + ']';
    out[p] = dump(getComputedStyle(c)); for (const ps of ['::before', '::after']) { const cs = getComputedStyle(c, ps); if (cs.content !== 'none') out[p + ps] = dump(cs); }
    walk(c, p); } };
  walk(document.body, 'body'); window.__uiStyles = JSON.stringify(out); return window.__uiStyles.length; })()`;

// --dom: the body as markup, one element per line with sorted attributes, for diffing two builds' structure.
const DOM = `(() => { const out = []; const walk = (el, depth) => { for (const c of el.childNodes) {
    if (c.nodeType === 3) { const t = c.textContent.replace(/\\s+/g, ' ').trim(); if (t) out.push('  '.repeat(depth) + JSON.stringify(t)); continue; }
    if (c.nodeType !== 1 || ['SCRIPT', 'STYLE', 'LINK', 'META'].includes(c.tagName)) continue;
    const attrs = [...c.attributes].map(a => a.name + '=' + JSON.stringify(a.value)).sort().join(' ');
    out.push('  '.repeat(depth) + '<' + c.tagName.toLowerCase() + (attrs ? ' ' + attrs : '') + (c.inert ? ' [inert]' : '') + '>');
    walk(c, depth + 1); } };
  walk(document.body, 0); return out.join('\\n'); })()`;
async function main() {
  const label = opt.label || 'ui-' + new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19), out = join(OUT, label);
  mkdirSync(out, {recursive: true});
  const server = await serve(opt.port), base = `http://127.0.0.1:${opt.port}${opt.base}`, port = opt.port + 1000;
  // The profile is removed when the run ends, however it ends (tests/lib/chrome-profile.mjs).
  const temp = chromeProfile('note-ui-'), profile = temp.dir;
  const chrome = temp.own(spawn(opt.chrome, ['--headless=new', '--disable-features=MacAppCodeSignClone', '--mute-audio', `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check',
    '--autoplay-policy=no-user-gesture-required', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--hide-scrollbars', '--font-render-hinting=none', '--disable-gpu-rasterization', '--disable-gpu-compositing', '--disable-lcd-text', '--window-size=1440,900', 'about:blank'], {stdio: 'ignore'}));
  const cleanup = () => { temp.remove(); server.close(); };
  process.on('SIGINT', () => { cleanup(); process.exit(130); });
  let wsUrl;
  for (let i = 0; i < 100 && !wsUrl; i++) { try { wsUrl = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page')?.webSocketDebuggerUrl; } catch (_) {} if (!wsUrl) await sleep(150); }
  if (!wsUrl) throw Error('Chrome did not expose a page on CDP port ' + port);
  const ws = new WebSocket(wsUrl); await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = fail; });
  const {send, once, on} = cdp(ws);
  for (const d of ['Page', 'Runtime', 'Accessibility', 'DOM']) await send(d + '.enable');
  const errors = [];
  on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push((m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text).slice(0, 300)); });
  await send('Page.addScriptToEvaluateOnNewDocument', {source: `document.addEventListener('DOMContentLoaded', () => { const s = document.createElement('style'); s.id = 'ui-shots-freeze'; s.textContent = ${JSON.stringify(FREEZE)}; document.head.append(s); });`});
  await send('Emulation.setFocusEmulationEnabled', {enabled: true});
  // Reduced motion (the app keeps the Display, its icons and every transition still) and a seeded Math.random.
  await send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
  await send('Page.addScriptToEvaluateOnNewDocument', {source: `(() => { let s = 0x2545F491; Math.random = () => { s ^= s << 13; s ^= s >>> 17; s ^= s << 5; return (s >>> 0) / 4294967296; }; })();`});
  const evaluate = async (expression, awaitPromise = false) => { const r = await send('Runtime.evaluate', {expression, awaitPromise, returnByValue: true});
    if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
  const capture = async () => Buffer.from((await send('Page.captureScreenshot', {format: 'png'})).data, 'base64');
  // Two consecutive identical frames, or give up after ~6 s and keep the last.
  const stable = async () => { let prev = await capture(); for (let i = 0; i < 15; i++) { await sleep(opt.settle); const next = await capture(); if (next.equals(prev)) return {png: next, stable: true}; prev = next; } return {png: prev, stable: false}; };
  const axNodes = async () => {
    const {nodes} = await send('Accessibility.getFullAXTree');
    const interactive = /^(button|link|tab|checkbox|radio|switch|slider|spinbutton|textbox|searchbox|combobox|listbox|option|menuitem|menuitemradio|menuitemcheckbox|status|alert|dialog|tablist|tabpanel|radiogroup|region|navigation|group|progressbar)$/;
    return nodes.filter(n => !n.ignored && interactive.test(n.role?.value)).map(n => {
      const props = Object.fromEntries((n.properties || []).map(p => [p.name, p.value?.value]));
      const state = ['pressed', 'selected', 'checked', 'expanded', 'disabled', 'focusable'].filter(k => props[k] != null && props[k] !== false).map(k => k + '=' + props[k]).join(' ');
      return {role: n.role.value, name: n.name?.value || '', state};
    });
  };
  async function load(vp, scene, {page = 'index.html', keep = false} = {}) {
    await send('Emulation.setDeviceMetricsOverride', {width: vp.width, height: vp.height, deviceScaleFactor: vp.dpr, mobile: vp.mobile});
    await send('Emulation.setTouchEmulationEnabled', {enabled: vp.mobile, maxTouchPoints: vp.mobile ? 5 : 1});
    await send('Emulation.setUserAgentOverride', {userAgent: vp.mobile ? 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36' : ''});
    await send('Page.navigate', {url: 'about:blank'}); await sleep(100);
    if (!keep) await send('Storage.clearDataForOrigin', {origin: new URL(base).origin, storageTypes: 'all'}).catch(() => {});
    const loaded = once('Page.loadEventFired');
    await send('Page.navigate', {url: page === 'index.html' ? `${base}index.html?mute=1&test&scene=${scene}&deal=${opt.deal}` : base + page}); await loaded;
    if (page !== 'index.html') { await evaluate('document.fonts.ready.then(() => true)', true); return; }
    const t0 = Date.now(); let state = '';
    while (Date.now() - t0 < 45000) {
      state = await evaluate(`(() => { const v = window.__vizi; if (!v || !v.inputReady) return 'input'; if (document.documentElement.classList.contains('note-loading')) return 'intro';
        if (v.sceneWorld !== ${JSON.stringify(scene)}) return 'world'; if (!window.__vizi.shell) return 'shell'; return 'ready'; })()`).catch(e => 'eval ' + e.message);
      if (state === 'ready') break; await sleep(200);
    }
    if (state !== 'ready') throw Error(`load ${scene}: ${state}${errors.length ? '\n' + errors.join('\n') : ''}`);
    await evaluate('window.__vizi.setMuted(true)');
    // Decode pictures during paint, so a poster is never left as an unpainted async placeholder.
    await evaluate(`document.querySelectorAll('img').forEach(i => { i.decoding = 'sync'; }), true`);
    await evaluate('document.fonts.ready.then(() => true)', true);
  }
  const report = {label, date: new Date().toISOString(), commit: (() => { try { return execFileSync('git', ['rev-parse', '--short', 'HEAD'], {cwd: ROOT, encoding: 'utf8'}).trim(); } catch { return null; } })(), shots: []};
  const helpers = `const $ = id => document.getElementById(id), tab = name => [...document.querySelectorAll('.field-header [role=tab]')].find(b => b.textContent.trim() === name).click();`;
  const surfaces = SURFACES.filter(s => !opt.surfaces || opt.surfaces.includes(s.id));
  for (const vpName of opt.viewports) {
    const vp = VIEWPORTS[vpName]; if (!vp) throw Error('unknown viewport ' + vpName);
    let scene = null;
    for (const s of surfaces) {
      const t = Date.now(), name = `${vpName}-${s.id}`, where = (s.page || 'index.html') + ' ' + s.scene + ' ' + (s.seed || '');
      if (where !== scene || s.fresh) {
        if (s.seed) { await load(vp, s.scene); await evaluate(s.seed, true); await load(vp, s.scene, {keep: true}); }
        else await load(vp, s.scene, {page: s.page});
        scene = where;
      }
      try {
        if (s.open) await evaluate(`(async () => { ${helpers} ${s.open}; return true; })()`, true);
        if (s.mask) await evaluate(`document.querySelectorAll(${JSON.stringify(s.mask)}).forEach(e => e.classList.add('ui-shots-mask')), true`);
        // The readout settles first: with nothing held, the Display keeps a note's name until the readout's silence
        // timer lets it go (src/ui/readout.ts, 1.2 s), so a shot taken soon after a note ("note C4") would differ from
        // one taken later ("key C") by machine load alone. A held note (key-pressed) is shown as it is.
        await evaluate(`(async () => { for (let i = 0; i < 300; i++) { const v = window.__vizi; if (!v || v.activeNotes.size || !v.readout.note) return true;
          await new Promise(r => setTimeout(r, 20)); } return false; })()`, true);
        await evaluate('new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(true))))', true);
        // Every rendered picture decoded (tray posters), or named in the report.
        const broken = await evaluate(`Promise.all([...document.images].filter(i => i.getClientRects().length).map(i => i.decode().then(() => null, () => i.src)))
          .then(list => list.filter(Boolean))`, true);
        const {png, stable: ok} = await stable();
        writeFileSync(join(out, name + '.png'), png);
        writeFileSync(join(out, name + '.rects.json'), JSON.stringify(await evaluate(RECTS)));
        if (opt.styles) { // ~13 MB per surface: fetched in slices, since one CDP message that size stalls
          const size = await evaluate(STYLES); let text = '';
          for (let at = 0; at < size; at += 1 << 20) text += await evaluate(`window.__uiStyles.slice(${at}, ${at + (1 << 20)})`);
          writeFileSync(join(out, name + '.styles.json'), text);
        }
        writeFileSync(join(out, name + '.ax.json'), JSON.stringify(await axNodes(), null, 0));
        if (opt.dom) writeFileSync(join(out, name + '.dom.html'), await evaluate(DOM));
        if (opt.eval) console.log(name, JSON.stringify(await evaluate(opt.eval, true)));
        report.shots.push({name, stable: ok, broken});
        console.log(`${name.padEnd(30)} ${ok ? '' : 'UNSTABLE '}${broken.length ? 'BROKEN IMAGES ' + broken.join(' ') + ' ' : ''}${Date.now() - t} ms`);
      } catch (e) { report.shots.push({name, error: e.message}); console.log(`${name.padEnd(30)} ERROR ${e.message}`); }
      if (s.last || s.page) { scene = null; continue; } // the recovery screen stays up; another page has no reset
      await evaluate(RESET).catch(e => console.log('reset failed: ' + e.message));
      await evaluate('new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(true))))', true);
    }
  }
  report.errors = errors;
  writeFileSync(join(out, 'report.json'), JSON.stringify(report, null, 1));
  ws.close(); cleanup(); await sleep(300);
  try { execFileSync('rm', ['-rf', profile]); } catch (_) {}
  console.log(`\n${report.shots.length} shots · ${report.shots.filter(s => s.error).length} errors · ${report.shots.filter(s => s.stable === false).length} unstable · ${errors.length} page exceptions\n${out}`);
  if (errors.length) console.log(errors.slice(0, 5).join('\n'));
}
main().catch(e => { console.error(e); process.exit(1); });
