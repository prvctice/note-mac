/* Galaxy's GLSL: the fluid solver (advection, splats, curl, vorticity, divergence, pressure), the surface ripples, the
   particle cloud (update and draw), the bloom chain and the camera (display). The Pop look keeps the original fc646f9
   particle and display programs. Moved verbatim from main.js; every string is byte for byte what it was. */
export const VERT = '#version 300 es\nlayout(location=0) in vec2 aPos;\nout vec2 vUv;\nvoid main(){ vUv = aPos*0.5+0.5; gl_Position = vec4(aPos,0.,1.); }';

export const FRAG_HEAD = '#version 300 es\nprecision highp float;\nprecision highp sampler2D;\nin vec2 vUv;\nout vec4 fragColor;\n';

// `diffuse` blends in the 4-neighbour average each step: for the light field
// this is ink spreading into paper fibre — masses stay soft and airbrushed
// instead of being pulled into thin smoke threads. 0 for velocity.
export const advectionFrag = FRAG_HEAD +
  'uniform sampler2D uVelocity;\nuniform sampler2D uSource;\nuniform vec2 texelSize;\nuniform vec2 sourceTexel;\nuniform float dt;\nuniform float dissipation;\nuniform float diffuse;\n' +
  'void main(){\n' +
  '  vec2 coord = vUv - dt * texture(uVelocity, vUv).xy * texelSize;\n' +
  '  vec4 c = texture(uSource, coord);\n' +
  '  if (diffuse > 0.0) {\n' +
  '    vec4 n = texture(uSource, coord + vec2(sourceTexel.x, 0.)) + texture(uSource, coord - vec2(sourceTexel.x, 0.))\n' +
  '           + texture(uSource, coord + vec2(0., sourceTexel.y)) + texture(uSource, coord - vec2(0., sourceTexel.y));\n' +
  '    c = mix(c, n * 0.25, diffuse);\n' +
  '  }\n' +
  '  fragColor = c * pow(dissipation, dt * 60.0);\n}';

// Splat writes either velocity (dx,dy in color.xy, radial push) or hue-vector
// light (sin*s*amt, cos*s*amt, amt). Light density is capped by uniform scale
// so hue direction survives the clamp.
// `spray` speckles the deposit itself (airbrush droplets / ink on fibre) using a
// hash fixed in FIELD space, so the grain belongs to the light and travels with
// it through the water — texture in the medium, not a mask over the image.
export const splatFrag = FRAG_HEAD +
  'uniform sampler2D uTarget;\nuniform float aspectRatio;\nuniform vec3 color;\nuniform vec2 point;\nuniform float radius;\nuniform float radialStrength;\nuniform float uDensityCeil;\nuniform float spray;\n' +
  'float shash(vec2 p){ p = fract(p * vec2(127.1, 311.7)); p += dot(p, p + 19.19); return fract(p.x * p.y); }\n' +
  'void main(){\n' +
  '  vec2 p = vUv - point; p.x *= aspectRatio;\n' +
  '  float s = exp(-dot(p,p)/radius);\n' +
  '  if (spray > 0.0) {\n' +
  '    float sn = shash(floor(vec2(vUv.x * aspectRatio, vUv.y) * 520.0));\n' +
  '    sn = 0.35 + 0.65 * smoothstep(0.15, 0.85, sn);\n' +
  '    s *= mix(1.0, sn * 1.35, spray);\n' +
  '  }\n' +
  '  vec3 base = texture(uTarget, vUv).xyz;\n' +
  '  vec2 dir = p / (length(p) + 1e-4);\n' +
  '  vec3 result = base + s * color + vec3(dir * radialStrength * s, 0.0);\n' +
  '  if (uDensityCeil > 0.0 && result.z > uDensityCeil) result *= uDensityCeil / max(result.z, 1e-6);\n' +
  '  fragColor = vec4(result, 1.0);\n}';

export const curlFrag = FRAG_HEAD +
  'uniform sampler2D uVelocity;\nuniform vec2 texelSize;\n' +
  'void main(){\n' +
  '  float L = texture(uVelocity, vUv - vec2(texelSize.x,0.)).y;\n' +
  '  float R = texture(uVelocity, vUv + vec2(texelSize.x,0.)).y;\n' +
  '  float T = texture(uVelocity, vUv + vec2(0.,texelSize.y)).x;\n' +
  '  float B = texture(uVelocity, vUv - vec2(0.,texelSize.y)).x;\n' +
  '  fragColor = vec4(0.5*((R-L)-(T-B)), 0., 0., 1.);\n}';

export const vorticityFrag = FRAG_HEAD +
  'uniform sampler2D uVelocity;\nuniform sampler2D uCurl;\nuniform vec2 texelSize;\nuniform float curl;\nuniform float dt;\n' +
  'void main(){\n' +
  '  float L = texture(uCurl, vUv - vec2(texelSize.x,0.)).x;\n' +
  '  float R = texture(uCurl, vUv + vec2(texelSize.x,0.)).x;\n' +
  '  float T = texture(uCurl, vUv + vec2(0.,texelSize.y)).x;\n' +
  '  float B = texture(uCurl, vUv - vec2(0.,texelSize.y)).x;\n' +
  '  float C = texture(uCurl, vUv).x;\n' +
  '  vec2 force = 0.5 * vec2(abs(T)-abs(B), abs(R)-abs(L));\n' +
  '  force /= length(force) + 1e-4;\n' +
  '  force *= curl * C; force.y = -force.y;\n' +
  '  vec2 vel = texture(uVelocity, vUv).xy + force * dt;\n' +
  '  fragColor = vec4(clamp(vel, -1000.0, 1000.0), 0., 1.);\n}';

export const divergenceFrag = FRAG_HEAD +
  'uniform sampler2D uVelocity;\nuniform vec2 texelSize;\n' +
  'void main(){\n' +
  '  float L = texture(uVelocity, vUv - vec2(texelSize.x,0.)).x;\n' +
  '  float R = texture(uVelocity, vUv + vec2(texelSize.x,0.)).x;\n' +
  '  float T = texture(uVelocity, vUv + vec2(0.,texelSize.y)).y;\n' +
  '  float B = texture(uVelocity, vUv - vec2(0.,texelSize.y)).y;\n' +
  '  fragColor = vec4(0.5*((R-L)+(T-B)), 0., 0., 1.);\n}';

export const pressureFrag = FRAG_HEAD +
  'uniform sampler2D uPressure;\nuniform sampler2D uDivergence;\nuniform vec2 texelSize;\n' +
  'void main(){\n' +
  '  float L = texture(uPressure, vUv - vec2(texelSize.x,0.)).x;\n' +
  '  float R = texture(uPressure, vUv + vec2(texelSize.x,0.)).x;\n' +
  '  float T = texture(uPressure, vUv + vec2(0.,texelSize.y)).x;\n' +
  '  float B = texture(uPressure, vUv - vec2(0.,texelSize.y)).x;\n' +
  '  float div = texture(uDivergence, vUv).x;\n' +
  '  fragColor = vec4((L+R+T+B-div)*0.25, 0., 0., 1.);\n}';

export const gradSubFrag = FRAG_HEAD +
  'uniform sampler2D uPressure;\nuniform sampler2D uVelocity;\nuniform vec2 texelSize;\n' +
  'void main(){\n' +
  '  float L = texture(uPressure, vUv - vec2(texelSize.x,0.)).x;\n' +
  '  float R = texture(uPressure, vUv + vec2(texelSize.x,0.)).x;\n' +
  '  float T = texture(uPressure, vUv + vec2(0.,texelSize.y)).x;\n' +
  '  float B = texture(uPressure, vUv - vec2(0.,texelSize.y)).x;\n' +
  '  vec2 vel = texture(uVelocity, vUv).xy - vec2(R-L, T-B);\n' +
  '  fragColor = vec4(vel, 0., 1.);\n}';

// Shared light reconstruction: the field stores (hueSin*s*d, hueCos*s*d, d).
export const LIGHT_LIB =
  'vec3 hsv2rgb(vec3 c){\n' +
  '  vec4 K = vec4(1.0, 2.0/3.0, 1.0/3.0, 3.0);\n' +
  '  vec3 p = abs(fract(c.xxx + K.xyz) * 6.0 - K.www);\n' +
  '  return c.z * mix(K.xxx, clamp(p - K.xxx, 0.0, 1.0), c.y);\n}\n' +
  'vec4 fieldPig(vec4 f){\n' +
  '  float dens = max(f.z, 0.0);\n' +
  '  float conf = clamp(length(f.xy) / max(f.z, 1e-4), 0.0, 1.0);\n' +
  '  float hue = fract(atan(f.x, f.y) / 6.2831853 + 1.0);\n' +
  '  float sat = clamp(0.12 + 1.1 * conf, 0.0, 1.0);\n' +
  '  return vec4(hsv2rgb(vec3(hue, sat, 1.0)), dens);\n}\n' +
  'vec3 fieldLight(vec4 f){ vec4 p = fieldPig(f); return p.rgb * p.a; }\n';

// Surface ripples: a classic damped wave equation on a small RG buffer
// (x = height, y = previous height). Rain and note-strikes splat into it;
// the display pass REFRACTS the light field through its gradient — weather
// bends light, it never adds color (color belongs to the notes).
export const rippleFrag = FRAG_HEAD +
  'uniform sampler2D uRipple;\nuniform sampler2D uVelocity;\nuniform vec2 texelSize;\nuniform vec2 velocityTexel;\nuniform float uPool;\nuniform float uCoupled;\nuniform sampler2D uDuckState;\nuniform float uDucks;\nuniform float uWaveTime;\n' +
  // Wave height and momentum travel together with the existing fluid current.
  'void main(){\n' +
  '  vec2 uv = vUv;\n' +
  '  if (uCoupled > 0.5) {\n' +
  // Inverse Pool projection: sample the screen-space current at this surface point.
  '    vec2 screenUv = uv;\n' +
  '    if (uPool > 0.5) { float y = uv.y/(0.6+0.38*uv.y); float p = 0.6/(1.0-0.38*y); screenUv = vec2((uv.x-0.5)/p+0.5,y); }\n' +
  '    vec2 flow = texture(uVelocity,clamp(screenUv,0.0,1.0)).xy*velocityTexel;\n' +
  // Transform current vectors with the same projection Jacobian as impact centers.
  '    if (uPool > 0.5) { float d = max(0.55,1.0-screenUv.y*0.38); flow = vec2(0.6*flow.x/d+(screenUv.x-0.5)*0.228*flow.y/(d*d),0.6*flow.y/(d*d)); }\n' +
  '    uv -= clamp(flow*(0.35/60.0),-texelSize*0.75,texelSize*0.75);\n' +
  '  }\n' +
  '  vec2 c = texture(uRipple, uv).xy;\n' +
  '  float l = texture(uRipple, uv - vec2(texelSize.x, 0.)).x;\n' +
  '  float r = texture(uRipple, uv + vec2(texelSize.x, 0.)).x;\n' +
  '  float t = texture(uRipple, uv + vec2(0., texelSize.y)).x;\n' +
  '  float b = texture(uRipple, uv - vec2(0., texelSize.y)).x;\n' +
  '  float next = ((l + r + t + b) * 0.5 - c.y) * 0.962;\n' +
  '  if (uCoupled > 0.5) {\n' +
  // Damped height-field waves: bounded depth dependence allows stronger
  // crests to propagate slightly faster. Overlapping waves share momentum.
  '    float speed2 = 0.24*(1.0+0.12*tanh(c.x*3.0));\n' +
  '    next = c.x+(c.x-c.y)*0.975+speed2*(l+r+t+b-4.0*c.x);\n' +
  // Absorb outgoing energy at the simulation boundary instead of box echoes.
  '    vec2 edge = min(uv,1.0-uv)/texelSize;\n' +
  '    float absorb = mix(0.80,0.999,smoothstep(0.0,12.0,min(edge.x,edge.y)));\n' +
  '    next *= absorb; c.x *= absorb;\n' +
  // Small signed displacement under each floating toy excites the live surface.
  '    if(uDucks > 0.5){for(int i=0;i<1;i++){\n' +
  '      vec2 duck=texelFetch(uDuckState,ivec2(i,0),0).xy;float p=.6/max(.55,1.-duck.y*.38);\n' +
  '      vec2 center=vec2((duck.x-.5)*p+.5,duck.y*p);\n' +
  '      vec2 q=(uv-center)*vec2(texelSize.y/texelSize.x,1.);\n' +
  '      float r=dot(q,q)/.0049152;\n' +
  '      next += (1.-r)*exp(-r)*sin(uWaveTime*1.7+float(i)*2.1)*.00045;\n' +
  '    }}\n' +
  '  }\n' +
  '  fragColor = vec4(next, c.x, 0., 1.);\n}';

// Particle update: MRT (state + color). Ring-buffer respawn: particles whose
// index falls in this frame's spawn window are reborn at one of up to 8
// emitters (chosen by cumulative share); everyone else rides the water.
export const particleUpdateFrag = FRAG_HEAD.replace('out vec4 fragColor;', 'layout(location=0) out vec4 oState;\nlayout(location=1) out vec4 oColor;') +
  'uniform sampler2D uState;\nuniform sampler2D uColor;\nuniform sampler2D uVelocity;\n' +
  'uniform vec2 velTexel;\nuniform float dt;\nuniform float uTime;\nuniform float uAspect;\nuniform float uDrift;\nuniform float uFilament;\n' +
  'uniform int uCount;\nuniform int uSpawnStart;\nuniform int uSpawnEnd;\nuniform int uEmitterCount;\n' +
  'uniform vec4 uEmitPos[8];\nuniform vec4 uEmitColor[8];\n' +
  'float seedHash(uint x){ x ^= x >> 16; x *= 2146121005u; x ^= x >> 15; x *= 2221713035u; x ^= x >> 16; return float(x >> 8) / 16777216.0; }\n' +
  'float hash(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }\n' +
  'void main(){\n' +
  '  ivec2 ts = textureSize(uState, 0);\n' +
  '  ivec2 ip = ivec2(gl_FragCoord.xy);\n' +
  '  int idx = ip.y * ts.x + ip.x;\n' +
  '  vec4 st = texture(uState, vUv);\n' +
  '  vec4 col = texture(uColor, vUv);\n' +
  '  bool inWin = (uSpawnEnd >= uSpawnStart) ? (idx >= uSpawnStart && idx < uSpawnEnd) : (idx >= uSpawnStart || idx < uSpawnEnd);\n' +
  '  if (inWin && uEmitterCount > 0) {\n' +
  '    int span = (uSpawnEnd >= uSpawnStart) ? (uSpawnEnd - uSpawnStart) : (uCount - uSpawnStart + uSpawnEnd);\n' +
  '    int rel = (idx >= uSpawnStart) ? (idx - uSpawnStart) : (idx + uCount - uSpawnStart);\n' +
  '    float f = (float(rel) + 0.5) / float(max(span, 1));\n' +
  '    int e = 0;\n' +
  '    for (int i = 0; i < 8; i++) { if (i < uEmitterCount - 1 && f > uEmitPos[i].w) e = i + 1; }\n' +
  // Decorrelated seeds: consecutive indices must not land on a lattice (a
  // small trickle of motes spawned as a neat dotted square otherwise).
  // Integer avalanche avoids the float precision lattice at large indices.
  '    uint sd = uint(idx) ^ (uint(uTime * 1000.0) * 747796405u);\n' +
  '    float h1 = seedHash(sd);\n' +
  '    float h2 = seedHash(sd ^ 2891336453u);\n' +
  '    float h3 = seedHash(sd ^ 1181783497u);\n' +
  '    float h4 = seedHash(sd ^ 42595009u);\n' +
  '    float a = h1 * 6.2831853;\n' +
  '    float r = sqrt(h2) * uEmitPos[e].z;\n' +
  '    vec2 pos = uEmitPos[e].xy + vec2(cos(a) / uAspect, sin(a)) * r;\n' +
  '    if(uFilament>.5){vec2 center=(uEmitPos[e].xy-.5)*vec2(uAspect,1.);vec2 axis=normalize(vec2(-center.y,center.x)+vec2(.001));vec2 across=vec2(-axis.y,axis.x);pos=uEmitPos[e].xy+(axis*(h1-.5)*r*2.5+across*(h2-.5)*r*.32)/vec2(uAspect,1.); }\n' +
  '    float lifeMax = 4.0 + h3 * 10.0;\n' +
  '    oState = vec4(pos, 1.0, lifeMax);\n' +
  '    oColor = vec4(uEmitColor[e].rgb, 0.55 + h4 * 0.9);\n' +
  '    return;\n' +
  '  }\n' +
  '  if (st.z <= 0.0) { oState = st; oColor = col; return; }\n' +
  '  vec2 vel = texture(uVelocity, st.xy).xy;\n' +
  // each mote rides the current at its own pace (lifeMax doubles as a seed) —
  // a cloud reads as particles only when neighbours disagree about speed
  '  float pace = 0.5 + 1.0 * hash(vec2(st.w * 7.3, 3.7));\n' +
  '  vec2 pos = st.xy + vel * velTexel * dt * pace;\n' +
  // Coherent, particle-owned drift: detail travels with the material instead
  // of resampling random noise at every position and frame.
  '  float phase = st.w * 17.31;\n' +
  '  vec2 wander = vec2(sin(phase + uTime * 0.63 + st.y * 9.0), cos(phase * 1.7 + uTime * 0.47 + st.x * 9.0));\n' +
  '  pos += wander * uDrift * dt * mix(.32,.08,uFilament) * vec2(1.0 / uAspect, 1.0);\n' +
  '  if(uFilament>.5){vec2 d=(st.xy-.5)*vec2(uAspect,1.);pos+=vec2(-d.y,d.x)*dt*.03/vec2(uAspect,1.); }\n' +
  '  pos = clamp(pos, 0.0, 1.0);\n' +
  '  oState = vec4(pos, st.z - dt / st.w, st.w);\n' +
  '  oColor = col;\n}';

// Same projective plane as the Pool floor, packed inside the wave texture.
export const POOL_SURFACE =
  'vec2 poolSurface(vec2 uv){ float p = 0.6/max(0.55,1.0-uv.y*0.38); return vec2((uv.x-0.5)*p+0.5,uv.y*p); }\n';

export const particleVert = '#version 300 es\n' +
  'uniform sampler2D uState;\nuniform sampler2D uColor;\nuniform ivec2 uTexSize;\nuniform float uPointSize;\n' +
  'uniform sampler2D uRipple;\nuniform sampler2D uField;\nuniform vec2 uRippleTexel;\nuniform float uTime;\nuniform float uGlyph;\nuniform float uSubmerged;\nuniform float uFilament;\nuniform sampler2D uVelocity;\n' +
  POOL_SURFACE +
  'out vec4 vCol;\nout vec4 vMaterial;\nout vec2 vAxis;\n' +
  'void main(){\n' +
  '  vAxis=vec2(1.,0.);\n' +
  '  int idx = gl_VertexID;\n' +
  '  ivec2 tc = ivec2(idx % uTexSize.x, idx / uTexSize.x);\n' +
  '  vec4 st = texelFetch(uState, tc, 0);\n' +
  '  vec4 col = texelFetch(uColor, tc, 0);\n' +
  '  if (st.z <= 0.0) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); gl_PointSize = 0.0; vCol = vec4(0.0); vMaterial = vec4(0.0); return; }\n' +
  '  gl_Position = vec4(st.xy * 2.0 - 1.0, 0.0, 1.0);\n' +
  '  float t = st.z;\n' +
  '  float a = min(1.0, (1.0 - t) * 6.0) * pow(t, 0.7);\n' +
  // A stable optical identity for each mote, derived from its stored lifetime.
  // Broad defocused dust carries the cloud; rare facets retain pixel glints.
  '  float seed = fract(st.w * 7.137);\n' +
  '  float focus = smoothstep(0.18, 0.85, seed);\n' +
  '  vec2 surfaceUv = uSubmerged > 0.5 ? poolSurface(st.xy) : st.xy;\n' +
  '  vec2 slope = vec2(texture(uRipple, surfaceUv + vec2(uRippleTexel.x,0.)).x - texture(uRipple, surfaceUv - vec2(uRippleTexel.x,0.)).x, texture(uRipple, surfaceUv + vec2(0.,uRippleTexel.y)).x - texture(uRipple, surfaceUv - vec2(0.,uRippleTexel.y)).x);\n' +
  '  float angle = st.w * 2.4 + uTime * (0.12 + seed * 0.18) + dot(slope, vec2(12.,-9.));\n' +
  '  float glint = pow(max(0.0, cos(angle)), 16.0) * smoothstep(0.72,0.96,seed);\n' +
  '  float density = max(0.0, texture(uField, st.xy).z);\n' +
  '  float veil = 1.0 / (1.0 + density * (1.0-focus) * 0.35);\n' +
  // Selected motes begin as square lens flares, separate into four points,
  // then settle into the ordinary dust. Age is in seconds, not frame count.
  '  float age = (1.0 - t) * st.w;\n' +
  '  float flare = smoothstep(0.60,0.82,seed);\n' +
  '  float breakup = smoothstep(0.25,1.5,age);\n' +
  '  float flareLife = 1.0-smoothstep(1.1,2.3,age);\n' +
  '  a = mix(a, min(1.0,age / 0.06) * pow(t,0.7), flare);\n' +
  '  float spread = mix(2.5, 0.8, focus) + flare * flareLife * 2.4;\n' +
  '  spread = mix(spread,mix(2.8,1.45,focus),uSubmerged);\n' +
  '  gl_PointSize = max(1.0, uPointSize * col.a * (0.7 + 0.3 * t) * mix(spread,1.0,uGlyph));\n' +
  '  float energy = mix(0.24, 1.05, focus) + glint * 1.6;\n' +
  '  energy = mix(energy,mix(0.18,0.48,focus)+glint*0.12,uSubmerged);\n' +
  '  if(uFilament>.5){vec2 current=texture(uVelocity,st.xy).xy;vAxis=normalize(current+vec2(.001));gl_PointSize*=mix(2.2,4.2,focus);energy*=mix(.09,.58,focus);veil*=1./(1.+density*.5); }\n' +
  '  vCol = vec4(col.rgb, a * mix(energy * veil,1.0,uGlyph));\n' +
  '  vMaterial = vec4(focus, breakup, flare * flareLife, glint);\n}';

export const particleFrag = FRAG_HEAD.replace('in vec2 vUv;\n', '') +
  'in vec4 vCol;\nin vec4 vMaterial;\nin vec2 vAxis;\nuniform float uFilament;\nuniform float uGain;\nuniform float uGlyph;\nuniform float uSubmerged;\n' +
  'void main(){\n' +
  '  vec2 d = gl_PointCoord - 0.5;\n' +
  '  float r2 = dot(d, d) * 4.0;\n' +
  '  float m;\n' +
  '  if(uFilament>.5){\n' +
  '    vec2 q=vec2(dot(d,vAxis),dot(d,vec2(-vAxis.y,vAxis.x)));q.y*=mix(3.,7.,vMaterial.x);\n' +
  '    float thread=exp(-dot(q,q)*18.);float dust=exp(-r2*12.);m=mix(thread,dust,smoothstep(.90,.98,vMaterial.x))*(1.-smoothstep(.75,1.,r2));\n' +
  '  } else if (uSubmerged > 0.5) {\n' +
  // Pool: suspended light with a continuous falloff, no square or cross motif.
  '    vec2 q = d*vec2(1.0,1.0+vMaterial.x*0.3);\n' +
  '    m = exp(-dot(q,q)*20.0)*(1.0-smoothstep(0.6,1.0,r2));\n' +
  '  } else if (uGlyph > 0.5) {\n' +
  // scanner glyph: a center pixel with four corner pixels (Death Stranding
  // terrain-scan dots), crisp, no skirt
  '    ivec2 c = ivec2(floor(gl_PointCoord * 5.0));\n' +
  '    bool center = (c.x == 2 && c.y == 2);\n' +
  '    bool corner = (c.x == 0 || c.x == 4) && (c.y == 0 || c.y == 4);\n' +
  '    m = (center || corner) ? 1.0 : 0.0;\n' +
  '  } else {\n' +
  // Screen-aligned optical square opens into separated round points.
  // The faint cross belongs to the young flare; it fades with the square.
  '    float roundCore = exp(-r2 * mix(3.0,7.0,vMaterial.x));\n' +
  '    float square = 1.0-smoothstep(0.23,0.32,max(abs(d.x),abs(d.y)));\n' +
  '    vec2 cell = abs(d)-vec2(mix(0.08,0.26,vMaterial.y));\n' +
  '    float dots = 1.0-smoothstep(0.045,0.105,length(cell));\n' +
  '    float crossLight = (exp(-abs(d.x)*45.0)+exp(-abs(d.y)*45.0))*0.10;\n' +
  '    float flare = mix(square+crossLight,dots,vMaterial.y);\n' +
  '    m = mix(roundCore,flare,vMaterial.z) * (1.0-smoothstep(0.85,1.0,r2));\n' +
  '  }\n' +
  '  fragColor = vec4(vCol.rgb * vCol.a * m * uGain, 1.0);\n}';

// Half-res light (field underglow + particle cloud) for the bloom chain.
export const lightFrag = FRAG_HEAD + 'uniform sampler2D uField;\nuniform sampler2D uCloud;\n' + LIGHT_LIB +
  'void main(){ fragColor = vec4(fieldLight(texture(uField, vUv)) + texture(uCloud, vUv).rgb * 0.6, 1.0); }';

export const blurFrag = FRAG_HEAD +
  'uniform sampler2D uSource;\nuniform vec2 uDir;\nuniform vec2 texelSize;\n' +
  'void main(){\n' +
  '  vec3 sum = texture(uSource, vUv).rgb * 0.227;\n' +
  '  vec2 o1 = uDir * texelSize * 1.3846;\n' +
  '  vec2 o2 = uDir * texelSize * 3.2307;\n' +
  '  sum += (texture(uSource, vUv + o1).rgb + texture(uSource, vUv - o1).rgb) * 0.3162;\n' +
  '  sum += (texture(uSource, vUv + o2).rgb + texture(uSource, vUv - o2).rgb) * 0.0702;\n' +
  '  fragColor = vec4(sum, 1.0);\n}';

// The camera: sharp light + bloom, filmic curve, blue-black ground, subtle
// chromatic fringe on the glow, fine grain, breathing vignette.
export const displayFrag = FRAG_HEAD + POOL_SURFACE +
  'uniform sampler2D uField;\nuniform sampler2D uBloom;\nuniform sampler2D uRipple;\nuniform sampler2D uCloud;\nuniform vec2 uRippleTexel;\nuniform vec2 texelSize;\nuniform float uExposure;\nuniform float uRichColor;\nuniform float uFilament;\nuniform float uGrain;\nuniform float uTime;\n' +
  LIGHT_LIB +
  'float hash(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }\n' +
  'uniform float uLightMode;\n' +
  'uniform vec3 uTimeTint;\n' +
  'uniform float uPrint;\n' +
  'uniform float uCell;\n' +
  'uniform float uMono;\n' +
  // Riso / airbrush finishing: tone becomes stochastic ink dots in a grain that
  // is FIXED to the paper (screen space, never animated) so the light moves
  // through it like ink somehow alive on a print. Soft-edged dots keep the
  // average tone honest; misregistered color layers come from the sampling.
  // uCell is in device pixels, scaled from CSS px so dots stay riso-sized on
  // 2x/3x displays instead of collapsing into sand.
  'vec3 stipple(vec3 d, vec2 fc, float amt){\n' +
  '  vec2 gc = floor(fc / uCell);\n' +
  '  float n0 = hash(gc + 0.37);\n' +
  '  vec3 n = vec3(hash(gc * 1.31 + 7.1), n0, hash(gc * 0.77 + 19.3));\n' +
  '  n = mix(vec3(n0), n, 0.08);\n' +           // one grain for all plates, a whisper of drift
  '  float k = 0.42;\n' +                        // very soft dots: tooth, never a mask
  '  vec3 s = smoothstep(n - k, n + k, d * 1.02);\n' +
  '  float tooth = 0.95 + 0.10 * hash(floor(fc / (uCell * 2.6)) + 3.3);\n' +
  '  return mix(d, s * tooth, amt);\n}\n' +
  'void main(){\n' +
  // The water surface: refract every light lookup through the ripple field's
  // gradient, so rings bend the notes' light instead of painting their own.
  '  vec2 surfaceUv = uLightMode > 2.5 ? poolSurface(vUv) : vUv;\n' +
  '  float rh = texture(uRipple, surfaceUv).x;\n' +
  '  float rl = texture(uRipple, surfaceUv - vec2(uRippleTexel.x, 0.)).x;\n' +
  '  float rr = texture(uRipple, surfaceUv + vec2(uRippleTexel.x, 0.)).x;\n' +
  '  float rt = texture(uRipple, surfaceUv + vec2(0., uRippleTexel.y)).x;\n' +
  '  float rb = texture(uRipple, surfaceUv - vec2(0., uRippleTexel.y)).x;\n' +
  '  vec2 rgrad = vec2(rr - rl, rt - rb);\n' +
  '  vec2 ruv = vUv + rgrad * 0.055;\n' +
  '  vec4 pig = fieldPig(texture(uField, ruv));\n' +
  // Mono: the swirls become milky monochrome (the Scan preset); the particle
  // cloud keeps its color — a colored readout over a grayscale terrain.
  '  if (uMono > 0.5) pig.rgb = vec3(0.12 + 0.55 * dot(pig.rgb, vec3(0.299, 0.587, 0.114)));\n' +
  '  vec3 light = pig.rgb * pig.a;\n' +
  // print misregistration: the R and B ink layers sit a hair off the G plate
  '  if (uPrint > 0.01 && uLightMode < 1.5) {\n' +
  '    vec2 misR = vec2( 1.7, -0.8) * texelSize * uPrint * 1.4;\n' +
  '    vec2 misB = vec2(-1.2,  1.3) * texelSize * uPrint * 1.4;\n' +
  '    light.r = fieldLight(texture(uField, ruv + misR)).r;\n' +
  '    light.b = fieldLight(texture(uField, ruv + misB)).b;\n' +
  '  }\n' +
  // the particle cloud is the visible substance; it refracts like the field
  '  light += texture(uCloud, ruv).rgb;\n' +
  '  vec2 toC = vUv - 0.5;\n' +
  '  float r2 = dot(toC, toC);\n' +
  '  vec2 ca = toC * (0.006 + r2 * 0.012) * (1.0 - uMono);\n' +   // no color fringing in mono
  '  vec3 bloom;\n' +
  '  bloom.r = texture(uBloom, ruv + ca).r;\n' +
  '  bloom.g = texture(uBloom, ruv).g;\n' +
  '  bloom.b = texture(uBloom, ruv - ca).b;\n' +
  '  if (uMono > 0.5) bloom = vec3(dot(bloom, vec3(0.299, 0.587, 0.114)));\n' +
  '  vec3 color;\n' +
  '  float g = (hash(gl_FragCoord.xy + fract(uTime) * 31.7) - 0.5) * uGrain;\n' +
  '  if (uLightMode > 1.5) {\n' +
  // Clear-water study: two apparent depths under a refracting surface.
  // The studio reflection is procedural, with no extra scene or render target.
  // This is layered screen-space optics, not a volumetric ray tracer.
  '    float pool = step(2.5,uLightMode);\n' +
  '    float t2 = uTime;\n' +
  '    float aspect = uRippleTexel.y / uRippleTexel.x;\n' +
  '    vec2 p = (vUv - 0.5) * vec2(aspect,1.0);\n' +
  '    vec2 aw = vec2(\n' +
  '      sin(p.y*7.0+t2*0.38) + 0.45*sin(p.x*9.0+p.y*5.0-t2*0.51),\n' +
  '      sin(p.x*6.3-t2*0.31) + 0.4*sin(p.y*10.0-p.x*4.0+t2*0.43)\n' +
  '    ) * 0.003;\n' +
  '    vec2 slope = (rgrad * 2.6 + aw) * mix(1.0,0.9,pool);\n' +
  '    vec3 N = normalize(vec3(-slope*18.0,1.0));\n' +
  '    vec3 V = normalize(vec3(p*0.48+vec2(0.0,-0.28),1.4));\n' +
  '    float ndv = max(dot(N,V),0.0);\n' +
  '    float fresnel = 0.0204 + 0.9796*pow(1.0-ndv,5.0);\n' +
  '    vec3 ray = refract(-V,N,1.0/1.333);\n' +
  '    vec3 flatRay = refract(-V,vec3(0.0,0.0,1.0),1.0/1.333);\n' +
  '    vec2 bend = ray.xy/max(-ray.z,0.2)-flatRay.xy/max(-flatRay.z,0.2);\n' +
  '    bend.x /= aspect;\n' +
  '    vec2 nearUv = clamp(vUv+bend*0.075,vec2(0.001),vec2(0.999));\n' +
  '    vec2 deepUv = clamp(vUv+bend*0.24,vec2(0.001),vec2(0.999));\n' +
  '    vec3 nearLight = texture(uCloud,nearUv).rgb;\n' +
  '    vec3 deepLight = fieldLight(texture(uField,deepUv));\n' +
  '    float pathLength = 0.24/max(-ray.z,0.2);\n' +
  '    vec3 transmission = exp(-vec3(0.22,0.075,0.035)*pathLength);\n' +
  '    float focusing = clamp(1.0+(rl+rr+rt+rb-4.0*rh)*9.0,0.8,1.25);\n' +
  '    vec3 underneath = vec3(0.018,0.025,0.031)*mix(vec3(1.0),uTimeTint,0.25);\n' +
  // A receding ceramic floor below the surface and suspended light.
  // Sample in refracted coordinates so the pattern belongs below the water.
  '    if (pool > 0.5) {\n' +
  // Project a gently tilted floor, with the vanishing point outside the frame.
  // More water lies between the camera and the far edge; its refraction and
  // loss of contrast increase while the surface reflection stays sharp.
  '      float floorDistance = 1.0/max(0.62,1.0-vUv.y*0.38);\n' +
  '      vec2 floorUv = vUv+bend*0.40*floorDistance;\n' +
  '      float projection = 1.0/max(0.55,1.0-floorUv.y*0.38);\n' +
  '      vec2 floorPlane = vec2((floorUv.x-0.5)*projection+0.5,floorUv.y*projection);\n' +
  '      vec2 tiles = floorPlane*vec2(aspect*13.5,3.51);\n' +
  '      vec2 cell = fract(tiles);\n' +
  '      vec2 edge = min(cell,1.0-cell);\n' +
  '      vec2 aa = max(fwidth(tiles)*mix(1.0,2.4,smoothstep(0.0,1.0,vUv.y)),vec2(0.0001));\n' +
  '      vec2 interior = smoothstep(vec2(0.013,0.0034)-aa,vec2(0.013,0.0034)+aa,edge);\n' +
  '      float grout = 1.0-interior.x*interior.y;\n' +
  '      float variation = hash(floor(tiles)+13.7)-0.5;\n' +
  '      vec3 ceramic = vec3(0.62,1.10,1.15)*(1.0+variation*0.015);\n' +
  '      underneath = mix(ceramic,vec3(0.36,0.55,0.63),grout*0.38)*transmission;\n' +
  '      vec3 floorTransmission = exp(-vec3(0.95,0.42,0.29)*(floorDistance-0.75));\n' +
  '      vec3 waterVeil = vec3(0.24,0.64,0.72);\n' +
  '      underneath = underneath*floorTransmission+waterVeil*(1.0-floorTransmission);\n' +
  '      underneath *= 0.97+0.03*focusing;\n' +
  // Keep chroma in the body of the light; reserve brightness for its core.
  '      float peak = max(nearLight.r,max(nearLight.g,nearLight.b));\n' +
  '      vec3 jewel = pow(nearLight/max(peak,0.0001),vec3(1.65));\n' +
  '      underneath *= mix(vec3(1.0),0.32+0.68*jewel,0.32*(1.0-exp(-peak*1.6)));\n' +
  '      nearLight = jewel*peak*0.72;\n' +
  '      float deepPeak = max(deepLight.r,max(deepLight.g,deepLight.b));\n' +
  '      deepLight = pow(deepLight/max(deepPeak,0.0001),vec3(1.45))*deepPeak*0.75;\n' +
  '    }\n' +
  '    underneath += (nearLight+deepLight*transmission*focusing)*uExposure*mix(1.0,0.9,pool);\n' +
  '    underneath += texture(uBloom,deepUv).rgb*uExposure*mix(0.32,0.18,pool);\n' +
  '    vec3 reflected = reflect(-V,N);\n' +
  '    vec2 env = reflected.xy/max(reflected.z+0.65,0.2);\n' +
  '    float stripAxis = env.x+env.y*0.42+0.12;\n' +
  '    float strip = exp(-pow(stripAxis/mix(0.014,0.045,pool),2.0))*exp(-pow((env.y-0.06)/0.55,6.0));\n' +
  '    float softbox = exp(-pow((env.x-env.y*0.35-0.26)/0.16,4.0)-pow((env.y+0.12)/0.38,4.0));\n' +
  '    float rim = exp(-pow((env.x+env.y*0.25+0.30)/mix(0.012,0.035,pool),2.0))*exp(-pow(env.y/0.48,6.0));\n' +
  '    vec3 environment = vec3(0.09,0.115,0.14);\n' +
  '    environment += vec3(1.0,0.94,0.84)*strip*mix(4.0,1.1,pool);\n' +
  '    environment += vec3(0.72,0.85,1.0)*softbox*2.2;\n' +
  '    environment += vec3(0.85,0.94,1.0)*rim*mix(2.8,0.65,pool);\n' +
  // A broad overhead source moves across the surface normal, above the floor.
  '    float ambientPanel = exp(-pow((env.x+0.06)/0.44,4.0)-pow((env.y+0.20)/0.23,2.0));\n' +
  '    environment += pool*vec3(0.78,1.0,0.94)*ambientPanel*7.0;\n' +
  '    vec3 hdrW = underneath*(1.0-fresnel)+environment*fresnel;\n' +
  '    color = pow(hdrW/(1.0+hdrW),vec3(0.83));\n' +
  '    color *= 1.0-r2*0.18;\n' +
  '  } else if (uLightMode > 0.5) {\n' +
  // Ink on paper: the same pure light becomes vivid pigment on a pale ground.
  // Multiplicative ink keeps hues saturated (they came from the hue-vector, so
  // they cannot be muddy), bloom tints a soft halo around dense strokes.
  '    vec3 paper = (uMono > 0.5 ? vec3(0.946, 0.949, 0.945) : vec3(0.962, 0.952, 0.932)) * mix(vec3(1.0), uTimeTint, 0.35);\n' +
  '    float w = 1.0 - exp(-pig.a * uExposure * (uMono > 0.5 ? 1.5 : 0.85));\n' +
  '    vec3 inkMul = mix(vec3(1.0), pig.rgb * 0.9, w);\n' +
  '    float bMax = max(bloom.r, max(bloom.g, bloom.b));\n' +
  '    vec3 bloomHue = bloom / max(bMax, 1e-4);\n' +
  '    float bw = clamp(bMax * uExposure * 0.35, 0.0, 1.0);\n' +
  '    vec3 bloomMul = mix(vec3(1.0), bloomHue * 0.94, bw * 0.5);\n' +
  '    color = paper * inkMul * bloomMul;\n' +
  // on paper, additive light is invisible — the cloud is PAINTED on as solid
  // pixels of its own hue (HUD readout dots on the Scan preset, ink on Riso)
  '    vec3 cl = texture(uCloud, ruv).rgb;\n' +
  '    float clum = dot(cl, vec3(0.299, 0.587, 0.114));\n' +
  '    vec3 chue = cl / max(max(cl.r, max(cl.g, cl.b)), 1e-4);\n' +
  // mono: dots are dark ink, coverage gives the grays
  '    if (uMono > 0.5) chue = vec3(0.07);\n' +
  '    color = mix(color, chue * 0.92, clamp(clum * 3.0, 0.0, 1.0));\n' +
  '    color *= 1.0 - r2 * 0.16;\n' +
  '  } else {\n' +
  '    if(uFilament>.5)light=fieldLight(texture(uField,ruv))*.58+texture(uCloud,ruv).rgb*2.8;\n' +
  '    vec3 hdr = (light + bloom * mix(1.35,.32,uFilament)) * uExposure;\n' +
  '    vec3 tone = hdr / (1.0 + hdr);\n' +
  // A shared shoulder preserves RGB ratios instead of bleaching each channel.
  '    float peak = max(hdr.r, max(hdr.g, hdr.b));\n' +
  '    vec3 richTone = hdr / (1.0 + peak);\n' +
  '    tone = mix(pow(tone, vec3(0.83)), richTone * 0.92, uRichColor);\n' +
  '    vec3 ground = vec3(0.030, 0.036, 0.052) * uTimeTint;\n' +
  '    ground += vec3(0.010, 0.012, 0.018) * (1.0 - smoothstep(0.0, 0.55, r2));\n' +
  '    color = ground + tone;\n' +
  '    color *= 1.0 - r2 * 0.42;\n' +
  '  }\n' +
  // Crest shimmer: colorless — brightens ripple crests on dark water, inks
  // them faintly on paper. The surface is visible even where no note lives.
  '  color += vec3(rh) * (uLightMode > 1.5 ? 0.0 : (uLightMode > 0.5 ? -0.07 : 0.09));\n' +
  // ===== PRINT PASS =====
  // Dark grounds: emission is the ink. Light grounds: ink is what darkens paper.
  '  if (uPrint > 0.01 && uLightMode < 1.5) {\n' +
  '    vec3 c = clamp(color, 0.0, 1.0);\n' +
  '    if (uLightMode > 0.5) {\n' +
  '      vec3 ink = 1.0 - c;\n' +
  '      float inkMax = max(ink.r, max(ink.g, ink.b));\n' +
  '      float amtL = uPrint * smoothstep(0.03, 0.16, inkMax);\n' +
  '      color = 1.0 - stipple(ink, gl_FragCoord.xy, amtL);\n' +
  '    } else {\n' +
  // only the light above the ground is ink; the dark ground stays a quiet floor,
  // and faint haze stays smooth (sparse dots everywhere read as static)
  '      vec3 floorC = min(c, vec3(0.085));\n' +
  '      vec3 emit = (c - floorC) / (1.0 - floorC);\n' +
  '      float emitMax = max(emit.r, max(emit.g, emit.b));\n' +
  '      float amtD = uPrint * smoothstep(0.03, 0.16, emitMax);\n' +
  '      color = floorC + stipple(emit, gl_FragCoord.xy, amtD) * (1.0 - floorC);\n' +
  '    }\n' +
  '  }\n' +
  // Night texture comes from moving motes. Keep only a faint camera floor;
  // the intentional paper finish remains available on light grounds.
  '  color += g * (uLightMode > 1.5 ? 0.04 : (uLightMode > 0.5 ? 0.5 : 0.06)) * (1.0 - uPrint);\n' +
  '  fragColor = vec4(clamp(color, 0.0, 1.0), 1.0);\n}';

// Original fc646f9 rendering, preserved for Pop. The float emitter
// intentionally retains the clustered lattice that defines this look.
export const originalParticleUpdateFrag = FRAG_HEAD.replace('out vec4 fragColor;', 'layout(location=0) out vec4 oState;\nlayout(location=1) out vec4 oColor;') +
  'uniform sampler2D uState;\nuniform sampler2D uColor;\nuniform sampler2D uVelocity;\n' +
  'uniform vec2 velTexel;\nuniform float dt;\nuniform float uTime;\nuniform float uAspect;\nuniform float uDrift;\n' +
  'uniform int uCount;\nuniform int uSpawnStart;\nuniform int uSpawnEnd;\nuniform int uEmitterCount;\n' +
  'uniform vec4 uEmitPos[8];\nuniform vec4 uEmitColor[8];\n' +
  'float hash(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }\n' +
  'void main(){\n' +
  '  ivec2 ts = textureSize(uState, 0);\n' +
  '  ivec2 ip = ivec2(gl_FragCoord.xy);\n' +
  '  int idx = ip.y * ts.x + ip.x;\n' +
  '  vec4 st = texture(uState, vUv);\n' +
  '  vec4 col = texture(uColor, vUv);\n' +
  '  bool inWin = (uSpawnEnd >= uSpawnStart) ? (idx >= uSpawnStart && idx < uSpawnEnd) : (idx >= uSpawnStart || idx < uSpawnEnd);\n' +
  '  if (inWin && uEmitterCount > 0) {\n' +
  '    int span = (uSpawnEnd >= uSpawnStart) ? (uSpawnEnd - uSpawnStart) : (uCount - uSpawnStart + uSpawnEnd);\n' +
  '    int rel = (idx >= uSpawnStart) ? (idx - uSpawnStart) : (idx + uCount - uSpawnStart);\n' +
  '    float f = (float(rel) + 0.5) / float(max(span, 1));\n' +
  '    int e = 0;\n' +
  '    for (int i = 0; i < 8; i++) { if (i < uEmitterCount - 1 && f > uEmitPos[i].w) e = i + 1; }\n' +
  // Decorrelated seeds: consecutive indices must not land on a lattice (a
  // small trickle of motes spawned as a neat dotted square otherwise).
  '    float fi = float(idx);\n' +
  '    vec2 sd = vec2(fi * 12.9898 + uTime * 3.3, fi * 78.233 - uTime * 5.1);\n' +
  '    float h1 = hash(sd);\n' +
  '    float h2 = hash(sd.yx + h1 * 41.7);\n' +
  '    float h3 = hash(sd * 0.37 + h2 * 13.1);\n' +
  '    float h4 = hash(sd * 1.31 - h3 * 7.9);\n' +
  '    float a = h1 * 6.2831853;\n' +
  '    float r = sqrt(h2) * uEmitPos[e].z;\n' +
  '    vec2 pos = uEmitPos[e].xy + vec2(cos(a) / uAspect, sin(a)) * r;\n' +
  '    float lifeMax = 4.0 + h3 * 10.0;\n' +
  '    oState = vec4(pos, 1.0, lifeMax);\n' +
  '    oColor = vec4(uEmitColor[e].rgb, 0.55 + h4 * 0.9);\n' +
  '    return;\n' +
  '  }\n' +
  '  if (st.z <= 0.0) { oState = st; oColor = col; return; }\n' +
  '  vec2 vel = texture(uVelocity, st.xy).xy;\n' +
  // each mote rides the current at its own pace (lifeMax doubles as a seed) —
  // a cloud reads as particles only when neighbours disagree about speed
  '  float pace = 0.5 + 1.0 * hash(vec2(st.w * 7.3, 3.7));\n' +
  '  vec2 pos = st.xy + vel * velTexel * dt * pace;\n' +
  '  pos += (vec2(hash(st.xy * 911.0 + uTime), hash(st.xy * 577.0 - uTime)) - 0.5) * uDrift * dt;\n' +
  '  pos = clamp(pos, 0.0, 1.0);\n' +
  '  oState = vec4(pos, st.z - dt / st.w, st.w);\n' +
  '  oColor = col;\n}';

export const originalParticleVert = '#version 300 es\n' +
  'uniform sampler2D uState;\nuniform sampler2D uColor;\nuniform ivec2 uTexSize;\nuniform float uPointSize;\n' +
  'out vec4 vCol;\n' +
  'void main(){\n' +
  '  int idx = gl_VertexID;\n' +
  '  ivec2 tc = ivec2(idx % uTexSize.x, idx / uTexSize.x);\n' +
  '  vec4 st = texelFetch(uState, tc, 0);\n' +
  '  vec4 col = texelFetch(uColor, tc, 0);\n' +
  '  if (st.z <= 0.0) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); gl_PointSize = 0.0; vCol = vec4(0.0); return; }\n' +
  '  gl_Position = vec4(st.xy * 2.0 - 1.0, 0.0, 1.0);\n' +
  '  float t = st.z;\n' +
  '  float a = min(1.0, (1.0 - t) * 6.0) * pow(t, 0.7);\n' +
  '  gl_PointSize = uPointSize * col.a * (0.7 + 0.3 * t);\n' +
  '  vCol = vec4(col.rgb, a);\n}';

export const originalParticleFrag = FRAG_HEAD.replace('in vec2 vUv;\n', '') +
  'in vec4 vCol;\nuniform float uGain;\nuniform float uGlyph;\n' +
  'void main(){\n' +
  '  vec2 d = gl_PointCoord - 0.5;\n' +
  '  float r2 = dot(d, d) * 4.0;\n' +
  '  float m;\n' +
  '  if (uGlyph > 0.5) {\n' +
  // scanner glyph: a center pixel with four corner pixels (Death Stranding
  // terrain-scan dots), crisp, no skirt
  '    ivec2 c = ivec2(floor(gl_PointCoord * 5.0));\n' +
  '    bool center = (c.x == 2 && c.y == 2);\n' +
  '    bool corner = (c.x == 0 || c.x == 4) && (c.y == 0 || c.y == 4);\n' +
  '    m = (center || corner) ? 1.0 : 0.0;\n' +
  '  } else {\n' +
  // a crisp small round mote with a faint skirt — a pinpoint, not a square
  '    m = smoothstep(1.0, 0.55, r2) * 0.35 + smoothstep(0.45, 0.0, r2) * 0.65;\n' +
  '  }\n' +
  '  fragColor = vec4(vCol.rgb * vCol.a * m * uGain, 1.0);\n}';

export const originalDisplayFrag = FRAG_HEAD +
  'uniform sampler2D uField;\nuniform sampler2D uBloom;\nuniform sampler2D uRipple;\nuniform sampler2D uCloud;\nuniform vec2 uRippleTexel;\nuniform vec2 texelSize;\nuniform float uExposure;\nuniform float uRichColor;\nuniform float uGrain;\nuniform float uTime;\n' +
  LIGHT_LIB +
  'float hash(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }\n' +
  'uniform float uLightMode;\n' +
  'uniform vec3 uTimeTint;\n' +
  'uniform float uPrint;\n' +
  'uniform float uCell;\n' +
  'uniform float uMono;\n' +
  // Riso / airbrush finishing: tone becomes stochastic ink dots in a grain that
  // is FIXED to the paper (screen space, never animated) so the light moves
  // through it like ink somehow alive on a print. Soft-edged dots keep the
  // average tone honest; misregistered color layers come from the sampling.
  // uCell is in device pixels, scaled from CSS px so dots stay riso-sized on
  // 2x/3x displays instead of collapsing into sand.
  'vec3 stipple(vec3 d, vec2 fc, float amt){\n' +
  '  vec2 gc = floor(fc / uCell);\n' +
  '  float n0 = hash(gc + 0.37);\n' +
  '  vec3 n = vec3(hash(gc * 1.31 + 7.1), n0, hash(gc * 0.77 + 19.3));\n' +
  '  n = mix(vec3(n0), n, 0.08);\n' +           // one grain for all plates, a whisper of drift
  '  float k = 0.42;\n' +                        // very soft dots: tooth, never a mask
  '  vec3 s = smoothstep(n - k, n + k, d * 1.02);\n' +
  '  float tooth = 0.95 + 0.10 * hash(floor(fc / (uCell * 2.6)) + 3.3);\n' +
  '  return mix(d, s * tooth, amt);\n}\n' +
  'void main(){\n' +
  // The water surface: refract every light lookup through the ripple field's
  // gradient, so rings bend the notes' light instead of painting their own.
  '  float rh = texture(uRipple, vUv).x;\n' +
  '  float rl = texture(uRipple, vUv - vec2(uRippleTexel.x, 0.)).x;\n' +
  '  float rr = texture(uRipple, vUv + vec2(uRippleTexel.x, 0.)).x;\n' +
  '  float rt = texture(uRipple, vUv + vec2(0., uRippleTexel.y)).x;\n' +
  '  float rb = texture(uRipple, vUv - vec2(0., uRippleTexel.y)).x;\n' +
  '  vec2 rgrad = vec2(rr - rl, rt - rb);\n' +
  '  vec2 ruv = vUv + rgrad * 0.055;\n' +
  '  vec4 pig = fieldPig(texture(uField, ruv));\n' +
  // Mono: the swirls become milky monochrome (the Scan preset); the particle
  // cloud keeps its color — a colored readout over a grayscale terrain.
  '  if (uMono > 0.5) pig.rgb = vec3(0.12 + 0.55 * dot(pig.rgb, vec3(0.299, 0.587, 0.114)));\n' +
  '  vec3 light = pig.rgb * pig.a;\n' +
  // print misregistration: the R and B ink layers sit a hair off the G plate
  '  if (uPrint > 0.01) {\n' +
  '    vec2 misR = vec2( 1.7, -0.8) * texelSize * uPrint * 1.4;\n' +
  '    vec2 misB = vec2(-1.2,  1.3) * texelSize * uPrint * 1.4;\n' +
  '    light.r = fieldLight(texture(uField, ruv + misR)).r;\n' +
  '    light.b = fieldLight(texture(uField, ruv + misB)).b;\n' +
  '  }\n' +
  // the particle cloud is the visible substance; it refracts like the field
  '  light += texture(uCloud, ruv).rgb;\n' +
  '  vec2 toC = vUv - 0.5;\n' +
  '  float r2 = dot(toC, toC);\n' +
  '  vec2 ca = toC * (0.006 + r2 * 0.012) * (1.0 - uMono);\n' +   // no color fringing in mono
  '  vec3 bloom;\n' +
  '  bloom.r = texture(uBloom, ruv + ca).r;\n' +
  '  bloom.g = texture(uBloom, ruv).g;\n' +
  '  bloom.b = texture(uBloom, ruv - ca).b;\n' +
  '  if (uMono > 0.5) bloom = vec3(dot(bloom, vec3(0.299, 0.587, 0.114)));\n' +
  '  vec3 color;\n' +
  '  float g = (hash(gl_FragCoord.xy + fract(uTime) * 31.7) - 0.5) * uGrain;\n' +
  '  if (uLightMode > 1.5) {\n' +
  // ===== WATER: a lens, not an illustration =====
  // The surface is a continuously undulating refracting layer. Its slopes are
  // NEVER drawn — they are only visible through what they do to light:
  // (1) strong refraction of the notes' light, (2) a soft moving sheen where
  // the surface catches the light, (3) slight chromatic dispersion. No
  // painted caustic contours, no blue wash.
  '    float t2 = uTime;\n' +
  '    vec2 aw = vec2(\n' +
  '      sin(vUv.y * 7.0 + t2 * 0.55) + 0.6 * sin((vUv.x + vUv.y) * 11.0 - t2 * 0.8) + 0.35 * sin(vUv.y * 19.0 + t2 * 1.1),\n' +
  '      sin(vUv.x * 6.3 - t2 * 0.6) + 0.6 * sin((vUv.y - vUv.x) * 9.5 + t2 * 0.7) + 0.35 * sin(vUv.x * 17.0 - t2 * 0.9)\n' +
  '    ) * 0.004;\n' +
  '    vec2 slope = rgrad * 2.6 + aw;\n' +
  // refract the light field hard through the surface, R/B dispersed slightly
  '    vec3 lightW = fieldLight(texture(uField, vUv + slope * 0.55)) + texture(uCloud, vUv + slope * 0.55).rgb;\n' +
  '    vec3 bloomW;\n' +
  '    bloomW.r = texture(uBloom, vUv + slope * 0.70).r;\n' +
  '    bloomW.g = texture(uBloom, vUv + slope * 0.55).g;\n' +
  '    bloomW.b = texture(uBloom, vUv + slope * 0.40).b;\n' +
  '    vec3 hdrW = (lightW + bloomW * 1.3) * uExposure;\n' +
  '    vec3 toneW = pow(hdrW / (1.0 + hdrW), vec3(0.85));\n' +
  // the ground is neutral; the surface reads only as smooth shading + a glint
  '    vec3 n = normalize(vec3(-slope * 24.0, 1.0));\n' +
  '    vec3 L = normalize(vec3(-0.35, 0.5, 0.8));\n' +
  '    float diff = max(dot(n, L), 0.0);\n' +
  '    float spec = pow(max(dot(normalize(L + vec3(0.0, 0.0, 1.0)), n), 0.0), 130.0);\n' +
  '    vec3 groundW = vec3(0.705, 0.725, 0.745) * (0.80 + 0.26 * diff) * mix(vec3(1.0), uTimeTint, 0.45);\n' +
  '    color = groundW * (1.0 - clamp(pig.a * 0.22, 0.0, 0.4)) + toneW * 0.95 + vec3(spec) * 0.22;\n' +
  '    color *= 1.0 - r2 * 0.24;\n' +
  '  } else if (uLightMode > 0.5) {\n' +
  // Ink on paper: the same pure light becomes vivid pigment on a pale ground.
  // Multiplicative ink keeps hues saturated (they came from the hue-vector, so
  // they cannot be muddy), bloom tints a soft halo around dense strokes.
  '    vec3 paper = (uMono > 0.5 ? vec3(0.946, 0.949, 0.945) : vec3(0.962, 0.952, 0.932)) * mix(vec3(1.0), uTimeTint, 0.35);\n' +
  '    float w = 1.0 - exp(-pig.a * uExposure * (uMono > 0.5 ? 1.5 : 0.85));\n' +
  '    vec3 inkMul = mix(vec3(1.0), pig.rgb * 0.9, w);\n' +
  '    float bMax = max(bloom.r, max(bloom.g, bloom.b));\n' +
  '    vec3 bloomHue = bloom / max(bMax, 1e-4);\n' +
  '    float bw = clamp(bMax * uExposure * 0.35, 0.0, 1.0);\n' +
  '    vec3 bloomMul = mix(vec3(1.0), bloomHue * 0.94, bw * 0.5);\n' +
  '    color = paper * inkMul * bloomMul;\n' +
  // on paper, additive light is invisible — the cloud is PAINTED on as solid
  // pixels of its own hue (HUD readout dots on the Scan preset, ink on Riso)
  '    vec3 cl = texture(uCloud, ruv).rgb;\n' +
  '    float clum = dot(cl, vec3(0.299, 0.587, 0.114));\n' +
  '    vec3 chue = cl / max(max(cl.r, max(cl.g, cl.b)), 1e-4);\n' +
  // mono: dots are dark ink, coverage gives the grays
  '    if (uMono > 0.5) chue = vec3(0.07);\n' +
  '    color = mix(color, chue * 0.92, clamp(clum * 3.0, 0.0, 1.0));\n' +
  '    color *= 1.0 - r2 * 0.16;\n' +
  '  } else {\n' +
  '    vec3 hdr = (light + bloom * 1.35) * uExposure;\n' +
  '    vec3 tone = hdr / (1.0 + hdr);\n' +
  // A shared shoulder preserves RGB ratios instead of bleaching each channel.
  '    float peak = max(hdr.r, max(hdr.g, hdr.b));\n' +
  '    vec3 richTone = hdr / (1.0 + peak);\n' +
  '    tone = mix(pow(tone, vec3(0.83)), richTone * 0.92, uRichColor);\n' +
  '    vec3 ground = vec3(0.030, 0.036, 0.052) * uTimeTint;\n' +
  '    ground += vec3(0.010, 0.012, 0.018) * (1.0 - smoothstep(0.0, 0.55, r2));\n' +
  '    color = ground + tone;\n' +
  '    color *= 1.0 - r2 * 0.42;\n' +
  '  }\n' +
  // Crest shimmer: colorless — brightens ripple crests on dark water, inks
  // them faintly on paper. The surface is visible even where no note lives.
  '  color += vec3(rh) * (uLightMode > 1.5 ? 0.16 : (uLightMode > 0.5 ? -0.07 : 0.09));\n' +
  // ===== PRINT PASS =====
  // Dark grounds: emission is the ink. Light grounds: ink is what darkens paper.
  '  if (uPrint > 0.01) {\n' +
  '    vec3 c = clamp(color, 0.0, 1.0);\n' +
  '    if (uLightMode > 0.5) {\n' +
  '      vec3 ink = 1.0 - c;\n' +
  '      float inkMax = max(ink.r, max(ink.g, ink.b));\n' +
  '      float amtL = uPrint * smoothstep(0.03, 0.16, inkMax);\n' +
  '      color = 1.0 - stipple(ink, gl_FragCoord.xy, amtL);\n' +
  '    } else {\n' +
  // only the light above the ground is ink; the dark ground stays a quiet floor,
  // and faint haze stays smooth (sparse dots everywhere read as static)
  '      vec3 floorC = min(c, vec3(0.085));\n' +
  '      vec3 emit = (c - floorC) / (1.0 - floorC);\n' +
  '      float emitMax = max(emit.r, max(emit.g, emit.b));\n' +
  '      float amtD = uPrint * smoothstep(0.03, 0.16, emitMax);\n' +
  '      color = floorC + stipple(emit, gl_FragCoord.xy, amtD) * (1.0 - floorC);\n' +
  '    }\n' +
  '  }\n' +
  // temporal film grain last, and it steps aside as the print grain takes over
  '  color += g * (uLightMode > 0.5 ? 0.5 : 0.6) * (1.0 - uPrint);\n' +
  '  fragColor = vec4(clamp(color, 0.0, 1.0), 1.0);\n}';
