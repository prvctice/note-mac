// Song export on the desktop: an audio bounce (WAV, AIFF, FLAC, M4A or MP3: one render into the format chosen), a MIDI file, a
// folder of stems or a video (the open song and its visual: src/desktop/film.ts makes the picture) of a song, through src-tauri/src/export/mod.rs's desktop_export (NOTE asks where to save it; the bounce renders
// offline in a renderer of its own, rust/native-audio/src/bounce/).
// The open song exports as the session holds it; another song (an id) is read from its file without opening it.
// The Library's song rows (src/ui/session-ui.ts) call exportSong through src/desktop/songs.ts once connected.
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {registerSongExport, songNames, type Songs} from './songs.js';
import {snapshot, subscribe} from './client.js';
import {formsText} from '../ui/message-line.js';
import {NoteStorage} from '../core/storage.js';
import {EXPORT_RATES, EXPORT_STOPPED, FILM_HEIGHTS, FILM_RATES} from '../platform/protocol.generated.js';
import type {ExportFinish, ExportKind, ExportReceipt, ExportRenders, ExportRequest, FilmOptions, ListenRequest, SongsState} from '../platform/protocol.generated.js';
import {followFilm} from './film.js';
import {filmStage} from '../core/film.js';

/** The audio formats a song exports to, in the order the row offers them. */
export type AudioFormat = Exclude<ExportKind, 'midi' | 'stems' | 'dawproject' | 'video'>;
export const AUDIO_FORMATS: readonly AudioFormat[] = ['wav', 'aiff', 'flac', 'm4a', 'mp3'];
/** A format as the row and the line name it. */
export function formatWord(format: AudioFormat): string { return format.toUpperCase(); }
/** What an export makes, as the Export window names it: WAV, AIFF…, MIDI or Stems. */
export function kindWord(kind: ExportKind): string { return kind === 'midi' ? 'MIDI' : kind === 'stems' ? 'Folder' : kind === 'video' ? 'Video' : kind === 'dawproject' ? 'DAWproject' : formatWord(kind); }
/** A video's picture: its height and frame rate (1080p at 30 fps until one is chosen; remembered). */
export type FilmChoice = FilmOptions;
export const FILM_CHOICES: readonly FilmChoice[] = FILM_HEIGHTS.flatMap(height => FILM_RATES.map(fps => ({height, fps})));
/** A picture as the options name it: 1080p · 30 fps. */
export function filmWord(o: FilmChoice): string { return o.height + 'p · ' + o.fps + ' fps'; }
export function lastFilm(): FilmChoice {
    const [h, f] = (NoteStorage.readText('exportFilm') || '').split('/').map(Number);
    return FILM_CHOICES.find(o => o.height === h && o.fps === f) || FILM_CHOICES[0];
}
export function rememberFilm(o: FilmChoice): void { NoteStorage.write('exportFilm', o.height + '/' + o.fps); }
/** The stems choice as the Library's Export Menu offers it, and the plain line of what it makes. */
export const STEMS_LABEL = 'Universal folder (stems + MIDI)';
export const STEMS_LINE = 'WAV stems, MIDI, mix and import guide for Ableton Live, Logic Pro and Reason.';
export const PROJECT_LINE = 'Audio tracks play first. To hear edited notes, mute the matching audio, assign an instrument to the notes track and unmute it.';
/** The audio format last exported (WAV until one is): Export… puts focus on it. */
export function lastAudioFormat(): AudioFormat {
    const stored = NoteStorage.readText('exportFormat');
    return (AUDIO_FORMATS as readonly string[]).includes(stored ?? '') ? stored as AudioFormat : 'wav';
}
export function rememberAudioFormat(format: AudioFormat): void { NoteStorage.write('exportFormat', format); }
/** How audio and video leave: As is (the bounce itself), Warm or Loud, mastered to a loudness. */
export const FINISHES: readonly ExportFinish[] = ['asis', 'warm', 'loud'];
export function finishWord(finish: ExportFinish): string { return finish === 'warm' ? 'Warm' : finish === 'loud' ? 'Loud' : 'As is'; }
export const FINISH_LINE = 'Audio and video take the finish. Stems, MIDI and DAWproject stay as is.';
export function lastFinish(): ExportFinish {
    const stored = NoteStorage.readText('exportFinish');
    return (FINISHES as readonly string[]).includes(stored ?? '') ? stored as ExportFinish : 'asis';
}
export function rememberFinish(finish: ExportFinish): void { NoteStorage.write('exportFinish', finish); }
/** Whether a kind can wear a finish: the song's mix as audio or film. */
export const takesFinish = (kind: ExportKind): boolean => kind === 'video' || (AUDIO_FORMATS as readonly string[]).includes(kind);
/** A WAV export's sample format: 24-bit (the default) or 32-bit float (Settings → Export). */
export type WavDepth = '24' | '32f';
export function wavDepth(): WavDepth { return NoteStorage.readText('exportWavDepth') === '32f' ? '32f' : '24'; }
export function rememberWavDepth(depth: WavDepth): void { NoteStorage.write('exportWavDepth', depth); }
/** The sample rate every export renders at (Settings → Export): the output device's (the default), or one of
    EXPORT_RATES in Hz. M4A and MP3 files stop at 48 kHz (src-tauri/src/export/mod.rs render_rate). */
export type ExportRate = 'device' | `${typeof EXPORT_RATES[number]}`;
export const RATES: readonly ExportRate[] = ['device', ...EXPORT_RATES.map(r => String(r) as ExportRate)];
export function exportRate(): ExportRate {
    const stored = NoteStorage.readText('exportRate');
    return (RATES as readonly string[]).includes(stored ?? '') ? stored as ExportRate : 'device';
}
export function rememberExportRate(rate: ExportRate): void { NoteStorage.write('exportRate', rate); }
/** A rate as Settings names it: Device, 44.1 kHz, 48 kHz, 96 kHz. */
export function rateWord(rate: ExportRate): string { return rate === 'device' ? 'Device' : Number(rate) / 1000 + ' kHz'; }

export interface ExportOptions {
    kind: ExportKind;
    /** A song that is not open (absent: the open song). */
    id?: string;
    /** The file's default name, without its extension (the song's name). */
    name?: string;
    /** Float32 WAVs instead of 24-bit (no dither; a WAV or stems). Absent: the depth Settings → Export chose (wavDepth). */
    float?: boolean;
    /** A video's picture (absent: 1080p at 30 fps). */
    film?: FilmChoice;
    range?: [number, number];
    /** Absent: the Finish menu's choice (lastFinish). */
    finish?: ExportFinish;
}
type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const tauri = (globalThis as typeof globalThis & {__TAURI__?: {core: {invoke: Invoke}}}).__TAURI__;

/** Export a song. Resolves with what was written, or null when the save was cancelled; rejects with a sentence (for
    example while a song records). Called directly, not on the command lane: the save sheet and the bounce take seconds
    and must not hold up the notes behind them. */
export async function exportSong(o: ExportOptions): Promise<ExportReceipt | null> {
    if (!tauri) throw Error('Export is a desktop feature.');
    return sendExport(requestFor(o));
}
/** Ask for an export as `request` says. */
export function sendExport(request: ExportRequest): Promise<ExportReceipt | null> {
    if (!tauri) return Promise.reject(Error('Export is a desktop feature.'));
    return tauri.core.invoke<ExportReceipt | null>('desktop_export', {version: DESKTOP_BRIDGE_VERSION, request});
}
/** The request for an export, with what Settings and the Finish menu chose (As is goes unsaid). */
export function requestFor({kind, id, name, float, film, range, finish}: ExportOptions): ExportRequest {
    const wavs = kind === 'wav' || kind === 'stems', floating = float ?? (wavs && wavDepth() === '32f');
    const rate = exportRate();
    const feel = finish ?? lastFinish();
    return {kind, ...(takesFinish(kind) && feel !== 'asis' ? {finish: feel} : {}), ...(range ? {range} : {}), name: name || 'Song', ...(id ? {song: id} : {}), ...(floating && wavs ? {float: true} : {}), ...(rate !== 'device' ? {rate: Number(rate)} : {}),
        ...(kind === 'video' ? {film: film ?? lastFilm()} : {})};
}
/** A time in minutes and seconds, as 3:12. */
export function duration(seconds: number): string {
    const s = Math.max(0, Math.round(seconds));
    return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0');
}
/** What it says when one is done, in the lengths the display may choose from (a result is
    shortened, never cut, and where the file went keeps the file's name): “Bounced ‘Song’ as FLAC · 3:12 ·
    Desktop/Song.flac”, then without the time, then “Saved Desktop/Song.flac”, then “Saved Song.flac”, then “Saved in
    Desktop” (stems: “Exported a universal folder for ‘Song’ · 3:12 · Desktop/Song stems”); and how many takes
    the song plays were missing (the bounce has silence there, as the song plays live): “· 1 missing take is silent”. */
export function exportedForms(receipt: ExportReceipt, name: string): string[] {
    const file = (receipt.path || '').split(/[\\/]/).filter(Boolean).pop() || '';
    const where = receipt.folder && file ? receipt.folder + '/' + file : receipt.folder || file;
    const missing = receipt.missingTakes ? ' · ' + receipt.missingTakes + (receipt.missingTakes === 1 ? ' missing take is silent' : ' missing takes are silent') : '';
    const what = receipt.kind === 'midi' ? 'Exported the MIDI of “' + name + '”' : receipt.kind === 'stems' ? 'Exported a universal folder for “' + name + '”'
        : receipt.kind === 'dawproject' ? 'Exported “' + name + '” as DAWproject'
        : receipt.kind === 'video' ? 'Filmed “' + name + '”' : 'Bounced “' + name + '” as ' + formatWord(receipt.kind);
    const at = where ? ' · ' + where : '';
    const forms = [what + ' · ' + duration(receipt.seconds) + at + missing, what + at + missing];
    if (where) forms.push('Saved ' + where + missing, ...(file && file !== where ? ['Saved ' + file] : []));
    // The folder alone, where even the file's name is too long for the line (the song's name stands elsewhere).
    if (receipt.folder) forms.push('Saved in ' + receipt.folder);
    return [...new Set(forms)];
}
/** Its longest form (the scene's line, where there is room for it). */
export function exportedWords(receipt: ExportReceipt, name: string): string { return exportedForms(receipt, name)[0]; }
let connected = false;
/** Connect the song rows' Export… (once). */
export function connectSongExport(): void {
    if (connected || !tauri) return;
    connected = true;
    registerSongExport(exportSong);
}

/** The open song's name as Library lists it ('Song' before the list is read). */
export function openSongName(songs: Songs): string {
    const all = songs.list?.songs ?? [], open = all.find(song => song.current);
    return (open && songNames(all).get(open.id)) || 'Song';
}
/** Export the open song from the menu bar (File → Export audio… ⇧⌘E, Export MIDI… ⌥⇧⌘E, Export universal folder…:
    src-tauri/src/menu.rs) or the Tracks band's Song Menu: audio in the format last exported (Library → Export picks another
    and remembers it), MIDI, or a folder of stems, through the Export window (exportRun). `say` puts a line where the eye is (the one voice) for what does not
    reach the window: why not (nothing to play, recording, the MP3 add-on missing, one export at a time). Nothing is
    said while the save sheet is open. */
export async function exportOpenSong(kind: 'audio' | 'midi' | 'stems' | 'dawproject', songs: Songs, say: (text: string, hold?: boolean) => void): Promise<void> {
    const format: ExportKind = kind === 'audio' ? lastAudioFormat() : kind;
    try { await exportRun.start({kind: format, name: openSongName(songs)}); }
    catch (error) { say(String((error as Error)?.message ?? error).replace(/^Error: /, '')); }
}

// ===== The export under way and how it ended. The Export window (src/ui/export-window.ts, its own native window:
// src-tauri/src/panels.rs, a dialog) shows it from the state lane alone (exportViewOf); the main window starts it
// (exportRun), opens the window once its file is chosen, and its voice carries it while the window is closed.
/** What the Export window shows: running (a phase, and the fraction once it renders), or how it ended. */
export type ExportState = 'running' | 'finished' | 'failed' | 'stopped';
export type ExportStep = 'preparing' | 'rendering' | 'finishing';
export interface ExportView {
    readonly state: ExportState;
    readonly kind: ExportKind;
    /** The finish it wears (absent: as is). */
    readonly finish?: ExportFinish;
    /** The song's name. */
    readonly name: string;
    /** While running: where it is. */
    readonly phase: ExportStep;
    /** While rendering (and after): how much of the song, 0–1; null before. */
    readonly fraction: number | null;
    /** Stems while rendering: the renders written of all it takes (null for one file). */
    readonly renders: ExportRenders | null;
    /** While running: when its file was chosen (ms since the epoch; null: not known). */
    readonly started: number | null;
    /** Once ended: the seconds it took. */
    readonly took: number | null;
    readonly receipt: ExportReceipt | null;
    /** A failure: its sentence, in forms (longest first). */
    readonly message: readonly string[];
    /** Its ending's id (the native side's; null while running or for the main window's own view). */
    readonly id: number | null;
}
/** An export that ends within this long of its file being chosen opens the window straight in its finished state (no
    flash of a running one). */
export const OPEN_AFTER_MS = 300;
/** The phase in words, in forms, longest first. */
export const PHASE_WORDS: Record<ExportStep, readonly string[]> = {
    preparing: ['Preparing the instruments', 'Preparing'],
    rendering: ['Rendering', 'Rendering'],
    finishing: ['Finishing the file', 'Finishing'],
};
/** The phase in words for this export, in forms, longest first: stems say which render it is on (“Rendering 3 of 7”). */
export function phaseForms(view: Pick<ExportView, 'phase' | 'renders'> & Partial<Pick<ExportView, 'kind' | 'fraction'>>): readonly string[] {
    // A video: its sound first (a tenth of the bar), then the visual, filmed.
    if (view.kind === 'video' && view.phase === 'rendering' && (view.fraction ?? 0) > FILM_SOUND_SHARE) return FILMING;
    if (view.kind === 'stems' && view.phase === 'finishing') return ['Finishing the folder', 'Finishing'];
    const r = view.renders;
    if (view.phase !== 'rendering' || !r) return PHASE_WORDS[view.phase];
    const at = Math.min(r.done + 1, r.total) + ' of ' + r.total;
    return ['Rendering ' + at, at];
}
/** A video's progress: its sound is the first tenth (note_native_audio::bounce::SOUND_SHARE), its picture the rest. */
export const FILM_SOUND_SHARE = 0.1;
const FILMING = ['Filming the visual', 'Filming'] as const;
/** A fraction as the window prints it: 42%. */
export const percent = (fraction: number | null): string => fraction == null ? '' : Math.floor(Math.max(0, Math.min(1, fraction)) * 100) + '%';
/** The running export in the voice's forms (the window closed): "Exporting “Song” as WAV · Rendering 42%", then
    shorter. */
export function runningForms(view: ExportView): string[] {
    const what = view.kind === 'midi' ? 'the MIDI of “' + view.name + '”' : view.kind === 'stems' ? 'a universal folder for “' + view.name + '”'
        : view.kind === 'dawproject' ? '“' + view.name + '” as DAWproject'
        : view.kind === 'video' ? 'the video of “' + view.name + '”' : '“' + view.name + '” as ' + formatWord(view.kind);
    const p = percent(view.phase === 'rendering' ? view.fraction : null), words = phaseForms(view);
    const step = p ? words[0] + ' ' + p : words[0], short = p || words[1];
    return [...new Set(['Exporting ' + what + ' · ' + step, 'Exporting “' + view.name + '” · ' + short, 'Exporting · ' + short])];
}
/** How it ended, in forms: where the file went (exportedForms), the failure and what to do next, or stopped. */
export function endedForms(view: ExportView): string[] {
    if (view.state === 'finished' && view.receipt) return exportedForms(view.receipt, view.name);
    if (view.state === 'stopped') return [EXPORT_STOPPED, 'Stopped'];
    return [...view.message];
}
/** A failure's sentence and what to do next. */
function failureForms(text: string): string[] {
    const first = text.split(/(?<=[.!?])\s/)[0];
    const next = /again|choose|stop|record|free|remove|connect|close/i.test(text) ? '' : ' Try exporting again.';
    return [...new Set([text + next, text, first, 'Not saved'])];
}
/** What any window shows of the export, from the state lane alone (songs.export while it runs past its save sheet,
    then songs.ended until it is dismissed): null when there is nothing to show. */
export function exportViewOf(songs: SongsState | null | undefined): ExportView | null {
    const e = songs?.export;
    if (e && e.phase !== 'choosing') return {state: 'running', kind: e.kind, ...(e.finish ? {finish: e.finish} : {}), name: e.name, phase: e.phase, fraction: e.phase === 'preparing' ? null : e.fraction,
        renders: e.renders ?? null, started: e.started ?? null, took: null, receipt: null, message: [], id: null};
    const d = songs?.ended;
    if (!d) return null;
    return {state: d.outcome, kind: d.kind, ...(d.finish ? {finish: d.finish} : {}), name: d.name, phase: 'finishing', fraction: d.outcome === 'finished' ? 1 : d.fraction, renders: null, started: null, took: d.took,
        receipt: d.receipt ?? null, message: d.outcome === 'failed' ? failureForms(d.message || 'The export did not finish.') : [], id: d.id};
}
/** The time it has taken, in seconds: running, from its file chosen; ended, what it took. */
export function exportSeconds(view: ExportView, now = Date.now()): number {
    return view.state === 'running' ? (view.started == null ? 0 : Math.max(0, now - view.started) / 1000) : view.took ?? 0;
}

type Invoke2 = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const invoke = (): Invoke2 | null => (globalThis as typeof globalThis & {__TAURI__?: {core: {invoke: Invoke2}}}).__TAURI__?.core.invoke ?? null;
/** The Export window's native calls (any window may make them). */
export const exportWindow = {
    /** Open it (the main window's: a dialog over it), or bring it back to the front. */
    open(): Promise<void> {
        const call = invoke(); if (!call) return Promise.reject(Error('Export is a desktop feature.'));
        return call<void>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request: {action: 'open', panel: 'export', title: 'Export', bounds: null, kind: 'dialog'}});
    },
    /** Close it (the Export window's own Done). */
    close(): Promise<void> {
        const call = invoke(); if (!call) return Promise.resolve();
        return call<void>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request: {action: 'close', panel: 'export', dock: false}});
    },
    /** Stop the export under way (its Stop): it ends stopped, and nothing is saved. */
    stop(): Promise<boolean> {
        const call = invoke(); if (!call) return Promise.resolve(false);
        return call<boolean>('desktop_export_cancel', {version: DESKTOP_BRIDGE_VERSION});
    },
    /** Listen…: open it, choose a feel, play, stop, close. */
    listen(request: ListenRequest): Promise<boolean> {
        const call = invoke(); if (!call) return Promise.reject(Error('Export is a desktop feature.'));
        return call<boolean>('desktop_finish_listen', {version: DESKTOP_BRIDGE_VERSION, request});
    },
    /** Dismiss how the export ended (its Done): no window shows it any more. */
    dismiss(id: number): Promise<boolean> {
        const call = invoke(); if (!call) return Promise.resolve(false);
        return call<boolean>('desktop_export_dismiss', {version: DESKTOP_BRIDGE_VERSION, id});
    },
};

interface Run { kind: ExportKind; name: string; seen: 'none' | 'choosing' | 'after'; shown: boolean; timer: number; phase: ExportStep; fraction: number | null; renders: ExportRenders | null; started: number | null }
type RunEvent = 'change' | 'ended' | 'openFailed';
const runListeners = new Set<(event: RunEvent) => void>();
/** run: this window's export under way; ended: how the last one it started ended. Who says the export while its
    window is closed is the main window's voice (ExportCarry, below), from the state lane. */
let run: Run | null = null, ended: ExportView | null = null, watching = false;
const emit = (event: RunEvent): void => { for (const fn of [...runListeners]) fn(event); };
const runningView = (r: Run): ExportView => ({state: 'running', kind: r.kind, name: r.name, phase: r.phase, fraction: r.fraction, renders: r.renders, started: r.started, took: null, receipt: null, message: [], id: null});
/** Open the Export window for the run (once its file is chosen); a window that cannot open leaves the voice to say it. */
function show(r: Run): void {
    if (r.shown) return;
    r.shown = true;
    void exportWindow.open().catch(error => {
        console.warn('The Export window did not open.', error);
        emit('openFailed');
    });
}
/** The state lane's export (songs.export): its phase and fraction reach the running view; its file chosen, the window
    opens OPEN_AFTER_MS later if it is still running. */
function follow(): void {
    const r = run; if (!r) return;
    const e = snapshot.songs?.export;
    if (!e) { emit('change'); return; }
    if (e.phase === 'choosing') { if (r.seen === 'none') r.seen = 'choosing'; return; }
    const fraction = e.fraction == null ? r.fraction : Math.max(r.fraction ?? 0, e.fraction);
    if (r.seen !== 'after') { r.seen = 'after'; r.started = e.started ?? Date.now(); r.timer = window.setTimeout(() => { if (run === r) show(r); }, OPEN_AFTER_MS); }
    if (e.phase !== r.phase || fraction !== r.fraction) { r.phase = e.phase; r.fraction = fraction; }
    r.renders = e.renders ?? null;
    emit('change');
}
/** The range an audio or video export of the open song is asked for: its beats, undefined (the whole song) or null
    (cancelled, or another choice is already open). */
async function askedRange(o: ExportOptions): Promise<[number, number] | undefined | null> {
    const loop = snapshot.audio?.loop;
    if (o.id || !loop?.state.playable || !(loop.state.beats > 0) || ['recording', 'overdubbing'].includes(loop.state.state)) return undefined;
    const {chooseExportRange} = await import('../ui/export-range.js');
    if (document.querySelector('dialog.export-range') || exportRun.busy) return null;
    return chooseExportRange(loop, kindWord(o.kind));
}
/** The main window's export: one at a time. It starts it, opens the Export window once its file is chosen, and tells
    its voice what to carry while that window is closed (connectExportVoice). */
export const exportRun = {
    /** The export under way, past its save sheet (null: none). */
    get running(): ExportView | null { return run && run.seen === 'after' ? runningView(run) : null; },
    /** How the last export this window started ended (null: none yet, or it was cancelled or refused). */
    get ended(): ExportView | null { return ended; },
    /** An export is under way (from this window, or the native side's flag). */
    get busy(): boolean { return !!run || !!snapshot.songs?.exporting; },
    /** change: it moved; ended: it ended (its file was chosen); openFailed: its Export window could not open. */
    onChange(fn: (event: RunEvent) => void): () => void { runListeners.add(fn); return () => { runListeners.delete(fn); }; },
    /** Listen… before an audio export: the range asked as an export asks it, then the Export window opens with the
        finishes to hear (its Export key writes the file). Nothing is written here. */
    async listen(o: ExportOptions & {name: string}): Promise<void> {
        if (exportRun.busy) throw Error('One export at a time: this one is still going.');
        const range = await askedRange(o);
        if (range === null) return;
        if (range) o = {...o, range};
        // The window starts on the feel last chosen, As is said outright.
        await exportWindow.listen({action: 'open', request: {...requestFor(o), finish: o.finish ?? lastFinish()}});
        await exportWindow.open().catch(async error => { await exportWindow.listen({action: 'close'}); throw error; });
    },
    /** Export a song. Resolves once it has ended however it ended (the Export window shows that); rejects only with a
        refusal before its file was chosen (one at a time, recording, nothing to play, the MP3 add-on), for the caller
        to say. A cancelled save sheet resolves with nothing said. A second export asked for while one runs is refused
        and brings the Export window back (once its file is chosen). */
    async start(o: ExportOptions & {name: string}, askRange = true): Promise<void> {
        if (exportRun.busy) {
            if (run?.seen === 'after' || (snapshot.songs?.export && snapshot.songs.export.phase !== 'choosing')) {
                if (run) run.shown = true;
                void exportWindow.open().catch(() => { emit('openFailed'); });
                emit('change');
            }
            throw Error('One export at a time: this one is still going.');
        }
        // A video films the visual on screen: one that cannot be filmed says so before the save sheet.
        if (o.kind === 'video') {
            const why = filmStage() ? filmStage()!.visual().why : 'Films are made in the main window.';
            if (why) throw Error(why);
        }
        if (askRange && takesFinish(o.kind)) {
            const range = await askedRange(o);
            if (range === null) return;
            if (range) o = {...o, range};
        }
        if (!watching) { watching = true; subscribe(follow); }
        const r: Run = {kind: o.kind, name: o.name, seen: 'none', shown: false, timer: 0, phase: 'preparing', fraction: null, renders: null, started: null};
        run = r; ended = null;
        let receipt: ExportReceipt | null = null, failure: unknown = null;
        // A video's picture is this page's to make, once its sound is bounced (src/desktop/film.ts).
        let over = false;
        const filming = o.kind === 'video' ? followFilm(() => !over) : null;
        try { receipt = await exportSong(o); } catch (error) { failure = error; }
        // The film winds down (the live visual comes back) before the export is over here.
        over = true;
        await filming;
        follow();   // the last word the state lane had
        clearTimeout(r.timer);
        const took = r.started == null ? 0 : (Date.now() - r.started) / 1000;
        const base = {kind: r.kind, name: r.name, phase: r.phase, fraction: r.fraction, renders: null, started: null, took, receipt: null, message: [] as string[], id: null};
        const text = failure == null ? '' : String((failure as Error)?.message ?? failure).replace(/^Error: /, '');
        const shownBefore = r.shown;
        run = null;
        if (receipt) ended = {...base, state: 'finished', fraction: 1, receipt};
        else if (failure != null && text === EXPORT_STOPPED) ended = {...base, state: 'stopped'};
        else if (failure != null && r.seen !== 'none') ended = {...base, state: 'failed', message: failureForms(text)};
        else if (failure != null) { emit('change'); throw failure; }
        else { emit('change'); return; }   // the save sheet was cancelled: nothing to show, nothing said
        // Ended before the window opened (a MIDI file, within OPEN_AFTER_MS): it opens now, straight in how it ended.
        if (!shownBefore) show(r);
        emit('ended');
    },
};

/** The main window's voice for an export, whichever window started it (the main window or a popped-out Library), from
    the state lane alone (songs.export, songs.ended, songs.exportWindow): unknown before the first songs state; idle,
    with the last ending handled (and whether it was said); running, with what this page knows of its Export window:
    not seen yet, seen open (closed since: the voice carries the export), or unable to open (this window's own exports
    only: the window that asked hears that). stepExportCarry is its one transition. */
export type ExportCarry =
    | {readonly kind: 'unknown'}
    | {readonly kind: 'idle'; readonly ended: number | null; readonly said: boolean}
    | {readonly kind: 'running'; readonly started: number; readonly window: 'unseen' | 'seen' | 'failed'; readonly ended: number | null};
/** What the voice does: hold a line (the export carried), say how it ended (once), or let go of what it held. */
export type ExportVoiceLine = {kind: 'hold'; text: string} | {kind: 'say'; text: string; alert: boolean} | {kind: 'release'};
export function stepExportCarry(carry: ExportCarry, songs: SongsState | null | undefined, event: 'state' | 'openFailed' = 'state'): {carry: ExportCarry; line: ExportVoiceLine | null} {
    if (!songs) return {carry, line: null};
    const e = songs.export, d = songs.ended ?? null, open = songs.exportWindow;
    // The first state: an ending already there is history, never said again.
    let c: ExportCarry = carry.kind === 'unknown' ? {kind: 'idle', ended: d?.id ?? null, said: true} : carry;
    const endLine = (): ExportVoiceLine => { const v = exportViewOf(songs)!; return {kind: 'say', text: formsText(...endedForms(v)), alert: v.state === 'failed'}; };
    if (event === 'openFailed') {
        if (c.kind === 'running') c = {...c, window: 'failed'};
        // Ended before its window opened, and then the window could not open: the voice says how it ended.
        else if (c.kind === 'idle' && !c.said && d && d.id === c.ended) return {carry: {...c, said: true}, line: endLine()};
    }
    if (e && e.phase !== 'choosing' && e.started != null) {
        if (c.kind !== 'running' || c.started !== e.started) c = {kind: 'running', started: e.started, window: open ? 'seen' : 'unseen', ended: c.ended};
        else if (open && c.window !== 'seen') c = {...c, window: 'seen'};
        const carried = c.window === 'failed' || (c.window === 'seen' && !open);
        return {carry: c, line: carried ? {kind: 'hold', text: formsText(...runningForms(exportViewOf(songs)!))} : {kind: 'release'}};
    }
    if (c.kind === 'running') {
        const carried = c.window === 'failed' || (c.window === 'seen' && !open);
        // How it ended (published with its end): said once, by the voice that carried it.
        if (d && d.id !== c.ended) return {carry: {kind: 'idle', ended: d.id, said: carried}, line: carried ? endLine() : {kind: 'release'}};
        return {carry: {kind: 'idle', ended: c.ended, said: true}, line: {kind: 'release'}};
    }
    // A newer ending seen while idle (its run began and ended between two polls): its window speaks for it.
    if (d && d.id !== c.ended) c = {kind: 'idle', ended: d.id, said: false};
    return {carry: c, line: {kind: 'release'}};
}
let exportCarry: ExportCarry = {kind: 'unknown'};
/** Where the main window's export voice stands (tests, an assistant reading the page). */
export function exportCarryOf(): ExportCarry { return exportCarry; }
/** The main window's one voice for the export: while the Export window is open it says nothing of it; once it has
    closed (or could not open) the voice carries the export itself (the phase and the

    percent in forms, held), then says how it ended, once. Nothing is said while the save sheet is open, nor before the
    window was first seen. */
export function connectExportVoice(say: (text: string, hold?: boolean, alert?: boolean) => void): void {
    let voiced = '';
    function voice(event: 'state' | 'openFailed'): void {
        const r = stepExportCarry(exportCarry, snapshot.songs, event);
        exportCarry = r.carry;
        const line = r.line; if (!line) return;
        if (line.kind === 'hold') { if (line.text !== voiced) { voiced = line.text; say(line.text, true); } return; }
        if (line.kind === 'say') { voiced = ''; say(line.text, false, line.alert); return; }
        // The window speaks for it (open again), or nothing runs: the voice lets go of what it held.
        if (voiced) { voiced = ''; say(''); }
    }
    exportRun.onChange(event => { if (event === 'openFailed') voice('openFailed'); });
    subscribe(() => voice('state'));
}

// QA only (the page under test: ?test, src-tauri's QA launches): a video export by name, without the options Menu
// (tests/desktop/film-workflow.js films each visual under its own name).
if (tauri && new URLSearchParams(globalThis.location?.search || '').has('test'))
    (globalThis as {__noteFilmExport?: unknown}).__noteFilmExport = (o: ExportOptions & {name: string}) => exportRun.start(o, false);
