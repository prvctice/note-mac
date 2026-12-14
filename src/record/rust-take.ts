/* Browser boundary for Rust's take model. Only local-calendar access, metadata
   references and PCM chunk lengths stay here; samples/media never cross WASM. */
import type {NoteTakeApi, Take, TakeRecord, LoadedTake, Stamp} from './note-take.js';

export interface RustTakeCore {
  memory: WebAssembly.Memory;
  note_take_version(): number;
  note_take_new(bytes: number): number;
  note_take_input(handle: number): number;
  note_take_run(handle: number): number;
  note_take_output(handle: number): number;
  note_take_output_len(handle: number): number;
  note_take_free(handle: number): void;
}
const FUNCTIONS = ['note_take_version', 'note_take_new', 'note_take_input', 'note_take_run',
  'note_take_output', 'note_take_output_len', 'note_take_free'] as const;
export function readRustTakeCore(exports: WebAssembly.Exports): RustTakeCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust take model is missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust take model is missing its memory.');
  const core = exports as unknown as RustTakeCore;
  if (core.note_take_version() !== 1) throw new Error('Rust take model has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustTakeBackend extends Omit<NoteTakeApi, 'SCHEMA' | 'FIELDS'> { readonly backend: 'rust' }
type WireValue = {kind: string; value?: unknown};
type Command = {kind: string; date?: WireValue; ext?: WireValue};
type RecordValue = {schema: number; fields: [string, WireValue][]};
type Outcome = {kind: string; value: WireValue | RecordValue | Stamp | string};
const PERSISTED = ['id','createdAt','name','scene','mode','containerLabel','containerExt','duration','stamp','bpm','session','midiEvents','pcmStats','downloaded'];
const units = (value: string): number[] => Array.from({length: value.length}, (_, i) => value.charCodeAt(i));
const text = (value: number[]): string => value.map(unit => String.fromCharCode(unit)).join('');

class References {
  private readonly values: unknown[] = [];
  encode(value: unknown): WireValue {
    if (value === undefined) return {kind: 'undefined'};
    if (value === null) return {kind: 'null'};
    if (typeof value === 'boolean') return {kind: 'bool', value};
    if (typeof value === 'number') return {kind: 'number', value: Object.is(value, -0) ? '-0' : String(value)};
    if (typeof value === 'string') return {kind: 'text', value: units(value)};
    const id = this.values.push(value) - 1;
    return {kind: 'reference', value: {id, truthy: !!value}};
  }
  decode(value: WireValue): unknown {
    switch (value.kind) {
      case 'undefined': return undefined;
      case 'null': return null;
      case 'bool': return value.value;
      case 'number': return Number(value.value);
      case 'text': return text(value.value as number[]);
      case 'reference': return this.values[(value.value as {id: number}).id];
      case 'list': return (value.value as WireValue[]).map(v => this.decode(v));
      case 'object': return Object.fromEntries((value.value as [string, WireValue][]).map(([key, value]) => [key, this.decode(value)]));
      default: throw new Error('Rust take model returned an unknown value.');
    }
  }
}
function input(value: Take | object | null | undefined, command: string, refs: References): unknown {
  const source = (value || {}) as Record<string, unknown>, fields: Record<string, WireValue> = {};
  const selected = command === 'toRecord' || command === 'fromRecord' ? PERSISTED
    : command === 'fileName' ? ['name', 'stamp', 'createdAt']
    : command === 'title' ? ['name', 'mode', 'stamp', 'createdAt']
    : command === 'frames' ? ['duration'] : [];
  for (const key of selected) fields[key] = refs.encode(source[key]);
  const facts: Record<string, unknown> = {};
  if (command === 'fromRecord' || command === 'fileName' || command === 'title') {
    const stamp = source.stamp as Stamp | null | undefined;
    facts.stampFile = refs.encode(stamp && stamp.file);
    facts.stampLabel = refs.encode(stamp && stamp.label);
  }
  if (command === 'fromRecord') facts.midiArray = Array.isArray(source.midiEvents);
  if (command === 'rate' || command === 'frames') {
    const take = value as Take;
    facts.sessionRate = refs.encode(take.session && take.session.sampleRate);
    facts.statsRate = refs.encode(take.pcmStats && take.pcmStats.rate);
    facts.pcmRate = refs.encode(take.pcm && take.pcm.rate);
    if (command === 'frames') {
      facts.statsFrames = refs.encode(take.pcmStats && take.pcmStats.frames);
      const chunks = take.pcm && take.pcm.l;
      if (chunks) facts.pcmLengths = chunks.map(chunk => chunk.length);
    }
  }
  return {fields, facts, present: !!value, schema: refs.encode(command === 'stale' ? source.schema : undefined), keys: command === 'stale' ? Object.keys(source).map(units) : []};
}
function localDate(value: unknown): Record<string, string> {
  const date = new Date(value == null ? Date.now() : value as number);
  return {year: String(date.getFullYear()), month: String(date.getMonth() + 1), day: String(date.getDate()),
    hour: String(date.getHours()), minute: String(date.getMinutes()), second: String(date.getSeconds())};
}
export function createRustTakeBackend(exports: WebAssembly.Exports): RustTakeBackend {
  const core = readRustTakeCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal: true});
  function run(request: unknown): Outcome {
    const bytes = encoder.encode(JSON.stringify(request)), handle = core.note_take_new(bytes.length);
    if (!handle) throw new Error('Rust take model could not allocate its input.');
    try {
      new Uint8Array(core.memory.buffer, core.note_take_input(handle), bytes.length).set(bytes);
      if (core.note_take_run(handle) !== 1) throw new Error('Rust take model could not decode its request.');
      const output = new Uint8Array(core.memory.buffer, core.note_take_output(handle), core.note_take_output_len(handle));
      return JSON.parse(decoder.decode(output)) as Outcome;
    } finally { core.note_take_free(handle); }
  }
  function execute<T>(kind: string, value?: Take | object | null, argument?: unknown): T {
    const refs = new References(), command: Command = {kind}, take = input(value, kind, refs);
    if (kind === 'stamp') command.date = refs.encode(argument);
    if (kind === 'fileName') command.ext = refs.encode(argument);
    let result = run({command, take});
    if (result.kind === 'dateRequired') result = run({command, take, date: localDate(refs.decode(result.value as WireValue))});
    if (result.kind === 'typeError') throw new TypeError(result.value as string);
    if (result.kind === 'value') return refs.decode(result.value as WireValue) as T;
    if (result.kind === 'stamp') return result.value as T;
    if (result.kind === 'record') {
      const record = result.value as RecordValue;
      return Object.fromEntries([['schema', record.schema], ...record.fields.map(([field, value]) => [field, refs.decode(value)])]) as T;
    }
    throw new Error('Rust take model returned an incomplete command.');
  }
  return {
    backend: 'rust',
    stamp: date => execute<Stamp>('stamp', undefined, date),
    toRecord: take => execute<TakeRecord>('toRecord', take),
    fromRecord: row => execute<LoadedTake>('fromRecord', row),
    stale: row => execute<boolean>('stale', row),
    rate: take => execute<number>('rate', take),
    frames: take => execute<number>('frames', take),
    fileName: (take, ext) => execute<string>('fileName', take, ext),
    title: take => execute<string>('title', take),
  };
}
