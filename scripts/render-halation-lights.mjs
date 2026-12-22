// Rebuild Halation's original light maps with Node and FFmpeg:
//   node scripts/render-halation-lights.mjs
// All five fields are drawn from equations and seeded noise. The renderer
// samples their mip chains both as distant haze and in the folds of the stars.
import {spawnSync} from 'node:child_process';
import {mkdirSync} from 'node:fs';
import {fileURLToPath} from 'node:url';

const output = new URL('../scenes/halation/lightmaps/', import.meta.url);
mkdirSync(output, {recursive: true});
const size = 768;
const {floor, sin, cos, exp, sqrt, hypot, atan2} = Math;
const mix = (a, b, f) => a + (b - a) * f;
const ease = t => t * t * (3 - 2 * t);
function hash(x, y) {
  let z = Math.imul(x, 0x85ebca6b) ^ Math.imul(y, 0x9e3779b1) ^ 0x6140cab1;
  z = Math.imul(z ^ (z >>> 16), 0x7feb352d);
  z = Math.imul(z ^ (z >>> 15), 0x846ca68b);
  return ((z ^ (z >>> 16)) >>> 0) / 4294967296;
}
function noise(x, y) {
  const i = floor(x), j = floor(y);
  const a = ease(x - i), b = ease(y - j);
  return mix(mix(hash(i, j), hash(i + 1, j), a),
    mix(hash(i, j + 1), hash(i + 1, j + 1), a), b);
}
// Rotate the grain at each scale to break up the square lattice.
function cloud(x, y) {
  let sum = 0, weight = .47;
  for (let i = 0; i < 6; i++) {
    sum += weight * noise(x, y);
    [x, y] = [1.87 * x - 1.13 * y + 17, 1.13 * x + 1.87 * y + 9];
    weight *= .54;
  }
  return sum;
}
const band = d => 1 / (1 + d * d);

function folds(x, y) {
  // Crossed, crumpled metal ridges. Narrow glints survive close focus.
  const u = x + .16 * cloud(7 * x + 3, 8 * y);
  const v = y + .22 * cloud(9 * x, 5 * y + 1);
  const relief = cloud(8 * u + 3 * v, 14 * v - 2 * u);
  const ridge = band(21 * (relief - .59)) + .43 * band(39 * (relief - .36));
  const light = .83 * cloud(3 * x, 5 * y) + .50 * ridge + .039;
  const rose = sin(11 * u - 25 * v + 7 * relief);
  return [light * 1.095 + .10 * rose, light * 1.01 + .12 * ridge, light * 1.10 - .14 * rose];
}

function spectrum(x, y) {
  // Thin-film fringes along a wavy glass edge, with a second reflected arc.
  const a = cloud(4 * x + 13, 7 * y);
  const d = hypot(x - .29, y - .43) + .18 * a;
  const angle = 23 * d + 9 * a + 3 * sin(9 * x + 4 * y);
  const gain = .34 + .58 * cloud(4 * y, 6 * x + 5) + .36 * band(26 * (d - .46));
  return [0, -2.1, 2.1].map(phase => gain * (.79 + .20 * cos(angle + phase)));
}

function corona(x, y) {
  // The lens shader puts the lamp at this optical centre. Split a series
  // of aperture blades into warm rays of different widths and lengths.
  const u = (x - .46) / .82, v = (y - .705) / .66;
  const r = hypot(u, v), a = atan2(v, u);
  const angle = 7 * a + .45 * sin(5 * a);
  const fan = cos(angle) ** 14 + .35 * cos(17 * a + .2) ** 26;
  const light = .84 * band(7 * r) + (.45 + 1.23 * fan + .14 * cos(31 * a) ** 8) * exp(-2.22 * r);
  const veil = .09 + .16 * cloud(7 * x, 9 * y);
  return [.96 * light + .97 * veil, .78 * light + .69 * veil, .60 * light + .69 * veil];
}

function mercury(x, y) {
  const ripple = cloud(5 * x, 9 * y);
  const l = cloud(2 * x + ripple, 38 * y + ripple * 7);
  const specular = band((l - .61) * 18);
  const light = .67 * l + .62 * specular;
  return [.92 * light, light, 1.08 * light];
}

function mist(x, y) {
  // Suspended droplets, each with an off-centre reflection and a soft rim.
  const haze = cloud(6 * x + 3, 5 * y - 8);
  let dew = 0;
  for (const n of [22, 59, 157]) {
    const u = x * n, v = y * n, i = floor(u), j = floor(v);
    const radius = .08 + .23 * hash(i + 5, j - n);
    const dx = (u - i - .33 - .34 * hash(i, j)) / radius;
    const dy = (v - j - .33 - .34 * hash(j, i + 4)) / radius;
    const d = sqrt(dx * dx + dy * dy);
    if (d < 1) dew += hash(j + 7, i) * (.32 * band(11 * (d - .78)) +
      .93 * band(13 * ((dx + .29) ** 2 + (dy - .28) ** 2)));
  }
  return [.54 * haze + dew, .61 * haze + dew, .77 * haze + dew];
}

for (const [name, paint] of Object.entries({folds, spectrum, corona, mercury, mist})) {
  const pixels = new Uint8ClampedArray(size * size * 3);
  for (let y = 0, i = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const colour = paint((x + .5) / size, 1 - (y + .5) / size);
      for (const c of colour) pixels[i++] = 255 * c;
    }
  }
  const result = spawnSync('ffmpeg', ['-loglevel', 'error', '-y', '-f', 'rawvideo',
    '-pixel_format', 'rgb24', '-video_size', size + 'x' + size, '-i', 'pipe:0',
    '-frames:v', '1', '-pix_fmt', 'yuvj444p', '-q:v', '3', '-threads', '1', '-bitexact',
    fileURLToPath(new URL(name + '.jpg', output))], {input: pixels});
  if (result.status !== 0) throw result.error || Error(result.stderr.toString());
}

