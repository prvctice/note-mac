/* Browser object/catalog boundary for Rust's settings model and scene switches.
   Host callbacks, references and JS iteration/serialization stay local; the
   application rules and ordered instrument defaults are shared Rust data. */
import {loadSettings,parseSettings} from './settings.js';
import type {SettingsDeps,SavedSettings} from './settings.js';
import type {AppSettings,AppSettingsBackend,InstrumentDefaults,SettingsModel,SettingsModelHost,SceneSwitch,SceneSwitchHost} from './app-settings.js';
export interface RustAppSettingsCore {
  memory:WebAssembly.Memory;
  note_app_settings_version():number;note_app_settings_request():number;note_app_settings_input(id:number,length:number):number;
  note_app_settings_step(id:number):number;note_app_settings_output(id:number):number;note_app_settings_output_len(id:number):number;note_app_settings_request_free(id:number):void;
}
const FUNCTIONS=['note_app_settings_version','note_app_settings_request','note_app_settings_input','note_app_settings_step','note_app_settings_output','note_app_settings_output_len','note_app_settings_request_free'] as const;
export function readRustAppSettingsCore(exports:WebAssembly.Exports):RustAppSettingsCore {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust application settings are missing '+name);
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust application settings are missing their memory.');
  const core=exports as unknown as RustAppSettingsCore;
  if(core.note_app_settings_version()!==1)throw new Error('Rust application settings have an unsupported ABI version; rebuild the website.');
  return core;
}
type Wire={kind:string;value?:unknown};
const none:Wire={kind:'none'},reply=(kind:string,value:unknown):Wire=>({kind,value});
class References {
  private readonly values:unknown[]=[];
  private readonly ids=new Map<unknown,number>();
  encode(value:unknown):Wire {
    if(value===undefined)return {kind:'undefined'};if(value===null)return {kind:'null'};
    if(typeof value==='boolean')return reply('bool',value);
    if(typeof value==='number')return reply('number',Object.is(value,-0)?'-0':String(value));
    if(typeof value==='string')return reply('text',Array.from({length:value.length},(_,i)=>value.charCodeAt(i)));
    let id=this.ids.get(value);if(id===undefined){id=this.values.push(value)-1;this.ids.set(value,id);}return reply('reference',{id,truthy:!!value});
  }
  decode(value:Wire):unknown {switch(value.kind){case 'undefined':return undefined;case 'null':return null;case 'bool':return value.value;case 'number':return Number(value.value);case 'text':return(value.value as number[]).map(v=>String.fromCharCode(v)).join('');case 'reference':return this.values[(value.value as {id:number}).id];case 'list':return(value.value as Wire[]).map(v=>this.decode(v));case 'object':return Object.fromEntries((value.value as [string,Wire][]).map(([k,v])=>[k,this.decode(v)]));default:throw new Error('Rust application settings returned an unknown value.');}}
}
function objectEffect(action:Wire,refs:References):Wire|undefined {
  const read=(value:Wire):unknown=>refs.decode(value),field=(value:unknown):Wire=>reply('value',refs.encode(value));
  switch(action.kind){
    case 'newObject':return field({});
    case 'get':{const v=action.value as {object:Wire;key:Wire};return field((read(v.object) as Record<PropertyKey,unknown>)[read(v.key) as PropertyKey]);}
    case 'set':{const v=action.value as {object:Wire;key:Wire;value:Wire};(read(v.object) as Record<PropertyKey,unknown>)[read(v.key) as PropertyKey]=read(v.value);return none;}
    case 'assign':{const v=action.value as {target:Wire;sources:Wire[]};Object.assign(read(v.target) as object,...v.sources.map(read));return none;}
  }
}
/** Rust's answer to a scene switch asked for while another one applies. */
const BUSY=Symbol('scene switch busy');
export function createRustAppSettingsBackend(exports:WebAssembly.Exports):AppSettingsBackend {
  const core=readRustAppSettingsCore(exports),encoder=new TextEncoder(),decoder=new TextDecoder('utf-8',{fatal:true});
  type Handler=(action:Wire,refs:References)=>Wire;
  function run<T>(command:Wire,refs=new References(),handler?:Handler):T {
    const request=core.note_app_settings_request();if(!request)throw new Error('Rust application settings could not allocate a request.');let input:unknown={command};
    try{for(;;){const bytes=encoder.encode(JSON.stringify(input)),pointer=core.note_app_settings_input(request,bytes.length);new Uint8Array(core.memory.buffer,pointer,bytes.length).set(bytes);if(core.note_app_settings_step(request)!==1)throw new Error('Rust application settings could not decode a command or host reply.');
      const action=JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,core.note_app_settings_output(request),core.note_app_settings_output_len(request)))) as Wire;
      if(action.kind==='complete'){const out=action.value as Wire;if(out.kind==='busy')return BUSY as T;if(out.kind==='value')return refs.decode(out.value as Wire) as T;if(out.kind==='model'){const v=out.value as {defaults:Wire;visualKeys:Wire};return {defaults:refs.decode(v.defaults),visualKeys:refs.decode(v.visualKeys)} as T;}return out.value as T;}
      if(action.kind==='failed'){const error=action.value as Wire;if(error.kind==='host')throw refs.decode(error.value as Wire);throw new Error('Rust application settings received an invalid host reply.');}
      if(action.kind!=='effect')throw new Error('Rust application settings did not produce an effect.');
      try{const effect=action.value as Wire;input={reply:objectEffect(effect,refs)??handler!(effect,refs)};}catch(error){input={reply:reply('thrown',refs.encode(error))};}
    }}finally{core.note_app_settings_request_free(request);}
  }
  const instrumentDefaults=run<InstrumentDefaults>({kind:'defaults'});
  // Default monitor gain. Preserve saved listening levels independently of the track faders.
  if((globalThis as {__TAURI__?:unknown}).__TAURI__)instrumentDefaults.volume=1;
  function createModel(host:SettingsModelHost):SettingsModel {
    const catalog=host.catalog;
    const effect:Handler=(action,refs)=>{
      const read=(value:Wire):unknown=>refs.decode(value),field=(value:unknown):Wire=>reply('value',refs.encode(value));
      switch(action.kind){
        case 'catalogDefaults':return field(catalog.settingDefaults());
        case 'instrumentDefaults':return field(instrumentDefaults);
        case 'catalogKeys':return field(catalog.settingKeys());
        case 'concat':{const v=action.value as {keys:Wire;suffix:Wire};return field((read(v.keys) as string[]).concat(read(v.suffix) as string));}
        case 'byId':return field(catalog.byId(read(action.value as Wire) as string));
        case 'roundTripSnapshot':return field(parseSettings(JSON.stringify(read(action.value as Wire))));
        case 'storageRead':return field(host.storage.read('settings'));
        case 'schemaLoad':return field(loadSettings(read(action.value as Wire) as SavedSettings,schema()));
        case 'forEachProjection':{const v=action.value as {source:Wire;result:Wire},source=read(v.source),result=read(v.result);visualKeys.forEach(function(key){const child=new References();run<void>({kind:'projectField',value:{source:child.encode(source),result:child.encode(result),key:child.encode(key)}},child,effect);});return none;}
        case 'catalogFixed':return field(catalog.fixedSettings());
        default:throw new Error('Rust application settings returned an unknown model effect: '+action.kind);
      }
    };
    const {defaults,visualKeys}=run<{defaults:AppSettings;visualKeys:string[]}>({kind:'createModel'},new References(),effect);
    const withValue=<T,>(kind:string,value:unknown):T=>{const refs=new References();return run<T>({kind,value:refs.encode(value)},refs,effect);};
    function schema():SettingsDeps{return {
      defaults,
      migrateScenes:function(merged,saved,d){return catalog.migrateSettings(merged,saved,d);},
      normalizeMixer:function(mixer){return host.normalizeMixer(mixer);},
      applyMinimums:function(s){return host.applyMinimums(s);},
      isGround:function(g){return withValue<boolean>('ground',g);},
    };}
    return {defaults,visualKeys,schema,load:snapshot=>withValue<AppSettings>('load',snapshot),snapshot:source=>withValue<SceneSettingsBag>('snapshot',source),backend:'rust'};
  }
  function createSwitch(host:SceneSwitchHost):SceneSwitch {
    const {catalog,model}=host;
    const effect:Handler=(action,refs)=>{
      const read=(value:Wire):unknown=>refs.decode(value),field=(value:unknown):Wire=>reply('value',refs.encode(value));
      switch(action.kind){
        case 'byId':return field(catalog.byId(read(action.value as Wire) as string));
        case 'welcome':return field(host.welcome());
        case 'stopWelcome':(read(action.value as Wire) as {stop():void}).stop();return none;
        case 'settings':return field(host.settings());
        case 'visualWorld':return field(host.visualWorld());
        case 'modelSnapshot':return field(model.snapshot(read(action.value as Wire) as SceneSettingsBag));
        case 'modelDefaultsSnapshot':return field(model.snapshot(model.defaults));
        case 'captureSnapshot':return field(model.snapshot);
        case 'modelDefaults':return field(model.defaults);
        case 'invokeSnapshot':{const v=action.value as {method:Wire;source:Wire};return field(Reflect.apply(read(v.method) as SettingsModel['snapshot'],model,[read(v.source)]));}
        case 'forEachDraft':{const v=action.value as {settings:Wire;draft:Wire},settings=read(v.settings),draft=read(v.draft);model.visualKeys.forEach(function(key){const child=new References();run<void>({kind:'applyField',value:{settings:child.encode(settings),draft:child.encode(draft),key:child.encode(key)}},child,effect);});return none;}
        case 'settingSpec':return field(catalog.settingSpec(read(action.value as Wire) as string));
        case 'clamp':{const v=action.value as {key:Wire;draft:Wire},key=read(v.key) as string;return field(catalog.clampSetting(key,(read(v.draft) as SceneSettingsBag)[key]));}
        case 'catalogFixed':return field(catalog.fixedSettings());
        case 'save':host.save();return none;
        case 'applyGround':host.applyGround();return none;
        case 'ensureDucks':host.ensureDucks();return none;
        case 'refresh':host.refreshControls();return none;
        default:throw new Error('Rust application settings returned an unknown scene effect: '+action.kind);
      }
    };
    // Rust lets one switch apply at a time. One asked for from inside another's save, ground or refresh callback is
    // answered busy and waits here, in order, until the switch that holds the turn has finished; a failed switch drops
    // the ones waiting behind it.
    const waiting:Array<()=>unknown>=[];
    function turn(start:()=>unknown):void {
      try{if(start()===BUSY){waiting.push(start);return;}while(waiting.length)waiting.shift()!();}catch(error){waiting.length=0;throw error;}
    }
    return {
      switchWorld(world,automatic){turn(()=>{const refs=new References();return run<unknown>({kind:'switch',value:{world:refs.encode(world),automatic:refs.encode(automatic)}},refs,effect);});},
      getSceneSettings(world){const refs=new References();return run<SceneSettingsBag>({kind:'getScene',value:refs.encode(world)},refs,effect);},
      applySceneSettings(world,draft){turn(()=>{const refs=new References();return run<unknown>({kind:'apply',value:{world:refs.encode(world),draft:refs.encode(draft)}},refs,effect);});},backend:'rust',
    };
  }
  return {instrumentDefaults,createModel,createSwitch};
}
