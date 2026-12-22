import * as T from '../shared-pool/vendor/three.module.js';
import {shopLighting} from './shop-light.js?v=opal61';
import type {AquariumSettings} from './optics.js';

// The tank is transmitted through a closed, beveled solid. Reflection and
// transmission share its geometric normal, IOR, roughness and optical depth.
export function createGlassOptics(renderer:T.WebGLRenderer,camera:T.Camera,source:T.Texture,surface:T.Texture){
  const scene=new T.Scene();
  const output=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType});
  const background=new T.Mesh(new T.PlaneGeometry(2,2),new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:{map:{value:source}},vertexShader:'varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,.999,1.);}',fragmentShader:'varying vec2 vUv;uniform sampler2D map;void main(){gl_FragColor=vec4(texture2D(map,vUv).rgb,1.);}'}));
  background.renderOrder=-100;scene.add(background);
  const material=new T.MeshPhysicalMaterial({color:0xffffff,metalness:0,roughness:.10,transmission:1,thickness:.4,ior:1.52,dispersion:.025,attenuationColor:0xc1e1d5,attenuationDistance:5.5,envMapIntensity:.23});
  material.bumpMap=surface;material.bumpScale=.014;material.roughnessMap=surface;
  const paneUniforms={paneLight:{value:source},paneResolution:{value:new T.Vector2(1,1)},paneIllumination:{value:1},paneRoughness:{value:.32},paneOpal:{value:0},paneTime:{value:0}};
  material.onBeforeCompile=shader=>{
    Object.assign(shader.uniforms,paneUniforms);
    shader.fragmentShader='uniform sampler2D paneLight;uniform vec2 paneResolution;uniform float paneIllumination,paneRoughness,paneOpal,paneTime;\n'+shopLighting+shader.fragmentShader;
    shader.fragmentShader=shader.fragmentShader.replace('#include <roughnessmap_fragment>',
      T.ShaderChunk.roughnessmap_fragment.replace('roughnessFactor *= texelRoughness.g;','roughnessFactor += texelRoughness.g * paneRoughness;'));
    shader.fragmentShader=shader.fragmentShader.replace('#include <opaque_fragment>',`
      vec2 paneUV=gl_FragCoord.xy/paneResolution;
      vec3 behindPane=texture2D(paneLight,paneUV).rgb;
      vec3 mineral=texture2D(roughnessMap,vRoughnessMapUv).rgb;
      float transmittedIllumination=min(.35,max(behindPane.r,max(behindPane.g,behindPane.b))*.10);
      float grazingIllumination=.045+.10*pow(paneUV.y,3.)*paneIllumination;
      if(paneOpal>.5){
        vec3 reflectedRay=inverseTransformDirection(reflect(-geometryViewDir,geometryNormal),viewMatrix);
        vec3 point=vec3((paneUV.x-.5)*7.35*paneResolution.x/paneResolution.y,(paneUV.y-.5)*7.4,4.8);
        outgoingLight+=shopRay(point,reflectedRay,paneTime)*.022;
      }
      outgoingLight+=mineral*vec3(.44,.58,.50)*(grazingIllumination+transmittedIllumination);
      #include <opaque_fragment>
    `);
  };
  const grazing=new T.PointLight(0xffc97d,12,30,2);grazing.position.set(-2.8,6.8,8.5);scene.add(grazing);
  const pane=new T.Mesh(new T.BufferGeometry(),material);pane.position.set(-.07,0,4.8);pane.rotation.set(0,-.055,.003);scene.add(pane);
  const room=new T.Scene();room.background=new T.Color(.003,.004,.005);
  function lamp(w:number,h:number,x:number,y:number,z:number,color:T.Color){const mesh=new T.Mesh(new T.PlaneGeometry(w,h),new T.MeshBasicMaterial({color,side:T.DoubleSide}));mesh.position.set(x,y,z);room.add(mesh);return mesh;}
  const lamps=[
    lamp(2.8,6,-5,2,9,new T.Color(.7,1.1,1.3)),
    lamp(5,.18,1,6,8,new T.Color(2.4,2.1,1.3)),
    lamp(.18,4,6,0,7,new T.Color(.10,.26,.27))
  ];
  const pmrem=new T.PMREMGenerator(renderer);let environment=pmrem.fromScene(room,.025);scene.environment=environment.texture;
  let aspect=1;
  function geometry(width:number,height:number){
    const g=new T.BoxGeometry(width,height,.38,96,72,6),p=g.attributes.position;
    const half=new T.Vector3(width*.5-.045,height*.5-.045,.19-.045),v=new T.Vector3(),clamped=new T.Vector3();
    for(let i=0;i<p.count;i++){
      v.fromBufferAttribute(p,i);clamped.copy(v).clamp(half.clone().negate(),half);
      const normal=v.clone().sub(clamped).normalize();v.copy(clamped).addScaledVector(normal,.045);
      const wave=Math.sin(v.x*1.23+v.y*.8)*Math.cos(v.y*1.27+Math.sin(v.x*.71))*.018+Math.sin(v.x*3.1-v.y*1.7)*.005;
      v.z+=wave*(v.z>0?1:.57);
      p.setXYZ(i,v.x,v.y,v.z);
    }
    g.computeVertexNormals();return g;
  }
  return {
    texture:output.texture,
    dispose(){
      scene.environment=null;
      environment.dispose();
      pmrem.dispose();
      output.dispose();
      for(const mesh of [background,pane,...lamps]){
        mesh.geometry.dispose();
        mesh.material.dispose();
      }
      scene.clear();
      room.clear();
    },
    loadEnvironment(texture:T.Texture){texture.mapping=T.EquirectangularReflectionMapping;const next=pmrem.fromEquirectangular(texture);environment.dispose();environment=next;scene.environment=next.texture;scene.environmentRotation.y=1.84;},
    resize(w:number,h:number){output.setSize(w,h);paneUniforms.paneResolution.value.set(w,h);aspect=w/h;pane.geometry.dispose();pane.geometry=geometry(7.35*aspect,7.4);},
    render(settings:AquariumSettings,time=0){
      paneUniforms.paneTime.value=time;paneUniforms.paneOpal.value=settings.aquariumLook==='opal'?1:0;
      const opal=settings.aquariumLook==='opal';paneUniforms.paneRoughness.value=opal?.045:.32;
      const thickness=.18+(settings.aquariumDepth??.95)*.64;material.thickness=.38;pane.scale.z=thickness/.38;
      material.roughness=.035+(settings.aquariumSoftness??.7)*.020;
      grazing.intensity=5+(settings.aquariumLight??.8)*7;
      paneUniforms.paneIllumination.value=settings.aquariumLight??.8;
      scene.environmentIntensity=.035+(settings.aquariumLight??.8)*.025;
      material.dispersion=.025+(settings.aquariumDepth??.95)*.055;
      renderer.setRenderTarget(output);renderer.render(scene,camera);
    }
  };
}
