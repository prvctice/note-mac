/* The panel bridge (side-panel.ts, FOR PANEL AUTHORS): one explicit way for a panel whose state lives in the main
   window's page to show and work in a window of its own. The main window serves a bridge by name: its state (plain
   JSON, published through the shared store, note.panel-bridge.v1, whenever it changes) and its actions (run on the main
   window's own objects when a window asks, note.panel-ask.v1). A panel's window reads the state, follows it (a storage
   event: the windows share one store) and asks for actions; the main window stays the one owner, so both windows show
   the same thing and a change made in either is heard by the other at once.

     main window:  serveBridge('mixer', {state: () => ({...}), actions: {set(ch, patch) {...}, ...}}).changed()
     panel window: const b = bridgeClient<MixerState>('mixer'); b.state(); b.subscribe(fn); b.ask('set', ch, patch)

   A state is written only when it changed (compared as JSON, at most every 16 ms); an action is a write of its own
   (each ask carries a fresh id, so the same action twice is two events). */
import {NoteStorage} from '../core/storage.js';

type Json = unknown;
interface Ask { bridge: string; action: string; args: Json[]; id: string }
const read = (): Record<string, Json> => { try { return JSON.parse(NoteStorage.readText('panelBridge') || '{}') || {}; } catch { return {}; } };

export interface BridgeServer { changed(): void }
export function serveBridge(name: string, o: {state(): Json; actions: Record<string, (...args: never[]) => void>}): BridgeServer {
  let written = '', queued = 0;
  function publish(): void {
    queued = 0;
    const text = JSON.stringify(o.state() ?? null); if (text === written) return;
    written = text;
    NoteStorage.write('panelBridge', JSON.stringify({...read(), [name]: JSON.parse(text)}));
  }
  window.addEventListener('storage', e => {
    if (e.key !== NoteStorage.keys.panelAsk.key || !e.newValue) return;
    let ask: Ask; try { ask = JSON.parse(e.newValue); } catch { return; }
    if (ask?.bridge !== name || typeof ask.action !== 'string' || !Object.prototype.hasOwnProperty.call(o.actions, ask.action)) return;
    try { (o.actions[ask.action] as (...a: Json[]) => void)(...(Array.isArray(ask.args) ? ask.args : [])); } catch (error) { console.warn('A panel window\'s ' + ask.action + ' failed.', error); }
    changed();
  });
  // A timer, not a frame: the main window may be behind the panel's window, where frames are throttled.
  function changed(): void { if (!queued) queued = window.setTimeout(publish, 16); }
  publish();
  return {changed};
}

export interface BridgeClient<T> { state(): T | null; subscribe(fn: (state: T | null) => void): () => void; ask(action: string, ...args: Json[]): void }
export function bridgeClient<T>(name: string): BridgeClient<T> {
  let state = (read()[name] ?? null) as T | null, seen = JSON.stringify(state);
  const listeners = new Set<(s: T | null) => void>();
  window.addEventListener('storage', e => {
    if (e.key !== NoteStorage.keys.panelBridge.key) return;
    const next = (read()[name] ?? null) as T | null, text = JSON.stringify(next);
    if (text === seen) return;
    seen = text; state = next;
    for (const fn of [...listeners]) fn(state);
  });
  return {
    state: () => state,
    subscribe(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    ask(action, ...args) { NoteStorage.write('panelAsk', JSON.stringify({bridge: name, action, args, id: Date.now().toString(36) + Math.random().toString(36).slice(2)})); },
  };
}
