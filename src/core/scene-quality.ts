/* Adaptive scene quality policy is required shared Rust. This facade retains
   the browser's live policy objects and active-scene scale binding. */
export interface SceneQualityPolicy {
  warmup: number; window: number; gap: number; min: number; down: number; up: number; recover: number;
  /** Slow windows in a row before the governor engages (unless engaged from the start). */
  engage?: number;
  engaged?: boolean;
  slow(refresh: number): number;
  fast(refresh: number): number;
}
export interface SceneQualityOptions {
  /** Touch or low-memory: engaged from the start. */
  constrained?: boolean;
  hidden?(): boolean;
}
export interface SceneQualityController {
  readonly backend?: 'rust';
  dispose?(): void;
  readonly scale: number;
  readonly ratio: number;
  readonly engaged: boolean;
  /** A frame interval in seconds; true when the scale changed. */
  step(dt: number): boolean;
  restart(): void;
}
export interface SceneQualityGovernor {
  readonly backend?: 'rust';
  dispose?(): void;
  readonly scale: number;
  readonly engaged?: boolean;
  /** A frame interval in milliseconds. */
  sample(ms: number): void;
  restart(): void;
  mode: 'fixed' | 'auto';
}
export interface NoteSceneQualityApi {
  readonly policies: Record<string, SceneQualityPolicy>;
  controller(name: string, max: number, options?: SceneQualityOptions): SceneQualityController;
  /** mode: 'off', 'auto' (or empty) or a fixed scale 0.5..1. */
  create(options?: SceneQualityOptions & {mode?: string | number | null}): SceneQualityGovernor;
  bind(quality: {readonly scale: number} | null): void;
  /** The scale of the scene now on screen. */
  readonly scale: number;
}

export interface SceneQualityBackend {
  readonly backend: 'rust';
  readonly policies: Record<string, SceneQualityPolicy>;
  controller(policy: SceneQualityPolicy, max: number, options: SceneQualityOptions): SceneQualityController;
  create(options: SceneQualityOptions & {mode?: string | number | null}, policy: () => SceneQualityPolicy): SceneQualityGovernor;
}
let backend: SceneQualityBackend | undefined, used = false;
const policyValues: Record<string, SceneQualityPolicy> = {};
function required(): SceneQualityBackend {
  if (!backend) throw new Error('The Rust scene quality model has not been initialized.');
  used = true; return backend;
}
// Stable public metadata cannot silently appear empty during eager imports.
const policies = new Proxy(policyValues, {
  get(target, key, receiver) { required(); return Reflect.get(target, key, receiver); },
  ownKeys(target) { required(); return Reflect.ownKeys(target); },
  getOwnPropertyDescriptor(target, key) { required(); return Reflect.getOwnPropertyDescriptor(target, key); },
  has(target, key) { required(); return Reflect.has(target, key); },
});
export function installRustSceneQuality(next: SceneQualityBackend): void {
  if (used) throw new Error('The Rust scene quality model is already in use.');
  if (next.backend !== 'rust') throw new Error('The Rust scene quality model is required.');
  for (const key of Object.keys(policyValues)) delete policyValues[key];
  Object.assign(policyValues, next.policies); backend = next;
}
export function sceneQualityBackend(): 'rust' { return required().backend; }
let source: {readonly scale: number} | null = null;
/** A film is being made (src/core/film.ts): every governor and controller holds its scale (a film frame's interval is the
    film's, not the display's: read as slow, it would lower the film's quality). */
let held = false;
export function holdSceneQuality(on: boolean): void {
  held = on;
  // `published` is declared below; this runs only after the module has loaded.
  const p = pictureQuality();
  publish({...p, level: on ? 'held' : p.reason === 'fixed' ? 'fixed' : p.scale < 1 ? 'reduced' : 'full'});
}
function holding<T extends SceneQualityGovernor | SceneQualityController>(inner: T, step: 'sample' | 'step'): T {
  return new Proxy(inner, {
    get(target, key) {
      if (key === step) return (value: number) => held ? false : (target as unknown as Record<string, (v: number) => unknown>)[step](value);
      const v = Reflect.get(target, key, target);
      // A fixed property (the Rust model's `dispose`, `backend`) must be handed back as it is: a Proxy that returns
      // anything else for one throws a TypeError.
      const d = Reflect.getOwnPropertyDescriptor(target, key);
      if (d && !d.configurable && !d.writable && 'value' in d) return v;
      return typeof v === 'function' ? (v as (...a: unknown[]) => unknown).bind(target) : v;
    },
    set(target, key, value) { return Reflect.set(target, key, value, target); },
  });
}
/* ===== The picture governor's own layer (docs/web/WEB-SPEED.md, "Picture cost pass, 2026-11-22")

   The Rust model above steps the scale from the MEAN frame interval over 2 s windows: it misses hitches and cannot hear
   the audio. Around every automatic governor (create() with mode 'auto') this layer adds a second, faster limit, the
   `hitch` scale, from three inputs:
   - long frames: a drawn frame longer than LONG times the median interval of the previous window (a frame that missed
     about two refreshes or more; gaps over the Rust policy's 200 ms are pauses and are ignored, as there);
   - audio pressure: reportPicturePressure({audio: 'strained'}) from the host (the web worklet's overload relief; the
     desktop engine's overrun/late-note counters once Rust publishes them: src/core/picture-pressure.ts);
   - the take: while a take records (reportPicturePressure({take: 'recording'})) it steps down sooner and back up later.
   Windows are 1 s of drawn frames. A window is rough when it has ROUGH long frames (ROUGH_RECORDING while recording) or
   any frame while the audio was strained. STEPS rough windows in a row (1 while recording, and 1 when the audio was
   strained in it: the picture gives way before the web's relief sheds voices, src/web/relief.js) lower the scale by DOWN from
   what is drawn now, to the policy floor; CALM calm windows in a row (CALM_RECORDING while recording) raise the hitch
   scale by UP, back to 1. Long frames are not counted during the first WARMUP ms after the governor is made or restarted
   (a scene's own loading hitches). The scale drawn is min(Rust scale, hitch scale): with no long frames and no
   pressure the hitch scale stays 1, so full quality is exactly what it was.

   The layer's state is one value per governor; the inputs are one value for the page (`pressure`, set only through
   reportPicturePressure). What is published (pictureQuality(), observePictureQuality()) is the state of the governor
   that drew last, its level and the reason the scale last moved. */
export const PICTURE_POLICY = {warmup: 3000, window: 1000, gap: 200, long: 2.5, rough: 3, roughRecording: 2,
  steps: 2, stepsRecording: 1, stepsStrained: 1, calm: 8, calmRecording: 16, down: .1, up: .05, min: .5} as const;
export type PicturePolicy = {readonly [K in keyof typeof PICTURE_POLICY]: number};
/** The audio's state as the host reports it: 'strained' while the engine cannot keep up (or just missed a deadline). */
export type AudioPressure = 'clear' | 'strained';
/** Whether a take is recording (the transport's recording or overdubbing phase). */
export type TakePhase = 'idle' | 'recording';
export interface PicturePressure { readonly audio: AudioPressure; readonly take: TakePhase }
/** full: drawn at the scene's own resolution; reduced: an automatic governor lowered it; fixed: ?quality=off or a
    number; held: a film is being made (every governor keeps its scale). */
export type PictureLevel = 'full' | 'reduced' | 'fixed' | 'held';
/** Why the scale last moved: frame-time (the Rust model's mean), long-frames, audio-pressure, recording (a step only
    the recording thresholds made), recovered (a step back up), fixed (a fixed mode), none (it has not moved). */
export type PictureReason = 'performance' | 'none' | 'frame-time' | 'long-frames' | 'audio-pressure' | 'recording' | 'recovered' | 'fixed';
export interface PictureQuality {
  readonly level: PictureLevel;
  /** The scale drawn: min(frameScale, hitchScale). */
  readonly scale: number;
  readonly reason: PictureReason;
  /** The Rust model's scale (mean frame time) and this layer's (long frames, audio pressure, the take). */
  readonly frameScale: number;
  readonly hitchScale: number;
  /** Long frames in the last whole window. */
  readonly longFrames: number;
  readonly audio: AudioPressure;
  readonly take: TakePhase;
}
/** One governor's layer: its hitch scale and window, changed only by hitchSample(). */
export interface HitchState {
  /** The layer's limit (1: none). */
  hitch: number;
  /** ms of drawn frames left before long frames count. */
  warmup: number;
  /** The current window: ms, frames, long frames, frames drawn while the audio was strained. */
  ms: number; frames: number; long: number; strained: number;
  /** The median frame interval of the previous window (ms; 0 until one window is measured). */
  reference: number;
  /** Rough and calm windows in a row. */
  rough: number; calm: number;
  /** Long frames in the last whole window. */
  lastLong: number;
  /** This window's intervals (for the next reference). */
  readonly intervals: Float64Array;
}
export function createHitchState(policy: PicturePolicy = PICTURE_POLICY): HitchState {
  return {hitch: 1, warmup: policy.warmup, ms: 0, frames: 0, long: 0, strained: 0, reference: 0, rough: 0, calm: 0, lastLong: 0, intervals: new Float64Array(256)};
}
const round2 = (v: number): number => Math.round(v * 100) / 100;
/** One drawn frame of `ms` while the scale drawn is `drawn` and the page's pressure is `p`: the layer's one transition.
    Returns the reason when its hitch scale moved, else null. Allocates nothing but a subarray view once a window. */
export function hitchSample(s: HitchState, ms: number, drawn: number, p: PicturePressure, policy: PicturePolicy = PICTURE_POLICY): PictureReason | null {
  if (!(ms > 0) || ms > policy.gap) return null;
  if (s.frames < s.intervals.length) s.intervals[s.frames] = ms;
  s.frames++; s.ms += ms;
  if (s.warmup > 0) s.warmup -= ms;
  else if (s.reference > 0 && ms > policy.long * s.reference) s.long++;
  if (p.audio === 'strained') s.strained++;
  if (s.ms < policy.window) return null;
  // The window closes: its median is the next window's reference.
  const n = Math.min(s.frames, s.intervals.length), sorted = s.intervals.subarray(0, n).sort();
  s.reference = n & 1 ? sorted[n >> 1] : (sorted[n / 2 - 1] + sorted[n / 2]) / 2;
  const recording = p.take === 'recording', long = s.long, strained = s.strained;
  s.lastLong = long; s.ms = 0; s.frames = 0; s.long = 0; s.strained = 0;
  const hitched = long >= (recording ? policy.roughRecording : policy.rough);
  if (!hitched && strained === 0) {
    s.rough = 0;
    if (++s.calm < (recording ? policy.calmRecording : policy.calm)) return null;
    s.calm = 0;
    if (s.hitch >= 1) return null;
    s.hitch = Math.min(1, round2(s.hitch + policy.up));
    return 'recovered';
  }
  s.calm = 0;
  if (++s.rough < (recording ? policy.stepsRecording : strained > 0 ? policy.stepsStrained : policy.steps)) return null;
  // A step from what is drawn now (the Rust model may already be lower), to the floor.
  const before = s.hitch;
  s.hitch = Math.max(policy.min, round2(Math.min(s.hitch, drawn) - policy.down));
  // The rough count starts again: under steady trouble one step per STEPS windows.
  const normal = s.rough >= policy.steps && long >= policy.rough;
  s.rough = 0;
  if (s.hitch === before) return null;
  return strained > 0 ? 'audio-pressure' : normal ? 'long-frames' : 'recording';
}

let pressure: PicturePressure = {audio: 'clear', take: 'idle'};
/** The hosts' one input (src/core/picture-pressure.ts reads the host's health and transport): the audio's pressure and
    whether a take records. A partial value changes only what it names. */
export function reportPicturePressure(next: Partial<PicturePressure>): void {
  const audio = next.audio ?? pressure.audio, take = next.take ?? pressure.take;
  if (audio !== 'clear' && audio !== 'strained') throw new Error('picture pressure: no audio state ' + String(audio));
  if (take !== 'idle' && take !== 'recording') throw new Error('picture pressure: no take phase ' + String(take));
  if (audio === pressure.audio && take === pressure.take) return;
  pressure = {audio, take};
  publish({...published, audio, take});
}
export function picturePressure(): PicturePressure { return pressure; }

const FULL: PictureQuality = {level: 'full', scale: 1, reason: 'none', frameScale: 1, hitchScale: 1, longFrames: 0, audio: 'clear', take: 'idle'};
let published: PictureQuality = FULL;
const observers = new Set<(q: PictureQuality) => void>();
function publish(next: PictureQuality): void {
  const was = published;
  published = next;
  if (was.level === next.level && was.scale === next.scale && was.reason === next.reason && was.audio === next.audio && was.take === next.take) return;
  for (const fn of [...observers]) { try { fn(next); } catch (error) { console.error('A picture quality observer failed.', error); } }
}
/** The picture governor now: level, scale and why it last moved (stats, diagnostics, the page's data-picture-*). */
export function pictureQuality(): PictureQuality { return published; }
/** Called on every change of level, scale, reason or pressure (not on each window's long-frame count). */
export function observePictureQuality(fn: (q: PictureQuality) => void): () => void { observers.add(fn); return () => { observers.delete(fn); }; }

// The web Help switch lasts for this page. Apply it inside sample so the scene
// registry sees a scale change and a held recording keeps its current scale.
let performanceMode = false;
export function performanceEnabled(): boolean { return performanceMode; }
export function setPerformanceMode(on: boolean): void { performanceMode = on; }

/** An automatic Rust governor with the hitch layer around it. */
function governed(inner: SceneQualityGovernor, o: SceneQualityOptions): SceneQualityGovernor {
  const state = createHitchState();
  let reason: PictureReason = 'none';
  let limit = 1;
  const scale = (): number => Math.min(inner.scale, state.hitch, limit);
  const view = (): PictureQuality => {
    const s = scale();
    return {level: held ? 'held' : s < 1 ? 'reduced' : 'full', scale: s, reason, frameScale: inner.scale, hitchScale: state.hitch,
      longFrames: state.lastLong, audio: pressure.audio, take: pressure.take};
  };
  const result: SceneQualityGovernor = {
    get scale() { return scale(); },
    get engaged() { return !!inner.engaged || state.hitch < 1 || limit < 1; },
    sample(ms) {
      const before = scale();
      inner.sample(ms);
      const moved = o.hidden && o.hidden() ? null : hitchSample(state, ms, before, pressure);
      const oldLimit = limit;
      limit = performanceMode ? .7 : 1;
      const after = scale();
      // The reason is the layer's when it moved the scale drawn, else the Rust model's (its mean frame time).
      if (after !== before) reason = limit < oldLimit && after === limit ? 'performance'
        : moved ?? (after < before ? 'frame-time' : 'recovered');
      // Published when anything in it differs (at most about once a window when nothing moves: the long-frame count).
      const p = published;
      if (p.scale !== after || p.reason !== reason || p.level !== (after < 1 ? 'reduced' : 'full') || p.frameScale !== inner.scale ||
        p.hitchScale !== state.hitch || p.longFrames !== state.lastLong) publish(view());
    },
    restart() { inner.restart(); state.warmup = PICTURE_POLICY.warmup; state.rough = 0; state.calm = 0; },
    mode: 'auto',
  };
  Object.defineProperties(result, {backend: {value: 'rust'}, dispose: {value() { inner.dispose?.(); }},
    picture: {get: view}});
  return result;
}

export const NoteSceneQuality: NoteSceneQualityApi = {
  policies,
  controller(name, max, options) {
    const b = required(), policy = policyValues[name], o = options || {};
    return holding(b.controller(policy, max, o), 'step');
  },
  create(options) {
    const b = required(), o = options || {};
    // Lookup must follow mode getters/conversion, as in the original create().
    const inner = b.create(o, () => policyValues.auto);
    if (inner.mode === 'fixed') {
      publish({...FULL, level: 'fixed', scale: inner.scale, reason: 'fixed', frameScale: inner.scale, audio: pressure.audio, take: pressure.take});
      return holding(inner, 'sample');
    }
    return holding(governed(inner, o), 'sample');
  },
  bind(quality) { source = quality; },
  get scale() { return source ? source.scale : 1; },
};
