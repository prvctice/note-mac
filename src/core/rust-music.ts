/* Scalar, owned-request boundary for the shared naming model. Browser iterable
   and property/coercion callbacks are kept in their original evaluation order. */
import type {MusicBackend, MusicCatalog, KeySettings} from './music.js';
export interface RustMusicCore {
  note_music_version(): number;
  note_music_chord_needed(length: number): number;
  note_music_new(kind: number, value: number): number;
  note_music_push(id: number, lane: number, value: number): void;
  note_music_finish(id: number): number;
  note_music_length(id: number): number;
  note_music_unit(id: number, index: number): number;
  note_music_free(id: number): void;
  note_music_live(): number;
}
const FUNCTIONS = ['note_music_version', 'note_music_chord_needed', 'note_music_new', 'note_music_push',
  'note_music_finish', 'note_music_length', 'note_music_unit', 'note_music_free', 'note_music_live'] as const;
export function readRustMusicCore(exports: WebAssembly.Exports): RustMusicCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust music naming is missing ' + name);
  const core = exports as unknown as RustMusicCore;
  if (core.note_music_version() !== 1) throw new Error('Rust music naming has an unsupported ABI; rebuild the website.');
  return core;
}
export function createRustMusicBackend(exports: WebAssembly.Exports): MusicBackend {
  const core = readRustMusicCore(exports);
  function run(kind: number, value = 0, populate?: (id: number) => void): string | null | number {
    const id = core.note_music_new(kind, value);
    if (!id) throw new Error('Rust music naming could not allocate a request.');
    try {
      populate?.(id);
      const result = core.note_music_finish(id);
      if (result === 2) return null;
      if (result === 3) return NaN;
      if (result !== 1) throw new Error('Rust music naming could not complete the request.');
      let text = '';
      const length = core.note_music_length(id);
      for (let index = 0; index < length; index++) text += String.fromCharCode(core.note_music_unit(id, index));
      return text;
    } finally { core.note_music_free(id); }
  }
  const catalog = JSON.parse(run(4) as string) as MusicCatalog;
  const keyScaleNames = Object.fromEntries(catalog.keyScales);
  return {
    backend: 'rust', catalog,
    noteName: midi => run(0, midi) as string,
    keyName(settings: KeySettings): string {
      // These are host lookups/coercions, including inherited object metadata.
      // Root is read after scale, and suffix conversion happens after root.
      const scale = settings.scaleMode === 'scale' ? keyScaleNames[String(settings.scale)] || '' : '';
      const root = Number(settings.root) || 0;
      const suffix = scale ? '' + scale : '';
      return run(1, root, id => {
        for (let index = 0; index < suffix.length; index++) core.note_music_push(id, 2, suffix.charCodeAt(index));
      }) as string;
    },
    chordName(midis): string | null {
      if (!midis || !core.note_music_chord_needed(midis.length)) return null;
      return run(2, 0, id => {
        // Spread first, then numeric conversion, then the separately observed
        // forEach method, exactly as the original Math.min(...midis) path.
        const bass = [...midis];
        for (const midi of bass) core.note_music_push(id, 0, midi);
        midis.forEach(midi => { core.note_music_push(id, 1, midi); });
      }) as string | null;
    },
    soundingName(midis): string {
      return run(3, 0, id => { for (const midi of midis) core.note_music_push(id, 1, midi); }) as string;
    },
    keyChords(root, minor, exts) {
      return JSON.parse(run(5, root, id => { core.note_music_push(id, 1, minor ? 1 : 0); core.note_music_push(id, 1, exts); }) as string) as [number, string][];
    },
    chordsPreview(settings, bpm) {
      const text = JSON.stringify(settings);
      return JSON.parse(run(6, bpm, id => { for (let i = 0; i < text.length; i++) core.note_music_push(id, 2, text.charCodeAt(i)); }) as string) as [number, number, number][];
    },
  };
}
