// Make your own: a recording (dropped on the window, or chosen with Sound's "New instrument…") becomes a library
// instrument (src-tauri/src/make.rs captures it on its own worker). The capture shows in a small window of its own, the
// instrument window (src/ui/instrument-window.ts: a dialog, panel-instrument, opened here by the main window as a
// capture begins), from the state lane (StateChange 'instrumentCapture'). While that window is open the main window says
// nothing of the capture; closed while it runs (or unable to open), the main window's voice carries it, then says how it
// ended, once. Lines that are no capture's (a hint while files are over the window, a refusal) go to the voice as
// before. A line from before this page loaded (a reload after a capture) is not said again.
import type {CaptureOutcome, CaptureStep, InstrumentCapture} from '../platform/protocol.generated.js';
import {snapshot, subscribe, fail} from './client.js';
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {formsText} from '../ui/message-line.js';
import type {NoticeKind} from '../ui/notify.js';

export interface InstrumentCaptureFeed {
  /** The line changed: what to say, whether a capture is still running (hold it) or done (let it fade), and which kind
      of message it is when done (notify.ts): a capture that failed is an alert; one that made its instrument, and the
      window's line about files over it or dropped on it, are toasts. */
  onLine(fn: (line: string, working: boolean, kind: NoticeKind) => void): void;
  /** A capture made an instrument that plays now. */
  onMade(fn: (id: string) => void): void;
}

/** The step in words, in forms, longest first. */
export const STEP_WORDS: Record<CaptureStep, readonly string[]> = {
  waiting: ['Waiting for the capture before it', 'Waiting'],
  reading: ['Reading the recording', 'Reading'],
  analysing: ['Listening to its notes', 'Listening'],
  fitting: ['Building the instrument', 'Building'],
  writing: ['Saving it in your library', 'Saving'],
  loading: ['Loading it to play', 'Loading'],
};
/** What the instrument window shows: running (a step), made, or failed. */
export interface CaptureView {
  readonly state: 'running' | 'made' | 'failed';
  /** The recording's name. */
  readonly name: string;
  readonly step: CaptureStep;
  readonly started: number | null;
  /** Made: the new instrument's name. */
  readonly made: string | null;
  /** Failed: the reason and what to do next (make.rs's sentence). */
  readonly line: string;
}
/** The capture as any window shows it, from the state lane alone (null: none yet). */
export function captureViewOf(c: InstrumentCapture | null | undefined): CaptureView | null {
  if (!c || !c.name || c.started == null) return null;
  if (c.working && c.step) return {state: 'running', name: c.name, step: c.step, started: c.started, made: null, line: ''};
  if (c.outcome === 'made') return {state: 'made', name: c.name, step: 'loading', started: c.started, made: c.made ?? c.name, line: c.line};
  if (c.outcome === 'failed') return {state: 'failed', name: c.name, step: 'loading', started: c.started, made: null, line: c.line};
  return null;
}
/** The running capture in the voice's forms (its window closed): "Capturing Porch guitar · Building the instrument". */
export function runningCaptureForms(v: CaptureView): string[] {
  const words = STEP_WORDS[v.step];
  return [...new Set(['Capturing ' + v.name + ' · ' + words[0], 'Capturing ' + v.name + ' · ' + words[1], 'Capturing · ' + words[1]])];
}

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const invoke = (): Invoke | null => (globalThis as {__TAURI__?: {core?: {invoke?: Invoke}}}).__TAURI__?.core?.invoke ?? null;
/** The instrument window's native calls. */
export const instrumentWindow = {
  /** Open it (the main window's: a dialog over it), or bring it back to the front. */
  open(): Promise<void> {
    const call = invoke(); if (!call) return Promise.reject(Error('Making instruments is a desktop feature.'));
    return call<void>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request: {action: 'open', panel: 'instrument', title: 'New instrument', bounds: null, kind: 'dialog'}});
  },
  /** Close it (its own Done). */
  close(): Promise<void> {
    const call = invoke(); if (!call) return Promise.resolve();
    return call<void>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request: {action: 'close', panel: 'instrument', dock: false}});
  },
};

/** The capture as this window follows it: one value per native capture (its `started` is its id), changed only by
    stepCapture. Running: its instrument window was asked to open, seen open (closed since: the voice carries it), or
    could not open (the voice carries it). Ended: how, whether this window said so (it carried it), and whether its
    instrument was selected (once, on the edge from running to made: a later revision of the same capture, such as its
    window closing on Done, is not a second "made"). A capture that ended before this page loaded is history: none. */
export type CaptureCarrier =
  | {readonly kind: 'none'}
  | {readonly kind: 'running'; readonly started: number; readonly window: CaptureWindow}
  | {readonly kind: 'ended'; readonly started: number; readonly outcome: CaptureOutcome; readonly said: boolean; readonly selected: boolean};
export type CaptureWindow = 'asked' | 'seen' | 'failed';
/** What the carrier hears: a published capture (first: the first one this page sees), or its window failing to open. */
export type CaptureInput = {kind: 'state'; capture: InstrumentCapture; first: boolean} | {kind: 'openFailed'; started: number};
export interface CaptureStepped {
  carrier: CaptureCarrier;
  /** Ask the instrument window to open (a capture began). */
  open: boolean;
  /** The instrument made (select it). */
  made: string | null;
  /** A line for the voice (null: say nothing). */
  line: {text: string; working: boolean; kind: NoticeKind} | null;
  /** What the voice holds after it (a running capture's line; '' once anything else is said). */
  voiced: string;
}
/** The one transition of the capture carrier. `voiced`: what the voice holds now; `before`: the capture handled last
    (a revision that moved only the window says no line). */
export function stepCapture(carrier: CaptureCarrier, input: CaptureInput, c: InstrumentCapture | null | undefined, voiced: string, before: InstrumentCapture | null): CaptureStepped {
  const out: CaptureStepped = {carrier, open: false, made: null, line: null, voiced};
  if (!c) return out;
  if (input.kind === 'openFailed') {
    if (carrier.kind !== 'running' || carrier.started !== input.started) return out;
    out.carrier = carrier = {...carrier, window: 'failed'};
  } else if (input.first) {
    // The first state this page sees is history unless a capture is running (its window may be open already).
    if (!c.working || c.started == null) { out.carrier = {kind: 'none'}; return out; }
    out.carrier = carrier = {kind: 'running', started: c.started, window: c.window ? 'seen' : 'asked'};
  } else if (c.working && c.started != null && (carrier.kind === 'none' || carrier.started !== c.started)) {
    // A capture begins: its window opens (the voice says nothing of it while that window is open).
    out.carrier = carrier = {kind: 'running', started: c.started, window: c.window ? 'seen' : 'asked'};
    out.open = true;
  } else if (carrier.kind === 'running' && c.window && carrier.window === 'asked') {
    out.carrier = carrier = {...carrier, window: 'seen'};
  }
  const v = captureViewOf(c), ours = carrier.kind !== 'none' && c.started != null && c.started === carrier.started;
  if (ours && carrier.kind === 'running') {
    const carrying = carrier.window === 'failed' || (carrier.window === 'seen' && !c.window);
    if (c.working && v?.state === 'running') {
      // Its window speaks for it; closed (or never open), the voice carries it.
      const text = carrying ? formsText(...runningCaptureForms(v)) : '';
      if (text !== voiced) { out.line = {text, working: true, kind: 'toast'}; out.voiced = text; }
      return out;
    }
    if (v && v.state !== 'running') {
      const made = v.state === 'made' ? c.instrument ?? null : null;
      out.carrier = {kind: 'ended', started: carrier.started, outcome: v.state, said: carrying, selected: !!made};
      out.made = made;
      if (carrying) out.line = {text: c.line, working: false, kind: v.state === 'failed' ? 'alert' : 'toast'};
      else if (voiced) out.line = {text: '', working: false, kind: 'toast'};
      out.voiced = '';
      return out;
    }
    return out;
  }
  // Not a capture's line: files over the window, or dropped on it, that it cannot capture (the same words either way,
  // so never an alert, which would stop a drag with a dialog): a toast; while a capture runs, held as its line. A
  // revision that moved only the instrument window says nothing again.
  if (input.kind === 'state' && before && onlyWindowMoved(before, c)) return out;
  out.line = {text: c.line ?? '', working: !!c.working, kind: 'toast'};
  out.voiced = '';
  return out;
}
function onlyWindowMoved(a: InstrumentCapture, b: InstrumentCapture): boolean {
  return a.working === b.working && a.line === b.line && a.instrument === b.instrument && a.name === b.name && a.step === b.step
    && a.started === b.started && a.outcome === b.outcome && a.made === b.made;
}

let shared: InstrumentCaptureFeed | null = null, carrier: CaptureCarrier = {kind: 'none'};
/** The capture as this window follows it (tests, an assistant reading the page). */
export function captureCarrierOf(): CaptureCarrier { return carrier; }
export function desktopInstrumentCapture(): InstrumentCaptureFeed {
  return shared ||= create();
}
function create(): InstrumentCaptureFeed {
  const lines: ((line: string, working: boolean, kind: NoticeKind) => void)[] = [], made: ((id: string) => void)[] = [];
  const say = (line: string, working: boolean, kind: NoticeKind = 'toast') => { for (const fn of lines) { try { fn(line, working, kind); } catch (error) { fail(error); } } };
  // The last revision handled and its capture; what the voice holds.
  let seen: number | null = null, before: InstrumentCapture | null = null, voiced = '';
  function apply(input: CaptureInput): void {
    const c = snapshot.instrumentCapture, r = stepCapture(carrier, input, c, voiced, before);
    carrier = r.carrier;
    if (input.kind === 'state' && c) before = {...c};
    if (r.open) {
      const started = (carrier as {started: number}).started;
      void instrumentWindow.open().catch(error => { console.warn('The instrument window did not open.', error); apply({kind: 'openFailed', started}); });
    }
    voiced = r.voiced;
    if (r.line) say(r.line.text, r.line.working, r.line.kind);
    if (r.made) for (const fn of made) { try { fn(r.made); } catch (error) { fail(error); } }
  }
  subscribe(() => {
    const c: InstrumentCapture | undefined = snapshot.instrumentCapture;
    if (!c || c.revision === seen) return;
    const first = seen === null;
    seen = c.revision;
    apply({kind: 'state', capture: c, first});
  });
  return {onLine: fn => { lines.push(fn); }, onMade: fn => { made.push(fn); }};
}

// Sound's "New instrument…" (src-tauri/src/make.rs: desktop_make): the system's file chooser for instruments and recordings.
// The native host routes each file. A path never crosses from the page.
export type MakeRequest = {action: 'fromRecording'};
/** Opens the chooser; true when a file was chosen (false: cancelled). */
export function chooseRecording(): Promise<boolean> {
  const call = invoke();
  if (!call) return Promise.resolve(false);
  const request: MakeRequest = {action: 'fromRecording'};
  return call<boolean>('desktop_make', {version: DESKTOP_BRIDGE_VERSION, request});
}
