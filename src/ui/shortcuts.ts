/* NOTE's keyboard shortcuts: one table, read by the Tracks band (transport-ui.ts: its keys and its old sheet on the
   website) and the Help panel (src/ui/panels/help-panel.ts: Keyboard shortcuts, grouped). Plain letters are the
   computer keyboard's notes (rust/src/computer_keys.rs: A W S E D F T G Y H U J K O L P ; ' and Z X for the octave), so
   no bare letter is a command; the keys are Space, Return, Delete, the arrows, Esc and ⌘ chords. Keys are written with
   ⌘; a page off the Mac shows Ctrl+ in its place. */

/** One shortcut: its keys as printed, and what it does. */
export type Shortcut = readonly [keys: string, what: string];

/** The transport's keys: they work with the Tracks band closed too. */
export const TRANSPORT_SHORTCUTS: readonly Shortcut[] = [['⌘R', 'Record / stop'], ['Space', 'Play / stop'], ['Return', 'To the start'], ['⌘Z', 'Undo'], ['⇧⌘Z', 'Redo']];
/** The Tracks band's keys: they act on what the band shows. */
export const TRACKS_SHORTCUTS: readonly Shortcut[] = [
  ['⌫', 'Delete the selected part or notes (a track: clear)'], ['⌘A', 'Select all notes'], ['Esc', 'Deselect'], ['⌘X', 'Cut'], ['⌘C', 'Copy'],
  ['⌘V', 'Paste at the playhead'], ['⌘D', 'Duplicate, flush after it'], ['⌘E', 'Split a part at the playhead'], ['Return', 'Edit notes (a MIDI part selected)'], ['← →', 'Nudge a grid step (⇧ a bar)'],
  ['↑ ↓', 'Semitone (⇧ octave)'], ['⌥↑ ⌥↓', 'Velocity: louder, softer (⇧ a bigger step)'], ['Drag', 'Snaps to the grid or a nearby part'],
  ['⌥-drag part', 'Copy a part from its strip or empty space'], ['Drag then ⌥', 'Invert snap for this drag'], ['Drag ↻', 'Repeat a part: its loop grip, top right'], ['⌥-drag ↕', 'Velocity: up or down on a note (the selection with it)'], ['⌘= ⌘−', 'Zoom in / out'], ['⌘0', 'Zoom to fit the song']];
/** The song in and out of the app (desktop: the menu bar's File: song files, then Export). */
export const EXPORT_SHORTCUTS: readonly Shortcut[] = [['⌘O', 'Open a song file'], ['⇧⌘S', 'Save the song as a file'],
  ['⇧⌘E', 'Export audio (the format last used)'], ['⌥⇧⌘E', 'Export MIDI']];

function transportKeys(app: boolean): readonly Shortcut[] {
  return [...TRANSPORT_SHORTCUTS, [app ? '⇧⌘R' : 'Shift+Enter', 'Recall recent playing']];
}
/** The band's list, with the export keys where songs export. */
export function bandShortcuts(exports: boolean, app = false): Shortcut[] {
  return [...transportKeys(app), ...TRACKS_SHORTCUTS, ...(exports ? EXPORT_SHORTCUTS : [])];
}

/** The drum panel's keys (drum-machine.ts: its ⌘ chords and Esc; the letters play pads while the keys play drums). */
export const DRUMS_SHORTCUTS: readonly Shortcut[] = [
  ['⌘K', 'Keys play the drums or the instrument'], ['⌫', 'Delete the selected steps'], ['⌥← ⌥→', 'Move the selected steps a step'],
  ['⌥↑ ⌥↓', 'Move the selected steps to another voice'], ['⌘A', 'Select every step'], ['⌘X', 'Cut the selected steps'], ['⌘C', 'Copy the selected steps'], ['⌘V', 'Paste them'], ['⌘D', 'Duplicate them'],
  ['Esc', 'Deselect'], ['⌥-drag', 'Paint steps']];
/** The panels' keys. */
export const PANEL_SHORTCUTS: readonly Shortcut[] = [['⌘B', 'Open or close the drums'], ['⇧⌘H', 'Home: your songs, help, settings and the assistant'], ['⌘,', 'Settings'],
  ['Esc', 'Leave a panel: focus goes back to the scene']];
/** The menu bar's own keys (src-tauri/src/menu.rs), beside the ones above it shares. */
export const MENU_SHORTCUTS: readonly Shortcut[] = [['⌘,', 'Settings…'], ...EXPORT_SHORTCUTS, ['⌘H', 'Hide NOTE'], ['⌃⌘F', 'Enter full screen'], ['⌘M', 'Minimize the window'],
  ['⌘W', 'Close the window'], ['⌘Q', 'Quit NOTE']];

/** What the lists read of a host (src/desktop/capabilities.ts): the app has all of it; the web host has no Home,
    Settings, audio export or menu bar. */
export type ShortcutHost = Readonly<Record<'tracks' | 'drumKits' | 'home' | 'audioSettings' | 'songFiles' | 'exportAudio' | 'exportMidi' | 'desktopApp', boolean>>;
const EVERYTHING: ShortcutHost = {tracks: true, drumKits: true, home: true, audioSettings: true, songFiles: true, exportAudio: true, exportMidi: true, desktopApp: true};
/** The keys that need something a host may lack. */
const NEEDS: Readonly<Record<string, keyof ShortcutHost>> = {'⌘B': 'drumKits', '⇧⌘H': 'home', '⌘,': 'audioSettings', '⌘O': 'songFiles', '⇧⌘S': 'songFiles', '⇧⌘E': 'exportAudio', '⌥⇧⌘E': 'exportMidi'};
const hostHas = (host: ShortcutHost, keys: readonly Shortcut[]): Shortcut[] => keys.filter(([k]) => !NEEDS[k] || host[NEEDS[k]]);

/** Help's groups, in order: only the keys the host answers to. The menu bar's are the app's; elsewhere the song's keys
    the host has (the web’s open, save and MIDI export) stand as their own group. */
export interface ShortcutGroup { readonly title: string; readonly keys: readonly Shortcut[] }
export function shortcutGroups(host: ShortcutHost = EVERYTHING): ShortcutGroup[] {
  const groups: ShortcutGroup[] = [];
  if (host.tracks) groups.push({title: 'Transport', keys: transportKeys(host.desktopApp)}, {title: 'Tracks', keys: TRACKS_SHORTCUTS});
  if (host.drumKits) groups.push({title: 'Drums', keys: DRUMS_SHORTCUTS});
  groups.push({title: 'Panels', keys: hostHas(host, PANEL_SHORTCUTS)});
  if (host.desktopApp) groups.push({title: 'Menus', keys: MENU_SHORTCUTS});
  else { const song = hostHas(host, EXPORT_SHORTCUTS); if (song.length) groups.push({title: 'Song', keys: song}); }
  return groups;
}

/** Keys as this machine prints them: ⌘ off the Mac is Ctrl+. */
export function printKeys(keys: string, mac = typeof navigator !== 'undefined' && /Mac|iP/.test(navigator.platform)): string {
  return mac ? keys : keys.replace(/⌃⌘/g, 'Ctrl+').replace(/⌘/g, 'Ctrl+');
}
