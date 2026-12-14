/* Galaxy's WebGL 2 on the page's playing surface (#light-canvas): the context and its two required extensions, the
   full-screen quad, programs with their uniform tables, float render targets (single, double-buffered and the
   particles' two-attachment MRT), copies across a resize, and the draw call every pass ends in. Every buffer disposes
   itself; the counters (textures, framebuffers, reallocations, draws) make a leak testable (the instrument's glStats). */

export interface Program {
  readonly program: WebGLProgram;
  readonly uniforms: Record<string, WebGLUniformLocation | null>;
}
/** A float colour target with its texture. */
export interface FBO {
  texture: WebGLTexture | null;
  fbo: WebGLFramebuffer | null;
  readonly width: number;
  readonly height: number;
  readonly texelSizeX: number;
  readonly texelSizeY: number;
  /** Binds the texture to unit `id`; returns `id` for the sampler uniform. */
  attach(id: number): number;
  dispose(): void;
}
/** Two targets swapped each pass (read the one, draw the other). */
export interface DoubleFBO {
  read: FBO;
  write: FBO;
  readonly width: number;
  readonly height: number;
  readonly texelSizeX: number;
  readonly texelSizeY: number;
  swap(): void;
  dispose(): void;
}
/** The particles' state + colour, two attachments of one framebuffer. */
export interface MRT {
  fbo: WebGLFramebuffer | null;
  readonly width: number;
  readonly height: number;
  readonly textures: WebGLTexture[];
  attachState(id: number): number;
  attachColor(id: number): number;
  dispose(): void;
}
/** Anything blit() can draw into: a target, or null for the canvas. */
export interface Target { readonly fbo: WebGLFramebuffer | null; readonly width: number; readonly height: number }
export interface GLStats { textures: number; fbos: number; allocs: number; draws: number }

export interface GalaxyGL {
  readonly gl: WebGL2RenderingContext;
  readonly canvas: HTMLCanvasElement;
  /** The full-screen quad's vertex array (attribute 0), made by setupQuad(). */
  readonly quadVAO: WebGLVertexArrayObject | null;
  readonly stats: GLStats;
  setupQuad(): void;
  createProgram(vs: string, fs: string, name: string): Program;
  useProgram(info: Program): void;
  createFBO(w: number, h: number, internalFormat: number, format: number, type: number, filter: number): FBO;
  createDoubleFBO(w: number, h: number, internalFormat: number, format: number, type: number, filter: number): DoubleFBO;
  createMRT(w: number, h: number): MRT;
  disposeFBOs(list: Array<{dispose(): void} | null | undefined>): void;
  copyFBO(src: FBO | null | undefined, dst: FBO | null | undefined): void;
  blit(target: Target | null): void;
}

/** fatal(message) shows the recovery screen and throws: Galaxy cannot run without WebGL 2 and float targets. */
export function createGalaxyGL(canvas: HTMLCanvasElement, fatal: (message: string) => never): GalaxyGL {
  const context = canvas.getContext('webgl2', {alpha: false, depth: false, stencil: false, antialias: false, preserveDrawingBuffer: false});
  if (!context) fatal('NOTE needs WebGL2 — please use a current Chrome, Edge, Firefox or Safari.');
  const gl = context as WebGL2RenderingContext;
  if (!gl.getExtension('EXT_color_buffer_float')) fatal('NOTE needs floating-point render targets (EXT_color_buffer_float).');
  gl.getExtension('OES_texture_float_linear');

  // Nothing here used to free a GL object, so every realloc leaked the whole
  // set. Each buffer disposes itself; the counters make the leak testable.
  const stats: GLStats = {textures: 0, fbos: 0, allocs: 0, draws: 0};
  let quadVAO: WebGLVertexArrayObject | null = null;

  function setupQuad(): void {
    quadVAO = gl.createVertexArray();
    gl.bindVertexArray(quadVAO);
    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.disable(gl.BLEND);
  }

  function compileShader(type: number, src: string, name: string): WebGLShader {
    const sh = gl.createShader(type) as WebGLShader;
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      fatal('shader "' + name + '" failed: ' + gl.getShaderInfoLog(sh));
    }
    return sh;
  }
  function createProgram(vs: string, fs: string, name: string): Program {
    const p = gl.createProgram() as WebGLProgram;
    gl.attachShader(p, compileShader(gl.VERTEX_SHADER, vs, name + '.vert'));
    gl.attachShader(p, compileShader(gl.FRAGMENT_SHADER, fs, name + '.frag'));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      fatal('program "' + name + '" failed: ' + gl.getProgramInfoLog(p));
    }
    const uniforms: Record<string, WebGLUniformLocation | null> = {};
    const count = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) as number;
    for (let i = 0; i < count; i++) {
      const info = gl.getActiveUniform(p, i) as WebGLActiveInfo;
      uniforms[info.name] = gl.getUniformLocation(p, info.name);
    }
    return {program: p, uniforms};
  }
  function useProgram(info: Program): void { gl.useProgram(info.program); }

  function createFBO(w: number, h: number, internalFormat: number, format: number, type: number, filter: number): FBO {
    const tex = gl.createTexture();
    stats.textures++;
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texImage2D(gl.TEXTURE_2D, 0, internalFormat, w, h, 0, format, type, null);
    const fbo = gl.createFramebuffer();
    stats.fbos++;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) fatal('framebuffer incomplete');
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    return {
      texture: tex, fbo, width: w, height: h,
      texelSizeX: 1 / w, texelSizeY: 1 / h,
      attach(id: number): number {
        gl.activeTexture(gl.TEXTURE0 + id);
        gl.bindTexture(gl.TEXTURE_2D, this.texture);
        return id;
      },
      dispose(): void {
        if (!this.texture) return;
        gl.deleteTexture(this.texture); gl.deleteFramebuffer(this.fbo);
        this.texture = null; this.fbo = null;
        stats.textures--; stats.fbos--;
      },
    };
  }
  function createDoubleFBO(w: number, h: number, iF: number, f: number, t: number, filter: number): DoubleFBO {
    return {
      read: createFBO(w, h, iF, f, t, filter),
      write: createFBO(w, h, iF, f, t, filter),
      width: w, height: h, texelSizeX: 1 / w, texelSizeY: 1 / h,
      swap(): void { const tmp = this.read; this.read = this.write; this.write = tmp; },
      dispose(): void { this.read.dispose(); this.write.dispose(); },
    };
  }
  // Two-attachment float framebuffer for particle state + color (MRT).
  function createMRT(w: number, h: number): MRT {
    const fbo = gl.createFramebuffer();
    stats.fbos++;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    const texs: WebGLTexture[] = [];
    for (let i = 0; i < 2; i++) {
      const t = gl.createTexture() as WebGLTexture;
      stats.textures++;
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, w, h, 0, gl.RGBA, gl.FLOAT, null);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + i, gl.TEXTURE_2D, t, 0);
      texs.push(t);
    }
    gl.drawBuffers([gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1]);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) fatal('particle framebuffer incomplete');
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    return {
      fbo, width: w, height: h,
      textures: texs,
      attachState(id: number): number { gl.activeTexture(gl.TEXTURE0 + id); gl.bindTexture(gl.TEXTURE_2D, texs[0]); return id; },
      attachColor(id: number): number { gl.activeTexture(gl.TEXTURE0 + id); gl.bindTexture(gl.TEXTURE_2D, texs[1]); return id; },
      dispose(): void {
        if (!this.fbo) return;
        texs.forEach(t => { gl.deleteTexture(t); stats.textures--; });
        gl.deleteFramebuffer(this.fbo); this.fbo = null;
        stats.fbos--;
      },
    };
  }
  function disposeFBOs(list: Array<{dispose(): void} | null | undefined>): void {
    list.forEach(b => { if (b) b.dispose(); });
  }
  // Carry a buffer's contents across a realloc — old bound for reading, new for
  // drawing, scaled by the driver. Cheaper than a shader pass and needs none.
  function copyFBO(src: FBO | null | undefined, dst: FBO | null | undefined): void {
    if (!src || !dst) return;
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, src.fbo);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, dst.fbo);
    gl.blitFramebuffer(0, 0, src.width, src.height, 0, 0, dst.width, dst.height, gl.COLOR_BUFFER_BIT, gl.LINEAR);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, null);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, null);
  }
  function blit(target: Target | null): void {
    if (target === null) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.viewport(0, 0, canvas.width, canvas.height);
    } else {
      gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
      gl.viewport(0, 0, target.width, target.height);
    }
    gl.bindVertexArray(quadVAO);
    stats.draws++; gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  return {
    gl, canvas, stats,
    get quadVAO() { return quadVAO; },
    setupQuad, createProgram, useProgram, createFBO, createDoubleFBO, createMRT, disposeFBOs, copyFBO, blit,
  };
}
