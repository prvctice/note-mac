/* The floating panel window's entry (panel.html?desktop=1&panel=<id>): one side panel popped out of the main window
   (src/ui/side-panel.ts), in its casing with "Put back". No scene, no rail, no piano of its own. The keys play what the
   "Keys play" switch says (src/input/keys-target.ts; the same value as the main window's, through the shared store):
   the drums through this window's pads, or the instrument, whose keys are sent to the main window, which plays them
   (note.panel-keys.v1). ⌘K flips it here too. It talks to the native side as the main window does (src/desktop/client.ts polls
   the same events, state and meters; src-tauri/src/delivery.rs serves each window its own copy of the events), and the
   main window's host stays the one owner of where the panel shows.

   The transport's keys work here as in the main window, and are run there (it owns the transport): Space plays or stops,
   ⌘R records (never the webview's reload), sent through the shared storage (note.panel-transport.v1, transport-ui.ts
   hears it; src/ui/transport-ask.ts, as the drum panel's own Play asks). ⌘Z is the panel's own (the engine's undo).

   The Export window (panel=export: src/ui/export-window.ts) is no panel: a small window the main window opens over
   itself for an export's progress and how it ended. It boots its own page here and nothing else (no keys of the
   instrument, no transport keys: a progress window). The instrument window (panel=instrument: src/ui/instrument-window.ts)
   is the second such window: making an instrument from a recording. Settings → Skills opens two more: a skill's own
   window (panel=skill: src/ui/skill-window.ts) and Ask your assistant… (panel=skill-add: src/ui/skill-add-window.ts).

   Colour: the main window's deal (note.panel-deal.v1, written by src/app.ts), pinned before anything paints, so the kit's
   inks (src/ui/kit.ts dealKit) match the window it came from. */
import {controllerShortcuts} from './desktop/controller-map.js';
import {onPanelMenu, snapshot, subscribe, desktopSend, desktopEditMenu} from './desktop/client.js';
import {connectClipboard, watchEdits, inText, type EditName} from './ui/edit-menu.js';
import {connectWindowFootLive} from './ui/panels/foot-live.js';
import {remoteMixer} from './ui/panels/mixer-panel.js';
import {remoteControls} from './ui/panels/controls-bridge.js';
import {remoteChords} from './ui/chords.js';
import {bridgeClient} from './ui/panel-bridge.js';
import {panelWindows, paintPanelWindows} from './desktop/panels.js';
import {createFloatingPanelHost} from './ui/side-panel.js';
import {panelEntries} from './ui/panel-registry.js';
import {NoteStorage} from './core/storage.js';
import {defaultDrumClient} from './drums/desktop-drum-client.js';
import {createDrumPads} from './drums/drum-pads.js';
import {keysTarget, installKeysRouter, createKeyForwarder} from './input/keys-target.js';
import {askTransport} from './ui/transport-ask.js';
import {NoteDeal} from './ui/note-deal.js';
import {BLACK_CASING} from './ui/cases.js';
import {relayMessages} from './ui/message-relay.js';
import {mountExportWindow} from './ui/export-window.js';
import {mountInstrumentWindow} from './ui/instrument-window.js';
import {mountSkillWindow} from './ui/skill-window.js';
import {mountSkillAddWindow} from './ui/skill-add-window.js';

// The main window's deal, before anything paints: this window wears its inks rather than dealing its own.
NoteDeal.pin(NoteStorage.read('panelDeal'));
NoteDeal.subscribe(deal => paintPanelWindows(deal.panel?.casing ?? BLACK_CASING, !!deal.panel));

// No scene here: the selection dots take the main window's scene accent, and follow it when the scene changes.
const ACCENT = /^#[0-9a-f]{6}$/i;
const accent = (value: string | null): void => { if (value && ACCENT.test(value)) document.documentElement.style.setProperty('--scene-accent', value); };
accent(NoteStorage.readText('sceneAccent'));
window.addEventListener('storage', e => { if (e.key === NoteStorage.keys.sceneAccent.key) accent(e.newValue); });

// What is told here is kept in the main window's list too.
relayMessages();

const id = new URLSearchParams(location.search).get('panel') || '';
if (id === 'export') mountExportWindow(document);
else if (id === 'instrument') mountInstrumentWindow(document);
else if (id === 'skill') mountSkillWindow(document);
else if (id === 'skill-add') mountSkillAddWindow(document);
else bootPanel();

/** A side panel popped out of the main window, with the instrument's and the transport's keys. */
function bootPanel(): void {
  if (id === 'sound' || id === 'mixer') {
    const controllers = bridgeClient('controllers');
    controllerShortcuts(target => controllers.ask('learn', target, 'absolute'));
  }
  const windows = panelWindows();
  // What the keys play here: the pads, or the main window's instrument (its keys sent there, released when this window
  // loses focus or goes).
  const keys = keysTarget(), pads = createDrumPads(defaultDrumClient);
  const forward = createKeyForwarder(message => { NoteStorage.write('panelKeys', message); });
  installKeysRouter(document, {target: keys, drums: () => pads, instrument: forward});
  window.addEventListener('pagehide', () => { forward.reset?.(); });
  if (windows && id) {
    // The panel's screens (the output meter, the MIDI keys) read the native side here: no instrument in this window.
    connectWindowFootLive({snapshot: () => snapshot, subscribe, send: desktopSend});
    // The Mixer's strips are the main window's: built here over its bridge (panel-bridge.ts).
    if (id === 'mixer') remoteMixer({snapshot: () => snapshot, send: desktopSend});
    // Sound's and Play's controls are the main window's: their controller runs here over its bridges (controls-bridge.ts).
    if (id === 'sound' || id === 'play') remoteControls(document);
    if (id === 'play' || id === 'chords') remoteChords();
    const host = createFloatingPanelHost({document, panel: id, windows});
    // Every panel this window can hold (one table, src/ui/panel-registry.ts); the host mounts the one its address names.
    const entry = panelEntries().find(e => e.id === id);
    // A door to another panel (Sound's Set up…: Settings at Assistant) is the main window's to open.
    const doors = bridgeClient('sound'), open = (panel: string, page?: string) => { doors.ask('open', panel, page ?? null); };
    if (entry) host.register(entry.make({document, pads, keys, desktop: true, open}));
    // The Edit menu while this window is in front (src-tauri/src/menu.rs, not in a text field): the drum panel's own undo
    // (its client's, the engine's) and its edits on the steps; anything else goes on to the main window
    // (src/desktop/client.ts).
    const EDITS: Record<string, EditName> = {'select-all': 'selectAll', duplicate: 'duplicate', delete: 'delete'};
    let follow: (() => void) | null = null;
    onPanelMenu(action => {
      const edits = host.edits(); follow?.();
      if (edits && EDITS[action]) { edits.run(EDITS[action]); return true; }
      if (id !== 'drums' || (action !== 'undo' && action !== 'redo')) return false;
      const drums = defaultDrumClient(); if (action === 'undo') drums.undo(); else drums.redo();
      return true;
    });
    connectClipboard(document, () => host.edits());
    watchEdits({document, send: desktopEditMenu, follow: fn => { follow = fn; subscribe(fn); }, now: () => {
      const edits = host.edits();
      return inText(document) ? {duplicate: false, split: false, delete: true}
        : edits ? {duplicate: edits.can('duplicate'), delete: edits.can('delete')} : {};
    }});
  }

  // ===== The transport's keys, run by the main window.
  const TEXT = 'input,textarea,select,[contenteditable]:not([contenteditable="false"])';
  const ask = (name: 'playStop' | 'record'): void => { askTransport(name, true); };
  document.addEventListener('keydown', event => {
    const mod = event.metaKey || event.ctrlKey, lower = event.key.toLowerCase(), target = event.target as Element | null;
    // ⌘R is never the webview's reload (it would drop this window's panel), in a text field too.
    if (mod && lower === 'r' && !event.shiftKey && !event.altKey) { event.preventDefault(); if (!event.repeat) ask('record'); return; }
    if (event.defaultPrevented || mod || event.altKey || event.shiftKey || event.key !== ' ' || event.repeat) return;
    // Space stays a text field's, a menu's, and a control's reached from the keyboard.
    if (target?.closest?.(TEXT + ',[role=menu]') || (target?.closest?.('button,a,[role=button]') && target.matches(':focus-visible'))) return;
    event.preventDefault(); ask('playStop');
  });
}
