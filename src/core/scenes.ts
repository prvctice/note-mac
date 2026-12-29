/* The scene table: one entry per scene renderer, on the scene host (scene-registry.js), which owns loading,
   activation, note routing, held-note replay, frames and error isolation; its contract is documented at the top of
   that file. A new scene is one entry here plus its scene-catalog.js entry; scenes written before the contract load
   through legacy(). Import-only (src/core/scene-wiring.ts builds the app's host with createSceneHost).

   - Module scenes load their catalog `module` with import() when they first show (never at boot).
   - Pool (scenes/shared-pool) is one of them: imported only when it is the scene shown. It reads the pointer on the
     playing surface itself (host.surface), plays and reads the instrument it is handed, and lights its water from the
     notes the host hands every active scene.
     Without it (?sharedPool=0, ?audioOnly) Galaxy draws the Pool ground (its simple Pool view); so it does while Pool
     loads or if it could not load (its fallback), and a Film take films that until Pool is ready.
   - Galaxy (scenes/galaxy) is made at boot by main.ts; its entry adopts the playing surface (#light-canvas). */

import {shimmerCamera, signalCamera} from '../input/shimmer-camera.js';
import type {NoteSceneRegistryApi, SceneRegistryHost, SceneRegistryLegacyOptions, SceneRegistryLoadHost} from './scene-registry.js';
import type {NoteSceneQualityApi} from './scene-quality.js';
import type {AppSettings} from './app-settings.js';
import type {HeldNote, PulseNote} from './note-bus.js';
import type {Instrument, PoolInstrument} from './instrument.js';
import type {NotePrism} from '../../scenes/prism/prism-scene.js';
import type {NoteSkate} from '../../scenes/walk/skate-scene.js';

/** The scene host the table is defined on: scene-registry.ts's create(), whose contract (entries, the host a scene
    gets, the Scene object) is declared and documented there, once. */
export type SceneHost = SceneRegistryHost;
export type SceneInstrument = PoolInstrument & Partial<Pick<Instrument, 'outputLevel' | 'visualLevel'>>;
/** The catalog as the table reads it (scene-catalog.ts: window.NoteScenes). */
export type Catalog = Pick<NoteScenesApi, 'byId'>;
/** The render-scale governors (scene-quality.ts). */
export type Quality = Pick<NoteSceneQualityApi, 'create' | 'bind'>;
/** The scenes written before the contract that the page imports at boot, by their create()s: Prism and the Dance
    Floor's walk renderer create(canvas, notes, settings) (scenes/prism, walk; main.ts hands them in, tests hand in stand-ins). */
export interface PageScenes {
  prism: Pick<typeof NotePrism, 'create'>;
  skate: Pick<typeof NoteSkate, 'create'>;
}
/** A module scene written before the contract (Night Passage, Constellation, Signal, Aquarium, Living Garden). */
interface LegacyModule { create(canvas: HTMLCanvasElement, settings: () => unknown, options?: {camera: typeof signalCamera}): unknown }
/** A module scene written to the contract (Pool): create(host, instrument), the instrument it plays and reads. */
interface SceneModule { create(host: SceneRegistryLoadHost, instrument: PoolInstrument): unknown }
/** A module scene written to the contract, with optional live input for Shimmer. */
interface HostModule { create(host: SceneRegistryLoadHost, options?: {camera: typeof shimmerCamera}): unknown }
/** Metered scenes sample the live output level on demand. */
interface MeteredModule { create(host: SceneRegistryLoadHost, outputLevel: () => number, seed?: number): unknown }
/** Cumulus takes a single seed from the host when they open. */
interface SeededModule { create(host: SceneRegistryLoadHost, options: {start: number}): unknown }

export interface SceneTableOptions {
  registry: NoteSceneRegistryApi;
  catalog: Catalog;
  quality?: Quality | null;
  document: Document;
  /** Touch, low-memory or few-core: keep the active scene and the two most recent warm (else the three most recent). */
  constrained: boolean;
  /** ?quality=off|auto|0.7 */
  qualityMode: string | null;
  hidden(): boolean;
  ground(): string;
  /** The held notes (the note bus's): replayed to a scene that loads or returns while they sound. */
  held(): Map<number, {vel: number; x?: number; y?: number}>;
  /** The instrument's live settings (read on every use: a setup replaces the object). */
  settings(): AppSettings;
  /** What is sounding: the held notes and the audio pulses (the instrument's activeNotes). */
  notes(): Map<number, HeldNote | PulseNote>;
  expression(): unknown;
  tempo(): unknown;
  /** Inserts a new scene canvas (main.js: after the playing surface). */
  mount(canvas: HTMLCanvasElement): void;
  /** The playing surface (#light-canvas). */
  surface: HTMLCanvasElement;
  /** Galaxy, made at boot (read when its entry first loads). */
  galaxy(): unknown;
  /** Pool is a scene of its own (the shared pool renderer); false: Galaxy draws the Pool ground. */
  pool: boolean;
  /** Pool's controls and the live output meter. */
  instrument(): SceneInstrument;
  /** Prism and the Dance Floor's walk renderer (scenes/prism, walk). */
  page: PageScenes;
  /** The calm notice a scene that could not load reports to (scene-notice.ts). */
  notice(): {failed(grounds: string[], error: unknown): unknown} | null | undefined;
  /** Loads a catalog module path (default: import(), resolved from the site root). */
  importScene?(path: string): Promise<unknown>;
  /** The host's error log and warnings (default console.error, console.warn). */
  log?(message: string, error?: unknown): void;
  warn?(message: string): void;
}

// Catalog paths are root-relative; import() resolves against this module (src/core/), hence '../../'.
const importFromRoot = (path: string): Promise<unknown> => import('../../' + path);
// Pool's canvas as it was before the table took Pool in: under every other scene's (z-index 1).
const POOL_CANVAS = {id: 'shared-pool-canvas', style: 'position:fixed;inset:0;width:100%;height:100%;pointer-events:none;z-index:1;display:none'};

export function createSceneHost(o: SceneTableOptions): SceneHost {
  const {registry, catalog} = o;
  const legacy = registry.legacy;
  const page = o.page;
  const importScene = o.importScene || importFromRoot;
  const notice = o.notice;
  // Every module entry has its catalog `module` (scene-catalog.ts).
  const moduleOf = (id: string): string => catalog.byId(id)!.module!;
  // A scene left before its module arrived was cancelled (host.signal aborted): it is not made at all.
  const cancelled = (host: SceneRegistryLoadHost): boolean => !!host.signal && host.signal.aborted;
  // A catalog module arrives untyped (import() of a path string); each kind's create() is the contract above.
  // A module scene written before the contract: create(canvas, settings).
  function sceneModule(id: string, options?: SceneRegistryLegacyOptions) {
    return legacy(host => importScene(moduleOf(id)).then(module => cancelled(host) ? null : (module as LegacyModule).create(host.canvas, host.settings,
      id === 'signal' ? {camera: signalCamera} : undefined)), options);
  }
  // Quality entries get a render-scale governor (scene-quality.js): every scene but Living Garden (its own controller).
  // A governor below 1 lowers the scene's resolution (setRenderScale, or the scale it reads); at 1 nothing changes.
  const quality = o.quality;
  const governor = quality ? () => quality.create({mode: o.qualityMode, constrained: o.constrained, hidden: o.hidden}) : null;
  const sceneHost = registry.create({document: o.document, warm: o.constrained ? 2 : 3, ground: o.ground, held: o.held, mount: o.mount,
    governor, surface: o.surface, log: o.log, warn: o.warn,
    // A ground no entry renders (a save from elsewhere) is drawn by Galaxy, as it always was.
    fallback: 'cloud',
    // Each scene canvas is announced with its catalog name, tagline and how to play. The walk renderer's entry keeps its
    // old id (skate) and shows the Dance Floor.
    describe: (id: string) => { const s = catalog.byId(id === 'skate' ? 'overflow' : id); return s ? s.name + '. ' + s.tagline + '. ' + s.howTo : null; },
    settings: o.settings, notes: o.notes, expression: o.expression, tempo: o.tempo,
    // Every scene load failure, the Dance Floor's included, reaches the calm notice through this one hook (scene-notice.js).
    onLoadError: (id: string, error: unknown, grounds: string[]) => { notice()?.failed(grounds, error); }});

  // Pool is imported when it first shows, and kept: it was never disposed or counted in the warm set (gl: false keeps
  // that, and only that: its lost WebGL context is the scene host's to recover, as every canvas it makes), so phones
  // keep the same scenes warm as before. Ready once its meshes are in; its canvas reports
  // data-ready after the first frame it presents (main.js's opening cover waits for that when Pool opens the page).
  if (o.pool) sceneHost.define({id: 'pool', label: 'Pool', gl: false, keep: true, awaitReady: true, quality: true, canvas: POOL_CANVAS, fallback: 'cloud',
    load: host => importScene(moduleOf('pool')).then(module => cancelled(host) ? null : (module as SceneModule).create(host, o.instrument()))});
  // Night Passage exposes 24 film frames per second: a Film take copies each exposure once.
  sceneHost.define({id: 'passage', label: 'Night Passage', replay: 'enter', quality: true, capture: {cadence: 'film'},
    load: sceneModule('passage', {filmFrame: (scene, c) => c.dataset.filmFrame})});
  sceneHost.define({id: 'constellation', label: 'Constellation', replay: 'enter', quality: true, awaitReady: true, ready: 'dataset', load: sceneModule('constellation')});
  sceneHost.define({id: 'signal', label: 'Signal', replay: 'enter', quality: true, awaitReady: true, load: sceneModule('signal', {actions: ['loadFile', 'resetSource', 'advanceSource']})});
  // Shimmer (scenes/shimmer) is written to the contract: create(host), on the shared WebGL 2 layer (scenes/gl). It plays
  // Signal's footage, so it waits for its first clip's picture (Galaxy draws until then).
  sceneHost.define({id: 'shimmer', label: 'Shimmer', replay: 'enter', quality: true, awaitReady: true,
    load: host => importScene(moduleOf('shimmer')).then(module => cancelled(host) ? null : (module as HostModule).create(host, {camera: shimmerCamera}))});
  // Cumulus (scenes/clouds/sky-scene.ts) is written to the contract on the shared WebGL 2 layer. It is not awaited: while
  // its cloud templates load (a local file each, shipped with the app) it shows its own flat ground. Its name is the
  // catalog's (one place: scene-catalog.ts).
  // Each opening starts from a random formation, ground and seed (the scene picks them from `start`), so the sky does not
  // open on the same colourway every time.
  sceneHost.define({id: 'cumulus', label: catalog.byId('cumulus')?.name || 'Cumulus', replay: 'enter', quality: true,
    load: host => importScene(moduleOf('cumulus')).then(module => cancelled(host) ? null : (module as SeededModule).create(host, {start: Math.random()}))});
  for (const id of ['blue-hour', 'static', 'halation']) {
    sceneHost.define({id, label: catalog.byId(id)!.name, replay: 'enter', quality: true, awaitReady: true, capture: {cadence: 'film'},
      load: host => importScene(moduleOf(id)).then(module => {
        if (cancelled(host)) return null;
        // The film host seeds Math.random, so the shuffled lights replay on export.
        const seed = id === 'halation' ? Math.floor(Math.random() * 4294967296) : undefined;
        const level = () => {
          const instrument = o.instrument();
          if (id === 'blue-hour' && instrument.visualLevel) return instrument.visualLevel();
          return instrument.outputLevel?.() ?? 0;
        };
        return (module as MeteredModule).create(host, level, seed);
      })});
  }
  // Murmuration records each held drawing once, including the original cobalt opening.
  sceneHost.define({id: 'murmuration', label: catalog.byId('murmuration')!.name, replay: 'enter', quality: true, capture: {cadence: 'film'},
    load: host => importScene(moduleOf('murmuration')).then(module => cancelled(host) ? null : (module as HostModule).create(host))});
  sceneHost.define({id: 'phosphor-cat', label: catalog.byId('phosphor-cat')!.name, replay: 'enter', quality: true,
    load: host => importScene(moduleOf('phosphor-cat')).then(module => cancelled(host) ? null : (module as HostModule).create(host))});
  sceneHost.define({id: 'aquarium', label: 'Aquarium', replay: 'enter', quality: true, ready: 'dataset', load: sceneModule('aquarium')});
  sceneHost.define({id: 'garden', label: 'Living Garden', replay: 'enter', ready: 'loaded', load: sceneModule('garden')});
  // Fingers play the whole scene, even where a Prism object fills the screen; a mouse on the object spins it.
  sceneHost.define({id: 'prism', label: 'Prism', gl: 'webgl', quality: true, load: legacy(host => page.prism.create(host.canvas, o.notes, o.settings),
    {pointer: {down: (scene, x, y, e) => e.pointerType === 'mouse' && !!scene.beginSpin(x, y), move: (scene, x, y) => { scene.moveSpin(x, y); }, up: scene => { scene.endSpin(); }}})});
  // Galaxy is the instrument's own fluid light renderer (scenes/galaxy) on the page's #light-canvas, which is also the
  // playing surface: adopted, kept, and counted in the warm set. Its note light is the note bus's 'galaxy' destination.
  sceneHost.define({id: 'cloud', label: 'Galaxy', grounds: o.pool ? ['dark', 'light', 'water', 'cloud'] : ['dark', 'light', 'water', 'cloud', 'pool'],
    core: true, keep: true, quality: true, element: () => o.surface, load: () => o.galaxy()});
  sceneHost.define({id: 'skate', label: 'Dance Floor', grounds: ['overflow'], quality: true, load: legacy(host => page.skate.create(host.canvas, o.notes, o.settings),
    {notes: (scene, n) => { scene.noteOn(n.midi, n.note); }})});
  if (quality) quality.bind(sceneHost.quality);
  return sceneHost;
}
