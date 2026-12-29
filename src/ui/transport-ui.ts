/* Transport UI: the looper and everything that shows musical time. Styles: transport-ui.css.
   - The Tracks band, between the rail and the keys: a header per track (its name and instrument as words, and
     dot-icon caps: mute, solo, quantize with its grid and the options, quantize and the options each dropping a
     small menu; clicking the header selects the record target), zoom (lens − and + about a slider), the count-in
     and Follow, and the lanes (note-timeline.js, where notes are edited). The caps are the Display's own
     (display.icon: its glyphs, hovers and lit faces), drawn once the Display exists. No words of its own: the
     Display's caps are the transport; the looper's messages go to a visually hidden live region, and what it is doing
     (the count-in counting down, waiting for the first note, recording which track, a new take) is said once where the
     eye is: the band's toast while it is open, the scene's status line while it is closed (the voice). The rail word
     Tracks opens it. It is a mode, like Hide keys, not a layer:
     body.tracks-open sets --tracks-space (instrument-tokens.css), the scene's opening gives up that
     height over --note-dur-frame, other panels leave it open and Esc does not close it.
   - The Display (note-display.js) in #rail-display, the left of the rail, held to its natural width:
     the NOTE mark, the scene (the note-scene-shown event, scene-shell.js), the instrument's name, the
     time code (the looper's position), BPM, key and the sounding note (the note-readout event, main.js:
     {note, bpm, key, sound}), the click (the metronome) and the transport's caps. Each interactive part opens its panel
     or toggles its setting through a real button with its own owner and ARIA (#about-toggle on the web, #scene-browse,
     #audio-toggle, #hud, #rail-metronome: design-system.js, main.js writes its aria-pressed): this file only lays
     them, transparent, over the parts the Display reports (display.zones(), the note-display-zones
     event) and tells the Display which part is hovered, pressed or open. A part the Display cannot hold
     at this width is absent from zones(), and its button returns to the rail (.rail-word) as a dot-icon cap
     beside the Mixer's (display.icon: sound a wave, the tempo ♩=, the click the metronome, swinging as the Display's).
     The caps are this file's own buttons (#display-record, #display-play, #display-loop), laid the
     same way: ● is the one record (it opens #record-menu, design-system.js: Film + sound / Sound only, which
     start the take through main.js; while a take records it stops and saves it), ▶/■ plays and stops the
     tracks, and ↻ is the loop toggle (looper.setLoop, remembered like the band's open state).
     A notes-only host connects the same Record/Stop caps directly to its looper;
     their armed/recording indications follow that owner's published state.
   - The take, as main.js's note-recording event reports it (the one recorder: however a take starts or ends,
     this event says so): it brings a tracks pass with it, ● prints solid while it records, and the time code
     shows its elapsed time until the tracks run.
   - The progress bar along the top of the keys (the looper's position in its length; during a first take, the bars
     recorded so far with a tick at each bar line: the length the loop takes if you stop now).
   - The transport's keys work from anywhere, the band open or closed (not while typing, nor in a menu, dialog, panel or
     the sound page): ⌘R records and stops (as ●), Space plays and stops, Return goes to the start, ⌘Z / ⇧⌘Z undo and
     redo. The rest (Delete, the arrows, the edit chords, zoom) act on what the band shows, so only while it is open.
     No bare letter or symbol is a command: the computer keyboard is an instrument, so loop, metronome and count-in
     are clicked, never keyed.
   The Display's frame loop is the only one here (opts.onFrame runs update(): the time code and the progress
   bar); it runs only while time moves (a running loop, a first take, a recording, the click). The timeline
   paints its own frames. The band draws only what the looper records.
   Every control goes through the looper's API, and every word, light and cap follows its publish (render).
   One writer per state: Tracks' aria-expanded, the band's caps, the transport caps' labels and aria-pressed and
   #hud's aria-label are set here only; the doors' placement (style, .rail-word) and body.rail-wrapped too.
   The looper itself is the core's (src/record/looper-host.ts, made by main.ts): this file renders its publishes and
   says when a save failed (the band's status and toast, and the scene's status line while the band is closed).
   - Audio tracks (a host that has them: the desktop app; audio-track-ui.ts): a track's instrument Menu (the word under
     its name) starts with MIDI · Audio; an audio track's word opens its input sheet (device, channels, Monitor, latency
     trim: kit controls under a display) in place of the instruments, its word names the input ("Mono 1"), Arm and
     Monitor replace Quantize on its header (Monitor joins ⋯ on phones) and its level runs under the word. Choosing Audio
     closes the Menu; ● on an audio track whose input is
     not open arms it and counts in at least a bar, so the level shows before the take. The website passes no
     audioTracks: none of it is made there.
   src/app.ts makes it (createTransport) and hands its Display and timeline to the panel and the test facade. */
import {feltBeats, songMeter} from './time-signature.js';
import {LIMITS} from '../record/loop-format.js';
import {toast as notifyToast, alert as notifyAlert, notice, dismiss as dismissToast, state as notifyState} from './notify.js';
import type {DisplayIconValueInput, DisplayValues, DisplayZone, IconName, PartId} from './note-display.js';
import type {TimelineTakesEvent, TimelineView, TimelineVelocity} from './note-timeline.js';
import type {DrumLane} from './drum-lane.js';
import type {LooperHost, LooperState} from '../record/looper-host.js';
import type {Looper, TakeGroup, TrackInfo} from '../record/note-looper.js';
import type {NoteWindowEvents} from '../core/events.js';
import {trackIds, tracksRoom, tracksShown, tracksVary, trackLabel, trackName, cleanTrackName, TRACK_NAME_MAX} from '../core/tracks.js';
import {NoteDisplay, STATUS_SEP} from './note-display.js';
import {createVolumeLane} from './volume-lane.js';
import {NoteTimeline} from './note-timeline.js';
import {createNoteRollUi, type NoteRollUi} from './note-roll.js';
import {createTracksHeight} from './tracks-height.js';
import {NoteDeal} from './note-deal.js';
import {NoteInstruments} from '../audio/audio-instruments.js';
import {NoteStorage} from '../core/storage.js';
import {NoteStore} from '../core/store.js';
import {nextCountIn} from '../audio/click.js';
import type {Instrument} from '../core/instrument.js';
import type {NoteUIApi} from './note-ui.js';
import type {RecordMenu} from './design-system.js';
import type {Display} from './note-display.js';
import type {InstrumentLibrary} from '../desktop/library.js';
import {instrumentItems as libraryItems} from '../desktop/instrument-files.js';
import type {AudioTracks, AudioTrackControls} from './audio-track-ui.js';
import {createAudioTrackControls} from './audio-track-ui.js';
import type {SoundFields, SoundPage} from './sound-fields.js';
import {createSoundPage} from './sound-fields.js';
import {phaseOf, inPass, runs, capturing, type TransportPhase} from '../record/transport-phase.js';
import {PRIORITY, createMessageLine, printForms, refusalForms, firstForm, type Priority} from './message-line.js';
import {NOTHING_TO_PLAY} from './transport-ask.js';
import {askTrack, ticketed, settleTrackAsk, removalUndoable, NO_ASK, type TrackAsk} from './track-count.js';
import {recallSheet} from './recall.js';
import {followTempo, type PartTempo} from './audio-waveform.js';
import {bandShortcuts, printKeys} from './shortcuts.js';
import {keysTarget} from '../input/keys-target.js';
import {openMenu, contextMenu, dealKit, repaintAll, h as kh, iconKey, keycap, key as kitKey, display as kitDisplay, windowed, field as kitField} from './kit.js';
import {libraryFilesHere, saveTrackSound} from '../desktop/library-files.js';
import {desktopCapabilities} from '../desktop/capabilities.js';
import {TEXT_FIELDS as TEXT, type EditName, type EditTarget} from './edit-menu.js';
import type {MenuItem, KitMenu, TouchInfo} from './kit.js';

type ReadoutDetail = NoteWindowEvents['note-readout'];
/** The Display's sound while the keys play the drum pads. */
const DRUMS_SOUND = 'Drums';
/** The looper (src/record/note-looper.js, made by src/record/looper-host.ts) as the band drives it. */
type BandLooper = Looper;
/** The looper's publish as the band reads it (the last one, or the empty band's before the first). */
type BandState = Pick<LooperState, 'state' | 'layers' | 'beats' | 'waiting' | 'armed' | 'tracks'> & Partial<LooperState>;
interface Named { name: string }
/** The band's own storage keys (storage.ts STORAGE_KEYS). */
type BandKey = 'tracksOpen' | 'tracksSplit' | 'tracksFollow' | 'tracksSnap' | 'tracksGrid';
interface CapOptions { title?: string; on?: () => unknown; value?: () => DisplayIconValueInput; reserve?: string }
interface MenuFor { t: number; kind: string; button: HTMLElement | null; group: number | null }

export interface TransportOptions {
  instrument: Instrument;
  looperHost: LooperHost;
  ui: NoteUIApi;
  /** The record menu ● opens (design-system.ts), if the page has it. */
  recordMenu: RecordMenu | null;
  /** Native notes can record independently while media capture is unavailable. */
  recordTracks?: boolean;
  /** Audio tracks: the desktop app's (src/platform/index.ts); the website has none (null), and nothing of them is made. */
  audioTracks?: AudioTracks | null;
  /** Sound fields' page (a track's attitude and environment, every knob): only with the desktop app's hidden pro flag;
      otherwise (a normal launch, the website) none (null), and the instrument word opens its menu. */
  soundFields?: SoundFields | null;
  /** Library instruments: the desktop app's (src/desktop/library.ts); the website has none (null). They join the
      instrument menu after the built-ins, under a rule. */
  library?: InstrumentLibrary | null;
  /** One line on the scene's status line (scene-shell.ts, made after the band), for `ms` (its default when omitted; ''
      clears it): while the band is closed, a failed loop save and what the looper is doing (the voice, below). quiet:
      shown, not announced (the band's live region speaks the looper's states). A notice unless `priority` says
      otherwise: the looper's own narration passes at state priority, so its next held line ends it. */
  sayOnScene(text: string, ms?: number, quiet?: boolean, priority?: Priority): void;
  /** Hold a line on the scene while a state lasts (null: let it go); a passing line covers it only for its moment. */
  holdOnScene?(text: string | null): void;
  /** Export the open song (the desktop app's, src/desktop/export.ts exportOpenSong: audio in the format last used, or
      MIDI), as File → Export audio… (⇧⌘E) and Export MIDI… (⌥⇧⌘E) do; the band's ⋯ offers both under Undo. The
      website has none (null), and offers nothing. */
  exportSong?: ((kind: 'audio' | 'midi' | 'stems' | 'video' | 'dawproject') => void) | null;
  /** The browser’s local file picker and download, or the desktop File menu’s Save song as file… action. */
  openSongFile?: (() => void) | null;
  saveSongFile?: (() => void) | null;
  /** Open the shortcuts where the app keeps them (the desktop's Help panel, its Keyboard shortcuts page): ⋯ → Shortcuts
      opens it in place of the band's own sheet, which the website keeps (null). */
  openShortcuts?: (() => void) | null;
}
/** What the band gives the rest of the page (src/app.ts; src/ui/menu-actions.ts runs the menu bar's items through it). */
export interface TransportApi {
  display: Display;
  timeline: TimelineView;
  preparing(): boolean;
  setDrumLane(lane: DrumLane | null): void;
  /** A transport command, as its key runs it: 'playStop', 'record', 'toStart', 'undo', 'redo' (undo and redo act on the
      song with the band closed too, as ⌘Z does; never under the sound page). True when it ran. */
  transport(name: 'playStop' | 'record' | 'toStart' | 'undo' | 'redo'): boolean;
  /** The Edit menu's commands on the band's selection, as their keys run them: only while the band shows its lanes. */
  readonly edits: EditTarget;
  /** The band open. */
  isOpen(): boolean;
  /** Open or close the band (its rail word's press). */
  toggle(): void;
  /** Choose audio files to bring onto tracks (the desktop): onto the selected track, at the playhead. */
  importAudio(): boolean;
  /** Move, duplicate, insert or delete the cycle range on every track (Edit → Section). */
  section(op: 'move' | 'duplicate' | 'insert' | 'delete'): void;
  /** The loop on or off (↻). */
  toggleLoop(): void;
  /** A message outside a panel (the menu bar's, an export's, a capture's): a toast, or an alert when it is a refusal or
      a failure (alert: true says so outright); hold: a toast that stands until the next (notify.ts). */
  say(text: string, hold?: boolean, alert?: boolean): void;
}

/** The Tracks band, the Display and the transport's caps; null on a page without the rail. */
export function createTransport({instrument: host, looperHost, ui: NoteUI, recordMenu, recordTracks=false, audioTracks=null, soundFields=null, library=null, sayOnScene, holdOnScene, exportSong=null, openSongFile=null, saveSongFile=null, openShortcuts=null}: TransportOptions): TransportApi | null {
  const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
  if (!$('instrument-rail')) return null;
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string | null, text?: string | null) => { const node = document.createElement(tag); if (cls) node.className = cls; if (text != null) node.textContent = text; return node; };
  // Once every page script has run: later scripts add parts this one names (scene-shell.js, the panels' doors). Page
  // scripts are modules, which run after parsing (readyState is already 'interactive') and before DOMContentLoaded,
  // so the event is still to come unless the navigation has recorded it.
  const afterPageScripts = (fn: () => void) => {
    const nav = performance.getEntriesByType?.('navigation')[0] as PerformanceNavigationTiming | undefined;
    const pending = document.readyState === 'loading' || (nav ? !nav.domContentLoadedEventStart : document.readyState !== 'complete');
    if (pending) document.addEventListener('DOMContentLoaded', fn, {once: true}); else setTimeout(fn);
  };
  // The band's own keys, as text, through the one storage layer (storage.ts STORAGE_KEYS).
  const store = {get: (id: BandKey) => NoteStorage.read(id), set: (id: BandKey, value: string) => { NoteStorage.write(id, value); }};
  const OPEN_KEY = 'tracksOpen', SPLIT_KEY = 'tracksSplit', FOLLOW_KEY = 'tracksFollow', SNAP_KEY = 'tracksSnap', GRID_KEY = 'tracksGrid';
  const rail = $('instrument-rail'), body = document.body;

  // ===== The band: a header per track (a column aligned to its lane) and the lanes, the full width. The
  // transport is the Display's (● ▶ ↻); the band has no words of its own.
  const band = el('section', 'tracks-band'); band.id = 'tracks-band';
  band.setAttribute('aria-label', 'Tracks'); band.inert = true;
  // The band's top edge: the player's height (tracks-height.ts), given back before the
  // band's first style (a kept height shows from the first frame, no travel). Dragged, the lanes and the headers are laid
  // out at once each frame (the timeline, made below), so they stay aligned.
  createTracksHeight({rail, band, relayout: () => { timeline.resize(); showView(); }});
  const heads = el('div', 'tracks-heads');
  // The track headers' own column inside it (one row per lane; the Drums lane's label stays outside, at the foot).
  const laneHeads = el('div', 'tracks-lanes-heads'); heads.append(laneHeads);
  // ===== The Drums lane (drum-lane.ts; the desktop's drum machine): a slim row under the lanes, the timeline's foot,
  // with its label ("Drums", the kit) at the foot of the headers. While the song has drums with a beat the band grows by
  // the lane (body.tracks-drums: --tracks-drums), so the tracks keep their height; without, it is gone.
  // Its Mute and Solo (drumCaps, below) stand at the label's right in the track headers' Mute and Solo columns.
  const drumsHead = el('div', 'tracks-drums-head'); drumsHead.hidden = true;
  const drumsWord = el('span', 'tracks-drums-name', 'Drums'), kitWord = el('span', 'tracks-drums-kit');
  drumsWord.setAttribute('aria-hidden', 'true'); kitWord.setAttribute('aria-hidden', 'true');
  drumsHead.append(drumsWord, kitWord); heads.append(drumsHead);
  let drumLane: DrumLane | null = null, unDrums = () => {};
  function syncDrums() {
    const on = !!drumLane?.blocks();
    if (drumsHead.hidden === on) drumsHead.hidden = !on;
    document.body.classList.toggle('tracks-drums', on);
    const kit = on ? drumLane!.kit() : '';
    if (kitWord.textContent !== kit) kitWord.textContent = kit;
    // Mute and Solo follow the engine's drums strip (set here, in the Mixer docked or popped out, by MCP).
    const st = on ? drumLane!.strip() : {mute: false, solo: false};
    const was = drumMute.getAttribute('aria-pressed') + '|' + drumSolo.getAttribute('aria-pressed');
    drumMute.setAttribute('aria-pressed', String(st.mute)); drumSolo.setAttribute('aria-pressed', String(st.solo));
    drumsHead.toggleAttribute('data-muted', st.mute);
    if (was !== st.mute + '|' + st.solo) madeDisplay?.refreshIcons();
  }
  function setDrumLane(lane: DrumLane | null) {
    unDrums(); drumLane = lane; timeline.setFoot(lane);
    unDrums = lane ? lane.subscribe(() => { syncDrums(); timeline.refresh(); }) : () => {};
    syncDrums();
  }
  // A cap: a 44px target holding one of the Display's flat caps (display.icon draws it with its glyph, `icon`, once
  // the Display exists: bandIcons()). Its words become its hidden label; aria-label and title name it.
  const bandCaps: [HTMLButtonElement, IconName, CapOptions][] = [], isPressed = (b: Element) => b.getAttribute('aria-pressed') === 'true', isExpanded = (b: Element) => b.getAttribute('aria-expanded') === 'true';
  const capButton = (words: string, cls: string, handler: (event: MouseEvent) => void, aria: string, icon: IconName, opts: CapOptions = {}): HTMLButtonElement => {
    const b = el('button', 'tracks-cap ' + cls, words); b.type = 'button'; b.onclick = handler;
    if (aria) b.setAttribute('aria-label', aria); b.title = opts.title || aria;
    bandCaps.push([b, icon, opts]); return b;
  };
  // The Drums lane's Mute and Solo: the track headers' caps (the same glyphs, lit in the same ink, the same 44 wide
  // targets in the same columns), on the lane's one row; the Mixer's Drums strip's switches (drum-lane.ts latch).
  const drumMute = capButton('Mute', 'tracks-mute', () => drumLane?.latch('mute', !drumLane.strip().mute), 'Mute Drums', 'mute', {on: () => isPressed(drumMute)});
  const drumSolo = capButton('Solo', 'tracks-solo', () => drumLane?.latch('solo', !drumLane.strip().solo), 'Solo Drums', 'solo', {on: () => isPressed(drumSolo)});
  drumMute.setAttribute('aria-pressed', 'false'); drumSolo.setAttribute('aria-pressed', 'false');
  const drumCaps = el('div', 'tracks-caps tracks-drums-caps'); drumCaps.append(drumMute, drumSolo); drumsHead.append(drumCaps);
  // Quantize, per track: – · 1/4 · 1/8 · 1/16 and their triplets (the grid in beats; 0 is off), printed beside its
  // glyph, and how far it moves a note (Strength, 100% all the way). The looper keeps the original timing.
  // An audio part's three settings, as the Menu prints them and their windows type them (GAIN_DB; fades in beats,
  // as long as the part at most).
  const decibels = (v: number) => (v > 0.04 ? '+' : v < -0.04 ? '−' : '') + Math.abs(Math.round(v * 10) / 10), beats = (v: number) => String(Math.round(v * 100) / 100);
  type PartValues = {gain: number; fadeIn: number; fadeOut: number; length: number};
  const fadeSound = (key: 'fadeIn' | 'fadeOut', title: string) => ({title, key, unit: 'beats', reserve: '88.88', min: 0, step: .25, text: beats,
    read: (p: PartValues) => p[key], max: (p: PartValues) => p.length, said: (p: PartValues) => p[key] ? beats(p[key]) + ' beats' : 'Off'});
  const PART_SOUND = {
    'part-volume': {title: 'Part volume', key: 'gain' as 'gain', unit: 'dB', reserve: '−60.0', min: -60, step: .5, text: decibels, read: (p: PartValues) => p.gain,
      max: (_: PartValues) => 12, said: (p: PartValues) => decibels(p.gain) + ' dB'},
    'fade-in': fadeSound('fadeIn', 'Fade in'), 'fade-out': fadeSound('fadeOut', 'Fade out'),
  };
  const QUANTIZE: [number, string, string][] = [[0, '–', 'Off'], [1, '1/4', '1/4'], [0.5, '1/8', '1/8'], [0.25, '1/16', '1/16'],
    [2 / 3, '1/4T', '1/4 triplet'], [1 / 3, '1/8T', '1/8 triplet'], [1 / 6, '1/16T', '1/16 triplet']];
  const strengthOf = (t: number) => Math.round((looper.quantizeStrength?.(t) ?? 1) * 100);
  const quantizeOf = (t: number) => QUANTIZE.find(([d]) => Math.abs(d - (+looper.quantized(t) || 0)) < 1e-6) || QUANTIZE[0];
  const phone = matchMedia('(max-width: 700px)');
  // The instrument a track plays (main.js: the track's own, else the selection) and its name. main.js changes it
  // (the instrument's setTrackInstrument): on the armed track through the selection, so the Display and Sound follow.
  const instrumentOf = (t: number) => host.trackInstrument(t);
  // A library instrument (desktop) is named by the library, a built-in by the catalog.
  const builtin = (id: string) => NoteInstruments.list.some(r => r.id === id);
  const nameOf = (id: string) => (library && !builtin(id) ? library.name(id) : NoteInstruments.resolve(id).name);
  const instrumentName = (t: number) => nameOf(instrumentOf(t));
  const setTrackInstrument = (t: number, id: string) => host.setTrackInstrument(t, id);
  // Selecting a track (its header): it becomes the record target (looper.arm) and the selection (Delete clears it;
  // paste lands on it). The header wears the ring while the track is the selection.
  const selectTrack = (t: number) => { looper.arm(t); timeline.select({kind: 'track', track: t}); timeline.revealLane(t); if (soundPage?.isOpen()) soundPage.open(t); };
  // A track's name everywhere the band says it (src/core/tracks.ts trackLabel: its own, the song's, else "Track N"). A
  // name just typed stands in for the engine's until the engine shows it (or a moment has passed), so the header never
  // flashes the old name back.
  const typedNames = new Map<number, {name: string | null; at: number}>();
  const word = (t: number): string => {
    const typed = typedNames.get(t);
    if (typed) {
      const own = trackLabel(looper, t), want = typed.name ?? trackName(t);
      if (own === want || performance.now() - typed.at > 2500) typedNames.delete(t); else return want;
    }
    return trackLabel(looper, t);
  };
  // A header: the track's identity on the left (its name, which selects it; under it the instrument, which opens the
  // chooser) and its caps flush right in two rows (mute solo, quantize options). Clicking the header anywhere outside its buttons
  // selects the track too.
  // A header for every track a song can use (tracksRoom: four on the desktop, two on the website), built once; those past
  // the song's own count (tracksShown) are hidden, and come and go as tracks are added and removed (showTracks).
  let volume: ReturnType<typeof createVolumeLane> | null = null;
  const ROOM = tracksRoom(looperHost.looper), VARY = tracksVary(looperHost.looper);
  const heads$ = trackIds(ROOM).map(t => {
    const n = t + 1, head = el('div', 'tracks-head'); head.dataset.track = String(t);
    const id = el('div', 'tracks-id');
    // The name: a click selects the track; a double-click names it in place (renameTrack), as ⋯ → Rename… does.
    const name = el('button', 'tracks-name'), nameText = el('span', 'tracks-name-text', 'Track ' + n); name.append(nameText);
    name.type = 'button'; name.onclick = () => selectTrack(t);
    if (VARY) name.addEventListener('dblclick', event => { event.preventDefault(); startRename(t); });
    name.setAttribute('aria-pressed', 'false'); name.title = 'Select Track ' + n + ' (the record target; Delete clears it)';
    const instrument = el('button', 'tracks-instrument'), instrumentText = el('span', 'tracks-instrument-text');
    instrument.type = 'button'; instrument.append(instrumentText);
    // the track you set up is the one you play; with sound fields the word opens the track's sound page in the band
    instrument.onclick = event => { looper.arm(t); if (soundPage) toggleSound(t); else openBandMenu(t, 'instrument', instrument, event.detail === 0); };
    instrument.setAttribute('aria-haspopup', soundFields ? 'true' : 'menu'); instrument.setAttribute('aria-expanded', 'false');
    id.append(name, instrument);
    // Lit (the deal's on ink on its face) while muted or soloed, or while its menu is open.
    const mute = capButton('Mute', 'tracks-mute', () => looper.mute(t, !looper.muted(t)), 'Mute Track ' + n, 'mute', {on: () => isPressed(mute)});
    const solo = capButton('Solo', 'tracks-solo', () => looper.solo(t, !looper.soloed(t)), 'Solo Track ' + n, 'solo', {on: () => isPressed(solo)});
    const quantize = capButton('Quantize', 'tracks-quantize', event => openBandMenu(t, 'quantize', quantize, event.detail === 0), 'Quantize Track ' + n, 'quantize',
      {on: () => isExpanded(quantize), reserve: '1/16T', value: () => { const [d, value] = quantizeOf(t); return {text: value, lit: d > 0}; }});
    const more = capButton('Options', 'tracks-more', event => openBandMenu(t, 'more', more, event.detail === 0), 'Track ' + n + ' options', 'more', {on: () => isExpanded(more)});
    for (const b of [mute, solo]) b.setAttribute('aria-pressed', 'false');
    for (const b of [quantize, more]) { b.setAttribute('aria-haspopup', 'menu'); b.setAttribute('aria-expanded', 'false'); }
    const top = el('div', 'tracks-caps tracks-caps-top'), bottom = el('div', 'tracks-caps tracks-caps-bottom');
    top.append(mute, solo); bottom.append(quantize, more);
    head.append(id, top, bottom); laneHeads.append(head);
    head.addEventListener('click', event => { if (!(event.target as Element).closest('button')) selectTrack(t); });
    // A right-click on the header (or the ContextMenu key on it): the same Menu as its ⋯.
    const context = {label: 'Options · Track ' + n};
    contextMenu(head, () => moreItems(t, more), context);
    return {head, id, name, nameText, instrument, instrumentText, mute, solo, quantize, more, context, said: 'Track ' + n};
  });
  // ===== One Menu (kit.ts openMenu, the screen form), dropped from what opened it (a cap, the instrument word, a region's
  // take badge) or at the pointer (a right-click on a header or a part, the same list its key opens):
  //   quantize    Off · 1/4 · 1/8 · 1/16, the current one checked
  //   instrument  MIDI and Audio first (a host with audio tracks), then the instruments in two columns, the track's
  //               checked; with library instruments, the built-ins and the library as two titled columns
  //   takes       a take group's takes, the active one checked (looper.chooseTake); Delete take last
  //   more        (⋯) on phones the instrument and Quantize's choices; the track's takes (a titled group per take group);
  //               the edit commands with their keys; Keyboard shortcuts; Undo, Redo; Export (desktop); Clear last.
  // An audio track's word opens its input sheet instead (a dialog of kit controls: openSheet), and on the website
  // Keyboard shortcuts opens the band's own sheet of them (the desktop's open Help at its page). Esc closes either back
  // to what opened it; a press outside or the band closing closes them too.
  let menu: KitMenu | null = null, menuFor: MenuFor | null = null;
  const mac0 = /Mac|iP/.test(navigator.platform), cmdKey = mac0 ? '⌘' : 'Ctrl+';
  const quantizeItems = (t: number): MenuItem[] => {
    const now = quantizeOf(t)[0];
    const items: MenuItem[] = QUANTIZE.map(([d, , label]) => ({label, checked: d === now, run: () => looper.quantize(t, d)}));
    if (looper.setQuantizeStrength) items.push('-', {label: 'Strength…', hint: strengthOf(t) + '%', disabled: !now,
      run: () => queueMicrotask(() => openSheet(t, 'strength', heads$[t]?.quantize ?? null, true))});
    return items;
  };
  // As the Sound panel offers them: with the stock suite in the library (desktop; its entries are `bundled`), the six
  // take the built-ins' place, which stay playable by id; the website offers its built-ins. The player's own follow.
  const stockInstruments = (): readonly {id: string; name: string; description: string}[] => {
    const suite = (library?.list() || []).filter(r => r.bundled); return suite.length ? suite : NoteInstruments.list; };
  const ownInstruments = () => (library?.list() || []).filter(r => !r.bundled);
  function instrumentItems(t: number): MenuItem[] {
    const now = instrumentOf(t), items: MenuItem[] = [];
    // With audio tracks: what the track plays first (choosing Audio closes the Menu: the header then holds Arm, Monitor
    // and the level; the input's word opens its sheet).
    if (audioUi?.available()) items.push(
      {label: 'MIDI', checked: true, caption: 'Play an instrument', run: () => {}},
      {label: 'Audio', checked: false, caption: 'Record a mic or input', run: () => audioUi!.requestKind(t, 'audio')}, '-');
    const stock = stockInstruments().map(r => ({label: r.name, checked: r.id === now, run: () => setTrackInstrument(t, r.id)}));
    // The library's instruments: one that cannot play yet says why (loading, not playing) and waits.
    // Each library instrument's own Menu on a right-click on its row (Export as file…, Delete…: instrument-files.ts).
    const own = ownInstruments().map(r => ({label: r.name, checked: r.id === now, hint: library!.word(r.id) || undefined, disabled: !library!.playable(r.id) && r.id !== now, run: () => setTrackInstrument(t, r.id),
      ...(libraryItems(r).length ? {context: () => libraryItems(r)} : {})}));
    if (own.length) items.push({title: 'Instruments'}, ...stock, {title: 'Library'}, ...own);
    else items.push(...stock);
    return items;
  }
  const takeItems = (group: number, takes: TakeGroup['takes']): MenuItem[] => takes.map(k => ({label: 'Take ' + k.take, checked: !!k.active, run: () => looper.chooseTake(group, k.take as number)}));
  function takesItems(t: number, group: number | null): MenuItem[] {
    const g = looper.takes(t).find(x => x.group === group); if (!g) return [];
    // Delete take removes the one playing (the take before it plays next); ⌘Z brings it back.
    const playing = g.takes.find(k => k.active), items = takeItems(g.group, g.takes);
    if (playing && g.takes.length > 1) items.push('-', {label: 'Delete take', danger: true, hint: 'Take ' + playing.take, run: () => {
      if (looper.deleteTake(g.group, playing.take as number)) toast('Take ' + playing.take + ' deleted · ' + cmdKey + 'Z to undo');
    }});
    return items;
  }
  // only: a part's take group (a right-click on it): its takes alone.
  function moreItems(t: number, opener: HTMLElement | null, only: number | null = null): MenuItem[] {
    const n = t + 1, info: Partial<TrackInfo> = last.tracks?.[t] || {}, items: MenuItem[] = [];
    if (phone.matches) {
      // With sound fields the track's sound page is the one place for its instrument and input (they are one set of
      // elements; a second home would take them from it).
      const word = audioUi?.isAudio(t) ? 'Input · ' + audioUi.inputWord(t).text : 'Instrument · ' + instrumentName(t);
      items.push(soundPage ? {label: word, run: () => { looper.arm(t); soundPage!.open(t, 'instrument'); }}
        : {label: word, run: () => openBandMenu(t, 'instrument', opener, true)});
      items.push({title: 'Quantize'}, ...quantizeItems(t));
      // Phones: an audio track's Monitor joins the options too (its header word does not fit beside Arm there).
      if (audioUi?.isAudio(t)) { const monitor = audioUi.head(t).monitor; items.push('-', {label: 'Monitor', checked: monitor.getAttribute('aria-pressed') === 'true', run: () => monitor.click()}); }
      items.push('-');
    }
    for (const g of looper.takes(t)) if (g.takes.length > 1 && g.takes.some(k => k.active) && (only == null || g.group === only))
      items.push({title: 'Takes'}, ...takeItems(g.group, g.takes), '-');
    // Only this track's actions (the song's own are the band's Menu, songItems, and the menu bar's): the edit commands on
    // the selection (the keys' commands: run()) and Clear on this track. What can apply now comes first, Clear last of
    // those; what cannot apply now waits greyed at the end, never at the top.
    const edit = (label: string, name: string, shortcut?: string, off = !timeline.can(name, t)): MenuItem => ({label, shortcut, disabled: off, run: () => runEdit(name, t)});
    // Paste on a track of the other kind is offered: it says which kind to choose. Delete is for a part or notes: a
    // whole track's is Clear.
    const acts: MenuItem[] = [edit('Copy', 'copy', cmdKey + 'C'), edit('Paste', 'paste', cmdKey + 'V', !timeline.can('paste', t) && (passRuns() || !timeline.refusal('paste', t))),
      edit('Duplicate', 'duplicate', cmdKey + 'D'), edit('Split', 'split', cmdKey + 'E'),
      edit('Delete', 'delete', '⌫', timeline.selection().kind === 'track' || !timeline.can('delete', t)),
      edit('Cycle to selection', 'cycleToSelection')];
    const clear: MenuItem = {label: 'Clear ' + word(t), danger: true, disabled: !info.notes && !(audioUi?.isAudio(t) && info.layers), run: () => clearTrack(t)};
    // A song that chooses its tracks (the desktop): Add track on every track's ⋯ (greyed at the most, or while a pass
    // runs); Remove Track n on the last one's only, never the only one's.
    const add: MenuItem | null = VARY ? {label: 'Add track', disabled: !canAddTrack(), run: () => addTrack()} : null;
    // Remove <name> on every track's ⋯ while the song has more than one; the tracks after it move up one place.
    const remove: MenuItem | null = VARY && t < shownCount && shownCount > 1 ? {label: 'Remove ' + word(t), danger: true, disabled: passRuns(), run: () => removeTrack(t)} : null;
    // Rename… (the desktop, where a song keeps its tracks' names): the same in-place field as a double-click on the name;
    // the header's Menu only (a part's right-click is about the part).
    const rename: MenuItem | null = VARY && looper.renameTrack && opener ? {label: 'Rename…', run: () => { closeMenu(false); startRename(t); }} : null;
    // Save sound as instrument… (desktop, a MIDI track): its instrument as it sounds here, as one of yours (a sheet names it).
    const saveSound: MenuItem | null = libraryFilesHere() && opener && !audioUi?.isAudio(t) ? {label: 'Save sound as instrument…', run: () => { closeMenu(false); openSheet(t, 'save-sound', opener, true); }} : null;
    const can = (i: MenuItem) => typeof i === 'object' && !('title' in i) && !i.disabled;
    const now = acts.filter(can), later = acts.filter(i => !can(i));
    const rule = () => { if (items.length && items[items.length - 1] !== '-') items.push('-'); };
    if (rename || saveSound) { rule(); if (rename) items.push(rename);
      if (volume && opener) items.push({label: 'Automation', run: () => { closeMenu(false); timeline.closeRoll(); volume?.open('track' + t); }});
      if (saveSound) items.push(saveSound); items.push('-'); }
    items.push(...now);
    // Selected notes: their velocity, the keys' steps with their keys and a value typed.
    if (timeline.selection().kind === 'notes' && timeline.can('velocity:set', t)) {
      rule();
      items.push(edit('Softer', 'velocity:down', '⌥↓'), edit('Louder', 'velocity:up', '⌥↑'),
        {label: 'Velocity…', run: () => { closeMenu(false); openSheet(t, 'velocity', null, true); }});
    }
    // A part with recorded knob movement (the desktop).
    const part = timeline.selection();
    if (part.kind === 'region' && looper.clearMovement && looper.regions().find(r => r.layer === part.layer && r.track === t)?.movement) {
      rule();
      items.push({label: 'Clear movement', disabled: passRuns(), run: () => { looper.clearMovement!(part.layer!); }});
    }
    // An audio part's volume and fades, typed or stepped (its handles on the part do the fades too).
    const sounding = part.kind === 'region' && part.track === t ? timeline.audioPart() : null;
    if (sounding) {
      rule();
      for (const kind of ['part-volume', 'fade-in', 'fade-out'] as const) items.push({label: PART_SOUND[kind].title + '…', hint: PART_SOUND[kind].said(sounding), disabled: passRuns(),
        run: () => { closeMenu(false); openSheet(t, kind, null, true); }});
    }
    // An audio part whose take's tempo is known: follow the song's (its pitch kept), or keep its own speed.
    if (audioTracks && part.kind === 'region') {
      const region = looper.regions().find(r => r.layer === part.layer && r.track === t) as {audio?: {id: string} & PartTempo} | undefined;
      const take = region?.audio ? audioTracks.take(region.audio.id) : null;
      const on = !!region?.audio && followTempo(region.audio, take) != null;
      if (on || take?.tempo) {
        rule();
        items.push({label: 'Follow tempo', checked: on, disabled: passRuns(), run: () => audioTracks.follow(part.layer!, !on)});
      }
    }
    if (add) {
      const create = [add];
      if (opener && looper.duplicateTrack) {
        create.push({label: 'Duplicate track', disabled: add.disabled, run: () => addTrack(t)},
          {label: 'Duplicate track without content', disabled: add.disabled, run: () => addTrack(t, false)});
      }
      if (can(add)) { rule(); items.push(...create); } else later.push(...create);
    }
    const dangers = [clear, ...(remove ? [remove] : [])];
    if (dangers.some(can)) { rule(); items.push(...dangers.filter(can)); }
    later.push(...dangers.filter(i => !can(i)));
    if (later.length) { rule(); items.push(...later); }
    while (items[items.length - 1] === '-') items.pop();
    if (editsNotes(t) && timeline.rollTrack !== t) {
      const chosen = timeline.selection().kind === 'region' && timeline.selection().track === t;
      items.unshift({label: 'Edit notes', ...(chosen ? {shortcut: mac0 ? '↩' : 'Enter'} : {}), run: () => { closeMenu(false); openNotes(t); }}, '-');
    }
    return items;
  }
  // The band's own Menu (its ⋯ at the tools' right): the song's actions, the same as the menu bar's (the website has no
  // menu bar: this is where it reaches them). What can apply now first; Clear all last.
  function songItems(opener: HTMLElement | null): MenuItem[] {
    const items: MenuItem[] = [
      {label: 'Undo', shortcut: cmdKey + 'Z', disabled: !looper.canUndo, run: () => command('undo')},
      {label: 'Redo', shortcut: mac0 ? '⇧⌘Z' : 'Ctrl+Shift+Z', disabled: !looper.canRedo, run: () => command('redo')}, '-',
      {label: 'Add 8 bars', disabled: trackRecording() || !looper.length || looper.length >= LIMITS.beats,
        run: () => looper.setLength(Math.min(LIMITS.beats, looper.length + 8 * beatsPerBar()))},
      {label: 'Fit whole song', shortcut: cmdKey + '0', run: () => command('zoomFit')},
      {label: 'Snap grid…', hint: NoteTimeline.SNAP_GRIDS.find(([step]) => step === timeline.snapStep)?.[1], run: () => queueMicrotask(() => { if (opener) openMenu(opener, snapGridItems(), {label: 'Snap grid'}); })},
      {label: 'Keyboard shortcuts', run: () => { if (openShortcuts) openShortcuts(); else openSheet(last.armed || 0, 'shortcuts', opener, true); }}];
    if (volume) items.unshift({label: 'Master automation', run: () => { closeMenu(false); timeline.closeRoll(); volume?.open('master'); }});
    if (desktopCapabilities.tracks) items.unshift(
      {label: 'Recall…', shortcut: recallShortcut, disabled: trackRecording(), run: () => toggleRecall(opener, true)}, '-');
    // The song out of the app (desktop): File → Export's two. Not while it records or has nothing to play.
    if (exportSong) {
      const cannot = !looper.playable || trackRecording();
      items.push('-', {label: 'Export audio…', shortcut: mac0 ? '⇧⌘E' : 'Ctrl+Shift+E', disabled: cannot, run: () => exportSong('audio')},
        {label: 'Export MIDI…', shortcut: mac0 ? '⌥⇧⌘E' : 'Ctrl+Alt+Shift+E', disabled: cannot, run: () => exportSong('midi')},
        {label: 'Export video…', disabled: cannot, run: () => exportSong('video')});
      if (desktopCapabilities.exportAudio) items.push(
        {label: 'Export universal folder…', disabled: cannot, run: () => exportSong('stems')},
        {label: 'Export DAWproject…', disabled: cannot, run: () => exportSong('dawproject')});
      // The whole song, takes and sounds, in one file (File → Save song as file…).
      if (openSongFile) items.push({label: 'Open song file…', shortcut: mac0 ? '⌘O' : 'Ctrl+O', disabled: trackRecording(), run: openSongFile});
      if (saveSongFile) items.push({label: 'Save song as file…', shortcut: mac0 ? '⇧⌘S' : 'Ctrl+Shift+S', disabled: openSongFile ? trackRecording() : cannot, run: () => saveSongFile()});
    }
    if (audioTracks) items.push('-', {label: 'Import audio file…', run: () => { closeMenu(false); importAudio(); }});
    items.push('-', {label: 'Clear all', danger: true, disabled: !last.layers && !looper.playable && last.state !== 'recording', run: clearAll});
    return items;
  }
  const MENU_NAMES: Record<string, string> = {quantize: 'Quantize', instrument: 'Instrument', takes: 'Takes', more: 'Options', song: 'Song'};
  // keys: opened from the keyboard (focus goes to the checked item, else the first; it returns to what opened it).
  // at: the point to drop from when there is no key (a badge's client box, a right-click).
  // The range on the ruler, on every track (also in the menu bar's Edit → Section).
  function editSection(op: 'move' | 'duplicate' | 'insert' | 'delete') {
    // A move asks which bar the section is to start at.
    if (op === 'move') {
      if (!ranged()) toast('Set a range on the ruler first.');
      else if (trackRecording()) toast('Finish recording first.');
      else openSheet(last.armed || 0, 'section-bar', null, true);
      return;
    }
    const refusal = timeline.section(op);
    if (refusal) toast(refusal);
  }
  // The ruler's bar over the whole song is no range to move or delete.
  const ranged = () => { const c = looper.cycle; return !!c && (c.start > 1e-6 || c.end < looper.length - 1e-6); };
  const sectionItems = (): MenuItem[] => ([['duplicate', 'Duplicate section'], ['move', 'Move section to bar…'],
    ['insert', 'Insert empty bars'], ['delete', 'Delete section']] as const)
    .map(([op, label]) => ({label, disabled: !looper.length || trackRecording() || (op === 'move' || op === 'delete') && !ranged(), run: () => editSection(op)}));
  function openBandMenu(t: number, kind: string, button: HTMLElement | null, keys: boolean, at: {x: number; y: number} | null = null, group: number | null = null, items?: MenuItem[]) {
    if (menu?.open && menuFor && menuFor.t === t && menuFor.kind === kind && menuFor.group === group && menuFor.button === button && button) { closeMenu(keys); return; }
    closeMenu(false); closeSheet(false);
    if (kind === 'instrument' && audioUi?.isAudio(t)) { openSheet(t, 'input', button, keys); return; }
    const list = items || (kind === 'quantize' ? quantizeItems(t) : kind === 'instrument' ? instrumentItems(t) : kind === 'takes' ? takesItems(t, group) : moreItems(t, button));
    if (!list.length) return;
    const opener = button || at || {x: 8, y: 8};
    const mine = openMenu(opener, list, {label: kind === 'song' ? 'Song' : kind === 'section' ? (ranged() ? 'Section' : 'Section · the whole song') : (MENU_NAMES[kind] || 'Options') + ' · ' + word(t), keyboard: keys, columns: kind === 'instrument' ? 2 : 1,
      onClose: () => { if (menu === mine) { menu = null; menuFor = null; } display.refreshIcons(); }});
    menu = mine; menuFor = {t, kind, button, group};
    mine.el.classList.add('tracks-band-menu');
    display.refreshIcons();
    // From the keyboard, focus rests on the checked item (the current quantize, instrument or take).
    if (keys) mine.el.querySelector<HTMLElement>('[role=menuitemradio][aria-checked=true]:not([aria-disabled=true])')?.focus();
  }
  function closeMenu(focus: boolean) { if (menu?.open) menu.close(focus); menu = null; menuFor = null; }

  // ===== The band's sheets: the audio track's input (audio-track-ui.ts panel: the track's device, channels, Monitor and
  // latency trim) and, on the website, the keyboard shortcuts. A sheet is not a Menu: a dialog of kit controls in the
  // faceplate's materials, anchored to its key (its left edge, under it, or above where there is no room): a head (its
  // name; the input's MIDI · Audio), a display (the input: what it reads and does; the controls name themselves on it
  // while touched), the body. Esc closes it back to its key, Tab stays inside, a press outside closes it; a picker's
  // Menu opened from it is inside it.
  // Keep the browser's hard reload shortcut out of a musical gesture.
  const recallShortcut = desktopCapabilities.desktopApp ? (mac0 ? '⇧⌘R' : 'Ctrl+Shift+R') : 'Shift+Enter';
  function toggleRecall(button: HTMLElement | null, keys: boolean) {
    if (sheet?.kind === 'recall') closeSheet(true);
    else if (trackRecording()) toast('Finish recording before opening Recall.');
    else openSheet(last.armed || 0, 'recall', button, keys);
  }
  type PartSound = NonNullable<ReturnType<typeof timeline.audioPart>>;
  type PartKind = 'part-volume' | 'fade-in' | 'fade-out';
  type SheetKind = 'recall' | 'input' | 'shortcuts' | 'velocity' | 'strength' | 'save-sound' | 'section-bar' | PartKind;
  const isPart = (kind: SheetKind): kind is PartKind => kind === 'part-volume' || kind === 'fade-in' || kind === 'fade-out';
  let sheet: {dispose?: () => void; sync?: () => void; el: HTMLElement; t: number; kind: SheetKind; button: HTMLElement | null; display: ReturnType<typeof kitDisplay> | null; returnTo: HTMLElement | null} | null = null;
  const inSheet = (node: Node | null) => !!node && (!!sheet?.el.contains(node) || !!(node as Element).closest?.('.kit-pop:not(.tracks-sheet)') && !!sheet);
  function openSheet(t: number, kind: SheetKind, button: HTMLElement | null, keys: boolean) {
    closeMenu(false); closeSheet(false);
    const reading = kind === 'velocity' ? timeline.velocity() : null;
    if (kind === 'velocity' && !reading) return;
    const sounding = isPart(kind) ? timeline.audioPart() : null;
    if (isPart(kind) && !sounding) return;
    const title = kind === 'input' ? word(t) + ' input' : kind === 'velocity' ? 'Velocity' + (reading!.count > 1 ? ' · ' + reading!.count + ' notes' : '')
      : kind === 'section-bar' ? 'Move section to bar' : isPart(kind) ? PART_SOUND[kind].title + ' · ' + word(t) : kind === 'strength' ? 'Quantize strength · ' + word(t) : kind === 'save-sound' ? 'Save sound as instrument' : kind === 'recall' ? 'Recall' : 'Keyboard shortcuts';
    const head = kh('div', 'tracks-sheet-head', kh('span', 'tracks-sheet-title', title));
    const close = iconKey('close', 'Close', {compact: true, run: () => closeSheet(true)});
    let screen: ReturnType<typeof kitDisplay> | null = null, body: HTMLElement;
    let entry: HTMLElement | null = null;
    let dispose: (() => void) | undefined, sync: (() => void) | undefined;
    if (kind === 'recall') {
      const review = recallSheet(message => {
        closeSheet(true);
        toast(message);
      }, cmdKey + 'Z');
      body = review.el;
      dispose = review.dispose;
    } else if (kind === 'velocity') {
      // The Menu's Velocity…: one value typed for the selection (1–127, one undo step), in the kit's window, its figures
      // in the matrix as they are typed. Return sets it and closes, Esc closes, a press outside closes it as it is. The
      // window holds the selection's value (empty when its notes differ: the head says how many). Its keys are the
      // field's: nothing plays while it is typed in (an editable target; the kit's field keeps its keys).
      const r = reading!, same = r.low === r.high ? r.low : NaN;
      const win = windowed({label: 'Velocity', value: () => same, text: v => Number.isFinite(v) ? String(v) : '', unit: r.low === r.high ? 'of 127' : r.low + '–' + r.high,
        reserve: '127', min: 1, max: 127, step: 1, parse: text => { const v = parseFloat(text.trim()); return Number.isFinite(v) ? v : NaN; },
        input: v => { if (sheet?.kind !== 'velocity') return; runEdit('velocity:set:' + Math.round(v), t); }});
      entry = win.el;
      body = kh('div', 'tracks-velocity', win.el);
    } else if (kind === 'strength') {
      // Quantize → Strength…: how far the track's notes move toward the grid. Each drag, step or typed value is one
      // undo step; the value asked for stands until the engine's arrives.
      let asked = strengthOf(t), askedAt = 0;
      const win = windowed({label: 'Strength', value: () => performance.now() - askedAt < 1500 ? asked : strengthOf(t), text: v => String(Math.round(v)), unit: '%',
        reserve: '100', min: 0, max: 100, step: 1, steps: true, parse: text => { const v = parseFloat(text.trim()); return Number.isFinite(v) ? v : NaN; },
        input: (v, g) => { if (sheet?.kind !== 'strength') return; asked = v; askedAt = performance.now(); looper.setQuantizeStrength?.(t, v / 100, g); win.sync(); }});
      body = kh('div', 'tracks-velocity tracks-strength', win.el);
      sync = () => win.sync();
    } else if (kind === 'section-bar') {
      // Each step or typed number moves the range on the ruler, on every track, to start at that bar (one undo step).
      const bar = beatsPerBar, at = () => looper.cycle ? Math.round(looper.cycle.start / bar()) + 1 : 1;
      const bars = looper.cycle ? Math.max(1, Math.round((looper.length - (looper.cycle.end - looper.cycle.start)) / bar()) + 1) : 1;
      let asked = at(), askedAt = 0;
      const win = windowed({label: 'Start at bar', value: () => performance.now() - askedAt < 1500 ? asked : at(), text: v => String(Math.round(v)), unit: 'bar',
        reserve: '888', min: 1, max: bars, step: 1, steps: true, parse: text => { const v = parseFloat(text.trim()); return Number.isFinite(v) ? v : NaN; },
        input: v => { if (sheet?.kind !== 'section-bar' || !looper.cycle) return; asked = Math.round(v); askedAt = performance.now(); looper.section?.('move', (asked - 1) * bar()); win.sync(); }});
      entry = win.el;
      body = kh('div', 'tracks-velocity tracks-strength', win.el);
      sync = () => win.sync();
    } else if (isPart(kind)) {
      // ⋯ → Part volume…, Fade in…, Fade out…: the selected audio part. Each drag, step or typed value is one undo
      // step; the value asked for stands until the engine's arrives.
      const what = PART_SOUND[kind], layer = sounding!.layer;
      const read = () => { const now = timeline.audioPart(); return now && now.layer === layer ? what.read(now) : null; };
      let asked = what.read(sounding!), askedAt = 0;
      const win = windowed({label: what.title, value: () => performance.now() - askedAt < 1500 ? asked : read() ?? asked, text: what.text, unit: what.unit,
        reserve: what.reserve, min: what.min, max: what.max(sounding!), step: what.step, steps: true, parse: text => { const v = parseFloat(text.trim().replace('−', '-')); return Number.isFinite(v) ? v : NaN; },
        input: (v, g) => { if (sheet?.kind !== kind || read() == null) return; asked = v; askedAt = performance.now(); looper.shapeAudio?.(layer, {[what.key]: v}, g); win.sync(); }});
      body = kh('div', 'tracks-velocity tracks-strength', win.el);
      sync = () => win.sync();
    } else if (kind === 'save-sound') {
      // ⋯ → Save sound as instrument… (desktop): the track's instrument as it sounds now (its pad, knobs and fields) as a
      // new instrument of yours, named here (src/desktop/library-files.ts). Return or Save keeps it, Esc closes. The
      // track is not changed; its Mixer effects are a chain, not part of an instrument, and the line under says so.
      const f = kitField({label: 'Name', search: false, value: () => instrumentName(t)});
      f.el.classList.add('tracks-save-name');
      f.input.maxLength = 48;
      const save = kitKey('Save', {compact: true}); save.classList.add('primary', 'tracks-save-key');
      const go = () => {
        const name = f.input.value.trim(); if (!name) { f.input.focus(); return; }
        closeSheet(true); void saveTrackSound(t, name);
      };
      save.addEventListener('click', go);
      const own = (e: KeyboardEvent) => { e.stopPropagation(); };
      f.input.addEventListener('keydown', e => { own(e); if (e.key === 'Enter') { e.preventDefault(); go(); } else if (e.key === 'Escape') { e.preventDefault(); closeSheet(true); } });
      f.input.addEventListener('keyup', own); f.input.addEventListener('keypress', own);
      entry = f.input;
      body = kh('div', 'tracks-save-sound', f.el, kh('p', 'tracks-save-note', 'Effects on the Mixer stay with the track.'), save);
    } else if (kind === 'input') {
      if (audioUi!.available()) head.append(audioUi!.kind(t));
      screen = kitDisplay(); screen.el.classList.add('tracks-sheet-display');
      body = audioUi!.panel(t);
    } else {
      const dl = kh('dl', 'tracks-sheet-keys');
      for (const [keysText, what] of SHORTCUTS) {
        const caps = kh('span', 'tracks-sheet-caps');
        for (const part of printKeys(keysText).split(' ').filter(Boolean)) caps.append(keycap(part));
        dl.append(kh('div', 'tracks-sheet-key', kh('dt', null, caps), kh('dd', null, what)));
      }
      body = dl;
    }
    head.append(close);
    const box = kh('div', 'tracks-sheet-box', head, ...(screen ? [kh('div', 'tracks-sheet-screen', screen.el)] : []), body);
    const pop = dealKit(kh('div', 'kit kit-pop tracks-sheet', box));
    pop.dataset.kind = kind; pop.tabIndex = -1;
    pop.setAttribute('role', 'dialog'); pop.setAttribute('aria-label', title); pop.setAttribute('popover', 'manual');
    document.body.append(pop);
    const returnTo = button || (document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null);
    sheet = {el: pop, t, kind, button, display: screen, returnTo, dispose, sync};
    button?.setAttribute('aria-expanded', 'true');
    if (kind === 'recall' && button !== recall) recall?.setAttribute('aria-expanded', 'true');
    // The controls name themselves on the display while touched; at rest it reads the input.
    if (screen) {
      const s = screen;
      pop.addEventListener('kit-touch', e => { const d = (e as CustomEvent<TouchInfo>).detail; if (d) s.touch(d); });
      pop.addEventListener('kit-release', () => s.release());
      showSheet();
    }
    try { pop.showPopover(); } catch (_) { /* no popover support: it is fixed over the page all the same */ }
    placeSheet();
    if (typeof ResizeObserver === 'function') new ResizeObserver(placeSheet).observe(box);
    display.refreshIcons();
    if (entry && kind === 'save-sound') { (entry as HTMLInputElement).focus({preventScroll: true}); (entry as HTMLInputElement).select(); return; }
    if (entry) {
      // Typing at once: the window's field (kit.ts windowed: a double-click opens it). Return or Esc in it ends the sheet.
      entry.dispatchEvent(new MouseEvent('dblclick', {bubbles: true}));
      // (After the field has set its value: a task later, not a microtask, which would run between this capture listener and
      // the field's own.)
      pop.addEventListener('keydown', e => { if (e.key === 'Enter' && (e.target as Element).classList?.contains('kit-entry')) setTimeout(() => { if (sheet?.el === pop) closeSheet(true); }); }, true);
      return;
    }
    if (keys) (pop.querySelector<HTMLElement>('.tracks-input button:not(:disabled), .tracks-input [role=spinbutton], .tracks-strength [role=spinbutton]') || close).focus({preventScroll: true});
    else pop.focus({preventScroll: true});
  }
  function placeSheet() {
    if (!sheet) return;
    const pop = sheet.el, m = pop.getBoundingClientRect(), W = innerWidth, H = innerHeight;
    // A velocity sheet stands under the selected notes (above them where there is no room), else at the band's top left.
    const notesAt = sheet.kind === 'velocity' ? timeline.selectionRect() : null, inBand = sheet.kind === 'velocity' || sheet.kind === 'section-bar' || isPart(sheet.kind);
    // A part's sheet stands over its part (under it where there is no room), so the part stays in sight as it changes.
    // The section's stands over the ruler, so the whole song stays in sight.
    const partAt = isPart(sheet.kind) ? timeline.audioPart()?.rect ?? null
      : sheet.kind === 'section-bar' ? (b => ({left: b.left + 8, right: b.left + 8, top: b.top, bottom: b.bottom}))(well.getBoundingClientRect()) : null;
    const r = sheet.button?.isConnected ? sheet.button.getBoundingClientRect() : partAt ? partAt : notesAt ? notesAt : inBand ? (b => ({left: b.left + 8, right: b.left + 8, top: b.top + 8, bottom: b.top + 8}))(well.getBoundingClientRect()) : {left: 8, right: 8, top: H / 2, bottom: H / 2};
    let left = r.left, top = r.bottom + 4;
    if (partAt) top = r.top - 4 - m.height >= 8 ? r.top - 4 - m.height : top;
    if (top + m.height > H - 8) top = r.top - 4 - m.height;
    if (sheet.kind === 'recall' && !sheet.button) {
      left = (W - m.width) / 2;
      top = (H - m.height) / 2;
    }
    // An input sheet stands beside its track's header, over the lanes (not over the scene, never over the header: Arm and
    // the meter stay in view), its top at the header's, held inside the window.
    const headEl = sheet.kind === 'input' ? sheet.button?.closest<HTMLElement>('.tracks-head') : null;
    if (headEl) {
      const hr = headEl.getBoundingClientRect();
      if (hr.right + 8 + m.width <= W - 8) { left = hr.right + 8; top = Math.min(hr.top, H - 8 - m.height); }
    }
    pop.style.left = Math.round(Math.max(8, Math.min(left, W - 8 - m.width))) + 'px';
    pop.style.top = Math.round(Math.max(8, Math.min(top, H - 8 - m.height))) + 'px';
  }
  // The input sheet's display: its rest readout and hint, from the engine's state (audio-track-ui.ts readout).
  let sheetSaid = '';
  function showSheet() {
    if (!sheet?.display || sheet.kind !== 'input' || !audioUi) return;
    const r = audioUi.readout(sheet.t), key = JSON.stringify(r);
    if (key === sheetSaid) return; sheetSaid = key;
    sheet.display.rest(r.rest); sheet.display.hint(r.hint);
  }
  function closeSheet(focus: boolean) {
    if (!sheet) return;
    const {el: pop, button, returnTo, dispose, kind} = sheet; sheet = null; sheetSaid = '';
    dispose?.();
    // The body's controls are made once per track (audio-track-ui.ts): they leave with the sheet, to come back.
    try { pop.hidePopover(); } catch (_) { /* not shown */ }
    pop.remove();
    button?.setAttribute('aria-expanded', 'false');
    if (kind === 'recall' && button !== recall) recall?.setAttribute('aria-expanded', 'false');
    display.refreshIcons();
    if (focus && returnTo?.isConnected) returnTo.focus({preventScroll: true});
  }
  document.addEventListener('pointerdown', event => {
    if (!sheet) return;
    const target = event.target as Node;
    if (inSheet(target) || sheet.button?.contains(target) || (sheet.kind === 'recall' && recall?.contains(target))) return;
    closeSheet(false);
  }, true);
  document.addEventListener('keydown', event => {
    if (!sheet) return;
    const target = event.target as Node, inside = sheet.el.contains(target);
    // Esc from inside it, or with focus nowhere (the page) or on its key: it closes back to its key.
    if (event.key === 'Escape' && (inside || target === document.body || target === sheet.button)) { event.preventDefault(); event.stopPropagation(); closeSheet(true); return; }
    if (!inside) return;
    // Tab moves within the sheet (its last control to its first, and back).
    if (event.key === 'Tab') {
      const stops = [...sheet.el.querySelectorAll<HTMLElement>('button:not(:disabled), [role=spinbutton][tabindex="0"], input:not([type=hidden])')].filter(e => e.offsetParent);
      if (!stops.length) return;
      const at = stops.indexOf(document.activeElement as HTMLElement), next = event.shiftKey ? (at <= 0 ? stops.length - 1 : at - 1) : (at < 0 || at >= stops.length - 1 ? 0 : at + 1);
      event.preventDefault(); stops[next].focus();
    }
  }, true);
  addEventListener('resize', () => placeSheet());
  // The tools, in the ruler's row. Over the headers, zoom: lens − a slider lens + (the buttons and keys anchor at the
  // playhead, a pinch and ctrl/cmd + wheel at the pointer). At the lanes' top right, the count-in (a metronome cap
  // cycling 0 · 1 · 2 bars, its bars beside it: the instrument's countIn; lit while on), Snap (a magnet, lit while notes
  // and parts dragged land on the grid; off, they land where they are let go; ⌥ inverts it for one drag: the one place
  // it is set, remembered for every song) and Follow (lit while on: the view follows the playhead; a scroll by hand
  // pauses it until play).
  const tools = el('div', 'tracks-tools'), MOD = /Mac|iP/.test(navigator.platform) ? '⌘' : 'Ctrl+';
  const zoomOut = capButton('Zoom out', 'tracks-zoom-out', () => command('zoomOut'), 'Zoom out', 'zoomOut', {title: 'Zoom out (' + MOD + '−)'});
  const zoomIn = capButton('Zoom in', 'tracks-zoom-in', () => command('zoomIn'), 'Zoom in', 'zoomIn', {title: 'Zoom in (' + MOD + '=)'});
  const zoomSlider = el('input', 'tracks-zoom-slider'); Object.assign(zoomSlider, {type: 'range', min: 0, max: 1000, step: 1}); zoomSlider.setAttribute('aria-label', 'Zoom');
  // The slider runs, on a log scale, from the whole song (in about 90% of the width: the view's zoomRange, which grows
  // with the song) to the closest zoom; its middle stays useful for a long song. A double-click fits the song (⌘0).
  const range = () => { const r = timeline?.zoomRange ?? NoteTimeline.ZOOM; return {lo: r.min, hi: Math.max(r.max, r.min * 1.0001)}; };
  const zoomAt = (v: number) => { const {lo, hi} = range(); return lo * (hi / lo) ** (v / 1000); };
  const sliderAt = (z: number) => { const {lo, hi} = range(); return Math.max(0, Math.min(1000, Math.round(Math.log(z / lo) / Math.log(hi / lo) * 1000))); };
  zoomSlider.addEventListener('input', () => timeline.zoomTo(zoomAt(+zoomSlider.value)));
  zoomSlider.addEventListener('dblclick', () => { command('zoomFit'); zoomSlider.value = String(sliderAt(timeline.zoom)); });
  zoomSlider.title = 'Zoom · double-click to fit the whole song (' + MOD + '0)';
  const hasCountIn = () => 'countIn' in host;
  const countBars = () => hasCountIn() ? +host.countIn || 0 : 0;
  const countIn = capButton('Count-in', 'tracks-count-in', () => { host.countIn = nextCountIn(+host.countIn || 0); showTools(); }, 'Count-in', 'countIn',
    {title: 'Count-in: bars of the click before recording (0 · 1 · 2)', on: () => countBars() > 0, value: () => String(countBars()), reserve: '0'});
  // Add track (a song that chooses its tracks: the desktop): a kit key at the head of the headers' column, where every
  // track's header stands under it; gone at the most (four), greyed while a pass runs. Its slot stays, so zoom never moves.
  // A flat coloured key, small so zoom's minus and plus are not crowded:
  // the block ink of the track it would add, its letters in that pair's letter ink (showAddKey), the type a
  // step down and a smaller plus.
  const addKey = VARY ? kitKey('Add track', {compact: true, primary: true, icon: 'plusSmall', run: () => addTrack()}) : null;
  if (addKey) { addKey.classList.add('tracks-add'); addKey.title = 'Add a track to the song (it is armed, ready to record)'; }
  const addSlot = addKey ? el('div', 'tracks-add-slot') : null;
  if (addSlot && addKey) { addSlot.append(addKey); dealKit(addSlot); addSlot.classList.add('kit'); tools.classList.add('with-add'); tools.append(addSlot); }
  tools.append(zoomOut, zoomSlider, zoomIn);
  const snapCap = capButton('Snap to grid', 'tracks-snap', () => command('snap'), 'Snap to grid', 'snap',
    {on: () => isPressed(snapCap), title: 'Snap to grid · right-click for the grid · press ⌥ after starting a drag to invert snap'});
  // The grid dragged things land on: the zoom's own, or a triplet grid (the Snap key's right-click and the song Menu).
  const snapGridItems = (): MenuItem[] => NoteTimeline.SNAP_GRIDS.map(([step, , label]) => ({label, checked: timeline.snapStep === step,
    run: () => { timeline.setSnapStep(step); if (step) timeline.setSnap(true); showTools(); }}));
  contextMenu(snapCap, snapGridItems, {label: 'Snap grid'});
  const followCap = capButton('Follow', 'tracks-follow', () => command('follow'), 'Follow the playhead', 'follow', {on: () => isPressed(followCap)});
  // The band's status line, first in the right tools: a state that lasts (the count-in counting down, waiting for the
  // first note, an input ● is opening) in plain words, no box. The ruler keeps clear of it as of the tools (insetRuler).
  const heldEl = el('p', 'tracks-held note-voice'); heldEl.hidden = true; heldEl.setAttribute('aria-hidden', 'true');
  const songCap = capButton('Song', 'tracks-song', event => openBandMenu(-1, 'song', songCap, event.detail === 0, null, null, songItems(songCap)), 'Song options', 'more',
    {on: () => isExpanded(songCap), title: 'Song options and Recall'});
  songCap.setAttribute('aria-haspopup', 'menu'); songCap.setAttribute('aria-expanded', 'false');
  // No line is laid out in the band: heldEl stays out of the page.
  const toolsRight = el('div', 'tracks-tools-right'); toolsRight.append(countIn, snapCap, followCap, songCap);
  function showTools() {
    zoomSlider.value = String(sliderAt(timeline.zoom));
    followCap.setAttribute('aria-pressed', String(timeline.follow));
    snapCap.setAttribute('aria-pressed', String(timeline.snap));
    const chosenGrid = NoteTimeline.SNAP_GRIDS.find(([step]) => step && step === timeline.snapStep)?.[2];
    snapCap.setAttribute('aria-label', 'Snap to grid' + (chosenGrid ? ', ' + chosenGrid : ''));
    const bars = countBars();
    countIn.disabled = !hasCountIn(); countIn.dataset.on = String(bars > 0); // the attributes redraw its cap
    countIn.setAttribute('aria-label', 'Count-in: ' + (bars ? bars + (bars === 1 ? ' bar' : ' bars') : 'off'));
    madeDisplay?.refreshIcons(); // once the Display exists (below)
  }
  const well = el('div', 'tracks-well');
  // The looper's states for assistive tech (a polite live region, visually hidden, beside the band so it speaks with
  // the band closed too): each change once (count-in, waiting, recording, a take, stopped), never a beat or a bar. The
  // toast: a brief visible line for what a key did that the eye may miss ("Track 1 cleared · ⌘Z to undo"), fading on
  // its own; quiet (shown, not announced) when it repeats a state the live region speaks.
  const status = el('p', 'tracks-status'); status.setAttribute('role', 'status');
  // The band's voice: one line at the head of the right tools, the same component and look as
  // the scene's line (.note-voice). A state that lasts holds it (the count-in counting down, waiting for the first note:
  // holdLine); a moment's message passes over it and gives it back (toast: "Track 1 cleared · ⌘Z to undo", a refusal
  // and what to do). Printed in forms, the longest that fits. It only widens while it holds, so the ruler beside it never
  // steps at each beat.
  const bandVoice = createMessageLine((text, quiet) => {
    heldEl.hidden = !text;
    if (!text) { heldEl.textContent = ''; heldEl.style.minWidth = ''; return; }
    if (quiet) heldEl.setAttribute('aria-hidden', 'true'); else heldEl.removeAttribute('aria-hidden');
    heldEl.setAttribute('role', quiet ? 'presentation' : 'status');
    printForms(heldEl, text);
    // Only a held line widens it (and keeps the width while it lasts); a passing line stands over the ruler as it is.
    if (holding && text === heldText) heldEl.style.minWidth = Math.max(parseFloat(heldEl.style.minWidth) || 0, Math.min(heldEl.scrollWidth, heldEl.clientWidth)) + 'px';
  });
  // News is a toast (notify.ts): over the page, not in the band. quiet: the live region (status) already speaks it.
  function toast(text: string, quiet = false) { if (text) notifyToast(text, {quiet}); }
  // Said again for each attempt, always in the same toast.
  const refused = (why: string | null) => { if (why) notifyToast(why, {key: 'edit-refused'}); };
  // The ruler stops short of a held line (it never draws under a state that lasts); a passing line stands over it.
  let holding = false, heldText = '';
  // A state that lasts is no longer printed in the band (the live region speaks it; the rail shows recording).
  function holdLine(text: string) { heldText = text; }
  // instant: kept for its callers; the line goes at once either way.
  function releaseLine(_instant = false) { heldText = ''; void holding; }
  let relayRuler = () => {};
  const say = (text: string) => { if (status.textContent !== text) status.textContent = text; };
  // A message for the live region that the eye should see too: the toast while the band is open, else the scene's line
  // (both shown, not announced: the live region speaks it once).
  // A refusal says what to do next, in forms (refusalForms). Said once: the band's line while it is open, the scene's
  // while it is closed, never both.
  // A refusal or a failure is an alert (notify.ts: native on the desktop), its next step as the informative text.
  const tell = (text: string) => { const t = refusalForms(text); say(firstForm(t)); void notifyAlert(t); };
  // The app's own messages outside a panel (the menu bar's Export, its refusals): the same voice. hold: a line that lasts
  // until the next (an export under way).
  // hold: a keyed toast that stays until the next (an export carried while its window is closed); else the caller says
  // which it is: an alert (alerting: a refusal or a failure) or a toast (news).
  function voiceSay(text: string, hold = false, alerting = false) {
    const t = refusalForms(text); say(firstForm(t));
    if (hold) { notifyToast(t, {key: 'app', hold: true, quiet: true}); return; }
    dismissToast('app');
    if (!t) return;
    if (alerting) void notifyAlert(t); else notifyToast(t, {quiet: true});
  }
  // ===== Sound fields (desktop): a track's sound page takes the lanes' place in the band (sound-fields.ts). The headers
  // stay, the keys stay playable and the scene above is untouched; × or the instrument word again gives the lanes back.
  let soundPage: SoundPage | null = null;
  function soundChanged() {
    const t = soundPage?.track() ?? null;
    if (t != null) volume?.close();
    band.classList.toggle('is-sound', t != null);
    body.classList.toggle('sound-open', t != null);
    heads$.forEach((h, i) => { h.instrument.setAttribute('aria-expanded', String(i === t)); if (i === t) h.head.dataset.sound = ''; else delete h.head.dataset.sound; });
    if (t != null) soundPage!.element.style.setProperty('--ink', timeline.trackInks()[t].bg);
    timeline.setActive(open && t == null);
  }
  function toggleSound(t: number) {
    if (!soundPage) return;
    if (soundPage.isOpen() && soundPage.track() === t) soundPage.close(); else soundPage.open(t);
  }
  if (soundFields) {
    soundPage = createSoundPage({fields: soundFields, ui: NoteUI, isAudio: t => !!audioUi?.isAudio(t), trackName: t => word(t),
      // Audio tracks (made below): MIDI · Audio and the input, in the Instrument field.
      audio: audioTracks ? {available: () => !!audioUi?.available(), kind: t => audioUi!.kind(t), panel: t => audioUi!.panel(t)} : null,
      opener: t => heads$[t]?.instrument ?? null,
      instruments: {of: instrumentOf, set: setTrackInstrument,
        list: () => [...stockInstruments().map(({id, name, description}) => ({id, name, description})), ...ownInstruments().map(r => ({id: r.id, name: r.name, description: r.description, library: true,
          disabled: !library!.playable(r.id), hint: library!.word(r.id) || undefined}))]},
      // Its lines are why a field could not be set (sound-fields.ts): alerts.
      say: text => { say(text); notice('alert', text, {quiet: true}); }, changed: soundChanged});
    soundPage.element.id = 'sound-page';
  }
  // In the order they are seen: the band's tools (zoom; count-in, snap, follow, the song's Menu) above, then the headers
  // and the lanes (Tab follows the document; the tools are placed absolutely, so the order moves nothing).
  band.append(tools, toolsRight, heads, well, ...(soundPage ? [soundPage.element] : []));
  rail.after(band, status); // reading order: the rail, the band, then the keys

  // ===== The rail word: Tracks opens the band. Its light follows the loop (red while recording).
  const toggle = el('button', 'session-button', 'Tracks'); toggle.type = 'button'; toggle.id = 'tracks-toggle';
  toggle.setAttribute('aria-controls', 'tracks-band'); toggle.setAttribute('aria-expanded', 'false');
  rail.insertBefore(toggle, $('corner-tr'));
  let open = false;
  function setOpen(on: boolean, remember = true) {
    open = !!on;
    if (!open) { volume?.close(); closeMenu(false); closeSheet(false); soundPage?.close(); }
    body.classList.toggle('tracks-open', open);
    band.inert = !open;
    toggle.setAttribute('aria-expanded', String(open));
    display.refreshIcons();
    timeline.setActive(open);
    audioUi?.wake();
    voice(); // a held line moves to where the eye now is
    if (remember) store.set(OPEN_KEY, open ? '1' : '0');
  }
  toggle.addEventListener('click', () => setOpen(!open));
  // Audio files onto a track: onto the selected track (else the armed one) at the playhead, bar 1 when stopped at the
  // start. The engine takes the first empty track when that one holds notes.
  function importAudio(): boolean {
    if (!audioTracks) return false;
    setOpen(true); timeline.closeRoll();
    const selected = timeline.selection();
    audioTracks.chooseFiles({lane: selected.kind && selected.track != null ? selected.track : looper.armed, at: Math.max(0, looper.position || 0)});
    return true;
  }
  // ===== The band's commands: one layer the keys, the menus and the caps share. Edit commands go through the
  // timeline (timeline.run: the selection, the looper's API, one undo step each); a deletion says how to undo it.
  const mac = /Mac|iP/.test(navigator.platform);
  // One that does nothing now says why (a pass is running, a copy that belongs on another kind of track).
  function runEdit(name: string, menuTrack?: number) {
    if (volume?.isOpen()) return false;
    const r = timeline.run(name, menuTrack);
    if (r.message) toast(r.message);
    else if (!r.done) refused(timeline.refusal(name, menuTrack));
    return r.done;
  }
  // The looper's word for an undo or redo ("Last layer undone.") is shown where the eye is (the voice, render), with
  // `after` in place of its full stop. Its word from before (`echoPast`, the loop's revision then) is not the answer.
  let echoUntil = 0, echoPast = 0, echoAfter = '.';
  const echo = (after = '.') => { echoUntil = performance.now() + 1500; echoPast = looper.revision ?? -1; echoAfter = after; };
  // Clear all is one more edit: said once the looper has done it, with how to undo it.
  const clearAll = () => { timeline.closeRoll(); echo(' · ' + (mac ? '⌘Z' : 'Ctrl+Z') + ' to undo'); looper.clear(); };
  const COMMANDS: Record<string, () => unknown> = {
    playStop: () => $('display-play')?.click(), toStart: () => { if (looper.length) looper.locate(0); },
    // ⌘R is ● (the one record key; a bare R is a note key). A host that cannot record (the web host) has no ●.
    record: () => { if (desktopCapabilities.recording) $('display-record')?.click(); },
    zoomIn: () => timeline.zoomBy(1.5), zoomOut: () => timeline.zoomBy(1 / 1.5), zoomFit: () => timeline.zoomFit(),
    follow: () => timeline.setFollow(!timeline.follow), snap: () => timeline.setSnap(!timeline.snap),
    undo: () => { if (looper.canUndo) { echo(); looper.undo(); } }, redo: () => { if (looper.canRedo) { echo(); looper.redo(); } }
  };
  const command = (name: string) => (COMMANDS[name] ? (COMMANDS[name](), true) : runEdit(name));
  // ⋯ → Clear Track n: the same clear as Delete on a selected track (the command layer's), with its undo hint.
  const clearTrack = (t: number) => {
    if (timeline.rollTrack === t) timeline.closeRoll();
    // An audio track's parts hold no notes (the edit model clears notes): the looper clears its parts.
    const audioParts = !!audioUi?.isAudio(t) && !!last.tracks?.[t]?.layers;
    if (audioParts) looper.clearTrack(t);
    if (audioParts || NoteTimeline.Edit.clearTrack(looper, t)) toast(word(t) + ' cleared · ' + (mac ? '⌘Z' : 'Ctrl+Z') + ' to undo');
  };
  // The keys (listed in ⋯ → Shortcuts and help.html). Plain letters are the computer keyboard's notes (rust/src/
  // computer_keys.rs: A W S E D F T G Y H U J K O L P ; ' and Z X for the octave), so no bare letter is a command; the keys
  // are Space, Return, Delete, the arrows, Esc and ⌘ chords. The transport's (TRANSPORT) work with the band closed too;
  // the others act on what the band shows.
  const SHORTCUTS = bandShortcuts(!!exportSong, desktopCapabilities.desktopApp);
  const CHORDS: Record<string, string> = {r: 'record', z: 'undo', y: 'redo', x: 'cut', c: 'copy', v: 'paste', d: 'duplicate', e: 'split', a: 'selectAll', '=': 'zoomIn', '+': 'zoomIn', '-': 'zoomOut', '0': 'zoomFit'};
  const TRANSPORT = new Set(['record', 'playStop', 'toStart', 'undo', 'redo']);
  // Not while typing, in a menu, a panel or a dialog (the band's menus, the record menu, the take player).
  const KEEP_KEYS = TEXT + ',[role=menu],[role=dialog],dialog,#record-menu,#player-overlay,.sound-page,.tracks-sheet';
  // A side panel (the drums, docked: side-panel.ts) is not the band: from inside it only the transport's keys reach the
  // page (Space, ⌘R, ⌘Z and ⇧⌘Z), in its popovers too (⌘R and ⌘Z there; Space stays the menu's). Delete, the arrows,
  // Return, Home, ⌘A, ⌘E and the clipboard are the panel's, never the band's.
  const PANEL_KEYS = '#side-panel,[data-note-keys]';
  // A panel's Play or Record (transport-ask.ts): docked here, a window event; this window owns the transport, so it runs
  // them. A floating panel window's (its keys and its Play, src/panel-app.ts) come through the shared store.
  window.addEventListener('note-transport-ask', event => {
    const name = (event as CustomEvent<NoteWindowEvents['note-transport-ask']>).detail?.name;
    if (name === 'playStop' || name === 'record') command(name);
  });
  window.addEventListener('storage', event => {
    if (event.key !== NoteStorage.keys.panelTransport.key || !event.newValue) return;
    let name: unknown = null;
    try { name = (JSON.parse(event.newValue) as {name?: unknown}).name; } catch { return; }
    if (name === 'playStop' || name === 'record') command(name);
  });
  // A key whose edit does nothing now: why, once for the press, when there is something it would act on.
  function sayWhy(name: string, event: KeyboardEvent) {
    const why = open && !soundPage?.isOpen() && !volume?.isOpen() ? timeline.refusal(name) : null;
    if (!why) return;
    event.preventDefault(); if (!event.repeat) refused(why);
  }
  document.addEventListener('keydown', event => {
    // A host without tracks has no band and no transport: none of these keys is its.
    if (event.defaultPrevented || !desktopCapabilities.tracks) return;
    const target = event.target as Element | null, k = event.key, lower = k.toLowerCase(), mod = event.metaKey || event.ctrlKey;
    if (volume?.handle(event)) return;
    // A ⌘ chord typed in a kit Menu (kit.ts openMenu: the page's top layer) is the page's as from a side panel: ⌘Z undoes
    // with a Menu open. Its plain keys stay the Menu's (it stops them).
    const inPanel = !!target?.closest?.(PANEL_KEYS) || (mod && !!target?.closest?.('.kit-pop'));
    if (event.altKey) {
      if (inPanel) return;
      // ⌥↑ ⌥↓: the selected notes' velocity (⇧ a bigger step), while the band shows them; every other ⌥ key is the page's.
      const name = 'velocity:' + (k === 'ArrowUp' ? 'up' : 'down') + (event.shiftKey ? ':big' : '');
      if ((k === 'ArrowUp' || k === 'ArrowDown') && !mod && open && !soundPage?.isOpen() && !target?.closest?.(KEEP_KEYS) && timeline.can(name)) {
        event.preventDefault(); event.stopPropagation(); runEdit(name);
      }
      return;
    }
    const recallKey = desktopCapabilities.desktopApp ? mod && lower === 'r'
      : !mod && k === 'Enter' && !target?.closest?.('input,textarea,select,button,a,[role=menuitem],[contenteditable=true]');
    if (event.shiftKey && recallKey) {
      event.preventDefault();
      if (event.repeat || target?.closest?.(TEXT)) return;
      if (sheet?.kind === 'recall' || !target?.closest?.('[role=dialog],dialog')) toggleRecall(null, true);
      return;
    }
    // ⌘R is never the webview's reload (it would drop the session), in a text field too.
    if (mod && lower === 'r' && !event.shiftKey) event.preventDefault();
    // Space and Return leave the keys their own, and a control reached from the keyboard (release-ui.ts marks keyboard
    // navigation); a control the pointer left focused (● after its menu, a cap just clicked) does not keep them.
    const onControl = !!target?.closest?.('#console') || (body.classList.contains('keyboard-navigation') && !!target?.closest?.('button,a,summary'));
    if (inPanel) {
      if (target?.closest?.(TEXT)) return;
      const panelName = mod ? (lower === 'r' && !event.shiftKey ? 'record' : lower === 'z' ? (event.shiftKey ? 'redo' : 'undo') : lower === 'y' ? 'redo' : null)
        : k === ' ' && !event.shiftKey && !onControl && !target?.closest?.('[role=menu]') ? 'playStop' : null;
      if (!panelName || ((panelName === 'record' || panelName === 'playStop') && event.repeat)) return;
      if (!open && ((panelName === 'undo' && !looper.canUndo) || (panelName === 'redo' && !looper.canRedo))) return;
      if (soundPage?.isOpen() && mod && panelName !== 'record') return;
      event.preventDefault(); command(panelName); return;
    }
    if (target?.closest?.(KEEP_KEYS)) return;
    let name: string | null = null;
    if (mod) {
      name = CHORDS[lower] || null;
      if (name === 'record' && (event.shiftKey || event.repeat)) return; // a held ⌘R records once
      if (name === 'split' && event.shiftKey) return; // ⇧⌘E is the menu bar's Export audio… (src-tauri/src/menu.rs)
      if (lower === 'z' && event.shiftKey) name = 'redo';
      if ((name === 'copy' || name === 'cut') && String(window.getSelection?.() || '')) return; // page text stays the page's
      if (name && !COMMANDS[name] && !timeline.can(name)) { sayWhy(name, event); return; } // nothing to do: leave the key to the browser
    } else if (k === 'Enter' && !event.shiftKey && !onControl && notesToEdit() != null) {
      // Return on a selected MIDI part, the band holding the keys, opens its notes (Home still goes to the start).
      event.preventDefault(); if (!event.repeat) openNotes(notesToEdit()!); return;
    } else if (k === ' ' && !onControl && !event.repeat) name = 'playStop';
    else if ((k === 'Enter' || k === 'Home') && !onControl) name = 'toStart';
    if (name && TRANSPORT.has(name)) {
      // With the band closed, an undo with nothing to undo leaves the key to the browser.
      if (!open && ((name === 'undo' && !looper.canUndo) || (name === 'redo' && !looper.canRedo))) return;
      // The sound page hides the lanes: the transport acts under it, never an undo nobody sees (as before).
      if (soundPage?.isOpen() && mod && name !== 'record') return;
      event.preventDefault(); command(name); return;
    }
    // The rest act on what the band shows: only while it is open, and never under the sound page, which hides the lanes.
    if (!open || soundPage?.isOpen()) return;
    if (volume?.isOpen() && (!name || !COMMANDS[name])) return;
    if (mod) { /* name: an edit chord, checked above */ }
    else if (k === 'Delete' || k === 'Backspace') {
      name = timeline.can('delete') ? 'delete' : null;
      // A selected audio track: Delete clears its parts, as it clears a MIDI track's notes.
      const sel = audioUi && !name ? timeline.selection() : null;
      if (sel?.kind === 'track' && audioUi!.isAudio(sel.track) && last.tracks?.[sel.track]?.layers) { event.preventDefault(); clearTrack(sel.track); return; }
      if (!name) { sayWhy('delete', event); return; }
    }
    else if (k.startsWith('Arrow')) {
      if (timeline.can('nudge:' + k)) name = 'nudge:' + k + (event.shiftKey ? ':big' : '');
      else { sayWhy('nudge:' + k, event); return; }
    }
    else if (k === 'Escape') {
      if (timeline.cancel()) { event.preventDefault(); return; }
      if (NoteUI.layers().some(l => l.isOpen())) return; // an open layer's Esc is nearer
      if (timeline.can('deselect')) name = 'deselect';
      // Nothing selected, nothing under way: back from one track's notes to the lanes.
      else if (timeline.closeRoll()) { event.preventDefault(); return; }
    }
    if (!name) return;
    event.preventDefault(); if (k.startsWith('Arrow')) event.stopPropagation();
    command(name);
  });

  // ===== One track's notes close up (note-roll.ts; the timeline draws it where the lanes are).
  const editsNotes = (t: number) => !audioUi?.isAudio(t);
  function openNotes(t: number) {
    if (!editsNotes(t)) return;
    volume?.close(); soundPage?.close(); closeSheet(false);
    // The track shown is the one the keys play (and record), as with its instrument word.
    if (!passRuns()) looper.arm(t);
    if (timeline.openRoll(t)) setTimeout(() => { if (timeline.rollTrack != null) well.focus({preventScroll: true}); });
  }
  /** The track of the selected MIDI part while the band holds the keys and shows its lanes, else null. */
  function notesToEdit(): number | null {
    if (!open || soundPage?.isOpen() || volume?.isOpen() || timeline.rollTrack != null || !band.contains(document.activeElement)) return null;
    const sel = timeline.selection();
    return sel.kind === 'region' && editsNotes(sel.track) ? sel.track : null;
  }

  // ===== The looper (two tracks, one length; the core's: src/record/looper-host.ts). Saved shortly after each change;
  // a reload brings it back paused. Every publish renders here (subscribed below, once the band is built).
  // The Display, once made (below): the band's tools redraw its caps.
  let madeDisplay: Display | null = null;
  let timeline: TimelineView = null!, last: BandState = {state: 'empty', layers: 0, beats: 0, waiting: false, armed: 0, tracks: []};
  const looper: BandLooper = looperHost.looper;
  // The song's time signature, for the whole window; only the desktop's looper (timeline edits) chooses one.
  songMeter.bind({get meter() { return looper.meter; }, setMeter: looper.commitTimeline && looper.setMeter ? v => looper.setMeter!(v) : undefined});
  const beatsPerBar = songMeter.beats;

  // ===== The well
  // The deal's track pairs ink the lanes and the headers; a region's take badge opens its takes here.
  // The view (follow, the lanes' split, snap) is remembered; the headers follow the split and the selection. A pressed or
  // dragged note plays on its own track (the instrument's audition: note-audition.ts), never into a take.
  const midiOnly = () => recordTracks && !!host.midiOnly;
  const recordInDaw = 'MIDI Only · Record in your DAW';
  const splitStored = +store.get(SPLIT_KEY)!;
  timeline = NoteTimeline.create(well, {looper, midiOnly, meter: beatsPerBar, felt: () => feltBeats(songMeter.value()), tempo: () => host.tempo, audio: audioTracks,
    onError: tell,onMessage:(text,no)=>no?refused(text):toast(text),
    follow: store.get(FOLLOW_KEY) !== '0', split: splitStored > 0 && splitStored < 1 ? splitStored : .5, snap: store.get(SNAP_KEY) !== '0',
    snapStep: Number(store.get(GRID_KEY)) || 0, onSnapStep: step => { store.set(GRID_KEY, String(step)); },
    audition: {on: (t, midi, velocity) => host.auditionOn(t, midi, velocity), off: (t, midi) => host.auditionOff(t, midi)},
    onTakes: ({track, group, rect}) => openBandMenu(track, 'takes', null, false, {x: rect.left, y: rect.bottom + 4}, group),
    // A right-click on a lane: the part under it is selected (the timeline), and the track's ⋯ Menu opens there with that
    // part's takes alone (an empty lane: every take group's, as ⋯ lists them).
    onContext: ({ruler, track, group, x, y}) => ruler ? openBandMenu(track, 'section', null, false, {x, y}, null, sectionItems())
      : openBandMenu(track, 'more', null, false, {x, y}, null, moreItems(track, null, group)),
    onView: ({follow, split}) => { store.set(FOLLOW_KEY, follow ? '1' : '0'); store.set(SPLIT_KEY, split.toFixed(3)); showView(); },
    onSnap: snap => { store.set(SNAP_KEY, snap ? '1' : '0'); showTools(); },
    onLoop: () => $('display-loop')?.click(),
    onSelect: sel => heads$.forEach(({head}, t) => head.toggleAttribute('data-selected', sel.kind === 'track' && sel.track === t)),
    // The selected notes' velocity on the Display, in the key's place (live through a velocity drag, each ⌥↑ ⌥↓ step and
    // a typed value): one value, or the range when they differ.
    onVelocity: reading => { velocityReading = reading; showVelocity(); },
    onLanes: () => showView(),
    onRoll: frame => roll.frame(frame)});
  const roll: NoteRollUi = createNoteRollUi({band, tools, heads, well, ruler: NoteTimeline.RULER, timeline: () => timeline, name: word,
    instrument: instrumentName});
  if (VARY && desktopCapabilities.desktopApp) volume = createVolumeLane({
    tools, heads, well, timeline, looper, meter: beatsPerBar, busy: passRuns, say: message => toast(message),
    names: () => Array.from({length: shownCount}, (_, t) => ({name: word(t), instrument: audioUi?.isAudio(t) ? 'Audio' : instrumentName(t)})),
    kit: () => kitWord.textContent || 'Drum kit'
  });
  let velocityReading: TimelineVelocity | null = null;
  function showVelocity() {
    const r = velocityReading, value = !r ? '' : r.low === r.high ? String(r.low) : r.low + '–' + r.high;
    madeDisplay?.set({reading: r ? ['velocity\n' + value, 'vel\n' + value, ...(r.low === r.high ? [] : ['velocity\nmixed', 'vel\nmixed'])].join(STATUS_SEP) : ''});
  }
  // ===== Audio tracks (desktop): MIDI · Audio, the input menu, Arm and the level on the headers.
  let audioUi: AudioTrackControls | null = null;
  if (audioTracks) {
    audioUi = createAudioTrackControls({audio: audioTracks, looper,
      say: tell, name: word,
      isOpen: () => open,
      changed: () => {
        // A track whose kind changed: its instrument Menu closes on Audio (the header now has all an audio take needs: Arm,
        // Monitor and the level; the input's word opens its sheet); its input sheet, on MIDI, gives way to the
        // instrument Menu at the same word, to choose one.
        if (menuFor?.kind === 'instrument' && audioUi!.isAudio(menuFor.t)) closeMenu(!!menu?.el.contains(document.activeElement));
        if (sheet?.kind === 'input' && !audioUi!.isAudio(sheet.t)) {
          const {t, button} = sheet, keys = sheet.el.contains(document.activeElement);
          closeSheet(false); if (button) openBandMenu(t, 'instrument', button, keys);
        }
        showSheet();
        soundPage?.refresh(); // its Instrument field shows the kind and, for an audio track, its input
        render(last); timeline.refresh();
      }});
    // An audio track's header: Arm and Monitor where Quantize stands, the level under the input's word (its clip mark at
    // its end).
    // Arm and Monitor are caps as Mute and Solo are (the Display draws their faces; lit while on).
    heads$.forEach(({instrument, more}, t) => {
      const {arm, monitor, meter, clip} = audioUi!.head(t); more.before(arm, monitor); instrument.after(meter, clip);
      bandCaps.push([arm, 'arm', {on: () => isPressed(arm)}], [monitor, 'monitor', {on: () => isPressed(monitor)}]);
    });
  }
  // Audio files dragged from Finder over the lanes: the preview, and the place told to the native side (drop.rs routes
  // the drop by it). Song and library files open instead; anywhere else a recording still makes an instrument.
  audioTracks?.onFileDrag(e => {
    const moving = e.phase === 'enter' || e.phase === 'over', name = e.names.find(n => /\.(wav|wave|aif|aiff|aifc|flac|mp3|m4a|aac|caf)$/i.test(n));
    const held = moving && name != null && e.x != null && e.y != null && !e.names.some(n => /\.note(song|instrument|kit|chain)$/i.test(n));
    if (held) timeline.closeRoll(); // files land on the lanes
    const target = timeline.dropFiles(held ? {x: e.x!, y: e.y!, alt: e.alt, name: name!, count: e.count} : null);
    if (moving) audioTracks.dropLane(target);
  });
  // The headers stand on the lanes: the same split of the height (Track 1 its share, the others the rest evenly).
  // While the lanes scroll (more than the band holds at --lane-min, note-timeline.ts), the headers take the lanes' own
  // heights and scroll with them.
  function showView() {
    const lanes = timeline.lanes, n = lanes.heights.length;
    band.classList.toggle('lanes-scroll', lanes.max > 0);
    // In proportion to the lanes (one: the whole; two: the split; three or four: even), or their own heights while they scroll.
    // While the lanes ease after an add or a remove (note-timeline.ts), the headers take their heights each frame.
    laneHeads.style.gridTemplateRows = lanes.max > 0 || lanes.moving ? lanes.heights.map(h => h + 'px').join(' ')
      : n === 2 ? `minmax(0,${timeline.split}fr) minmax(0,${1 - timeline.split}fr)` : trackIds(n).map(() => 'minmax(0,1fr)').join(' ');
    laneHeads.scrollTop = lanes.offset;
    showTools();
  }
  // Tab may scroll the clipped header column on its own. Reveal the whole row
  // in the timeline and keep both columns on that offset, without changing arm.
  // Respond to actual browser scrolling only. A closed menu intentionally
  // returns focus with preventScroll, leaving the current view in place.
  laneHeads.addEventListener('scroll', () => {
    const lanes = timeline.lanes;
    if (!lanes.max || lanes.moving || Math.abs(laneHeads.scrollTop - lanes.offset) < 1) return;
    const head = document.activeElement?.closest<HTMLElement>('.tracks-head');
    if (head && laneHeads.contains(head)) timeline.revealLane(Number(head.dataset.track));
    laneHeads.scrollTop = timeline.lanes.offset;
  });
  // A wheel over the headers scrolls the lanes too.
  laneHeads.addEventListener('wheel', event => {
    if (!(timeline.lanes.max > 0) || event.ctrlKey || event.metaKey || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
    event.preventDefault(); timeline.scrollLanes(event.deltaY * (event.deltaMode === 1 ? 16 : 1));
  }, {passive: false});
  // ===== The band travels with the frame (the budget, instrument-tokens.css): while its height moves its insides hold
  // at the larger of the two heights (one layout at each end, never one a frame: the lanes are a canvas), and the band's
  // clip cuts the overhang. The target is the registered --tracks-band-h (px: the tracks and the Drums lane, or the height
  // the player set, tracks-height.ts).
  function holdBand() {
    const now = band.getBoundingClientRect().height, inner = heads.getBoundingClientRect().height, s = getComputedStyle(band);
    const target = parseFloat(s.getPropertyValue('--tracks-band-h')) || 0;
    if (!(target > 0) || !(inner > 0)) return;
    const held = Math.max(inner, inner + target - now), was = parseFloat(band.style.getPropertyValue('--band-hold')) || 0;
    if (Math.abs(held - was) > .5) band.style.setProperty('--band-hold', Math.round(held) + 'px');
    band.classList.add('is-holding');
  }
  function letGo() { band.classList.remove('is-holding'); band.style.removeProperty('--band-hold'); }
  band.addEventListener('transitionrun', event => { if (event.target === band && event.propertyName === 'height') holdBand(); });
  band.addEventListener('transitionend', event => { if (event.target === band && event.propertyName === 'height') letGo(); });
  band.addEventListener('transitioncancel', event => { if (event.target === band && event.propertyName === 'height') letGo(); });
  showView();
  // The count-in's owner can change it on its own (the desktop engine: a song's, MCP's): the cap follows its cache.
  NoteStore.subscribe(state => state.settings.countIn, () => { showTools(); });
  host.onCountIn?.(() => { showTools(); }); // the desktop's request, which settings.countIn (the engine's cache) never holds
  // The ruler keeps clear of the count-in, Follow and the status line beside them (on phones only the status line, the
  // caps being hidden); a moment's toast stands left of the status line.
  const insetRuler = () => {
    const w = well.getBoundingClientRect(), r = toolsRight.getBoundingClientRect(), caps = countIn.getBoundingClientRect();
    const left = holding || !caps.width ? r.left : caps.left;
    timeline.setRulerInset(r.width ? Math.max(0, w.right - left + 8) : 0);
    heldEl.dataset.holding = String(holding);
  };
  new ResizeObserver(insetRuler).observe(toolsRight); new ResizeObserver(insetRuler).observe(well); relayRuler = insetRuler;
  band.style.setProperty('--tracks-ruler', NoteTimeline.RULER + 'px');
  band.style.setProperty('--tracks-gap', (NoteTimeline.GAP || 0) + 'px');
  // The headers wear the deal's track inks (the swatch) and record's vermilion.
  const inkBand = () => {
    band.style.setProperty('--ring', timeline.ring);
    band.style.setProperty('--rec-ink', `var(--case-record, ${NoteDeal.INK.vermilion})`);
    timeline.trackInks().forEach((ink, t) => { if (!heads$[t]) return; heads$[t].head.style.setProperty('--ink', ink.bg); if (audioUi) heads$[t].head.style.setProperty('--ink-fg', ink.fg); });
    const t = soundPage?.track(); if (t != null) soundPage!.element.style.setProperty('--ink', timeline.trackInks()[t].bg);
  };
  inkBand(); NoteDeal.subscribe(() => { inkBand(); showAddKey(); });
  // A track with no instrument of its own follows the selection: its name follows the sound.
  window.addEventListener('note-readout', event => { if ((event as CustomEvent<ReadoutDetail | null>).detail?.sound != null) render(last); });

  // ===== The Display
  const hud = $('hud'), seat = $('rail-display') || hud;
  const names = (list: readonly Named[] | null | undefined) => (list || []).map(item => item.name).filter(Boolean);
  // The Display owns the one frame loop: each frame it reads the clocks below (displayClock), runs update() (the
  // time code and the progress bar) and reads the output level through the instrument (outputLevel).
  const display = NoteDisplay.create(seat, {clock: displayClock, onFrame: () => update(), level: () => host.outputLevel?.() || 0, reserve: {
    scene: names(window.NoteScenes?.list), look: (window.NoteScenes?.list || []).flatMap(scene => names(scene.looks)), sound: [...names(NoteInstruments.list), DRUMS_SOUND]},
    // The parts this host has: without tracks no time code, tempo, click, play or loop; without recording no record.
    parts: {time: desktopCapabilities.tracks, bpm: desktopCapabilities.tracks, click: desktopCapabilities.tracks, play: desktopCapabilities.tracks,
      loop: desktopCapabilities.tracks, rec: desktopCapabilities.recording && desktopCapabilities.tracks},
    // The desktop app's narrow window (under 960, down to 640): names whole before anything is cut.
    wholeNames: desktopCapabilities.desktopApp});
  madeDisplay = display; showVelocity();
  const readout = {bpm: 0, key: ''};
  // The Display's "sound" names what the computer keys play: the armed track's instrument, or, while the drum panel's
  // "Keys play" says Drums (src/input/keys-target.ts), the drum kit. The Display only: the engine is not told.
  const keysOn = keysTarget();
  let soundName = '', soundTrack = 0;
  keysOn.subscribe(target => {
    display.set({sound: target === 'drums' ? DRUMS_SOUND : soundName, soundTrack: target === 'drums' ? 0 : soundTrack});
  });
  function nameHud() {
    // Without tracks the part is the key alone (its door opens Play's key).
    if (!desktopCapabilities.tracks) hud.setAttribute('aria-label', (readout.key ? 'Key ' + readout.key + '. ' : '') + 'Key and scale');
    else hud.setAttribute('aria-label', 'Tempo ' + readout.bpm + ' BPM' + (readout.key ? ', key ' + readout.key : '') + '. Key and tempo');
  }
  function showReadout(detail: ReadoutDetail | null | undefined) {
    if (!detail) return;
    const next: DisplayValues = {};
    if (detail.bpm != null) next.bpm = readout.bpm = detail.bpm;
    if (detail.key != null) next.key = readout.key = detail.key;
    if (detail.note != null) next.note = detail.note;
    if (detail.sound != null) { soundName = detail.sound; next.sound = keysOn.target === 'drums' ? DRUMS_SOUND : soundName; }
    display.set(next);
    if ('bpm' in next || 'key' in next) nameHud();
  }
  showReadout(host.readout);
  window.addEventListener('note-readout', event => showReadout((event as CustomEvent<ReadoutDetail | null>).detail));
  window.addEventListener('note-scene-shown', event => {
    const d: Partial<NoteWindowEvents['note-scene-shown']> = (event as CustomEvent<Partial<NoteWindowEvents['note-scene-shown']> | null>).detail || {};
    display.set({scene: d.name || '', look: d.look || ''});
  });

  // ===== The transport's caps: real buttons, transparent over their caps, after the tempo door in reading order.
  // The Display's caps are the transport; they need nothing from the band's words.
  // ● is the one record: it opens the record menu (Film + sound / Sound only, main.js starts the take) and the
  // take brings a tracks pass with it (below). While recording, ● stops the take (main.js); its note-recording
  // event keeps the pass and stops the transport. ▶ plays the tracks from where they stand, ■ stops them; ■ again
  // soon after goes back to the start. ■ while a take records ends it as ● does.
  const cap = (id: string, label: string, handler: (event: MouseEvent) => unknown) => { const b = el('button', 'display-cap'); b.type = 'button'; b.id = id; b.setAttribute('aria-label', label); b.onclick = handler; return b; };
  const capRecord = cap('display-record', 'Record', () => {
    if (recordTracks) {
      // An audio record target whose input is not open: ● arms it first (the input opens; its level shows) and records
      // once it is open. ● again while it opens cancels the take (the track stays armed). An audio take always counts in
      // at least a bar: the looper's rule (Config::audio_count_in), so the level shows before the first sample.
      if (audioUi?.preparing()) { audioUi.cancelRecord(); return; }
      // A press the engine has not answered yet stands: a second ● (a double click) sends nothing more.
      if (asked('record', 'stop', 'finish')) return;
      if (trackRecording()) { looper.stop(); return; }
      // Every local Record request, including the menu and keyboard, goes through this cap.
      // A pass already in progress must still be stoppable when monitoring changes.
      if (midiOnly()) { notifyToast(recordInDaw, {key: 'midi-only-record'}); return; }
      if (audioUi?.prepareRecord(looper.armed, () => { if (!midiOnly()) looper.record(); })) return;
      looper.record(); return;
    }
    if (host.recordingActive) { host.stopRecording(); recordMenu?.close(); return; }
    recordMenu?.toggle();
  });
  if (!recordTracks) { capRecord.setAttribute('aria-controls', 'record-menu'); capRecord.setAttribute('aria-expanded', 'false'); }
  // ▶ decides from what the caps show (shown(): the engine's phase, or the press it has not answered yet), so each
  // press does one thing: ■ while a Play still prepares cancels it (nothing was sent), ■ after a Play the engine has not
  // answered stops it.
  let capStoppedAt = -1e9, capPlaying = 0, playPreparing = false;
  const capPlay = cap('display-play', 'Play', async () => {
    if (audioUi?.preparing()) { audioUi.cancelRecord(); return; }
    if (playPreparing) { playPreparing = false; capPlaying++; capStoppedAt = performance.now(); syncTransport(); return; }
    if (trackRecording()) { looper.stop(); capStoppedAt = performance.now(); return; }
    if (host.recordingActive) { host.stopRecording(); return; }
    if (moves(shown())) { looper.stop(); capStoppedAt = performance.now(); return; }
    if (performance.now() - capStoppedAt < 400) { capStoppedAt = -1e9; looper.locate(0); return; }
    // The engine's one answer (notes, or drums with a beat): an empty song has nothing to play.
    if (!looper.playable) return;
    const generation = ++capPlaying;
    playPreparing = true; syncTransport();
    try { await host.preparePlaying(); if (generation === capPlaying && !document.hidden) looper.play(); } catch (_) {}
    if (generation === capPlaying) { playPreparing = false; syncTransport(); }
  });
  // ↻: the looper's loop (the requested one until the engine answers, so a quick second press flips it back); the cap
  // follows the looper's publish (syncTransport). The website's looper host remembers it (looper-host.ts).
  const capLoop = cap('display-loop', 'Loop', () => { looper.setLoop(!looper.loop); });
  // The sound key (#sound-toggle, the engine's Sound on / off: main.ts runs it, live-audio.ts and desktop/audio.ts keep its
  // aria-pressed), beside the transport's caps on the rail (off the scene, where it is easy to see). The
  // Display draws it as its last cap and, while sound is off, says so in its sound part.
  const soundKey = $('sound-toggle');
  if (soundKey) {
    soundKey.classList.add('display-cap'); soundKey.textContent = 'Sound';
    const showSound = () => display.set({soundOn: soundKey.getAttribute('aria-pressed') === 'true',
      monitorMode: soundKey.dataset.monitorMode || ''});
    let wasMidiOnly = midiOnly();
    new MutationObserver(() => {
      showSound();
      const only = midiOnly();
      if (only === wasMidiOnly) return;
      wasMidiOnly = only;
      if (only && audioUi?.preparing()) audioUi.cancelRecord();
      if (!only) dismissToast('midi-only-record');
      syncTransport();
      timeline.refresh();
    }).observe(soundKey, {attributes: true, attributeFilter: ['aria-pressed', 'data-monitor-mode']});
    showSound();
  }
  // The click (#rail-metronome) is the metronome's door, between the tempo and the caps; its words stay its own.
  const metro = $('rail-metronome');
  if (seat !== hud) seat.before(...[metro, capRecord, capPlay, capLoop, soundKey].filter(Boolean));

  // Recall leads the rail's panel buttons and stays available with Tracks closed.
  const recall = desktopCapabilities.tracks ? el('button', null, 'Recall') : null;
  if (recall) {
    recall.id = 'rail-recall';
    recall.type = 'button';
    recall.title = 'Recall (' + recallShortcut + ') · Listen to and keep notes you played before pressing Record';
    recall.setAttribute('aria-haspopup', 'dialog');
    recall.setAttribute('aria-expanded', 'false');
    recall.setAttribute('aria-keyshortcuts', desktopCapabilities.desktopApp ? (mac ? 'Meta+Shift+R' : 'Control+Shift+R') : 'Shift+Enter');
    recall.onclick = event => toggleRecall(recall, event.detail === 0);
    rail.insertBefore(recall, $('mixer-toggle') || toggle);
  }

  // ===== The doors: each part of the Display is the real button for its panel, laid transparent over its
  // zone; a door the Display cannot hold comes back to the rail as its cap (makeIcons, below). The transport's
  // caps are doors too (hover and press print on the Display), but they never return to the rail.
  const DOORS: [PartId, string][] = [['about', 'about-toggle'], ['scene', 'scene-browse'], ['sound', 'audio-toggle'], ['tempo', 'hud'], ['click', 'rail-metronome'],
    ['rec', 'display-record'], ['play', 'display-play'], ['loop', 'display-loop'], ['out', 'sound-toggle']];
  const doorOf = (button: Element | null) => button && DOORS.find(([, id]) => id === button.id);
  let placing = 0;
  function placeDoors() {
    placing = 0;
    if (seat === hud) return;
    // The Display hugs its parts: no wider than its natural width, narrower when the rail is.
    const natural = display.natural(); if (natural) seat.style.maxWidth = natural + 'px';
    const zones = display.zones();
    // Classes first (a door returning to the rail moves the Display), then measure and place.
    const plan = DOORS.map(([part, id]) => {
      const button = $(id); if (!button) return null;
      const zone = zones[part];
      button.classList.toggle('rail-word', !zone);
      button.dataset.part = part;
      if (!zone) button.style.left = button.style.top = button.style.width = button.style.height = '';
      return zone ? {button, zone} : null;
    }).filter(Boolean) as {button: HTMLElement; zone: DisplayZone}[];
    const box = seat.getBoundingClientRect(), frame = rail.getBoundingClientRect();
    for (const {button, zone} of plan) {
      button.style.left = (box.left - frame.left + zone.x).toFixed(1) + 'px'; button.style.top = (box.top - frame.top).toFixed(1) + 'px';
      button.style.width = zone.w.toFixed(1) + 'px'; button.style.height = box.height.toFixed(1) + 'px';
    }
    // On phones the caps sit in one row under the Display (transport-ui.css); rail-wrapped says if they ever wrap.
    const words = [...rail.querySelectorAll('button')].filter(b => b.offsetParent && getComputedStyle(b).position !== 'absolute' && !b.closest('#record-menu'));
    body.classList.toggle('rail-wrapped', new Set(words.map(b => Math.round(b.getBoundingClientRect().top))).size > 1 && matchMedia('(max-width:639px),(max-width:700px) and (pointer:coarse)').matches);
  }
  const queueDoors = () => { if (!placing) placing = requestAnimationFrame(placeDoors); };
  seat.addEventListener('note-display-zones', queueDoors);
  new ResizeObserver(queueDoors).observe(rail);
  new ResizeObserver(queueDoors).observe(seat);
  window.addEventListener('resize', queueDoors);
  // The scene door (scene-shell.js) joins the rail after this script.
  afterPageScripts(queueDoors);

  // Hover: the part's inks at full strength. Press: a brief flat dim. Open: full strength while its panel is.
  const doorAt = (target: EventTarget | null) => { const button = (target as Element | null)?.closest?.('button'); return button && !(button === capRecord && midiOnly() && !trackRecording()) && !button.classList.contains('rail-word') && rail.contains(button) ? doorOf(button) : null; };
  let pressed: PartId | null = null;
  // Hover (the Display's lift and its parts' hover animations) follows a pointer that hovers, not a touch.
  rail.addEventListener('pointerover', event => { if (event.pointerType === 'touch') return; const door = doorAt(event.target); display.set({hover: door ? door[0] : null}); });
  rail.addEventListener('pointerleave', () => display.set({hover: null, press: null}));
  rail.addEventListener('pointerdown', event => { const door = doorAt(event.target); if (door) { pressed = door[0]; display.set({press: pressed}); } });
  const release = () => { if (pressed) { pressed = null; display.set({press: null}); } };
  for (const type of ['pointerup', 'pointercancel']) window.addEventListener(type, release, true);
  rail.addEventListener('keydown', event => { const door = (event.key === ' ' || event.key === 'Enter') && !event.repeat && doorAt(event.target); if (door) { pressed = door[0]; display.set({press: pressed}); } });
  rail.addEventListener('keyup', release);
  rail.addEventListener('focusout', release);
  // Open: the part whose panel is in front prints at full strength: src/ui/panel-doors.ts (connectDoors, made in app.ts)
  // owns it, from the layers (session.panel) and the side panels.
  // ===== The take (main.js records and saves; its note-recording event reports it) and its tracks pass. One
  // record: when a take starts recording, the tracks record too, into the armed track: the first take when
  // they are empty, else an overdub from where they stand. When the take stops (●, ■, or main.js ending it: the
  // background, a scene change for a film, the buffer limit; the event says stopping, then inactive) the pass is
  // kept and the transport stops. takeStart: when the take began, for the time code while the tracks wait for
  // the first note.
  // The take's phase is the recorder's (rust/src/recorder.rs Phase), as its event last said; nothing here keeps another.
  type TakePhase = NonNullable<NoteWindowEvents['note-recording']['state']>;
  let takePhase: TakePhase = 'idle', takeStart = 0, pass = false, passGeneration = 0;
  const take = {get active() { return takePhase !== 'idle'; }, get starting() { return takePhase === 'starting'; }};
  const enginePhase = () => phaseOf(last);
  async function startPass() {
    const generation = ++passGeneration; pass = true;
    try { await host!.preparePlaying(); } catch (_) {}
    if (generation === passGeneration && pass && take.active && !inPass(enginePhase())) looper.record();
  }
  function endPass() {
    passGeneration++;
    if (pass && runs(enginePhase())) looper.stop(); // stop() keeps the pass as a layer
    pass = false;
  }
  window.addEventListener('note-recording', event => {
    const d: Partial<NoteWindowEvents['note-recording']> = (event as CustomEvent<Partial<NoteWindowEvents['note-recording']> | null>).detail || {};
    const next: TakePhase = d.state ?? (d.stopping ? 'stopping' : d.starting ? 'starting' : d.active ? 'recording' : 'idle');
    if (next === 'recording' && takePhase !== 'recording') { takeStart = performance.now(); startPass(); }
    if (pass && (next === 'idle' || next === 'stopping')) endPass();
    takePhase = next;
    syncTransport();
  });

  // ● solid while a take records, a ring while it starts; ▶ turns ■ while the tracks run; ↻ lit while the loop is on.
  // The Display's frame (wake) then runs update().
  // What the caps show and every press decides from: the engine's published phase, or a press it has
  // not answered yet, or one of two states only the page has: 'opening' (● waits for the audio input it armed to open,
  // audio-track-ui.ts) and 'requested' (● sent, the engine has not answered: a ring, as a take starting).
  type Shown = TransportPhase | 'opening' | 'requested';
  const asked = (...actions: string[]) => (looper.pending?.() || []).some(i => actions.includes(i.action));
  function shown(): Shown {
    const p = enginePhase();
    if (!recordTracks) return playPreparing && !runs(p) ? 'playing' : p;
    if (audioUi?.preparing()) return 'opening';
    const list = looper.pending?.() || [], newest = [...list].reverse().find(i => ['record', 'finish', 'stop', 'play'].includes(i.action));
    if (newest?.action === 'record' && !inPass(p)) return 'requested';
    if (newest?.action === 'stop' && runs(p)) return looper.layerCount || looper.playable ? 'paused' : 'empty';
    if ((newest?.action === 'play' || playPreparing) && !runs(p)) return 'playing';
    return p;
  }
  const starts = (p: Shown) => p === 'opening' || p === 'requested' || p === 'waiting';
  // Time moves in what the caps show (▶ reads ■).
  const moves = (p: Shown) => p !== 'opening' && p !== 'requested' && runs(p);
  // ● reads Stop while the tracks record, count in, wait for the first note, or wait for a take ● asked for.
  function trackRecording() { const p = shown(); return recordTracks && (p === 'opening' || p === 'requested' || inPass(p as TransportPhase)); }
  function syncTransport() {
    const p = shown(), running = moves(p), canPlay = looper.playable || running;
    const active = recordTracks ? trackRecording() : take.active;
    const starting = recordTracks ? starts(p) : take.starting;
    const recordDisabled = midiOnly() && !active;
    // A count-in (the click's bar before a first take's bar 1) shows as a take starting: ● a ring, the time at 0:00.0.
    display.set({recordDisabled, recording: active && !starting && p !== 'countIn', playing: running, armed: starting || p === 'countIn', canPlay, loop: looper.loop});
    capRecord.setAttribute('aria-label', active ? 'Stop recording' : 'Record'); capRecord.setAttribute('aria-pressed', String(active));
    // Tooltips name the act and its key (the website's ● opens the record menu: Film + sound or Sound only).
    if (recall) recall.disabled = active;
    const recordKey = mac ? '⌘R' : 'Ctrl+R';
    capRecord.setAttribute('aria-disabled', String(recordDisabled));
    if (recordDisabled) capRecord.setAttribute('aria-description', recordInDaw);
    else capRecord.removeAttribute('aria-description');
    capRecord.title = recordDisabled ? recordInDaw + '. Switch to NOTE + MIDI to record here.'
      : active ? 'Stop recording (' + recordKey + ')'
      : recordTracks ? 'Record ' + targetWords(looper.armed, looper.withAudio, 'and') + ' (' + recordKey + ')'
      : 'Record… (' + recordKey + ')';
    // Nothing to play (no notes, no drum steps): ▶ stays dim and says what would give it something.
    const idle = !canPlay && !active, nothing = midiOnly() ? 'No notes or drums in NOTE. Start playback in your DAW.' : $('drums-toggle') ? NOTHING_TO_PLAY : 'Nothing to play yet: record something first';
    capPlay.setAttribute('aria-label', running || active ? 'Stop' : 'Play'); capPlay.setAttribute('aria-disabled', String(idle));
    if (idle) capPlay.setAttribute('aria-description', nothing); else capPlay.removeAttribute('aria-description');
    capPlay.title = running || active ? 'Stop (Space)' : canPlay ? 'Play (Space)' : nothing;
    capLoop.setAttribute('aria-pressed', String(looper.loop));
    capLoop.title = looper.loop ? 'Loop on' : 'Loop off';
    wake();
  }

  // ===== The progress bar along the top of the keys, and its bar ticks while a first take records
  const progress = el('div', 'keys-progress'); progress.id = 'keys-progress';
  progress.setAttribute('aria-hidden', 'true'); progress.hidden = true;
  const ticks = el('div', 'keys-progress-ticks'); ticks.setAttribute('aria-hidden', 'true'); ticks.hidden = true;
  $('console').prepend(progress, ticks);

  // ===== The voice: what the looper is doing, said once, where the eye is: the band's toast while it is open, the
  // scene's status line while it is closed (no new panel; the Display's face is as it was). A state that lasts holds
  // its line: the count-in counting down its beats, waiting for the first note, an input ● is opening, and, with the
  // band closed, recording (its track, take and bar, as nothing else there shows them). The line goes with the state;
  // with the band closed a recording ends on the looper's own words ("Stopped · 2 bars"). Moments are said once and
  // fade: in the band, "Recording Track 2" and "Take 3" (its lanes show the rest). Time in words reads in bars and beats.
  // Every line here is shown, not announced: the live region (status, render) speaks each state once instead.
  type Phase = 'idle' | 'opening' | 'count' | 'waiting' | 'recording';
  let phase: Phase = 'idle', held: {text: string; where: 'band' | 'scene'} | null = null;
  let voiceBar = 0, voiceTake = 0, saidTake = 0;
  // When a count-in began and how many beats it counts: for a host whose looper publishes no live beat in it (the
  // desktop app's mirror); the website's looper counts it itself (its beat runs up to the record position).
  let countFrom = 0, countBeats = 0;
  const SCENE_HOLD = 10 * 60 * 1000;
  // quiet false: a line the live region does not speak, announced as it shows.
  function line(text: string, hold: boolean, quiet = true) {
    const where = open ? 'band' : 'scene';
    if (held && (held.where !== where || !hold)) unhold('', !hold);
    // A moment is a toast; a state that lasts is not printed here (the live region speaks it; the rail's Display shows
    // recording on ●, and the count-in and the wait in its time code's place: voice()).
    if (!hold) { toast(text, quiet); return; }
    if (held?.text === text) return;
    held = {text, where}; notifyState(text);
  }
  // after: the scene's next line ('' clears it); the band's held line fades (instant: a toast follows at once).
  function unhold(after = '', instant = false) {
    if (!held) return;
    const {where} = held; held = null;
    void where; void instant; notifyState('');
    if (after) toast(after, true);
  }
  function countLeft() {
    const b = looper.beat, p = looper.position, tempo = host.tempo || 120;
    const left = b != null && p - b > 1e-3 ? p - b : countBeats - (performance.now() - countFrom) / 60000 * tempo;
    return Math.max(0, countBeats ? Math.min(countBeats, left) : left);
  }
  function countWords() {
    const m = beatsPerBar(), n = Math.max(1, Math.ceil(countLeft() - 1e-6));
    if (n > m) return 'Count-in · ' + Math.ceil(n / m) + ' bars';
    return 'Count-in ' + Array.from({length: n}, (_, i) => n - i).join(' · ');
  }
  // The count-in on the Display: the beats left (or bars, past one), longest form first.
  function countStatus() {
    const m = beatsPerBar(), n = Math.max(1, Math.ceil(countLeft() - 1e-6));
    if (n > m) { const b = Math.ceil(n / m); return ['count in\n' + b + ' bars', 'count in\n' + b, 'count\n' + b].join(STATUS_SEP); }
    return ['count in\n' + Array.from({length: n}, (_, i) => n - i).join(' · '), 'count in\n' + n, 'count\n' + n].join(STATUS_SEP);
  }
  // The live pass's take on the record target (a cycle pass after the first is take 2, 3…); 0 when it is not a take.
  const liveTake = () => { const r = looper.regions().find(x => x.live && x.track === looper.armed); return r?.take && r.takeCount > 1 ? +r.take : 0; };
  function voice() {
    // The narration says what the engine does (its phase), and the one state only the page has: an input ● is opening.
    // A press the engine has not answered changes the caps, never the words.
    const s = last, p: Shown = audioUi?.preparing() ? 'opening' : enginePhase(), track = targetWords(s.armed || 0, s.withAudio);
    const now: Phase = p === 'opening' ? 'opening' : p === 'countIn' ? 'count' : p === 'waiting' ? 'waiting' : capturing(p as TransportPhase) ? 'recording' : 'idle';
    const was = phase; phase = now;
    if (now === 'count' && was !== 'count') {
      // How long the count-in counts is the engine's (its countBeats: the setting, or an audio take's floor).
      countFrom = performance.now(); countBeats = s.countBeats ?? countBars() * beatsPerBar();
    }
    // The count-in and waiting for the first note are states, not news: the Display shows them in the time code's place for
    // exactly as long as they last (beside ●, where recording shows), in forms the time part chooses from.
    display.set({status: now === 'count' ? countStatus() : now === 'waiting' ? ['waiting\nfor your first note', 'waiting\nfirst note', 'waiting\nplay'].join(STATUS_SEP) : ''});
    if (now === 'opening') line('Opening the input…', true);
    else if (now === 'count') line(countWords(), true);
    else if (now === 'waiting') line('Waiting for your first note', true);
    else if (now === 'recording') {
      const bar = Math.floor(Math.max(0, drawnPosition()) / beatsPerBar() + 1e-6) + 1;
      if (was !== 'recording') { voiceBar = 0; voiceTake = saidTake = 0; }
      if (bar !== voiceBar) { voiceBar = bar; voiceTake = liveTake(); }
      if (!open) line('Recording ' + track + (voiceTake ? ' · Take ' + voiceTake : '') + ' · bar ' + bar, true);
      else if (was !== 'recording') { unhold(); line('Recording ' + track, false); saidTake = voiceTake; }
      else if (voiceTake && voiceTake !== saidTake) { saidTake = voiceTake; line('Take ' + voiceTake, false); }
      else if (held) unhold();
    } else if (held) unhold(was === 'recording' ? status.textContent || '' : '');
  }

  // ===== Time on the Display, run by its frame loop (opts.clock and opts.onFrame): the clocks its animators
  // follow (the metronome's beats, the tracks' beat and length), live while time moves (a running loop, a first
  // take, a recording, the click), and update(): the time code and the progress bar.
  // The click's published state (session.metronomeOn: the click's one writer, src/audio/click.ts), never a button's
  // attribute, which another module could change.
  const clickOn = () => !!NoteStore.get().session.metronomeOn;
  const recordingTake = () => take.active && !take.starting;
  // The desktop's beat is 0, never null, at rest: the phase says whether time moves (an idle Display sleeps).
  const timeMoves = () => runs(enginePhase());
  const moving = () => timeMoves() || recordingTake() || (clickOn() && host.clickBeat != null);
  // The position every picture here shows: as heard, per frame, where the host has it (desktop/playhead.ts).
  const drawnPosition = () => looper.playhead ?? looper.position;
  function displayClock() {
    const beat = looper.moving ? drawnPosition() : looper.beat;
    return {click: clickOn() ? host!.clickBeat : null, beat, length: looper.length, meter: beatsPerBar(), live: moving()};
  }
  function update() {
    const length = looper.length;
    // The time code: the looper's position in seconds (it counts while recording or playing, holds when stopped,
    // and is 0 after a clear); while a take records and the tracks are not yet running (waiting for the first
    // note), the take's elapsed time. Whole tenths, so the Display redraws ten times a second.
    const position = drawnPosition();
    const secs = recordingTake() && looper.beat == null ? (performance.now() - takeStart) / 1000 : position * 60 / (host!.tempo || 120);
    display.set({time: Math.floor(secs * 10 + 1e-6) / 10});
    // The loop's position in its length (a stopped loop keeps its place); no loop, no bar. A first take has no length
    // yet: the bar spans the whole bars recorded so far (the length the loop takes if you stop now, a tick at each bar
    // line), and fills as you play.
    const first = !length && enginePhase() === 'recording';
    if (first) {
      const m = beatsPerBar(), at = Math.max(0, position), bars = Math.max(1, Math.ceil(at / m - 1e-6));
      progress.hidden = ticks.hidden = false;
      progress.style.transform = 'scaleX(' + Math.min(1, at / (bars * m)).toFixed(4) + ')';
      if (ticks.style.getPropertyValue('--bars') !== String(bars)) ticks.style.setProperty('--bars', String(bars));
    } else {
      ticks.hidden = true; progress.hidden = !length;
      if (length) progress.style.transform = 'scaleX(' + Math.min(1, Math.max(0, position / length)).toFixed(4) + ')';
    }
    voice();
  }
  const wake = () => display.wake();
  // The click part follows the metronome's one writer (src/audio/click.ts: session.metronomeOn).
  const showClick = () => { display.set({click: clickOn()}); display.refreshIcons(); };
  NoteStore.subscribe(state => state.session.metronomeOn, showClick);
  showClick();

  // ===== The rail's Tracks, Library and keys as icons on the Display's caps (display.icon). Their buttons,
  // names and owners stay; lit while the band or Library is open, or while the keys show. Library joins the rail
  // after this script, so this runs once the document has loaded. The Display's doors for sound, the
  // tempo and the click wear caps too, shown only while they are back on the rail (.rail-word): lit while Sound or
  // Play is open from them, the click while it is on (its swing follows the clock, as the Display's metronome).
  const makeIcons = () => {
    const expanded = (id: string) => () => $(id)?.getAttribute('aria-expanded') === 'true';
    display.icon(recall, 'recall', {on: expanded('rail-recall')});
    display.icon($('mixer-toggle'), 'mixer', {on: expanded('mixer-toggle'), alert: () => $('mixer-toggle').dataset.unheard != null});
    display.icon($('tracks-toggle'), 'tracks', {on: expanded('tracks-toggle')});
    display.icon($('library-toggle'), 'library', {on: expanded('library-toggle')});
    display.icon($('kb-collapse'), 'keys', {on: () => true});
    display.icon($('kb-restore'), 'keys', {on: () => false});
    display.icon($('audio-toggle'), 'sound', {on: expanded('audio-toggle')});
    display.icon($('hud'), 'tempo', {on: expanded('hud')});
    display.icon(metro, 'click', {on: clickOn});
    // The band's caps, on the same caps (their glyphs, hovers and lit faces); each redraws when its attributes change.
    for (const [button, name, {on, value, reserve}] of bandCaps) display.icon(button, name, {on, value, reserve});
  };
  afterPageScripts(makeIcons);

  // ===== State: every word, light and readout follows the looper's publish.
  // The loop's length in words: whole bars (the first take rounds up to them), else beats; singular for one.
  // The record targets in words: "Track 1", or with an audio track armed alongside, "Track 1 and audio on Track 2"
  // (the record cap's tooltip: "Track 1 and Track 2").
  function targetWords(armed: number, withAudio: number | null | undefined, form: 'audio' | 'and' = 'audio') {
    const track = word(armed);
    return withAudio == null || withAudio === armed ? track : track + (form === 'audio' ? ' and audio on ' : ' and ') + word(withAudio);
  }
  function bars(beats: number) {
    const n = beats / beatsPerBar();
    return Number.isInteger(n) ? n + (n === 1 ? ' bar' : ' bars') : beats + (beats === 1 ? ' beat' : ' beats');
  }
  let stateWords = '';
  // ===== The song's tracks (src/core/tracks.ts tracksShown): a header per track it uses, the rest hidden; the band's
  // budget reads the count (--tracks-n on the root, instrument-tokens.css). The website shows its two, always.
  let shownCount = 0;
  function showTracks(): boolean {
    const n = tracksShown(looper);
    if (n === shownCount) return false;
    const was = shownCount; shownCount = n;
    heads$.forEach(({head}, t) => { const off = t >= n; if (head.hidden !== off) head.hidden = off; });
    if (VARY) document.documentElement.style.setProperty('--tracks-n', String(n));
    band.dataset.tracks = String(n);
    // One that is open stands for a track's place, and the places moved.
    if (menuFor) closeMenu(false);
    if (sheet) closeSheet(false);
    // A name typed a moment ago does too.
    typedNames.clear();
    return true;
  }
  // One track more or fewer (the desktop's looper: one undo step each; it refuses past either end, while recording and
  // while a song opens). The band's request and the removal's Undo are track-count.ts's: the request stands until the
  // engine answers its ticket, then the count says what happened. The track just added is armed (the record target and
  // what the keys play), so the lanes keep it in view (note-timeline.ts keepInView); a track removed says so, with Undo
  // (the song's undo: it comes back whole) while the removal is still the latest change.
  let trackAsk: TrackAsk = NO_ASK, removedAt: number | null = null;
  function settleTracks(): void {
    trackAsk = ticketed(trackAsk, looper.pending?.() || []);
    const r = settleTrackAsk(trackAsk, {count: shownCount, pending: looper.pending?.() || [], revision: looper.revision ?? 0});
    trackAsk = r.ask;
    const o = r.outcome;
    if (o.kind === 'added') {
      // The new lane may scroll the old selection out of view. Leave Delete
      // idle and let keyboard Paste follow the new record target.
      timeline.select(null);
      looper.arm(o.track);
    } else if (o.kind === 'removed') {
      // What was selected named places that moved (a track, its parts): nothing stays selected.
      timeline?.select(null);
      removedAt = o.revision;
      notifyToast((o.word || 'Track ' + (shownCount + 1)) + ' removed', {key: 'track-removed', ms: 6000,
        action: {label: 'Undo', run: () => { if (removalUndoable(removedAt, looper.revision ?? 0) && looper.canUndo) command('undo'); }}});
    } else if (removedAt != null && !removalUndoable(removedAt, looper.revision ?? 0)) { removedAt = null; dismissToast('track-removed'); }
    band.dataset.trackAsk = trackAsk.kind === 'none' ? '' : trackAsk.kind;
  }
  function passRuns() { return inPass(phaseOf(last)) || trackRecording(); }
  function canAddTrack() { return VARY && shownCount < ROOM && !passRuns(); }
  function addTrack(source?: number, content = true) {
    if (!canAddTrack() || !looper.addTrack || (source != null && !looper.duplicateTrack)) return;
    const action = source == null ? 'addTrack' : content ? 'duplicateTrack' : 'duplicateTrackEmpty';
    const next = askTrack(trackAsk, 'adding', shownCount, action); if (!next) return;
    trackAsk = next; closeMenu(false);
    if (source == null) looper.addTrack();
    else looper.duplicateTrack?.(source, content);
  }
  function removeTrack(t = shownCount - 1) {
    if (!VARY || shownCount <= 1 || t < 0 || t >= shownCount || passRuns() || !looper.removeTrack) return;
    // The removed track's name, as it was (the toast says it once the track has gone).
    const next = askTrack(trackAsk, 'removing', shownCount, word(t)); if (!next) return;
    if (renaming) renaming.input.blur();
    trackAsk = next; closeMenu(false); looper.removeTrack(t);
  }
  // ===== Naming a track in place: the name becomes a kit field over it. Return or a
  // click away keeps it, Esc puts it back; empty, or the track's own default, gives "Track N" back. While it has focus
  // the computer keys type (they play nothing and run no shortcut: an editable target, src/input/keys-target.ts and
  // rust-computer-keys.ts; and its keys go no further than the field).
  let renaming: {t: number; input: HTMLInputElement} | null = null;
  function startRename(t: number) {
    if (!VARY || !looper.renameTrack || t >= shownCount) return;
    if (renaming) { if (renaming.t === t) return; renaming.input.blur(); }
    const h = heads$[t], input = el('input', 'tracks-rename') as HTMLInputElement;
    input.type = 'text'; input.maxLength = TRACK_NAME_MAX * 2; input.spellcheck = false; input.autocomplete = 'off';
    input.value = word(t); input.placeholder = trackName(t);
    input.setAttribute('aria-label', 'Name of ' + word(t) + ' (Return keeps it, Escape puts it back)');
    h.name.after(input); h.head.dataset.renaming = '';
    renaming = {t, input};
    let done = false;
    const finish = (keep: boolean) => {
      if (done) return; done = true; renaming = null;
      const name = cleanTrackName(input.value, t), before = word(t);
      const hadFocus = document.activeElement === input;
      input.remove(); delete h.head.dataset.renaming;
      if (keep && (name ?? trackName(t)) !== before) {
        typedNames.set(t, {name, at: performance.now()});
        looper.renameTrack!(t, name);
      }
      render(last);
      if (hadFocus) h.name.focus({preventScroll: true});
    };
    // Its keys are the field's: none reaches the band, the shortcuts or the instrument.
    const own = (e: KeyboardEvent) => { e.stopPropagation(); };
    input.addEventListener('keydown', e => {
      own(e);
      if (e.key === 'Enter') { e.preventDefault(); finish(true); }
      else if (e.key === 'Escape') { e.preventDefault(); finish(false); }
    });
    input.addEventListener('keyup', own); input.addEventListener('keypress', own);
    input.addEventListener('blur', () => finish(true));
    input.addEventListener('pointerdown', e => e.stopPropagation());
    input.addEventListener('click', e => e.stopPropagation());
    input.focus({preventScroll: true}); input.select();
  }
  function showAddKey() {
    if (!addKey) return;
    const gone = shownCount >= ROOM;
    if (addKey.hidden !== gone) addKey.hidden = gone;
    const off = passRuns();
    if (addKey.disabled !== off) addKey.disabled = off;
    // The next track's pair from the deal (the colour it will wear once added).
    // A colored case has an ink of its own for this key, turned round where it would sink into a black band.
    const {tracks, case: worn, band} = NoteDeal.current, swap = worn && !band && NoteDeal.contrast(worn.add, NoteDeal.PANEL) < 3;
    const next = worn ? {bg: swap ? worn.addText : worn.add, fg: swap ? worn.add : worn.addText, name: 'add'} : tracks[Math.min(shownCount, tracks.length - 1)];
    if (next && addKey.style.getPropertyValue('--kit-ink') !== next.bg) { addKey.style.setProperty('--kit-ink', next.bg); addKey.style.setProperty('--kit-ink-pair', next.fg); addKey.dataset.ink = next.name; repaintAll(addKey); }
  }
  function render(s: BandState) {
    last = s;
    const countMoved = showTracks();
    settleTracks();
    const p = phaseOf(s), armed = s.armed || 0;
    // Identical instruments still have different destinations, even with Tracks closed.
    const number = shownCount > 1 && armed < shownCount ? armed + 1 : 0;
    if (number !== soundTrack) {
      soundTrack = number;
      display.set({soundTrack: keysOn.target === 'drums' ? 0 : number});
    }
    const soundButton = $('audio-toggle');
    if (soundButton) {
      const description = number ? 'Adjust the sound on ' + word(armed) : 'Choose an instrument and adjust its sound';
      if (soundButton.title !== description) soundButton.title = description;
    }
    if (sheet?.kind === 'recall' && inPass(p)) closeSheet(false);
    band.dataset.state = s.state; toggle.dataset.state = s.state;
    toggle.setAttribute('aria-label', 'Tracks' + (s.state === 'empty' ? '' : ' · ' + s.state));
    const tracks = s.tracks || [];
    heads$.forEach((hd, t) => {
      const {head, name, instrument, mute, solo, quantize} = hd;
      const info = tracks[t] || {layers: 0, muted: false}, [, value, label] = quantizeOf(t), soloed = looper.soloed(t), n = t + 1;
      // The track's name (its own, else "Track N"): the header and every label that says it.
      const said = word(t);
      if (hd.nameText.textContent !== said) hd.nameText.textContent = said;
      if (hd.said !== said) {
        hd.said = said; hd.context.label = 'Options · ' + said;
        name.title = 'Select ' + said + ' (the record target; Delete clears it)' + (VARY ? ' · double-click to rename' : '');
        mute.setAttribute('aria-label', 'Mute ' + said); mute.title = 'Mute ' + said;
        solo.setAttribute('aria-label', 'Solo ' + said); solo.title = 'Solo ' + said;
        hd.more.setAttribute('aria-label', said + ' options'); hd.more.title = said + ' options';
      }
      // An audio track's word is its input ("Mono 1", "3–4" for a stereo pair past the first); Arm stands where Quantize does.
      const input = audioUi?.isAudio(t) ? audioUi.inputWord(t) : null, sound = input ? input.short : instrumentName(t);
      if (hd.instrumentText.textContent !== sound) hd.instrumentText.textContent = sound;
      const tip = input ? input.label + ' · Choose audio input' : sound + (audioUi?.available() ? ' · Choose an instrument or record audio' : ' · Choose an instrument');
      if (instrument.title !== tip) instrument.title = tip;
      instrument.setAttribute('aria-haspopup', soundFields ? 'true' : input ? 'dialog' : 'menu');
      instrument.setAttribute('aria-label', input ? input.label : said + ' instrument: ' + sound);
      if (audioUi) { quantize.hidden = !!input; head.dataset.kind = input ? 'audio' : 'midi'; }
      name.setAttribute('aria-pressed', String(armed === t));
      // The audio track armed alongside the record target shows armed too: one pass records both.
      head.dataset.state = armed === t || s.withAudio === t ? (capturing(p) ? 'recording' : 'armed') : '';
      const muted = looper.muted(t); // as requested, until the engine answers (as solo)
      mute.setAttribute('aria-pressed', String(muted)); head.toggleAttribute('data-muted', muted);
      solo.setAttribute('aria-pressed', String(soloed)); head.toggleAttribute('data-soloed', soloed);
      quantize.dataset.on = String(label !== 'Off'); quantize.dataset.value = value; // the attributes redraw its cap
      const strength = strengthOf(t);
      quantize.setAttribute('aria-label', 'Quantize ' + said + ': ' + label.toLowerCase() + (label !== 'Off' && strength < 100 ? ', strength ' + strength + '%' : ''));
    });
    sheet?.sync?.();
    // The live region: the state in words, said once per change (a new take is one; a bar or a beat is not).
    // Written when the state's words change, so a message told in between (tell) stands until the next state.
    const track = targetWords(armed, s.withAudio), takeNow = inPass(p) ? liveTake() : 0, ofTake = takeNow ? ' · Take ' + takeNow : '';
    const words = s.message || (audioUi?.preparing() ? 'Opening the input…' : p === 'waiting' ? 'Waiting for your first note' : p === 'countIn' ? 'Count-in · ' + track
      : p === 'recording' ? 'Recording ' + track + ofTake
      : p === 'empty' ? 'Ready when you are' : p === 'overdubbing' ? 'Overdubbing ' + track + ofTake
      : (p === 'paused' ? 'Stopped' : 'Playing') + ' · ' + bars(s.beats));
    if (words !== stateWords) { stateWords = words; say(words); }
    if (timeline) { timeline.refresh(); if (countMoved) showView(); showTools(); syncDrums(); if (timeline.rollTrack != null) roll.refresh(); }
    showAddKey();
    if (looper) syncTransport();
    display.refreshIcons();
    // An undo or redo from the keys or the menu: the looper's word for it, where the eye is.
    if (s.message && performance.now() < echoUntil && looper.revision !== echoPast) { echoUntil = 0; line(s.message.replace(/\.$/, echoAfter), false); }
    voice();
  }

  looperHost.subscribe(render as (state: LooperState) => void);
  // A loop that could not be saved says so: the band's status and its toast, and, while the band is closed, the scene's
  // status line (scene-shell.js), in the same words. Every failure also reaches the storage error channel (the host).
  looperHost.onFailure(tell);

  setOpen(store.get(OPEN_KEY) === '1', false);
  if (audioUi) render(last);
  // A library instrument that arrives, changes name or leaves renames the words that show it.
  library?.onChange(() => { render(last); soundPage?.refresh(); if (menuFor?.kind === 'instrument' && menuFor.button) { const {t, kind, button, group} = menuFor; closeMenu(false); openBandMenu(t, kind, button, false, null, group); } });
  wake();
  // ● opening an input for a take: a pass the looper does not publish yet (desktop songs wait for it).
  // The menu bar's items (src/ui/menu-actions.ts): the keys' own rules, as the keydown handler above applies them.
  function transportCommand(name: 'playStop' | 'record' | 'toStart' | 'undo' | 'redo'): boolean {
    if (!open && ((name === 'undo' && !looper.canUndo) || (name === 'redo' && !looper.canRedo))) return false;
    if (soundPage?.isOpen() && (name === 'undo' || name === 'redo')) return false;
    command(name); return true;
  }
  // The menu bar's edits reach the band here, past the keydown handler. What one would do now (null: nothing).
  function editNow(name: EditName): (() => void) | null {
    if (!open || soundPage?.isOpen()) return null;
    if (volume?.isOpen()) return name === 'delete' && volume.canDelete() ? () => volume.deletePoint() : null;
    if (timeline.can(name)) return () => command(name);
    if (name === 'paste' && !passRuns() && timeline.refusal(name)) return () => command(name);
    // A selected audio track: Delete clears its parts, as it clears a MIDI track's notes (the ⌫ key's rule).
    const sel = audioUi && name === 'delete' ? timeline.selection() : null;
    return sel?.kind === 'track' && audioUi!.isAudio(sel.track) && last.tracks?.[sel.track]?.layers ? () => clearTrack(sel.track!) : null;
  }
  const edits: EditTarget = {can: name => !!editNow(name), run: name => { const act = editNow(name); act?.(); return !!act; }};
  return {display, timeline, preparing: () => !!audioUi?.preparing(), setDrumLane, transport: transportCommand, edits, say: voiceSay,
    isOpen: () => open, toggle: () => setOpen(!open), importAudio, section: editSection, toggleLoop: () => $('display-loop')?.click()};
}
