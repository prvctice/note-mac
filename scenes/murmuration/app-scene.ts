/* Murmuration. Swallows skate through wet pigment. */
import type {SceneRegistryLoadHost, SceneRegistryScene} from '../../src/core/scene-registry.js';
import {createGLContext, type GLContext} from '../gl/context.js';
import {createProgram} from '../gl/program.js';
import {bindTarget, createTarget, createPingPong, createFullscreen, FULLSCREEN_VERTEX} from '../gl/targets.js';
import {fitSurface} from '../gl/surface.js';
import {flight, COUNT, NEAR, STRIDE} from './flight.js';
import {inks, moodIndex} from './inks.js';
import {swallow} from './swallow.js';
import {VERT, FRAG, PRINT, WET} from './shaders.js';

function camera(ctx: GLContext) {
  const {gl, canvas} = ctx;
  const mesh = createProgram(ctx,'murmuration.swallow',VERT,FRAG);
  const wet = createProgram(ctx,'murmuration.wet',FULLSCREEN_VERTEX,WET);
  const print = createProgram(ctx,'murmuration.print',FULLSCREEN_VERTEX,PRINT);
  const screen = createFullscreen(ctx), palette = inks(.5);
  const instances = ctx.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER,instances);
  gl.bufferData(gl.ARRAY_BUFFER,COUNT*STRIDE*4,gl.DYNAMIC_DRAW);

  // Pack both levels of detail into fixed regions of one instance buffer.
  // Cull only when even the nearest wingtip is outside the view.
  const visible = new Float32Array(COUNT * STRIDE);
  function pack(poses: Float32Array, start: number, end: number) {
    let cursor = start * STRIDE;
    for (let j = cursor; j < end * STRIDE; j += STRIDE) {
      if (!poses[j+2]) continue;
      const radius = 2.45 / poses[j+2];
      if (Math.abs(poses[j]-.5) > .5 + radius*height/width || Math.abs(poses[j+1]-.5) > .5 + radius) continue;
      for (let k = 0; k < STRIDE; k++) visible[cursor++] = poses[j+k];
    }
    return cursor / STRIDE - start;
  }

  function group(start: number, {vertices,indices}: ReturnType<typeof swallow>) {
    const vao = ctx.createVertexArray();
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER,ctx.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER,vertices,gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0,3,gl.FLOAT,false,28,0);
    gl.enableVertexAttribArray(1); gl.vertexAttribPointer(1,4,gl.FLOAT,false,28,12);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,ctx.createBuffer());
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,indices,gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER,instances);
    for (let i = 0; i < 4; i++) {
      gl.enableVertexAttribArray(2+i);
      gl.vertexAttribPointer(2+i,4,gl.FLOAT,false,STRIDE*4,start*STRIDE*4+i*16);
      gl.vertexAttribDivisor(2+i,1);
    }
    return (count: number) => {
      if (!count) return;
      gl.bindVertexArray(vao);
      gl.drawElementsInstanced(gl.TRIANGLES,indices.length,gl.UNSIGNED_SHORT,0,count);
    };
  }
  const close = group(0,swallow()), far = group(NEAR,swallow(true));
  const format = {internalFormat:gl.RGBA8,format:gl.RGBA,type:gl.UNSIGNED_BYTE,filter:gl.LINEAR};
  const paper = createPingPong(ctx,1,1,format);
  // Only the previous wash carries across a scene switch. The full-size
  // colour, velocity and depth images are cleared at every exposure.
  let images: {now:ReturnType<typeof createTarget>; velocity:WebGLTexture; depth:WebGLTexture} | null = null;
  function release() {
    if (!images) return;
    images.now.dispose(); // delete the mip chains as well as level zero
    ctx.release(images.velocity);
    ctx.release(images.depth);
    images = null;
  }
  function storage(texture: WebGLTexture, w: number, h: number, z: boolean) {
    gl.bindTexture(gl.TEXTURE_2D,texture);
    gl.texImage2D(gl.TEXTURE_2D,0,z ? gl.DEPTH_COMPONENT24 : gl.RGBA8,w,h,0,
      z ? gl.DEPTH_COMPONENT : gl.RGBA,z ? gl.UNSIGNED_INT : gl.UNSIGNED_BYTE,null);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,z ? gl.NEAREST : gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,z ? gl.NEAREST : gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
  }
  let width = 0, height = 0;
  function resize(w: number,h: number) {
    if (images && w === width && h === height) return images;
    images ??= {now:createTarget(ctx,w,h,format),velocity:ctx.createTexture(),depth:ctx.createTexture()};
    const {now, velocity, depth} = images;
    width=w; height=h;
    storage(velocity,w,h,false); storage(depth,w,h,true);
    paper.resize(Math.ceil(w*.6),Math.ceil(h*.6));
    now.resize(w,h);
    bindTarget(gl,now,canvas);
    gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.DEPTH_ATTACHMENT,gl.TEXTURE_2D,depth,0);
    gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT1,gl.TEXTURE_2D,velocity,0);
    gl.drawBuffers([gl.COLOR_ATTACHMENT0,gl.COLOR_ATTACHMENT1]);
    now.bind(0);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR_MIPMAP_LINEAR);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER)!==gl.FRAMEBUFFER_COMPLETE) throw Error('Incomplete Murmuration frame');
    return images;
  }

  function draw(flock: ReturnType<typeof flight>, w:number, h:number, dt:number, mood=0) {
    const {now, velocity, depth} = resize(w,h);
    const coat=palette(flock.played,mood);
    for (const program of [mesh, print]) {
      program.use();
      program.set('mode',coat.mode);
      program.set('incoming',coat.incoming);
      program.set('slash',flock.slash);
      program.set('drawing',Math.floor(flock.time*12+.001));
      program.set('cobalt',coat.cobalt);
      program.set('fromInk',coat.from); program.set('toInk',coat.to); program.set('shift',coat.mix);
    }
    gl.enable(gl.DEPTH_TEST);
    bindTarget(gl,now,canvas);
    gl.clearColor(0,0,0,0); gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
    mesh.use(); mesh.set('aspect',w/h);
    const nearCount=pack(flock.live,0,NEAR), farCount=pack(flock.live,NEAR,COUNT);
    gl.bindBuffer(gl.ARRAY_BUFFER,instances);
    // The two meshes have fixed offsets. Stop the upload at the last
    // visible instance while keeping both groups in the same transfer.
    const end = farCount ? NEAR + farCount : nearCount;
    if (end) gl.bufferSubData(gl.ARRAY_BUFFER,0,visible,0,end * STRIDE);
    close(nearCount); far(farCount);
    gl.disable(gl.DEPTH_TEST);
    now.bind(0); gl.generateMipmap(gl.TEXTURE_2D);
    gl.activeTexture(gl.TEXTURE0+2); gl.bindTexture(gl.TEXTURE_2D,velocity); gl.generateMipmap(gl.TEXTURE_2D);
    bindTarget(gl,paper.write,canvas);
    wet.use(); wet.set('ink',paper.read.bind(1)); wet.set('velocity',2);
    wet.set('dt',dt); wet.set('time',flock.current); wet.set('ratio',w/h);
    wet.set('slash',flock.slash); wet.set('lift',flock.pressure); wet.set('attack',flock.attack);
    screen.draw();
    paper.swap();
    bindTarget(gl,null,canvas);
    print.use(); print.set('birds',0); print.set('wet',paper.read.bind(1));
    print.set('velocity',2); print.set('resolution',[w,h]);
    print.set('touch',[flock.x,1-flock.y,flock.pressure]);
    print.set('attack',flock.attack); print.set('current',flock.current);
    print.set('time',flock.time); print.set('energy',flock.energy);
    gl.activeTexture(gl.TEXTURE0+4); gl.bindTexture(gl.TEXTURE_2D,depth); print.set('sceneDepth',4);
    screen.draw();
  }
  return {draw, release};
}

export function create(host: SceneRegistryLoadHost): SceneRegistryScene {
  const {canvas} = host, flock = flight();
  let ctx: GLContext, view: ReturnType<typeof camera>;
  let active = false, disposed = false;
  function build() {
    ctx?.dispose();
    // The picture is kept: this scene draws 24 times a second, and a copy between drawings (Video Out) would
    // otherwise read an empty canvas.
    const next = createGLContext(canvas,{preserveDrawingBuffer:true,onRestored:host.contexts === 'replace' ? undefined : build});
    if (!next) throw new Error('Murmuration needs WebGL 2.');
    ctx = next;
    try { view = camera(ctx); } catch (error) { ctx.dispose(); throw error; }
  }
  build();
  // Use the same timing as the study. Follow input at 60 Hz and expose
  // 24 drawings a second, independent of the screen's refresh rate.
  let elapsed = 0, tick = 0, printed = 0, next = 1, exposure = 0;
  return {
    setActive(on) {
      active = on && !disposed;
      canvas.style.display = active ? 'block' : 'none';
      if (!active) { flock.clear(); view.release(); }
    },
    noteOn(n) { if (active) flock.noteOn(n); },
    noteOff: flock.noteOff, move: flock.move,
    filmFrame: () => printed,
    frame(seconds) {
      if (!active || ctx.lost) return;
      if (Number.isFinite(seconds)) elapsed += Math.min(.1, Math.max(0, seconds));
      const target = Math.max(1, Math.floor(elapsed * 60 + 1e-7));
      if (target <= tick) return;
      const {width, height, changed} = fitSurface(canvas, {cap:2, maxMegapixels:2.4, scale:host.quality.scale});
      const tempo = Number(host.tempo());
      let resized = changed;
      while (tick < target) {
        flock.advance(1/60, tempo, width/height);
        tick++;
        if (tick === next) {
          next = 1 + Math.round(++exposure * 60/24);
          // After a dropped refresh, print just the last drawing due.
          if (next <= target) continue;
        } else if (!resized || tick !== target) continue;
        view.draw(flock, width, height, (tick - printed)/60, moodIndex(host.settings()));
        printed = tick;
        resized = false;
      }
    },
    stats: {gl: () => ctx.counts()},
    dispose() { disposed = true; active = false; flock.clear(); ctx.dispose(); },
  };
}
