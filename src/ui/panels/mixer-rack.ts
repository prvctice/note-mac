/* The Mixer's racks (docs/mixer-rack/PROTOCOL.md). Every Mixer strip (Track 1–6, Drums, Master) has its own rack of up to
   eight effect units. This module draws the chosen strip's rack in two forms, both from the engine's state alone
   (snapshot.racks, or a newer reply), so an undo, a song opened or a track removed redraws them as they are:

     slim   the Mix page, under the strips: one row per unit, compact knobs with their values
     big    the Effects page: the strips listed at the left, the chosen strip's units as larger plates, top to
            bottom in signal order, standing knobs, the unit's option choosers under its name

   A unit: its name key with its lamp (a press switches it off and on; dragged, it moves), its front controls (at most
   four, the state's `front`), ⋯ (every other control and its options, in a small sheet) and, on the Effects page, a
   remove key. Right-click: Move up, Move down, Turn off or on, Remove. A knob's drag is one undo step (one gesture),
   its moves coalesced: one request in flight, the newest value sent when it answers (as the drums' strip). The rack's
   head: the saved chain's name in a picker (its lamp lit once the rack changed since it was loaded or saved), whose
   Menu lists the shipped chains, then yours, then Save as…, Import chain… (desktop) and Clear; and Add, a Menu in the
   state's groups. Each of your chains has its own Menu on a right-click of its row (desktop): Rename… (the same
   in-place field as Save as…), Export as file… (a .notechain) and Delete… (asks first; to the Trash). Shipped chains
   have none. A strip keeps its own copy of a chain's units: renaming or deleting the chain changes no song, and a rack
   whose chain is gone still shows the name it was loaded under (src/desktop/library-files.ts).
   Shared channels (a song's own, none at first): a strip with a rack and no instrument that the tracks and the drums
   send to. Add's last group adds one; while the song has any, a track's or the drums' rack ends in its Sends, a compact
   knob per channel. A channel's rack head has ⋯ (Rename…, Remove).

   Refusals (eight effects, the budgets) come back as sentences and are said as they are on the Mixer's display.

   The website (desktopCapabilities.effects false; docs/web/WEB-MIXER.md): the racks are the desktop app's. Each strip's
   rack shows where the app shows it, empty; its Add and its saved-chain picker open "NOTE on the web"
   (src/ui/get-app.ts), quietly, as the drums' own sounds do.

   Ids for tests: a zone is .rk-zone[data-rack=slim|big]; a unit .rk-unit[data-unit=<id>]; its name key .rk-name; a
   front knob [data-param=<key>]; ⋯ .rk-more; the sheet .rk-sheet. */
import {h, key, iconKey, knob, picker, openMenu, contextMenu, field, inked, result, row, list, scroller, MORE_H} from '../kit.js';
import type {MenuItem, Words} from '../kit.js';
import {desktopRack, snapshot as desktopSnapshot, subscribe as desktopSubscribe} from '../../desktop/client.js';
import {nextGesture} from '../../drums/drum-client.js';
import {whenLetGo} from '../hand.js';
import {toast, confirm as notifyConfirm} from '../notify.js';
import {exportChain, importChain, renameChain, deleteChain, libraryFilesHere} from '../../desktop/library-files.js';
import {formsText} from '../message-line.js';
import {ENGINE_TRACKS, cleanTrackName} from '../../core/tracks.js';
import {desktopCapabilities} from '../../desktop/capabilities.js';
import {openGetApp} from '../get-app.js';
import {FOLLOWS, laneNow} from '../automation.js';
import type {RackAction, RackDisplay, RackOption, RackParam, RackState, RackStrip, RackStripView, RackUnitView, SharedChannel, SharedEdit} from '../../platform/protocol.generated.js';

/** A strip as the Mixer knows it: its rack's address, its name and inks. */
export interface RackStripInfo { strip: RackStrip; name: string; ink: string; pair: string }
export interface RackHost {
  /** The strip whose rack shows. */
  chosen(): RackStripInfo;
  /** The strips in use, in the Mixer's order (the Effects page's list). */
  strips(): RackStripInfo[];
  /** Choose a strip (the Effects page's list). */
  choose(strip: RackStrip): void;
  /** Say a result or a refusal on the Mixer's display. */
  say(words: Words): void;
  /** A unit is being dragged: what the display says meanwhile (null: it was let go). */
  moving(m: {name: string; to: string} | null): void;
  /** The rack's shape changed (units added, removed): the Mixer fits its pages again. */
  changed(): void;
}
export interface RackView {
  readonly slim: HTMLElement;
  readonly big: HTMLElement;
  /** The knobs that automation moves, where it has them now. */
  follow(): void;
  /** Meter frames do not change the rack's revision or require layout. */
  meter(values: readonly number[][] | null): void;
  /** Draw again from the state (the chosen strip or the page changed). */
  sync(): void;
  /** The units of a strip now. */
  units(strip: RackStrip): RackUnitView[];
  /** The chosen strip's rack's saved chain's name (null: none). */
  chainName(strip: RackStrip): string | null;
  /** How many units the chosen strip's rack has. */
  count(): number;
  /** The room the chosen strip's sends take under its units (0: it has none); 'tall': beside the channel list. */
  sendsHeight(form: 'tall' | 'short', gap: number): number;
  /** Set a shared channel's own control (a drag's moves one gesture, coalesced as an effect's knob is). */
  setShared(id: number, control: 'level' | 'pan' | 'lowCut', value: number, gesture: number): void;
  /** A movement of that control still on its way to the engine. */
  sharedPending(id: number, control: 'level' | 'pan' | 'lowCut'): number | undefined;
  /** A shared channel's Menu; `startRename` opens the caller's own field for its name. */
  sharedMenu(id: number, startRename: () => void): MenuItem[];
  /** Name a shared channel as typed. */
  rename(id: number, text: string): void;
  /** Any other edit of the shared channels. */
  shared(edit: SharedEdit): Promise<void>;
  /** The slim rack shows `rows` whole units at most (the rest scroll in its own list, with its More tab). */
  layoutSlim(rows: number): void;
  /** The Effects page's form ('tall': the strips listed at the left, fixed-height plates; 'short': the strips a row of
      keys across the top, the units in their slim one-row form) and the whole units its list shows. */
  layoutBig(form: 'tall' | 'short', rows: number): void;
}
/** The rows' geometry (styles/panels.css): a slim unit 42 high, 3 apart; an Effects page plate 96 high, 3 apart. */
export const RACK_ROWS = {slim: 42, big: 96, gap: 3};
/** What a zone needs besides its list (px): the slim rack's padding, head and foot; the Effects page's in each form. */
export const RACK_FRAME = {slim: 12 + 28 + 10 + 14, tall: 16 + 36 + 12 + 8, short: 8 + 28 + 12 + 36 + 12 + 8};
/** The empty line's height. */
const EMPTY_H = 32;
/** The list's height for `n` units showing at most `rows` of them, each `row` high (the More tab under it when the rest
    scroll). */
export function listHeight(n: number, rows: number, row: number): number {
  if (!n) return EMPTY_H;
  const shown = Math.max(1, Math.min(n, rows));
  return shown * row + (shown - 1) * RACK_ROWS.gap + (n > shown ? MORE_H : 0);
}

export const stripKey = (s: RackStrip): string => s.kind === 'track' || s.kind === 'shared' ? s.kind + s.track : s.kind;
const same = (a: RackStrip, b: RackStrip): boolean => stripKey(a) === stripKey(b);

// ===== Values as the engine prints them (rust/instrument/src/rack.rs; the fake host's rackText): while a knob turns the
// page prints its value itself, then the engine's `text` comes back.
const trim = (v: number, p: number): string => String(Number(v.toFixed(p)));
const MINUS = '−';
export function rackText(d: RackDisplay, v: number): string {
  switch (d.kind) {
    case 'hz': return v >= 1000 ? trim(v / 1000, 1) + ' kHz' : v >= 100 ? Math.round(v) + ' Hz' : trim(v, 2) + ' Hz';
    case 'seconds': return trim(v, 1) + ' s';
    case 'ms': { const ms = v * d.scale; return ms >= 10 ? Math.round(ms) + ' ms' : trim(ms, 1) + ' ms'; }
    case 'db': { const r = Math.round(v * 10) / 10; return r > 0 ? '+' + r.toFixed(1) : r < 0 ? MINUS + (-r).toFixed(1) : '0.0'; }
    case 'ratio': return trim(v, 1) + ':1';
    case 'percent': { const p = Math.round((v - d.from) / (d.to - d.from) * 100); return String(p === 0 ? 0 : p); }
    default: return d.suffix ? trim(v, 1) + ' ' + d.suffix : trim(v, 2);
  }
}
/** Typed text to the engine's unit (NaN when it is not a value): "0.4", "2 kHz", "20 ms", "−3", "3:1", "40". */
function rackParse(p: RackParam, text: string): number {
  const t = text.trim().replace(MINUS, '-').toLowerCase(), n = parseFloat(t);
  if (!Number.isFinite(n)) return NaN;
  const d = p.display;
  switch (d.kind) {
    case 'hz': return /khz/.test(t) || /k$/.test(t) ? n * 1000 : n;
    case 'seconds': return /ms/.test(t) ? n / 1000 : n;
    case 'ms': return (/\bs$/.test(t) && !/ms/.test(t) ? n * 1000 : n) / d.scale;
    case 'percent': return d.from + n / 100 * (d.to - d.from);
    default: return n;
  }
}
/** A knob's travel over a parameter: logarithmic for a time or a frequency spanning more than 20:1, else straight. */
export function travel(p: RackParam): {pos(v: number): number; val(u: number): number} {
  const k = p.display.kind, log = (k === 'hz' || k === 'seconds' || k === 'ms') && p.min > 0 && p.max / p.min >= 20;
  if (log) { const a = Math.log(p.min), b = Math.log(p.max); return {pos: v => (Math.log(Math.max(p.min, v)) - a) / (b - a), val: u => Math.exp(a + u * (b - a))}; }
  const span = p.max - p.min || 1;
  return {pos: v => (v - p.min) / span, val: u => p.min + u * span};
}
// Keep the panel small. Explain the sound on focus and hover in the existing display.
const PARAM_HELP: Record<string, string> = {
  threshold_db: 'Lower to compress more of the sound',
  ratio: 'Higher ratios hold peaks down more',
  attack: 'Slower lets the first hit through',
  release: 'How fast the volume recovers',
  makeup_db: 'Match the volume with the effect off',
  knee_db: 'Higher softens the onset of compression',
  range_db: 'Maximum gain reduction',
  key_highpass: 'Ignore low notes when detecting peaks',
  key_lowpass: 'Ignore highs when detecting peaks',
  key_gain_db: 'Adjust detector sensitivity',
  key_decay: 'How long the detector holds a peak',
  push_db: 'Boost before limiting',
  ceiling_db: 'Peak limit here, before later stages',
  mix: 'Blend original and processed sound',
};
const EFFECT_HELP: Record<string, string> = {
  eq: 'Shape the tone at this point in the chain',
  compressor: 'Even out louder and quieter passages',
  limiter: 'Catch peaks at this point in the chain',
  saturation: 'Add harmonics and soften peaks',
  tape: 'Add warmth and subtle pitch movement',
  amp: 'Drive an amp and speaker cabinet',
  crush: 'Add grain by reducing resolution',
  phaser: 'Sweep notches through the sound',
  flanger: 'Add a sweeping, metallic echo',
  chorus: 'Layer gently detuned copies',
  tremolo: 'Pulse the volume',
  rotary: 'Simulate a rotating speaker',
  envelope_filter: 'Move a filter with each note’s attack',
  delay: 'Repeat the sound in echoes',
  plate: 'Add a smooth, bright reverb tail',
  spring: 'Add a bouncing, metallic reverb',
  reverb: 'Place the sound in a room',
  width: 'Narrow or widen the stereo image',
};
const optionLabel = (o: RackOption): string => o.name.replace(/_/g, ' ').replace(/^./, c => c.toUpperCase());
const SAID: Record<string, string> = {rms: 'RMS'};
const choiceLabel = (v: number | string | boolean): string => typeof v === 'boolean' ? (v ? 'On' : 'Off') : SAID[String(v)] ?? String(v).replace(/_/g, ' ').replace(/^./, c => c.toUpperCase());
/** A refusal in its forms (hints are shortened, never cut): as said, its first sentence, its words before a colon. */
export function refusal(text: string): Words {
  const forms = [text], first = text.split(/(?<=[.!?])\s/)[0];
  if (first !== text) forms.push(first);
  const head = first.split(':')[0];
  if (head !== first) forms.push(head.endsWith('.') ? head : head + '.');
  return result(...forms);
}
const reduce = (): boolean => matchMedia('(prefers-reduced-motion: reduce)').matches;
const MOTION_MS = 140;

// ===== The state: the newest of the state lane's and the last reply's (by revision).
let replied: RackState | null = null;
export function racks(): RackState | null {
  const lane = desktopSnapshot.racks ?? null;
  if (!replied) return lane;
  if (!lane || replied.revision > lane.revision) return replied;
  replied = null; return lane;
}
/** The song's shared channels, in the Mixer's order. */
export const sharedChannels = (): readonly SharedChannel[] => racks()?.shared ?? [];
/** The strip can send to the shared channels. */
const sendsFrom = (strip: RackStrip): boolean => strip.kind === 'track' || strip.kind === 'drums';
/** Knobs in a row of sends (styles/panels.css): under the units' own four, and three beside the channel list. */
const SENDS_ROW = {short: 4, tall: 3};
/** A shared channel's name as typed (the tracks' rules), or null for nothing. */
export const cleanChannelName = (text: string): string | null => cleanTrackName(text, -1);
export function rackOf(strip: RackStrip): RackStripView | null { return racks()?.strips.find(s => same(s.strip, strip)) ?? null; }

export function connectRack(host: RackHost): RackView {
  // The website: adding an effect or loading a chain is the app's; its controls lead to the plate.
  const door = desktopCapabilities.effects ? null : () => { openGetApp(); };
  const views = new Set<() => void>(), redraw = () => { for (const fn of [...views]) fn(); host.changed(); };
  const took = (r: RackState) => { const now = racks(); if (!now || r.revision >= now.revision) replied = r; redraw(); };
  // A refusal: the engine's sentence as it is, in a toast (the app's notices) and on the Mixer's display.
  const refuse = (error: unknown) => {
    const text = String((error as Error)?.message ?? error).replace(/^Error:\s*/, '');
    redraw(); host.say(refusal(text));
    const first = text.split(/(?<=[.!?])\s/)[0];
    toast(formsText(text, first), {key: 'mixer-rack', ms: 6000});
  };
  const act = (action: RackAction, gesture?: number | null): Promise<void> => desktopRack(action, gesture ?? null).then(took, refuse);

  // ===== A knob's moves: one request in flight per parameter, the newest value sent when it answers; the value shown
  // meanwhile is the page's own.
  const pending = new Map<string, number>();
  const lanes = new Map<string, {busy: boolean; queued: number | null; gesture: number; make(value: number): RackAction}>();
  const laneKey = (strip: RackStrip, unit: string, param: string) => stripKey(strip) + '/' + unit + '/' + param;
  function sendValue(k: string, value: number, gesture: number, make: (value: number) => RackAction) {
    pending.set(k, value);
    const lane = lanes.get(k) ?? {busy: false, queued: null, gesture, make};
    lanes.set(k, lane); lane.queued = value; lane.gesture = gesture;
    if (!lane.busy) pump(k);
  }
  const sharedKey = (id: number, what: string) => 'shared' + id + '/' + what;
  function sendShared(k: string, edit: (value: number) => SharedEdit, value: number, gesture: number) {
    sendValue(k, value, gesture, v => ({kind: 'shared', edit: edit(v)}));
  }
  function sendSet(strip: RackStrip, unit: string, param: string, value: number, gesture: number) {
    sendValue(laneKey(strip, unit, param), value, gesture, v => ({kind: 'set', strip, unit, param, value: v}));
    // The engine holds a drag over recorded movement until it lets go.
    if (strip.kind === 'track') { turned.add(gesture); whenLetGo(letGo); }
  }
  const turned = new Set<number>();
  function letGo() {
    if ([...lanes.values()].some(lane => lane.queued != null)) { setTimeout(letGo, 16); return; }
    for (const gesture of turned) void desktopRack({kind: 'letGo'}, gesture).then(took, refuse);
    turned.clear();
  }
  function pump(k: string) {
    const lane = lanes.get(k); if (!lane) return;
    if (lane.queued == null) { lanes.delete(k); pending.delete(k); redraw(); return; }
    const value = lane.queued; lane.queued = null; lane.busy = true;
    void desktopRack(lane.make(value), lane.gesture)
      .then(r => { const now = racks(); if (!now || r.revision >= now.revision) replied = r; }, refuse)
      .finally(() => { lane.busy = false; pump(k); });
  }

  // ===== The ⋯ sheet: the unit's other controls and its options, its Turn off and Remove. One open at a time.
  let sheet: {el: HTMLElement; strip: RackStrip; unit: string; opener: HTMLElement; syncs: (() => void)[]; close(back: boolean): void} | null = null;
  function openSheet(strip: RackStrip, u: RackUnitView, opener: HTMLElement) {
    if (sheet) { const was = sheet.unit === u.id && same(sheet.strip, strip); sheet.close(false); if (was) return; }
    const info = host.chosen(), syncs: (() => void)[] = [];
    const box = h('div', 'rk-sheet-box');
    const title = h('span', 'rk-sheet-title', u.name);
    const close = iconKey('close', 'Close', {compact: true});
    box.append(h('div', 'rk-sheet-head', title, close));
    if (u.options.length) {
      const opts = h('div', 'rk-sheet-opts');
      for (const o of u.options) opts.append(optionPicker(strip, u, o, syncs, true));
      box.append(opts);
    }
    const rest = u.params.filter(p => p.front == null || p.front >= 4);
    if (rest.length) { const grid = h('div', 'rk-sheet-knobs'); for (const p of rest) grid.append(paramKnob(strip, u.id, p, 'standing', syncs)); box.append(grid); }
    const onKey = h('div', 'rk-sheet-foot');
    const turn = key(u.on ? 'Turn off' : 'Turn on', {compact: true, run: () => void act({kind: 'setOn', strip, unit: u.id, on: !unitNow(strip, u.id)?.on})});
    const remove = key('Remove', {compact: true, danger: true, run: () => { sheet?.close(true); void act({kind: 'remove', strip, unit: u.id}); }});
    onKey.append(turn, remove); box.append(onKey);
    syncs.push(() => { const now = unitNow(strip, u.id); if (now) turn.querySelector('.kit-label')!.textContent = now.on ? 'Turn off' : 'Turn on'; });
    const pop = h('div', 'kit kit-pop rk-sheet', box);
    inked(pop, info.ink, info.pair);
    pop.setAttribute('role', 'dialog'); pop.setAttribute('aria-label', info.name + ' ' + u.name); pop.setAttribute('popover', 'manual'); pop.tabIndex = -1;
    // The deal's tokens as the panel's (the sheet lives in the page's top layer, outside the panel).
    const shellRoot = opener.closest<HTMLElement>('.kit');
    if (shellRoot) for (const prop of ['--deal-on', '--deal-on-pair']) { const v = getComputedStyle(shellRoot).getPropertyValue(prop); if (v) pop.style.setProperty(prop, v); }
    document.body.append(pop);
    try { pop.showPopover(); } catch (_) { /* no popover support: fixed over the page all the same */ }
    const place = () => {
      const r = opener.getBoundingClientRect(), m = pop.getBoundingClientRect(), W = innerWidth, H = innerHeight;
      let left = r.right - m.width, top = r.bottom + 4;
      if (top + m.height > H - 8) top = r.top - 4 - m.height;
      pop.style.left = Math.round(Math.max(8, Math.min(left, W - 8 - m.width))) + 'px';
      pop.style.top = Math.round(Math.max(8, Math.min(top, H - 8 - m.height))) + 'px';
    };
    place();
    const outside = (e: PointerEvent) => { const t = e.target as Node; if (!pop.contains(t) && !opener.contains(t) && !(t as Element).closest?.('.kit-pop')) me.close(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); me.close(true); } };
    pop.addEventListener('keydown', esc);
    addEventListener('pointerdown', outside, true); addEventListener('resize', place);
    opener.classList.add('lit'); opener.setAttribute('aria-expanded', 'true');
    const me = {el: pop, strip, unit: u.id, opener, syncs, close(back: boolean) {
      if (sheet !== me) return; sheet = null;
      removeEventListener('pointerdown', outside, true); removeEventListener('resize', place);
      try { pop.hidePopover(); } catch (_) { /* not shown */ }
      pop.remove(); opener.classList.remove('lit'); opener.setAttribute('aria-expanded', 'false');
      if (back && opener.isConnected) opener.focus({preventScroll: true});
    }};
    close.addEventListener('click', () => me.close(true));
    sheet = me;
    (pop.querySelector<HTMLElement>('.kit-knob, .kit-picker') || pop).focus({preventScroll: true});
  }
  const unitNow = (strip: RackStrip, id: string): RackUnitView | null => rackOf(strip)?.units.find(u => u.id === id) ?? null;
  const paramNow = (strip: RackStrip, unit: string, param: string): RackParam | null => unitNow(strip, unit)?.params.find(p => p.key === param) ?? null;

  // ===== Controls
  // The knobs a lane may have: those it has now, and had last time, are drawn again as the song plays.
  interface Ride {el: HTMLElement; held(): boolean; sync(): void}
  const rides = new Set<Ride>();
  let tidying = false;
  /** A knob drawn: once its rack is, the ones it replaced go (an unmounted Mixer keeps its own). */
  function ride(r: Ride) {
    rides.add(r);
    if (tidying) return;
    tidying = true;
    queueMicrotask(() => {
      tidying = false;
      for (const x of rides) if (!x.el.isConnected && !slim.contains(x.el) && !big.contains(x.el)) rides.delete(x);
    });
  }
  function follow() {
    for (const r of [...rides]) {
      if (!r.el.isConnected) rides.delete(r);
      else if (r.held() || r.el.classList.contains('follows')) r.sync();
    }
  }
  function paramKnob(strip: RackStrip, unit: string, p0: RackParam, setting: 'standing' | 'compact', syncs: (() => void)[]): HTMLElement {
    const k = laneKey(strip, unit, p0.key);
    const p = () => paramNow(strip, unit, p0.key) ?? p0, scale = () => travel(p());
    const kn = knob({label: p0.label, min: 0, max: 1, setting, gesture: nextGesture,
      disabled: () => !unitNow(strip, unit)?.on,
      read: () => { const q = p(), led = laneNow(stripKey(strip), 'fx:' + unit + '.' + p0.key);
        if (led != null) return {value: led, text: rackText(q.display, scale().val(led)), follows: true};
        const v = pending.get(k) ?? q.value; return {value: scale().pos(v), text: pending.has(k) ? rackText(q.display, v) : q.text}; },
      input: (u, g) => sendSet(strip, unit, p0.key, scale().val(u), g),
      reset: g => sendSet(strip, unit, p0.key, p().default, g),
      parse: text => { const v = rackParse(p(), text); return Number.isFinite(v) ? scale().pos(Math.min(p().max, Math.max(p().min, v))) : NaN; }});
    kn.el.dataset.param = p0.key;
    ride({el: kn.el, held: () => laneNow(stripKey(strip), 'fx:' + unit + '.' + p0.key) != null, sync: kn.sync});
    kn.el.setAttribute('aria-label', unitNow(strip, unit)?.name + ' ' + p0.label.toLowerCase());
    const help = PARAM_HELP[p0.key];
    if (help) { kn.el.title = help; kn.el.setAttribute('aria-description', help); }
    kn.el.addEventListener('kit-touch', e => {
      const d = (e as CustomEvent).detail;
      if (!d) return;
      d.label = (unitNow(strip, unit)?.name ?? '') + ' ' + p0.label.toLowerCase();
      if (p0.display.kind === 'db') d.unit = 'dB';
      if (p0.display.kind === 'percent') d.unit = '%';
      d.hint = kn.el.classList.contains('follows') ? FOLLOWS : help ? [help, 'double-click resets'] : 'double-click resets';
    });
    syncs.push(kn.sync);
    return kn.el;
  }
  function optionPicker(strip: RackStrip, u: RackUnitView, o0: RackOption, syncs: (() => void)[], labelled: boolean): HTMLElement {
    const o = () => unitNow(strip, u.id)?.options.find(x => x.name === o0.name) ?? o0;
    const pk = picker<string>({label: u.name + ' ' + optionLabel(o0).toLowerCase(), compact: true, options: o0.choices.map(c => ({value: String(c), label: choiceLabel(c)})),
      value: () => String(o().value), disabled: () => !unitNow(strip, u.id)?.on,
      choose: v => { const c = o0.choices.find(x => String(x) === v); if (c !== undefined) void act({kind: 'setOption', strip, unit: u.id, option: o0.name, value: c}); }});
    pk.el.dataset.option = o0.name;
    syncs.push(pk.sync);
    return labelled ? h('div', 'rk-opt', h('span', 'rk-lab', optionLabel(o0)), pk.el) : pk.el;
  }

  // ===== The shared channels
  const shared = (edit: SharedEdit, gesture?: number) => act({kind: 'shared', edit}, gesture);
  async function addShared() {
    const had = new Set(sharedChannels().map(c => c.id));
    await shared({kind: 'add'});
    const added = sharedChannels().find(c => !had.has(c.id));
    if (!added) return;
    host.choose({kind: 'shared', track: added.id});
    host.say(result(`Added ${added.name}. Its send is on every track.`, `Added ${added.name}`));
  }
  const rename = (id: number, text: string) => {
    const name = cleanChannelName(text);
    if (name && name !== sharedChannels().find(c => c.id === id)?.name) void shared({kind: 'rename', id, name});
  };
  const sharedMenu = (id: number, startRename: () => void): MenuItem[] => [
    {label: 'Rename…', run: startRename}, '-',
    {label: 'Remove', danger: true, run: () => void shared({kind: 'remove', id})}];
  function sendKnob(info: RackStripInfo, c: SharedChannel, syncs: (() => void)[]): HTMLElement {
    const {strip} = info, k = sharedKey(c.id, 'send/' + stripKey(strip));
    const value = () => pending.get(k) ?? sharedChannels().find(x => x.id === c.id)?.sends?.[stripKey(strip)] ?? 0;
    const send = (v: number, gesture: number) => sendShared(k, to => ({kind: 'send', id: c.id, strip, value: to}), v, gesture);
    const kn = knob({label: c.name, min: 0, max: 1, step: .01, setting: 'compact', gesture: nextGesture,
      read: () => { const led = laneNow(stripKey(strip), 'send' + c.id), v = led ?? value(); return {value: v, text: Math.round(v * 100) + '%', follows: led != null}; },
      input: send, reset: g => send(0, g),
      parse: text => { const n = parseFloat(text); return Number.isFinite(n) ? Math.max(0, Math.min(100, n)) / 100 : NaN; }});
    kn.el.dataset.send = String(c.id);
    ride({el: kn.el, held: () => laneNow(stripKey(strip), 'send' + c.id) != null, sync: kn.sync});
    kn.el.setAttribute('aria-label', info.name + ' send to ' + c.name);
    kn.el.title = 'How much of ' + info.name + ' goes to ' + c.name;
    kn.el.addEventListener('kit-touch', e => {
      const d = (e as CustomEvent).detail;
      if (d) { d.label = info.name + ' to ' + c.name; d.hint = kn.el.classList.contains('follows') ? FOLLOWS : 'double-click resets'; }
    });
    syncs.push(kn.sync);
    return kn.el;
  }

  // ===== One zone (slim or big): the head and the units of the chosen strip.
  function zone(big: boolean): {el: HTMLElement; meter(values: readonly number[][] | null): void; layout(form: 'tall' | 'short', rows: number): void} {
    const meters: ((values: readonly number[][] | null) => void)[] = [];
    const z = h('div', 'rk-zone ' + (big ? 'rk-big' : 'rk-slim')); z.dataset.rack = big ? 'big' : 'slim';
    const lab = h('span', 'rk-lab rk-title');
    // The saved chains: the picker shows the rack's chain by name (its lamp: changed since); its Menu is the chains and
    // the rack's own actions.
    const NONE = '', OWN = '\u0000own';
    const chainItems = (): MenuItem[] => {
      const st = racks(), r = rackOf(host.chosen().strip), at = r?.chain ?? null, chains = st?.chains ?? [];
      const shipped = chains.filter(c => c.builtin), yours = chains.filter(c => !c.builtin);
      const target = host.chosen().strip;
      const load = (id: string) => () => void act({kind: 'load', strip: target, chain: id});
      const masters = shipped.filter(c => c.id.startsWith('master-'));
      const others = shipped.filter(c => !masters.includes(c));
      const group = (title: string, items: typeof shipped): MenuItem[] => items.length
        ? [{title}, ...items.map(c => ({label: c.name, checked: c.id === at, hint: c.description || undefined, run: load(c.id)}))] : [];
      const finishing = group('Mastering', masters), colour = group('Track effects', others);
      return [...(target.kind === 'master' ? [...finishing, ...colour] : [...colour, ...finishing]),
        ...(yours.length ? ['-' as const, {title: 'Yours'}, ...yours.map(c => ({label: c.name, checked: c.id === at, run: load(c.id),
          ...(libraryFilesHere() ? {context: () => chainContext(c)} : {})}))] : []),
        '-', {label: 'Save as…', disabled: !r?.units.length, run: () => saveAs()},
        ...(libraryFilesHere() ? [{label: 'Import chain…', run: () => { void importChain(); }}] : []),
        {label: 'Clear', danger: true, disabled: !r?.units.length, run: () => void act({kind: 'clear', strip: target})}];
    };
    /** One of your chains' own Menu: Rename…, Export as file…, Delete… (danger, last). */
    const chainContext = (c: {id: string; name: string}): MenuItem[] => [
      {label: 'Rename…', run: () => nameField('Rename chain', c.name, name => { if (name !== c.name) void renameChain(c.id, name).then(ok => { if (ok) host.say(result(`Renamed the chain “${name}”`, `Renamed “${name}”`)); }); })},
      {label: 'Export as file…', run: () => { void exportChain(c.id, c.name); }},
      '-',
      {label: 'Delete…', danger: true, run: () => { void notifyConfirm(`Delete the chain “${c.name}”?`, {detail: 'Songs that use it keep their effects. It goes to the Trash, so you can still get it back from there.', action: 'Delete'})
        .then(sure => { if (sure) void deleteChain(c.id, c.name); }); }}];
    // A rack whose chain is gone (deleted, or a song from elsewhere) still shows the name it was loaded under.
    const chainOptions = () => {
      const chains = racks()?.chains ?? [], r = rackOf(host.chosen().strip);
      const gone = r?.chain && !chains.some(c => c.id === r.chain) ? [{value: r.chain, label: r.name || 'Saved chain'}] : [];
      return [{value: NONE, label: !door && host.chosen().strip.kind === 'master' ? 'Mastering presets' : 'Saved chains'}, {value: OWN, label: 'Custom chain'}, ...chains.map(c => ({value: c.id, label: c.name})), ...gone];
    };
    const chainValue = () => { const r = rackOf(host.chosen().strip); return r?.chain ?? (r?.units.length ? OWN : NONE); };
    const chainPick = picker<string>({label: 'Saved chain', compact: !big, width: big ? 262 : 268, options: chainOptions(), value: chainValue, choose() {},
      lamp: () => !!rackOf(host.chosen().strip)?.changed, items: chainItems, ...(door ? {open: door, hint: ['saved chains: the desktop app', 'the desktop app']} : {})});
    chainPick.el.classList.add('rk-chain');
    function saveAs() {
      const strip = host.chosen().strip, names = new Set((racks()?.chains ?? []).map(c => c.name)), base = rackOf(strip)?.name ?? host.chosen().name + ' chain';
      let start = base;
      for (let n = 2; names.has(start); n++) start = base.replace(/ \d+$/, '') + ' ' + n;
      // The engine never saves over a chain: a name that is taken comes back numbered.
      nameField('Save chain as', start, name => void desktopRack({kind: 'saveAs', strip, name}).then(state => {
        took(state);
        const kept = rackOf(strip)?.name ?? name;
        host.say(result(`Saved the chain “${kept}”`, `Saved “${kept}”`));
      }, refuse));
    }
    /** A name typed in place of the picker (Save as…, Rename…): Return keeps it, Esc puts the picker back. */
    function nameField(label: string, start: string, done: (name: string) => void) {
      const f = field({label, search: false, value: () => start});
      f.el.classList.add('rk-chain-name');
      chainPick.el.hidden = true; chainPick.el.after(f.el);
      f.input.maxLength = 48; f.input.focus(); f.input.select();
      let over = false;
      const finish = (keep: boolean) => {
        if (over) return; over = true;
        const name = f.input.value.trim();
        f.el.remove(); chainPick.el.hidden = false; chainPick.el.focus({preventScroll: true});
        if (keep && name) done(name);
      };
      f.input.addEventListener('keydown', e => {
        if (e.key === 'Enter') { e.preventDefault(); finish(true); }
        else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); finish(false); }
      });
      f.input.addEventListener('blur', () => finish(true));
    }
    const add = key('Add', {compact: !big, icon: 'plusSmall', title: 'Add an effect'});
    add.classList.add('rk-add');
    add.setAttribute('aria-haspopup', 'menu');
    add.addEventListener('click', event => {
      if (door) { door(); return; }
      const st = racks(); if (!st || add.disabled) return;
      const target = host.chosen().strip;
      // Keep the catalog's original group name on the wire.
      openMenu(add, [...st.menu.flatMap(g => [{title: g.name === 'Colour' ? 'Color' : g.name}, ...g.units.map(u => ({label: u.name, hint: EFFECT_HELP[u.type], run: () => void act({kind: 'add', strip: target, type: u.type})}))]),
        {title: 'Shared'}, {label: 'Shared channel', hint: 'Effects that any track can send to', run: () => void addShared()}],
        {label: 'Add an effect', columns: 2, keyboard: event.detail === 0});
    });
    // A shared channel's own Menu.
    const own = iconKey('more', 'Shared channel', {compact: !big});
    own.classList.add('rk-channel'); own.setAttribute('aria-haspopup', 'menu'); own.hidden = true;
    own.addEventListener('click', event => {
      const {strip, name} = host.chosen();
      if (strip.kind !== 'shared') return;
      openMenu(own, sharedMenu(strip.track, () => nameField('Name of ' + name, name, text => rename(strip.track, text))), {label: name, keyboard: event.detail === 0});
    });
    const head = h('div', 'rk-head', lab, h('span', 'rk-spacer'), chainPick.el, add, own);
    // What the strip sends to each shared channel, in the units' own columns: after its effects and its fader.
    const sends = h('div', 'rk-sends'); sends.hidden = true;
    let sendsShape = '', sendSyncs: (() => void)[] = [];
    const drawSends = (info: RackStripInfo) => {
      const channels = sendsFrom(info.strip) ? sharedChannels() : [];
      const k = JSON.stringify([stripKey(info.strip), info.name, channels.map(c => [c.id, c.name])]);
      if (k !== sendsShape) {
        sendsShape = k; sendSyncs = []; sends.hidden = !channels.length;
        const knobs = h('div', 'rk-knobs', ...channels.map(c => sendKnob(info, c, sendSyncs)));
        sends.replaceChildren(h('span', 'rk-lab', 'Sends'), knobs);
      }
      for (const fn of sendSyncs) fn();
    };
    const units = h('div', 'rk-units'); units.setAttribute('role', 'list');
    // The units scroll in their own list (whole rows, the More tab under them) when the page cannot hold them all.
    const view = scroller(); view.el.classList.add('rk-list'); view.body.append(units);
    let form: 'tall' | 'short' = 'tall', rows = Infinity;
    const plates = () => big && form === 'tall';
    const fitList = () => {
      const n = rackOf(host.chosen().strip)?.units.length ?? 0;
      view.el.style.height = listHeight(n, rows, plates() ? RACK_ROWS.big : RACK_ROWS.slim) + 'px';
      view.el.classList.toggle('scrolls', n > rows);
      view.fit();
    };
    // The Effects page: the strips at its left (a list of rows, each with a lamp per unit: lit while it plays).
    const stripList = big ? h('div', 'rk-strips') : null;
    if (big) {
      const right = h('div', 'rk-right', head, view.el, sends);
      z.append(h('div', 'rk-left', h('span', 'rk-lab rk-col', 'Channels'), stripList!), right);
    } else z.append(head, view.el, sends);

    let shape = '', syncs: (() => void)[] = [], listKey = '';
    const syncStrips = () => {
      if (!stripList) return;
      const infos = host.strips(), chosen = host.chosen();
      const k = JSON.stringify(infos.map(i => [stripKey(i.strip), i.name, i.ink, (rackOf(i.strip)?.units ?? []).map(u => u.on)])) + stripKey(chosen.strip);
      if (k === listKey) return; listKey = k;
      const rows = infos.map(i => {
        const r = row({name: i.name, lit: () => same(i.strip, host.chosen().strip), choose: () => host.choose(i.strip)});
        inked(r.el, i.ink, i.pair); r.el.dataset.strip = stripKey(i.strip);
        const us = rackOf(i.strip)?.units ?? [], lamps = h('span', 'rk-lamps', ...us.map(u => h('i', 'lamp' + (u.on ? ' on' : ''))));
        lamps.setAttribute('aria-hidden', 'true');
        const main = r.el.querySelector('.main')!; main.append(lamps);
        main.setAttribute('aria-label', i.name + (us.length ? ', ' + us.length + (us.length === 1 ? ' effect' : ' effects') : ', no effects'));
        return r;
      });
      stripList.replaceChildren(list(rows, {label: 'Channels'}));
    };

    function draw() {
      const st = racks(), info = host.chosen(), r = rackOf(info.strip);
      inked(z, info.ink, info.pair);
      const master = info.strip.kind === 'master';
      lab.textContent = big ? 'Chain' : info.name + ' · effects';
      syncStrips();
      const full = !!st && !!r && r.units.length >= st.maxUnits;
      add.disabled = door ? false : !st || full;
      add.title = door ? 'Effects: in the desktop app' : full ? `A strip holds ${st!.maxUnits} effects` : 'Add an effect';
      chainPick.setOptions(chainOptions());
      // Rebuild only for structural changes.
      z.classList.toggle('short', big && form === 'short');
      // On/off and picker values sync in place. Rebuilding here lost keyboard focus on every bypass.
      const s = JSON.stringify([form, stripKey(info.strip), info.ink, info.name, r?.units.map(u => [u.id, u.type, u.options.map(o => o.name), u.params.length]) ?? []]);
      if (s !== shape && !drag) {
        const before = new Map<string, number>();
        if (shape && !reduce()) for (const el of units.querySelectorAll<HTMLElement>('.rk-unit')) before.set(el.dataset.unit!, el.getBoundingClientRect().top);
        const sameStrip = shape.startsWith(JSON.stringify([form, stripKey(info.strip)]).slice(0, -1));
        shape = s; syncs = []; meters.length = 0;
        units.replaceChildren(...(r?.units.length ? r.units.map((u, i) => unitEl(info.strip, u, i, r.units.length)) : [h('div', 'rk-empty',
          master && !door ? 'Choose a mastering preset or add an effect.'
            : info.strip.kind === 'shared' ? 'Add an effect, then turn up a track’s send.' : 'No effects on ' + info.name)]));
        // Quiet motion (at most 150 ms): a unit that moved slides from where it was, a new one fades in.
        if (before.size && sameStrip) for (const el of units.querySelectorAll<HTMLElement>('.rk-unit')) {
          const was = before.get(el.dataset.unit!), now = el.getBoundingClientRect().top;
          if (was == null) el.animate?.([{opacity: 0}, {opacity: 1}], {duration: MOTION_MS - 20, easing: 'ease-out'});
          else if (Math.abs(was - now) > 1) el.animate?.([{transform: `translateY(${was - now}px)`}, {transform: 'none'}], {duration: MOTION_MS, easing: 'ease-out'});
        }
      }
      own.hidden = info.strip.kind !== 'shared';
      drawSends(info);
      fitList();
      for (const fn of syncs) fn();
      chainPick.sync();
      if (sheet) { if (!unitNow(sheet.strip, sheet.unit) || !same(sheet.strip, host.chosen().strip)) sheet.close(false); else for (const fn of sheet.syncs) fn(); }
    }
    views.add(draw);

    // ===== A unit
    function unitEl(strip: RackStrip, u: RackUnitView, at: number, n: number): HTMLElement {
      const wide = plates();
      const el = h('div', 'rk-unit' + (wide ? ' big' : '')); el.dataset.unit = u.id; el.setAttribute('role', 'listitem');
      el.setAttribute('aria-label', u.name);
      const name = h('button', 'kit-key latch rk-name' + (wide ? '' : ' compact'), h('i', 'lamp'), h('span', 'kit-label', u.name));
      name.type = 'button'; name.dataset.kit = 'latch';
      name.title = 'Click to compare on and off. Drag to reorder.';
      const syncName = () => { const now = unitNow(strip, u.id); const on = !!now?.on; name.classList.toggle('lit', on); name.setAttribute('aria-pressed', String(on)); el.classList.toggle('off', !on); name.setAttribute('aria-label', u.name + (on ? ', on' : ', off')); };
      syncs.push(syncName);
      const knobs = h('div', 'rk-knobs');
      const fronts = u.params.filter(p => p.front != null).sort((a, b) => a.front! - b.front!).slice(0, 4);
      for (const p of fronts) knobs.append(paramKnob(strip, u.id, p, wide ? 'standing' : 'compact', syncs));
      for (let i = fronts.length; i < 4; i++) knobs.append(h('i', 'rk-slot'));
      const more = iconKey('more', u.name + ': every control', {compact: true});
      more.classList.add('rk-more'); more.setAttribute('aria-haspopup', 'dialog'); more.setAttribute('aria-expanded', 'false');
      more.addEventListener('click', () => openSheet(strip, unitNow(strip, u.id) ?? u, more));
      const screw = () => { const s = h('i', 'rk-screw'); s.setAttribute('aria-hidden', 'true'); return s; };
      // The large plate uses the detector picker's slot for feedback. Detector mode remains in ⋯.
      const dynamic = u.type === 'compressor' || u.type === 'limiter';
      const cut = dynamic ? h('span', 'rk-cut-value', '—') : null;
      if (cut) {
        const slot = strip.kind === 'track' ? strip.track : ENGINE_TRACKS + (strip.kind === 'master' ? 1 : 0);
        const shared = strip.kind === 'shared' ? strip.track : null;
        const bar = h('i', 'rk-cut-bar');
        bar.setAttribute('aria-hidden', 'true');
        bar.dataset.live = cut.dataset.live = '';
        name.append(bar);
        let previous: number | null | undefined;
        meters.push(values => {
          const db = shared == null ? values?.[slot]?.[at] : values && desktopSnapshot.audio?.shared?.find(c => c.id === shared)?.reductionsDb[at];
          const value = db != null && Number.isFinite(db) && !el.classList.contains('off') ? Math.round(db * 10) / 10 : null;
          if (previous === value) return;
          previous = value;
          cut.textContent = value == null ? '—' : rackText({kind: 'db'}, -value) + ' dB';
          bar.style.transform = 'scaleX(' + Math.min(1, (value ?? 0) / 12) + ')';
        });
      }
      if (wide) {
        // A plate of one height: its name, at most one chooser (its primary option, the state's first: a phaser's
        // stages, an amp's cabinet, a saturation's curve); the rest of its options and Remove are behind ⋯.
        const left = h('div', 'rk-side', name);
        if (cut) left.append(h('div', 'rk-cut', h('span', 'rk-lab', 'Reduction'), cut));
        else if (u.options[0]) left.append(optionPicker(strip, u, u.options[0], syncs, true));
        el.append(screw(), left, knobs, h('div', 'rk-keys', more), screw());
      } else el.append(screw(), name, knobs, more, screw());
      // Right-click: the unit's own Menu.
      contextMenu(el, () => {
        const now = unitNow(strip, u.id), list = rackOf(strip)?.units ?? [], i = list.findIndex(x => x.id === u.id);
        return [{label: 'Move up', disabled: i <= 0, run: () => void act({kind: 'move', strip, from: i, to: i - 1})},
          {label: 'Move down', disabled: i < 0 || i >= list.length - 1, run: () => void act({kind: 'move', strip, from: i, to: i + 1})},
          {label: now?.on ? 'Turn off' : 'Turn on', run: () => void act({kind: 'setOn', strip, unit: u.id, on: !now?.on})},
          '-', {label: 'Remove', danger: true, run: () => void act({kind: 'remove', strip, unit: u.id})}];
      }, {label: u.name});
      grab(name, el, strip, u, at, n);
      return el;
    }

    // ===== Drag a unit by its name key to a new place: a press switches it, a move of 4 px or more drags it. The others
    // stay; a marker in the selection ink shows where it lands; the display says it.
    function grab(name: HTMLButtonElement, el: HTMLElement, strip: RackStrip, u: RackUnitView, from: number, n: number) {
      // The press's moves and its release are followed on the window (a pointer captured by a key that the others slide
      // under is not always given back its release).
      let start: {x: number; y: number; id: number} | null = null, moved = false;
      const move = (e: PointerEvent) => {
        if (!start || e.pointerId !== start.id) return;
        const dy = e.clientY - start.y;
        if (!moved && Math.hypot(e.clientX - start.x, dy) < 4) return;
        if (!moved) { moved = true; if (n < 2) return; begin(el, u, from); }
        if (drag) follow(dy);
      };
      const end = (e: PointerEvent, cancel: boolean) => {
        if (!start || e.pointerId !== start.id) return;
        start = null;
        removeEventListener('pointermove', move, true); removeEventListener('pointerup', up, true); removeEventListener('pointercancel', off, true); removeEventListener('blur', lost);
        if (drag) {
          const to = drag.to, moves = !cancel && to !== from;
          // Moving: the units stay where the drag left them until the engine's answer draws them there (no jump back).
          finishDrag(moves);
          if (moves) void act({kind: 'move', strip, from, to}).then(() => { for (const x of units.querySelectorAll<HTMLElement>('.rk-unit')) { x.style.transform = ''; x.style.transition = ''; } });
        }
      };
      const up = (e: PointerEvent) => end(e, false), off = (e: PointerEvent) => end(e, true);
      const lost = () => { if (start) end({pointerId: start.id} as PointerEvent, true); };
      name.addEventListener('pointerdown', e => {
        if (e.button !== 0) return;
        start = {x: e.clientX, y: e.clientY, id: e.pointerId}; moved = false;
        addEventListener('pointermove', move, true); addEventListener('pointerup', up, true); addEventListener('pointercancel', off, true); addEventListener('blur', lost);
      });
      // A press (no move), Space or Return: on or off.
      name.addEventListener('click', e => { if (moved) { e.preventDefault(); moved = false; return; } const now = unitNow(strip, u.id); if (now) void act({kind: 'setOn', strip, unit: u.id, on: !now.on}); });
    }
    let drag: {el: HTMLElement; from: number; to: number; layout: {el: HTMLElement; top: number; h: number}[]; gap: number; marker: HTMLElement; name: string} | null = null;
    // The others close up around an open slot where it would land (each slides there in MOTION_MS), the lifted unit
    // follows the pointer over them, and the marker in the selection ink sits on the open slot's top edge.
    function begin(el: HTMLElement, u: RackUnitView, from: number) {
      const all = [...units.querySelectorAll<HTMLElement>('.rk-unit')], base = units.getBoundingClientRect().top;
      const gap = parseFloat(getComputedStyle(units).rowGap) || 0;
      const layout = all.map(x => { const r = x.getBoundingClientRect(); return {el: x, top: r.top - base, h: r.height}; });
      const marker = h('i', 'rk-marker'); marker.setAttribute('aria-hidden', 'true');
      units.append(marker);
      el.classList.add('lifted');
      if (!reduce()) for (const x of all) if (x !== el) x.style.transition = `transform ${MOTION_MS - 20}ms ease-out`;
      drag = {el, from, to: from, layout, gap, marker, name: u.name};
      follow(0);
    }
    function follow(dy: number) {
      if (!drag) return;
      const {el, layout, gap, from} = drag;
      // It stays inside the rack's list (its first slot to its last).
      const me = layout[from], last = layout[layout.length - 1];
      dy = Math.max(-me.top, Math.min(last.top + last.h - me.h - me.top, dy));
      el.style.transform = `translateY(${dy}px)`;
      const mid = me.top + dy + me.h / 2;
      const others = layout.filter(l => l.el !== el);
      // Where it lands: past every other unit whose middle (in its place without it) is above its middle.
      let y = 0, to = 0;
      const packed = others.map(l => { const at = y; y += l.h + gap; return at; });
      for (let i = 0; i < others.length; i++) if (mid > packed[i] + others[i].h / 2) to = i + 1;
      drag.to = to;
      // The order it would make: the others, an open slot of its height at `to`.
      let at = 0, slot = 0;
      others.forEach((l, i) => { if (i === to) { slot = at; at += me.h + gap; } l.el.style.transform = `translateY(${at - l.top}px)`; at += l.h + gap; });
      if (to >= others.length) slot = at;
      drag.marker.style.top = Math.round(slot - gap / 2 - 1) + 'px';
      const total = others.length + 1;
      host.moving({name: drag.name.toLowerCase(), to: to === 0 ? 'first' : to === total - 1 ? 'last' : 'at ' + (to + 1)});
    }
    function finishDrag(keep = false) {
      if (!drag) return;
      if (!keep) for (const l of drag.layout) { l.el.style.transform = ''; l.el.style.transition = ''; }
      drag.el.classList.remove('lifted'); drag.marker.remove();
      drag = null; host.moving(null);
    }
    return {el: z, meter(values) { for (const paint of meters) paint(values); }, layout(f: 'tall' | 'short', r: number) { const was = form; form = f; rows = r; if (was !== f) draw(); else fitList(); }};
  }

  const slimZone = zone(false), bigZone = zone(true), slim = slimZone.el, big = bigZone.el;
  let lastRevision = -1;
  desktopSubscribe(snap => { const r = snap.racks; if (!r || r.revision === lastRevision) return; lastRevision = r.revision; redraw(); });
  return {
    slim, big,
    sync: redraw, follow,
    meter(values) {
      if (!slim.hidden || !values) slimZone.meter(values);
      if (!big.hidden || !values) bigZone.meter(values);
    },
    units: strip => rackOf(strip)?.units ?? [],
    chainName: strip => rackOf(strip)?.name ?? null,
    count: () => rackOf(host.chosen().strip)?.units.length ?? 0,
    sendsHeight(form, gap) {
      const n = sendsFrom(host.chosen().strip) ? sharedChannels().length : 0, rows = Math.ceil(n / SENDS_ROW[form]);
      return rows ? gap + rows * RACK_ROWS.slim : 0;
    },
    setShared: (id, control, value, gesture) => sendShared(sharedKey(id, control), to => ({kind: 'set', id, control, value: to}), value, gesture),
    sharedPending: (id, control) => pending.get(sharedKey(id, control)),
    shared: edit => shared(edit),
    sharedMenu, rename,
    layoutSlim: r => slimZone.layout('tall', r),
    layoutBig: (f, r) => bigZone.layout(f, r),
  };
}
