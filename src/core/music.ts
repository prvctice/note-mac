/* Shared musical names. Rust owns the catalog and recognition rules; these
   stable metadata exports become readable when bootstrap installs the backend. */
export interface KeySettings { root?: unknown; scale?: unknown; scaleMode?: unknown }
export interface MusicCatalog {
  roots: string[];
  scaleLabels: [string, string][];
  keyScales: [string, string][];
  keyModes: [string, 'major' | 'minor'][];
  chords: [number[], string][];
}
export interface MusicBackend {
  readonly backend: 'rust';
  readonly catalog: MusicCatalog;
  noteName(midi: number): string;
  keyName(settings: KeySettings): string;
  chordName(midis: readonly number[] | null | undefined): string | null;
  soundingName(midis: readonly number[]): string;
  /** Chords mode's names: each scale degree's chord in the key, [pitch class, name] in scale order. */
  keyChords(root: number, minor: boolean, exts: number): [number, string][];
  /** Play → Chords' screen: what these chord settings play from Dm7 on D3 over one bar, [midi, from, to] in beats. */
  chordsPreview(settings: object, bpm: number): [number, number, number][];
}
let backend: MusicBackend | undefined, used = false, catalogReady = false;
const roots: string[] = [], scaleLabels: Record<string, string> = {}, keyScales: Record<string, string> = {},
  keyModes: Record<string, 'major' | 'minor'> = {}, chords: [number[], string][] = [];
function requireCatalog(): void {
  if (!catalogReady) throw new Error('The Rust music catalog has not been initialized.');
  used = true;
}
// Importing a facade is safe before bootstrap, but an eager consumer cannot
// silently observe an empty catalog. Identities remain stable across imports.
function metadata<T extends object>(target: T): T {
  return new Proxy(target, {
    get(object, key, receiver) { requireCatalog(); return Reflect.get(object, key, receiver); },
    ownKeys(object) { requireCatalog(); return Reflect.ownKeys(object); },
    getOwnPropertyDescriptor(object, key) { requireCatalog(); return Reflect.getOwnPropertyDescriptor(object, key); },
    has(object, key) { requireCatalog(); return Reflect.has(object, key); },
  });
}
export const ROOT_NAMES: readonly string[] = metadata(roots);
export const SCALE_LABELS: Readonly<Record<string, string>> = metadata(scaleLabels);
export const KEY_SCALE_NAMES: Readonly<Record<string, string>> = metadata(keyScales);
export const SCALE_KEY_MODE: Readonly<Record<string, 'major' | 'minor'>> = metadata(keyModes);
export const CHORD_SHAPES: readonly (readonly [readonly number[], string])[] = metadata(chords);

export function installRustMusic(next: MusicBackend): void {
  if (used) throw new Error('The Rust music naming model is already in use.');
  roots.splice(0, roots.length, ...next.catalog.roots);
  chords.splice(0, chords.length, ...next.catalog.chords);
  for (const [target, entries] of [[scaleLabels, next.catalog.scaleLabels], [keyScales, next.catalog.keyScales], [keyModes, next.catalog.keyModes]] as const) {
    for (const key of Object.keys(target)) delete target[key];
    Object.assign(target, Object.fromEntries(entries));
  }
  backend = next; catalogReady = true;
}
function required(): MusicBackend {
  if (!backend) throw new Error('The Rust music naming model has not been initialized.');
  used = true; return backend;
}
export function musicBackend(): 'rust' { return required().backend; }
export function noteName(midi: number): string { return required().noteName(midi); }
export function keyName(settings: KeySettings): string { return required().keyName(settings); }
export function chordName(midis: readonly number[] | null | undefined): string | null { return required().chordName(midis); }
export function keyChords(root: number, minor: boolean, exts = 0): [number, string][] { return required().keyChords(root, minor, exts); }
export function chordsPreview(settings: object, bpm: number): [number, number, number][] { return required().chordsPreview(settings, bpm); }
