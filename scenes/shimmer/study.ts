/* Shimmer study page: the scene alone on a black page, played from the computer keyboard (and Web MIDI), with a quiet
   readout; plus a still mode that renders an approved source frame with the scripts' frozen fields, and a film export.

   study.html?play=1                                   live; keys play notes, Shift plays hard, arrows change clip
   study.html?still=c03-1&look=r4&gust=1[&save=name]   one still, saved to artifacts/shimmer/stills/<name>.png
   window.study.still({clip, look, gust, sampled, taps}) / save(name)
   window.study.film({clip, seconds, fps, name})       scripted playing, frame by frame -> artifacts/shimmer/film/<name>/
   window.study.bench(n) / play(seconds)               frame cost and real-time frame intervals */
import type {SceneRegistryLoadHost, SceneRegistryNote, SceneRegistryScene} from '../../src/core/scene-registry.js';
import {create, CLIPS} from './app-scene.js';

const canvas = document.getElementById('scene') as HTMLCanvasElement;
const help = document.getElementById('help') as HTMLElement;
const readout = document.getElementById('readout') as HTMLElement;
const host: SceneRegistryLoadHost = {
  canvas, settings: () => ({}), notes: () => null, expression: () => null, tempo: () => null,
  quality: {scale: 1, cap: (max: number) => max}, surface: null, signal: null
};
const MEDIA = '/media/';
type Actions = Record<string, (...a: unknown[]) => unknown>;
interface Stats { ms: number; intensity: number; look: string; clip: string; gusts: number; working: string; canvas: string }

let scene: SceneRegistryScene | null = null, live = false, lastStamp = 0;
const intervals: number[] = [];
const nativeDpr = Object.getOwnPropertyDescriptor(window, 'devicePixelRatio');
function setDpr(value: number): void { Object.defineProperty(window, 'devicePixelRatio', {configurable: true, get: () => value}); }
function restoreDpr(): void { if (nativeDpr) Object.defineProperty(window, 'devicePixelRatio', nativeDpr); else delete (window as {devicePixelRatio?: number}).devicePixelRatio; }

/* ---- clip picking (play mode): every Signal clip, stays put until an arrow key, Keep button saves picks ---- */
let allClips: string[] | null = null, picks: string[] = [];
const picker = document.getElementById('picker') as HTMLElement;
const pickName = document.getElementById('pick-name') as HTMLElement;
const pickBtn = document.getElementById('pick-keep') as HTMLButtonElement;
const pickList = document.getElementById('pick-list') as HTMLElement;
let shownClip = '';
function currentClip(): string {
  const c = ((scene?.stats as Stats | undefined)?.clip || '').split(' > ');
  return c[c.length - 1];
}
function drawPicker(): void {
  if (!allClips) return;
  const id = currentClip();
  shownClip = id;
  pickName.textContent = id + '   ' + (allClips.indexOf(id) + 1) + ' / ' + allClips.length;
  const kept = picks.includes(id);
  pickBtn.textContent = kept ? 'Kept ✓' : 'Keep';
  pickBtn.classList.toggle('kept', kept);
  pickList.textContent = picks.length ? picks.length + ' kept: ' + picks.join('  ') : 'none kept yet';
}
async function savePicks(): Promise<void> {
  await fetch('/__picks', {method: 'POST', body: JSON.stringify(picks)});
}
pickBtn.addEventListener('click', () => {
  const id = currentClip();
  if (!id) return;
  picks = picks.includes(id) ? picks.filter(p => p !== id) : [...picks, id].sort();
  void savePicks(); drawPicker(); pickBtn.blur();
});
async function loadClips(): Promise<void> {
  try {
    allClips = await (await fetch('/__clips')).json();
    picks = await (await fetch('/__picks')).json();
  } catch { allClips = null; }
}

function startLive(): void {
  restoreDpr();
  canvas.style.width = ''; canvas.style.height = '';
  scene?.dispose?.();
  scene = create(host, allClips?.length ? {mediaBase: MEDIA, clips: allClips, clipSeconds: 1e6} : {mediaBase: MEDIA});
  if (allClips) picker.classList.add('on');
  live = true; lastStamp = 0;
  requestAnimationFrame(tick);
}
let readoutAge = 0;
function tick(stamp: number): void {
  if (!live || !scene) return;
  const dt = lastStamp ? (stamp - lastStamp) / 1000 : 1 / 60;
  if (lastStamp) { intervals.push(stamp - lastStamp); if (intervals.length > 120) intervals.shift(); }
  lastStamp = stamp;
  scene.frame(dt);
  readoutAge += dt;
  if (readoutAge > 0.2) {
    readoutAge = 0;
    const s = scene.stats as Stats, sorted = intervals.slice().sort((a, b) => a - b), med = sorted[sorted.length >> 1] || 0;
    if (allClips && currentClip() !== shownClip) drawPicker();
    readout.textContent = 'intensity ' + s.intensity.toFixed(2) + '   ' + s.look + '   ' + s.clip + '   ' + med.toFixed(1) + ' ms/frame   cpu ' + s.ms.toFixed(1) + ' ms   ' + s.working;
  }
  requestAnimationFrame(tick);
}

/* ---- input ---- */
const ROWS: Array<[string, number[]]> = [
  ['zxcvbnm,./', [48, 50, 52, 53, 55, 57, 59, 60, 62, 64]],
  ["asdfghjkl;'", [60, 62, 64, 65, 67, 69, 71, 72, 74, 76, 77]],
  ['qwertyuiop', [72, 74, 76, 77, 79, 81, 83, 84, 86, 88]]
];
const keyMidi = (code: string, key: string): number | null => {
  // physical keys, so Shift (play hard) does not change which note it is
  const k = code.startsWith('Key') ? code.slice(3).toLowerCase() : ({Comma: ',', Period: '.', Slash: '/', Semicolon: ';', Quote: "'"} as Record<string, string>)[code] ?? key.toLowerCase();
  for (const [keys, notes] of ROWS) { const i = keys.indexOf(k); if (i >= 0) return notes[i]; }
  return null;
};
const down = new Map<string, number>();
addEventListener('keydown', e => {
  if (e.metaKey || e.ctrlKey || e.altKey || e.repeat) return;
  if (!scene) return;
  const m = keyMidi(e.code, e.key);
  if (m != null && !down.has(e.code)) { down.set(e.code, m); scene.noteOn({midi: m, vel: e.shiftKey ? 1 : 0.72}); return; }
  const actions = scene.actions as Actions;
  if (e.key === 'ArrowRight') { actions.clip(1); return; }
  if (e.key === 'ArrowLeft') { actions.clip(-1); return; }
  if (e.key === 'M' || e.key === 'm') { void connectMidi(); return; }
  if (e.key === '?') help.classList.toggle('on');
});
addEventListener('keyup', e => {
  const m = down.get(e.code);
  if (m == null) return;
  down.delete(e.code);
  scene?.noteOff?.(m);
});
addEventListener('blur', () => { for (const m of down.values()) scene?.noteOff?.(m); down.clear(); });

let midiOn = false;
async function connectMidi(): Promise<void> {
  if (midiOn || !navigator.requestMIDIAccess) return;
  try {
    const access = await navigator.requestMIDIAccess();
    midiOn = true;
    for (const input of access.inputs.values()) input.onmidimessage = ev => {
      const d = ev.data;
      if (!d || d.length < 3) return;
      const cmd = d[0] & 0xf0, note = d[1], vel = d[2];
      if (cmd === 0x90 && vel > 0) scene?.noteOn({midi: note, vel: vel / 127});
      else if (cmd === 0x80 || (cmd === 0x90 && vel === 0)) scene?.noteOff?.(note);
    };
  } catch { /* no MIDI */ }
}
// Connect without asking when MIDI is already allowed for this page.
void (async () => {
  try { const st = await navigator.permissions.query({name: 'midi' as PermissionName}); if (st.state === 'granted') await connectMidi(); } catch { /* unsupported */ }
})();

/* ---- stills ---- */
interface StillOptions { clip?: string; look?: string; gust?: number; sampled?: boolean; taps?: number }
async function still(o: StillOptions = {}): Promise<Record<string, unknown>> {
  live = false;
  const clip = o.clip || 'c03-1';
  const blob = await (await fetch('/gust-study/approved/src/' + clip + '.png')).blob();
  const image = await createImageBitmap(blob, {colorSpaceConversion: 'none', premultiplyAlpha: 'none'});
  const {width, height} = image;
  const field = async (n: string): Promise<Float32Array> => new Float32Array(await (await fetch('/artifacts/shimmer/fields/' + width + 'x' + height + '/' + n + '.f32')).arrayBuffer());
  const [a, b] = await Promise.all([field('a'), field('b')]);
  if (a.length !== width * height * 4) throw new Error('No baked fields for ' + width + 'x' + height + ' (run tools/bake_fields.py)');
  scene?.dispose?.();
  setDpr(1);
  canvas.style.width = width + 'px'; canvas.style.height = height + 'px';
  const begin = performance.now();
  scene = create(host, {preserveDrawingBuffer: true, still: {image, width, height, a, b, look: o.look || 'r4', gust: o.gust ?? 1, sampled: !!o.sampled, taps: o.taps}});
  scene.frame(0);
  return {clip, look: o.look || 'r4', width: canvas.width, height: canvas.height, ms: Math.round(performance.now() - begin)};
}
async function postFrame(url: string): Promise<unknown> {
  const gl = canvas.getContext('webgl2') as WebGL2RenderingContext;
  const w = canvas.width, h = canvas.height, px = new Uint8Array(w * h * 4);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, px);
  const r = await fetch(url + '.rgba?w=' + w + '&h=' + h, {method: 'POST', body: px});
  return r.json();
}
const save = (name: string): Promise<unknown> => postFrame('/__still/' + name);

/* ---- scripted playing ---- */
interface Ev { at: number; on?: SceneRegistryNote; off?: number }
function performance12(): Ev[] {
  const ev: Ev[] = [];
  const note = (at: number, midi: number, vel: number, hold: number): void => { ev.push({at, on: {midi, vel}}); ev.push({at: at + hold, off: midi}); };
  const chord = (at: number, notes: number[], vel: number, hold: number): void => notes.forEach((m, i) => note(at + i * 0.012, m, vel - i * 0.03, hold));
  // quiet, then single notes (low left .. high right), then chords, then let go
  note(2.0, 60, 0.6, 0.7); note(2.9, 43, 0.65, 0.6); note(3.7, 79, 0.7, 0.8); note(4.6, 67, 0.75, 0.7);
  chord(5.6, [48, 60, 64, 67], 0.8, 1.1); chord(7.0, [53, 65, 69, 72], 0.88, 0.9); chord(8.2, [43, 55, 67, 71, 74, 79], 0.98, 1.3);
  return ev.sort((a, b) => a.at - b.at);
}
interface FilmOptions { clip?: string; seconds?: number; fps?: number; name?: string; width?: number; height?: number }
async function film(o: FilmOptions = {}): Promise<Record<string, unknown>> {
  live = false;
  const clip = o.clip || 'c03-1', seconds = o.seconds ?? 12, fps = o.fps ?? 30, name = o.name || 'film-' + clip;
  const width = o.width ?? 1280, height = o.height ?? 720;
  scene?.dispose?.();
  setDpr(1);
  canvas.style.width = width + 'px'; canvas.style.height = height + 'px';
  scene = create(host, {preserveDrawingBuffer: true, mediaBase: MEDIA, clips: [clip], clipSeconds: 1e6, driveMedia: false, syncAnalysis: true});
  const actions = scene.actions as Actions;
  for (let k = 0; k < 400 && !actions.ready(); k++) { await (actions.seekMedia() as Promise<void>); await new Promise(r => setTimeout(r, 25)); scene.frame(0); }
  const events = performance12(), frames = Math.round(seconds * fps), begin = performance.now();
  let e = 0;
  for (let n = 0; n < frames; n++) {
    const t = n / fps;
    while (e < events.length && events[e].at <= t + 1e-9) { const ev = events[e++]; if (ev.on) scene.noteOn(ev.on); if (ev.off != null) scene.noteOff?.(ev.off); }
    const dt = n === 0 ? 0 : 1 / fps;
    await (actions.seekMedia(dt) as Promise<void>);
    scene.frame(dt);
    await postFrame('/__film/' + name + '/' + String(n).padStart(5, '0'));
  }
  return {name, frames, fps, seconds: Math.round((performance.now() - begin) / 100) / 10};
}

/** Average CPU+GPU cost of n frames of the live scene at the current size (forces a pixel readback each frame). */
function bench(n = 120, notes = true): Record<string, unknown> {
  if (!scene || !live) startLive();
  live = false;
  const s = scene!, gl = canvas.getContext('webgl2') as WebGL2RenderingContext, px = new Uint8Array(4);
  if (notes) [48, 60, 64, 67, 72].forEach(m => s.noteOn({midi: m, vel: 0.9}));
  for (let k = 0; k < 5; k++) s.frame(1 / 60);
  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
  const begin = performance.now();
  for (let k = 0; k < n; k++) { s.frame(1 / 60); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px); }
  const ms = (performance.now() - begin) / n;
  if (notes) [48, 60, 64, 67, 72].forEach(m => s.noteOff?.(m));
  const st = s.stats as Stats;
  live = true; lastStamp = 0; requestAnimationFrame(tick);
  return {msPerFrame: Math.round(ms * 100) / 100, canvas: st.canvas, working: st.working};
}
/** Real-time frame intervals over a few seconds of scripted playing on requestAnimationFrame. */
function play(seconds = 12): Promise<Record<string, unknown>> {
  if (!scene || !live) startLive();
  intervals.length = 0;
  const events = performance12(), start = performance.now(), all: number[] = [];
  let e = 0, last = 0;
  return new Promise(resolve => {
    const stepFn = (stamp: number): void => {
      const t = (performance.now() - start) / 1000;
      while (e < events.length && events[e].at <= t) { const ev = events[e++]; if (ev.on) scene!.noteOn(ev.on); if (ev.off != null) scene!.noteOff?.(ev.off); }
      if (last) all.push(stamp - last);
      last = stamp;
      if (t < seconds) { requestAnimationFrame(stepFn); return; }
      const sorted = all.slice().sort((a, b) => a - b), at = (q: number): number => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] || 0;
      resolve({frames: all.length, medianMs: at(0.5), p95Ms: at(0.95), worstMs: sorted[sorted.length - 1], over20ms: all.filter(v => v > 20).length,
        hidden: document.hidden, ...(scene!.stats as Stats)});
    };
    requestAnimationFrame(stepFn);
  });
}

(window as unknown as {study: unknown}).study = {still, save, film, bench, play, live: startLive, scene: () => scene, clips: CLIPS};

const params = new URLSearchParams(location.search);
if (params.get('still')) {
  still({clip: params.get('still') || undefined, look: params.get('look') || undefined, gust: params.has('gust') ? Number(params.get('gust')) : undefined,
    sampled: params.get('sampled') === '1', taps: params.has('taps') ? Number(params.get('taps')) : undefined})
    .then(info => { console.log('still', JSON.stringify(info)); const n = params.get('save'); return n ? save(n).then(r => console.log('saved', JSON.stringify(r))) : null; })
    .catch(err => console.error(err));
} else if (new URLSearchParams(location.search).has('pick')) void loadClips().then(startLive);
else startLive();
