/* Every side panel (side-panel.ts), one table for both windows. The main window (src/app.ts) registers every row with
   its host except Drums (registered with its rail key by registerDrumsPanel, only when the host has drum kits) and any
   panel whose capability the host lacks (app.ts panelNeeds: Settings, Library, Mixer); a floating panel window
   (src/panel-app.ts) registers the one its address names. Append-only (docs/ui-pass/PLAN.md, Order and parallel work).
   A row: the panel's id, whether it is desktopOnly (absent from the hostless website page; the web host's play page
   runs the desktop path and has them as its capabilities allow: DIRECTION.md, Desktop and web) or webOnly (absent
   wherever a desktop or web host runs the page: Recordings, Audio & MIDI), and its factory. A panel's door and its
   main-window wiring stay in its own module. */
import type {SidePanel} from './side-panel.js';
import {drumsPanel} from './drums-panel.js';
import {playPanel} from './panels/play-panel.js';
import {chordsPanel} from './panels/chords-panel.js';
import {settingsPanel} from './panels/settings-panel.js';
import {helpPanel} from './panels/help-panel.js';
import {soundPanel} from './panels/sound-panel.js';
import {mixerPanel} from './panels/mixer-panel.js';
import {libraryPanel} from './panels/library-panel.js';
import {recordingsPanel, type RecordingsParts} from './panels/recordings-panel.js';
import {audioMidiPanel} from './panels/audio-midi-panel.js';
import {visualPanel, remoteVisual, type VisualSource} from './panels/visual-panel.js';
import type {DrumPads} from '../drums/drum-pads.js';
import type {KeysTargetState} from '../input/keys-target.js';

/** What a factory is handed in its window. */
export interface PanelParts {
  document: Document;
  /** That window's drum pads. */
  pads?: DrumPads | null;
  /** What the keys play there. */
  keys?: KeysTargetState | null;
  /** The main window's host's show (a panel's door to another: Sound's Audio & MIDI on the website). */
  open?: ((id: string, page?: string) => void) | null;
  /** The desktop app (not the website). */
  desktop?: boolean;
  /** The take shelf (the website's Recordings). */
  takes?: RecordingsParts | null;
  /** The scenes' source (the main window's scene shell); absent in a panel's own window, which reads it over the bridge. */
  visual?: VisualSource | null;
}
export interface PanelEntry<P extends SidePanel = SidePanel> {
  readonly id: string;
  readonly desktopOnly: boolean;
  /** The website's alone (the desktop has its own: Settings, the Library). */
  readonly webOnly?: boolean;
  make(parts: PanelParts): P;
}

export const PANELS = {
  drums: {id: 'drums', desktopOnly: true, make: (p: PanelParts) => drumsPanel(p.document, {pads: p.pads, keys: p.keys})},
  play: {id: 'play', desktopOnly: false, make: (p: PanelParts) => playPanel(p.document)},
  settings: {id: 'settings', desktopOnly: true, make: (p: PanelParts) => settingsPanel(p.document)},
  help: {id: 'help', desktopOnly: true, make: (p: PanelParts) => helpPanel(p.document)},
  // The website's Sound holds the door to its Audio & MIDI; the desktop's devices live in Settings, and its Builder
  // folder's Set up… opens Settings at Assistant.
  sound: {id: 'sound', desktopOnly: false, make: (p: PanelParts) => soundPanel(p.document, {devices: p.open && !p.desktop ? () => p.open!('audio-midi') : null,
    setup: p.open && p.desktop ? () => p.open!('settings', 'assistant') : null})},
  mixer: {id: 'mixer', desktopOnly: false, make: (p: PanelParts) => mixerPanel(p.document)},
  library: {id: 'library', desktopOnly: true, make: (p: PanelParts) => libraryPanel(p.document)},
  recordings: {id: 'recordings', desktopOnly: false, webOnly: true, make: (p: PanelParts) => recordingsPanel(p.document, p.takes!)},
  'audio-midi': {id: 'audio-midi', desktopOnly: false, webOnly: true, make: (p: PanelParts) => audioMidiPanel(p.document)},
  // The scenes and their looks (the scene tray before 2026-11-13): the main window's scene shell, or its bridge.
  visual: {id: 'visual', desktopOnly: false, make: (p: PanelParts) => visualPanel(p.document, p.visual || remoteVisual())},
  // How the chord player plays (Play → Chords before 2026-12-10): wherever the host has chords and tracks (app.ts panelNeeds).
  chords: {id: 'chords', desktopOnly: false, make: (p: PanelParts) => chordsPanel(p.document)},
} as const satisfies Record<string, PanelEntry>;

/** The table's rows, in order. */
export const panelEntries = (): readonly PanelEntry[] => Object.values(PANELS);
