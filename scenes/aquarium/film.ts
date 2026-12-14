// An art-directed print treatment, not a calibrated emulation of a named stock.
// At amount zero this is exactly the approved optical35 finish.
export const filmFinish = `
  vec2 uv=vUv;
  float frame=floor(time*24.);
  vec2 weave=vec2(noise(vec2(frame*.31,3.7))-.5,noise(vec2(frame*.27,11.2))-.5);
  uv=clamp(uv+weave*film*mix(.72,1.35,opal)/resolution,.001,.999);
  vec3 c=texture2D(map,uv).rgb;
  float breathing=sin(time*.71)*.008+sin(time*1.17+2.)*.004;
  c*=(1.+film*breathing)*mix(1.,1.28,opal);
  // Red-sensitive scatter around exposed highlights, before the print curve.
  vec3 halo=texture2D(bloom,clamp(uv+vec2(.002,-.001),.001,.999)).rgb;
  c+=film*halo*mix(vec3(.12,.026,.006),vec3(.34,.045,.009),opal);
  c=c*1.20/(1.+max(c.r,max(c.g,c.b))*1.05);
  c=pow(max(c,vec3(0.)),vec3(.454545));
  float density=dot(c,vec3(.30,.59,.11));
  // Dense small-gauge color print: deeper cyan shadows, warm clipped lamps.
  if(opal>.5){
    vec3 dense=pow(max(c,vec3(0.)),vec3(1.14,1.10,1.09));
    c=mix(c,dense,film);
  }
  float highlights=smoothstep(.30,.86,density);
  vec3 print=c*mix(vec3(.98,1.008,1.015),vec3(1.035,1.012,.95),highlights);
  // A slight print toe retains the cyan-black tank rather than bleaching it.
  print+=vec3(.004,.003,.001)*(1.-smoothstep(.02,.25,density));
  c=mix(c,print,film);
  c*=1.-.36*pow(length((vUv-.5)*vec2(1.1,.9)),1.5);
  float grain=hash(gl_FragCoord.xy+frame*vec2(17.13,9.71))-.5;
  float clumps=noise(gl_FragCoord.xy/1.65+frame*vec2(7.19,13.51))-.5;
  float exposureGrain=.040+.035*sqrt(max(c.r,max(c.g,c.b)));
  // Correlated emulsion clumps, strongest in midtones; the image stays fluid.
  c+=mix(1.,.74,opal)*grain*exposureGrain*(1.-film*.18);
  c+=mix(1.,.74,opal)*film*clumps*(.045+.045*sin(clamp(density,0.,1.)*3.14159));
  gl_FragColor=vec4(c,1.);
`;

// Broad optical diffusion is band-limited; resolve it before full-size grain.
export const filmDiffusion = `
  vec2 uv=vUv;
  vec3 c=texture2D(map,uv).rgb;

    // The camera sees the finished glass and surface too. Diffusing here,
    // before grain, prevents their later reflections escaping the soft lens.
    float focus=(2.5+softness*8.+film*2.)/resolution.y;
    float breathingFocus=1.+sin(time*.19)*.06;
    vec2 shape=vec2(resolution.y/resolution.x,1.);
    vec3 aperture=vec3(0.),scatter=vec3(0.);float weights=0.;
    for(int i=0;i<20;i++){
      float angle=float(i)*2.399963;
      float r=sqrt((float(i)+.5)/20.);
      vec2 disc=vec2(cos(angle)*.85,sin(angle)*1.5)*r*shape;
      float weight=exp(-r*r*2.);
      vec3 sampleLight=texture2D(map,clamp(uv+disc*focus*breathingFocus,.001,.999)).rgb;
      aperture+=sampleLight*weight;weights+=weight;
      vec3 broad=texture2D(map,clamp(uv+disc*focus*3.6,.001,.999)).rgb;
      float peak=max(broad.r,max(broad.g,broad.b));
      scatter+=broad*smoothstep(.48,1.6,peak)/20.;
    }
    c=mix(c,aperture/weights,.90);
    c+=scatter*(.16+film*.22);
    c+=scatter*vec3(.18,.026,.008)*film;

  gl_FragColor=vec4(c,1.);
`;
