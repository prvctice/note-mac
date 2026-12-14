import * as T from '../shared-pool/vendor/three.module.js';
import {petalPoint} from './botany.js';
import type {Flower, Garden, Petal} from './botany.js';

/** A row band of a petal's collider: its box in petal coordinates and its triangle range (draw-range start, count). */
type Band = T.Box3 & {start: number; count: number};
/** A petal's broad-phase box (petal coordinates, padded for the bend), its world-to-petal matrix (frame: when it was computed) and bands. */
type PetalBox = T.Box3 & {inverse: T.Matrix4; frame: number; bands: Band[]};

export function createRain(scene: T.Object3D, garden: Pick<Garden, 'flowers'>) {
  const ambientCount=240,count=720, maxSpray=2400, maxBeads=280;
  const drops=Array.from({length:count},()=>({p:new T.Vector3(),active:false,speed:5+Math.random()*3}));
  const linePositions=new Float32Array(count*6);
  const linesGeometry=new T.BufferGeometry();
  linesGeometry.setAttribute('position',new T.BufferAttribute(linePositions,3).setUsage(T.DynamicDrawUsage));
  const rainMaterial=new T.LineBasicMaterial({color:'#b6d0e2',transparent:true,opacity:.48,depthWrite:true});
  const lines=new T.LineSegments(linesGeometry,rainMaterial);lines.frustumCulled=false;scene.add(lines);
  const spray=Array.from({length:maxSpray},()=>({p:new T.Vector3(),v:new T.Vector3(),life:0,age:0,size:0}));
  const sprayPositions=new Float32Array(maxSpray*3),spraySizes=new Float32Array(maxSpray),sprayAlpha=new Float32Array(maxSpray);
  const sprayGeometry=new T.BufferGeometry();
  sprayGeometry.setAttribute('position',new T.BufferAttribute(sprayPositions,3).setUsage(T.DynamicDrawUsage));
  sprayGeometry.setAttribute('size',new T.BufferAttribute(spraySizes,1).setUsage(T.DynamicDrawUsage));
  sprayGeometry.setAttribute('alpha',new T.BufferAttribute(sprayAlpha,1).setUsage(T.DynamicDrawUsage));
  const sprayMaterial=new T.ShaderMaterial({transparent:true,depthWrite:false,blending:T.AdditiveBlending,
    uniforms:{pixelRatio:{value:Math.min(devicePixelRatio,1.5)}},
    vertexShader:`attribute float size,alpha;varying float vAlpha;uniform float pixelRatio;
    void main(){vAlpha=alpha;vec4 p=modelViewMatrix*vec4(position,1.);gl_Position=projectionMatrix*p;gl_PointSize=clamp(size*720.*pixelRatio/-p.z,1.,90.);}`,
    fragmentShader:`varying float vAlpha;
    void main(){vec2 q=gl_PointCoord*2.-1.;float r=length(q);if(r>1.)discard;
    float rim=exp(-pow((r-.72)*9.,2.));float glint=exp(-length(q-vec2(-.3,.35))*14.);
    vec3 c=mix(vec3(.18,.32,.4),vec3(.8,.91,1.),rim*.45)+glint*2.;
    gl_FragColor=vec4(c,vAlpha*(1.-smoothstep(.72,1.,r)));}`});
  const sprayMesh=new T.Points(sprayGeometry,sprayMaterial);sprayMesh.frustumCulled=false;scene.add(sprayMesh);
  const beadMaterial=new T.MeshPhysicalMaterial({color:'#d7eaf0',metalness:.1,roughness:.07,transparent:true,opacity:.48,clearcoat:1,clearcoatRoughness:0});
  const beadMesh=new T.InstancedMesh(new T.SphereGeometry(1,7,5),beadMaterial,maxBeads);
  beadMesh.instanceMatrix.setUsage(T.DynamicDrawUsage);beadMesh.frustumCulled=false;scene.add(beadMesh);
  const beads=Array.from({length:maxBeads},(): {life: number; petal: Petal | null; u: number; v: number; size: number}=>({life:0,petal:null,u:0,v:0,size:0}));
  const ray=new T.Raycaster(),normal=new T.Vector3(),direction=new T.Vector3(),from=new T.Vector3(),displacement=new T.Vector3();
  const world=new T.Vector3(),local=new T.Vector3(),dummy=new T.Object3D(),matrix=new T.Matrix3();
  const incomingVelocity=new T.Vector3();
  const flowerImpacts=new Uint32Array(garden.flowers.length);
  // Exact broad phase: a triangle hit must lie inside its petal's local box,
  // padded for the largest spring bend. Only row bands the drop's path crosses
  // are ray-tested, so collisions match the full-petal test exactly.
  const segA=new T.Vector3(),segB=new T.Vector3(),corner=new T.Vector3(),proxies=new Map<Petal, PetalBox>();
  const ROWS=12,COLUMNS=10,BANDS=4,BEND=.15;let frameId=0;
  function proxy(petal: Petal){
    let box=proxies.get(petal);if(box)return box;
    const base=petal.collisionBase,per=ROWS/BANDS;
    box=new T.Box3().setFromArray(base) as PetalBox;box.min.y-=BEND;box.max.y+=BEND;
    box.inverse=new T.Matrix4();box.frame=-1;box.bands=[];
    for(let k=0;k<BANDS;k++){
      const band=new T.Box3() as Band;
      for(let j=k*per;j<=(k+1)*per;j++)for(let i=0;i<=COLUMNS;i++){const v=(j*(COLUMNS+1)+i)*3;band.expandByPoint(corner.set(base[v],base[v+1],base[v+2]));}
      band.min.y-=BEND;band.max.y+=BEND;band.start=k*per*COLUMNS*6;band.count=per*COLUMNS*6;box.bands.push(band);
    }
    proxies.set(petal,box);return box;
  }
  function crosses(box: T.Box3){
    let t0=0,t1=1;
    for(const k of ['x','y','z'] as const){
      const d=segB[k]-segA[k];
      if(Math.abs(d)<1e-12){if(segA[k]<box.min[k]||segA[k]>box.max[k])return false;continue;}
      let near=(box.min[k]-segA[k])/d,far=(box.max[k]-segA[k])/d;if(near>far){const swap=near;near=far;far=swap;}
      t0=Math.max(t0,near);t1=Math.min(t1,far);if(t0>t1)return false;
    }
    return true;
  }
  function testPetal(petal: Petal,start: T.Vector3,end: T.Vector3){
    const box=proxy(petal);
    if(box.frame!==frameId){box.inverse.copy(petal.collider.matrixWorld).invert();box.frame=frameId;}
    segA.copy(start).applyMatrix4(box.inverse);segB.copy(end).applyMatrix4(box.inverse);
    if(!crosses(box))return;
    const geometry=petal.collider.geometry;
    for(const band of box.bands)if(crosses(band)){geometry.setDrawRange(band.start,band.count);ray.intersectObject(petal.collider,false,hits);}
    geometry.setDrawRange(0,Infinity);
  }
  const hits: T.Intersection[]=[];let sprayCursor=0,beadCursor=0,impacts=0,totalImpacts=0,noteCursor=0,impactEnergy=0;
  function reset(drop: (typeof drops)[number], initial=false) {
    drop.p.set((Math.random()-.5)*9,initial?-2+Math.random()*9:6+Math.random()*2,(Math.random()-.5)*5);
  }
  drops.forEach(d=>reset(d,true));
  function emit(position: T.Vector3,velocity: T.Vector3,size: number,life: number) {
    const p=spray[sprayCursor++%maxSpray];p.p.copy(position);p.v.copy(velocity);p.size=size;p.life=life;p.age=0;
  }
  function impact(hit: T.Intersection,incoming: T.Vector3) {
    const p=hit.object.userData.petal as Petal;flowerImpacts[p.flower.id]++;
    if(p.flower.focal){p.contactAge=0;p.mesh.material.uniforms.contactUv.value.copy(hit.uv!);}
    matrix.getNormalMatrix(p.mesh.matrixWorld);normal.copy(hit.face!.normal).applyMatrix3(matrix).normalize();
    if(normal.dot(incoming)>0)normal.negate();
    const force=Math.abs(incoming.dot(normal));
    // The mesh and its collision proxy share this spring's world transform.
    p.velocity+=.11+force*.034;p.flower.velocity+=.012;
    for(let k=0;k<7;k++) {
      direction.copy(incoming).reflect(normal).normalize().multiplyScalar(.4+Math.random()*.65);
      direction.addScaledVector(normal,.35+Math.random()*.55);
      direction.x+=(Math.random()-.5)*1.25;direction.z+=(Math.random()-.5)*1.25;
      emit(hit.point,direction,.014+Math.random()*.025,.5+Math.random()*.85);
    }
    const bead=beads[beadCursor++%maxBeads];
    bead.petal=p;bead.u=hit.uv!.x;bead.v=hit.uv!.y;bead.life=.4+Math.random()*.65;bead.size=.015+Math.random()*.010;
    impactEnergy=Math.min(1,impactEnergy+.018);
    impacts++;totalImpacts++;
  }
  function step(dt: number,time: number,amount: number,breeze: number) {
    frameId++;impacts=0;impactEnergy*=Math.exp(-dt*.65);const ambientActive=Math.floor(ambientCount*amount);
    let visible=0;
    for(let i=0;i<count;i++) {
      const drop=drops[i],ambient=i<ambientCount;
      if(ambient ? i>=ambientActive : !drop.active)continue;
      from.copy(drop.p);
      displacement.set((.15+Math.sin(time*.4)*.2)*breeze,-drop.speed,.04).multiplyScalar(dt);
      drop.p.add(displacement);
      const distance=displacement.length();
      if(distance>0) {
        ray.set(from,direction.copy(displacement).normalize());ray.near=0;ray.far=distance;
        hits.length=0;
        for(const f of garden.flowers) {
          // Cheap broad phase; triangle intersection only near an actual bloom.
          if(Math.abs(from.y-f.center.y)<f.radius+.25&&Math.abs(from.x-f.center.x)<f.radius&&Math.abs(from.z-f.center.z)<f.radius)
            for(const p of f.petals)testPetal(p,from,drop.p);
        }
        if(hits.length) {
          hits.sort((a,b)=>a.distance-b.distance);impact(hits[0],incomingVelocity.copy(displacement).divideScalar(dt));if(ambient)reset(drop);else drop.active=false;
        } else if(drop.p.y<-2.5){if(ambient)reset(drop);else drop.active=false;}
      }
      if(!ambient&&!drop.active)continue;
      const at=visible++*6;linePositions[at]=drop.p.x;linePositions[at+1]=drop.p.y;linePositions[at+2]=drop.p.z;
      linePositions[at+3]=drop.p.x-.008*breeze;linePositions[at+4]=drop.p.y+.10+drop.speed*.012;linePositions[at+5]=drop.p.z;
    }
    lines.geometry.setDrawRange(0,visible*2);linesGeometry.attributes.position.needsUpdate=true;
    for(let i=0;i<maxSpray;i++) {
      const p=spray[i];p.age+=dt;
      if(p.age<p.life) {
        p.v.y-=dt*3.6;
        p.v.x+=dt*breeze*.07;p.p.addScaledVector(p.v,dt);
        sprayPositions[i*3]=p.p.x;sprayPositions[i*3+1]=p.p.y;sprayPositions[i*3+2]=p.p.z;spraySizes[i]=p.size;sprayAlpha[i]=Math.min(1,(p.life-p.age)*2)*.72;
      } else {spraySizes[i]=0;sprayAlpha[i]=0;}
    }
    for(const attr of Object.values(sprayGeometry.attributes))attr.needsUpdate=true;
    for(let i=0;i<maxBeads;i++) {
      const bead=beads[i],wasAlive=bead.life>0;bead.life-=dt;
      if(wasAlive && bead.petal) {
        // Gravity drains the cupped petal toward its lower base. Beads remain
        // in petal coordinates while the struck surface oscillates underneath.
        bead.v-=dt*.32;bead.u+=(.5-bead.u)*dt*.02;
        petalPoint(bead.u,Math.max(0,bead.v),bead.petal.seed,local);local.y+=bead.size*.5+bead.petal.bend*bead.v*bead.v;
        world.copy(local).applyMatrix4(bead.petal.mesh.matrixWorld);
        dummy.position.copy(world);const size=bead.size*(.55+.45*Math.min(1,Math.max(0,bead.life)/.2));
        dummy.scale.set(size,size*.5,size);
        if(bead.v<.04||bead.life<=0) {bead.life=0;emit(world,direction.set(0,-.65,0),bead.size,.55);dummy.scale.setScalar(0);}
      } else dummy.scale.setScalar(0);
      dummy.updateMatrix();beadMesh.setMatrixAt(i,dummy.matrix);
    }
    beadMesh.instanceMatrix.needsUpdate=true;
    return impacts;
  }
  function shower(x: number,z: number,y=3,velocity=.7,flower: Flower | null=null) {
    const number=Math.round(12+velocity*24);
    for(let i=0;i<number;i++) {
      const drop=drops[ambientCount+(noteCursor++%(count-ambientCount))];
      drop.active=true;
      if(flower){
        // Deliver a local shower to the selected bloom, below the tall canopy.
        // Sample the actual petal surface, including narrow rays and inner cups.
        const petal=flower.petals[i%flower.petals.length],u=.25+Math.random()*.5,v=.45+Math.random()*.4;
        petalPoint(u,v,petal.seed,local);local.y+=petal.bend*v*v;
        drop.p.copy(local).applyMatrix4(petal.mesh.matrixWorld);
        drop.p.y+=.18+Math.random()*.22;
      }else drop.p.set(x+(Math.random()-.5)*1.3,y+1.6+Math.random()*1.6,z+(Math.random()-.5)*1.3);
    }
  }
  return {step,shower,get flowerImpacts(){return Array.from(flowerImpacts);},get totalImpacts(){return totalImpacts;},get activeNotes(){return drops.slice(ambientCount).filter(d=>d.active).length;},get impactEnergy(){return impactEnergy;}};
}
