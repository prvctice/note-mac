/* The WebGL 2 context a scene draws with, and the ledger every GL object goes through.
   One rule: a scene never calls gl.createX() for a lasting object itself; it asks the ledger, so dispose() frees all of
   it and counts() makes a leak testable. When the context is lost the ledger forgets its (now dead) objects and calls
   the scene's lost hook; when it is restored it calls the restored hook, where the scene builds everything again. */

export interface GLCounts { programs: number; shaders: number; buffers: number; vaos: number; textures: number; framebuffers: number }
type Kind = keyof GLCounts;

export interface GLContextOptions {
  /** Keep the drawing buffer after compositing (only for reading stills back; costs a copy every frame). */
  preserveDrawingBuffer?: boolean;
  onLost?(): void;
  onRestored?(): void;
}

export interface GLContext {
  readonly gl: WebGL2RenderingContext;
  readonly canvas: HTMLCanvasElement;
  /** True between webglcontextlost and webglcontextrestored. */
  readonly lost: boolean;
  createProgram(): WebGLProgram;
  createShader(type: number): WebGLShader;
  createBuffer(): WebGLBuffer;
  createVertexArray(): WebGLVertexArrayObject;
  createTexture(): WebGLTexture;
  createFramebuffer(): WebGLFramebuffer;
  /** Frees one object now (it leaves the ledger). */
  release(object: WebGLObjectLike | null | undefined): void;
  /** Live objects by kind. */
  counts(): GLCounts;
  /** Frees every object and detaches the context listeners. */
  dispose(): void;
}
type WebGLObjectLike = WebGLProgram | WebGLShader | WebGLBuffer | WebGLVertexArrayObject | WebGLTexture | WebGLFramebuffer;

export function createGLContext(canvas: HTMLCanvasElement, options: GLContextOptions = {}): GLContext | null {
  const gl = canvas.getContext('webgl2', {
    antialias: false, alpha: false, depth: false, stencil: false, premultipliedAlpha: false,
    preserveDrawingBuffer: !!options.preserveDrawingBuffer
  }) as WebGL2RenderingContext | null;
  if (!gl) return null;
  const live = new Map<WebGLObjectLike, Kind>();
  let lost = false;

  const track = <T extends WebGLObjectLike>(object: T | null, kind: Kind): T => {
    if (!object) throw new Error('WebGL could not create a ' + kind.replace(/s$/, '') + (gl.isContextLost() ? ' (context lost)' : ''));
    live.set(object, kind);
    return object;
  };
  const free = (object: WebGLObjectLike, kind: Kind): void => {
    if (lost) return;
    if (kind === 'programs') gl.deleteProgram(object as WebGLProgram);
    else if (kind === 'shaders') gl.deleteShader(object as WebGLShader);
    else if (kind === 'buffers') gl.deleteBuffer(object as WebGLBuffer);
    else if (kind === 'vaos') gl.deleteVertexArray(object as WebGLVertexArrayObject);
    else if (kind === 'textures') gl.deleteTexture(object as WebGLTexture);
    else gl.deleteFramebuffer(object as WebGLFramebuffer);
  };
  const onLost = (event: Event): void => { event.preventDefault(); lost = true; live.clear(); options.onLost?.(); };
  const onRestored = (): void => { lost = false; options.onRestored?.(); };
  canvas.addEventListener('webglcontextlost', onLost);
  canvas.addEventListener('webglcontextrestored', onRestored);

  return {
    gl, canvas,
    get lost() { return lost; },
    createProgram: () => track(gl.createProgram(), 'programs'),
    createShader: type => track(gl.createShader(type), 'shaders'),
    createBuffer: () => track(gl.createBuffer(), 'buffers'),
    createVertexArray: () => track(gl.createVertexArray(), 'vaos'),
    createTexture: () => track(gl.createTexture(), 'textures'),
    createFramebuffer: () => track(gl.createFramebuffer(), 'framebuffers'),
    release(object) {
      if (!object) return;
      const kind = live.get(object);
      if (!kind) return;
      live.delete(object);
      free(object, kind);
    },
    counts() {
      const c: GLCounts = {programs: 0, shaders: 0, buffers: 0, vaos: 0, textures: 0, framebuffers: 0};
      for (const kind of live.values()) c[kind]++;
      return c;
    },
    dispose() {
      for (const [object, kind] of live) free(object, kind);
      live.clear();
      canvas.removeEventListener('webglcontextlost', onLost);
      canvas.removeEventListener('webglcontextrestored', onRestored);
    }
  };
}
