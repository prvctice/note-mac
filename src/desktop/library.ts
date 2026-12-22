// The desktop instrument library: instruments the native app loads from its
// library folder (captured instruments, ones the MCP server writes) and plays
// like built-ins. Native Rust owns loading, watching and the live swap; this
// adapter only reads its listing (StateChange 'library'). The website has none.
import {snapshot, subscribe} from './client.js';
import {desktopCapabilities} from './capabilities.js';
import {inListOrder} from '../core/families.js';
import type {LibraryInstrument} from '../platform/protocol.generated.js';
export interface InstrumentLibrary {
    /** The library's instruments, in the order the Sound list shows them. */
    list(): readonly LibraryInstrument[];
    find(id: string): LibraryInstrument | null;
    /** A version of it plays now (ready, or a previous good version while a new one failed). */
    playable(id: string): boolean;
    /** What a track or the selection calls it (its own name, else its id while it is missing). */
    name(id: string): string;
    /** A short word for its state in a menu, in sentence case: '' when it plays, Last good when a newer version on
        disk was refused and the last good one plays on, else Loading, Not playing or Missing. */
    word(id: string): string;
    /** Why its latest version did not load (the first problem, with its JSON path), or ''. */
    problem?(id: string): string;
    /** The word and, for one that cannot play, why in plain words (the first problem's message): what its row says
        where the person looks, not only on hover. */
    note?(id: string): string;
    /** Runs `fn` whenever the listing changes. */
    onChange(fn: () => void): void;
}
export function createDesktopLibrary(): InstrumentLibrary {
    let listed: readonly LibraryInstrument[] = [], ordered = listed;
    const list = () => {
        const all = snapshot.library?.instruments || [];
        if (all === listed) return ordered;
        listed = all;
        // The website's Sound list has no families.
        return ordered = desktopCapabilities.desktopApp ? inListOrder(all) : all;
    };
    const find = (id: string) => list().find(entry => entry.id === id) || null;
    let revision = -1;
    const listeners: (() => void)[] = [];
    subscribe(() => {
        const next = snapshot.library?.revision ?? -1;
        if (next === revision) return;
        revision = next;
        for (const fn of listeners) fn();
    });
    return {
        list, find,
        playable: id => !!find(id)?.playing,
        name: id => find(id)?.name || id,
        word: id => { const e = find(id); return !e ? 'Missing' : e.playing ? (e.status === 'error' ? 'Last good' : '') : e.status === 'loading' ? 'Loading' : 'Not playing'; },
        problem: id => { const p = find(id)?.errors?.[0]; return p ? p.message + ' (' + p.file + (p.path ? ' ' + p.path : '') + ')' : ''; },
        note: id => { const e = find(id); const w = !e ? 'Missing' : e.playing ? (e.status === 'error' ? 'Last good' : '') : e.status === 'loading' ? 'Loading' : 'Not playing';
          const why = e && !e.playing && e.status === 'error' ? e.errors?.[0]?.message : ''; return why ? w + ': ' + why : w; },
        onChange: fn => { listeners.push(fn); },
    };
}
let shared: InstrumentLibrary | null = null;
/** The one library adapter (created on first use). */
export function desktopLibrary(): InstrumentLibrary {
    return shared ||= createDesktopLibrary();
}
/** The host's own instruments (the stock suite, the library) named by the host's listing wherever the page's catalog
    resolves an id (the saved settings' minimums, the readout, a track's header, the engine's selection), not as the
    website catalog's fallback with a warning. Installed when the platform is chosen (platform/index.ts), before main.ts
    loads the saved settings, whose minimums resolve the saved instrument first (the stock Piano's id once a host chose
    it). Before the library first lists, an id is its own name. Idempotent. */
export function nameHostInstruments(instruments: {nameOthers(name: ((id: string) => string | null) | null): void}): void {
    if (!desktopCapabilities.instrumentLibrary) return;
    const library = desktopLibrary();
    instruments.nameOthers(id => library.find(id)?.name ?? (snapshot.library ? null : id));
}
