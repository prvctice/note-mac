/* Shimmer's passes: a GPU port of the approved look-dev scripts (artifacts/scenes/gust-study/approved/gust_r*.py and
   later-rounds/streak_r9.py), one pass per step of the script.

   Every working target is in image space: texel row 0 is the top of the picture, so gl_FragCoord.xy is the script's
   (x, y) pixel and nothing flips until the last pass draws to the canvas. Filters read with texelFetch and mirror at the
   border like scipy's 'reflect' mode, so a still at the source's own size is the script's arithmetic, step for step. */

export const MAX_GUSTS = 24;
export const MAX_TAPS = 64;

const HEAD = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
int refl(int i, int n) { if (i < 0) i = -i - 1; if (i >= n) i = 2 * n - 1 - i; return clamp(i, 0, n - 1); }
float sstep(float e0, float e1, float x) { float t = clamp((x - e0) / (e1 - e0 + 1e-6), 0.0, 1.0); return t * t * (3.0 - 2.0 * t); }
uint hashu(uvec3 v) {
  v = v * 1664525u + 1013904223u;
  v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
  v ^= v >> 16u;
  v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
  return v.x ^ v.y ^ v.z;
}
float hash01(ivec2 p, int seed) { return float(hashu(uvec3(uint(p.x + 65536), uint(p.y + 65536), uint(seed))) >> 8u) / 16777216.0; }
`;

/* 0. Source: the footage (or a still) cover-cropped to the working size, to linear light (img ** 2.2), with luminance.
   During a dissolve the two clips are mixed in linear light. */
export const SOURCE_FRAGMENT = HEAD + `
uniform sampler2D u_a, u_b;
uniform vec4 u_cropA, u_cropB;
uniform float u_mix;
uniform vec2 u_size;
uniform int u_exact;
out vec4 o;
// Mitchell-Netravali (B = C = 1/3) weights for one axis.
vec4 mitchell(float t) {
  vec4 x = vec4(1.0 + t, t, 1.0 - t, 2.0 - t);
  vec4 w;
  for (int i = 0; i < 4; i++) {
    float v = x[i], v2 = v * v, v3 = v2 * v;
    w[i] = v < 1.0 ? (7.0 * v3 - 12.0 * v2 + 16.0 / 3.0) / 6.0 : (-7.0 / 3.0 * v3 + 12.0 * v2 - 20.0 * v + 32.0 / 3.0) / 6.0;
  }
  return w / (w.x + w.y + w.z + w.w);
}
/* The footage is resized into the working frame by a small factor (720 -> 772 rows on a 1440x868 page). Bilinear
   resizing near 1:1 alternates sharp and soft rows and columns every ~15 px; the emitter picking reads local contrast, so
   that beat chose which points lit and slid through the leaves as the camera moved (moire). A 4x4 Mitchell filter keeps
   the sharpness even. Exact stills still read texels directly. */
vec3 take(sampler2D s, vec4 crop) {
  if (u_exact == 1) return texelFetch(s, ivec2(gl_FragCoord.xy), 0).rgb;
  vec2 size = vec2(textureSize(s, 0));
  vec2 p = (crop.xy + gl_FragCoord.xy / u_size * crop.zw) * size - 0.5;
  vec2 i = floor(p), f = p - i;
  vec4 wx = mitchell(f.x), wy = mitchell(f.y);
  ivec2 hi = ivec2(size) - 1;
  vec3 c = vec3(0.0);
  for (int y = 0; y < 4; y++) {
    vec3 row = vec3(0.0);
    for (int x = 0; x < 4; x++) row += wx[x] * texelFetch(s, clamp(ivec2(i) + ivec2(x - 1, y - 1), ivec2(0), hi), 0).rgb;
    c += wy[y] * row;
  }
  return max(c, 0.0);
}
void main() {
  vec3 lin = pow(take(u_a, u_cropA), vec3(2.2));
  if (u_mix > 0.0) lin = mix(lin, pow(take(u_b, u_cropB), vec3(2.2)), u_mix);
  o = vec4(lin, dot(lin, vec3(0.2126, 0.7152, 0.0722)));
}`;

/* 1-2. Local statistics of luminance, separable (dir = 0 rows, 1 columns):
   box 7 of lum and lum^2 (texture), box 9 of lum (local level for peaks), gaussian sigma 1 of lum (lb, for specks).
   The row pass reads lum from the source's alpha; the column pass reads the row pass's four channels. */
export const STATS_FRAGMENT = HEAD + `
uniform sampler2D u_in;
uniform int u_dir, u_r7, u_r9, u_rg;
uniform float u_g[8];
out vec4 o;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy), n = textureSize(u_in, 0);
  int R = max(u_r9, u_rg);
  vec4 s = vec4(0.0);
  for (int d = -R; d <= R; d++) {
    ivec2 q = u_dir == 0 ? ivec2(refl(p.x + d, n.x), p.y) : ivec2(p.x, refl(p.y + d, n.y));
    vec4 v = texelFetch(u_in, q, 0);
    vec4 c = u_dir == 0 ? vec4(v.a, v.a * v.a, v.a, v.a) : v;
    int a = abs(d);
    if (a <= u_r7) { s.x += c.x; s.y += c.y; }
    if (a <= u_r9) s.z += c.z;
    if (a <= u_rg) s.w += u_g[a] * c.w;
  }
  o = vec4(s.x / float(2 * u_r7 + 1), s.y / float(2 * u_r7 + 1), s.z / float(2 * u_r9 + 1), s.w);
}`;

/* 3-4. Texture (local contrast) blurred by a gaussian sigma 2, box 15 of lb, max 9 of lb; separable. */
export const TEXTURE_FRAGMENT = HEAD + `
uniform sampler2D u_in;
uniform int u_dir, u_rg, u_r15, u_rm;
uniform float u_g[12];
out vec4 o;
float raw(vec4 s) { return clamp(sqrt(max(s.y - s.x * s.x, 0.0)) / (s.x + 0.02) * 3.0, 0.0, 1.0); }
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy), n = textureSize(u_in, 0);
  int R = max(u_rg, max(u_r15, u_rm));
  float g = 0.0, b = 0.0, m = -1e30;
  for (int d = -R; d <= R; d++) {
    ivec2 q = u_dir == 0 ? ivec2(refl(p.x + d, n.x), p.y) : ivec2(p.x, refl(p.y + d, n.y));
    vec4 v = texelFetch(u_in, q, 0);
    // row pass: from the statistics (x m1, y m2, w lb); column pass: from the row pass (x g, y box, z max)
    float tv = u_dir == 0 ? raw(v) : v.x, bv = u_dir == 0 ? v.w : v.y, mv = u_dir == 0 ? v.w : v.z;
    int a = abs(d);
    if (a <= u_rg) g += u_g[a] * tv;
    if (a <= u_r15) b += bv;
    if (a <= u_rm) m = max(m, mv);
  }
  o = vec4(g, b / float(2 * u_r15 + 1), m, 0.0);
}`;

/* 5. Per-pixel analysis: luminance rank (from the frame's rank CDF, a lookup), the two emitter scores and the speck
   contrast. Out: (lrank, score r3/r4, score r9, contrast). */
export const ANALYSIS_FRAGMENT = HEAD + `
uniform sampler2D u_src, u_stats, u_tex, u_lut;
uniform int u_lutN;
out vec4 o;
float rank(float lum) {
  float u = pow(clamp(lum, 0.0, 1.0), 1.0 / 2.2) * float(u_lutN - 1);
  int i = int(floor(u));
  float a = texelFetch(u_lut, ivec2(i, 0), 0).r, b = texelFetch(u_lut, ivec2(min(i + 1, u_lutN - 1), 0), 0).r;
  return mix(a, b, u - float(i));
}
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 s = texelFetch(u_src, p, 0), st = texelFetch(u_stats, p, 0), tx = texelFetch(u_tex, p, 0);
  float mx = max(s.r, max(s.g, s.b)), mn = min(s.r, min(s.g, s.b));
  float sat = (mx - mn) / (mx + 1e-4);
  float lrank = rank(s.a);
  float colour = pow(clamp(sat, 0.0, 1.0), 0.8) * 0.75 + lrank * 0.6;
  o = vec4(lrank, colour * (0.25 + 0.75 * tx.x), colour * sstep(0.15, 0.6, tx.x), st.w - tx.y);
}`;

/* Sample grid for the live analysis: point samples of (lum, score, score r9, contrast) at fixed jittered places, read
   back (one frame late) to build the rank CDF and the quantiles. */
export const SAMPLE_FRAGMENT = HEAD + `
uniform sampler2D u_src, u_an;
uniform vec2 u_cell;
out vec4 o;
void main() {
  ivec2 c = ivec2(gl_FragCoord.xy), n = textureSize(u_src, 0);
  vec2 j = vec2(hash01(c, 3), hash01(c, 7));
  ivec2 p = clamp(ivec2((vec2(c) + j) * u_cell), ivec2(0), n - 1);
  vec4 a = texelFetch(u_an, p, 0);
  o = vec4(texelFetch(u_src, p, 0).a, a.y, a.z, a.w);
}`;

/* Smooth value noise (Catmull-Rom through hashed lattice values in [0, 1)): the live stand-in for the scripts'
   ndi.zoom(random grid, order 3). */
const NOISE = `
float lat(ivec2 p, int seed) { return hash01(p, seed); }
vec4 cr(float t) { float t2 = t * t, t3 = t2 * t; return 0.5 * vec4(-t3 + 2.0 * t2 - t, 3.0 * t3 - 5.0 * t2 + 2.0, -3.0 * t3 + 4.0 * t2 + t, t3 - t2); }
float snoise(vec2 x, int seed) {
  vec2 f = floor(x), t = x - f;
  ivec2 i = ivec2(f);
  vec4 wx = cr(t.x), wy = cr(t.y);
  float r = 0.0;
  for (int b = 0; b < 4; b++) {
    float row = 0.0;
    for (int a = 0; a < 4; a++) row += wx[a] * lat(i + ivec2(a - 1, b - 1), seed);
    r += wy[b] * row;
  }
  return r;
}
float lnoise(vec2 x, int seed) {
  vec2 f = floor(x), t = x - f;
  ivec2 i = ivec2(f);
  return mix(mix(lat(i, seed), lat(i + ivec2(1, 0), seed), t.x), mix(lat(i + ivec2(0, 1), seed), lat(i + ivec2(1, 1), seed), t.x), t.y);
}
`;

/* 6. Emitters: which points of the frame give off light, and their colour. Evaluated for both neighbouring looks and
   mixed. Alpha: the r9 speck points (isolated local maxima, before their blur). */
export const EMIT_FRAGMENT = HEAD + NOISE + `
uniform sampler2D u_src, u_stats, u_tex, u_an, u_fieldA, u_fieldB;
uniform int u_baked;
uniform vec4 u_k[6];
uniform float u_t, u_qc, u_scale;
uniform vec2 u_cellShift;
out vec4 o;
vec3 lin; float lum, loc, sat, lrank, srel, sr9; vec3 hue;
float cellsAt(float which, ivec2 p) {
  if (u_baked == 1) return which < 11.0 ? texelFetch(u_fieldA, p, 0).b : texelFetch(u_fieldA, p, 0).a;
  // live: linear interpolation of a random grid, like ndi.zoom(order=1), drifting very slowly with the wind
  return lnoise((vec2(p) + u_cellShift) / (which * u_scale), which < 11.0 ? 11 : 13);
}
vec3 emitFor(vec4 k0, vec4 k1, vec4 k2, ivec2 p) {
  if (k0.x > 0.5) {
    // r2: absolute rule
    float pk = clamp((lum - loc * 0.9) * 6.0, 0.0, 1.0);
    float key = clamp((lum - 0.18) * 2.2, 0.0, 1.0) * 0.6 + clamp((sat - 0.35) * 2.0, 0.0, 1.0) * clamp(lum * 4.0, 0.0, 1.0);
    float m = clamp(key * 0.8 + pk, 0.0, 1.0);
    vec3 e = lin * m;
    float g = (e.r + e.g + e.b) / 3.0;
    return max(vec3(g) + (e - vec3(g)) * 1.6, 0.0) * 5.0;
  }
  float pk = clamp((lum - loc * 0.9) / (loc + 0.02) * 2.0, 0.0, 1.0) * (lrank > 0.6 ? 1.0 : 0.0);
  float score = k1.x > 0.5 ? sr9 : srel;
  float m = clamp(sstep(k0.y, k0.z, score) + pk * k0.w, 0.0, 1.0);
  if (k1.y > 0.5) m *= sstep(k1.z, k1.w, cellsAt(k1.y, p));
  float energy = 0.35 + 1.3 * lrank * lrank * lrank;
  return hue * energy * m * k2.x;
}
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 s = texelFetch(u_src, p, 0), st = texelFetch(u_stats, p, 0), tx = texelFetch(u_tex, p, 0), an = texelFetch(u_an, p, 0);
  lin = s.rgb; lum = s.a; loc = st.z; lrank = an.x; srel = an.y; sr9 = an.z;
  float mx = max(lin.r, max(lin.g, lin.b)), mn = min(lin.r, min(lin.g, lin.b));
  sat = (mx - mn) / (mx + 1e-4);
  hue = lin / (mx + 1e-4);
  float g = (hue.r + hue.g + hue.b) / 3.0;
  hue = max(vec3(g) + (hue - vec3(g)) * 1.35, 0.0);
  vec3 e = emitFor(u_k[0], u_k[1], u_k[2], p);
  if (u_t > 0.0) e = mix(e, emitFor(u_k[3], u_k[4], u_k[5], p), u_t);
  // r9 specks: isolated local maxima of lb in a 9 px window, bright, contrasty, half of them
  float lottery = u_baked == 1 ? texelFetch(u_fieldB, p, 0).r : (hash01(p, 5) < 0.5 ? 1.0 : 0.0);
  float pts = (st.w == tx.z && lrank > 0.93 && an.w > u_qc && lottery > 0.5) ? 1.0 : 0.0;
  o = vec4(e, pts);
}`;

/* 7-8. Defocus: emitters become soft blobs (gaussian sigma ~3), plus a little of the sharp emitter; the speck points
   get their own small blur (sigma 1.1, x 9). Separable; the column pass writes the finished emitter texture. */
export const BLUR_FRAGMENT = HEAD + `
uniform sampler2D u_in, u_orig;
uniform int u_dir, u_re, u_rp;
uniform float u_ge[40];
uniform float u_gp[8];
uniform float u_g1, u_g0;
out vec4 o;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy), n = textureSize(u_in, 0);
  int R = max(u_re, u_rp);
  vec4 s = vec4(0.0);
  for (int d = -R; d <= R; d++) {
    ivec2 q = u_dir == 0 ? ivec2(refl(p.x + d, n.x), p.y) : ivec2(p.x, refl(p.y + d, n.y));
    vec4 v = texelFetch(u_in, q, 0);
    int a = abs(d);
    if (a <= u_re) s.rgb += u_ge[a] * v.rgb;
    if (a <= u_rp) s.a += u_gp[a] * v.a;
  }
  if (u_dir == 1) s = vec4(s.rgb * u_g1 + texelFetch(u_orig, p, 0).rgb * u_g0, clamp(s.a * 9.0, 0.0, 1.0));
  o = s;
}`;

/* 9. The gust field, at low resolution: every gust is a soft blob broken by smooth noise; overlapping gusts add up and
   saturate into one sweep; the lower edge of the frame stays sharper. Out: (gust, length noise). */
export const GUST_FRAGMENT = HEAD + NOISE + `
uniform vec4 u_gA[${MAX_GUSTS}];
uniform vec4 u_gB[${MAX_GUSTS}];
uniform int u_count;
uniform vec2 u_work, u_size, u_lenShift;
uniform float u_scale;
out vec4 o;
void main() {
  vec2 p = gl_FragCoord.xy / u_size * u_work;
  float sum = 0.0;
  for (int i = 0; i < ${MAX_GUSTS}; i++) {
    if (i >= u_count) break;
    vec4 a = u_gA[i], b = u_gB[i];
    vec2 d = (p - a.xy) / a.zw;
    float blob = exp(-dot(d, d));
    if (blob < 1e-3) continue;
    float n = snoise((p + b.yz) / (90.0 * u_scale), 3 + int(b.w));
    sum += b.x * blob * (0.55 + 0.9 * n);
  }
  float g = clamp(sum, 0.0, 1.0) * clamp((u_work.y * 0.92 - p.y) / (u_work.y * 0.35), 0.15, 1.0);
  o = vec4(g, snoise((p + u_lenShift) / (40.0 * u_scale), 7), 0.0, 0.0);
}`;

/* 10. Slow shutter + composite: every pixel integrates the emitters along the wind (with the upward curl and a small
   chroma split), the dashes brighten with the gust, and lie over the graded sharp frame and its fine specks. */
export const COMPOSITE_FRAGMENT = HEAD + `
uniform sampler2D u_src, u_stats, u_an, u_emit, u_gust, u_fieldA;
uniform int u_baked, u_taps;
uniform vec2 u_work, u_dir, u_base, u_streak;
uniform float u_amount, u_lmax, u_hot, u_expo, u_keep;
uniform vec3 u_fine;
out vec4 o;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec2 xy = vec2(p);
  vec2 gl2 = u_baked == 1 ? texelFetch(u_fieldA, p, 0).rg : texture(u_gust, gl_FragCoord.xy / u_work).rg;
  float g = gl2.x * u_amount;
  float len = g * u_lmax * (0.5 + gl2.y);
  vec2 lim = u_work - 1.0;
  vec3 acc = vec3(0.0);
  float wsum = 0.0;
  for (int k = 0; k < ${MAX_TAPS}; k++) {
    if (k >= u_taps) break;
    float t = float(k) / float(u_taps - 1);
    float s = t * len;
    vec2 c = vec2(xy.x - u_dir.x * s, xy.y - u_dir.y * s + s * s / (u_lmax * 3.5));
    float w = 1.0 - 0.35 * t;
    vec2 off = u_dir * g * 1.2;
    acc.r += w * texture(u_emit, (clamp(c - off, vec2(0.0), lim) + 0.5) / u_work).r;
    acc.g += w * texture(u_emit, (clamp(c, vec2(0.0), lim) + 0.5) / u_work).g;
    acc.b += w * texture(u_emit, (clamp(c + off, vec2(0.0), lim) + 0.5) / u_work).b;
    wsum += w;
  }
  vec3 streak = acc / wsum * (u_streak.x + u_streak.y * g);
  float sl = max(streak.r, max(streak.g, streak.b));
  streak += pow(max(sl - 0.6, 0.0), 1.3) * 0.9 * u_hot;

  vec4 s = texelFetch(u_src, p, 0), st = texelFetch(u_stats, p, 0), an = texelFetch(u_an, p, 0);
  vec3 lin = s.rgb;
  vec3 base = lin * u_expo;
  base = base / (base + u_base.x) * u_base.y * vec3(0.85, 0.95, 1.1);
  float mx = max(lin.r, max(lin.g, lin.b));
  vec3 hue = lin / (mx + 1e-4);
  float hg = (hue.r + hue.g + hue.b) / 3.0;
  hue = max(vec3(hg) + (hue - vec3(hg)) * 1.35, 0.0);
  float lum = s.a, loc = st.z, lrank = an.x;
  vec3 fine = vec3(0.0);
  if (u_fine.x > 0.0) fine += u_fine.x * clamp(clamp((lum - loc * 0.9) * 6.0, 0.0, 1.0) * 1.5, 0.0, 1.0) * lin * 2.5;
  if (u_fine.y > 0.0) {
    float pk = clamp((lum - loc * 0.9) / (loc + 0.02) * 2.0, 0.0, 1.0) * (lrank > 0.6 ? 1.0 : 0.0);
    fine += u_fine.y * clamp(pk * 1.5, 0.0, 1.0) * hue * (0.3 + lrank) * 0.9;
  }
  if (u_fine.z > 0.0) fine += u_fine.z * texelFetch(u_emit, p, 0).a * (0.5 + 0.5 * hue) * 0.9;
  o = vec4(base * (1.0 - u_keep * g) + fine * (0.5 + 0.5 * g) + streak, 1.0);
}`;

/* 11. Halation: what burns past 0.8, averaged down by an integer factor (1 for stills), then a separable gaussian. */
export const BLOOM_DOWN_FRAGMENT = HEAD + `
uniform sampler2D u_in;
uniform int u_f;
out vec4 o;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy) * u_f, n = textureSize(u_in, 0);
  vec3 s = vec3(0.0);
  for (int j = 0; j < u_f; j++) for (int i = 0; i < u_f; i++) s += max(texelFetch(u_in, min(p + ivec2(i, j), n - 1), 0).rgb - 0.8, 0.0);
  o = vec4(s / float(u_f * u_f), 1.0);
}`;
export const BLOOM_BLUR_FRAGMENT = HEAD + `
uniform sampler2D u_in;
uniform int u_dir, u_r;
uniform float u_g[64];
out vec4 o;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy), n = textureSize(u_in, 0);
  vec3 s = vec3(0.0);
  for (int d = -u_r; d <= u_r; d++) {
    ivec2 q = u_dir == 0 ? ivec2(refl(p.x + d, n.x), p.y) : ivec2(p.x, refl(p.y + d, n.y));
    s += u_g[abs(d)] * texelFetch(u_in, q, 0).rgb;
  }
  o = vec4(s, 1.0);
}`;

/* 12. To the screen: halation, filmic tonemap (1 - exp(-1.25 x)), gamma 2.2, grain, and the script's truncating
   conversion to 8 bits. Flips image space to the canvas. */
export const FINAL_FRAGMENT = HEAD + `
uniform sampler2D u_comp, u_bloom, u_fieldB, u_src;
uniform vec2 u_canvas;
uniform int u_exact;
uniform float u_grainFrame, u_grain, u_treat;
out vec4 o;
float gauss(ivec2 p, int seed) {
  float u1 = max(hash01(p, seed), 1e-7), u2 = hash01(p, seed + 101);
  return sqrt(-2.0 * log(u1)) * cos(6.2831853 * u2);
}
void main() {
  vec2 q = vec2(gl_FragCoord.x, u_canvas.y - gl_FragCoord.y);
  ivec2 p = ivec2(q);
  vec2 uv = q / u_canvas;
  vec3 c, b;
  float grain;
  if (u_exact == 1) {
    c = texelFetch(u_comp, p, 0).rgb; b = texelFetch(u_bloom, p, 0).rgb; grain = texelFetch(u_fieldB, p, 0).g;
  } else {
    c = texture(u_comp, uv).rgb; b = texture(u_bloom, uv).rgb; grain = gauss(p, int(u_grainFrame) & 65535);
  }
  c += b * 0.35 * vec3(1.0, 0.9, 0.8);
  c = 1.0 - exp(-c * 1.25);
  vec3 v = pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2)) + grain * u_grain;
  // Nothing playing: the footage as it is. The treatment fades in with the notes.
  if (u_treat < 1.0) {
    vec3 plain = pow(clamp(u_exact == 1 ? texelFetch(u_src, p, 0).rgb : texture(u_src, uv).rgb, 0.0, 1.0), vec3(1.0 / 2.2));
    v = mix(plain, v, u_treat);
  }
  o = vec4(floor(clamp(v, 0.0, 1.0) * 255.0) / 255.0, 1.0);
}`;
