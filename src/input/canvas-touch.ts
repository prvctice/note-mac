/* Browser playing-surface composition. The required shared Rust model owns
   pointer arbitration, held records and drag geometry; the host owns effects. */
import type {NoteBus} from '../core/note-bus.js';
export interface PointerClaim { move(x: number, y: number, e: PointerEvent): void; up(e: PointerEvent): void }
export interface DuckDrag { moveDrag(x: number, y: number): void; endDrag(): void }
export interface CanvasHost {
  ensureAudio(): void;
  /** The playing surface's size in CSS px (its own box: the scene's opening). A touch's x and y are fractions of it, from
      the event's offsetX and offsetY. */
  viewport(): {width: number; height: number};
  /** The active scene's claim on a pointer at (x, y), or nothing. */
  claim(x: number, y: number, e: PointerEvent): PointerClaim | null | undefined | false;
  /** A Pool duck picked up at (x, y), or nothing. */
  duck(x: number, y: number): DuckDrag | null | undefined | false;
  /** The fingertip note name follows the finger. */
  tag(clientX: number, clientY: number): void;
  /** A pointer left the canvas (the pitch guide shows only while a finger is down). */
  released(): void;
}
export interface CanvasInput {
  readonly backend?: 'rust';
  /** Terminal ownership cleanup; reset only forgets notes already released by the composition. */
  dispose?(): void;
  reset(): void;
  /** Fingers holding a note on the canvas. */
  readonly pointers: number;
}

export interface CanvasBackend {
  readonly backend: 'rust';
  attach(canvas: HTMLCanvasElement, bus: NoteBus, host: CanvasHost): CanvasInput;
}
let backend: CanvasBackend | undefined, used = false;
export function installRustCanvasInput(next: CanvasBackend): void {
  if (used) throw new Error('The Rust canvas input model is already in use.');
  if (next.backend !== 'rust') throw new Error('The Rust canvas input model is required.');
  backend = next;
}
function required(): CanvasBackend {
  if (!backend) throw new Error('The Rust canvas input model has not been initialized.');
  used = true; return backend;
}
export function canvasInputBackend(): 'rust' { return required().backend; }
export function attachCanvas(canvas: HTMLCanvasElement, bus: NoteBus, host: CanvasHost): CanvasInput {
  return required().attach(canvas, bus, host);
}
