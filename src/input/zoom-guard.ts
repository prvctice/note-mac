/* iOS zoom lockout. Safari ignores the viewport meta for double-tap zoom and pinch, and once zoomed there is no way back:
   on top of the touch-action CSS, double-taps and pinch gestures on the playing surfaces (the scene, #light-canvas,
   and the keys) are swallowed. Controls keep touch-action: manipulation and their fast repeat taps (TAP tempo, the
   octave keys). main.ts attaches it at boot. Import-only. */
const SURFACES = '#light-canvas, #keys';

export function guardZoom(doc: Document): void {
  let lastTouchEnd = 0;
  doc.addEventListener('touchend', e => {
    const now = Date.now();
    const onSurface = e.target && (e.target as Element).closest && (e.target as Element).closest(SURFACES);
    if (onSurface && now - lastTouchEnd < 320) e.preventDefault();
    lastTouchEnd = now;
  }, {passive: false});
  doc.addEventListener('dblclick', e => { if ((e.target as Element).closest(SURFACES)) e.preventDefault(); }, {passive: false});
  for (const ev of ['gesturestart', 'gesturechange', 'gestureend']) {
    doc.addEventListener(ev, e => { if ((e.target as Element).closest(SURFACES)) e.preventDefault(); }, {passive: false});
  }
}
