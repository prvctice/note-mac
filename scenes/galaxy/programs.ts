/* Every Galaxy program, compiled once at boot in main.js's original order (the particle draw's attribute-less vertex
   array between the cloud and the bloom programs). A compile or link failure is fatal (the recovery screen). */
import type {GalaxyGL, Program} from './gl.js';
import * as S from './shaders.js';

export interface GalaxyPrograms {
  advect: Program; splat: Program; curl: Program; vorticity: Program; divergence: Program; pressure: Program; gradSub: Program;
  ripple: Program;
  pUpdate: Program; pDraw: Program;
  light: Program; blur: Program; display: Program;
  /** The Pop look's original (fc646f9) particle update, particle draw and display. */
  originalUpdate: Program; originalDraw: Program; originalDisplay: Program;
  /** Attribute-less: the particle draw's vertices come from gl_VertexID. */
  particleVAO: WebGLVertexArrayObject | null;
}

export function createPrograms(g: GalaxyGL): GalaxyPrograms {
  const p = (vs: string, fs: string, name: string): Program => g.createProgram(vs, fs, name);
  const advect = p(S.VERT, S.advectionFrag, 'advect');
  const splat = p(S.VERT, S.splatFrag, 'splat');
  const curl = p(S.VERT, S.curlFrag, 'curl');
  const vorticity = p(S.VERT, S.vorticityFrag, 'vorticity');
  const divergence = p(S.VERT, S.divergenceFrag, 'divergence');
  const pressure = p(S.VERT, S.pressureFrag, 'pressure');
  const gradSub = p(S.VERT, S.gradSubFrag, 'gradSub');
  const ripple = p(S.VERT, S.rippleFrag, 'ripple');
  const pUpdate = p(S.VERT, S.particleUpdateFrag, 'particleUpdate');
  const pDraw = p(S.particleVert, S.particleFrag, 'particleDraw');
  const particleVAO = g.gl.createVertexArray();
  const light = p(S.VERT, S.lightFrag, 'light');
  const blur = p(S.VERT, S.blurFrag, 'blur');
  const display = p(S.VERT, S.displayFrag, 'display');
  const originalUpdate = p(S.VERT, S.originalParticleUpdateFrag, 'originalUpdate');
  const originalDraw = p(S.originalParticleVert, S.originalParticleFrag, 'originalDraw');
  const originalDisplay = p(S.VERT, S.originalDisplayFrag, 'originalDisplay');
  return {advect, splat, curl, vorticity, divergence, pressure, gradSub, ripple, pUpdate, pDraw, light, blur, display,
    originalUpdate, originalDraw, originalDisplay, particleVAO};
}
