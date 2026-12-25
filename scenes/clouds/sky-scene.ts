/* Cumulus live sky: the sky fills with cloud formations until the winning ink becomes the ground.

   The sky is made of FORMATIONS (sky-templates.ts, from the show-events library): cumulus massifs, mackerel
   rows, roller trains, a cloud street, each seen from an inside viewpoint (in or just above the clouds).
   A LAYER is one formation's sky in four dot inks from the chain (ink-deals.ts takeChain4): ground X(m), winning ink
   A = X(m+1) (the formations), next ink B = X(m+2) (their shade and the next sky's own formations), accents
   C = X(m+3), D = X(m+4) (sunlit massif rims, wave crests, roller flecks, a few early clouds).

   Notes make formations. A note picks a piece of the layer's formation near its pitch across the frame (or under the
   pointer), preferring open sky: a compact formation (a massif, a roller train) buds outward and upward by the library's birth
   order (soft a bit, medium a good part, hard most of it and its neighbours); a spreading one (mackerel rows, street,
   deck) grows outward from the point (soft ~10 %, medium ~18 %, hard ~34 % of the frame width). Held notes keep
   growing what they started. Every formation keeps moving by its library motion: crests curl over and advance, mackerel rows lift in travelling waves (their crests take the accent inks),
   the street streams past.

   Takeover by accumulation. Each note matures the layer (maturity M). With M the formations densify (more of their
   dots show), and from M ≈ 0.72 the layer closes: unbuilt formation dots arrive, the engulfing floor rises and the
   ceiling sinks around the camera, and every dot grows toward solid, so the frame closes like a sky around you. At
   M = 1 the ground becomes A; the layer stays drawn (its A dots are now the ground's ink) and leaves one by one: its
   B formations (the next sky's clouds) stand ~10–30 s, its A pieces' shade goes in a few seconds. The next layer forms
   in the next formation (rotation, or keys 1–4) with a slow camera move to its viewpoint. Only playing moves it: in
   silence M falls back and built dots leave; nothing takes over.

   Drums live inside the 3D dots, never as a flat shape over them:
   kick, the sky near the camera leans toward you a few percent and settles back (~0.4 s), a scatter of its dots
   flicking to a lighter ink of their own deal, and the nearest depths of the formation fill in a little; snare, a
   burst of the furthest accent ink in one cloud, its dots chosen by distance in 3D (a soft-edged stipple, no disc).

   Idle life: at any moment a few percent of the dots twinkle on their own hashed clocks (a brief flip to a lighter ink
   of their deal, a blink, or a hop of about one dot spacing and back), so a sky left alone is never quite still. All in
   the vertex shader; at motion 0 the hops stop, the flips and blinks stay. Time only from frame(dt); no Math.random,
   no clocks. All GL through scenes/gl.

   In NOTE (src/core/scenes.ts 'cumulus'; the study page is sky.html on scenes/clouds), only the boundary differs:
   the canvas shows and hides with display (the host makes scene canvases display:none) and a hidden scene lets go of
   its held notes; drums are the host's pulses (pad + 0.25), the audio pulses (band + 0.5) are left alone; the
   templates ship with the app and are let go when the last scene is disposed; and the quality governor thins the far
   dots (the ones drawn at the smallest size) instead of lowering the resolution, so the sky near the camera looks the
   same at every quality. */
import type {SceneRegistryLoadHost, SceneRegistryNote, SceneRegistryScene} from '../../src/core/scene-registry.js';
import {createGLContext, type GLContext} from '../gl/context.js';
import {createProgram, type Program} from '../gl/program.js';
import {fitSurface} from '../gl/surface.js';
import {hash32} from '../gl/random.js';
import type {RGB} from './palettes.js';
import {inkRGB, type InkName} from './looks-ink.js';
import {allowedTake, contrast, cyclingInk, distinctInks, openChain, readsOn} from './ink-deals.js';
import {viewProj} from './looks.js';
import {buildTemplate, camOf, CAMS, decodeTemplate, FORMATIONS, TEMPLATE_VERSION, templateBuffers, type CamSpec, type Formation, type Template} from './sky-templates.js';

export {FORMATIONS, type Formation} from './sky-templates.js';
export const MOTION_STEPS = [0, 0.5, 1, 2, 4];

/** Where each new layer forms and what a note adds: a small seam for a library of phenomena. */
export interface FormationSource {
  /** The formation of layer m, given the one before it. */
  next(m: number, current: Formation): Formation;
  /** Every note a layer receives, after its piece has started (screen x, y 0..1, y down). */
  onNote?(info: {m: number; formation: Formation; x: number; y: number; vel: number; hard: boolean; time: number}): void;
}
export const ROTATION: FormationSource = {next: (_m, cur) => FORMATIONS[(FORMATIONS.indexOf(cur) + 1) % FORMATIONS.length]};

export interface SkySceneOptions {
  preserveDrawingBuffer?: boolean;
  seed?: number;
  /** The first layer's formation (default massifs). */
  formation?: Formation;
  /** The first layer's ground ink (default the formation's entry ground). */
  ground?: InkName;
  /** A random start (0..1) from the host: picks the seed, the first formation and a starting ground that can open a
      chain, so the sky does not open on the same colourway every time. Explicit seed/formation/ground win. */
  start?: number;
  motion?: number;
  formations?: FormationSource;
}

/* ---- tuning ---- */
const LIFE = 60;                                  // a built dot leaves this long after it was last made or fed
const SILENCE = 6, M_DECAY = 0.005;               // after SILENCE s of nothing, maturity falls this much a second
const M_NOTE = 1 / 70;                            // maturity per medium note (soft ×0.5, hard ×3)
const M_HELD = 0.006;                             // per held note per second
const CLOSE_AT = 0.64;                            // maturity where the layer starts closing
const R_SOFT = 0.18, R_MED = 0.32, R_HARD = 0.6;  // spreading pieces: radius in half-heights
const F_SOFT = 0.12, F_MED = 0.3, F_HARD = 0.6;   // compact pieces: share of the formation a note brings in
const CAM_MOVE = 8, REMNANT_LIFE = 30, SNARE_LEN = 0.12, POP_CAP = 3;
/** Kick: the near sky leans toward the camera by up to KICK_LEAN of its distance and settles back over KICK_LEN s;
    up to KICK_FLICK of its nearest dots flick to a lighter ink of their deal for a moment. The kick also fills in the
    nearest KICK_NEAR of the formation's on-screen depth (a sparse share, arriving within KICK_ARRIVE s, no front). */
const KICK_LEN = 0.4, KICK_LEAN = 0.035, KICK_FLICK = 0.25, KICK_NEAR = 0.2, KICK_ARRIVE = 0.12;
/** Snare: the burst's radius at its cloud (half-heights, as seen), turned into a world radius at the cloud's depth. */
const SNARE_R = 0.3;
/** Colour waves: the stippled width of a wave's edge (share of its radius: dots there change or not by hash, so the
    edge is a mix, not a line), the spread of each dot's moment around the front (s), and how far the cloud a wave
    passes leans toward the camera (share of its distance per half-height of push). */
const WAVE_EDGE = 0.5, WAVE_JITTER = 0.15, WAVE_LEAN = 0.5;
/** Idle life. At any moment about TWINKLE_SHARE of the drawn dots twinkle, each for TWINKLE_MIN..TWINKLE_MAX s, picked
    by hashing the dot's id and its own clock (one chance per TWINKLE_CYCLE s at its own phase): never a wave, a band or
    a pattern. A twinkle is a flip to a neighbouring ink of the dot's deal (TWINKLE_FLIP of them; the lighter one
    TWINKLE_LIGHTER of the time), a blink (TWINKLE_BLINK), or else a hop of TWINKLE_HOP dot spacings in 3D and back
    (only while the scene moves: none at motion 0). */
export const TWINKLE_SHARE = 0.03, TWINKLE_MIN = 0.15, TWINKLE_MAX = 0.5;
const TWINKLE_CYCLE = 2.5, TWINKLE_FLIP = 0.45, TWINKLE_BLINK = 0.25, TWINKLE_LIGHTER = 0.75, TWINKLE_HOP = 1.0;
/** A dot's spacing in its formation, in its own world sizes (the library packs dots at 0.8 of their pitch). */
const DOT_SPACING = 1.25;
const WINDS: [number, number][] = [[2.5, 0], [-2, 1], [3, -1], [-2.8, -0.6], [1.6, 1.4], [-3.2, 0.4]];
/** The wind carries a layer's sky as it always did for its first WIND_EASE_AFTER seconds of motion, then dies down
    (the speed eases to nothing over about a minute, the way a roller train settles), so the sky travels at most
    WIND_EASE_AFTER + WIND_SETTLE seconds of wind however long the layer lives. The camera never follows the wind: a
    layer left alone for twenty minutes would carry its whole sky out of the frame, leaving the ground ink and notes
    building where nobody could see them. The formations' own motions (crests, rows, street, packets) go on. */
export const WIND_EASE_AFTER = 120;
const WIND_SETTLE = 60;
export function windTravel(mt: number): number {
  if (!(mt > 0)) return 0;
  if (mt <= WIND_EASE_AFTER) return mt;
  return WIND_EASE_AFTER + WIND_SETTLE * (1 - Math.exp(-(mt - WIND_EASE_AFTER) / WIND_SETTLE));
}
/** The tableaux's colourways: ground, then winning, next and accent inks (the chain enters as near as the rules allow). */
const ENTRY: Record<Formation, {ground: InkName; prefer: InkName[]}> = {
  massifs: {ground: 'royal', prefer: ['skyblue', 'cream', 'sunny', 'white']},
  mackerel: {ground: 'hotpink', prefer: ['cream', 'navy', 'sunny', 'skyblue']},
  rollers: {ground: 'crimson', prefer: ['pink', 'cream', 'skyblue', 'sunny']},
  street: {ground: 'magenta', prefer: ['skyblue', 'cream', 'sunny', 'grass']}
};

/* ---- templates: built once per page in a worker, cached in IndexedDB ---- */
const temps = new Map<Formation, Template>();
const pending = new Map<Formation, Promise<Template>>();
const waiters = new Map<Formation, (t: Template) => void>();
let worker: Worker | null = null;
const CACHE = TEMPLATE_VERSION;
function cacheDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === 'undefined') return Promise.resolve(null);
  return new Promise(res => {
    try {
      const r = indexedDB.open('cumulus-sky', 1);
      r.onupgradeneeded = () => r.result.createObjectStore('t');
      r.onsuccess = () => res(r.result); r.onerror = () => res(null); r.onblocked = () => res(null);
    } catch { res(null); }
  });
}
async function cacheGet(k: Formation): Promise<Template | null> {
  const db = await cacheDb();
  if (!db) return null;
  return new Promise(res => { try { const r = db.transaction('t').objectStore('t').get(CACHE + ':' + k); r.onsuccess = () => res((r.result as Template | undefined) ?? null); r.onerror = () => res(null); } catch { res(null); } });
}
async function cachePut(k: Formation, t: Template): Promise<void> {
  const db = await cacheDb();
  if (!db) return;
  try {
    const st = db.transaction('t', 'readwrite').objectStore('t');
    st.put(t, CACHE + ':' + k);
    // Templates are large (~40 MB): drop those of older template versions.
    const keys = st.getAllKeys();
    keys.onsuccess = () => { for (const key of keys.result) if (!String(key).startsWith(CACHE + ':')) st.delete(key); };
  } catch { /* no cache */ }
}
const failers = new Map<Formation, (e: Error) => void>();
/* In the app (NOTE's scene host) the baked files ship with the app, so a template is one local fetch. Lifetime: the
   templates (~90 MB for all four) and any worker belong to the live scenes. When the last scene is disposed (the host
   retired it from its warm set) the worker stops at once and anything still loading is forgotten (`generation`); the
   templates already in memory stay RELEASE_MS more, so a scene the host reloads straight away (a film starting fresh,
   a retry after a failure, a quick switch back) finds them, then they are let go. */
let generation = 0, live = 0, releaseTimer: ReturnType<typeof setTimeout> | null = null;
const RELEASE_MS = 30000;
function arrive(k: Formation, t: Template, gen: number): void {
  if (gen !== generation) return;
  temps.set(k, t); pending.delete(k); failers.delete(k); waiters.get(k)?.(t); waiters.delete(k);
}
function fail(k: Formation, gen: number, why: string): void {
  if (gen !== generation) return;
  pending.delete(k); waiters.delete(k); failers.get(k)?.(new Error('Cumulus could not load its ' + k + ' clouds (' + why + ').')); failers.delete(k);
}
function stopWorker(): void { if (worker) { worker.onmessage = null; worker.onerror = null; worker.terminate(); worker = null; } }
/** The last scene went: stop loading now; let the templates go after RELEASE_MS unless a scene comes back. */
function retire(): void {
  stopWorker();
  generation++;
  for (const f of failers.values()) f(new Error('Cumulus was closed while its clouds loaded.'));
  pending.clear(); waiters.clear(); failers.clear();
  if (releaseTimer) clearTimeout(releaseTimer);
  releaseTimer = setTimeout(() => { releaseTimer = null; if (!live) temps.clear(); }, RELEASE_MS);
}
export function requestTemplate(k: Formation): Promise<Template> {
  const hit = temps.get(k);
  if (hit) return Promise.resolve(hit);
  const p = pending.get(k);
  if (p) return p;
  const gen = generation;
  const q = new Promise<Template>((resolve, reject) => {
    waiters.set(k, resolve); failers.set(k, reject);
    // First the baked file (sky-bake.mjs; shipped with the app), then the IndexedDB cache, then a build in a module
    // worker. Never a build on the page's own thread (it would hold the instrument for most of a minute): if the worker
    // cannot run, the scene fails to load and says so.
    void fetch(new URL('./sky-data/' + k + '.bin', import.meta.url)).then(r => (r.ok ? r.arrayBuffer() : null)).catch(() => null).then(buf => {
      const baked = buf ? decodeTemplate(buf) : null;
      if (baked) { arrive(k, baked, gen); return null; }
      return cacheGet(k);
    }).then(hit2 => {
      if (gen !== generation) return;
      if (hit2 === null && temps.get(k)) return;
      if (hit2) { arrive(k, hit2, gen); return; }
      if (typeof Worker === 'undefined') { fail(k, gen, 'no worker'); return; }
      try {
        if (!worker) {
          const w = new Worker(new URL('./sky-worker.js', import.meta.url), {type: 'module'});
          w.onmessage = (e: MessageEvent) => { const {kind, t} = e.data as {kind: Formation; t: Template}; arrive(kind, t, gen); void cachePut(kind, t); };
          w.onerror = () => { if (worker === w) stopWorker(); for (const f of [...failers.keys()]) fail(f, gen, 'the worker stopped'); };
          worker = w;
        }
        worker.postMessage({kind: k});
      } catch { fail(k, gen, 'no module worker'); }
    }).catch(() => fail(k, gen, 'unreadable'));
  });
  pending.set(k, q);
  return q;
}
void templateBuffers; void buildTemplate;

/* A template's camera never moves, and every note asks for it once per dot: build it once. */
const templateCams = new WeakMap<CamSpec, ReturnType<typeof camOf>>();
function templateCam(spec: CamSpec): ReturnType<typeof camOf> {
  let c = templateCams.get(spec);
  if (!c) templateCams.set(spec, c = camOf(spec));
  return c;
}

/* ---- per template: event dot lists, placement candidates ---- */
interface TempExtra { evDots: Int32Array[]; cands: Int32Array; pieceDots: Int32Array; nearZ: number }
const extras = new WeakMap<Template, TempExtra>();
function extraOf(t: Template): TempExtra {
  const hit = extras.get(t);
  if (hit) return hit;
  const lists: number[][] = t.events.map(() => []), cands: number[] = [], piece: number[] = [], zs: number[] = [];
  const asp = templateCam(t.cam).aspect;
  for (let i = 0; i < t.n; i++) {
    lists[t.ev[i]].push(i);
    if (t.M[i * 4 + 1] < 6) {
      piece.push(i); if (i % 37 === 0) cands.push(i);
      // The depths of the formation's dots in the frame at rest (for the kick's nearest depths).
      if (i % 7 === 0 && Math.abs(t.S[i * 3]) < asp && Math.abs(t.S[i * 3 + 1]) < 1 && t.S[i * 3 + 2] > 0) zs.push(t.S[i * 3 + 2]);
    }
  }
  zs.sort((a, b) => a - b);
  const e = {evDots: lists.map(l => Int32Array.from(l)), cands: Int32Array.from(cands), pieceDots: Int32Array.from(piece), nearZ: zs.length ? zs[Math.floor(zs.length * KICK_NEAR)] : 0};
  extras.set(t, e);
  return e;
}
const hh = (k: number, salt: number): number => hash32(k * 8 + salt) / 4294967296;

/* ---- shaders ---- */
const VERT = `#version 300 es
precision highp float;
precision highp int;
layout(location = 0) in vec4 a_p;    // world xyz, world size
layout(location = 1) in vec4 a_m;    // tone class (0 shade, 1 lit, 2 accent), motion kind, birth, density rank
layout(location = 2) in vec4 a_a;
layout(location = 3) in vec4 a_x1;
layout(location = 4) in vec4 a_x2;
layout(location = 5) in vec4 a_b;    // born, leaves, deal now + 32 · deal before, when the deal changes
uniform mat4 u_vp;
uniform vec3 u_cam, u_fwd, u_drift;
uniform float u_focal, u_minPx, u_maxPx, u_time, u_mt, u_dens, u_grow, u_close;
uniform vec3 u_ink[7];                // five dealt inks of the layer, two guest slots
uniform vec2 u_vis;                  // the visible frame's half-width and half-height in design half-heights
uniform vec4 u_wv[8];                // colour waves: age (-1 none), centre x, y (half-heights), radius
uniform float u_ws[8];               // their push (half-heights; the cloud leans toward the camera by WAVE_LEAN of it)
uniform vec2 u_rem;                  // left behind by a takeover (1), seconds since
uniform vec4 u_kick[2];              // kick: age (-1 none), lean (share of the distance), flicker share, unused
uniform vec4 u_sn;                   // snare: age (-1 none), centre x, y, z (world, before the wind)
uniform float u_snR;                 // snare: radius (world)
uniform vec4 u_tw;                   // twinkle: chance per cycle, shortest and longest twinkle (s), hop (dot spacings)
uniform float u_keep;                // share of the far dots drawn (1 = all; the quality governor lowers it)
out vec3 v_col;
uint hu(uint x) { x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; x *= 0x846ca68bu; x ^= x >> 16; return x; }
float h01(uint id, uint s) { return float(hu(id * 0x9e3779b1u + s * 0x85ebca6bu) >> 8) / 16777216.0; }
// A hash of a dot, one of its twinkle cycles and a salt.
float h3(uint id, uint c, uint s) { return float(hu(hu(id * 0x9e3779b1u + c * 0x632be5abu) + s * 0x85ebca6bu) >> 8) / 16777216.0; }
#define HIDE { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); gl_PointSize = 1.0; v_col = vec3(0.0); return; }
// A deal (0..209): its lit, shade and accent ink of the seven (lit · 30 + shade's place among the other six · 5 +
// accent's place among the other five).
vec3 dealInks(float d) {
  int di = int(d + 0.5), lit = di / 30, r = di - lit * 30, si = r / 5, ai = r - si * 5;
  int shade = si >= lit ? si + 1 : si, lo = min(lit, shade), hi = max(lit, shade), acc = ai;
  if (acc >= lo) acc++;
  if (acc >= hi) acc++;
  return vec3(float(lit), float(shade), float(acc));
}
vec3 rot(vec3 v, vec3 k, float a) { float c = cos(a), s = sin(a); return v * c + cross(k, v) * s + k * dot(k, v) * (1.0 - c); }
// The other two inks of the dot's deal (lit, shade, accent), the lighter or the darker of them by luminance.
float neighbourInk(vec3 dl, float slot, bool lighter) {
  float o1 = abs(slot - dl.x) < 0.5 ? dl.y : dl.x, o2 = abs(slot - dl.z) < 0.5 ? dl.y : dl.z;
  const vec3 LUMA = vec3(0.2126, 0.7152, 0.0722);
  bool firstLighter = dot(u_ink[int(o1 + 0.5)], LUMA) >= dot(u_ink[int(o2 + 0.5)], LUMA);
  return firstLighter == lighter ? o1 : o2;
}
void main() {
  uint id = uint(gl_VertexID);
  int kind = int(a_m.y + 0.5);
  // The dot's ink: its piece's deal (the one before until its own moment in a colour wave), by its tone class.
  float cls = a_m.x, dcur = mod(a_b.z, 256.0), dprev = floor(a_b.z / 256.0);
  vec3 dl = dealInks(u_time < a_b.w + 0.14 * h01(id, 7u) ? dprev : dcur);
  float slot = cls < 0.5 ? dl.y : cls < 1.5 ? dl.x : dl.z;
  float born = a_b.x, age = u_time - born;
  if (kind >= 6) { if (a_a.x > u_close) HIDE; age = 9.0; }
  else {
    if (!(born <= u_time && u_time < a_b.y)) HIDE;
    if (a_m.w > u_dens) HIDE;
  }
  if (u_rem.x > 0.5) {
    // Left behind: the winning ink (now the ground's) goes within a few seconds; the other inks' formations stand.
    float lt = slot < 0.5 ? 0.5 + 5.0 * h01(id, 81u) : 6.0 + 22.0 * h01(id, 82u);
    if (u_rem.y > lt) HIDE;
  }
  // Idle life: each dot gets one chance to twinkle per cycle, at its own phase; whether, when, how long and how are
  // hashed from its id and that cycle, so twinkles never line up into a wave or a band (tw: 0 flip, 1 blink, 2 hop).
  int tw = -1;
  float twu = 0.0;
  uint twc = 0u;
  if (kind != 8 && u_tw.x > 0.0) {
    float tc = u_time / ${TWINKLE_CYCLE.toFixed(2)} + h01(id, 201u);
    uint cy = uint(tc);
    if (h3(id, cy, 1u) < u_tw.x) {
      float dur = mix(u_tw.y, u_tw.z, h3(id, cy, 2u)), st = h3(id, cy, 3u) * (${TWINKLE_CYCLE.toFixed(2)} - dur), lt = fract(tc) * ${TWINKLE_CYCLE.toFixed(2)} - st;
      if (lt >= 0.0 && lt < dur) {
        float k = h3(id, cy, 4u);
        tw = k < ${TWINKLE_FLIP.toFixed(2)} ? 0 : k < ${(TWINKLE_FLIP + TWINKLE_BLINK).toFixed(2)} ? 1 : 2;
        twu = lt / dur; twc = cy;
      }
    }
  }
  if (tw == 1) HIDE;
  vec3 p = a_p.xyz;
  if (kind == 1) {
    float f = fract(a_m.z * 3.7 + 0.22 * u_mt);
    p = vec3(a_a.x, a_a.z + f * (a_a.w - a_a.z), a_a.y);
  } else if (kind == 2) {
    float T = max(a_a.y, 1e-3), tau = fract(a_a.x / T + 0.8 * u_mt / T) * T;
    p = a_x1.xyz + a_x2.xyz * tau - vec3(0.0, a_x1.w * tau * tau, 0.0);
  } else if (kind == 3) {
    // The crest curls over after it arrives (inner dots most: the curl tightens, it does not spin), and the train
    // advances downwind.
    float k = smoothstep(0.0, 7.0, age), phi = -0.9 * k * clamp(1.15 - a_a.x, 0.0, 1.0);
    p = a_x1.xyz + rot(p - a_x1.xyz, a_x2.xyz, phi);
    p += vec3(a_x2.z, 0.0, -a_x2.x) * 3.0 * min(age, 40.0);
  } else if (kind == 4) {
    float x = a_a.x, z = a_a.y, lift = 0.0;
    for (int i = 0; i < 3; i++) {
      // Packets travel toward you from the horizon, fading in far away and out as they reach you (no jump at the wrap).
      float u = mod(70.0 * u_mt + float(i) * 820.0, 2460.0) / 2460.0, zc = -2460.0 * (1.0 - u);
      float d = (z - zc + 22.0 * sin(x / 140.0)) / a_x1.y;
      lift = max(lift, exp(-d * d) * smoothstep(0.0, 0.15, u) * (1.0 - smoothstep(0.85, 1.0, u)));
    }
    p.y += a_x1.z * a_x1.x * lift;
    if (lift > 0.5 && cls > 0.5 && cls < 1.5) slot = lift > 0.85 ? dl.y : dl.z;   // crests take the piece's other inks
  } else if (kind == 5) {
    float z0 = a_x1.x, len = a_x1.y, al = z0 + mod(a_a.x - z0 - a_x1.z * u_mt, len);
    p.z = a_x1.w - al;
  } else if (kind == 6) {
    p.y -= 80.0 * (1.0 - smoothstep(0.0, 0.1, u_close - a_a.x));
  }
  if (tw == 2 && u_tw.w > 0.0) {
    // A hop of about one dot spacing in a hashed 3D direction, out and back.
    vec3 dir = vec3(h3(id, twc, 6u), h3(id, twc, 7u), h3(id, twc, 8u)) - 0.5;
    p += dir / max(length(dir), 1e-3) * a_p.w * ${DOT_SPACING.toFixed(2)} * u_tw.w * sin(3.14159265 * twu);
  }
  // The snare finds its cloud in 3D (rest place, before the wind; a curl's own rest place, as the scene measures it).
  vec3 pr = kind == 3 ? a_p.xyz : p;
  if (kind != 8) p += u_drift;
  // Arriving: condensing into place over a quarter second.
  float ar = smoothstep(0.0, 0.25, age);
  if (ar < 1.0) p += (vec3(h01(id, 1u), h01(id, 2u), h01(id, 3u)) - 0.5) * a_p.w * 10.0 * (1.0 - ar);
  vec3 rel = p - u_cam;
  float z = dot(rel, u_fwd);
  if (z < 0.5) HIDE;
  // Below full quality, a share of the far dots (those drawn at the smallest size: their own size is under the
  // minimum, so they are clamped to it) is skipped, before the expensive part; every larger dot is drawn as at full
  // quality.
  if (u_keep < 1.0 && kind != 8) {
    float px = a_p.w * u_focal / z, far = 1.0 - smoothstep(1.0 * u_minPx, 2.0 * u_minPx, px);
    if (h01(id, 97u) > mix(1.0, u_keep, far)) HIDE;
  }
  gl_Position = u_vp * vec4(p, 1.0);
  vec2 n = gl_Position.xy / gl_Position.w;
  // Drums and waves move the dots in depth, never across the frame in a shape: the cloud leans toward the camera (its
  // dots come nearer, so they spread a little and grow) and settles back, with no front travelling over the frame.
  float lean = 0.0;
  bool flick = false;
  if (kind != 8) {
    // Kick: the near sky (the dots drawn largest) leans in and settles over ~0.4 s; a hashed few of them flick to a
    // lighter ink of their deal for a moment, each at its own instant.
    float near = smoothstep(u_minPx, u_maxPx, a_p.w * u_focal / z);
    for (int k = 0; k < 2; k++) {
      float a = u_kick[k].x;
      if (a < 0.0) continue;
      lean += u_kick[k].y * near * smoothstep(0.0, 0.04, a) * (1.0 - smoothstep(0.04, ${KICK_LEN.toFixed(2)}, a));
      if (h01(id, 51u) < u_kick[k].z * near && a > 0.04 * h01(id, 52u) && a < 0.06 + 0.1 * h01(id, 53u)) flick = true;
    }
    // Colour waves: the cloud a wave passes leans in a little and settles back (~0.4 s), all of it at once with a
    // soft edge (no outward ripple, no overshoot, no wobble).
    vec2 nh = n * u_vis;
    for (int k = 0; k < 8; k++) {
      if (u_wv[k].x < 0.0) continue;
      float q = length(nh - u_wv[k].yz) / u_wv[k].w;
      if (q > 1.3) continue;
      float t = u_wv[k].x - 0.06 * h01(id, 54u), env = smoothstep(0.0, 0.1, t) * (1.0 - smoothstep(0.1, 0.5, t));
      lean += u_ws[k] * ${WAVE_LEAN.toFixed(2)} * env * (1.0 - smoothstep(0.5, 1.3, q));
    }
  }
  if (lean > 0.0) {
    lean = min(lean, 0.2);
    p = u_cam + rel * (1.0 - lean);
    z *= 1.0 - lean;
    gl_Position = u_vp * vec4(p, 1.0);
  }
  // Snare: the furthest accent in one cloud, by distance in 3D with a soft hashed falloff (no disc).
  if (u_sn.x >= 0.0) {
    float d = length(pr - u_sn.yzw) / u_snR;
    if (u_sn.x < ${SNARE_LEN.toFixed(2)} * (0.5 + 0.5 * h01(id, 42u)) && h01(id, 41u) < 0.5 * exp(-2.0 * d * d)) slot = 3.0;
  }
  // Ink flips (a twinkle or the kick's flicker): a neighbouring ink of the dot's own deal, usually the lighter.
  if (tw == 0) slot = neighbourInk(dl, slot, h3(id, twc, 5u) < ${TWINKLE_LIGHTER.toFixed(2)});
  else if (flick) slot = neighbourInk(dl, slot, true);
  gl_PointSize = kind == 8 ? u_maxPx * u_grow * (1.0 + 0.6 * smoothstep(0.0, 0.08, u_close - a_a.x)) : clamp(a_p.w * u_focal / z, u_minPx, u_maxPx) * u_grow * max(ar, 0.15);
  v_col = u_ink[int(slot + 0.5)];
}`;
const FRAG = `#version 300 es
precision mediump float;
in vec3 v_col;
out vec4 o;
void main() { o = vec4(v_col, 1.0); }`;

/* ---- the scene ---- */
interface Note { id: number; onset: number; release: number | null; ev: number; compact: boolean; sx: number; sy: number; r: number; vel: number; hard: boolean; grownAt: number; grown: number; deal: number }
interface Layer {
  kind: Formation; t: Template; m: number; vao: WebGLVertexArrayObject; bBuf: WebGLBuffer; build: Float32Array; dirty: boolean;
  M: number; Ms: number; born: number; remnant: boolean; takeAt: number; front: Float32Array; notes: Note[];
  kicks: number[]; snare: {t: number; x: number; y: number; z: number; r: number} | null; cells: Float32Array; mt: number; wind: [number, number];
  closeT: number;
  /** Share of the layer's dots (built, shown) in each of its four inks, refreshed every second. */
  share: Float64Array;
  /** Dots re-dealt by colour waves (a running count, for the checks). */
  redealt: number;
  /** The guest inks (slots 5 and 6), the slot in use, when it changes next, a pending change, every guest shown. */
  guests: InkName[]; guestSlot: number; guestT: number; guestPending: {slot: number; ink: InkName; at: number} | null; guestsSeen: InkName[];
  /** Recent colour waves for the push: start, centre (half-heights), radius, push. */
  waves: {t: number; x: number; y: number; r: number; s: number}[];
}
/** The deals: every way to give a piece three of the layer's four inks as (lit, shade, accent), lit-major (deal / 6 is
    its lit ink). Ink 0 is the winning ink X(m+1), 1 the next, 2 and 3 the two after. */
const NINK = 7, NMAIN = 5, CODE = 256;
const DEALS: [number, number, number][] = [];
for (let a = 0; a < NINK; a++) { const r1 = [...Array(NINK).keys()].filter(x => x !== a); for (const b of r1) for (const c of r1.filter(x => x !== b)) DEALS.push([a, b, c]); }
const dealOf = (lit: number, shade: number, acc: number): number => lit * 30 + (shade > lit ? shade - 1 : shade) * 5 + (acc - (acc > lit ? 1 : 0) - (acc > shade ? 1 : 0));
/** A deal converging on the winning ink: lit 0, its old lit kept as the shade (its old shade as the accent). */
function convergeDeal(d: [number, number, number]): number {
  const pick = (want: number[], not: number[]): number => want.find(x => x > 0 && x < NMAIN && !not.includes(x)) ?? [1, 2, 3, 4].find(x => !not.includes(x))!;
  const sh = pick([d[0], d[1], d[2]], [0]), ac = pick([d[1], d[2]], [0, sh]);
  return dealOf(0, sh, ac);
}
/** The open chain (ink-deals.ts openChain), entering on the formation's base ground when the rules allow a chain
    from it, otherwise on the nearest ground that does (royal cannot start one: measured). */
function startChain(ground: InkName, seed: number): {inks: InkName[]; note: string} {
  for (const g of [ground, 'crimson', 'skyblue', 'grass', 'orange', 'pink'] as InkName[]) {
    const c = openChain(g, seed, 120);
    if (c.inks.length === 120) return g === ground ? c : {inks: c.inks, note: 'no open chain from ' + ground + '; starts on ' + g};
  }
  return openChain('crimson', seed, 120);
}
/** Grounds that can open a 120-layer chain from any seed (measured: orange, crimson and pink under 0.2 s,
    skyblue and grass under 0.75 s; vermilion, magenta, hotpink, gold, sunny and royal never can). */
const START_GROUNDS: InkName[] = ['crimson', 'orange', 'pink', 'skyblue', 'grass'];
const clamp01 = (x: number): number => Math.min(1, Math.max(0, x));
const ss = (a: number, b: number, x: number): number => { const t = clamp01((x - a) / (b - a)); return t * t * (3 - 2 * t); };
const GX = 32, GY = 18;

export function create(host: SceneRegistryLoadHost, options: SkySceneOptions = {}): SceneRegistryScene {
  const canvas = host.canvas;
  const start = typeof options.start === 'number' && options.start >= 0 && options.start < 1 ? Math.floor(options.start * 4294967296) : null;
  const seed = (options.seed ?? (start === null ? 7 : hash32(start) % 100000 + 1)) >>> 0;
  const formations = options.formations ?? ROTATION;
  const first: Formation = options.formation && FORMATIONS.includes(options.formation) ? options.formation
    : start === null ? 'massifs' : FORMATIONS[hash32(start + 1) % FORMATIONS.length];
  const ground: InkName = options.ground ?? (start === null ? ENTRY[first].ground : START_GROUNDS[hash32(start + 2) % START_GROUNDS.length]);
  let chain = startChain(ground, seed);
  let ctx: GLContext | null = null, prog!: Program, broken = false;
  const staticBufs = new Map<Formation, WebGLBuffer[]>();
  let active = true, renderScale = 1, width = 1, height = 1;
  let time = 0, motion = Math.max(0, options.motion ?? 1), motionNow = motion;
  let cur: Layer | null = null, remnant: Layer | null = null, nextKind: Formation | null = null;
  let lastFeed = -1e9, pops: number[] = [], noteCount = 0, snares = 0;
  let camFrom: CamSpec = CAMS[first], camTo: CamSpec = CAMS[first], camT0 = -1e9;
  const takeovers: {t: number; m: number; formation: Formation}[] = [];
  const free: Layer[] = [];
  const stats = {dots: 0, drawn: 0, keep: 1, layer: 0, formation: '', maturity: 0, notes: 0, templates: {} as Record<string, unknown>, gl: () => ctx?.counts()};
  let inkAt = cyclingInk(chain.inks);

  function camNow(): CamSpec {
    const e = ss(0, 1, (time - camT0) / CAM_MOVE);
    const l = (a: number, b: number): number => a + (b - a) * e;
    return {pos: [l(camFrom.pos[0], camTo.pos[0]), l(camFrom.pos[1], camTo.pos[1]), l(camFrom.pos[2], camTo.pos[2])], pitch: l(camFrom.pitch, camTo.pitch), fov: l(camFrom.fov, camTo.fov), yaw: l(camFrom.yaw, camTo.yaw)};
  }
  function buffersFor(t: Template): WebGLBuffer[] {
    let b = staticBufs.get(t.kind);
    if (b) return b;
    const gl = ctx!.gl;
    b = [t.P, t.M, t.A, t.X1, t.X2].map(arr => { const buf = ctx!.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, buf); gl.bufferData(gl.ARRAY_BUFFER, arr, gl.STATIC_DRAW); return buf; });
    staticBufs.set(t.kind, b);
    stats.templates[t.kind] = {dots: t.n, buildMs: t.buildMs};
    return b;
  }
  function layerFor(kind: Formation, m: number, arriving: boolean): Layer {
    const t = temps.get(kind)!, gl = ctx!.gl, sb = buffersFor(t);
    const L: Layer = free.pop() ?? {kind, t, m, vao: ctx!.createVertexArray(), bBuf: ctx!.createBuffer(), build: new Float32Array(0), dirty: true, M: 0, Ms: 0, born: 0, remnant: false, takeAt: 0,
      front: new Float32Array(0), notes: [], kicks: [], snare: null, cells: new Float32Array(GX * GY), mt: 0, wind: [0, 0], closeT: 0, share: new Float64Array(NINK), redealt: 0, guests: [], guestSlot: 5, guestT: 0, guestPending: null, guestsSeen: [], waves: []};
    Object.assign(L, {kind, t, m, M: 0, Ms: 0, born: time, remnant: false, takeAt: 0, notes: [], kicks: [], snare: null, mt: 0, wind: WINDS[m % WINDS.length], closeT: 0});
    if (L.build.length !== t.n * 4) L.build = new Float32Array(t.n * 4);
    L.front = new Float32Array(t.events.length);
    L.cells.fill(0);
    const B = L.build;
    L.share.fill(0.2); L.share[5] = L.share[6] = 0;
    L.waves = []; L.guestSlot = 5; L.guestT = 0; L.guestPending = null;
    const g0 = pickGuest(m, [], 0); L.guests = [g0, g0]; L.guestsSeen = [g0];
    for (let i = 0; i < t.n; i++) {
      const on = t.seed[i] === 1;
      // Seeds come in coherent pieces of every ink (dealt by region and formation); the engulfing cloud is the winning ink.
      const cell = Math.floor((t.S[i * 3] + 4) * 1.3) + 40 * Math.floor((t.S[i * 3 + 1] + 2) * 1.3) + 997 * t.ev[i];
      const d = t.M[i * 4 + 1] >= 6 ? 0 : seedDeal(cell * 7 + m * 131 + 5);
      B[i * 4] = on ? (arriving ? time + 0.5 + 4 * hh(i, 9) : -1e9) : 1e9; B[i * 4 + 1] = 1e9; B[i * 4 + 2] = d + CODE * d; B[i * 4 + 3] = 0;
      if (on) mark(L, i, 1);
    }
    t.events.forEach((e, ei) => { if (e.compact) L.front[ei] = 0.12; });
    gl.bindVertexArray(L.vao);
    sb.forEach((buf, loc) => { gl.bindBuffer(gl.ARRAY_BUFFER, buf); gl.enableVertexAttribArray(loc); gl.vertexAttribPointer(loc, 4, gl.FLOAT, false, 0, 0); });
    gl.bindBuffer(gl.ARRAY_BUFFER, L.bBuf); gl.bufferData(gl.ARRAY_BUFFER, B, gl.DYNAMIC_DRAW);
    gl.enableVertexAttribArray(5); gl.vertexAttribPointer(5, 4, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    L.dirty = false;
    return L;
  }
  /** Coverage of built dots by screen cell (rest view), for preferring open sky. */
  function mark(L: Layer, i: number, w: number): void {
    const t = L.t, sx = t.S[i * 3], sy = t.S[i * 3 + 1], asp = templateCam(t.cam).aspect;
    const gx = Math.floor((sx / asp + 1) / 2 * GX), gy = Math.floor((1 - sy) / 2 * GY);
    if (gx >= 0 && gx < GX && gy >= 0 && gy < GY) L.cells[gy * GX + gx] += w * Math.min(4, t.P[i * 4 + 3] * 900 / Math.max(1, t.S[i * 3 + 2]));
  }
  const cellAt = (L: Layer, sx: number, sy: number): number => {
    const asp = 16 / 9, gx = Math.floor((sx / asp + 1) / 2 * GX), gy = Math.floor((1 - sy) / 2 * GY);
    return gx >= 0 && gx < GX && gy >= 0 && gy < GY ? L.cells[gy * GX + gx] : 0;
  };
  const isBuilt = (L: Layer, i: number): boolean => L.build[i * 4] <= time && time < L.build[i * 4 + 1];
  function make(L: Layer, i: number, born: number, deal: number): void {
    const B = L.build;
    if (B[i * 4] <= time + 2 && time < B[i * 4 + 1] && B[i * 4] > -1e8) { B[i * 4 + 1] = Math.max(B[i * 4 + 1], time + LIFE + 3 * hh(i, 7)); return; }
    if (B[i * 4] <= -1e8 && B[i * 4 + 1] >= 1e8) return;   // a seed: always there
    B[i * 4] = born; B[i * 4 + 1] = born + LIFE + 3 * hh(i, 7); B[i * 4 + 2] = deal + CODE * deal; B[i * 4 + 3] = born;
    mark(L, i, 1);
    L.dirty = true;
  }
  const dealNow = (L: Layer, i: number): number => L.build[i * 4 + 2] % CODE;
  /** A built dot changes to `deal` at time `at` (the colour wave reaching it); it keeps its place. */
  function redeal(L: Layer, i: number, deal: number, at: number): boolean {
    const B = L.build, d = B[i * 4 + 2] % CODE, shown = time < B[i * 4 + 3] ? Math.floor(B[i * 4 + 2] / CODE) : d;
    if (d === deal) return false;
    // A dot still waiting for an earlier wave keeps showing what it shows now until this one reaches it.
    B[i * 4 + 2] = deal + CODE * shown; B[i * 4 + 3] = at;
    L.dirty = true;
    return true;
  }
  /** How strongly dealing now favours the winning ink: nothing until ~60 % cover, then rising to always. */
  const winBias = (L: Layer): number => ss(CLOSE_AT - 0.1, 1.0, L.Ms);
  /** A lit ink for a new piece or wave: never `avoid` (the ink already there); the least seen ink of the four, or the
      winning ink as the layer converges. */
  function chooseLit(L: Layer, avoid: number, salt: number): number {
    if (avoid !== 0 && hh(salt, 91) < winBias(L)) return 0;
    // About one new piece or wave in eight is in the guest ink (not while the layer converges).
    if (avoid !== L.guestSlot && hh(salt, 93) < 0.125 * (1 - winBias(L))) return L.guestSlot;
    let best = -1, bs = 1e9;
    for (let k = 0; k < NMAIN; k++) {
      if (k === avoid) continue;
      const sc = L.share[k] + 0.06 * hh(salt * 4 + k, 92);
      if (sc < bs) { bs = sc; best = k; }
    }
    return best;
  }
  /** A deal with the given lit ink, its shade and accent from the other three (by salt), avoiding deal `not`. */
  /** A deal with the given lit ink, its shade and accent from the main five (by salt), avoiding deal `not`. */
  function dealWith(lit: number, salt: number, not = -1): number {
    const others = [0, 1, 2, 3, 4].filter(x => x !== lit);
    for (let tr = 0; tr < 8; tr++) {
      const h = hash32(salt * 31 + tr * 7 + 3), sh = others[h % others.length], rest = others.filter(x => x !== sh), ac = rest[(h >>> 8) % rest.length];
      const d = dealOf(lit, sh, ac);
      if (d !== not) return d;
    }
    return dealOf(lit, others[0], others[1]);
  }
  /** A seed deal: any of the main five lit, shade and accent from the others. */
  const seedDeal = (h: number): number => dealWith(hash32(h) % NMAIN, h);
  /** A guest ink for layer m: from the whole palette (white too), not in the layer's set, no look-alike of any ink in
      it, reading on its ground, and not one of `avoid` (recent guests). */
  function pickGuest(m: number, avoid: InkName[], salt: number): InkName {
    const set = [inkAt(m), ...[1, 2, 3, 4, 5].map(k => inkAt(m + k))];
    const pool: InkName[] = ['vermilion', 'orange', 'magenta', 'crimson', 'hotpink', 'pink', 'gold', 'sunny', 'grass', 'royal', 'skyblue', 'navy', 'plum', 'forest', 'cream', 'white'];
    const ok = pool.filter(c => !set.includes(c) && set.every(x => distinctInks(c, x)) && readsOn(c, set[0]) && contrast(c, set[0]) >= 1.3 && !avoid.includes(c));
    const list = ok.length ? ok : pool.filter(c => !set.includes(c) && readsOn(c, set[0]));
    return list.length ? list[hash32(m * 977 + salt * 131 + 7) % list.length] : 'white';
  }
  /** The inks of the built dots around a point (half-heights): the most common lit ink and deal, and how many. */
  function dominantAt(L: Layer, sx: number, sy: number, r: number): {lit: number; deal: number; n: number} {
    const t = L.t, pd = extraOf(t).pieceDots, lits = new Float64Array(NINK), deals = new Float64Array(DEALS.length);
    let n = 0;
    for (let j = 0; j < pd.length; j += 3) {
      const i = pd[j];
      if (!isBuilt(L, i)) continue;
      const [x, y] = screenOf(L, i);
      if (Math.abs(x - sx) > r || Math.abs(y - sy) > r || Math.hypot(x - sx, y - sy) > r) continue;
      const d = dealNow(L, i);
      n++; deals[d]++; lits[DEALS[d][0]]++;
    }
    let lit = 0, deal = 0;
    for (let k = 1; k < NINK; k++) if (lits[k] > lits[lit]) lit = k;
    for (let k = 1; k < DEALS.length; k++) if (deals[k] > deals[deal]) deal = k;
    return {lit, deal, n: n * 3};
  }
  /** A colour wave: the built dots within r of a point change to `deal`, spreading outward over ~0.45 s. */
  function wave(L: Layer, sx: number, sy: number, r: number, deal: number, lumpSeed: number, pushK = 0.05): number {
    const pd = extraOf(L.t).pieceDots;
    let n = 0;
    // Past the lumpiest edge (1.2 + 0.1) a dot cannot be in, so it needs no angle; one already in the deal stays.
    const reach = r * 1.3 * (1 + WAVE_EDGE * 0.5) + 1e-9;
    for (let j = 0; j < pd.length; j++) {
      const i = pd[j];
      if (!(L.build[i * 4] <= time + 1 && time < L.build[i * 4 + 1]) || dealNow(L, i) === deal) continue;
      const [x, y] = screenOf(L, i);
      const dx = x - sx, dy = y - sy;
      if (dx * dx + dy * dy > reach * reach) continue;
      const a = Math.atan2(dy, dx), lump = 1 + 0.2 * Math.sin(3 * a + lumpSeed) + 0.1 * Math.sin(5 * a + 2 * lumpSeed);
      const q = Math.hypot(dx, dy) / (r * lump);
      // The edge is a stippled mix (each dot's own threshold), and each dot changes near the front at its own moment.
      if (q > 1 + WAVE_EDGE * (hh(i, 4) - 0.5)) continue;
      if (redeal(L, i, deal, time + 0.45 * Math.min(1, q) + WAVE_JITTER * hh(i, 3))) n++;
    }
    L.redealt += n;
    if (n) { L.waves.push({t: time, x: sx, y: sy, r: r * 1.1, s: pushK * r}); if (L.waves.length > 8) L.waves.shift(); }
    return n;
  }
  /** The share of the layer's shown dots in each ink (for the dealing). */
  function measureShares(L: Layer): void {
    const t = L.t, pd = extraOf(t).pieceDots, c = new Float64Array(NINK), dens = 0.62 + 0.38 * ss(0.15, 0.8, L.Ms);
    let n = 0;
    for (let j = 0; j < pd.length; j += 2) {
      const i = pd[j];
      if (!isBuilt(L, i) || t.M[i * 4 + 3] > dens) continue;
      const d = DEALS[dealNow(L, i)], cl = t.M[i * 4];
      c[cl < 0.5 ? d[1] : cl < 1.5 ? d[0] : d[2]]++; n++;
    }
    for (let k = 0; k < NINK; k++) L.share[k] = n ? c[k] / n : (k < NMAIN ? 0.2 : 0);
  }
  // One pair for every answer (each caller takes its two numbers at once): a note asks for hundreds of thousands.
  const AT: [number, number] = [0, 0];
  const at = (x: number, y: number): [number, number] => { AT[0] = x; AT[1] = y; return AT; };
  /** Current screen position (half-heights, y up) of a dot of the layer, from the layer's template view (the street's
      stream moved; everything else as at rest). */
  function screenOf(L: Layer, i: number): [number, number] {
    const t = L.t;
    if (t.M[i * 4 + 1] !== 5) return at(t.S[i * 3], t.S[i * 3 + 1]);
    const c = templateCam(t.cam), z0 = t.X1[i * 4], len = t.X1[i * 4 + 1], al = z0 + ((((t.A[i * 4] - z0 - t.X1[i * 4 + 2] * L.mt) % len) + len) % len);
    const wx = t.P[i * 4], wy = t.P[i * 4 + 1], wz = t.X1[i * 4 + 3] - al;
    const rx = wx - c.pos[0], ry = wy - c.pos[1], rz = wz - c.pos[2], tanY = Math.tan(c.fovY / 2);
    const zc = rx * c.fwd[0] + ry * c.fwd[1] + rz * c.fwd[2];
    if (zc < 0.5) return at(99, 99);
    return at((rx * c.right[0] + ry * c.right[1] + rz * c.right[2]) / zc / tanY, (rx * c.up[0] + ry * c.up[1] + rz * c.up[2]) / zc / tanY);
  }
  /** Current world position (before the wind) of a dot of the layer, as screenOf sees it: the street's stream moved,
      everything else at rest. */
  function worldOf(L: Layer, i: number): [number, number, number] {
    const t = L.t;
    if (t.M[i * 4 + 1] !== 5) return [t.P[i * 4], t.P[i * 4 + 1], t.P[i * 4 + 2]];
    const z0 = t.X1[i * 4], len = t.X1[i * 4 + 1], al = z0 + ((((t.A[i * 4] - z0 - t.X1[i * 4 + 2] * L.mt) % len) + len) % len);
    return [t.P[i * 4], t.P[i * 4 + 1], t.X1[i * 4 + 3] - al];
  }
  /** A spreading piece: the event's dots within r (half-heights) of a screen point, growing outward. */
  function growAt(L: Layer, ev: number, sx: number, sy: number, r: number, spread: number, lumpSeed: number, deal: number): number {
    let made = 0;
    for (const i of extraOf(L.t).evDots[ev]) {
      const [x, y] = screenOf(L, i);
      const dx = x - sx, dy = y - sy;
      if (dx * dx + dy * dy > 1.8 * r * r) continue;   // past the lumpiest edge (1.34 r)
      const a = Math.atan2(dy, dx), lump = 1 + 0.22 * Math.sin(3 * a + lumpSeed) + 0.12 * Math.sin(5 * a + 2 * lumpSeed);
      const q = Math.hypot(dx, dy) / (r * lump);
      if (q > 1 || L.t.M[i * 4 + 1] >= 6) continue;
      make(L, i, time + 0.03 + spread * q + 0.05 * hh(i, 2), deal);
      made++;
    }
    return made;
  }
  /** A compact piece: the event's front moves on by `amt`; its dots up to the front arrive in birth order. */
  function advance(L: Layer, ev: number, amt: number, spread: number, deal: number): void {
    const f0 = L.front[ev], f1 = Math.min(1.001, f0 + amt);
    L.front[ev] = f1;
    for (const i of extraOf(L.t).evDots[ev]) {
      const b = L.t.M[i * 4 + 2];
      if (b > f1) continue;
      make(L, i, time + 0.03 + spread * clamp01((b - f0) / Math.max(1e-3, amt)) + 0.04 * hh(i, 2), deal);
    }
  }
  function build(): void {
    // One ledger per canvas: a rebuild on a restored context (a study page) lets the old one's listeners go first.
    ctx?.dispose();
    // In the app the scene host owns a lost context (host.contexts 'replace': a fresh canvas, a fresh scene), so the
    // scene only stops drawing; on a study page it rebuilds itself in place when the browser restores the context.
    const restore = host.contexts === 'replace' ? undefined : () => { broken = false; staticBufs.clear(); free.length = 0; remnant = null; const k = cur?.kind ?? first, m = cur?.m ?? 0; cur = null; build(); if (temps.get(k)) cur = layerFor(k, m, false); };
    ctx = createGLContext(canvas, {preserveDrawingBuffer: options.preserveDrawingBuffer, onLost: () => { broken = true; }, onRestored: restore});
    if (!ctx) throw new Error('Cumulus sky needs WebGL 2.');
    prog = createProgram(ctx, 'cumulus.sky', VERT, FRAG);
  }

  /* -- notes -- */
  function popOk(): boolean { pops = pops.filter(t => time - t < 1); if (pops.length >= POP_CAP) return false; pops.push(time); return true; }
  function feed(L: Layer, k: number): void { L.M = Math.min(1.02, L.M + M_NOTE * k * (L.M > 0.9 ? 0.3 : L.M > 0.8 ? 0.45 : L.M > 0.66 ? 0.7 : 1)); lastFeed = time; }
  function noteOn(note: SceneRegistryNote): void {
    if (!ctx || !cur) return;
    const L = cur, t = L.t, asp = visX;
    const vel = clamp01(note.vel ?? 0.7);
    const drum = !!note.continuous || Math.abs(note.midi - Math.round(note.midi)) > 1e-6;
    if (drum) {
      // The app's audio pulses (band + 0.5, from audio playing in a track) are not drums.
      if (Math.abs(note.midi - Math.floor(note.midi) - 0.5) < 1e-6) return;
      const pad = Math.floor(note.midi);
      if ((pad === 35 || pad === 36) && popOk()) { kick(L); return; }
      if (pad >= 37 && pad <= 40 && popOk()) snare(L);
      return;
    }
    // A note looks over every dot of the sky (several milliseconds). The first after a frame is dealt at once; the rest
    // of a chord follow, one each frame, so the page is never held for all of them together.
    // What the note adds to the sky's cover is counted now, so the sky matures at the same moment either way.
    const force = clamp01(note.vel ?? 0.7);
    feed(cur, force >= 0.88 ? 3 : force <= 0.35 ? 0.5 : 0.5 + 0.5 * clamp01((force - 0.35) / 0.35));
    if (struck || waiting.length) { waiting.push({note, at: time, mt: cur.mt, off: null}); return; }
    struck = true;
    strike(note);
  }
  const waiting: {note: SceneRegistryNote; at: number; mt: number; off: number | null}[] = [];
  let struck = false;
  /** Deal the waiting notes, `count` of them, each as of the moment it was played (its pieces' own times are kept). */
  function dealWaiting(count: number): void {
    const now = time;
    for (const w of waiting.splice(0, count)) {
      // The stream (the street's moving cloud) is read where it was then, too.
      const L = cur, mt = L?.mt ?? 0;
      time = w.at; if (L) L.mt = w.mt;
      strike(w.note);
      if (L) L.mt = mt;
      if (w.off != null) { time = w.off; release(w.note.midi); }
    }
    time = now;
  }
  /** A pitched note's clouds: where it lands, what it re-colours and what it grows. */
  function strike(note: SceneRegistryNote): void {
    if (!cur) return;
    const L = cur, t = L.t, asp = visX;
    const vel = clamp01(note.vel ?? 0.7);
    noteCount++;
    const hard = vel >= 0.88, soft = vel <= 0.35, mid = clamp01((vel - 0.35) / 0.35);
    const tx = note.positioned && note.x != null ? (note.x * 2 - 1) * asp : (-0.85 + 1.7 * clamp01((note.midi - 36) / 60)) * asp;
    const ty = note.positioned && note.y != null ? (1 - note.y * 2) * visY : 0;
    const ex = extraOf(t);
    // How built a cell is, relative to the busiest quarter of the frame (open sky first, early in a layer).
    const sorted = Array.from(L.cells).sort((a, b) => b - a), cellRef = Math.max(1, sorted[Math.floor(sorted.length / 4)]);
    let best = 1e9, pick = -1;
    for (let j = 0; j < ex.cands.length; j++) {
      const i = ex.cands[j], [sx, sy] = screenOf(L, i);
      if (Math.abs(sx) > asp * 0.92 || Math.abs(sy) > visY * 0.92) continue;
      const compact = t.events[t.ev[i]].compact, front = compact ? L.front[t.ev[i]] : 0;
      let s = Math.abs(sx - tx) * 1.1 + (note.positioned ? Math.abs(sy - ty) * 1.1 : 0.15 * Math.abs(sy)) + 0.5 * Math.min(1, cellAt(L, sx, sy) / cellRef) + 0.25 * hh(noteCount * 131 + j, 5);
      if (isBuilt(L, i)) s += 0.35 - 0.6 * ss(0.2, 0.45, L.Ms);   // early, open sky first; later, cloud (to re-colour it)
      if (compact && front >= 1) s += 0.6;
      if (s < best) { best = s; pick = i; }
    }
    if (pick < 0) return;
    const ev = t.ev[pick], [sx, sy] = screenOf(L, pick), compact = t.events[ev].compact;
    const r = hard ? R_HARD : soft ? R_SOFT : R_SOFT + (R_MED - R_SOFT) * mid;
    // Colour: the note deals its own inks. Where there is cloud already, a colour wave re-deals it to an ink it does
    // not have (spreading over 15 / 30 / 50 % of the frame width, soft / medium / hard, and staying); where the sky is
    // open the new piece arrives in that deal. As the layer converges the deals lean to the winning ink.
    const rw = (hard ? 0.5 : soft ? 0.15 : 0.15 + 0.15 * mid) * asp;
    const dom = dominantAt(L, sx, sy, rw), there = dom.n > 30;
    let lit = chooseLit(L, there ? dom.lit : -1, noteCount * 17 + L.m);
    if (there && lit === dom.lit) lit = (lit + 1) % 4;
    const deal = there && lit === 0 && dom.lit === 0 ? dealWith(0, noteCount * 13 + L.m, dom.deal) : dealWith(lit, noteCount * 13 + L.m, there ? dom.deal : -1);
    const N: Note = {id: note.midi, onset: time, release: null, ev, compact, sx, sy, r, vel, hard, grownAt: time, grown: r, deal};
    L.notes.push(N);
    const waved = there ? wave(L, sx, sy, rw, deal, noteCount * 0.9, hard ? 0.09 : soft ? 0.025 : 0.025 + 0.035 * mid) : 0;
    lastNote = {t: time, ev, compact, n: dom.n, domLit: dom.lit, lit, deal, waved, sx, sy};
    if (compact) {
      advance(L, ev, hard ? F_HARD : soft ? F_SOFT : F_SOFT + (F_MED - F_SOFT) * mid, hard ? 0.9 : 0.6, deal);
      if (hard) {
        // A cluster: the nearest other formations rise too, each in its own inks.
        const others = t.events.map((e, ei) => ({ei, e})).filter(o => o.e.compact && o.ei !== ev).slice(0, 2);
        others.forEach((o, k) => advance(L, o.ei, 0.4, 0.9, dealWith(chooseLit(L, lit, noteCount * 5 + k), noteCount * 11 + k)));
      }
    } else {
      growAt(L, ev, sx, sy, r, hard ? 0.55 : 0.4, noteCount * 1.7, deal);
      if (hard) t.events.forEach((e, ei) => { if (ei !== ev && !e.compact && !e.name.startsWith('engulf')) growAt(L, ei, sx, sy, r * 0.8, 0.55, noteCount * 2.3, deal); });
    }
    formations.onNote?.({m: L.m, formation: L.kind, x: (sx / asp + 1) / 2, y: (1 - sy / visY) / 2, vel, hard, time});
  }
  function release(id: number): void {
    if (cur) for (const N of cur.notes) if (N.id === id && N.release == null) N.release = Math.max(time, N.onset + 0.35);
  }
  function noteOff(id: number): void {
    for (const w of waiting) if (w.note.midi === id && w.off == null) w.off = time;
    release(id);
  }
  /** Kick: the near sky leans in (the shader, u_kick) and the formation's nearest depths in the frame fill in a little:
      a sparse share of its dots there, each its own depth threshold (no edge) and arriving at its own moment (no front). */
  function kick(L: Layer): void {
    L.kicks.push(time); if (L.kicks.length > 2) L.kicks.shift();
    const t = L.t, ex = extraOf(t), deal = dealWith(chooseLit(L, -1, time * 60 + 3), Math.floor(time * 60) + 9);
    for (const i of ex.pieceDots) {
      if (hh(i, 22) > 0.3) continue;
      if (t.S[i * 3 + 2] > ex.nearZ * (0.8 + 0.4 * hh(i, 21))) continue;
      const [sx, sy] = screenOf(L, i);
      if (Math.abs(sx) > visX * 1.05 || Math.abs(sy) > visY * 1.05) continue;
      make(L, i, time + KICK_ARRIVE * hh(i, 23), deal);
    }
    feed(L, 0.35);
  }
  /** Snare: a burst of the furthest accent in one cloud near the middle, its dots by distance in 3D (a soft falloff). */
  function snare(L: Layer): void {
    snares++;
    const t = L.t, ex = extraOf(t);
    const j = hash32(snares * 29 + 7) % ex.cands.length;
    let pick = ex.cands[j];
    // The burst is measured in 3D around its cloud, so it needs a cloud that is there (a built dot) and in front (the
    // dots are drawn far to near): the nearest built one of the candidates near the middle; else any place near the
    // middle, as before.
    let middle = -1, nearest = -1;
    for (let k = 0; k < 40; k++) {
      const c = ex.cands[(j + k * 97) % ex.cands.length], [x, y] = screenOf(L, c);
      if (!(Math.abs(x) < 0.5625 * visX && Math.abs(y) < 0.6 * visY)) continue;
      if (middle < 0) middle = c;
      if (isBuilt(L, c) && (nearest < 0 || t.S[c * 3 + 2] < t.S[nearest * 3 + 2])) nearest = c;
    }
    if (nearest >= 0) pick = nearest; else if (middle >= 0) pick = middle;
    const c = worldOf(L, pick), R = SNARE_R * Math.max(1, t.S[pick * 3 + 2]) * Math.tan(templateCam(t.cam).fovY / 2);
    L.snare = {t: time, x: c[0], y: c[1], z: c[2], r: R};
    let n = 0;
    for (const i of ex.evDots[t.ev[pick]]) {
      const w = worldOf(L, i), d = Math.hypot(w[0] - c[0], w[1] - c[1], w[2] - c[2]) / R;
      if (d > 2 || hh(i, 11 + (snares % 5)) > 0.12 * Math.exp(-2 * d * d) || n > 1500) continue;
      if (isBuilt(L, i)) continue;
      make(L, i, time + 0.08 * hh(i, 13), dealWith(4, snares));
      n++;
    }
    feed(L, 0.25);
  }

  /* -- the layer, every frame -- */
  let autoT = 0, shareT = 1;
  let lastNote: Record<string, unknown> = {};
  function tick(dt: number): void {
    const L = cur!;
    L.mt += dt * motionNow;
    if (remnant) remnant.mt += dt * motionNow;
    let held = 0;
    for (const N of L.notes) {
      if (!(N.release == null || N.release > time)) continue;
      held++;
      // Held notes keep growing what they started: a massif broadens and piles up, a field keeps spreading (to twice its size).
      if (time - N.onset < 0.5 || time - N.grownAt < 0.25) continue;
      N.grownAt = time;
      if (N.compact) advance(L, N.ev, 0.025, 0.25, N.deal);
      else { const r = N.r * (1 + Math.min(1, (time - N.onset - 0.5) / 4)); if (r > N.grown + 1e-4) { N.grown = r; growAt(L, N.ev, N.sx, N.sy, r, 0.25, N.onset, N.deal); } }
    }
    L.notes = L.notes.filter(N => N.release == null || N.release > time || time - N.onset < 2);
    if (held) { L.M = Math.min(1.02, L.M + M_HELD * dt * Math.min(2, held)); lastFeed = time; }
    // The guest ink changes every ~10 s of playing. It alternates between two slots: the slot about to take the new
    // guest first hands its pieces to the main inks (a short colour wave), then changes colour once they are gone.
    if (time - lastFeed < 2) L.guestT += dt;
    if (L.guestT >= 10 && !L.guestPending) {
      L.guestT = 0;
      const slot = L.guestSlot === 5 ? 6 : 5, ink = pickGuest(L.m, [...L.guests, ...L.guestsSeen.slice(-3)], L.guestsSeen.length);
      const pd = extraOf(L.t).pieceDots;
      for (let j = 0; j < pd.length; j++) {
        const i = pd[j], d = DEALS[dealNow(L, i)];
        if (d[0] !== slot && d[1] !== slot && d[2] !== slot) continue;
        const rep = (x: number): number => (x === slot ? [0, 1, 2, 3, 4].find(y => !d.includes(y))! : x);
        redeal(L, i, dealOf(rep(d[0]), rep(d[1]), rep(d[2])), time + 0.8 * hh(i, 61));
      }
      L.guestPending = {slot, ink, at: time + 1.2};
    }
    if (L.guestPending && time >= L.guestPending.at) {
      L.guests[L.guestPending.slot - 5] = L.guestPending.ink; L.guestSlot = L.guestPending.slot;
      if (!L.guestsSeen.includes(L.guestPending.ink)) L.guestsSeen.push(L.guestPending.ink);
      L.guestPending = null;
    }
    if (time - lastFeed > SILENCE) L.M = Math.max(0, L.M - M_DECAY * dt);
    L.Ms += (L.M - L.Ms) * (1 - Math.exp(-dt / 0.8));
    // Closing: the formation's unbuilt dots arrive (a few each quarter second), so it completes and merges.
    const close = ss(CLOSE_AT, 1.0, L.Ms);
    autoT += dt;
    if (close > 0 && autoT >= 0.25) {
      autoT = 0;
      const t = L.t, pd = extraOf(t).pieceDots;
      for (let j = 0; j < pd.length; j++) {
        const i = pd[j];
        // Coherent pieces (by region and formation) converge on the winning ink as the layer closes; about one in seven
        // keeps its own inks and is left standing on the new ground.
        const cell = Math.floor((t.S[i * 3] + 4) * 1.6) + 50 * Math.floor((t.S[i * 3 + 1] + 2) * 1.6) + 997 * t.ev[i], piece = hh(cell + L.m * 7919, 55);
        const conv = piece < close * 0.86;
        if (hh(i, 31) < close && L.build[i * 4] >= 1e8) make(L, i, time + 0.25 * hh(i, 32), conv ? dealWith(0, cell) : seedDeal(cell * 3 + L.m));
        else if (conv && isBuilt(L, i)) {
          const d = DEALS[dealNow(L, i)];
          if (d[0] !== 0) redeal(L, i, convergeDeal(d), time + 0.6 * hh(cell, 56) + 0.1 * hh(i, 57));
        }
      }
    }
    shareT += dt;
    if (shareT >= 1) { shareT = 0; measureShares(L); }
    if (remnant && time - remnant.takeAt > REMNANT_LIFE) { free.push(remnant); remnant = null; }
    if (L.M >= 1 && L.Ms >= 0.995) takeover();
  }
  function takeover(): void {
    const old = cur!;
    if (remnant) free.push(remnant);
    old.remnant = true; old.takeAt = time; old.notes = []; old.snare = null; old.kicks = [];
    remnant = old;
    let kind = nextKind ?? formations.next(old.m + 1, old.kind);
    nextKind = null;
    if (!temps.get(kind)) kind = FORMATIONS.find(k => temps.get(k)) ?? old.kind;
    camFrom = camNow(); camTo = CAMS[kind]; camT0 = time;
    cur = layerFor(kind, old.m + 1, true);
    takeovers.push({t: time, m: cur.m, formation: kind});
  }

  /* -- draw -- */
  function drawLayer(L: Layer, gl: WebGL2RenderingContext): void {
    const close = L.remnant ? 1 : ss(CLOSE_AT, 1.0, L.Ms);
    const grow = L.remnant ? 1 + 0.8 * (1 - ss(0, 6, time - L.takeAt)) : 1 + 0.8 * Math.pow(ss(0.8, 1.0, L.Ms), 1.3);
    prog.set('u_dens', L.remnant ? 1 : 0.62 + 0.38 * ss(0.15, 0.8, L.Ms));
    prog.set('u_grow', grow);
    prog.set('u_close', close);
    prog.set('u_mt', L.mt);
    const wt = windTravel(L.mt);
    prog.set('u_drift', [L.wind[0] * wt, 0, L.wind[1] * wt]);
    prog.set('u_rem', [L.remnant ? 1 : 0, time - L.takeAt]);
    const inks = new Float32Array(NINK * 3);
    for (let s = 0; s < NMAIN; s++) inks.set(inkRGB(inkAt(L.m + 1 + s)), s * 3);
    inks.set(inkRGB(L.guests[0]), 15); inks.set(inkRGB(L.guests[1]), 18);
    prog.set('u_ink', inks);
    L.waves = L.waves.filter(w => time - w.t < 1.2);
    const WV = new Float32Array(32).fill(-1), WS = new Float32Array(8);
    L.waves.forEach((w, k) => { WV.set([time - w.t, w.x, w.y, w.r], k * 4); WS[k] = w.s; });
    prog.set('u_wv', WV); prog.set('u_ws', WS);
    const K = new Float32Array(8).fill(-1);
    L.kicks = L.kicks.filter(k => time - k < KICK_LEN);
    L.kicks.forEach((k, i) => K.set([time - k, KICK_LEAN, KICK_FLICK, 0], i * 4));
    prog.set('u_kick', K);
    if (L.snare && time - L.snare.t > SNARE_LEN) L.snare = null;
    prog.set('u_sn', L.snare ? [time - L.snare.t, L.snare.x, L.snare.y, L.snare.z] : [-1, 0, 0, 0]);
    prog.set('u_snR', L.snare ? L.snare.r : 1);
    if (L.dirty) { gl.bindBuffer(gl.ARRAY_BUFFER, L.bBuf); gl.bufferSubData(gl.ARRAY_BUFFER, 0, L.build); L.dirty = false; }
    gl.bindVertexArray(L.vao);
    gl.drawArrays(gl.POINTS, 0, L.t.n);
    stats.drawn += L.t.n;
  }
  let groundNow: RGB = [0, 0, 0], keep = 1;
  /* Cover framing. The templates are sampled for a 16:9 design frame (camera aspect): nothing exists beyond its sides.
     A canvas narrower than that keeps the design's vertical field of view (its sides crop); a wider one keeps the
     design's horizontal field of view (its top and bottom crop), so the camera never sees past the formations or the
     closing lens. visX, visY: the visible frame's half-width and half-height in design half-heights (the units of the
     templates' rest positions, notes, waves and drums); frameW: the design frame's width in pixels (dot sizes follow
     it). At exactly 16:9 all of this is the design view. */
  let visX = 16 / 9, visY = 1, frameW = 1;
  function frameCamera(c: ReturnType<typeof camOf>): ReturnType<typeof camOf> {
    const a = width / height, d = c.aspect;
    if (a >= d) { visX = d; visY = d / a; frameW = width; return {...c, fovY: 2 * Math.atan(Math.tan(c.fovY / 2) * d / a)}; }
    visX = a; visY = 1; frameW = height * d;
    return c;
  }
  /** The host's quality scale for this scene (the governor's; 1 when it has none). */
  function qualityScale(): number { const s = Number(host.quality?.scale); return Number.isFinite(s) && s > 0 ? Math.min(1, s) : 1; }
  function render(): void {
    if (!ctx || broken) return;
    const gl = ctx.gl;
    // The study's resolution (pixel ratio up to 2) at every quality; the governor's scale thins the far dots instead.
    const surface = fitSurface(canvas, {cap: 2, maxMegapixels: 40});
    width = surface.width; height = surface.height;
    gl.viewport(0, 0, width, height);
    gl.disable(gl.BLEND); gl.disable(gl.DEPTH_TEST);
    stats.drawn = 0;
    const g = inkRGB(cur ? inkAt(cur.m) : chain.inks[0]);
    groundNow = g;
    gl.clearColor(g[0], g[1], g[2], 1); gl.clear(gl.COLOR_BUFFER_BIT);
    if (!cur) return;
    const cam = frameCamera(camOf(camNow()));
    prog.use();
    prog.set('u_vp', viewProj(cam, width / height));
    prog.set('u_cam', cam.pos); prog.set('u_fwd', cam.fwd);
    prog.set('u_focal', (height / 2) / Math.tan(cam.fovY / 2));
    prog.set('u_minPx', Math.max(1, 0.0012 * frameW)); prog.set('u_maxPx', 0.0039 * frameW);
    prog.set('u_vis', [visX, visY]);
    prog.set('u_time', time);
    const q = Math.min(renderScale, qualityScale());
    keep = q >= 0.999 ? 1 : Math.min(1, Math.max(0.25, 1.5 * q - 0.5));
    prog.set('u_keep', keep); stats.keep = Math.round(keep * 100) / 100;
    // Idle life: the chance per cycle that gives TWINKLE_SHARE at any moment; hops only while the scene moves.
    prog.set('u_tw', [TWINKLE_SHARE * TWINKLE_CYCLE / ((TWINKLE_MIN + TWINKLE_MAX) / 2), TWINKLE_MIN, TWINKLE_MAX, TWINKLE_HOP * clamp01(motionNow)]);
    if (remnant) drawLayer(remnant, gl);
    drawLayer(cur, gl);
    gl.bindVertexArray(null);
    stats.layer = cur.m; stats.formation = cur.kind; stats.maturity = Math.round(cur.Ms * 1000) / 1000; stats.notes = cur.notes.length; stats.dots = cur.t.n + (remnant?.t.n ?? 0);
  }

  build();
  live++; let disposed = false;
  if (releaseTimer) { clearTimeout(releaseTimer); releaseTimer = null; }
  for (const k of FORMATIONS) requestTemplate(k).catch(() => {});
  const ready = requestTemplate(first).then(() => undefined);

  const scene: SceneRegistryScene = {
    frame(seconds: number) {
      if (!active) return;
      struck = false;
      if (waiting.length) { dealWaiting(Math.ceil(waiting.length / 4)); struck = true; }
      const dt = Math.min(0.25, Math.max(0, Number.isFinite(seconds) ? seconds : 0));
      time += dt;
      motionNow += (motion - motionNow) * (1 - Math.exp(-dt / 0.5));
      if (Math.abs(motion - motionNow) < 1e-4) motionNow = motion;
      if (!cur && ctx && temps.get(first)) cur = layerFor(first, 0, false);
      if (cur) tick(dt);
      render();
    },
    ready,
    /** A film draws faster than the cloud files load: no frame is drawn before all four are here. */
    prepareFilmFrame: async () => { await ready; await Promise.allSettled(FORMATIONS.map(k => requestTemplate(k))); },
    noteOn,
    noteOff,
    setActive(on: boolean) {
      // The host makes scene canvases display:none and shows the current one; a hidden scene stops (frame returns) and
      // lets go of its held notes (their noteOffs do not reach a hidden scene; the host replays notes still held when
      // it shows again).
      active = !!on;
      canvas.style.display = active ? 'block' : 'none';
      if (!active) { dealWaiting(waiting.length); struck = false; }
      if (!active && cur) for (const N of cur.notes) if (N.release == null) N.release = time;
      return active;
    },
    setRenderScale(scale: number) { renderScale = Math.min(1, Math.max(0.25, scale || 1)); },
    dispose() {
      if (disposed) return;
      disposed = true; active = false; waiting.length = 0;
      ctx?.dispose(); ctx = null; staticBufs.clear(); free.length = 0; remnant = null; cur = null;
      if (--live <= 0) { live = 0; retire(); }
    },
    actions: {
      time: () => time,
      prepare: () => Promise.all(FORMATIONS.map(k => requestTemplate(k))).then(() => true),
      motion: (m?: unknown) => {
        if (typeof m === 'number' && Number.isFinite(m)) motion = Math.min(8, Math.max(0, m));
        else if (m === 'up') motion = MOTION_STEPS.find(v => v > motion + 1e-6) ?? MOTION_STEPS[MOTION_STEPS.length - 1];
        else if (m === 'down') motion = [...MOTION_STEPS].reverse().find(v => v < motion - 1e-6) ?? 0;
        return motion;
      },
      /** Testing: the current layer finishes its takeover now (over a few seconds). */
      takeover: () => { if (cur) { cur.M = 1.02; lastFeed = time; } return cur?.m ?? -1; },
      next: () => { if (cur) { cur.M = 1.02; lastFeed = time; } return cur?.m ?? -1; },
      /** The next layer's formation: a name or 1–4 (massifs, mackerel, rollers, street); null: the rotation. */
      place: (p: unknown) => {
        const v = typeof p === 'number' ? FORMATIONS[Math.round(p) - 1] : typeof p === 'string' ? p as Formation : null;
        nextKind = v && FORMATIONS.includes(v) ? v : null;
        return nextKind;
      },
      chain: () => ({inks: chain.inks.slice(), note: chain.note}),
      take: () => cur ? {m: cur.m, formation: cur.kind, M: cur.M, Ms: cur.Ms, close: ss(CLOSE_AT, 1, cur.Ms), ground: inkAt(cur.m), inks: [1, 2, 3, 4, 5].map(s => inkAt(cur!.m + s)), guests: cur.guests.slice(), guestsSeen: cur.guestsSeen.slice(),
        remnant: remnant ? {m: remnant.m, since: time - remnant.takeAt} : null, takeovers: takeovers.map(t => ({...t})), groundRGB: groundNow.map(v => Math.round(v * 255))} : null,
      /** Study only: the inks that may be on screen now, the ground first, and which are outside the ground's pair list. */
      palette: () => {
        if (!cur) return null;
        const names = [inkAt(cur.m), ...[1, 2, 3, 4, 5].map(s => inkAt(cur!.m + s)), ...cur.guests];
        if (remnant) { for (const s of [2, 3, 4, 5]) names.push(inkAt(remnant.m + 1 + s)); names.push(...remnant.guests); }
        const uniq = [...new Set(names)];
        const ok = allowedTake(uniq[0]);
        return {names: uniq, rgb: uniq.map(n => inkRGB(n).map(v => Math.round(v * 255))), outside: uniq.slice(1).filter(n => !ok.includes(n)), contrast: uniq.slice(1).map(n => Math.round(contrast(n, uniq[0]) * 100) / 100)};
      },
      /** Study only: every formation of the layer arrived up to birth `f` (compact) and fully (spreading), at once. */
      reveal: (f: unknown) => {
        if (!cur) return 0;
        const L = cur, t = L.t, ff = Number(f);
        for (let i = 0; i < t.n; i++) {
          if (t.M[i * 4 + 1] >= 6) continue;
          const ok = t.events[t.ev[i]].compact ? t.M[i * 4 + 2] <= ff : true;
          L.build[i * 4] = ok ? time - 1 : 1e9; L.build[i * 4 + 1] = 1e9;
        }
        L.dirty = true;
        return ff;
      },
      /** Study only: share of the layer's built dots whose ink changed (a colour wave or convergence) in (t0, now]. */
      changed: (t0: unknown) => {
        if (!cur) return 0;
        const L = cur, pd = extraOf(L.t).pieceDots, since = Number(t0);
        let n = 0, ch = 0;
        for (let j = 0; j < pd.length; j++) {
          const i = pd[j];
          if (!isBuilt(L, i)) continue;
          n++;
          const c = L.build[i * 4 + 2];
          if (c % CODE !== Math.floor(c / CODE) && L.build[i * 4 + 3] > since && L.build[i * 4 + 3] <= time) ch++;
        }
        return {built: n, changed: ch, share: n ? ch / n : 0};
      },
      shares: () => cur ? Array.from(cur.share) : null,
      lastNote: () => lastNote,
      built: () => { if (!cur) return 0; let n = 0; for (let i = 0; i < cur.t.n; i++) if (isBuilt(cur, i)) n++; return Math.round(n / cur.t.n * 10000) / 10000; },
      /** Restart from a formation's first layer (and its entry colourway). */
      restart: (f?: unknown) => {
        const k = typeof f === 'string' && FORMATIONS.includes(f as Formation) ? f as Formation : first;
        chain = startChain(ENTRY[k].ground, seed);
        inkAt = cyclingInk(chain.inks);
        if (cur) free.push(cur); if (remnant) free.push(remnant);
        cur = null; remnant = null; takeovers.length = 0; camFrom = camTo = CAMS[k]; camT0 = -1e9;
        if (temps.get(k)) cur = layerFor(k, 0, false);
        return k;
      }
    },
    stats
  };
  return scene;
}
