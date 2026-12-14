/* Hardware capture is opt-in and independent of speaker monitoring. The website's Audio & MIDI: its audio input, output
   and MIDI keyboard, by the ids the panel's view carries (src/ui/panels/audio-midi-panel.ts, built before the
   instrument). src/app.ts makes it first of the interface (createDeviceSetup), wired to the instrument; it returns the
   connected input and the take player's output (main.ts's take view routes the player to it). Node tests import
   InputDevice. */

import {bindMidiDeviceActions} from './device-controls.js';
export type NoteInputState = 'pending' | 'connected' | 'error' | 'disconnected';
/** What the input reads from the instrument (src/core/instrument.ts). */
export interface NoteInputHost {
  ensureAudio(): void;
  readonly ctx: BaseAudioContext | null;
  readonly recordingInput: AudioNode | undefined;
  readonly masterGain: AudioNode | null | undefined;
}
/** What the card uses of the instrument: the input's, the speaker node the output test tone plays into, and the MIDI
    keyboard. */
export interface DeviceInstrument extends NoteInputHost {
  readonly output: AudioNode | null;
  panicMIDI(): void;
  disconnectMIDI(): void;
}
export interface DeviceSetupOptions {
  instrument: DeviceInstrument;
  /** The "Input on" indicator opens the Audio & MIDI panel (src/app.ts). */
  openDevices(): void;
}
/** The connected audio input. */
export interface AudioInput {
  constraints(): MediaStreamConstraints;
  cloneStream(): MediaStream | null;
  releaseStream(stream: MediaStream): boolean;
}
/** Routes a take's player to the chosen output. */
export interface AudioOutput { route(element: HTMLMediaElement): Promise<void> }

export const messages={NotAllowedError:'Access blocked. Allow microphone access in your browser’s site settings, then connect again.',NotFoundError:'No audio input found. Connect a microphone or interface, then refresh.',NotReadableError:'This input is unavailable or in use. Check the interface and other audio apps, then retry.',OverconstrainedError:'This input is no longer available. Refresh and choose it again.',SecurityError:'Audio input requires HTTPS or localhost.'};
export class InputDevice {
    declare media: MediaDevices;declare host: NoteInputHost;declare onState: (state: NoteInputState,message: string)=>void;declare generation: number;declare stream: MediaStream|null;declare nodes: AudioNode[];declare clones: Set<MediaStream>;declare level: number;declare channel: string;declare monitor: boolean;
    declare id?: string;declare gain?: GainNode|null;declare meter?: AnalyserNode|null;declare monitorGain?: GainNode|null;
    constructor(media: MediaDevices,host: NoteInputHost,onState: (state: NoteInputState,message: string)=>void){this.media=media;this.host=host;this.onState=onState;this.generation=0;this.stream=null;this.nodes=[];this.clones=new Set();this.level=1;this.channel='stereo';this.monitor=false;}
    constraints(id: string): MediaStreamConstraints{return {audio:{...(id&&id!=='default'?{deviceId:{exact:id}}:{}),echoCancellation:false,noiseSuppression:false,autoGainControl:false},video:false};}
    async connect(id: string){
      this.disconnect();const generation=++this.generation;this.onState('pending','Waiting for microphone permission…');
      try{
        this.host.ensureAudio();await (this.host.ctx as AudioContext).resume();
        const stream=await this.media.getUserMedia(this.constraints(id));
        if(generation!==this.generation){stream.getTracks().forEach(t=>t.stop());return;}
        this.stream=stream;this.id=id;
        const track=stream.getAudioTracks()[0];if(!track)throw new Error('No audio track received.');
        track.onended=()=>{if(this.stream===stream){this.disconnect();this.onState('error','Input disconnected. Reconnect the device, then connect again.');}};
        this.channel='stereo';this.route();this.onState('connected',track.label||'Audio input connected');
      }catch(error){if(generation!==this.generation)return;this.disconnect();this.onState('error',(messages as Record<string,string>)[(error as {name?: string}).name as string]||'Could not open the input. Check your audio device and retry.');}
    }
    route(){
      this.nodes.forEach(n=>n.disconnect());this.nodes=[];
      if(!this.stream)return;
      const ctx=this.host.ctx as AudioContext,source=ctx.createMediaStreamSource(this.stream),gain=ctx.createGain(),meter=ctx.createAnalyser(),monitor=ctx.createGain();
      gain.gain.value=this.level;monitor.gain.value=this.monitor?1:0;meter.fftSize=1024;
      this.nodes=[source,gain,meter,monitor];
      if(this.channel==='stereo')source.connect(gain);
      else {const splitter=ctx.createChannelSplitter(Math.min(32,Math.max(2,this.channels)));source.connect(splitter);splitter.connect(gain,Number(this.channel));this.nodes.push(splitter);}
      gain.connect(meter);meter.connect(this.host.recordingInput as AudioNode);meter.connect(monitor);monitor.connect(this.host.masterGain as AudioNode);
      this.gain=gain;this.meter=meter;this.monitorGain=monitor;
    }
    get channels(){return Math.max(1,this.stream?.getAudioTracks()[0]?.getSettings?.().channelCount||1);}
    setLevel(value: number){this.level=value;if(this.gain)this.gain.gain.setTargetAtTime(value,(this.host.ctx as BaseAudioContext).currentTime,.01);}
    setMonitor(value: boolean){this.monitor=value;if(this.monitorGain)this.monitorGain.gain.setTargetAtTime(value?1:0,(this.host.ctx as BaseAudioContext).currentTime,.01);}
    cloneStream(){if(!this.stream)return null;const stream=this.stream.clone();this.clones.add(stream);return stream;}
    disconnect(){for(const clone of this.clones)clone.getTracks().forEach(t=>t.stop());this.clones.clear();++this.generation;this.setMonitor(false);if(this.stream)this.stream.getTracks().forEach(t=>{t.onended=null;t.stop();});this.stream=null;this.nodes.forEach(n=>n.disconnect());this.nodes=[];this.meter=null;this.gain=null;this.monitorGain=null;this.onState('disconnected','Input off');}
  }
// The card, wired to the instrument.
export function createDeviceSetup({instrument: host, openDevices}: DeviceSetupOptions): {input: AudioInput; output: AudioOutput}{
  // The page's elements by id, as the Audio & MIDI panel's view has them (audio-midi-panel.ts; every one exists).
  // A control of this panel by id: its element, with the value, state and options its kind has.
  type Control=HTMLElement&Pick<HTMLSelectElement,'value'|'disabled'|'options'>&Pick<HTMLInputElement,'checked'>;
  const $=<T extends HTMLElement=Control>(id: string)=>document.getElementById(id) as T,media=navigator.mediaDevices as MediaDevices&{selectAudioOutput?(): Promise<MediaDeviceInfo>};
  // AudioContext.setSinkId (Chrome 110+) is not in TypeScript's DOM types yet.
  type SinkContext=AudioContext&{setSinkId?(id: string): Promise<void>};
  // The MIDI keyboard's channel, panic and disconnect (src/input/midi.ts through the facade).
  bindMidiDeviceActions(host,document);
  if((navigator as {requestMIDIAccess?: unknown}).requestMIDIAccess)$('midi-status').textContent='MIDI not connected. Connect a USB or MIDI-interface keyboard to play the selected instrument.';
  const indicator=document.createElement('button');indicator.id='input-indicator';indicator.type='button';indicator.textContent='Input on';indicator.hidden=true;indicator.title='Audio input is connected — open Audio & MIDI';$('corner-tr').append(indicator);indicator.onclick=()=>openDevices();
  let state='disconnected',clipUntil=0,lastMeter=0,sinkId='';
  const input=new InputDevice(media,host,(next,message)=>{
    state=next;indicator.hidden=next!=='connected';$('audio-input-status').textContent=message;
    $('audio-input-connect').textContent=next==='pending'?'Cancel':next==='connected'?'Disconnect':'Connect input';
    $('audio-input-controls').hidden=next!=='connected';$('audio-input-device').disabled=next==='pending';
    $('audio-input-monitor').checked=false;
    if(next==='connected'){
      const select=$('audio-input-channel');select.replaceChildren(new Option('All available channels','stereo'));
      for(let i=0;i<Math.min(32,input.channels);i++)select.append(new Option('Input '+(i+1)+' (mono)',String(i)));
      input.channel='stereo';select.value='stereo';refreshDevices();
    }
  });
  async function refreshDevices(){
    if(!media?.enumerateDevices)return;
    try{
      const devices=await media.enumerateDevices(),select=$('audio-input-device'),previous=select.value;
      select.replaceChildren(new Option('System default','default'));
      if(sinkId&&!devices.some(d=>d.kind==='audiooutput'&&d.deviceId===sinkId)){sinkId='';if((host.ctx as SinkContext|null)?.setSinkId)await (host.ctx as SinkContext).setSinkId!('');$('audio-output-status').textContent='Output disconnected. Using system default; check your sound settings.';}
      devices.filter(d=>d.kind==='audioinput'&&d.deviceId&&d.deviceId!=='default').forEach((d,i)=>select.append(new Option(d.label||'Audio input '+(i+1),d.deviceId)));
      if([...select.options].some(o=>o.value===previous))select.value=previous;
      else if(input.stream&&input.id!=='default'){input.disconnect();$('audio-input-status').textContent='Selected input disconnected. Choose an input and connect again.';}
    }catch(e){$('audio-input-status').textContent='Could not list devices. Check browser permissions, then refresh.';}
  }
  $('audio-input-connect').onclick=()=>{if(state==='pending'||state==='connected')input.disconnect();else input.connect($('audio-input-device').value);};
  $('audio-input-refresh').onclick=refreshDevices;
  $('audio-input-device').onchange=()=>{if(input.stream)input.connect($('audio-input-device').value);};
  $('audio-input-channel').onchange=e=>{input.channel=(e.target as HTMLSelectElement).value;input.route();};
  $('audio-input-gain').oninput=e=>{const db=Number((e.target as HTMLInputElement).value);input.setLevel(Math.pow(10,db/20));$('audio-input-db').textContent=(db>0?'+':'')+db+' dB';};
  $('audio-input-monitor').onchange=e=>input.setMonitor((e.target as HTMLInputElement).checked);
  const samples=new Float32Array(1024);
  function meter(time: number){
    if(input.meter&&time-lastMeter>80){lastMeter=time;input.meter.getFloatTimeDomainData(samples);let peak=0;for(const n of samples)peak=Math.max(peak,Math.abs(n));if(peak>=.98)clipUntil=time+1500;$<HTMLMeterElement>('audio-input-meter').value=Math.min(1,peak);$('audio-input-peak').textContent=time<clipUntil?'Clipping — lower gain':peak<.001?'No signal':Math.round(20*Math.log10(peak))+' dBFS';}
    requestAnimationFrame(meter);
  }requestAnimationFrame(meter);
  if(!media?.getUserMedia||!window.isSecureContext){$('audio-input-connect').disabled=true;$('audio-input-status').textContent='Audio input needs HTTPS and a browser that supports microphone access.';}
  media?.addEventListener?.('devicechange',refreshDevices);
  window.addEventListener('pagehide',()=>input.disconnect());
  document.addEventListener('visibilitychange',()=>{if(document.hidden){input.setMonitor(false);$('audio-input-monitor').checked=false;}});
  const connected: AudioInput={constraints:()=>input.constraints($('audio-input-device').value),cloneStream:()=>input.cloneStream(),releaseStream:stream=>input.clones.delete(stream)};
  const takeOutput: AudioOutput={route:async element=>{if(element.setSinkId)try{await element.setSinkId(sinkId);}catch(e){$('audio-output-status').textContent='Take playback uses the system output; the selected output is unavailable.';}}};
  const canChoose=!!media?.selectAudioOutput&&!!(window.AudioContext as {prototype: SinkContext}|undefined)?.prototype.setSinkId;
  $('audio-output-select').hidden=!canChoose;$('audio-output-default').hidden=!canChoose;
  async function output(id: string,label: string){host.ensureAudio();await (host.ctx as SinkContext).setSinkId!(id);sinkId=id;await takeOutput.route($<HTMLVideoElement>('player-video'));$('audio-output-status').textContent=label;}
  $('audio-output-select').onclick=async()=>{try{const device=await media.selectAudioOutput!();await output(device.deviceId,device.label||'Selected output');}catch(e){$('audio-output-status').textContent=(e as {name?: string}).name==='NotAllowedError'?'Output selection cancelled or blocked. System sound settings are also available.':'Could not change output. Check your device and retry.';}};
  $('audio-output-default').onclick=()=>output('','System default output').catch(()=>{$('audio-output-status').textContent='Could not restore system output. Check your device.';});
  $('audio-output-test').onclick=async()=>{try{host.ensureAudio();await (host.ctx as AudioContext).resume();const ctx=host.ctx as AudioContext,osc=ctx.createOscillator(),gain=ctx.createGain();osc.frequency.value=440;gain.gain.setValueAtTime(0,ctx.currentTime);gain.gain.linearRampToValueAtTime(.05,ctx.currentTime+.03);gain.gain.linearRampToValueAtTime(0,ctx.currentTime+.4);osc.connect(gain);gain.connect(host.output as AudioNode);osc.start();osc.stop(ctx.currentTime+.42);osc.onended=()=>{osc.disconnect();gain.disconnect();};}catch(e){$('audio-output-status').textContent='Audio is unavailable. Reconnect your output and try again.';}};
  return {input:connected,output:takeOutput};
}
