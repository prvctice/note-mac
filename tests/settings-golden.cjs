// Golden saved settings: every fixture in tests/fixtures/settings-golden.json (old saves from
// before most migration flags existed up to a modern full save) pins the loaded values,
// accounting for changes to the opening defaults. DEFAULTS, VISUAL_KEYS and the
// scenes applySceneSettings accepts must be the same sets too. Loading now runs through settings.ts (its numbered
// migrations); tests/settings-migrations.cjs compares it with the loader it replaced on a wider corpus.
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const golden=JSON.parse(fs.readFileSync(path.join(__dirname,'fixtures/settings-golden.json'),'utf8'));
// The settings as main.ts builds them (src/core/app-settings.ts): DEFAULTS, VISUAL_KEYS and loadSettings on the context.
const ctx=vm.createContext({localStorage:{getItem:()=>null,setItem(){}},window:{},NoteInstruments:require('../src/audio/audio-instruments.js')});
require('./lib/catalog.cjs')(ctx);require('./lib/core.cjs')(ctx);
require('./lib/app-settings.cjs')(ctx);
const plain=v=>JSON.parse(JSON.stringify(v));
// Keep the original fixtures intact. These were the old opening values in
// saves without a sound or a valid scene. Explicit choices still take priority.
const opening = {metronomeVolume:25, instrument:'piano', world:'murmuration', ground:'murmuration'};
assert.deepEqual(plain(ctx.DEFAULTS), {...golden.defaults,...opening},'DEFAULTS');
function expected({name,saved,loaded}) {
  const result = {metronomeVolume:opening.metronomeVolume, ...loaded, instrument:saved.instrument ?? opening.instrument};
  for (const key of ['world','ground']) {
    if (loaded[key] === golden.defaults[key] && ![saved.world,saved.ground].includes(loaded[key])) result[key]=opening[key];
  }
  // The old Rhodes override hid the original Felt choice from the Felt and Ice migrations.
  if (['old cloud lofi','lofi felt pre'].includes(name))
    Object.assign(result,{reverb:.52,attackMs:8,releaseMs:900,brightness:6200});
  if (name==='lofi felt done')
    Object.assign(result,{instrument:'ice',instrumentSounds:{ice:{attackMs:9,releaseMs:950,brightness:6100,reverb:.5}}});
  return result;
}
assert.deepEqual(plain(ctx.VISUAL_KEYS).slice().sort(),golden.visualKeys.slice().sort(),'VISUAL_KEYS');
for(const f of golden.fixtures)assert.deepEqual(plain(ctx.loadSettings(f.saved)),expected(f),'fixture "'+f.name+'"');
// Loading is stable: a loaded save loads to itself.
for(const f of golden.fixtures)assert.deepEqual(plain(ctx.loadSettings(f.loaded)),{metronomeVolume:opening.metronomeVolume,...f.loaded},'reloading "'+f.name+'"');
// Both names used by the ocean previews reopen on the same scene.
for (const id of ['blue-hour', 'open-water']) {
  const loaded = plain(ctx.loadSettings({world:id, ground:id, blueHourSky:'night',
    cloudRhodesV1:true, poolOpeningV1:true,
    worlds:{'blue-hour':{ground:'blue-hour',blueHourSky:'sun'}, 'open-water':{ground:'open-water'}, pool:{pet:'ball'}}}));
  assert.equal(loaded.world,'blue-hour');
  assert.equal(loaded.ground,'blue-hour');
  assert.equal(loaded.blueHourSky,undefined);
  assert.equal(loaded.worlds['blue-hour']?.blueHourSky,undefined);
  assert.equal(loaded.worlds['open-water'],undefined);
  assert.equal(loaded.worlds.pool.pet,'ball');
  assert.deepEqual(plain(ctx.loadSettings(loaded)),loaded,'stable after migrating '+id);
}
// Zero is an intentional mute. Invalid persisted levels fall back to the quiet default.
for (const level of [0,1,25,39,100,-1,101,NaN,1.5,'100',null]) {
  const loaded = ctx.loadSettings({metronomeVolume:level,metronomeOn:true});
  assert.equal(loaded.metronomeVolume, Number.isInteger(level) && level >= 0 && level <= 100 ? level : 25);
  assert.equal(loaded.metronomeOn,false);
}
// The scenes applySceneSettings accepts: every catalog scene, nothing retired.
const accepted=plain(ctx.NoteScenes.list.map(s=>s.id)).sort();
assert.deepEqual(accepted,golden.whitelist.slice().sort(),'applySceneSettings scenes');
console.log('PASS '+golden.fixtures.length+' golden saves use the current opening defaults and reload to themselves');
