/* The film stage: the visual on screen played offline, frame by frame, to a film's clock (a video export: src/desktop/film.ts
   asks for it). The same page, the same scene code and settings as the live visual: the export looks
   as the app does. While it films:

   - the live visual is held: the main loop stops (main.ts halted/requestFrame), the scene on screen is covered by a still
     of its last live frame (the main window does not change during an export), and the engine's live events stop reaching
     the scenes (the desktop bus's presentation gate: src/desktop/bus.ts). Sound still plays.
   - the scene starts fresh (a scene that can be reloaded is; Galaxy and Pool, the page's own, go on from where they are),
     in a 16:9 stage of STAGE css px (the app's own width), at the pixel ratio that makes the film's height, its quality
     governors held at full scale.
   - a scene's footage is held and moved to each frame's own picture (prepareFilmFrame, film-media.ts). A camera or a stream
     has no past to go back to: the visual's own clips are filmed instead (note).
   - time is the film's: performance.now reads the film clock, Math.random is seeded, and Galaxy's held-note timers run on
     the film clock (filmTimers). Each frame n plays the song's events up to the middle of the frame (n + ½) / fps, then the
     main loop's own frame runs once with dt = 1 / fps, then the frame is captured (draw: in the same task, before the
     drawing buffer is gone).
   Afterwards everything is put back and the live loop starts again; the scene goes on from the film's last frame. */

import type {FrameLoop} from './frame-loop.js';
import type {SceneHost} from './scenes.js';
import type {AppSettings} from './app-settings.js';

/** The stage the scene films in, in css px: 16:9 at the app's own width. */
export const STAGE = {width: 1440, height: 810} as const;
/** A film's event: the events lane's own (src/platform/protocol.generated.ts Event), at the song time it sounds. */
export interface FilmEvent { type: string; audioTime: number; [field: string]: unknown }
/** The film to make. */
export interface FilmPlan { width: number; height: number; fps: number; frames: number; events: readonly FilmEvent[] }
/** Where each frame goes: drawn (synchronously, while the scene's drawing buffer holds it), then let go (it may wait). */
export interface FilmSink {
  /** A held exposure reuses the last captured picture at this frame's own timestamp. */
  draw(canvas: HTMLCanvasElement, index: number, lit: number, held: boolean): void;
  next(index: number): Promise<void>;
}
/** The live presentation of the engine's events (the desktop bus): held while filming, the film's own fed instead. */
export interface FilmPresentation {
  begin(): void;
  feed(events: readonly FilmEvent[]): void;
  end(): void;
}
export interface FilmStageHost {
  frameLoop(): FrameLoop;
  sceneHost: SceneHost;
  settings(): AppSettings;
  /** The canvas a scene entry draws on (Galaxy's: the playing surface). */
  canvasOf(entry: string): HTMLCanvasElement | null;
  /** The bus's presentation (null on the website: nothing to film from). */
  presentation(): FilmPresentation | null;
  /** Hold the scenes' render-scale governors at full scale (scenes.ts, scene-quality.ts). */
  holdQuality(on: boolean): void;
  /** What is filmed in place of a visual's live source (in the options step's words), or null. */
  note?(id: string): string | null;
  /** The film is over: the live sources it kept open go with a visual that is no longer showing. */
  settle?(): void;
  /** The page's background, behind a scene with transparency. */
  background(): string;
}
export interface FilmStage {
  /** Filming (the live visual is held). */
  readonly active: boolean;
  /** A film frame is being drawn now (the main loop runs for the film). */
  readonly driving: boolean;
  /** The main loop drew a live frame (main.ts after()): the still is taken from it. */
  afterFrame(): void;
  /** The visual on screen: its id, name, and what its film shows instead of a live source (null: what is on screen). */
  visual(): {id: string; name: string; note: string | null};
  /** Film `plan` into `sink`. Rejects with the reason it could not (abort: `signal`). */
  run(plan: FilmPlan, sink: FilmSink, signal?: AbortSignal): Promise<void>;
}

/** Timers that run on the film's clock while it films, else on the page's (Galaxy's held notes). */
export interface FilmTimers {
  setInterval(fn: () => void, ms: number): ReturnType<typeof setInterval>;
  clearInterval(id: ReturnType<typeof setInterval> | undefined): void;
  now(): number;
}
interface Virtual { fn: () => void; every: number; due: number }
const virtual = new Map<number, Virtual>();
let virtualNext = 0, filmClock: number | null = null;
/** The timers Galaxy runs its held notes on. */
export const filmTimers: FilmTimers = {
  setInterval(fn, ms) {
    if (filmClock == null) return setInterval(fn, ms);
    const id = --virtualNext, every = Math.max(1, ms);
    virtual.set(id, {fn, every, due: filmClock + every});
    return id as unknown as ReturnType<typeof setInterval>;
  },
  clearInterval(id) {
    if (typeof id === 'number' && id < 0) virtual.delete(id);
    else clearInterval(id);
  },
  now: () => performance.now(),
};
/** Run the film's timers due by `now` (in order of when they are due). */
function runTimers(now: number): void {
  for (let guard = 0; guard < 10000; guard++) {
    let first: [number, Virtual] | null = null;
    for (const entry of virtual) if (entry[1].due <= now && (!first || entry[1].due < first[1].due)) first = entry;
    if (!first) return;
    first[1].due += first[1].every;
    first[1].fn();
  }
}

/** A seeded random source (mulberry32): the film's picture is the same for the same song. */
function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const SEED = 0x4e4f5445;   // "NOTE"
const wait = (ms: number) => new Promise<void>(resolve => { setTimeout(resolve, ms); });
/** The longest a scene may take to load and draw its first frame. */
const LOAD_MS = 30000;
/** Warm-up frames at most while a scene readies (its fallback draws meanwhile; none of them is filmed). */
const WARMUP_FRAMES = 240;

export function createFilmStage(o: FilmStageHost): FilmStage {
  let active = false, driving = false, busy = false;
  let freeze: ((canvas: HTMLCanvasElement | null) => void) | null = null;
  const drawingId = (): string | null => o.sceneHost.drawing()?.id ?? null;
  function visual() {
    const id = o.settings().ground as string;
    const name = (globalThis.NoteScenes?.byId(id)?.name as string | undefined) || o.sceneHost.active()?.label || 'The visual';
    return {id, name, note: o.note?.(id) ?? null};
  }
  /** A still of the live visual over its place, taken from the next live frame (or the page's background). */
  async function cover(): Promise<HTMLCanvasElement> {
    const live = await Promise.race([
      new Promise<HTMLCanvasElement | null>(resolve => { freeze = resolve; }),
      wait(400).then(() => null),
    ]);
    freeze = null;
    const still = document.createElement('canvas');
    still.id = 'film-still';
    const source = live || (drawingId() ? o.canvasOf(drawingId()!) : null);
    const r = source?.getBoundingClientRect();
    const box = r && r.width > 1 ? r : {left: 0, top: 0, width: innerWidth, height: innerHeight};
    still.width = Math.max(1, Math.round(box.width)); still.height = Math.max(1, Math.round(box.height));
    still.style.cssText = `position:fixed;left:${box.left}px;top:${box.top}px;width:${box.width}px;height:${box.height}px;z-index:3;pointer-events:auto;` +
      (source ? 'clip-path:' + getComputedStyle(source).clipPath + ';' : '');
    still.setAttribute('aria-hidden', 'true');
    const g = still.getContext('2d');
    if (g) {
      g.fillStyle = o.background(); g.fillRect(0, 0, still.width, still.height);
      if (live) try { g.drawImage(live, 0, 0, still.width, still.height); } catch (_) { /* a lost context: the background */ }
    }
    document.body.append(still);
    return still;
  }
  /** Size `canvas` as the stage (hidden under the still), keeping its own style to put back. */
  function stage(canvas: HTMLCanvasElement, restore: Map<HTMLCanvasElement, string | null>): void {
    if (!restore.has(canvas)) restore.set(canvas, canvas.getAttribute('style'));
    const s = canvas.style;
    for (const [k, v] of [['position', 'fixed'], ['inset', 'auto'], ['left', '0px'], ['top', '0px'], ['width', STAGE.width + 'px'], ['height', STAGE.height + 'px'],
      ['translate', 'none'], ['clip-path', 'none'], ['visibility', 'hidden']] as const) s.setProperty(k, v, 'important');
  }
  /** Reload the scene fresh where it can be (not Galaxy or Pool, the page's own): it starts the film as it starts. */
  async function fresh(entry: string): Promise<void> {
    const spec = o.sceneHost.active();
    if (!spec || spec.keep || spec.core || spec.id !== entry) return;
    const settings = o.settings(), ground = settings.ground;
    settings.ground = 'cloud';
    try { o.sceneHost.sync(); o.sceneHost.dispose(entry); }
    finally { settings.ground = ground; o.sceneHost.sync(); }
    const loaded = o.sceneHost.loaded(entry);
    if (loaded) await Promise.race([loaded, wait(LOAD_MS).then(() => { throw Error('The visual took too long to load.'); })]);
  }
  async function run(plan: FilmPlan, sink: FilmSink, signal?: AbortSignal): Promise<void> {
    if (busy) throw Error('A film is already being made.');
    const presentation = o.presentation();
    if (!presentation) throw Error('Films are made in the desktop app.');
    const v = visual();
    const stopped = () => { if (signal?.aborted) throw signal.reason instanceof Error ? signal.reason : Error('Stopped.'); };
    const loop = o.frameLoop();
    busy = true;
    let still: HTMLCanvasElement | null = null;
    const restore = new Map<HTMLCanvasElement, string | null>();
    const realRandom = Math.random, nowOwn = Object.getOwnPropertyDescriptor(performance, 'now');
    const dprOwn = Object.getOwnPropertyDescriptor(window, 'devicePixelRatio');
    let clock = loop.now || performance.now();
    try {
      // The still comes from the next live frame; then the live loop is held.
      still = await cover();
      active = true;
      // The live chain stops here: its callback already asked for does nothing (frame-loop.ts run state).
      loop.hold();
      clock = loop.now || clock;
      stopped();
      presentation.begin();
      o.holdQuality(true);
      const dpr = plan.height / STAGE.height;
      try { Object.defineProperty(window, 'devicePixelRatio', {configurable: true, get: () => dpr}); } catch (_) { /* the scene's own ratio */ }
      // The entry the visual on screen is (it may still be loading, its fallback drawing meanwhile).
      const entry = o.sceneHost.active()?.id ?? drawingId();
      if (!entry) throw Error('No visual is showing.');
      for (const id of new Set([entry, 'cloud'])) { const c = o.canvasOf(id); if (c) stage(c, restore); }
      await fresh(entry);
      const canvas = () => o.canvasOf(drawingId() || entry);
      for (const id of new Set([entry, 'cloud'])) { const c = o.canvasOf(id); if (c) stage(c, restore); }
      // The film's clock and randomness from here; a moment for the scenes to see their new size.
      Math.random = seeded(SEED);
      Object.defineProperty(performance, 'now', {configurable: true, writable: true, value: () => clock});
      filmClock = clock;
      const step = 1000 / plan.fps;
      const frame = () => {
        clock += step; filmClock = clock;
        runTimers(clock);
        driving = true;
        try { loop.frame(clock); } finally { driving = false; }
      };
      await wait(250);
      // Warm-up: the scene readies (a fallback draws until it does). Nothing of it is filmed.
      for (let i = 0; i < WARMUP_FRAMES && drawingId() !== entry; i++) { frame(); await wait(i < 10 ? 16 : 50); stopped(); }
      if (drawingId() !== entry) throw Error(v.name + ' did not get ready to film.');
      for (const id of new Set([entry, 'cloud'])) { const c = o.canvasOf(id); if (c) stage(c, restore); }
      // The film: frame n shows what sounds up to the middle of frame n.
      const events = [...plan.events].sort((a, b) => a.audioTime - b.audioTime);
      const scene = o.sceneHost.instance?.(entry);
      let lastCanvas: HTMLCanvasElement | null = null, lastExposure: unknown;
      let at = 0;
      for (let n = 0; n < plan.frames; n++) {
        stopped();
        if (scene?.prepareFilmFrame) {
          await scene.prepareFilmFrame(n / plan.fps);
          stopped();
        }
        const until = (n + 0.5) / plan.fps, batch: FilmEvent[] = [];
        while (at < events.length && events[at].audioTime < until) batch.push(events[at++]);
        if (batch.length) presentation.feed(batch);
        frame();
        const capture = o.sceneHost.capture();
        const drawn = capture?.canvas ?? canvas();
        if (!drawn) throw Error('The visual stopped drawing.');
        // A 24 Hz drawing can span several output frames. After a wait the WebGL buffer may be gone.
        const exposure = capture?.cadence === 'film' ? capture.frame() : null;
        const held = exposure != null && exposure === lastExposure && drawn === lastCanvas;
        sink.draw(drawn, n, batch.filter(e => e.type === 'lightOn').length, held);
        lastCanvas = drawn;
        lastExposure = exposure;
        await sink.next(n);
      }
    } finally {
      filmClock = null; virtual.clear();
      Math.random = realRandom;
      if (nowOwn) Object.defineProperty(performance, 'now', nowOwn); else delete (performance as {now?: unknown}).now;
      try { if (dprOwn) Object.defineProperty(window, 'devicePixelRatio', dprOwn); else delete (window as {devicePixelRatio?: unknown}).devicePixelRatio; } catch (_) { /* never replaced */ }
      for (const [canvas, style] of restore) { if (style == null) canvas.removeAttribute('style'); else canvas.setAttribute('style', style); }
      o.holdQuality(false);
      try { presentation.end(); } catch (error) { console.warn('The film could not hand the scenes back.', error); }
      const held = active;
      active = false; busy = false;
      o.settle?.();
      if (held) loop.release();
      // The still goes once the live visual has drawn again.
      const s = still;
      if (s) requestAnimationFrame(() => requestAnimationFrame(() => s.remove()));
      setTimeout(() => s?.remove(), 1000);
    }
  }
  return {
    get active() { return active; },
    get driving() { return driving; },
    afterFrame() {
      if (!freeze || driving) return;
      const id = drawingId(); freeze(id ? o.canvasOf(id) : null);
    },
    visual, run,
  };
}

// ===== The page's one stage and presentation (main.ts installs the stage; the desktop bus provides its presentation).
let installed: FilmStage | null = null, provided: FilmPresentation | null = null;
export function installFilmStage(stage: FilmStage): void { installed = stage; }

/** What lies behind a scene in a film or a video output: the black case, whatever color the instrument's own case is. */
export const sceneGround = (): string => document.documentElement?.dataset?.case ? '#0d0d0c' : getComputedStyle(document.body).backgroundColor || '#000';

/** The page's film stage (null: this page films nothing, e.g. a panel window). */
export function filmStage(): FilmStage | null { return installed; }
export function provideFilmPresentation(presentation: FilmPresentation): void { provided = presentation; }
export function filmPresentation(): FilmPresentation | null { return provided; }
