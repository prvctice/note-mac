/* Scene host: one table of scene renderers and every call into them. The host
   owns each scene's canvas, lazy loading, activation, note routing, frames,
   held-note replay, recording cadence, pointer claims, actions and error
   isolation. A throwing scene is logged once, marked failed and skipped, so the
   instrument keeps playing; returning to it reloads it. Only the active scene and
   the most recently used ones stay warm; the rest are disposed (WebGL contexts
   released) and load fresh on return. The table itself is src/core/scenes.ts; names,
   looks and copy live in scene-catalog.js. Loaded before main.js.

   ---- The scene contract ----
   define(entry), entry = {
     id, label,              catalog id; label names the scene in logs and notices
     grounds: [id],          settings.ground values this entry renders (default [id])
     canvas: {attr: value},  extra attributes for the canvas the host creates (#<id>-canvas)
     gl: 'webgl2'|'webgl'|false   a GL scene counts toward the warm set and loses its
                             context when disposed (default 'webgl2')
     keep: true,             never disposed for being cold (one surface per page)
     replay: 'load'|'enter'|false  replay held notes once the scene has loaded, or also
                             every time it is re-entered (default false)
     awaitReady: true,       attach only after scene.ready resolves
     ready: 'dataset'|'loaded'  how ready() reports: canvas data-ready="true", or loaded
                             and attached (an awaitReady entry is 'loaded' by default)
     capture: {cadence: 'display'|'film'}  Film takes copy every displayed frame, or
                             only each new scene.filmFrame() exposure (default display)
     light: true,            the scene is drawn on paper: the instrument uses its light chrome
     core: true,             the instrument's own renderer (Galaxy), drawing on the playing surface
     element: el | () => el, an existing element to adopt instead of a new canvas; it is
                             never replaced, and its context is never released
     quality: true,          a render-scale governor (scene-quality.js) watches this scene's
                             frames; its scale multiplies the scene's own DPR cap
     fallback: id,           the entry drawn (and filmed) instead while this one is not ready:
                             loading, or could not load (Pool: Galaxy's simple Pool view)
     load(host) -> Scene | Promise<Scene>
   }
   Leaving a scene before it has loaded cancels it: its signal aborts and what arrives is disposed;
   it loads fresh when shown again. drawing() is the entry that draws this frame: the active one, its
   fallback while it is not ready, or the host's own fallback (options.fallback) for a ground no entry
   renders. settled(): the active scene is ready, or could not load (what a tour waits for).
   host = {canvas, settings(), notes(), expression(), tempo(), quality: {scale, cap(maxDpr)},
           surface, signal}    surface: the playing surface (#light-canvas), for a scene that reads
                               the pointer itself beside the instrument (Pool's toys and wake);
                               signal aborts when this instance is disposed or superseded
   Scene = {
     ready?: Promise,        rejection is this scene's load failure
     frame(seconds),         seconds since the previous frame
     noteOn(note),           note = {midi, vel, x, y, positioned, continuous, note}
     noteOff(id), move?(id, x, y),
     setActive(on),          shown or hidden; called on every sync, return value ignored
     setRenderScale?(scale), quality scale 0.5..1 (1 = the scene's own resolution)
     dispose(),
     filmFrame?(),           id of the latest exposure (capture cadence 'film')
     pointer?: {down(x, y, event) -> true to claim the pointer, move(x, y, event), up(event)},
     actions?: {name(...args)},  scene-specific commands (Ink clear, Signal media)
     stats?                  read-only diagnostics
   }
   A scene written before this contract (positional noteOn, extra methods) is
   adapted with NoteSceneRegistry.legacy(create, options); see there.

   An ES module: main.ts makes the app's host (src/core/scenes.ts's table) with create(); the contract's types are
   below (SceneRegistry*). */
export interface SceneRegistryNote { midi: number; vel: number; x?: number; y?: number; positioned?: boolean; continuous?: boolean; note?: unknown }
/** A scene canvas the host made (it remembers the context the scene creates), or an adopted element. */
export type SceneRegistryElement = HTMLCanvasElement & {sceneContext?: RenderingContext};
export interface SceneRegistryPointer {
  move(x: number, y: number, event: PointerEvent): void;
  up(event: PointerEvent): void;
}
export interface SceneRegistryScene {
  ready?: Promise<unknown>;
  frame(seconds: number): void;
  noteOn(note: SceneRegistryNote): void;
  noteOff?(id: number): void;
  move?(id: number, x: number, y: number): void;
  setActive(on: boolean): unknown;
  setRenderScale?(scale: number): void;
  dispose?(): void;
  filmFrame?(): unknown;
  /** Seek time-based media before drawing an offline frame on the film clock. */
  prepareFilmFrame?(seconds: number): Promise<void>;
  pointer?: {down?(x: number, y: number, event: PointerEvent): unknown; move?(x: number, y: number, event: PointerEvent): void; up?(event: PointerEvent): void};
  actions?: Record<string, (...args: unknown[]) => unknown>;
  stats?: unknown;
  [field: string]: unknown;
}
/** What the host hands a scene's load. */
export interface SceneRegistryLoadHost {
  canvas: SceneRegistryElement;
  settings(): unknown;
  notes(): unknown;
  expression(): unknown;
  tempo(): unknown;
  quality: SceneRegistryQuality;
  surface: HTMLElement | null;
  signal: AbortSignal | null;
  /** Who recovers this canvas's lost WebGL context. 'replace': the scene host (the app's registry) marks the scene
      stale and reloads it on a fresh canvas, so the scene must not rebuild itself in place when the browser restores
      the old one. Absent (a study page): the scene rebuilds in place on webglcontextrestored (scenes/gl/context.ts). */
  contexts?: 'replace';
}
export interface SceneRegistryQuality { readonly scale: number; cap(maxDpr: number): number }
export interface SceneRegistryGovernor { readonly scale: number; sample(ms: number): void; restart(): void; dispose?(): void }
export interface SceneRegistryEntrySpec {
  id: string;
  label: string;
  grounds?: string[];
  canvas?: Record<string, string>;
  gl?: 'webgl2' | 'webgl' | false;
  keep?: boolean;
  replay?: 'load' | 'enter' | boolean;
  awaitReady?: boolean;
  ready?: 'dataset' | 'loaded';
  capture?: {cadence: 'display' | 'film'};
  light?: boolean;
  core?: boolean;
  element?: HTMLElement | (() => HTMLElement);
  quality?: boolean;
  /** The entry drawn instead while this one is not ready (loading, or could not load). */
  fallback?: string;
  /** A scene, or a promise of one. */
  load(host: SceneRegistryLoadHost): unknown;
}
export type SceneRegistryOptions = {
  document: {createElement(tag: 'canvas'): HTMLCanvasElement};
  ground(): string;
  held(): {forEach(fn: (note: {vel: number; x?: number; y?: number}, id: number) => void): void};
  mount(canvas: HTMLCanvasElement): void;
  warm?: number;
  log?(message: string, error?: unknown): void;
  warn?(message: string): void;
  settings?(): unknown;
  notes?(): unknown;
  expression?(): unknown;
  tempo?(): unknown;
  surface?: HTMLElement | null;
  describe?(id: string): string | null | undefined;
  governor?: ((entry: SceneRegistryEntry) => SceneRegistryGovernor) | null;
  onLoadError?(id: string, error: unknown, grounds: string[]): void;
  /** The entry drawn for a ground no entry renders. */
  fallback?: string;
};
/** An entry as the host keeps it: the spec with its defaults, and the state of its current instance. The state fields
 * are a read-only projection of the Rust registry's phase for this entry, published whole after each transition. */
export interface SceneRegistryEntry extends Omit<SceneRegistryEntrySpec, 'element'> {
  grounds: string[]; gl: 'webgl2' | 'webgl' | false; replay: 'load' | 'enter' | false;
  scene: SceneRegistryScene | null; loading: Promise<SceneRegistryScene> | null; failed: string | null; stale: boolean; revived: number;
  on: boolean; attached: boolean; element: SceneRegistryElement | null; abort: AbortController | null; governor: SceneRegistryGovernor | null;
  /** The spec's own element (adopted as is), if it had one. */
  adopt: HTMLElement | (() => HTMLElement) | null;
}
export interface SceneRegistryCapture { canvas: SceneRegistryElement; cadence: string; frame(): unknown }
export interface SceneRegistryState { id: string; loaded: boolean; loading: boolean; failed: string | null; stale: boolean; active: boolean; recent: number }
export interface SceneRegistryHost {
  define(spec: SceneRegistryEntrySpec): SceneRegistryEntry;
  mount(): void;
  sync(): void;
  frame(seconds: number): boolean;
  noteOn(note: SceneRegistryNote): void;
  noteOff(id: number): void;
  move(id: number, x: number, y: number): void;
  pointer(x: number, y: number, event: PointerEvent): SceneRegistryPointer | null;
  action(id: string, name: string, ...args: unknown[]): unknown;
  ready(): boolean;
  /** The active scene is ready, or could not load. */
  settled(): boolean;
  capture(): SceneRegistryCapture | null;
  active(): SceneRegistryEntry | null;
  /** The entry that draws this frame (the active one, or a fallback). */
  drawing(): SceneRegistryEntry | null;
  readonly quality: SceneRegistryQuality;
  isActive(id: string): boolean;
  instance(id: string): SceneRegistryScene | null;
  canvas(id: string): SceneRegistryElement | null;
  stats(id: string): unknown;
  loaded(id: string): Promise<SceneRegistryScene> | null;
  dispose(id: string): void;
  /** Release retained governors on container teardown. A later quality query creates fresh state. */
  disposeQuality(): void;
  state(): SceneRegistryState[];
  readonly backend?: 'rust';
  /** Terminal owner teardown; distinct from inactive-entry dispose(id). */
  shutdown?(): void;
  /** The host recovers this canvas's lost WebGL context itself: a scene canvas it listens on (the scene reloads on a
      fresh canvas; a canvas it has retired is no longer one). */
  ownsContext?(element: unknown): boolean;
}
/** A scene written before the contract: positional noteOn(midi, vel, x, y, positioned, continuous) and its own methods. */
export type SceneRegistryLegacyScene = {[name: string]: (...args: unknown[]) => unknown};
export interface SceneRegistryLegacyOptions {
  notes?(scene: SceneRegistryLegacyScene, note: SceneRegistryNote): void;
  actions?: string[];
  pointer?: {
    down(scene: SceneRegistryLegacyScene, x: number, y: number, event: PointerEvent): unknown;
    move?(scene: SceneRegistryLegacyScene, x: number, y: number, event: PointerEvent): void;
    up?(scene: SceneRegistryLegacyScene, event: PointerEvent): void;
  };
  filmFrame?(scene: SceneRegistryLegacyScene, canvas: SceneRegistryElement): unknown;
}
export interface NoteSceneRegistryApi {
  create(options: SceneRegistryOptions): SceneRegistryHost;
  legacy(make: (host: SceneRegistryLoadHost) => unknown, options?: SceneRegistryLegacyOptions): (host: SceneRegistryLoadHost) => unknown;
}
// Positional legacy adaptation is a platform boundary and remains eager.
export function legacy(make: (host: SceneRegistryLoadHost) => unknown, o?: SceneRegistryLegacyOptions) {
    o = o || {};
    function adapt(old: SceneRegistryLegacyScene | null | undefined, canvas: SceneRegistryElement): SceneRegistryScene | null | undefined {
      if (!old) return old;
      var s: SceneRegistryScene = {
        get ready() { return (old as {ready?: Promise<unknown>}).ready; }, legacy: old,
        frame: function (seconds) { old.frame(seconds); },
        noteOn: function (n) {
          if (o!.notes) o!.notes(old, n);
          else if (old.noteOn) old.noteOn(n.midi, n.vel, n.x, n.y, n.positioned, n.continuous);
        },
        noteOff: function (id) { if (old.noteOff) old.noteOff(id); },
        setActive: function (on) { old.setActive(on); },
        dispose: function () { if (old.dispose) old.dispose(); },
        get stats() { return (old as {stats?: unknown}).stats; }
      };
      if (old.prepareFilmFrame) s.prepareFilmFrame = function (seconds) { return old.prepareFilmFrame(seconds) as Promise<void>; };
      if (old.move) s.move = function (id, x, y) { old.move(id, x, y); };
      if (old.setRenderScale) s.setRenderScale = function (scale) { old.setRenderScale(scale); };
      if (o!.filmFrame) s.filmFrame = function () { return o!.filmFrame!(old, canvas); };
      if (o!.pointer) s.pointer = {
        down: function (x, y, ev) { return o!.pointer!.down(old, x, y, ev); },
        move: function (x, y, ev) { if (o!.pointer!.move) o!.pointer!.move(old, x, y, ev); },
        up: function (ev) { if (o!.pointer!.up) o!.pointer!.up(old, ev); }
      };
      if (o!.actions) {
        s.actions = {};
        o!.actions.forEach(function (name) { s.actions![name] = function (...args: unknown[]) { return old[name].apply(old, args); }; });
      }
      return s;
    }
    return function (host: SceneRegistryLoadHost) {
      var made = make(host) as SceneRegistryLegacyScene | PromiseLike<SceneRegistryLegacyScene> | null | undefined;
      return made && typeof (made as PromiseLike<SceneRegistryLegacyScene>).then === 'function' ? (made as PromiseLike<SceneRegistryLegacyScene>).then(function (old) { return adapt(old, host.canvas); }) : adapt(made as SceneRegistryLegacyScene | null | undefined, host.canvas);
    };
  }


export interface SceneRegistryBackend {
  readonly backend: 'rust';
  create(options: SceneRegistryOptions): SceneRegistryHost;
}
let backend: SceneRegistryBackend | undefined, used = false;
export function installRustSceneRegistry(next: SceneRegistryBackend): void {
  if (used) throw new Error('The Rust scene registry is already in use.');
  if (next.backend !== 'rust') throw new Error('The Rust scene registry is required.');
  backend = next;
}
function required(): SceneRegistryBackend {
  if (!backend) throw new Error('The Rust scene registry has not been initialized.');
  used = true; return backend;
}
export function sceneRegistryBackend(): 'rust' { return required().backend; }
export function create(options: SceneRegistryOptions): SceneRegistryHost { return required().create(options); }
export const NoteSceneRegistry: NoteSceneRegistryApi = {create, legacy};
