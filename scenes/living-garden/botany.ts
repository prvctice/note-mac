import * as T from '../shared-pool/vendor/three.module.js';

// One continuous cupped surface per petal. The radial fan keeps neighboring
// petals from cutting across one another as the old flat leaf shapes did.
export function petalPoint(u: number, v: number, seed: number, out = new T.Vector3()) {
  const across = u * 2 - 1;
  const radius = .13 + 1.35 * v + .018*v*v*Math.sin(across*19+seed);
  const spread = .64 * Math.pow(Math.max(.000001, Math.sin(Math.PI * v)), .38);
  const angle = across * spread;
  const edge = Math.pow(Math.abs(across), 5);
  const pleat = Math.sin(across * 35 + Math.sin(v * 9 + seed)) * .0025 * v;
  const scallop = Math.sin(across * 16 + seed) * .018 * Math.pow(v, 4);
  const y = .04 + .53 * Math.sin(v * Math.PI * .66)
    + .09 * across * across * Math.sin(Math.PI * v)
    + .025 * Math.sin(v * 6 + seed) * v + pleat + scallop * edge;
  return out.set(Math.sin(angle) * radius, y, Math.cos(angle) * radius);
}

export function petalGeometry(seed: number, columns = 22, rows = 20) {
  const positions = [], uv = [], indices = [], point = new T.Vector3();
  for (let j = 0; j <= rows; j++) for (let i = 0; i <= columns; i++) {
    petalPoint(i / columns, j / rows, seed, point);
    positions.push(point.x, point.y, point.z); uv.push(i / columns, j / rows);
    if (j < rows && i < columns) {
      const a = j * (columns + 1) + i;
      indices.push(a, a + columns + 1, a + 1, a + 1, a + columns + 1, a + columns + 2);
    }
  }
  const geometry = new T.BufferGeometry();
  geometry.setAttribute('position', new T.Float32BufferAttribute(positions, 3));
  geometry.setAttribute('uv', new T.Float32BufferAttribute(uv, 2));
  geometry.setIndex(indices); geometry.computeVertexNormals(); geometry.computeBoundingSphere();
  return geometry;
}

const colors = [
  ['#dddcb4', '#b9c36b'], ['#ff1808', '#ff4020'],
  ['#efc600', '#ffd52a'], ['#fa4b0c', '#ff6b1b'],
  ['#124dd4', '#287bdd'], ['#f5f2df', '#dde8a6'],
];
export function flowerMaterial(family: number, variation: number, tissue: T.Texture, focal = false) {
  const pair = colors[family % colors.length];
  return new T.ShaderMaterial({
    side: T.DoubleSide,
    uniforms: {
      focal:{value:focal?1:0},contact:{value:0},contactUv:{value:new T.Vector2(.5,.5)},
      tissue: { value: tissue }, base: { value: new T.Color(pair[0]) }, tip: { value: new T.Color(pair[1]) },
      stageTime:{value:0},stageEnergy:{value:0},stageAim:{value:new T.Vector3(0,1,0)},variation: { value: variation }, bend: { value: 0 }, wetness: { value: .5 },
    },
    vertexShader: `varying vec2 vUv;varying vec3 vWorld;varying vec3 vNormal;uniform float bend;
      void main(){vUv=uv;vec3 p=position;p.y+=bend*uv.y*uv.y;vWorld=(modelMatrix*vec4(p,1.)).xyz;
      vec3 bentNormal=normalize(normal-vec3(0.,0.,2.*bend*uv.y/1.35));vec3 vn=normalMatrix*bentNormal;vNormal=normalize(vec3(dot(viewMatrix[0].xyz,vn),dot(viewMatrix[1].xyz,vn),dot(viewMatrix[2].xyz,vn)));
      gl_Position=projectionMatrix*viewMatrix*vec4(vWorld,1.);}`,
    fragmentShader: `varying vec2 vUv;varying vec3 vWorld;varying vec3 vNormal;
      uniform sampler2D tissue;uniform vec3 base,tip,stageAim;uniform float variation,wetness,stageTime,stageEnergy,focal,contact;uniform vec2 contactUv;
      float hash(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
      void main(){vec2 u=vUv;vec3 n=normalize(vNormal);if(!gl_FrontFacing)n=-n;
      vec2 tissueUv=vec2(.22+.56*u.x,.16+.67*u.y);
      float fiber=texture2D(tissue,tissueUv).r;
      vec3 q0=dFdx(vWorld),q1=dFdy(vWorld);vec3 r1=cross(q1,n),r2=cross(n,q0);
      float determinant=dot(q0,r1);vec2 heightGradient=vec2(dFdx(fiber),dFdy(fiber))*.035;
      n=normalize(abs(determinant)*n-sign(determinant)*(heightGradient.x*r1+heightGradient.y*r2));
      vec3 eye=normalize(cameraPosition-vWorld);
      vec3 lamp=normalize(vec3(3.5,6.,-1.5)-vWorld);
      vec3 fill=normalize(vec3(-3.,3.,5.)-vWorld);
      float veins=pow(.5+.5*sin(u.x*190.+sin(u.y*11.+u.x*7.+variation)*1.1),14.);
      float capillary=pow(.5+.5*sin(u.x*470.+u.y*18.),22.);
      vec3 pigment=mix(base,tip,smoothstep(.4,1.,u.y)*.38);
      pigment*=.91+.09*sin(u.y*5.+variation);pigment*=.67+fiber*.4;pigment*=1.-veins*(.022+focal*.028)-capillary*(.009+focal*.012);
      float front=max(dot(n,lamp),0.);float back=max(dot(-n,lamp),0.);
      float tissueEdge=max(smoothstep(.72,1.,abs(u.x*2.-1.)),smoothstep(.72,1.,u.y));
      float thin=(.45+.55*smoothstep(.05,.85,u.y))*mix(1.,.72+.45*tissueEdge,focal);
      vec3 color=pigment*(.43+max(dot(n,fill),0.)*.46+front*.8+back*thin*1.15);
      color+=pigment*focal*back*tissueEdge*.22;
      // A soft theatrical pool of light picks out a cluster, not a screen overlay.
      vec3 lightDelta=(vWorld-stageAim)*vec3(.62,.48,.28);
      float spot=exp(-dot(lightDelta,lightDelta)*1.5);
      color*=.85+spot*(.42+stageEnergy*.95);
      color+=pigment*vec3(1.,.66,.28)*spot*(.08+stageEnergy*.20);
      // Broken light concentrated by wet surfaces; kept below the pencil detail.
      float wetLight=sin(vWorld.x*4.7+sin(vWorld.z*3.4+stageTime*.38))*sin(vWorld.z*4.1-vWorld.y*2.8-stageTime*.46);
      float caustic=pow(max(0.,1.-abs(wetLight)*5.),4.);
      color+=pigment*vec3(1.,.84,.5)*caustic*spot*(.055+stageEnergy*.13)*wetness;
      vec3 halfVector=normalize(lamp+eye);
      float sheen=pow(max(dot(n,halfVector),0.),35.);
      float coat=pow(max(dot(n,halfVector),0.),170.);
      color+=vec3(1.,.93,.75)*(sheen*.035+coat*.45*wetness);
      vec2 wetDelta=(u-contactUv)*vec2(1.3,1.);
      float wetContact=exp(-dot(wetDelta,wetDelta)*550.)*contact*focal;
      color+=mix(pigment,vec3(1.,.93,.75),.55)*wetContact*.55;
      float edge=pow(1.-abs(dot(n,eye)),4.);
      color+=pigment*edge*.2; color+=(hash(u*1800.)-.5)*.007;
      color*=.64+.36*smoothstep(0.,.28,u.y);
      gl_FragColor=vec4(color,1.);}`,
  });
}

/** A petal's material: flowerMaterial's shader, its uniforms typed. */
export type PetalMaterial = ReturnType<typeof flowerMaterial>;
/** A petal's collision proxy: a coarser copy of its surface, bent on the CPU with the petal; userData.petal is its Petal. */
export type PetalCollider = T.Mesh<T.BufferGeometry, PetalMaterial>;
/** One petal: its mesh and pivot, spring state (velocity, deflection, bend), the struck contact's age, and its collider. */
export interface Petal {
  mesh: T.Mesh<T.BufferGeometry, PetalMaterial>; pivot: T.Group; rest: number; seed: number; contactAge: number; velocity: number; deflection: number;
  flower: Flower; collider: PetalCollider; bend: number; lastCollisionBend: number; collisionBase: T.TypedArray;
}
/** One bloom: its stem root and head, pose, petals, the head's and stem's springs, and its world centre and reach. */
export interface Flower {
  id: number; focal: boolean; root: T.Group; head: T.Group; tilt: number; turn: number; petals: Petal[];
  velocity: number; deflection: number; stemVelocity: number; stemDeflection: number; center: T.Vector3; radius: number;
}
export type Garden = ReturnType<typeof createGarden>;
export function createGarden(scene: T.Object3D, tissue: T.Texture = new T.DataTexture(new Uint8Array([230,230,230,255]),1,1)) {
  const flowers: Flower[] = [], petals: Petal[] = [], colliders: PetalCollider[] = [];
  const geometry = Array.from({ length: 7 }, (_, i) => petalGeometry(i));
  const collisionGeometry = Array.from({ length: 7 }, (_, i) => petalGeometry(i, 10, 12));
  const green = new T.MeshPhysicalMaterial({ color: '#215746', roughness: .43, clearcoat: .7, clearcoatRoughness: .2 });
  const stemMaterial = new T.MeshStandardMaterial({ color: '#345d38', roughness: .6 });
  const centerMaterial = new T.MeshStandardMaterial({ color: '#514921', roughness: .84 });
  const pollenMaterial = new T.MeshStandardMaterial({ color: '#eac35f', roughness: .7 });
  const stamenGeometry = new T.SphereGeometry(.024, 5, 4);
  const point = new T.Vector3();
  function addFlower(x: number, z: number, height: number, scale: number, family: number, tilt: number, turn: number, species=flowers.length%3) {
    const id = flowers.length, root = new T.Group();
    // A three-flower material study: central ivory, red daisy, foreground blue daisy.
    const focal=id===0||id===1||id===12;
    root.position.set(x, -1.6, z); root.scale.setScalar(scale); scene.add(root);
    const bend = .15 * Math.sin(id * 2.7);
    const curve = new T.CatmullRomCurve3([new T.Vector3(),new T.Vector3(bend,height*.3,.04),new T.Vector3(-bend,height*.7,.03),new T.Vector3(0,height,0)]);
    root.add(new T.Mesh(new T.TubeGeometry(curve,36,.025,8,false),stemMaterial));
    for (let k=0;k<3;k++) {
      const leaf = new T.Mesh(geometry[(id+k)%7], green);
      leaf.position.set(0,height*(.22+k*.18),0);
      leaf.rotation.set(-.25,k*2.55+id,.35);leaf.scale.set(.23,.55,.75);root.add(leaf);
    }
    const head = new T.Group();head.position.y=height;
    head.rotation.set(tilt,turn,.05*Math.sin(id));root.add(head);
    const flower: Flower={id,focal,root,head,tilt,turn,petals:[],velocity:0,deflection:0,stemVelocity:0,stemDeflection:0,center:new T.Vector3(),radius:1.7*scale};
    // Open poppies, ray daisies, cups, five-point stars and double rosettes.
    const outerCount=[6,12,5,5,9][species];
    const innerCount=[5,0,4,0,8][species];
    for (let k=0;k<outerCount+innerCount;k++) {
      const inner=k>=outerCount, index=inner?k-outerCount:k, count=inner?innerCount:outerCount;
      const pivot=new T.Group();pivot.rotation.order='YXZ';
      pivot.rotation.y=index/count*Math.PI*2+(inner?.46:0);
      // Inner whorl is smaller, higher, and slightly more upright.
      const rest=species===1?.14:species===2?-.28:species===3?.20:species===4?(inner?-.32:-.12):(inner?-.11:.035);
      pivot.rotation.x=rest; pivot.position.y=inner?.06:0;
      const mesh=new T.Mesh(geometry[k%7],flowerMaterial(family,id*.73+k*.21,tissue,focal));
      mesh.scale.setScalar((inner?.73:1)*(.95+.07*Math.sin(k*7.1+id)));
      if(species===1)mesh.scale.multiply(new T.Vector3(.36,.53,1.08));
      if(species===2)mesh.scale.multiply(new T.Vector3(.88,1.3,.9));
      if(species===3)mesh.scale.multiply(new T.Vector3(.46,.42,1.08));
      if(species===4)mesh.scale.multiply(new T.Vector3(.67,1.2,inner?.82:.95));
      pivot.rotation.z=.035*Math.sin(k*4.1+id);pivot.add(mesh);head.add(pivot);
      const collider=new T.Mesh(collisionGeometry[k%7].clone(),mesh.material);
      collider.matrixAutoUpdate=false;
      const petal: Petal={mesh,pivot,rest,seed:k%7,contactAge:10,velocity:0,deflection:0,flower,collider,bend:0,lastCollisionBend:0,collisionBase:collider.geometry.attributes.position.array.slice()};
      collider.userData.petal=petal;petals.push(petal);flower.petals.push(petal);colliders.push(collider);
    }
    const core=new T.Mesh(new T.SphereGeometry(.2,24,12),centerMaterial);
    core.scale.set(1,.5,1);core.position.y=.12;head.add(core);
    const pollen=new T.InstancedMesh(stamenGeometry,pollenMaterial,85),dummy=new T.Object3D();
    for(let i=0;i<85;i++) {
      const a=i*2.399963,r=.12+.19*Math.sqrt(i/85);
      dummy.position.set(Math.sin(a)*r,.16+.09*Math.sin(i*1.7),Math.cos(a)*r);
      dummy.scale.set(.7,1.6,.7);dummy.updateMatrix();pollen.setMatrixAt(i,dummy.matrix);
    }
    head.add(pollen);flowers.push(flower);
  }
  // A low rounded canopy: staggered overlapping blooms, rooted separately in grass.
  // Smaller stars and double blooms bridge the shoulders without making a bouquet.
  addFlower(.10,.20,3.7,.65,0,.63,.5,0);
  addFlower(-1.22,.48,3.65,.72,1,.72,1.7,1);
  addFlower(1.40,.25,3.8,.69,3,.48,2.5,2);
  addFlower(-1.10,-.95,4.65,.61,2,.55,2.2,4);
  addFlower(.95,-1.10,4.7,.60,4,.45,1.8,3);
  addFlower(-2.40,-.90,4.15,.57,1,.42,.5,2);
  addFlower(2.40,-.65,4.10,.55,2,.54,2.1,1);
  addFlower(-.05,-1.25,4.85,.58,1,.52,.7,4);
  addFlower(.15,1.32,3.1,.53,3,.75,1.3,4);
  addFlower(-2.10,1.20,3.15,.55,4,.55,1.2,0);
  addFlower(2.12,1.16,3.15,.52,1,.68,1.5,3);
  addFlower(.98,2.03,2.8,.46,2,.85,.3,2);
  addFlower(-.82,2.08,2.9,.48,4,.7,.9,1);
  addFlower(-3.1,.18,3.4,.53,3,.6,2.2,3);
  addFlower(3.12,.25,3.45,.53,4,.74,1.1,4);
  addFlower(-1.25,1.03,3.4,.43,2,.66,.8,3);
  addFlower(1.25,1.02,3.5,.43,5,.62,2.4,1);
  function step(dt: number,time: number,breeze: number,energy: number) {
    for(const f of flowers) {
      f.velocity+=(-f.deflection*(f.focal?14:12)-f.velocity*(f.focal?3.9:2.6))*dt;f.deflection+=f.velocity*dt;
      if(f.focal){
        f.stemVelocity+=(f.deflection*.6-f.stemDeflection*8-f.stemVelocity*3.7)*dt;
        f.stemDeflection+=f.stemVelocity*dt;
      }
      const wind=Math.sin(time*.56+f.id*.63)*.024+Math.sin(time*.93+f.id)*.009;
      f.root.rotation.z=wind*breeze*2+(f.focal?f.stemDeflection:f.deflection*.3);
      f.root.rotation.x=Math.sin(time*.42+f.id)*.012*breeze;
      f.head.rotation.x=f.tilt+f.deflection+Math.sin(time*.83+f.id)*.012*breeze;
      f.head.rotation.z=Math.sin(time*.65+f.id)*.018*breeze;
      for(const p of f.petals) {
        p.velocity+=(-p.deflection*(f.focal?54+p.seed*3:40)-p.velocity*(f.focal?6.8+p.seed*.2:4.4))*dt;
        if(f.focal){p.contactAge+=dt;p.mesh.material.uniforms.contact.value=Math.exp(-p.contactAge*9.);}
        p.deflection=T.MathUtils.clamp(p.deflection+p.velocity*dt,-.22,.22);
        p.bend=-p.deflection*.65;p.mesh.material.uniforms.bend.value=p.bend;
        if(Math.abs(p.bend-p.lastCollisionBend)>.00002){
        const attribute=p.collider.geometry.attributes.position,uv=p.collider.geometry.attributes.uv;
        for(let i=0;i<attribute.count;i++)attribute.array[i*3+1]=p.collisionBase[i*3+1]+p.bend*uv.getY(i)**2;
        attribute.needsUpdate=true;p.lastCollisionBend=p.bend;
        }
        p.pivot.rotation.x=p.rest+p.deflection+Math.sin(time*1.1+p.seed+f.id)*.008*breeze+energy*.012;
      }
    }
    scene.updateMatrixWorld(true);
    for(const f of flowers) f.head.getWorldPosition(f.center);
    for(const p of petals) p.collider.matrixWorld.copy(p.mesh.matrixWorld);
  }
  step(0,0,.5,0);
  return {flowers,petals,colliders,step};
}
