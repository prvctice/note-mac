/* The settings schema: how a stored settings blob becomes the settings main.js plays with.

   Loading is one ordered pipeline (SETTINGS_STEPS). Most steps are normalizations that run on every load (session-only
   values, clamps, retired keys, the scene catalog's own migrations). The numbered steps are one-time migrations: each
   ran once for every old save and left a flag in the settings (`chromaticDefaultV1`, …), and each is numbered. The
   stored blob carries `schemaVersion` (the highest number it has been through), so a save written by this code skips
   the migrations by number; a save from before the numbers (no schemaVersion: every `vizi-light-v1` blob and every
   setup snapshot) skips each one by its flag, exactly as the old loader did. The flags stay in the settings: the
   setup snapshots in the library carry them, and a rollback reads them.

   The result of loading any blob is the object (same keys, same order, same values) that main.js's loader produced
   before this file existed; tests/settings-migrations.cjs holds that loader verbatim and compares the two on a corpus.
   One difference, on purpose: a ground no scene renders now opens Galaxy (known-ground), the scene that drew it.

   Rules: append a migration with the next number and a flag; never reorder, renumber or edit an old one. The scene
   settings' own migrations stay with the scenes in scene-catalog.js (append-only too) and run as the `scenes` step.

   The defaults and three helpers come from the page (the scene catalog and two audio modules are classic page scripts
   loaded before main.js), so this module is pure and runs the same in Node. */

/** A settings object: the instrument's keys (main.js DEFAULTS) and every scene's (scene-catalog.js). */
export interface Settings {
  [key: string]: unknown;
  instrument?: unknown; attackMs?: unknown; releaseMs?: unknown; brightness?: unknown; reverb?: unknown;
  root?: unknown; scale?: unknown; scaleMode?: unknown; countIn?: unknown; accompanimentVolume?: unknown;
  organRegistration?: unknown; organChorus?: unknown; mixer?: unknown; metronomeOn?: unknown; metronomeVolume?: unknown;
  world?: unknown; ground?: unknown; worlds?: unknown; instrumentSounds?: unknown;
}
/** What JSON.parse made of a stored blob: an object (arrays included, as before) or {} for anything else. */
export type SavedSettings = Settings | unknown[];

export interface SettingsDeps {
  /** main.js DEFAULTS: the scene catalog's defaults with the instrument's laid over them. */
  readonly defaults: Readonly<Settings>;
  /** NoteScenes.migrateSettings(merged, saved, defaults): the scene settings' own steps. */
  migrateScenes(merged: Settings, saved: SavedSettings, defaults: Readonly<Settings>): unknown;
  /** NoteAudioEngine.mixer.normalize(mixer). Called only when a mixer is saved. */
  normalizeMixer(mixer: unknown): unknown;
  /** NoteInstruments.applyMinimums(settings): raises the attack to the instrument's minimum. */
  applyMinimums(settings: Settings): unknown;
  /** Whether a scene renders this ground (absent: every ground is kept). */
  isGround?(ground: unknown): boolean;
}

export interface StepContext {
  readonly merged: Settings;
  /** The save as stored, without schemaVersion. */
  readonly saved: SavedSettings & Settings;
  readonly defaults: Readonly<Settings>;
  readonly deps: SettingsDeps;
}
export interface Normalization { readonly id: string; readonly version?: undefined; run(c: StepContext): void; }
export interface Migration {
  readonly id: string;
  /** 1, 2, 3, … in the order they shipped. */
  readonly version: number;
  /** The flag this migration leaves in the settings. */
  readonly flag: string;
  /** Whether a save from before the numbers still needs it (the old loader's own test, kept as it was). */
  pending(c: StepContext): boolean;
  run(c: StepContext): void;
}
export type SettingsStep = Normalization | Migration;
/** Rust supplies metadata before any schema operation or storage version read. */
export interface SettingsBackend {
  readonly backend: 'rust';
  readonly steps: readonly SettingsStep[];
  readonly migrations: readonly Migration[];
  readonly schemaVersion: number;
  isMigration(step: SettingsStep): boolean;
  parseSettings(text: string | null | undefined): SavedSettings;
  splitVersion(saved: SavedSettings): {version: number; saved: SavedSettings};
  loadSettings(stored: SavedSettings, deps: SettingsDeps): Settings;
  encodeSettings(settings: Settings, legacyPrint?: string): string;
  encodeLegacySettings(settings: Settings): string;
  legacyPrintOf(text: string): string | null;
}
let backend: SettingsBackend | undefined, used = false;
export let SETTINGS_STEPS: readonly SettingsStep[] = [];
export let SETTINGS_MIGRATIONS: readonly Migration[] = [];
export let SETTINGS_SCHEMA_VERSION: number;
function required(): SettingsBackend {
  if (!backend) throw new Error('Rust settings have not been initialized.');
  used = true;
  return backend;
}
export function installRustSettings(next: SettingsBackend): void {
  if (used) throw new Error('Rust settings are already in use.');
  backend = next;
  SETTINGS_STEPS = next.steps.map(step => {
    const run = (c: StepContext): void => { required(); step.run(c); };
    if (next.isMigration(step)) {
      const migration = step as Migration;
      return {version: migration.version, id: migration.id, flag: migration.flag,
        pending: (c: StepContext): boolean => { required(); return migration.pending(c); }, run};
    }
    return {id: step.id, run};
  });
  SETTINGS_MIGRATIONS = SETTINGS_STEPS.filter(step => next.isMigration(step)) as Migration[];
  SETTINGS_SCHEMA_VERSION = next.schemaVersion;
}
/** Storage metadata uses this lazy accessor because the looper imports storage during bootstrap. */
export function settingsBackend(): 'rust' { return required().backend; }
export function settingsSchemaVersion(): number { return required().schemaVersion; }
export const isMigration = (step: SettingsStep): step is Migration => required().isMigration(step);
export const parseSettings = (text: string | null | undefined): SavedSettings => required().parseSettings(text);
export const splitVersion = (saved: SavedSettings): {version: number; saved: SavedSettings} => required().splitVersion(saved);
export const loadSettings = (stored: SavedSettings, deps: SettingsDeps): Settings => required().loadSettings(stored, deps);
export const encodeSettings = (settings: Settings, legacyPrint?: string): string => required().encodeSettings(settings, legacyPrint);
export const encodeLegacySettings = (settings: Settings): string => required().encodeLegacySettings(settings);
export const legacyPrintOf = (text: string): string | null => required().legacyPrintOf(text);
