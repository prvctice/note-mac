/* One list of messages across NOTE's windows: a panel's own window passes on what it tells (notify.ts relayTo), and the
   main window keeps it. In memory only: a channel, never the shared storage. */
import {fromWindow, relayTo, type Told} from './notify.js';

const NAME = 'note-messages';
export function relayMessages(): void {
  if (typeof BroadcastChannel !== 'function') return;
  const out = new BroadcastChannel(NAME);
  relayTo(message => out.postMessage(message));
}
export function receiveMessages(): void {
  if (typeof BroadcastChannel !== 'function') return;
  new BroadcastChannel(NAME).onmessage = ({data}) => fromWindow(data as Told);
}
