/* Live object/iteration boundary for the shared Rust scene catalog policy.
   The classic catalog owns metadata and original closed-map lookups. */
export interface SceneCatalogSource {
  spec(key:unknown):SceneSettingSpec|undefined;
  scene(id:unknown):CatalogSceneRecord|null;
}
export interface SceneCatalogPolicy {
  readonly backend:'rust';
  clampSetting(key:string,value:unknown):unknown;
  forSceneLooks(merged:SceneSettingsBag,id:string,fn:(look:SceneSettingsBag)=>void):void;
  migrateSettings<S extends SceneSettingsBag>(merged:S,saved:unknown,defaults:Readonly<SceneSettingsBag>):S;
  lookFor(id:unknown,values:SceneSettingsBag|null|undefined):string|null;
  subjectFor(id:unknown,values:SceneSettingsBag|null|undefined):string|null;
}
export type RustSceneCatalogFactory=(source:SceneCatalogSource)=>SceneCatalogPolicy;
export interface RustSceneCatalogCore {
  memory:WebAssembly.Memory;
  note_scene_catalog_version():number;note_scene_catalog_request():number;note_scene_catalog_input(id:number,length:number):number;
  note_scene_catalog_step(id:number):number;note_scene_catalog_output(id:number):number;note_scene_catalog_output_len(id:number):number;note_scene_catalog_request_free(id:number):void;
}
const FUNCTIONS=['note_scene_catalog_version','note_scene_catalog_request','note_scene_catalog_input','note_scene_catalog_step','note_scene_catalog_output','note_scene_catalog_output_len','note_scene_catalog_request_free'] as const;
export function readRustSceneCatalogCore(exports:WebAssembly.Exports):RustSceneCatalogCore {
  for(const name of FUNCTIONS)if(typeof exports[name]!=='function')throw new Error('Rust scene catalog is missing '+name);
  if(!(exports.memory instanceof WebAssembly.Memory))throw new Error('Rust scene catalog is missing its memory.');
  const core=exports as unknown as RustSceneCatalogCore;
  if(core.note_scene_catalog_version()!==1)throw new Error('Rust scene catalog has an unsupported ABI version; rebuild the website.');
  return core;
}
export function installRustSceneCatalog(catalog:NoteScenesApi,make:RustSceneCatalogFactory):void {
  const target=catalog as NoteScenesApi&{installRustPolicy?: (make:RustSceneCatalogFactory)=>void};
  if(typeof target.installRustPolicy!=='function')throw new Error('Rust scene catalog installation hook is missing.');
  target.installRustPolicy(make);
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
  decode(value:Wire):unknown {switch(value.kind){case 'undefined':return undefined;case 'null':return null;case 'bool':return value.value;case 'number':return Number(value.value);case 'text':return(value.value as number[]).map(v=>String.fromCharCode(v)).join('');case 'reference':return this.values[(value.value as {id:number}).id];default:throw new Error('Rust scene catalog returned an unknown host value.');}}
}
function* keys(object:unknown):Generator<string> {for(const key in object as object)yield key;}
export function createRustSceneCatalogBackend(exports:WebAssembly.Exports):RustSceneCatalogFactory {
  const core=readRustSceneCatalogCore(exports),encoder=new TextEncoder(),decoder=new TextDecoder('utf-8',{fatal:true});
  return source=>{
    function run<T>(kind:string,values:Record<string,unknown>,callback?:(look:SceneSettingsBag)=>void):T {
      const refs=new References(),command={kind,value:Object.fromEntries(Object.entries(values).map(([key,value])=>[key,refs.encode(value)]))};
      const request=core.note_scene_catalog_request();if(!request)throw new Error('Rust scene catalog could not allocate a request.');let input:unknown={command};
      const field=(value:unknown):Wire=>reply('value',refs.encode(value)),read=(value:Wire):unknown=>refs.decode(value);
      function effect(action:Wire):Wire {
        const v=action.value as Record<string,Wire>;
        switch(action.kind){
          case 'spec':return field(source.spec(read(action.value as Wire)));
          case 'scene':return field(source.scene(read(action.value as Wire)));
          case 'newObject':return field({});
          case 'get':return field((read(v.object) as Record<PropertyKey,unknown>)[read(v.key) as PropertyKey]);
          case 'set':(read(v.object) as Record<PropertyKey,unknown>)[read(v.key) as PropertyKey]=read(v.value);return none;
          case 'delete':delete (read(v.object) as Record<PropertyKey,unknown>)[read(v.key) as PropertyKey];return none;
          case 'assign':Object.assign(read(v.target) as object,...(v.sources as unknown as Wire[]).map(read));return none;
          case 'number':return field(+(read(action.value as Wire) as number));
          case 'indexOfValue':return field((read(v.spec) as SceneSettingSpec).options!.indexOf(read(v.value)));
          case 'indexOfField':return field((read(v.spec) as SceneSettingSpec).options!.indexOf((read(v.object) as SceneSettingsBag)[read(v.key) as string]));
          case 'indexBeforeLength':return reply('bool',(v.index as unknown as number)<(read(v.length) as number));
          case 'forIn':return field(keys(read(action.value as Wire)));
          case 'next':{const next=(read(action.value as Wire) as Generator<string>).next();return reply('next',next.done?null:refs.encode(next.value));}
          case 'hasOwn':return reply('bool',Object.prototype.hasOwnProperty.call(read(v.object),read(v.key) as PropertyKey));
          case 'forEachSubject':{const scene=read(v.scene) as CatalogSceneRecord,skip=read(v.skip);scene.subject!.options.forEach(function(option){run<void>('subjectOption',{scene,skip,option});});return none;}
          case 'invokeLook':callback!(read(action.value as Wire) as SceneSettingsBag);return none;
          default:throw new Error('Rust scene catalog returned an unknown effect: '+action.kind);
        }
      }
      try{for(;;){const bytes=encoder.encode(JSON.stringify(input)),pointer=core.note_scene_catalog_input(request,bytes.length);new Uint8Array(core.memory.buffer,pointer,bytes.length).set(bytes);if(core.note_scene_catalog_step(request)!==1)throw new Error('Rust scene catalog could not decode a command or host reply.');
        const action=JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,core.note_scene_catalog_output(request),core.note_scene_catalog_output_len(request)))) as Wire;
        if(action.kind==='complete'){const out=action.value as Wire;return (out.kind==='value'?read(out.value as Wire):undefined) as T;}
        if(action.kind==='failed'){const error=action.value as Wire;if(error.kind==='host')throw read(error.value as Wire);throw new Error('Rust scene catalog received an invalid host reply.');}
        if(action.kind!=='effect')throw new Error('Rust scene catalog did not produce an effect.');
        try{input={reply:effect(action.value as Wire)};}catch(error){input={reply:reply('thrown',refs.encode(error))};}
      }}finally{core.note_scene_catalog_request_free(request);}
    }
    return {
      backend:'rust',
      clampSetting:(key,value)=>run('clamp',{key,value}),
      forSceneLooks:(merged,id,fn)=>run('forSceneLooks',{merged,id},fn),
      migrateSettings:(merged,saved,defaults)=>run('migrate',{merged,saved,defaults}),
      lookFor:(scene,values)=>run('lookFor',{scene,values}),
      subjectFor:(scene,values)=>run('subjectFor',{scene,values}),
    };
  };
}
