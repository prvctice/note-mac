// Shared mirror tiles, rotating reflected light, and a restrained highlight bloom.
import type * as THREE from '../shared-pool/vendor/three.module.js';
import type {OverflowStage} from './overflow-scene.js';
/** A stage child as the light pass tells them apart (three's isX flags). */
type StageChild=(THREE.HemisphereLight&{isHemisphereLight:true;isDirectionalLight?:undefined})|(THREE.DirectionalLight&{isDirectionalLight:true;isHemisphereLight?:undefined})|(THREE.Object3D&{isHemisphereLight?:undefined;isDirectionalLight?:undefined});
/** A ball as its mirrors read it: the mesh it moves, its radius and age (seconds). */
export interface DiscoBall {mesh:THREE.Object3D;radius:number;age:number}
export function createDisco(T:typeof THREE,renderer:THREE.WebGLRenderer,stage:OverflowStage){
  const {scene,camera,floorMat,time,energy,sky,cushion,floor,sun}=stage;
  floorMat.color.set('#8570b6');floorMat.sheen=.15;
  sky.material.fragmentShader=`varying vec3 direction;void main(){vec3 d=normalize(direction);vec3 color=mix(vec3(.035,.12,.32),vec3(.018,.09,.32),smoothstep(.05,.8,d.y));float redBand=exp(-pow((d.y+.17)*6.,2.));float orangeBand=exp(-pow((d.y+.245)*15.,2.));color=mix(color,vec3(.40,.025,.035),redBand*.88);color=mix(color,vec3(.72,.14,.025),orangeBand*.72);color=mix(color,vec3(.24,.23,.34),.16);float sun=pow(max(0.,dot(d,normalize(vec3(-.6,.75,.3)))),180.);gl_FragColor=vec4(color+vec3(1.,.88,.65)*sun*2.,1.);#include <colorspace_fragment>
}`.replace(';#include',';\n#include');sky.material.needsUpdate=true;
  (scene.children as StageChild[]).forEach(o=>{if(o.isHemisphereLight){o.color.set('#edf6ff');o.groundColor.set('#88929d');o.intensity=1.1;}if(o.isDirectionalLight){o.color.set('#fff4dc');o.intensity=2.;}});
  floor.receiveShadow=true;sun.castShadow=true;sun.position.set(-12,18,8);
  sun.shadow.mapSize.set(2048,2048);Object.assign(sun.shadow.camera,{left:-22,right:22,top:22,bottom:-22,near:.5,far:65});sun.shadow.normalBias=.025;sun.shadow.bias=-.0001;sun.shadow.radius=2;
  const positions:number[]=[],normals:number[]=[],uvs:number[]=[];
  const a=new T.Vector3(),b=new T.Vector3(),c=new T.Vector3(),d=new T.Vector3(),n=new T.Vector3();
  function point(out:THREE.Vector3,latitude:number,longitude:number){return out.set(Math.sin(latitude)*Math.cos(longitude),Math.cos(latitude),Math.sin(latitude)*Math.sin(longitude));}
  // Each tile is a separate flat mirror with a narrow dark seam.
  for(let row=0;row<20;row++)for(let col=0;col<36;col++){
    const t0=(row)/20*Math.PI,t1=(row+1)/20*Math.PI,p0=(col)/36*Math.PI*2,p1=(col+1)/36*Math.PI*2;
    point(a,t0,p0);point(b,t1,p0);point(c,t1,p1);point(d,t0,p1);point(n,(t0+t1)/2,(p0+p1)/2);
    for(const [v,u,w] of [[a,0,0],[b,0,1],[d,1,0],[b,0,1],[c,1,1],[d,1,0]] as [THREE.Vector3,number,number][]){positions.push(v.x,v.y,v.z);normals.push(n.x,n.y,n.z);uvs.push(u,w);}
  }
  const geometry=new T.BufferGeometry();geometry.setAttribute('position',new T.Float32BufferAttribute(positions,3));geometry.setAttribute('normal',new T.Float32BufferAttribute(normals,3));geometry.setAttribute('uv',new T.Float32BufferAttribute(uvs,2));
  const studio=new T.Scene();
  const environmentGeometry=new T.SphereGeometry(30,32,20),environmentMaterial=new T.ShaderMaterial({side:T.BackSide,
    vertexShader:'varying vec3 direction;void main(){direction=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}',
    fragmentShader:`varying vec3 direction;void main(){vec3 d=normalize(direction);vec3 color=mix(vec3(.23,.105,.40),vec3(.025,.13,.42),smoothstep(-.18,.45,d.y));
      float horizon=exp(-pow((d.y+.08)*4.,2.));color=mix(color,vec3(.55,.16,.25),horizon*.8);
      float cloud=sin(d.x*8.+sin(d.z*5.))*sin(d.z*9.-d.y*6.);color=mix(color,vec3(.48,.64,.92),smoothstep(.12,.68,cloud)*smoothstep(.05,.5,d.y)*.32);
      // Silver first: keep only a trace of the environment's color in each mirror.
      float silver=dot(color,vec3(.2126,.7152,.0722));color=mix(vec3(silver),color,.14)*1.65;
      color+=vec3(.075)*smoothstep(-.08,.4,d.y);
      float sun=pow(max(0.,dot(d,normalize(vec3(-.6,.75,.3)))),900.);color+=vec3(1.,.89,.7)*sun*20.;gl_FragColor=vec4(color,1.);}`});
  studio.add(new T.Mesh(environmentGeometry,environmentMaterial));
  const pmrem=new T.PMREMGenerator(renderer),env=pmrem.fromScene(studio,.02,.1,50);pmrem.dispose();environmentGeometry.dispose();environmentMaterial.dispose();
  const material=new T.MeshStandardMaterial({color:'#d7e0ed',metalness:1,roughness:.075,envMap:env.texture,envMapIntensity:1.1,side:T.DoubleSide});
  material.onBeforeCompile=shader=>{
    shader.fragmentShader='varying vec2 mirrorUv;\n'+shader.fragmentShader;
    shader.vertexShader='varying vec2 mirrorUv;\n'+shader.vertexShader;
    shader.vertexShader=shader.vertexShader.replace('#include <begin_vertex>','#include <begin_vertex>\nmirrorUv=uv;');
    shader.fragmentShader=shader.fragmentShader.replace('#include <opaque_fragment>',`vec2 seam=min(mirrorUv,1.-mirrorUv);float grout=smoothstep(0.,.035,min(seam.x,seam.y));outgoingLight*=mix(.52,1.,grout);#include <opaque_fragment>`.replace(';#include',';\n#include'));
  };
  const rayCount=48,rayPositions=new Float32Array(rayCount*18),rayUv=new Float32Array(rayCount*12),rayColors=new Float32Array(rayCount*18);
  const rayGeometry=new T.BufferGeometry();rayGeometry.setAttribute('position',new T.BufferAttribute(rayPositions,3).setUsage(T.DynamicDrawUsage));rayGeometry.setAttribute('uv',new T.BufferAttribute(rayUv,2));rayGeometry.setAttribute('color',new T.BufferAttribute(rayColors,3).setUsage(T.DynamicDrawUsage));
  for(let i=0;i<rayCount;i++)rayUv.set([0,-1,0,1,1,-1,0,1,1,1,1,-1],i*12);
  const rayMaterial=new T.ShaderMaterial({transparent:true,depthWrite:false,side:T.DoubleSide,blending:T.AdditiveBlending,vertexColors:true,
    vertexShader:'varying vec2 beamUv;varying vec3 beamColor;void main(){beamUv=uv;beamColor=color;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}',
    fragmentShader:`varying vec2 beamUv;varying vec3 beamColor;void main(){float bend=beamUv.y+sin(beamUv.x*3.)*.18;float crossFade=exp(-bend*bend*3.)*pow(max(0.,1.-beamUv.y*beamUv.y),2.);float along=sin(beamUv.x*3.14159)*pow(1.-beamUv.x,.6);vec3 spectrum=.5+.5*cos(vec3(0.,2.,4.)+bend*4.5+beamUv.x*2.);gl_FragColor=vec4(beamColor*spectrum,crossFade*along*.10);}`});
  const rays=new T.Mesh(rayGeometry,rayMaterial);rays.frustumCulled=false;rays.renderOrder=2;scene.add(rays);
  const spots={value:Array.from({length:rayCount},()=>new T.Vector4(0,0,0,0))};
  const original=floorMat.onBeforeCompile as (shader:THREE.ShaderSource)=>void;
  floorMat.onBeforeCompile=shader=>{
    original(shader);shader.uniforms.discoSpots=spots;
    shader.vertexShader='varying vec3 discoPosition;\n'+shader.vertexShader;
    shader.vertexShader=shader.vertexShader.replace('#include <project_vertex>','#include <project_vertex>\ndiscoPosition=(modelMatrix*vec4(transformed,1.)).xyz;');
    shader.fragmentShader='varying vec3 discoPosition;uniform vec4 discoSpots[48];\n'+shader.fragmentShader;
    shader.fragmentShader=shader.fragmentShader.replace('#include <opaque_fragment>',`
      vec3 reflected=vec3(0.);
      for(int i=0;i<48;i++){vec4 hit=discoSpots[i];if(hit.w<=0.)continue;vec2 p=discoPosition.xz-hit.xy;float angle=hit.z;
        p=mat2(cos(angle),-sin(angle),sin(angle),cos(angle))*p;
        float core=exp(-dot(p*vec2(.55,1.2),p*vec2(.55,1.2)));
        vec3 tint=.5+.5*cos(vec3(0.,2.,4.)+p.y*5.+angle);
        reflected+=tint*core*hit.w;
      }
      outgoingLight+=min(reflected,vec3(4.));
      #include <opaque_fragment>`);
  };floorMat.customProgramCacheKey=()=> 'overflow-daylight-caustics-2';floorMat.needsUpdate=true;
  const sunDirection=new T.Vector3(-.6,.75,.3).normalize(),facet=new T.Vector3(),direction=new T.Vector3(),start=new T.Vector3(),end=new T.Vector3(),side=new T.Vector3(),view=new T.Vector3(),v=new T.Vector3();
  const target=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:true});
  const blurA=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false}),blurB=blurA.clone();
  const postScene=new T.Scene(),postCamera=new T.OrthographicCamera(-1,1,1,-1,0,1),quad=new T.Mesh(new T.PlaneGeometry(2,2));postScene.add(quad);
  const vertexShader='varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}';
  const blur=new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:{source:{value:null as THREE.Texture|null},direction:{value:new T.Vector2()},extract:{value:1}},vertexShader,fragmentShader:`varying vec2 vUv;uniform sampler2D source;uniform vec2 direction;uniform float extract;
    void main(){vec3 sum=vec3(0.);float weight=0.;for(int i=-6;i<=6;i++){float x=float(i),w=exp(-x*x/14.);vec3 c=texture2D(source,vUv+direction*x).rgb;if(extract>.5)c=max(c-vec3(1.7),vec3(0.));sum+=c*w;weight+=w;}gl_FragColor=vec4(sum/weight,1.);}`});
  const opticalSources={value:Array.from({length:6},()=>new T.Vector4(0,0,0,0))},opticalPhase={value:new Float32Array(6)},aspect={value:1};
  const composite=new T.ShaderMaterial({depthTest:false,depthWrite:false,toneMapped:true,uniforms:{source:{value:target.texture},bloom:{value:blurB.texture},opticalSources,opticalPhase,aspect,energy,time},vertexShader,fragmentShader:`varying vec2 vUv;uniform sampler2D source,bloom;uniform vec4 opticalSources[6];uniform float opticalPhase[6],aspect,energy,time;
    vec3 spectral(float t){return .5+.5*cos(vec3(0.,2.1,4.2)+t);}
    void main(){vec3 color=texture2D(source,vUv).rgb;vec3 glow=texture2D(bloom,vUv).rgb;vec3 streak=vec3(0.);
      for(int i=0;i<12;i++){float x=(float(i)-5.5)/5.5;vec2 p=vUv+vec2(x*.16,x*.035);vec3 sampleLight=texture2D(bloom,clamp(p,0.,1.)).rgb;streak+=sampleLight*pow(1.-abs(x),2.)*.075;}
      // Large translucent optical echoes borrow their position and color from moving mirrors.
      // A capped contribution keeps the physical balls and shadows legible in dense chords.
      vec3 optical=vec3(0.);vec2 screen=vec2(aspect,1.);
      for(int i=0;i<6;i++){
        vec4 light=opticalSources[i];if(light.w<.001)continue;
        vec2 origin=light.xy;float phase=opticalPhase[i];
        for(int layer=0;layer<2;layer++){
          float l=float(layer),size=light.z*(2.8+l*2.3);
          vec2 center=origin+(origin-.5)*(-.45-l*.6)+vec2(sin(phase+l*2.),cos(phase*.7+l))*size*.3/screen;
          vec2 q=(vUv-center)*screen/max(.03,size);
          float angle=phase*.15+l*.8;mat2 turn=mat2(cos(angle),-sin(angle),sin(angle),cos(angle));q=turn*q;q.y*=.73+l*.13;
          float r=length(q),theta=atan(q.y,q.x);
          float wave=.045*sin(theta*3.+phase);float fringe=r-1.+wave;
          float shell=exp(-pow(fringe/.10,2.));
          float arc=.3+.7*pow(.5+.5*cos(theta-phase),2.);
          vec3 rainbow=spectral(fringe*24.+theta*.25+l*1.8);
          optical+=rainbow*shell*arc*light.w*(.22+energy*.18)/(1.+l*.5);
          // Refracted snippets of the actual ball sit inside the larger spectral silhouette.
          vec2 sampleUv=origin+(transpose(turn)*q)*light.z/screen;
          vec2 split=normalize(q+vec2(.001))*.003;
          vec3 echo=vec3(texture2D(source,clamp(sampleUv+split,0.,1.)).r,texture2D(source,clamp(sampleUv,0.,1.)).g,texture2D(source,clamp(sampleUv-split,0.,1.)).b);
          optical+=max(echo-vec3(.55),vec3(0.))*exp(-pow((r-.82)/.23,2.))*light.w*.045;
        }
      }
      gl_FragColor=vec4(color+glow*.48+streak*vec3(1.,.86,.65)+min(optical,vec3(.65)),1.);#include <tonemapping_fragment>
    #include <colorspace_fragment>
    }`.replace(';#include',';\n#include')});
  const drawingSize=new T.Vector2();
  let width=0,height=0;
  function update(bodies:DiscoBall[]){
    let count=0;aspect.value=camera.aspect;
    for(let i=0;i<6;i++){
      const ball=bodies[bodies.length-1-i];
      if(!ball){opticalSources.value[i].w=0;continue;}
      v.copy(ball.mesh.position).project(camera);
      const distance=ball.mesh.position.distanceTo(camera.position),radius=ball.radius/(distance*Math.tan(camera.fov*Math.PI/360)*2);
      opticalSources.value[i].set(v.x*.5+.5,v.y*.5+.5,radius,Math.max(0,Math.min(1,(60-ball.age)/3)));
      opticalPhase.value[i]=ball.mesh.rotation.x+ball.mesh.rotation.y*.6;
    }
    for(let i=0;i<Math.min(8,bodies.length);i++){
      const ball=bodies[bodies.length-1-i];
      for(let j=0;j<6;j++){
        // Fixed mirror normals rotate with the actual ball, so rays track its travel.
        const theta=(j+.5)/6*Math.PI,phi=j*2.399+i*.9;
        facet.set(Math.sin(theta)*Math.cos(phi),Math.cos(theta),Math.sin(theta)*Math.sin(phi)).applyQuaternion(ball.mesh.quaternion);
        const incidence=facet.dot(sunDirection);
        const index=count++;spots.value[index].w=0;
        start.copy(ball.mesh.position).addScaledVector(facet,ball.radius);
        direction.copy(sunDirection).negate().reflect(facet).normalize();
        let length=20,hit=false;
        if(incidence>.05){for(let t=.3;t<24;t+=.4){v.copy(start).addScaledVector(direction,t);if(Math.hypot(v.x,v.z)<23&&v.y<cushion.height(v.x,v.z)+.05){length=t;hit=true;break;}}}
        end.copy(start).addScaledVector(direction,length);
        if(hit)spots.value[index].set(end.x,end.z,Math.atan2(direction.z,direction.x),incidence*2.5);
        view.subVectors(camera.position,start);side.crossVectors(direction,view).normalize();
        const brightness=incidence>.05?incidence*(.7+energy.value*.3):0;
        const offsets=[[-1,0],[1,0],[-1,1],[1,0],[1,1],[-1,1]];
        for(let k=0;k<6;k++){const [sign,t]=offsets[k];v.copy(t?end:start).addScaledVector(side,sign*(.35+t*3.8));v.toArray(rayPositions,index*18+k*3);rayColors.set([brightness*2.8,brightness*2.5,brightness*2.3],index*18+k*3);}
      }
    }
    for(let i=count;i<rayCount;i++)spots.value[i].w=0;
    rayGeometry.setDrawRange(0,count*6);rayGeometry.attributes.position.needsUpdate=true;rayGeometry.attributes.color.needsUpdate=true;
  }
  function render(){
    const size=renderer.getDrawingBufferSize(drawingSize);
    if(size.x!==width||size.y!==height){width=size.x;height=size.y;target.setSize(width,height);blurA.setSize(Math.max(1,width>>2),Math.max(1,height>>2));blurB.setSize(Math.max(1,width>>2),Math.max(1,height>>2));}
    const tone=renderer.toneMapping;renderer.toneMapping=T.NoToneMapping;renderer.setRenderTarget(target);renderer.render(scene,camera);const sceneDraws=renderer.info.render.calls;
    quad.material=blur;blur.uniforms.source.value=target.texture;blur.uniforms.direction.value.set(4/width,0);blur.uniforms.extract.value=1;renderer.setRenderTarget(blurA);renderer.render(postScene,postCamera);
    blur.uniforms.source.value=blurA.texture;blur.uniforms.direction.value.set(0,4/height);blur.uniforms.extract.value=0;renderer.setRenderTarget(blurB);renderer.render(postScene,postCamera);
    renderer.toneMapping=tone;quad.material=composite;renderer.setRenderTarget(null);renderer.render(postScene,postCamera);return sceneDraws+3;
  }
  return {geometry,material,update,render};
}
