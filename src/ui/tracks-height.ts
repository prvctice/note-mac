/* The Tracks band's height, set by the player (docs/ui-pass/DIRECTION.md, The band's height). Tim, 2026-11-12: "We should
   be able to vertically resize the track … section … because of this problem where it gets too tight up top. And then you
   can kind of scroll through the tracks."

   The handle is the band's top edge: a strip across the air between the rail's Display and the band's ruler, in the rail
   (#tracks-resize, transport-ui.css), so it travels with the band and takes no room from the lanes. Drag it up for a
   taller band (the scene, or the scene and a docked panel, give up the room), down for a shorter one (the lanes then
   scroll a whole lane at a time, note-timeline.ts). A double-click goes back to the automatic height (the frame's budget),
   easing over --note-dur-frame as the band does when it opens. Focused, the arrows step it (8 px, ⇧ a lane), Home makes it
   its shortest and End its tallest; never a key while it is not focused (the computer keyboard is the instrument).

   The rule lives in the tokens (instrument-tokens.css): body.tracks-sized and --tracks-user (px) set the band to the
   player's height held, live, between --tracks-least (the ruler, one lane, the Drums lane) and --tracks-most (the row
   above the rail keeps its least). This file only writes --tracks-user and the class, reads the limits back (registered,
   so in px) and keeps the handle's ARIA and its hidden state (no range, a page under 960 wide, the pro sound page). The
   height is kept as px in note.tracks-height.v1 (storage.ts) when a drag ends or a key steps it, and given back on launch;
   the window's limits apply to it each time it is shown, so a smaller window never makes it unusable and a larger one
   gives it back. */
import {NoteStorage} from '../core/storage.js';

export interface TracksHeightLimits {
  /** The shortest the band may be now: the ruler, one lane at --lane-min, the Drums lane (px). */
  least: number;
  /** The tallest: the row above the rail keeps its least, never under the automatic height (px). */
  most: number;
  /** The band's height now (px). */
  now: number;
  /** The automatic height (the frame's budget) now (px). */
  auto: number;
}
export interface TracksHeight {
  /** The handle (in the rail, on the band's top edge). */
  readonly handle: HTMLElement;
  /** The height the player set (px, as kept), or null while the band takes the automatic height. */
  value(): number | null;
  limits(): TracksHeightLimits;
  /** Set the band's height (held to the limits now); `keep` stores it. */
  set(px: number, keep?: boolean): void;
  /** Back to the automatic height (the stored height goes). */
  reset(): void;
}
export interface TracksHeightOptions {
  rail: HTMLElement;
  /** The band (aria-controls). */
  band: HTMLElement;
  /** Lay the lanes and the headers out at once for the band's new height (the timeline's resize and the headers' rows),
      so they stay aligned frame by frame while the edge is dragged. */
  relayout(): void;
}

const STEP = 8, MOVE = 2;

export function createTracksHeight({rail, band, relayout}: TracksHeightOptions): TracksHeight {
  const doc = rail.ownerDocument, win = doc.defaultView!, body = doc.body;
  const handle = doc.createElement('div'); handle.id = 'tracks-resize'; handle.className = 'tracks-resize';
  handle.setAttribute('role', 'separator'); handle.setAttribute('aria-orientation', 'horizontal'); handle.tabIndex = 0;
  handle.setAttribute('aria-controls', band.id); handle.setAttribute('aria-label', 'Tracks height');
  rail.append(handle);
  const wide = win.matchMedia('(min-width: 960px)');
  const px = (name: string): number => parseFloat(win.getComputedStyle(body).getPropertyValue(name)) || 0;
  const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
  let user: number | null = null;
  function limits(): TracksHeightLimits {
    const least = px('--tracks-least');
    return {least, most: Math.max(least, px('--tracks-most')), now: px('--tracks-band-h'), auto: px('--tracks-auto-h')};
  }
  function write(h: number | null): void {
    user = h;
    if (h == null) { body.classList.remove('tracks-sized'); body.style.removeProperty('--tracks-user'); return; }
    body.style.setProperty('--tracks-user', h + 'px');
    body.classList.add('tracks-sized');
  }
  // ===== The handle's state: hidden with no range (or where the rule does not apply), its ARIA from the limits. Read on the
  // next frame after anything that moves them: the window, the band's own size, body's classes (a panel docked, the Drums
  // lane, the band opened).
  let queued = 0;
  function sync(): void {
    queued = 0;
    const {least, most, now} = limits();
    const off = !wide.matches || body.classList.contains('sound-open') || most - least < 1;
    if (handle.hidden !== off) handle.hidden = off;
    const values: [string, number][] = [['aria-valuemin', least], ['aria-valuemax', most], ['aria-valuenow', now]];
    for (const [name, v] of values) { const s = String(Math.round(v)); if (handle.getAttribute(name) !== s) handle.setAttribute(name, s); }
  }
  const queue = (): void => { if (!queued) queued = win.requestAnimationFrame(sync); };
  win.addEventListener('resize', queue);
  wide.addEventListener?.('change', queue);
  new win.ResizeObserver(queue).observe(band);
  new win.MutationObserver(queue).observe(body, {attributes: true, attributeFilter: ['class']});

  function set(h: number, keep = false): void {
    const {least, most} = limits();
    const to = Math.round(clamp(h, least, most));
    write(to); relayout();
    if (keep) NoteStorage.write('tracksHeight', String(to));
    queue();
  }
  function reset(): void {
    write(null); NoteStorage.remove('tracksHeight');
    queue();
  }

  // ===== The drag: the pointer on the window (it holds wherever the pointer goes), one layout a frame.
  let drag: {id: number; y: number; h: number; moved: boolean} | null = null, pending: number | null = null, frame = 0;
  const flush = (): void => { frame = 0; if (pending != null) { set(pending); pending = null; } };
  const move = (event: PointerEvent): void => {
    if (!drag || event.pointerId !== drag.id) return;
    const dy = drag.y - event.clientY;
    if (!drag.moved && Math.abs(dy) < MOVE) return;
    drag.moved = true; pending = drag.h + dy;
    if (!frame) frame = win.requestAnimationFrame(flush);
  };
  const end = (event: PointerEvent): void => {
    if (!drag || event.pointerId !== drag.id) return;
    if (frame) { win.cancelAnimationFrame(frame); frame = 0; }
    // Where the pointer was let go (a last move may not have come before it).
    const {moved} = drag, to = event.type === 'pointerup' ? drag.h + drag.y - event.clientY : pending;
    pending = null; drag = null;
    win.removeEventListener('pointermove', move, true); win.removeEventListener('pointerup', end, true); win.removeEventListener('pointercancel', end, true);
    handle.classList.remove('dragging'); body.classList.remove('tracks-resizing');
    try { if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId); } catch { /* already released */ }
    if (moved) set(to ?? limits().now, true);
  };
  handle.addEventListener('pointerdown', event => {
    if (event.button !== 0 || drag || handle.hidden) return;
    drag = {id: event.pointerId, y: event.clientY, h: limits().now, moved: false};
    try { handle.setPointerCapture(event.pointerId); } catch { /* the window listeners hold the drag */ }
    win.addEventListener('pointermove', move, true); win.addEventListener('pointerup', end, true); win.addEventListener('pointercancel', end, true);
    handle.classList.add('dragging'); body.classList.add('tracks-resizing');
    event.preventDefault();
  });
  handle.addEventListener('dblclick', event => { event.preventDefault(); reset(); });
  handle.addEventListener('keydown', event => {
    if (event.metaKey || event.ctrlKey || event.altKey || handle.hidden) return;
    const {least, most, now} = limits(), step = event.shiftKey ? px('--lane-min') + STEP : STEP;
    const k = event.key, to = k === 'ArrowUp' ? now + step : k === 'ArrowDown' ? now - step : k === 'Home' ? least : k === 'End' ? most : null;
    if (to == null) return;
    event.preventDefault(); event.stopPropagation();
    set(to, true);
  });

  // ===== The kept height, given back at once (before the band is first shown: no jump on launch).
  const kept = parseFloat(NoteStorage.read('tracksHeight') || '');
  if (kept > 0) write(Math.round(kept));
  queue();

  return {handle, value: () => user, limits, set, reset};
}
