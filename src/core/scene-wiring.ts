/* The scenes on this page: the app's scene host (src/core/scenes.ts's table on scene-registry.ts), which scene draws, the
   ground's page classes, Pool opening the page, and the note bus's 'scenes' destination. main.ts creates it where the
   scene host was made (before the settings load: nothing here reads them until it is used) and calls startOpening()
   where Pool's opening began (after Galaxy). Import-only.

   - Every page keeps a bounded set of scenes warm, so GPU memory does not grow with each scene visited: the active
     scene and the three most recent on capable machines, the two most recent on constrained ones (touch screens,
     4 GB of memory or less, 4 processor threads or fewer). Older ones are disposed and restart on return. Galaxy
     counts toward the set. Quality entries get a render-scale governor (scene-quality.ts), which on a constrained
     machine steps resolution down from the start; ?quality=off|auto|0.7 overrides it. The governor's state is on the
     page as <html data-picture-quality data-picture-scale data-picture-reason data-picture-audio data-picture-take>
     (written on change only), so a person (Web Inspector), a test and an assistant can read it.
   - Pool is a scene of its own (scenes/shared-pool), imported only when it shows; ?sharedPool=0 (and ?audioOnly) leave it
     out, and Galaxy draws the Pool ground. Opening on Pool, the loading cover (html.pool-loading, put up by index.html)
     and the note gate (pending()) hold until Pool's canvas reports its first presented frame (data-ready), it could not
     load, or another scene was chosen; any other opening scene lifts the cover's Pool hold at once. */
import {createSceneHost} from './scenes.js';
import type {PageScenes, SceneHost, SceneInstrument} from './scenes.js';
import type {AppSettings} from './app-settings.js';
import type {HeldNote, PulseNote, NoteDestination} from './note-bus.js';
import {NoteSceneRegistry} from './scene-registry.js';
import {NoteSceneQuality, observePictureQuality} from './scene-quality.js';
import type {PictureQuality} from './scene-quality.js';
import {NoteStore} from './store.js';
import {NoteSceneNotice} from '../ui/scene-notice.js';

/** navigator.deviceMemory (Chrome) is not in TypeScript's DOM types. */
type NavigatorMemory = Navigator & {deviceMemory?: number};

export interface SceneWiringHost {
  /** The page's URL parameters (?sharedPool, ?audioOnly, ?quality). */
  params: URLSearchParams;
  /** The instrument's live settings (read on every use: a setup replaces the object). */
  settings(): AppSettings;
  /** The one tempo the page shows (the click's), which the scenes pulse to. */
  tempo(): number;
  /** The held notes (the note bus's). */
  held(): Map<number, HeldNote>;
  /** What is sounding: the held notes and the audio pulses. */
  notes(): Map<number, HeldNote | PulseNote>;
  /** The scenes' shared musical envelopes, as they stand this frame. */
  expression(): unknown;
  /** The playing surface (#light-canvas): Galaxy's canvas, and where Pool reads the pointer. */
  surface: HTMLCanvasElement;
  /** Galaxy's scene, made at boot (read when its entry first loads). */
  galaxy(): unknown;
  /** Prism and the Dance Floor's walk renderer. */
  page: PageScenes;
  /** Pool's controls and the live meter used by Blue Hour, Static and Halation. */
  instrument(): SceneInstrument;
}

export interface SceneWiring {
  readonly host: SceneHost;
  /** Pool is a scene of its own on this page (else Galaxy draws the Pool ground). */
  readonly poolRequested: boolean;
  /** Pool opens the page and has not presented yet: the cover and the note gate hold. */
  pending(): boolean;
  /** A scene other than Galaxy is drawing (Galaxy draws a Pool that is loading or could not load, and a ground no scene
      renders): the fluid light leaves its effects to that scene. */
  sceneActive(): boolean;
  /** The scene on screen as the settings call it ('cloud' for Galaxy, 'pool' for Galaxy's simple Pool view). */
  visualWorld(): string;
  /** Pool shows and has loaded (its meshes are in and the scene host attached it). */
  poolActive(): boolean;
  /** The ground changed: the host shows its scene, the page wears its light or dark surround, session.scene follows. */
  applyGround(): void;
  /** Where Pool's opening begins: `requested` is the ?scene= the page asked for (else the saved ground). */
  startOpening(requested: {id: string} | null): void;
  /** Each frame while Pool opens the page. */
  poolOpening(): void;
  /** The note bus's 'scenes' destination: the active scene plays the note (Pool too: it lights its water once loaded);
      every loaded one hears it end. */
  readonly destination: NoteDestination;
}

export function createSceneWiring(o: SceneWiringHost): SceneWiring {
  const poolRequested = o.params.get('sharedPool') !== '0' && !o.params.has('audioOnly');
  let pending = false;
  const memory = (navigator as NavigatorMemory).deviceMemory as number, threads = navigator.hardwareConcurrency;
  const constrained = matchMedia('(pointer:coarse)').matches || (memory > 0 && memory <= 4) || (threads > 0 && threads <= 4);
  const host = createSceneHost({registry: NoteSceneRegistry, catalog: NoteScenes, quality: NoteSceneQuality, document,
    constrained, qualityMode: o.params.get('quality'), hidden: () => document.hidden,
    ground: () => o.settings().ground, held: o.held, mount: c => { o.surface.after(c); },
    settings: o.settings, notes: o.notes, expression: o.expression, tempo: o.tempo,
    surface: o.surface, galaxy: o.galaxy, pool: poolRequested, page: o.page, instrument: o.instrument, notice: () => NoteSceneNotice});
  // The picture governor's published state, on the page's root element, written only when it changes.
  const writePicture = (q: PictureQuality): void => {
    const d = document.documentElement.dataset;
    d.pictureQuality = q.level; d.pictureScale = String(q.scale); d.pictureReason = q.reason; d.pictureAudio = q.audio; d.pictureTake = q.take;
  };
  observePictureQuality(writePicture);
  function sceneActive() { const e = host.drawing(); return !!e && !e.core; }
  function visualWorld() { const ground = o.settings().ground; return sceneActive() ? ground : ground === 'pool' ? 'pool' : 'cloud'; }
  function poolActive() { return host.isActive('pool') && host.ready(); }
  function applyGround() {
    const settings = o.settings();
    host.sync();
    // Clear water uses the dark studio surround; Ink keeps the light controls.
    const lightScene = sceneActive() && host.active()!.light;
    document.body.classList.toggle('light-ground', settings.ground === 'light' || settings.ground === 'pool' || !!lightScene);
    document.body.classList.toggle('paper-world', !!lightScene);
    document.body.classList.toggle('pale-scene', document.body.classList.contains('light-ground') || (settings.ground === 'aquarium' && settings.aquariumLook === 'opal')); // type on a pale picture: firmer halo
    NoteStore.setSession({scene: visualWorld()});
  }
  function startOpening(requested: {id: string} | null) {
    pending = poolRequested && (requested ? requested.id : o.settings().ground) === 'pool';
    if (!pending) document.documentElement.classList.remove('pool-loading');
    document.body.setAttribute('aria-busy', String(pending));
  }
  function finishOpening() {
    pending = false;
    NoteStore.setSession({inputReady: !window.NoteRecovery?.active, loading: false});
    document.body.setAttribute('aria-busy', 'false');
    document.documentElement.classList.remove('pool-loading');
  }
  // Done once Pool's canvas reports its first presented frame, or it could not load (the scene notice says so), or
  // another scene was chosen meanwhile.
  function poolOpening() {
    if (!pending) return;
    const pool = host.state().find(s => s.id === 'pool'), canvas = host.canvas('pool');
    if (!host.isActive('pool') || (pool && pool.failed) || (canvas && canvas.dataset.ready === 'true')) finishOpening();
  }
  const destination: NoteDestination = {name: 'scenes',
    lightOn(note, e) { host.noteOn({midi: e.midi, vel: e.velocity, x: e.x, y: e.y, positioned: e.positioned, note}); },
    lightOff(note, midi) { host.noteOff(midi); },
    move(midi, x, y) { host.move(midi, x, y); },
    pulseOn(pulse, e) { host.noteOn({midi: e.id, vel: e.velocity, x: e.x, y: e.y, positioned: true, continuous: true, note: pulse}); },
    pulseCut(id) { host.noteOff(id); },
    pulseOff(id) { host.noteOff(id); }};
  return {host, poolRequested, pending: () => pending, sceneActive, visualWorld, poolActive, applyGround, startOpening, poolOpening, destination};
}
