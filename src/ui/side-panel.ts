/* The split view: one docked side panel on the left of the frame, the scene on the right, always whole and never covered;
   and any number of panels popped out into windows of their own. The drum machine is its first panel; Settings, Help,
   Play, Sound, the Mixer and the Library register later.

   One owner, one state (docs/architecture.md, "State and phases"): the main window's SidePanelState,
     {docked: {panel, width} | null, floating: PanelId[]}
   Nothing else says where a panel shows. The DOM, body.side-open, the --side-w length, the doors' aria-expanded
   (panel-doors.ts), the stored choice and the floating windows themselves (opened, focused and closed through
   PanelWindows) all follow it. A panel is in one place at a time: docked, floating, or closed.

   Docked, it is a mode, like the Tracks band (transport-ui.ts) and Hide keys, not a layer (layer.ts): opening Sound, the
   Library or a menu leaves it open, and Esc never closes it. Esc inside it closes its own menus and inline edits first
   (they take the key), then gives focus back to the scene.

   Opening X while Y is docked swaps Y out (Y's contents fade, then X's come in). Opening X while it floats brings its
   window to the front: never a second copy (the native side refuses one too). Popping X out frees the dock; putting X
   back docks it, closing whatever was docked. Closing a floating window closes its panel. A panel with floats: false
   (one whose state lives in this window) has no pop out. A windowOnly panel (Settings) never docks: opening it opens its
   window (or brings it to the front), whatever is docked stays, its window has no Put back, and a docked place stored by
   an earlier run opens as the window.

   Floating: a panel lives in a native window of its own (src-tauri/src/panels.rs: label `panel-<id>`, the same frontend
   as panel.html?desktop=1&panel=<id>, booted by src/panel-app.ts: the panel in the same kit shell, with "Put back"). Only
   this host owns the state: a window's Put back and its close reach it through the native side (PanelWindows.status(),
   polled while anything floats; its `ended` is one report or a list of them), and the native side remembers each
   window's bounds, which this host stores (note.side-panel-window.v1) and hands back the next time the panel pops out.

   FOR PANEL AUTHORS: the same panel code runs in either window, so a panel that floats takes ALL its state from the
   native protocol (src/desktop/client.ts) and the shared stores, never from the main window's JS memory. mount(root,
   ctx) may run in a page that has none of the instrument. ctx (PanelContext): its keys' place in the head (tools), a
   line over the display for what does not fit it (line), the panel's display (display: its rest readout; the kit's
   controls report themselves to it), status(text) (the display's hint), its page (page(), onPage(fn), setPage(page)),
   and whether it floats. A ⌘ chord typed in a Menu the panel opened reaches its keys() as from inside it. Its keys() run in both windows.

   The casing is the kit's shell (src/ui/kit.ts, styles/kit.css): the title (18/500), the page selector when the panel has
   pages, the panel's own keys, pop out and close as icon keys, the body, and the panel's display at the foot. The ids
   other code and the tests read stay: side-panel, side-panel-title, side-panel-body, side-panel-tools, side-panel-pop-out,
   side-panel-close, side-panel-put-back, and side-panel-status (the display's words as text).

   Layout (instrument-tokens.css): while docked, body.side-open sets --side-space to the panel's width plus the frame's
   edge, and the scene's opening starts at --scene-l = --frame-l + --side-space. Every scene canvas, the rim, the Sound
   panel and the scene's own type follow --scene-l, so the scene keeps the whole of what is left. The panel runs from
   the top of the frame down to the rail. When the frame's room cannot hold SIDE_COVER_ROOM (480 + 360: phones, small
   tablets, and the desktop window under about 880 wide, a half screen) a docked panel takes the whole frame (body.side-cover) while it is open, its close key at its head's right,
   and the scene comes back when it closes: the one sanctioned exception to "never covered".

   Width: by default 46 % of the frame's inner width held to 620–760, the scene keeping
   SIDE_MIN_SCENE (400) and the panel SIDE_MIN_PANEL (480). The divider drags (pointer) or steps (arrow keys, Home and End
   on the focused divider); the width it leaves is remembered as a share of the room (stored, 0–1) and resolved against
   the window within the same minimums. A double-click on it goes back to the default.

   Keys: the computer keyboard plays what the "Keys play" switch says (src/input/keys-target.ts) wherever focus is. While
   focus is inside a panel that declares keys(), the host hands that panel every keydown and keyup first: one it handles
   (returns true) stops there; the rest go on to the page. Such a panel carries [data-note-keys], so the Tracks band
   leaves its keys alone (transport-ui.ts). ⌘B opens and closes the drums; ⌘, opens Settings once a panel of that id is
   registered (until then it does nothing). Never a bare key.

   Panels register {id, title, mount(root, ctx), unmount(), pages?, floats?, display?, closeWord?, focusRoot?, keys?, edits?}. A
   panel id is a key of SidePanelIds, which each panel's own module extends (declare module './side-panel.js' { interface
   SidePanelIds { drums: true } }), so a new panel never edits this file. */
import {NoteStorage} from '../core/storage.js';
import {shell as kitShell, h} from './kit.js';
import type {KitShell, PanelDisplay, Words} from './kit.js';
import type {EditTarget} from './edit-menu.js';

/** Every panel id; each panel module adds its own key. */
// eslint-disable-next-line @typescript-eslint/no-empty-interface
export interface SidePanelIds {}
export type PanelId = Extract<keyof SidePanelIds, string>;
export interface SidePanelState {
  readonly docked: {readonly panel: PanelId; readonly width: number} | null;
  readonly floating: readonly PanelId[];
}
/** Where a panel shows. */
export type PanelPlace = 'docked' | 'floating' | null;

/** What a mounted panel is handed (in either window). */
export interface PanelContext {
  /** The panel's own keys' place in the head, before pop out and close. */
  readonly tools: HTMLElement;
  /** A line over the display at the foot for what does not fit the head; empty, it takes no room. */
  readonly line: HTMLElement;
  /** The panel's display (its rest readout; null for a panel that has none). */
  readonly display: PanelDisplay | null;
  /** The display's hint (the old foot's status line): one form or several, longest first, or a result(…). */
  status(text: Words): void;
  /** The panel's page (its pages' id; null when it has none). */
  page(): string | null;
  /** Follow its page; returns the way to stop. */
  onPage(fn: (page: string) => void): () => void;
  /** Turn to a page of its own (its page follows something else: the drum machine's mode). */
  setPage(page: string): void;
  /** The page the door that opened it named (null: none). A panel whose page follows its own state (the drum machine's
      mode) turns that state to it as it mounts, instead of turning the page back. */
  readonly asked: string | null;
  /** In its own window. */
  readonly floating: boolean;
}
export interface SidePanel {
  readonly id: PanelId;
  /** Sentence case, shown as the panel's title (and the floating window's) and its accessible name. */
  readonly title: string;
  /** Its pages, shown as the page selector in the head; the first is the default. */
  readonly pages?: readonly {readonly id: string; readonly title: string}[];
  /** It can pop out into its own window (default true). */
  readonly floats?: boolean;
  /** It lives in a window of its own only (Settings): opening it opens or fronts its window, it never docks and its
      window has no Put back. Without native windows (the website) it docks. */
  readonly windowOnly?: boolean;
  /** It has the panel's display at its foot (default true). */
  readonly display?: boolean;
  /** Build the panel's content into root (the host owns root and its casing). Called on each open, in either window. */
  mount(root: HTMLElement, ctx?: PanelContext): void;
  /** Show the host's close key (default true). */
  readonly closeWord?: boolean;
  /** Tear it down (listeners, timers, layers). Called on each close or pop-out, before root is emptied. */
  unmount(): void;
  /** Where focus goes when the panel opens from a press (default: the panel itself). */
  focusRoot?(): HTMLElement | null;
  /** Its keys while focus is inside it (its chords, Esc; never the letters the keys play): true when handled (the host
      stops the event there). Both keydown and keyup. */
  keys?(event: KeyboardEvent): boolean;
  /** The Edit menu's commands on what the panel shows, while it has the focus (edit-menu.ts). */
  readonly edits?: EditTarget;
}

/** A floating window's place on screen, in logical px. */
export interface PanelBounds { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
export interface PanelWindowEnded { readonly panel: string; readonly outcome: 'dock' | 'closed'; readonly bounds: PanelBounds | null }
export interface PanelWindowStatus {
  /** The panels whose window is open now. */
  readonly open: readonly string[];
  /** The windows that ended since the last status and how (their "Put back", or closed), each taken once: one report
      or a list of them (the native side's older form reports one); null or empty when none. */
  readonly ended: PanelWindowEnded | readonly PanelWindowEnded[] | null;
  /** Each open window's current bounds. */
  readonly bounds: Readonly<Record<string, PanelBounds>>;
}
/** The native floating windows (src/desktop/panels.ts on desktop; absent on the website: no pop out). */
export interface PanelWindows {
  open(panel: PanelId, title: string, bounds: PanelBounds | null): Promise<void>;
  focus(panel: PanelId): Promise<void>;
  /** dock: the window's "Put back" (the panel docks in the main window); else it just closes. */
  close(panel: PanelId, dock: boolean): Promise<void>;
  status(): Promise<PanelWindowStatus>;
}
/** A status's ended windows as a list, whichever form the native side sent. */
export function endedList(status: Pick<PanelWindowStatus, 'ended'>): readonly PanelWindowEnded[] {
  const e = status.ended;
  return Array.isArray(e) ? e : e ? [e as PanelWindowEnded] : [];
}

/* The split's width: the panels' layouts hold from 480 to 760, so the
   default docked width is 46 % of the room held to 620–760 (past 760 the extra goes to the scene), the scene keeps 400,
   and when the room cannot give 620 + 400 the panel takes the room less 400, down to 480. A width the user dragged (a
   stored share) is kept within the same two minimums. Under 480 + 360 of room (phones, small tablets, the desktop's narrow
   window) the docked panel covers the frame. */
export const SIDE_MIN_PANEL = 480;
export const SIDE_MIN_SCENE = 400;
export const SIDE_DEFAULT_SHARE = 0.46;
export const SIDE_DEFAULT_MIN = 620;
export const SIDE_DEFAULT_MAX = 760;
/** Under this room (SIDE_MIN_PANEL + 360) a docked panel takes the whole frame. */
export const SIDE_COVER_ROOM = SIDE_MIN_PANEL + 360;
/** How often the main window asks after its floating windows (their Put back, their close, their bounds). */
export const FLOATING_POLL_MS = 300;
const KEY_STEP = 24, KEY_STEP_BIG = 96;

/** The panel's px width in the available width (the frame's inner width less the gutter): for a share the user set, or
    (null, or not a share) the default. */
export function sideWidth(share: number | null, available: number): number {
  const room = Math.max(0, available);
  if (share != null && Number.isFinite(share) && share > 0 && share < 1) return clampWidth(share * room, room);
  return clampWidth(Math.min(SIDE_DEFAULT_MAX, Math.max(SIDE_DEFAULT_MIN, SIDE_DEFAULT_SHARE * room)), room);
}
/** A panel width in px held to the room: the scene keeps its minimum first, the panel its own; when both cannot fit the
    panel keeps its minimum (the scene takes what is left; under SIDE_COVER_ROOM the panel covers the frame) and never
    more than the room. */
export function clampWidth(px: number, available: number): number {
  const room = Math.max(0, available);
  return Math.round(Math.min(room, Math.max(SIDE_MIN_PANEL, Math.min(room - SIDE_MIN_SCENE, px))));
}
/** The room is too small for a panel beside the scene: it covers the frame. */
export const sideCovers = (available: number): boolean => available < SIDE_COVER_ROOM;

export type SidePanelKey = 'sidePanel' | 'sidePanelWidth' | 'sidePanelWindow' | 'sidePanelPages';
export interface SidePanelStore {
  read(id: SidePanelKey): string | null;
  write(id: SidePanelKey, value: string): void;
}
export interface SidePanelModelHost {
  store: SidePanelStore;
  /** The width the panel and the scene share, in CSS px (the frame's inner width less the gutter). */
  available(): number;
  /** The native windows a panel pops out into; absent: panels only dock. */
  windows?: PanelWindows | null;
  /** A window call that failed (console.warn in the app). */
  warn?(message: string, error?: unknown): void;
}
/** The state machine, without a DOM: registration, open, close, pop out and put back, pages, the width's share and its
    clamp, the floating windows' bounds, persistence. */
export interface SidePanelModel {
  readonly state: SidePanelState;
  /** The share (0–1) the user set by dragging (stored), or null: the default width. */
  readonly share: number | null;
  /** Panels can pop out (a PanelWindows is present). */
  readonly canFloat: boolean;
  register(panel: SidePanel): () => void;
  has(id: string): id is PanelId;
  panels(): readonly SidePanel[];
  panel(id: PanelId): SidePanel | null;
  /** Where it shows. */
  shows(id: PanelId): PanelPlace;
  /** Docked (swapping out whatever was), at a page if given; a floating panel's window is focused instead. */
  open(id: PanelId, o?: {page?: string}): boolean;
  /** That panel closed wherever it is (a floating window closes too); without an id, every panel. */
  close(id?: PanelId): boolean;
  /** A door: closed → docked; docked → closed (or, naming another page, turned to it); floating → its window is focused. */
  toggle(id: PanelId, o?: {page?: string}): boolean;
  /** Docked → floating (the docked panel without an id): it leaves the main window for its own. A panel that does not
      float, or no windows: nothing. */
  popOut(id?: PanelId): boolean;
  /** Floating → docked (its window closes; whatever was docked closes). Without an id, the one floating panel. */
  putBack(id?: PanelId): boolean;
  /** A floating window ended on its own (closed by its owner, or its Put back): the state follows. */
  windowEnded(ended: PanelWindowEnded): boolean;
  /** A panel's page (its first page when none was chosen; null for a panel without pages). */
  page(id: PanelId): string | null;
  /** Its page chosen (remembered per panel, note.side-panel-pages.v1). */
  setPage(id: PanelId, page: string): boolean;
  /** Follow every panel's page. */
  onPage(fn: (id: PanelId, page: string) => void): () => void;
  /** The page a door named as it opened the panel (open with a page while it was not showing), once: the mount takes it. */
  takeAsked(id: PanelId): string | null;
  /** A floating window's bounds, as the native side reports them: remembered for its next pop-out. */
  remember(panel: PanelId, bounds: PanelBounds): void;
  bounds(panel: PanelId): PanelBounds | null;
  /** A new docked width in px (clamped); remember: store its share (a drag's end, a key step). */
  setWidth(px: number, remember?: boolean): void;
  /** Back to the default width (the divider's double-click); the stored share goes. */
  resetWidth(): void;
  /** The window changed: resolve the docked width again (not stored). */
  relayout(): void;
  subscribe(fn: (state: SidePanelState, previous: SidePanelState) => void): () => void;
}

const EMPTY: SidePanelState = {docked: null, floating: []};
const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
function validBounds(v: unknown): PanelBounds | null {
  const b = v as PanelBounds | null;
  return b && finite(b.x) && finite(b.y) && finite(b.width) && finite(b.height) && b.width >= 200 && b.height >= 200
    ? {x: Math.round(b.x), y: Math.round(b.y), width: Math.round(b.width), height: Math.round(b.height)} : null;
}
function parse(text: string | null): unknown { try { return text ? JSON.parse(text) : null; } catch { return null; } }
/** What the store says showed last: {docked, floating: []}, or the older {kind: 'docked' | 'floating', panel}. */
export function storedPlaces(text: string | null): {docked: string | null; floating: string[]} {
  const v = parse(text) as Record<string, unknown> | null, none = {docked: null, floating: []};
  if (!v || typeof v !== 'object') return none;
  if ('kind' in v) return typeof v.panel !== 'string' ? none : v.kind === 'docked' ? {docked: v.panel, floating: []} : v.kind === 'floating' ? {docked: null, floating: [v.panel]} : none;
  return {docked: typeof v.docked === 'string' ? v.docked : null, floating: Array.isArray(v.floating) ? v.floating.filter((f): f is string => typeof f === 'string') : []};
}

export function createSidePanelModel(host: SidePanelModelHost): SidePanelModel {
  const registry = new Map<string, SidePanel>(), listeners = new Set<(s: SidePanelState, p: SidePanelState) => void>();
  const pageListeners = new Set<(id: PanelId, page: string) => void>();
  const windows = host.windows || null, warn = host.warn || ((message: string, error?: unknown) => { console.warn(message, error); });
  let state: SidePanelState = EMPTY;
  const storedShare = +(host.store.read('sidePanelWidth') ?? NaN);
  let share: number | null = storedShare > 0 && storedShare < 1 ? storedShare : null;
  // What showed last time, restored as each panel registers (once each).
  const restore = storedPlaces(host.store.read('sidePanel'));
  const boundsMap: Record<string, PanelBounds> = {};
  const savedBounds = parse(host.store.read('sidePanelWindow'));
  if (savedBounds && typeof savedBounds === 'object') for (const [id, b] of Object.entries(savedBounds)) { const v = validBounds(b); if (v) boundsMap[id] = v; }
  const pages: Record<string, string> = {}, asked: Record<string, string> = {};
  const savedPages = parse(host.store.read('sidePanelPages'));
  if (savedPages && typeof savedPages === 'object') for (const [id, p] of Object.entries(savedPages)) if (typeof p === 'string') pages[id] = p;

  const places = (s: SidePanelState): string => JSON.stringify({docked: s.docked?.panel ?? null, floating: s.floating});
  function set(next: SidePanelState, remember: boolean): void {
    const previous = state;
    if (places(next) === places(previous) && (next.docked?.width ?? 0) === (previous.docked?.width ?? 0)) return;
    state = next;
    if (remember && places(next) !== places(previous))
      host.store.write('sidePanel', !next.docked && !next.floating.length ? '' : JSON.stringify({docked: next.docked?.panel ?? null, floating: next.floating}));
    for (const fn of [...listeners]) fn(state, previous);
  }
  const resolved = (): number => sideWidth(share, host.available());
  const without = (list: readonly PanelId[], id: PanelId) => list.filter(f => f !== id);
  const floats = (id: PanelId): boolean => !!windows && registry.get(id)?.floats !== false;
  /** A panel that only ever shows in its own window (Settings), where there are windows. */
  const windowOnly = (id: PanelId): boolean => !!windows && !!registry.get(id)?.windowOnly;
  function call(what: string, run: () => Promise<void>): Promise<boolean> {
    let promise: Promise<void>;
    try { promise = run(); } catch (error) { promise = Promise.reject(error); }
    return promise.then(() => true, error => { warn('The ' + what + ' failed.', error); return false; });
  }
  function float(id: PanelId, remember: boolean): boolean {
    if (!floats(id)) return false;
    set({docked: state.docked?.panel === id ? null : state.docked, floating: [...without(state.floating, id), id]}, remember);
    const panel = registry.get(id)!;
    // A window that cannot open leaves the panel docked (where the dock is free), else closed; a window-only panel closed.
    void call('panel window', () => windows!.open(id, panel.title, boundsMap[id] || null)).then(ok => {
      if (ok || !state.floating.includes(id)) return;
      set({docked: windowOnly(id) ? state.docked : state.docked ?? {panel: id, width: resolved()}, floating: without(state.floating, id)}, true);
    });
    return true;
  }
  function setPage(id: PanelId, page: string, quiet = false): boolean {
    // A panel's own window turns its page in the shared store: read it again, so a door naming a page is never taken
    // for the page already shown.
    const shared = parse(host.store.read('sidePanelPages'));
    if (shared && typeof shared === 'object') for (const [k, p] of Object.entries(shared)) if (typeof p === 'string') pages[k] = p;
    const list = registry.get(id)?.pages;
    if (!list || !list.some(p => p.id === page) || pages[id] === page) return false;
    pages[id] = page; host.store.write('sidePanelPages', JSON.stringify(pages));
    if (!quiet) for (const fn of [...pageListeners]) fn(id, page);
    return true;
  }
  const model: SidePanelModel = {
    get state() { return state; },
    get share() { return share; },
    get canFloat() { return !!windows; },
    register(panel) {
      if (!panel || typeof panel.id !== 'string' || !panel.id) throw new Error('A side panel needs an id.');
      if (registry.has(panel.id)) throw new Error('The side panel "' + panel.id + '" is already registered.');
      registry.set(panel.id, panel);
      // Where it showed last time comes back as it registers (quietly: not stored again, no focus); a floating panel's
      // window opens again where it was (docked, where there are no windows or it does not float).
      const id = panel.id;
      if (restore.floating.includes(id) && model.shows(id) == null) {
        restore.floating = without(restore.floating as PanelId[], id);
        if (!float(id, false) && !state.docked) set({...state, docked: {panel: id, width: resolved()}}, false);
      } else if (restore.docked === id && windowOnly(id)) {
        // Stored docked by an earlier run: it opens as its window now.
        restore.docked = null; float(id, true);
      } else if (restore.docked === id && !state.docked) {
        restore.docked = null; set({...state, docked: {panel: id, width: resolved()}}, false);
      }
      return () => {
        if (registry.get(panel.id) !== panel) return;
        model.close(panel.id);
        registry.delete(panel.id);
      };
    },
    has: (id): id is PanelId => registry.has(id),
    panels: () => [...registry.values()],
    panel: id => registry.get(id) || null,
    shows: id => state.docked?.panel === id ? 'docked' : state.floating.includes(id) ? 'floating' : null,
    open(id, o = {}) {
      if (!registry.has(id)) return false;
      if (o.page) setPage(id, o.page);
      if (o.page && !model.shows(id)) asked[id] = o.page; else delete asked[id];
      if (state.floating.includes(id)) { void call('panel window focus', () => windows!.focus(id)); return true; }
      if (state.docked?.panel === id) return true;
      // Settings: its window opens (the docked panel stays as it is).
      if (windowOnly(id)) return float(id, true);
      set({docked: {panel: id, width: resolved()}, floating: state.floating}, true);
      return true;
    },
    close(id) {
      const gone = id ? [id] : [...(state.docked ? [state.docked.panel] : []), ...state.floating];
      let changed = false, next = state;
      for (const g of gone) {
        if (next.floating.includes(g)) { void call('panel window close', () => windows!.close(g, false)); next = {...next, floating: without(next.floating, g)}; changed = true; }
        if (next.docked?.panel === g) { next = {...next, docked: null}; changed = true; }
      }
      if (changed) set(next, true);
      return changed;
    },
    toggle(id, o) {
      const at = model.shows(id);
      if (at === 'docked') return o?.page && model.page(id) !== o.page ? setPage(id, o.page) : model.close(id);
      return model.open(id, o);
    },
    popOut(id) {
      const target = id ?? state.docked?.panel;
      if (!target || state.docked?.panel !== target) return false;
      return float(target, true);
    },
    putBack(id) {
      const target = id ?? state.floating[0];
      if (!target || !state.floating.includes(target) || windowOnly(target)) return false;
      set({docked: {panel: target, width: resolved()}, floating: without(state.floating, target)}, true);
      void call('panel window close', () => windows!.close(target, true));
      return true;
    },
    windowEnded(ended) {
      if (ended.bounds && registry.has(ended.panel)) model.remember(ended.panel as PanelId, ended.bounds);
      const id = ended.panel as PanelId;
      if (!state.floating.includes(id)) return false;
      set({docked: ended.outcome === 'dock' && !windowOnly(id) ? {panel: id, width: resolved()} : state.docked, floating: without(state.floating, id)}, true);
      return true;
    },
    page(id) {
      const list = registry.get(id)?.pages; if (!list?.length) return null;
      return list.some(p => p.id === pages[id]) ? pages[id] : list[0].id;
    },
    setPage: (id, page) => setPage(id, page),
    onPage(fn) { pageListeners.add(fn); return () => { pageListeners.delete(fn); }; },
    takeAsked(id) { const p = asked[id] ?? null; delete asked[id]; return p; },
    remember(panel, bounds) {
      const b = validBounds(bounds); if (!b) return;
      const old = boundsMap[panel];
      if (old && old.x === b.x && old.y === b.y && old.width === b.width && old.height === b.height) return;
      boundsMap[panel] = b; host.store.write('sidePanelWindow', JSON.stringify(boundsMap));
    },
    bounds: panel => boundsMap[panel] || null,
    setWidth(px, remember = false) {
      const room = host.available();
      if (!(room > 0) || !Number.isFinite(px)) return;
      const width = clampWidth(px, room);
      share = Math.min(.95, Math.max(.05, width / room));
      if (remember) host.store.write('sidePanelWidth', share.toFixed(4));
      if (state.docked) set({...state, docked: {panel: state.docked.panel, width}}, false);
    },
    resetWidth() {
      share = null; host.store.write('sidePanelWidth', '');
      if (state.docked) set({...state, docked: {panel: state.docked.panel, width: resolved()}}, false);
    },
    relayout() { if (state.docked) set({...state, docked: {panel: state.docked.panel, width: resolved()}}, false); },
    subscribe(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
  };
  return model;
}

// ===== The DOM: the casing (the kit's shell), its ids, keys.
/** The kit shell as the side panel's casing, with the ids the rest of the app reads. */
function casing(doc: Document, o: {popOut?: () => void; close?: () => void; putBack?: () => void}) {
  const aside = doc.createElement('aside'); aside.className = 'side-panel'; aside.id = 'side-panel'; aside.hidden = true; aside.tabIndex = -1;
  const slot = h('div', 'side-panel-tools'); slot.id = 'side-panel-tools';
  const sh: KitShell = kitShell({title: '', tools: [slot], popOut: o.popOut, close: o.close, putBack: o.putBack});
  // One landmark: the aside (the shell's own region role goes), named by the title.
  sh.root.removeAttribute('role'); sh.root.removeAttribute('aria-labelledby');
  const title = sh.head.querySelector('.title') as HTMLElement; title.id = 'side-panel-title'; title.classList.add('side-panel-title');
  aside.setAttribute('aria-labelledby', title.id);
  const keyOf = (label: string) => sh.head.querySelector<HTMLButtonElement>(`.tools > button[aria-label="${label}"]`);
  const buttons: Record<string, HTMLButtonElement | null> = {
    'Pop out': keyOf('Pop out'), 'Close': keyOf('Close'),
    'Put back': [...sh.head.querySelectorAll<HTMLButtonElement>('.tools > button')].find(b => b.textContent === 'Put back') || null,
  };
  if (buttons['Pop out']) buttons['Pop out'].id = 'side-panel-pop-out';
  if (buttons['Close']) buttons['Close'].id = 'side-panel-close';
  if (buttons['Put back']) buttons['Put back'].id = 'side-panel-put-back';
  sh.body.id = 'side-panel-body'; sh.body.classList.add('side-panel-body');
  const display = sh.display!;
  (display.el.querySelector('.kit-sr') as HTMLElement).id = 'side-panel-status';
  // The panel's line: in the display's row at the foot, over the display.
  const line = h('div', 'side-panel-line'); display.el.before(line);
  aside.append(sh.root);
  return {aside, sh, title, root: sh.body, buttons, slot, line, display};
}
type Casing = ReturnType<typeof casing>;
/** Fit the casing to a panel: its title, pages, keys, display. */
function dress(c: Casing, panel: SidePanel, o: {page(): string | null; choose(page: string): void; floats: boolean}): void {
  c.sh.setTitle(panel.title);
  c.sh.setPages(panel.pages?.length ? {label: panel.title + ' pages', options: panel.pages.map(p => ({value: p.id, label: p.title})), value: () => o.page() || '', choose: o.choose} : null);
  if (c.buttons['Pop out']) c.buttons['Pop out'].hidden = !o.floats;
  if (c.buttons['Close']) c.buttons['Close'].hidden = panel.closeWord === false;
  c.display.el.hidden = panel.display === false;
  c.display.release(); c.display.rest([]); c.display.hint(''); c.display.graphic(null);
}
function undress(c: Casing): void {
  c.root.replaceChildren(); c.slot.replaceChildren(); c.line.replaceChildren(); c.sh.setPages(null);
  c.display.release(); c.display.rest([]); c.display.hint(''); c.display.graphic(null);
}
/** A mounted panel's context. */
function contextFor(c: Casing, page: () => string | null, onPage: (fn: (page: string) => void) => () => void, setPage: (page: string) => void, floating: boolean, display: boolean, asked: string | null = null): PanelContext {
  return {tools: c.slot, line: c.line, display: display ? c.display : null, floating, page, onPage, setPage, asked, status: text => { c.sh.setStatus(text); }};
}
/** Hands a keyed panel its keys first: one it handles stops there (side-panel.ts, Keys). Esc it leaves gives focus back
    to the scene; it never closes the panel. */
function routeKeys(aside: HTMLElement, current: () => SidePanel | null): void {
  const route = (event: KeyboardEvent): void => {
    const panel = current();
    if (panel?.keys && panel.keys(event)) { event.stopPropagation(); if (event.cancelable) event.preventDefault(); return; }
    if (event.type === 'keydown' && event.key === 'Escape' && !event.defaultPrevented) {
      const active = aside.ownerDocument.activeElement as HTMLElement | null;
      if (active && aside.contains(active)) active.blur();
    }
  };
  aside.addEventListener('keydown', route); aside.addEventListener('keyup', route);
  // A ⌘ chord typed in a Menu this panel opened (the Menu is in the page's top layer, outside the panel) goes to the
  // panel's keys() first, as from inside it; what it leaves goes on to the page (transport-ui.ts takes a Menu's chords).
  aside.ownerDocument.addEventListener('keydown', event => {
    if (!(event.metaKey || event.ctrlKey) || event.defaultPrevented || !(event.target as Element | null)?.closest?.('.kit-pop')) return;
    const panel = current(); if (!panel?.keys || !aside.querySelector('[aria-haspopup="menu"][aria-expanded="true"]')) return;
    if (panel.keys(event)) { event.stopPropagation(); if (event.cancelable) event.preventDefault(); }
  });
}

export interface SidePanelHostOptions {
  document: Document;
  window: Window;
  store?: SidePanelStore;
  /** The native windows (desktop): panels can pop out. */
  windows?: PanelWindows | null;
}
/** The main window's host: the model plus its DOM (the casing, the divider), body.side-open, focus, keys, the floating
    windows' watch. */
export interface SidePanelHost extends SidePanelModel {
  /** The panel's casing (#side-panel). */
  readonly element: HTMLElement;
  /** Opens a panel from a press: focus moves into it (toggle, too, when it docks one). */
  show(id: PanelId, o?: {page?: string}): boolean;
  /** The docked panel's own edits while the focus is inside it (null: none, or it has none). */
  edits(): EditTarget | null;
}

const storageStore: SidePanelStore = {
  read: id => NoteStorage.readText(id),
  write: (id, value) => { NoteStorage.write(id, value); },
};

export function createSidePanelHost(o: SidePanelHostOptions): SidePanelHost {
  const doc = o.document, win = o.window, body = doc.body, windows = o.windows || null;
  const edge = (): number => parseFloat(win.getComputedStyle(body).getPropertyValue('--frame-edge')) || 14;
  // The frame's inner width less the gutter: the left and right frame edges and the one between panel and scene.
  const available = (): number => doc.documentElement.clientWidth - 3 * edge();
  const model = createSidePanelModel({store: o.store || storageStore, available, windows});

  const c = casing(doc, {popOut: windows ? () => { model.popOut(); } : undefined, close: () => { const s = model.state.docked; if (s) model.close(s.panel); }});
  const {aside, root} = c;
  const divider = doc.createElement('div'); divider.className = 'side-panel-divider'; divider.id = 'side-panel-divider'; divider.hidden = true;
  divider.setAttribute('role', 'separator'); divider.setAttribute('aria-orientation', 'vertical'); divider.tabIndex = 0;
  divider.setAttribute('aria-controls', aside.id); divider.setAttribute('aria-label', 'Panel width');
  // Before the rim, so the panel reads before the rail.
  const rim = doc.getElementById('instrument-rim');
  if (rim?.parentNode) { rim.parentNode.insertBefore(aside, rim); rim.parentNode.insertBefore(divider, rim); } else body.append(aside, divider);

  let mounted: SidePanel | null = null, opener: HTMLElement | null = null, focusOnOpen = false, unpage: (() => void) | null = null;
  const pageFollowers = new Set<(page: string) => void>();
  model.onPage((id, page) => { if (mounted?.id === id) { c.sh.syncPages(); for (const fn of [...pageFollowers]) fn(page); } });
  const dressFor = (panel: SidePanel) => dress(c, panel, {page: () => model.page(panel.id), choose: p => { model.setPage(panel.id, p); }, floats: !!windows && panel.floats !== false});
  // Motion, the panel sliding in and out: opening, the casing rides the opening's edge in (side-panel.css) and
  // the contents fade in. Leaving (closed, or popped out), the panel is held while it goes: its contents fade out over
  // LEAVE_MS, then body.side-open goes so the opening and the casing travel back together over --note-dur-frame, and only
  // then is it unmounted and hidden. Swapped for another panel, its contents fade out over LEAVE_MS and the other's come
  // in; the casing stays. The state changed at once; only the DOM is late. Opening again meanwhile takes it back.
  const LEAVE_MS = 120;
  let leaving: {timers: number[]; panel: SidePanel | null; swap: boolean} | null = null;
  const frameMs = (): number => {
    const v = win.getComputedStyle(body).getPropertyValue('--note-dur-frame').trim();
    return v.endsWith('ms') ? parseFloat(v) || 0 : v.endsWith('s') ? (parseFloat(v) || 0) * 1000 : 0;
  };
  function unmountNow(): void {
    if (!mounted) return;
    const gone = mounted; mounted = null; unpage?.(); unpage = null; pageFollowers.clear();
    try { gone.unmount(); } finally { undress(c); }
  }
  function mount(next: SidePanel): void {
    mounted = next; aside.dataset.panel = next.id;
    if (next.keys) aside.setAttribute('data-note-keys', next.id); else aside.removeAttribute('data-note-keys');
    dressFor(next);
    next.mount(root, contextFor(c, () => model.page(next.id), fn => { pageFollowers.add(fn); return () => { pageFollowers.delete(fn); }; },
      page => { model.setPage(next.id, page); }, false, next.display !== false, model.takeAsked(next.id)));
  }
  /** The leaving panel is gone: unmounted, hidden, its width let go. */
  function finishLeaving(): void {
    if (!leaving) return;
    for (const t of leaving.timers) win.clearTimeout(t);
    leaving = null;
    aside.classList.remove('side-leaving');
    unmountNow();
    if (!model.state.docked) {
      aside.hidden = true; delete aside.dataset.panel; aside.removeAttribute('data-note-keys');
      body.style.removeProperty('--side-w');
    }
  }
  const cover = (): boolean => sideCovers(available());
  function render(state: SidePanelState, previous: SidePanelState): void {
    // Only the docked panel is mounted here; a floating one is mounted in its own window.
    const next = state.docked ? model.panel(state.docked.panel) : null, open = !!state.docked, wasOpen = !!previous.docked;
    const changed = open !== wasOpen || (state.docked && previous.docked && state.docked.width !== previous.docked.width);
    body.classList.toggle('side-floating', state.floating.length > 0);
    watch(state);
    // Closed during a swap: the swap stops, and the panel still mounted leaves as any closing panel does (below).
    if (leaving?.swap && !open) { for (const t of leaving.timers) win.clearTimeout(t); leaving = null; aside.classList.remove('side-leaving'); }
    if (leaving && !open) { if (changed) win.dispatchEvent(new Event('note-side-panel')); return; }   // it goes as it was going
    if (leaving && open) {
      // Opened again while it left: the same panel stays as it is; another one takes its place at once.
      for (const t of leaving.timers) win.clearTimeout(t);
      leaving = null; aside.classList.remove('side-leaving');
      if (mounted && mounted !== next) unmountNow();
    }
    if (mounted && mounted !== next) {
      const hadFocus = aside.contains(doc.activeElement);
      if (hadFocus && !next) (opener && opener.isConnected ? opener : body).focus?.({preventScroll: true});
      const ms = frameMs();
      if (!next && wasOpen && ms > 0) {
        // Leaving: held while it goes (above). Nothing in it answers meanwhile.
        aside.inert = true; aside.classList.add('side-leaving'); divider.hidden = true;
        const timers = [
          win.setTimeout(() => { body.classList.remove('side-open', 'side-cover'); }, LEAVE_MS),
          win.setTimeout(finishLeaving, LEAVE_MS + ms + 40),
        ];
        leaving = {timers, panel: mounted, swap: false};
        if (changed) win.dispatchEvent(new Event('note-side-panel'));
        return;
      }
      if (next && ms > 0) {
        // Swapped: the old panel's contents fade out, then the new one's come in; the casing and the width stay.
        aside.classList.add('side-leaving');
        const focus = focusOnOpen || hadFocus;
        leaving = {timers: [win.setTimeout(() => {
          leaving = null; aside.classList.remove('side-leaving'); unmountNow();
          const now = model.state.docked ? model.panel(model.state.docked.panel) : null;
          // The casing is already there: the new contents fade in at once (side-panel.css .side-swapped), not after it.
          if (now) { aside.inert = false; aside.classList.add('side-swapped'); mount(now); if (focus && (doc.activeElement === body || doc.activeElement === opener || !doc.activeElement)) (now.focusRoot?.() || aside).focus({preventScroll: true}); }
        }, LEAVE_MS)], panel: mounted, swap: true};
        layout(state);
        if (changed) win.dispatchEvent(new Event('note-side-panel'));
        return;
      }
      unmountNow();
    }
    layout(state);
    if (next && mounted !== next) { aside.classList.remove('side-swapped'); mount(next); }
    if (next && focusOnOpen) (next.focusRoot?.() || aside).focus({preventScroll: true});
    if (!open) { delete aside.dataset.panel; aside.removeAttribute('data-note-keys'); }
    focusOnOpen = false;
    // The scenes size from their canvases (ResizeObserver, or each frame); the window's listeners hear it too.
    if (changed) win.dispatchEvent(new Event('note-side-panel'));
  }
  function layout(state: SidePanelState): void {
    const open = !!state.docked;
    body.classList.toggle('side-open', open);
    body.classList.toggle('side-cover', open && cover());
    aside.hidden = !open; divider.hidden = !open || cover(); aside.inert = !open || !!leaving?.swap;
    if (state.docked) {
      body.style.setProperty('--side-w', state.docked.width + 'px');
      divider.setAttribute('aria-valuenow', String(state.docked.width));
      divider.setAttribute('aria-valuemin', String(SIDE_MIN_PANEL));
      divider.setAttribute('aria-valuemax', String(Math.max(SIDE_MIN_PANEL, available() - SIDE_MIN_SCENE)));
    } else body.style.removeProperty('--side-w');
  }

  // ===== The floating windows' watch: while anything floats, ask after the windows (their Put back, close, bounds).
  let timer: ReturnType<typeof setTimeout> | null = null, polling = false;
  const seenOpen = new Set<string>();
  function watch(state: SidePanelState): void {
    if (!state.floating.length) { if (timer) { clearTimeout(timer); timer = null; } seenOpen.clear(); return; }
    if (!timer && !polling) timer = setTimeout(poll, FLOATING_POLL_MS);
  }
  async function poll(): Promise<void> {
    timer = null; if (!windows || !model.state.floating.length) return;
    polling = true;
    try {
      const s = await windows.status();
      for (const ended of endedList(s)) model.windowEnded(ended);
      for (const [id, b] of Object.entries(s.bounds || {})) if (model.has(id)) model.remember(id, b);
      // A window that was open and is gone without saying how (the native side restarted): closed.
      for (const id of [...model.state.floating]) {
        if (s.open.includes(id)) seenOpen.add(id);
        else if (seenOpen.has(id)) { seenOpen.delete(id); model.windowEnded({panel: id, outcome: 'closed', bounds: null}); }
      }
    } catch (error) { console.warn('The panel window status failed.', error); }
    finally { polling = false; watch(model.state); }
  }
  model.subscribe(render);

  routeKeys(aside, () => mounted);
  // ⌘B: the drums; ⌘,: Settings, once it is registered. Not in a text field. Never a bare key.
  doc.addEventListener('keydown', event => {
    if (event.defaultPrevented || event.repeat || event.altKey || event.shiftKey || !(event.metaKey || event.ctrlKey)) return;
    const k = event.key.toLowerCase(), id = k === 'b' ? 'drums' : k === ',' ? 'settings' : null;
    if (!id || !model.has(id)) return;
    const target = event.target as Element | null;
    if (target?.closest?.('input,textarea,select,[contenteditable]:not([contenteditable="false"])')) return;
    event.preventDefault();
    if (id === 'drums') host.toggle(id); else host.show(id);
  });

  // ===== The divider: drag with the pointer (stored when it ends), or step with the arrows.
  let drag: {id: number; x: number; width: number} | null = null, pending: number | null = null, frame = 0;
  const flush = (): void => { frame = 0; if (pending != null) { model.setWidth(pending); pending = null; } };
  // The drag follows the pointer on the window, so it holds wherever the pointer goes (the divider is a 14 px gutter);
  // the divider also captures it where the platform lets it.
  const move = (event: PointerEvent): void => {
    if (!drag || event.pointerId !== drag.id) return;
    pending = drag.width + event.clientX - drag.x;
    if (!frame) frame = win.requestAnimationFrame(flush);
  };
  const end = (event: PointerEvent): void => {
    if (!drag || event.pointerId !== drag.id) return;
    if (frame) { win.cancelAnimationFrame(frame); frame = 0; }
    const width = pending ?? model.state.docked?.width ?? drag.width;
    pending = null; drag = null;
    win.removeEventListener('pointermove', move, true); win.removeEventListener('pointerup', end, true); win.removeEventListener('pointercancel', end, true);
    divider.classList.remove('dragging'); body.classList.remove('side-resizing');
    try { if (divider.hasPointerCapture(event.pointerId)) divider.releasePointerCapture(event.pointerId); } catch { /* already released */ }
    model.setWidth(width, true);
  };
  divider.addEventListener('pointerdown', event => {
    if (event.button !== 0 || !model.state.docked || drag) return;
    drag = {id: event.pointerId, x: event.clientX, width: model.state.docked.width};
    try { divider.setPointerCapture(event.pointerId); } catch { /* the window listeners hold the drag */ }
    win.addEventListener('pointermove', move, true); win.addEventListener('pointerup', end, true); win.addEventListener('pointercancel', end, true);
    divider.classList.add('dragging'); body.classList.add('side-resizing');
    event.preventDefault();
  });
  divider.addEventListener('dblclick', () => { if (model.state.docked) model.resetWidth(); });
  divider.addEventListener('keydown', event => {
    if (!model.state.docked || event.metaKey || event.ctrlKey || event.altKey) return;
    const w = model.state.docked.width, step = event.shiftKey ? KEY_STEP_BIG : KEY_STEP;
    const to = event.key === 'ArrowLeft' ? w - step : event.key === 'ArrowRight' ? w + step : event.key === 'Home' ? 0 : event.key === 'End' ? Infinity : null;
    if (to == null) return;
    event.preventDefault(); event.stopPropagation();
    model.setWidth(Number.isFinite(to) ? to : available(), true);
  });
  win.addEventListener('resize', () => { model.relayout(); if (!leaving) layout(model.state); });

  const host: SidePanelHost = Object.assign(Object.create(model) as SidePanelModel, {
    element: aside,
    edits: (): EditTarget | null => aside.contains(doc.activeElement) ? mounted?.edits ?? null : null,
    toggle(id: PanelId, opts?: {page?: string}): boolean {
      const at = model.shows(id);
      // Docked: a door naming another page turns it there; the door it shows at (or one naming none) closes it.
      if (at === 'docked') { if (opts?.page && model.page(id) !== opts.page) return model.setPage(id, opts.page); return model.close(id); }
      if (at === 'floating') return model.open(id, opts);
      return host.show(id, opts);
    },
    show(id: PanelId, opts?: {page?: string}): boolean {
      const at = model.shows(id), active = doc.activeElement as HTMLElement | null;
      if (at === 'docked') { if (opts?.page) model.setPage(id, opts.page); (mounted?.focusRoot?.() || aside).focus({preventScroll: true}); return true; }
      if (at === 'floating') return model.open(id, opts); // its window comes to the front
      opener = active && active !== body && !aside.contains(active) ? active : opener;
      focusOnOpen = true;
      const done = model.open(id, opts);
      focusOnOpen = false;
      return done;
    },
  });
  return host as SidePanelHost;
}

/** The floating window's host (src/panel-app.ts): the one panel its address names, filling the window, in the same kit
    shell with "Put back". Not an owner: the main window's host owns where it shows; Put back and this window's close
    reach it through the native side. Its page is the shared store's (note.side-panel-pages.v1), followed both ways. */
export interface FloatingPanelHost {
  readonly element: HTMLElement;
  readonly panel: string;
  register(panel: SidePanel): () => void;
  /** The panel's own edits (null: it has none). */
  edits(): EditTarget | null;
}
export function createFloatingPanelHost(o: {document: Document; panel: string; windows: PanelWindows; store?: SidePanelStore}): FloatingPanelHost {
  const doc = o.document, body = doc.body, store = o.store || storageStore;
  let mounted: SidePanel | null = null;
  const c = casing(doc, {putBack: () => putBack()});
  const {aside, root} = c;
  body.classList.add('side-floating-window');
  body.append(aside);
  routeKeys(aside, () => mounted);
  const pagesNow = (): Record<string, string> => { const v = parse(store.read('sidePanelPages')); return v && typeof v === 'object' ? v as Record<string, string> : {}; };
  const pageOf = (panel: SidePanel): string | null => { const list = panel.pages; if (!list?.length) return null; const p = pagesNow()[panel.id]; return list.some(x => x.id === p) ? p : list[0].id; };
  const followers = new Set<(page: string) => void>();
  const choose = (panel: SidePanel, page: string): void => {
    if (pageOf(panel) === page) return;
    store.write('sidePanelPages', JSON.stringify({...pagesNow(), [panel.id]: page}));
    c.sh.syncPages();
    for (const fn of [...followers]) fn(page);
  };
  // Put back: the window's contents fade out over 120 ms (side-panel.css), then it closes and the panel docks.
  function putBack(): void {
    const panel = mounted; if (!panel || aside.classList.contains('side-leaving')) return;
    aside.classList.add('side-leaving');
    const reduce = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
    setTimeout(() => {
      void o.windows.close(panel.id, true).catch(error => { aside.classList.remove('side-leaving'); console.warn('Put back failed.', error); });
    }, reduce ? 0 : 120);
  }
  // Its page asked for from the main window (a door naming a page: Sound's Set up… opens Settings at Assistant) follows here.
  let lastPage: string | null = null;
  window.addEventListener('storage', e => {
    if (e.key !== NoteStorage.keys.sidePanelPages.key || !mounted) return;
    const p = pageOf(mounted); if (p == null || p === lastPage) return;
    lastPage = p; c.sh.syncPages(); for (const fn of [...followers]) fn(p);
  });
  return {
    element: aside, panel: o.panel, edits: () => mounted?.edits ?? null,
    register(panel) {
      if (panel.id !== o.panel || mounted) return () => {};
      mounted = panel; doc.title = panel.title + ' · NOTE';
      aside.dataset.panel = panel.id; aside.hidden = false;
      if (panel.keys) aside.setAttribute('data-note-keys', panel.id);
      dress(c, panel, {page: () => pageOf(panel), choose: p => choose(panel, p), floats: false});
      // A window-only panel (Settings) has no Put back: it never docks.
      if (panel.windowOnly) c.buttons['Put back']?.remove();
      panel.mount(root, contextFor(c, () => pageOf(panel), fn => { followers.add(fn); return () => { followers.delete(fn); }; }, page => choose(panel, page), true, panel.display !== false));
      (panel.focusRoot?.() || aside).focus({preventScroll: true});
      return () => { if (mounted !== panel) return; mounted = null; try { panel.unmount(); } finally { undress(c); aside.hidden = true; } };
    },
  };
}
