/* The instrument's settings as main.ts keeps them: the instrument's own defaults (every scene's are declared with the
   scene in scene-catalog.ts), the defaults and scene keys derived from the catalog, loading a stored blob or a setup's
   snapshot through settings.ts, a scene's snapshot, and switching scenes (each scene's settings remembered in
   settings.worlds) with the facade's scene-settings calls. main.ts creates both halves; node tests build them on the
   real catalog and storage. Import-only. */
import type {Settings, SettingsDeps} from './settings.js';
import type {PitchSettings} from './note-normalizer.js';
import type {ClickSettings} from '../audio/click.js';
import type {InstrumentSettings} from '../audio/instruments.js';
import type {SetupSettings} from '../record/setup.js';
import type {TakeLogSettings} from '../record/take-log.js';
import type {ControlSettings} from '../ui/sound-controls.js';
import type {GalaxySettings} from '../../scenes/galaxy/app-scene.js';
import type {EngineSettings} from '../audio/audio-engine.js';
import type {PrismSettings} from '../../scenes/prism/prism-scene.js';
import type {WalkSettings} from '../../scenes/walk/skate-scene.js';

/** The live settings object: every default key is present once loaded, the instrument's and every scene's. What each
 * module main.ts creates reads from it is that module's own settings type; this is all of them at once. */
export type AppSettings = Settings & PitchSettings & ClickSettings & InstrumentSettings & SetupSettings & TakeLogSettings &
  ControlSettings & GalaxySettings & EngineSettings & PrismSettings & WalkSettings & {
    bpm: number; root: number; octaveBase: number; metronomeVolume: number; countIn: number; showStats: boolean; keyboardMin: boolean;
    ground: string; world: string; walkMode?: string;
    worlds?: Record<string, SceneSettingsBag | undefined>;
  };

/** What the settings model reads from the page: the scene catalog, the storage layer and two audio helpers. */
export interface SettingsModelHost {
  catalog: Pick<NoteScenesApi, 'settingDefaults' | 'settingKeys' | 'fixedSettings' | 'migrateSettings' | 'byId'>;
  storage: {read(id: 'settings'): unknown};
  /** NoteAudioEngine.mixer.normalize (read when a saved mixer is loaded). */
  normalizeMixer(mixer: unknown): unknown;
  /** NoteInstruments.applyMinimums. */
  applyMinimums(settings: Settings): unknown;
}
export interface SettingsModel {
  readonly backend?: 'rust';
  /** The scene catalog's defaults with the instrument's laid over them. */
  readonly defaults: AppSettings;
  /** Every scene setting key, and 'ground'. */
  readonly visualKeys: string[];
  /** The schema settings.ts loads through: the every-load normalizations and the numbered migrations. */
  schema(): SettingsDeps;
  /** note.settings as stored (none: the defaults), or a setup's snapshot. */
  load(snapshot?: unknown): AppSettings;
  /** The scene settings of `source` (visual keys only), with the fixed ones. */
  snapshot(source: SceneSettingsBag): SceneSettingsBag;
}

/** What switching scenes reads and calls on the page. */
export interface SceneSwitchHost {
  catalog: Pick<NoteScenesApi, 'byId' | 'settingSpec' | 'clampSetting' | 'fixedSettings'>;
  model: Pick<SettingsModel, 'defaults' | 'visualKeys' | 'snapshot'>;
  /** The live settings (read on every call: opening a setup replaces the object). */
  settings(): AppSettings;
  /** The scene on screen ('cloud' for Galaxy, 'pool' for Galaxy's Pool view). */
  visualWorld(): string;
  /** The welcome scenes, while they run (a scene you choose stops them). */
  welcome(): {stop(): void} | null;
  save(): void;
  applyGround(): void;
  refreshControls(): void;
  /** The simple Pool view's toy for the current pet, loaded on first need. */
  ensureDucks(): void;
}
export interface SceneSwitch {
  readonly backend?: 'rust';
  /** Shows `world`, remembering the current scene's settings and restoring `world`'s (automatic: the welcome scenes). */
  switchWorld(world: string, automatic?: boolean): void;
  /** A scene's settings to browse or edit as a draft (never the live object). */
  getSceneSettings(world: string): SceneSettingsBag;
  /** Shows `world` with a draft's scene settings, each kept to its declared range or options; unknown scenes are ignored. */
  applySceneSettings(world: string, draft: SceneSettingsBag): void;
}

/** Instrument defaults are materialized once from Rust, in the shipped field order. */
export interface InstrumentDefaults {
  reverb:number; volume:number; accompanimentVolume:number; attackMs:number; releaseMs:number; brightness:number;
  rotary:string; organRegistration:string; organChorus:string; instrument:string; scale:string; root:number;
  scaleMode:string; octaveBase:number; keyboardMin:boolean; keyboardLayout:string; metronomeOn:boolean; metronomeVolume:number;
  countIn:number; bpm:number; showStats:boolean; world:string; ground:string;
}
export interface AppSettingsBackend {
  readonly instrumentDefaults: InstrumentDefaults;
  createModel(host:SettingsModelHost):SettingsModel;
  createSwitch(host:SceneSwitchHost):SceneSwitch;
}
let backend:AppSettingsBackend|undefined, used=false;
export let INSTRUMENT_DEFAULTS:InstrumentDefaults;
function required():AppSettingsBackend {if(!backend)throw new Error('Rust application settings have not been initialized.');used=true;return backend;}
export function installRustAppSettings(next:AppSettingsBackend):void {if(used)throw new Error('Rust application settings are already in use.');backend=next;INSTRUMENT_DEFAULTS=next.instrumentDefaults;}
export const createSettingsModel=(host:SettingsModelHost):SettingsModel=>required().createModel(host);
export const createSceneSwitch=(host:SceneSwitchHost):SceneSwitch=>required().createSwitch(host);
