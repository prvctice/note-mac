// IPC, bounded receipts and native snapshots. This module schedules no audio.
import {DEFAULT_METRONOME_VOLUME} from '../audio/click.js';
import { statusLine, PRIORITY } from '../ui/message-line.js';
import { toast } from '../ui/notify.js';
import type { MenuEdits } from '../ui/edit-menu.js';
import { DESKTOP_BRIDGE_VERSION, ENGINE_TRACK_COUNT } from './protocol.js';
import type { DesktopSnapshot, DesktopCommand, AudioView } from './protocol.js';
import { pictureQuality } from '../core/scene-quality.js';
import { createPlayhead } from './playhead.js';
import type {RecallAction, RecallView, Events, StateDelta, Meters, LoopData, TransportState} from '../platform/protocol.generated.js';
import type {TimelineAction, EditReceipt, LoopCapture, MusicCapture, LoopLoadGuard, LoopLoadReceipt} from '../platform/protocol.generated.js';
import type {OutputState, AudioPeaks, SoundAction, SoundDescription, SessionPhase} from '../platform/protocol.generated.js';
import type {DrumEdit, DrumReceipt, DrumSampleAction, DrumSampleReceipt, RackAction, RackState} from '../platform/protocol.generated.js';
type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
type HostCore = {invoke: Invoke; waitForEvents?: (maxWaitMs: number) => Promise<void>};
const hosts = globalThis as typeof globalThis & {
    __TAURI__?: {
        core: HostCore;
    };
    /** The in-page web host (src/web/host-hook.js, docs/web/WEB-HOST.md): the same seam in a browser. */
    __NOTE_WEB_HOST__?: {
        core: HostCore;
        capabilities?: Record<string, boolean>;
        performanceReport?: () => string;
    };
};
const platform = hosts.__TAURI__ ?? hosts.__NOTE_WEB_HOST__;
/** The interface runs on a native side: the app's (Tauri) or the web host's in a browser. What each host can do is its
    capabilities (capabilities.ts), never a check of which host it is. */
export const desktop = !!platform;
/** The web host's own capabilities (null in the app). */
export const webPerformanceReport = hosts.__TAURI__ ? undefined : hosts.__NOTE_WEB_HOST__?.performanceReport;
export const hostCapabilities: Record<string, boolean> | null = hosts.__TAURI__ ? null : hosts.__NOTE_WEB_HOST__?.capabilities ?? null;
/* No web-view context menu in the app (Reload, Inspect, Back…), in any of its windows (every one loads this module):
   a right-click shows the app's own kit Menu where something can be acted on, otherwise nothing (the kit
   Menu is every menu; no native pop-ups). The app's own handlers run first and open their Menu; this only stops the
   web view's. Text fields included: the app has no editing Menu of its own (⌘C, ⌘V, ⌘X and ⌘A still work). */
if (desktop && typeof addEventListener === 'function') addEventListener('contextmenu', event => event.preventDefault());
/** A floating panel's window (panel.html?panel=<id>, src/panel-app.ts), not the main one: the main window owns the close
    handshake (it answers the close request once its own commands have drained), so this one never acknowledges it. */
export const panelWindow = typeof location !== 'undefined' && new URLSearchParams(location.search).has('panel');
const listeners = new Set<(s: DesktopSnapshot) => void>(), eventListeners = new Set<(s: DesktopSnapshot) => void>();
export let snapshot: DesktopSnapshot = {
    version: DESKTOP_BRIDGE_VERSION, phase: 'starting', ready: false, done: false, error: null, monitor: false, hardMuted: false, midiOutEnabled: false, linkAudioEnabled: false, sync: 'stale',
    configuration: {tracks: ENGINE_TRACK_COUNT, mixerStrips: Array.from({length: ENGINE_TRACK_COUNT + 1}, (_, i) => i === ENGINE_TRACK_COUNT ? 'master' : `track${i}`), masterStrip: ENGINE_TRACK_COUNT},
    storage: {label: 'Connecting', error: null, notice: null, loading: true, pending: false, needsDecision: false, canRetry: false}, audio: null, events: [],
    midi:{enabled:false,inputs:[],current:0,off:[],on:[],waiting:[],daw:null,devices:[],configuration:{root:0,scale:0,inKey:false,channel:null},status:'Your MIDI keyboard plays the selected instrument.',held:[],pedalled:[],sustain:false,wheel:0,modulation:0,messages:0,overflows:0,error:null},output:null,audioTracks:null,soundFields:null,library:null,
    receipts: {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null}
};
export let chain = Promise.resolve(), opened = false;
const MAX_PENDING_COMMANDS = 128;
let pendingCommands = 0;
/** The bridge itself failed (the native side speaks another version): the one fact only this page can know. */
let bridgeFailed = false;
/** The pending close's token, which the page acknowledges once its commands have drained. */
let closeRequest: number | null = null;
let bodyInertBeforeClose: boolean | undefined;
const errors: string[] = [], timings: number[] = [];
export const noteReceipts: number[] = [];
/** A notice on the status line: it passes (ui/message-line.ts), giving the line back to what it showed. */
export function desktopStatus(text: string): void {
    statusLine().say(text, 6000, false, PRIORITY.notice);
}
/** An error: it shows over notices for longer, then passes too, instead of staying until another line is written. */
export function fail(error: unknown): void {
    const text = String(error);
    errors.push(text);
    if (errors.length > 32)
        errors.shift();
    // The line says the message itself, not "Error: …" (as export.ts and song-files.ts say theirs).
    statusLine().say(String((error as Error)?.message ?? error).replace(/^Error: /, ''), 12000, false, PRIORITY.error);
}
type PendingCommand = {
    message: DesktopCommand;
    key?: string;
    /** A live note's or pad hit's input event (performance.now clock): its age goes with it when it leaves (`age`). */
    input?: number;
    promise: Promise<unknown>;
    resolve(value: unknown): void;
    reject(error: unknown): void;
};
/** A FIFO with one command in flight. Notes, edits and controls share the input lane; sound-field actions (whose
    replies describe a whole chain and can take a while) have their own, so a drag on a field never holds a note back.
    Each lane keeps its own order and coalescing; save and close wait for both (`chain`). */
interface Lane { queue: PendingCommand[]; coalescing: Map<string, PendingCommand>; sending: boolean; flying: PendingCommand | null }
const lane = (): Lane => ({queue: [], coalescing: new Map(), sending: false, flying: null});
/** Live playing (keys, pointer, pedal, pads) has its own lane (perf-1 F5): a note never waits on the reply of an unrelated
    command (a drum edit, a mixer drag, a sound change), and the notes keep their own order. */
const inputLane = lane(), soundLane = lane(), noteLane = lane();
const LIVE = new Set<DesktopCommand['type']>(['on', 'off', 'release', 'drag', 'bend', 'drumHit', 'drumFill', 'chordPlate']);
/** Commands a note may pass on the input lane: a coalescing move (a slider, a drag) or an edit that does not change what
    a key plays. Anything else (a transport command, an instrument choice, a track change) still goes before the notes
    played after it: the note then waits behind it on the input lane, as before. */
const PASSABLE = new Set<DesktopCommand['type']>(['drum', 'drumSample', 'audioPeaks', 'renameTrack', 'edit', 'metering', 'spectrum']);
const passable = (e: PendingCommand): boolean => !!e.key || PASSABLE.has(e.message.type);
const CHANGES = new Set<DesktopCommand['type']>(['edit', 'loop', 'tempo', 'drum', 'drumSample', 'renameTrack', 'trackInstrument']);
/** The engine publishes at 60 a second: what a command did is readable this long (ms) after its reply. */
const PUBLISHED_MS = 20;
/** A command ordered against live playing: a note itself, or a command a note may not pass. */
const ordered = (e: PendingCommand): boolean => LIVE.has(e.message.type) || !passable(e);
function laneOf(message: DesktopCommand): Lane {
    if (message.type === 'soundFields')
        return soundLane;
    if (!LIVE.has(message.type))
        return inputLane;
    // A note takes its own lane unless the input lane holds a note or a command it may not pass: then it waits behind
    // it there, and that command waits for the notes sent before it (drainCommands), so nothing overtakes either way.
    return (!inputLane.flying || !ordered(inputLane.flying)) && !inputLane.queue.some(ordered) ? noteLane : inputLane;
}
/** Resolved once the note lane has nothing queued or in flight. */
const noteLaneWaiters: Array<() => void> = [];
function noteLaneIdle(): Promise<void> | null {
    return noteLane.sending || noteLane.queue.length > 0 ? new Promise(resolve => { noteLaneWaiters.push(resolve); }) : null;
}
/** Played inputs that carry their age (`age`, protocol 42 for pads): the engine records them where they were played. */
const AGED = new Set<DesktopCommand['type']>(['on', 'off', 'drumHit']);
/** The time of the input event being handled (a key, a pointer, a MIDI message), on the performance.now clock: the
    event's own timeStamp while it is dispatched, else now. */
function inputTime(): number {
    const now = performance.now(), event = (globalThis as {event?: {timeStamp?: number}}).event, t = event?.timeStamp;
    return typeof t === 'number' && t > 0 && t <= now && now - t < 1000 ? t : now;
}
let coalescedCommands = 0;
function coalescingKey(message: DesktopCommand): string | undefined {
    switch (message.type) {
        case 'drag': return `drag:${message.voice}:${message.midi}`;
        case 'mixer': return `mixer:${message.strip}:${message.key}`;
        case 'sound':
        case 'organ':
        case 'tempo':
        case 'countIn':
        case 'clickVolume':
        case 'bend':
        case 'monitor':
        case 'metering': case 'spectrum': return message.type;
        case 'audioOffset': return message.type;
        case 'midiModulation': case 'midiDisplay': case 'midiVelocity': case 'midiConfigure': case 'chords': return message.type;
        // A drag on a sound field or a knob: the latest position wins.
        case 'soundFields': {
            const a = message.action;
            return a.kind === 'axes' ? `sound:axes:${a.track}:${a.field}` : a.kind === 'set' ? `sound:set:${a.track}:${a.id}` : undefined;
        }
        default: return undefined;
    }
}
async function drainCommands(lane: Lane): Promise<void> {
    if (lane.sending || !platform)
        return;
    lane.sending = true;
    try {
        for (let entry; (entry = lane.queue.shift());) {
            if (entry.key && lane.coalescing.get(entry.key) === entry)
                lane.coalescing.delete(entry.key);
            try {
                if (bridgeFailed)
                    throw Error('Native audio has stopped. Reload NOTE to reconnect.');
                lane.flying = entry;
                // A note or a command a note may not pass, on the input lane, leaves only once the notes sent before it
                // have been taken: a note never overtakes it, and it never overtakes a note.
                for (let idle; lane === inputLane && ordered(entry) && (idle = noteLaneIdle());)
                    await idle;
                // A live note or pad hit says how long ago it was played: the engine records it there (session.rs).
                const message = entry.input === undefined ? entry.message
                    : {...entry.message, age: Math.max(0, Math.min(1000, performance.now() - entry.input))} as DesktopCommand;
                const value = await platform.core.invoke<unknown>('desktop_command', { version: DESKTOP_BRIDGE_VERSION, message });
                entry.resolve(value);
                // What changes the song or the transport is shown at once, not at the next poll.
                if (CHANGES.has(message.type)) void desktopStateNow(PUBLISHED_MS);
            }
            catch (error) {
                entry.reject(error);
            }
            finally {
                lane.flying = null;
                pendingCommands--;
            }
        }
    }
    finally {
        lane.sending = false;
        if (lane === noteLane)
            for (const resolve of noteLaneWaiters.splice(0)) resolve();
    }
}
function request<T>(message: DesktopCommand): Promise<T> {
    if (!platform)
        return Promise.reject(Error('Native platform unavailable'));
    const phase = desktopPhase(), release = message.type === 'off' || message.type === 'release' || message.type === 'auditionOff';
    if (phase === 'failed' || phase === 'closed')
        return Promise.reject(Error('Native audio has stopped. Reload NOTE to reconnect.'));
    if (phase === 'closing' && !release)
        return Promise.reject(Error('NOTE is preparing to close. Keep the window open to continue editing.'));
    const lane = laneOf(message), key = coalescingKey(message), previous = key && lane.coalescing.get(key);
    if (previous) {
        previous.message = message;
        coalescedCommands++;
        return previous.promise as Promise<T>;
    }
    // Musical edges/selection are ordering barriers. A later slider/drag must
    // never replace a command on the other side of a note or track change.
    if (!key)
        lane.coalescing.clear();
    // A full backlog is a busy moment, never the end of the session: a note-off releases every held note through
    // the independent lane, and anything else is refused with a reason (the next gesture carries the current value).
    if (pendingCommands >= MAX_PENDING_COMMANDS) {
        if (release) { desktopRelease(); return Promise.resolve(undefined as T); }
        return Promise.reject(Error('NOTE is busy for a moment; that change was skipped. Try again.'));
    }
    let resolve!: (value: unknown) => void, reject!: (error: unknown) => void;
    const promise = new Promise<unknown>((yes, no) => { resolve = yes; reject = no; });
    const entry: PendingCommand = { message, key, promise, resolve, reject, input: AGED.has(message.type) ? inputTime() : undefined };
    lane.queue.push(entry);
    if (key)
        lane.coalescing.set(key, entry);
    pendingCommands++;
    // The fence for save and close: every command so far, on either lane.
    const settled = promise.then(() => {}, fail);
    chain = Promise.all([chain, settled]).then(() => {});
    queueMicrotask(() => { void drainCommands(lane); });
    return promise as Promise<T>;
}
export function desktopSend(message: DesktopCommand): Promise<void> { return request<void>(message); }
/** A sound-field action on the sound lane (never ahead of or behind a note); its reply describes the addressed chain
    afterwards. A drag's moves coalesce (the latest wins and every waiting caller gets its reply). */
export function desktopSound(action: SoundAction): Promise<SoundDescription> { return request<SoundDescription>({type: 'soundFields', action}); }
/** A drum machine edit, in the input FIFO: the receipt names the slot it wrote (null: nothing changed) and the loop
    revision whose `drums` state shows it. Edits sharing a `gesture` id in a row are one undo step. */
export function desktopDrum(edit: DrumEdit, gesture?: number | null): Promise<DrumReceipt> { return request<DrumReceipt>({type: 'drum', edit, gesture: gesture ?? null}); }
/** A drum sampler action (a pad's sound, a kit saved, loaded, renamed or deleted): the receipt names the loop revision
    that shows it and the kit saved or renamed. A refused file comes back as the sampler's notice, not as an error. */
export function desktopDrumSample(action: DrumSampleAction): Promise<DrumSampleReceipt> { return request<DrumSampleReceipt>({type: 'drumSample', action}); }
/** A Mixer rack edit (docs/mixer-rack/PROTOCOL.md): the reply is every strip's rack afterwards (the state lane brings the
    same as `racks`). A knob's drag sends its moves with one `gesture` (one undo step); a fresh one per drag. */
export function desktopRack(action: RackAction, gesture?: number | null): Promise<RackState> { return request<RackState>({type: 'rack', action, gesture: gesture ?? null}); }

// ===== Files dragged from Finder (src-tauri/src/drop.rs). The native side hands each phase of a drag over this window to
// NoteDesktop.fileDrag ({phase: enter | over | leave | drop, x, y in this page's px, names, count; alt: ⌥ is held; on a
// drop the voice it went on, or null; refused: a drop the engine could not take, said here}); a listener names the drum row under the pointer with dropTarget, or the place on
// the Tracks lanes with dropLane (null: neither), and the native side routes the drop by it. Only names cross: the path
// goes from the native side to the engine.
export interface FileDrag { phase: 'enter' | 'over' | 'leave' | 'drop'; x: number | null; y: number | null; names: string[]; count: number; voice: number | null; alt: boolean }
/** A place on the Tracks lanes: the lane (null: the first empty track) and the song beat. */
export interface DropLane { lane: number | null; at: number }
const dragHandlers = new Set<(e: FileDrag) => void>();
let lastDrag: FileDrag | null = null;
/** Hear files dragged over this window. */
export function onFileDrag(fn: (e: FileDrag) => void): () => void { dragHandlers.add(fn); return () => { dragHandlers.delete(fn); }; }
function fileDrag(value: unknown): void {
    const v = (value && typeof value === 'object' ? value : {}) as Partial<FileDrag>;
    if ((v as {phase?: string}).phase === 'refused') {
        // The native side could not hand the drop to the engine: nothing was taken.
        fileDrag({phase: 'leave'});
        const name = Array.isArray(v.names) && v.count === 1 ? String(v.names[0]) : '';
        toast(name ? `NOTE couldn\u2019t take \u201c${name}\u201d just now. Drop it again.` : 'NOTE couldn\u2019t take those files just now. Drop them again.', {key: 'file-drop', ms: 8000});
        return;
    }
    const phase = v.phase === 'enter' || v.phase === 'over' || v.phase === 'leave' || v.phase === 'drop' ? v.phase : null;
    if (!phase) return;
    const num = (n: unknown) => typeof n === 'number' && Number.isFinite(n) ? n : null;
    // Over carries no names: the drag's own (from its enter).
    const names = Array.isArray(v.names) ? v.names.filter((n): n is string => typeof n === 'string').slice(0, 32) : [];
    const e: FileDrag = {phase, x: num(v.x), y: num(v.y), names: names.length ? names : lastDrag?.names ?? [], count: num(v.count) ?? lastDrag?.count ?? 0,
        voice: Number.isInteger(v.voice) ? v.voice as number : null, alt: v.alt === true};
    // A drag begins with nothing named on the native side.
    if (phase === 'enter') named = {voice: null, lane: null};
    lastDrag = phase === 'leave' || phase === 'drop' ? null : e;
    for (const fn of [...dragHandlers]) { try { fn(e); } catch (error) { fail(error); } }
}
let named: {voice: number | null; lane: DropLane | null} = {voice: null, lane: null};
function nameTarget(next: typeof named): void {
    if (next.voice === named.voice && next.lane?.lane === named.lane?.lane && next.lane?.at === named.lane?.at && !next.lane === !named.lane) return;
    named = next;
    void platform?.core.invoke('desktop_drop_target', {version: DESKTOP_BRIDGE_VERSION, ...next}).catch(fail);
}
/** The drum row under the dragged files (null: none), told to the native side when it changes. */
export function dropTarget(voice: number | null): void { nameTarget({voice, lane: named.lane}); }
/** The place on the Tracks lanes under the dragged files (null: not over them). */
export function dropLane(lane: DropLane | null): void { nameTarget({voice: named.voice, lane}); }
/** "Import audio file…": the system's chooser; what is chosen comes onto this place. The paths stay native. */
export function importAudioFiles(target: DropLane): Promise<void> {
    return platform ? platform.core.invoke<void>('desktop_import_audio', {version: DESKTOP_BRIDGE_VERSION, target}) : Promise.resolve();
}
/** "Load a sound…": the system's chooser with the pad's file types; the chosen file's path, or null. */
export function pickDrumSound(): Promise<string | null> {
    return platform ? platform.core.invoke<string | null>('desktop_pick_drum_sound', {version: DESKTOP_BRIDGE_VERSION}) : Promise.resolve(null);
}
/** Edits share the input FIFO, so an immediate Undo follows their receipt. */
export function desktopEdit(action: TimelineAction, revision: number): Promise<EditReceipt> { return request<EditReceipt>({type:'edit',action,revision}); }
/** Ordered read: earlier edits complete first, and later gestures cannot coalesce across it. */
export function desktopCaptureLoop(): Promise<LoopCapture> { return request<LoopCapture>({type:'captureLoop'}); }
/** One ordered native musical read; presentation fields are composed separately. */
export function desktopCaptureMusic(): Promise<MusicCapture> { return request<MusicCapture>({type:'captureMusic'}); }
/** Why the session cannot do what `allowed` asks for now, or nothing. Every call that bypasses the gesture FIFO
    checks it (before and after waiting for the fence), so the close freeze covers them too. */
function refusal(allowed: (phase: SessionPhase) => boolean): Error | undefined {
    if (!platform) return Error('Native platform unavailable');
    const phase = desktopPhase();
    if (allowed(phase)) return undefined;
    return Error(phase === 'closing' ? 'NOTE is preparing to close. Keep the window open to continue editing.'
        : phase === 'starting' ? 'Your session is still loading. Try again in a moment.'
        : phase === 'degraded' ? 'Audio output is unavailable. Choose an output in Audio & MIDI before playing.'
        : 'Native audio has stopped. Reload NOTE to reconnect.');
}
async function admitted(allowed: (phase: SessionPhase) => boolean, fence = true): Promise<void> {
    let error = refusal(allowed);
    if (error) throw error;
    if (fence) { await chain; error = refusal(allowed); if (error) throw error; }
}
/** Hardware preparation never holds a gesture backlog slot or stalls notes. */
export async function desktopChooseOutput(x:number,y:number):Promise<void> {
    await admitted(canOpenDevice);
    await platform!.core.invoke('desktop_command',{version:DESKTOP_BRIDGE_VERSION,message:{type:'chooseOutput',x,y}});
}
export async function desktopTestOutput():Promise<void> {
    await admitted(canOpenDevice);
    await platform!.core.invoke('desktop_command',{version:DESKTOP_BRIDGE_VERSION,message:{type:'testOutput'}});
}
export async function desktopSelectOutput(deviceId:string|null):Promise<OutputState> {
    await admitted(canOpenDevice);
    return platform!.core.invoke<OutputState>('desktop_command',{version:DESKTOP_BRIDGE_VERSION,message:{type:'selectOutput',deviceId}});
}
/** Settings → Audio → Buffer: the step (128, 256, 512 or 1024; its size at 48 kHz). The output reopens with it, as a
    device change does; the answer is the output it opened (`bufferFrames`: the size in use). */
export async function desktopSetBuffer(step:number):Promise<OutputState> {
    await admitted(canOpenDevice);
    return platform!.core.invoke<OutputState>('desktop_command',{version:DESKTOP_BRIDGE_VERSION,message:{type:'outputBuffer',step}});
}
/** Opening is ordered with the player's notes. A save dialog can stay open
    for minutes, so give it its own call after the earlier requests drain. */
export async function desktopRecall(action: RecallAction): Promise<RecallView | null> {
    const message: DesktopCommand = {type: 'recall', action};
    if (action.kind !== 'midi') return request<RecallView | null>(message);
    await admitted(isOpen);
    return platform!.core.invoke<null>('desktop_command', {version: DESKTOP_BRIDGE_VERSION, message});
}
/** The website downloads just the reviewed phrase, even when no track is free. */
export async function webRecallMidi(token: number): Promise<Uint8Array> {
    const out = await request<{bytes: number[]}>({type: 'recall', action: {kind: 'midi', token}});
    return Uint8Array.from(out.bytes);
}
/** A take's mono overview (its CommandReply). A read: it takes no gesture backlog slot, so a
 * recording's live refreshes never delay notes queued behind it. */
export async function desktopAudioPeaks(id:string):Promise<AudioPeaks> {
    await admitted(isOpen, false);
    const reply=await platform!.core.invoke<AudioPeaks>('desktop_command',{version:DESKTOP_BRIDGE_VERSION,message:{type:'audioPeaks',id}});
    if(!reply||reply.id!==id)throw Error('The native engine returned unrelated audio peaks.');
    return reply;
}
let activeLoad: {cancel(): void} | undefined;
/** Preparation is independent of the gesture FIFO: later edits can invalidate
 * its guards, and cancellation/close cannot wait behind its completion. */
export async function desktopLoadLoop(document: unknown, tempo: number, guard: LoopLoadGuard, signal?: AbortSignal): Promise<LoopLoadReceipt> {
    if (!platform) throw Error('Native platform unavailable');
    activeLoad?.cancel();
    const requestId = crypto.randomUUID();
    let cancelled = false;
    const operation = {cancel() {
        if (cancelled) return;
        cancelled = true;
        void platform!.core.invoke('desktop_cancel_loop_load', {version: DESKTOP_BRIDGE_VERSION, requestId}).catch(fail);
    }};
    activeLoad = operation;
    signal?.addEventListener('abort', operation.cancel, {once:true});
    try {
        await chain;
        if (cancelled || signal?.aborted) throw new DOMException('Arrangement loading was canceled.', 'AbortError');
        if (!desktopCanPlay()) throw Error('The native session is not ready to open an arrangement.');
        const receipt = await platform.core.invoke<LoopLoadReceipt>('desktop_command', {version: DESKTOP_BRIDGE_VERSION,
            message: {type:'loadLoop', requestId, document, tempo, guard}});
        if (receipt.requestId !== requestId) throw Error('The native load returned an unrelated receipt. Check the arrangement.');
        return receipt;
    } finally {
        signal?.removeEventListener('abort', operation.cancel);
        if (activeLoad === operation) activeLoad = undefined;
    }
}
function cancelActiveLoad(): void { activeLoad?.cancel(); }
function leavePage(): void { desktopRelease();cancelActiveLoad(); }
/** Export MIDI… on the web host (docs/web/WEB-EXPORT.md): the open song as a Standard MIDI File, made by the desktop's
    rules in the page's song control after every command so far; its file name (`<song>.mid`) and bytes. Refused, in the
    desktop's words, while recording or with nothing to play. The app's export is `desktop_export` (export.ts). */
export async function webExportMidi(name: string): Promise<{file: string; bytes: Uint8Array}> {
    if (!platform) throw Error('Native platform unavailable');
    await chain;
    const out = await platform.core.invoke<{file: string; bytes: number[]}>('web_export_midi', {name});
    return {file: out.file, bytes: Uint8Array.from(out.bytes)};
}
export interface WebSongFileStatus {dirty: boolean; title: string | null}
export interface WebSongFileBridge {
    status(): Promise<WebSongFileStatus>;
    open(bytes: Uint8Array): Promise<{title: string; notice: string | null}>;
    save(): Promise<{file: string; bytes: Uint8Array; token: unknown}>;
    saved(token: unknown): Promise<unknown>;
}
async function webSongFileCall<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    if (!platform) throw Error('The song host is unavailable.');
    await chain;
    return platform.core.invoke<T>(command, args);
}
export const webSongFileBridge: WebSongFileBridge = {
    status: () => webSongFileCall('web_song_file_status'),
    open: bytes => webSongFileCall('web_open_song_file', {bytes}),
    save: () => webSongFileCall('web_save_song_file'),
    saved: token => webSongFileCall('web_song_file_saved', {token}),
};
/** Independent lifecycle release; never waits behind gesture commands. */
export function desktopRelease(): void {
    if (platform)
        void platform.core.invoke('desktop_release').catch(fail);
}
/** Command admission is not a disk receipt. The native barrier follows it. */
export async function desktopSave(): Promise<void> {
    await chain;
    if (!platform) throw Error('Native platform unavailable');
    await platform.core.invoke<void>('desktop_save');
}
export function desktopEnsure(): void {
    if (!opened) {
        opened = true;
        void desktopSend({ type: 'ensure' }).catch(() => { opened = false; });
    }
}
// The preferences projection (instruments.ts): the engine's musical preferences written into the page's settings (a
// cache of them). Nothing is sent to the engine while it runs, nor before the first one (the engine's saved values are
// not in yet); what the page last sent is confirmed to be what the engine published (onPreferencesProjected), so a
// projected value is never echoed back.
let projectingPreferences = false, preferencesProjected = false;
const projectedListeners = new Set<() => void>();
export function canWritePreferences(): boolean { return preferencesProjected && !projectingPreferences; }
export function preferencesReady(): boolean { return preferencesProjected; }
export function onPreferencesProjected(fn: () => void): void { projectedListeners.add(fn); }
/** project: write the engine's values; then the listeners confirm them; then replay (the first projection only: the
    player's changes made before it, kept over the engine's values and sent once writes are open). */
export function projectPreferences(project: () => void, replay?: () => void): void {
    projectingPreferences = true;
    try {
        project();
        for (const fn of [...projectedListeners]) {try {fn();} catch (error) {fail(error);} }
        if (!preferencesProjected) replay?.();
    } finally {projectingPreferences = false;preferencesProjected = true;}
}
export function desktopClock(): number { return snapshot.audio?.time || 0; }
/** The session's one lifecycle value. The native side publishes it (`Health.phase`, from the session lifecycle and
    the loading and output facts); the page adds only what it alone knows: a close it is honouring (its token arrives
    with the event lane, which a state response may lag) and a bridge that speaks another version. */
export function desktopPhase(): SessionPhase {
    if (!platform) return 'starting';
    if (bridgeFailed) return 'failed';
    if (closeRequest !== null) return 'closing';
    return snapshot.phase;
}
const canPlay = (phase: SessionPhase) => phase === 'ready';
const canEdit = (phase: SessionPhase) => phase === 'ready' || phase === 'degraded';
const canOpenDevice = canEdit;
const isOpen = (phase: SessionPhase) => phase === 'starting' || canEdit(phase);
/** Notes, transport, MIDI, arrangement loads and the sound toggle. */
export function desktopCanPlay(): boolean { return canPlay(desktopPhase()); }
/** Timeline edits, takes and other session changes that do not need a working output. */
export function desktopCanEdit(): boolean { return canEdit(desktopPhase()); }
/** Choosing, switching or testing an output (also while none works: that is when you need it). */
export function desktopCanOpenDevice(): boolean { return canOpenDevice(desktopPhase()); }
export function subscribe(fn: (s: DesktopSnapshot) => void): () => void { listeners.add(fn); if (snapshot.audio) queueMicrotask(() => {if (listeners.has(fn)) {try {fn(snapshot);} catch (error) {fail(error);} }}); return () => {listeners.delete(fn);}; }
export function subscribeEvents(fn: (s: DesktopSnapshot) => void): () => void { eventListeners.add(fn); return () => {eventListeners.delete(fn);}; }
// The menu bar's items for the page (src-tauri/src/menu.rs; their ids: src/ui/menu-actions.ts): native code calls
// NoteDesktop.menu(action) in the main window, whichever window was in front. Edit → Undo, Redo and Select All go to the
// window in front instead (a text field there takes them first): a floating panel window offers one to its own handlers
// (onPanelMenu: the drum panel's undo) and hands what none takes to the main window (desktop_menu).
const menuHandlers = new Set<(action: string) => void>();
const panelMenuHandlers = new Set<(action: string) => boolean>();
/** Hear the menu bar's items (the main window's page only). */
export function onMenu(fn: (action: string) => void): () => void { menuHandlers.add(fn); return () => {menuHandlers.delete(fn);}; }
/** A floating panel window's own take on a menu item that reached it (true: taken; else it goes to the main window). */
export function onPanelMenu(fn: (action: string) => boolean): () => void { panelMenuHandlers.add(fn); return () => {panelMenuHandlers.delete(fn);}; }
function menu(action: unknown): void {
    if (typeof action !== 'string') return;
    if (panelWindow) {
        for (const fn of [...panelMenuHandlers]) {try {if (fn(action)) return;} catch (error) {fail(error); return;} }
        void platform?.core.invoke('desktop_menu', {version: DESKTOP_BRIDGE_VERSION, action}).catch(fail);
        return;
    }
    for (const fn of [...menuHandlers]) {try {fn(action);} catch (error) {fail(error);} }
}
/** Opens the website's tutorials in the person's browser, as Help → Tutorials on the web does (src-tauri/src/menu.rs). */
export function desktopTutorials(): void {
    void platform?.core.invoke('desktop_menu', {version: DESKTOP_BRIDGE_VERSION, action: 'tutorials'}).catch(fail);
}
/** Tells the menu bar which of its edits apply in this window (src/ui/edit-menu.ts; src-tauri/src/menu.rs). */
export function desktopEditMenu(edits: MenuEdits): void {
    if (hostCapabilities?.desktopApp === false) return;
    void platform?.core.invoke('desktop_edit_menu', {version: DESKTOP_BRIDGE_VERSION, edits}).catch(fail);
}
let stateRevision = 0, loopData: LoopData | null = null, transport: TransportState | null = null;
let takeGroups: NonNullable<AudioView['loop']>['takes'] = [];
const laneMetrics = {events: {calls: 0, bytes: 0}, state: {calls: 0, bytes: 0, full: 0, deltas: 0, documents: 0}, meters: {calls: 0, bytes: 0}};
/** The lanes' byte counts cost a second JSON.stringify of every answer (the whole song on a full state): only on a page
    opened with ?laneBytes (diagnostics); otherwise they stay 0. */
const countLaneBytes = typeof location !== 'undefined' && new URLSearchParams(location.search).has('laneBytes');
function audio(): AudioView {
    return snapshot.audio ||= {initialized: false, revision: 0, preferences: {}, instrument: '', scene: null, sceneOpened: 0, time: 0, heard: null, sampleRate: 0, held: 0, leases: 0, peak: 0, rms: 0, meters: null, inputs: null, inputHolds: null,
        piano: {queued: 0, preparing: 0, pending: 0, cached: 0, loaded: 0, error: null}, click: {enabled: false, state: 'off', beat: null, countIn: 0, volume: DEFAULT_METRONOME_VOLUME}, loop: null};
}
function notify(list: Set<(s: DesktopSnapshot) => void>): void {
    for (const fn of [...list]) {try {fn(snapshot);} catch (error) {fail(error);} }
}
/** The recovery screen's words: the app's, or the website's own (its sound is the browser's; the fix is a reload of the
    page), with the reason in the details either way. */
export function recoveryWords(capabilities: Record<string, boolean> | null = hostCapabilities): string {
    return capabilities?.desktopApp === false ? 'Sound stopped in this browser. Reload the page to start again.' : 'Native audio stopped. Reload NOTE to reconnect.';
}
function recovery(): void {
    const reason = snapshot.error || snapshot.receipts.fault;
    if (reason) window.NoteRecovery?.show(recoveryWords(), false, reason);
}
function acceptHealth(value: Events['health']): void {
    // A state response can precede the event lane's Keep open notice; desktopPhase() keeps the close token's
    // freeze until that notice arrives, so nothing here is overridden by hand.
    Object.assign(snapshot, value);
}
/** Where the song is heard, for drawing (playhead.ts): one for every picture of a position in this window. */
export const playhead = createPlayhead();
function acceptAnchor(): void {
    if (!loopData || !transport) { playhead.anchor(null); return; }
    const s = transport.state, cycling = s.loop && s.beats > 0 && s.cycle.end > s.cycle.start;
    playhead.anchor({position: transport.position, at: transport.at, rate: transport.rate,
        lo: cycling ? s.cycle.start : 0, len: cycling ? s.cycle.end - s.cycle.start : 0,
        // Without a loop only a playing song stops at its end; a take runs on past it.
        end: !s.loop && s.beats > 0 && s.phase === 'playing' ? s.beats : Infinity});
}
/** `sent`, `received`: the page times around the read, for the playhead's clock. */
function acceptEvents(value: Events, sent: number, received: number): void {
    const token = value.closeRequest ?? null;
    if (token !== closeRequest) {
        closeRequest = token;
        if (token !== null) {
            cancelActiveLoad();
            if (bodyInertBeforeClose === undefined && document.body) {
                bodyInertBeforeClose = document.body.inert;
                document.body.inert = true;
            }
            // Freeze new intents before taking the fence. Earlier queued edits
            // retain their receipts and admission order; no extra queue slot or
            // animation frame is needed to acknowledge this close request.
            inputLane.coalescing.clear(); soundLane.coalescing.clear(); noteLane.coalescing.clear();
            const fence = chain;
            void fence.then(() => {
                if (closeRequest === token && !panelWindow)
                    return platform!.core.invoke('desktop_close_ready', {token});
            }).catch(fail);
        } else if (bodyInertBeforeClose !== undefined && document.body) {
            document.body.inert = bodyInertBeforeClose;
            bodyInertBeforeClose = undefined;
        }
    }
    acceptHealth(value.health);
    if (value.clock) {
        Object.assign(audio(), value.clock);
        if (value.clock.heard != null) playhead.clock(value.clock.heard, sent, received);
    }
    snapshot.events = value.events;
    snapshot.receipts = value.receipts;
    recovery();notify(eventListeners);
}
const freshWaiters: (() => void)[] = [];
/** Resolves once the page's state is not stale (at once when it is not): an edit reads the revision after it. */
export function desktopFresh(): Promise<void> {
    if (snapshot.sync === 'ok') return Promise.resolve();
    return new Promise(resolve => { freshWaiters.push(resolve); });
}
function acceptState(value: StateDelta): void {
    // A delta from another base: the state shown is stale until the full state the next poll asks for (after 0).
    if (!value.full && value.baseRevision !== stateRevision) {stateRevision = 0;snapshot.sync = 'stale';return;}
    stateRevision = value.revision;
    if (value.full && snapshot.sync === 'stale') queueMicrotask(() => { for (const resolve of freshWaiters.splice(0)) resolve(); });
    if (value.full) snapshot.sync = 'ok';
    if (value.full) laneMetrics.state.full++; else if (value.changes.length) laneMetrics.state.deltas++;
    let loopChanged = value.full;
    for (const change of value.changes) {
        switch (change.type) {
            case 'health': acceptHealth(change.value);break;
            case 'configuration': snapshot.configuration = change.value;break;
            case 'storage': snapshot.storage = change.value;break;
            case 'music': Object.assign(audio(), change.value);break;
            case 'midi': snapshot.midi=change.value;break;
            case 'output':snapshot.output=change.value;break;
            case 'click': audio().click = change.value;break;
            case 'loop':
                loopChanged = true;
                loopData = change.value;
                takeGroups = loopData?.takes.map(groups => groups.map(group => ({...group, takes: group.takes.map(take => ({...take, take: take.take}))}))) || [];
                laneMetrics.state.documents++;break;
            case 'transport': loopChanged = true;transport = change.value;break;
            case 'audioTracks': snapshot.audioTracks = change.value;break;
            case 'soundFields': snapshot.soundFields = change.value;break;
            case 'library': snapshot.library = change.value;break;
            case 'instrumentCapture': snapshot.instrumentCapture = change.value;break;
            case 'songs': snapshot.songs = change.value;break;
            case 'drums': snapshot.drums = change.value;break;
            case 'drumKits': snapshot.drumKits = change.value;break;
            case 'drumSamples': snapshot.drumSamples = change.value;break;
            case 'racks': snapshot.racks = change.value;break;
        }
    }
    // A new loop object only when the loop or transport changed, so identity checks on it mean something.
    if (loopChanged || !snapshot.audio?.loop !== !(loopData && transport)) {
        if (loopData && transport) audio().loop = {...loopData, ...transport, takes: takeGroups};
        else if (snapshot.audio) snapshot.audio.loop = null;
        acceptAnchor();
    }
    recovery();if (value.changes.length) notify(listeners);
}
function acceptMeters(value: Meters): void {
    const a = audio();a.rms = value.rms;a.peak = value.peak;a.meters = value.strips;a.inputs = value.inputs ?? null;a.inputHolds = value.inputHolds ?? null;a.drumsMeter = value.drums ?? null;a.spectrum = value.spectrum ?? null;
    a.outputReductionDb = value.outputReductionDb ?? null;
    a.rackReductionsDb = value.rackReductionsDb ?? null;a.shared = value.shared ?? null;a.loudness = value.loudness ?? null;
}
// The state lane's next read can be brought forward: after a change to the song the page need not wait out the poll.
// Still one read in flight: a wish made during one is honoured when it answers.
let stateTimer: ReturnType<typeof setTimeout> | undefined, stateSoon: number | null = null;
const stateReads: (() => void)[] = [];
/** Ask for the state `delay` ms from now instead of at the next poll; resolves once an answer read after this call has
    been applied. The delay covers the engine publishing what a command did (it publishes each frame). */
export function desktopStateNow(delay = 0): Promise<void> {
    if (!platform) return Promise.resolve();
    stateSoon = stateSoon === null ? delay : Math.min(stateSoon, delay);
    if (stateTimer !== undefined) {
        clearTimeout(stateTimer);
        stateTimer = setTimeout(() => { void pollLane('state'); }, stateSoon);
    }
    return new Promise(resolve => { stateReads.push(resolve); });
}
async function pollLane(lane: keyof typeof laneMetrics): Promise<void> {
    if (!platform) return;
    let served: (() => void)[] = [];
    if (lane === 'state') { stateTimer = undefined; stateSoon = null; served = stateReads.splice(0); }
    let eventsRead = false;
    try {
        const start = performance.now();
        const value = await platform.core.invoke<Events | StateDelta | Meters>(`desktop_${lane}`, lane === 'state' ? {afterRevision: stateRevision} : undefined);
        if (value.version !== DESKTOP_BRIDGE_VERSION) {bridgeFailed = true;desktopRelease();throw Error('Unsupported NOTE desktop bridge version');}
        const end = performance.now();
        timings.push(end - start);if (timings.length > 600) timings.shift();
        laneMetrics[lane].calls++;if (countLaneBytes) laneMetrics[lane].bytes += JSON.stringify(value).length;
        if (lane === 'events') { acceptEvents(value as Events, start, end); eventsRead = true; }
        else if (lane === 'state') acceptState(value as StateDelta);
        else acceptMeters(value as Meters);
    } catch (error) {fail(error);}
    finally {
        for (const resolve of served) resolve();
        const next = () => { void pollLane(lane); };
        if (eventsRead && platform.core.waitForEvents) {
            // The in-page host can wake this single reader for a new key or drum hit.
            // A quiet page still receives its clock and health on the ordinary heartbeat.
            void platform.core.waitForEvents(25).then(next, () => setTimeout(next, 25));
        } else if (lane === 'state') stateTimer = setTimeout(next, stateSoon ?? 100);
        else setTimeout(next, lane === 'events' ? 25 : 50);
    }
}
export function desktopDiagnostics(): Record<string, unknown> {
    const sorted = [...timings].sort((a, b) => a - b);
    const notes = [...noteReceipts].sort((a, b) => a - b);
    return { platform: 'native-rust', snapshot, phase: desktopPhase(), picture: pictureQuality(), pendingCommands, coalescedCommands, closeRequest, lanes: laneMetrics, stateRevision, errors: [...errors], pollRoundTripMs: { samples: sorted.length, median: sorted[Math.floor(sorted.length * .5)] || 0, p95: sorted[Math.floor(sorted.length * .95)] || 0 },
        busRequestToVoiceReceiptMs: { samples: notes.length, median: notes[Math.floor(notes.length * .5)] || 0, p95: notes[Math.floor(notes.length * .95)] || 0 } };
}
/** An uncaught error, for the app's log. Only an Error's own words and stack: a bare rejected string is the engine's
    message to the person, which may name a song or a file. */
function logPageError(error: unknown, otherwise: string): void {
    if (hostCapabilities?.desktopApp === false) return;
    const text = error instanceof Error ? `${error.name}: ${error.message}\n${error.stack ?? ''}` : otherwise;
    platform?.core.invoke('desktop_diagnostic', { value: { pageError: text.slice(0, 4000) } }).catch(() => {});
}
/** A problem told to the person, for the app's log: no name of a song, a recording or a file (src/core/messages.ts). */
export function desktopLog(message: string): void {
    if (hostCapabilities?.desktopApp === false) return;
    platform?.core.invoke('desktop_diagnostic', { value: { message } }).catch(() => {});
}
if (desktop) {
    for (const lane of ['events', 'state', 'meters'] as const) void pollLane(lane);
    // In the app, focus may only have moved to another NOTE window: the native side releases when NOTE itself is left
    // (focus.rs). A browser page has no other window of its own.
    if (hostCapabilities?.desktopApp === false) {
        window.addEventListener('blur', desktopRelease);
        document.addEventListener('visibilitychange', () => { if (document.hidden) desktopRelease(); });
    }
    window.addEventListener('pagehide', leavePage);
    window.addEventListener('beforeunload', leavePage);
    window.addEventListener('error', e => { if (!window.NoteRecovery?.deferredResize?.(e)) { logPageError(e.error, `${e.message} at ${e.filename}:${e.lineno}`); fail(e.message); } });
    window.addEventListener('unhandledrejection', e => { logPageError(e.reason, 'a rejection that is not an Error'); fail(e.reason); });
    Object.assign(window, { NoteDesktop: { diagnostics: desktopDiagnostics, send: desktopSend, captureLoop: desktopCaptureLoop, captureMusic: desktopCaptureMusic, loadLoop: desktopLoadLoop, drum: desktopDrum, rack: desktopRack, snapshot: () => snapshot, menu, fileDrag,
            report: () => platform!.core.invoke('desktop_diagnostic', { value: desktopDiagnostics() }) } });
}
