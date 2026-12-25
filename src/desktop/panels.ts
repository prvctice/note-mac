// The native floating panel windows (src-tauri/src/panels.rs: desktop_panel): a side panel popped out of the main window
// into its own (src/ui/side-panel.ts). The main window's host opens, focuses and closes them and asks after them; the
// floating window itself only asks to be put back.
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import type {PanelBounds, PanelId, PanelWindowEnded, PanelWindows, PanelWindowStatus} from '../ui/side-panel.js';

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
type Request =
  | {action: 'open'; panel: string; title: string; bounds: PanelBounds | null}
  | {action: 'focus'; panel: string}
  | {action: 'close'; panel: string; dock: boolean}
  | {action: 'status'}
  | {action: 'paint'; color: readonly number[]; light: boolean};

/** desktop_panel's status as the native side answers it: every window that ended since the last status, oldest first
    (several can end between two polls), each once. */
export interface NativePanelStatus {
  readonly open: readonly string[];
  readonly ended: readonly PanelWindowEnded[];
  readonly bounds: Readonly<Record<string, PanelBounds>>;
}

export function desktopPanelWindows(invoke: Invoke): PanelWindows {
  const send = <T>(request: Request): Promise<T> => invoke<T>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request});
  // The host reads one ending per status (PanelWindowStatus.ended); the rest wait here for its next polls, in order. An
  // ending of a panel whose window is open again no longer applies (as the native side forgets it on a reopen).
  let waiting: PanelWindowEnded[] = [];
  const status = async (): Promise<PanelWindowStatus> => {
    const s = await send<NativePanelStatus>({action: 'status'});
    waiting = [...waiting, ...(s.ended ?? [])].filter(e => !s.open.includes(e.panel));
    return {open: s.open, bounds: s.bounds, ended: waiting.shift() ?? null};
  };
  return {
    open: (panel: PanelId, title: string, bounds: PanelBounds | null) => {
      waiting = waiting.filter(e => e.panel !== panel);
      return send<void>({action: 'open', panel, title, bounds});
    },
    focus: (panel: PanelId) => send<void>({action: 'focus', panel}),
    close: (panel: PanelId, dock: boolean) => send<void>({action: 'close', panel, dock}),
    status,
  };
}

const native = (): Invoke | undefined => (globalThis as {__TAURI__?: {core?: {invoke?: Invoke}}}).__TAURI__?.core?.invoke;
/** The app's (null on the website: panels only dock there). */
export function panelWindows(): PanelWindows | null {
  const invoke = native();
  return invoke ? desktopPanelWindows(invoke) : null;
}
/** The panel windows' title bars, which macOS draws: the panels' own ground (black, or a light case's paper), for the
    windows open now and every later one. The main window says it as it starts; whichever window's page sees the color
    change says it again. */
export function paintPanelWindows(ground: string, light: boolean): void {
  const color = [1, 3, 5].map(i => parseInt(ground.slice(i, i + 2), 16));
  void native()?.<void>('desktop_panel', {version: DESKTOP_BRIDGE_VERSION, request: {action: 'paint', color, light} satisfies Request}).catch(() => { /* the bar keeps its color */ });
}
