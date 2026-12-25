/* Shimmer (called Gust in its study): its own footage, and every note a gust of wind that drags the bright and colourful points of the frame
   into glowing dashes of light, like a slow-shutter photograph of wildflowers in wind, over a graded sharp copy of the
   frame. A GPU port of the look-dev scripts (see shaders.ts and looks.ts); the stills are the target.

   footage   Signal’s clips, cover-cropped, soft dissolve, next one preloaded
   gusts     note-on = a gust: pitch places it left (low) to right (high), velocity sets size, drag and brightness;
             held notes keep blowing, note-off clears it within half a second; chords merge into one sweep
   look      one intensity value (velocity and density of playing, quick up, slow down) morphs rest (r9) -> playing (r4)
             -> harder (r3) -> peak (r2)
   light     only ever the footage's own points: the emitters are found in each frame, never painted on top

   All time comes from frame(dt). A video export holds the clips and moves them to each frame itself (prepareFilmFrame,
   src/core/film-media.ts); a study drives them with driveMedia: false + actions.seekMedia. */
import type {ShimmerCamera} from '../../src/input/shimmer-camera.js';
import type {SceneRegistryLoadHost, SceneRegistryNote, SceneRegistryScene} from '../../src/core/scene-registry.js';
import {createGLContext, type GLContext} from '../gl/context.js';
import {createProgram, type Program} from '../gl/program.js';
import {bindTarget, createFullscreen, createTarget, FULLSCREEN_VERTEX, type Fullscreen, type Target, type TargetFormat} from '../gl/targets.js';
import {fitSurface} from '../gl/surface.js';
import {hash32} from '../gl/random.js';
import {closeClip as closeVideo, COLLECTION_FPS, filming, holdAt, openClip as openVideo} from '../../src/core/film-media.js';
import type {FilmFeed} from '../../src/input/video-folder.js';
import {blendAt, intensityOf, scalars, type Blend, type Look} from './looks.js';
import * as S from './shaders.js';

/** Curated rotation: detail-rich, colourful; flat bright sky left out. */
// Picked on the study page with the effect on (study.html?play=1&pick=1).
// Spread so the same place never plays twice in a row (in number order the four beach clips ran back to back for over a
// minute and the -1/-2 pairs looked like one clip looping).
export const CLIPS = ['c03-1', 'c19-1', 'c06-1', 'c43-1', 'c33-1', 'c16-1', 'c37-1', 'c01-1', 'c39-1', 'c26-1', 'c45-1', 'c02-1', 'c07-1', 'c23-1', 'c41-1', 'c49-1', 'c06-2', 'c43-2', 'c18-1', 'c37-2', 'c03-2', 'c40-1', 'c08-2', 'c26-2', 'c45-2', 'c01-2', 'c41-3'];
const CLIP_SECONDS = 18, DISSOLVE = 2.5, JUMP_DISSOLVE = 0.7;
/** How long (s) a next clip may stay without a picture after it was due before the deck skips it for the one after. */
const NEXT_WAIT = 5;
/** The clip deck's phase (docs/architecture.md, "State and phases"): playing (one clip), preloading (the next one opened
    ahead of its dissolve), jumping (the next one asked for by a jump: it dissolves in at once), dissolving (the next one
    coming in). Changed only by stepFootage and the clip action; published in stats.clipPhase. */
type ClipPhase = 'playing' | 'preloading' | 'jumping' | 'dissolving';
const LUT_N = 4096, SAMPLE_W = 128, SAMPLE_H = 72;
const ANGLE = -18, ANGLE_DRIFT = 8, ANGLE_PERIOD = 47;
const RELEASE = 0.45;

export interface ShimmerStill {
  /** The source frame (exact bytes: decode with colorSpaceConversion 'none'). */
  image: TexImageSource; width: number; height: number;
  /** Baked script fields (tools/bake_fields.py): a = gust, length noise, cells 9, cells 13; b = speck lottery, grain. */
  a: Float32Array; b: Float32Array;
  look: string;
  /** The scripts' gust amount (0..1). */
  gust: number;
  /** Use the live (sampled) analysis instead of the exact full-frame ranks and quantiles. */
  sampled?: boolean;
  /** Streak taps (the scripts use 56). */
  taps?: number;
}
export interface ShimmerOptions {
  /** Provided only by the live scene host. Studies and offline draws never open a camera. */
  camera?: ShimmerCamera;
  preserveDrawingBuffer?: boolean;
  /** Folder URL holding <clip>.mp4 and <clip>.jpg (default: Signal's assets). */
  mediaBase?: string;
  clips?: string[];
  clipSeconds?: number;
  /** false: the clips never play by themselves; the caller seeks them with actions.seekMedia() (studies). */
  driveMedia?: boolean;
  /** Read the analysis back synchronously every frame (deterministic; film export). */
  syncAnalysis?: boolean;
  /** Pin the look (r9, r4, r3, r2) instead of following the playing. */
  look?: string;
  /** Render one frame of a still with the scripts' frozen fields. */
  still?: ShimmerStill;
}

interface Gust { id: number; cx: number; cy: number; rx: number; ry: number; amp: number; vel: number; onset: number; release: number; seed: number; ox: number; oy: number }
interface Clip { id: string; video: HTMLVideoElement | null; poster: HTMLImageElement | null; tex: WebGLTexture; w: number; h: number; shown: boolean; enteredAt: number; stamp: number; frames: number; seen: number }
interface Analysis { lut: Float32Array; median: number; srel: Float32Array; sr9: Float32Array; contrast: Float32Array }

const clamp01 = (x: number): number => Math.min(1, Math.max(0, x));
const sstep = (e0: number, e1: number, x: number): number => { const t = clamp01((x - e0) / (e1 - e0)); return t * t * (3 - 2 * t); };

/** scipy's gaussian kernel (truncate 4), the half from the centre out. */
function gaussian(sigma: number): Float32Array {
  const r = Math.max(0, Math.floor(4 * sigma + 0.5)), w = new Float32Array(r + 1);
  if (sigma <= 0) { w[0] = 1; return w; }
  let sum = 0;
  for (let i = -r; i <= r; i++) { const v = Math.exp(-0.5 * i * i / (sigma * sigma)); sum += v; if (i >= 0) w[i] = v; }
  for (let i = 0; i <= r; i++) w[i] /= sum;
  return w;
}
/** numpy's quantile (linear) of a sorted array. */
function quantile(sorted: Float32Array, q: number): number {
  const n = sorted.length;
  if (!n) return 0;
  const pos = q * (n - 1), i = Math.floor(pos), f = pos - i;
  return i + 1 < n ? sorted[i] * (1 - f) + sorted[i + 1] * f : sorted[n - 1];
}
function lowerBound(a: Float32Array, v: number): number { let lo = 0, hi = a.length; while (lo < hi) { const m = (lo + hi) >> 1; if (a[m] < v) lo = m + 1; else hi = m; } return lo; }
function upperBound(a: Float32Array, v: number): number { let lo = 0, hi = a.length; while (lo < hi) { const m = (lo + hi) >> 1; if (a[m] <= v) lo = m + 1; else hi = m; } return lo; }
/** Luminance rank lookup (scipy rankdata 'average' / size), nodes spaced in gamma-encoded luminance. */
function rankLut(sorted: Float32Array, out = new Float32Array(LUT_N)): Float32Array {
  const n = sorted.length;
  for (let i = 0; i < LUT_N; i++) {
    const v = Math.pow(i / (LUT_N - 1), 2.2);
    out[i] = (lowerBound(sorted, v) + upperBound(sorted, v) + 1) / 2 / n;
  }
  return out;
}
function channel(rgba: Float32Array, c: number, out = new Float32Array(rgba.length >> 2)): Float32Array {
  const n = rgba.length >> 2;
  for (let i = 0; i < n; i++) out[i] = rgba[i * 4 + c];
  return out.sort();
}
/** One kernel per call site, kept while its sigma is the same (the kernel is a pure function of sigma). */
function kernelMemo(): (sigma: number) => Float32Array {
  let last = NaN, kernel: Float32Array | null = null;
  return sigma => {
    if (kernel && sigma === last) return kernel;
    last = sigma; kernel = gaussian(sigma); return kernel;
  };
}

export function create(host: SceneRegistryLoadHost, options: ShimmerOptions = {}): SceneRegistryScene {
  const canvas = host.canvas;
  const still = options.still ?? null;
  const clips = options.clips?.length ? options.clips : CLIPS;
  /* How long a clip plays, from the start of the dissolve that brings it in (its enteredAt, when its video starts from the
     first frame) to the end of the dissolve that takes it out: exactly its own length, so it plays through once and never
     loops on screen. (A 12 s minimum looped the shorter picks; a fixed value applies when given.) */
  const holdFor = (c: Clip): number => {
    if (options.clipSeconds != null) return options.clipSeconds;
    const d = c.video?.duration;
    return d && isFinite(d) ? Math.max(DISSOLVE + 1, d - 0.15) : CLIP_SECONDS;
  };
  const ownsMedia = options.driveMedia !== false && !still;
  /** The clips play by themselves. While a video export films, prepareFilmFrame holds and moves them instead. */
  const drives = (): boolean => ownsMedia && !filming();
  const camera = ownsMedia ? options.camera : undefined;
  // A film's own live source: a video folder plays through on the film's clock; a camera cannot be replayed.
  let filmFeed: FilmFeed | null = null, filmed = false;
  const feedNow = () => filming() ? filmFeed?.feed ?? null : camera?.feed ?? null;
  /* A film reloads the scene: the live source it hides stays open meanwhile, to come back to (src/core/film.ts settle). */
  const holdCamera = (on: boolean): void => { if (!filming()) camera?.setActive(on); };
  let live: Clip | null = null, street: HTMLCanvasElement | null = null;
  const mediaBase = options.mediaBase ?? new URL('../signal/assets/collection/', import.meta.url).href;

  let ctx: GLContext | null = null, built = false, broken = false;
  const P: Record<string, Program> = {};
  let screen: Fullscreen;
  let F32: TargetFormat, F16: TargetFormat, F16N: TargetFormat;
  let src: Target, statT: Target, tex: Target, an: Target, emit0: Target, emitB: Target;
  let gustT: Target, comp: Target, bloomH: Target, bloom: Target, samp: Target;
  let lutTex: WebGLTexture, fieldA: WebGLTexture, fieldB: WebGLTexture, stillTex: WebGLTexture | null = null;
  let pbo: WebGLBuffer, fence: WebGLSync | null = null;
  let W = 0, H = 0, scale = 1, renderScale = 1, active = true;
  const bloomF = still ? 1 : 4;

  // Scene state; time is the scene's own clock.
  let time = 0, frames = 0;
  const gusts: Gust[] = [];
  let onsetEnergy = 0, intensity = options.look ? intensityOf(options.look) : 0, noteCount = 0;
  // How much of the treatment shows: 0 = the plain footage (nothing playing), 1 = the full Shimmer look.
  let treat = options.look ? 1 : 0;
  let analysis: Analysis | null = null;
  const sampleBuf = new Float32Array(SAMPLE_W * SAMPLE_H * 4);
  const gA = new Float32Array(S.MAX_GUSTS * 4), gB = new Float32Array(S.MAX_GUSTS * 4);
  const kParams = new Float32Array(24);
  const stats = {ms: 0, intensity: 0, treat: 0, look: '', clip: '', mix: 0, gusts: 0, working: '', canvas: '', gl: () => ctx?.counts(),
    clipPhase: 'playing' as ClipPhase, skipped: 0,
    /** Frames drawn at rest without the treatment's passes (render(): exactly the plain footage). */
    idle: 0};

  // Footage.
  // waited: seconds the next clip has been due without a picture; skipped: clips that could not load, stepped over.
  const clipState: {phase: ClipPhase; cur: Clip | null; next: Clip | null; mix: number; dissolve: number; nextIndex: number; index: number; jump: number | null; waited: number; skipped: number} =
    {phase: 'playing', cur: null, next: null, mix: 0, dissolve: DISSOLVE, nextIndex: 1, index: 0, jump: null, waited: 0, skipped: 0};

  function texture2D(filter: number): WebGLTexture {
    const gl = ctx!.gl, t = ctx!.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return t;
  }

  function build(): void {
    // A rebuild on a restored context (a study page) lets the old ledger and footage go first: one ledger per canvas.
    if (ctx) { ctx.dispose(); closeClip(clipState.cur); closeClip(clipState.next); clipState.cur = clipState.next = null; clipState.mix = 0; clipState.phase = 'playing'; }
    // In the app the scene host owns a lost context (host.contexts 'replace': a fresh canvas, a fresh scene), so the
    // scene only stops drawing; on a study page it rebuilds itself in place when the browser restores the context.
    const restore = host.contexts === 'replace' ? undefined : () => { broken = false; build(); };
    ctx = createGLContext(canvas, {preserveDrawingBuffer: options.preserveDrawingBuffer, onLost: () => { built = false; broken = true; holdCamera(false); }, onRestored: restore});
    if (!ctx) throw new Error('Shimmer needs WebGL 2.');
    const c = ctx, gl = c.gl;
    if (!gl.getExtension('EXT_color_buffer_float')) throw new Error('Shimmer needs float render targets (EXT_color_buffer_float).');
    gl.getExtension('EXT_color_buffer_half_float');
    F32 = {internalFormat: gl.RGBA32F, format: gl.RGBA, type: gl.FLOAT, filter: gl.NEAREST};
    F16 = {internalFormat: gl.RGBA16F, format: gl.RGBA, type: gl.HALF_FLOAT, filter: gl.LINEAR};
    F16N = {internalFormat: gl.RGBA16F, format: gl.RGBA, type: gl.HALF_FLOAT, filter: gl.NEAREST};
    const prog = (name: string, frag: string): Program => createProgram(c, 'shimmer.' + name, FULLSCREEN_VERTEX, frag);
    P.source = prog('source', S.SOURCE_FRAGMENT); P.stats = prog('stats', S.STATS_FRAGMENT); P.texture = prog('texture', S.TEXTURE_FRAGMENT);
    P.analysis = prog('analysis', S.ANALYSIS_FRAGMENT); P.sample = prog('sample', S.SAMPLE_FRAGMENT); P.emit = prog('emit', S.EMIT_FRAGMENT);
    P.blur = prog('blur', S.BLUR_FRAGMENT); P.gust = prog('gust', S.GUST_FRAGMENT); P.composite = prog('composite', S.COMPOSITE_FRAGMENT);
    P.bloomDown = prog('bloomDown', S.BLOOM_DOWN_FRAGMENT); P.bloomBlur = prog('bloomBlur', S.BLOOM_BLUR_FRAGMENT); P.final = prog('final', S.FINAL_FRAGMENT);
    screen = createFullscreen(c);
    src = createTarget(c, 1, 1, F32); statT = createTarget(c, 1, 1, F32);
    tex = createTarget(c, 1, 1, F32); an = createTarget(c, 1, 1, F32);
    emit0 = createTarget(c, 1, 1, F16N); emitB = createTarget(c, 1, 1, F16);
    gustT = createTarget(c, 1, 1, F16); comp = createTarget(c, 1, 1, F16);
    bloomH = createTarget(c, 1, 1, F16N); bloom = createTarget(c, 1, 1, F16);
    samp = createTarget(c, SAMPLE_W, SAMPLE_H, F32);
    lutTex = texture2D(gl.NEAREST);
    const ident = new Float32Array(LUT_N); for (let i = 0; i < LUT_N; i++) ident[i] = i / (LUT_N - 1);
    uploadLut(ident);
    fieldA = texture2D(gl.NEAREST); fieldB = texture2D(gl.NEAREST);
    const zero = new Float32Array(4);
    gl.bindTexture(gl.TEXTURE_2D, fieldA); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 1, 1, 0, gl.RGBA, gl.FLOAT, zero);
    gl.bindTexture(gl.TEXTURE_2D, fieldB); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 1, 1, 0, gl.RGBA, gl.FLOAT, zero);
    pbo = c.createBuffer();
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pbo); gl.bufferData(gl.PIXEL_PACK_BUFFER, sampleBuf.byteLength, gl.STREAM_READ); gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
    gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
    if (still) {
      gl.bindTexture(gl.TEXTURE_2D, fieldA); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, still.width, still.height, 0, gl.RGBA, gl.FLOAT, still.a);
      gl.bindTexture(gl.TEXTURE_2D, fieldB); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, still.width, still.height, 0, gl.RGBA, gl.FLOAT, still.b);
      stillTex = texture2D(gl.LINEAR);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, still.image);
    } else {
      clipState.cur = openClip(clipState.index);
    }
    W = H = 0; fence = null; built = true;
  }

  function uploadLut(values: Float32Array): void {
    const gl = ctx!.gl;
    gl.bindTexture(gl.TEXTURE_2D, lutTex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32F, LUT_N, 1, 0, gl.RED, gl.FLOAT, values);
  }

  /* ---- footage ---- */
  function sourceTexture(id: string): Clip {
    const clip: Clip = {id, video: null, poster: null, tex: texture2D(ctx!.gl.LINEAR), w: 16, h: 9, shown: false, enteredAt: time, stamp: -1, frames: -1, seen: -1};
    const gl = ctx!.gl;
    gl.bindTexture(gl.TEXTURE_2D, clip.tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([4, 6, 8, 255]));
    return clip;
  }
  function openClip(index: number): Clip {
    const id = clips[((index % clips.length) + clips.length) % clips.length];
    const clip = sourceTexture(id);
    const poster = new Image();
    poster.decoding = 'async';
    poster.src = mediaBase + id + '.jpg';
    clip.poster = poster;
    const v = document.createElement('video');
    // Clips play through once (the next one takes over at the end); only a clip held indefinitely (clipSeconds) loops.
    v.muted = true; v.playsInline = true; v.preload = 'auto'; v.loop = options.clipSeconds != null || !ownsMedia;
    openVideo(v, mediaBase + id + '.mp4');
    clip.video = v;
    // Count presented frames where the browser can tell us (WebKit and Chromium both can): a frame is then known to exist.
    const rvfc = (v as HTMLVideoElement & {requestVideoFrameCallback?: (cb: () => void) => number}).requestVideoFrameCallback;
    if (rvfc) {
      clip.frames = 0;
      const tick = (): void => { if (clip.video !== v) return; clip.frames++; rvfc.call(v, tick); };
      rvfc.call(v, tick);
    }
    return clip;
  }
  // One texture for the live source. Leave the clip deck paused in place, including mid-dissolve.
  // The controller releases the camera or network stream even if the scene stays warm.
  function releaseLive(): void {
    if (!live) return;
    ctx?.release(live.tex);
    live = null; street = null;
  }
  function liveFrame(): Clip | null {
    const feed = feedNow();
    if (!feed) { releaseLive(); return null; }
    if (!live) {
      clipState.cur?.video?.pause();
      clipState.next?.video?.pause();
      live = sourceTexture('camera');
    }
    if (!('videoWidth' in feed.video)) {
      if (street !== feed.video || live.seen !== feed.frames) {
        const gl = ctx!.gl;
        gl.bindTexture(gl.TEXTURE_2D, live.tex);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, feed.video);
        street = feed.video;
        live.video = null;
        live.w = street.width; live.h = street.height; live.seen = feed.frames; live.shown = true;
      }
      return live;
    }
    street = null;
    if (live.video !== feed.video) {
      live.video = feed.video;
      live.seen = live.stamp = -1;
    }
    live.frames = feed.frames;
    try { return refresh(live) ? live : null; }
    catch (error) {
      // A provider may change its cross-origin policy while the video still plays.
      if (camera?.sourceId === 'camera' || !(error instanceof DOMException && error.name === 'SecurityError')) throw error;
      camera?.stop('This feed can’t be used for visuals. Playing clips.');
      releaseLive();
      return null;
    }
  }
  function closeClip(clip: Clip | null): void {
    if (!clip) return;
    if (clip.video) closeVideo(clip.video);
    ctx?.release(clip.tex);
  }
  const videoReady = (c: Clip | null): boolean => !!c?.video && c.video.readyState >= 2 && !c.video.seeking;
  /* Whether the video has a new picture we can copy without waiting. The desktop web view (WebKit) copies a video into a
     texture from its decoder output and BLOCKS until that output has a new frame, up to a second: asking for a paused or
     just-started video froze the whole picture for ~1 s at every clip load. So a played clip is copied only while it
     plays and only after it has shown a new frame (requestVideoFrameCallback where there is one, else its time moving).
     A film seeks paused videos itself and copies each seeked frame. */
  function hasNewFrame(c: Clip): boolean {
    const v = c.video!;
    if (!videoReady(c)) return false;
    if (!drives()) return !c.shown || v.currentTime !== c.stamp;
    if (v.paused) return false;
    if (c.frames >= 0) return c.frames !== c.seen;
    return v.currentTime > 0 && v.currentTime !== c.stamp;
  }
  /** Puts the clip's current picture in its texture (its poster until the video has frames); false while there is nothing. */
  function refresh(clip: Clip): boolean {
    const gl = ctx!.gl, v = clip.video;
    if (clip !== live && v && drives() && v.paused && !v.ended && active && v.readyState >= 1) v.play().catch(() => {});  // an ended clip holds its last frame
    if (v && hasNewFrame(clip)) {
      gl.bindTexture(gl.TEXTURE_2D, clip.tex);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, v);
      clip.stamp = v.currentTime; clip.seen = clip.frames;
      clip.w = v.videoWidth || 16; clip.h = v.videoHeight || 9; clip.shown = true;
      return true;
    }
    if (!clip.shown && clip.poster && clip.poster.complete && clip.poster.naturalWidth) {
      gl.bindTexture(gl.TEXTURE_2D, clip.tex);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, clip.poster);
      clip.w = clip.poster.naturalWidth; clip.h = clip.poster.naturalHeight; clip.shown = true;
    }
    return clip.shown;
  }
  /* The next clip while it waits for its dissolve: its still (poster) goes up once; its video loads but is never played,
     seeked or copied until the dissolve starts it from its first frame. (Playing it early made it loop on screen;
     copying it while paused froze the picture.) */
  function prime(c: Clip): void {
    if (!drives()) { if (!c.shown) refresh(c); return; }
    const gl = ctx!.gl;
    if (!c.shown && c.poster && c.poster.complete && c.poster.naturalWidth) {
      gl.bindTexture(gl.TEXTURE_2D, c.tex);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, c.poster);
      c.w = c.poster.naturalWidth; c.h = c.poster.naturalHeight; c.shown = true;
    }
  }
  /* How far into the clip we are. A playing clip is timed by its own video (it starts from frame one when its dissolve
     begins), so dropped or slowed frames can never let the video reach its end before the scene moves on; film export
     and clips without a video use the scene's clock. */
  function elapsed(c: Clip): number {
    const v = c.video;
    if (drives() && options.clipSeconds == null && v && v.readyState >= 1 && isFinite(v.duration)) return v.ended ? v.duration : v.currentTime;
    return time - c.enteredAt;
  }
  function stepFootage(dt: number): void {
    const s = clipState;
    if (!s.cur) return;
    // Begin a dissolve when the clip's time is up (or a jump was asked for) and the next clip can show a picture.
    if (!s.next) {
      const due = elapsed(s.cur) >= holdFor(s.cur) - DISSOLVE;
      if (s.jump != null) { s.nextIndex = s.jump; s.jump = null; s.next = openClip(s.nextIndex); s.dissolve = JUMP_DISSOLVE; s.mix = 0; s.phase = 'jumping'; s.waited = 0; }
      else if (due || elapsed(s.cur) >= holdFor(s.cur) - DISSOLVE - 4) {
        // Preload the next clip a few seconds ahead.
        s.next = openClip(s.nextIndex); s.dissolve = DISSOLVE; s.mix = 0; s.phase = 'preloading'; s.waited = 0;
      }
    }
    if (s.next) {
      const due = s.phase === 'jumping' || s.phase === 'dissolving' || elapsed(s.cur) >= holdFor(s.cur) - DISSOLVE;
      // Ready once there is a picture (its poster); the video starts with the dissolve and takes over at its first frame.
      const ready = drives() ? s.next.shown && !!s.next.video && s.next.video.readyState >= 1 : s.next.shown || videoReady(s.next);
      // A next clip that cannot come in (its video failed to load or decode, or still no picture NEXT_WAIT s after it was
      // due) is skipped for the one after: the current clip plays on meanwhile, never a still for good.
      if (s.mix === 0 && (s.next.video?.error || (due && !ready && (s.waited += dt) > NEXT_WAIT))) {
        closeClip(s.next); s.next = null; s.skipped++;
        if (s.phase === 'jumping') s.jump = s.nextIndex + 1; else s.nextIndex++;
        s.phase = 'playing';
        stats.clipPhase = s.phase; stats.skipped = s.skipped;
        return;
      }
      if (due && ready) {
        // The dissolve begins: the incoming clip starts from its first frame now, and its time is counted from here.
        if (s.mix === 0) {
          s.next.enteredAt = time;
          const v = s.next.video;
          if (drives() && v && active) v.play().catch(() => {});
        }
        s.mix = Math.min(1, s.mix + dt / s.dissolve);
        s.phase = 'dissolving';
      }
      if (s.mix >= 1) {
        closeClip(s.cur);
        s.cur = s.next; s.next = null; s.mix = 0; s.index = s.nextIndex; s.nextIndex = s.index + 1;
        s.phase = 'playing';
        if (drives() && s.cur.video && !s.cur.video.ended) s.cur.video.play().catch(() => {});
      }
    }
    stats.clipPhase = s.phase; stats.skipped = s.skipped;
  }
  /** A study: where each loaded clip should be (its own clock) after `ahead` more seconds, set it and wait until the
      picture is there. Aims at the middle of a source frame (+15 ms), so a seek never lands on a frame boundary.
      Rejects when a clip's video cannot load (the footage is missing). */
  async function seekMedia(ahead = 0): Promise<void> {
    const list = [clipState.cur, clipState.next].filter((c): c is Clip => !!c && !!c.video);
    await Promise.all(list.map(c => new Promise<void>((resolve, reject) => {
      const v = c.video!;
      const fail = (): void => reject(new Error('Shimmer could not load its footage (' + c.id + ').'));
      if (v.error) { fail(); return; }
      v.addEventListener('error', fail, {once: true});
      const settle = (): void => { v.removeEventListener('error', fail); resolve(); };
      const go = (): void => {
        const d = v.duration || 10, t = (Math.max(0, time + ahead - c.enteredAt) + 0.015) % Math.max(0.5, d - 0.1);
        if (Math.abs(v.currentTime - t) < 1e-3 && v.readyState >= 2) { settle(); return; }
        const done = (): void => { v.removeEventListener('seeked', done); settle(); };
        v.addEventListener('seeked', done);
        v.currentTime = t;
      };
      if (v.readyState >= 1) go();
      else v.addEventListener('loadedmetadata', go, {once: true});
    })));
  }

  /* A video export's next frame, at `seconds` of the film: the clip on screen and the one dissolving in are held at
     the pictures the scene's clock gives them; a waiting one is held on its first frame, where its dissolve starts it. */
  let filmedTo = 0;
  async function prepareFilmFrame(seconds: number): Promise<void> {
    const step = Math.max(0, seconds - filmedTo); filmedTo = seconds;
    if (!filmed) { filmed = true; filmFeed = camera?.filmFeed() ?? null; }
    if (filmFeed && await filmFeed.prepare(step)) return;
    const {cur, next, mix} = clipState;
    // A next clip that cannot load is stepped over by the deck (stepFootage), as live.
    const [shown] = await Promise.all([cur?.video ? holdAt(cur.video, time - cur.enteredAt, COLLECTION_FPS) : false,
      next?.video ? holdAt(next.video, mix > 0 ? time - next.enteredAt : 0, COLLECTION_FPS) : false]);
    if (!shown) throw Error('Shimmer could not read its footage (' + (cur?.id ?? 'no clip') + ').');
  }
  /** The film is over: its folder decoder goes, and the live clips or source play on. */
  function endFilm(): void {
    filmed = false; filmedTo = 0;
    filmFeed?.close(); filmFeed = null;
    releaseLive();
  }

  /* ---- notes ---- */
  function noteOn(note: SceneRegistryNote): void {
    const vel = clamp01(note.vel ?? 0.7);
    const drum = !!note.continuous || Math.abs(note.midi - Math.round(note.midi)) > 1e-6;
    const h = hash32(note.midi * 13 + noteCount * 7 + 1);
    noteCount++;
    const fx = note.positioned && note.x != null ? note.x : 0.08 + 0.84 * clamp01((note.midi - 36) / 60);
    const fy = note.positioned && note.y != null ? note.y : 0.32 + 0.28 * ((h % 1000) / 999);
    const g: Gust = {id: note.midi, cx: fx, cy: fy, rx: 0.15 + 0.2 * vel, ry: 0.17 + 0.17 * vel, amp: 0.45 + 0.65 * vel, vel,
      onset: time, release: drum ? time + 0.08 : Infinity, seed: h % 97, ox: (h >>> 8) % 4096, oy: (h >>> 20) % 4096};
    if (gusts.length >= S.MAX_GUSTS) {
      let k = gusts.findIndex(x => x.release < time);
      if (k < 0) { k = 0; for (let i = 1; i < gusts.length; i++) if (gusts[i].onset < gusts[k].onset) k = i; }
      gusts.splice(k, 1);
    }
    gusts.push(g);
    onsetEnergy += (drum ? 0.5 : 1) * (0.4 + 0.6 * vel);
  }
  function noteOff(id: number): void {
    for (const g of gusts) if (g.id === id && g.release > time) g.release = time;
  }
  function gustLevel(g: Gust, t: number): number {
    const age = t - g.onset;
    const attack = 0.75 + 0.25 * sstep(0, 0.12, age);
    const breathe = 1 + 0.06 * Math.sin(age * 2.1 + g.seed);
    const r = (t - g.release) / RELEASE, k = r <= 0 ? 1 : r >= 1 ? 0 : (1 - r) * (1 - r);
    return g.amp * attack * breathe * k;
  }

  /* ---- analysis: rank CDF and quantiles ---- */
  /* The samples' sorted channels and rank table, made into these buffers every time (they were new arrays each read):
     the same values, sorted the same way. A new analysis takes copies, since the next read overwrites them. */
  const scratch = {lum: new Float32Array(SAMPLE_W * SAMPLE_H), srel: new Float32Array(SAMPLE_W * SAMPLE_H), sr9: new Float32Array(SAMPLE_W * SAMPLE_H),
    contrast: new Float32Array(SAMPLE_W * SAMPLE_H), lut: new Float32Array(LUT_N)};
  function fromSamples(buf: Float32Array, smooth: number): void {
    const own = buf.length === SAMPLE_W * SAMPLE_H * 4;
    const lum = channel(buf, 0, own ? scratch.lum : undefined), srel = channel(buf, 1, own ? scratch.srel : undefined),
      sr9 = channel(buf, 2, own ? scratch.sr9 : undefined), contrast = channel(buf, 3, own ? scratch.contrast : undefined);
    const lut = rankLut(lum, own ? scratch.lut : undefined), median = quantile(lum, 0.5);
    if (!analysis || smooth >= 1) analysis = own ? {lut: lut.slice(), median, srel: srel.slice(), sr9: sr9.slice(), contrast: contrast.slice()} : {lut, median, srel, sr9, contrast};
    else {
      const a = analysis, mix = (p: Float32Array, n: Float32Array): void => { for (let i = 0; i < p.length; i++) p[i] += (n[i] - p[i]) * smooth; };
      mix(a.lut, lut); mix(a.srel, srel); mix(a.sr9, sr9); mix(a.contrast, contrast);
      a.median += (median - a.median) * smooth;
    }
    uploadLut(analysis.lut);
  }
  function readSync(target: Target, out: Float32Array): void {
    const gl = ctx!.gl;
    gl.bindFramebuffer(gl.FRAMEBUFFER, target.framebuffer);
    gl.readPixels(0, 0, target.width, target.height, gl.RGBA, gl.FLOAT, out);
  }
  function startAsyncRead(): void {
    const gl = ctx!.gl;
    gl.bindFramebuffer(gl.FRAMEBUFFER, samp.framebuffer);
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pbo);
    gl.readPixels(0, 0, SAMPLE_W, SAMPLE_H, gl.RGBA, gl.FLOAT, 0);
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
    fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
    gl.flush();
  }
  function pollAsyncRead(dt: number): void {
    if (!fence) return;
    const gl = ctx!.gl;
    const status = gl.clientWaitSync(fence, 0, 0);
    if (status !== gl.ALREADY_SIGNALED && status !== gl.CONDITION_SATISFIED) return;
    gl.deleteSync(fence); fence = null;
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pbo);
    gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, sampleBuf);
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
    fromSamples(sampleBuf, 1 - Math.exp(-Math.max(dt, 1 / 60) / 0.25));
  }

  /* ---- drawing ---- */
  function resize(): void {
    let cw: number, ch: number;
    if (still) {
      canvas.style.width = canvas.style.width || still.width + 'px';
      if (canvas.width !== still.width || canvas.height !== still.height) { canvas.width = still.width; canvas.height = still.height; }
      cw = still.width; ch = still.height;
    } else {
      const s = fitSurface(canvas, {cap: 2, maxMegapixels: 8, scale: host.quality.scale});
      cw = s.width; ch = s.height;
    }
    const w = still ? cw : Math.max(64, Math.round(Math.min(1280, cw) * renderScale));
    const h = still ? ch : Math.max(36, Math.round(w * ch / cw));
    stats.canvas = cw + 'x' + ch;
    resizeTargets(w, h);
  }

  function resizeTargets(w: number, h: number): void {
    if (w === W && h === H) return;
    W = w; H = h; scale = W / 1280;
    for (const t of [src, statT, tex, an, emit0, emitB, comp]) t.resize(W, H);
    gustT.resize(Math.ceil(W / 8), Math.ceil(H / 8));
    const bw = Math.ceil(W / bloomF), bh = Math.ceil(H / bloomF);
    bloomH.resize(bw, bh); bloom.resize(bw, bh);
    stats.working = W + 'x' + H;
  }

  function bindTex(unit: number, t: WebGLTexture): number {
    const gl = ctx!.gl;
    gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t);
    return unit;
  }
  function draw(p: Program, target: Target | null, setup: (p: Program) => void): void {
    const gl = ctx!.gl;
    bindTarget(gl, target, canvas);
    p.use();
    setup(p);
    screen.draw();
  }
  const r = (px: number): number => Math.max(1, Math.round(px * scale));

  function crop(c: {w: number; h: number}, scale = 1): number[] {
    const k = Math.max(W / c.w, H / c.h) / scale, sw = W / k / c.w, sh = H / k / c.h;
    return [(1 - sw) / 2, (1 - sh) / 2, sw, sh];
  }

  // The blur kernels, one per call site: the same kernel while its sigma is the same (it was rebuilt six times a frame).
  const kStats = kernelMemo(), kTexture = kernelMemo(), kEmit = kernelMemo(), kPoint = kernelMemo(), kBloom = kernelMemo();
  function analysisPasses(): void {
    // Each horizontal pass is consumed by its vertical pass before the next one.
    // Borrow the analysis target until drawAnalysis writes the final result.
    const horizontal = an;
    draw(P.stats, horizontal, p => { p.set('u_in', src.bind(0)); p.set('u_dir', 0); p.set('u_r7', r(3)); p.set('u_r9', r(4)); const g = kStats(scale); p.set('u_rg', g.length - 1); p.set('u_g', g); });
    draw(P.stats, statT, p => { p.set('u_in', horizontal.bind(0)); p.set('u_dir', 1); p.set('u_r7', r(3)); p.set('u_r9', r(4)); const g = kStats(scale); p.set('u_rg', g.length - 1); p.set('u_g', g); });
    const g2 = kTexture(2 * scale);
    draw(P.texture, horizontal, p => { p.set('u_in', statT.bind(0)); p.set('u_dir', 0); p.set('u_rg', g2.length - 1); p.set('u_g', g2); p.set('u_r15', r(7)); p.set('u_rm', r(4)); });
    draw(P.texture, tex, p => { p.set('u_in', horizontal.bind(0)); p.set('u_dir', 1); p.set('u_rg', g2.length - 1); p.set('u_g', g2); p.set('u_r15', r(7)); p.set('u_rm', r(4)); });
    drawAnalysis();
  }
  function drawAnalysis(): void {
    draw(P.analysis, an, p => { p.set('u_src', src.bind(0)); p.set('u_stats', statT.bind(1)); p.set('u_tex', tex.bind(2)); p.set('u_lut', bindTex(3, lutTex)); p.set('u_lutN', LUT_N); });
  }
  function drawSamples(): void {
    draw(P.sample, samp, p => { p.set('u_src', src.bind(0)); p.set('u_an', an.bind(1)); p.set('u_cell', [W / SAMPLE_W, H / SAMPLE_H]); });
  }
  /** Exact still analysis: every pixel's rank and the full-frame quantiles, like the scripts. */
  function exactAnalysis(): void {
    const full = new Float32Array(W * H * 4);
    readSync(src, full);
    const lum = channel(full, 3);
    const lut = rankLut(lum);
    uploadLut(lut);
    analysisPasses();
    readSync(an, full);
    analysis = {lut, median: quantile(lum, 0.5), srel: channel(full, 1), sr9: channel(full, 2), contrast: channel(full, 3)};
  }

  function lookParams(l: Look, out: Float32Array, o: number): void {
    const a = analysis!;
    const scores = l.score > 0.5 ? a.sr9 : a.srel;
    out.set([l.abs, quantile(scores, l.qlo), quantile(scores, l.qhi), l.peak, l.score, l.cells, l.cellLo, l.cellHi, l.gain, 0, 0, 0], o);
  }

  /** The samples are read back in the frame that drew them, so a film is the same every time. */
  const exactReads = (): boolean => !!options.syncAnalysis || filming();

  function render(dt: number): void {
    if (!ctx || !built || broken) return;
    const gl = ctx.gl;
    const begin = performance.now();
    if (filmed && !filming()) endFilm();
    resize();
    gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.disable(gl.BLEND); gl.disable(gl.DITHER);

    // 0. Source.
    let texA: WebGLTexture, texB: WebGLTexture, cropA: number[], cropB: number[], mix = 0, exact = 0;
    const source = camera ? liveFrame() : null;
    if (source) {
      texA = texB = source.tex;
      cropA = cropB = crop(source, camera?.frameScale);
      if (camera?.mirror) { cropA[0] += cropA[2]; cropA[2] *= -1; }
      stats.clip = camera!.sourceId; stats.mix = 0;
    }
    else if (still) { texA = texB = stillTex!; cropA = cropB = [0, 0, 1, 1]; exact = W === still.width && H === still.height ? 1 : 0; }
    else {
      stepFootage(dt);
      const s = clipState, cur = s.cur!;
      refresh(cur);
      texA = cur.tex; cropA = crop(cur);
      if (s.next && s.mix > 0 && refresh(s.next)) { texB = s.next.tex; cropB = crop(s.next); mix = sstep(0, 1, s.mix); }
      else { texB = texA; cropB = cropA; }
      if (s.next && s.mix === 0) prime(s.next);
      stats.clip = cur.id + (s.next && s.mix > 0 ? ' > ' + s.next.id : ''); stats.mix = mix;
    }
    draw(P.source, src, p => { p.set('u_a', bindTex(0, texA)); p.set('u_b', bindTex(1, texB)); p.set('u_cropA', cropA); p.set('u_cropB', cropB); p.set('u_mix', mix); p.set('u_size', [W, H]); p.set('u_exact', exact); });

    // 1-5. Analysis (ranks and quantiles: exact for stills, sampled one frame late live).
    if (still && !still.sampled) exactAnalysis();
    else {
      if (!exactReads()) pollAsyncRead(dt);
      if (!analysis) {
        // Bootstrap: rank with an identity table, sample, then rank again with the real one.
        analysisPasses(); drawSamples(); readSync(samp, sampleBuf); fromSamples(sampleBuf, 1);
        drawAnalysis(); drawSamples(); readSync(samp, sampleBuf); fromSamples(sampleBuf, 1);
      } else analysisPasses();
    }

    // The look: two neighbouring keyframes and the scalars between them.
    const blend: Blend = blendAt(still ? intensityOf(still.look) : options.look ? intensityOf(options.look) : intensity);
    stats.look = blend.t > 0 ? blend.a.name + '>' + blend.b.name + ' ' + blend.t.toFixed(2) : blend.a.name;

    /* At rest the treatment has faded to nothing: the final pass draws mix(plain, treated, u_treat), and once u_treat
       reaches the GPU as exactly 0.0 (treat below 2^-150, about a minute after the last gust: Math.fround(treat) === 0)
       that is exactly `plain` whatever the treated picture holds. So passes 6-11 (emitters, their blur, the gusts, the
       composite and the halation) are not drawn then: nothing they make reaches the screen, and none of them keeps state
       from frame to frame (each reads only this frame's source and analysis). The source, the analysis and the samples
       still run every frame, so the ranks and quantiles stay exactly as continuous as before. */
    const idle = !still && !options.look && Math.fround(treat) === 0;
    if (idle) { stats.gusts = 0; stats.idle++; }
    else {
      lookParams(blend.a, kParams, 0); lookParams(blend.b, kParams, 12);
      const sc = scalars(blend, analysis!.median);

      // 6-8. Emitters and their defocus.
      const angle = (ANGLE + (still ? 0 : ANGLE_DRIFT * Math.sin(time * 2 * Math.PI / ANGLE_PERIOD))) * Math.PI / 180;
      const dir = [Math.cos(angle), Math.sin(angle)];
      draw(P.emit, emit0, p => {
        p.set('u_src', src.bind(0)); p.set('u_stats', statT.bind(1)); p.set('u_tex', tex.bind(2)); p.set('u_an', an.bind(3));
        p.set('u_fieldA', bindTex(4, fieldA)); p.set('u_fieldB', bindTex(5, fieldB)); p.set('u_baked', still ? 1 : 0);
        p.set('u_k', kParams.subarray(0, 24)); p.set('u_t', blend.t); p.set('u_qc', quantile(analysis!.contrast, 0.9)); p.set('u_scale', scale);
        p.set('u_cellShift', [0, 0]);
      });
      const ge = kEmit(sc.sigma * scale), gp = kPoint(1.1 * scale);
      // The vertical pass reads by texelFetch (no filtering), then the composite
      // overwrites this buffer. The bloom passes below use the same pattern.
      const emitH = comp;
      draw(P.blur, emitH, p => { p.set('u_in', emit0.bind(0)); p.set('u_orig', emit0.bind(1)); p.set('u_dir', 0); p.set('u_re', ge.length - 1); p.set('u_rp', gp.length - 1); p.set('u_ge', ge); p.set('u_gp', gp); p.set('u_g1', 1); p.set('u_g0', 0); });
      draw(P.blur, emitB, p => { p.set('u_in', emitH.bind(0)); p.set('u_orig', emit0.bind(1)); p.set('u_dir', 1); p.set('u_re', ge.length - 1); p.set('u_rp', gp.length - 1); p.set('u_ge', ge); p.set('u_gp', gp); p.set('u_g1', sc.g1); p.set('u_g0', sc.g0); });

      // 9. Gust field (live).
      let count = 0;
      if (!still) {
        const wind = 60 * scale;
        for (const g of gusts) {
          if (count >= S.MAX_GUSTS) break;
          const level = gustLevel(g, time);
          if (level <= 0) continue;
          const age = time - g.onset, o = count * 4;
          gA[o] = g.cx * W; gA[o + 1] = g.cy * H; gA[o + 2] = g.rx * W; gA[o + 3] = g.ry * H;
          gB[o] = level; gB[o + 1] = g.ox * scale - dir[0] * wind * age; gB[o + 2] = g.oy * scale - dir[1] * wind * age; gB[o + 3] = g.seed;
          count++;
        }
        draw(P.gust, gustT, p => {
          p.set('u_gA', gA); p.set('u_gB', gB); p.set('u_count', count); p.set('u_work', [W, H]); p.set('u_size', [gustT.width, gustT.height]);
          p.set('u_scale', scale); p.set('u_lenShift', [-dir[0] * 30 * scale * time, -dir[1] * 30 * scale * time]);
        });
      }
      stats.gusts = count;

      // 10. Slow shutter and composite.
      draw(P.composite, comp, p => {
        p.set('u_src', src.bind(0)); p.set('u_stats', statT.bind(1)); p.set('u_an', an.bind(2)); p.set('u_emit', emitB.bind(3));
        p.set('u_gust', gustT.bind(4)); p.set('u_fieldA', bindTex(5, fieldA)); p.set('u_baked', still ? 1 : 0);
        p.set('u_taps', Math.min(S.MAX_TAPS, still ? (still.taps ?? 56) : 32)); p.set('u_work', [W, H]); p.set('u_dir', dir);
        p.set('u_base', [sc.baseA, sc.baseB]); p.set('u_streak', [sc.sA, sc.sB]); p.set('u_amount', still ? still.gust : 1);
        p.set('u_lmax', sc.lmax * W); p.set('u_hot', sc.hot); p.set('u_expo', sc.expo); p.set('u_keep', sc.keep);
        p.set('u_fine', [sc.fineAbs, sc.fineHue, sc.fineSpeck]);
      });

      // 11. Halation.
      const gb = kBloom(14 * scale / bloomF);
      const bloomD = bloom;
      draw(P.bloomDown, bloomD, p => { p.set('u_in', comp.bind(0)); p.set('u_f', bloomF); });
      draw(P.bloomBlur, bloomH, p => { p.set('u_in', bloomD.bind(0)); p.set('u_dir', 0); p.set('u_r', gb.length - 1); p.set('u_g', gb); });
      draw(P.bloomBlur, bloom, p => { p.set('u_in', bloomH.bind(0)); p.set('u_dir', 1); p.set('u_r', gb.length - 1); p.set('u_g', gb); });
    }

    // 12. To the screen.
    draw(P.final, null, p => {
      p.set('u_comp', comp.bind(0)); p.set('u_bloom', bloom.bind(1)); p.set('u_fieldB', bindTex(2, fieldB));
      p.set('u_canvas', [canvas.width, canvas.height]); p.set('u_exact', still && W === canvas.width && H === canvas.height ? 1 : 0);
      p.set('u_grainFrame', Math.floor(time * 24)); p.set('u_grain', 0.025);
      p.set('u_src', src.bind(3)); p.set('u_treat', still || options.look ? 1 : treat);
    });

    // Samples for the next frame's ranks and quantiles.
    if (!still || still.sampled) {
      if (exactReads() || still) { drawSamples(); readSync(samp, sampleBuf); fromSamples(sampleBuf, still ? 1 : 1 - Math.exp(-Math.max(dt, 1 / 60) / 0.25)); }
      else if (!fence) { drawSamples(); startAsyncRead(); }
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    stats.ms = performance.now() - begin;

    // Forget finished gusts.
    for (let k = gusts.length - 1; k >= 0; k--) if (time - gusts[k].release > RELEASE + 0.05) gusts.splice(k, 1);
  }

  function step(dt: number): void {
    // Intensity: how hard and how much is being played; up within a fraction of a second, back down over seconds.
    onsetEnergy *= Math.exp(-dt / 1.2);
    let held = 0;
    for (const g of gusts) if (g.release > time) held += g.vel;
    const drive = 0.35 * onsetEnergy + 0.18 * held;
    const target = 1 - Math.exp(-drive);
    const tau = target > intensity ? 0.12 : 2.5;
    intensity += (target - intensity) * (1 - Math.exp(-dt / tau));
    stats.intensity = intensity;
    // The treatment comes in with the first note and leaves once the last gust has cleared.
    let sounding = 0;
    for (const g of gusts) sounding = Math.max(sounding, gustLevel(g, time) > 0 ? 1 : 0);
    const tauT = sounding > treat ? 0.08 : 0.6;
    treat += (sounding - treat) * (1 - Math.exp(-dt / tauT));
    stats.treat = treat;
  }

  build();

  /** Ready (the app's host shows the scene from here; its fallback draws until then) once the first clip has a picture
      to show: its poster or its video. Fails only when neither can load (the footage is missing). */
  const ready: Promise<void> = still ? Promise.resolve() : new Promise<void>((resolve, reject) => {
    const first = clipState.cur;
    if (!first || !first.video || !first.poster) { resolve(); return; }
    let failed = 0;
    const fail = (): void => { if (++failed === 2) reject(new Error('Shimmer could not load its footage (' + first.id + ').')); };
    if (first.poster.complete && first.poster.naturalWidth) { resolve(); return; }
    first.poster.addEventListener('load', () => resolve(), {once: true});
    first.poster.addEventListener('error', fail, {once: true});
    first.video.addEventListener('loadeddata', () => resolve(), {once: true});
    first.video.addEventListener('error', fail, {once: true});
  });

  const scene: SceneRegistryScene = {
    ready,
    frame(seconds: number) {
      if (!active) return;
      const dt = Math.min(0.25, Math.max(0, Number.isFinite(seconds) ? seconds : 0));
      time += dt; frames++;
      step(dt);
      render(dt);
    },
    noteOn,
    noteOff,
    prepareFilmFrame,
    setActive(on: boolean) {
      active = !!on;
      canvas.style.display = active ? 'block' : 'none';
      holdCamera(active && built && !broken);
      if (!active) {
        releaseLive();
        // These are regenerated every frame. Keep the clips, rank table and in-flight readback.
        if (built && !broken && W) resizeTargets(1, 1);
      }
      if (active && feedNow()) return active;
      // Only what is on screen plays; a waiting next clip stays on its first frame.
      const playing = [clipState.cur, clipState.mix > 0 ? clipState.next : null], resting = clipState.mix > 0 ? null : clipState.next;
      for (const c of playing) if (c?.video) { if (active && drives() && !c.video.ended) c.video.play().catch(() => {}); else c.video.pause(); }
      if (resting?.video) resting.video.pause();
      if (!active) { gusts.length = 0; onsetEnergy = 0; }
      return active;
    },
    setRenderScale(s: number) { renderScale = Math.min(1, Math.max(0.25, s || 1)); },
    dispose() {
      holdCamera(false);
      filmFeed?.close(); filmFeed = null;
      releaseLive();
      closeClip(clipState.cur); closeClip(clipState.next); clipState.cur = clipState.next = null;
      if (ctx) { if (fence) ctx.gl.deleteSync(fence); screen?.dispose(); ctx.dispose(); }
      ctx = null; built = false;
    },
    actions: {
      /** Jump to the next (+1) or previous (-1) clip, or to a clip by id. */
      clip: (which: unknown) => {
        const s = clipState;
        if (typeof which === 'string') { const i = clips.indexOf(which); if (i >= 0) s.jump = i; }
        else s.jump = s.index + (Number(which) < 0 ? -1 : 1);
        if (s.next && s.mix === 0) { closeClip(s.next); s.next = null; s.phase = 'playing'; }
        return s.jump;
      },
      seekMedia: (ahead?: unknown) => seekMedia(Number(ahead) || 0),
      ready: () => !!clipState.cur && (videoReady(clipState.cur) || (!drives() && clipState.cur.shown)),
      intensity: () => intensity,
      time: () => time
    },
    stats
  };
  void frames;
  return scene;
}
