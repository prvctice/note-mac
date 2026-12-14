import * as T from '../shared-pool/vendor/three.module.js';

// Four practical lights outside the tank, shared by fish, water and surface.
// They have attack/release envelopes: a chord is illumination, never a strobe.
/** One of the four light slots a note claims (colorIndex and releaseLevel appear once a note has used it). */
interface Slot {note:number|null;x:number;y:number;age:number;release:number;held:boolean;strength:number;level:number;colorIndex?:number;releaseLevel?:number}
export function createPerformanceLights(){
  const sources=Array.from({length:4},()=>new T.Vector4(0,0,0,1));
  const colors=Array.from({length:4},()=>new T.Vector3());
  const palette=[new T.Vector3(.42,1.25,.035),new T.Vector3(.025,.62,1.30),new T.Vector3(1.35,.055,.18),new T.Vector3(1.15,.46,.045),new T.Vector3(.33,.15,1.25)];
  const opalPalette=[new T.Vector3(.08,1.6,.012),new T.Vector3(.012,.85,1.45),new T.Vector3(1.7,.018,.17),new T.Vector3(1.7,.43,.012),new T.Vector3(.015,1.2,.46)];
  const slots=Array.from({length:4},():Slot=>({note:null,x:.5,y:.5,age:99,release:99,held:false,strength:0,level:0}));
  let clock=0;
  return {
    uniforms:{neonSources:{value:sources},neonColors:{value:colors},neonPower:{value:0}},
    noteOn(note:number,velocity:number,x:number,y:number){
      let index=slots.findIndex(s=>s.note===note);
      if(index<0){
        const free=slots.map((s,i)=>({s,i})).filter(({s})=>!s.held);
        index=free.length?free.reduce((best,next)=>next.s.level<best.s.level?next:best).i:slots.reduce((best,s,i)=>s.age>slots[best].age?i:best,0);
      }
      const s=slots[index];Object.assign(s,{note,x,y,age:0,release:0,held:true,strength:velocity});
      const pc=((Math.round(Number(note)||60)%12)+12)%12;
      // A curated night palette, with acid green and cyan punctuating the gold.
      s.colorIndex=[0,4,1,2,3,0,1,4,2,1,0,2][pc];colors[index].copy(palette[s.colorIndex]);
    },
    noteOff(note:number){for(const s of slots)if(s.note===note){s.held=false;s.release=0;s.releaseLevel=s.level;}},
    move(note:number,x:number,y:number){for(const s of slots)if(s.note===note){s.x+=(x-s.x)*.18;s.y+=(y-s.y)*.18;}},
    reset(){for(let i=0;i<4;i++){slots[i].held=false;slots[i].level=0;slots[i].strength=0;slots[i].releaseLevel=0;slots[i].note=null;sources[i].z=0;}},
    step(dt:number,aspect:number,power:number,opal=false){clock+=dt;this.uniforms.neonPower.value=power;
      for(let i=0;i<4;i++){
        const s=slots[i];colors[i].copy((opal?opalPalette:palette)[s.colorIndex??0]);s.age+=dt;if(!s.held)s.release+=dt;
        const envelope=(1-Math.exp(-s.age*(opal?2.8:8)))*(.74+.26*Math.exp(-s.age*1.3));
        const target=s.held?s.strength*envelope:(s.releaseLevel||0)*Math.exp(-s.release/(opal?2.6:1));
        s.level+=(target-s.level)*(1-Math.exp(-dt*(target>s.level?9:3)));
        sources[i].set((s.x-.5)*10*aspect*.60,-2.8+s.y*5,s.level,clock+i*1.7);
      }
    },
    get level(){return Math.max(...slots.map(s=>s.level));}
  };
}

/** The uniforms every lit material shares (spread into the light rig, the water and the fish). */
export type PerformanceUniforms=ReturnType<typeof createPerformanceLights>['uniforms'];

export const performanceLighting=`
  uniform vec4 neonSources[4];uniform vec3 neonColors[4];uniform float neonPower;
  vec3 aquariumNeon(vec3 p,float t){
    vec3 radiance=vec3(0.);float down=max(.1,5.15-p.y);
    for(int i=0;i<4;i++){
      vec4 source=neonSources[i];
      vec2 slope=aquariumSurfaceSlope(vec2(source.x,source.y),t);
      vec2 center=source.xy+vec2(.13,-.06)*down+slope*down*.80;
      vec2 q=p.xz-center;
      float width=.90+down*.22;
      float cone=exp(-q.x*q.x/(width*width)-q.y*q.y/(2.4+down*.38));
      float focus=.65+.35*pow(.5+.5*sin(q.x*3.5+q.y*1.6+t*.87+source.w*.07),2.);
      radiance+=neonColors[i]*source.z*cone*focus*exp(-down*.055);
    }
    return radiance*neonPower*4.0;
  }
`;
