// Exercise the same save, then engine callback as the Rust mixer.
import assert from 'node:assert/strict';
import {nodeDesktop} from '../lib/node-desktop.mjs';
const desk = await nodeDesktop();
const {createDesktopAudio} = await import('../../src/desktop/audio.js');
const strips = desk.client.snapshot.configuration.mixerStrips;
const mixer = Object.fromEntries(strips.map(k=>[k,{level:0,low:0,mid:0,high:0,...(k==='master'?{}:{pan:0})}]));
const settings = {mixer};
const {engine} = createDesktopAudio({
    Engine:{mixerShape:()=>({strips,normalize:structuredClone})}, tracks:strips.length - 1, settings:()=>settings,
    Transport:{timing:{}}, store:{setSession(){}}, refreshControls(){}
});
desk.client.projectPreferences(()=>{});
const expected = [];
for (let i = 1; i <= 60; i++) {
    const strip = i % strips.length, channel = strips[strip], value = -i / 10;
    mixer[channel].level = value;
    engine.applySoundSettings(settings);
    engine.setMixer(channel, mixer[channel]);
    await desk.client.chain;
    expected.push({type:'mixer', strip, key:'level', value});
}
console.log('60 fader updates sent',desk.commands('mixer').length,'mixer commands');
assert.equal(desk.commands('mixer').length,expected.length);
assert.deepEqual(desk.commands('mixer'),expected);
desk.client.projectPreferences(()=>{mixer.track1.level = -13;});
engine.applySoundSettings(settings);
assert.equal(desk.commands('mixer').length,expected.length);
mixer.track1.pan = .4;
mixer.master.level = 1;
engine.applySoundSettings(settings);
await desk.client.chain;
assert.deepEqual(desk.commands('mixer').slice(-2),[
    {type:'mixer',strip:1,key:'pan',value:.4},
    {type:'mixer',strip:strips.length - 1,key:'level',value:1}
]);

// A local drag already saved its values. An engine acknowledgement of that
// move must not save them twice or rebuild the instrument controls.
const {createDesktopInstruments} = await import('../../src/desktop/instruments.js');
let saves = 0, redraws = 0;
settings.instrument = 'piano';
createDesktopInstruments({
    settings:()=>settings,
    Instruments:{list:[{id:'piano'}],resolve:id=>({id,name:id}),nameOthers(){}},
    sound(){}, save(){saves++;}, refreshControls(){redraws++;}, ensureAudio(){}, status(){}
});
const publish = values => desk.publish([{type:'music',value:{initialized:true,instrument:'piano',preferences:{instrument:'piano',mixer:structuredClone(values)}}}]);
await publish(mixer);
const initial = [saves,redraws];
for (let n = 1; n <= 60; n++) {
    mixer.track1.level = -n / 10;
    engine.applySoundSettings(settings);
    engine.setMixer('track1', mixer.track1);
    await desk.client.chain;
    await publish(mixer);
}
assert.deepEqual([saves,redraws],initial);
const incoming = structuredClone(mixer);
incoming.track1.level = -27;
await publish(incoming);
assert.equal(settings.mixer.track1.level,-27);
assert.deepEqual([saves,redraws],initial.map(n=>n+1));
console.log('60 mixer confirmations skipped redundant saves and redraws, remote changes applied');
