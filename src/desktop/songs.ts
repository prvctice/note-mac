// The desktop's songs: Library lists them (src/ui/session-ui.ts draws the card). Native Rust keeps them on disk
// (rust/native-window/src/songs.rs, through src-tauri/src/songs.rs's desktop_songs): the open song is the one autosave,
// current-loop.json, and every other song a file of the same format beside it. Opening a song is one native call: the
// engine runs the whole transaction (save, swap, load, commit or roll back) and publishes where it is on the state
// lane (snapshot.songs), which is all this page knows of it. This module asks for song actions, keeps the song-level
// undo (a deleted song, Clear all) and the first-take time. The website has none (platform.songs() is null there).
import {inPass, phaseOf} from '../record/transport-phase.js';
import {snapshot, subscribe, desktopCaptureLoop, desktopLoadLoop, desktopPhase, fail, chain} from './client.js';
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {NoteStorage} from '../core/storage.js';
import type {ExportKind, ExportReceipt, SongsState} from '../platform/protocol.generated.js';
import {toast} from '../ui/notify.js';

/** One song as the Library lists it. `name` null: the default name (songName). Times are ms since the epoch. */
export interface Song { id: string; name: string | null; created: number; modified: number; firstTake: number | null; current: boolean; empty: boolean }
export interface SongList { current: string; songs: Song[] }
export interface SongVersion { id: string; savedAt: number; recovered: boolean }
/** A song action's answer: the list, and when it opened a song, the looper's revision once it held it. */
type Answer = SongList & {revision?: number; notice?: string};
/** The song-level undo, one value with one writer (reduce). A deleted song can be undone for DELETE_UNDO_MS whatever
    the open song's loop does meanwhile (its restore does not touch the loop); `revision` is the loop's when it was
    deleted, so ⌘Z takes it only while nothing has changed the loop since. Clear all: 'clearing' until the clear
    publishes, then 'clear' while the loop is as the clear left it. 'undoing' holds the offer while it runs: it is
    used up only when the undo succeeds, and offered again when it fails. */
type Offer =
    | {kind: 'delete'; label: string; id: string; wasOpen: boolean; revision: number; expires: number}
    | {kind: 'clearing'; label: string; before: number; document: unknown; tempo: number | null}
    | {kind: 'clear'; label: string; revision: number; document: unknown; tempo: number | null};
type Undo = {kind: 'none'} | Offer | {kind: 'undoing'; offer: Offer};
type UndoEvent =
    | {type: 'offer'; offer: Offer}
    /** The loop's revision now (Clear all's publication, or any later change). */
    | {type: 'loop'; revision: number}
    /** The clear was refused: there is nothing to undo. */
    | {type: 'refused'}
    /** Another song action, or the delete's time ran out. */
    | {type: 'end'} | {type: 'expire'}
    | {type: 'undo'} | {type: 'undone'} | {type: 'failed'};
function reduce(undo: Undo, event: UndoEvent): Undo {
    switch (event.type) {
        case 'offer': return event.offer;
        case 'loop':
            if (undo.kind === 'clearing' && event.revision > undo.before) return {...undo, kind: 'clear', revision: event.revision};
            if (undo.kind === 'clear' && event.revision !== undo.revision) return {kind: 'none'};
            return undo;
        case 'refused': return undo.kind === 'clearing' ? {kind: 'none'} : undo;
        case 'end': return undo.kind === 'undoing' ? undo : {kind: 'none'};
        case 'expire': return undo.kind === 'delete' ? {kind: 'none'} : undo;
        case 'undo': return undo.kind === 'delete' || undo.kind === 'clear' ? {kind: 'undoing', offer: undo} : undo;
        case 'undone': return undo.kind === 'undoing' ? {kind: 'none'} : undo;
        case 'failed': return undo.kind === 'undoing' ? undo.offer : undo;
    }
}
const DELETE_UNDO_MS = 30000;
/** An export of a song (src/desktop/export.ts: a MIDI file or an audio bounce: WAV, AIFF, FLAC, M4A or MP3). id: a song
    that is not open; name: the file's default name. */
export interface ExportRequest { kind: ExportKind; id?: string; name?: string }
/** What an export wrote (null: the save was cancelled). */
export type ExportResult = ExportReceipt | null;

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const tauri = (globalThis as typeof globalThis & {__TAURI__?: {core: {invoke: Invoke}}}).__TAURI__;

/** Whether a song row's Export… word acts yet (src/desktop/export.ts connects it). */
export let exportReady = false;
let exporter: ((request: ExportRequest) => Promise<ExportResult>) | null = null;
/** Export a song (the open one when no id). Not connected yet: Export… stays disabled until a backend registers. */
export async function exportSong(request: ExportRequest): Promise<ExportResult> {
    if (!exporter) throw Error('Export is not connected yet.');
    return exporter(request);
}
/** The export backend's door (src/desktop/export.ts): registering it enables Export… on every row. */
export function registerSongExport(run: (request: ExportRequest) => Promise<ExportResult>): void { exporter = run; exportReady = true; changed(); }

const loopView = () => snapshot.audio?.loop ?? null;
const revisionNow = () => loopView()?.revision ?? 0;

/** A song's name as the list shows it: its own, else "Song" and the date of its first take (or of its making). */
export function songName(song: Pick<Song, 'name' | 'created' | 'firstTake'>): string {
    if (song.name) return song.name;
    const at = new Date(song.firstTake ?? song.created), now = new Date();
    return 'Song ' + at.toLocaleDateString(undefined, at.getFullYear() === now.getFullYear() ? {day: 'numeric', month: 'short'} : {day: 'numeric', month: 'short', year: 'numeric'});
}
/** Every song's name as the list shows it. Default names that would read the same (songs begun the same day) are
    numbered in the order they were made: "Song Nov 6", "Song Nov 6 · 2", "Song Nov 6 · 3". */
export function songNames(songs: readonly Song[]): Map<string, string> {
    const names = new Map(songs.map(song => [song.id, songName(song)] as const)), same = new Map<string, Song[]>();
    for (const song of songs) if (!song.name) { const name = names.get(song.id)!; same.set(name, [...(same.get(name) || []), song]); }
    for (const [name, group] of same) {
        if (group.length < 2) continue;
        [...group].sort((a, b) => a.created - b.created || (a.id < b.id ? -1 : 1)).forEach((song, i) => { if (i) names.set(song.id, name + ' · ' + (i + 1)); });
    }
    return names;
}
/** When a song last changed, in a few words: a time today, Yesterday, else its date. */
export function songTime(ms: number, now = new Date()): string {
    const at = new Date(ms), day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
    const days = Math.round((day(now) - day(at)) / 86400000);
    if (days === 0) return at.toLocaleTimeString(undefined, {hour: 'numeric', minute: '2-digit'});
    if (days === 1) return 'yesterday';
    return at.toLocaleDateString(undefined, at.getFullYear() === now.getFullYear() ? {day: 'numeric', month: 'short'} : {day: 'numeric', month: 'short', year: 'numeric'});
}

let list: SongList | null = null, listError = '';
/** A song action asked of the engine and not yet answered: a request, not a phase (the engine publishes the phase).
    It only keeps a second press from sending a second request before the first is answered. */
let asking: Promise<unknown> | null = null;
/** The engine says a song is opening (or an open waits to be resolved), or this page's request is not answered yet. */
const busyNow = () => !!snapshot.songs?.opening || asking !== null;
const listeners = new Set<() => void>();
function changed(): void { for (const fn of [...listeners]) { try { fn(); } catch (error) { fail(error); } } }
async function call<T = SongList>(action: Record<string, unknown>): Promise<T> {
    if (!tauri) throw Error('Songs are a desktop feature.');
    return tauri.core.invoke<T>('desktop_songs', {version: DESKTOP_BRIDGE_VERSION, action});
}
function accept(next: SongList): SongList { list = {current: next.current, songs: next.songs}; listError = ''; changed(); return list; }
/** Take an answer that opened a song: the list now, and the page's view once it shows the song the engine loaded (so
    what follows, an undo's offer or the first-take time, reads the opened song, not the one before it). */
async function opened(answer: Answer): Promise<void> {
    accept(answer);
    if (answer.revision != null) await waitForRevision(answer.revision);
    // Instruments the song played that were deleted: its tracks play the Piano now (said once, as news).
    if (answer.notice) toast(answer.notice);
}
async function refresh(): Promise<SongList> {
    try { return accept(await call({kind: 'list'})); }
    catch (error) { listError = String((error as Error)?.message ?? error); changed(); throw error; }
}
const currentSong = () => list?.songs.find(s => s.id === list!.current) || null;
/** A song changes only between passes: not while one records, counts in, waits for its first note, or while ● opens
    an input for one (the hosts' own checks: holdWhile). Refused before anything is asked; the engine refuses the
    same passes on its side (src-tauri/src/songs.rs passing). */
const STOP_FIRST = 'Stop recording first.';
const holds = new Set<() => boolean>();
function passing(): boolean {
    return inPass(phaseOf(loopView()?.state)) || [...holds].some(held => held());
}
function refuseDuringPass(): void { if (passing()) throw Error(STOP_FIRST); }

async function waitForRevision(revision: number): Promise<void> {
    const start = performance.now();
    while (revisionNow() < revision) {
        if (snapshot.error) throw Error(snapshot.error);
        if (performance.now() - start > 15000) throw Error('The song opened, but its view is still updating. Check it before going on.');
        await new Promise<void>(resolve => setTimeout(resolve, 20));
    }
}
/** Load a saved document back into the native looper (Clear all's undo), under the looper's own guard. */
async function loadDocument(document: unknown, tempo: number | null): Promise<void> {
    const captured = await desktopCaptureLoop();
    const receipt = await desktopLoadLoop(document, tempo ?? captured.tempo, {revision: captured.revision, settingsRevision: captured.settingsRevision});
    await waitForRevision(receipt.revision);
}
/** Ask the engine for a song action (one at a time); the list follows its answer, or is read again when it refuses. */
async function ask<T>(run: () => Promise<T>): Promise<T> {
    if (busyNow()) throw Error('One moment: a song is still opening.');
    const asked = run();
    asking = asked; changed();
    try { return await asked; }
    catch (error) { await refresh().catch(() => {}); throw error; }
    finally { if (asking === asked) asking = null; changed(); }
}
let undoState: Undo = {kind: 'none'}, expiry = 0, hearing = false;
function shareUndo(offer: Extract<Offer, {kind: 'delete'}> | null): void {
    try { NoteStorage.write('songsUndo', JSON.stringify({offer, id: Date.now().toString(36) + Math.random().toString(36).slice(2)})); } catch (_) { /* no store: this window's alone */ }
}
/** Another window's offer or its end. */
function heardUndo(text: string | null): void {
    let said: {offer?: Offer | null} | null = null;
    try { said = text ? JSON.parse(text) : null; } catch (_) { return; }
    if (!said) return;
    hearing = true;
    try {
        if (said.offer && said.offer.kind === 'delete' && typeof said.offer.id === 'string') dispatch({type: 'offer', offer: said.offer});
        else if (!said.offer && undoState.kind === 'delete') dispatch({type: 'end'});
    } finally { hearing = false; }
}
function dispatch(event: UndoEvent): void {
    const was = undoState, next = reduce(undoState, event);
    if (next === undoState) return;
    // A deleted song's undo is the app's, not one window's: offered here, it is offered in every window (the main window
    // and a popped-out Library), and when it is used or ended here it ends there (note.songs-undo.v1).
    if (!hearing) {
        if (event.type === 'offer' && next.kind === 'delete') shareUndo(next);
        else if (next.kind === 'none' && (was.kind === 'delete' || (was.kind === 'undoing' && was.offer.kind === 'delete'))) shareUndo(null);
    }
    if (next.kind === 'delete' && undoState !== next) {
        clearTimeout(expiry);
        const left = next.expires - Date.now();
        expiry = window.setTimeout(() => dispatch({type: 'expire'}), Math.max(0, left));
    }
    undoState = next; changed();
}
/** The undo offered and still applying: a deleted song's for its lifetime, Clear all's while the loop is as it left it. */
type Undoable = Extract<Offer, {kind: 'delete' | 'clear'}>;
function offered(): Undoable | null {
    const u = undoState;
    if (u.kind === 'delete') return Date.now() < u.expires ? u : null;
    if (u.kind === 'clear') return revisionNow() === u.revision ? u : null;
    return null;
}
/** ⌘Z is the song undo's while it is the most recent change: an edit of the loop after it takes ⌘Z back for the
    looper's own undo (the line's Undo still restores a deleted song). */
function undoesFirst(): boolean {
    const offer = offered();
    return !!offer && (offer.kind === 'clear' || revisionNow() === offer.revision);
}
async function runUndo(offer: Undoable): Promise<void> {
    if (offer.kind === 'delete') await opened(await call<Answer>({kind: 'restore', id: offer.id, open: offer.wasOpen}));
    else await loadDocument(offer.document, offer.tempo);
}

export interface Songs {
    /** The list (the open song first, then the others, most recent first); null until read. */
    readonly list: SongList | null;
    /** Why the list is unavailable ('' while it is fine). */
    readonly error: string;
    /** A song is opening (the engine's published phase), or a song action is being asked: every action waits. */
    readonly busy: boolean;
    /** A song export runs (the engine's published flag). */
    readonly exporting: boolean;
    refresh(): Promise<SongList>;
    /** New song: the open one is kept, and a fresh empty one opens. False: the open song is new and empty already. */
    create(): Promise<boolean>;
    open(id: string): Promise<void>;
    /** Open a song another way than by its row (a song file: src/desktop/song-files.ts): `run` asks the engine, which
        opens it as one transaction and answers the looper's revision once it held it (null: the song was open already),
        or null when nothing opened (a cancelled sheet). Refused like Open: during a pass, or while a song opens. */
    openFrom<T extends {revision: number | null}>(run: () => Promise<T | null>): Promise<T | null>;
    /** The looper is in a pass (records, counts in, waits for a first note) or ● is opening an input for one. */
    readonly passing: boolean;
    rename(id: string, name: string): Promise<void>;
    /** Keep a separately editable copy in the Library without opening it. */
    duplicate(id: string): Promise<Song>;
    versionHistory(id: string): Promise<SongVersion[]>;
    restoreVersion(id: string, version: string): Promise<{copy: Song; missingAudio: number}>;
    /** Delete, recoverably (undo: the toast's Undo, or ⌘Z). The open song first gives way to the most recent other. */
    remove(id: string): Promise<void>;
    /** The song-level undo (the line's Undo): what it would undo, while it applies (see Undo). */
    readonly undoLabel: string | null;
    /** ⌘Z undoes the song action, not the looper: it applies and nothing has changed the loop since it. */
    readonly undoesFirst: boolean;
    undo(): Promise<boolean>;
    /** Clear all, undoably: `clear` asks the engine to empty the looper; the music comes back on undo. The song stays
        in the list. */
    clearAll(clear: () => Promise<unknown>): void;
    onChange(fn: () => void): () => void;
    /** A pass the looper does not publish yet (● opening an input for a take) holds songs where they are too. */
    holdWhile(pass: () => boolean): () => void;
}

const songs: Songs = {
    get list() { return list; },
    get error() { return listError; },
    get busy() { return busyNow(); },
    get exporting() { return !!snapshot.songs?.exporting; },
    refresh,
    create: () => ask(async () => {
        refuseDuringPass(); // before the new song is made: no empty song left behind
        dispatch({type: 'end'});
        const open = currentSong();
        // An untouched empty song is already new: keep one, not a row of empty ones.
        if (open && open.empty && !open.name && !loopView()?.document) return false;
        await chain; // every edit so far reaches the engine before it saves the open song
        const made = await call<{id: string; list: SongList; revision: number}>({kind: 'new'});
        await opened({...made.list, revision: made.revision});
        return true;
    }),
    open: id => ask(async () => {
        refuseDuringPass(); dispatch({type: 'end'});
        await chain;
        await opened(await call<Answer>({kind: 'open', id}));
    }),
    openFrom: run => ask(async () => {
        refuseDuringPass(); dispatch({type: 'end'});
        await chain; // every edit so far reaches the engine before it saves the open song
        const done = await run();
        if (done) { accept(await call({kind: 'list'})); if (done.revision != null) await waitForRevision(done.revision); }
        return done;
    }),
    get passing() { return passing(); },
    rename: async (id, name) => { dispatch({type: 'end'}); accept(await call({kind: 'rename', id, name})); },
    duplicate: id => ask(async () => {
        refuseDuringPass();
        const name = songNames(list?.songs || []).get(id);
        if (!name) throw Error('That song is not in the list.');
        await chain;
        const made = await call<{id: string; list: SongList}>({kind: 'duplicate', id, name});
        const copy = accept(made.list).songs.find(song => song.id === made.id);
        if (!copy) throw Error('Check the Library for the new copy.');
        return copy;
    }),
    versionHistory: async id => {
        await chain;
        return call<SongVersion[]>({kind: 'versionHistory', id});
    },
    restoreVersion: (id, version) => ask(async () => {
        refuseDuringPass();
        const name = songNames(list?.songs || []).get(id);
        if (!name) throw Error('That song is not in the list.');
        await chain;
        const made = await call<{id: string; list: SongList; missingAudio: number}>({kind: 'restoreVersion', id, name, version});
        const copy = accept(made.list).songs.find(song => song.id === made.id);
        if (!copy) throw Error('Check the Library for the restored copy.');
        return {copy, missingAudio: made.missingAudio};
    }),
    remove: id => ask(async () => {
        const song = list?.songs.find(s => s.id === id); if (!song) throw Error('That song is not in the list.');
        const wasOpen = song.current;
        if (wasOpen) refuseDuringPass(); // the open song gives way to another first
        dispatch({type: 'end'});
        await chain;
        await opened(await call<Answer>({kind: 'delete', id}));
        dispatch({type: 'offer', offer: {kind: 'delete', label: '“' + songName(song) + '” deleted', id, wasOpen, revision: revisionNow(), expires: Date.now() + DELETE_UNDO_MS}});
    }),
    get undoLabel() { return offered()?.label ?? null; },
    get undoesFirst() { return undoesFirst(); },
    async undo() {
        const offer = offered();
        if (!offer) return false;
        if (busyNow()) throw Error('One moment: a song is still opening.');
        dispatch({type: 'undo'});
        try { await ask(() => runUndo(offer)); }
        catch (error) { dispatch({type: 'failed'}); fail(error); throw error; }
        dispatch({type: 'undone'});
        return true;
    },
    clearAll(clear) {
        dispatch({type: 'end'});
        const view = loopView(), document = view?.document ? structuredClone(view.document) : null, tempo = view?.tempo ?? null;
        const before = revisionNow(), sent = clear();
        if (!document) { void sent.catch(fail); return; }
        // Its revision is the clear's, once that publishes (the 'loop' event); a refused clear offers nothing.
        dispatch({type: 'offer', offer: {kind: 'clearing', label: 'Song cleared', before, document, tempo}});
        void sent.then(() => call({kind: 'touch', firstTake: false}).then(accept).catch(() => {}),
            error => { dispatch({type: 'refused'}); fail(error); });
    },
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    holdWhile(pass) { holds.add(pass); return () => { holds.delete(pass); }; },
};

/** The engine's song phase as the list follows it: unknown before the first songs state, then idle or opening. The
    list is read again on the one edge opening → idle (an open ended), never on the songs state's other fields (an
    export's progress, its window, files waiting). */
export type SongsWatch = 'unknown' | 'idle' | 'opening';
export function stepSongsWatch(watch: SongsWatch, songs: SongsState | null | undefined): {watch: SongsWatch; ended: boolean} {
    if (!songs) return {watch, ended: false};
    const next: SongsWatch = songs.opening ? 'opening' : 'idle';
    return {watch: next, ended: watch === 'opening' && next === 'idle'};
}
let songsWatch: SongsWatch = 'unknown';
/** Where the list's follower stands (tests, an assistant reading the page). */
export function songsWatchOf(): SongsWatch { return songsWatch; }
let watching = false, hadMusic: boolean | null = null, lastValid = false, lastFirst = false, seenRevision = -1, relist = 0, seenSongs = '';
function watch(): void {
    if (watching || !tauri) return;
    watching = true;
    window.addEventListener('storage', e => { if (e.key === NoteStorage.keys.songsUndo.key) heardUndo(e.newValue); });
    subscribe(() => {
        dispatch({type: 'loop', revision: revisionNow()});
        const valid = !!offered(), first = undoesFirst();
        if (valid !== lastValid || first !== lastFirst) { lastValid = valid; lastFirst = first; changed(); }
        // The engine's songs phase (an open under way, perhaps from before a reload; an export running): the rows
        // follow it, and the list is read again once an open ends.
        const songsKey = JSON.stringify(snapshot.songs ?? null);
        if (songsKey !== seenSongs) { seenSongs = songsKey; changed(); }
        const w = stepSongsWatch(songsWatch, snapshot.songs);
        songsWatch = w.watch;
        if (w.ended && !asking) refresh().catch(() => {});
        // The open song's row (empty or not, when it changed) follows its music, a moment after the edits settle.
        if (revisionNow() !== seenRevision) {
            seenRevision = revisionNow(); clearTimeout(relist);
            relist = window.setTimeout(() => { if (!busyNow()) refresh().catch(() => {}); }, 1500);
        }
        // The open song's first take: when its music first appears (not when it opens with music, nor while one opens,
        // nor while the session is still starting: its storage loading is part of the published phase).
        if (desktopPhase() === 'starting' || busyNow()) { hadMusic = null; return; }
        const music = !!loopView()?.document;
        if (hadMusic === false && music) {
            const open = currentSong();
            if (open && open.firstTake == null) void call({kind: 'touch', firstTake: true}).then(accept).catch(() => {});
        }
        hadMusic = music;
    });
    refresh().catch(() => {});
}
/** The desktop's songs (made on first use); null on the website. */
export function desktopSongs(): Songs | null {
    if (!tauri) return null;
    watch();
    return songs;
}
