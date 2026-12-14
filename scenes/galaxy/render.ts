/* Galaxy's camera: half-res light (field underglow + particle cloud) through a separable blur for the bloom, then the
   display pass onto the canvas — sharp light + bloom, filmic curve, blue-black ground, subtle chromatic fringe on the
   glow, fine grain, breathing vignette, the print pass, and the ground's mode (dark, paper, water, the simple Pool
   view). The Pop look draws through its original display program. Moved from main.js unchanged. */
import type {GalaxyGL} from './gl.js';
import type {GalaxyPrograms} from './programs.js';
import type {Simulation} from './simulation.js';
import type {GalaxySettings} from './types.js';
import {PHASE_TINT, timePhase, type Phase} from './weather.js';

export interface RenderOptions {
  settings(): GalaxySettings;
  viewportWidth?(): number;
  phase?(): Phase;
}

export function createRender(g: GalaxyGL, progs: GalaxyPrograms, sim: Simulation, o: RenderOptions): (time: number) => void {
  const {gl, canvas} = g;
  const viewportWidth = o.viewportWidth || (() => window.innerWidth);
  const phase = o.phase || (() => timePhase());
  return function render(time: number): void {
    const settings = o.settings(), {field, cloudBuf, lightHalf, blurTmp, bloomBuf, ripple} = sim.fields;
    const lookProgram = settings.preset === 'pop' && settings.ground === 'dark' ? progs.originalDisplay : progs.display;
    g.useProgram(progs.light);
    gl.uniform1i(progs.light.uniforms.uField, field.read.attach(0));
    gl.uniform1i(progs.light.uniforms.uCloud, cloudBuf.read.attach(1));
    g.blit(lightHalf);

    const b = progs.blur.uniforms;
    g.useProgram(progs.blur);
    gl.uniform2f(b.texelSize, lightHalf.texelSizeX, lightHalf.texelSizeY);
    gl.uniform1i(b.uSource, lightHalf.attach(0));
    gl.uniform2f(b.uDir, 2.6, 0);
    g.blit(blurTmp);
    gl.uniform1i(b.uSource, blurTmp.attach(0));
    gl.uniform2f(b.uDir, 0, 2.6);
    g.blit(bloomBuf);

    const u = lookProgram.uniforms;
    g.useProgram(lookProgram);
    gl.uniform1i(u.uField, field.read.attach(0));
    gl.uniform1i(u.uBloom, bloomBuf.attach(1));
    gl.uniform1i(u.uRipple, ripple.read.attach(2));
    gl.uniform2f(u.uRippleTexel, ripple.texelSizeX, ripple.texelSizeY);
    gl.uniform1i(u.uCloud, cloudBuf.read.attach(3));
    gl.uniform2f(u.texelSize, field.texelSizeX, field.texelSizeY);
    gl.uniform1f(u.uExposure, settings.exposure);
    gl.uniform1f(u.uFilament, settings.preset === 'filament' && settings.ground === 'dark' ? 1 : 0);
    gl.uniform1f(u.uRichColor, ['primary', 'cobalt'].includes(settings.colorMode as string) ? 1 : 0);
    gl.uniform1f(u.uGrain, settings.grain);
    gl.uniform1f(u.uTime, time);
    gl.uniform1f(u.uLightMode, settings.ground === 'pool' ? 3 : settings.ground === 'water' ? 2 : settings.ground === 'light' ? 1 : 0);
    gl.uniform1f(u.uPrint, settings.print);
    gl.uniform1f(u.uCell, 1.7 * (canvas.width / Math.max(1, viewportWidth())));
    gl.uniform1f(u.uMono, settings.mono ? 1 : 0);
    const tint = PHASE_TINT[phase()];
    gl.uniform3f(u.uTimeTint, tint[0], tint[1], tint[2]);
    g.blit(null);
  };
}
