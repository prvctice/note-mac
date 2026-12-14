/* Render targets: a texture with its framebuffer, a ping-pong pair (read last frame's, draw this frame's), and the
   fullscreen triangle every screen pass draws. A resize reallocates only when the size really changed. The caller picks
   format and filter; nearest RGBA8 is the default. */
import type {GLContext} from './context.js';

export interface TargetFormat { internalFormat: number; format: number; type: number; filter: number }

export interface Target {
  readonly texture: WebGLTexture;
  readonly framebuffer: WebGLFramebuffer;
  readonly width: number;
  readonly height: number;
  /** Binds the texture to unit `unit`; returns it for the sampler uniform. */
  bind(unit: number): number;
  /** Reallocates storage when the size changed; returns whether it did (the contents are then cleared). */
  resize(width: number, height: number): boolean;
  dispose(): void;
}

export interface PingPong {
  /** Last frame's result. */
  readonly read: Target;
  /** This frame's destination. */
  readonly write: Target;
  swap(): void;
  resize(width: number, height: number): boolean;
  clear(): void;
  dispose(): void;
}

export function rgba8Nearest(gl: WebGL2RenderingContext): TargetFormat {
  return {internalFormat: gl.RGBA8, format: gl.RGBA, type: gl.UNSIGNED_BYTE, filter: gl.NEAREST};
}

export function createTarget(ctx: GLContext, width: number, height: number, format: TargetFormat = rgba8Nearest(ctx.gl)): Target {
  const {gl} = ctx;
  const texture = ctx.createTexture(), framebuffer = ctx.createFramebuffer();
  let w = 0, h = 0;
  const allocate = (nw: number, nh: number): void => {
    w = Math.max(1, nw | 0); h = Math.max(1, nh | 0);
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texImage2D(gl.TEXTURE_2D, 0, format.internalFormat, w, h, 0, format.format, format.type, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, format.filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, format.filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  };
  allocate(width, height);
  return {
    texture, framebuffer,
    get width() { return w; },
    get height() { return h; },
    bind(unit) { gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, texture); return unit; },
    resize(nw, nh) { if ((nw | 0) === w && (nh | 0) === h) return false; allocate(nw, nh); return true; },
    dispose() { ctx.release(framebuffer); ctx.release(texture); }
  };
}

export function createPingPong(ctx: GLContext, width: number, height: number, format?: TargetFormat): PingPong {
  let a = createTarget(ctx, width, height, format), b = createTarget(ctx, width, height, format);
  const {gl} = ctx;
  return {
    get read() { return a; },
    get write() { return b; },
    swap() { const t = a; a = b; b = t; },
    resize(w, h) { const r = a.resize(w, h); return b.resize(w, h) || r; },
    clear() {
      for (const t of [a, b]) { gl.bindFramebuffer(gl.FRAMEBUFFER, t.framebuffer); gl.viewport(0, 0, t.width, t.height); gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT); }
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    },
    dispose() { a.dispose(); b.dispose(); }
  };
}

/** Binds a target (or the canvas, for null) and sets the viewport to it. */
export function bindTarget(gl: WebGL2RenderingContext, target: {framebuffer: WebGLFramebuffer; width: number; height: number} | null, canvas: {width: number; height: number}): void {
  gl.bindFramebuffer(gl.FRAMEBUFFER, target ? target.framebuffer : null);
  gl.viewport(0, 0, target ? target.width : canvas.width, target ? target.height : canvas.height);
}

/** One triangle that covers the screen; the vertex shader derives it from gl_VertexID, so it needs no buffer. */
export const FULLSCREEN_VERTEX = `#version 300 es
out vec2 v_uv;
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  v_uv = p;
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

export interface Fullscreen { draw(): void; dispose(): void }
export function createFullscreen(ctx: GLContext): Fullscreen {
  const vao = ctx.createVertexArray();
  return {
    draw() { ctx.gl.bindVertexArray(vao); ctx.gl.drawArrays(ctx.gl.TRIANGLES, 0, 3); },
    dispose() { ctx.release(vao); }
  };
}
