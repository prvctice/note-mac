/* A quiet first-visit tour. User input permanently hands control to the player. */
/** start()'s options (scenes: default the catalogue's order). */
export interface TourOptions {
  enabled: boolean; scenes?: string[]; document: Pick<Document, 'hidden' | 'addEventListener' | 'removeEventListener'>;
  schedule?: (fn: () => void, ms: number) => number; cancel?: (id: number) => void;
  remember(): void; ready(): boolean; show(scene: string): void; reducedMotion: boolean;
}
export interface WelcomeTour {
  stop(): void; readonly active: boolean; readonly scene: string; readonly nextAt: number | null; readonly cycling: boolean;
  subscribe(fn: (tour: WelcomeTour) => void): () => void;
}
export interface NoteWelcomeScenesApi { hasSavedScene(raw: string | null): boolean; start(options: TourOptions): WelcomeTour; current?: WelcomeTour }
/** Its page: the catalogue (scene-catalog.js's window.NoteScenes). */
export interface WelcomePage { NoteScenes?: {list: {id: string}[]} }

export function createWelcomeScenes(root: WelcomePage): NoteWelcomeScenesApi {
  function hasSavedScene(raw: string | null): boolean {
    try {
      var saved = JSON.parse(raw as string); // null parses to null
      return !!(saved && typeof saved === 'object' &&
        ((typeof saved.world === 'string' && saved.world) || (typeof saved.ground === 'string' && saved.ground)));
    } catch (_) { return false; }
  }
  function start(options: TourOptions): WelcomeTour {
    var stopped = !options.enabled, timer: number | null = null, index = 0;
    // The tour follows the catalogue's order, starting at its first scene.
    var scenes = options.scenes || (root.NoteScenes ? root.NoteScenes.list.map(function (s) { return s.id; }) : ['murmuration']);
    var doc = options.document, schedule = options.schedule || setInterval, cancel = options.cancel || clearInterval;
    var currentScene = scenes[0], nextAt: number | null = null, listeners: ((tour: WelcomeTour) => void)[] = [];
    function notify() {
      listeners.slice().forEach(function (fn) { fn(handle); });
    }
    function stop() {
      if (stopped) return;
      stopped = true;
      nextAt = null;
      if (timer !== null) cancel(timer);
      ['pointerdown', 'keydown', 'wheel'].forEach(function (event) { doc.removeEventListener(event, stop, true); });
      options.remember();
      notify();
    }
    function tick() {
      if (stopped) return;
      nextAt = Date.now() + 30000;
      if (doc.hidden || !options.ready()) return;
      index = (index + 1) % scenes.length;
      currentScene = scenes[index];
      options.show(currentScene);
      notify();
    }
    if (!stopped) {
      ['pointerdown', 'keydown', 'wheel'].forEach(function (event) { doc.addEventListener(event, stop, {capture:true, passive:true}); });
      if (!options.reducedMotion) {
        timer = schedule(tick, 30000);
        nextAt = Date.now() + 30000;
      }
    }
    var handle: WelcomeTour = {
      stop: stop,
      get active() { return !stopped; },
      get scene() { return currentScene; },
      get nextAt() { return nextAt; },
      get cycling() { return !stopped && !options.reducedMotion; },
      subscribe: function (fn: (tour: WelcomeTour) => void) {
        listeners.push(fn);
        return function () { listeners = listeners.filter(function (l) { return l !== fn; }); };
      }
    };
    api.current = handle;
    return handle;
  }
  const api: NoteWelcomeScenesApi = {hasSavedScene:hasSavedScene, start:start};
  return api;
}

// The page's tour (globalThis is the window; in node, a page without the catalog).
export const NoteWelcomeScenes: NoteWelcomeScenesApi = createWelcomeScenes(globalThis);
