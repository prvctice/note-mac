// The MIDI keyboard's presentation bindings, shared by the browser's devices (device-setup.ts: the website's Audio & MIDI
// panel, src/ui/panels/audio-midi-panel.ts, carries the ids).
import type {DeviceInstrument} from './device-setup.js';
export function bindMidiDeviceActions(host:Pick<DeviceInstrument,'panicMIDI'|'disconnectMIDI'>,page:Document):void {
  const el=(id:string)=>page.getElementById(id) as HTMLElement|null;
  const panic=el('midi-panic'),disconnect=el('midi-disconnect'),channel=el('midi-channel') as HTMLSelectElement|null;
  if(panic)panic.onclick=()=>host.panicMIDI();
  if(disconnect)disconnect.onclick=()=>host.disconnectMIDI();
  if(channel)channel.onchange=()=>host.panicMIDI();
}
