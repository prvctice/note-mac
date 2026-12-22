// Audio tracks over native snapshots: the frontend-facing AudioTracks (src/ui/audio-track-ui.ts) for the Tracks band and
// its lanes. Rust owns every decision (kinds, the input device, takes, latency); this reads its published state, sends
// its commands and keeps the take overviews the lanes draw. It opens nothing by itself: the input opens only from an
// explicit audioArm (a press on Arm, or Record on an audio track natively).
import type {AudioTracks} from '../ui/audio-track-ui.js';
import type {AudioPeaks, AudioState} from '../platform/protocol.generated.js';
import type {DesktopCommand} from './protocol.js';
import {snapshot, subscribe, desktopSend, desktopEnsure, desktopAudioPeaks, fail, onFileDrag, dropLane, importAudioFiles} from './client.js';

/** How often a recording take's growing overview is fetched again, at most (ms). */
const LIVE_PEAKS_MS = 250, RETRY_MS = 1000;
type DesktopCommandAudio = Extract<DesktopCommand, {type: 'trackKind' | 'audioInput' | 'audioClearClip' | 'audioArm' | 'audioDevice' | 'audioRefresh' | 'audioOffset' | 'audioImportCancel' | 'audioFollow' | 'audioTempoAnswer'}>;
interface PeaksEntry {revision: number; peaks: AudioPeaks | null; pending: boolean; at: number; failedAt: number}

export function createDesktopAudioTracks(): AudioTracks {
    const listeners = new Set<() => void>(), errors = new Set<(text: string) => void>();
    const cache = new Map<string, PeaksEntry>();
    let last: AudioState | null = snapshot.audioTracks;
    const state = (): AudioState | null => snapshot.audioTracks;
    function emit(): void { for (const fn of [...listeners]) { try { fn(); } catch (error) { fail(error); } } }
    function report(error: unknown): void {
        const text = error instanceof Error ? error.message : String(error);
        fail(text);
        for (const fn of [...errors]) { try { fn(text); } catch (e) { fail(e); } }
    }
    function send(message: DesktopCommandAudio): void { desktopEnsure(); void desktopSend(message).catch(report); }
    subscribe(s => {
        if (s.audioTracks === last) return;
        last = s.audioTracks;
        // Overviews of takes that are gone are dropped; the rest refresh on their next read.
        const ids = new Set((last?.takes || []).map(take => take.id));
        for (const id of cache.keys()) if (!ids.has(id)) cache.delete(id);
        emit();
    });
    const take: AudioTracks['take'] = id => state()?.takes.find(t => t.id === id) || null;
    function fetch(id: string, revision: number, entry: PeaksEntry): void {
        entry.pending = true; entry.at = performance.now();
        void desktopAudioPeaks(id).then(peaks => {
            if (cache.get(id) !== entry) return;
            entry.peaks = peaks; entry.revision = revision;
        }).catch(() => { entry.failedAt = performance.now(); }).finally(() => { entry.pending = false; if (cache.get(id) === entry) emit(); });
    }
    return {
        state,
        kind: track => state()?.tracks[track]?.kind ?? snapshot.audio?.loop?.state.tracks[track]?.kind ?? 'midi',
        setKind: (track, kind) => send({type: 'trackKind', track, kind}),
        setSource: (track, source, firstChannel) => send(firstChannel == null ? {type: 'audioInput', track, source} : {type: 'audioInput', track, source, firstChannel}),
        setMonitor: (track, monitor) => send({type: 'audioInput', track, monitor}),
        gain: (track, gainDb) => send({type: 'audioInput', track, gainDb}),
        arm: enabled => send({type: 'audioArm', enabled}),
        device: deviceId => send({type: 'audioDevice', deviceId}),
        refresh: () => send({type: 'audioRefresh'}),
        output: () => snapshot.output?.name ?? null,
        offset: ms => send({type: 'audioOffset', ms}),
        level: track => snapshot.audio?.inputs?.[track] ?? null,
        hold: track => snapshot.audio?.inputHolds?.[track] ?? null,
        clearClip: track => send({type: 'audioClearClip', track}),
        take,
        onFileDrag, dropLane,
        chooseFiles(target) { desktopEnsure(); void importAudioFiles(target).catch(report); },
        cancelImport: id => send({type: 'audioImportCancel', id}),
        follow: (index, on) => send({type: 'audioFollow', index, on}),
        answerTempo: answer => send({type: 'audioTempoAnswer', answer}),
        peaks(id) {
            const t = take(id);
            if (!t || t.state === 'missing') return null;
            let entry = cache.get(id);
            if (!entry) cache.set(id, entry = {revision: -1, peaks: null, pending: false, at: 0, failedAt: 0});
            if (entry.revision !== t.peaksRevision && !entry.pending && t.state !== 'loading') {
                const now = performance.now();
                if ((t.state !== 'recording' || now - entry.at >= LIVE_PEAKS_MS) && now - entry.failedAt >= RETRY_MS) fetch(id, t.peaksRevision, entry);
            }
            return entry.peaks;
        },
        subscribe(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
        onError(fn) { errors.add(fn); return () => { errors.delete(fn); }; },
    };
}
