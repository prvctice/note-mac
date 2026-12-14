/* Musical expression is owned by Rust. This module also binds the page's one
   expression reader; standalone scene study pages can read it without an engine. */
export interface NoteExpressionValue { attack: number; sustain: number; phrase: number; energy: number; chord: number }
export interface NoteExpressionState {
  /** A note (or an audio pulse, by its numeric id) begins at velocity 0..1. */
  press(id: number, velocity: number): void;
  release(id: number): void;
  /** Release held inputs while retaining the expression's decay tails. */
  clear(): void;
  /** Advances dt seconds (clamped to 0..0.1) and returns the same value object. */
  step(dt: number): NoteExpressionValue;
  readonly value: NoteExpressionValue;
  readonly backend?: 'rust';
  dispose?(): void;
}
export type NoteExpressionFactory = () => NoteExpressionState;
let factory: NoteExpressionFactory | undefined, started=false;
export function installRustExpression(next: NoteExpressionFactory): void {
  if (started) throw new Error('Install the Rust expression before creating one.');
  factory=next;
}
export function create(): NoteExpressionState {
  if (!factory) throw new Error('The Rust expression is not installed. Load the Rust core before creating one.');
  started=true;
  return factory();
}
export const NoteExpression={create};

// Composition stays at the browser boundary. A scene study that has no instrument
// sees undefined and uses its existing local response; it need not load WebAssembly.
let current: (() => NoteExpressionValue | null | undefined) | null = null;
export function provideExpression(read: () => NoteExpressionValue | null | undefined): void { current=read; }
export function currentExpression(): NoteExpressionValue | null | undefined { return current ? current() : undefined; }
