/* NOTE's one module entry (index.html's only module tag) and its composition root: what the page is made of, in the
   order it is made.

   1. The imports evaluate the modules in the order their own tags once ran (a module evaluates once, the
      first time the graph reaches it). The ones above main.js run code as they evaluate (the audio engine and its voices,
      the boot scenes, the Display's deal, …), so their order is kept; tests/typescript-build.mjs checks it.
   2. main.js builds the instrument as it evaluates (src/core/main.ts) and exports its API and parts.
   3. The interface below is made from the factories imported after main.js (they evaluate nothing), in the order their
      modules run, each handed what it uses. A surface that needs one made after it reaches it only from events,
      through the forward links declared first.
   4. The interface hands the instrument what its own events reach (connectInterface), and under ?test the page
      publishes the test facade, window.__vizi (src/core/test-facade.ts).

   Before this entry, three classic <head> scripts (src/core/case.js: the case's color; src/core/startup.js: recovery; src/core/scene-catalog.js:
   window.NoteScenes, which index.html's inline loading line reads during parse).
   src/globals.d.ts lists the globals that remain. */

// The audio engine and its voices, the clock, the click.
import './audio/audio-instruments.js';
import './audio/audio-suite.js';
import './audio/rhodes-voice.js';
import {NoteTransport} from './audio/audio-transport.js';
import './audio/audio-engine.js';
import './audio/metronome.js';
// The scenes the table creates at boot (Prism, the Dance Floor's walk renderer). Startup recovery counts their errors as the app's, as it
// did their tags' (startup.ts BOOT_SCENES).
import '../scenes/prism/prism-scene.js';
import '../scenes/walk/skate-scene.js';
// The musical expression, the looper, the Display's deal and faces.
import './input/note-expression.js';
import {FOLDER_CHANNEL} from './input/video-folder.js';
import './record/note-looper.js';
import {NoteDeal} from './ui/note-deal.js';
import {BLACK_CASING} from './ui/cases.js';
// The messages (src/ui/notify.ts): the desktop bridge below imports them, so they evaluate here, ahead of it.
import {toast as notifyToast, alert as notifyAlert, notice, dismiss as dismissToast, messages} from './ui/notify.js';
// The desktop bridge and what its host can do (src/desktop/capabilities.ts): the timeline reads the host's capabilities,
// so both evaluate here, ahead of it (and of the Sound panel, which imports them too).
import {desktop, onMenu, subscribe as onDesktopState, subscribeEvents as onDesktopEvents, snapshot as desktopSnapshot, webExportMidi, webSongFileBridge, desktopSend, desktopLog, desktopEnsure, desktopEditMenu, desktopCanPlay, fail as desktopFail} from './desktop/client.js';
import {createPicturePressureFeed} from './core/picture-pressure.js';
import {applyDesktopCapabilities, desktopCapabilities} from './desktop/capabilities.js';
// The desktop app's page: the frame's own margins (styles/instrument-tokens.css, note-desktop).
if (desktop && typeof document !== 'undefined') document.body?.classList.add('note-desktop');
import './ui/note-timeline.js';
import './ui/note-display.js';
// Takes, the library and the exports.
import './record/note-take.js';
import './record/note-wav.js';
import {NoteLibrary} from './record/note-library.js';
import './record/note-zip.js';
import './record/note-session.js';
import './record/note-share.js';
import './record/note-export.js';
import './record/note-library-batch.js';
// The scene notice, the first-visit tour, the render-scale governor and the scene host.
import './ui/scene-notice.js';
import './ui/welcome-scenes.js';
import './core/scene-quality.js';
import './core/scene-registry.js';
// The Play panel's view (src/ui/panels/play-panel.ts): built here, before the instrument, with the ids its modules read
// and write (the tempo, the click, the key); parked until the panel shows it.
import {installChords} from './ui/chords.js';
import {connectPlay} from './ui/panels/play-panel.js';
import {keyChords, chordsPreview} from './core/music.js';
// The foot screens' live data (src/ui/panels/foot-live.ts): the Sound panel imports it, so it evaluates here, ahead of it.
import {connectFootLive} from './ui/panels/foot-live.js';
// The Sound panel's view (src/ui/panels/sound-panel.ts): the same, with the ids of the instrument, its knobs, its pad and
// Mute.
import {connectControllers} from './desktop/controllers.js';
import {soundPanelGetApp} from './ui/panels/sound-panel.js';
import {setGetApp} from './ui/get-app.js';
import {appDoor, connectWebSave, connectWebSongFiles, exportDoor, exportMidiOnWeb, type ExportKind} from './ui/web-save.js';
// The website's Audio & MIDI view (src/ui/panels/audio-midi-panel.ts): the same, with the ids of the browser's input,
// output and MIDI keyboard (the keyboard attaches as the instrument starts). None on the desktop.
import './ui/panels/audio-midi-panel.js';
import {exportOpenSong, connectExportVoice, openSongName} from './desktop/export.js';
import {openVideoOptions, sceneMiddle} from './ui/video-options.js';
import {connectOutputChoice} from './desktop/output-choice.js';
// The store (main.js's first import evaluates it): the click's published state, which a popped-out Play shows.
import {NoteStore} from './core/store.js';
import {connectInputChoice} from './desktop/input-choice.js';
// The instrument: builds and boots everything above (src/core/main.ts).
import {instrument, parts, testReadings, connectInterface,platform, soundPanels} from './core/main.js';
// The interface's factories, in the order the surfaces are made.
import {createNoteUI} from './ui/note-ui.js';
import {createRecordMenu} from './ui/design-system.js';
import {createTransport} from './ui/transport-ui.js';
import {connectMixer, serveMixer} from './ui/panels/mixer-panel.js';
import {serveControls} from './ui/panels/controls-bridge.js';
import {serveBridge} from './ui/panel-bridge.js';
import {createSceneShell} from './ui/scene-shell.js';
import {createSidePanelHost, type SidePanelHost} from './ui/side-panel.js';
import {registerDrumsPanel} from './ui/drums-panel.js';
import {PANELS, panelEntries} from './ui/panel-registry.js';
import {connectDoors} from './ui/panel-doors.js';
import {connectMenuActions, type MenuActions} from './ui/menu-actions.js';
import {connectClipboard, watchEdits, inText} from './ui/edit-menu.js';
import {connectHome} from './ui/home/home.js';
import {connectUpdateNotice} from './ui/update-notice.js';
import {settingsBridge} from './desktop/settings.js';
import {replayGuide} from './ui/guide-replay.js';
import {connectSongViews} from './desktop/songs.js';
import {openSongFile, connectSongFiles, type SongFiles} from './desktop/song-files.js';
import {connectInstrumentFiles, importInstrumentFile} from './desktop/instrument-files.js';
import {importKit, importChain} from './desktop/library-files.js';
import {connectSongScene} from './desktop/song-scene.js';
import {createDrumLane} from './ui/drum-lane.js';
import {installFrameMotion} from './ui/frame-motion.js';
import {panelWindows, paintPanelWindows} from './desktop/panels.js';
import {startIntro} from './ui/note-intro.js';
import {connectGuide} from './ui/first-run-guide.js';
import type {DrumClient} from './drums/drum-client.js';
import {createNavigation} from './ui/release-ui.js';
import {connectUnheard} from './ui/unheard-notice.js';
import {connectDropoutNotice} from './ui/dropout-notice.js';
import {connectProblems} from './ui/problems.js';
import {connectMessageStrip} from './ui/message-strip.js';
import {receiveMessages} from './ui/message-relay.js';
import {keysTarget} from './input/keys-target.js';
import {connectWebAbout, soundStartHint} from './ui/web-about.js';
// The test facade (?test only).
import {createTestFacade} from './core/test-facade.js';
import type {NoteMenus} from './core/instrument.js';
import type {NoteShellApi} from './ui/scene-shell.js';

// ===== The interface, wired to the instrument.
// Forward links: the split view and the scene shell are made after surfaces that call them; those calls come from
// events, never while a surface is being made.
let shell: NoteShellApi | null = null;
// The recordings (the website's Recordings panel; the desktop keeps songs instead): the record menu's View recordings and
// a take just saved open it.
const menus: NoteMenus | null = desktop ? null : {showRecordings: () => { sidePanel.show('recordings'); }};
// Audio & MIDI: the connected input and the take player's output. The "Input on" indicator opens the website's Audio &
// MIDI panel; the desktop's are Settings → Audio.
const devices = platform.devices({instrument, openDevices: () => { if (desktop) sidePanel.show('settings', {page: 'audio'}); else sidePanel.show('audio-midi'); }});
// The interface vocabulary (lights, roving focus, layers, selection, search); its layers are the instrument's.
const ui = createNoteUI({window, document, MutationObserver, ResizeObserver, requestAnimationFrame, cancelAnimationFrame, setTimeout, layers: () => parts.layers});
// The rail's click and the record menu.
const recordMenu = createRecordMenu({instrument, layers: parts.layers, showRecordings: () => { menus?.showRecordings(); }});
// File → Export audio… and Export MIDI… (the menu bar, src-tauri/src/menu.rs) and the same two in the Tracks band's Song
// Menu: the open song, through the Export window (its own window: src/ui/export-window.ts); a refusal before the save sheet in the
// one voice.
const songsOnDesktop = platform.songs();
// The one voice (the band's line while it is open, else the scene's): transport-ui.ts voiceSay.
const voice = (text: string, hold?: boolean, alerting?: boolean) => { if (transport) transport.say(text, hold, alerting); else if (alerting) void notifyAlert(text); else shell?.say(text, hold ? 600000 : 5000, false, undefined, 'toast'); };
const webSongFiles = desktop && !desktopCapabilities.desktopApp && desktopCapabilities.songFiles
  ? connectWebSongFiles(document, webSongFileBridge, (text, failed) => voice(text, false, failed)) : null;
const exportMidiWeb = desktop && !desktopCapabilities.desktopApp && desktopCapabilities.exportMidi
  ? () => { void exportMidiOnWeb({document, name: 'Song', make: webExportMidi, say: (text, failed) => voice(text, false, failed)}); } : null;
const exportOpen = exportDoor(desktopCapabilities, songsOnDesktop ? (kind: ExportKind) => {
  // A video: its options step first (src/ui/video-options.ts), over the scene.
  if (kind === 'video') { openVideoOptions(sceneMiddle(), {name: openSongName(songsOnDesktop), say: text => voice(text, false, true), keyboard: true}); return; }
  void exportOpenSong(kind, songsOnDesktop, text => voice(text, false, true));
} : null, exportMidiWeb);
// Song files (src/desktop/song-files.ts): connected once the transport is (its Song Menu saves one).
let songFiles: SongFiles | null = null;
// The Tracks band, the Display and the transport's caps.
const transport = createTransport({instrument, looperHost: parts.looperHost, ui, recordMenu, recordTracks:platform.recordTracks, audioTracks: platform.audioTracks(), soundFields: platform.soundFields(), library: platform.instrumentLibrary(), sayOnScene: (text, ms, quiet, priority) => { shell?.say(text, ms, quiet, priority, 'toast'); },
  holdOnScene: text => { if (text == null) shell?.release('transport'); else shell?.hold('transport', text); }, exportSong: exportOpen,
  openSongFile: webSongFiles?.open,
  saveSongFile: webSongFiles?.save ?? appDoor(desktopCapabilities.songFiles, songsOnDesktop && desktopCapabilities.songFiles ? () => { void songFiles?.save(); } : null),
  // ⋯ → Shortcuts opens Help's Keyboard shortcuts (the app and the web host); a page with no host keeps the band's own sheet.
  openShortcuts: desktop ? () => { sidePanel.show('help', {page: 'shortcuts'}); } : null});
// Songs stay put while ● opens an input for a take (as during the pass itself).
if (transport && songsOnDesktop) {
  songsOnDesktop.holdWhile(() => transport.preparing());
  connectSongViews(songsOnDesktop, transport.timeline);
}
if (songsOnDesktop && desktopCapabilities.songFiles) songFiles = connectSongFiles({songs: songsOnDesktop, say: (text, alert) => voice(text, false, alert)});
// Instrument files (src/desktop/instrument-files.ts): the ones from Finder join the library as they come.
if (songsOnDesktop && desktopCapabilities.songFiles) connectInstrumentFiles();
// Play's instrument half: Tap, the tempo window's direct entry, and its figure's sounding notes and beat.
connectPlay(instrument, NoteTransport.TEMPO, document, parts.bus);
// Chords (src/ui/chords.ts): the plate beside the keys (shown and hidden with them: body.kb-min, core/main.ts), Chords
// mode's names on the keys, the chord in the Display; the engine plays them (rust/src/chords.rs). Kept with the play
// settings.
if (desktop) installChords({settings: () => soundPanels.host.settings() as unknown as Record<string, unknown>, save: () => { soundPanels.host.save(); },
  tempo: () => instrument.tempo, send: message => { desktopEnsure(); void desktopSend(message).catch(desktopFail); },
  events: fn => { onDesktopEvents(s => { if (s.events.length) fn(s.events); }); }, onKey: fn => { soundPanels.controls.onRender(fn); },
  keysShown: () => !document.body.classList.contains('kb-min'),
  onKeys: fn => { new MutationObserver(fn).observe(document.body, {attributes: true, attributeFilter: ['class']}); },
  keyChords, preview: chordsPreview, display: transport ? transport.display : null, openPage: () => { sidePanel.show('chords'); }});
// The scene's readout and status line, the Display's visual door, stepping scenes and looks; the Visual panel's source.
shell = createSceneShell({instrument});
if (desktop && desktopCapabilities.desktopApp && transport) connectControllers(instrument, soundPanels.host, parts.looper, transport, voice);
// The split view: the side panel on the left, the scene on the right, or panels in windows of their own (desktop); the
// drum machine has its cap on the rail after Tracks; Play is on the website too. The doors (panel-doors.ts) own every
// door's state and the Display's open part.
// The opening's travel (the side panel, Tracks, Hide keys): the scene canvases are held while it moves (frame-motion.ts).
(window as Window & {__frameMotion?: unknown}).__frameMotion = installFrameMotion(document, window);
const sidePanel: SidePanelHost = createSidePanelHost({document, window, windows: desktop && desktopCapabilities.popOut ? panelWindows() : null});
// The panel windows' title bars wear the panels' ground (Settings → Look).
if (desktop && desktopCapabilities.popOut) {
  const paint = () => { const {panel} = NoteDeal.current; paintPanelWindows(panel?.casing ?? BLACK_CASING, !!panel); };
  paint(); NoteDeal.subscribe(paint);
}
const doors = connectDoors({host: sidePanel, display: transport ? transport.display : null});
// The Mixer's strips (src/ui/panels/mixer-panel.ts), made before the panels register (a stored docked Mixer mounts then).
connectMixer({instrument, looperHost: parts.looperHost, host: sidePanel});
// The Mixer popped out into its own window shows and moves these strips (panel-bridge.ts).
if (desktop && desktopCapabilities.popOut) serveMixer({instrument, looperHost: parts.looperHost});
// Sound and Play popped out into their own windows show and set these controls (controls-bridge.ts): the host the docked
// panels run on, served.
if (desktop && desktopCapabilities.popOut) serveControls({...soundPanels, tempo: () => instrument.tempo, range: NoteTransport.TEMPO, clickOn: () => !!NoteStore.get().session.metronomeOn,
  clickVolume: () => instrument.metronomeVolume, setClickVolume: percent => { instrument.metronomeVolume = percent; },
  setTempo: bpm => instrument.setTempo(bpm), clickBeat: () => instrument.clickBeat, bus: parts.bus,
  floating: () => sidePanel.shows('sound') === 'floating' || sidePanel.shows('play') === 'floating',
  open: (id, page) => { sidePanel.show(id as Parameters<SidePanelHost['show']>[0], page ? {page} : undefined); }});
// The Visual panel popped out into its own window shows and chooses the scenes, looks and subjects of this one (its
// bridge, panel-bridge.ts): the scene shell runs every choice, so the scene here follows at once.
if (desktop && desktopCapabilities.popOut && shell) {
  const visual = shell.visual;
  const bridge = serveBridge('visual', {state: () => visual.state(), actions: {choose: (id: string) => visual.choose(id), look: (id: string) => visual.look(id), subject: (value: string) => visual.subject(value),
    favorite: (id: string, on: boolean) => visual.favorite(id, on), camera: (device: string | null) => visual.camera(device), road: (id: string) => visual.road(id),
    shuffleCameras: (on: boolean) => visual.shuffleCameras(on),
    folder: () => visual.folder(), stepFolder: (direction: number) => visual.stepFolder(direction),
    mirror: (on: boolean) => visual.mirror(on)}});
  visual.subscribe(() => bridge.changed());
  // File handles travel by structured clone, never via the persistent panel bridge.
  if (typeof BroadcastChannel === 'function') {
    const folders = new BroadcastChannel(FOLDER_CHANNEL);
    folders.onmessage = ({data}) => {
      if (data?.scene === visual.state()?.scene && Array.isArray(data.files)) visual.folder(data.files);
    };
    window.addEventListener('pagehide', () => folders.close(), {once: true});
  }
  // The scene travels with the song (src/desktop/song-scene.ts): reported as it changes, shown when a song opens with its own.
  connectSongScene(visual);
}
// The live data the Library's, Settings' and Sound's foot screens draw (src/ui/panels/foot-live.ts).
connectFootLive({instrument, looper: () => parts.looperHost?.looper || null, bus: parts.bus});
// Every panel of the table but the drums (registered with its rail cap below): the desktop has all but the website's
// own (Recordings, Audio & MIDI), the website all but the desktop's.
const panelParts = {document, desktop: !!desktop, visual: shell?.visual ?? null, open: (id: string, page?: string) => { sidePanel.show(id as Parameters<SidePanelHost['show']>[0], page ? {page} : undefined); }, takes: {view: parts.takesView, batch: parts.takes,
  storage: {status: () => NoteLibrary.storageStatus(), protect: () => NoteLibrary.protect()}}};
// A host without a capability has no panel for it (desktopCapabilities: the web host's page).
const panelNeeds: Record<string, boolean> = {settings: desktopCapabilities.audioSettings, library: desktopCapabilities.files, mixer: desktopCapabilities.mixer,
  chords: !!desktop && desktopCapabilities.chords && desktopCapabilities.tracks};
for (const entry of panelEntries()) if (entry.id !== 'drums' && panelNeeds[entry.id] !== false && !(desktop ? 'webOnly' in entry && entry.webOnly : entry.desktopOnly)) sidePanel.register(entry.make(panelParts));
// Play's doors: the rail's word and the Display's tempo (the tempo part prints open while it is).
for (const id of ['play-toggle', 'hud']) {
  const button = document.getElementById(id);
  if (button) doors.add({button, panel: 'play', part: id === 'hud' ? 'tempo' : undefined});
}
// The Chords panel's door: the plate's Edit key (src/ui/chords.ts).
{ const button = document.getElementById('chords-edit'); if (button && sidePanel.has('chords')) doors.add({button, panel: 'chords'}); }
// Sound's door: the rail's Sound, which the Display lays over its sound part (the part prints open while Sound is docked).
{ const button = document.getElementById('audio-toggle'); if (button) doors.add({button, panel: 'sound', part: 'sound'}); }
// The Visual panel's door: the Display's visual part (#scene-browse, laid over it), which prints open while it is docked.
{ const button = document.getElementById('scene-browse'); if (button) doors.add({button, panel: 'visual', part: 'scene'}); }
// The Mixer's door: the rail's Mixer (its cap lights while the Mixer is docked).
{ const button = document.getElementById('mixer-toggle'); if (button) doors.add({button, panel: 'mixer'}); }
// The rail's Library: the songs on the desktop (src/ui/panels/library-panel.ts), the takes on the website
// (src/ui/panels/recordings-panel.ts).
{ const button = document.getElementById('library-toggle'); if (button) doors.add({button, panel: songsOnDesktop ? 'library' : 'recordings'}); }
let drumClient: DrumClient | null = null;
if (desktop) {
  // This window's deal, for a panel popped out of it to wear (panel-app.ts pins it): one set of inks across windows.
  NoteDeal.share();
  // An export's progress and how it ended are the Export window's (its own window, opened once the file is chosen; the
  // main window never changes for it); the voice carries the export only while that window is closed.
  if (songsOnDesktop) connectExportVoice(voice);
  if (desktopCapabilities.drumKits) {
    const drums = registerDrumsPanel({document, host: sidePanel, panel: parts => PANELS.drums.make({document, ...parts}), sound: () => instrument.readout.sound});
    doors.add({button: drums.button, panel: 'drums', icon: 'drums'});
    drumClient = drums.client;
    // The Tracks band's Drums lane: the song's drum patterns bar by bar under the tracks; a click opens the panel there.
    transport?.setDrumLane(createDrumLane({client: drums.client, length: () => parts.looperHost.looper.length || 0, open: target => drums.show(target)}));
  }
  // Home (src/ui/home/home.ts): songs, help, settings and the assistant on a plate over the scene; its keys run the menu
  // bar's own actions and the Library's open, so each does exactly what its other door does.
  let menuActions: MenuActions | null = null;
  const run = (action: string) => () => { menuActions?.run(action); };
  const home = !desktopCapabilities.home ? null : connectHome({document, window, songs: songsOnDesktop, bus: parts.bus, titleStrip: desktopCapabilities.titleStrip, layer: ui.layer,
    actions: {newSong: run('new-song'), songFile: desktopCapabilities.songFiles ? () => { openSongFile(); } : null, guide: replayGuide,
      help: run('help'), settings: run('settings'), assistant: () => { sidePanel.show('settings', {page: 'assistant'}); }},
    openSong: id => { void songsOnDesktop?.open(id).catch(error => voice(String((error as Error)?.message ?? error).replace(/^Error: /, ''), false, true)); },
    library: () => { sidePanel.show('library'); }});
  // The messages' part of the title strip, and every window's messages in this one's list (src/core/messages.ts). A
  // problem goes to the app's log too, once, without a name.
  connectMessageStrip(document); receiveMessages();
  messages.onLog((level, words) => desktopLog(level + ': ' + words));
  // The update notice (src/ui/update-notice.ts): in the title strip, before the Home key, when a newer NOTE is out. Only
  // the app has the native side that says whether this is a release build; only a release build ever checks.
  { const settings = desktopCapabilities.desktopApp ? settingsBridge() : null;
    if (settings) connectUpdateNotice({document, window, about: () => settings.about(), auto: !new URLSearchParams(location.search).has('test')}); }
  // The menu bar's items (src-tauri/src/menu.rs), each the same function its control or key runs (src/ui/menu-actions.ts).
  menuActions = connectMenuActions({document, window, host: sidePanel, transport, instrument, songs: songsOnDesktop, home, exportSong: exportOpen,
    songFiles: songFiles && {open: () => { void songFiles?.open(); }, save: () => { void songFiles?.save(); }, importMidi: () => { void songFiles?.importMidi(); },
      importInstrument: () => { void importInstrumentFile('choose'); }, importKit: () => { void importKit(); }, importChain: () => { void importChain(); }},
    say: (text, alerting) => voice(text, false, alerting), onMenu});
  // The Edit menu follows what has the focus. A side panel keeps the clipboard keys to itself, so its items too.
  connectClipboard(document, () => sidePanel.edits() ?? (document.activeElement?.closest('#side-panel,[role=menu],[role=dialog],dialog') ? null : transport?.edits ?? null));
  watchEdits({document, send: desktopEditMenu, follow: fn => { onDesktopState(fn); onMenu(fn); }, now: () => {
    if (inText(document)) return {duplicate: false, split: false, delete: true};
    const at = sidePanel.edits() ?? transport?.edits;
    return {duplicate: !!at?.can('duplicate'), split: !!transport?.edits.can('split'), delete: !!at?.can('delete')};
  }});
  // Saved preferences that went back to their defaults as they were read (rust/native-window persistence.rs
  // read_preferences): said once, in the one voice.
  // A failure to read them: an alert.
  { const said = new Set<string>(); onDesktopState(state => { const n = state.storage?.notice; if (n && !said.has(n)) { said.add(n); voice(n, false, true); } }); }
  // What goes wrong by itself: saving, the output, a controller, a song's missing sounds, the backup (src/ui/problems.ts).
  if (desktopCapabilities.desktopApp) connectProblems(onDesktopState, window);
  // The output came back by itself: news. (On the website, a loss is an alert.)
  { let said: string | null = null; onDesktopState(state => { const n = state.output?.notice ?? null; if (n !== said) { said = n; const lost = !!state.output?.error; if (n && !(lost && desktopCapabilities.desktopApp)) voice(n, false, lost); } }); }
  // The picture gives way to the sound (src/core/picture-pressure.ts): the host's audio pressure (the web worklet's
  // relief; the desktop's overrun and late-note counts once the engine publishes them) and a take that records reach the
  // picture governor on every events poll; it reports only changes.
  { const feed = createPicturePressureFeed(); onDesktopEvents(state => feed.accept(state, performance.now())); }
  // The output chosen last is chosen again on start (note.output-device.v1).
  if (desktopCapabilities.audioSettings) {
    connectOutputChoice();
    connectInputChoice();
  }
}
// The armed track cannot be heard: the Display, the Mixer key and, once played into, a line (src/ui/unheard-notice.ts).
if (desktop && transport) connectUnheard({document, window, bus: parts.bus, instrument, looperHost: parts.looperHost, display: transport.display,
  keys: keysTarget(), panels: sidePanel, snapshot: () => desktopSnapshot, subscribe: onDesktopState, canPlay: desktopCanPlay});
// Sound that breaks up, and a take with a gap (src/ui/dropout-notice.ts).
if (desktop) connectDropoutNotice(onDesktopEvents);
// A recording dropped on the window (desktop): one quiet line on the scene while it is captured, then the result. The
// new instrument is selected (main.ts) and plays at once; nothing opens over the scene.
// The capture's lines (src/desktop/make.ts): carried while its window is closed as a keyed toast that stays; how it
// ended and a hint as a toast; a refusal (no recording, still capturing) as an alert (notify.ts).
platform.instrumentCapture()?.onLine((line, working, kind) => { if (working) notifyToast(line, {key: 'capture', hold: true}); else { dismissToast('capture'); notice(kind, line); } });
// The first-run guide (src/ui/first-run-guide.ts): a first launch's four steps, learned by doing; Help runs it again.
connectGuide({document, window, desktop: !!desktop, bus: parts.bus, sidePanel, looperHost: parts.looperHost, drums: drumClient});
// The loading cover lifts once the opening scene has presented.
startIntro();
// Focus rings, the take player's layer, key activation and tempo controls.
const player = createNavigation({instrument, parts});
if (!desktopCapabilities.desktopApp) {
  // Only the website adds a button over the mark painted by the Display.
  const rail = document.getElementById('instrument-rail');
  // Its Help key opens the Help panel, as Home's does in the app (the web has no Home or menu bar).
  const about = rail ? connectWebAbout({document, window, bus: parts.bus, rail, help: sidePanel.has('help') ? () => { sidePanel.show('help', {page: 'playing'}); } : null}) : null;
  if (about) {
    // The rail's Download key, at its right where the Mixer's (which the web lacks) would be, before the keys': a
    // Display cap with the download glyph, opening the same plate (its Get the app key). Sound's Builder folder carries
    // a Download key that opens it too (sound-panel.ts).
    const keys = document.getElementById('corner-br');
    if (rail && keys) {
      const get = document.createElement('button');
      get.type = 'button'; get.id = 'web-download'; get.textContent = 'Download';
      get.setAttribute('aria-label', 'Download the app'); get.title = 'Download the app';
      get.setAttribute('aria-haspopup', 'dialog'); get.setAttribute('aria-controls', 'web-about');
      get.addEventListener('click', () => about.open());
      rail.insertBefore(get, keys);
      transport?.display.icon(get, 'download');
    }
    soundPanelGetApp(() => about.open());
    setGetApp(() => about.open());
  }
  connectWebSave({document, window, caps: desktopCapabilities, subscribe: onDesktopState, read: () => desktopSnapshot, files: webSongFiles, exportMidi: exportMidiWeb});
  soundStartHint({document, read: () => desktopSnapshot, subscribe: onDesktopEvents});
}

// ===== What the instrument's own events reach (Esc, the take view after a take, the take player, its output).
connectInterface({menus, player, output: devices.output});
applyDesktopCapabilities();

// ===== ?test: the test facade (docs/testing.md). Never otherwise.
if (new URLSearchParams(location.search).has('test')) {
  window.__vizi = createTestFacade(instrument, testReadings, parts,
    {shell, menus, timeline: transport ? transport.timeline : null, display: transport ? transport.display : null, sidePanel});
}
