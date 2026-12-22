import type {GLContext} from '../gl/context.js';
import {createProgram, type UniformValue} from '../gl/program.js';
import {bindTarget, createTarget, rgba8Nearest} from '../gl/targets.js';
import type {HalationResponse} from './response.js';
import {lightingSequence, openingGain} from './sequence.js';
import * as S from './shaders.js';

type Inputs = Record<string, UniformValue | WebGLTexture>;
type Lights = Record<string, HTMLImageElement>;

// Match the z coordinate of random4() in the foil vertex shader. All links
// on a chain rotate around the same pivot. Only the wrap point moves.
function layer(seed: number) {
  let h = (Math.imul(seed, 1664525) + 7613931) >>> 0;
  h = Math.imul(h ^ (h >>> 16), 2246822519);
  h = Math.imul(h ^ (h >>> 13), 3266489917);
  return 13 * ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

function foilOrder(ctx: GLContext) {
  const {gl} = ctx;
  const order = new Uint16Array(607);
  const layers = Float32Array.from(order, (_, i) => i < 400 ? layer(i + 41) :
    (layer(Math.floor(i / 9) + 9182) + .069 * (i % 9)) % 13);
  const ids = order.map((_, i) => i).sort((a, b) => layers[b] - layers[a]);
  const vao = ctx.createVertexArray(), buffer = ctx.createBuffer();
  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, order.byteLength, gl.DYNAMIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 1, gl.UNSIGNED_SHORT, false, 0, 0);
  gl.vertexAttribDivisor(0, 1);
  gl.bindVertexArray(null);
  let previous = -1;
  return (distance: number) => {
    let start = 0;
    while (start < ids.length && layers[ids[start]] >= distance % 13) start++;
    if (start !== previous) {
      order.set(ids.subarray(start));
      order.set(ids.subarray(0, start), ids.length - start);
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, order);
      previous = start;
    }
    gl.bindVertexArray(vao);
    return order.length;
  };
}

export function renderer(ctx: GLContext, lights: Lights, seed: number) {
  const {gl, canvas} = ctx;
  const wide = !!(gl.getExtension('EXT_color_buffer_float') || gl.getExtension('EXT_color_buffer_half_float'));
  // Only bind active textures. The film pass samples the six scatter levels
  // while the composite passes operate on a separate set of signal buffers.
  function pass(name: string, fragment: string, vertex = S.screenVS) {
    const program = createProgram(ctx, 'halation.' + name, vertex, fragment);
    const uniforms: string[] = [];
    const count = gl.getProgramParameter(program.program, gl.ACTIVE_UNIFORMS);
    for (let i = 0; i < count; i++) uniforms.push(gl.getActiveUniform(program.program, i)!.name);
    return (values: Inputs, instances = 0) => {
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
      if (instances) gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, instances);
      else gl.drawArrays(gl.TRIANGLES, 0, 3);
    };
  }

  const room = pass('room', S.airFS), field = pass('field', S.fieldFS, S.fieldVS);
  const blur = pass('scatter', S.softenFS), film = pass('film', S.filmFS);
  const echo = pass('persistence', S.echoFS), chroma = pass('chroma', S.chromaFS);
  const record = pass('fm', S.fmFS);
  const encode = pass('encode', S.compositeFS), decode = pass('decode', S.decodeFS), tape = pass('tape', S.tapeFS);
  const sortFoil = foilOrder(ctx);
  const sources: Inputs = {};
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
  for (const [key, image] of Object.entries(lights)) {
    const texture = ctx.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    for (const axis of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T])
      gl.texParameteri(gl.TEXTURE_2D, axis, gl.MIRRORED_REPEAT);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
    gl.generateMipmap(gl.TEXTURE_2D);
    sources[key] = texture;
  }
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
  const linear = {...rgba8Nearest(gl), filter: gl.LINEAR};
  const hdr = wide ? {...linear, internalFormat: gl.RGBA16F, type: gl.HALF_FLOAT} : linear;
  const levels = Array.from({length: 7}, () => createTarget(ctx, 1, 1, hdr));
  const plane = (format = hdr) => createTarget(ctx, 1, 1, format);
  const history = [plane(), plane()];
  const plate = plane(), track = plane(), frequency = plane(linear);
  let side = 0, hasPast = 0;
  const size = [0, 0], span = [0, 0];
  function resize(w: number, h: number) {
    if (size[0] === w && size[1] === h) return;
    size[0] = w;
    size[1] = h;
    const scale = Math.hypot(w, h) / 1.83;
    span[0] = w / scale;
    span[1] = h / scale;
    hasPast = 0;
    const width = 756; // active part of a line sampled at 4x NTSC subcarrier
    for (const line of [...history, frequency]) line.resize(width, 480);
    plate.resize(w, h);
    track.resize(width / 4, 480);
    for (const level of levels) {
      level.resize(w, h);
      w = Math.max(1, w >> 1);
      h = Math.max(1, h >> 1);
    }
  }

  const {sin, cos} = Math;
  const route = lightingSequence(seed);
  const mix = [0, 0, 0, 0], gels = [0, 0], poolAt = [0, 0];
  let travel = 0, wind = 0, push = 0, first = true;
  function draw(t: number, dt: number, elapsed: number, music: HalationResponse, mode: string, heat: number) {
    resize(canvas.width, canvas.height);
    const {low: bass, body, air, kick: beat, glint, swell, strike: hit, glow: ember} = music;
    const destination = route(t, mode);
    const fade = first ? 1 : -Math.expm1(-dt / .34);
    for (let i = 0; i < 4; i++) mix[i] += (destination[i] - mix[i]) * fade;
    // Send colour to the lamps before bloom and pickup. Shuffle changes
    // timing and order separately from the scene and music random draws.
    const cue = mode === 'shuffle' ? seed ^ Math.imul(Math.floor(t / 60), 0x9e3779b9) : 0;
    const phase = t % 60;
    const rise = (x: number, length: number) => {
      const u = Math.max(0, Math.min(1, x / length));
      return u * u * (3 - 2 * u);
    };
    const a = phase - (cue & 3), b = phase - ((cue >>> 2) & 3);
    const early = rise(a - 7, 4) * (1 - rise(a - 17, 5));
    const late = rise(b - 29, 5) * (1 - rise(b - 40, 6));
    const targetGels = cue & 16 ? [late, early] : [early, late];
    for (let i = 0; i < 2; i++) gels[i] += (targetGels[i] - gels[i]) * fade;
    first = false;
    push += (beat - push) * -Math.expm1(-dt / (beat > push ? .022 : .39));
    const key = sin(seed % 997 + music.hit * 37.31) * 427.91;
    const flareAt = [.21 * span[0] * sin(key), .225 * span[1] * cos(key * 1.731)];
    const follow = -Math.expm1(-dt * (3 + 12 * hit));
    for (let i = 0; i < 2; i++) poolAt[i] += (flareAt[i] - poolAt[i]) * follow;
    const flood = hit * (.41 + .17 * sin(key * 2.71)) * (.72 + .41 * hit);
    travel += dt * (.22 + .58*swell + .49*mix[3] + 1.86*beat + heat*(.25 + 1.38*push + 1.18*flood));
    wind += dt * (.56 + .42*swell + .55*air + beat + heat*(.32 + .56*bass + .49*push));
    const roll = .132*sin(.43*t) + .104*sin(.62*t+.6) + .06*cos(.21*t) + .022*beat +
      heat*(.071*sin(2.32*t) + .063*sin(t*1.36) + .042*push);
    const shake = (beat*.0035 + glint*.0021) * (1 + heat);
    const cam = [.68*sin(.51*t) + .22*cos(t*.87) + shake*cos(39*t),
      .32*cos(.59*t) + .25*sin(.81*t) + shake*sin(41*t), .1*sin(.66*t)];
    const w = Math.min(span[0], 1.65), h = Math.min(span[1], 1.45);
    const lamp = [w*(-.214*cos(.395*t) + .12*sin(.67*t) + .05*sin(.21*t)),
      h*(.098 + .152*sin(t*.44) + .14*sin(.29*t-.51))];
    const secondLamp = [w*(.308*cos(.36*t) + .08*sin(t*.77)), h*(-.158 + .155*cos(t*.5))];
    const focus = 4.8 + 1.61*sin(t*.76) + 1.17*cos(t*1.13) + body*.7 - 1.85*beat;
    const exposure = .51 + .02*bass + (.085 + .18*Math.min(heat, 1))*hit + heat*(-.168 + .22*flood + .027*bass);
    const values: Inputs = {
      ...sources, span, size, time: t, travel, wind, cam, roll, lamp, secondLamp,
      focus: Math.max(.74, focus*(1-mix[1]) + mix[1]*(1.1 + .36*cos(t*2.1))),
      zoom: .87 + .044*cos(.43*t) + .037*bass + .044*beat + heat*(.048*push + .071*flood),
      colour: mix, gels, heat, flood, ember, flareAt, poolAt,
      drive: .36 + .13*body + (.22 + .57*Math.min(heat, 1))*hit,
      exposure: exposure * openingGain(elapsed, hit, mix) * Math.min(1, .4 + .6*heat),
      impact: .002 + .003*bass + .012*beat,
      tick: glint, sound: [bass, beat, body, air], hdr: wide ? 1 : .27
    };

    bindTarget(gl, levels[0], canvas);
    room(values);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE);
    field({...values, kind: 3}, mix[3] > .001 ? 37500 : 12500);
    field({...values, kind: 2}, 6200);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    const sheets = sortFoil(travel);
    field({...values, kind: 0}, sheets);
    gl.blendFunc(gl.ONE, gl.ONE);
    field({...values, kind: 1}, sheets);
    gl.bindVertexArray(null);
    gl.disable(gl.BLEND);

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
    const composite = history[1 - side], decoded = frequency;
    bindTarget(gl, composite, canvas);
    encode({...print, colourTrack: track.texture, frequency: frequency.texture});
    bindTarget(gl, decoded, canvas);
    decode({...print, composite: composite.texture});
    bindTarget(gl, null, canvas);
    tape({...print, decoded: decoded.texture});
    side = 1 - side;
  }

  return {
    draw,
    weights: () => mix.slice(),
    reset() {
      hasPast = push = 0;
      first = true;
      if (!size[0] || ctx.lost) return;
      // History is already invalid. Keep the light sources, drop the full-sized working images.
      size[0] = size[1] = 0;
      for (const target of [...levels, plate, track, frequency, ...history]) target.resize(1, 1);
    }
  };
}
