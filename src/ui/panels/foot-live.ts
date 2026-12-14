/* The foot pass's live data (docs/ui-pass/DIRECTION.md, Screens; the foot display's graphics): what the Library's, the
   Settings' and the Sound panel's screens draw, from what the instrument already has. src/app.ts connects it once the
   instrument exists (connectFootLive); a page without the instrument (a panel window) has none, and those screens keep
   their one-line form.
     meter(channel)   the mixer's {peak, rms} dBFS for a strip ('master', 'track0', …): one value per strip (mono)
     looper()         the open song's looper: its notes, regions, length and position (the Tracks band's own)
     midiHeld         the pitches a MIDI keyboard holds now (the note bus's presses from source 'midi')
     tempo(), key()   the tempo and the key as the Display reads them out
   onMidi(fn): called as a MIDI note starts or ends. ticker(fn): fn about twenty times a second while it is wanted. */
import type {NoteDestination} from '../../core/note-bus.js';
import type {Looper} from '../../record/note-looper.js';
import type {GraphicPainter} from '../kit.js';

interface Host {
  readonly mixer?: {meter?(channel: string): {peak: number; rms: number}} | null;
  readonly tempo: number;
  readonly readout: {key?: string};
}
let host: Host | null = null, looperOf: () => Looper | null = () => null;
const midiListeners = new Set<() => void>();
export const footLive = {
  midiHeld: new Set<number>(),
  get connected() { return !!host; },
  meter(channel: string): {peak: number; rms: number} | null {
    const m = host?.mixer; if (!m || typeof m.meter !== 'function') return null;
    try { return m.meter(channel); } catch (_) { return null; }
  },
  looper: (): Looper | null => looperOf(),
  tempo: (): number => Math.round(host?.tempo || 0),
  key: (): string => host?.readout?.key || '',
  onMidi(fn: () => void): () => void { midiListeners.add(fn); return () => { midiListeners.delete(fn); }; },
};

export function connectFootLive(o: {instrument: Host; looper: () => Looper | null; bus: {subscribe(d: NoteDestination): () => void}}): void {
  host = o.instrument; looperOf = o.looper;
  const tell = () => { for (const fn of [...midiListeners]) fn(); };
  o.bus.subscribe({name: 'foot-midi',
    press(n) { if (n.source === 'midi') { footLive.midiHeld.add(n.midi); tell(); } },
    release(n) { if (footLive.midiHeld.delete(n.midi)) tell(); },
    // The pitch's last voice gone (a release the bus makes itself: all notes off, a forced one) lets it go too.
    lightOff(_n, midi) { if (footLive.midiHeld.delete(midi)) tell(); }});
}

/** fn every 50 ms while running; start() and stop() are idempotent. */
export function ticker(fn: () => void): {start(): void; stop(): void} {
  let t = 0;
  return {start() { if (!t) t = window.setInterval(fn, 50); }, stop() { if (t) { clearInterval(t); t = 0; } }};
}

// ===== Drawing on a graphic's lamp grid (kit.ts GraphicPainter), shared by the panels' screens.
/** Lamps filling w × h at (x, y). */
export function fill(out: number[], x: number, y: number, w: number, h: number): number[] { for (let r = y; r < y + h; r++) for (let c = x; c < x + w; c++) out.push(c, r); return out; }
/** A row of lamps from x, every step. */
export function hline(out: number[], x: number, y: number, w: number, step = 1): number[] { for (let c = x; c < x + w; c += step) out.push(c, y); return out; }
/** A micro word whose foot stands one dot above lamp row cy, from lamp column cx (or centred on it, or ending at it). */
export function word(g: GraphicPainter, text: string, cx: number, cy: number, o: {centre?: boolean; right?: boolean; ink?: string; alpha?: number} = {}): void {
  const w = g.textWidth(text), x = o.right ? 2 * cx - w + 1 : 2 * cx;
  g.text(text, o.centre ? 2 * cx : x, g.lampRow(cy) - 8, {centre: o.centre, ink: o.ink, alpha: o.alpha});
}
/** dB to a share of the travel: −48 at 0, 0 dB at 1. */
export const dbShare = (db: number): number => Math.max(0, Math.min(1, (db + 48) / 48));

/** A panel's own window (src/panel-app.ts: Settings, a popped-out panel) has no instrument: its screens read the native
    side instead, as the main window's engine does (src/desktop/audio.ts meter): a strip's meter from the meters lane
    (metering asked for once), the MIDI keyboard's held notes from the state lane (midi.held, each [key, pitch]). */
export function connectWindowFootLive(o: {
  snapshot(): {readonly configuration?: {mixerStrips?: readonly string[]} | null; readonly audio?: {meters?: readonly {peak: number | null; rms: number | null}[] | null} | null; readonly midi?: {held?: readonly (readonly [number, number])[]} | null};
  subscribe(fn: () => void): unknown;
  send(message: {type: 'metering'; enabled: boolean}): Promise<unknown>;
}): void {
  let metering = false;
  host = {
    tempo: 0, readout: {},
    mixer: {meter(channel: string) {
      if (!metering) { metering = true; void o.send({type: 'metering', enabled: true}).catch(() => { metering = false; }); }
      const strip = o.snapshot().configuration?.mixerStrips?.indexOf(channel) ?? -1, m = strip >= 0 ? o.snapshot().audio?.meters?.[strip] : null;
      return {peak: m?.peak ?? -Infinity, rms: m?.rms ?? -Infinity};
    }},
  };
  let heldKey = '';
  o.subscribe(() => {
    const held = o.snapshot().midi?.held || [], key = held.map(p => p[1]).join();
    if (key === heldKey) return; heldKey = key;
    footLive.midiHeld.clear(); for (const p of held) footLive.midiHeld.add(p[1]);
    for (const fn of [...midiListeners]) fn();
  });
}
