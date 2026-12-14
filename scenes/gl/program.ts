/* Shader programs: compile and link with readable errors (the log is printed beside numbered source lines), uniform
   locations looked up once, and a small typed setter so a scene writes u.set('u_time', t) instead of juggling
   locations. Everything is created through the context's ledger. */
import type {GLContext} from './context.js';

export type UniformValue = number | readonly number[] | Float32Array | Int32Array;

export interface Program {
  readonly program: WebGLProgram;
  readonly name: string;
  use(): void;
  /** Sets a uniform by name; its type comes from the program itself. Unknown names are ignored (optimised away). */
  set(name: string, value: UniformValue): void;
  location(name: string): WebGLUniformLocation | null;
  attribute(name: string): number;
}

function numbered(source: string): string {
  return source.split('\n').map((line, i) => String(i + 1).padStart(4, ' ') + '  ' + line).join('\n');
}

function compile(ctx: GLContext, type: number, source: string, label: string): WebGLShader {
  const {gl} = ctx, shader = ctx.createShader(type);
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS) && !gl.isContextLost()) {
    const log = gl.getShaderInfoLog(shader) || '(no log)';
    ctx.release(shader);
    throw new Error('Shader ' + label + ' did not compile:\n' + log + '\n' + numbered(source));
  }
  return shader;
}

export function createProgram(ctx: GLContext, name: string, vertex: string, fragment: string): Program {
  const {gl} = ctx;
  const vs = compile(ctx, gl.VERTEX_SHADER, vertex, name + '.vert');
  const fs = compile(ctx, gl.FRAGMENT_SHADER, fragment, name + '.frag');
  const program = ctx.createProgram();
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  // The shaders are only needed for linking.
  gl.detachShader(program, vs); gl.detachShader(program, fs);
  ctx.release(vs); ctx.release(fs);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) {
    const log = gl.getProgramInfoLog(program) || '(no log)';
    ctx.release(program);
    throw new Error('Program ' + name + ' did not link:\n' + log);
  }
  const uniforms = new Map<string, {location: WebGLUniformLocation; type: number}>();
  const count = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS) as number;
  for (let i = 0; i < count; i++) {
    const info = gl.getActiveUniform(program, i);
    if (!info) continue;
    const base = info.name.replace(/\[0\]$/, '');
    const location = gl.getUniformLocation(program, info.name);
    if (location) uniforms.set(base, {location, type: info.type});
  }
  const list = (v: UniformValue): number[] | Float32Array | Int32Array => typeof v === 'number' ? [v] : v as number[];
  return {
    program, name,
    use() { gl.useProgram(program); },
    location: n => uniforms.get(n)?.location ?? null,
    attribute: n => gl.getAttribLocation(program, n),
    set(n, value) {
      const u = uniforms.get(n);
      if (!u) return;
      const v = list(value) as Float32List & Int32List;
      switch (u.type) {
        case gl.FLOAT: gl.uniform1fv(u.location, v); break;
        case gl.FLOAT_VEC2: gl.uniform2fv(u.location, v); break;
        case gl.FLOAT_VEC3: gl.uniform3fv(u.location, v); break;
        case gl.FLOAT_VEC4: gl.uniform4fv(u.location, v); break;
        case gl.INT: case gl.BOOL: case gl.SAMPLER_2D: gl.uniform1iv(u.location, Int32Array.from(v)); break;
        case gl.INT_VEC2: gl.uniform2iv(u.location, Int32Array.from(v)); break;
        case gl.FLOAT_MAT3: gl.uniformMatrix3fv(u.location, false, v); break;
        case gl.FLOAT_MAT4: gl.uniformMatrix4fv(u.location, false, v); break;
        default: throw new Error('Program ' + name + ': uniform ' + n + ' has a type this setter does not handle');
      }
    }
  };
}
