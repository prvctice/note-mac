/* Object access and JSON syntax boundary for the shared Rust settings schema.
   Runtime objects stay in this call's reference table, preserving nested identity,
   getters and host callback errors. Schema decisions and migration data are Rust. */
import type {SettingsBackend, Settings, SavedSettings, SettingsDeps, StepContext, SettingsStep, Migration} from './settings.js';
export interface RustSettingsCore {
  memory: WebAssembly.Memory;
  note_settings_version(): number;
  note_settings_is_migration(numberType: number): number;
  note_settings_request(): number;
  note_settings_input(handle: number, length: number): number;
  note_settings_step(handle: number): number;
  note_settings_output(handle: number): number;
  note_settings_output_len(handle: number): number;
  note_settings_request_free(handle: number): void;
}
const FUNCTIONS = ['note_settings_version','note_settings_is_migration','note_settings_request','note_settings_input',
  'note_settings_step','note_settings_output','note_settings_output_len','note_settings_request_free'] as const;
export function readRustSettingsCore(exports: WebAssembly.Exports): RustSettingsCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust settings are missing ' + name);
  if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Rust settings are missing their memory.');
  const core = exports as unknown as RustSettingsCore;
  if (core.note_settings_version() !== 1) throw new Error('Rust settings have an unsupported ABI version; rebuild the website.');
  return core;
}
type Wire = {kind: string; value?: unknown};
type Descriptor = {step: string; id: string; version?: number; flag?: string};
type Metadata = {steps: Descriptor[]; version: number};
const none: Wire = {kind: 'none'};
const units = (value: string): number[] => Array.from({length: value.length}, (_, i) => value.charCodeAt(i));
class References {
  private readonly values: unknown[] = [];
  encode(value: unknown): Wire {
    if (value === undefined) return {kind: 'undefined'};
    if (value === null) return {kind: 'null'};
    if (typeof value === 'boolean') return {kind: 'bool', value};
    if (typeof value === 'number') return {kind: 'number', value: Object.is(value, -0) ? '-0' : String(value)};
    if (typeof value === 'string') return {kind: 'text', value: units(value)};
    return {kind: 'reference', value: {id: this.values.push(value) - 1, truthy: !!value}};
  }
  decode(value: Wire): unknown {
    switch (value.kind) {
      case 'undefined': return undefined;
      case 'null': return null;
      case 'bool': return value.value;
      case 'number': return Number(value.value);
      case 'text': return (value.value as number[]).map(unit => String.fromCharCode(unit)).join('');
      case 'reference': return this.values[(value.value as {id: number}).id];
      case 'list': return (value.value as Wire[]).map(v => this.decode(v));
      case 'object': return this.object(value.value as [string, Wire][]);
      default: throw new Error('Rust settings returned an unknown field value.');
    }
  }
  object(fields: [string, Wire][]): Settings { return Object.fromEntries(fields.map(([key, value]) => [key, this.decode(value)])); }
}
interface Context {
  refs: References;
  step?: StepContext;
  saved?: SavedSettings;
  merged?: Settings;
  defaults?: Readonly<Settings>;
  deps?: SettingsDeps;
  text?: string | null;
  parseEmpty?: boolean;
  source?: Settings;
}
const context = (): Context => ({refs: new References()});
function target(c: Context, value: Wire): Record<string, unknown> {
  const scope = c.step ?? c;
  switch (value.kind) {
    case 'saved': return scope.saved as Record<string, unknown>;
    case 'merged': return scope.merged!;
    case 'defaults': return scope.defaults!;
    case 'value': return c.refs.decode(value.value as Wire) as Record<string, unknown>;
    default: throw new Error('Rust settings returned an unknown object target.');
  }
}
function effect(action: Wire, c: Context): Wire {
  const value = action.value, scope = c.step ?? c;
  const field = (value: unknown): Wire => ({kind: 'value', value: c.refs.encode(value)});
  const bool = (value: boolean): Wire => ({kind: 'bool', value});
  switch (action.kind) {
    case 'parse': { let parsed: unknown; try { if (c.parseEmpty || c.text) parsed = JSON.parse(c.text as string); } catch (_) { parsed = undefined; } return field(parsed); }
    case 'isObject': {const value = c.refs.decode(action.value as Wire); return bool(!!value && typeof value === 'object');}
    case 'savedIsArray': return bool(Array.isArray(c.saved));
    case 'capture': return field(target(c, value as Wire));
    case 'get': {const v = value as {target: Wire; key: string}; return field(target(c, v.target)[v.key]);}
    case 'set': {const v = value as {target: Wire; key: string; value: Wire}; target(c, v.target)[v.key] = c.refs.decode(v.value); return none;}
    case 'delete': {const v = value as {target: Wire; key: string}; delete target(c, v.target)[v.key]; return none;}
    case 'stripVersion': {const {schemaVersion: _version, legacyPrint: _print, ...rest} = c.saved as Settings; c.saved = rest; return none;}
    case 'merge': c.merged = Object.assign({}, c.deps!.defaults, c.saved); c.defaults = c.deps!.defaults; return none;
    case 'newObject': return field(c.refs.object(value as [string, Wire][]));
    case 'cloneObject': return field(Object.assign({}, c.refs.decode(value as Wire)));
    case 'assign': {const v = value as {target: Wire; source: Wire}; Object.assign(target(c, v.target), c.refs.decode(v.source)); return none;}
    case 'migrateScenes': scope.deps!.migrateScenes(scope.merged!, scope.saved!, scope.defaults!); return none;
    case 'hasGround': return bool(!!scope.deps!.isGround);
    case 'ground': return bool(!!scope.deps!.isGround!(scope.merged!.ground));
    case 'normalizeMixer': scope.merged!.mixer = scope.deps!.normalizeMixer(scope.merged!.mixer); return none;
    case 'applyMinimums': scope.deps!.applyMinimums(scope.merged!); return none;
    case 'encodeEnvelope': return field(JSON.stringify(Object.assign(c.refs.object(value as [string, Wire][]), c.source)));
    case 'encodeLegacy': return field(JSON.stringify(c.source));
    default: throw new Error('Rust settings returned an unknown host effect: ' + action.kind);
  }
}
export function createRustSettingsBackend(exports: WebAssembly.Exports): SettingsBackend {
  const core = readRustSettingsCore(exports), encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', {fatal: true});
  function run(command: Wire, c = context()): unknown {
    const request = core.note_settings_request();
    if (!request) throw new Error('Rust settings could not allocate a request.');
    let input: unknown = {command};
    try {
      for (;;) {
        const bytes = encoder.encode(JSON.stringify(input)), pointer = core.note_settings_input(request, bytes.length);
        new Uint8Array(core.memory.buffer, pointer, bytes.length).set(bytes);
        if (core.note_settings_step(request) !== 1) throw new Error('Rust settings could not decode a command or host reply.');
        const action = JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer, core.note_settings_output(request), core.note_settings_output_len(request)))) as Wire;
        if (action.kind === 'complete') {
          const out = action.value as Wire;
          return out.kind === 'value' ? c.refs.decode(out.value as Wire) : out.kind === 'merged' ? c.merged : out.value;
        }
        if (action.kind === 'failed') throw new Error('Rust settings received an invalid host reply.');
        if (action.kind !== 'effect') throw new Error('Rust settings did not produce an effect.');
        input = {reply: effect(action.value as Wire, c)};
      }
    } finally { core.note_settings_request_free(request); }
  }
  const metadata = run({kind: 'metadata'}) as Metadata;
  const stepContext = (c: StepContext): Context => ({refs: new References(), step: c});
  const steps: SettingsStep[] = metadata.steps.map(descriptor => {
    const runStep = (c: StepContext): void => {run({kind: 'run', value: descriptor.step}, stepContext(c));};
    if (descriptor.version !== undefined) return {version: descriptor.version, id: descriptor.id, flag: descriptor.flag!,
      pending: (c: StepContext): boolean => run({kind: 'pending', value: descriptor.step}, stepContext(c)) as boolean, run: runStep};
    return {id: descriptor.id, run: runStep};
  });
  const isMigration = (step: SettingsStep): step is Migration => core.note_settings_is_migration(Number(typeof step.version === 'number')) !== 0;
  return {
    backend: 'rust', steps, migrations: steps.filter(isMigration), schemaVersion: metadata.version, isMigration,
    parseSettings(text) {const c = context(); c.text = text; return run({kind: 'parse'}, c) as SavedSettings;},
    splitVersion(saved) {const c = context(); c.saved = saved; const version = run({kind: 'split'}, c) as number; return {version, saved: c.saved!};},
    loadSettings(stored, deps) {const c = context(); c.saved = stored; c.deps = deps; return run({kind: 'load'}, c) as Settings;},
    encodeSettings(settings, legacyPrint) {const c = context(); c.source = settings; return run({kind: 'encode', value: c.refs.encode(legacyPrint)}, c) as string;},
    encodeLegacySettings(settings) {const c = context(); c.source = settings; return run({kind: 'encodeLegacy'}, c) as string;},
    legacyPrintOf(text) {const c = context(); c.text = text; c.parseEmpty = true; try {return run({kind: 'fingerprint'}, c) as string | null;} catch (_) {return null;}},
  };
}
