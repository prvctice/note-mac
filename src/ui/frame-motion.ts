/* The scene's opening moving (instrument-tokens.css, The opening in motion): the side panel opening or closing, the
   Tracks band, Hide keys. The opening's edges travel over --note-dur-frame (--scene-l-now and --visual-bottom-now, two
   registered lengths that transition on body), and the rim, the panel's casing and the scene's type follow them frame by
   frame. The scene canvases must not: a scene sizes its drawing buffer from its canvas's box each frame (the ink scene
   remakes its paper, the GL scenes their targets), so a canvas that grew a little every frame would reallocate 24 times
   in 400 ms.

   So while an edge travels, every scene canvas is held at the larger of the two openings (--canvas-l, --canvas-b on
   body: one resize at most as it starts), and instrument-frame.css moves and crops it onto the opening as it is now: a
   translate by half the travel so far and a clip of the same half on each side, which keeps the scene's middle in the
   opening's middle. When the edge arrives the hold lets go and the canvas takes the opening's own size (one resize),
   with its middle where it already was.

   The hold is set before the frame that starts the travel: a MutationObserver on body (its class and its style: the side
   panel's --side-w) reads the start and the target as the transition starts; a transition that starts without one (the
   window resized) is held from its transitionrun. It lets go on transitionend, or a timer, once the edge is where it is
   going. Reduced motion: --note-dur-frame is 0, nothing travels, nothing is held. */

// Match --note-ease in instrument-tokens.css for painted lane geometry and pointer hit testing.
// Invert the x coordinate of cubic-bezier(.22,.75,.22,1), then evaluate its y at that point.
export function frameEase(x: number): number {
  if (x <= 0 || x >= 1) return x <= 0 ? 0 : 1;
  let u = x;
  for (let i = 0; i < 5; i++) {
    const error = u * (.66 + u * (u - .66)) - x;
    u -= error / (.66 + u * (3 * u - 1.32));
  }
  return u * (2.25 + u * (.25 * u - 1.5));
}

interface Axis { readonly now: string; readonly to: string; readonly hold: string }
const AXES: readonly Axis[] = [
  {now: '--scene-l-now', to: '--scene-l-to', hold: '--canvas-l'},
  {now: '--visual-bottom-now', to: '--visual-bottom-to', hold: '--canvas-b'},
];

export interface FrameMotion {
  /** The held values now (tests): null when the axis is at rest. */
  held(): {left: number | null; bottom: number | null};
  dispose(): void;
}

export function installFrameMotion(doc: Document, win: Window): FrameMotion {
  const body = doc.body, held = new Map<Axis, number>();
  let timer = 0;
  const read = (name: string): number => parseFloat(win.getComputedStyle(body).getPropertyValue(name));
  const duration = (): number => {
    const v = win.getComputedStyle(body).getPropertyValue('--note-dur-frame').trim();
    return v.endsWith('ms') ? parseFloat(v) : v.endsWith('s') ? parseFloat(v) * 1000 : 0;
  };
  /** Start (or widen) the hold of every axis that is travelling. */
  function hold(): void {
    if (!body.classList.contains('instrument-frame')) return;
    let moving = false;
    for (const axis of AXES) {
      const now = read(axis.now), to = read(axis.to);
      if (!Number.isFinite(now) || !Number.isFinite(to) || Math.abs(now - to) <= .5) continue;
      // The larger opening: its left edge and its bottom inset are the smaller of the two.
      const value = Math.min(held.get(axis) ?? Infinity, now, to);
      if (held.get(axis) !== value) { held.set(axis, value); body.style.setProperty(axis.hold, value + 'px'); }
      moving = true;
    }
    if (moving) { win.clearTimeout(timer); timer = win.setTimeout(release, duration() + 120); }
  }
  /** Let go of every axis that has arrived. */
  function release(): void {
    for (const axis of AXES) {
      if (!held.has(axis)) continue;
      if (Math.abs(read(axis.now) - read(axis.to)) > .5) { win.clearTimeout(timer); timer = win.setTimeout(release, 60); continue; }
      held.delete(axis); body.style.removeProperty(axis.hold);
    }
  }
  // (Its own writes to body's style come back here too: hold() then finds nothing to change.)
  const observer = new MutationObserver(hold);
  observer.observe(body, {attributes: true, attributeFilter: ['class', 'style']});
  const onRun = (e: TransitionEvent): void => { if (e.target === body && AXES.some(a => a.now === e.propertyName)) hold(); };
  const onEnd = (e: TransitionEvent): void => { if (e.target === body && AXES.some(a => a.now === e.propertyName)) release(); };
  body.addEventListener('transitionrun', onRun);
  body.addEventListener('transitionend', onEnd);
  body.addEventListener('transitioncancel', onEnd);
  return {
    held: () => ({left: held.get(AXES[0]) ?? null, bottom: held.get(AXES[1]) ?? null}),
    dispose() {
      observer.disconnect(); win.clearTimeout(timer);
      body.removeEventListener('transitionrun', onRun); body.removeEventListener('transitionend', onEnd); body.removeEventListener('transitioncancel', onEnd);
      for (const axis of AXES) body.style.removeProperty(axis.hold);
      held.clear();
    },
  };
}
