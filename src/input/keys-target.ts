/* What the computer keys play: the instrument (the armed track's) or the drum pads. One value, one owner, shown by every
   "Keys play" switch (src/ui/keys-play.ts: in the drum panel's settings, docked or floating).

   One owner, one state (docs/architecture.md, "State and phases"): KeysTarget = 'instrument' | 'drums', kept in the shared store
   (note.keys-target.v1). Each window has its own KeysTargetState over that store: a change made in one window (its
   switch, its ⌘K) is written there and heard by the other as a storage event, so the main window and a floating panel
   window always agree. The keys play the instrument; the drums are opt-in. Nothing else decides it, and focus never
   does: clicking the scene, a track, a step or anywhere in the panel leaves it as it is, and programming the drums with
   the mouse (steps, inspector, patterns) works whatever it says. Only these change it:
     - a "Keys play" switch's words, and ⌘K (never a bare key: the keyboard is the instrument): the only way to Drums,
       and only while the drums show (docked or floating). The main window gates the value on that (gate(), from
       drums-panel.ts): with the drums closed, set('drums') is refused (so ⌘K does nothing and opens nothing) and a
       Drums from the store or the other window reads as the instrument, whatever path asks;
     - the drum panel closing (→ instrument), in the main window (drums-panel.ts): drums you can't see are not played.
       Its floating window closing closes the panel, so → instrument. Opening the panel (or restoring it at launch),
       popping it out and putting it back leave it;
     - the main window starting (drums-panel.ts): every launch starts on the instrument, never on a stored Drums. The
       store carries it between the windows while the app runs, not from one run to the next.
   The instrument's name (what the switch says when the keys play the instrument) is the main window's readout, written
   beside it (note.keys-instrument.v1) so a floating window can say it too.

   The keys themselves (installKeysRouter, one per window, on the document after every element's own keys): while the
   keys play the drums, a pad's letter plays its pad (src/drums/drum-pads.ts) and goes no further, so the piano never
   hears it; the piano itself (rust-computer-keys.ts) starts no note while they do. A key held from before the switch
   flipped ends on its release where it started: a pad's keyup goes to the pads only if they started it, and the piano's
   keyup is never gated. Text fields, ⌘ chords (other than ⌘K), and repeats start nothing here.

   The floating panel window has no piano: while the keys play the instrument, its instrument keys are forwarded to the
   main window (createKeyForwarder → note.panel-keys.v1 → receiveForwardedKeys), which plays them as its own keys, through
   the same piano and gates. A key it forwarded down is always forwarded up (on its release, or when the window loses
   focus), whatever the switch says by then. */
import {NoteStorage} from '../core/storage.js';

export type KeysTarget = 'instrument' | 'drums';
/** The switch's shortcut, for titles. */
export const KEYS_SHORTCUT = '⌘K';

export type KeysTargetKey = 'keysTarget' | 'keysInstrument';
export interface KeysTargetStore {
  read(id: KeysTargetKey): string | null;
  write(id: KeysTargetKey, value: string): void;
}
export interface KeysTargetState {
  readonly target: KeysTarget;
  /** The instrument's name, as the main window reads it out ('' until it is known). */
  readonly instrument: string;
  set(target: KeysTarget): void;
  toggle(): void;
  setInstrument(name: string): void;
  /** Read the store again (another window changed it). */
  refresh(): void;
  /** Drums only while this says the drums show (the main window's panel, drums-panel.ts): set('drums') is refused, and
   *  a stored Drums read as the instrument, while it says no. Without one (the floating window, which is the drums
   *  showing), always. */
  gate(showing: (() => boolean) | null): void;
  subscribe(fn: (target: KeysTarget, instrument: string) => void): () => void;
}

const valid = (v: unknown): v is KeysTarget => v === 'instrument' || v === 'drums';

export function createKeysTarget(store: KeysTargetStore): KeysTargetState {
  const listeners = new Set<(target: KeysTarget, instrument: string) => void>();
  let showing: (() => boolean) | null = null;
  const allowed = (v: KeysTarget): boolean => v !== 'drums' || !showing || showing();
  const readTarget = (): KeysTarget => { const v = store.read('keysTarget'); return valid(v) && allowed(v) ? v : 'instrument'; };
  let target = readTarget(), instrument = store.read('keysInstrument') || '';
  const tell = (): void => { for (const fn of [...listeners]) fn(target, instrument); };
  const state: KeysTargetState = {
    get target() { return target; },
    get instrument() { return instrument; },
    set(next) {
      if (!valid(next) || !allowed(next)) return;
      // Written even when unchanged here: another window may have read an older value.
      store.write('keysTarget', next);
      if (next === target) return;
      target = next; tell();
    },
    toggle() { state.set(target === 'drums' ? 'instrument' : 'drums'); },
    setInstrument(name) {
      const next = String(name || '');
      if (next === instrument) return;
      instrument = next; store.write('keysInstrument', next); tell();
    },
    refresh() {
      const t = readTarget(), i = store.read('keysInstrument') || '';
      // A Drums refused here goes back to the store, so the other window agrees.
      if (t === 'instrument' && store.read('keysTarget') === 'drums') store.write('keysTarget', t);
      if (t === target && i === instrument) return;
      target = t; instrument = i; tell();
    },
    subscribe(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    gate(fn) { showing = fn; if (!allowed(target)) state.set('instrument'); },
  };
  return state;
}

let shared: KeysTargetState | null = null;
/** This window's: over the shared store, hearing the other window's changes. */
export function keysTarget(): KeysTargetState {
  if (shared) return shared;
  const state = createKeysTarget({read: id => NoteStorage.readText(id), write: (id, value) => { NoteStorage.write(id, value); }});
  if (typeof window !== 'undefined') {
    const keys = new Set([NoteStorage.keys.keysTarget.key, NoteStorage.keys.keysInstrument.key]);
    window.addEventListener('storage', event => { if (event.key && keys.has(event.key)) state.refresh(); });
  }
  return shared = state;
}

// ===== The keys
const EDITABLE = 'input,textarea,select,[contenteditable]:not([contenteditable="false"])';
const editable = (event: Event): boolean => !!(event.target as Element | null)?.closest?.(EDITABLE);
/** ⌘K (Ctrl+K): flip the switch. */
export const isKeysChord = (e: KeyboardEvent): boolean =>
  (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && typeof e.key === 'string' && e.key.toLowerCase() === 'k';

/** Something the keys can play here: true when it took the key (keydown: it played; keyup: it ends what it started). */
export interface KeyPlayer {
  key(event: KeyboardEvent): boolean;
  /** The window lost focus: no keyup will come for what is held. */
  reset?(): void;
}
export interface KeysRouterOptions {
  target: KeysTargetState;
  /** The pads, while the keys play the drums. */
  drums(): KeyPlayer | null;
  /** The instrument, when it is not this window's own piano (the floating window's forwarder). */
  instrument?: KeyPlayer | null;
}
/** The keys, on the document (after the elements' own keys, before the window's piano). */
export function installKeysRouter(doc: Document, o: KeysRouterOptions): () => void {
  const claim = (event: KeyboardEvent): void => { event.stopPropagation(); if (event.cancelable) event.preventDefault(); };
  const down = (event: KeyboardEvent): void => {
    if (isKeysChord(event)) {
      if (event.defaultPrevented || editable(event)) return;
      event.preventDefault();
      if (!event.repeat) o.target.toggle();
      return;
    }
    if (event.defaultPrevented || editable(event)) return;
    const player = o.target.target === 'drums' ? o.drums() : o.instrument || null;
    if (player?.key(event)) claim(event);
  };
  // A release goes to whichever started it: the pads, the forwarder, else on to the piano. Never gated.
  const up = (event: KeyboardEvent): void => {
    for (const player of [o.drums(), o.instrument || null]) if (player?.key(event)) { claim(event); return; }
  };
  const blur = (): void => { o.drums()?.reset?.(); o.instrument?.reset?.(); };
  const win = doc.defaultView;
  doc.addEventListener('keydown', down); doc.addEventListener('keyup', up); win?.addEventListener('blur', blur);
  return () => { doc.removeEventListener('keydown', down); doc.removeEventListener('keyup', up); win?.removeEventListener('blur', blur); };
}

// ===== The floating window's instrument keys, played by the main window
export interface ForwardedKey { type: 'keydown' | 'keyup'; key: string; code: string; shift: boolean; at: number }
/** The floating window's instrument: each key it takes is sent to the main window (send: one JSON message). */
export function createKeyForwarder(send: (message: string) => void): KeyPlayer & {readonly held: ReadonlySet<string>} {
  const held = new Map<string, string>(); // the key (lower case) → its code
  const post = (type: ForwardedKey['type'], key: string, code: string, shift: boolean): void => {
    send(JSON.stringify({type, key, code, shift, at: Date.now() + Math.random()} satisfies ForwardedKey));
  };
  return {
    get held() { return new Set(held.keys()); },
    key(event) {
      if (typeof event.key !== 'string') return false;
      const key = event.key.toLowerCase();
      if (event.type === 'keyup') {
        if (!held.has(key)) return false;
        const code = held.get(key)!; held.delete(key); post('keyup', key, code, event.shiftKey); return true;
      }
      if (event.type !== 'keydown' || event.metaKey || event.ctrlKey || event.altKey) return false;
      // A single character (the piano's letters, Z and X): Space, Return and the rest are this window's.
      if (key.length !== 1 || key === ' ') return false;
      if (event.repeat || held.has(key)) return true;
      held.set(key, event.code || ''); post('keydown', key, event.code || '', event.shiftKey);
      return true;
    },
    reset() { for (const [key, code] of [...held]) { held.delete(key); post('keyup', key, code, false); } },
  };
}
/** The main window: a floating window's forwarded keys, played as this window's own (the piano listens on the window). */
export function receiveForwardedKeys(win: Window): () => void {
  const listen = (event: StorageEvent): void => {
    if (event.key !== NoteStorage.keys.panelKeys.key || !event.newValue) return;
    let m: Partial<ForwardedKey> | null = null;
    try { m = JSON.parse(event.newValue) as Partial<ForwardedKey>; } catch { return; }
    if (!m || (m.type !== 'keydown' && m.type !== 'keyup') || typeof m.key !== 'string' || m.key.length !== 1) return;
    win.dispatchEvent(new KeyboardEvent(m.type, {key: m.key, code: typeof m.code === 'string' ? m.code : '', shiftKey: !!m.shift, cancelable: true}));
  };
  win.addEventListener('storage', listen);
  return () => { win.removeEventListener('storage', listen); };
}
