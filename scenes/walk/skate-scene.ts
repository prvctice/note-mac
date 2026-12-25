/* The walk renderer: the Dance Floor stage, with the dancer cast or the disco balls. (The internal Skate names stay
   for saved settings and the scene table.) */
import type * as THREE from '../shared-pool/vendor/three.module.js';
import type {Note,OverflowStats} from '../overflow/overflow-scene.js';
type Three=typeof import('../shared-pool/vendor/three.module.js');
/** The walk settings the stage picker reads (which ground, and the Dance Floor content). */
export interface WalkSettings {ground?:string;walkMode?:string;overflowContent?:string}
type Mode='overflow'|'balls';
/** A built stage (buildOverflow, with or without the balls) as the walk drives it. */
interface Engine {ready?:Promise<unknown>;activate?():void;noteOn?(midi:number,note:Note):void;release():void;frame(dt:number):void}
type BuildArgs=[three:Three,renderer:THREE.WebGLRenderer,getNotes:()=>Map<number,Note>,stats:OverflowStats,getSettings:(()=>WalkSettings)|undefined];
  function create(canvas:HTMLCanvasElement,getNotes:()=>Map<number,Note>,getSettings?:()=>WalkSettings){
    let active=false,engine:Engine|null=null,error:string|null=null,three:Three|null=null,builders:Record<Mode,(...args:BuildArgs)=>Engine>|null=null,renderer:THREE.WebGLRenderer|null=null,disposed=false;
    const engines:Partial<Record<Mode,Engine>>={},pendingAttacks:[number,Note][]=[];
    const stats:OverflowStats={ready:false,attacks:0,objects:0,held:0,draws:0};
    // The picture governor's scale (setRenderScale): each stage's activate() sets its own pixel ratio; under strain it is
    // multiplied by the scale. At 1 nothing is applied (the stage's own ratio, exactly as before).
    let renderScale=1;
    const applyScale=()=>{if(renderer&&renderScale!==1)renderer.setPixelRatio(renderer.getPixelRatio()*renderScale);};
    // ready rejects when the scene cannot load; the scene registry reports it (one notice for every scene).
    const ready=Promise.all([import('../shared-pool/vendor/three.module.js'),import('../overflow/overflow-scene.js?v=10')]).then(([T,overflow])=>{
      if(disposed)return;
      three=T;builders={overflow:overflow.buildOverflow,balls:(...args:BuildArgs)=>overflow.buildOverflow(...args,true)};
      renderer=new T.WebGLRenderer({canvas,antialias:true,alpha:false});
      renderer.outputColorSpace=T.SRGBColorSpace;stats.ready=true;
    }).catch(e=>{error=String(e);throw e;});
    ready.catch(()=>{});
    // The stage the settings ask for, made on first use.
    const stage=()=>{
      const mode=getSettings?.()?.overflowContent==='balls'?'balls':'overflow';
      if(engine!==engines[mode]||!engine){
        engine?.release();
        if(!engines[mode])engines[mode]=builders![mode](three!,renderer!,getNotes,stats,getSettings);
        engine=engines[mode]!;engine.activate?.();applyScale();
      }
      return engine;
    };
    return {ready,
    // A film draws faster than the dancers load: no frame is drawn before they are here.
    async prepareFilmFrame(){await ready;if(active&&three)await stage().ready;},
    noteOn(midi:number,note:Note){if(active){pendingAttacks.push([midi,note]);if(pendingAttacks.length>64)pendingAttacks.shift();}},setActive(v:boolean){active=v;if(!v)pendingAttacks.length=0;canvas.style.display=v?'block':'none';if(!v&&engine)engine.release();},frame(dt:number){
      if(!active||!three)return;
      const engine=stage();
      for(const [midi,note] of pendingAttacks)engine.noteOn?.(midi,note);pendingAttacks.length=0;
      engine.frame(Math.min(Math.max(dt,0),.05));
    },
    // The picture governor (src/core/scene-quality.ts): the stage's ratio again, times the scale.
    setRenderScale(scale:number){const next=Math.min(1,Math.max(.25,Number(scale)||1));if(next===renderScale)return;renderScale=next;if(engine){engine.activate?.();applyScale();}},
    // Releases the renderer and its context; the host replaces the canvas.
    dispose(){disposed=true;active=false;pendingAttacks.length=0;engine?.release();engine=null;three=null;if(renderer){renderer.dispose();renderer.forceContextLoss();renderer=null;}},
    get stats(){return {...stats,error};}};
  }
export const NoteSkate = {create};
