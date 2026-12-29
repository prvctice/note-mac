/* Settings: what you set once, in the kit shell, desktop only. It opens from
   NOTE → Settings… (⌘,; side-panel.ts handles the key once this panel is registered) in a window of its own, never
   docked beside the scene (windowOnly).

   Pages, each a few sections of Settings (the kit's Setting: its label and one plain line of help at the left, its one
   control at the right; in a short panel the section's label steps to the left and the help steps out):
     Audio    Output: its device (a picker; "System default" first), its Buffer (a picker of four steps, each its frames
              and milliseconds at the open rate: smaller feels tighter, larger stops crackles; the output reopens with
              it, as a device change does) and Test sound. Input: the device audio tracks record from. The display reads
              out the open output, its rate and the buffer in use (what the device runs, which may not be the step
              chosen: a device that refuses the size keeps its own, and the display's line says so). Monitor, gain and
              latency trim are per track (the track's input sheet).
     MIDI     Keyboards: choose one; the lit row is the connected keyboard, a press on another connects it, on the lit one
              disconnects it; Look again scans. Key response, channel (all, 1–16) and Release for held notes.
     DAW      Ableton Link
              shares tempo and beat. The DAW guide is read-only. MIDI Out, transport and Link Audio are independent session-only opt-ins.
     Export   Format (the one Library → Songs → Export… and File → Export audio… use; MP3 only with the add-on) and WAV's
              bit depth (24-bit, or 32-bit float).
     Assistant  The assistants NOTE connects for you (Claude Code, the Claude app, Codex: Connect / Update / Disconnect,
                Claude Code by hand when `claude` is not found), any other assistant (Copy setup: the MCP snippet), and
                the door to Skills (every tool is on once an assistant is
                connected). The screen is the proof it is connected: who last used NOTE, when, and the skill it ran.
     Skills   The recipes an assistant follows in NOTE: Built in (NOTE's
              own, read only) and Yours (Add…: Choose a file… or Ask your assistant…), in the Sound panel's folders. A
              row is a skill's pictogram in its pair, its name and one line; the chosen row has Open (its own window,
              src/ui/skill-window.ts) and ⋯. The screen says what to say to your assistant to use it, in lamps in its
              ink, which connected assistants can run it, and when it last ran.
     Look     The case's color, eight flat blocks (look-settings.ts; the choice itself: src/ui/look.ts).
     General  The instrument library's folder and the songs'; the version, and Updates: Check for updates and Download
              updates (latches, on by default: src/ui/update-notice.ts), when it last checked and what is happening.

   Everything comes from the native side, so the same panel runs in a floating window: the session's published state
   (src/desktop/client.ts: the output, MIDI, the audio input), desktop_settings (src/desktop/settings.ts: the outputs
   list, the folders, the MCP server, the assistants, the version) and the skills (src/desktop/skills.ts). Choices go back the same way: selectOutput, outputBuffer, testOutput, audioDevice,
   midiConnect / midiSwitch / midiRefresh / midiConfigure / midiPanic. The export choices are the shared
   store's (note.export-format.v1, note.export-wav-depth.v1), followed across windows. Each Setting has at most one plain
   line of help; results and errors are the display's. */
import {controllerSettings} from './controller-settings.js';
import {dawSetup} from './daw-setup.js';
import {videoSettings} from './video-settings.js';
import {lookSettings} from './look-settings.js';
import {NoteDeal} from '../note-deal.js';
import type {SidePanel, PanelContext} from '../side-panel.js';
import {h, key, iconKey, inked, picker, selector, latch, row, list, reading, path, section, setting, openMenu} from '../kit.js';
import type {DisplayPart, Option, Words, GraphicDraw, MenuItem} from '../kit.js';
import {snapshot, subscribe, desktopSend, desktopEnsure, desktopSelectOutput, desktopSetBuffer, desktopTestOutput, desktopCanOpenDevice, fail} from '../../desktop/client.js';
import {BUFFER_STEPS, DEFAULT_BUFFER, bufferFrames} from '../../desktop/output-choice.js';
import {settingsBridge, type DesktopSettings, type LinkStatus, type SettingsOutputs, type SettingsPaths, type SettingsAbout, type SettingsFolder, type SettingsAssistant, type AssistantId, type AssistantLink} from '../../desktop/settings.js';
import {alert as notifyAlert, confirm as notifyConfirm} from '../notify.js';
import {skillsBridge, skillWindow, skillAddWindow, onSkillsChanged, reason, type SkillSummary} from '../../desktop/skills.js';
import {listFolder} from '../list-folder.js';
import {GLYPH, glyphOf, tile, skillInk, paperInk, sayGraphic, centred, ranWords, typeset} from '../skills-ui.js';
import {AUDIO_FORMATS, formatWord, lastAudioFormat, rememberAudioFormat, wavDepth, rememberWavDepth, RATES, rateWord, exportRate, rememberExportRate, type AudioFormat, type WavDepth, type ExportRate} from '../../desktop/export.js';
import {NoteStorage} from '../../core/storage.js';
import {midiChoices} from '../../desktop/controller-map.js';
import {copyText} from '../copy-text.js';
import {followUpdate, lastCheck, reviewUpdate, showBackups, chooseBackup, updateChecksOn, setUpdateChecks, updateDownloadsOn, setUpdateDownloads, updateStatus} from '../update-notice.js';
import type {GraphicPainter} from '../kit.js';
import {footLive, ticker, fill, word, dbShare} from './foot-live.js';

// ===== The foot screens. Audio: the output's level, from the master strip's meter (the mixer's one
// value per strip: a single bar, not a pair), its peak held for two seconds, over a dB scale. MIDI: a strip of 88 key
// dots, a note a MIDI keyboard holds lit in the on ink (the note bus's MIDI presses). The other pages: one line.
const level = {rms: -Infinity, peak: -Infinity, held: -Infinity, at: 0};
function outputMeter(g: GraphicPainter): string {
  const W = g.lampCols, H = g.lampRows, x0 = 6, w = W - x0 - 2, bh = Math.min(6, Math.max(2, H - 8)), y = H - 4 - bh;
  if (w < 40 || H < 8) return 'none';
  const x = (db: number) => x0 + Math.round(dbShare(db) * (w - 1)), on = Number.isFinite(level.rms) ? x(level.rms) : x0 - 1;
  const lit = on >= x0 ? fill([], x0, y, on - x0 + 1, bh) : [], rest: number[] = [];
  for (let c = on + 1; c < x0 + w; c++) if ((c - x0) % 2 === 0) fill(rest, c, y, 1, bh);   // the unlit travel: every other column
  g.lamps(rest, g.white, .12); g.lamps(lit, g.white, .9);
  if (Number.isFinite(level.held) && level.held > -48) g.lamps(fill([], x(level.held), y - 1, 1, bh + 2), g.ink('on'));
  word(g, 'out', x0, y - 1);
  for (const db of [-48, -24, -12, -6, 0]) { const xx = x(db); g.lamps([xx, H - 2], g.white, .4); word(g, db ? '−' + Math.abs(db) : '0', xx, H, {centre: true}); }
  const f = (v: number) => Number.isFinite(v) ? v.toFixed(1) : '-inf';
  return `meter rms ${f(level.rms)} peak ${f(level.held)}`;
}
function midiKeys(g: GraphicPainter): string {
  // All 88 keys when the screen has two lamp columns for each; a narrower screen (the docked panel is at most 760 wide)
  // shows the keys round middle C that fit, never fewer than two octaves.
  const W = g.lampCols, H = g.lampRows, n = Math.min(88, Math.floor((W + 1) / 2)), pitch = Math.max(2, Math.floor((W + 1) / n));
  const low = Math.max(21, Math.min(109 - n, 60 - Math.floor(n / 2))), x0 = Math.floor((W - (n * pitch - 1)) / 2), kw = pitch - 1;
  const G = Math.max(6, Math.min(18, H - 6)), y0 = H - G, bh = Math.round(G * .6);
  if (n < 25 || H < 10) return 'none';
  const held = footLive.midiHeld, quiet: number[] = [], lit: number[] = [];
  for (let m = low; m < low + n; m++) {
    const x = x0 + (m - low) * pitch, black = [1, 3, 6, 8, 10].includes(m % 12);
    if (held.has(m)) fill(lit, x, y0 - 2, kw, (black ? bh : G) + 2); else fill(quiet, x, y0, kw, black ? bh : G);
    if (m % 12 === 0) word(g, 'c' + (m / 12 - 1), x, y0 - 3);
  }
  g.lamps(quiet, g.white, .2); g.lamps(lit, g.ink('on'));
  return 'midi held ' + ([...held].sort((a, b) => a - b).join(',') || '-');
}

declare module '../side-panel.js' {
  interface SidePanelIds { settings: true }
}

export const SETTINGS_PAGES = [{id: 'audio', title: 'Audio'}, {id: 'midi', title: 'MIDI'}, {id: 'daw', title: 'DAW'}, {id: 'video', title: 'Video Out'}, {id: 'export', title: 'Export'},
  {id: 'assistant', title: 'Assistant'}, {id: 'skills', title: 'Skills'}, {id: 'look', title: 'Look'}, {id: 'general', title: 'General'}] as const;
export type SettingsPage = typeof SETTINGS_PAGES[number]['id'];

/** The MIDI page with no keyboard: what to do, in plain words. */
export const NO_KEYBOARDS = 'No keyboards found. Connect a USB or Bluetooth MIDI keyboard, then press Look again.';
/** When an assistant last used NOTE, in plain words ("just now", "12 minutes ago", "today at 1:05 PM", "yesterday at
    9:40 AM", "Tuesday at 6:02 PM", "3 Nov"). */
export function whenWords(at: number, now = Date.now()): string {
  const ago = now - at, day = (t: number) => { const d = new Date(t); d.setHours(0, 0, 0, 0); return d.getTime(); };
  const time = new Date(at).toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'});
  if (ago < 60_000) return 'just now';
  if (ago < 3_600_000) { const m = Math.round(ago / 60_000); return m + (m === 1 ? ' minute ago' : ' minutes ago'); }
  const days = Math.round((day(now) - day(at)) / 86_400_000);
  if (days <= 0) return 'today at ' + time;
  if (days === 1) return 'yesterday at ' + time;
  if (days < 7) return new Date(at).toLocaleDateString([], {weekday: 'long'}) + ' at ' + time;
  return new Date(at).toLocaleDateString([], {day: 'numeric', month: 'short'});
}
/** Each assistant's state in one plain line, under its name (its lamp lit when connected to this copy). */
const LINK_WORDS: Record<AssistantId, Record<Exclude<AssistantLink, 'occupied'>, string>> = {
  codex: {
    none: 'Not connected',
    connected: 'Configured for new Codex sessions',
    older: 'Connected to an older copy of NOTE',
    missing: 'Open Codex once to create its settings folder',
    unreadable: 'Codex settings could not be read',
  },
  claudeCode: {
    none: 'Not connected',
    connected: 'Connected for every new session',
    older: 'Connected to an older copy of NOTE',
    missing: 'Not installed',
    unreadable: 'Its settings could not be read',
  },
  claudeApp: {
    none: 'Not connected',
    connected: 'Connected for every chat',
    older: 'Connected to an older copy of NOTE',
    missing: 'Not installed: install Claude and open it once',
    unreadable: 'Its settings file is not valid; NOTE leaves it alone',
  },
};
const DEPTHS: Option<WavDepth>[] = [{value: '24', label: '24-bit'}, {value: '32f', label: '32-bit float'}];
const CHANNELS: Option<string>[] = [{value: 'all', label: 'All channels'}, ...Array.from({length: 16}, (_, i) => ({value: String(i), label: 'Channel ' + (i + 1)}))];
const kHz = (rate: number) => (rate / 1000).toLocaleString('en', {maximumFractionDigits: 1}) + ' kHz';
/** A buffer as it reads: its frames and their milliseconds at `rate` ("256 · 5.3 ms"). */
export const bufferWords = (frames: number, rate: number) => frames + ' · ' + (frames / rate * 1000).toFixed(1) + ' ms';
type Send = Parameters<typeof desktopSend>[0];

/** The panel's view, built on each mount (its state is the native side's, read again). */
interface View {
  readonly el: HTMLElement;
  rest(page: string): DisplayPart[];
  hint(page: string): Words;
  /** A page shown (its lists read again). */
  shown(page: string): void;
  /** The page's own screen graphic, and a key that changes when it must be drawn again (null: none of its own). */
  graphic(page: string): {key: string; draw: GraphicDraw | null} | null;
  dispose(): void;
}

/** The native session owns these routes. Opening this page never advertises a port or shares audio. */
function linkSettings(bridge: DesktopSettings) {
  let state: LinkStatus | null = null, visible = false, saving = false, timer = 0, serial = 0;
  const lamp = (id: string) => {
    const value = reading('…', {lamp: false});
    value.el.id = 'settings-' + id + '-status';
    value.el.classList.add('set-state');
    return value;
  };
  const status = lamp('link'), midiStatus = lamp('midi-out'), audioStatus = lamp('link-audio');
  status.el.setAttribute('role', 'status');
  const enabled = latch('Link', {on: () => !!state?.enabled, disabled: () => !state || saving,
    set: on => void request(() => bridge.setLink(on, false)),
    hint: ['share tempo and beat on your local network until you quit NOTE', 'share tempo and beat']});
  enabled.el.id = 'settings-link-enabled';
  const startStop = latch('Sync Start/Stop', {on: () => !!state?.syncStartStop, disabled: () => !state?.enabled || saving,
    set: on => void request(() => bridge.setLink(true, on)),
    hint: ['playback starts on the next bar with peers', 'start on the next bar']});
  startStop.el.id = 'settings-link-start-stop';
  const midi = latch('MIDI Out', {on: () => !!state?.midiOut.enabled, disabled: () => !state || saving,
    set: on => void request(() => bridge.setMidiOut(on), midiStatus),
    hint: ['send live playing and timeline notes to other apps on this Mac', 'send notes on this Mac']});
  midi.el.id = 'settings-midi-out';
  const mix = latch('Link Audio', {on: () => !!state?.audioEnabled, disabled: () => !state?.enabled || saving,
    set: on => void request(() => bridge.setLinkAudio(on), audioStatus),
    hint: 'share the stereo mix with Link Audio peers on your network'});
  mix.el.id = 'settings-link-audio';
  const monitorTip = h('p', 'set-note');
  const body = section('Connect to a DAW',
    setting('Editable notes', midi.el, midiStatus.el), monitorTip, dawSetup(),
    setting('Tempo and beat', enabled.el, status.el),
    setting('Playback', startStop.el, 'Sync Play and Stop in both apps. Start recording in your DAW.'),
    setting('Stereo mix', mix.el, audioStatus.el),
    h('p', 'set-note', 'Link Audio shares the mix and monitored inputs on your local network, even with NOTE muted.'));

  function sync() {
    enabled.sync(); startStop.sync(); midi.sync(); mix.sync();
    const peers = state?.peers ?? 0;
    const text = !state ? '…' : !state.enabled ? 'Off · Local network, this session only'
      : !peers ? 'Waiting for peers on your local network'
      : peers + (peers === 1 ? ' peer' : ' peers') + ' · ' + Number(state.tempo.toFixed(2)) + ' BPM'
        + (state.waiting ? ' · Starting next bar' : '');
    status.set(text, !!state?.enabled && peers > 0);
    const out = state?.midiOut;
    monitorTip.hidden = !out?.enabled;
    const tip = state?.audioEnabled
      ? 'Turning off NOTE sound keeps MIDI and the stereo mix going. Turn off Link Audio for MIDI Only.'
      : 'Switch NOTE + MIDI to MIDI Only beside Loop to hear just your DAW. Keep the track unmuted. In MIDI Only, record in your DAW.';
    if (monitorTip.textContent !== tip) monitorTip.textContent = tip;
    midiStatus.set(!out ? '…' : out.error || (!out.enabled ? 'Play keys or send timeline notes on this Mac'
      : out.port + ' · ' + out.notes + (out.notes === 1 ? ' note sent' : ' notes sent') + (out.held ? ' · ' + out.held + ' held' : '')),
      !!out?.enabled && !out.error);
    audioStatus.set(!state ? '…' : !state.enabled ? 'Turn on Link first' : !state.audioEnabled ? 'Instruments and effects'
      : (state.audioSending ? 'Sending NOTE → Mix' : 'Waiting for a listener on NOTE → Mix')
        + (state.audioDropped ? ' · ' + state.audioDropped + ' frames dropped' : ''), !!state?.audioSending);
  }

  async function request(change?: () => Promise<LinkStatus>, errorLamp = status) {
    if (!visible || saving) return;
    // A press supersedes an in-flight poll. Never light a latch until the native owner accepts it.
    clearTimeout(timer);
    const ticket = ++serial;
    if (change) { saving = true; sync(); }
    let error = '';
    try {
      const next = await (change ? change() : bridge.linkStatus());
      if (ticket !== serial) return;
      state = next;
    } catch (e) {
      if (ticket !== serial) return;
      error = String((e as Error)?.message ?? e);
    }
    saving = false;
    sync();
    if (error) errorLamp.set(error, false);
    if (visible && (state?.enabled || state?.midiOut.enabled || error))
      timer = window.setTimeout(() => void request(), error ? 3500 : 500);
  }

  return {body, visible(on: boolean) {
    visible = on;
    clearTimeout(timer);
    if (on) { sync(); void request(); }
    else { ++serial; saving = false; state = null; }
  }};
}

function buildView(changed: () => void, turn: (page: string) => void): View {
  const bridge = settingsBridge();
  const offs: (() => void)[] = [];
  const send = (message: Send) => { desktopEnsure(); void desktopSend(message).catch(fail); };
  let flash: Words = '', flashTimer = 0, error = '';
  const say = (text: Words) => { flash = text; clearTimeout(flashTimer); flashTimer = window.setTimeout(() => { flash = ''; changed(); }, 4000); changed(); };
  const failed = (e: unknown) => { error = String((e as Error)?.message ?? e).replace(/^Error: /, ''); changed(); };

  // ===== Audio
  let outputs: SettingsOutputs | null = null, pending = false, outputKey = '';
  const outputOptions = (): Option<string>[] => [{value: '', label: 'System default'}, ...(outputs?.devices || []).map(d => ({value: d.id, label: d.name}))];
  const change = async (run: () => Promise<unknown>) => {
    if (pending) return; pending = true; error = ''; syncAudio();
    try { await run(); } catch (e) { failed(e); } finally { pending = false; syncAudio(); }
  };
  const outDisabled = () => pending || !!snapshot.output?.changing || !desktopCanOpenDevice();
  const outPicker = picker<string>({label: 'Output device', options: outputOptions(), value: () => snapshot.output?.deviceId ?? '', width: 340,
    choose: id => { void change(() => desktopSelectOutput(id || null)); }, disabled: outDisabled, hint: 'what NOTE plays through'});
  outPicker.el.id = 'settings-output';
  // Buffer: the four steps, each as the frames it asks for and their milliseconds at the open rate.
  const rateNow = () => snapshot.output?.sampleRate || 48000;
  const bufferOptions = (): Option<number>[] => BUFFER_STEPS.map(step => ({value: step, label: bufferWords(bufferFrames(step, rateNow()), rateNow())}));
  const bufferPicker = picker<number>({label: 'Buffer', options: bufferOptions(), value: () => snapshot.output?.buffer ?? DEFAULT_BUFFER, width: 200,
    choose: step => { void change(() => desktopSetBuffer(step)); }, disabled: () => outDisabled() || snapshot.output?.available === false || snapshot.audioTracks?.recording != null,
    hint: ['smaller feels tighter, larger stops crackles', 'smaller is tighter']});
  bufferPicker.el.id = 'settings-buffer';
  let bufferRate = rateNow();
  const test = key('Test sound', {hint: ['a short sound through this output', 'a short sound'], run: () => { void change(desktopTestOutput); }}); test.id = 'settings-test-sound';
  const readOutputs = () => { if (bridge) bridge.outputs().then(o => { outputs = o; outPicker.setOptions(outputOptions()); changed(); }).catch(failed); };
  const inputOptions = (): Option<string>[] => {
    const i = snapshot.audioTracks?.input;
    return [{value: '', label: i?.simulated ? 'Test input' : 'System default'}, ...(i?.devices || []).map(d => ({value: d.id, label: d.name}))];
  };
  const inPicker = picker<string>({label: 'Input device', options: inputOptions(), value: () => snapshot.audioTracks?.input.selected ?? '', width: 340,
    choose: id => { if (snapshot.audioTracks) send({type: 'audioDevice', deviceId: id || null}); },
    disabled: () => !snapshot.audioTracks || snapshot.audioTracks.recording != null, hint: () => snapshot.audioTracks ? 'what audio tracks record from' : ['not available in this copy of NOTE', 'not in this copy']});
  inPicker.el.id = 'settings-input';
  let inputKey = '';
  function syncAudio() {
    const o = snapshot.output, key = JSON.stringify([o?.deviceId, o?.name, o?.sampleRate, o?.available]);
    if (key !== outputKey) { outputKey = key; readOutputs(); }
    outPicker.sync();
    if (rateNow() !== bufferRate) { bufferRate = rateNow(); bufferPicker.setOptions(bufferOptions()); }
    bufferPicker.sync();
    test.disabled = outDisabled() || snapshot.hardMuted || o?.available === false;
    const i = snapshot.audioTracks?.input, ik = JSON.stringify([i?.devices, i?.simulated]);
    if (ik !== inputKey) { inputKey = ik; inPicker.setOptions(inputOptions()); }
    inPicker.sync();
  }
  const audio = [section('Output', setting('Device', outPicker.el, 'What NOTE plays through.'),
      setting('Buffer', bufferPicker.el, 'Smaller feels tighter; larger stops crackles.'), setting('Check', test, 'Plays a short sound through it.')),
    section('Input', setting('Device', inPicker.el, 'What audio tracks record from.'))];

  // ===== MIDI
  let midiKey = '';
  const midiList = h('div', 'set-midi-list');
  const lookAgain = key('Look again', {hint: 'scan for keyboards', run: () => {
    if (snapshot.midi.enabled) { send({type: 'midiRefresh'}); return; }
    const {off, on} = midiChoices(NoteStorage.read('midiDevice'));
    send({type: 'midiConnect', off, on});
  }});
  lookAgain.id = 'settings-midi-look';
  const inputs = () => snapshot.midi.inputs;
  const current = () => inputs().find(i => i.handle === snapshot.midi.current) ?? inputs()[0] ?? null;
  function midiRows() {
    const m = snapshot.midi;
    const rows = m.devices.map(d => {
      const on = () => inputs().some(i => i.id === d.id), paired = () => snapshot.midi.daw === d.id;
      return row({name: d.name || 'MIDI keyboard', lit: on,
        hint: () => on() ? ['on: press to turn off', 'on'] : paired() ? ['its buttons work with the keyboard', 'buttons'] : 'press to turn on',
        choose: () => {
          if (paired()) return;
          if (snapshot.midi.enabled) { send({type: 'midiSwitch', id: d.id, on: !on()}); return; }
          const {off, on: extra} = midiChoices(NoteStorage.read('midiDevice'));
          send({type: 'midiConnect', off: off.filter(x => x.id !== d.id && x.name !== d.name), on: [...extra, {id: d.id, name: d.name}]});
        }});
    });
    midiList.replaceChildren(list(rows, {label: 'Keyboards', empty: NO_KEYBOARDS}));
    return rows;
  }
  let rows = midiRows();
  const channelValue = () => { const c = current()?.channel; return c == null ? 'all' : String(c); };
  const channel = picker<string>({label: 'Channel', options: CHANNELS, value: channelValue, width: 200, hint: 'the channel your keyboard plays on',
    choose: v => controllers.channel(v === 'all' ? null : Number(v))});
  channel.el.id = 'settings-midi-channel';
  const release = key('Release', {hint: 'lets go of every held note', run: () => send({type: 'midiPanic'})}); release.id = 'settings-midi-release';
  function syncMidi() {
    const m = snapshot.midi, key = JSON.stringify(m.devices);
    channel.el.disabled = !m.inputs.length;
    if (key !== midiKey) { midiKey = key; rows = midiRows(); }
    for (const r of rows) r.sync();
    channel.sync();
  }
  const controllers = controllerSettings();
  controllers.body.id = 'settings-controller-map';
  controllers.body.hidden = true;
  const showMap = key('Controllers', {hint: 'MIDI monitor and control assignments', run: () => {
    const opening = controllers.body.hidden;
    controllers.body.hidden = !opening;
    showMap.setAttribute('aria-expanded', String(opening));
    showMap.classList.toggle('lit', opening);
    controllers.visible(opening);
    if (opening) controllers.body.scrollIntoView({block: 'nearest'});
  }});
  showMap.id = 'settings-controllers';
  showMap.setAttribute('aria-controls', controllers.body.id);
  showMap.setAttribute('aria-expanded', 'false');
  const midi = [section('Keyboards', midiList, controllers.response, controllers.error,
    setting('Channel', channel.el, 'The channel your keyboard plays on.'),
    setting('Find keyboards', lookAgain, 'Check for newly connected keyboards.'),
    setting('MIDI controls', h('div', 'controller-keys', showMap, release), 'Release stops any notes left sounding.')), controllers.body];
  offs.push(controllers.dispose);
  const link = bridge && linkSettings(bridge);
  if (link) offs.push(() => link.visible(false));
  const daw = link ? [link.body] : [section('Connect to a DAW', h('p', 'set-note', 'DAW connections are unavailable.'))];

  // ===== Export
  let mp3: boolean | null = null;
  const formatOptions = (): Option<AudioFormat>[] => AUDIO_FORMATS.filter(f => f !== 'mp3' || mp3).map(f => ({value: f, label: formatWord(f)}));
  const format = selector<AudioFormat>({label: 'Format', options: formatOptions(), value: lastAudioFormat, choose: f => { rememberAudioFormat(f); changed(); },
    hint: ['File → Export audio… and the song rows use it', 'what Export audio… uses']});
  const depth = selector<WavDepth>({label: 'Bit depth', options: DEPTHS, value: wavDepth, choose: d => { rememberWavDepth(d); changed(); },
    hint: () => wavDepth() === '32f' ? ['every sample as rendered, no dither', 'no dither'] : ['dithered, as most tools expect', 'dithered']});
  const rate = selector<ExportRate>({label: 'Sample rate', options: RATES.map(r => ({value: r, label: rateWord(r)})), value: exportRate, choose: r => { rememberExportRate(r); changed(); },
    hint: () => exportRate() === 'device' ? ['the rate your output plays at', 'the output’s rate'] : exportRate() === '96000' ? ['M4A and MP3 stay at 48 kHz', 'M4A, MP3: 48 kHz'] : ['every export renders at it', 'every export']});
  if (bridge) bridge.exports().then(e => { mp3 = e.mp3; format.setOptions(formatOptions()); changed(); }).catch(failed);
  const exportPage = [section('Audio', setting('Format', format.el, 'What Export audio… and the song rows make.'),
    setting('Sample rate', rate.el, 'Every export, stems too. M4A and MP3 stay at 48 kHz at most.')),
    section('WAV and stems', setting('Bit depth', depth.el, '24-bit is dithered; 32-bit float keeps every sample.'))];
  // Another window, or the song rows, chose: follow.
  const keys = [NoteStorage.keys.exportFormat.key, NoteStorage.keys.exportWavDepth.key, NoteStorage.keys.exportRate.key];
  const onStorage = (e: StorageEvent) => { if (keys.includes(e.key ?? '')) { format.sync(); depth.sync(); rate.sync(); changed(); } };
  window.addEventListener('storage', onStorage); offs.push(() => window.removeEventListener('storage', onStorage));

  // ===== Assistant: the assistants NOTE connects for you, any other, and the door to Skills (where the access switches'
  // job went). The screen is the proof it is truly connected: who last used NOTE, when, and the skill it ran (the record
  // note-mcp leaves each time an assistant starts it or reads a skill).
  let assistant: SettingsAssistant | null = null, busy = false, reopen = false, paths: SettingsPaths | null = null, about: SettingsAbout | null = null;
  const paper = paperInk;
  /** A row of the Assistant page (a Setting): the assistant's pictogram on its tile (a blank where none), its name over
      one line, its one key. */
  const asstRow = (glyph: string | null, name: string, help: HTMLElement, ctl: HTMLElement): HTMLDivElement => {
    help.classList.add('help');
    const who = h('div', 'who', glyph ? tile(GLYPH[glyph], paper, '') : h('span', 'skill-tile blank'), h('div', 'txt', h('span', 'lab', name), help));
    const r = h('div', 'kit-setting asst-row', who, h('div', 'ctl', ctl)); r.dataset.kit = 'setting';
    return r;
  };
  // Each assistant NOTE connects for you: its name over its state (a lamp, lit when connected to this copy, and one
  // plain line, read from its own settings), and the one key that changes it: Connect, Update (it names another copy)
  // or Disconnect. Claude Code without its `claude` found: a second row, the line to paste in Terminal and Copy;
  // Disconnect then copies the line that removes it.
  const NAMES: Record<AssistantId, string> = {codex: 'Codex', claudeCode: 'Claude Code', claudeApp: 'the Claude app'};
  const linked = (id: AssistantId, slug: string, title: string, glyph: string) => {
    const lamp = h('i', 'lamp'), words = h('span', null, '…');
    const state = h('span', 'state', lamp, words); state.id = 'settings-' + slug;
    const act = key('Connect', {hint: () => {
      const link = assistant?.[id].state;
      return link === 'connected' ? ['takes NOTE out of ' + NAMES[id], 'takes NOTE out'] : link === 'older' ? ['points it at this copy of NOTE', 'this copy'] : ['connects ' + NAMES[id] + ' to NOTE', 'connects it'];
    }, run: () => {
      const a = assistant; if (!a) return;
      const link = a[id].state;
      if (id === 'claudeCode' && !a.claudeCode.found && link === 'connected') { void copyText(a.claudeCode.remove, 'The command could not be copied.').then(() => say(['copied: paste it in Terminal to disconnect', 'copied: paste it in Terminal', 'copied']), failed); return; }
      relink(id, link !== 'connected');
    }}); act.id = 'settings-' + slug + '-key';
    const row = asstRow(glyph, title, state, act);
    // Claude Code by hand: the line, shortened in the middle, and Copy.
    const line = path(''); line.el.id = 'settings-' + slug + '-line';
    const copyLine = key('Copy', {hint: ['for Terminal: connects every Claude Code session', 'for Terminal'], run: () => {
      const add = byHand(); if (add) void copyText(add, 'The command could not be copied.').then(() => say(['copied: paste it in Terminal, then press Return', 'copied: paste it in Terminal', 'copied']), failed);
    }});
    copyLine.id = 'settings-' + slug + '-copy'; copyLine.setAttribute('aria-label', 'Copy the line for Terminal');
    const handRow = asstRow(null, 'Paste in Terminal', line.el, copyLine); handRow.classList.add('fill-help');
    // An entry naming another copy goes first (Claude Code refuses to add a name it has).
    const byHand = () => { const c = assistant?.claudeCode; return !c?.add ? '' : c.state === 'older' ? c.remove + ' && ' + c.add : c.add; };
    const rows = id === 'claudeCode' ? [row, handRow] : [row];
    return {rows, act,
      /** It is connected to this copy. */
      on: () => assistant?.[id].state === 'connected',
      /** Its key would connect it (Connect or Update, and pressable). */
      offers: () => !act.disabled && assistant?.[id].state !== 'connected',
      sync() {
        const a = assistant, link = a?.[id].state ?? 'none', server = !!a?.server;
        const by = id === 'claudeCode' && !!a && !a.claudeCode.found;
        words.textContent = !a ? '…' : id === 'claudeApp' && link === 'connected' && reopen ? 'Connected: quit and reopen Claude to finish'
          : by && link !== 'connected' ? 'Not connected: Claude Code was not found on this Mac' : link === 'occupied' ? 'Another server uses the name note' : LINK_WORDS[id][link];
        lamp.classList.toggle('on', link === 'connected'); row.classList.toggle('is-on', link === 'connected');
        act.querySelector('.kit-label')!.textContent = link === 'connected' ? 'Disconnect' : link === 'older' ? 'Update' : 'Connect';
        act.disabled = busy || !a || (link !== 'connected' && (!server || by || link === 'missing' || link === 'occupied' || (id !== 'claudeCode' && link === 'unreadable')));
        handRow.hidden = !by || link === 'connected';
        if (by) line.set(byHand());
        copyLine.disabled = !a?.claudeCode.add;
      }};
  };
  // The two Claude assistants first, then Codex.
  const code = linked('claudeCode', 'claude-code', 'Claude Code', 'terminal'), app = linked('claudeApp', 'claude-app', 'Claude app', 'chat');
  const codex = linked('codex', 'codex', 'Codex', 'terminal');
  const links = [code, app, codex];
  // Any other assistant: one quiet row, the standard MCP snippet to copy.
  const copySetup = key('Copy setup', {hint: ['the setup any assistant that takes an MCP server needs', 'its MCP setup'], run: () => {
    const t = assistant?.snippet; if (t) void copyText(t, 'The command could not be copied.').then(() => say(['setup copied: paste it into your assistant\'s MCP settings', 'setup copied', 'copied']), failed);
  }});
  copySetup.id = 'settings-mcp-snippet-copy'; copySetup.setAttribute('aria-label', 'Copy the setup for another assistant');
  const otherRow = asstRow(null, 'Another assistant', h('span', null, 'Any app that takes an MCP server'), copySetup); otherRow.id = 'settings-other';
  // The door to Skills: what the assistants can do in NOTE.
  const doorLine = h('span', null, '…'); doorLine.id = 'settings-skills-count';
  const showSkills = key('Show skills', {hint: ['the recipes your assistants follow in NOTE', 'the recipes'], run: () => turn('skills')}); showSkills.id = 'settings-show-skills';
  const assistantPage = [section('Connect', ...code.rows, ...app.rows, ...codex.rows, otherRow), section('What they can do', asstRow('recipe', 'Skills', doorLine, showSkills))];
  const libraryPath = path(''), songsPath = path('');
  libraryPath.el.id = 'settings-library-path'; songsPath.el.id = 'settings-songs-path';
  const reveal = (folder: SettingsFolder, label: string) => {
    const b = key('Show in Finder', {hint: 'opens the folder in Finder', run: () => { bridge?.reveal(folder).catch(failed); }});
    b.id = 'settings-reveal-' + folder; b.setAttribute('aria-label', 'Show ' + label + ' in Finder'); return b;
  };
  const version = reading('…'); version.el.id = 'settings-version';
  // Updates: a release build checks after each launch and every few hours, and downloads a new release by itself.
  const downloads = latch('Download updates', {on: () => updateChecksOn() && updateDownloadsOn(), disabled: () => !updateChecksOn(),
    set: setUpdateDownloads, hint: ['while NOTE is quiet', 'when quiet']});
  downloads.el.id = 'settings-update-downloads';
  const updates = latch('Check for updates', {on: updateChecksOn, set: on => { setUpdateChecks(on); downloads.sync(); },
    hint: ['every few hours; nothing about you is sent', 'every few hours']});
  updates.el.id = 'settings-update-checks';
  // When it last checked and what is happening, kept when a short panel drops the other help lines.
  let happening = '';
  const checked = reading(lastCheck()), state = h('span', 'set-state', checked.el);
  state.id = 'settings-update-state';
  const said = () => checked.set([lastCheck(), happening].filter(Boolean).join(' · '));
  const check = key('Check now', {hint: 'review new releases', run: () => {
    void reviewUpdate(check).finally(said);
  }});
  check.id = 'settings-check-now';
  offs.push(followUpdate(check, p => { happening = updateStatus(p); said(); }));
  const backups = key('Show in Finder', {hint: 'Library backups', run: () => { void showBackups().catch(failed); }});
  backups.id = 'settings-show-backups';
  const restore: HTMLButtonElement = key('Restore…', {hint: 'choose a backup by date', run: () => { void chooseBackup(restore).catch(failed); }});
  restore.id = 'settings-restore-backup';
  // The instrument library (where an assistant's instruments land) beside the songs: the folders NOTE keeps.
  const general = [section('Instrument library', setting('Folder', reveal('instruments', 'the instrument library'), libraryPath.el)),
    section('Songs', setting('Folder', reveal('songs', 'the songs'), songsPath.el), setting('Backups', h('span', 'set-keys', backups, restore), 'Made daily and before updates.')),
    section('NOTE', setting('Version', version.el), setting('Automatic', updates.el, 'Every few hours.'),
      setting('Downloads', downloads.el, 'While NOTE is quiet.'), setting('Updates', check, state))];
  // Another window changed it: follow.
  const onUpdates = (e: StorageEvent) => {
    if (e.key === NoteStorage.keys.updateChecks.key || e.key === NoteStorage.keys.updateDownloads.key) { updates.sync(); downloads.sync(); }
    if (e.key === NoteStorage.keys.update.key) said();
  };
  window.addEventListener('storage', onUpdates); offs.push(() => window.removeEventListener('storage', onUpdates));
  function syncAssistant() {
    const a = assistant;
    for (const l of links) l.sync();
    // The page's one primary key: the first assistant still to connect.
    let lead = false;
    for (const l of links) { const p: boolean = !lead && l.offers(); l.act.classList.toggle('primary', p); lead ||= p; }
    copySetup.disabled = !a?.snippet; otherRow.hidden = !!a && !a.server;
    changed();
  }
  const readAssistant = () => { if (bridge) bridge.assistant().then(a => { assistant = a; syncAssistant(); syncSkills(); }).catch(failed); };
  function relink(id: AssistantId, connect: boolean) {
    if (!bridge || busy) return;
    busy = true; error = ''; syncAssistant();
    say(connect ? ['connecting ' + NAMES[id], 'connecting'] : ['disconnecting ' + NAMES[id], 'disconnecting']);
    (connect ? bridge.connect(id) : bridge.disconnect(id)).then(a => {
      assistant = a; if (id === 'claudeApp') reopen = connect;
      say(!connect ? ['NOTE taken out of ' + NAMES[id], 'disconnected'] : id === 'claudeApp' ? ['connected: quit and reopen Claude', 'quit and reopen Claude', 'connected']
        : ['connected: start a new ' + NAMES[id] + ' session', 'connected: start a new session', 'connected']);
    }, e => { void notifyAlert(reason(e), {kind: 'error'}); readAssistant(); })
      .finally(() => { busy = false; syncAssistant(); syncSkills(); });
  }
  /** Who can run a skill now: the assistants connected to this copy, by name. */
  const ready = (): string => !assistant ? '…' : links.filter(l => l.on()).map(l => l === code ? 'Claude Code' : l === app ? 'Claude app' : 'Codex').join(' · ') || 'no assistant yet';
  /** The Assistant page's screen: who last used NOTE (in lamps, in the on ink), when, and the skill it ran. */
  function usedScreen(): {key: string; draw: GraphicDraw} {
    const a = assistant, u = a?.lastUsed ?? null, when = u ? whenWords(u.at) : '';
    const ran = !u?.skill ? '' : 'ran ' + u.skill + (u.skillAt != null && Math.abs(u.at - u.skillAt) > 6 * 3_600_000 ? ', ' + ranWords(u.skillAt) : '');
    const key = JSON.stringify([!!a, a?.server ?? null, u?.client ?? null, when, ran]);
    return {key, draw: g => {
      const top = centred(g, 8), side = (t: string, x: number, y: number, ink: string) => { if (t && x + g.textWidth(t, 'small') <= g.cols) g.text(t, x, y, {face: 'small', ink}); };
      if (a && !a.server) {
        g.text('mcp server', 0, g.lampRow(top) - 11);
        g.text('Not in this copy', 0, top, {face: 'small', ink: g.white, lamps: true, alpha: .55});
        return 'no server';
      }
      g.text('last used', 0, g.lampRow(top) - 11);
      if (!u) { g.text(a ? 'Not yet' : '…', 0, top, {face: 'small', ink: g.white, lamps: true, alpha: .55}); return 'last used none'; }
      if (g.textWidth(u.client, 'small') > g.lampCols) {   // a narrow screen: the small face
        g.text(u.client, 0, g.lampRow(top), {face: 'small', ink: g.ink('on')}); side(when, 0, g.lampRow(top) + 10, g.white);
        return 'last used(small) ' + u.client;
      }
      g.text(u.client, 0, top, {face: 'small', ink: g.ink('on'), lamps: true});
      const x = (g.textWidth(u.client, 'small') + 6) * 2;
      side(when, x, g.lampRow(top) + 1, g.white); side(ran, x, g.lampRow(top) + 10, g.ink('sound'));
      return 'last used ' + u.client + (ran ? ' ' + ran : '');
    }};
  }

  // ===== Skills: Built in and Yours, in the Sound panel's folders; a row is a skill's pictogram in its pair, its name
  // and one line; the chosen row has Open and ⋯ (each row shows them under the pointer or focus, as kit rows do). The
  // screen says what to say to your assistant to use the chosen one, who can run it now, and when it last ran.
  const store = skillsBridge();
  let skills: SkillSummary[] | null = null, chosenName = '', drawnSkills = '';
  const shut: Partial<Record<'builtIn' | 'yours', boolean>> = {};
  const skillsList = h('div', 'kit-list sound-list skills-list'); skillsList.setAttribute('role', 'list'); skillsList.setAttribute('aria-label', 'Skills'); skillsList.dataset.kit = 'list';
  const addKey = key('Add…', {compact: true, hint: ['a skill from a file, or one your assistant saves', 'add a skill']});
  addKey.classList.add('sound-add'); addKey.id = 'skills-add'; addKey.setAttribute('aria-haspopup', 'menu');
  addKey.addEventListener('click', e => {
    openMenu(addKey, [{label: 'Choose a file…', run: () => { void chooseFile(); }}, {label: 'Ask your assistant…', run: askAssistant}], {label: 'Add a skill', keyboard: e.detail === 0});
  });
  const skillsView = h('div', 'sound-view skills-view', skillsList); skillsView.dataset.layout = 'stack';
  const chosen = (): SkillSummary | null => skills?.find(s => s.name === chosenName) ?? skills?.[0] ?? null;
  const inkOf = (s: SkillSummary) => skillInk(skills ? Math.max(0, skills.indexOf(s)) : 0);
  /** A skill's Menu (its ⋯ and its right-click): Open, Copy to Yours or Show in Finder, Remove… (Yours). */
  const itemsFor = (s: SkillSummary): MenuItem[] => [{label: 'Open', run: () => openSkill(s)},
    s.builtIn ? {label: 'Copy to Yours', run: () => copySkill(s)} : {label: 'Show in Finder', run: () => revealSkill(s)},
    ...(s.builtIn ? [] : ['-' as const, {label: 'Remove…', danger: true, run: () => { void removeSkill(s); }}])];
  const menuAt = (s: SkillSummary, at: HTMLElement | {x: number; y: number}, keyboard: boolean) => openMenu(at, itemsFor(s), {label: 'Options for ' + s.title, keyboard});
  function skillRow(s: SkillSummary): HTMLElement {
    const lit = s === chosen(), ink = inkOf(s);
    const main = h('button', 'main', tile(glyphOf(s.icon), ink.bg, ink.fg, {solid: lit}), h('span', 'txt', h('span', 'name', typeset(s.title)), h('span', 'line', typeset(s.summary))));
    main.type = 'button'; main.dataset.skill = s.name; main.setAttribute('aria-pressed', String(lit));
    main.addEventListener('click', () => chooseSkill(s.name));
    main.addEventListener('dblclick', () => openSkill(s));
    // Return on the chosen row opens it (on another, the button's own press chooses it).
    main.addEventListener('keydown', e => {
      if (e.key !== 'Enter' || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || chosen()?.name !== s.name) return;
      e.preventDefault(); e.stopPropagation(); openSkill(s);
    });
    const open = key('Open', {compact: true, run: () => openSkill(s), hint: ['opens it in a window of its own', 'its own window']});
    open.classList.add('skill-open'); open.setAttribute('aria-label', 'Open ' + s.title);
    const more = iconKey('more', 'More', {compact: true}); more.classList.add('skill-more'); more.setAttribute('aria-label', 'Options for ' + s.title);
    more.addEventListener('click', e => { menuAt(s, more, e.detail === 0); });
    const r = h('div', 'kit-row skill-row' + (lit ? ' lit' : ''), main, h('div', 'row-keys', open, more));
    r.setAttribute('role', 'listitem'); r.dataset.kit = 'row'; r.dataset.skill = s.name;
    // A lit skill row wears its own ink (as a strip or a pattern does): its name, and the phrase on the screen.
    if (lit) inked(r, ink.bg, ink.fg);
    r.addEventListener('contextmenu', e => { e.preventDefault(); menuAt(s, {x: e.clientX, y: e.clientY}, e.button !== 2); });
    r.addEventListener('keydown', e => {
      if (e.key !== 'ContextMenu' && !(e.key === 'F10' && e.shiftKey)) return;
      e.preventDefault(); e.stopPropagation();
      const b = r.getBoundingClientRect(); menuAt(s, {x: b.left, y: b.bottom + 4}, true);
    });
    return r;
  }
  /** A folder: the Sound panel's (a chevron, its name, a quiet count, its key at the right), over its rows. */
  function folder(id: 'builtIn' | 'yours', name: string, of: SkillSummary[], keyEl: HTMLElement | null, empty: string): HTMLElement {
    const f = listFolder({id, name, toggle: () => { shut[id] = !shut[id]; drawSkills(true); }, keys: [keyEl]});
    f.count(of.length); f.open(!shut[id]);
    // Closed, a folder holding the chosen skill lights its lamp.
    f.head.classList.toggle('holds', !!shut[id] && of.includes(chosen()!));
    if (of.length) f.body.append(...of.map(skillRow)); else if (empty) f.body.append(h('div', 'sound-folder-empty', empty));
    return f.el;
  }
  /** The list drawn again (only when what it shows changed, unless forced), focus kept on the row or folder it was on. */
  function drawSkills(force = false): void {
    const all = skills ?? [], c = chosen();
    const key = JSON.stringify([all, c?.name ?? null, shut]);
    if (!force && key === drawnSkills) return;
    drawnSkills = key;
    const had = document.activeElement instanceof HTMLElement && skillsList.contains(document.activeElement) ? document.activeElement : null;
    // Focus goes back where it was: a folder's header, or the row it was in (its name, or the chosen row's if it went).
    const rowName = had?.closest<HTMLElement>('.kit-row')?.dataset.skill, row = (n: string) => `.kit-row[data-skill="${n}"] > .main`;
    const builtIn = all.filter(s => s.builtIn), yours = all.filter(s => !s.builtIn);
    skillsList.replaceChildren(folder('builtIn', 'Built in', builtIn, null, ''),
      folder('yours', 'Yours', yours, addKey, 'Skills you add, or that your assistant saves for you, appear here.'));
    const back = had === addKey ? addKey : had?.dataset.folder ? skillsList.querySelector<HTMLElement>(`.sound-folder[data-folder="${had.dataset.folder}"]`)
      : rowName ? skillsList.querySelector<HTMLElement>(row(rowName)) ?? (c ? skillsList.querySelector<HTMLElement>(row(c.name)) : null) : null;
    back?.focus({preventScroll: true});
  }
  skillsList.addEventListener('keydown', e => {
    // Up and Down travel the rows and the folders' headers that show.
    const t = e.target as HTMLElement;
    const mains = [...skillsList.querySelectorAll<HTMLButtonElement>('.sound-folder, .kit-row > button.main')].filter(b => b.getClientRects().length), at = mains.indexOf(t as HTMLButtonElement);
    if (at < 0) return;
    const to = e.key === 'ArrowDown' ? Math.min(mains.length - 1, at + 1) : e.key === 'ArrowUp' ? Math.max(0, at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? mains.length - 1 : -1;
    if (to < 0) return; e.preventDefault(); e.stopPropagation(); mains[to].focus(); mains[to].scrollIntoView({block: 'nearest'});
  });
  function chooseSkill(name: string): void { if (chosenName === name && chosen()?.name === name) return; chosenName = name; drawSkills(); changed(); }
  /** The list read again (a skill to choose once it is in: a new one, a copy). */
  function readSkills(choose: string | null = null): void {
    if (!store) return;
    store.list().then(list => { skills = list; 
      const named = !!choose && list.some(s => s.name === choose);
      if (named) { chosenName = choose; if (list.find(s => s.name === choose)!.builtIn) shut.builtIn = false; else shut.yours = false; }
      syncSkills();
      // A copy or a new one lands at the end of the list, often below what shows.
      if (named) skillsList.querySelector(`.kit-row[data-skill="${choose}"]`)?.scrollIntoView({block: 'nearest'});
    }).catch(failed);
  }
  function syncSkills(): void {
    const n = skills?.length;
    doorLine.textContent = n == null ? '…' : n + (n === 1 ? ' recipe' : ' recipes') + ' they follow in NOTE';
    drawSkills(); changed();
  }
  const fault = (e: unknown) => { void notifyAlert(reason(e), {kind: 'error'}); };
  function openSkill(s: SkillSummary): void { chooseSkill(s.name); skillWindow.open(s.name).catch(fault); }
  function copySkill(s: SkillSummary): void {
    store?.copy(s.name).then(c => { readSkills(c.name); say(['copied to Yours as ' + c.title, 'copied to Yours', 'copied']); }, fault);
  }
  function revealSkill(s: SkillSummary): void { store?.reveal(s.name).catch(fault); }
  async function removeSkill(s: SkillSummary): Promise<void> {
    if (!store || !(await notifyConfirm('Remove the skill “' + s.title + '”?', {detail: 'It goes to the Trash, so you can still get it back from there.', action: 'Remove'}))) return;
    try { await store.remove(s.name); readSkills(); say(['removed ' + s.title, 'removed']); } catch (e) { fault(e); }
  }
  async function chooseFile(): Promise<void> {
    if (!store) return;
    try { const c = await store.choose(); if (c) { readSkills(c.name); say(['added ' + c.title + ' to Yours', 'added ' + c.title, 'added']); } } catch (e) { fault(e); }
  }
  function askAssistant(): void { skillAddWindow.open().catch(fault); }
  /** The chosen skill's screen: what to say, in lamps in its ink (its summary when it gives no phrase). */
  function sayScreen(): {key: string; draw: GraphicDraw | null} {
    const c = chosen(); if (!c) return {key: 'none', draw: null};
    const ink = inkOf(c).bg;
    return {key: JSON.stringify([c.name, c.say, c.summary, ink]), draw: c.say ? sayGraphic(c.say, ink) : sayGraphic(c.summary, ink, {label: 'what it gives', quoted: false})};
  }
  // Another window added, copied or removed one (the add pop-up, a skill's window): read again, choose the one it names.
  offs.push(onSkillsChanged(name => readSkills(name)));

  // Back to the window (a session started meanwhile, a skill saved): what the assistants, the record and the skills say now.
  const onFocus = () => { if (shownPage === 'assistant' || shownPage === 'skills') { readAssistant(); readSkills(); } };
  window.addEventListener('focus', onFocus); offs.push(() => window.removeEventListener('focus', onFocus));
  let shownPage = '';
  syncAssistant();
  if (bridge) {
    bridge.paths().then(p => { paths = p; libraryPath.set(p.instruments); songsPath.set(p.songs); changed(); }).catch(failed);
    bridge.about().then(a => { about = a; version.set(a.version); changed(); }).catch(failed);
  }

  const video = videoSettings(changed);
  offs.push(() => video.dispose());
  const look = lookSettings(changed);
  offs.push(() => look.dispose(), NoteDeal.subscribe(() => { drawSkills(true); changed(); }));
  const pages: Record<SettingsPage, HTMLElement[]> = {audio, midi, daw, video: video.body, export: exportPage, assistant: assistantPage, skills: [skillsView], look: look.body, general};
  const el = h('div', 'settings-view');
  const PAGE_CLASS: Partial<Record<SettingsPage, string>> = {assistant: ' asst-page', skills: ' skills-page'};
  for (const [id, body] of Object.entries(pages)) { const pg = h('div', 'pg settings-page' + (PAGE_CLASS[id as SettingsPage] ?? ''), ...body); pg.dataset.page = id; el.append(pg); }

  offs.push(subscribe(() => { syncAudio(); syncMidi(); changed(); }));
  syncAudio(); syncMidi();
  const outputRest = (): DisplayPart[] => {
    const o = snapshot.output;
    if (!o || o.available === false) return [{label: 'output', value: o ? 'unavailable' : 'connecting'}];
    // The size in use (what the device runs), never the step asked for: null until a device at its own default calls back.
    const buffer = o.bufferFrames ?? null;
    return [{label: 'output', value: o.name}, {label: 'rate', value: kHz(o.sampleRate)}, ...(buffer != null ? [{label: 'buffer', value: bufferWords(buffer, o.sampleRate)}] : [])];
  };
  return {el,
    rest(page) {
      switch (page) {
        case 'midi': { const k = current(), c = k?.channel;
          return [{label: 'keyboard', value: k?.name || 'none'}, {label: 'channel', value: c == null ? 'all' : String(c + 1)}]; }
        case 'daw': return [];
        case 'video': return video.rest();
        case 'export': return [{label: 'format', value: formatWord(lastAudioFormat())}, {label: 'rate', value: rateWord(exportRate())}, {label: 'depth', value: DEPTHS.find(d => d.value === wavDepth())!.label}];
        case 'assistant': return assistant ? [{label: 'connected', value: links.filter(l => l.on()).length + ' of ' + links.length}, ...(skills ? [{label: 'skills', value: String(skills.length)}] : [])] : [];
        case 'skills': { const c = chosen(); return c ? [{label: 'ready in', value: ready()}, {label: 'last run', value: ranWords(c.lastRun)}] : []; }
        case 'look': return look.rest();
        case 'general': return [{label: 'version', value: about?.version || '…'}, {label: 'songs', value: paths?.songs || '…'}];
        default: return outputRest();
      }
    },
    hint(page) {
      if (flash) return flash;
      if (error) return error;
      if (page === 'video') return video.hint();
      if (page === 'audio') {
        const o = snapshot.output;
        if (o?.error) return o.error;
        if (o?.changing) return 'changing the output';
        // The device would not take the step: say what it runs instead.
        const asked = o ? bufferFrames(o.buffer, o.sampleRate) : null;
        if (o && o.available !== false && o.bufferFrames != null && o.bufferFrames !== asked)
          return [`this output runs at ${o.bufferFrames} frames, not ${asked}`, `runs at ${o.bufferFrames}, not ${asked}`];
        return '';
      }
      if (page === 'midi') return snapshot.midi.error || '';
      return '';
    },
    shown(page) {
      error = ''; shownPage = page;
      video.visible(page === 'video');
      link?.visible(page === 'daw');
      controllers.visible(page === 'midi' && !controllers.body.hidden);
      if (page === 'assistant' || page === 'skills') { readAssistant(); readSkills(); }
      if (page === 'audio') { readOutputs(); if (snapshot.audioTracks) send({type: 'audioRefresh'}); }
      if (page === 'export') { format.sync(); depth.sync(); }
    },
    graphic(page) { return page === 'assistant' ? usedScreen() : page === 'skills' ? sayScreen() : null; },
    dispose() { clearTimeout(flashTimer); for (const off of offs.splice(0)) off(); }};
}

/** The Settings panel. */
export function settingsPanel(_doc: Document): SidePanel {
  let ctx: PanelContext | null = null, view: View | null = null, offPage: (() => void) | null = null, offMidi: (() => void) | null = null, lastPage = '', said = '', hinted: string | null = null, graphicKey: string | null = null;
  // The output meter about twenty times a second while Audio shows; drawn when what it shows moved.
  let metered = '';
  const meter = ticker(() => {
    const m = footLive.meter('master'), now = performance.now();
    level.rms = m ? m.rms : -Infinity; level.peak = m ? m.peak : -Infinity;
    if (level.peak > level.held || now - level.at > 2000) { level.held = level.peak; level.at = now; }
    const key = [level.rms, level.held].map(v => Number.isFinite(v) ? v.toFixed(1) : '-').join('|');
    if (key !== metered) { metered = key; ctx?.display?.redraw(); }
  });
  // Every published state calls this: the display repaints only when what it reads out changed.
  const show = (): void => {
    if (!ctx || !view) return;
    const page = ctx.page() || 'audio';
    if (page !== lastPage) {
      lastPage = page;
      for (const p of view.el.querySelectorAll<HTMLElement>(':scope > .pg')) p.hidden = p.dataset.page !== page;
      view.shown(page);
      graphicKey = null;
      const draw = !footLive.connected ? null : page === 'audio' && footLive.meter('master') ? outputMeter : page === 'midi' ? midiKeys : null;
      if (!view.graphic(page)) ctx.display?.graphic(draw);
      if (draw === outputMeter) meter.start(); else meter.stop();
    }
    // A page's own screen (Assistant's last use, a skill's phrase): drawn again when what it shows changed.
    const own = view.graphic(page);
    if (own && own.key !== graphicKey) { graphicKey = own.key; ctx.display?.graphic(own.draw); }
    const rest = view.rest(page), text = JSON.stringify(rest), hint = view.hint(page);
    if (text !== said) { said = text; ctx.display?.rest(rest); }
    const hintKey = JSON.stringify(hint);
    if (hintKey !== hinted) { hinted = hintKey; ctx.status(hint); }
  };
  return {
    id: 'settings', title: 'Settings', floats: true, windowOnly: true, pages: SETTINGS_PAGES,
    mount(root, context) {
      ctx = context || null; lastPage = ''; said = ''; hinted = null;
      view = buildView(() => show(), page => ctx?.setPage(page));
      root.append(view.el);
      offPage = ctx?.onPage(show) || null;
      offMidi = footLive.onMidi(() => { if (lastPage === 'midi') ctx?.display?.redraw(); });
      show();
    },
    unmount() { meter.stop(); offMidi?.(); offMidi = null; ctx?.display?.graphic(null); offPage?.(); offPage = null; view?.dispose(); view?.el.remove(); view = null; ctx = null; },
  };
}
