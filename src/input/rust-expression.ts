/* Scalar host bridge for Rust's musical expression state. The one browser value
   object stays stable; a frame reads five scalars without arrays or serialization. */
import type {NoteExpressionState, NoteExpressionValue} from './note-expression.js';

export interface RustExpressionCore {
  note_expression_version(): number;
  note_expression_new(): number;
  note_expression_free(handle: number): void;
  note_expression_press(handle: number, id: number, velocity: number): void;
  note_expression_release(handle: number, id: number): void;
  note_expression_clear(handle: number): void;
  note_expression_step(handle: number, dt: number): void;
  note_expression_value(handle: number, field: number): number;
}
const FUNCTIONS = ['note_expression_version', 'note_expression_new', 'note_expression_free', 'note_expression_press',
  'note_expression_release', 'note_expression_clear', 'note_expression_step', 'note_expression_value'] as const;
export function readRustExpressionCore(exports: WebAssembly.Exports): RustExpressionCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust expression is missing ' + name);
  const core=exports as unknown as RustExpressionCore;
  if (core.note_expression_version() !== 1) throw new Error('Rust expression has an unsupported ABI version; rebuild the website.');
  return core;
}
export interface RustExpression extends NoteExpressionState { readonly backend: 'rust'; dispose(): void }
export function createRustExpressionBackend(exports: WebAssembly.Exports): () => RustExpression {
  const core=readRustExpressionCore(exports);
  return function create(): RustExpression {
    const handle=core.note_expression_new();
    if (!handle) throw new Error('Rust expression could not allocate its state.');
    const value: NoteExpressionValue={attack:0,sustain:0,phrase:0,energy:0,chord:0};
    let disposed=false;
    function check(): void { if (disposed) throw new Error('Rust expression has been disposed.'); }
    return {
      backend:'rust',
      press(id,velocity) { check(); core.note_expression_press(handle,id,velocity); },
      release(id) { check(); core.note_expression_release(handle,id); },
      clear() { check(); core.note_expression_clear(handle); },
      step(dt) {
        check(); core.note_expression_step(handle,dt);
        const attack=core.note_expression_value(handle,0), sustain=core.note_expression_value(handle,1),
          phrase=core.note_expression_value(handle,2), energy=core.note_expression_value(handle,3), chord=core.note_expression_value(handle,4);
        value.attack=attack; value.sustain=sustain; value.phrase=phrase; value.energy=energy; value.chord=chord;
        return value;
      },
      get value() { check(); return value; },
      dispose() { if (!disposed) { disposed=true; core.note_expression_free(handle); } },
    };
  };
}
