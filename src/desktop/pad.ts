// The Sound panel's pad and three knobs over the native host (desktop): the armed track's instrument's player controls
// (pad_x, pad_y, k1, k2, k3, glide; rust/native-audio/src/control/player_controls.rs). Rust owns the values: the library
// listing names each instrument's controls (labels, pole words, readouts, resting position) and the published sound
// state keeps each track's own (tracks[t].controls, for the instrument they were set on). This reads both and sends
// moves; while a drag is in flight the latest move wins (one request at a time, the last position always sent).
//
// A choice of instrument is the engine's to make, so the published state names the new instrument a moment after the
// page asked for it. In between, the controls are the chosen instrument's (its declared controls at the values the track
// keeps for it, else their resting values), never the previous one's under the new name: the engine's one writer
// (src/desktop/audio.ts selectInstrument) says what it asked for (expectInstrument). A move says which instrument's
// control it was made on, and one made on another instrument than the track now plays is dropped: a gesture begun
// before a change never lands on the new instrument's control.
import type {InstrumentControl} from '../platform/protocol.generated.js';
import type {PlayerControlView, SoundPadModel} from '../ui/sound-controls.js';
import {snapshot, subscribe, desktopSound, desktopEnsure, fail} from './client.js';
import {nextGesture} from '../drums/drum-client.js';

/** The instrument the page last asked the engine for, on the track that was armed then, until the published state says so
    (or the armed track changes, or the engine has not taken it within EXPECT_MS). */
let expected: {track: number; id: string; at: number} | null = null, expectTimer = 0;
const EXPECT_MS = 2000;
const expectListeners = new Set<() => void>();
/** The engine was asked to play `id` on the armed track (desktop/audio.ts selectInstrument, the one writer). */
export function expectInstrument(id: string): void {
  expected = {track: snapshot.audio?.loop?.state.armed ?? 0, id: String(id), at: performance.now()};
  clearTimeout(expectTimer); expectTimer = window.setTimeout(() => { if (expected) { expected = null; for (const fn of [...expectListeners]) fn(); } }, EXPECT_MS);
  for (const fn of [...expectListeners]) fn();
}

export function createDesktopSoundPad(): SoundPadModel {
  const listeners = new Set<() => void>();
  const armed = () => snapshot.audio?.loop?.state.armed ?? 0;
  const published = (track: number) => snapshot.audio?.loop?.instruments[track] || snapshot.audio?.instrument || '';
  const instrumentOf = (track: number) => expected && expected.track === track ? expected.id : published(track);
  const entry = (id: string) => snapshot.library?.instruments.find(e => e.id === id) || null;
  const notify = () => { for (const fn of [...listeners]) { try { fn(); } catch (error) { fail(error); } } };
  expectListeners.add(() => { key = ''; notify(); });
  // Moves not yet acknowledged by the published state, by control name.
  let pending: Record<string, number> = {}, pendingFor = '', inFlight = false;
  // What waits to be sent, in order (the latest values each): a move made after the armed track changed goes to the
  // track it was made on, never to the one a running send captured (ts-ui #12). No values: the drag let go.
  const queued: {track: number; values?: Record<string, number>; gesture?: number}[] = [];
  // The drag under way, and the track it moves.
  let drag: {track: number; gesture: number} | null = null;
  function controlsFor(id: string): PlayerControlView[] | null {
    const track = armed(), declared: readonly InstrumentControl[] = entry(id)?.controls || [];
    if (!declared.length) return null;
    const own = snapshot.soundFields?.tracks[track]?.controls;
    const stored = own && own.instrument === id ? own.values : {};
    const local = pendingFor === track + ':' + id ? pending : {};
    // Recorded movement playing, or a hand holding it, is what is heard.
    const moving = (published(track) === id ? snapshot.soundFields?.moving?.[track] : null) || {};
    return declared.map(c => ({name: c.name, label: c.label, default: c.default, poles: c.poles, readout: c.readout,
      value: local[c.name] ?? moving[c.name] ?? stored[c.name] ?? c.default}));
  }
  const controls = () => controlsFor(instrumentOf(armed()));
  async function flush(): Promise<void> {
    inFlight = true;
    try {
      for (let next = queued.shift(); next; next = queued.shift()) {
        const {track, values, gesture} = next;
        try {
          await desktopSound(!values ? {kind: 'letGo', track, gesture: gesture!}
            : {kind: 'controls', track, values, ...(gesture == null ? {} : {gesture})});
        } catch (error) { fail(error); }
      }
    } finally { inFlight = false; }
  }
  function set(values: Record<string, number>, forInstrument?: string, held?: boolean): void {
    const track = armed();
    // Made on another instrument's control (a gesture begun before the choice changed): it does not reach this one.
    if (forInstrument && forInstrument !== instrumentOf(track)) return;
    desktopEnsure();
    const key = track + ':' + instrumentOf(track);
    if (pendingFor !== key) { pending = {}; pendingFor = key; }
    for (const [name, v] of Object.entries(values)) pending[name] = Math.max(0, Math.min(1, v));
    if (drag && drag.track !== track) letGo();
    if (held) drag ||= {track, gesture: nextGesture()};
    const gesture = held ? drag!.gesture : undefined, last = queued[queued.length - 1];
    if (last?.values && last.track === track && last.gesture === gesture) Object.assign(last.values, values);
    else queued.push({track, values: {...values}, gesture});
    notify();
    if (!inFlight) void flush();
  }
  function letGo(): void {
    if (!drag) return;
    queued.push({...drag});
    drag = null;
    if (!inFlight) void flush();
  }
  let key = '';
  subscribe(() => {
    // The engine took the choice (or the armed track changed under it): the published state speaks again.
    if (expected && (published(expected.track) === expected.id || armed() !== expected.track)) { expected = null; clearTimeout(expectTimer); }
    const t = armed(), id = instrumentOf(t), own = snapshot.soundFields?.tracks[t]?.controls;
    const next = JSON.stringify([t, id, snapshot.library?.revision, own, snapshot.soundFields?.moving?.[t]]);
    if (next === key) return;
    key = next;
    // The published state caught up: what it says is what plays.
    if (!inFlight && !queued.length) pending = {};
    notify();
  });
  return {controls, controlsFor, instrument: () => instrumentOf(armed()), set, letGo, onChange(fn) { listeners.add(fn); }};
}
