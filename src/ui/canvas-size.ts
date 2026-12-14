/* The one rule for a canvas's backing store: its box on screen at the device's pixel ratio, never sized from a song, and
   never more than a webview can hold. The desktop's WKWebView backs each 2D canvas with GPU memory the system cannot page
   out, so a runaway backing store starves the whole machine, not just the page. At most MAX_CANVAS_SIDE device px a side
   and MAX_CANVAS_AREA px in all (WebKit's own canvas area limit): past either, the pixel ratio drawn at is lowered to
   fit, and the canvas draws a little softer instead of growing. */
export const MAX_CANVAS_SIDE = 16384;
export const MAX_CANVAS_AREA = 16777216;

/** The pixel ratio to draw a `width` × `height` CSS px box at: the device's `ratio`, lowered to keep the backing store
    within the cap. */
export function canvasScale(width: number, height: number, ratio: number): number {
  const w = Math.max(1, Number.isFinite(width) ? width : 1), h = Math.max(1, Number.isFinite(height) ? height : 1);
  const k = Number.isFinite(ratio) && ratio > 0 ? ratio : 1;
  return Math.min(k, MAX_CANVAS_SIDE / w, MAX_CANVAS_SIDE / h, Math.sqrt(MAX_CANVAS_AREA / (w * h)));
}
/** A backing-store side (device px) for `css` px drawn at `scale` (canvasScale) on a device of `ratio`: rounded as
    before while the cap does not bite, rounded down when it does (so both sides together stay within the area), at
    least 1. */
export function canvasSide(css: number, scale: number, ratio: number): number {
  const v = Math.max(0, css) * scale;
  return Math.max(1, Math.min(MAX_CANVAS_SIDE, scale < ratio ? Math.floor(v + 1e-6) : Math.round(v)));
}
