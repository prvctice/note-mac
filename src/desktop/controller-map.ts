import {savedResponse, velocityTable, normalResponse} from './velocity.js';
// Controller maps are scoped to the selected MIDI input. CC numbers are not
// control names: a user assignment on one channel wins over a factory binding.
import {NoteStorage} from '../core/storage.js';

import {ENGINE_TRACK_COUNT} from '../platform/protocol.generated.js';

type StripKey = 'level' | 'pan' | 'high' | 'mid' | 'low';
type FixedTarget = `${'master' | `track${number}`}-${StripKey}`;
const strips: Partial<Record<FixedTarget, string>> = {};
for (let i = 0; i <= ENGINE_TRACK_COUNT; i++) {
  const master = i === ENGINE_TRACK_COUNT;
  for (const key of ['level', 'pan', 'high', 'mid', 'low'] as const) {
    if (master && (key === 'pan' || key === 'level')) continue;
    strips[`${master ? 'master' : `track${i}`}-${key}` as FixedTarget] = (master ? 'Master' : 'Track ' + (i + 1)) + ' ' + key;
  }
}
export const labels = {
  pad_x: 'Sound X', pad_y: 'Sound Y', k1: 'Sound knob 1', k2: 'Sound knob 2', k3: 'Sound knob 3', glide: 'Glide',
  pan: 'Pan', level: 'Track level', master: 'Master level',
  level1: 'Fader 1', level2: 'Fader 2', level3: 'Fader 3', level4: 'Fader 4',
  previous: 'Previous track', next: 'Next track', browse: 'Browse instruments', select: 'Choose instrument',
  presets: 'Browse presets', recall: 'Recall preset', play: 'Play', stop: 'Stop', record: 'Record',
  loop: 'Loop', click: 'Metronome', none: 'Unassigned', ...strips
};
export type Target = keyof typeof labels;
export const targetLabel = (t: Target): string => labels[t] ?? t;
export type Mode = 'absolute' | 'relative';
export type Binding = {target: Target; mode: Mode};
export type Profile = {touch: number; custom?: number; usingCustom?: boolean; factory: boolean; bindings: Record<string, Binding>;
  /** The channel this keyboard is heard on (null: all); absent until chosen. */
  channel?: number | null};
export interface ControllerView {
  device: string; factory: boolean; mini: boolean; learning: Target | null;
  touch: number; custom?: number; usingCustom?: boolean; touchError: string; strike: number | null; port: string;
  monitor: string; result: string; assignments: Record<string, Binding>;
}
export const isTarget = (v: unknown): v is Target => typeof v === 'string' && Object.hasOwn(labels, v);
export const isMini = (name: string) => /^(arturia)?minilab37midi$/i.test(name.replace(/\s/g, ''));
export const continuous = (target: Target) => Object.hasOwn(strips, target) || /^(pad_[xy]|k[123]|glide|pan|level[1-4]?|master)$/.test(target);
export function direction(value: number) {
  // The main dial can send a relative value centred on 0 or on 64.
  return value === 0 || value === 64 ? 0 : value < 32 || (value > 64 && value < 96) ? 1 : -1;
}

// Keep a slow detent precise and honor accelerated encoder packets in
// either of the relative conventions already supported by MIDI Learn.
// Bound one packet so an ambiguous or noisy value cannot jump the mix.
export function relativeTicks(value: number) {
  return direction(value) * Math.min(5, value, Math.abs(value - 64), 128 - value);
}

// Track faders use a square law below unity. Rounding each relative tick
// back through that curve traps the encoder at 0 dB. Give each tick a real
// tenth of a dB there, and stop on unity when crossing it from either side.
export function relativeLevel(db: number, ticks: number) {
  if (!ticks) return db;
  const speed = db < -30 ? 1 : db < -12 ? .5 : db < -3 ? .2 : .1;
  const next = Math.round((db + speed * ticks) * 10) / 10;
  if (db * next < 0) return 0;
  return Math.max(-60, Math.min(6, next)) || 0;
}

const arturia: Record<number, Target> = {
  114: 'browse', 115: 'select', 112: 'presets', 113: 'recall',
  1: 'pad_y', 74: 'pad_x', 71: 'pad_y', 76: 'k1', 77: 'k2', 93: 'k3', 18: 'master', 19: 'pan', 16: 'level',
  82: 'level1', 83: 'level2', 85: 'level3', 17: 'level4'
};
export const mackie: Record<number, Target> = {46: 'loop', 91: 'previous', 92: 'next', 93: 'stop', 94: 'play', 95: 'record'};
export function binding(profile: Profile, mini: boolean, channel: number, cc: number): Binding | undefined {
  const own = profile.bindings[channel + '/' + cc];
  if (own) return own;
  // The mod wheel moves the Sound pad up and down on every controller; the MiniLab's factory map can turn it off.
  const target = mini ? profile.factory && arturia[cc] : cc === 1 && 'pad_y';
  return target ? {target, mode: 'absolute'} : undefined;
}
function profiles(): Record<string, Profile> {
  try {
    const obj = JSON.parse(NoteStorage.readText('midiMappings') || '{}');
    if (obj && typeof obj === 'object' && !Array.isArray(obj)) return obj;
  } catch { /* Treat malformed settings as an empty map. */ }
  return {};
}
export function loadMap(device: string, uniqueName = ''): Profile {
  const maps = profiles();
  // Match the native port fallback only when both the live name and its
  // saved profile are unique. Move the key so repeated ID changes work.
  if (uniqueName && !Object.hasOwn(maps, device)) {
    const matches = Object.keys(maps).filter(key => {
      try {
        const pair: unknown = JSON.parse(key);
        return Array.isArray(pair) && pair.length === 2 && typeof pair[0] === 'string' && pair[1] === uniqueName;
      } catch { return false; }
    });
    if (matches.length === 1) {
      maps[device] = maps[matches[0]];
      delete maps[matches[0]];
      NoteStorage.write('midiMappings', JSON.stringify(maps));
    }
  }
  const raw = maps[device];
  const profile: Profile = {touch: savedResponse(raw?.touch), factory: raw?.factory !== false, bindings: {}};
  if (raw?.channel === null || typeof raw?.channel === 'number' && Number.isInteger(raw.channel) && raw.channel >= 0 && raw.channel < 16)
    profile.channel = raw.channel;
  if (typeof raw?.custom === 'number' && Number.isInteger(raw.custom) && raw.custom >= 0 && raw.custom <= 100) {
    profile.custom = raw.custom;
    if (raw.usingCustom === true) {
      profile.usingCustom = true;
      profile.touch = raw.custom;
    }
  }
  for (const [key, b] of Object.entries(raw?.bindings || {})) {
    if (/^([0-9]|1[0-5])\/(\d|[1-9]\d|1[01]\d)$/.test(key) && isTarget(b?.target)
      && (b.mode === 'absolute' || b.mode === 'relative')) profile.bindings[key] = b;
  }
  return profile;
}
export function saveMap(device: string, profile: Profile): boolean {
  return NoteStorage.write('midiMappings', JSON.stringify({...profiles(), [device]: profile}));
}

/** A keyboard the player named: what `midiConnect` is given and the settings keep. */
export type MidiName = {id: string; name: string};
/** The saved `midiDevice` record. Version 2 keeps the ports turned off and the non-keyboard ports turned on;
    before it, one chosen keyboard, `enabled: false` once the player had disconnected it (still off), and its channel. */
export function midiChoices(saved: Record<string, unknown> | null): {off: MidiName[]; on: MidiName[]; disabled: boolean} {
  const named = (v: unknown): MidiName[] => (Array.isArray(v) ? v : [v]).flatMap(d => {
    const id = typeof d?.id === 'string' ? d.id : '', name = typeof d?.name === 'string' ? d.name : '';
    return id || name ? [{id, name}] : [];
  });
  if (saved?.version === 2) return {off: named(saved.off ?? []), on: named(saved.on ?? []), disabled: saved.enabled === false};
  const one = named(saved);
  return saved?.enabled === false ? {off: one, on: [], disabled: false} : {off: [], on: one, disabled: false};
}

// Web MIDI listens on every connected input. The Sound menu follows
// the last keyboard played. Cache the lookup table outside the note path.
export function webKeyboard() {
  const ports = new Map<string, {device: string; profile: Profile; table: number[]}>();
  let port = '', strike: number | null = null, touchError = '', measuring = false;
  let changed = () => {};
  const normal = velocityTable(normalResponse);
  function select(id: string) {
    if (port === id) return;
    port = id;
    strike = null; touchError = '';
    changed();
  }
  return {
    connect(id: string, device: string) {
      if (!ports.has(id)) {
        const profile = loadMap(id);
        ports.set(id, {device, profile, table: velocityTable(profile.touch)});
      }
      if (!port) select(id);
    },
    disconnect(id: string) {
      ports.delete(id);
      if (id === port) select(ports.keys().next().value || '');
    },
    play(id: string, raw: number) {
      const input = ports.get(id);
      if (input) select(id);
      if (measuring) { strike = raw; changed(); }
      return (input?.table ?? normal)[raw-1];
    },
    state() {
      const input = ports.get(port);
      return input ? {...input.profile, device: input.device, port, strike, touchError} : null;
    },
    subscribe(fn: () => void) { changed = fn; fn(); },
    measure(on: boolean) { measuring = on; strike = null; },
    set(touch: number, custom = false, target = port) {
      const input = ports.get(target);
      if (!input || port !== target || !Number.isInteger(touch) || touch < 0 || touch > 100) return;
      const profile = input.profile;
      profile.touch = touch;
      profile.usingCustom = custom;
      if (custom) profile.custom = touch;
      input.table = velocityTable(touch);
      touchError = saveMap(port, profile) ? '' : 'Applied for this tab only. Could not save.';
      changed();
    }
  };
}
export const browserKeys = webKeyboard();

// Physical sliders do not move when the software does. Catch the current
// value from either direction and re-arm if another editor changes it.
export class Pickup {
  private controls = new Map<string, {last: number; caught: boolean}>();
  clear() { this.controls.clear(); }
  accepts(key: string, position: number, current: number, expected: number) {
    const prior = this.controls.get(key);
    const near = (n: number) => Math.abs(n - current) <= 2 / 127;
    const caught = near(position) || !!prior && (prior.caught ? near(prior.last)
      : (position - current) * (prior.last - current) <= 0);
    this.controls.set(key, {last: caught ? expected : position, caught});
    return caught;
  }
}

// Option-click intercepts the gesture before a knob starts a drag or a
// transport key acts. The floating window asks the same main-window owner.
export function controllerShortcuts(learn: (target: Target) => void) {
  function targetFor(e: MouseEvent): Target | null {
    if (!e.altKey || e.button !== 0 || !(e.target instanceof Element)) return null;
    const node = e.target.closest<HTMLElement>('[data-midi-target]');
    return isTarget(node?.dataset.midiTarget) ? node.dataset.midiTarget : null;
  }
  window.addEventListener('pointerdown', e => {
    const target = targetFor(e);
    if (!target) return;
    e.preventDefault(); e.stopImmediatePropagation();
    learn(target);
  }, true);
  window.addEventListener('click', e => {
    if (targetFor(e)) { e.preventDefault(); e.stopImmediatePropagation(); }
  }, true);
}
