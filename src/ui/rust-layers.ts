/* DOM/platform effects for the shared layer controller. Descriptors and exact
   callbacks remain browser-owned; stack, pending changes and policy do not. */
import type {Layer, LayerSpec, Layers, LayersBackend, LayersHost, ListenerTarget} from './layer.js';
export interface RustLayersCore {
  note_layers_version(): number;
  note_layers_new(): number;
  note_layers_free(owner: number): void;
  note_layers_live(kind: number): number;
  note_layers_operation(owner: number, command: number, layer: number): number;
  note_layers_text_push(operation: number, unit: number): void;
  note_layers_advance(operation: number, kind: number, value: number): number;
  note_layers_value_len(operation: number): number;
  note_layers_value(operation: number, index: number): number;
  note_layers_panel_len(owner: number): number;
  note_layers_panel_unit(owner: number, index: number): number;
  note_layers_operation_free(operation: number): void;
}
const FUNCTIONS = ['note_layers_version','note_layers_new','note_layers_free','note_layers_live','note_layers_operation',
  'note_layers_text_push','note_layers_advance','note_layers_value_len','note_layers_value','note_layers_panel_len',
  'note_layers_panel_unit','note_layers_operation_free'] as const;
export function readRustLayersCore(exports: WebAssembly.Exports): RustLayersCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust layers are missing ' + name);
  const core = exports as unknown as RustLayersCore;
  if (core.note_layers_version() !== 1) throw new Error('Rust layers have an unsupported ABI; rebuild the website.');
  return core;
}
interface Captured {receiver: unknown; fn: Function}
interface Listener {target: ListenerTarget; type: string; fn: (event: Event) => void; capture?: boolean}
const SKIPPED = Symbol('disposed layers');
function decode(units: readonly number[]): string {
  let text = ''; for (const unit of units) text += String.fromCharCode(unit); return text;
}
export function createRustLayersBackend(exports: WebAssembly.Exports): LayersBackend {
  const core = readRustLayersCore(exports);
  return {backend: 'rust', create(host: LayersHost): Layers {
    // Capture the queue at the same construction point, and call it unbound.
    const queue = host.queue || ((fn: () => void) => queueMicrotask(fn));
    const owner = core.note_layers_new();
    if (!owner) throw new Error('Rust layers could not allocate their controller.');
    const entries = new Map<number, Layer>(), listeners: Listener[] = [];
    let disposed = false;
    const check = (): void => {if (disposed) throw new Error('The Rust layer controller has been disposed.');};
    function capture(receiver: unknown, key: PropertyKey): Captured | typeof SKIPPED {
      const fn = (receiver as Record<PropertyKey, Function>)[key];
      return disposed ? SKIPPED : {receiver, fn};
    }
    function invoke(method: Captured, args: unknown[]): unknown {
      return disposed ? SKIPPED : Reflect.apply(method.fn, method.receiver, args);
    }
    function call(receiver: unknown, key: PropertyKey, args: unknown[]): unknown {
      const method = capture(receiver, key); return method === SKIPPED ? SKIPPED : invoke(method, args);
    }
    function run(command: number, layer = 0, spec?: LayerSpec, event?: Event): number[] {
      if (disposed) return [];
      const operation = core.note_layers_operation(owner, command, layer);
      if (!operation) throw new Error('Rust layers could not allocate an operation.');
      let kind = 0, value = 0;
      try {
        while (!disposed) {
          const code = core.note_layers_advance(operation, kind, value);
          // Any host getter can dispose the owner and free this packet.
          const fields = Array.from({length: core.note_layers_value_len(operation)}, (_, i) => core.note_layers_value(operation, i));
          if (code === 0) return fields;
          if (code < 0) {
            if (fields[0] === 4) throw new TypeError("Cannot read properties of undefined (reading 'spec')");
            throw new Error('Rust layers received an invalid or disposed operation.');
          }
          kind = 0; value = 0;
          switch (code) {
            case 1: {
              const id = fields[0];
              entries.set(id, {spec: spec!, changed() {check(); run(1, id);}}); break;
            }
            case 2: value = Number(!!call(entries.get(fields[0])!.spec, 'isOpen', [])); kind = 1; break;
            case 3: {
              const descriptor = entries.get(fields[0])!.spec;
              const field = (['exclusive','escape','panel','inside','outside'] as const)[fields[1]];
              const flag = descriptor[field]; value = Number(fields[1] < 2 ? flag !== false : !!flag); kind = 1; break;
            }
            case 4: call(entries.get(fields[0])!.spec, 'close', [!!fields[1]]); break;
            case 5: {
              const panel = call(entries.get(fields[0])!.spec, 'panel', []) as string | null | typeof SKIPPED;
              if (disposed || panel === SKIPPED) break;
              kind = 2; value = Number(panel != null);
              if (panel != null) for (let i = 0; i < panel.length; i++) core.note_layers_text_push(operation, panel.charCodeAt(i));
              break;
            }
            case 6: {
              // Capture inside before evaluating event.target, as in the call
              // expression. The public descriptor remains the method receiver.
              const method = capture(entries.get(fields[0])!.spec, 'inside');
              if (method === SKIPPED) break;
              const target = event!.target; if (disposed) break;
              value = Number(!!invoke(method, [target])); kind = 1; break;
            }
            case 7: call(entries.get(fields[0])!.spec, 'outside', []); break;
            case 8: queue(sync); break;
            case 9: {
              const next = fields[0] ? decode(fields.slice(1)) : null;
              const store = host.store; if (disposed || store == null) break;
              call(store, 'setSession', [{panel: next}]); break;
            }
            case 10: value = Number((event as KeyboardEvent).key === 'Escape'); kind = 1; break;
            case 11: value = Number(!!event!.defaultPrevented); kind = 1; break;
            case 12: call(event, 'preventDefault', []); break;
            case 13: call(event, 'stopPropagation', []); break;
            default: throw new Error('Rust layers returned an unknown effect.');
          }
        }
        return [];
      } finally {core.note_layers_operation_free(operation);}
    }
    // The exact same stable function is the public sync and every queued task.
    // It is inert after terminal teardown because a queued microtask cannot be
    // cancelled. No extra Promise turn or scheduling layer is introduced.
    function sync(): void {if (!disposed) run(2);}
    const keydown = (event: Event): void => {run(4, 0, undefined, event);};
    const pointerdown = (event: Event): void => {run(5, 0, undefined, event);};
    function remove(listener: Listener): void {
      listener.target.removeEventListener?.(listener.type, listener.fn, listener.capture);
    }
    function dispose(): void {
      if (disposed) return;
      disposed = true; core.note_layers_free(owner); entries.clear();
      const owned = listeners.splice(0); let failed = false, first: unknown;
      for (const listener of owned) try {remove(listener);} catch (error) {if (!failed) {failed = true; first = error;}}
      if (failed) throw first;
    }
    function listen(type: string, fn: (event: Event) => void, capturePhase?: boolean): void {
      const target = host.document; if (disposed) return;
      const method = capture(target, 'addEventListener'); if (method === SKIPPED) return;
      const listener = {target, type, fn, capture: capturePhase}; listeners.push(listener);
      try {
        // Preserve the original omitted third argument for the key listener.
        invoke(method, capturePhase === undefined ? [type, fn] : [type, fn, capturePhase]);
      } catch (error) {
        if (disposed) {try {remove(listener);} catch { /* preserve acquisition error */ }}
        throw error;
      }
      if (disposed) remove(listener); // receipt for acquisition after reentrant teardown
    }
    try {
      listen('keydown', keydown);
      listen('pointerdown', pointerdown, true);
      check();
      const api: Layers = {
        register(spec) {check(); const ids = run(0, 0, spec); check(); return entries.get(ids[0])!;},
        layers: () => run(3).map(id => entries.get(id)!.spec),
        sync,
        get panel() {
          if (disposed) return null;
          const length = core.note_layers_panel_len(owner); if (length < 0) return null;
          let panel = ''; for (let i = 0; i < length; i++) panel += String.fromCharCode(core.note_layers_panel_unit(owner, i)); return panel;
        },
      };
      Object.defineProperties(api, {backend: {value: 'rust'}, dispose: {value: dispose}}); return api;
    } catch (error) {try {dispose();} catch { /* preserve constructor failure */ } throw error;}
  }};
}
