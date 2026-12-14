import * as T from '../shared-pool/vendor/three.module.js';

export function createGrass(scene: T.Object3D) {
  const positions=[],uv=[],indices=[];
  for(let i=0;i<=9;i++) {
    const t=i/9,w=.026*Math.pow(1-t,.7);
    for(const side of [-1,1]) {positions.push(side*w,t,Math.pow(t,2)*.22);uv.push((side+1)/2,t);}
    if(i<9){const a=i*2;indices.push(a,a+2,a+1,a+1,a+2,a+3);}
  }
  const geometry=new T.BufferGeometry();geometry.setAttribute('position',new T.Float32BufferAttribute(positions,3));
  geometry.setAttribute('uv',new T.Float32BufferAttribute(uv,2));geometry.setIndex(indices);
  const material=new T.ShaderMaterial({side:T.DoubleSide,uniforms:{time:{value:0},breeze:{value:.4}},
    vertexShader:`varying vec2 vUv;varying float vShade;uniform float time,breeze;
    void main(){vUv=uv;vec3 p=position;vec3 base=instanceMatrix[3].xyz;
    float wave=sin(time*.8+base.x*.65+base.z*.5)+.4*sin(time*1.35+base.z);
    p.x+=wave*uv.y*uv.y*.13*breeze;
    vec4 world=modelMatrix*instanceMatrix*vec4(p,1.);vShade=.5+.5*sin(base.x*53.+base.z*27.);
    gl_Position=projectionMatrix*viewMatrix*world;}`,
    fragmentShader:`varying vec2 vUv;varying float vShade;
    void main(){vec3 root=vec3(.012,.03,.006),tip=mix(vec3(.07,.16,.025),vec3(.19,.25,.048),vShade);
    vec3 c=mix(root,tip,pow(vUv.y,.7));float ridge=pow(1.-abs(vUv.x*2.-1.),7.);
    c+=vec3(.025,.04,.009)*ridge*vUv.y;gl_FragColor=vec4(c,1.);}`});
  const grass=new T.InstancedMesh(geometry,material,4200),dummy=new T.Object3D();
  for(let i=0;i<4200;i++) {
    // Irregular clumps make a bed rather than an evenly cut lawn.
    const a=i*2.399963,r=8.2*Math.sqrt((i+.5)/4200);
    const x=Math.cos(a)*r,z=Math.sin(a)*r*.75+1.8;
    const patch=.5+.5*Math.sin(x*2.7+Math.cos(z*3));
    dummy.position.set(x,-1.62,z);
    dummy.rotation.set(.05*Math.sin(i),i*1.73,.12*Math.sin(i*3.1));
    dummy.scale.setScalar(.45+patch*.7+(.5+.5*Math.sin(i*7.3))*.55);
    dummy.updateMatrix();grass.setMatrixAt(i,dummy.matrix);
  }
  grass.frustumCulled=false;scene.add(grass);
  const ground=new T.Mesh(new T.PlaneGeometry(45,45),new T.MeshStandardMaterial({color:'#172711',roughness:1}));
  ground.rotation.x=-Math.PI/2;ground.position.y=-1.66;scene.add(ground);
  return {step(time: number,breeze: number){material.uniforms.time.value=time;material.uniforms.breeze.value=breeze;}};
}
