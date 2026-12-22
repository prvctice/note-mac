// Whether a pointer is held in this window, and who to tell when it lets go. A hand on a knob wins over recorded
// movement until release; the engine is told when that is. Each press (pointer or key, to its release) is one
// gesture: what it changes is one undo step.
let down = false, live = false, gesture = Date.now(), lent: number | undefined;
const waiting = new Set<() => void>();
const begin = () => { gesture++; live = true; };
// Over after the control's own handlers (and the click a release makes).
const end = () => {
  const ended = gesture;
  setTimeout(() => { if (gesture === ended && !down) live = false; }, 0);
};
const release = () => {
  down = false;
  end();
  // After the control's own handlers, so its last move goes first.
  if (waiting.size) setTimeout(() => { for (const fn of [...waiting]) { waiting.delete(fn); fn(); } }, 0);
};
if (typeof addEventListener === 'function') {
  addEventListener('pointerdown', () => { down = true; begin(); }, true);
  addEventListener('pointerup', release, true); addEventListener('pointercancel', release, true);
  // The keys that work a control; the keys that play notes are no press.
  const works = (e: Event) => /^(Arrow|Page|Home$|End$|Enter$| $|Backspace$|Delete$)/.test((e as KeyboardEvent).key ?? '');
  addEventListener('keydown', e => { if (!down && !(e as KeyboardEvent).repeat && works(e)) begin(); }, true);
  addEventListener('keyup', e => { if (!down && works(e)) end(); }, true);
  addEventListener('blur', e => { if (e.target === window) { release(); } }, true);
}
/** A pointer is held down in this window. */
export const handDown = (): boolean => down;
/** The press under way, if any (else a move from a controller). */
export const handGesture = (): number | undefined => lent ?? (live ? gesture : undefined);
/** Run `fn` as part of a press made in another window. */
export function asGesture(id: number | undefined, fn: () => void): void {
  lent = id;
  try { fn(); } finally { lent = undefined; }
}
/** Call `fn` once the pointer lets go (now, if none is held). The same `fn` waits once. */
export function whenLetGo(fn: () => void): void { if (down) waiting.add(fn); else setTimeout(fn, 0); }
