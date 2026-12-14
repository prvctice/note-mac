import * as T from './vendor/three.module.js';

// Depth-limited, low-resolution volume integration. The steam occupies actual air
// above the water and ends at the first visible surface (including the duck).
/** What the fog pass reads each frame (Dreams' atmosphere): the clock, density, ambient tint and the two moving lights. */
export interface AtmosphereState { time: number; density: number; tint: T.Color; lights: ReadonlyArray<{light: T.Light}> }
export function createAtmosphere(renderer: T.WebGLRenderer,camera: T.Camera,source: T.WebGLRenderTarget){
 source.depthTexture=new T.DepthTexture(1,1,T.UnsignedIntType);
 const target=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
 const data=new Uint8Array(32*32*32);let seed=8731;for(let i=0;i<data.length;i++){seed=(Math.imul(seed,1664525)+1013904223)|0;data[i]=(seed>>>24);}
 const noise=new T.Data3DTexture(data,32,32,32);noise.format=T.RedFormat;noise.minFilter=noise.magFilter=T.LinearFilter;noise.wrapS=noise.wrapT=noise.wrapR=T.RepeatWrapping;noise.needsUpdate=true;
 const uniforms={depth:{value:source.depthTexture},noiseField:{value:noise},invProjection:{value:new T.Matrix4()},viewWorld:{value:camera.matrixWorld},eye:{value:camera.position},time:{value:0},density:{value:0},lamp0:{value:new T.Vector3()},lamp1:{value:new T.Vector3()},tint:{value:new T.Color('#75948b')},color0:{value:new T.Color()},color1:{value:new T.Color()}};
 const mat=new T.ShaderMaterial({glslVersion:T.GLSL3,uniforms,depthTest:false,depthWrite:false,
 vertexShader:'out vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}',
 fragmentShader:`precision highp sampler3D;in vec2 vUv;out vec4 outColor;
 uniform sampler2D depth;uniform sampler3D noiseField;uniform mat4 invProjection,viewWorld;uniform vec3 eye,lamp0,lamp1,tint,color0,color1;uniform float time,density;
 float field(vec3 p){return texture(noiseField,p).r;}
 void main(){if(density<.001){outColor=vec4(0.);return;}float d=texture(depth,vUv).r;vec4 view=invProjection*vec4(vUv*2.-1.,d*2.-1.,1.);vec3 end=(viewWorld*vec4(view.xyz/view.w,1.)).xyz;vec3 ray=end-eye;float lengthRay=min(length(ray),26.);ray=normalize(ray);
 float stepSize=lengthRay/14.;float trans=1.;vec3 scatter=vec3(0.);
 for(int i=0;i<14;i++){vec3 p=eye+ray*((float(i)+.5)*stepSize);
 float height=smoothstep(-.02,.25,p.y)*(1.-smoothstep(1.5,3.1,p.y));
 if(height<.001)continue;
 vec3 flow=p*.03+vec3(time*.002,-time*.0008,time*.0011);float warp=field(flow*.7);flow+=vec3(warp,-warp*.4,warp*.3)*.12;
 float n=field(flow)*.65+field(flow*2.07)*.25+field(flow*4.13)*.1;
 float amount=smoothstep(.44,.72,n)*height*density*2.;
 float a=1.-exp(-amount*stepSize);
 float l0=1./(1.+dot(p-lamp0,p-lamp0)*.55),l1=1./(1.+dot(p-lamp1,p-lamp1)*.55);
 vec3 radiance=tint*.025+color0*l0*.65+color1*l1*.65;
 scatter+=trans*a*radiance;trans*=1.-a;
 }
 outColor=vec4(scatter,1.-trans);}`});
 const scene=new T.Scene();scene.add(new T.Mesh(new T.PlaneGeometry(2,2),mat));const screenCamera=new T.OrthographicCamera(-1,1,1,-1,0,1);
 return {texture:target.texture,resize(w: number,h: number){target.setSize(Math.max(1,Math.round(w*.5)),Math.max(1,Math.round(h*.5)));},render(state: AtmosphereState){uniforms.time.value=state.time;uniforms.density.value=state.density;uniforms.tint.value.copy(state.tint);uniforms.color0.value.copy(state.lights[0].light.color);uniforms.color1.value.copy(state.lights[1].light.color);uniforms.lamp0.value.copy(state.lights[0].light.position);uniforms.lamp1.value.copy(state.lights[1].light.position);uniforms.invProjection.value.copy(camera.projectionMatrix).invert();renderer.setRenderTarget(target);renderer.render(scene,screenCamera);}};
}
