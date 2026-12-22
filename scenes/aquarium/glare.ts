import * as T from '../shared-pool/vendor/three.module.js';
const vertex='varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}';

// Successive overlapping convolutions spread radiance continuously. Sampling
// silhouettes at sparse offsets creates repeated fins; this pass sees light only.
export function createGlare(pass:(material:T.ShaderMaterial,target:T.WebGLRenderTarget)=>void){
  const a=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false}),b=a.clone();
  const extract=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:null as T.Texture|null},threshold:{value:.38}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map;uniform float threshold;
    void main(){vec3 c=texture2D(map,vUv).rgb;float exposure=.65*dot(c,vec3(.30,.59,.11))+.35*max(c.r,max(c.g,c.b));
      c*=max(0.,exposure-threshold)/(exposure+.001);gl_FragColor=vec4(c,1.);}`});
  const blur=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:a.texture},direction:{value:new T.Vector2()},sigma:{value:3},downward:{value:0}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map;uniform vec2 direction;uniform float sigma,downward;
    void main(){vec3 sum=vec3(0.);float total=0.;
      for(int i=-12;i<=12;i++){float x=float(i);float weight=exp(-x*x/(2.*sigma*sigma));vec2 p=vUv+direction*mix(x,abs(x),downward);
        float inside=step(0.,p.x)*step(p.x,1.)*step(0.,p.y)*step(p.y,1.);
        sum+=texture2D(map,clamp(p,.001,.999)).rgb*weight*inside;total+=weight;}
      gl_FragColor=vec4(sum/total,1.);}`});
  return {
    texture:a.texture,
    dispose(){a.dispose();b.dispose();extract.dispose();blur.dispose();},
    resize(w:number,h:number){a.setSize(Math.max(1,w>>3),Math.max(1,h>>3));b.setSize(a.width,a.height);},
    render(source:T.Texture,energy:number,stretch:number,opal=false){
      extract.uniforms.threshold.value=opal?.95:.38;
      extract.uniforms.map.value=source;pass(extract,a);
      blur.uniforms.downward.value=0;
      blur.uniforms.sigma.value=1.2;blur.uniforms.direction.value.set(opal?1/a.width:0,opal?0:1/a.height);blur.uniforms.map.value=a.texture;pass(blur,b);
      blur.uniforms.sigma.value=3.;blur.uniforms.direction.value.set(opal?0:1/a.width,opal?1/a.height:0);blur.uniforms.map.value=b.texture;pass(blur,a);
      blur.uniforms.direction.value.set(opal?0:3.5/a.width,opal?3.5/a.height:0);blur.uniforms.map.value=a.texture;pass(blur,b);
      const gesture=Math.min(1,energy*.85)*stretch;
      // Positive UV samples look above this pixel: its source bleeds down.
      blur.uniforms.downward.value=opal?1:0;
      blur.uniforms.direction.value.set(opal?0:(4.+gesture*22.)/a.width,opal?(4.+gesture*22.)/a.height:0);blur.uniforms.map.value=b.texture;pass(blur,a);
    }
  };
}
