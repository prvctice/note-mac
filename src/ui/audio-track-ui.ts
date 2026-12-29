/* Audio tracks in the Tracks band (transport-ui.ts): a track plays MIDI (an instrument, as always) or Audio (an input:
   a voice, a guitar, a piano through a microphone). Only a host that has them builds any of this: the desktop app
   (src/platform/index.ts hands transport-ui an AudioTracks; the website hands it none, so none of these elements exist
   there). Styles: transport-ui.css (the band's own words and dots) and kit.css (the input sheet's controls).

   Per track, made once and kept (so their plates glide between choices instead of jumping), in the kit (kit.ts):
     kind(t)   MIDI · Audio, a selector: the input sheet's head and the sound page's Instrument field. The instrument
               Menu (transport-ui.ts) offers the same two as its first items (requestKind). A track with parts keeps its
               kind: "Clear this track's parts to change it to audio."
     panel(t)  the audio track's input, the body of the sheet its word opens (transport-ui.ts lays the sheet: head, display,
               this): Device (a picker, System default first, then the devices) with Look again; Channels: the device's
               pairs as a picker (Inputs 1–2, Inputs 3–4, …, from the input's channel count), then what the track takes
               from the chosen pair: Stereo · Left only · Right only (a single input has none); Gain (a window, minus
               and plus, in dB, −24 to +24: the input before it is recorded and monitored, so the level shows after
               it), Monitor (a latch) and Latency trim (a window, minus and plus, in ms). readout(t) is what the sheet's display says: the input, what
               the track takes, its rate, the measured latency, and its line: what the input is doing, its error, the
               engine's notice ("Input disconnected. The take was kept."), a recovered take ("Recovered take 4 from Nov 6,
               11:41 PM (0:42), back on Track 2", or "…, saved in the audio folder" when it could not go back into its
               song) or a take the disk cut short; the last two are said once, and stand until the next take.
     head(t)   on the header: Arm (a word, lit with record's dot while the input is open for this record target; while a
               MIDI track is the record target, Arm arms the audio track alongside it, so one pass records the keys there
               and the input here, and Arm again, or choosing the MIDI track alone, drops it),
               Monitor (a word, off by default, lit with the scene's dot; on, it says to use headphones) and the input
               level, a flat bar of the track's ink under the input's word with a thin flat tick at the engine's 1.5 s
               peak hold. The engine latches a clip (−0.1 dBFS, after the gain or at the device) until the track's next
               take: a flat vermilion mark on the level's end, a word-sized target that clears it; its words say which
               (Gain can fix the one, the interface's own gain the other). Choosing Audio closes the track's Menu
               (transport-ui.ts): the header then holds all a take needs.
   Arm and ● are the only acts that open the input (macOS may then ask for the microphone). ● on an audio record target
   whose input is not open arms it and starts the take once it is open (prepareRecord; an audio take always counts in at
   least a bar, the looper's rule, so the level shows before the first sample); nothing here opens it otherwise. The engine keeps it open only
   while the record target is an audio track
   that is armed or recording: selecting a MIDI track closes it. While a take records, Arm and the input's device
   cannot change (the engine would refuse; the controls are disabled instead). Monitor refuses the built-in microphone
   through the built-in speakers (audio-feedback.ts). */
import {NoteDeal} from './note-deal.js';
import type {AudioState, AudioTake, AudioPeaks, AudioSource, AudioRecoveredTake, AudioTempoAnswer, TrackKind, MeterReading} from '../platform/protocol.generated.js';
import type {FileDrag, DropLane} from '../desktop/client.js';
import {h, key, latch, picker, selector, windowed, section, labelled} from './kit.js';
import type {DisplayPart, Words} from './kit.js';
import {feedbackRisk} from './audio-feedback.js';
import {question, attention, ended, risk} from './notify.js';
import {formsText} from './message-line.js';
import {audioProblem, type Problem} from '../desktop/problem-words.js';
import {createFrameCap} from '../core/frame-loop.js';

/** The host's audio tracks: native state, its commands and the take overviews. */
export interface AudioTracks {
  /** The engine's audio-track state; null until it publishes one (nothing is shown until then). */
  state(): AudioState | null;
  kind(track: number): TrackKind;
  setKind(track: number, kind: TrackKind): void;
  /** firstChannel: the device pair the track records, by its first channel (0-based: 2 is inputs 3/4); kept when omitted. */
  setSource(track: number, source: AudioSource, firstChannel?: number): void;
  setMonitor(track: number, on: boolean): void;
  /** The track's input gain, dB (−24 to +24). */
  gain(track: number, db: number): void;
  /** Opens (true) or closes the input device: only from a press. */
  arm(on: boolean): void;
  /** null: the system default. */
  device(id: string | null): void;
  refresh(): void;
  /** The output device's name (the feedback guard), when known. */
  output?(): string | null;
  /** Manual latency trim, ms. */
  offset(ms: number): void;
  /** The track's input level while the input is open. */
  level(track: number): MeterReading | null;
  /** The track's input peak hold (dB; null for silence or while the input is closed). */
  hold(track: number): number | null;
  /** Clear the track's clip latch (state().tracks[t].clipped). */
  clearClip(track: number): void;
  take(id: string): AudioTake | null;
  /** A take's overview, cached per its peaksRevision (a recording take's refreshes at most 4× a second); null until it arrives. */
  peaks(id: string): AudioPeaks | null;
  // Audio files brought onto tracks. Only names reach the page: paths stay on the native side.
  /** Files held over this window (dragged from Finder), and dropped. */
  onFileDrag(fn: (e: FileDrag) => void): () => void;
  /** Where on the lanes a drop would land, told to the native side as the pointer moves (null: not over them). */
  dropLane(target: DropLane | null): void;
  /** The system's chooser; what is chosen comes onto this place. */
  chooseFiles(target: DropLane): void;
  cancelImport(id: number): void;
  /** The part (its regions() layer) follows the song's tempo at its own pitch, or keeps its own speed. */
  follow(layer: number, on: boolean): void;
  answerTempo(answer: AudioTempoAnswer): void;
  /** State changes and arriving overviews. */
  subscribe(fn: () => void): () => void;
  onError(fn: (text: string) => void): () => void;
}
export interface AudioTrackControlsOptions {
  audio: AudioTracks;
  looper: {arm(track: number): void; targets?(midi: number, audio: number): void; readonly armed: number; readonly withAudio?: number | null;
    readonly state: string; trackInfo(): {layers?: number}[]; regions(): readonly {track: number}[]};
  /** The band's status, toast and (while it is closed) the scene's line. */
  say(text: string): void;
  /** Something the band shows changed: kinds, the input's words. */
  changed(): void;
  /** Whether the band is open (the level meters run only then). */
  isOpen(): boolean;
  /** A track's name as the band says it (its own, else "Track N"). */
  name?(track: number): string;
}
/** clip: the clip latch's mark, placed after the meter (hidden while the track has not clipped). */
export interface AudioTrackHead { arm: HTMLButtonElement; monitor: HTMLButtonElement; meter: HTMLElement; clip: HTMLButtonElement }
export interface AudioTrackControls {
  /** Audio tracks are on (the engine published them). */
  available(): boolean;
  isAudio(track: number): boolean;
  /** MIDI · Audio, a kit selector (the input sheet's head; the sound page's Instrument field). */
  kind(track: number): HTMLElement;
  /** Ask for the track's kind (the instrument Menu's MIDI and Audio): refused in words while it records or has parts. */
  requestKind(track: number, kind: TrackKind): void;
  /** The input sheet's body: the track's device, channels, Monitor and latency trim (kit controls). */
  panel(track: number): HTMLElement;
  /** What the sheet's display reads out at rest, and its hint (the input's line). */
  readout(track: number): {rest: DisplayPart[]; hint: Words};
  head(track: number): AudioTrackHead;
  /** An audio track's input in words ("Mono 1", "Stereo 3–4"), the header's shorter form when the menu's would not fit
      beside Arm and Monitor ("3–4" for a stereo pair past the first; "Stereo" for 1–2), and its spoken name. */
  inputWord(track: number): {text: string; short: string; label: string};
  /** The band opened or closed. */
  wake(): void;
  /** Move focus into a panel's or kind's current choice (opened from the keyboard). */
  focus(track: number): void;
  /** ● on `track`: when it is an audio track whose input is not open, arms it (the input opens, its level runs) and calls
      start() once it is open; true then (the take waits), false when there is nothing to prepare (record at once). */
  prepareRecord(track: number, start: () => void): boolean;
  /** ● is waiting for the input it armed to open. */
  preparing(): boolean;
  /** ● again (or ■) while it waits: no take; the track stays armed. */
  cancelRecord(): void;
}

/** A device pair (by its first channel, 0-based) as the input menu lists it; `single`: an odd device's last input,
    which has no second channel. What the track takes from the pair is its source: stereo, mono1 (left), mono2 (right).
    Mono 3 is the pair 3–4's left, Mono 4 its right (the stored firstChannel and source, unchanged). */
interface Pair {first: number; single: boolean; label: string}
/** The pairs of `count` device channels: Inputs 1–2, Inputs 3–4, …, and an odd device's last input alone. */
function pairChoices(count: number): Pair[] {
  const n = Math.max(1, Math.min(64, Math.floor(count) || 1)), out: Pair[] = [];
  for (let c = 0; c < n; c += 2) out.push(c + 1 < n ? {first: c, single: false, label: 'Inputs ' + (c + 1) + '–' + (c + 2)} : {first: c, single: true, label: 'Input ' + (c + 1)});
  return out;
}
const SIDES: [AudioSource, string][] = [['stereo', 'Stereo'], ['mono1', 'Left only'], ['mono2', 'Right only']];
/** A choice's words from its pair and source (also one the device does not list now). */
function channelLabel(first: number, source: AudioSource): string {
  return source === 'stereo' ? 'Stereo ' + (first + 1) + '–' + (first + 2) : 'Mono ' + (first + (source === 'mono2' ? 2 : 1));
}
/** m:ss */
const clock = (seconds: number) => { const s = Math.max(0, Math.round(seconds)); return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0'); };
const takeNumber = (id: string) => id.replace(/^take-/, '');
/** When a recovered take was recorded, in the system's words ("Nov 6, 11:41 PM"); unknown: "your last session". */
export function recordedWhen(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return 'your last session';
  return new Date(ms).toLocaleString(undefined, {month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit'});
}
const MONITOR_HINT = 'Use headphones: monitoring through speakers can feed back.';
const TRIM = {min: -50, max: 50, step: .5};
const GAIN = {min: -24, max: 24, step: .5};
const parseDb = (text: string) => { const n = Number(String(text).trim().replace(MINUS, '-').replace(/\s*db$/i, '')); return Number.isFinite(n) ? n : NaN; };
const MINUS = '−';
const fmtMs = (ms: number, sign = false) => (sign ? (ms > 0 ? '+' : ms < 0 ? MINUS : '+') : ms < 0 ? MINUS : '') + Math.abs(ms).toFixed(1) + ' ms';
const parseMs = (text: string) => { const n = Number(String(text).trim().replace(MINUS, '-').replace(/\s*ms$/i, '')); return Number.isFinite(n) ? n : NaN; };
const RECORDING = ['recording', 'overdubbing'];

export function createAudioTrackControls({audio, looper, say, changed, isOpen, name: named}: AudioTrackControlsOptions): AudioTrackControls {
  const nm = (t: number): string => named ? named(t) : 'Track ' + (t + 1);
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string | null, text?: string | null) => { const node = document.createElement(tag); if (cls) node.className = cls; if (text != null) node.textContent = text; return node; };
  const press = (b: HTMLElement, on: boolean) => { const v = String(on); if (b.getAttribute('aria-pressed') !== v) b.setAttribute('aria-pressed', v); };
  const text = (node: HTMLElement, value: string) => { if (node.textContent !== value) node.textContent = value; };
  const state = () => audio.state();
  const available = () => !!state();
  const isAudio = (t: number) => available() && audio.kind(t) === 'audio';
  // The track the input records for: the audio track armed alongside the armed MIDI track, else the armed track.
  const target = () => looper.withAudio ?? looper.armed;
  const input = () => state()?.input;
  const deviceName = () => {
    const i = input(); if (!i) return '';
    if (i.simulated) return 'Test input';
    return i.name || (i.selected == null ? 'System default' : i.devices.find(d => d.id === i.selected)?.name || 'Input');
  };
  const sourceOf = (t: number) => state()?.tracks[t]?.source || 'mono1';
  const firstOf = (t: number) => state()?.tracks[t]?.firstChannel ?? 0;
  // The input's channel count: the open stream's, else the listing's for the device it would open, else a stereo pair.
  const channelCount = () => {
    const i = input(); if (!i) return 2;
    if (i.channels != null) return i.channels;
    const device = i.selected != null ? i.devices.find(d => d.id === i.selected) : i.devices.find(d => d.systemDefault);
    return device?.channels ?? 2;
  };
  // The pairs shown: the device's, and the track's own pair even when this device does not have it.
  const pairsFor = (t: number) => {
    const list = pairChoices(channelCount());
    if (!list.some(p => p.first === firstOf(t))) list.push({first: firstOf(t), single: false, label: 'Inputs ' + (firstOf(t) + 1) + '–' + (firstOf(t) + 2)});
    return list;
  };
  // A take is being written: the input and its device stay as they are until it ends.
  const takeRecording = () => state()?.recording != null;
  // The input a track would hear: the open device, else the chosen one, else the system default.
  const inputName = () => {
    const i = input(); if (!i) return null;
    return i.name || (i.selected != null ? i.devices.find(d => d.id === i.selected)?.name : i.devices.find(d => d.systemDefault)?.name) || null;
  };
  const feedback = () => feedbackRisk(inputName(), audio.output?.() ?? null);
  const sourceWord = (t: number) => channelLabel(firstOf(t), sourceOf(t));
  // The header holds about six letters beside Arm and Monitor: a stereo pair past the first is its inputs alone.
  const shortWord = (t: number) => sourceOf(t) !== 'stereo' ? sourceWord(t) : firstOf(t) === 0 ? 'Stereo' : (firstOf(t) + 1) + '–' + (firstOf(t) + 2);
  // A short-lived reason (a refused change) shown in the panel's status line.
  const reasons = new Map<number, {text: string; until: number}>();
  function tell(t: number, line: string) { reasons.set(t, {text: line, until: performance.now() + 5000}); say(line); sync(); }

  // ===== MIDI · Audio
  const kinds = new Map<number, {sync(): void; el: HTMLElement}>();
  const pending = new Map<number, number>();
  function requestKind(t: number, kind: TrackKind) {
    if (audio.kind(t) === kind) return;
    const name = kind === 'audio' ? 'audio' : 'MIDI';
    if (state()?.recording != null || (RECORDING.includes(looper.state) && (looper.armed === t || looper.withAudio === t))) return tell(t, 'Stop recording to change this track to ' + name + '.');
    if ((looper.trackInfo()[t]?.layers || 0) > 0 || looper.regions().some(r => r.track === t)) return tell(t, 'Clear this track’s parts to change it to ' + name + '.');
    audio.setKind(t, kind);
    // The engine refuses by not changing; say so if it did not.
    clearTimeout(pending.get(t));
    pending.set(t, window.setTimeout(() => { pending.delete(t); if (audio.kind(t) !== kind) tell(t, nm(t) + ' could not change to ' + name + '. Clear its parts and try again.'); }, 1200));
  }
  // MIDI · Audio as a kit selector (the input sheet's head, the sound page's Instrument field); made once per track so
  // its plate glides.
  function kind(t: number): HTMLElement {
    let k = kinds.get(t);
    if (!k) {
      const sel = selector<TrackKind>({label: nm(t) + ' plays', compact: true,
        options: [{value: 'midi', label: 'MIDI'}, {value: 'audio', label: 'Audio'}], value: () => audio.kind(t), choose: v => requestKind(t, v),
        hint: ['an instrument from the keys, or an input', 'keys or an input']});
      sel.el.classList.add('tracks-kind');
      kinds.set(t, k = sel);
    }
    k.sync();
    return k.el;
  }

  // ===== The audio track's input: the sheet's body (transport-ui.ts lays it under the head and its display), the kit's
  // controls. Device (a picker, System default first) and Look again; Channels (the device's pairs as a picker, then
  // what the track takes from the pair: Stereo · Left only · Right only, none for a single input); Monitor (a latch);
  // Latency trim (a window with minus and plus, in ms). What the input is doing is the display's (readout()); the same
  // line stays as text in the sheet (role=status) for assistive tech and the sound page.
  interface Panel {
    el: HTMLElement; device: ReturnType<typeof picker<string>>; deviceKey: string; refresh: HTMLButtonElement;
    pairs: ReturnType<typeof picker<number>>; pairsKey: string; sides: ReturnType<typeof selector<AudioSource>>; sideRow: HTMLElement;
    monitor: {el: HTMLButtonElement; sync(): void}; trim: {el: HTMLElement; sync(): void}; held: {ms: number}; note: HTMLElement;
    gain: {el: HTMLElement; sync(): void}; gainHeld: {db: number};
  }
  const panels = new Map<number, Panel>();
  const deviceOptions = () => {
    const i = input(); if (!i) return [{value: '', label: 'System default'}];
    return [{value: '', label: i.simulated ? 'Test input' : 'System default'}, ...i.devices.map(d => ({value: d.id, label: d.name}))];
  };
  function toggleMonitor(t: number) {
    const on = !state()?.tracks[t]?.monitor, risk = on ? feedback() : null;
    if (risk) return tell(t, risk);
    audio.setMonitor(t, on);
    if (on) tell(t, MONITOR_HINT);
  }
  function panel(t: number): HTMLElement {
    let p = panels.get(t);
    if (!p) {
      const n = t + 1, locked = () => takeRecording();
      const device = picker<string>({label: 'Input device', options: deviceOptions(), value: () => input()?.selected ?? '', width: 240, compact: true,
        disabled: locked, hint: () => locked() ? ['the input stays as it is until the take ends', 'held until the take ends'] : 'what this track records from',
        choose: id => { const next = id || null; if ((input()?.selected ?? null) !== next) audio.device(next); }});
      const refresh = key('Look again', {compact: true, hint: 'list the inputs again', run: () => audio.refresh()});
      refresh.classList.add('tracks-input-refresh');
      const pairs = picker<number>({label: 'Input pair', options: pairsFor(t).map(c => ({value: c.first, label: c.label})), value: () => firstOf(t), width: 160, compact: true,
        disabled: locked, hint: 'which of the device’s inputs',
        choose: first => { const c = pairsFor(t).find(x => x.first === first); const source = c?.single ? 'mono1' : sourceOf(t); if (firstOf(t) !== first || sourceOf(t) !== source) audio.setSource(t, source, first); }});
      const sides = selector<AudioSource>({label: 'From the pair', compact: true, options: SIDES.map(([value, label]) => ({value, label})), value: () => sourceOf(t),
        disabled: locked, hint: 'both inputs, or one of them', choose: source => { if (sourceOf(t) !== source) audio.setSource(t, source, firstOf(t)); }});
      const sideRow = h('div', 'tracks-input-sides', sides.el);
      const monitor = latch('Monitor', {on: () => !!state()?.tracks[t]?.monitor, set: () => toggleMonitor(t), compact: true, hint: ['hear the input through NOTE: use headphones', 'use headphones']});
      monitor.el.classList.add('tracks-input-monitor'); monitor.el.setAttribute('aria-label', 'Monitor ' + nm(t) + ' input');
      // The trim shows what was set here until the engine's own value catches up (a drag sends many).
      const held = {ms: state()?.latency.offsetMs ?? 0};
      const trim = windowed({label: 'Latency trim', value: () => held.ms, text: v => fmtMs(v, true).replace(/ ms$/, ''), unit: 'ms', reserve: '+50.0',
        min: TRIM.min, max: TRIM.max, step: TRIM.step, steps: true, compact: true, parse: parseMs, hint: ['moves recordings earlier or later', 'earlier or later'],
        input: v => { held.ms = v; audio.offset(v); }});
      trim.el.classList.add('tracks-input-trim');
      // The gain, the same: what was set here until the engine's value catches up.
      const gainHeld = {db: state()?.tracks[t]?.gainDb ?? 0};
      const gain = windowed({label: 'Gain', value: () => gainHeld.db, text: v => (v > 0 ? '+' : v < 0 ? MINUS : '') + Math.abs(v).toFixed(1), unit: 'dB', reserve: '+24.0',
        min: GAIN.min, max: GAIN.max, step: GAIN.step, steps: true, compact: true, parse: parseDb, hint: ['the input level before it is recorded', 'the level recorded'],
        input: v => { gainHeld.db = v; audio.gain(t, v); }});
      gain.el.classList.add('tracks-input-gain');
      const note = h('p', 'kit-sr tracks-input-note'); note.setAttribute('role', 'status');
      const root = h('div', 'tracks-input',
        section('Input', labelled('Device', h('div', 'tracks-input-line', device.el, refresh)), labelled('Channels', h('div', 'tracks-input-line', pairs.el, sideRow))),
        section('Listen', labelled('Gain', gain.el), h('div', 'tracks-input-line', monitor.el), labelled('Latency trim', trim.el)), note);
      root.setAttribute('role', 'group'); root.setAttribute('aria-label', nm(t) + ' input');
      panels.set(t, p = {el: root, device, deviceKey: '', refresh, pairs, pairsKey: '', sides, sideRow, monitor, trim, held, note, gain, gainHeld});
    }
    syncPanel(t, p);
    return p.el;
  }
  function syncPanel(t: number, p: Panel) {
    const s = state(); if (!s) return;
    const i = s.input;
    const key = JSON.stringify([i.devices, i.simulated]);
    if (key !== p.deviceKey) { p.deviceKey = key; p.device.setOptions(deviceOptions()); }
    p.device.sync();
    const list = pairsFor(t), pairsKey = list.map(c => c.first + (c.single ? 's' : '')).join(' ');
    if (pairsKey !== p.pairsKey) { p.pairsKey = pairsKey; p.pairs.setOptions(list.map(c => ({value: c.first, label: c.label}))); }
    p.pairs.sync();
    p.sideRow.hidden = !!list.find(c => c.first === firstOf(t))?.single;
    // The engine's trim, unless a hand is on the window now (focused, dragged or typed into).
    if (!p.trim.el.querySelector('.kit-win.dragging, .kit-win.editing, .kit-win:focus')) p.held.ms = s.latency.offsetMs;
    if (!p.gain.el.querySelector('.kit-win.dragging, .kit-win.editing, .kit-win:focus') && !p.gain.el.matches('.dragging, .editing, :focus')) p.gainHeld.db = s.tracks[t]?.gainDb ?? 0;
    p.sides.sync(); p.monitor.sync(); p.trim.sync(); p.gain.sync();
    text(p.note, noteLine(t));
    p.note.classList.toggle('is-error', !!i.error);
  }
  /** What the sheet's display reads out at rest: the input in use, its rate and channels, the measured latency; and its
      hint (the input's line). */
  function readoutOf(t: number): {rest: DisplayPart[]; hint: Words} {
    const s = state(); if (!s) return {rest: [], hint: ''};
    const i = s.input, l = s.latency, measured = l.compensationMs != null ? l.compensationMs - l.offsetMs : null;
    const channels = i.channels === 1 ? 'mono' : i.channels === 2 ? 'stereo' : i.channels ? i.channels + ' ch' : '';
    const rest: DisplayPart[] = [{label: 'input', value: deviceName() || 'System default'}, {label: 'takes', value: sourceWord(t)}];
    if (i.open && i.sampleRate) rest.push({label: 'rate', value: i.sampleRate / 1000 + ' kHz' + (channels ? ' ' + channels : '')});
    rest.push({label: 'latency', value: measured == null ? '—' : fmtMs(measured)});
    const line = noteLine(t), drops = i.xruns + i.droppedFrames;
    // The line, then its first sentence alone, for a narrower display (never cut).
    const first = line.split(/(?<=[.!?…])\s/)[0];
    return {rest, hint: i.open && line === openLine() ? (drops > 0 ? (i.xruns || i.droppedFrames) + ' dropouts' : '') : first !== line ? [line, first] : line};
  }
  // The panel's one status line: an error, the engine's notice, a refused change, the monitor's warning, else what the
  // input is doing.
  function noteLine(t: number): string {
    const s = state()!, i = s.input, reason = reasons.get(t);
    if (i.error) return i.error;
    if (s.notice) return s.notice;
    if (reason && reason.until > performance.now()) return reason.text;
    const alert = alertLine();
    if (alert) return alert.text;
    if (s.tracks[t]?.monitor) return MONITOR_HINT;
    if (s.recording != null) return 'Recording from ' + deviceName() + '.';
    if (!i.armed && !i.open) return target() === t ? 'Input off. Arm opens it.' : 'Input off. Arm ' + nm(t) + ' to open it.';
    if (!i.open) return 'Opening ' + deviceName() + '…';
    return openLine();
  }
  // The input as it runs: its device, rate, channels, pair and dropouts (the line's last word; the sheet's display reads
  // the same out, so there it says only the dropouts).
  function openLine(): string {
    const i = state()!.input;
    const channels = i.channels === 1 ? 'mono' : i.channels === 2 ? 'stereo' : i.channels ? i.channels + ' channels' : '';
    const drops = i.xruns + i.droppedFrames > 0 ? ' · ' + (i.xruns || i.droppedFrames) + ' dropouts' : '';
    const pair = i.pair && (i.channels ?? 0) > 2 ? ' · inputs ' + (i.pair[0] + 1) + (i.pair[1] !== i.pair[0] ? '–' + (i.pair[1] + 1) : '') : '';
    return [deviceName(), i.sampleRate ? i.sampleRate / 1000 + ' kHz' : '', channels].filter(Boolean).join(' · ') + pair + drops;
  }

  // ===== Takes the engine kept for you: one recovered from a session that closed mid-take, or one the disk cut short.
  // Each is said once (the band's status, the scene's line while it is closed) and stands in the panel's line until
  // the next take records.
  const heardTakes = new Set<string>(); // the recovered and truncated takes already said or set aside by a new take
  function alertLine(): {key: string; text: string; problem?: Problem} | null {
    const s = state(); if (!s) return null;
    const recovered = (s.recovered || []).filter(r => !heardTakes.has('r:' + r.id));
    if (recovered.length) {
      // A take recovered from a session that closed mid-take: the engine puts it back into the song that recorded it,
      // where it began (track), or, when it cannot (that track holds notes), keeps it in the audio folder. The words
      // say which take, when it was recorded and where it is now: nothing is lost without a word.
      const one = (r: AudioRecoveredTake) => takeNumber(r.id) + ' from ' + recordedWhen(r.recordedMs) + ' (' + clock(r.seconds) + ')'
        + (r.track != null ? ', back on ' + nm(r.track) : ', saved in the audio folder');
      return {key: recovered.map(r => 'r:' + r.id).join(' '),
        text: (recovered.length > 1 ? 'Recovered takes ' : 'Recovered take ') + recovered.map(one).join('; ')};
    }
    const ids = new Set((s.recovered || []).map(r => r.id));
    const cut = [...s.takes].reverse().find(take => take.truncated && !ids.has(take.id) && !heardTakes.has('t:' + take.id));
    // A file brought in is marked the same way when its own end was missing: it came in as far as it could be read.
    if (cut?.imported) {
      const text = 'That file was cut off at ' + clock(cut.seconds) + '. What could be read is on the track.';
      return {key: 't:' + cut.id, text, problem: {level: 'attention', key: 'audio-import', text: formsText(text, 'That file was cut off'), log: 'an added file was cut off'}};
    }
    if (cut) {
      const full = !cut.error || /space|full/i.test(cut.error);
      const text = 'Take ' + takeNumber(cut.id) + ' stopped at ' + clock(cut.seconds) + (full ? ': the disk is full' : ': the disk stopped taking audio');
      return {key: 't:' + cut.id, text, problem: {level: 'risk', key: 'recording', text, log: 'a take stopped: the disk ' + (full ? 'is full' : 'stopped taking audio')}};
    }
    return null;
  }
  const alerted = new Set<string>();
  function sayAlerts() {
    const s = state(); if (!s) return;
    // A new take sets every earlier one aside.
    if (s.recording != null) {
      for (const r of s.recovered || []) heardTakes.add('r:' + r.id);
      for (const take of s.takes) if (take.truncated) heardTakes.add('t:' + take.id);
      return;
    }
    const alert = alertLine();
    if (alert && !alerted.has(alert.key)) { alerted.add(alert.key); if (alert.problem) tellProblem(alert.problem, null); else say(alert.text); }
  }

  // ===== The header: Arm, Monitor and the level. Arm and Monitor are the band's caps (the keys with lamps Mute and Solo
  // are: transport-ui.ts draws their faces, lit while on). The level is a meter in dots under the input's key, 8 px tall:
  // the level lit, the travel every other column, the engine's peak hold a column in the track's ink, and at its end the
  // clip lamp, lit in record's vermilion from a clip until a press on it or the next Arm.
  const heads = new Map<number, AudioTrackHead & {canvas: HTMLCanvasElement; shown: number; painted: string}>();
  const METER_H = 8;
  function head(t: number): AudioTrackHead {
    let h = heads.get(t);
    if (!h) {
      const n = t + 1, arm = el('button', 'tracks-cap tracks-arm', 'Arm'); arm.type = 'button'; arm.hidden = true; arm.setAttribute('aria-pressed', 'false');
      arm.onclick = event => {
        event.stopPropagation();
        const i = input(); if (!i || takeRecording()) return;
        // Armed alongside the MIDI track: Arm again leaves the MIDI track recording alone (the input closes).
        if (looper.withAudio === t) { looper.arm(looper.armed); if (i.armed) audio.arm(false); return; }
        if ((i.armed || i.open) && looper.armed === t) { audio.arm(false); return; }
        // A new arm starts a new watch: the clip lamp goes out.
        if (state()?.tracks[t]?.clipped) audio.clearClip(t);
        // While a MIDI track is the record target, this track records alongside it: one pass, the keys there and the
        // input here. Otherwise the track you arm is the one you record.
        const midi = looper.armed;
        if (looper.targets && !isAudio(midi) && !RECORDING.includes(looper.state)) looper.targets(midi, t);
        else looper.arm(t);
        if (!i.armed) audio.arm(true); // opens the input: macOS may ask for the microphone now
      };
      // Monitor: hear the input through NOTE (the feedback guard refuses the built-in microphone through the speakers).
      const monitor = el('button', 'tracks-cap tracks-monitor', 'Monitor'); monitor.type = 'button'; monitor.hidden = true; monitor.setAttribute('aria-pressed', 'false');
      monitor.onclick = event => { event.stopPropagation(); toggleMonitor(t); };
      const meter = el('div', 'tracks-level'), canvas = el('canvas', 'tracks-level-dots'); meter.hidden = true; meter.append(canvas);
      meter.setAttribute('role', 'meter'); meter.setAttribute('aria-label', nm(t) + ' input level');
      meter.setAttribute('aria-valuemin', '-60'); meter.setAttribute('aria-valuemax', '0'); meter.setAttribute('aria-valuenow', '-60');
      // The clip lamp: the engine's latch, kept through silence until a press on it or the next Arm.
      const clip = el('button', 'tracks-clip'); clip.type = 'button'; clip.hidden = true; clip.dataset.lit = 'false';
      clip.setAttribute('aria-label', nm(t) + ' input clip lamp'); clip.title = 'Lights when the input reaches full scale. Click to clear.';
      clip.onclick = event => { event.stopPropagation(); if (state()?.tracks[t]?.clipped) audio.clearClip(t); };
      heads.set(t, h = {arm, monitor, meter, clip, canvas, shown: 0, painted: ''});
    }
    return h;
  }
  /** One paint of a header's meter: only when what it shows changed (the level and the hold to a column). */
  function paintMeter(h: {canvas: HTMLCanvasElement; meter: HTMLElement; painted: string}, level: number, hold: number | null, live: boolean): void {
    const c = h.canvas, w = Math.round(h.meter.clientWidth), dpr = window.devicePixelRatio || 1;
    if (!w) return;
    const pitch = 3, cols = Math.max(4, Math.floor((w + 1) / pitch)), on = live ? Math.round(level * cols) : 0, at = live && hold != null ? Math.min(cols - 1, Math.round(hold * (cols - 1))) : -1;
    const key = [w, dpr, cols, on, at, NoteDeal.current.id].join('|');
    if (key === h.painted) return;
    h.painted = key;
    // What it shows, for tests and the curious: the share of columns lit, the hold's share (or none).
    h.meter.dataset.level = (on / cols).toFixed(2); h.meter.dataset.hold = at >= 0 ? (at / (cols - 1)).toFixed(2) : '';
    if (c.width !== Math.round(w * dpr) || c.height !== Math.round(METER_H * dpr)) { c.width = Math.round(w * dpr); c.height = Math.round(METER_H * dpr); c.style.width = w + 'px'; c.style.height = METER_H + 'px'; }
    const g = c.getContext('2d'); if (!g) return;
    const css = getComputedStyle(h.meter), ink = css.getPropertyValue('--ink').trim() || '#fff', white = css.getPropertyValue('--note-text').trim() || '#fff';
    g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, w, METER_H);
    for (let i = 0; i < cols; i++) {
      const lit = i < on, x = i * pitch;
      if (i === at && at >= on) { g.globalAlpha = 1; g.fillStyle = ink; g.fillRect(x, 0, 2, METER_H); continue; }
      if (!lit && i % 2) continue; // the unlit travel: every other column
      g.globalAlpha = lit ? .9 : .14; g.fillStyle = lit ? white : white;
      g.fillRect(x, 0, 2, 3); g.fillRect(x, 5, 2, 3);
    }
    g.globalAlpha = 1;
  }
  function syncHeads() {
    const i = input();
    for (const [t, h] of heads) {
      const on = isAudio(t);
      h.arm.hidden = h.monitor.hidden = h.meter.hidden = h.clip.hidden = !on;
      const clipped = on && !!state()?.tracks[t]?.clipped;
      h.clip.dataset.lit = String(clipped); h.meter.toggleAttribute('data-clip', clipped);
      // Which clip: the gained signal (Gain can fix it) or the device's own full scale (the interface's gain).
      const atDevice = clipped && !!state()?.tracks[t]?.inputClipped;
      h.clip.dataset.at = atDevice ? 'device' : clipped ? 'gain' : '';
      h.clip.setAttribute('aria-label', nm(t) + (atDevice ? ' input clipped at the interface. Clear' : clipped ? ' input clipped. Clear' : ' input clip lamp'));
      h.clip.title = atDevice ? 'The interface itself reached full scale: turn its own gain down. Click to clear.'
        : clipped ? 'The input reached full scale after Gain: turn Gain down. Click to clear.' : 'Lights when the input reaches full scale. Click to clear.';
      if (!on || !i) continue;
      const monitoring = !!state()?.tracks[t]?.monitor;
      press(h.monitor, monitoring);
      h.monitor.title = monitoring ? 'Stop hearing this input through NOTE' : 'Hear this input through NOTE (use headphones)';
      h.monitor.setAttribute('aria-label', 'Monitor ' + nm(t) + ' input');
      // Lit while the input is armed or open for this track (Record opens it for a take without arming).
      const alongside = looper.withAudio === t, lit = (i.armed || i.open) && target() === t, locked = takeRecording();
      press(h.arm, lit); h.arm.dataset.open = String(lit && i.open);
      h.arm.disabled = locked;
      h.arm.title = locked ? 'Recording: the input stays open until the take ends'
        : alongside ? 'Armed with ' + nm(looper.armed) + ': one take records both. Disarm to record ' + nm(looper.armed) + ' alone'
        : lit ? 'Disarm: close the input'
        : looper.targets && !isAudio(looper.armed) ? 'Arm ' + nm(t) + ' with ' + nm(looper.armed) + ': one take records both'
        : 'Arm ' + nm(t) + ': open the input to record it';
      h.arm.setAttribute('aria-label', (lit ? 'Armed' : 'Arm') + ' ' + nm(t) + ' input');
      h.meter.dataset.live = String(i.open);
      if (!i.open) paintMeter(h, 0, null, false);
    }
    wake();
  }

  // The meters: one frame loop while the band is open and the input is; a meter paints only when what it shows moved.
  // It draws on the scenes' cap (src/core/frame-loop.ts createFrameCap): about 60 a second, every refresh at 60 Hz and
  // every other one on a 120 Hz screen, like the Display, the timeline and the Mixer's meters.
  let raf = 0, lastFrame = 0;
  const cap = createFrameCap();
  function wake() { if (!raf && isOpen() && input()?.open && [...heads.keys()].some(isAudio)) { lastFrame = 0; raf = requestAnimationFrame(frame); } }
  function frame(now: number) {
    raf = 0;
    if (!cap.due(now)) { if (isOpen() && input()?.open) raf = requestAnimationFrame(frame); return; }
    const dt = lastFrame ? Math.min(.1, (now - lastFrame) / 1000) : 0; lastFrame = now;
    const open = isOpen() && !!input()?.open;
    for (const [t, h] of heads) {
      if (!isAudio(t)) continue;
      const reading = open ? audio.level(t) : null, db = reading?.peak ?? -Infinity;
      const target = Number.isFinite(db) ? Math.max(0, Math.min(1, (db + 60) / 60)) : 0;
      h.shown = target >= h.shown ? target : Math.max(target, h.shown - dt * .8); // falls 48 dB a second
      const now = Number.isFinite(db) ? db.toFixed(0) : '-60';
      if (h.meter.getAttribute('aria-valuenow') !== now) h.meter.setAttribute('aria-valuenow', now);
      // The hold: the engine's highest peak of the last 1.5 s, a column of the track's ink that waits while the level falls.
      const hold = open ? audio.hold(t) : null, at = hold != null && hold > -60 ? Math.min(1, (hold + 60) / 60) : null;
      paintMeter(h, h.shown, at, open);
    }
    if (open) raf = requestAnimationFrame(frame);
  }

  // ===== ● on an audio track whose input is not open: arm it, then start the take once it is open (sync, below). It
  // waits OPEN_WAIT_MS at most, then gives up in words (the input's error, said again even when it is the one it
  // already had, else that it did not open); ● or ■ cancels it before that.
  const OPEN_WAIT_MS = 8000;
  let prepared: {t: number; start: () => void; armed: boolean; error: string | null; cleared: boolean; timer: number} | null = null;
  function prepareRecord(armed: number, start: () => void): boolean {
    const i = input(), t = looper.withAudio ?? armed; // the input records for the alongside audio track too
    if (!isAudio(t) || !i || i.open || takeRecording()) return false;
    prepared = {t, start, armed: i.armed, error: i.error ?? null, cleared: !i.error, timer: window.setTimeout(giveUp, OPEN_WAIT_MS)};
    // Opens the input (macOS may ask for the microphone now); one armed that did not open, or failed, is asked again.
    audio.arm(true);
    changed(); // ● shows the take starting
    return true;
  }
  function endPrepared() { if (prepared) { clearTimeout(prepared.timer); prepared = null; } }
  function giveUp() {
    const p = prepared; if (!p) return;
    prepared = null;
    say(input()?.error || 'The input didn’t open. Check ' + nm(p.t) + '’s input, then press ● again.');
    changed();
  }
  function cancelRecord() { if (prepared) { endPrepared(); changed(); } }
  // The take starts once the input is open; it does not if the input fails (a new error, or the same one again after
  // it cleared: sync says it), is disarmed or the record target changes.
  function settlePrepared() {
    const p = prepared, i = input(); if (!p) return;
    if (i?.armed) p.armed = true;
    if (!i?.error) p.cleared = true;
    if (!i || (i.error && (i.error !== p.error || p.cleared)) || target() !== p.t || !isAudio(p.t) || (p.armed && !i.armed && !i.open)) { endPrepared(); return; }
    if (i.open) { endPrepared(); p.start(); }
  }

  // ===== The question about tempo, after a file lands whose own differs from the song's. The engine holds it back
  // while anything plays or records and drops it when its part goes; the sheet follows. Tempos print as the display does.
  const bpm = (v: number) => String(Math.round(v * 10) / 10);
  let asking: {id: string; close(): void} | null = null, answered = '';
  function syncQuestion() {
    const offer = state()?.tempoOffer ?? null, id = offer ? [offer.files.map(bpm).join(), bpm(offer.song), offer.canUse].join('|') : '';
    if (!offer) answered = '';
    if (asking && asking.id !== id) { asking.close(); asking = null; }
    if (!offer || asking || id === answered) return;
    const files = offer.files.map(bpm), many = files.length > 1;
    const listed = many ? files.slice(0, -1).join(', ') + ' and ' + files[files.length - 1] : files[0];
    const message = (many ? 'These files are ' : 'This file is ') + listed + ' BPM. The song is ' + bpm(offer.song) + ' BPM.';
    const detail = offer.canUse ? 'The song can take ' + (many ? 'the first file’s' : 'the file’s') + ' tempo. The audio stays as it is.'
      : 'Matching changes the speed, not the pitch.';
    const q = question(message, detail, offer.canUse ? (many ? 'Use ' + files[0] + ' BPM' : 'Use its tempo') : 'Match the song', 'Keep as is');
    const mine = asking = {id, close: q.close};
    void q.answer.then(yes => {
      if (asking === mine) asking = null;
      if (yes == null) return;
      answered = id;
      audio.answerTempo(yes ? offer.canUse ? 'use' : 'match' : 'keep');
    });
  }

  // ===== State
  let lastNotice: string | null = null, lastError: string | null = null;
  /** The key of a notice's problem that goes on until the notice changes. */
  let goingOn: string | null = null;
  /** The take that recorded (null: none) when a failed take was told; undefined: nothing is told. */
  let failedDuring: string | null | undefined;
  function tellProblem(p: Problem, take: string | null) {
    if (p.level === 'attention') { attention(p.key, p.text, {log: p.log, ongoing: p.ongoing, ms: p.ms}); return; }
    failedDuring = take;
    risk(p.key, p.text, {log: p.log, action: {label: 'OK', ends: true, run: () => {}}});
  }
  const unmonitoring = new Set<number>(); // tracks whose monitoring the feedback guard has asked to stop
  function sync() {
    const s = state();
    for (const t of kinds.keys()) kind(t);
    if (s) for (const [t, p] of panels) syncPanel(t, p);
    syncHeads();
    // The engine's notices and the input's errors, once each: a problem in its line; a refusal of what was asked, or an
    // input that will not open, in the band's voice. A take that failed is said until the next one records.
    const notice = s?.notice ?? null, error = s?.input.error ?? null, take = s?.recording == null ? null : JSON.stringify(s.recording);
    if (failedDuring !== undefined && take && take !== failedDuring) { failedDuring = undefined; ended('recording'); }
    if (notice !== lastNotice) {
      if (goingOn) { ended(goingOn); goingOn = null; }
      const p = notice ? audioProblem(notice) : null;
      if (p) { tellProblem(p, take); if (p.ongoing) goingOn = p.key; } else if (notice) say(notice);
    }
    if (error && error !== lastError) say(error);
    lastNotice = notice; lastError = error;
    sayAlerts();
    settlePrepared();
    syncQuestion();
    // The output became the built-in speakers while the built-in microphone is monitored: monitoring stops.
    const risk = s ? feedback() : null;
    s?.tracks.forEach((track, t) => {
      if (!track?.monitor) { unmonitoring.delete(t); return; }
      if (!risk || unmonitoring.has(t)) return;
      unmonitoring.add(t); audio.setMonitor(t, false);
      reasons.set(t, {text: risk, until: performance.now() + 5000}); say(risk);
    });
    changed();
  }
  audio.subscribe(sync);
  audio.onError(text => say(text));
  return {
    available, isAudio, kind, requestKind, panel, head, readout: readoutOf,
    inputWord: t => ({text: sourceWord(t), short: shortWord(t), label: nm(t) + ' input: ' + [deviceName(), sourceWord(t)].filter(Boolean).join(', ')}),
    wake, prepareRecord, preparing: () => !!prepared, cancelRecord,
    focus(t) {
      const root = isAudio(t) ? panels.get(t)?.el : kinds.get(t)?.el;
      root?.querySelector<HTMLElement>('button:not(:disabled)')?.focus();
    },
  };
}
