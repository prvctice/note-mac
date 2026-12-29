/* The drum panel's one way to the drum machine: what it reads (the machine, the playhead's view, the kits, the
   transport) and what it asks for (an edit, Fill, a live hit, undo). The panel never holds the machine itself, so the
   same code runs docked in the main window and floating in its own (side-panel.ts, For panel authors).

   Two clients:
     - the native one (the desktop protocol: Message::Drum {edit, gesture}, DrumFill, DrumHit; StateChange::Drums, the
       loop's DrumView and EventKind::Hit) — desktopDrumClient(), wired once the protocol speaks drums;
     - createMemoryDrumClient(): the whole engine in memory (drum-model.ts applies the edits exactly as the native side
       does, a clock plays the patterns, gestures make undo steps). Tests and the panel's own previews use it, and the
       panel falls back to it while the native side has no drums.

   Gestures: edits that share a gesture id in a row are one undo step (the looper's rule). A paint-drag, a knob turn and
   a pass of recorded hits each take one id (gesture()). */
import type {DrumSamplesState, DrumSampleAction, DrumSampleReceipt} from '../platform/protocol.generated.js';
import type {FileDrag} from '../desktop/client.js';
import type {DrumMachine, DrumEdit, DrumView, DrumQuantize} from '../platform/protocol.generated.js';
import {applyEdit, viewAt, gridHits, playbackFor, roll, PADS, DEFAULT_KIT, blankMachine, hasBeat} from './drum-model.js';
import type {DrumPlayback} from './drum-model.js';

/** A kit: a stock one, or one the user saved (user: renamable, deletable). */
export interface DrumKit { readonly id: string; readonly name: string; readonly user?: boolean }
export interface DrumTransport {
  readonly playing: boolean;
  readonly recording: boolean;
  /** Beats per minute and per bar (4/4 today). */
  readonly tempo: number;
  readonly bar: number;
  /** The song beat the playhead is at (null when not known). */
  readonly beat: number | null;
  /** The one transport's time moves (it plays, records, counts in or waits for a first note): its ▶ reads Stop. */
  readonly running: boolean;
  /** The song has something to play (notes, or drums with a beat): the looper's published answer. */
  readonly playable: boolean;
}
/** A hit as it sounds: from a pattern (step: its lane step) or played live (live: true). */
export interface DrumHitEvent {
  readonly voice: number;
  readonly pad: number;
  readonly velocity: number;
  /** The lane step it came from; a live hit's is the step under the playhead (null while stopped). */
  readonly step: number | null;
  readonly live?: boolean;
}
export interface DrumHitOptions { readonly quantize: DrumQuantize; readonly strength: number; readonly erase: boolean }
export type DrumChange = 'machine' | 'view' | 'transport' | 'kits' | 'samples' | {readonly hit: DrumHitEvent};

export interface DrumClient {
  /** The song's drum machine; null until its first edit makes one. */
  readonly machine: DrumMachine | null;
  /** The song's time signature (absent: 4/4). */
  readonly signature?: string;
  /** The pads' sound moved since the kit `machine.kitSource` names was chosen, loaded or saved (the engine's
      DrumState.kitChanged; absent where no engine publishes it). */
  readonly kitChanged?: boolean;
  /** Where the playhead is (null: stopped, or no drums). */
  readonly view: DrumView | null;
  readonly kits: readonly DrumKit[];
  readonly transport: DrumTransport;
  /** The page's own ⌘Z reaches this machine's history (the main window on desktop): the panel leaves ⌘Z to it. */
  readonly undoInPage: boolean;
  /** One edit; resolves with the slot it wrote or made (−1: not about a pattern), or null when nothing changed. */
  send(edit: DrumEdit, gesture?: number | null): Promise<number | null>;
  /** Hold Fill (a performance control, not an edit). */
  fill(on: boolean): void;
  /** A pad played live: it sounds, and is recorded (or erased) while recording. */
  hit(pad: number, velocity: number, options: DrumHitOptions): void;
  undo(): void;
  redo(): void;
  /** Play or stop the song: the one transport's ▶ (Space), asked of the window that owns it (transport-ask.ts). */
  playStop(): void;
  /** A fresh gesture id. */
  gesture(): number;
  subscribe(fn: (change: DrumChange) => void): () => void;
  dispose?(): void;
  /** Your own sounds (the desktop's sampler): each pad's source, imports under way, the latest notice; absent where
      there is no sampler (the website), null before the engine publishes it. */
  readonly samples?: DrumSamplesState | null;
  /** A sampler action (a pad's sound, a kit saved, loaded, renamed or deleted); resolves with the engine's receipt.
      Absent where there is no sampler. */
  sample?(action: DrumSampleAction): Promise<DrumSampleReceipt | null>;
  /** "Load a sound…": the system's chooser; resolves with the chosen file's path, or null. */
  pickSound?(): Promise<string | null>;
  /** Files dragged from Finder over this window (src-tauri/src/drop.rs). */
  onFileDrag?(fn: (e: FileDrag) => void): () => void;
  /** The drum row under the dragged files (null: none): a drop then goes on that pad. */
  dropTarget?(voice: number | null): void;
  /** Where your own sounds and kits live only in the desktop app (the website): open the plate that says so ("NOTE on the
      web", src/ui/get-app.ts). Loading a sound, saving a kit and a file dropped on a row lead there. */
  getApp?(): void;
}

let gestures = Math.floor(Math.random() * 1e6) * 1000;
export const nextGesture = (): number => ++gestures;

export const DEFAULT_KITS: readonly DrumKit[] = [
  {id: 'note-kit-basement', name: 'Basement'}, {id: 'note-kit-boom', name: 'Boom'}, {id: 'note-kit-tight', name: 'Tight'}, {id: 'note-kit-dust', name: 'Dust'}];

// ===== The in-memory client
export interface MemoryDrumClientOptions {
  machine?: DrumMachine | null;
  kits?: readonly DrumKit[];
  tempo?: number;
  /** The clock (ms); performance.now by default. */
  now?: () => number;
  /** Runs the clock: called with a tick, returns its stop (requestAnimationFrame-like; a 10 ms interval by default). */
  schedule?: (tick: () => void) => () => void;
  undoInPage?: boolean;
}
export interface MemoryDrumClient extends DrumClient {
  /** Every edit sent, with its gesture, in order. */
  readonly sent: readonly {edit: DrumEdit; gesture: number | null}[];
  /** Every live hit asked for. */
  readonly played: readonly {pad: number; velocity: number; options: DrumHitOptions}[];
  play(): void;
  stop(): void;
  record(on: boolean): void;
  /** Put the playhead at a song beat, sounding what is there (for a still: the transport stays as it is). */
  seek(beat: number): void;
  /** Move the clock on to a song beat, sounding every step passed (tests: no timers). */
  advance(toBeat: number): void;
  readonly beat: number;
  setTempo(bpm: number): void;
  setKits(kits: readonly DrumKit[]): void;
  /** Replace the machine (no undo step). */
  load(machine: DrumMachine | null): void;
}

export {roll};

export function createMemoryDrumClient(o: MemoryDrumClientOptions = {}): MemoryDrumClient {
  const now = o.now || (() => performance.now());
  const schedule = o.schedule || ((tick: () => void) => { const id = setInterval(tick, 10); return () => clearInterval(id); });
  const listeners = new Set<(c: DrumChange) => void>();
  let machine: DrumMachine | null = o.machine ?? null, kits = o.kits || DEFAULT_KITS, tempo = o.tempo || 92;
  const undos: {machine: DrumMachine | null; gesture: number | null}[] = [], redos: (DrumMachine | null)[] = [];
  let lastGesture: number | null = null;
  let playing = false, frozen = false, recording = false, fillHeld = false, beat = 0, view: DrumView | null = null, startedAt = 0, startBeat = 0;
  let stopClock: (() => void) | null = null;
  // Pattern mode (looper.rs DrumSwitch): a pattern chosen while playing waits for the bar line (play.switch), then
  // plays from its first step there, its passes counted from that beat on (play.anchor). Stop or a jump ends both.
  const bar = 4;
  let play: DrumPlayback = playbackFor(bar);
  const sent: {edit: DrumEdit; gesture: number | null}[] = [], played: {pad: number; velocity: number; options: DrumHitOptions}[] = [];
  const emit = (c: DrumChange) => { for (const fn of [...listeners]) fn(c); };
  const transport = (): DrumTransport => ({playing, recording, tempo, bar, beat: playing || frozen ? beat : null, running: playing, playable: hasBeat(machine)});

  function commit(next: DrumMachine | null, gesture: number | null): void {
    if (!(gesture != null && gesture === lastGesture && undos.length)) undos.push({machine, gesture});
    lastGesture = gesture;
    redos.length = 0;
    machine = next;
    emit('machine');
  }
  function refreshView(): void {
    const next = (playing || frozen) && machine ? viewAt(machine, beat, {...play, fill: fillHeld}) : null;
    if (JSON.stringify(next) !== JSON.stringify(view)) { view = next; emit('view'); }
  }
  // The hits whose grid slot falls in (from, to]: chance, conditions (First, A:B, Fill) and mute, as the native side
  // decides them (gridHits); swing and nudge are left out (the panel shows steps, not their exact time).
  function sound(from: number, to: number): void {
    if (!machine) return;
    const s = play.switch;
    if (s && to >= s.at) {
      // The queued pattern takes over at its bar line, anchored there.
      for (const h of gridHits(machine, from, s.at - 1e-9, {...play, fill: fillHeld})) sounded(h);
      play = {...play, switch: null, anchor: s.at};
      from = s.at - 1e-9;
    }
    for (const h of gridHits(machine, from, to + 1e-9, {...play, fill: fillHeld})) sounded(h);
  }
  function sounded(h: {voice: number; step: number; velocity: number; ratchet: number}): void {
    for (let r = 0; r < h.ratchet; r++) emit({hit: {voice: h.voice, pad: PADS[h.voice], velocity: h.velocity, step: h.step}});
  }
  function moveTo(to: number): void {
    const from = beat;
    beat = to;
    refreshView();
    if (to > from) sound(from, to);
  }
  function tick(): void { if (playing) moveTo(startBeat + (now() - startedAt) / 60000 * tempo); }

  const client: MemoryDrumClient = {
    get machine() { return machine; },
    get view() { return view; },
    get kits() { return kits; },
    get transport() { return transport(); },
    get beat() { return beat; },
    undoInPage: !!o.undoInPage,
    sent, played,
    send(e, gesture = null) {
      sent.push({edit: e, gesture: gesture ?? null});
      const before = machine?.selected ?? 0;
      const applied = applyEdit(machine, e);
      if (!applied) return Promise.resolve(null);
      commit(applied.machine, gesture ?? null);
      const m = applied.machine;
      if (e.kind === 'select' && playing && m.mode === 'pattern' && m.selected !== before) {
        // What plays until the bar line: a pattern still waiting keeps its predecessor playing; one that took over
        // keeps its phase. Choosing the playing pattern again cancels the wait.
        const s = play.switch, from = s ? s.from : before, fromAnchor = s ? s.fromAnchor : play.anchor;
        play = m.selected !== from
          ? {...play, switch: {from, fromAnchor, at: Math.floor(beat / bar + 1e-9) * bar + bar}, anchor: null}
          : {...play, switch: null, anchor: fromAnchor};
      } else if (e.kind === 'select' || e.kind === 'setMode') {
        play = playbackFor(bar);
      }
      refreshView();
      return Promise.resolve(applied.slot ?? -1);
    },
    fill(on) { fillHeld = on; refreshView(); },
    hit(pad, velocity, options) {
      played.push({pad, velocity, options});
      const voice = PADS.indexOf(pad); if (voice < 0) return;
      const step = view && playing ? view.steps[voice] : null;
      emit({hit: {voice, pad, velocity, step, live: true}});
      if (!recording || !playing || step == null || !machine || view?.pattern == null) return;
      // Recorded at the step under the playhead (quantized to the sixteenth): one undo step per pass of hits.
      void client.send({kind: 'paint', pattern: view.pattern, voice, steps: [step], on: !options.erase, velocity}, recordGesture);
      if (!options.erase) void client.send({kind: 'setSteps', pattern: view.pattern, voice, steps: [step], change: {velocity}}, recordGesture);
    },
    undo() {
      const last = undos.pop(); if (!last) return;
      redos.push(machine); machine = last.machine; lastGesture = null; emit('machine'); refreshView();
    },
    redo() {
      if (!redos.length) return;
      undos.push({machine, gesture: null}); machine = redos.pop()!; lastGesture = null; emit('machine'); refreshView();
    },
    gesture: nextGesture,
    subscribe(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    play() {
      if (playing) return;
      if (!machine) machine = blankMachine();
      playing = true; frozen = false; startedAt = now(); startBeat = beat;
      stopClock = schedule(tick);
      emit('transport');
      // The step at the playhead sounds as it starts.
      refreshView(); sound(beat - 1e-6, beat);
    },
    stop() {
      if (!playing) return;
      playing = false; frozen = false; recording = false; stopClock?.(); stopClock = null; play = playbackFor(bar); beat = 0;
      emit('transport'); refreshView();
    },
    playStop() { if (playing) client.stop(); else if (hasBeat(machine)) client.play(); },
    record(on) { recording = on; if (on) recordGesture = nextGesture(); emit('transport'); },
    seek(to) { beat = to; frozen = true; play = playbackFor(bar); refreshView(); sound(to - 1e-6, to); },
    advance(to) { if (!playing) { playing = true; emit('transport'); } moveTo(to); },
    setTempo(bpm) { tempo = bpm; emit('transport'); },
    setKits(list) { kits = list; emit('kits'); },
    load(next) { machine = next; undos.length = 0; redos.length = 0; lastGesture = null; emit('machine'); refreshView(); },
    dispose() { stopClock?.(); listeners.clear(); },
  };
  let recordGesture = nextGesture();
  if (machine && !machine.kit) machine = {...machine, kit: DEFAULT_KIT};
  return client;
}

