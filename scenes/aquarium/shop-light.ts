// Analytic rays intersect a small emissive shop-light proxy. This supplements
// rasterized fish/shadow maps; it is not a full path-traced scene.
export const shopLighting=`
  vec3 shopRay(vec3 origin,vec3 ray,float t){
    // Defocused city light on three receding, angled planes outside the tank.
    // Projecting a world ray keeps perspective and parallax tied to the camera.
    vec3 radiance=vec3(0.);
    for(int i=0;i<3;i++){
      float layer=float(i),side=ray.z>0.?1.:-1.;
      vec3 normal=normalize(vec3(.10-layer*.07,0.,1.));
      vec3 wall=vec3(0.,0.,side*(15.+layer*11.));
      float denominator=dot(ray,normal);
      if(abs(denominator)<.001)continue;
      float distance=dot(wall-origin,normal)/denominator;
      if(distance<=0.)continue;
      vec2 p=(origin+ray*distance).xy;
      float scale=1.+layer*.65;
      p/=scale;
      vec2 cyan=(p-vec2(-6.2+layer*.8,2.8))/vec2(2.4,3.1);
      vec2 green=(p-vec2(-5.4+layer*.6,1.9))/vec2(3.1,3.8);
      vec2 red=(p-vec2(4.9-layer*.9,4.8))/vec2(3.3,1.35);
      vec2 amber=(p-vec2(1.7+layer*.7,.8))/vec2(2.9,3.9);
      vec3 light=vec3(.10,.80,.97)*exp(-dot(cyan,cyan))*.38
        +vec3(.24,2.35,.32)*exp(-dot(green,green))
        +vec3(1.25,.12,.24)*exp(-dot(red,red))
        +vec3(.90,.70,.30)*exp(-dot(amber,amber));
      // Broad facade shadows interrupt the wash; no visible tube outlines.
      float occlusion=.72+.28*smoothstep(.3,2.5,abs(p.x+1.8-layer*2.1));
      radiance+=light*occlusion/(1.+layer*.85);
    }
    return radiance*(.96+.025*sin(t*.71)+.015*sin(t*1.17));
  }
  float shopCaustic(vec3 p,float t){
    vec2 q=p.xz+vec2(.18,-.31)*(5.2-p.y);
    float a=sin(q.x*2.2+q.y*1.4+t*.62)+sin(q.x*3.8-q.y*2.1-t*.47)*.5;
    float b=sin(q.y*2.8-q.x*.9-t*.53)+sin(q.x*1.7+q.y*3.3+t*.37)*.42;
    return exp(-abs(a)*22.)+exp(-abs(b)*28.)*.65;
  }
`;
