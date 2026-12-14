/* The one sizing rule for a scene's backing store:
     backing = CSS box × min(devicePixelRatio, cap), held under a megapixel budget, × the host's quality scale,
     rounded to whole pixels.
   devicePixelRatio is read at call time, never cached (film export overrides it). The canvas is only touched when the
   size changed, because assigning canvas.width clears it. */

export interface SurfaceOptions {
  /** Highest device pixel ratio the scene draws at. */
  cap: number;
  /** Largest backing store in megapixels before the ratio is lowered. */
  maxMegapixels: number;
  /** The host's quality scale (1 = full). */
  scale?: number;
}
export interface Surface { width: number; height: number; pixelRatio: number; cssWidth: number; cssHeight: number; changed: boolean }

export function fitSurface(canvas: HTMLCanvasElement, options: SurfaceOptions): Surface {
  const cssWidth = Math.max(1, canvas.clientWidth || canvas.width || 1);
  const cssHeight = Math.max(1, canvas.clientHeight || canvas.height || 1);
  const dpr = typeof devicePixelRatio === 'number' && devicePixelRatio > 0 ? devicePixelRatio : 1;
  let ratio = Math.min(dpr, Math.max(0.25, options.cap));
  const budget = options.maxMegapixels * 1e6, area = cssWidth * cssHeight * ratio * ratio;
  if (area > budget) ratio *= Math.sqrt(budget / area);
  ratio *= Math.min(1, Math.max(0.1, options.scale ?? 1));
  const width = Math.max(1, Math.round(cssWidth * ratio)), height = Math.max(1, Math.round(cssHeight * ratio));
  const changed = canvas.width !== width || canvas.height !== height;
  if (changed) { canvas.width = width; canvas.height = height; }
  return {width, height, pixelRatio: ratio, cssWidth, cssHeight, changed};
}
