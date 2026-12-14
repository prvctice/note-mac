/* The drum machine's place in the split view (side-panel.ts): its panel id, its panel and its rail button. Until the drum
   machine itself is src/ui/drum-machine.ts (docs/drums/PLAN.md package P).

   drumsPanel() is the panel, in either window (docked in the main window, or floating in its own: src/panel-app.ts,
   through src/ui/panel-registry.ts), so it takes everything from the native protocol and the shared stores (side-panel.ts,
   For panel authors). In the kit shell its pages are Pattern and Song (the machine's mode), Play and the bank sit in the
   head's tools, and the panel's display reads it out (drum-machine.ts); "Keys play" is in its settings.
   registerDrumsPanel() is the main window's: the panel plus its rail cap (the Display's 'drums' icon: a grid of pads),
   after Tracks; panel-doors.ts makes the cap a door (it docks and closes the panel, or brings its floating window to
   the front; ⌘B does the same, side-panel.ts). Desktop only: the drums play on the native host.

   What the keys play (src/input/keys-target.ts) is wired here for the main window: its pads (src/drums/drum-pads.ts) and
   keys (installKeysRouter), the instrument's name from the readout, the floating window's forwarded keys, and the rules
   tying it to the panel. The keys play the instrument; the drums are opt-in (the panel's "Keys play" switch, or ⌘K),
   and only while the drums show, docked or floating: the value is gated on it (closed, Drums is refused, so ⌘K does
   nothing). "Keys play" lives only in the drum panel (the rail's copy went with the faceplate, DIRECTION.md, Decisions
   made). Every launch starts on the instrument: this, the main window's start, writes it to the shared store over
   whatever the last run left there. Opening the panel (or restoring it at launch), popping it out and putting it back
   change nothing; the drums no longer showing (closed, or its floating window closed) → the instrument, since drums
   you can't see are not played. */
import type {SidePanel, SidePanelHost} from './side-panel.js';
import {mountDrumMachine, type DrumMachinePanel} from './drum-machine.js';
import type {DrumClient} from '../drums/drum-client.js';
import {defaultDrumClient} from '../drums/desktop-drum-client.js';
import {createDrumPads, type DrumPads} from '../drums/drum-pads.js';
import {keysTarget, installKeysRouter, receiveForwardedKeys, type KeysTargetState} from '../input/keys-target.js';

declare module './side-panel.js' {
  interface SidePanelIds { drums: true }
}

export interface DrumsPanelParts {
  /** Its client, chosen in its window (drum-client.ts). */
  client?: () => DrumClient;
  /** That window's pads. */
  pads?: DrumPads | null;
  /** What the keys play (its header's switch, the rows' letters). */
  keys?: KeysTargetState | null;
}
/** Where the panel is asked to look (the Tracks band's Drums lane: a bar, or a pattern). */
export type DrumsPanelTarget = {bar?: number; pattern?: number};
/** The drum machine as a side panel: mounted in either window, its client chosen there (drum-client.ts). show(target):
    the panel shows that bar or pattern, now if it is mounted, else as it mounts. */
export function drumsPanel(doc: Document, parts: DrumsPanelParts = {}): SidePanel & {show(target: DrumsPanelTarget): void} {
  const client = parts.client || defaultDrumClient;
  let panel: DrumMachinePanel | null = null, pending: DrumsPanelTarget | null = null;
  return {
    show(target) { if (panel) panel.show(target); else pending = target; },
    id: 'drums',
    title: 'Drums',
    pages: [{id: 'pattern', title: 'Pattern'}, {id: 'song', title: 'Song'}],
    mount(root, ctx) {
      root.closest('#side-panel')?.classList.add('drums-panel');
      // The pictures' head: the old casing's title line (66), which the drum layout's coordinates start under.
      // Its pages are the machine's mode: the host's page selector shows the mode, and a page chosen there sets it; the
      // mode changed elsewhere (the lane, undo, the other window) turns the page (ctx.setPage).
      panel = mountDrumMachine(root, {document: doc, client: client(), head: ctx?.tools || null, floating: ctx?.floating,
        pages: ctx ? {get: () => ctx.page(), on: fn => ctx.onPage(fn), set: page => ctx.setPage(page), asked: ctx.asked} : null,
        display: ctx?.display ?? null, status: ctx ? text => ctx.status(text) : undefined,
        pads: parts.pads || null, keysTarget: parts.keys || null});
      (doc.defaultView as (Window & {__drumsPanel?: unknown}) | null)!.__drumsPanel = panel;
      if (pending) { const t = pending; pending = null; panel.show(t); }
    },
    unmount() { panel?.unmount(); panel = null; doc.getElementById('side-panel')?.classList.remove('drums-panel'); },
    keys: e => panel?.keys(e) ?? false,
  };
}

export interface DrumsPanelOptions {
  document: Document;
  host: SidePanelHost;
  /** The panel (panel-registry.ts's drums factory; drumsPanel by default). */
  panel?: (parts: DrumsPanelParts) => SidePanel & {show(target: DrumsPanelTarget): void};
  /** The instrument's name as the readout says it (main.ts), for the switch; note-readout events follow it. */
  sound?: () => string;
}

/** The drums panel in the main window: its rail cap (a door for panel-doors.ts), the panel, and what the keys play. */
export function registerDrumsPanel(o: DrumsPanelOptions): {button: HTMLButtonElement; unregister(): void; show(target: DrumsPanelTarget): void; readonly client: DrumClient} {
  const doc = o.document, host = o.host;
  // The rail cap, after Tracks (transport-ui.ts puts Tracks before #corner-tr). Its door (panel-doors.ts) owns its
  // aria-expanded, its lit cap and what a press does.
  const button = doc.createElement('button');
  button.type = 'button'; button.id = 'drums-toggle'; button.className = 'field-action'; button.textContent = 'Drums';
  button.title = 'Drums (⌘B)';
  const rail = doc.getElementById('instrument-rail'), before = doc.getElementById('corner-tr');
  if (rail) rail.insertBefore(button, before && before.parentNode === rail ? before : null);
  const shown = (): boolean => host.shows('drums') != null;

  // ===== What the keys play
  const keys = keysTarget(), pads = createDrumPads(defaultDrumClient), win = doc.defaultView!;
  const panel = (o.panel || ((p: DrumsPanelParts) => drumsPanel(doc, p)))({pads, keys}), unregister = host.register(panel);
  // The keys play drums only while the drums show (docked or floating): the value itself refuses Drums otherwise, so
  // ⌘K, the switch and the other window all meet the same rule. A launch starts on the instrument, never on a stored
  // Drums; the floating window, opened later, reads it from here.
  keys.gate(shown);
  keys.set('instrument');
  // The instrument's name: the readout's.
  const named = (name: unknown): void => { if (typeof name === 'string' && name) keys.setInstrument(name); };
  named(o.sound?.());
  const readout = (event: Event): void => { named((event as CustomEvent<{sound?: string} | null>).detail?.sound); };
  win.addEventListener('note-readout', readout);
  const unroute = installKeysRouter(doc, {target: keys, drums: () => pads});
  const unreceive = receiveForwardedKeys(win);
  // The drums going from showing to not → the instrument. Showing them never turns the drums on.
  let showing = shown();
  const unfollow = host.subscribe(() => {
    const now = shown(); if (now === showing) return;
    showing = now; if (!now) keys.set('instrument');
  });
  // The Tracks band's Drums lane: the panel opens (docked, or its window to the front) at what was clicked there. A
  // floating window has its own panel: it opens on what it shows.
  const show = (target: DrumsPanelTarget): void => {
    if (host.shows('drums') !== 'docked') host.open('drums');
    if (host.shows('drums') !== 'floating') panel.show(target);
  };
  const client = defaultDrumClient();
  return {button, show, client, unregister() {
    keys.gate(null); unfollow(); unregister(); button.remove();
    win.removeEventListener('note-readout', readout); unroute(); unreceive();
  }};
}
