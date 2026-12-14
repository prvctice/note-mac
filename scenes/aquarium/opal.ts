// Opal is a second lighting environment. The same moving field reaches the
// rear pane, scales and fin membranes, so highlights travel through the tank.
import {shopLighting} from './shop-light.js?v=opal61';
export const opalLighting=`
  ${shopLighting}
  uniform float opal;
  float opalBeam(vec3 p,vec4 source,float t){
    float down=max(.1,5.2-p.y);
    vec2 slope=aquariumSurfaceSlope(vec2(p.x*.5,source.y),t*.72);
    float center=source.x+slope.x*down*.55;
    float width=.55+down*.105;
    float beam=exp(-pow((p.x-center)/width,2.));
    // A finite depth lane: fish enter and leave the light as they swim.
    float depth=exp(-pow((p.z-source.y+slope.y*down*.6)/(1.45+down*.10),2.));
    float folds=.18+.82*pow(.5+.5*sin(p.x*2.6+p.z*.7-p.y*.5+t*.55+slope.y*9.),3.);
    return source.z*beam*depth*folds;
  }
  vec3 opalSideGreen(vec3 p,float t){
    // A broad left-rear shop lamp falls off through the swimming volume.
    vec3 offset=(p-vec3(-6.,2.,-3.5))/vec3(6.,5.,5.5);
    float falloff=exp(-dot(offset,offset));
    return vec3(.20,2.6,.30)*falloff*(.97+.03*sin(t*.43));
  }
  vec3 opalRightWarm(vec3 p){
    // Note-driven light from beyond the right rear pane; broad and soft.
    vec3 offset=(p-vec3(6.,2.2,-4.))/vec3(5.6,5.,5.2);
    float swell=1.-exp(-max(0.,energy)*2.4);
    return vec3(2.4,1.55,.32)*exp(-dot(offset,offset))*swell;
  }
  vec3 opalNeon(vec3 p,float t){
    vec3 radiance=vec3(0.);
    for(int i=0;i<4;i++)radiance+=neonColors[i]*opalBeam(p,neonSources[i],t);
    return radiance*neonPower*4.2;
  }
  vec3 opalFishNeon(vec3 p,vec3 n,vec3 eye,float t,float membrane){
    vec3 radiance=vec3(0.);
    for(int i=0;i<4;i++){
      vec4 source=neonSources[i];
      vec3 direction=normalize(vec3(source.x+(float(i)-1.5)*1.3,4.8,4.5)-p);
      float facing=pow(max(0.,dot(n,direction)),1.35);
      float glint=pow(max(0.,dot(n,normalize(direction+eye))),32.);
      float through=pow(max(0.,dot(-n,direction)),1.5)*membrane;
      radiance+=neonColors[i]*opalBeam(p,source,t)*(facing*1.6+glint*.9+through*1.2);
    }
    return radiance*neonPower*9.5;
  }
  vec3 opalLight(vec3 p,float t){
    vec2 slope=aquariumSurfaceSlope(p.xz,t);
    float bend=slope.x*(6.-p.y)*.6;
    float gold=exp(-pow((p.x-3.1+bend+p.z*.22)/2.1,2.));
    float rose=exp(-pow((p.x+4.5-bend+p.z*.3)/1.7,2.));
    float pearl=exp(-pow((p.x-.4+bend*.4)/.58,2.));
    float caustic=.45+.55*pow(.5+.5*sin(p.x*3.7+p.y*.7+p.z*1.8+t*.7+slope.y*9.),5.);
    vec3 lamp=vec3(1.7,1.4,.48)*gold+vec3(1.25,.10,.28)*rose+vec3(.12,1.1,1.25)*pearl;
    return lamp*(caustic+shopCaustic(p,t)*1.6);
  }
`;
export const opalBackground=`
  vec3 opalTank(vec2 uv,float t,float aspect){
    vec2 q=vec2((uv.x-.5)*aspect*10.,uv.y*10.-5.);
    // Trace from the camera, through the front interface and rear glass,
    // into a street beyond the tank. Light is behind the swimming volume.
    vec4 cp=inverseProjection*vec4(uv*2.-1.,1.,1.);
    vec3 eye=cameraWorld[3].xyz;
    vec3 incident=normalize(mat3(cameraWorld)*(cp.xyz/cp.w));
    vec3 entry=eye+incident*((4.6-eye.z)/incident.z);
    vec3 waterRay=refract(incident,vec3(0.,0.,1.),1./1.333);
    vec3 rear=entry+waterRay*((-5.-entry.z)/waterRay.z);
    vec3 outside=refract(waterRay,vec3(0.,0.,1.),1.333);
    vec3 street=shopRay(rear,outside,t);
    vec3 c=mix(vec3(.022,.054,.060),vec3(.058,.12,.12),smoothstep(0.,1.,uv.y));
    c+=street*(.26+.14*uv.y)*lightPower;
    c+=opalRightWarm(rear)*.20*lightPower;
    vec3 practical=opalLight(vec3(q.x,q.y,-4.),t);
    c+=practical*(.025+.045*uv.y)*lightPower;
    vec3 seep=(opalNeon(vec3(q.x,q.y,-4.),t)+opalNeon(vec3(q.x,q.y,-1.),t))*.5;
    c+=seep*.22;
    // Fine rooted plants sit behind the school; varied focus, length and sway.
    for(int i=0;i<42;i++){
      float k=float(i),seed=hash(vec2(k,17.));
      float x=(seed-.5)*aspect*11.;
      float top=-.4+hash(vec2(k,9.))*3.5;
      float sway=sin(q.y*.48+k+t*.19)*(.05+.08*(q.y+5.)/8.);
      float stem=exp(-pow((q.x-x-sway)/(.009+seed*.020),2.));
      float height=1.-smoothstep(top-.05,top,q.y);
      vec3 stemColor=mix(vec3(.032,.075,.047),vec3(.38,.29,.10),seed);
      c=mix(c,stemColor+practical*.13,stem*height*(.10+seed*.12));
      vec2 leaf=vec2((q.x-x-sin(top*.48+k+t*.19)*.1)/(.09+seed*.07),(q.y-top)/.035);
      float leafMask=1.-smoothstep(.75,1.1,length(leaf));
      c=mix(c,vec3(.15,.22,.075)+practical*.23,leafMask*.32);
    }
    // A shallow view of the bottom recedes to the rear pane. Fish shadows
    // and attenuated light place it below and behind the nearer bodies.
    if(waterRay.y<-.001){
      vec3 floorPoint=entry+waterRay*((-4.85-entry.y)/waterRay.y);
      float floorMask=smoothstep(-5.2,-4.8,floorPoint.z)*(1.-smoothstep(4.3,4.7,floorPoint.z));
      vec3 floorLight=opalLight(floorPoint,t)*aquariumBackShadow(floorPoint+vec3(0.,.03,0.));
      vec3 floorColor=vec3(.026,.067,.066)+street*.065+floorLight*.045+opalRightWarm(floorPoint)*.045*lightPower;
      float recession=clamp((floorPoint.z+5.)/9.6,0.,1.);
      floorColor*=.72+recession*.28;
      c=mix(c,floorColor,floorMask*.75);
    }
    float waterline=.77+sin(uv.x*11.+t*.38)*.004+sin(uv.x*29.-t*.51)*.0015;
    if(uv.y>waterline){
      float distance=uv.y-waterline;
      vec2 s=vec2(q.x+sin(distance*39.+t*.42)*(.07+distance*1.4),1./(distance+.085));
      float folds=sin(s.y*1.7+s.x*.7+t*.55)+sin(s.y*.83-s.x*1.8-t*.38)*.45;
      float sharp=pow(.5+.5*sin(folds*3.1+s.x*2.),12.);
      vec3 reflection=opalLight(vec3(s.x,3.,-2.+folds),t)+opalNeon(vec3(s.x,3.,-2.+folds),t)*.13;
      c=mix(c,vec3(.095,.21,.21)+reflection*(.32+sharp*.52),.72);
      c+=vec3(.36,.35,.16)*pow(.5+.5*sin(s.y*3.+s.x+t*.6),18.)*.22;
      vec3 point=vec3(q.x,5.12,3.-distance*36.);
      vec2 slope=aquariumSurfaceSlope(point.xz,t);
      vec3 normal=normalize(vec3(-slope.x*2.2,1.,-slope.y*2.2));
      vec3 incident=normalize(point-vec3(0.,0.,15.));
      vec3 reflected=reflect(incident,normal);
      c+=shopRay(point,reflected,t)*(.42+sharp*.9)*lightPower;
      c+=opalRightWarm(point)*(.12+sharp*.18)*lightPower;
      // Grazing facets only: sparks move with the actual wave slopes.
      vec3 halfVector=normalize(normalize(vec3(-2.,7.,-4.)-point)-incident);
      float glint=pow(max(0.,abs(dot(normal,halfVector))),220.);
      c+=vec3(5.,3.5,1.5)*glint*lightPower;
      // Small crests catch the shop lamps. Their positions drift with the
      // surface; only occasional alignments bloom into a tiny optical star.
      vec2 tiles=vec2(uv.x*aspect*27.,distance*44.);
      vec2 cell=floor(tiles),f=fract(tiles);
      float seed=hash(cell+31.);
      vec2 center=vec2(.25+hash(cell+7.)*.5,.25+hash(cell+13.)*.5);
      center+=sin(vec2(t*.33,t*.27)+seed*19.)*.08;
      vec2 d=(f-center)*vec2(1.,.62);
      float sparkle=pow(.5+.5*sin(t*.83+seed*41.),30.);
      sparkle*=smoothstep(.55,.94,seed);
      float core=exp(-dot(d,d)*1900.);
      float star=exp(-abs(d.x)*23.-abs(d.y)*240.)+exp(-abs(d.x)*240.-abs(d.y)*32.);
      c+=mix(vec3(2.8,4.,3.7),vec3(5.,2.8,1.1),seed)*(core+star*.32)*sparkle*lightPower;
    }
    float meniscus=exp(-pow((uv.y-waterline)/.0017,2.));
    c+=vec3(.68,.67,.39)*meniscus*.22;
    c*=.82+.18*smoothstep(0.,.20,uv.y);
    return c;
  }
`;
