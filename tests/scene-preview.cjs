const assert=require('node:assert/strict');
const vm=require('node:vm');
// Galaxy's looks (scenes/galaxy/looks.ts, emitted beside it).
const {PRESETS}=require('../scenes/galaxy/looks.js');
let saved=null,renders=0;
const context=vm.createContext({window:{},SETTINGS_KEY:'preview-test',sharedPoolRequested:true,ctrl:{},NoteInstruments:require('../src/audio/audio-instruments.js'),
 localStorage:{getItem:()=>saved,setItem:(_,v)=>saved=v},
 applyGround(){renders++;},ensureDucks(){},refreshControls(){},
 visualWorld(){return ['pool','prism','overflow','garden','aquarium','signal','passage','constellation'].includes(context.settings.ground)?context.settings.ground:'cloud';}
});
require('./lib/catalog.cjs')(context);
require('./lib/core.cjs')(context);
// The settings as main.ts boots them, and the facade's scene calls (sceneWorld, getSceneSettings, applySceneSettings),
// which main.ts hands to src/core/app-settings.ts's scene switch.
const host=require('./lib/app-settings.cjs')(context).facade;
// Start with a deliberate selection so resetting to the default Piano fails this test.
context.settings.instrument='rhodes';
const before=JSON.stringify(context.settings);
const draft=host.getSceneSettings('prism');
draft.prismMaterial='gold';draft.prismLighting='noir';
assert.equal(JSON.stringify(context.settings),before,'browsing and editing a draft must not mutate active settings');
assert.equal(renders,0,'browsing must not activate a renderer');
assert.equal(host.getSceneSettings('prism').prismMaterial,'metal','discarded drafts must not be saved');
host.applySceneSettings('prism',draft);
assert.equal(host.sceneWorld,'prism');
assert.equal(context.settings.prismMaterial,'gold');
assert.equal(context.settings.prismLighting,'noir');
// The patch a Galaxy look applies: the preset's look, visual keys only.
const pop=PRESETS.find(p=>p.id==='pop'),cloud=host.getSceneSettings('cloud');
Object.assign(cloud,{preset:'pop',colorMode:pop.colorMode,mono:false,glyph:false,trace:0},Object.fromEntries(Object.entries(pop.values).filter(([k])=>context.VISUAL_KEYS.includes(k))));
assert.equal(cloud.preset,'pop');assert.ok(cloud.colorMode);
assert.equal(host.sceneWorld,'prism','preparing a preset must not switch the scene');
host.applySceneSettings('cloud',cloud);
assert.equal(host.sceneWorld,'cloud');assert.equal(context.settings.preset,'pop');
assert.equal(host.getSceneSettings('prism').prismMaterial,'gold','applied scene options persist across switches');
assert.equal(context.settings.instrument,'rhodes','visual drafts preserve audio settings');
console.log('PASS scene browsing: isolated drafts, explicit activation, preset preparation, saved options and unchanged audio');

host.applySceneSettings('overflow',{...host.getSceneSettings('overflow'),overflowContent:'balls'});
assert.equal(host.sceneWorld,'overflow');
assert.equal(context.settings.overflowContent,'balls');
host.applySceneSettings('pool',host.getSceneSettings('pool'));
assert.equal(host.getSceneSettings('overflow').overflowContent,'balls');

const beforeRetired=JSON.stringify(context.settings);
host.applySceneSettings('paper',host.getSceneSettings('paper'));
host.applySceneSettings('sketch',host.getSceneSettings('sketch'));
assert.equal(JSON.stringify(context.settings),beforeRetired,'retired Paper and Impression worlds are not applied');
console.log('PASS retired Paper and Impression worlds are rejected');

// Living Garden has no choices (the owner, 2026-11-14): its look is fixed at Breeze whatever is applied.
host.applySceneSettings('garden',{...host.getSceneSettings('garden'),gardenRain:.48,gardenSoftness:.9,gardenBreeze:.2});
assert.equal(host.sceneWorld,'garden');
host.applySceneSettings('pool',host.getSceneSettings('pool'));
assert.equal(host.getSceneSettings('garden').gardenRain,.16);
assert.equal(host.getSceneSettings('garden').gardenSoftness,.14);
assert.equal(host.getSceneSettings('pool').gardenRain,.16);
console.log('Living Garden keeps its one look.');

host.applySceneSettings('aquarium',{...host.getSceneSettings('aquarium'),aquariumLook:'opal',aquariumGlass:.8,aquariumStretch:.9,aquariumPace:.3});
assert.equal(host.sceneWorld,'aquarium');
host.applySceneSettings('pool',host.getSceneSettings('pool'));
assert.equal(host.getSceneSettings('aquarium').aquariumLook,'opal');
assert.equal(host.getSceneSettings('pool').aquariumLook,'opal');
assert.equal(host.getSceneSettings('aquarium').aquariumGlass,.8);
assert.equal(host.getSceneSettings('aquarium').aquariumStretch,.9);
assert.equal(host.getSceneSettings('aquarium').aquariumPace,.3);
assert.equal(host.getSceneSettings('pool').aquariumGlass,0);
assert.equal(context.settings.instrument,'rhodes');
console.log('PASS Aquarium isolated settings and unchanged instrument.');

host.applySceneSettings('signal',{...host.getSceneSettings('signal'),signalBreakup:.95,signalMemory:.9,signalTape:.85,signalMode:'terminal'});
assert.equal(host.sceneWorld,'signal');
host.applySceneSettings('pool',host.getSceneSettings('pool'));
// Signal has no choices (the owner, 2026-11-14): its look stays Liquid whatever is applied.
assert.equal(host.getSceneSettings('signal').signalBreakup,.78);
assert.equal(host.getSceneSettings('signal').signalMode,'flow');
assert.equal(host.getSceneSettings('signal').signalTape,.6);
assert.equal(host.getSceneSettings('pool').signalTape,.6);
assert.equal(host.getSceneSettings('pool').signalBreakup,.78);
assert.equal(context.settings.instrument,'rhodes');
console.log('PASS Signal isolated treatment settings, scene switching and unchanged instrument.');

host.applySceneSettings('passage',{...host.getSceneSettings('passage'),passageShutter:.8,passagePace:.3,passageFilm:.4,passageStock:'sodium'});
assert.equal(host.sceneWorld,'passage');
host.applySceneSettings('pool',host.getSceneSettings('pool'));
assert.equal(host.getSceneSettings('passage').passageStock,'sodium');
assert.equal(host.getSceneSettings('passage').passageShutter,.8);
assert.equal(host.getSceneSettings('pool').passageStock,'metro');
assert.equal(context.settings.instrument,'rhodes');
console.log('PASS Night Passage independent film settings and unchanged instrument.');

host.applySceneSettings('constellation',{...host.getSceneSettings('constellation'),constellationGlow:.9,constellationDensity:.2,constellationRotation:.8,constellationStock:'phosphor',constellationPattern:'shells'});
assert.equal(host.sceneWorld,'constellation');
host.applySceneSettings('pool',host.getSceneSettings('pool'));
assert.equal(host.getSceneSettings('constellation').constellationGlow,.9);
assert.equal(host.getSceneSettings('constellation').constellationDensity,.2);
assert.equal(host.getSceneSettings('constellation').constellationStock,'phosphor');
assert.equal(host.getSceneSettings('constellation').constellationPattern,'shells');
assert.equal(host.getSceneSettings('pool').constellationGlow,.75);
assert.equal(context.settings.instrument,'rhodes');
console.log('PASS Constellation independent settings and unchanged instrument.');

