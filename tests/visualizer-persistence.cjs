const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
// The instrument's settings as main.ts builds and boots them (src/core/app-settings.ts): tests/lib/app-settings.cjs puts
// settings, loadSettings, saveSettings and switchWorld on the context.
const appSettings = require('./lib/app-settings.cjs');
let saved = null;
const NoteInstruments = require('../src/audio/audio-instruments.js');
const context = vm.createContext({
  SETTINGS_KEY: 'test', NoteInstruments,
  localStorage: {getItem: () => saved, setItem: (_, value) => { saved = value; }},
  applyGround() {}, refreshControls() {},
  visualWorld() { return ['pool','prism','overflow','garden','aquarium','signal','constellation','murmuration','blue-hour','static','halation'].includes(context.settings.ground) ? context.settings.ground : 'cloud'; }
});
require('./lib/catalog.cjs')(context);
require('./lib/core.cjs')(context);
appSettings(context);
assert.equal(context.settings.prismLighting, 'warm');
assert.equal(context.settings.prismObject, 'logo');
assert.equal(context.settings.instrument, 'piano');
assert.equal(context.settings.world, 'murmuration');
assert.equal(context.settings.ground, 'murmuration');
assert.equal(context.settings.pet, 'beams');
assert.equal(context.settings.ducks, true);
vm.runInContext("switchWorld('prism');", context);
assert.equal(context.settings.prismLighting, 'warm');
assert.equal(context.settings.prismObject, 'logo');
vm.runInContext("switchWorld('cloud');", context);
assert.equal(context.visualWorld(), 'cloud', 'unvisited Cloud must not inherit Pool ground');
saved=JSON.stringify({cloudRhodesV1:true,world:'cloud',ground:'dark',worlds:{prism:{prismObject:'logo',prismLighting:'daylight'}}});
vm.runInContext('settings = loadSettings();', context);
assert.equal(context.settings.world, 'cloud', 'a saved scene is preserved even without legacy migration flags');
assert.equal(context.settings.worlds.prism.prismLighting, 'warm');
vm.runInContext("switchWorld('cloud'); settings = loadSettings();", context);
assert.equal(context.visualWorld(), 'cloud', 'later user scene choice persists');
assert.equal(context.settings.root, 0);
assert.equal(context.settings.scale, 'chromatic');
assert.equal(context.settings.scaleMode, 'chromatic');
saved = JSON.stringify({root:0,scale:'minorPentatonic',scaleMode:'chromatic'});
vm.runInContext('settings = loadSettings();', context);
assert.equal(context.settings.scale, 'chromatic', 'old opening scale migrates');
context.settings.scale = 'minorPentatonic';
vm.runInContext('saveSettings(); settings = loadSettings();', context);
assert.equal(context.settings.scale, 'minorPentatonic', 'later deliberate scale choices persist');
saved = JSON.stringify({root:5,scale:'major',scaleMode:'scale'});
vm.runInContext('settings = loadSettings();', context);
assert.equal(context.settings.root, 5);
assert.equal(context.settings.scale, 'major');
assert.equal(context.settings.scaleMode, 'scale');
for (const world of ['prism', 'overflow', 'pool', 'cloud', 'signal', 'aquarium', 'constellation', 'garden', 'blue-hour', 'static', 'halation', 'overflow', 'prism']) {
  vm.runInContext(`switchWorld('${world}')`, context);
  vm.runInContext('settings = loadSettings();', context);
  assert.equal(context.visualWorld(), world, `normal startup must preserve ${world}`);
}
context.settings.prismLighting = 'noir';
vm.runInContext('saveSettings(); settings = loadSettings();', context);
assert.equal(context.settings.prismLighting, 'noir', 'explicit lighting choice persists');
context.settings.prismMaterial = 'glass';
vm.runInContext("saveSettings(); switchWorld('overflow'); switchWorld('prism'); settings = loadSettings();", context);
assert.equal(context.settings.prismMaterial, 'glass', 'material survives scene switches and reload');
context.settings.keyboardLayout = 'continuous';
vm.runInContext('saveSettings(); settings = loadSettings();', context);
assert.equal(context.settings.keyboardLayout, 'standard', 'legacy layout migrates to Standard');
console.log('PASS: saved visualizers survive reloads (Pool loads only when it is the scene: tests/pool-lazy.mjs); Aquarium and Prism Logo/Night defaults and explicit lighting persist.');

// The first load of a page (main.ts's boot) on a saved legacy scene.
const legacyContext = vm.createContext({SETTINGS_KEY:'test',NoteInstruments,localStorage:{getItem:()=>JSON.stringify({cloudRhodesV1:true,world:'cloud',ground:'dark'}),setItem(){}}});
require('./lib/core.cjs')(legacyContext);
require('./lib/catalog.cjs')(legacyContext);
appSettings(legacyContext);
assert.equal(legacyContext.settings.world, 'cloud', 'first script initialization preserves a saved legacy scene');

// Ink (and its old name Paper) and Impression are retired: the core's scene migration reopens their
// saves on the default visual, Murmuration, and drops their remembered settings (tests/desktop-ui/visual-retired.mjs).
const catalog={};vm.runInNewContext(fs.readFileSync(require('node:path').join(__dirname,'../src/core/scene-catalog.js'),'utf8'),catalog);
for(const [old,live,ground] of [['paper','murmuration','murmuration'],['ink','murmuration','murmuration'],['sketch','murmuration','murmuration']]){
 saved=JSON.stringify({...context.settings,ground:old,world:old,sketchRain:1.3,sketchSubject:'lilies',paperMotion:1.2,worlds:{[old]:{ground:old}}});
 vm.runInContext('settings = loadSettings();',context);
 assert.equal(context.settings.ground,ground,old+' saves reopen '+live);
 assert.equal(context.settings.world,live);
 assert.equal(context.visualWorld(),live);
 assert.ok(catalog.NoteScenes.byId(context.settings.world),old+' migrates to a live catalog scene');
 if(old!=='sketch')assert.equal((context.settings.worlds||{})[old],undefined,old+"'s remembered settings go");
}
assert.equal(catalog.NoteScenes.resolve('paper'),null,'?scene=paper is ignored');
assert.equal(catalog.NoteScenes.resolve('sketch'),null,'?scene=sketch is ignored');
console.log('PASS retired Ink, Paper and Impression saves reopen Murmuration');

// Nature (skate) is not a scene: a save on it reopens the default scene, Murmuration, and its settings go.
// A Dance Floor save from when the Dance Floor was Nature's walk mode still opens the Dance Floor.
for(const previous of ['neighborhood','nature','overflow']){
 saved=JSON.stringify({ground:'skate',world:'skate',walkMode:previous,trekCharacter:'dog',trekTime:'night',trekWeather:'rain',trekStyle:'natural',walkSpeed:.3,worlds:{skate:{trekTime:'night',walkMode:previous}}});
 vm.runInContext('settings = loadSettings();',context);
 const dance=previous==='overflow';
 assert.equal(context.settings.ground,dance?'overflow':'murmuration',previous+' walk saves reopen '+(dance?'the Dance Floor':'Murmuration'));
 assert.equal(context.settings.world,dance?'overflow':'murmuration');
 assert.ok(catalog.NoteScenes.byId(context.settings.world),'a Nature save opens a live catalog scene');
 assert.equal(context.settings.walkMode,dance?'overflow':'nature');
 assert.equal(context.settings.worlds.skate,undefined,'Nature\'s remembered settings go');
 for(const key of ['trekCharacter','trekTime','trekWeather','trekStyle','walkSpeed'])assert.equal(context.settings[key],undefined,key+' goes with Nature');
}
assert.equal(catalog.NoteScenes.resolve('skate'),null,'?scene=skate is ignored');
assert.equal(catalog.NoteScenes.resolve('nature'),null,'?scene=nature is ignored');
console.log('PASS Nature saves reopen Murmuration (Dance Floor saves from its walk mode open the Dance Floor)');

for (const retired of ['spectrum','liquid']) {
  saved = JSON.stringify({...context.settings, world:retired, ground:retired, worlds:{[retired]:{ground:retired}}});
  vm.runInContext('settings = loadSettings();', context);
  assert.equal(context.settings.ground,'murmuration');
  assert.equal(context.settings.worlds[retired],undefined);
}
console.log('PASS removed scenes reopen Murmuration');

for(const old of ['ghost','city','tokyo','transmission','short1','short6','water','glass','flowers','stilllife']){
 saved=JSON.stringify({signalSource:old,worlds:{signal:{signalSource:old,signalBreakup:.92}}});
 vm.runInContext('settings = loadSettings();',context);
 assert.equal(context.settings.signalSource,'portfolio');
 assert.equal(context.settings.worlds.signal.signalSource,'portfolio');
 assert.equal(context.settings.worlds.signal.signalBreakup,.92);
}
saved=JSON.stringify({signalSource:'portfolio',worlds:{signal:{signalSource:'portfolio'}}});
vm.runInContext('settings = loadSettings();',context);
assert.equal(context.settings.signalSource,'portfolio');
assert.equal(context.settings.worlds.signal.signalSource,'portfolio');
console.log('PASS Signal plays the mixed reel only; every older source selection reopens on it.');
