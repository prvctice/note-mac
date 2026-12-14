/* Platform effects for the shared readout controller. DOM, opaque timer IDs,
   event details and store merges stay here; naming and state transitions do not. */
import type {ReadoutBackend, ReadoutHost, ReadoutDetail, Readout, Hint, ElementLike} from './readout.js';
import type {Timers} from '../core/host.js';
import {defaultTimers} from '../core/host.js';

export interface RustReadoutCore {
  note_readout_version(): number;
  note_readout_new(): number;
  note_readout_free(id: number): void;
  note_readout_live(kind: number): number;
  note_readout_operation(owner: number, code: number, a: number, b: number): number;
  note_readout_push(id: number, kind: number, value: number): void;
  note_readout_advance(id: number, kind: number, a: number, b: number): number;
  note_readout_value(id: number, field: number): number;
  note_readout_text(id: number, field: number, index: number): number;
  note_readout_timer(id: number, field: number): number;
  note_readout_operation_free(id: number): void;
}
const FUNCTIONS = ['note_readout_version', 'note_readout_new', 'note_readout_free', 'note_readout_live',
  'note_readout_operation', 'note_readout_push', 'note_readout_advance', 'note_readout_value', 'note_readout_text',
  'note_readout_timer', 'note_readout_operation_free'] as const;
export function readRustReadoutCore(exports: WebAssembly.Exports): RustReadoutCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust readout is missing ' + name);
  const core = exports as unknown as RustReadoutCore;
  if (core.note_readout_version() !== 1) throw new Error('Rust readout has an unsupported ABI; rebuild the website.');
  return core;
}
interface TimerRecord { value: unknown; active: boolean; returned: boolean; purpose: number }
interface CapturedMethod { receiver: unknown; fn: Function }

export function createRustReadoutBackend(exports: WebAssembly.Exports): ReadoutBackend {
  const core = readRustReadoutCore(exports);
  function machine(getDocument: () => {getElementById(id: string): unknown}, timers: Timers,
    host?: ReadoutHost, gone?: () => void) {
    const id = core.note_readout_new();
    if (!id) throw new Error('Rust readout could not allocate its model.');
    const handles = new Map<number, TimerRecord>();
    let nextTimer = 0, disposed = false;
    const check = (): void => { if (disposed) throw new Error('The Rust readout has been disposed.'); };
    function text(owner: number): string {
      let result = '';
      const length = core.note_readout_text(owner, 0, 0);
      for (let index = 0; index < length; index++) result += String.fromCharCode(core.note_readout_text(owner, 1, index));
      return result;
    }
    function publish(detail: ReadoutDetail): void {
      check();
      host!.emit('note-readout', detail);
      if (disposed) return;
      host!.store.setSession({readout: Object.assign({}, host!.store.get().session.readout, detail)});
    }
    function sweep(): void {
      if (disposed) return;
      const settle = core.note_readout_timer(id, 0), silence = core.note_readout_timer(id, 1);
      for (const [token, record] of handles) if (record.returned && !record.active && token !== settle && token !== silence) handles.delete(token);
    }
    // The old setTimeout(paint, 60) passes this same function every time. With
    // one active settle timer its firing is identifiable; unusual hosts that
    // retain several falsy-ID timers leave ambiguous records owned until clear
    // or disposal, rather than guessing which resource finished.
    function paint(): void {
      const active = [...handles.values()].filter(record => record.active && record.purpose === 0);
      if (active.length === 1) active[0].active = false;
      if (!disposed) run(2);
    }
    function run(code: number, a = 0, b = 0, input = ''): void {
      check();
      const operation = core.note_readout_operation(id, code, a, b);
      if (!operation) throw new Error('Rust readout could not allocate an operation.');
      const references: unknown[] = [null];
      const keep = (value: unknown): number => { if (!value) return 0; references.push(value); return references.length - 1; };
      let reply: [number, number, number] = [0, 0, 0];
      try {
        for (let index = 0; index < input.length; index++) core.note_readout_push(operation, 1, input.charCodeAt(index));
        for (;;) {
          if (disposed) return;
          const step = core.note_readout_advance(operation, ...reply);
          if (step === 0) return;
          if (step === 99) throw new Error('Rust readout received an invalid reply or disposed operation.');
          const field = (index: number): number => core.note_readout_value(operation, index);
          reply = [0, 0, 0];
          switch (step) {
            case 1: reply = [2, keep(getDocument().getElementById('pitch-guide')), 0]; break;
            case 2: {
              const receiver = (references[field(0)] as ElementLike).classList;
              reply = [2, keep({receiver, fn: receiver.toggle}), 0]; break;
            }
            case 3: reply = [1, host!.pointers(), 0]; break;
            case 4: {
              const call = references[field(0)] as CapturedMethod;
              Reflect.apply(call.fn, call.receiver, ['show', !!field(1)]); break;
            }
            case 5: {
              const call = references[field(0)] as CapturedMethod, token = field(1), record = handles.get(token);
              Reflect.apply(call.fn, call.receiver, [token ? record?.value : null]);
              if (record) record.active = false;
              break;
            }
            case 6: reply = [1, host!.held().size, 0]; break;
            case 7: {
              if (nextTimer === 0xffffffff) throw new Error('Rust readout timer identities exhausted.');
              const token = ++nextTimer, purpose = field(0), milliseconds = field(1);
              const record: TimerRecord = {value: undefined, active: true, returned: false, purpose};
              handles.set(token, record);
              const callback = purpose === 0 ? paint : () => { record.active = false; if (!disposed) run(3); };
              try {
                record.value = timers.setTimeout(callback, milliseconds); record.returned = true;
                if (disposed) { timers.clearTimeout(record.value); return; }
                reply = [3, token, Number(!!record.value)];
              } catch (error) { handles.delete(token); throw error; }
              break;
            }
            case 8: {
              const notes = Array.from(host!.held().keys());
              for (const midi of notes) core.note_readout_push(operation, 0, midi);
              reply = [4, 0, 0]; break;
            }
            case 9: reply = [2, keep(getDocument().getElementById('note-tag')), 0]; break;
            case 10: (references[field(0)] as ElementLike).textContent = text(operation); break;
            case 11: {
              const detail: ReadoutDetail = {};
              detail[(['note', 'key', 'sound'] as const)[field(0)]] = text(operation);
              publish(detail); break;
            }
            case 12: {
              const tag = references[field(0)] as ElementLike;
              tag.style.left = field(1) + 'px'; tag.style.top = field(2) + 'px'; break;
            }
            // The first-run prompt (#hint) is gone from the page (2026-11-11); the first note still counts as played (the
            // first-run guide's step 1 hears session.played).
            case 13: (getDocument().getElementById('hint') as ElementLike | null)?.classList.add('gone'); break;
            case 14: gone?.(); break;
            case 15: reply = [2, keep({receiver: timers, fn: timers.clearTimeout}), 0]; break;
            default: throw new Error('Rust readout returned an unknown effect.');
          }
        }
      } finally { core.note_readout_operation_free(operation); sweep(); }
    }
    function dispose(): void {
      if (disposed) return;
      disposed = true;
      const owned = [...handles.values()]; handles.clear();
      core.note_readout_free(id);
      let failed = false, firstError: unknown;
      for (const record of owned) if (record.returned) {
        try { timers.clearTimeout(record.value); }
        catch (error) { if (!failed) { failed = true; firstError = error; } }
      }
      if (failed) throw firstError;
    }
    return {run, publish, dispose, note: () => { check(); return text(id); }};
  }
  return {
    createReadout(host): Readout {
      const timers = host.timers || defaultTimers;
      const controller = machine(() => host.document, timers, host);
      return {
        backend: 'rust', publish: controller.publish,
        update: now => controller.run(0, Number(!!now)),
        key: name => controller.run(4, 0, 0, name), sound: name => controller.run(5, 0, 0, name),
        moveTag: (x, y) => controller.run(6, x, y), get note() { return controller.note(); },
        destination: {name: 'readout', lightOn: () => { controller.run(1); }, lightOff: () => { controller.run(0); }},
        dispose: controller.dispose,
      };
    },
    createHint(document, gone): Hint {
      const controller = machine(() => document, defaultTimers, undefined, gone);
      const hide = (): void => controller.run(7);
      return {backend: 'rust', hide, destination: {name: 'hint', lightOn: () => { hide(); }}, dispose: controller.dispose};
    },
  };
}
