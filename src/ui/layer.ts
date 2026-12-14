/* The one panel system: every surface that opens over the instrument (the Sound / Play / Library / Audio & MIDI / Mixer
   panel, the record menu, About, the Tracks band's menus, the take player, the Library's selection
   mode) is a layer here. A surface opens and closes itself as before, then says so (layer.changed()); this controller
   keeps the stack and does what every layer shares:

   - Esc closes the most recently opened open layer, once, with close(true) (close and return focus to whatever opened
     it). Fields, value edits and disclosures inside a layer handle Esc first and stop it. A layer with escape: false
     (About, a modal dialog that closes itself) is left out.
   - exclusive (default): opening one closes every other open exclusive layer with close(false) (quietly: focus stays
     with what just opened).
   - A press outside: a layer with inside(target) closes (outside(), else close(false)) on a pointerdown whose target
     is not inside it, on one capturing listener, before the press reaches anything else.
   - Which panel is open is one session field, `session.panel`: the name (spec.panel()) of the most recently opened open
     layer that names one ('sound', 'play', 'library', 'devices', 'mixer', 'record', 'about'), else null.

   changed() takes effect in a microtask, as the MutationObservers it replaces did, so a surface that opens and then
   moves focus in the same task is closed over by the others afterwards, exactly as before.

   Import-only: main.ts creates the app's layers (the instrument's parts.layers, which src/app.ts hands the interface's
   factories and NoteUI.layer). */
import type {SessionStore} from '../core/host.js';

export interface LayerSpec {
  /** A name for the stack (tests, debugging). */
  id: string;
  el?: unknown;
  isOpen(): boolean;
  /** back: true to return focus to the opener (Esc, its own close), false to close quietly. */
  close(back: boolean): void;
  /** Opening it closes the other exclusive layers (default true). */
  exclusive?: boolean;
  /** Esc closes it (default true). */
  escape?: boolean;
  /** The session's name for it while it is the panel in front (null: it does not count as a panel). */
  panel?(): string | null;
  /** A press is inside it (or on what opens it): with this set, a pointerdown anywhere else closes it. */
  inside?(target: EventTarget | null): boolean;
  /** What a press outside does (default close(false)). */
  outside?(): void;
}
export interface Layer {
  readonly spec: LayerSpec;
  /** The layer opened, closed, or changed its panel name: the stack follows (in a microtask). */
  changed(): void;
}
export interface Layers {
  register(spec: LayerSpec): Layer;
  /** The open layers, oldest first (the one Esc closes is last). */
  layers(): LayerSpec[];
  /** Brings the stack up to date now (normally a microtask after changed()). */
  sync(): void;
  /** The current session.panel value. */
  readonly panel: string | null;
  readonly backend?: 'rust';
  /** Terminal listener/model cleanup. It does not close surfaces or move focus. */
  dispose?(): void;
}
export interface ListenerTarget {
  addEventListener(type: string, fn: (event: Event) => void, options?: boolean | AddEventListenerOptions): void;
  removeEventListener?(type: string, fn: (event: Event) => void, options?: boolean | EventListenerOptions): void;
}
export interface LayersHost {
  document: ListenerTarget;
  store?: SessionStore | null;
  queue?: (fn: () => void) => void;
}

export interface LayersBackend {
  readonly backend: 'rust';
  create(host: LayersHost): Layers;
}
let backend: LayersBackend | undefined, used = false;
export function installRustLayers(next: LayersBackend): void {
  if (used) throw new Error('The Rust layer controller is already in use.');
  if (next.backend !== 'rust') throw new Error('The Rust layer controller is required.');
  backend = next;
}
function required(): LayersBackend {
  if (!backend) throw new Error('The Rust layer controller has not been initialized.');
  used = true; return backend;
}
export function layersBackend(): 'rust' { return required().backend; }
export function createLayers(host: LayersHost): Layers { return required().create(host); }
