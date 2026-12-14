/* The on-screen keyboard's keys (Rams pass: precise geometry, quiet material): building them in #keys for the
   current octave, their labels (only the C keys carry their octave), dimming keys outside the scale, lighting the key
   that shows a sounding pitch (the note bus's 'keys' destination), and the octave shift. The keys are keyed by the
   pitch they show (transposed to the key's root), so a lit key and a placed note find the same element; the
   normalizer asks keyBounds(pitch) where a pitch's key is. Playing the keys is src/input/keyboard.ts.

   Phones get ONE octave of properly thumb-sized keys (the octave chevrons cover the reach); two octaves of 20 px
   slivers helps nobody. Import-only (main.js creates it). */
import type {HeldNote, NoteDestination} from '../core/note-bus.js';
import type {NoteNormalizer} from '../core/note-normalizer.js';

/** The lowest key's range: C1 .. C4 base, so the top key reaches up to C6. */
export const OCTAVE_MIN = 24, OCTAVE_MAX = 60;
/** Below this viewport width the Rust layout shows one octave instead of two (phones keep that rule; elsewhere the page
    hands it a width on the side of this line that the keys' own room chose: KEY_LEAST). */
export const ONE_OCTAVE_BELOW = 700;
/** A white key's least width (CSS px) for two octaves: fifteen white keys under that, and the keys show one octave of
    wider keys instead (the 960 window's keys beside the whole chord plate are 25). */
export const KEY_LEAST = 23;

export interface KeyElement {
  className: string;
  dataset: Record<string, string | undefined>;
  style: {left: string; width: string; setProperty(name: string, value: string): void};
  classList: {add(name: string): void; remove(name: string): void; toggle(name: string, on?: boolean): unknown};
  appendChild(child: unknown): unknown;
  setAttribute(name: string, value: string): void;
  tabIndex: number;
  textContent: string | null;
  getBoundingClientRect(): {left: number; width: number};
}
interface KeysDocument {
  getElementById(id: string): unknown;
  createElement(tag: string): unknown;
}
export interface KeyboardViewHost {
  document: KeysDocument;
  normalizer: NoteNormalizer;
  settings(): {octaveBase: number; scaleMode?: unknown};
  viewportWidth(): number;
  /** The held notes (the note bus's): a rebuilt keyboard lights the keys still sounding. */
  held(): Map<number, HeldNote>;
  /** The scale or the key changed (the readout names the key). */
  keyChanged(): void;
  /** An octave shift: release the player's notes first, save the new base after, prepare the new range's sound. */
  releaseAll(): void;
  save(): void;
  prepare(): void;
}
export interface KeyboardView {
  readonly backend?: 'rust';
  /** (Re)builds the keys for settings.octaveBase and the viewport, then rebuildScale(). */
  build(): void;
  /** The scale or root changed: the normalizer, the dimmed keys, the guide, the readout's key. */
  rebuildScale(): void;
  /** Moves the keyboard an octave down (-1) or up (+1), within OCTAVE_MIN..OCTAVE_MAX. */
  shiftOctave(delta: -1 | 1 | number): void;
  /** The bounds of the key showing a pitch (the normalizer's keyBounds). */
  keyBounds(pitch: number): {left: number; width: number} | undefined;
  /** pitch shown -> its key element. */
  readonly keys: ReadonlyMap<number, KeyElement>;
  /** The 'keys' destination: the key showing the pitch lights one cool white from beneath; harder notes glow brighter. */
  readonly destination: NoteDestination;
}


/** Installed before main creates the keyboard. Layouts are scoped to build(),
 * so the browser view owns no Rust resource between calls. */
export type KeyboardViewFactory = (host: KeyboardViewHost) => KeyboardView;
let factory: KeyboardViewFactory | undefined, used = false;
export function installRustKeyboardView(next: KeyboardViewFactory): void {
  if (used) throw new Error('The Rust keyboard view is already in use.');
  factory = next;
}
export function createKeyboardView(host: KeyboardViewHost): KeyboardView {
  if (!factory) throw new Error('The Rust keyboard view has not been initialized.');
  used = true;
  return factory(host);
}
