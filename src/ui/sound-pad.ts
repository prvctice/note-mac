/* The Sound panel's pad (#sound-pad, desktop): the chosen instrument's two-way touch surface. Across is its pad_x,
   up its pad_y, each named at both ends by the instrument's own pole words, small at the surface's edges. The surface
   is flat (the window's colour): a solid dot in the on ink is where the sound is; a hairline ring marks the resting
   position. Grab the dot to move it or press elsewhere to jump; arrows nudge it (Shift: further); a double-click puts it
   back to rest. The model (src/desktop/pad.ts) owns the values; while held the point follows the pointer, let go and it
   shows the engine's. Nothing draws or runs at rest. */
import type {PlayerControlView, SoundPadModel} from './sound-controls.js';

const sentence = (word: string): string => word ? word[0].toUpperCase() + word.slice(1) : '';

// The pad, capture square and character fields all use the same gesture.
// A grab preserves the offset within the dot, including after a layout change.
export function bindPointDrag(surface: HTMLElement, dot: HTMLElement, position: () => readonly number[] | null,
    move: (x: number, y: number) => void, start: () => void, finish: () => void, target: () => string, reversible = false): () => void {
  let drag: {target: string; id: number; x: number; y: number; width: number; height: number;
    lastX: number; lastY: number; from: readonly number[]} | null = null;
  surface.addEventListener('pointerdown', e => {
    if (drag || e.button !== 0) return;
    const p = position(), r = surface.getBoundingClientRect(), d = dot.getBoundingClientRect();
    if (!p || !r.width || !r.height) return;
    const grab = e.clientX >= d.left && e.clientX <= d.right && e.clientY >= d.top && e.clientY <= d.bottom;
    drag = {target: target(), lastX:e.clientX, lastY:e.clientY, from:[...p], id: e.pointerId, width: r.width, height: r.height,
      x: grab ? e.clientX - p[0] * r.width : r.left, y: grab ? e.clientY + p[1] * r.height : r.bottom};
    e.preventDefault(); surface.focus({preventScroll: true}); surface.classList.add('is-dragging'); start();
    window.addEventListener('blur', release);
    try { surface.setPointerCapture(e.pointerId); } catch (_) { /* a synthetic pointer */ }
    if (!grab) move((e.clientX - r.left) / r.width, (r.bottom - e.clientY) / r.height);
  });
  // Arming a different copy of the same instrument still ends this gesture.
  const check = () => {
    if (drag && drag.target !== target()) release();
  };
  const release = () => {
    if (!drag) return;
    window.removeEventListener('blur', release);
    const id = drag.id;
    drag = null; surface.classList.remove('is-dragging');
    if (surface.hasPointerCapture(id)) surface.releasePointerCapture(id);
    finish();
  };
  surface.addEventListener('pointermove', e => {
    check();
    if (!drag || drag.id !== e.pointerId) return;
    const p = position();
    if (!p) return;
    // Move the anchor by only the part of this distance that fine mode
    // leaves out. Releasing Shift never replays pointer travel.
    if (e.shiftKey) {
      drag.x += (e.clientX - drag.lastX) * .9;
      drag.y += (e.clientY - drag.lastY) * .9;
    }
    drag.lastX = e.clientX; drag.lastY = e.clientY;
    const x = (e.clientX - drag.x) / drag.width, y = (drag.y - e.clientY) / drag.height;
    if (Math.abs(p[0] - x) > 1e-9 || Math.abs(p[1] - y) > 1e-9) move(x, y);
  });
  const end = (e: PointerEvent) => {
    if (!drag || e.pointerId !== drag.id) return;
    release();
  };
  // Only an existing pad is reversible by its coordinates alone. Activating
  // a new Sound field can also change its routing.
  if (reversible) surface.addEventListener('keydown', e => {
    if (e.key !== 'Escape' || !drag) return;
    check();
    if (!drag) return;
    e.preventDefault(); e.stopPropagation();
    const p = position(), [x,y] = drag.from;
    if (p && (p[0] !== x || p[1] !== y)) move(x,y);
    release();
  });
  surface.addEventListener('pointerup', end); surface.addEventListener('pointercancel', end); surface.addEventListener('lostpointercapture', end);
  return check;
}

export function createSoundPad(root: HTMLElement, model: SoundPadModel, channel: () => string): {render(): void} {
  const surface = root.querySelector<HTMLElement>('.sound-pad-surface')!;
  const point = surface.querySelector<HTMLElement>('.sound-pad-point')!, home = surface.querySelector<HTMLElement>('.sound-pad-home')!;
  const poles = {left: root.querySelector<HTMLElement>('.sound-pad-pole.is-left')!, right: root.querySelector<HTMLElement>('.sound-pad-pole.is-right')!,
    top: root.querySelector<HTMLElement>('.sound-pad-pole.is-top')!, bottom: root.querySelector<HTMLElement>('.sound-pad-pole.is-bottom')!};
  let held: [number, number] | null = null, shown: [number, number] = [0.5, 0.5], rest: [number, number] = [0.5, 0.5];
  const axes = (): [PlayerControlView | undefined, PlayerControlView | undefined] => {
    const c = model.controls() || [];
    return [c.find(k => k.name === 'pad_x'), c.find(k => k.name === 'pad_y')];
  };

  function place(p: [number, number]): void {
    shown = p;
    point.style.left = (p[0] * 100) + '%'; point.style.top = ((1 - p[1]) * 100) + '%';
    const [x, y] = axes();
    surface.setAttribute('aria-valuenow', String(Math.round(p[0] * 100)));
    if (x && y && x.poles && y.poles) {
      surface.setAttribute('aria-valuetext', `${sentence(x.poles[1])} ${Math.round(p[0] * 100)}%, ${y.poles[1]} ${Math.round(p[1] * 100)}%`);
    }
  }
  function render(): void {
    checkDrag();
    const [x, y] = axes();
    root.hidden = !(x && y);
    if (!x || !y) return;
    poles.left.textContent = sentence(x.poles?.[0] || ''); poles.right.textContent = sentence(x.poles?.[1] || '');
    poles.bottom.textContent = sentence(y.poles?.[0] || ''); poles.top.textContent = sentence(y.poles?.[1] || '');
    surface.setAttribute('aria-label', `${sentence(x.poles?.[0] || '')} to ${x.poles?.[1] || ''}, ${y.poles?.[0] || ''} to ${y.poles?.[1] || ''}`);
    rest = [x.default, y.default];
    home.style.left = (rest[0] * 100) + '%'; home.style.top = ((1 - rest[1]) * 100) + '%';
    if (!held) place([x.value, y.value]);
  }

  // A drag belongs to the instrument it began on: should the instrument change under it, the rest of it is dropped
  // (model.set's forInstrument) and the point shows the new instrument's place.
  let began: string | null = null, dragging = false;
  const move = (p: [number, number]) => {
    const now = model.instrument?.() ?? null;
    if (began != null && now != null && began !== now) { held = null; render(); return; }
    held = [Math.max(0, Math.min(1, p[0])), Math.max(0, Math.min(1, p[1]))];
    place(held); model.set({pad_x: held[0], pad_y: held[1]}, (began ?? now) || undefined, dragging);
  };
  const checkDrag = bindPointDrag(surface, point, () => shown, (x, y) => move([x, y]),
    () => { began = model.instrument?.() ?? null; dragging = true; },
    () => { held = null; began = null; dragging = false; model.letGo?.(); render(); }, () => channel() + ':' + model.instrument?.(), true);
  surface.addEventListener('dblclick', () => { move(rest); held = null; render(); });
  surface.addEventListener('keydown', e => {
    const step = e.shiftKey ? 0.1 : 0.02, d = ({ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step]} as Record<string, number[]>)[e.key];
    if (!d) return;
    e.preventDefault(); e.stopPropagation();
    move([shown[0] + d[0], shown[1] + d[1]]); held = null;
  });
  model.onChange(render);
  render();
  return {render};
}
