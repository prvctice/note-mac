/* NoteUI — the interface vocabulary shared by every surface. src/app.ts makes the page's one (createNoteUI) and hands it
   to the surfaces that use it; no DOM of its own. Styles: note-ui.css.

   NoteUI.light(group, {chosen, before})            -> {place()}
     One point of the scene's light that glides to the chosen item of `group` (a positioned
     element whose children are the words). `chosen` is a selector (default: .active,
     [aria-pressed=true], [aria-selected=true]). The light is the group's ::after (::before with
     before: true, so it paints under the words); the group carries [data-light] while lit, and
     --light-x/--light-y place it 12px before the chosen word, centred on its line. It follows
     class/aria/disabled/hidden changes, re-renders and resizes by itself; place() places it now.
     A disabled choice, or none, leaves the group unlit, so per-word dots (if any) show instead.

   NoteUI.rove(container, {items, wrap, activate, stop, move}) -> {next(from, key)}
     Arrow-key travel through a row of words: Left/Right (Up/Down with vertical: true), Home, End.
     `items()` lists the stops (default: the container's buttons). wrap: true wraps at the ends;
     activate: true clicks the stop it lands on (tabs follow focus); stop: true keeps the arrows
     from reaching the instrument's own shortcuts. `move(el)` replaces the default focus().
     The caller owns tabindex (one stop per group), as the chosen state lives in its own code.

   NoteUI.choice(group, options) = light(group, options) + rove(group, options): a chosen word.

   NoteUI.layer({id, el, isOpen, close, exclusive, panel, inside}) -> layer {changed()}
     The one panel system (src/ui/layer.ts, made by main.js: the instrument's layers): registers an open-and-close surface
     (a panel or popover). The surface opens and closes itself, then calls layer.changed(); the stack does
     the rest: Esc closes the most recently opened layer with close(true) (close and return focus); opening an
     exclusive one (the default) closes the others with close(false) (quietly); inside(target) makes a press outside
     close it; panel() names it in session.panel. NoteUI.layers() lists the open ones, top last. */
import type {Layer, LayerSpec, Layers} from './layer.js';

/** light()'s options: which child is chosen, and whether the light paints under the words. */
export interface LightOptions { chosen?: string; before?: boolean }
export interface Light { place(): void }
/** rove()'s options (see the header). */
export interface RoveOptions {
  items?: () => HTMLElement[];
  wrap?: boolean;
  activate?: boolean;
  stop?: boolean;
  vertical?: boolean;
  move?: (el: HTMLElement) => void;
}
export interface Rove { next(from: EventTarget | null, key: string): HTMLElement | null }
/** A layer as NoteUI.layer takes it: a LayerSpec whose id may be left out. */
export type LayerInput = Omit<LayerSpec, 'id'> & {id?: string};
/** A selection row's key (its data-* id). */
export interface NoteUIApi {
  light(group: HTMLElement, options?: LightOptions): Light;
  rove(container: HTMLElement, options?: RoveOptions): Rove;
  choice(group: HTMLElement, options?: LightOptions & RoveOptions): Light & Rove;
  layer(spec: LayerInput): Layer;
  layers(): LayerSpec[];
}
/** What NoteUI uses of its page: the window, the panel system (src/ui/layer.ts, made by main.ts: the instrument's
    parts), the document, the observers and the frame and timer functions. src/app.ts makes the page's NoteUI with the
    real ones; a test hands in stand-ins. */
export type NoteUIPage = Pick<typeof globalThis, 'document' | 'MutationObserver' | 'ResizeObserver' | 'requestAnimationFrame' |
  'cancelAnimationFrame' | 'setTimeout'> & {window: Window; layers(): Layers};

export function createNoteUI({window, document, MutationObserver, ResizeObserver, requestAnimationFrame, cancelAnimationFrame, setTimeout, layers}: NoteUIPage): NoteUIApi {
  const GAP = 12, HALF = 3; // the light sits 12px before its word; it is 6px (--note-dot) across

  function light(group: HTMLElement, {chosen = '.active,[aria-pressed=true],[aria-selected=true]', before = false}: LightOptions = {}): Light {
    let frame = 0;
    function place() {
      cancelAnimationFrame(frame); frame = 0;
      if (!group.getClientRects().length) return; // not laid out yet: placed when it appears
      const word = [...group.children].find(item => item.matches(chosen) && item.getClientRects().length);
      if (!word || (word as HTMLButtonElement).disabled) { group.removeAttribute('data-light'); return; }
      // Layout px relative to the group's padding box, immune to a panel's rise or scale.
      const box = group.getBoundingClientRect(), r = word.getBoundingClientRect(), scale = box.width / group.offsetWidth || 1;
      group.style.setProperty('--light-x', ((r.left - box.left) / scale - group.clientLeft - GAP).toFixed(1) + 'px');
      group.style.setProperty('--light-y', ((r.top - box.top) / scale - group.clientTop + (word as HTMLElement).offsetHeight / 2 - HALF).toFixed(1) + 'px');
      group.setAttribute('data-light', before ? 'before' : ''); // after the vars, so a new light appears in place
    }
    const queue = () => { if (!frame) frame = requestAnimationFrame(place); };
    new MutationObserver(queue).observe(group, {subtree: true, childList: true, attributes: true, attributeFilter: ['class', 'aria-pressed', 'aria-selected', 'disabled', 'hidden']});
    new ResizeObserver(queue).observe(group);
    window.addEventListener('resize', queue); document.fonts?.ready.then(queue);
    return {place};
  }

  const KEYS: Record<string, number> = {ArrowLeft: -1, ArrowRight: 1, ArrowUp: -1, ArrowDown: 1, Home: 0, End: 0};
  function rove(container: HTMLElement, {items = () => [...container.querySelectorAll('button')], wrap = false, activate = false, stop = false, vertical = false, move}: RoveOptions = {}): Rove {
    function next(from: EventTarget | null, key: string): HTMLElement | null {
      const all = items(), i = all.indexOf(from as HTMLElement); if (i < 0) return null;
      if (key === 'Home') return all[0];
      if (key === 'End') return all.at(-1)!;
      const j = i + KEYS[key];
      return wrap ? all[(j + all.length) % all.length] : all[Math.max(0, Math.min(all.length - 1, j))];
    }
    container.addEventListener('keydown', event => {
      const axis = vertical ? ['ArrowUp', 'ArrowDown'] : ['ArrowLeft', 'ArrowRight'];
      if (!axis.includes(event.key) && event.key !== 'Home' && event.key !== 'End') return;
      const target = next(event.target, event.key); if (!target) return;
      event.preventDefault(); if (stop) event.stopPropagation();
      if (activate) target.click();
      if (move) move(target); else target.focus();
    });
    return {next};
  }

  const choice = (group: HTMLElement, options: LightOptions & RoveOptions = {}): Light & Rove => Object.assign(light(group, options), rove(group, options));

  const layer = (spec: LayerInput): Layer => layers().register({id: spec.id || 'layer', ...spec});

  return {light, rove, choice, layer, layers: () => layers().layers()};
}

