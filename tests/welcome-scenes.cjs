const assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm');
const context=vm.createContext({});vm.runInContext(fs.readFileSync('src/core/scene-catalog.js','utf8'),context);
// src/ui/welcome-scenes.ts on this page: it reads the tray (NoteScenes) and keeps the current tour on NoteWelcomeScenes.
context.NoteWelcomeScenes=require('../src/ui/welcome-scenes.js').createWelcomeScenes(context);
const tray=[...context.NoteScenes.list].map(s=>s.id);assert.equal(tray[0],'murmuration');
const api=context.NoteWelcomeScenes;
assert.equal(api.hasSavedScene(null),false);assert.equal(api.hasSavedScene('{bad'),false);assert.equal(api.hasSavedScene('{}'),false);
for(const world of ['pool','aquarium','cloud','garden'])assert.equal(api.hasSavedScene(JSON.stringify({world})),true);
function make(overrides={}){
 const handlers=new Map(),shown=[];let tick,remembered=0,cancelled=0;
 const document={hidden:false,addEventListener:(name,fn)=>handlers.set(name,fn),removeEventListener:name=>handlers.delete(name)};
 const tour=api.start({enabled:true,document,reducedMotion:false,ready:()=>true,show:s=>shown.push(s),remember:()=>remembered++,schedule:(fn,ms)=>{assert.equal(ms,30000);tick=fn;return 1;},cancel:()=>cancelled++,...overrides});
 return {tour,document,handlers,shown,tick:()=>tick?.(),get remembered(){return remembered},get cancelled(){return cancelled}};
}
const first=make();first.tick();first.tick();first.tick();assert.deepEqual(first.shown,tray.slice(1,4));
first.document.hidden=true;first.tick();assert.equal(first.shown.length,3);first.document.hidden=false;
first.handlers.get('pointerdown')();first.tick();assert.equal(first.shown.length,3);assert.equal(first.cancelled,1);assert.equal(first.remembered,1);assert.equal(first.handlers.size,0);
first.tour.stop();assert.equal(first.remembered,1);
for(const event of ['keydown','wheel']){const user=make();user.handlers.get(event)();user.tick();assert.equal(user.shown.length,0);}
const returning=make({enabled:false});returning.tick();assert.equal(returning.handlers.size,0);assert.equal(returning.shown.length,0);
const reduced=make({reducedMotion:true});reduced.tick();assert.equal(reduced.shown.length,0);reduced.tour.stop();assert.equal(reduced.remembered,1);
const loading=make({ready:()=>false});loading.tick();assert.equal(loading.shown.length,0);
const midi=make();midi.tour.stop();midi.tick();assert.equal(midi.shown.length,0);

const prog=make();
assert.equal(prog.tour.scene,tray[0]);assert.equal(prog.tour.cycling,true);assert.ok(prog.tour.nextAt>Date.now());
assert.equal(api.current,prog.tour);
prog.tick();assert.equal(prog.tour.scene,tray[1]);assert.ok(prog.tour.nextAt>Date.now());
prog.tick();assert.equal(prog.tour.scene,tray[2]);
const events=[];prog.tour.subscribe(s=>events.push(s));
prog.tick();assert.equal(prog.tour.scene,tray[3]);assert.equal(events.length,1);assert.equal(events[0].scene,tray[3]);
for(let i=4;i<tray.length;i++)prog.tick();prog.tick();assert.equal(prog.tour.scene,tray[0],'the tour wraps back to the first tray scene');
prog.tour.stop();assert.equal(events.length,tray.length-1);assert.equal(prog.tour.cycling,false);assert.equal(prog.tour.nextAt,null);
prog.tick();assert.equal(events.length,tray.length-1);assert.equal(prog.tour.scene,tray[0]);

const reducedState=make({reducedMotion:true});
assert.equal(reducedState.tour.cycling,false);assert.equal(reducedState.tour.nextAt,null);assert.equal(reducedState.tour.scene,tray[0]);

const disabledState=make({enabled:false});
assert.equal(disabledState.tour.cycling,false);assert.equal(disabledState.tour.nextAt,null);
console.log('PASS first-visit rotation in tray order, saved visitors, hidden/loading pause, reduced motion and permanent user/MIDI handoff');
