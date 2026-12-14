/** The attack, release, brightness and reverb a first selection of a voice starts from. */
export interface SoundDefaults { attackMs: number; releaseMs: number; brightness: number; reverb: number }
/** A voice's own sound keys, as stashed per instrument (settings.instrumentSounds[id]); missing or null: the live value. */
export interface VoiceSound { attackMs?: number | null; releaseMs?: number | null; brightness?: number | null }
/** The settings the resolvers read (main.js's live settings object). */
export interface SoundSettings {
  instrument: string;
  attackMs: number;
  releaseMs: number;
  brightness: number;
  organRegistration?: string;
  instrumentSounds?: Record<string, VoiceSound | undefined> | null;
}
/** The sound a voice plays with (sound(settings, id)). */
export interface ResolvedSound { attackMs: number; releaseMs: number; brightness: number; organRegistration: string | undefined }
export interface InstrumentRecord {
  readonly id: string; readonly name: string; readonly description: string; readonly gm: number;
  readonly engine: 'suite' | 'rhodes'; readonly bus: 'suite' | 'rhodes';
  readonly samples: boolean; readonly soundDefaults: SoundDefaults | null; readonly minAttackMs: number;
  readonly controls: readonly string[];
  /** The heard release in seconds for the clamped release setting r (seconds). */
  releaseSeconds(r: number): number;
  /** Heard release in seconds -> release setting in ms. */
  releaseFromDisplay(seconds: number): number;
}

/** Rust owns the authored catalog and sound rules; this facade preserves import identities. */
export interface InstrumentCatalogBackend {
  readonly backend: 'rust';
  readonly list: readonly InstrumentRecord[];
  readonly ids: string[];
  readonly FALLBACK: string;
  byId(id: string): InstrumentRecord;
  resolve(id: unknown): InstrumentRecord;
  has(id: unknown): boolean;
  releaseTime(id: unknown, releaseMs: number): number;
  soundDefaults<D>(id: unknown, appDefaults: D): SoundDefaults | D;
  applyMinimums<S extends {instrument?: unknown; attackMs?: unknown}>(settings: S): S;
  sound(settings: SoundSettings, id: unknown): ResolvedSound;
  /** Instruments the catalog does not author but the host plays (the desktop's stock suite and library): `name` gives
      their names (null: not one of them). resolve() then answers such an id with its own name over the fallback's
      sound rules, without the unknown-instrument warning. */
  nameOthers(name: ((id: string) => string | null) | null): void;
}
let backend: InstrumentCatalogBackend | undefined;
function required(): InstrumentCatalogBackend {
  if (!backend) throw new Error('The Rust instrument catalog has not been initialized.');
  return backend;
}
const records: InstrumentRecord[] = [], names: string[] = [];
function metadata<T extends object>(target: T): T {
  return new Proxy(target, {
    get(object, key, receiver) { required(); return Reflect.get(object, key, receiver); },
    ownKeys(object) { required(); return Reflect.ownKeys(object); },
    getOwnPropertyDescriptor(object, key) { required(); return Reflect.getOwnPropertyDescriptor(object, key); },
    has(object, key) { required(); return Reflect.has(object, key); },
    isExtensible(object) { required(); return Reflect.isExtensible(object); },
  });
}
export const list: readonly InstrumentRecord[] = metadata(records), ids = metadata(names);
export let FALLBACK = '';
export function installRustInstrumentCatalog(next: InstrumentCatalogBackend): void {
  if (backend) throw new Error('The Rust instrument catalog is already initialized.');
  records.push(...next.list); names.push(...next.ids); FALLBACK = next.FALLBACK;
  Object.freeze(records); backend = next;
}
export const byId = (id: string): InstrumentRecord => required().byId(id);
export const instrumentCatalogBackend = (): 'rust' => required().backend;
export const resolve = (id: unknown): InstrumentRecord => required().resolve(id);
export const has = (id: unknown): boolean => required().has(id);
export const releaseTime = (id: unknown, releaseMs: number): number => required().releaseTime(id, releaseMs);
export const soundDefaults = <D>(id: unknown, defaults: D): SoundDefaults | D => required().soundDefaults(id, defaults);
export const applyMinimums = <S extends {instrument?: unknown; attackMs?: unknown}>(settings: S): S => required().applyMinimums(settings);
export const sound = (settings: SoundSettings, id: unknown): ResolvedSound => required().sound(settings, id);
export const nameOthers = (name: ((id: string) => string | null) | null): void => required().nameOthers(name);
const NoteInstruments = {list, ids, get FALLBACK() { return required().FALLBACK; }, byId, resolve, has, releaseTime, soundDefaults, applyMinimums, sound, nameOthers};
export type NoteInstrumentsApi = typeof NoteInstruments;
export {NoteInstruments};
