/* The doors to the side panels (docs/ui-pass/PLAN.md, stage 2): the rail caps (and later the menu bar and the Display's
   parts) that open a panel in the split view (side-panel.ts). One place owns what every door says:

   connectDoors({host, display, doors: [{button, panel, page?, icon?, part?}]})
     - a press: the host's toggle (docked → closed; closed → docked, at its page; floating → its window to the front)
     - aria-controls="side-panel" and aria-expanded (true while its panel shows, docked or floating, at its page if it
       names one)
     - its lit cap (display.icon(button, icon), lit while it is open)
     - the Display's "open" part: what is in front, from the older layers (session.panel: the record menu, About) or,
       else, the docked panel's door's part (at any of its pages). This replaces transport-ui.ts's OPEN_PART.
   Returns {add(door), refresh(), dispose()}. */
import type {SidePanelHost, PanelId} from './side-panel.js';
import type {Display, IconName, PartId} from './note-display.js';
import {NoteStore} from '../core/store.js';

export interface PanelDoor {
  readonly button: HTMLElement;
  readonly panel: PanelId;
  /** The page it opens (and is open at). */
  readonly page?: string;
  /** Its cap's icon on the rail (the Display draws it). */
  readonly icon?: IconName;
  /** The Display part that prints open while its panel is docked. */
  readonly part?: PartId;
}
export interface Doors {
  add(door: PanelDoor): void;
  /** Read the host and the layers again. */
  refresh(): void;
  dispose(): void;
}
/** The older layers' panels and the Display part each opens (session.panel, layer.ts). */
const LAYER_PART: Partial<Record<string, PartId>> = {about: 'about', sound: 'sound', devices: 'sound', play: 'tempo', record: 'rec'};

export function connectDoors(o: {host: SidePanelHost | null; display: Display | null; doors?: readonly PanelDoor[]}): Doors {
  const {host, display} = o, doors: PanelDoor[] = [];
  const open = (d: PanelDoor): boolean => !!host && host.shows(d.panel) != null && (!d.page || host.page(d.panel) === d.page);
  let layer: string | null = NoteStore.get().session.panel;
  function refresh(): void {
    for (const d of doors) d.button.setAttribute('aria-expanded', String(open(d)));
    if (!display) return;
    display.refreshIcons();
    const docked = host?.state.docked?.panel, door = doors.find(d => d.part && d.panel === docked);
    display.set({open: LAYER_PART[layer as string] || door?.part || null});
  }
  function add(d: PanelDoor): void {
    doors.push(d);
    d.button.setAttribute('aria-controls', 'side-panel');
    if (d.icon) display?.icon(d.button, d.icon, {on: () => open(d)});
    d.button.addEventListener('click', () => { host?.toggle(d.panel, d.page ? {page: d.page} : undefined); });
    refresh();
  }
  for (const d of o.doors || []) add(d);
  const offHost = host?.subscribe(refresh), offPages = host?.onPage(refresh);
  const offLayer = NoteStore.subscribe(state => state.session.panel, panel => { layer = panel; refresh(); });
  refresh();
  return {add, refresh, dispose() { offHost?.(); offPages?.(); offLayer?.(); }};
}
