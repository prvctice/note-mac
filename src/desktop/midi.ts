// Original MIDI controls present native-owned devices and input state. No MIDI
// packet is scheduled, parsed or turned into musical notes in this WebView.
import type {MidiHost,MidiInput,MidiPort,MidiAccessLike} from '../input/midi.js';
import type {PitchSettings} from '../core/note-normalizer.js';
import {snapshot,subscribe,desktopEnsure,desktopSend,desktopCanPlay,desktopPhase,hostCapabilities,fail} from './client.js';
import {midiChoices,loadMap,saveMap} from './controller-map.js';
let refreshPitch:(()=>void)|undefined;
export function publishDesktopMidiPitch():void {refreshPitch?.();}
export function createDesktopMidi(host:MidiHost&{settings():PitchSettings}):MidiInput {
    let attached=false,disposed=false,lastPitch='',lastDevices='',lastChoice='',lastMessages=0,timer:ReturnType<typeof setTimeout>|undefined;
    let restorePending = true, wasEnabled = false;
    const cleanups:(()=>void)[]=[];
    const element=(id:string)=>host.document.getElementById(id) as HTMLElement|null;
    const select=()=>element('midi-device') as HTMLSelectElement|null;
    const channel=()=>element('midi-channel') as HTMLSelectElement|null;
    // The keyboard last played, else the first: the one a single reading names.
    const current=()=>snapshot.midi.inputs.find(i=>i.handle===snapshot.midi.current)??snapshot.midi.inputs[0]??null;
    function status(text:string):void {const el=element('midi-status');if(el)el.textContent=text;host.session({status:text,device:current()?.name||null});}
    function send(message:Parameters<typeof desktopSend>[0]):void {if(disposed)return;desktopEnsure();void desktopSend(message).catch(fail);}
    // The channel is the engine's (snapshot.midi.configuration): Settings → MIDI sets it from either window; the old
    // card's hidden select (kept for the windowed QA workflows) sets it through `chosen`.
    function configure(chosen?:string):void {
        const settings=host.settings(),scales=['minorPentatonic','majorPentatonic','naturalMinor','major','chromatic'];
        const c=chosen===undefined?snapshot.midi.configuration?.channel??null:chosen&&chosen!=='all'?Number(chosen):null;
        const configuration={root:settings.root||0,scale:Math.max(0,scales.indexOf(settings.scale||'')),inKey:settings.scaleMode==='scale',channel:c};
        const key=JSON.stringify(configuration);if(key!==lastPitch){lastPitch=key;send({type:'midiConfigure',configuration});}
    }
    refreshPitch=configure;
    function render():void {
        if(!attached||disposed)return;
        const state=snapshot.midi;
        // Restore once, after the native session has opened its settings.
        // Every keyboard plays unless MIDI was switched off, and a silent QA
        // session must never attach to the musician's hardware.
        if (restorePending && desktopCanPlay() && snapshot.audio?.initialized && !snapshot.storage.loading) {
            restorePending = false;
            if (!state.enabled && !snapshot.hardMuted && !hostCapabilities) {
                const saved = host.storage.read('midiDevice');
                // Before version 2 the channel was the one keyboard's: it stays that keyboard's.
                const filter = saved?.version === 2 ? undefined : saved?.channel;
                if (typeof filter === 'number' && Number.isInteger(filter) && filter >= 0 && filter < 16) {
                    const key = JSON.stringify([saved!.id, saved!.name]);
                    saveMap(key, {...loadMap(key, String(saved!.name || '')), channel: filter});
                }
                if (!midiChoices(saved).disabled) api.connect();
            }
        }
        const key=JSON.stringify(state.devices),list=select();
        if(list&&key!==lastDevices){lastDevices=key;list.replaceChildren();for(const device of state.devices){const option=host.document.createElement('option') as HTMLOptionElement;option.value=device.id;option.textContent=device.name||'MIDI keyboard';list.appendChild(option);}}
        if(list)list.value=current()?.id||'';
        const ch=channel(),c=state.configuration?.channel;if(ch){const v=c==null?'all':String(c);if(ch.value!==v)ch.value=v;}
        const row=element('midi-device-row');if(row)row.hidden=!state.devices.length;
        const connect=element('midi-connect') as HTMLButtonElement|null;if(connect){connect.disabled=false;connect.textContent=state.enabled?'Refresh MIDI devices':'Connect MIDI keyboard';}
        status(state.error||state.status);
        // Unplugging changes nothing here. Turning a port off, or all of
        // MIDI, is the player's choice and is kept.
        if ((state.enabled || wasEnabled) && !snapshot.hardMuted
            && (desktopPhase() === 'ready' || desktopPhase() === 'degraded')) {
            const saved = {version: 2, off: state.off, on: state.on, ...(!state.enabled ? {enabled: false} : {})};
            const choice = JSON.stringify(saved);
            if (choice !== lastChoice) {
                lastChoice = choice;
                host.storage.write('midiDevice', saved);
            }
        }
        wasEnabled = state.enabled;
        if(state.messages!==lastMessages){lastMessages=state.messages;const lamp=element('midi-ind');lamp?.classList.add('on');if(timer)clearTimeout(timer);timer=setTimeout(()=>lamp?.classList.remove('on'),120);}
    }
    const unsubscribe=subscribe(render);
    const listen=(id:string,event:string,callback:()=>void)=>{const el=element(id);if(el){el.addEventListener(event,callback);cleanups.push(()=>el.removeEventListener(event,callback));}};
    const unsupported=()=>status('MIDI messages come directly from the native device. Connect a MIDI keyboard to play.');
    const port=(device:{id:string;name:string}):MidiPort=>({...device,state:'connected',onmidimessage:null});
    const api:MidiInput={
        backend:'rust',
        connect(){configure();const {off,on}=midiChoices(host.storage.read('midiDevice'));send({type:'midiConnect',off,on});},
        refresh(){send({type:'midiRefresh'});},
        select(id){send({type:'midiSwitch',id,on:true});},
        disconnect(){send({type:'midiDisconnect'});},
        panic(){send({type:'midiPanic'});},
        reset(){send({type:'midiReset'});},
        // The retained Devices card already binds Panic/Disconnect through the
        // instrument facade. Keep one command per gesture rather than binding twice.
        attach(){if(attached)return;attached=true;listen('midi-connect','click',()=>api.connect());listen('midi-device','change',()=>api.select(select()?.value||''));listen('midi-channel','change',()=>configure(channel()?.value||'all'));configure();render();},
        setStatus:status,onMessage:unsupported,handle:unsupported,
        get input(){const i=current();return i?port(i):null;},
        get access():MidiAccessLike|null {if(!snapshot.midi.enabled)return null;const ports=new Map(snapshot.midi.devices.map(d=>[d.id,port(d)]));return{inputs:ports,onstatechange:null};},
        setAccess:unsupported,
        get sustain(){return snapshot.midi.sustain;},get wheel(){return snapshot.midi.wheel;},
        get held(){return new Map(snapshot.midi.held);},get pedalled(){return new Set(snapshot.midi.pedalled);},
        dispose(){if(disposed)return;api.disconnect();disposed=true;unsubscribe();cleanups.splice(0).forEach(fn=>fn());if(timer)clearTimeout(timer);if(refreshPitch===configure)refreshPitch=undefined;},
    };
    return api;
}
