/* The one way a panel asks the transport to play, stop or record. There is one transport, the main window's
   (transport-ui.ts): a panel never plays anything itself, it asks, and the main window runs the request as its own Space
   or ⌘R (the ▶ cap's press, with everything that press decides). Docked in the main window the ask is a window event
   (note-transport-ask); from a floating panel window (src/panel-app.ts) it goes through the shared store
   (note.panel-transport.v1), which the main window hears as a storage event. */
import {NoteStorage} from '../core/storage.js';
import {windowEvent} from '../core/events.js';

export type TransportAsk = 'playStop' | 'record';
/** What ▶ says (its tooltip and accessible name) while the song has nothing to play: the main transport's and the drum
    panel's Play, in the same words. */
export const NOTHING_TO_PLAY = 'Nothing to play yet: record, or write a beat in Drums';

/** Ask the transport for `name`; `floating`: from a floating panel window (src/desktop/client.ts panelWindow). */
export function askTransport(name: TransportAsk, floating: boolean, win: Window = window): void {
  if (floating) NoteStorage.write('panelTransport', JSON.stringify({name, at: Date.now() + Math.random()}));
  else win.dispatchEvent(windowEvent('note-transport-ask', {name}));
}
