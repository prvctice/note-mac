// A video export's picture, made by the main window's page: while a video export runs, the page asks
// for its film (desktop_film_job: the size, the frames and the song's visual events at the times they sound, once the sound
// is bounced), plays the visual on screen to the film's clock (src/core/film.ts), encodes every frame to H.264 with the
// system's encoder (WebCodecs, hardware on a Mac) and sends the frames to the native side (desktop_film_frames, a binary
// body; then desktop_film_done with the encoder's configuration record), which boxes them with the sound
// (src-tauri/src/export/video.rs). Stop, a failure or the end of the export ends the film; whatever ends it, the live visual
// comes back.
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {filmStage, type FilmEvent} from '../core/film.js';
import type {FilmJob} from '../platform/protocol.generated.js';

type Invoke = <T>(command: string, args?: Record<string, unknown> | Uint8Array) => Promise<T>;
const invoke = (): Invoke | null => (globalThis as typeof globalThis & {__TAURI__?: {core: {invoke: Invoke}}}).__TAURI__?.core.invoke ?? null;

/** The H.264 profile and level for a film (High; level by size and rate). */
export function codecFor(height: number, fps: number): string {
    const level = height >= 1080 ? (fps > 30 ? 0x2a : 0x28) : (fps > 30 ? 0x20 : 0x1f);
    return 'avc1.6400' + level.toString(16).padStart(2, '0');
}
/** Frames per message to the native side (about half a second), or fewer once this many bytes wait. */
const BATCH_FRAMES = 15, BATCH_BYTES = 2 << 20;
/** Frames the encoder may hold before the film waits for it. */
const QUEUE = 4;
/** How often the page asks whether its film is ready, while a video export runs. */
const ASK_MS = 200;

interface Encoded { index: number; key: boolean; data: Uint8Array }
/** The frames' body: version, token, count, then each frame's index, key flag (a byte), length and bytes, little endian
    (src-tauri/src/export/video.rs frames_from). */
export function framesBody(token: number, frames: readonly Encoded[]): Uint8Array {
    const size = 12 + frames.reduce((n, f) => n + 9 + f.data.byteLength, 0);
    const body = new Uint8Array(size), view = new DataView(body.buffer);
    view.setUint32(0, DESKTOP_BRIDGE_VERSION, true); view.setUint32(4, token, true); view.setUint32(8, frames.length, true);
    let at = 12;
    for (const f of frames) {
        view.setUint32(at, f.index, true); body[at + 4] = f.key ? 1 : 0; view.setUint32(at + 5, f.data.byteLength, true);
        body.set(f.data, at + 9); at += 9 + f.data.byteLength;
    }
    return body;
}

/** Film `job` on this page's stage: resolves once every frame is sent and the native side has the configuration record;
    rejects with the reason it could not (it tells the native side first, unless the export was already over). */
export async function filmJob(job: FilmJob): Promise<void> {
    const call = invoke(), stage = filmStage();
    if (!call) throw Error('Films are made in the desktop app.');
    const fail = (message: string) => call<void>('desktop_film_failed', {version: DESKTOP_BRIDGE_VERSION, token: job.token, message}).catch(() => {});
    if (!stage) { await fail('The visual is not on this page.'); return; }
    if (typeof VideoEncoder !== 'function' || typeof VideoFrame !== 'function') { await fail('This Mac cannot encode video here (no WebCodecs).'); return; }
    const flash = (globalThis as {__noteFilmFlash?: boolean}).__noteFilmFlash === true;
    const out = document.createElement('canvas');
    out.width = job.width; out.height = job.height;
    const g = out.getContext('2d', {alpha: false});
    if (!g) { await fail('The film has no canvas to draw on.'); return; }
    const background = getComputedStyle(document.body).backgroundColor || '#000';
    const pending: Encoded[] = [];
    let description: Uint8Array | null = null, failure: Error | null = null, pendingBytes = 0, sent = 0;
    const abort = new AbortController();
    const dequeued: (() => void)[] = [];
    const encoder = new VideoEncoder({
        output: (chunk, meta) => {
            const data = new Uint8Array(chunk.byteLength);
            chunk.copyTo(data);
            pending.push({index: Math.round(chunk.timestamp * job.fps / 1e6), key: chunk.type === 'key', data});
            pendingBytes += data.byteLength;
            const d = meta?.decoderConfig?.description;
            if (d && !description) description = new Uint8Array(ArrayBuffer.isView(d) ? d.buffer.slice(d.byteOffset, d.byteOffset + d.byteLength) : d);
        },
        error: error => { failure = error instanceof Error ? error : Error(String(error)); abort.abort(failure); },
    });
    encoder.addEventListener('dequeue', () => { for (const fn of dequeued.splice(0)) fn(); });
    const config: VideoEncoderConfig = {codec: codecFor(job.height, job.fps), width: job.width, height: job.height, bitrate: job.bitRate,
        framerate: job.fps, hardwareAcceleration: 'prefer-hardware', latencyMode: 'quality', avc: {format: 'avc'}} as VideoEncoderConfig;
    const support = await VideoEncoder.isConfigSupported(config).catch(() => null);
    if (!support?.supported) { encoder.close(); await fail('This Mac cannot encode H.264 at ' + job.width + ' × ' + job.height + '.'); return; }
    encoder.configure(config);
    const send = async (): Promise<void> => {
        if (!pending.length) return;
        const batch = pending.splice(0); pendingBytes = 0;
        // EXPORT_STOPPED once the export is over (stopped or failed): the film stops.
        await call<void>('desktop_film_frames', framesBody(job.token, batch));
        sent += batch.length;
    };
    const key = Math.max(1, job.fps * 2);
    try {
        await stage.run({width: job.width, height: job.height, fps: job.fps, frames: job.frames, events: job.events as unknown as FilmEvent[]}, {
            draw(canvas, index, lit, held) {
                if (flash) { g.fillStyle = lit ? '#fff' : '#000'; g.fillRect(0, 0, out.width, out.height); }
                else if (!held) {
                    g.fillStyle = background; g.fillRect(0, 0, out.width, out.height);
                    g.drawImage(canvas, 0, 0, out.width, out.height);
                }
                const frame = new VideoFrame(out, {timestamp: Math.round(index * 1e6 / job.fps), duration: Math.round(1e6 / job.fps)});
                try { encoder.encode(frame, {keyFrame: index % key === 0}); } finally { frame.close(); }
            },
            async next(index) {
                if (failure) throw failure;
                while (encoder.encodeQueueSize > QUEUE) await new Promise<void>(resolve => { dequeued.push(resolve); setTimeout(resolve, 50); });
                if (pending.length >= BATCH_FRAMES || pendingBytes >= BATCH_BYTES || index === job.frames - 1) await send();
            },
        }, abort.signal);
        await encoder.flush();
        if (failure) throw failure;
        await send();
        if (sent !== job.frames) throw Error('The encoder gave ' + sent + ' of the film\'s ' + job.frames + ' frames.');
        if (!description) throw Error('The encoder gave no configuration for the film.');
        await call<void>('desktop_film_done', {version: DESKTOP_BRIDGE_VERSION, token: job.token, avcc: Array.from(description as Uint8Array)});
    } catch (error) {
        const text = String((error as Error)?.message ?? error).replace(/^Error: /, '');
        // Over already (stopped, or failed on its side): nothing to tell it.
        if (!/Stopped\. Nothing was saved\./.test(text)) await fail(text);
        throw error;
    } finally {
        try { if (encoder.state !== 'closed') encoder.close(); } catch (_) { /* closed */ }
    }
}

/** While a video export runs (`running()`), ask for its film and make it, once. Resolves when the export is over. */
export async function followFilm(running: () => boolean): Promise<void> {
    const call = invoke();
    if (!call) return;
    while (running()) {
        const job = await call<FilmJob | null>('desktop_film_job', {version: DESKTOP_BRIDGE_VERSION}).catch(() => null);
        if (job) {
            try { await filmJob(job); } catch (error) { console.warn('The film stopped:', error); }
            return;
        }
        await new Promise(resolve => setTimeout(resolve, ASK_MS));
    }
}
