// The same spatial source illuminates scales, translucent fins and water.
export const lighting=`
  float aquariumSurfaceHeight(vec2 p,float t){
    return sin(dot(p,vec2(1.7,1.1))+t*.83)*.065
      +sin(dot(p,vec2(2.7,-1.6))-t*1.07)*.024
      +sin(dot(p,vec2(4.2,2.3))+t*.57)*.013;
  }
  vec2 aquariumSurfaceSlope(vec2 p,float t){
    return cos(dot(p,vec2(1.7,1.1))+t*.83)*.065*vec2(1.7,1.1)
      +cos(dot(p,vec2(2.7,-1.6))-t*1.07)*.024*vec2(2.7,-1.6)
      +cos(dot(p,vec2(4.2,2.3))+t*.57)*.013*vec2(4.2,2.3);
  }
  float aquariumLight(vec3 p,float t){
    float down=max(.1,6.8-p.y);
    vec2 entry=vec2(p.x-down*.46,p.z+down*.66);
    vec2 slope=aquariumSurfaceSlope(entry,t);
    float bend=slope.x*(.55+down*.35);
    float center=-2.8+down*.46+bend;
    float centerZ=5.4-down*.66+slope.y*down*.27;
    float beam=exp(-pow((p.x-center)/(.42+down*.15),2.));
    float depth=exp(-pow((p.z-centerZ)/(1.3+down*.27),2.));
    float caustic=.43+.57*pow(.5+.5*sin(p.x*3.4-p.y*1.1+p.z*.7+t*.9+slope.y*6.),3.);
    float threadA=exp(-pow((p.x-center-.18*sin(p.z*.6+t*.83))/(.07+down*.023),2.));
    float threadB=exp(-pow((p.x-center-.44-slope.y*down*.48)/(.055+down*.024),2.));
    float split=.55+.45*sin(t*.69+p.z*.8)*sin(t*.69+p.z*.8);
    return (beam*caustic*1.8+threadA*4.8*split+threadB*3.2*(1.4-split))*depth*exp(-down*.035)+.025;
  }
  float aquariumBacklight(vec3 p,float t){
    float down=max(.1,6.2-p.y);
    vec2 slope=aquariumSurfaceSlope(p.xz-vec2(.1,.26)*down,t);
    float center=-.6+down*.10+slope.x*down*.48;
    float fan=exp(-pow((p.x-center)/(.8+down*.25),2.));
    float depth=exp(-pow((p.z-(-3.4+down*.26+slope.y*down*.35))/(1.5+down*.30),2.));
    float focus=.50+.50*pow(.5+.5*sin(p.x*3.2+p.z*2.0-p.y*.65+t*.85+slope.x*5.),4.);
    return fan*depth*focus*1.8*exp(-down*.055);
  }
`;

export const shadowLighting=`
  uniform sampler2D lightDepth;
  uniform mat4 lightMatrix;
  uniform sampler2D backLightDepth;uniform mat4 backLightMatrix;
  float aquariumShadow(vec3 p){
    vec4 projected=lightMatrix*vec4(p,1.);vec3 s=projected.xyz/projected.w;
    if(s.x<0.||s.x>1.||s.y<0.||s.y>1.||s.z<0.||s.z>1.)return 1.;
    float lit=0.;
    for(int x=-1;x<=1;x++)for(int y=-1;y<=1;y++){
      float d=texture2D(lightDepth,s.xy+vec2(float(x),float(y))*.0015).r;
      lit+=step(s.z-.0018,d)/9.;
    }
    return lit;
  }
  float aquariumBackShadow(vec3 p){
    vec4 projected=backLightMatrix*vec4(p,1.);vec3 s=projected.xyz/projected.w;
    if(s.x<0.||s.x>1.||s.y<0.||s.y>1.||s.z<0.||s.z>1.)return 1.;
    float lit=0.;
    for(int x=-1;x<=1;x++)for(int y=-1;y<=1;y++){
      lit+=step(s.z-.0018,texture2D(backLightDepth,s.xy+vec2(float(x),float(y))*.0015).r)/9.;
    }
    return lit;
  }
`;

// Volume integration already averages samples along the ray and is blurred at
// half resolution; a single shadow lookup per light avoids redundant PCF work.
export const volumeShadowLighting=`
  uniform sampler2D lightDepth,backLightDepth;
  uniform mat4 lightMatrix,backLightMatrix;
  float aquariumShadow(vec3 p){
    vec4 q=lightMatrix*vec4(p,1.);vec3 s=q.xyz/q.w;
    if(any(lessThan(s,vec3(0.)))||any(greaterThan(s,vec3(1.))))return 1.;
    return step(s.z-.0018,texture2D(lightDepth,s.xy).r);
  }
  float aquariumBackShadow(vec3 p){
    vec4 q=backLightMatrix*vec4(p,1.);vec3 s=q.xyz/q.w;
    if(any(lessThan(s,vec3(0.)))||any(greaterThan(s,vec3(1.))))return 1.;
    return step(s.z-.0018,texture2D(backLightDepth,s.xy).r);
  }
`;
