// The settings loader in settings.ts against the one it replaced. OLD_LOADER below is main.js's loadSettings exactly as
// it was at b75e419 (before Phase 2b), kept verbatim as the reference; do not edit it. Both read a corpus of stored
// blobs (nothing stored, garbage, every golden fixture, each shape the migrations imply, the old dev fork's) and every
// setup snapshot path, and must produce the same object: same keys in the same order, same values (compared as JSON
// text, which also pins key order, and deepEqual). Also: the numbered migrations' order and idempotence, the
// schemaVersion fast path, and the key rename (note.settings first, vizi-light-v1 read and never written).
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const root=path.join(__dirname,'..');
const core=require('./lib/core.cjs'),S=core.settings,{createStorage}=core.storage;
const NoteInstruments=require('../src/audio/audio-instruments.js'),NoteAudioEngine=require('../src/audio/audio-engine.js');

const OLD_LOADER=`
  function loadSettings(snapshot) {
    var saved = {};
    try {
      var raw = snapshot ? JSON.stringify(snapshot) : localStorage.getItem(SETTINGS_KEY);
      if (raw) { var p = JSON.parse(raw); if (p && typeof p === 'object') saved = p; }
    } catch (e) { saved = {}; }
    var merged = Object.assign({}, DEFAULTS, saved);
    // Scene settings first (scene-catalog.js), then the instrument's own.
    NoteScenes.migrateSettings(merged, saved, DEFAULTS);
    // Playback is session-only: a restored flag must not claim silent audio is on.
    merged.metronomeOn = false;
    if (!Number.isInteger(merged.metronomeVolume) || merged.metronomeVolume < 0 || merged.metronomeVolume > 100) merged.metronomeVolume = 25;
    merged.countIn = [0, 1, 2].indexOf(merged.countIn) >= 0 ? merged.countIn : 1;
    merged.accompanimentVolume = Number.isFinite(merged.accompanimentVolume) ? Math.max(0, Math.min(3, merged.accompanimentVolume)) : 1.5;
    delete merged.layerInstrument; delete merged.layerBlend;
    if (!['original','jazz','gospel','mellow'].includes(merged.organRegistration)) merged.organRegistration = 'original';
    if (!['off','warm','wide'].includes(merged.organChorus)) merged.organChorus = 'off';
    // The mixer (audio-engine.js has its shape): kept only once it has been touched; missing means all flat.
    if (merged.mixer !== undefined) merged.mixer = NoteAudioEngine.mixer.normalize(merged.mixer);
    // Update the former opening key once; retain other saved musical choices.
    if (!saved.chromaticDefaultV1) {
      if (merged.root === 0 && merged.scale === 'minorPentatonic' && merged.scaleMode === 'chromatic') merged.scale = 'chromatic';
      merged.chromaticDefaultV1 = true;
    }
    merged.keyboardLayout = 'standard';
    merged.showStats = false;
    NoteInstruments.applyMinimums(merged);
    // Apply the new opening defaults once; subsequent user choices stay saved.
    if (!saved.cloudRhodesV1) {
      if (!saved.world && !saved.ground) {
        merged.world = DEFAULTS.world; merged.ground = DEFAULTS.ground;
      }
      merged.preset = 'flow';
      merged.colorMode = 'primary';
      merged.pet = 'beams';
      merged.ducks = true;
      if (merged.worlds && merged.worlds.pool) {
        merged.worlds.pool.pet = 'beams';
        merged.worlds.pool.ducks = true;
      }
      merged.cloudRhodesV1 = true;
    }
    // Update the former opening scene once; later scene choices stay saved.
    if (!saved.poolOpeningV1) {
      if (!saved.world && !saved.ground && merged.world === 'cloud' && merged.ground === 'dark') {
        if (merged.worlds && merged.worlds.pool) Object.assign(merged, merged.worlds.pool);
        merged.world = 'pool'; merged.ground = 'pool'; merged.pet = 'beams'; merged.ducks = true;
      }
      merged.poolOpeningV1 = true;
    }
    if (!merged.feltTapeV1) {
      if (merged.instrument === 'lofi') Object.assign(merged,{attackMs:8,releaseMs:900,brightness:6200,reverb:.52});
      merged.feltTapeV1 = true;
    }
    if (!merged.iceVoiceV1) {
      merged.instrumentSounds = merged.instrumentSounds || {};
      if (merged.instrument === 'lofi' && saved.feltTapeV1) {
        merged.instrumentSounds.ice = {attackMs:merged.attackMs,releaseMs:merged.releaseMs,brightness:merged.brightness,reverb:merged.reverb};
        merged.instrument = 'ice';
      } else if (merged.instrumentSounds.lofi && saved.feltTapeV1) {
        merged.instrumentSounds.ice = Object.assign({},merged.instrumentSounds.lofi);
      }
      delete merged.instrumentSounds.lofi;
      merged.iceVoiceV1 = true;
    }
    return merged;
  }
`;

// DEFAULTS exactly as main.ts builds them (src/core/app-settings.ts's model), with the catalog loaded as the page loads it;
// the old loader reads them as the global it always read.
const ctx=vm.createContext({NoteInstruments,NoteAudioEngine,SETTINGS_KEY:'vizi-light-v1',localStorage:{getItem:()=>stored,setItem(){}}});
require('./lib/catalog.cjs')(ctx);
require('./lib/app-settings.cjs')(ctx,{boot:false});
vm.runInContext(OLD_LOADER+';this.oldLoad=loadSettings;',ctx);
let stored=null;
// The new loader's deps are the app's own schema (src/core/app-settings.ts), with the page's mixer and instruments.
const deps=require('../src/core/app-settings.js').createSettingsModel({catalog:ctx.NoteScenes,storage:ctx.NoteStorage,
  normalizeMixer:m=>NoteAudioEngine.mixer.normalize(m),applyMinimums:s=>NoteInstruments.applyMinimums(s)}).schema();
assert.equal(JSON.stringify(deps.defaults),JSON.stringify(ctx.DEFAULTS));
// Ink was taken out (2026-11-14): the old loader kept a world it migrated to 'ink'; the new one, which knows the catalog,
// draws a world it no longer has as Galaxy (cloud on its dark ground), as for any unknown world. Only that differs.
const retired=r=>{if(r&&r.world==='ink'){r.world='cloud';r.ground='dark';}return r;};
const oldStored=text=>{stored=text;return retired(ctx.oldLoad());};
const newStored=text=>S.loadSettings(S.parseSettings(text),deps);
const same=(a,b,what)=>{assert.equal(JSON.stringify(b),JSON.stringify(a),what+' (JSON text, key order)');assert.deepEqual(JSON.parse(JSON.stringify(b)),JSON.parse(JSON.stringify(a)),what);};

// ---- The corpus
const golden=JSON.parse(fs.readFileSync(path.join(__dirname,'fixtures/settings-golden.json'),'utf8'));
const D=JSON.parse(JSON.stringify(ctx.DEFAULTS)),flags={chromaticDefaultV1:true,cloudRhodesV1:true,poolOpeningV1:true,feltTapeV1:true,iceVoiceV1:true};
const shapes={
  'fresh defaults':D,
  'defaults, every flag':{...D,...flags},
  // 1 chromaticDefaultV1: the old opening key
  'old opening key':{root:0,scale:'minorPentatonic',scaleMode:'chromatic'},
  'old opening key, flagged':{root:0,scale:'minorPentatonic',scaleMode:'chromatic',chromaticDefaultV1:true},
  'minor pentatonic in A':{root:9,scale:'minorPentatonic',scaleMode:'scale'},
  // 2 cloudRhodesV1: before the Rhodes / Flow opening
  'galaxy era, no flags':{world:'cloud',ground:'dark',preset:'aurora',colorMode:'spectrum',instrument:'organ',pet:'ducks',ducks:false},
  'galaxy era, worlds.pool':{world:'cloud',ground:'dark',worlds:{pool:{pet:'ball',ducks:false,roomLight:.4}}},
  'nothing saved but a voice':{instrument:'organ',attackMs:2},
  'no scene, worlds.pool, no flags':{worlds:{pool:{pet:'ball',ducks:false,exposure:1.2}}},
  // 3 poolOpeningV1: before the Pool opening
  'rhodes flag only, galaxy defaults':{cloudRhodesV1:true,world:'cloud',ground:'dark'},
  'rhodes flag, no scene, worlds.pool':{cloudRhodesV1:true,worlds:{pool:{pet:'duck-beams',ducks:true,roomLight:.6}}},
  'prism logo daylight before the pool opening':{cloudRhodesV1:true,world:'prism',ground:'prism',prismObject:'logo',prismLighting:'daylight'},
  // 4 feltTapeV1 / 5 iceVoiceV1: Felt Tape, then Ice
  'felt tape before its new sound':{...flags,feltTapeV1:undefined,iceVoiceV1:undefined,instrument:'lofi',attackMs:30,releaseMs:400},
  'felt tape tuned, before ice':{...flags,iceVoiceV1:undefined,instrument:'lofi',attackMs:12,releaseMs:1100,brightness:5000,reverb:.6},
  'rhodes with a stashed felt tape':{...flags,iceVoiceV1:undefined,instrument:'rhodes',instrumentSounds:{lofi:{attackMs:9,releaseMs:800},organ:{attackMs:4}}},
  'stashed felt tape without its flag':{...flags,feltTapeV1:undefined,iceVoiceV1:undefined,instrumentSounds:{lofi:{attackMs:9}}},
  'ice done':{...flags,instrument:'ice',instrumentSounds:{ice:{attackMs:8}}},
  // The every-load normalizations
  'session-only and clamps':{...flags,metronomeOn:true,metronomeVolume:101,countIn:7,accompanimentVolume:9,layerInstrument:'organ',layerBlend:.5,organRegistration:'nope',organChorus:'loud',keyboardLayout:'continuous',showStats:true},
  'count-in kept':{...flags,countIn:0,metronomeVolume:0,accompanimentVolume:0},
  'backing volume NaN':{...flags,accompanimentVolume:'loud'},
  'organ kept':{...flags,instrument:'organ',organRegistration:'gospel',organChorus:'wide',rotary:'fast'},
  'attack below the voice minimum':{...flags,instrument:'organ',attackMs:0},
  'mixer touched':{...flags,mixer:{track0:{level:-6,pan:.3,low:20},master:{level:'x',high:-4},track9:{level:1}}},
  'mixer null':{...flags,mixer:null},
  // The local dev fork (docs/testing.md before Phase 1): it saved its own older schema over the app's, flipping the
  // voice to Felt and writing grounds dark/light/water with its own preset.
  'dev fork, water':{instrument:'lofi',ground:'water',world:'cloud',preset:'glass',colorMode:'cobalt',attackMs:20,releaseMs:500,brightness:7000,reverb:.4},
  'dev fork, light, some flags':{instrument:'lofi',ground:'light',world:'cloud',preset:'dawn',cloudRhodesV1:true,chromaticDefaultV1:true},
  'dev fork, dark, flagged':{...flags,iceVoiceV1:undefined,instrument:'lofi',ground:'dark',world:'cloud',preset:'flow'},
  // Shapes the scene catalog's own steps act on
  'retired scenes':{ground:'liquid',world:'liquid',worlds:{liquid:{},spectrum:{},daydream:{}},liquidMotion:1,daydreamStock:'x'},
  'shapes and paper':{ground:'shapes',world:'shapes',worlds:{skate:{walkMode:'overflow',ground:'skate'}}},
  'worlds not an object':{...flags,worlds:'pool'},
  'worlds an array':{...flags,worlds:[1,2]},
  'unicode and odd keys':{...flags,title:'NOTE — ♫',['__proto__x']:1,'':'empty key'},
  'a modern save':{...flags,world:'aquarium',ground:'aquarium',instrument:'organ',bpm:132,root:7,scale:'major',scaleMode:'scale',octaveBase:36,
    worlds:{aquarium:{aquariumLook:'original'},pool:{pet:'ducks',ducks:true}},instrumentSounds:{organ:{attackMs:4},ice:{attackMs:8}},mixer:{track1:{level:-3}}},
};
const texts=[null,'','null','0','5','"constellation"','true','[]','[1,2,3]','{','{"world":','garbage','{}','{"world":"pool"} trailing',
  JSON.stringify({schemaVersion:'x'}),JSON.stringify([{world:'pool'}])];
for(const f of golden.fixtures){texts.push(JSON.stringify(f.saved),JSON.stringify(f.loaded));}
for(const v of Object.values(shapes))texts.push(JSON.stringify(v));

// ---- Stored blobs: old loader vs new, and a snapshot (a setup's settings object) through both
let n=0;
for(const t of texts){
  same(oldStored(t),newStored(t),'stored '+String(t).slice(0,60));
  let snapshot=null;try{snapshot=JSON.parse(t);}catch(_){}
  if(snapshot){stored=null;same(retired(ctx.oldLoad(snapshot)),S.loadSettings(S.parseSettings(JSON.stringify(snapshot)),deps),'snapshot '+String(t).slice(0,60));}
  n++;
}
// A snapshot JSON cannot carry: the old loader read it as {} and so does the new path main.js takes.
{const cyclic={world:'pool'};cyclic.self=cyclic;stored=null;let saved;try{saved=S.parseSettings(JSON.stringify(cyclic));}catch(e){saved={};}
 same(ctx.oldLoad(cyclic),S.loadSettings(saved,deps),'a cyclic snapshot');}
// The one difference on purpose (6a): a ground no scene renders opens Galaxy (the old loader kept it, and the page
// drew Galaxy over it while reporting the scene as Galaxy); every known ground is kept.
for(const t of [JSON.stringify({world:'bogus',ground:'bogus',bpm:90}),JSON.stringify({...flags,world:'pool',ground:42})]){
  const o=oldStored(t),m=newStored(t);
  assert.deepEqual([m.world,m.ground],['cloud','dark'],'an unknown ground opens Galaxy: '+t);
  same({...o,world:'cloud',ground:'dark'},m,'and nothing else changes: '+t);
}
for(const g of ['constellation','aquarium','garden','pool','passage','signal','overflow','prism','dark','light','cloud'])
  assert.equal(newStored(JSON.stringify({...flags,world:g==='dark'||g==='light'?'cloud':g,ground:g})).ground,g,g+' is kept');
console.log('PASS '+n+' stored blobs and their snapshots load to the same object (keys, order, values) as the loader they replaced; an unknown ground opens Galaxy');

// ---- What the store writes reads back to itself: the schemaVersion fast path agrees with the flags
// (Not the blob whose schemaVersion is a word: no save ever had that key, so it loads as a setting, as before, and
// writing it back would let the setting stand for the version.)
for(const t of texts.filter(t=>!/"schemaVersion":"x"/.test(String(t)))){
  const loaded=newStored(t),written=S.encodeSettings(loaded);
  assert.equal(JSON.parse(written).schemaVersion,S.SETTINGS_SCHEMA_VERSION,'the stored form carries the schema version');
  assert.equal(Object.keys(JSON.parse(written)).find(k=>!/^\d+$/.test(k)),'schemaVersion','first (after any index keys, which JSON orders first)');
  same(loaded,newStored(written),'reloading what was written '+String(t).slice(0,50));
  same(oldStored(JSON.stringify(loaded)),newStored(written),'the version fast path = the old loader on the same settings '+String(t).slice(0,40));
}
console.log('PASS written settings carry schemaVersion '+S.SETTINGS_SCHEMA_VERSION+' and load to themselves; skipping migrations by number = skipping them by flag');

// ---- The migrations: numbered 1..n in order, each with its flag, idempotent, interleaved with the normalizations as before
const ids=S.SETTINGS_STEPS.map(s=>s.version?s.version+':'+s.flag:s.id);
assert.deepEqual(ids,['scenes','known-ground','metronome-off','count-in','backing-volume','retired-layer','organ','mixer','1:chromaticDefaultV1','keyboard',
  'instrument-minimums','2:cloudRhodesV1','3:poolOpeningV1','4:feltTapeV1','5:iceVoiceV1'],'the pipeline, in the old loader\'s order');
assert.deepEqual(S.SETTINGS_MIGRATIONS.map(m=>m.version),S.SETTINGS_MIGRATIONS.map((_,i)=>i+1),'numbered 1, 2, 3, … in order');
assert.equal(S.SETTINGS_SCHEMA_VERSION,S.SETTINGS_MIGRATIONS.length);
for(const t of texts){const once=newStored(t);same(once,S.loadSettings(JSON.parse(JSON.stringify(once)),deps),'idempotent '+String(t).slice(0,50));
  for(const m of S.SETTINGS_MIGRATIONS)assert.equal(once[m.flag],true,m.flag+' is set after loading '+String(t).slice(0,40));}
// A version skips the migrations at or below it (and only those): an unflagged save marked at 2 runs 3, 4 and 5 only.
{const saved={schemaVersion:2,root:0,scale:'minorPentatonic',scaleMode:'chromatic',instrument:'organ',world:'cloud',ground:'dark'};
 const r=S.loadSettings(saved,deps);assert.equal(r.scale,'minorPentatonic','1 skipped');assert.equal(r.instrument,'organ','2 skipped');
 assert.equal(r.chromaticDefaultV1,undefined);assert.equal(r.cloudRhodesV1,undefined);assert.equal(r.poolOpeningV1,true,'3 ran');assert.equal(r.iceVoiceV1,true);
 assert.equal('schemaVersion' in r,false,'schemaVersion stays in storage, not in the settings');
 assert.equal(saved.schemaVersion,2,'the stored object is not changed');}
console.log('PASS migrations: 1..'+S.SETTINGS_SCHEMA_VERSION+' in order, interleaved with the normalizations as before, flags kept, idempotent, skipped by number');

// ---- The rename: note.settings first, else vizi-light-v1; every write also writes vizi-light-v1 in the previous
// release's format, so a rollback opens the current settings, and what the previous release saves there is read back.
{const items=new Map([['vizi-light-v1',JSON.stringify({world:'aquarium',ground:'aquarium',bpm:90})]]),writes=[];
 const local={getItem:k=>items.has(k)?items.get(k):null,setItem:(k,v)=>{writes.push(k);items.set(k,v);},removeItem:k=>{writes.push('-'+k);items.delete(k);}};
 const storage=createStorage({local:()=>local});
 assert.equal(storage.read('settings').world,'aquarium','the legacy key is read while note.settings is absent');
 assert.equal(storage.origin('settings'),'legacy');
 const loaded=S.loadSettings(storage.read('settings'),deps);storage.write('settings',loaded,{now:true});
 assert.deepEqual(writes,['vizi-light-v1','note.settings'],'the rollback copy, then note.settings');
 assert.equal(items.get('vizi-light-v1'),JSON.stringify(loaded),'vizi-light-v1 holds the settings as the previous release saved them');
 same(loaded,S.loadSettings(storage.read('settings'),deps),'note.settings now holds the same settings');
 assert.equal(storage.origin('settings'),'current');
 // Rollback: the previous release's own loader (verbatim above) opens the current settings from vizi-light-v1.
 stored=items.get('vizi-light-v1');const rolled=ctx.oldLoad();same(rolled,loaded,'a rollback opens the current settings');
 // It changes the tempo and the scene, and saves as it always did (saveSettings: the settings as JSON).
 rolled.bpm=77;rolled.world='prism';rolled.ground='prism';items.set('vizi-light-v1',JSON.stringify(rolled));
 // Upgrade again: that newer save is read (not the older note.settings) and loads as the old loader would.
 const back=S.loadSettings(storage.read('settings'),deps);
 assert.equal(storage.origin('settings'),'legacy','the previous release\'s save is newer');
 assert.equal(back.bpm,77);assert.equal(back.world,'prism');
 stored=JSON.stringify(rolled);same(ctx.oldLoad(),back,'exactly as the previous release would open it');
 storage.write('settings',back,{now:true});assert.equal(storage.read('settings').bpm,77);assert.equal(storage.origin('settings'),'current');
 // No rollback in between: note.settings is read, whatever vizi-light-v1 held before.
 const later={...back,bpm:101};storage.write('settings',later,{now:true});
 assert.equal(S.loadSettings(storage.read('settings'),deps).bpm,101);assert.equal(storage.origin('settings'),'current');
 stored=items.get('vizi-light-v1');assert.equal(ctx.oldLoad().bpm,101,'and a rollback now would open 101');}
console.log('PASS rename and rollback: vizi-light-v1 read until note.settings exists; every write keeps vizi-light-v1 in the previous release\'s format, so a rollback opens the current settings and a change it saves is read on the next upgrade');
