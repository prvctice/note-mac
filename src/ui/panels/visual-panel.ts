/* The Visual panel, which opens from the side as the other menus do: the scenes, and beside them the chosen scene's own choices (its look
   and its subject), docked in the split view (side-panel.ts) on the desktop and the website, and popped out into a window
   of its own on the desktop.

   Its state is the main window's scene shell's (src/ui/scene-shell.ts, the `visual` source): the catalogue, the favorites
   first and then the newest first (scene-catalog.ts PANEL), the scene on screen, its looks and subject and which are
   chosen. Docked, the panel reads that
   source directly; in its own window (src/panel-app.ts) the same view reads it over the panel bridge (panel-bridge.ts,
   'visual': src/app.ts serves it), and a choice made there is run by the main window's shell, so the scene beside or
   behind it changes at once and both windows show the same thing.

   As built (no visuals sent first: "just build it"), in the kit's list language, as Sound is:
     - the list: one kit row per scene, its name; the scene on screen is the lit row (its lamp and name in the ink). A
       row chosen switches the scene at once (a film recording asks first, as the tray did). The list takes the room
       first, always: its column runs the body's height and scrolls in itself with its cue when it cannot show whole
       (data-want); narrow (under TWO_FROM inside), the list stands whole over the choices and the body scrolls.
     - favorites: a star at a row's end (and its right-click Menu) moves the visual to the end of Favorites, a folder over
       System, as Sound's folders are (list-folder.ts); off, it goes back to its place in System. With no favorites the
       list is plain, without folders; a folder with nothing in it does not show. The star fills, dot by dot, and then
       its row travels to its new place as the others make room (list-glide.ts); the list never scrolls for a press, and
       the row that ends up under a still pointer waits for it to move.
     - beside it, past a hairline, the chosen scene's name over its choices: Look (a selector) and its subject (a
       selector under the subject's own label: Floating, Dancers, Shape, Centre). Signal and Shimmer also offer video sources.
       Every visual's choices are laid out the same way: two keys a row, all of one size.
       A scene without choices shows its picture alone; only assistive tech is told it has nothing to choose.
     - the display: `visual` the scene's name, `look`, and the subject; while a row or key is touched it names it. Where
       the room is left over once the list shows whole (its own window), the display grows a picture of the scene's
       poster in lamps of the deal's visual ink.
   No words describe a scene.

   Hooks the tests read: the view is .vis-view (data-layout two | stack); each row's button carries data-scene-id and
   aria-pressed, its star is .vis-star (aria-pressed); a folder is .sound-folder-group with data-folder favorites or
   system; the selectors are .vis-look and .vis-subject (kit selectors: role radio, aria-checked). */
import type {SidePanel, PanelContext} from '../side-panel.js';
import type {CameraState} from '../../input/shimmer-camera.js';
import {desktopVideoFolders} from '../../desktop/capabilities.js';
import {followFolderClip, videoFiles, videoLibrary, FOLDER_CHANNEL} from '../../input/video-folder.js';
import {liveCredit, ROADS, shuffleCredit} from '../../input/shimmer-roads.js';
import {h, key, iconKey, row, selector, picker, latch, section, labelled, scroller, reports, contextMenu, SCREEN_PITCH} from '../kit.js';
import type {DisplayPart, MenuItem} from '../kit.js';
import {listFolder} from '../list-folder.js';
import {atRest, listGlide} from '../list-glide.js';
import {navigateFamilies} from '../family-menu.js';
import {NoteStorage} from '../../core/storage.js';
import {bridgeClient} from '../panel-bridge.js';
import {paint, paintField, UNLIT} from '../display-motion.js';
import {NoteDeal} from '../note-deal.js';

declare module '../side-panel.js' {
  interface SidePanelIds { visual: true }
}

/** One scene of the catalogue, as the panel shows it. */
export interface VisualScene { readonly id: string; readonly name: string; readonly poster: string }
/** The scene shell's state for the panel (plain JSON: it crosses the panel bridge). */
export interface VisualState {
  /** Every scene as the list shows them: the favorites, then the rest. */
  readonly scenes: readonly VisualScene[];
  /** The favorites' ids, in the order they were added. */
  readonly favorites: readonly string[];
  /** The scene on screen. */
  readonly scene: string;
  readonly lookLabel?: string;
  readonly looks: readonly {readonly id: string; readonly name: string}[];
  /** The chosen look (null: the scene's values match none of them, or it has none). */
  readonly look: string | null;
  readonly subject: {readonly label: string; readonly options: readonly {readonly value: string; readonly label: string}[]} | null;
  readonly subjectValue: string | null;
  readonly camera?: CameraState;
}
/** Where the panel reads and sends: the scene shell in the main window, the bridge in a window of its own. */
export interface VisualSource {
  state(): VisualState | null;
  subscribe(fn: () => void): () => void;
  /** Switch to a scene. */
  choose(id: string): void;
  /** Make a scene a favorite, or not. */
  favorite(id: string, on: boolean): void;
  look(id: string): void;
  subject(value: string): void;
  camera(device: string | null): void;
  folder(files?: File[]): void;
  stepFolder(direction: number): void;
  road(id: string): void;
  shuffleCameras(on: boolean): void;
  mirror(on: boolean): void;
}

function clipClock(seconds: number): string {
  const whole = Math.floor(seconds), minutes = Math.floor(whole / 60);
  const two = (n: number) => String(n).padStart(2, '0');
  return (minutes < 60 ? minutes : Math.floor(minutes / 60) + ':' + two(minutes % 60)) + ':' + two(whole % 60);
}

/** The main window's source over the panel bridge (a popped-out Visual panel's window). */
export function remoteVisual(): VisualSource {
  const b = bridgeClient<VisualState>('visual');
  return {
    state: () => b.state(),
    subscribe(fn) { return b.subscribe(() => fn()); },
    choose(id) { b.ask('choose', id); },
    favorite(id, on) { b.ask('favorite', id, on); },
    look(id) { b.ask('look', id); },
    subject(value) { b.ask('subject', value); },
    camera(device) { b.ask('camera', device); },
    folder(files) {
      if (!files) { b.ask('folder'); return; }
      const channel = new BroadcastChannel(FOLDER_CHANNEL);
      try { channel.postMessage({scene: b.state()?.scene, files: videoFiles(files)}); }
      finally { channel.close(); }
    },
    stepFolder(direction) { b.ask('stepFolder', direction); },
    road(id) { b.ask('road', id); },
    shuffleCameras(on) { b.ask('shuffleCameras', on); },
    mirror(on) { b.ask('mirror', on); },
  };
}

// ===== The scene's picture: its poster on a screen in lamps of the deal's visual ink (the scenes' posters, said in
// the faceplate's language: the machine shows what the scene looks like). Each lamp's light is the poster's brightness
// there, cover-fitted to the screen; the unlit grid under it as on every screen. It shows the scene under the pointer or
// focus in the list (a look before choosing), else the one on screen. Read once per poster and size; painted only when
// either changes, never per frame.
const posters = new Map<string, HTMLImageElement>();
function posterImage(src: string, loaded: () => void): HTMLImageElement | null {
  let img = posters.get(src);
  if (!img) { img = new Image(); img.decoding = 'async'; img.src = src; posters.set(src, img); }
  if (img.complete && img.naturalWidth) return img;
  img.addEventListener('load', loaded, {once: true});
  return null;
}
/** The poster's light per lamp (cols × rows), row by row: 0 (dark) to 1. */
function posterLight(img: HTMLImageElement, cols: number, rows: number): Float32Array | null {
  const c = document.createElement('canvas'); c.width = cols; c.height = rows;
  const x = c.getContext('2d', {willReadFrequently: true}); if (!x) return null;
  const s = Math.max(cols / img.naturalWidth, rows / img.naturalHeight), w = img.naturalWidth * s, hh = img.naturalHeight * s;
  x.drawImage(img, (cols - w) / 2, (rows - hh) / 2, w, hh);
  let data: Uint8ClampedArray;
  try { data = x.getImageData(0, 0, cols, rows).data; } catch (_) { return null; }
  const out = new Float32Array(cols * rows);
  for (let i = 0; i < out.length; i++) out[i] = (0.2126 * data[i * 4] + 0.7152 * data[i * 4 + 1] + 0.0722 * data[i * 4 + 2]) / 255;
  // Its own range (the 4th to the 98th percentile) spread over the lamps' light, so a dim poster still shows its shapes;
  // a pale one (Ink's paper) is read the other way round, its drawing lit on the dark screen, never a solid block.
  const sorted = Float32Array.from(out).sort(), lo = sorted[Math.floor(sorted.length * .04)], hi = sorted[Math.floor(sorted.length * .98)];
  const mean = out.reduce((a, v) => a + v, 0) / out.length, pale = mean > .55, span = Math.max(.08, hi - lo);
  for (let i = 0; i < out.length; i++) { const v = Math.min(1, Math.max(0, (out[i] - lo) / span)); out[i] = pale ? 1 - v : v; }
  return out;
}
/** The screen: a #141414 window the column's width, the poster in lamps (4 px: two of the screen's dots). */
function posterScreen(): {el: HTMLElement; show(src: string): void; resize(): void; readonly shown: string} {
  const el = h('div', 'kit-screen vis-screen'); el.dataset.kit = 'screen'; el.setAttribute('aria-hidden', 'true');
  const c = document.createElement('canvas') as HTMLCanvasElement & {kitRepaint?: () => void}; c.className = 'kit-mx'; el.append(c);
  let src = '', drawn = '', asked = 0;
  const print = () => {
    asked = 0;
    const W = el.clientWidth, H = el.clientHeight; if (!W || !H || !src) return;
    const d = Math.max(1, Math.round(globalThis.devicePixelRatio || 1)), P = SCREEN_PITCH * d;
    const cols = Math.floor(W / SCREEN_PITCH), rows = Math.floor(H / SCREEN_PITCH), m = 6;
    const lc = Math.floor((cols - 2 * m) / 2), lr = Math.floor((rows - 2 * m) / 2);
    if (lc < 8 || lr < 6) return;
    const img = posterImage(src, () => { drawn = ''; ask(); }); if (!img) return;
    const key = [src, W, H, d, getComputedStyle(el).getPropertyValue('--deal-visual')].join(' ');
    if (key === drawn) return;
    const light = posterLight(img, lc, lr); if (!light) return;
    if (c.width !== W * d || c.height !== H * d) { c.width = W * d; c.height = H * d; }
    c.style.width = W + 'px'; c.style.height = H + 'px';
    const ctx = c.getContext('2d'); if (!ctx) return;
    ctx.clearRect(0, 0, c.width, c.height);
    const ox = Math.round((W - cols * SCREEN_PITCH) / 2) * d, oy = Math.round((H - rows * SCREEN_PITCH) / 2) * d;
    // Lamps lit where the poster has light (the darkest stay unlit), brighter where it is brighter.
    const cells: number[] = [], alpha: number[] = [], lit: number[] = [];
    for (let r = 0; r < lr; r++) for (let k = 0; k < lc; k++) {
      const y = light[r * lc + k]; if (y < .16) continue;
      cells.push(k, r); alpha.push(Math.min(.92, .1 + Math.pow((y - .16) / .84, 1.3) * .85));
      const cc = m + 2 * k, rr = m + 2 * r; lit.push(cc, rr, cc + 1, rr, cc, rr + 1, cc + 1, rr + 1);
    }
    paintField(ctx, cols, rows, lit, NoteDeal.INK.white, UNLIT, ox, oy, P);
    const ink = getComputedStyle(el).getPropertyValue('--deal-visual').trim() || NoteDeal.INK.white;
    paint(ctx, [{dots: cells, ink, alpha, quiet: false}], ox + m * P, oy + m * P, 2 * P, 1);
    drawn = key; el.dataset.poster = src.replace(/^.*\//, '').replace(/\?.*$/, '');
  };
  const ask = () => { if (!asked) asked = requestAnimationFrame(print); };
  // A deal or pixel-ratio change reprints every dot grid (kit.ts repaintAll).
  c.kitRepaint = () => { drawn = ''; ask(); };
  if (typeof ResizeObserver === 'function') new ResizeObserver(ask).observe(el);
  return {el, get shown() { return src; }, show(next) { if (next === src) return; src = next; ask(); }, resize: ask};
}

/** The layout's measures (px): the list's column (its least in a smaller panel), the width from which the list and the
    choices stand side by side. */
const LIST_W = 208, LIST_LEAST = 160, TWO_FROM = 440, SCREEN_LEAST = 96;

export interface VisualView {
  readonly el: HTMLElement;
  rest(): DisplayPart[];
  onChange(fn: () => void): () => void;
  /** Lay out the columns for the room there is. */
  fit(): void;
  /** Bring the lit row into the list's view. */
  reveal(): void;
  /** Stop following the source. */
  dispose(): void;
}

/** Build the view over a source (each mount builds its own: the panel is cheap and the source is the owner). */
export function buildVisualView(source: VisualSource): VisualView {
  const listeners = new Set<() => void>(), changed = () => { for (const fn of [...listeners]) fn(); };
  let state = source.state();

  // ===== The list: a row per scene, in a column of its own that scrolls inside itself.
  const box = scroller({lines: '.vis-list :is(.kit-row, .sound-folder-head)'});
  const listSection = section('Visuals', box.el); listSection.classList.add('vis-list-col');
  const list = h('div', 'kit-list vis-list'); list.setAttribute('role', 'list'); list.setAttribute('aria-label', 'Visuals'); list.dataset.kit = 'list';
  list.addEventListener('keydown', e => { navigateFamilies(list, e); });
  box.body.append(list);
  // Each scene's row is made once and kept: a star pressed moves it.
  const rows = new Map<string, {el: HTMLElement; sync(): void}>();
  function rowFor(scene: VisualScene): HTMLElement {
    const made = rows.get(scene.id); if (made) return made.el;
    const favorite = () => !!state?.favorites.includes(scene.id), press = () => { source.favorite(scene.id, !favorite()); };
    // The star: its outline, and filled and lit once the visual is a favorite.
    const star = iconKey('star', 'Favorite ' + scene.name, {compact: true, filled: 'starOn', run: press}); star.classList.add('vis-star');
    reports(star, () => ({label: 'favorite', value: scene.name}));
    const r = row({name: scene.name, lit: () => state?.scene === scene.id, choose: () => { source.choose(scene.id); }, keys: [star]});
    const main = r.el.querySelector<HTMLButtonElement>('button.main')!;
    main.dataset.sceneId = scene.id; main.setAttribute('aria-label', scene.name);
    // Touched, a row reads as the Display's part does: "visual" over the scene's name (after the row's own report).
    reports(main, () => ({label: 'visual', value: scene.name}));
    r.el.classList.add('vis-row'); r.el.dataset.sceneId = scene.id;
    contextMenu(r.el, () => [{label: favorite() ? 'Remove from Favorites' : 'Add to Favorites', run: press}], {label: 'Options for ' + scene.name});
    rows.set(scene.id, {el: r.el, sync() { r.sync(); star.classList.toggle('lit', favorite()); star.setAttribute('aria-pressed', String(favorite())); }});
    return r.el;
  }
  // The folders. Which are closed is kept (note.visual-folders.v1) for as long as there are folders.
  const closed = new Set(NoteStorage.read('visualFolders'));
  const folderOf = (id: string, name: string) => ({id, ...listFolder({id, name, toggle() {
    if (!closed.delete(id)) closed.add(id);
    NoteStorage.write('visualFolders', [...closed]);
    syncFolders(); scheduleFit();
  }})});
  const favorites = folderOf('favorites', 'Favorites'), system = folderOf('system', 'System');
  function syncFolders(): void {
    for (const f of [favorites, system]) {
      f.open(!closed.has(f.id));
      // Closed over the scene on screen, a folder lights its lamp.
      f.head.classList.toggle('holds', closed.has(f.id) && !!f.body.querySelector('.vis-row.lit'));
    }
  }
  /** Put `kids` in `parent` in this order, moving only what is out of place (a moved row loses focus and hover). */
  function seat(parent: HTMLElement, kids: HTMLElement[]): void {
    for (const kid of [...parent.children]) if (!kids.includes(kid as HTMLElement)) kid.remove();
    kids.forEach((kid, i) => { if (parent.children[i] !== kid) parent.insertBefore(kid, parent.children[i] ?? null); });
  }
  let seated = '', loved: readonly string[] = [];
  /** The line to bring into view once the list is laid out: the one focus moved with. */
  let moved: HTMLElement | null = null;
  // A favorite made or undone, here, from the Menu, by the keyboard or in the other window, moves its row as one
  // movement with the rest (list-glide.ts).
  const glide = listGlide({list, lines: '.vis-row, .sound-folder-head', heads: '.sound-folder-head', view: () => el.classList.contains('two') ? box.body : el.closest<HTMLElement>('.kit-shell > .body > *') ?? box.body});
  function drawRows(): void {
    const scenes = state?.scenes ?? [], now = state?.favorites ?? [], order = now.length + ' ' + scenes.map(s => s.id).join(' ');
    if (order !== seated) {
      const led = seated ? [...rows].filter(([id]) => now.includes(id) !== loved.includes(id)).map(([, r]) => r.el) : [];
      seated = order; loved = now;
      if (led.length) { glide.change(() => { seatRows(scenes, now.length); settle(); }, led); hush(); }
      else seatRows(scenes, now.length);
    }
    for (const r of rows.values()) r.sync();
    syncFolders();
  }
  function seatRows(scenes: readonly VisualScene[], n: number): void {
    const had = document.activeElement as HTMLElement | null, keyed = !!had && list.contains(had) && had.matches(':focus-visible');
    const all = scenes.map(rowFor);
    // (A header on its way out keeps its last count.)
    seat(favorites.body, all.slice(0, n)); if (n) favorites.count(n);
    if (n) { seat(system.body, all.slice(n)); if (n < all.length) system.count(all.length - n); }
    seat(list, !n ? all : n < all.length ? [favorites.el, system.el] : [favorites.el]);
    if (state && !n && closed.size) { closed.clear(); NoteStorage.write('visualFolders', []); }
    syncFolders();
    // Focus from the keyboard goes with its row, or to the header of the closed folder the row went into. (From a
    // press it is let go, so the computer keys play.)
    if (keyed && document.activeElement !== had) {
      moved = had.closest<HTMLElement>('.vis-row, .sound-folder-head');
      if (!moved?.getClientRects().length) moved = had.closest('.sound-folder-group')?.querySelector<HTMLElement>('.sound-folder-head') ?? null;
      // The row first: its star may only be focused while it shows, as it does with focus in the row.
      moved?.querySelector('button')?.focus({preventScroll: true});
      if (moved?.contains(had)) had.focus({preventScroll: true});
    }
  }
  // Another row is under the pointer now, and it is not the one that was pointed at: until the pointer moves the list
  // neither lights nor takes a press (a double click's second).
  let pressed: {x: number; y: number} | null = null, unhush: (() => void) | null = null;
  list.addEventListener('click', e => { if (e.detail && (e.target as Element).closest('.vis-star')) pressed = {x: e.clientX, y: e.clientY}; }, true);
  // (The display goes on naming the star that was pressed until then.)
  list.addEventListener('kit-release', e => { if (unhush) e.stopPropagation(); });
  function hush(): void {
    unhush?.();
    const from = pressed; pressed = null;
    list.classList.add('hushed');
    // From a press, past what a hand moves within a double click; else any move (the browser sends still ones too).
    const look = (e: PointerEvent | WheelEvent) => {
      if (e.type === 'wheel' || (from ? Math.hypot(e.clientX - from.x, e.clientY - from.y) > 4 : e.movementX || e.movementY || (e as PointerEvent).pointerType === 'touch')) unhush?.();
    };
    const on = ['pointermove', 'pointerdown', 'wheel'] as const;
    for (const type of on) window.addEventListener(type, look, {capture: true, passive: true});
    // (Fingers alone, no pointer rests on a row: only while the rows move.)
    const wait = matchMedia('(hover: none)').matches ? setTimeout(() => unhush?.(), 400) : 0;
    unhush = () => { unhush = null; clearTimeout(wait); list.dispatchEvent(new CustomEvent('kit-release', {bubbles: true})); list.classList.remove('hushed'); for (const type of on) window.removeEventListener(type, look, {capture: true}); };
  }

  // ===== The choices: the chosen scene's name over its Look and its subject, then its picture on a screen.
  // Side by side they are a column of their own that scrolls in itself where the body is too short for them (one scroller
  // per column: the body itself never scrolls then); stacked, they stand whole under the list.
  const screen = posterScreen(), choices = h('div', 'vis-choices');
  const ownBox = scroller({lines: '.kit-sel, .kit-ctl > .lab, .vis-none'});
  ownBox.body.append(choices, screen.el);
  const own = section('', ownBox.el); own.classList.add('vis-own-col');
  const ownTitle = own.querySelector('.sh') as HTMLElement;
  // The picture is the scene under the pointer or focus in the list, else the one on screen.
  let pointed: string | null = null;
  const posterOf = (id: string | null) => {
    return state?.scenes.find(x => x.id === id)?.poster || '';
  };
  const showPoster = () => { screen.show(posterOf(pointed) || posterOf(state?.scene ?? null)); };
  const rowOf = (t: EventTarget | null | undefined) => (t as Element | null)?.closest?.<HTMLElement>('.vis-row')?.dataset.sceneId ?? null;
  const point = (id: string | null) => { if (id !== pointed) { pointed = id; showPoster(); } };
  // The pointer first, then focus: leaving the list with the pointer gives the picture back to the focused row, if any.
  box.body.addEventListener('pointerover', e => { if (!unhush) point(rowOf(e.target)); });
  box.body.addEventListener('pointerleave', () => point(box.body.contains(document.activeElement) ? rowOf(document.activeElement) : null));
  box.body.addEventListener('focusin', e => { if (!box.body.matches(':hover')) point(rowOf(e.target)); });
  box.body.addEventListener('focusout', e => { if (!box.body.matches(':hover')) point(rowOf(e.relatedTarget)); });
  let drawnChoices = '', look: ReturnType<typeof selector<string>> | null = null, subject: ReturnType<typeof selector<string>> | null = null;
  // A source belongs to this performance. Keep the same controls focused through a permission
  // prompt, a device change or an update from the other window.
  const sources = [{value: 'clips', label: 'Clips'}, {value: 'camera', label: 'Camera'}];
  const folder = desktopVideoFolders ? folderControls() : null;
  if (folder) sources.push({value: 'folder', label: 'Folder'});
  const hls = document.createElement('video').canPlayType('application/vnd.apple.mpegurl');
  const locations = ROADS.filter(r => 'mjpeg' in r || hls);
  // A website whose host blocks the camera providers leaves Live out (build-release.mjs --play --no-live-cameras).
  if (document.querySelector<HTMLMetaElement>('meta[name="note-live-cameras"]')?.content !== 'off') sources.push({value: 'live', label: 'Live'});
  function folderControls() {
    // The chooser must be opened by the click in this window, including when
    // popped out. Cancelling it leaves the previous source playing.
    const files = h('input', 'vis-files');
    files.type = 'file';
    files.multiple = true;
    files.webkitdirectory = true;
    const formats = ['MP4', 'MOV', 'M4V', 'WebM'];
    files.accept = ['video/*', ...formats.map(f => '.' + f.toLowerCase())].join(',');
    const folderInfo = h('span', 'lab vis-folder-info', h('span', null, formats.join(', ')), ' ',
      h('span', null, 'No file size limit per clip'));
    folderInfo.id = 'vis-folder-info';
    files.hidden = true;
    let pickingFor = '';
    function chooseFolder() {
      pickingFor = state?.scene ?? '';
      files.value = '';
      files.click();
    }
    files.addEventListener('change', () => {
      if (!files.files || pickingFor !== state?.scene) return;
      const selection = Array.from(files.files);
      files.value = '';
      try { source.folder(selection); }
      catch {
        status.textContent = 'Dock Visual and choose the folder there.';
        status.hidden = false;
      }
    });
    const folderTitle = h('span', 'vis-folder-title');
    const folderCount = h('span', 'vis-folder-count');
    const elapsed = h('span', 'vis-folder-elapsed'), length = h('span', 'vis-folder-duration');
    const seek = h('input', 'vis-folder-seek');
    seek.type = 'range';
    seek.min = '0';
    seek.step = '0.1';
    seek.setAttribute('aria-label', 'Clip position');
    seek.disabled = true;
    const timeline = h('div', 'vis-folder-timeline', seek, h('div', 'vis-folder-times', elapsed, length));
    let clipId = 0, dragging = 0;
    let clock: ReturnType<typeof followFolderClip> = null;
    function draw(seconds: number, duration: number) {
      seek.style.setProperty('--played', (duration ? 100 * seconds / duration : 0) + '%');
      const at = duration ? clipClock(seconds) : '–:––', total = duration ? clipClock(duration) : '–:––';
      if (elapsed.textContent !== at || length.textContent !== total) {
        elapsed.textContent = at;
        length.textContent = total;
        seek.setAttribute('aria-valuetext', at + ' of ' + total);
      }
    }
    function follow(id: number) {
      if (id === clipId) return;
      clock?.close();
      clipId = id;
      seek.disabled = true;
      seek.value = '0';
      draw(0, 0);
      clock = id ? followFolderClip(id, ({seconds, duration}) => {
        if (id !== clipId || dragging === id) return;
        seek.disabled = !duration;
        if (seek.max !== String(duration)) seek.max = String(duration);
        seek.valueAsNumber = seconds;
        draw(seconds, duration);
      }) : null;
    }
    // Ignore playback ticks during a drag and keep a gesture on its original clip.
    // Release pointer focus so the computer keys can play notes again.
    function release() {
      if (!dragging) return;
      dragging = 0;
      seek.blur();
      window.removeEventListener('pointerup', release);
      window.removeEventListener('pointercancel', release);
      window.removeEventListener('blur', release);
    }
    seek.addEventListener('pointerdown', e => {
      if (e.button !== 0 || !clipId) return;
      dragging = clipId;
      window.addEventListener('pointerup', release);
      window.addEventListener('pointercancel', release);
      window.addEventListener('blur', release);
    });
    seek.addEventListener('input', () => {
      if (dragging && dragging !== clipId) return;
      draw(seek.valueAsNumber, Number(seek.max));
      clock?.seek(seek.valueAsNumber);
    });
    const previous = key('Previous', {compact: true, title: 'Previous video', run: () => source.stepFolder(-1)});
    const forward = key('Next', {compact: true, title: 'Next video', run: () => source.stepFolder(1)});
    forward.classList.add('vis-folder-next');
    const change = key('Change folder…', {compact: true, run: chooseFolder});
    change.classList.add('vis-folder-change');
    change.setAttribute('aria-describedby', folderInfo.id);
    const folderRow = h('div', 'vis-folder', h('div', 'vis-folder-now', folderTitle, folderCount), timeline,
      h('div', 'vis-folder-controls', previous, forward, change));
    function sync(c: CameraState) {
      folderRow.hidden = !c.folder;
      follow(c.folder?.clipId ?? 0);
      if (c.folder) {
        const {position, count} = c.folder;
        const title = videoLibrary.files[position - 1]?.name;
        folderTitle.textContent = title || 'Folder';
        folderTitle.title = title || '';
        folderCount.textContent = position + ' of ' + count;
        previous.disabled = forward.disabled = count <= 1;
      }
    }
    return {files, folderInfo, folderRow, chooseFolder, sync, dispose() { release(); follow(0); }};
  }
  const roadName = () => ROADS.find(r => r.value === state?.camera?.road)?.label;
  const selectedSource = () => {
    const c = state?.camera;
    if (c?.folder) return 'folder';
    if (!c || c.phase === 'off') return 'clips';
    return c.road !== null ? 'live' : 'camera';
  };
  const sourceKeys = selector<string>({label: 'Source', options: sources, pairs: true, value: selectedSource,
    disabled: () => !state?.camera?.available,
    choose: v => {
      if (v === 'folder') {
        if (selectedSource() !== 'folder' && state?.camera?.hasFolder) source.folder();
        else folder?.chooseFolder();
        return;
      }
      if (v === selectedSource()) return;
      if (v === 'clips') source.camera(null);
      else if (v === 'live') source.road(ROADS[0].value);
      else source.camera('');
    }});
  sourceKeys.el.classList.add('vis-source');
  const roads = picker<string>({label: 'Location', options: locations, screen: false,
    value: () => state?.camera?.road ?? '', choose: id => source.road(id),
    items() {
      const items: MenuItem[] = [];
      let last = '';
      for (const r of locations) {
        const group = 'city' in r ? r.city : 'Norway';
        if (group !== last) items.push({title: group});
        last = group;
        items.push({label: 'street' in r ? r.street : r.label, checked: state?.camera?.road === r.value,
          run: () => source.road(r.value)});
      }
      return items;
    }});
  roads.el.classList.add('vis-roads');
  const roadRow = labelled('Location', roads.el);
  const shuffle = latch('Shuffle', {ink: 'visual', on: () => !!state?.camera?.shuffling,
    set: on => source.shuffleCameras(on)});
  shuffle.el.classList.add('vis-shuffle');
  shuffle.el.title = 'Switch cameras every 30 seconds. Choose a location to stop shuffling.';
  const creditLabel = h('span', 'vis-camera-status');
  let creditValue = '';
  const creditText = h('textarea', 'help-report');
  creditText.readOnly = true;
  creditText.setAttribute('aria-label', 'Video credit');
  creditText.rows = 5;
  creditText.hidden = true;
  const receipt = h('span', 'vis-camera-status');
  receipt.setAttribute('role', 'status');
  const copy = key('Copy credit', {compact: true, async run() {
    const value = creditValue;
    if (!value) return;
    try {
      await navigator.clipboard.writeText(value);
      if (value === creditValue) receipt.textContent = 'Copied';
    } catch {
      if (value !== creditValue) return;
      creditText.value = value;
      creditText.hidden = false;
      creditText.focus();
      creditText.select();
      receipt.textContent = 'Select and copy below.';
    }
  }});
  const credit = h('div', 'vis-road-credit', creditLabel, copy, receipt, creditText);
  credit.hidden = true;
  const device = picker<string>({label: 'Camera', screen: false, options: [], value: () => state?.camera?.device ?? '',
    disabled: () => state?.camera?.phase === 'opening', choose: v => source.camera(v)});
  device.el.classList.add('vis-camera');
  const cameraRow = labelled('Camera', device.el);
  const mirror = latch('Mirror', {ink: 'visual', on: () => !!state?.camera?.mirror, set: v => source.mirror(v)});
  mirror.el.classList.add('vis-mirror');
  const status = h('p', 'vis-camera-status');
  status.setAttribute('role', 'status');
  const lookLabel = () => state?.lookLabel ?? 'Look';
  function drawChoices(): void {
    if (!state) { choices.replaceChildren(); return; }
    const name = state.scenes.find(s => s.id === state!.scene)?.name || '';
    const key = [state.scene, state.looks.map(l => l.id + ':' + l.name).join(','), state.subject ? state.subject.label + ':' + state.subject.options.map(o => o.value + '=' + o.label).join(',') : ''].join('|');
    ownTitle.textContent = name;
    if (key !== drawnChoices) {
      drawnChoices = key;
      look = state.looks.length ? selector<string>({label: lookLabel(), options: state.looks.map(l => ({value: l.id, label: l.name})), pairs: true,
        value: () => state?.look ?? '', choose: v => { source.look(v); }}) : null;
      subject = state.subject ? selector<string>({label: state.subject.label, options: state.subject.options.map(o => ({value: o.value, label: o.label})), pairs: true,
        value: () => state?.subjectValue ?? '', choose: v => { source.subject(v); }}) : null;
      const parts: HTMLElement[] = [];
      if (look) { look.el.classList.add('vis-look'); parts.push(labelled(lookLabel(), look.el)); }
      if (subject && state.subject) { subject.el.classList.add('vis-subject'); parts.push(labelled(state.subject.label, subject.el)); }
      if (state.camera) {
        const sourceControl = labelled('Source', sourceKeys.el);
        parts.push(sourceControl);
        if (folder) {
          const folderKey = sourceKeys.el.querySelectorAll('button')[sources.findIndex(o => o.value === 'folder')];
          folderKey.setAttribute('aria-describedby', folder.folderInfo.id);
          sourceControl.append(folder.folderInfo);
          parts.push(folder.files, folder.folderRow);
        }
        parts.push(cameraRow, mirror.el, roadRow, shuffle.el, status, credit);
      }
      // A visual with no choices shows its picture alone.
      if (!parts.length) parts.push(h('p', 'vis-none kit-sr', name + ' has nothing to choose.'));
      choices.replaceChildren(...parts);
    }
    look?.sync(); subject?.sync();
    const live = state.camera?.shuffling ? shuffleCredit() : liveCredit(state.camera?.playingRoad ?? state.camera?.road ?? '');
    const value = live?.text ?? '';
    if (value !== creditValue) {
      creditValue = value;
      credit.hidden = !value;
      creditLabel.textContent = live?.label ?? '';
      receipt.textContent = '';
      creditText.hidden = true;
    }
    if (state.camera) {
      const c = state.camera;
      sourceKeys.sync();
      device.setOptions(c.device ? c.devices : [{value: '', label: 'Choose a camera', disabled: true}, ...c.devices]);
      folder?.sync(c);
      cameraRow.hidden = !!c.folder || c.road !== null || (!c.device && c.phase !== 'choose');
      roadRow.hidden = shuffle.el.hidden = c.road === null;
      if (!roadRow.hidden) { roads.sync(); shuffle.sync(); }
      mirror.el.hidden = !c.device;
      mirror.sync();
      const skipped = c.folder?.skipped ?? 0;
      status.textContent = c.error || (c.phase === 'opening' ? 'Opening ' + (c.folder ? 'video' : roadName() ?? 'camera') + '…'
        : skipped ? 'Skipped ' + skipped + (skipped === 1 ? ' unreadable video.' : ' unreadable videos.') : '');
      status.hidden = !status.textContent;
    }
  }

  const cols = h('div', 'vis-cols', listSection, h('i', 'col-rule'), own);
  const el = h('div', 'pg vis-view', cols);

  // ===== The layout (The list takes the room first, always).
  //   two     the list in its column (scrolling inside it), past a hairline the choices at the column's width.
  //   stack   a narrow panel (under TWO_FROM inside): the list whole, then the choices; the body is the one scroller.
  // The page says the height its list needs whole (data-want) so the shell gives it that before the display's picture,
  // and its tall height (data-tall: the list whole with its label, or the choices if taller) so it knows when it is short.
  let laidOut = '';
  function fit(follow = true): void {
    if (!el.isConnected || !el.clientWidth) return;
    const cs = getComputedStyle(el), W = el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
    const two = W >= TWO_FROM, shortShell = !!el.closest('.kit-shell.short');
    const listW = !two ? 0 : W >= 600 ? LIST_W : Math.max(LIST_LEAST, Math.min(LIST_W, Math.round(W * .36)));
    const lcs = getComputedStyle(box.body), need = list.offsetHeight + parseFloat(lcs.paddingTop) + parseFloat(lcs.paddingBottom);
    // The list's own need, side by side: the page's height with every row in view (measured on the column's box, not its
    // view: the view is trimmed to a whole row while it scrolls).
    const want = two && box.el.clientHeight && need ? Math.ceil(el.clientHeight - box.el.clientHeight + need) : 0;
    // The list's height with rows and folder headers this high and its folders this far apart (styles/panels.css), 2
    // between its lines. Every row counts, in a closed folder too, so closing one leaves the other's rows as they are.
    const n = state?.scenes.length ?? 0, stars = state?.favorites.length ?? 0, heads = !stars ? 0 : stars < n ? 2 : 1;
    const listH = (rowH: number, headH: number, apart: number) => n * rowH + heads * headH + Math.max(0, n + heads - 1) * 2 + (heads > 1 ? apart : 0);
    // Tall: the page's top padding (20, and 4 of air), the list's label (16 + 8 + its rule + 16) and the whole list at its
    // tall rows (its column runs through the foot padding), or the choices' column if that is taller.
    const tall = two ? Math.max(24 + 41 + listH(40, 36, 12), 24 + 41 + choices.offsetHeight + 24) : 0;
    const key = [two, listW, want, tall, shortShell].join(' ');
    if (key !== laidOut) {
      laidOut = key;
      el.dataset.layout = two ? 'two' : 'stack'; el.classList.toggle('two', two);
      el.style.setProperty('--vis-list-w', listW + 'px');
      if (tall) el.dataset.tall = String(tall); else delete el.dataset.tall;
      if (want) el.dataset.want = String(want); else delete el.dataset.want;
    }
    // The screen takes what the column leaves under the choices, at most 1.6 times as wide as tall and never less than
    // SCREEN_LEAST (else it steps out); stacked, the column's width at 16:10.
    const cw = choices.clientWidth;
    // Side by side: under the choices (16 between), down to the column's foot.
    const sh = two ? Math.min(ownBox.el.clientHeight - choices.offsetHeight - 16, Math.round(cw / 1.6)) : Math.round(cw / 1.6);
    const showScreen = sh >= SCREEN_LEAST && cw >= 160;
    screen.el.hidden = !showScreen;
    if (showScreen && screen.el.style.height !== sh + 'px') screen.el.style.height = Math.floor(sh) + 'px';
    // Short with room to spare: the list's rows grow back toward their tall 40 to fill their
    // column before anything else, and stop there; short of room they keep the dense 32 and the list scrolls.
    const rowH = two && shortShell && n ? Math.max(32, Math.min(40, Math.floor((box.el.clientHeight - listH(0, 32, 6)) / n))) : 0;
    const rowWas = el.style.getPropertyValue('--vis-row-h'), rowNow = rowH ? rowH + 'px' : '';
    if (rowWas !== rowNow) { if (rowNow) el.style.setProperty('--vis-row-h', rowNow); else el.style.removeProperty('--vis-row-h'); }
    box.fit(); ownBox.fit();
    // The scene on screen's row comes into view when another is chosen or the list's room changes; a star or a folder
    // pressed leaves the list where it stands.
    const at = [state?.scene, two, box.el.clientHeight].join(' ');
    if (follow && at !== shownAt) keepLitInView();
    shownAt = at;
  }
  /** Lay out everything a moved row changes now, the panel's own room included, so its lines are measured once. */
  function settle(): void {
    fit(false); el.dispatchEvent(new Event('kit-settle', {bubbles: true})); fit(false);
    if (moved) { moved.scrollIntoView({block: 'nearest'}); keepInView(moved); moved = null; }
  }
  let shownAt = '';
  /** The lit row stays in the list's view as the list's room changes or another scene is chosen (MIDI, the other window):
      the list scrolls just enough (its own box only), never against a scroll of the player's since. */
  function keepLitInView(): void { keepInView(list.querySelector<HTMLElement>('.vis-row.lit')); }
  function keepInView(line: HTMLElement | null): void { atRest(box.body, () => { bringIn(line); }); }
  function bringIn(line: HTMLElement | null): void {
    const v = box.body; if (!line?.getClientRects().length || v.scrollHeight <= v.clientHeight + 1) return;
    const at = (e: Element) => e.getBoundingClientRect().top - v.getBoundingClientRect().top + v.scrollTop;
    const lines = [...list.querySelectorAll<HTMLElement>('.vis-row, .sound-folder-head')].filter(e => e.getClientRects().length);
    // A folder's first row brings its header with it.
    const over = lines[lines.indexOf(line) - 1], top = at(over?.matches('.sound-folder-head') ? over : line);
    const bottom = at(line) + line.offsetHeight, view = v.clientHeight;
    // Scrolled by whole lines: the view starts on a line's top, never on a cut one (a focus or a travelling frame may
    // have left it between two).
    const tops = lines.map(at), first = tops[0] ?? 0;
    let to = v.scrollTop;
    if (top < to) to = top; else if (bottom > to + view) to = tops.find(t => t >= bottom - view - 1) ?? top;
    if (to > first + 1) { const whole = [...tops].reverse().find(t => t <= to + 1) ?? first; to = bottom <= whole + view + 1 ? whole : tops.find(t => t > to) ?? to; }
    else to = 0;
    if (Math.abs(v.scrollTop - to) > .5) v.scrollTop = to;
    box.thumbs();
  }
  // Crossing into the stacked layout changes the observed page's own height.
  // Let WebKit deliver the entire resize batch before changing that layout.
  let scheduled = 0;
  function scheduleFit(): void {
    if (!scheduled) scheduled = requestAnimationFrame(() => { scheduled = 0; fit(); });
  }
  const ro = new ResizeObserver(scheduleFit);
  ro.observe(el);
  ro.observe(box.body);
  ro.observe(choices);

  function render(): void {
    state = source.state();
    if (!state?.camera?.folder) folder?.dispose();
    drawRows(); drawChoices(); showPoster(); changed();
    scheduleFit();
  }
  const off = source.subscribe(render);
  render();

  const sceneName = () => state?.scenes.find(s => s.id === state!.scene)?.name || '';
  return {el, fit,
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    reveal() { keepLitInView(); },
    rest() {
      if (!state) return [];
      const lookName = state.looks.find(l => l.id === state!.look)?.name, option = state.subject?.options.find(o => o.value === state!.subjectValue);
      return [{label: 'visual', value: sceneName(), ink: 'visual'},
        ...(state.camera ? [{label: 'source', value: roadName() ?? sources.find(s => s.value === selectedSource())!.label}] : []),
        ...(lookName ? [{label: lookLabel().toLowerCase(), value: lookName}] : []),
        ...(state.subject && option ? [{label: state.subject.label.toLowerCase(), value: option.label}] : [])];
    },
    dispose() { folder?.dispose(); off(); unhush?.(); ro.disconnect(); cancelAnimationFrame(scheduled); listeners.clear(); }};
}

/** The Visual panel over its source (the scene shell's in the main window; remoteVisual() in a window of its own). */
export function visualPanel(_doc: Document, source: VisualSource): SidePanel {
  let ctx: PanelContext | null = null, view: VisualView | null = null, offChange: (() => void) | null = null;
  const show = (): void => {
    if (!ctx || !view) return;
    ctx.display?.rest(view.rest());
  };
  return {
    id: 'visual', title: 'Visual',
    // Opened from a press, focus goes to the scene on screen's row, or the header of the closed folder it is in.
    focusRoot: () => view?.el.querySelector<HTMLElement>('.sound-folder.holds') || view?.el.querySelector<HTMLElement>('.vis-row.lit > button.main') || null,
    mount(root, context) {
      ctx = context || null;
      view = buildVisualView(source);
      root.append(view.el);
      offChange = view.onChange(show);
      const v = view;
      show();
      requestAnimationFrame(() => { v.fit(); v.reveal(); });
    },
    unmount() {
      offChange?.(); offChange = null;
      view?.dispose(); view = null; ctx = null;
    },
  };
}
