// Project each underwater vertex through the water interface before rasterizing.
// Unlike a displacement of the finished picture, this keeps occlusion and
// magnification attached to each fish's actual depth as it swims past the pane.
export const waterProjection=`
  uniform float opticalDepth;
  float paneHeight(vec2 q){
    return sin(q.x*1.23+q.y*.8)*cos(q.y*1.27+sin(q.x*.71))*.018
      +sin(q.x*3.1-q.y*1.7)*.005;
  }
  vec4 aquariumProject(vec3 world){
    vec3 eye=cameraPosition;
    float surfaceZ=4.6;
    float air=max(.1,eye.z-surfaceZ),water=max(0.,surfaceZ-world.z);
    vec2 delta=world.xy-eye.xy;
    float radius=length(delta);
    vec2 direction=delta/max(.00001,radius);
    float virtualDistance=air+water/1.333;
    float sine=clamp(radius/sqrt(radius*radius+virtualDistance*virtualDistance),0.,.94);
    // Solve Snell's law for the air-side angle, using the actual water path.
    for(int i=0;i<4;i++){
      float a=max(.01,1.-sine*sine),w=max(.01,1.-sine*sine/(1.333*1.333));
      float error=air*sine/sqrt(a)+water*sine/(1.333*sqrt(w))-radius;
      float derivative=air/pow(a,1.5)+water/(1.333*pow(w,1.5));
      sine=clamp(sine-error/derivative,0.,.94);
    }
    vec2 entry=eye.xy+direction*air*sine/sqrt(max(.01,1.-sine*sine));
    float h=paneHeight(entry);
    vec2 gradient=vec2(paneHeight(entry+vec2(.01,0.))-h,paneHeight(entry+vec2(0.,.01))-h)/.01;
    // Unequal front/rear slopes act as a weak prism. This field stays fixed
    // to the pane; different depths shift by different amounts through it.
    entry+=gradient*water*.18*opticalDepth;
    vec4 refracted=projectionMatrix*viewMatrix*vec4(entry,surfaceZ,1.);
    vec4 actual=projectionMatrix*viewMatrix*vec4(world,1.);
    actual.xy=refracted.xy/refracted.w*actual.w;
    return actual;
  }
`;
