/* Release ordering, cadence and local notice memory. The macOS app
   fetches and verifies offers in src-tauri/src/update/feed.rs. Browser
   fetches here exercise the standalone test fixtures only. */
export const UPDATE_URL = 'https://prvctice.com/note/version.json';
/** While NOTE stays open it checks again after this long. It also checks after every launch. */
export const EVERY_MS = 4 * 60 * 60 * 1000;
/** The first check waits this long after launch, so it never competes with NOTE starting. */
export const FIRST_CHECK_MS = 20_000;
/** While NOTE stays open it asks itself this often whether a check is due, and retries one that failed. */
export const TICK_MS = 60 * 60 * 1000;
/** A check that has not answered in this long is given up. */
export const FETCH_TIMEOUT_MS = 10_000;
/** A version file is a few hundred bytes; anything much larger is not one. */
const MOST_BYTES = 64 * 1024;

type Version = {core: [number, number, number]; pre: string[]};
const VERSION = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z.-]+)?$/;
function parse(text: unknown): Version | null {
  const m = typeof text === 'string' ? VERSION.exec(text.trim()) : null;
  if (!m) return null;
  const core = [m[1], m[2], m[3]].map(Number) as [number, number, number];
  return core.every(Number.isSafeInteger) ? {core, pre: m[4] ? m[4].split('.') : []} : null;
}
/** A version NOTE can compare (x.y.z, with an optional -pre-release and +build). */
export const isVersion = (text: unknown): text is string => parse(text) !== null;

/** Semantic-version order: <0 when a is older than b, 0 when the same, >0 when newer; null when either is not a version.
    A pre-release is older than its release (0.9.1-beta.2 < 0.9.1); build metadata is ignored. */
export function compareVersions(a: string, b: string): number | null {
  const x = parse(a), y = parse(b);
  if (!x || !y) return null;
  for (let i = 0; i < 3; i++) if (x.core[i] !== y.core[i]) return x.core[i] < y.core[i] ? -1 : 1;
  if (!x.pre.length || !y.pre.length) return x.pre.length === y.pre.length ? 0 : x.pre.length ? -1 : 1;
  for (let i = 0; i < Math.min(x.pre.length, y.pre.length); i++) {
    const p = x.pre[i], q = y.pre[i], pn = /^\d+$/.test(p), qn = /^\d+$/.test(q);
    if (p === q) continue;
    if (pn && qn) return Number(p) < Number(q) ? -1 : 1;
    if (pn !== qn) return pn ? -1 : 1;
    return p < q ? -1 : 1;
  }
  return Math.sign(x.pre.length - y.pre.length);
}
/** `latest` is newer than `current` (false when either is not a version). */
export const isNewer = (latest: string, current: string): boolean => (compareVersions(latest, current) ?? 0) > 0;

/** A check is due: never checked, four hours or more since, or a last check in the future (the clock was set back).
    A minute short counts, so an hourly timer is not a whole hour late. */
export function due(checkedAt: number | null, now: number): boolean {
  return checkedAt == null || !Number.isFinite(checkedAt) || now - checkedAt >= EVERY_MS - 60_000 || checkedAt > now;
}

/** What NOTE keeps between launches (note.update.v1): when it last checked, the newest version the file named then, and
    the version whose notice was dismissed. */
export interface UpdateMemory {
  readonly checkedAt: number | null;
  readonly latest: string | null;
  readonly dismissed: string | null;
}
export const NO_MEMORY: UpdateMemory = Object.freeze({checkedAt: null, latest: null, dismissed: null});
/** The kept text as memory; anything unreadable reads as none (the next check is then due). */
export function readMemory(text: string | null): UpdateMemory {
  if (!text) return NO_MEMORY;
  try {
    const v = JSON.parse(text) as Record<string, unknown>;
    if (!v || typeof v !== 'object') return NO_MEMORY;
    return {checkedAt: typeof v.checkedAt === 'number' && Number.isFinite(v.checkedAt) ? v.checkedAt : null,
      latest: isVersion(v.latest) ? v.latest : null, dismissed: isVersion(v.dismissed) ? v.dismissed : null};
  } catch { return NO_MEMORY; }
}
export const writeMemory = (m: UpdateMemory): string => JSON.stringify({checkedAt: m.checkedAt, latest: m.latest, dismissed: m.dismissed});

/** The version a version file names (release-mac.mjs: `{name, version, date, …}`), or null for anything else. */
export function versionIn(body: unknown): string | null {
  const v = body && typeof body === 'object' ? (body as {version?: unknown}).version : null;
  return isVersion(v) ? v.trim() : null;
}

type Fetch = (url: string, init: RequestInit) => Promise<Response>;
/** The newest version the file at `url` names; null when it cannot say (offline, a timeout, an error status, not JSON,
    no version). Never throws. One plain GET: no query string, no cookies, no referrer, nothing cached. */
export async function fetchLatest(url: string, fetchFn: Fetch = (u, i) => fetch(u, i), timeoutMs = FETCH_TIMEOUT_MS): Promise<string | null> {
  const stop = new AbortController(), timer = setTimeout(() => stop.abort(), timeoutMs);
  try {
    const r = await fetchFn(url, {method: 'GET', cache: 'no-store', credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'follow', signal: stop.signal});
    if (!r.ok) return null;
    const text = await r.text();
    return text.length > MOST_BYTES ? null : versionIn(JSON.parse(text));
  } catch { return null; } finally { clearTimeout(timer); }
}

/** The version to announce: the newest known, when it is newer than this one and its notice was not dismissed. */
export function noticeFor(m: UpdateMemory, current: string): string | null {
  return m.latest && isNewer(m.latest, current) && m.latest !== m.dismissed ? m.latest : null;
}

/** One turn of the check: when one is due, ask (and remember asking, whatever the answer); a failed ask keeps the
    newest version known before. Then what to show. */
export async function checkForUpdate(o: {current: string; memory: UpdateMemory; now: number; url?: string; fetch?: Fetch}): Promise<{memory: UpdateMemory; show: string | null; asked: boolean}> {
  let memory = o.memory;
  const asked = due(memory.checkedAt, o.now);
  if (asked) {
    const latest = await fetchLatest(o.url ?? UPDATE_URL, o.fetch);
    memory = {...memory, checkedAt: o.now, latest: latest ?? memory.latest};
  }
  return {memory, show: noticeFor(memory, o.current), asked};
}
