import type {GLContext} from '../gl/context.js';
import {createProgram,type UniformValue} from '../gl/program.js';
import {bindTarget,createTarget,rgba8Nearest} from '../gl/targets.js';
import {createVideoFrameGate} from '../gl/video-frames.js';
import {airFS,detectFS,timingFS,receiveFS} from './receiver.js';
import * as S from '../halation/shaders.js';
import type {Reels} from './reels.js';

type Inputs=Record<string,UniformValue|WebGLTexture>;

// Undertow's three moving negatives. Project the wave by density, then
// burn the lights into the wet image before the camera sees the result.
const projector=`#version 300 es
    precision highp float;
    uniform sampler2D a0,a1,b0,b1,c0,c1,d0,d1,e0,e1,f0,f1;
    uniform vec3 dissolve, phaseA, phaseB, gain;
    uniform float hdr,warmth,late,rise,horizon,nightPort,breaker,green;
    vec3 project(sampler2D a,sampler2D b,vec2 p,float f) {
      return mix(texture(a,p).rgb,texture(b,p).rgb,f);
    }
    in vec2 uv;out vec4 frag;
    float value(vec3 rgb){return dot(rgb,vec3(.238,.672,.09));}
    void main(){
      // WebKit's video uploads start with the top row.
      vec2 st=vec2(uv.x,1.-uv.y);
      vec2 p=st-.5;
      vec2 beach=.5+p*.987;
      vec2 shoal=.5+p*(.934-.037*rise)+vec2(-.016,-.14+.123*late);
      vec2 closeup=.5+p*(.91-.048*rise)+vec2(.009,.114);
      // The emerald lip crosses the top of its frame. Lower it to meet
      // the waterline of the long shot while it passes through.
      shoal.y-=.176*green;
      closeup.y-=.122*nightPort;
      vec3 coast=mix(project(a0,a1,beach,phaseA.x),project(b0,b1,beach,phaseB.x),dissolve.x);
      vec3 surf=mix(project(c0,c1,shoal,phaseA.y),project(d0,d1,shoal,phaseB.y),dissolve.y);
      vec3 lights=mix(project(e0,e1,closeup,phaseA.z),project(f0,f1,closeup,phaseB.z),dissolve.z);
      float foam=value(surf),sky=value(coast),lamp=value(lights);
      // Washback has a much denser white crest than the original Breaker.
      // Preserve both its texture and the dark rock inside that white.
      foam=mix(foam,.67*foam*foam+.049,breaker);
      // Print the warm coastline into a deep blue negative. White foam
      // bleaches the image, while the dark stones take a second exposure.
      float edge=horizon+.019*st.x;
      float water=smoothstep(edge-.018,edge+.157,st.y);
      // Keep the second image out of the unexposed top of the gate.
      float gate=smoothstep(.006,.087,shoal.y);
      foam=mix(.14,foam,gate);
      float wash=smoothstep(.416,.654,foam);
      float surfLight=smoothstep(.226,.55,foam);
      vec3 salt=vec3(.002,.041,.14)+vec3(0.,.225,.617)*smoothstep(.098,.44,foam);
      salt+=vec3(.093,.511,.29)*surfLight*surfLight;
      salt+=.51*vec3(.94,.74,.41)*wash;
      vec3 scarlet=vec3(.98,.122,.015)*smoothstep(.12,.47,sky);
      vec3 clouds=mix(vec3(.003,.026,.183),vec3(.004,.427,.876),smoothstep(.36,.81,sky));
      clouds+=vec3(.044,.92,.42)*smoothstep(.53,.823,sky);
      clouds*=vec3(.83,1.01,1.22)*(.84+.19*surfLight);
      // Light from the second reel burns into the image at different
      // densities. The darkest rocks print through both exposures.
      vec3 skyprint=mix(clouds,scarlet,smoothstep(.18,horizon+.02,st.y)*(1.-smoothstep(.38,.74,sky)));
      float gap=smoothstep(.165,.84,sky)*smoothstep(.18,.307,st.y);
      vec3 fire=vec3(1.39,.84,.008)*smoothstep(.36,.739,sky);
      float stormBreak=gap*(.42+.46*coast.r-.37*coast.b)*smoothstep(.23,.58,1.-st.x+.28*coast.b);
      fire=mix(fire,coast*vec3(1.11,.83,.44),.57);
      skyprint=mix(skyprint,fire,clamp(1.63*stormBreak,0.,.97));
      skyprint+=vec3(.016,.041,.18)*(1.-water)*smoothstep(.016,.178,sky);
      vec3 sea=salt*(.56+.69*sky);
      sea*=.49+.55*smoothstep(.035,.24,sky);
      vec3 blue=mix(skyprint,sea,water);
      vec3 glow=pow(coast,vec3(1.22,1.28,1.42));
      vec3 sun=glow*vec3(1.29,1.155,.91)*mix(1.,.41+.98*surfLight,water);
      sun+=water*wash*vec3(.438,.378,.091);
      sun+=water*salt*vec3(.12,.26,.46)*(1.-smoothstep(.06,.31,sky));
      // Leave one exposed passage of the shoreline relatively clear.
      sun=mix(sun,glow*vec3(1.285,1.18,1.08),.43);
      vec3 night=vec3(.004,.016,.034)+salt*vec3(.23,.59,.89)*(.211+.79*wash)+clouds*.193*(1.-water);
      // Print the whites of the sun across the two negatives. The
      // original coast's amber opening becomes white hot with new light.
      blue=mix(blue,glow*vec3(1.39,1.21,.95),.83*smoothstep(.70,.97,sky)*(1.-water));
      vec3 tide=mix(blue,sun,warmth);
      night+=glow*vec3(.23,.38,.61)*(1.-.48*water);
      vec3 scene=mix(tide,night,late*.91);
      // Keep the three exposures independent of the receiver.
      scene=mix(scene,scene*(.42+.44*surfLight)+salt*(.66+.31*sky),gain.y*(.17+.83*water)*gate);
      scene+=gain.x*coast*(.39+.61*surfLight);
      scene=mix(scene,surf*vec3(.70,1.24,1.18),green*water*gate*.35);
      float wet=smoothstep(.08,.58,foam+.21*sky);
      float second=gain.z;
      float focus=mix(.075+.12*late,1.,water)*(.58+.42*wet)*(.99-.19*warmth);
      vec3 trails=pow(lights,vec3(1.37,1.18,1.15))*vec3(1.63,1.47,.622)*(.79+.75*lamp);
      float mask=smoothstep(.08,.71,lamp)*focus*min(1.,second*1.59);
      scene*=1.-mask*vec3(.42,.73,.965);
      scene+=second*trails*focus;
      scene+=vec3(.14,.26,.19)*wash*wash*.29*water;
      // Roll off only the brightest overlaps before the wide optical
      // scatter. Leave the small mirror glints free to bloom.
      vec3 hot=max(vec3(0.),scene-1.05);
      scene-=hot*(1.-1./(1.+.60*hot))*(1.-.67*lamp);
      frag=vec4(pow(max(scene,vec3(0.)),vec3(1.52))*hdr,1.);
    }`;

export function renderer(ctx: GLContext) {
  const {gl, canvas} = ctx;
  const wide = !!(gl.getExtension('EXT_color_buffer_float') || gl.getExtension('EXT_color_buffer_half_float'));
  // Only bind active textures. The film pass samples the six scatter levels
  // while the composite passes operate on a separate set of signal buffers.
  function pass(name: string, fragment: string, vertex = S.screenVS) {
    const program = createProgram(ctx, 'blue-hour.' + name, vertex, fragment);
    const uniforms: string[] = [];
    const count = gl.getProgramParameter(program.program, gl.ACTIVE_UNIFORMS);
    for (let i = 0; i < count; i++) uniforms.push(gl.getActiveUniform(program.program, i)!.name.replace(/\[0\]$/, ''));
    return (values: Inputs) => {
      program.use();
      let unit = 0;
      for (const key of uniforms) {
        const value = values[key];
        if (value instanceof WebGLTexture) {
          gl.activeTexture(gl.TEXTURE0 + unit);
          gl.bindTexture(gl.TEXTURE_2D, value);
          program.set(key, unit++);
        } else program.set(key, value);
      }
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };
  }

  const compose=pass('projector',projector);
  const blur = pass('scatter', S.softenFS), film = pass('film', S.filmFS);
  const echo = pass('persistence', S.echoFS), chroma = pass('chroma', S.chromaFS);
  const record = pass('fm', S.fmFS);
  const encode = pass('encode', S.compositeFS), decode = pass('decode', S.decodeFS), tape = pass('tape', S.tapeFS);

  const transmit=pass('air',airFS), detect=pass('separator',detectFS);
  const lock=pass('line-sync',timingFS), receive=pass('receiver',receiveFS);
  const linear = {...rgba8Nearest(gl), filter:gl.LINEAR};
  const format = wide ? {...linear,internalFormat:gl.RGBA16F,type:gl.HALF_FLOAT} : linear;
  const hdr = wide ? 1 : .215;
  const levels = Array.from({length:7},(_,i)=>createTarget(ctx,960>>i,720>>i,format));
  const plate=createTarget(ctx,960,720,format);
  const plane=(f=format)=>createTarget(ctx,756,480,f);
  const history=[plane(),plane()], track=createTarget(ctx,189,480,format);
  const frequency=plane(linear);
  const air=createTarget(ctx,910,480,format);
  const control=(width=1)=>createTarget(ctx,width,480,{...format,filter:gl.NEAREST});
  const detector=control(), oscillator=[control(2),control(2)];
  // Remember native pass sizes once. The film history and line sync are already
  // invalidated on exit, so only the decoded source frames need to stay warm.
  const targets=[...levels,plate,...history,track,frequency,air,detector,...oscillator]
    .map(target=>({target,width:target.width,height:target.height}));
  let parked=false;
  let side=0, hasPast=0, tracking=0;
  let gain=[0,0,0];

  // Interpolate the previous and current picture of each slow-moving
  // source in time. No CPU readback and no repeat uploads between frames.
  function texture(){
    const tex=ctx.createTexture();
    gl.bindTexture(gl.TEXTURE_2D,tex);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR);
    for(const axis of [gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T])
      gl.texParameteri(gl.TEXTURE_2D,axis,gl.CLAMP_TO_EDGE);
    return tex;
  }
  const slots=Array.from({length:6},()=>({
    current:texture(),past:texture(),gate:createVideoFrameGate(),
    video:null as HTMLVideoElement|null, age:1
  }));
  function sample(inputs:Inputs,key:string,index:number,video:HTMLVideoElement,dt:number){
    const pair=slots[index];
    if(pair.gate.fresh(video)){
      [pair.past,pair.current]=[pair.current,pair.past];
      gl.bindTexture(gl.TEXTURE_2D,pair.current);
      gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,video);
      pair.age=pair.video===video ? 0 : 1;
      pair.video=video;
      pair.gate.copied(video);
    }
    pair.age=Math.min(1,pair.age+dt*video.playbackRate*24);
    inputs[key+'0']=pair.age===1 ? pair.current : pair.past;
    inputs[key+'1']=pair.current;
    return pair.age;
  }

  function draw(reels:Reels,t:number,dt:number,interference:number,breakup:Float32Array){
    if(parked){
      for(const {target,width,height} of targets)target.resize(width,height);
      parked=false;
    }
    const f=(t%44)/44;
    const smooth=(a:number,b:number)=>{const x=Math.max(0,Math.min(1,(f-a)/(b-a)));return x*x*(3-2*x);};
    const warmth=smooth(.12,.285)*(1-smooth(.36,.54))+.84*smooth(.62,.726)*(1-smooth(.76,.96));
    const late=smooth(.345,.51)*(1-smooth(.552,.709))+.48*smooth(.76,.849)*(1-smooth(.869,1));
    // Keep the ocean's 44-second colour arc and gradual camera move.
    // Music enters only after the recorder has encoded the image.
    const rise=Math.min(1,t/4.8);
    gain=[.14,.255,1.21+.57*late];
    const dissolve=reels.layers.map(l=>l.mix);
    const phaseA:number[]=[],phaseB:number[]=[];
    const value=(i:number,lookup:(id:number)=>number)=>{
      const l=reels.layers[i];
      return lookup(l.current.index)*(1-l.mix)+lookup(l.next.index)*l.mix;
    };
    const inputs:Inputs={hdr,warmth,late,rise:rise*rise*(3-2*rise),
      horizon:value(0,id=>id===4?.46:id===5?.415:.315),nightPort:value(2,id=>Number(id===8)),
      breaker:value(1,id=>Number(id===7)),green:value(1,id=>Number(id===1)),gain,dissolve,phaseA,phaseB};
    for(const [i,l] of reels.layers.entries()){
      const a='ace'[i], b='bdf'[i];
      phaseA[i]=sample(inputs,a,2*i+l.slot,l.current.video,dt);
      if(l.overlap && l.next.video.readyState>=2){
        phaseB[i]=sample(inputs,b,2*i+1-l.slot,l.next.video,dt);
      }else{
        phaseB[i]=phaseA[i];
        inputs[b+'0']=inputs[a+'0']; inputs[b+'1']=inputs[a+'1'];
      }
    }
    bindTarget(gl,levels[0],canvas);
    compose(inputs);

    // Fixed camera response, including the original optical scatter.
    const values:Inputs={hdr,lamp:[0,.105],span:[1.2,.9],heat:.246,
      sound:[0,0,0,0],colour:[0,0,0,0],ember:0,flood:0,exposure:.478};
    for (let i = 1; i < levels.length; i++) {
      const source = levels[i - 1];
      bindTarget(gl, levels[i], canvas);
      blur({src: source.texture, stepUV: [1 / source.width, 1 / source.height]});
      values['l' + i] = levels[i].texture;
    }
    bindTarget(gl, plate, canvas);
    film({...values, src: levels[0].texture});

    // Record light on the pickup first. The colour track is narrower and
    // takes a different path through the deck than the luminance signal.
    bindTarget(gl, history[side], canvas);
    const print: Inputs = {...values, plate: plate.texture, previous: history[1 - side].texture,
      counter: t, elapsed: dt, hasPast};
    echo(print);
    hasPast = 1;
    bindTarget(gl, track, canvas);
    print.pickup = history[side].texture;
    chroma(print);
    bindTarget(gl, frequency, canvas);
    record(print);
    // Echo consumed the prior exposure. The encoder can reuse that HDR
    // plane until the next echo writes it. Decoding can likewise overwrite
    // the byte-packed FM input after encoding. Neither pass reads its output.
    const composite=history[1-side], decoded=frequency;
    bindTarget(gl, composite, canvas);
    encode({...print, colourTrack: track.texture, frequency: frequency.texture});
    const scale=Math.max(canvas.width/4,canvas.height/3);
    if(interference>0){
      const field=Math.floor(t*59.94);
      bindTarget(gl,air,canvas);
      // Keep both the antenna loss and the beam tied to the visible screen.
      const visible=[canvas.width/(4*scale),canvas.height/(3*scale)];
      transmit({composite:composite.texture,field,elapsed:t,interference,breakup,visible});
      bindTarget(gl,detector,canvas);
      detect({air:air.texture,field});
      bindTarget(gl,oscillator[side],canvas);
      lock({detector:detector.texture,prior:oscillator[1-side].texture,breakup,visible,
        dt:Math.max(.001,dt),history:tracking});
      bindTarget(gl,decoded,canvas);
      receive({air:air.texture,timing:oscillator[side].texture,field,visible});
      tracking=1;
    }else{
      tracking=0;
      bindTarget(gl,decoded,canvas);
      decode({...print,composite:composite.texture});
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER,null);
    gl.viewport(Math.floor((canvas.width-4*scale)/2),Math.floor((canvas.height-3*scale)/2),
      Math.round(4*scale),Math.round(3*scale));
    tape({...print,decoded:decoded.texture,heat:.64+.20*interference});
    side=1-side;
  }
  return {
    draw,
    reset(){
      hasPast=tracking=0;
      if(parked||ctx.lost)return;
      for(const {target} of targets)target.resize(1,1);
      parked=true;
    },
    mix:()=>gain.slice(),
    channels:()=>[0,2,4].map(i=>slots[i].gate.copies+slots[i+1].gate.copies)
  };
}
