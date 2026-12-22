import type {SceneRegistryLoadHost,SceneRegistryScene} from '../../src/core/scene-registry.js';
import {filmStage} from '../../src/core/film.js';
import {createGLContext,type GLContext} from '../gl/context.js';
import {fitSurface} from '../gl/surface.js';
import {reception} from './response.js';
import {Reels} from './reels.js';
import {renderer} from './renderer.js';

export function create(host: SceneRegistryLoadHost, outputLevel: ()=>number = ()=>0): SceneRegistryScene {
  const {canvas}=host;
  const music=reception(),reels=new Reels();
  let ctx: GLContext|null=null, lens: ReturnType<typeof renderer>|undefined;
  let active=false,disposed=false;
  let seconds=0,printed=0;
  function build(){
    if(disposed||host.signal?.aborted)return;
    ctx?.dispose();
    ctx=createGLContext(canvas,{onRestored:host.contexts==='replace'?undefined:build});
    if(!ctx)throw Error('Blue Hour needs WebGL 2.');
    try{lens=renderer(ctx);}catch(e){ctx.dispose();throw e;}
  }
  function dispose(){
    if(disposed)return;
    disposed=true;active=false;
    host.signal?.removeEventListener('abort',dispose);
    music.clear(); reels.dispose();ctx?.dispose();lens=undefined;
  }
  host.signal?.addEventListener('abort',dispose,{once:true});
  return {
    ready:reels.ready.then(build).catch(e=>{dispose();throw e;}),
    setActive(on){
      active=on&&!disposed;
      canvas.style.display=active?'block':'none';
      if(!active){reels.pause();music.clear();lens?.reset();}
    },
    noteOn(note){
      if(!active)return;
      music.on(note);
    },
    noteOff(midi){music.off(midi);},
    prepareFilmFrame:t=>reels.prepare(t),
    filmFrame:()=>printed,
    frame(delta){
      if(!active||!lens||ctx?.lost)return;
      const filming=!!filmStage()?.active;
      if(!filming)reels.live();
      if(reels.layers.some(l=>l.current.video.readyState<2))return;
      const dt=Number.isFinite(delta)?Math.max(0,Math.min(delta,.1)):0;
      const level=filming?0:Math.max(0,outputLevel()||0);
      const interference=music.step(dt,level);
      seconds+=dt;
      fitSurface(canvas,{cap:2,maxMegapixels:2.4,scale:host.quality.scale});
      lens.draw(reels,seconds,dt,interference,music.lines);
      printed++;
    },
    stats:{
      gl:()=>ctx?.counts(),seconds:()=>seconds,source:()=>reels.source(),blend:()=>lens?.mix()[1]??0,
      mix:()=>lens?.mix(),breaks:music.breaks,interference:music.interference,hits:music.hits,attack:music.attack,
      channels:()=>lens?.channels(),uploads:()=>lens?.channels().reduce((a,b)=>a+b,0)??0,
      times:()=>reels.times(),overlap:()=>reels.layers.every(l=>l.current.video.readyState>=2)
    },
    dispose
  };
}
