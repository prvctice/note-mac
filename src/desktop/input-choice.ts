// The audio input device and each audio track's input setup, kept across launches (note.input-device.v1,
// note.audio-inputs.v1). At launch, in this order: first the device chosen last (as output-choice.ts does for the
// output: one that is not connected is let go quietly, NOTE stays on the system default and the choice is kept for when
// it is back), and only once the engine has it, the setup below, so its pair is checked against that device.
//
// The setup: the input pair and the side it takes,
// the input gain, and the latency trim (one for every track, as the engine keeps it). These describe the performer's
// hardware, not the song. The engine starts every launch from its defaults; this main-window owner asks for the kept
// values once, when the engine's audio tracks first publish (after the input device the engine opened), then remembers
// every change of the engine's values. Each field is read on its own: one missing or out of range is its default alone,
// and a pair the open device no longer has (its channel count reports fewer inputs) is not restored.
//
// Monitor is deliberately NOT kept or restored: it starts off at every launch. A live microphone sent to the speakers
// the moment NOTE opens is a feedback risk the performer did not just choose.
import {NoteStorage} from '../core/storage.js';
import {desktop, panelWindow, subscribe, snapshot, desktopSend, desktopEnsure} from './client.js';
import type {DesktopSnapshot} from './protocol.js';
import type {AudioSource, AudioState} from '../platform/protocol.generated.js';

export interface KeptTrackInput { firstChannel: number; source: AudioSource; gainDb: number }
export interface KeptInputs { trimMs: number; tracks: KeptTrackInput[] }
const SOURCES: readonly AudioSource[] = ['mono1', 'mono2', 'stereo'];
export const DEFAULT_TRACK_INPUT: KeptTrackInput = {firstChannel: 0, source: 'mono1', gainDb: 0};
const num = (v: unknown, lo: number, hi: number, fallback: number) => typeof v === 'number' && Number.isFinite(v) && v >= lo && v <= hi ? v : fallback;

/** What is kept, each field checked on its own (anything unusable is that field's default). */
export function keptInputs(tracks: number): KeptInputs {
  let raw: {trimMs?: unknown; tracks?: unknown} = {};
  try { const v: unknown = JSON.parse(NoteStorage.readText('audioInputs') || '{}'); if (v && typeof v === 'object' && !Array.isArray(v)) raw = v as typeof raw; } catch { /* unreadable: every default */ }
  const list = Array.isArray(raw.tracks) ? raw.tracks : [];
  return {
    trimMs: num(raw.trimMs, -50, 50, 0),
    tracks: Array.from({length: tracks}, (_, t) => {
      const r = (list[t] && typeof list[t] === 'object' ? list[t] : {}) as Record<string, unknown>;
      const firstChannel = typeof r.firstChannel === 'number' && Number.isInteger(r.firstChannel) ? num(r.firstChannel, 0, 63, 0) : 0;
      // The pair and its side are one field: both or neither.
      const pairOk = firstChannel === r.firstChannel && SOURCES.includes(r.source as AudioSource);
      return {
        firstChannel: pairOk ? firstChannel : DEFAULT_TRACK_INPUT.firstChannel,
        source: pairOk ? r.source as AudioSource : DEFAULT_TRACK_INPUT.source,
        gainDb: num(r.gainDb, -24, 24, 0),
      };
    }),
  };
}
const ofEngine = (a: AudioState): KeptInputs => ({trimMs: a.latency.offsetMs,
  tracks: a.tracks.map(t => ({firstChannel: t.firstChannel, source: t.source, gainDb: t.gainDb}))});
/** The open device's input count, when the engine's listing knows it. */
function deviceChannels(a: AudioState): number | null {
  const i = a.input, d = i.selected != null ? i.devices.find(x => x.id === i.selected) : i.devices.find(x => x.systemDefault);
  return i.channels ?? d?.channels ?? null;
}

/** The remembered input device: an id, '' for the system default, null when none was ever chosen. */
export function rememberedInput(): string | null { return NoteStorage.readText('inputDevice'); }

let connected = false;
/** Start keeping (the main window, once). `send` stands in for the desktop bridge in tests. */
export function connectInputChoice(o: {send?: (message: Parameters<typeof desktopSend>[0]) => Promise<unknown>} = {}): void {
  if (connected || !desktop || panelWindow) return;
  connected = true;
  const send = o.send || ((m: Parameters<typeof desktopSend>[0]) => { desktopEnsure(); return desktopSend(m); });
  // 1. The device: undefined until asked; then the id waited for (null: none) and since when.
  let device: {want: string | null; at: number} | undefined, seenDevice: string | null = null;
  // 2. The setup: until the engine shows what was asked (or a moment passes), its older values are not written over
  // what is kept.
  let asked: string | null = null, askedAt = 0, seen = '';
  const follow = (s: DesktopSnapshot): void => {
    const a = s.audioTracks;
    if (!a) return;
    const selected = a.input.selected ?? null;
    if (device === undefined) {
      const wanted = rememberedInput(), id = wanted || null;
      // Only a device the engine lists (or the system default) is asked for: one unplugged is not, and stays kept.
      const there = id === null || a.input.devices.some(d => d.id === id);
      device = {want: wanted != null && there && id !== selected ? id : null, at: performance.now()};
      if (device.want !== null) {
        void send({type: 'audioDevice', deviceId: device.want}).catch(() => {});
        setTimeout(() => follow(snapshot), 3100);   // a refusal publishes nothing new: the setup goes on regardless
        return;
      }
      seenDevice = selected;
    }
    if (device.want !== null) {
      // The setup waits for the device it belongs to (or gives up after a moment: a refused device).
      if (selected !== device.want && performance.now() - device.at < 3000) return;
      device.want = null; seenDevice = selected;
    }
    if (selected !== seenDevice) { seenDevice = selected; NoteStorage.write('inputDevice', selected ?? ''); }
    const now = ofEngine(a), key = JSON.stringify(now);
    if (asked === null) {
      const kept = keptInputs(a.tracks.length), channels = deviceChannels(a);
      kept.tracks.forEach((k, t) => {
        // A pair past the device's inputs is not restored (its default stays); gain alone still is.
        const pairFits = channels == null || k.firstChannel < channels;
        const want = pairFits ? k : {...k, firstChannel: now.tracks[t].firstChannel, source: now.tracks[t].source};
        if (!pairFits) kept.tracks[t] = want;
        const cur = now.tracks[t];
        if (want.firstChannel === cur.firstChannel && want.source === cur.source && want.gainDb === cur.gainDb) return;
        // Never `monitor`: it starts off at every launch.
        void send({type: 'audioInput', track: t, source: want.source, firstChannel: want.firstChannel, gainDb: want.gainDb}).catch(() => {});
      });
      if (kept.trimMs !== now.trimMs) void send({type: 'audioOffset', ms: kept.trimMs}).catch(() => {});
      asked = JSON.stringify(kept); askedAt = performance.now(); seen = key;
      return;
    }
    if (key === seen) return;
    if (asked) {
      if (key !== asked && performance.now() - askedAt < 3000) return;   // the engine is still taking the kept values
      asked = '';
    }
    seen = key;
    NoteStorage.write('audioInputs', key);
  };
  subscribe(follow);
}
