/* Browser object identity, property reads and warnings around Rust catalog policy. */
import type {InstrumentCatalogBackend, InstrumentRecord, ResolvedSound, SoundDefaults, SoundSettings} from './audio-instruments.js';
interface Core extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  note_catalog_version(): number;
  note_catalog_json(): number;
  note_catalog_json_len(): number;
  note_catalog_number(code: number, operation: number, value: unknown): number;
  note_catalog_sound_next(code: number, step: number, reply: number): number;
}
const FUNCTIONS = ['note_catalog_version', 'note_catalog_json', 'note_catalog_json_len', 'note_catalog_number', 'note_catalog_sound_next'];
export function readRustInstrumentCatalogCore(exports: WebAssembly.Exports): Core {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust instrument catalog is missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust instrument catalog is missing its memory.');
  const core = exports as Core;
  if (core.note_catalog_version() !== 1) throw new Error('Rust instrument catalog has an unsupported ABI; rebuild the website.');
  return core;
}
export function createRustInstrumentCatalogBackend(exports: WebAssembly.Exports): InstrumentCatalogBackend {
  const core = readRustInstrumentCatalogCore(exports), pointer = core.note_catalog_json(), length = core.note_catalog_json_len();
  const data = JSON.parse(new TextDecoder('utf-8', {fatal:true}).decode(new Uint8Array(core.memory.buffer, pointer, length))) as {
    records: Omit<InstrumentRecord, 'releaseSeconds' | 'releaseFromDisplay'>[];
    fallback: string; defaultGroups: number[]; releaseCoercion: number[]; inverseCoercion: number[];
  };
  // The original operators have distinct host conversion errors (notably BigInt).
  // Rust describes the required conversion; all musical arithmetic stays in Rust.
  const coerce = (value: unknown, mode: number): unknown => mode === 0 ? 0 : mode === 1 ? value : (value as number) * 1;
  const defaults = new Map<number, SoundDefaults>(), codes = new Map<InstrumentRecord, number>();
  const records = data.records.map((r, code): InstrumentRecord => {
    const group = data.defaultGroups[code];
    let soundDefaults = r.soundDefaults;
    if (group && r.soundDefaults) {
      if (!defaults.has(group)) defaults.set(group, r.soundDefaults);
      soundDefaults = defaults.get(group)!;
    }
    const record: InstrumentRecord = Object.freeze({samples:r.samples, soundDefaults, minAttackMs:r.minAttackMs,
      id:r.id, name:r.name, description:r.description, gm:r.gm, engine:r.engine, bus:r.bus,
      controls:Object.freeze(r.controls.slice()),
      // Organ's fixed release does not observe or coerce its unused argument.
      releaseSeconds:(value: number) => core.note_catalog_number(code, 0, coerce(value, data.releaseCoercion[code])),
      releaseFromDisplay:(value: number) => core.note_catalog_number(code, 1, coerce(value, data.inverseCoercion[code]))});
    codes.set(record, code); return record;
  });
  const map = new Map<unknown, InstrumentRecord>(records.map(r => [r.id, r])), warned = new Set<unknown>();
  function byId(id: string): InstrumentRecord {
    const record = map.get(id);
    if (!record) throw new Error('Unknown instrument: ' + id);
    return record;
  }
  const fallback = byId(data.fallback);
  // The host's own instruments (desktop: the stock suite and the library), by id: each answers with its own id and name
  // over the fallback's sound rules (the host plays it; the page only names it). One record per id and name.
  let others: ((id: string) => string | null) | null = null;
  const named = new Map<string, InstrumentRecord>();
  function other(id: string): InstrumentRecord | null {
    const name = others?.(id);
    if (!name) return null;
    const key = id + '\u0000' + name;
    let record = named.get(key);
    if (!record) {
      record = Object.freeze({...fallback, id, name, description: ''});
      codes.set(record, codes.get(fallback)!); named.set(key, record);
    }
    return record;
  }
  function resolve(id: unknown): InstrumentRecord {
    const record = map.get(id) || (typeof id === 'string' ? other(id) : null);
    if (record) return record;
    if (!warned.has(id)) {
      warned.add(id);
      try { console.warn('NOTE: unknown instrument "' + (id as string) + '"; playing ' + fallback.name + ' instead.'); } catch (_) {}
    }
    return fallback;
  }
  function sound(settings: SoundSettings, id: unknown): ResolvedSound {
    const record = resolve(id), code = codes.get(record)!;
    let step = 0, stored: any, attack: unknown, release: unknown, brightness: unknown, organRegistration: string | undefined;
    // Only the host touches JS properties and coerces values through the scalar ABI.
    // Rust chooses every source, fallback and subsequent read, including repeat getters.
    for (;;) {
      let reply = 0;
      switch (step) {
        case 0: reply = record === resolve(settings.instrument) ? 2 : 0; break;
        case 1: stored = settings; break;
        case 2: reply = settings.instrumentSounds ? 2 : 0; break;
        case 3: stored = settings.instrumentSounds![record.id]; reply = stored ? 2 : 0; break;
        case 4: stored = record.soundDefaults; break;
        case 5: case 6: { const value = stored.attackMs; reply = value === undefined ? 0 : value === null ? 1 : 2; break; }
        case 7: attack = settings.attackMs; break;
        case 8: attack = stored.attackMs; break;
        case 9: attack = core.note_catalog_number(code, 3, attack); break;
        case 10: case 11: { const value = stored.releaseMs; reply = value === undefined ? 0 : value === null ? 1 : 2; break; }
        case 12: release = settings.releaseMs; break;
        case 13: release = stored.releaseMs; break;
        case 14: case 15: { const value = stored.brightness; reply = value === undefined ? 0 : value === null ? 1 : 2; break; }
        case 16: brightness = settings.brightness; break;
        case 17: brightness = stored.brightness; break;
        case 18: organRegistration = settings.organRegistration; break;
        case 19: return {attackMs:attack as number, releaseMs:release as number, brightness:brightness as number, organRegistration};
        default: throw new Error('Rust instrument catalog returned an invalid sound step.');
      }
      step = core.note_catalog_sound_next(code, step, reply);
    }
  }
  return {
    backend:'rust', list:Object.freeze(records), ids:records.map(r => r.id), FALLBACK:data.fallback,
    byId, resolve, has:(id: unknown) => map.has(id),
    releaseTime:(id: unknown, ms: number) => core.note_catalog_number(codes.get(resolve(id))!, 2, ms * 1),
    soundDefaults:<D>(id: unknown, appDefaults: D) => resolve(id).soundDefaults || appDefaults,
    applyMinimums<S extends {instrument?: unknown; attackMs?: unknown}>(settings: S): S {
      const record = resolve(settings.instrument), min = record.minAttackMs;
      // Relational comparison is a host coercion: unlike ToNumber it accepts BigInt.
      if ((settings.attackMs as number) < min) settings.attackMs = min;
      return settings;
    },
    sound,
    nameOthers: name => { others = name; },
  };
}
