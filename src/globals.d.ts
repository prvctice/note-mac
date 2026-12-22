/* The page's window globals: the only ones left. Modules import what they use from the module that owns it
   (src/app.ts is the page's one module entry); what stays global is what cannot be imported: classic scripts and
   inline scripts that run during parse, another page's or the worker's needs, injected data, and the test facade.
   Declarations only (no import or export at the top level), one per global, each with who needs it and why. */

// ---- startup.ts: window.NoteRecovery. A classic <head> script: recovery is armed before the first paint and before any
// module, so it cannot import or be imported. Read by note-intro.ts (the cover's reveal), main.ts and Pool (out of play
// while it is up), the test harnesses. main.ts fills `instrument` once it has the two calls the recovery screen makes.
interface NoteRecoveryApi {
  /** The recovery screen is up and the instrument out of play (not while it only offers to keep waiting). */
  active: boolean;
  show(message: string, waiting?: boolean, detail?: string): void;
  /** Loading finished: cancels the slow-load timer and closes a keep-waiting screen. */
  ready(): void;
  /** Set by main.ts: an interruption (not a keep-waiting screen) releases every note and stops a take. */
  instrument?: {releaseAllNotes(): void; stopRecording(notice: string): void};
  /** Set by main.ts: true for a canvas whose lost WebGL context the app recovers by itself (Galaxy's surface, the
      scene host's scene canvases). */
  graphics?(target: EventTarget | null): boolean;
  /** A webglcontextlost on `target` is the app's own business, not an interruption: a canvas the app has already
      removed from the page (a scene it released), or one main.ts's graphics() recovers. */
  recovers(target: EventTarget | null): boolean;
  /** The browser deferred layout notifications to the next frame. */
  deferredResize(event: ErrorEvent): boolean;
}
declare var NoteRecovery: NoteRecoveryApi;

// ---- scene-catalog.ts: window.NoteScenes. A classic <head> script: index.html's inline loading line names the scene
// from it during parse, before any module runs, so it stays a global; modules read it as window.NoteScenes, and node
// tests and the release builder run the file in node:vm.
/** A settings object as the catalog reads and migrates it: scene keys, and each scene's remembered ones in worlds. */
interface SceneSettingsBag { [key: string]: unknown }
interface SceneSettingSpec {
  default: unknown;
  min?: number; max?: number; step?: number;
  options?: unknown[];
  /** What an unknown saved choice reads as, where a migration says so. */
  fallback?: unknown;
  fixed?: boolean;
  /** Follows the scene you are in; never taken from a look. */
  world?: boolean;
}
interface SceneLook { id: string; name: string; values: SceneSettingsBag }
interface SceneSubject { key: string; label: string; options: {value: string; label: string; values?: SceneSettingsBag}[] }
interface CatalogSceneRecord {
  id: string; name: string; group: string; poster: string; tagline: string; accent: string; howTo: string;
  /** The ES module the scene loads from (root-relative), for module scenes. */
  module?: string;
  looks: SceneLook[];
  settings: string[];
  subject?: SceneSubject;
  /** Its place in `list`. */
  index: number;
}
interface NoteScenesApi {
  /** Present after the required Rust catalog policy has been installed. */
  readonly backend?: 'rust';
  readonly groups: {name: string; scenes: CatalogSceneRecord[]}[];
  /** The order of a first visit: a new page opens on the first, and the welcome tour goes through them. */
  readonly list: CatalogSceneRecord[];
  /** The same scenes as the Visual panel lists them: the newest first. */
  readonly panel: CatalogSceneRecord[];
  byProgram(number: number): CatalogSceneRecord | null;
  byId(id: unknown): CatalogSceneRecord | null;
  index(id: unknown): number;
  /** An id, an alias ('galaxy', 'dance-floor', …) or a legacy ground ('dark', 'paper', …). */
  resolve(idOrAlias: unknown): CatalogSceneRecord | null;
  posterUrl(id: unknown): string | null;
  lookFor(sceneId: unknown, values: SceneSettingsBag | null | undefined): string | null;
  subjectFor(sceneId: unknown, values: SceneSettingsBag | null | undefined): string | null;
  /** Every scene setting key, or one scene's (owned and shared). */
  settingKeys(id?: string | null): string[];
  settingDefaults(): SceneSettingsBag;
  settingSpec(key: string): SceneSettingSpec | null;
  /** A value a look or draft may set, kept to its range or options; undefined when it cannot be used. */
  clampSetting(key: string, value: unknown): unknown;
  fixedSettings(): SceneSettingsBag;
  forSceneLooks(merged: SceneSettingsBag, id: string, fn: (look: SceneSettingsBag) => void): void;
  /** The scene settings' own migrations of an old save, in order; returns merged. */
  migrateSettings<S extends SceneSettingsBag>(merged: S, saved: unknown, defaults: Readonly<SceneSettingsBag>): S;
}
declare var NoteScenes: NoteScenesApi;

// ---- index.html's first inline script: when loading began (note-intro.ts holds the cover at least 850 ms from it).
declare var noteIntroStarted: number;


// ---- src/app.ts, only when the page URL has ?test: the test facade (src/core/test-facade.ts: the instrument's API, the
// test readings and the parts the harnesses drive). Nothing in the app reads it; Pool's study page reads its instrument
// iframe's, and in the app Pool's ?check mode its draw counts. The one deliberate legacy name in the code: dozens of
// harnesses, docs and habits use it.
declare var __vizi: import('./core/instrument.js').TestFacade | undefined;
