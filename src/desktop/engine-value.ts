// One setting the native engine owns, as the page shows it (docs/architecture.md, "State and phases": one owner per
// setting). The engine's published value is the truth; the page keeps no copy of its own. A change the player makes is
// a request: it shows at once, goes to the engine (the latest wins: the command lanes coalesce a drag's moves), and
// stands in for the engine's value until the engine publishes it, or until REQUEST_MS pass (the engine refused it or
// chose another value), or until the send fails. So a snapshot that left the engine before the request landed never
// flicks the control back, and a value the engine changes on its own (a song's tempo, a tap, MCP) reaches every
// surface through the one render function.
//
// A request made before the engine is ready to take it (its preferences have not been projected yet: the session is
// still loading its song) is not dropped: it shows, and goes to the engine once it is ready (the latest one wins).
import {snapshot, subscribe, fail} from './client.js';
import type {DesktopSnapshot} from './protocol.js';

/** How long a request stands in for an engine that has not published it. */
export const REQUEST_MS = 1500;

export interface EngineValue<T> {
  /** What every surface shows: the request the engine has not answered yet, else the engine's value. */
  value(): T | undefined;
  /** The engine's published value (no request). */
  published(): T | undefined;
  /** The player chose a value: show it now, send it (once the engine is ready). */
  request(value: T): void;
  /** A request is waiting for the engine. */
  readonly pending: boolean;
  /** Called with the shown value whenever it changes (also once the first value is known). */
  onChange(fn: (value: T) => void): () => void;
}

export interface EngineValueOptions<T> {
  /** The engine's value in a snapshot (undefined: not published yet). */
  read(s: DesktopSnapshot): T | undefined;
  /** Send a request to the engine. */
  send(value: T): Promise<unknown>;
  /** The engine can take a request now (default: always). */
  ready?(): boolean;
  equal?(a: T, b: T): boolean;
  /** For tests: the clock (ms). */
  now?(): number;
}

export function createEngineValue<T>(o: EngineValueOptions<T>): EngineValue<T> {
  const equal = o.equal || ((a: T, b: T) => Object.is(a, b));
  const now = o.now || (() => performance.now());
  const ready = o.ready || (() => true);
  const listeners = new Set<(value: T) => void>();
  // The one request in flight (or waiting for the engine to be ready); a newer one replaces it.
  let requested: {value: T; at: number; sent: boolean; token: number} | null = null;
  let tokens = 0, shown: T | undefined, timer: ReturnType<typeof setTimeout> | undefined;
  const published = () => o.read(snapshot);
  const value = () => requested ? requested.value : published();
  function render(): void {
    const next = value();
    if (next === undefined || (shown !== undefined && equal(shown, next))) return;
    shown = next;
    for (const fn of [...listeners]) { try { fn(next); } catch (error) { fail(error); } }
  }
  function send(): void {
    const r = requested;
    if (!r || r.sent || !ready()) return;
    r.sent = true; r.at = now();
    void o.send(r.value).catch(error => {
      if (requested?.token === r.token) { requested = null; render(); }
      fail(error);
    });
    arm();
  }
  // A request ends when the engine shows it, or REQUEST_MS after it was sent.
  function settle(): void {
    const r = requested;
    if (!r) return;
    const engine = published();
    if (r.sent && ((engine !== undefined && equal(engine, r.value)) || now() - r.at >= REQUEST_MS)) requested = null;
  }
  function arm(): void {
    clearTimeout(timer);
    if (requested?.sent) timer = setTimeout(() => { settle(); render(); }, Math.max(0, requested.at + REQUEST_MS - now()) + 5);
  }
  subscribe(() => { send(); settle(); render(); });
  return {
    value, published,
    request(next: T) {
      requested = {value: next, at: now(), sent: false, token: ++tokens};
      render(); send();
    },
    get pending() { settle(); return !!requested; },
    onChange(fn) {
      listeners.add(fn);
      const current = value();
      if (current !== undefined) { try { fn(current); } catch (error) { fail(error); } }
      return () => { listeners.delete(fn); };
    },
  };
}
