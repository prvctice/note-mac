/* The Mixer panel: the channel
   strips, docked in the split view (side-panel.ts) on the desktop and the website. It does not float (floats: false):
   its values are the main window's engine's. The rail's Mixer is its door (panel-doors.ts, wired in src/app.ts).

   Strips: a strip per track the song uses (Track 1 … Track 4 on the desktop, src/core/tracks.ts tracksShown; Track 1 and
   Track 2 on the website), the Drums (desktop, while the song has drums: the drums section's `strip`, drum_machine.rs
   DrumStrip, not a setting) and Master, hairlines between them. A strip for every track a song can use is built once;
   those past the song's count hide as the Drums strip does without drums, and show again as tracks are added (live, in
   a popped-out Mixer too: the bridge carries the count). Every strip has the same slots in the
   same places, so everything lines up across strips; a strip without a control keeps its slot empty:
     head    a flat chip in the strip's ink, the name (14/500), the instrument (12 muted)
     left    compact knobs High, Mid, Low, Low cut, Pan, Reverb from the top (Drums: Low cut, Pan and Reverb only,
             in their slots; Master: High, Mid, Low, Low cut), values printed in Helvetica without the unit; Mute and Solo latches and Reset anchored at the foot
             (Master shows input peak and limiter reduction in their place on the Mac)
     right   the fader and its meter over the full height, the level in a small matrix window at the foot, level with
             Reset
   Inks: each track strip in its pair's block ink from the live deal (NoteDeal.current.tracks), the Drums in its kit's
   selected pattern's ink, Master white; knob arcs, the fader's stripe, the meter and a lit Mute or Solo take it.

   A song's shared channels (desktop; none at first, added from the racks' Add) stand between the Drums and Master: Low
   cut, Pan, Mute, Solo, Reset and the fader, in white. They are the song's (snapshot.racks.shared) and are set through
   the rack command; a right-click or a double-click on the name names one, and each strip's sends to them are with its
   effects (mixer-rack.ts).

   Mute and Solo on a track strip are the Tracks band's (the looper's own mute and solo, which the band's headers show):
   toggling either place shows in the other at once. The Drums strip's are the song's drums strip's (a soloed track
   silences the drums unless they are soloed too).

   The engine is src/audio/mixer.ts's (the instrument's mixer): get(ch), set(ch, patch), reset(ch), meter(ch) and the
   note-mixer event {channel, values}; channels 'track0', 'track1', 'master'. The strips write through set() and follow
   note-mixer, so the engine is the one writer of the values. The drums write through the drum edit setStrip (the edits
   of one movement share an undo gesture) and show the machine the engine publishes. Until the engine has a mixer the
   strips are disabled and the display says why. The meters are read about twenty times a second only while the Mixer
   shows (docked), and not at all under reduced motion.

   The display: the EQ curve of one strip, the one used last (pressed, keys, the
   wheel on a chosen fader, which alone moves it: scrolling past a fader scrolls the panel; at rest and on opening, Master), in
   its ink, over the readout line naming it and its three gains (strip Track 1 · low −2.0 · mid 0.0 · high +1.5); the
   strips' own windows show their levels. The Drums strip has no EQ: then no curve, and the one-line display reads
   strip Drums · pan C. A touched control names itself with its strip (track 1 high, +1.5 dB) and says that a
   double-click resets it.

   Live (desktop): while
   the Mixer shows (docked, or in its own window) the engine analyses the shown strip (a track, or Master: the whole mix)
   in third-octave bands (rust/dsp spectrum.rs, a tap off the strip's output, Message spectrum; the meters lane brings it).
   Under the curve its bands stand as columns of lamps from the floor, in the strip's ink a step dimmer than the curve
   (flat lamps), on the curve's own 20 Hz–20 kHz axis; they rise at once and fall 30 dB a second. The readout row adds
   the strip's level (its peak, held 1.5 s) after its name. Silent, both go and the display is as it was. The Drums
   strip (no curve) gets the level only. The web host shows it too (its engine analyses the strip: docs/web/WEB-MIXER.md).

   Reverb is the strip's own send into the room (the desktop shell only, the web player's too). It is the same value
   as the track instrument's Reverb: the knob reads the engine's published preferences and sends the `mixer` message
   itself (in either window), so a drag is one undo step. Reset leaves it (effects are kept); a double-click is 0 %.

   Low cut is the strip's high-pass, 12 dB per octave, off until turned up, 20 to 400 Hz by equal ratios; sent and
   read as Reverb is, and Reset turns it off with the EQ.

   Ids (the tests' and anything else's): each strip section is data-channel=<ch>; each knob's slider is
   mixer-<ch>-<high|mid|low|lowCut|pan|reverb>, each fader's slider mixer-<ch>-level. */
import type {SidePanel, PanelContext, SidePanelHost} from '../side-panel.js';
import {h, knob, fader, field, latch, key, contextMenu, inked, FADER, FOOT, MORE_H, fmtDb, fmtPan} from '../kit.js';
import type {DisplayPart, TouchInfo, GraphicPainter, Words} from '../kit.js';
import {ENGINE_TRACKS, TRACK_COUNT, trackChannel, trackIds, trackName, trackLabel, tracksShown} from '../../core/tracks.js';
import {NoteDeal} from '../note-deal.js';
import {NoteInstruments} from '../../audio/audio-instruments.js';
import type {Instrument} from '../../core/instrument.js';
import type {LooperHost} from '../../record/looper-host.js';
import type {DrumMachine, DrumStripChange} from '../../platform/protocol.generated.js';
import {desktop, snapshot as desktopSnapshot, subscribe as desktopSubscribe, desktopDrum, desktopSend, fail} from '../../desktop/client.js';
import {asGesture, handGesture} from '../hand.js';
import {SPECTRUM_CENTRES} from '../../platform/protocol.generated.js';
import {stripOf, inkFor} from '../../drums/drum-model.js';
import {nextGesture} from '../../drums/drum-client.js';
import {serveBridge, bridgeClient} from '../panel-bridge.js';
import {connectRack, sharedChannels, stripKey, listHeight, RACK_ROWS, RACK_FRAME} from './mixer-rack.js';
import {desktopCapabilities} from '../../desktop/capabilities.js';
import {createFrameCap} from '../../core/frame-loop.js';
import {FOLLOWS, cutAt, laneNow, lanesMark} from '../automation.js';
import type {RackView} from './mixer-rack.js';
import type {RackStrip} from '../../platform/protocol.generated.js';

declare module '../side-panel.js' {
  interface SidePanelIds { mixer: true }
}

/** The note-mixer event's detail (src/audio/mixer.ts). */
interface MixerEventDetail { channel?: string; values?: object | null }
type Key = 'high' | 'mid' | 'low' | 'lowCut' | 'pan' | 'reverb';
/** The controls the page's mixer object does not keep: published and sent by the shell (desktop). */
type Extra = 'reverb' | 'lowCut';
/** shared: a shared channel's id. first: the name its controls were built with. */
interface Channel { id: string; name: string; track: number | null; drums?: boolean; shared?: number; first?: string }
interface Values { level: number; pan: number; low: number; mid: number; high: number; lowCut: number; reverb: number; mute: boolean; solo: boolean }
interface Strip {
  ch: Channel;
  el: HTMLElement;
  what: HTMLElement;
  ink: string;
  vals: Values;
  syncs: (() => void)[];
  level: ReturnType<typeof fader>;
  reset: HTMLButtonElement;
  meter: {rms: number; peak: number} | null;
  lamps: HTMLElement;
  /** Its knobs that a lane may have, each drawn again while one does. */
  rides: (() => void)[];
}
export interface MixerOptions {
  instrument: Pick<Instrument, 'mixer' | 'trackInstrument'>;
  /** A track's instrument by name (a panel window, which has no instrument catalog: the bridge's names). */
  instrumentName?(track: number): string;
  /** The looper's host: Mute and Solo on the track strips are its, and its publish shows them. */
  looperHost: Pick<LooperHost, 'looper' | 'subscribe'> | null;
  /** The side panel host: the meters run while the Mixer is docked. */
  host: Pick<SidePanelHost, 'shows' | 'subscribe'>;
  /** How many tracks the song uses now (a panel window: the bridge's count); else the looper's (tracksShown). */
  tracksInUse?(): number;
  /** A track's name (its own, else "Track N"; a panel window: the bridge's); else the looper's (trackLabel). */
  trackLabel?(track: number): string;
}
export interface MixerView {
  readonly el: HTMLElement;
  rest(): DisplayPart[];
  hint(): Words;
  /** The EQ curve of the strip touched last, or null for a strip without EQ (the Drums). */
  graphic(): ((g: GraphicPainter) => string) | null;
  onChange(fn: () => void): () => void;
  /** Read the engine again (the panel opens). */
  sync(): void;
  /** Back to Master's curve (the panel opens). */
  rested(): void;
  /** The page shown (desktop: 'mix' or 'effects'; the racks). */
  page(page: string | null): void;
  /** Counts the results and refusals said (a new one is shown over a touched control's own words). */
  saidCount(): number;
}
/** The Mixer's pages on the desktop: the strips (with the chosen strip's slim rack when there is room) and the racks. */
export const MIXER_PAGES = [{id: 'mix', title: 'Mix'}, {id: 'effects', title: 'Effects'}] as const;
/** The strips in their short rhythm (Mute and Solo first), as the slim rack sits under them (styles/panels.css). */
const STRIPS_SHORT = 324;
/** The least width the slim rack's row of units needs whole (its name key, four compact knobs with their values, ⋯). */
const SLIM_W = 560;
/** The Effects page's display in its tall form: its curve and live spectrum, at least this high. */
const FX_DISPLAY = 172;

const {FLOOR} = FADER;
const MINUS = '−';
const parseDb = (text: string): number => { const t = String(text).trim().replace(MINUS, '-').replace(/\s*dB$/i, ''); if (/^-?(inf|∞)$/i.test(t)) return FLOOR; return /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/.test(t) ? Number(t) : NaN; };
const parsePan = (text: string): number => { const t = String(text).trim().toUpperCase(); if (t === 'C' || t === '0') return 0; const m = t.match(/^([LR])\s*(\d+(?:\.\d+)?)$/); if (m) return (m[1] === 'L' ? -1 : 1) * Math.min(100, +m[2]) / 100; const n = Number(t); return Number.isFinite(n) ? Math.max(-1, Math.min(1, Math.abs(n) > 1 ? n / 100 : n)) : NaN; };
const DEFAULTS: Values = {level: 0, pan: 0, low: 0, mid: 0, high: 0, lowCut: 0, reverb: 0, mute: false, solo: false};
const fmtRoom = (v: number): string => Math.round(v * 100) + '%';
const parseRoom = (text: string): number => { const n = Number(String(text).trim().replace(/\s*%$/, '') || NaN); return Number.isFinite(n) ? Math.max(0, Math.min(100, n)) / 100 : NaN; };
/** The low cut's knob runs in steps: 0 is off, then 20 to 400 Hz by equal ratios. */
const CUT_STEPS = 50;
const cutHz = (step: number): number => step < 1 ? 0 : Math.round(20 * 20 ** ((Math.min(CUT_STEPS, step) - 1) / (CUT_STEPS - 1)));
const cutStep = (hz: number): number => hz < 20 ? 0 : 1 + Math.round(Math.log(Math.min(400, hz) / 20) / Math.log(20) * (CUT_STEPS - 1));
const fmtCut = (hz: number): string => hz ? String(Math.round(hz)) : 'Off';
const parseCut = (text: string): number => { const t = String(text).trim().replace(/\s*hz$/i, ''); if (/^off$/i.test(t)) return 0; const n = Number(t || NaN); return Number.isFinite(n) ? cutStep(n) : NaN; };
/** A strip's least height in its full rhythm (styles/panels.css): the page declares it (data-tall), and a shorter body
    makes the shell short (kit.ts, the kit's rule), where the strips take the short rhythm (Mute and Solo first). */
const FULL = 366;

/** The strips' EQ as the engine builds it (rust/src/mixer.rs BANDS, the one definition both engines read: the web mixer
    through note_mixer_band, the desktop's through note_core::mixer): a low shelf, a peak and a high shelf, RBJ biquads
    as Web Audio's (shelf slope 1). */
export const MIXER_EQ_BANDS = {low: {type: 'lowshelf', hz: 120}, mid: {type: 'peaking', hz: 1000, q: .8}, high: {type: 'highshelf', hz: 6000}} as const;
const EQ_RATE = 48000;

// Hold short peaks long enough to read. A missing meter never masquerades as zero.
export function peakHold(ms: number) {
  let peak = -Infinity, until = 0;
  return (value: number | null, now: number): number => {
    if (value == null || !Number.isFinite(value) && value !== -Infinity) { peak = -Infinity; until = 0; }
    else if (value >= peak || now >= until) { peak = value; until = now + ms; }
    return peak;
  };
}
/** One band's gain in dB at f (Hz). */
function bandDb(type: 'lowshelf' | 'peaking' | 'highshelf', f0: number, q: number, gain: number, f: number): number {
  if (Math.abs(gain) < 1e-6) return 0;
  const A = 10 ** (gain / 40), w0 = 2 * Math.PI * f0 / EQ_RATE, c = Math.cos(w0), sn = Math.sin(w0);
  let b0, b1, b2, a0, a1, a2;
  if (type === 'peaking') { const al = sn / (2 * q); [b0, b1, b2, a0, a1, a2] = [1 + al * A, -2 * c, 1 - al * A, 1 + al / A, -2 * c, 1 - al / A]; }
  else {
    const sA = 2 * Math.sqrt(A) * (sn / 2 * Math.SQRT2), lo = type === 'lowshelf' ? 1 : -1;
    b0 = A * ((A + 1) - lo * (A - 1) * c + sA); b1 = 2 * lo * A * ((A - 1) - lo * (A + 1) * c); b2 = A * ((A + 1) - lo * (A - 1) * c - sA);
    a0 = (A + 1) + lo * (A - 1) * c + sA; a1 = -2 * lo * ((A - 1) + lo * (A + 1) * c); a2 = (A + 1) + lo * (A - 1) * c - sA;
  }
  const w = 2 * Math.PI * f / EQ_RATE, mag = (x0: number, x1: number, x2: number) => (x0 + x1 * Math.cos(w) + x2 * Math.cos(2 * w)) ** 2 + (x1 * Math.sin(w) + x2 * Math.sin(2 * w)) ** 2;
  return 10 * Math.log10(mag(b0, b1, b2) / mag(a0, a1, a2));
}
/** The three bands and the low cut summed (dB) at f. */
export function eqDb(f: number, g: {low: number; mid: number; high: number; lowCut?: number}): number {
  const B = MIXER_EQ_BANDS;
  return (g.lowCut ? -10 * Math.log10(1 + (g.lowCut / f) ** 4) : 0) + bandDb(B.low.type, B.low.hz, 1, g.low, f) + bandDb(B.mid.type, B.mid.hz, B.mid.q, g.mid, f) + bandDb(B.high.type, B.high.hz, 1, g.high, f);
}
/** The curve on the display's lamp grid: one line of lamps across 20 Hz–20 kHz (log), over a quiet 0 dB line and the
    ±6 dB lines, the scale at the left, the bands marked along the foot (low · mid · high). */
/** The live spectrum's floor and top (dBFS per band) on the lamp rows: a band at LIVE_FLOOR lights none, LIVE_TOP all. */
export const LIVE_FLOOR = -60, LIVE_TOP = -6;
/** The live spectrum's lamps' strength against the curve's (1): a step dimmer, so the curve stays the line on top. */
export const LIVE_ALPHA = .34;
/** Each lamp column's band on the curve's axis (x0 … x0 + pw − 1, 20 Hz–20 kHz log): a band's columns are those whose
    frequency lies between its edges (the geometric middles between centres), less its last when it has three or more,
    so neighbouring bands stand apart; −1 outside the bands. Cached per width. */
const columnBands = new Map<number, Int8Array>();
function bandsOf(pw: number): Int8Array {
  let out = columnBands.get(pw); if (out) return out;
  const C = SPECTRUM_CENTRES, edge = (i: number) => i <= 0 ? C[0] / 2 ** (1 / 6) : i >= C.length ? C[C.length - 1] * 2 ** (1 / 6) : Math.sqrt(C[i - 1] * C[i]);
  out = new Int8Array(pw).fill(-1);
  for (let x = 0; x < pw; x++) {
    const f = 20 * 10 ** (3 * x / (pw - 1));
    for (let i = 0; i < C.length; i++) if (f >= edge(i) && f < edge(i + 1)) { out[x] = i; break; }
  }
  for (let x = 0; x < pw; x++) {
    const b = out[x]; if (b < 0 || (x + 1 < pw && out[x + 1] === b)) continue;
    let w = 0; for (let k = x; k >= 0 && out[k] === b; k--) w++;
    if (w >= 3) out[x] = -1;
  }
  if (columnBands.size > 8) columnBands.clear();
  columnBands.set(pw, out); return out;
}
function eqCurve(g: GraphicPainter, name: string, ink: string, gains: {low: number; mid: number; high: number; lowCut?: number}, live: readonly number[] | null = null): string {
  // The knobs reach ±12 dB. Keep detail near flat and give larger moves room too.
  const range = Math.max(Math.abs(gains.low), Math.abs(gains.mid), Math.abs(gains.high)) > 6 ? 12 : 6;
  const W = g.lampCols, H = g.lampRows, x0 = range === 6 ? 8 : 12, pw = W - x0, top = 1, bot = H - 6, mid = Math.round((top + bot) / 2), half = (bot - top) / 2;
  if (pw < 40 || bot - top < 8) return 'none';
  const fx = (f: number) => x0 + Math.round(Math.log10(f / 20) / 3 * (pw - 1));
  const line = (y: number, step: number) => { const out: number[] = []; for (let x = x0; x < W; x += step) out.push(x, y); return out; };
  const grid = [...line(Math.round(mid - half), 4), ...line(Math.round(mid + half), 4)];
  g.lamps(grid, g.white, .14); g.lamps(line(mid, 2), g.white, .28);
  // What is playing: each band a column of lamps from the floor (bot), under the grid's marks and the curve.
  let heights = '';
  if (live) {
    const cols = bandsOf(pw), rows = bot - top + 1, lit: number[] = [], per = new Array<number>(live.length).fill(0);
    for (let x = 0; x < pw; x++) {
      const b = cols[x]; if (b < 0) continue;
      const n = Math.max(0, Math.min(rows, Math.round((live[b] - LIVE_FLOOR) / (LIVE_TOP - LIVE_FLOOR) * rows)));
      per[b] = n;
      for (let r = 0; r < n; r++) lit.push(x0 + x, bot - r);
    }
    if (lit.length) g.lamps(lit, ink, LIVE_ALPHA);
    heights = ' live ' + per.join(',');
  }
  const word = (t: string, cx: number, cy: number, centre = false) => g.text(t, centre ? 2 * cx : 2 * cx, g.lampRow(cy) - 8, {centre});
  word('+' + range, 0, Math.round(mid - half) + 2); word('0', 0, mid + 2); word('−' + range, 0, Math.round(mid + half) + 2);
  const marks: number[] = [];
  for (const [band, n] of [['low', 'low'], ['mid', 'mid'], ['high', 'high']] as const) { const x = fx(MIXER_EQ_BANDS[band].hz); marks.push(x, bot + 2); word(n, x, H, true); }
  g.lamps(marks, g.white, .5);
  const curve: number[] = []; let prev: number | null = null;
  for (let x = x0; x < W; x++) {
    const f = 20 * 10 ** (3 * (x - x0) / (pw - 1)), y = Math.round(mid - Math.max(-range, Math.min(range, eqDb(f, gains))) / range * half);
    if (prev != null) for (let yy = Math.min(prev, y) + 1; yy < Math.max(prev, y); yy++) curve.push(x - 1, yy);
    curve.push(x, y); prev = y;
  }
  g.lamps(curve, ink);
  return `strip ${name} low ${fmtDb(gains.low)} mid ${fmtDb(gains.mid)} high ${fmtDb(gains.high)}${gains.lowCut ? ' low cut ' + gains.lowCut : ''}${heights}`;
}

let view: MixerView | null = null;

/** Build the strips (src/app.ts, once the side panel's host exists and before the panels register). */
export function connectMixer(o: MixerOptions): MixerView {
  const {instrument: host} = o, looper = () => o.looperHost?.looper || null;
  const api = () => host.mixer && typeof host.mixer.get === 'function' ? host.mixer : null;
  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  const listeners = new Set<() => void>(), changed = () => { for (const fn of [...listeners]) fn(); };
  // A strip per track a song can use (the desktop's four, the website's two), the drums (desktop), then Master; the
  // tracks past the song's count are hidden (inUse).
  const inUse = (): number => o.tracksInUse ? o.tracksInUse() : tracksShown(looper() as Parameters<typeof tracksShown>[0]);
  const CHANNELS: Channel[] = [
    ...trackIds(desktop ? ENGINE_TRACKS : TRACK_COUNT).map(t => ({id: trackChannel(t), name: trackName(t), track: t})),
    ...(desktop ? [{id: 'drums', name: 'Drums', track: null, drums: true}] : []), {id: 'master', name: 'Master', track: null},
  ];

  // ===== The drums' strip: the song's drum machine (none: no strip). Writes coalesce, one in flight at a time; the
  // edits of one movement (nothing for 600 ms between them) share an undo gesture.
  const drums = (): DrumMachine | null => desktop ? desktopSnapshot.drums?.machine ?? null : null;
  let drumGesture = 0, drumMoved = -Infinity, drumBusy = false, drumQueued: DrumStripChange | null = null;
  function sendDrums(change: DrumStripChange) {
    const now = performance.now();
    if (!drumGesture || now - drumMoved > 600) drumGesture = nextGesture();
    drumMoved = now; drumQueued = {...drumQueued, ...change};
    if (drumBusy) return;
    const next = drumQueued; drumQueued = null; drumBusy = true;
    void desktopDrum({kind: 'setStrip', change: next}, drumGesture).catch(fail).finally(() => { drumBusy = false; if (drumQueued) sendDrums({}); });
  }
  // ===== A strip's reverb and low cut: published with the engine's preferences, set by the engine's own mixer message
  // (the page's mixer object keeps level, pan and EQ only). A movement still on its way is not overwritten by an older
  // state.
  const publishedOf = (channel: string, k: Extra): number => {
    const mixer = desktopSnapshot.audio?.preferences?.mixer as Record<string, Partial<Record<Extra, unknown>> | undefined> | undefined;
    const value = mixer?.[channel]?.[k];
    return typeof value === 'number' ? value : 0;
  };
  const extraMoved = new Map<string, number>();
  const EXTRA_SETTLE_MS = 400;
  const since = (channel: string, k: Extra) => performance.now() - (extraMoved.get(channel + k) ?? -Infinity);
  function sendExtra(channel: string, k: Extra, value: number) {
    const strip = desktopSnapshot.configuration.mixerStrips.indexOf(channel);
    if (strip < 0) return;
    extraMoved.set(channel + k, performance.now());
    const gesture = handGesture();
    void desktopSend({type: 'mixer', strip, key: k, value, ...(gesture == null ? {} : {gesture})}).catch(fail);
  }
  /** Which of them a strip has: the Master has no send. */
  const extrasOf = (ch: Channel): readonly Extra[] => ch.id === 'master' ? ['lowCut'] : ['reverb', 'lowCut'];
  const enabled = (ch: Channel) => ch.drums ? !!drums() : ch.shared != null || !!api();
  /** The strips without an EQ of their own. */
  const plain = (ch: Channel) => !!ch.drums || ch.shared != null;
  // ===== A shared channel's strip. A press is one undo gesture; so are the wheel's moves with less than 600 ms between.
  let sharedGesture = 0, sharedMoved = -Infinity;
  function sendShared(id: number, patch: Partial<Values>) {
    const now = performance.now(), press = handGesture();
    if (press !== undefined) sharedGesture = press;
    else if (!sharedGesture || now - sharedMoved > 600) sharedGesture = nextGesture();
    sharedMoved = press === undefined ? now : -Infinity;
    for (const k of ['level', 'pan', 'lowCut'] as const) if (patch[k] !== undefined) rack?.setShared(id, k, patch[k], sharedGesture);
    if (patch.mute !== undefined) void rack?.shared({kind: 'mute', id, on: patch.mute});
    if (patch.solo !== undefined) void rack?.shared({kind: 'solo', id, on: patch.solo});
  }
  const write = (s: Strip, patch: Partial<Values>) => {
    Object.assign(s.vals, patch);
    if (s.ch.drums) sendDrums(patch as DrumStripChange);
    else if (s.ch.shared != null) sendShared(s.ch.shared, patch);
    else if (patch.reverb !== undefined) sendExtra(s.ch.id, 'reverb', patch.reverb);
    else if (patch.lowCut !== undefined) sendExtra(s.ch.id, 'lowCut', patch.lowCut);
    else api()?.set(s.ch.id, patch);
    changed();
  };

  // ===== Automation: where a lane has a control, null when none does. The strip keeps its own setting under it.
  const laneOf = (ch: Channel, k: Key): number | null => !desktop || (k !== 'pan' && k !== 'reverb' && k !== 'lowCut') ? null
    : laneNow(ch.track != null ? 'track' + ch.track : ch.shared != null ? 'shared' + ch.shared : ch.drums ? 'drums' : 'master', k);
  /** A control's value as it is heard. */
  const valueOf = (s: Strip, k: Key): number => {
    const u = laneOf(s.ch, k);
    return u == null ? s.vals[k] : k === 'pan' ? 2 * u - 1 : k === 'lowCut' ? cutAt(u) : u;
  };
  let lanesSeen: readonly unknown[] = [];
  function followLanes() {
    if (!showing()) return;
    const now = lanesMark(), had = lanesSeen;
    if (now.every((v, i) => v === had[i])) return;
    lanesSeen = now;
    if (!now[0] && !had[0]) return;
    for (const s of strips) if (!s.el.hidden) for (const fn of s.rides) fn();
    rack?.follow();
    changed();
  }

  // A track strip's name follows the track's (its own, else "Track N"): the title, and every label that says it.
  function named(s: Strip, name: string) {
    const was = s.ch.name;
    if (was === name) return;
    s.ch.name = name;
    for (const e of [s.el, ...s.el.querySelectorAll<HTMLElement>('[aria-label]')]) {
      const label = e.getAttribute('aria-label') || '';
      if (label === was || label.startsWith(was + ' ')) e.setAttribute('aria-label', name + label.slice(was.length));
      else if (label.startsWith('Reset ' + was)) e.setAttribute('aria-label', 'Reset ' + name + label.slice(6 + was.length));
    }
    const title = s.el.querySelector('.mx-name'); if (title) title.textContent = name;
    changed();
  }
  // ===== One strip.
  const strips: Strip[] = [];
  const meterText = (db: number) => Number.isFinite(db) ? (db <= FLOOR ? MINUS + Math.abs(db).toFixed(1) : fmtDb(db)) : '—';
  const masterPeak = h('strong', null, '—'), masterReduction = h('strong', null, '—');
  const holdInput = peakHold(1500), holdLimiter = peakHold(800);
  // The finished music's loudness since Play (ITU-R BS.1770): a reading only.
  const loudIntegrated = h('strong', null, '—'), loudShort = h('strong', null, '—'), loudPeak = h('strong', null, '—');
  function loudnessReadings(l: {integrated: number | null; shortTerm: number | null; truePeak: number | null} | null | undefined) {
    for (const [e, v] of [[loudIntegrated, l?.integrated], [loudShort, l?.shortTerm], [loudPeak, l?.truePeak]] as const) {
      const text = v == null ? '—' : v.toFixed(1).replace('-', MINUS);
      if (e.textContent !== text) e.textContent = text;
    }
  }
  /** Master's two empty knob slots: three small lines. */
  function loudnessCell(): HTMLElement {
    const line = (label: string, value: HTMLElement, help: string) => {
      const row = h('div', 'mx-loud-line', h('span', null, label), value);
      row.title = help;
      row.setAttribute('role', 'group');
      row.setAttribute('aria-label', help);
      return row;
    };
    const cell = h('div', 'mx-loud', line('LUFS', loudIntegrated, 'Integrated loudness since Play, in LUFS'),
      line('Short', loudShort, 'Short-term loudness over the last 3 seconds, in LUFS'),
      line('True', loudPeak, 'True peak since Play, in dBTP'));
    cell.dataset.live = '';
    return cell;
  }
  function outputReadings(peak: number | null, reduction: number | null) {
    const t = performance.now(), input = holdInput(peak, t), cut = holdLimiter(reduction, t);
    const pk = input > -90 ? meterText(input) : '—';
    const gr = meterText(-cut);
    if (masterPeak.textContent !== pk) masterPeak.textContent = pk;
    if (masterReduction.textContent !== gr) {
      masterReduction.textContent = gr;
      if (page === 'effects' && theChosen().ch.id === 'master') changed();
    }
    masterReduction.classList.toggle('working', cut >= .05);
  }
  let last: Strip | null = null;   // the strip touched last: the display's curve is its (at rest, Master)
  // The racks (desktop): the chosen strip's rack shows (the slim rack under the strips, the Effects page). It is the strip
  // used last, kept as the panel opens again (at first, Track 1); the Effects page's list chooses it too.
  let chosen: Strip | null = null, rack: RackView | null = null, page: 'mix' | 'effects' = 'mix';
  let saidCount = 0, said: {words: Words; until: number} | null = null, moving: {name: string; to: string} | null = null;
  const empty = () => { const e = h('div', 'mx-empty'); e.setAttribute('aria-hidden', 'true'); return e; };
  function build(ch: Channel): Strip {
    const el = h('section', 'mx-strip'); el.dataset.channel = ch.id; el.setAttribute('aria-label', ch.name);
    const chip = h('i', 'mx-chip'), name = h('span', 'mx-name', ch.name), what = h('span', 'mx-what');
    chip.setAttribute('aria-hidden', 'true');
    const lamps = h('span', 'mx-lamps'); lamps.setAttribute('aria-hidden', 'true'); lamps.hidden = true;
    const heading = h('button', 'mx-title', chip, name);
    heading.type = 'button';
    heading.title = desktop ? 'Select this channel for the display and effects' : 'Select this channel for the display';
    heading.setAttribute('aria-description', heading.title);
    el.append(h('div', 'mx-head', heading, what, lamps));
    const s = {ch, el, what, lamps, ink: NoteDeal.INK.white, vals: {...DEFAULTS}, syncs: [], rides: [], meter: null} as unknown as Strip;
    const off = () => !enabled(ch);
    // The knobs, four slots from the top.
    const knobs = h('div', 'mx-knobs');
    const dial = (k: Key, label: string) => {
      const pan = k === 'pan', room = k === 'reverb', cut = k === 'lowCut';
      const led = () => laneOf(ch, k);
      const kn = knob({label, min: room || cut ? 0 : pan ? -1 : -12, max: cut ? CUT_STEPS : room || pan ? 1 : 12, step: cut ? 1 : room || pan ? .01 : .5, bipolar: !room && !cut, setting: 'compact', disabled: off,
        read: () => { const v = valueOf(s, k), follows = led() != null; return cut ? {value: cutStep(v), text: fmtCut(v), follows} : {value: v, text: room ? fmtRoom(v) : pan ? fmtPan(v) : fmtDb(v), follows}; },
        input: v => write(s, {[k]: cut ? cutHz(v) : v} as Partial<Values>), reset: () => write(s, {[k]: 0} as Partial<Values>), parse: cut ? parseCut : room ? parseRoom : pan ? parsePan : parseDb});
      kn.el.id = 'mixer-' + ch.id + '-' + k; kn.el.setAttribute('aria-label', ch.name + ' ' + label.toLowerCase());
      // (A controller learns the fader, pan and EQ's bands.)
      if (eq && !room && !cut) kn.el.dataset.midiTarget = ch.id + '-' + k;
      if (!pan && !room && !cut) kn.el.dataset.unit = 'dB';
      const show = !cut ? kn.sync : () => { if (valueOf(s, k)) kn.el.dataset.unit = 'Hz'; else delete kn.el.dataset.unit; kn.sync(); };
      s.syncs.push(show);
      if (pan || room || cut) s.rides.push(() => { if (led() != null || kn.el.classList.contains('follows')) show(); });
      return kn.el;
    };
    const eq = !plain(ch);
    const own = ch.id !== 'master', send = own && ch.shared == null;
    knobs.append(eq ? dial('high', 'High') : empty(), eq ? dial('mid', 'Mid') : empty(), eq ? dial('low', 'Low') : empty(),
      ...(desktop ? [dial('lowCut', 'Low cut')] : []));
    if (ch.id === 'master' && desktopCapabilities.desktopApp) knobs.append(loudnessCell());
    else knobs.append(own ? dial('pan', 'Pan') : empty(), ...(desktop ? [send ? dial('reverb', 'Reverb') : empty()] : []));
    // Mute and Solo: a track's are the looper's (the Tracks band's), the drums' the song's drums strip's.
    const ms = h('div', 'mx-ms');
    if (ch.id !== 'master') {
      const t = ch.track;
      for (const [k, label] of [['mute', 'Mute'], ['solo', 'Solo']] as const) {
        const l = latch(label, {compact: true, disabled: off,
          on: () => t != null ? !!(k === 'mute' ? looper()?.muted(t) : looper()?.soloed(t)) : s.vals[k],
          set: v => { if (t != null) { const lp = looper(); if (k === 'mute') lp?.mute(t, v); else lp?.solo(t, v); changed(); } else write(s, {[k]: v} as Partial<Values>); }});
        l.el.setAttribute('aria-label', ch.name + ' ' + k);
        s.syncs.push(l.sync); ms.append(l.el);
      }
    } else if (desktopCapabilities.desktopApp) {
      // Use Master's two otherwise empty slots. Never label a pre-limiter sample peak as final true peak.
      const reading = (label: string, value: HTMLElement, help: string) => {
        const cell = h('div', 'mx-reading', h('span', null, label), h('span', null, value, ' dB'));
        cell.dataset.live = '';
        cell.title = help;
        cell.setAttribute('role', 'group');
        cell.setAttribute('aria-label', help);
        return cell;
      };
      ms.append(reading('Peak in', masterPeak, 'Sample peak entering the final limiter, held for 1.5 seconds'),
        reading('Limiter', masterReduction, 'Volume removed by the final limiter. If it stays active, lower Master.'));
    }
    const reset = key('Reset', {compact: true, run: () => {
      if (off()) return;
      if (plain(ch)) { write(s, {level: 0, pan: 0, ...(s.vals.lowCut ? {lowCut: 0} : {})}); syncStrip(s); return; }
      const m = api(); if (!m) return;
      if (s.vals.lowCut) { s.vals.lowCut = 0; sendExtra(ch.id, 'lowCut', 0); }
      m.reset(ch.id); pull(s); syncStrip(s); changed();
    }});
    reset.setAttribute('aria-label', 'Reset ' + ch.name);
    reset.title = plain(ch) ? 'Reset level and pan. Keep effects.' :
      ch.id === 'master' ? 'Reset level and EQ. Keep effects.' : 'Reset level, EQ and pan. Keep effects.';
    s.reset = reset;
    const left = h('div', 'mx-left', knobs, ms, h('div', 'mx-reset', reset));
    // The fader over the full height, its window at the foot.
    s.level = fader({label: ch.name + ' level', disabled: off,
      read: () => ({db: s.vals.level, text: fmtDb(s.vals.level)}),
      input: db => write(s, {level: db}), parse: parseDb,
      meter: () => s.meter ? {level: [s.meter.rms], peak: [s.meter.peak]} : {level: [-Infinity], peak: [-Infinity]}});
    if (eq) s.level.el.dataset.midiTarget = ch.id === 'master' ? 'master' : ch.id + '-level';
    s.level.el.querySelector<HTMLElement>('[role=slider]')!.id = 'mixer-' + ch.id + '-level';
    s.syncs.push(s.level.sync);
    el.append(h('div', 'mx-body', left, h('div', 'mx-right', s.level.el)));
    // A touched control names itself with its strip, in the strip's ink; knobs and the fader say a double-click resets.
    el.addEventListener('kit-touch', e => {
      const d = (e as CustomEvent<TouchInfo>).detail, t = e.target as HTMLElement; if (!d) return;
      // Its controls were labelled with the strip's first name ("Track 1 level"): the track's name now leads.
      const first = ch.track != null ? trackName(ch.track) : ch.first ?? ch.name;
      if (first !== ch.name && d.label.startsWith(first)) d.label = ch.name + d.label.slice(first.length);
      if (!d.label.toLowerCase().startsWith(ch.name.toLowerCase())) d.label = ch.name + ' ' + d.label;
      d.ink = s.ink;
      if (t.dataset.unit) d.unit = t.dataset.unit;
      if (t.matches('.kit-knob, .kit-fader')) {
        const band = (['low', 'mid', 'high'] as const).find(k => t.id.endsWith('-' + k));
        const hz = band && MIXER_EQ_BANDS[band].hz;
        const context = hz ? (hz >= 1000 ? hz / 1000 + ' kHz' : hz + ' Hz') :
          ch.id === 'master' ? 'Before master effects' : '';
        d.hint = t.classList.contains('follows') ? FOLLOWS : context ? [context + ' · double-click resets', context] : 'double-click resets';
      }
    });
    // Used (pressed, turned by keys or the wheel): the display's curve is this strip's. Hover and focus alone do not move it.
    const use = () => {
      if (chosen !== s) { chosen = s; rack?.sync(); }
      if (last !== s) { last = s; syncSelection(); changed(); }
    };
    heading.addEventListener('click', use);
    if (ch.shared != null) {
      const id = ch.shared;
      contextMenu(el.querySelector<HTMLElement>('.mx-head')!, () => rack!.sharedMenu(id, () => renameStrip(s)), {label: ch.name});
      heading.addEventListener('dblclick', e => { e.preventDefault(); renameStrip(s); });
      heading.title += '. Double-click to rename';
    }
    // Scrolling through a strip or tabbing past it must not retarget the rack.
    // Let the fader read the lane the user actually pressed. Selecting a different
    // rack can resize every lane synchronously, before the next paint.
    el.addEventListener('pointerdown', use, {passive: true});
    el.addEventListener('keydown', e => { if (e.key !== 'Tab' && e.key !== 'Escape' && !e.metaKey && !e.ctrlKey) use(); }, true);
    el.addEventListener('wheel', e => { if (e.defaultPrevented) use(); }, {passive: true});
    return s;
  }
  /** Name a shared channel in its strip's head: Return keeps it, Esc puts it back. */
  function renameStrip(s: Strip) {
    const heading = s.el.querySelector<HTMLElement>('.mx-title')!;
    if (heading.hidden) return;
    const f = field({label: 'Name of ' + s.ch.name, search: false, value: () => s.ch.name});
    f.el.classList.add('mx-rename'); f.input.maxLength = 48;
    heading.hidden = true; heading.after(f.el);
    f.input.focus({preventScroll: true}); f.input.select();
    let over = false;
    const finish = (keep: boolean) => {
      if (over) return; over = true;
      f.el.remove(); heading.hidden = false; heading.focus({preventScroll: true});
      if (keep) rack?.rename(s.ch.shared!, f.input.value);
    };
    f.input.addEventListener('keydown', e => {
      if (e.key === 'Enter') { e.preventDefault(); finish(true); }
      else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); finish(false); }
    }, true);
    f.input.addEventListener('blur', () => finish(true));
  }
  for (const ch of CHANNELS) strips.push(build(ch));
  const row = h('div', 'mx-strips');
  row.append(...strips.map(s => s.el));
  const el = h('div', 'pg mx-page', row);
  el.dataset.natural = String(FULL);   // the strips need their full rhythm; the rest of the height may go to the display
  el.dataset.tall = String(FULL);      // under it the shell is short
  el.dataset.page = 'mix';

  // ===== The racks (desktop).
  const rackStrip = (s: Strip): RackStrip => s.ch.track != null ? {kind: 'track', track: s.ch.track} : s.ch.shared != null ? {kind: 'shared', track: s.ch.shared} : s.ch.drums ? {kind: 'drums'} : {kind: 'master'};
  const theChosen = (): Strip => chosen && !chosen.el.hidden ? chosen : strips.find(s => !s.el.hidden) ?? strips[strips.length - 1];
  const infoOf = (s: Strip) => ({strip: rackStrip(s), name: s.ch.name, ink: s.ink, pair: s.el.style.getPropertyValue('--kit-ink-pair') || '#151515'});
  let slimOn = false;
  const master = strips.find(s => s.ch.id === 'master')!;
  // The curve always follows the visible rack. In strips-only mode it starts on Master.
  const shown = () => page === 'effects' || slimOn ? theChosen() : last && !last.el.hidden ? last : master;
  if (desktop) {
    rack = connectRack({
      chosen: () => infoOf(theChosen()),
      strips: () => strips.filter(s => !s.el.hidden).map(infoOf),
      choose: strip => { const s = strips.find(x => stripKey(rackStrip(x)) === stripKey(strip)); if (s) { chosen = s; last = s; rack?.sync(); syncSelection(); changed(); } },
      say: words => { said = {words, until: performance.now() + 6000}; saidCount++; changed(); setTimeout(() => { if (said && performance.now() >= said.until) { said = null; changed(); } }, 6050); },
      moving: m => { moving = m; changed(); },
      changed: () => { followShared(); lampStrips(); fitRack(); changed(); },
    });
    rack.slim.classList.add('mx-slim'); rack.big.classList.add('mx-fx');
    el.append(rack.slim, rack.big);
    rack.big.hidden = true;
  }
  /** The song's shared channels: a strip each before Master, its values the state's but for a move on its way. */
  function followShared() {
    if (!rack) return;
    const song = sharedChannels();
    let moved = false;
    for (const s of strips.filter(s => s.ch.shared != null && !song.some(c => c.id === s.ch.shared))) {
      strips.splice(strips.indexOf(s), 1); s.el.remove(); moved = true;
      if (chosen === s) chosen = null;
      if (last === s) last = null;
    }
    for (const c of song) {
      let s = strips.find(s => s.ch.shared === c.id);
      if (!s) {
        s = build({id: 'shared' + c.id, name: c.name, first: c.name, track: null, shared: c.id});
        strips.splice(strips.indexOf(master), 0, s); master.el.before(s.el); moved = true;
      }
      named(s, c.name);
      const next = {level: c.level ?? 0, pan: c.pan ?? 0, lowCut: c.lowCut ?? 0, mute: !!c.mute, solo: !!c.solo};
      for (const k of ['level', 'pan', 'lowCut'] as const) next[k] = rack.sharedPending(c.id, k) ?? next[k];
      Object.assign(s.vals, next);
      for (const fn of s.syncs) fn();
    }
    if (moved) { count(); dress(); syncSelection(); }
  }
  /** Each strip's head: a lamp per unit of its rack (lit while it plays). */
  function lampStrips() {
    if (!rack) return;
    for (const s of strips) {
      const us = rack.units(rackStrip(s)), k = us.map(u => u.on ? 1 : 0).join('');
      if (s.lamps.dataset.k === k) continue;
      s.lamps.dataset.k = k; s.lamps.hidden = !us.length;
      s.lamps.replaceChildren(...us.map(u => h('i', 'lamp' + (u.on ? ' on' : ''))));
      s.el.classList.toggle('mx-has-rack', !!us.length);
    }
  }
  /** The page's shape: on the Effects page the racks (its height what they need); on the Mix page the strips, and under
      them the chosen strip's slim rack when the panel has the room for the strips in their short rhythm and the rack
      whole at its width (never squeezed: else strips only). */
  function fitRack() {
    if (!rack) return;
    const shell = el.closest<HTMLElement>('.kit-shell');
    el.dataset.page = page;
    rack.big.hidden = page !== 'effects'; row.hidden = page === 'effects';
    for (const s of strips) s.el.classList.toggle('rk-chosen', s === theChosen());
    // The body the page has with the display at its one line (what the shell measures short by).
    let body = 0;
    if (shell && shell.clientHeight) {
      const head = shell.querySelector<HTMLElement>(':scope > .head'), rowEl = shell.querySelector<HTMLElement>(':scope > .display-row'), disp = rowEl?.querySelector<HTMLElement>(':scope > .kit-display') ?? null;
      body = shell.clientHeight - (head?.offsetHeight ?? 56) - (rowEl && disp ? rowEl.offsetHeight - disp.offsetHeight + FOOT.line : 0);
    }
    const n = rack.count(), sends = rack.sendsHeight('short', page === 'effects' ? 12 : 10), {slim: SLIM, big: PLATE, gap: GAP} = RACK_ROWS;
    const fits = (room: number, row: number) => Math.floor((room + GAP) / (row + GAP));
    if (page === 'effects') {
      slimOn = false; rack.slim.hidden = true; el.classList.remove('with-slim', 'slim-short');
      // Tall: the plates (room for at least three) and the display's curve and spectrum under them
      // (FX_DISPLAY); the rest of the plates scroll in their list. Short: the strips a row of keys over the units in
      // their slim rows, as many whole rows as fit, the display one line.
      // (Under 600 wide the strips are a row of keys in the tall form too: styles/panels.css.)
      // More strips than a row of keys holds take another row.
      const wrapped = () => { const keys = rack!.big.querySelector<HTMLElement>('.rk-strips .kit-list'); return keys ? Math.max(0, keys.offsetHeight - 36) : 0; };
      const tallRoom = body - RACK_FRAME.tall - (FX_DISPLAY - FOOT.line) - (el.clientWidth < 600 ? 48 + wrapped() : 0);
      const tallSends = rack.sendsHeight('tall', 12);
      let rows = fits(tallRoom - tallSends, PLATE);
      if (n > rows) rows = fits(tallRoom - tallSends - MORE_H, PLATE);
      // Tall needs room for three plates (whatever the rack holds, its sends aside), so the page does not change form as
      // units come and go or another strip is chosen.
      const tall = body > 0 && fits(tallRoom, PLATE) >= 3;
      if (tall) rack.layoutBig('tall', Math.max(1, rows));
      else for (let over = 0, pass = 0; pass < 2; pass++) {
        const room = body - over - sends - RACK_FRAME.short;
        let r = fits(room, SLIM); if (n > r) r = fits(room - MORE_H, SLIM);
        // No room for a unit over the sends: the page scrolls, not a list within it.
        rack.layoutBig('short', r < 1 && sends ? Infinity : Math.max(1, r));
        over = wrapped(); if (!over) break;
      }
      const need = String(Math.ceil(rack.big.offsetHeight + 8));
      if (rack.big.offsetHeight && el.dataset.natural !== need) { el.dataset.natural = need; el.dataset.tall = need; }
      return;
    }
    // The Mix page: the strips, and under them the chosen strip's slim rack. Whole, under the strips in their full
    // rhythm when there is room for that, else under their short rhythm (Mute and Solo first); longer than fits, as many
    // whole rows as fit (at least two) and the rest scrolling in its list; else strips only. An empty rack (its head
    // and one line) shows only where the display keeps its curve and live spectrum too.
    let on = false, full = false, need = FULL;
    const wide = el.clientWidth >= SLIM_W;
    if (body > 0 && wide) {
      const frame = RACK_FRAME.slim + sends, whole = frame + listHeight(n, Infinity, SLIM) + (n ? 0 : FOOT.least);
      if (body >= FULL + whole) { on = full = true; rack.layoutSlim(Infinity); }
      else if (body >= STRIPS_SHORT + whole) { on = true; rack.layoutSlim(Infinity); }
      else if (n) {
        const rows = fits(body - STRIPS_SHORT - frame - MORE_H, SLIM);
        if (rows >= 2) { on = true; rack.layoutSlim(rows); }
      }
      if (on) need = (full ? FULL : STRIPS_SHORT) + frame + rack.slim.querySelector<HTMLElement>('.rk-list')!.offsetHeight;
    }
    const wasSlim = slimOn;
    slimOn = on; rack.slim.hidden = !on; el.classList.toggle('with-slim', on); el.classList.toggle('slim-short', on && !full);
    el.style.setProperty('--mx-strips-h', (full ? FULL : STRIPS_SHORT) + 'px');
    syncSelection();
    if (on !== wasSlim) changed();
    if (el.dataset.natural !== String(need)) { el.dataset.natural = String(need); el.dataset.tall = String(need); }
  }

  // ===== Values, inks, states.
  function pull(s: Strip) {
    if (s.ch.drums) { const d = stripOf(drums()); Object.assign(s.vals, {level: d.level, pan: d.pan, reverb: d.reverb ?? 0, lowCut: d.lowCut ?? 0, mute: !!d.mute, solo: !!d.solo}); return; }
    if (s.ch.shared != null) return;   // followShared
    const m = api(), held = {reverb: s.vals.reverb, lowCut: s.vals.lowCut}; Object.assign(s.vals, {...DEFAULTS, ...(m ? m.get(s.ch.id) : null)});
    for (const k of extrasOf(s.ch)) s.vals[k] = since(s.ch.id, k) < EXTRA_SETTLE_MS ? held[k] : publishedOf(s.ch.id, k);
  }
  const syncStrip = (s: Strip) => { for (const fn of s.syncs) fn(); s.reset.disabled = !enabled(s.ch); };
  // A track's ink (its pair's block ink in the deal) and the instrument it plays; the drums in their selected pattern's
  // ink with their kit; Master white.
  function dress() {
    const tracks = NoteDeal.current.tracks, machine = drums();
    for (const s of strips) {
      const t = s.ch.track;
      let ink = NoteDeal.INK.white, pair: string | null = null, what = 'All sound';
      if (s.ch.drums) {
        const p = machine ? inkFor(machine.selected) : null;
        if (p) { ink = p.ink; pair = p.pair; }
        what = desktopSnapshot.drumKits?.find(k => k.id === machine?.kit)?.name ?? 'Drum machine';
      } else if (s.ch.shared != null) what = 'Effects';
      else if (t != null) {
        if (tracks[t]) { ink = tracks[t].bg; pair = tracks[t].fg; }
        named(s, o.trackLabel ? o.trackLabel(t) : trackLabel(looper() as Parameters<typeof trackLabel>[0], t));
        what = o.instrumentName ? o.instrumentName(t) : NoteInstruments.resolve(host.trackInstrument(t)).name;
      }
      if (s.ink !== ink || s.el.style.getPropertyValue('--mx-ink') !== ink) {
        s.ink = ink; s.el.style.setProperty('--mx-ink', ink); inked(s.el, ink, pair ?? undefined);
      }
      if (s.what.textContent !== what) s.what.textContent = what;
    }
  }
  const count = () => {
    row.dataset.count = String(strips.filter(s => !s.el.hidden).length);
    el.style.setProperty('--mx-count', row.dataset.count);
  };
  let counted = -1;
  function sync() {
    const n = counted = inUse();
    for (const s of strips) {
      if (s.ch.drums) s.el.hidden = !drums();
      else if (s.ch.track != null) s.el.hidden = s.ch.track >= n;
      s.el.toggleAttribute('data-disabled', !enabled(s.ch));
      pull(s); syncStrip(s);
    }
    count();
    dress(); lampStrips(); rack?.sync(); syncSelection(); changed();
  }
  window.addEventListener('note-mixer', event => {
    const d: MixerEventDetail = (event as CustomEvent<MixerEventDetail | null>).detail || {}, s = strips.find(x => x.ch.id === d.channel);
    if (!s || !d.values) return;
    Object.assign(s.vals, d.values); syncStrip(s); changed();
  });
  // The looper's publish: the band's mute and solo, and each track's instrument.
  // A track added or removed (an undo, a song opened): the strips again.
  o.looperHost?.subscribe(() => { if (inUse() !== counted) { sync(); return; } for (const s of strips) if (s.ch.track != null) syncStrip(s); dress(); changed(); });
  window.addEventListener('note-readout', () => dress());
  NoteDeal.subscribe(() => sync());

  // ===== Live (desktop): the shown strip's spectrum under its curve and its level in the readout. The engine analyses
  // the strip asked for while metering (Message spectrum; asked again each second, so a window put back or popped out
  // never leaves it unasked); the bands arrive with the meters. They rise at once and fall LIVE_FALL dB a second, a
  // frame at a time, only while something shows; the display is asked to print only when a lamp would move.
  const LIVE_FALL = 30, HOLD_MS = 1500;
  const live = {bands: null as number[] | null, shown: null as number[] | null, at: 0, raf: 0, key: '', held: -Infinity, heldAt: 0,
    strip: null as Strip | null, asked: undefined as number | null | undefined, askedAt: 0};
  const stripIndex = (s: Strip): number | null => s.ch.track != null ? s.ch.track : s.ch.id === 'master' ? ENGINE_TRACKS : null;
  function ask(next: number | null) {
    if (!desktop) return;
    const now = performance.now();
    if (next === live.asked && (next == null || now - live.askedAt < 1000)) return;
    live.asked = next; live.askedAt = now;
    void desktopSend({type: 'spectrum', strip: next}).catch(() => {});
  }
  const heard = (db: number) => db > LIVE_FLOOR - 30;
  const liveLevel = (): string | null => heard(live.held) ? meterText(live.held) : null;
  // The live meters draw about 60 pictures a second on a faster screen (the scene's cap: src/core/frame-loop.ts).
  const liveCap = createFrameCap();
  function liveFrame(t: number) {
    live.raf = 0;
    if (!liveCap.due(t)) { live.raf = requestAnimationFrame(liveFrame); return; }
    const dt = live.at ? Math.min(.1, (t - live.at) / 1000) : 0; live.at = t;
    const target = live.bands;
    let moving = false;
    if (target || live.shown) {
      const prev = live.shown ?? SPECTRUM_CENTRES.map(() => -Infinity);
      const next = prev.map((v, i) => {
        const to = target?.[i] ?? -Infinity;
        if (to >= v) return to;
        const fell = v - LIVE_FALL * dt;
        if (fell > to && fell > LIVE_FLOOR) { moving = true; return fell; }
        return to;
      });
      live.shown = next.some(v => v > LIVE_FLOOR) ? next : null;
    }
    if (performance.now() - live.heldAt <= HOLD_MS && heard(live.held)) moving = true;
    const key = (live.shown ? live.shown.map(v => Math.round(v / 2)).join() : '') + '|' + liveLevel();
    if (key !== live.key) { live.key = key; changed(); }
    if (moving) live.raf = requestAnimationFrame(liveFrame); else live.at = 0;
  }
  function liveTick() {
    if (!desktop) return;
    const s = shown(), want = stripIndex(s);
    if (live.strip !== s) { live.strip = s; live.bands = null; live.shown = null; live.held = -Infinity; }
    ask(want);
    const sp = desktopSnapshot.audio?.spectrum;
    live.bands = sp && want != null && sp.strip === want ? sp.bands.map(b => b ?? -Infinity) : null;
    const peak = s.meter?.peak ?? -Infinity, now = performance.now();
    if (peak >= live.held || now - live.heldAt > HOLD_MS) { live.held = peak; live.heldAt = now; }
    if (!live.raf && (live.bands || live.shown || heard(live.held) || live.key !== '|null')) live.raf = requestAnimationFrame(liveFrame);
  }
  function liveOff() {
    if (live.raf) cancelAnimationFrame(live.raf);
    outputReadings(null, null);
    loudnessReadings(null);
    rack?.meter(null);
    const had = live.key !== '' && live.key !== '|null';
    Object.assign(live, {bands: null, shown: null, at: 0, raf: 0, key: '', held: -Infinity, heldAt: 0, strip: null});
    ask(null);
    if (had) changed();
  }

  // ===== The meters, ~20 fps while the Mixer is docked (not under reduced motion).
  const showing = () => o.host.shows('mixer') === 'docked';
  let timer = 0;
  function meters() {
    const m = api();
    if (!showing() || !m || typeof m.meter !== 'function' || reduce.matches || document.hidden) { liveOff(); return; }
    for (const s of strips) {
      if (s.el.hidden) continue;
      if (s.ch.drums) { const d = desktopSnapshot.audio?.drumsMeter; s.meter = {peak: d?.peak ?? -Infinity, rms: d?.rms ?? -Infinity}; }
      else if (s.ch.shared != null) { const c = desktopSnapshot.audio?.shared?.find(c => c.id === s.ch.shared); s.meter = {peak: c?.peak ?? -Infinity, rms: c?.rms ?? -Infinity}; }
      else try { s.meter = m.meter(s.ch.id); } catch (_) { s.meter = null; }
      if (s.ch.id === 'master' && desktop) outputReadings(s.meter?.peak ?? -Infinity, desktopSnapshot.audio?.outputReductionDb ?? null);
      s.level.tick();
    }
    rack?.meter(desktopSnapshot.audio?.rackReductionsDb ?? null);
    loudnessReadings(desktopSnapshot.audio?.loudness);
    followLanes();
    liveTick();
  }
  function follow() {
    const on = showing();
    if (on && !timer) { sync(); timer = window.setInterval(meters, 50); }
    if (!on && timer) {
      clearInterval(timer); timer = 0;
      for (const s of strips) { s.meter = null; s.level.tick(); }
    }
    if (!on) liveOff();
  }
  o.host.subscribe(follow);
  // The song's drums come and go and their strip moves with the machine the engine publishes (not over the user's own
  // movement still on its way).
  if (desktop) {
    let lastDrums = desktopSnapshot.drums, lastKits = desktopSnapshot.drumKits, lastRooms = '', roomCheck = 0;
    // The reverbs and low cuts as the engine publishes them (an instrument chosen, an undo, a song opened).
    const followRooms = () => {
      roomCheck = 0;
      let next = false;
      for (const s of strips) {
        if (plain(s.ch)) continue;
        for (const k of extrasOf(s.ch)) {
          const wait = EXTRA_SETTLE_MS - since(s.ch.id, k);
          if (wait > 0) { if (!roomCheck) roomCheck = window.setTimeout(followRooms, wait + 1); continue; }
          const value = publishedOf(s.ch.id, k);
          if (value !== s.vals[k]) { s.vals[k] = value; syncStrip(s); next = true; }
        }
      }
      if (next) changed();
    };
    desktopSubscribe(snap => {
      followLanes();
      const rooms = strips.filter(s => !plain(s.ch)).flatMap(s => extrasOf(s.ch).map(k => publishedOf(s.ch.id, k))).join();
      if (rooms !== lastRooms) { lastRooms = rooms; if (roomCheck) clearTimeout(roomCheck); followRooms(); }
      if (snap.drums === lastDrums && snap.drumKits === lastKits) return;
      const had = !!lastDrums?.machine;
      lastDrums = snap.drums; lastKits = snap.drumKits;
      if (had !== !!snap.drums?.machine || performance.now() - drumMoved > 400) sync(); else dress();
    });
  }
  sync(); follow();
  function syncSelection() {
    const selected = shown();
    for (const s of strips) {
      const button = s.el.querySelector('.mx-title')!, state = String(s === selected);
      if (button.getAttribute('aria-pressed') !== state) button.setAttribute('aria-pressed', state);
    }
  }
  if (rack && typeof ResizeObserver === 'function') {
    // The panel's height or width moved: the slim rack fits again (or steps out); the Effects page's racks grew.
    let fitting = 0;
    const refit = () => { if (!fitting) fitting = requestAnimationFrame(() => { fitting = 0; fitRack(); }); };
    const watch = new ResizeObserver(refit);
    watch.observe(el); watch.observe(rack.big);
    let shellSeen: Element | null = null;
    const seeShell = () => { const shell = el.closest('.kit-shell'); if (shell && shell !== shellSeen) { shellSeen = shell; watch.observe(shell); } };
    o.host.subscribe(() => requestAnimationFrame(() => { seeShell(); refit(); }));
    requestAnimationFrame(() => { seeShell(); refit(); });
  }

  view = {el, sync, rested() { last = null; syncSelection(); }, saidCount: () => saidCount,
    page(p) {
      const next = desktop && p === 'effects' ? 'effects' : 'mix';
      if (next !== page) { page = next; fitRack(); rack?.sync(); changed(); }
      else fitRack();
      requestAnimationFrame(() => { const shell = el.closest('.kit-shell'); if (shell) fitRack(); });
    },
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    rest: () => {
      if (moving) return [{label: 'moving', value: moving.name}, {label: 'drop to put it', value: moving.to}];
      const s = shown(), level = live.strip === s ? liveLevel() : null;
      // A strip with effects says its chain (by name, else how many) after its level.
      const units = rack ? rack.units(rackStrip(s)) : [], chain = rack?.chainName(rackStrip(s));
      const fx: DisplayPart[] = units.length ? [{label: 'chain', value: chain ? chain.toLowerCase() : units.length + (units.length === 1 ? ' effect' : ' effects')}] : [];
      const head: DisplayPart[] = [{label: 'strip', value: s.ch.name, ink: s.ink},
        ...(level ? [{label: s === master ? 'peak in' : 'peak', value: level}] : []),
        ...(page === 'mix' && slimOn ? fx : [])];
      if (s === master && page === 'effects' && masterReduction.textContent !== '—')
        head.push({label: 'limiter', value: masterReduction.textContent! + ' dB'});
      const cut: DisplayPart[] = valueOf(s, 'lowCut') ? [{label: 'low cut', value: Math.round(valueOf(s, 'lowCut')) + ' Hz'}] : [];
      return plain(s.ch) ? [...head, {label: 'pan', value: fmtPan(valueOf(s, 'pan'))}, ...cut]
        : [...head, ...(['low', 'mid', 'high'] as const).map(k => ({label: k, value: fmtDb(s.vals[k])})), ...cut];
    },
    graphic: () => { const s = shown(), bands = live.strip === s ? live.shown : null; return plain(s.ch) ? null : g => eqCurve(g, s.ch.name, s.ink, {low: s.vals.low, mid: s.vals.mid, high: s.vals.high, lowCut: valueOf(s, 'lowCut')}, bands); },
    hint: () => said && performance.now() < said.until ? said.words : api() ? '' : ['The mixer arrives with the next audio engine update.', 'The mixer comes with the next engine update.', 'No mixer in this engine yet.']};
  return view;
}

/** The Mixer panel: the strips moved in on mount and out on unmount. */
export function mixerPanel(_doc: Document): SidePanel {
  let ctx: PanelContext | null = null, off: (() => void) | null = null, unpage: (() => void) | null = null, heard = 0;
  const show = (): void => { if (!ctx || !view) return;
    // A refusal or a result just said shows at once, over the words of a control under the pointer.
    if (view.saidCount() !== heard) { heard = view.saidCount(); ctx.display?.release(); } ctx.display?.rest(view.rest()); ctx.display?.graphic(view.graphic()); ctx.status(view.hint()); };
  return {
    // It pops out: in its own window its strips are the main window's, through the mixer bridge (serveMixer,
    // remoteMixer below).
    id: 'mixer', title: 'Mixer',
    // Desktop: Mix (the strips) and Effects (the racks); the page is remembered (the side panel's pages).
    ...(desktop ? {pages: MIXER_PAGES} : {}),
    // Opened from a press, focus goes to Track 1's fader.
    focusRoot: () => view?.el.querySelector<HTMLElement>('.mx-strip:not([hidden]) .kit-fader [role=slider]') || null,
    mount(root, context) {
      ctx = context || null;
      if (!view) return;
      root.append(view.el);
      view.rested(); view.sync();
      view.page(ctx?.page() ?? null);
      unpage = ctx?.onPage(p => view?.page(p)) ?? null;
      off = view.onChange(show);
      show();
    },
    unmount() {
      ctx?.display?.graphic(null);
      off?.(); off = null; unpage?.(); unpage = null; ctx = null;
      view?.el.remove();
    },
  };
}

// ===== The Mixer in a window of its own (panel-bridge.ts). The main window serves its strips: each channel's values (the
// instrument's mixer), the track strips' Mute and Solo (the looper's) and each track's instrument; and runs a window's
// set, reset, mute and solo on its own objects. The window builds the same strips (connectMixer) over a remote
// instrument and looper that read the bridge and ask it; the meters it reads from the native side itself (the meters
// lane), and the Drums strip is the native drum machine's in either window.
interface MixerBridgeState { values: Record<string, Partial<Values>>; muted: boolean[]; soloed: boolean[]; instruments: string[]; inUse: number; names?: string[] }
const bridgeChannels = (): string[] => [...trackIds(ENGINE_TRACKS).map(t => trackChannel(t)), 'master'];
/** The main window's side: publish the strips, run a window's asks. */
export function serveMixer(o: Pick<MixerOptions, 'instrument' | 'looperHost'>): void {
  const m = () => o.instrument.mixer && typeof o.instrument.mixer.get === 'function' ? o.instrument.mixer : null;
  const lp = () => o.looperHost?.looper || null, tracks = trackIds(ENGINE_TRACKS);
  const bridge = serveBridge('mixer', {
    state: (): MixerBridgeState => ({
      values: Object.fromEntries(bridgeChannels().map(ch => [ch, (m()?.get(ch) ?? {}) as Partial<Values>])),
      muted: tracks.map(t => !!lp()?.muted(t)), soloed: tracks.map(t => !!lp()?.soloed(t)),
      instruments: tracks.map(t => { try { return NoteInstruments.resolve(o.instrument.trackInstrument(t)).name; } catch (_) { return ''; } }),
      inUse: tracksShown(lp() as Parameters<typeof tracksShown>[0]),
      names: tracks.map(t => trackLabel(lp() as Parameters<typeof trackLabel>[0], t))}),
    actions: {
      set: ((ch: string, patch: Partial<Values>, gesture?: number) => { asGesture(gesture, () => m()?.set(ch, patch)); }) as (...a: never[]) => void,
      reset: ((ch: string, gesture?: number) => { asGesture(gesture, () => m()?.reset(ch)); }) as (...a: never[]) => void,
      mute: ((t: number, on: boolean) => { lp()?.mute(t, on); }) as (...a: never[]) => void,
      solo: ((t: number, on: boolean) => { lp()?.solo(t, on); }) as (...a: never[]) => void,
    }});
  window.addEventListener('note-mixer', () => bridge.changed());
  window.addEventListener('note-readout', () => bridge.changed());
  o.looperHost?.subscribe(() => bridge.changed());
}
/** A panel window's side: the strips over the bridge (connectMixer with a remote instrument, looper and host). */
export function remoteMixer(native: {snapshot(): {configuration?: {mixerStrips?: readonly string[]} | null; audio?: {meters?: readonly {peak: number | null; rms: number | null}[] | null} | null}; send(message: {type: 'metering'; enabled: boolean}): Promise<unknown>}): MixerView {
  const b = bridgeClient<MixerBridgeState>('mixer'), looperListeners = new Set<() => void>();
  let metering = false;
  const st = () => b.state();
  const mixer = {
    get: (ch: string) => ({...DEFAULTS, ...(st()?.values[ch] ?? {})}),
    set: (ch: string, patch: Partial<Values>) => { b.ask('set', ch, patch, handGesture()); },
    reset: (ch: string) => { b.ask('reset', ch, handGesture()); },
    meter(ch: string) {
      if (!metering) { metering = true; void native.send({type: 'metering', enabled: true}).catch(() => { metering = false; }); }
      const i = native.snapshot().configuration?.mixerStrips?.indexOf(ch) ?? -1, r = i >= 0 ? native.snapshot().audio?.meters?.[i] : null;
      return {peak: r?.peak ?? -Infinity, rms: r?.rms ?? -Infinity};
    },
  };
  const looper = {
    muted: (t: number) => !!st()?.muted[t], soloed: (t: number) => !!st()?.soloed[t],
    mute: (t: number, on?: boolean) => { b.ask('mute', t, on ?? !st()?.muted[t]); },
    solo: (t: number, on?: boolean) => { b.ask('solo', t, on ?? !st()?.soloed[t]); },
  };
  let last: MixerBridgeState | null = st();
  b.subscribe(next => {
    // A strip's values that moved reach the strips as the instrument's own note-mixer event does in the main window.
    for (const ch of bridgeChannels()) if (JSON.stringify(next?.values[ch]) !== JSON.stringify(last?.values[ch]))
      window.dispatchEvent(new CustomEvent('note-mixer', {detail: {channel: ch, values: mixer.get(ch)}}));
    const looperMoved = JSON.stringify([next?.muted, next?.soloed, next?.instruments, next?.inUse, next?.names]) !== JSON.stringify([last?.muted, last?.soloed, last?.instruments, last?.inUse, last?.names]);
    last = next;
    if (looperMoved) for (const fn of [...looperListeners]) fn();
  });
  return connectMixer({
    instrument: {mixer: mixer as unknown as Instrument['mixer'], trackInstrument: (t: number) => st()?.instruments[t] || ''} as Pick<Instrument, 'mixer' | 'trackInstrument'>,
    looperHost: {looper: looper as unknown as LooperHost['looper'], subscribe: ((fn: () => void) => { looperListeners.add(fn); return () => { looperListeners.delete(fn); }; }) as unknown as LooperHost['subscribe']},
    instrumentName: (t: number) => st()?.instruments[t] || '',
    tracksInUse: () => st()?.inUse ?? TRACK_COUNT,
    trackLabel: (t: number) => st()?.names?.[t] || trackName(t),
    // In its window it always shows: its meters run.
    host: {shows: () => 'docked', subscribe: () => () => {}} as unknown as Pick<SidePanelHost, 'shows' | 'subscribe'>,
  });
}
