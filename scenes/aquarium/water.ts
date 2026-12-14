import * as T from '../shared-pool/vendor/three.module.js';
import {waterProjection} from './refraction.js?v=optical40';
import {performanceLighting} from './performance.js?v=optical40';
import {lighting} from './lighting.js?v=optical40';
import type {PerformanceUniforms} from './performance.js';

// Fine suspended matter gives the water a scale without becoming bubbles.
export function createWater(performanceUniforms:Partial<PerformanceUniforms>={}){
  const scene=new T.Scene();
  let seed=7193;const random=()=>{seed=(1664525*seed+1013904223)>>>0;return seed/4294967296;};
  const count=360,positions=new Float32Array(count*3),sizes=new Float32Array(count),phases=new Float32Array(count);
  for(let i=0;i<count;i++){positions.set([(random()-.5)*26,(random()-.5)*10,-4+random()*7],i*3);sizes[i]=.4+random()*1.3;phases[i]=random()*6.28;}
  const geometry=new T.BufferGeometry();geometry.setAttribute('position',new T.BufferAttribute(positions,3));geometry.setAttribute('size',new T.BufferAttribute(sizes,1));geometry.setAttribute('phase',new T.BufferAttribute(phases,1));
  const uniforms={...performanceUniforms,time:{value:0},energy:{value:0},ratio:{value:1},rasterScale:{value:1},opticalDepth:{value:1},sceneDepth:{value:null as T.Texture|null},resolution:{value:new T.Vector2(1,1)}};
  const material=new T.ShaderMaterial({uniforms,transparent:true,depthTest:false,depthWrite:false,blending:T.AdditiveBlending,
    vertexShader:`attribute float size,phase;uniform float time,ratio,rasterScale;varying float opacity;varying vec3 tint;${waterProjection}${lighting}${performanceLighting}
      void main(){vec3 p=position;p.x+=sin(time*.09+phase)*.19;p.y=mod(p.y+time*.011+5.,10.)-5.;
      p.x+=sin(p.y*.6+time*.06)*.1;vec4 view=modelViewMatrix*vec4(p,1.);gl_Position=aquariumProject((modelMatrix*vec4(p,1.)).xyz);
      gl_PointSize=max(.65,size*ratio*(.9+position.z*.09))*rasterScale;
      float lit=aquariumLight(p,time)*.4+aquariumBacklight(p,time)*.15;
      vec3 neon=aquariumNeon(p,time);lit+=max(neon.r,max(neon.g,neon.b))*.3;
      tint=vec3(.75,.65,.42)+neon*.40;opacity=.003+min(.08,lit*.022);}`,
    fragmentShader:`varying float opacity;varying vec3 tint;uniform float energy;uniform sampler2D sceneDepth;uniform vec2 resolution;
      void main(){if(gl_FragCoord.z>texture2D(sceneDepth,gl_FragCoord.xy/resolution).r+.00001)discard;
      float r=length(gl_PointCoord-.5)*2.;float a=exp(-r*r*3.);gl_FragColor=vec4(tint*(1.+energy*.3),a*opacity);}`});
  const particles=new T.Points(geometry,material);particles.renderOrder=110;scene.add(particles);
  return {scene,depth(texture:T.Texture|null,w:number,h:number,scale=1){uniforms.sceneDepth.value=texture;uniforms.resolution.value.set(w,h);uniforms.rasterScale.value=scale;},step(time:number,energy:number,ratio:number,opticalDepth=1){uniforms.opticalDepth.value=opticalDepth;uniforms.time.value=time;uniforms.energy.value=energy;uniforms.ratio.value=ratio;}};
}
export type Water=ReturnType<typeof createWater>;
