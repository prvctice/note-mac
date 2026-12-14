/* Audio & MIDI (docs/ui-pass/PLAN.md stage 11; DIRECTION.md, Desktop and web): the website's one settings page, for the
   browser's permissions, in the kit shell, docked in the split view. Website only (the desktop's are Settings → Audio
   and MIDI, settings-panel.ts); it does not float (floats: false). Its door is the Sound panel's head (the key
   "Audio & MIDI", sound-panel.ts, website only); the "Input on" indicator a connected input shows on the rail opens it
   too (device-setup.ts).

   The browser's own code drives it as it always has (src/input/device-setup.ts and device-controls.ts; the Web MIDI
   keyboard, src/input/midi.ts and rust-midi.ts), by the ids it has always read: the view is built once, as this module is
   evaluated (src/app.ts imports it before ./core/main.js, which attaches the MIDI keyboard), and waits in #panel-park
   until the panel shows it. The kit controls carry those ids, or keep the native element hidden inside them:
     Audio input   #audio-input-device (a picker over the native select), #audio-input-connect (Connect input / Cancel /
                   Disconnect: device-setup writes its words), #audio-input-refresh (Look again), #audio-input-status
                   (the display's hint), #audio-input-controls (shown while an input is connected): #audio-input-channel (a
                   picker), #audio-input-gain (a knob over the range) and #audio-input-db, #audio-input-meter (the level,
                   flat), #audio-input-peak, #audio-input-monitor (the Monitor latch over the checkbox).
     Output        #audio-output-test (Test sound), #audio-output-select and #audio-output-default (where the browser
                   lets a page choose its output), #audio-output-status.
     MIDI keyboard #midi-connect (its words are the keyboard code's), #midi-ind (a lamp that lights on each message),
                   #midi-status, #midi-device-row with #midi-device (a picker), #midi-channel (a picker), #midi-panic
                   (Release held notes), #midi-disconnect (Disconnect).
   The display reads out the input and the keyboard in use; a touched control names itself; the hint is the newest of
   the status lines (the input's, the output's, the keyboard's). */
import type {SidePanel, PanelContext} from '../side-panel.js';
import {h, key, latch, pickerForSelect, knobForRange, section, labelled, columns} from '../kit.js';
import type {DisplayPart, Words} from '../kit.js';
import {desktop} from '../../desktop/client.js';

declare module '../side-panel.js' {
  interface SidePanelIds { 'audio-midi': true }
}

interface AudioMidiView {
  readonly el: HTMLElement;
  rest(): DisplayPart[];
  hint(): Words;
  onChange(fn: () => void): () => void;
}

const CHANNELS = [['all', 'All channels'], ...Array.from({length: 16}, (_, i) => [String(i), 'Channel ' + (i + 1)])];

function buildView(): AudioMidiView {
  const listeners = new Set<() => void>(), changed = () => { for (const fn of [...listeners]) fn(); };
  const line = (tag: 'p' | 'span', id: string, text = '') => { const e = h(tag, 'kit-sr'); e.id = id; e.textContent = text; e.setAttribute('role', 'status'); return e; };
  const select = (id: string, label: string, ...options: string[][]) => { const s = h('select'); s.id = id; s.setAttribute('aria-label', label); for (const [v, t] of options) { const o = h('option'); o.value = v; o.textContent = t; s.append(o); } return s; };
  const keyed = (id: string, label: string, hint: Words, compact = true) => { const b = key(label, {compact, hint}); b.id = id; return b; };
  let said = 0, last = '';
  // Each status line, as its writer changes it: the newest is the hint.
  const watch = (e: HTMLElement) => new MutationObserver(() => { if (e.textContent && !e.hidden) { last = e.id; said++; } changed(); }).observe(e, {childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ['hidden']});

  // ===== Audio input.
  const inputSelect = select('audio-input-device', 'Input device', ['default', 'System default']);
  const inputPicker = pickerForSelect(inputSelect, {label: 'Input device', width: 260, hint: ['a microphone or an audio interface', 'a mic or an interface']});
  const connect = keyed('audio-input-connect', 'Connect input', ['the browser asks to use it', 'asks to use it'], false);
  const refresh = keyed('audio-input-refresh', 'Look again', 'list the inputs again');
  const inputStatus = line('p', 'audio-input-status', 'Input off');
  const channelSelect = select('audio-input-channel', 'Channels');
  const channelPicker = pickerForSelect(channelSelect, {label: 'Channels', width: 220, compact: true, hint: ['all of the input’s channels, or one', 'all channels, or one']});
  const gain = h('input'); gain.type = 'range'; gain.id = 'audio-input-gain'; gain.min = '-24'; gain.max = '12'; gain.step = '1'; gain.value = '0'; gain.setAttribute('aria-label', 'Input gain');
  const db = h('output', 'kit-sr'); db.id = 'audio-input-db'; db.textContent = '0 dB';
  const gainKnob = knobForRange(gain, {label: 'Gain', setting: 'compact', format: v => (v > 0 ? '+' : '') + v + ' dB', hint: ['how loud the input comes in', 'the input’s level']});
  const meter = h('meter', 'am-meter') as HTMLMeterElement; meter.id = 'audio-input-meter'; meter.min = 0; meter.max = 1; meter.low = .02; meter.high = .9; meter.optimum = .4; meter.value = 0; meter.setAttribute('aria-label', 'Input level');
  const peak = h('span', 'am-peak'); peak.id = 'audio-input-peak'; peak.textContent = 'No signal';
  const monitorBox = h('input'); monitorBox.type = 'checkbox'; monitorBox.id = 'audio-input-monitor'; monitorBox.hidden = true; monitorBox.tabIndex = -1;
  const monitor = latch('Monitor', {on: () => monitorBox.checked, compact: true, hint: ['hear the input through NOTE: use headphones', 'hear it: use headphones', 'hear the input'],
    set: v => { monitorBox.checked = v; monitorBox.dispatchEvent(new Event('change', {bubbles: true})); }});
  // The checkbox is written by device-setup (cleared on each connect): the latch follows it.
  const checked = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'checked')!;
  Object.defineProperty(monitorBox, 'checked', {configurable: true, get() { return checked.get!.call(this); }, set(v: boolean) { checked.set!.call(this, v); monitor.sync(); }});
  monitor.el.append(monitorBox);
  const controls = h('div', 'am-controls', labelled('Channels', channelPicker.el), h('div', 'am-line', gainKnob.el, db, h('div', 'am-level', meter, peak)), monitor.el);
  controls.id = 'audio-input-controls'; controls.hidden = true;
  const input = section('Audio input', labelled('Device', h('div', 'am-line', inputPicker.el, refresh)), h('div', 'am-line', connect), inputStatus, controls);

  // ===== Output.
  const test = keyed('audio-output-test', 'Test sound', ['a short tone through this output', 'a short tone']);
  const choose = keyed('audio-output-select', 'Choose output', ['pick headphones or an interface', 'pick an output']); choose.hidden = true;
  const system = keyed('audio-output-default', 'System default', ['back to the computer’s output', 'the computer’s output']); system.hidden = true;
  const outputStatus = line('p', 'audio-output-status', 'System output. Choose headphones or your interface in your computer’s sound settings.');
  const output = labelled('Output', h('div', 'am-line', test, choose, system));
  input.append(output, outputStatus);

  // ===== MIDI keyboard.
  const midiConnect = keyed('midi-connect', 'Connect MIDI keyboard', ['the browser asks to use it', 'asks to use it'], false);
  const lamp = h('i', 'lamp am-lamp'); lamp.id = 'midi-ind'; lamp.title = 'Incoming MIDI activity'; lamp.setAttribute('aria-label', 'MIDI activity');
  const midiStatus = line('p', 'midi-status', 'Your MIDI keyboard plays the selected instrument.');
  const deviceSelect = select('midi-device', 'MIDI device');
  const devicePicker = pickerForSelect(deviceSelect, {label: 'Keyboard', width: 260, hint: 'the keyboard that plays'});
  const deviceRow = h('div', 'am-row', labelled('Keyboard', devicePicker.el)); deviceRow.id = 'midi-device-row'; deviceRow.hidden = true;
  const channelMidi = select('midi-channel', 'MIDI channel', ...CHANNELS);
  const channelMidiPicker = pickerForSelect(channelMidi, {label: 'Channel', width: 200, hint: ['the channel your keyboard plays on', 'its channel']});
  const panic = keyed('midi-panic', 'Release held notes', 'lets go of every held note');
  const disconnect = keyed('midi-disconnect', 'Disconnect', ['stop listening to the keyboard', 'stop listening']);
  const midi = section('MIDI keyboard', h('div', 'am-line', midiConnect, lamp), midiStatus, deviceRow, labelled('Channel', channelMidiPicker.el), h('div', 'am-line', panic, disconnect));

  for (const e of [inputStatus, outputStatus, midiStatus]) watch(e);
  // The input's controls come and go with its connection; the keyboard's row with its devices.
  for (const e of [controls, deviceRow]) new MutationObserver(changed).observe(e, {attributes: true, attributeFilter: ['hidden']});
  // Selects filled or set by their writers.
  for (const s of [inputSelect, deviceSelect]) s.addEventListener('change', changed);
  const el = h('div', 'pg am-page', columns(input, midi, {min: 240}), inputSelect, channelSelect, deviceSelect, channelMidi);
  const nameOf = (s: HTMLSelectElement) => s.selectedOptions[0]?.textContent || '';
  return {el, onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    rest: () => [{label: 'input', value: controls.hidden ? 'off' : nameOf(inputSelect) || 'on'},
      {label: 'keyboard', value: !deviceRow.hidden && deviceSelect.value ? nameOf(deviceSelect) : 'none'}],
    // The newest line in forms, longest first: the whole line, its first sentence, then that sentence to its first colon
    // or comma (the line stays whole as text for assistive tech). The display prints the longest that fits, never cut.
    hint: () => { void said; const e = last ? document.getElementById(last) : null; const t = (e?.textContent || inputStatus.textContent || '').trim(); return linesOf(t); }};
}

/** A status line's forms, longest first (duplicates dropped). */
function linesOf(t: string): string[] {
  const sentence = t.split(/(?<=[.!?])\s/)[0], clause = sentence.split(/[:,;]\s/)[0];
  return [...new Set([t, sentence, clause].filter(Boolean))];
}

/** The view, built as this module is evaluated (before ./core/main.js) on the website, parked until the panel mounts. */
const park = typeof document !== 'undefined' && !desktop ? (() => {
  let p = document.getElementById('panel-park');
  if (!p) { p = document.createElement('div'); p.id = 'panel-park'; p.hidden = true; p.inert = true; p.className = 'kit'; document.body.append(p); }
  return p;
})() : null;
export const audioMidiView: AudioMidiView | null = park ? buildView() : null;
if (park && audioMidiView) park.append(audioMidiView.el);

/** The Audio & MIDI panel (website). */
export function audioMidiPanel(_doc: Document): SidePanel {
  let ctx: PanelContext | null = null, off: (() => void) | null = null;
  const show = (): void => { if (!ctx || !audioMidiView) return; ctx.display?.rest(audioMidiView.rest()); ctx.status(audioMidiView.hint()); };
  return {
    id: 'audio-midi', title: 'Audio & MIDI', floats: false,
    focusRoot: () => document.getElementById('audio-input-connect'),
    mount(root, context) {
      if (!audioMidiView) return;
      ctx = context || null;
      root.append(audioMidiView.el);
      off = audioMidiView.onChange(show);
      show();
    },
    unmount() { off?.(); off = null; ctx = null; if (audioMidiView && park) park.append(audioMidiView.el); },
  };
}
