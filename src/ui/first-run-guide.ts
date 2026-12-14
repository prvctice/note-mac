/* The first-run guide (docs/ui-pass/DIRECTION.md, The guide; approved mocks docs/ui-pass/first-run-mock/ and, its look,
   first-run-mock-2/): a short start that teaches by doing. One small plate from the kit, a solid flat plate of the deal's
   plate ink (kit.ts plateInk: --deal-plate, its type --deal-plate-pair), with the panel display printed straight on it
   (the step, its one sentence and its hint), four step lamps over a printed "First steps" (Done at the finish), and at
   its top right the kit's close key with the skip key (an arrow) under it, floats on the scene's lower edge over the
   control the step is about; that control wears a ring in the plate's ink. Nothing is dimmed, blocked or covered: the
   plate takes no pointer but its keys, the ring and the printed letters take none, and the app stays playable throughout.

   Each step advances on what the user did, heard from the app's own state:
     1 Play a note      a player's note on the note bus (keys, pointer, computer keys, MIDI: NoteDestination.press)
     2 Choose a sound   the Display's sound (session.readout.sound) changing; the ring moves from the rail's sound cell
                        to Sound's instrument list while Sound is docked
     3 Record a loop    the looper's published phase (guide-record.ts): a take capturing (a first take or an overdub),
                        then playing back with more layers than before (a
                        pass kept with the transport stopped, as the desktop engine leaves it, rings play: "Now press
                        play.")
     4 Add drums        the drum machine gaining a step (DrumClient 'machine'); the ring moves from the rail's Drums key to
                        the step grid while Drums is docked
     Finish             where songs live, where to export, that the guide is in Help; Done. On the desktop songs, help,
                        settings and the assistant all live in Home (src/ui/home/home.ts): the finish says so in one part
                        and rings the title strip's Home key (without the strip it names ⇧⌘H instead)
   A step whose control this build lacks (the website has no drums, no Help) is left out; the count and the lamps follow.
   A panel popped out into its own window: the plate stays here without a ring and the step still completes.

   The skip key (the arrow, "Skip this step") moves on to the next step without this one done (the user may not want to
   do it): steps still advance on what was done, the arrow is not a Next key. The close key ends the guide for good, as Done
   does at the finish. It starts by itself once, on a first launch, when the loading cover has lifted (whenShown, below):
   not when it was finished or closed (storage
   'guide', v2: a v1 'done' could be written unseen under the loading cover). Help → "Show the guide again" runs it from step 1
   (src/ui/guide-replay.ts; a Help popped out into its own window asks through the panel bridge). Under ?test it starts only with
   ?guide=1 (the harness pages are first launches too).

   Cheap: placement is measured only when something it depends on moved (a resize, the scene's or the target's size,
   the split's state, the frame's travel ending, the page's fonts and loading cover), once per frame at most, and at once
   when a step is shown; the plate's height follows
   the frame through CSS (--visual-bottom). */
import {NoteStorage} from '../core/storage.js';
import {NoteStore} from '../core/store.js';
import type {NoteBus} from '../core/note-bus.js';
import type {LooperHost} from '../record/looper-host.js';
import type {LooperState} from '../record/note-looper.js';
import type {DrumClient} from '../drums/drum-client.js';
import type {SidePanelHost} from './side-panel.js';
import {serveBridge} from './panel-bridge.js';
import {desktopCapabilities} from '../desktop/capabilities.js';
import {guideIsHere} from './guide-replay.js';
import {recordStep} from './guide-record.js';
import {h, display, key, iconKey, keycap, dealKit, type DisplayPart, type PanelDisplay, type Words} from './kit.js';

type StepId = 'play' | 'sound' | 'record' | 'drums' | 'done';
interface Words4 { value: string; hint: Words }

/** The approved wording (docs/ui-pass/first-run-mock/README.md). */
export const GUIDE_WORDS = {
  play: {value: 'Play a note.', hint: ['keys A–K, a click or a MIDI keyboard', 'A–K, a click or MIDI', 'A–K or a click']},
  playTouch: {value: 'Play a note.', hint: ['touch the keys or the scene', 'touch the keys']},
  sound: {value: 'Choose a sound.', hint: ['press sound, then pick an instrument', 'press sound, pick one']},
  soundOpen: {value: 'Choose a sound.', hint: ['pick an instrument', 'pick one']},
  record: {value: 'Record a loop.', hint: ['⌘R, play a few notes, ⌘R again', '⌘R, play, ⌘R']},
  recording: {value: 'Play, then press ⌘R.', hint: ['it plays back as a loop', 'it loops']},
  kept: {value: 'Now press play.', hint: ['hear it loop', 'it loops']},
  drums: {value: 'Add drums.', hint: ['open Drums and press a few steps', 'press a few steps']},
  drumsOpen: {value: 'Add drums.', hint: ['press a few steps', 'press a step']},
} satisfies Record<string, Words4>;

export interface GuideOptions {
  document: Document;
  window: Window;
  desktop: boolean;
  bus: NoteBus;
  sidePanel: SidePanelHost;
  looperHost: LooperHost | null;
  drums: DrumClient | null;
}
export interface Guide {
  /** Run it from step 1 (Help's key). */
  start(): void;
  /** End it now, remembered as done (the plate's close key). */
  skip(): void;
  /** Show a step now, as if the user had reached it (tests and pictures; the guide never skips a step itself). */
  goTo(step: StepId): void;
  /** The step on show (null: not showing), and its stage ('open': its panel is open; 'recording'). */
  readonly step: StepId | null;
  readonly stage: string;
}


const DONE = 'done';
const stepsOf = (m: DrumClient['machine']): number => {
  let n = 0;
  for (const p of m?.patterns || []) for (const l of p.lanes || []) n += l.steps?.length || 0;
  return n;
};

export function connectGuide(o: GuideOptions): Guide {
  const doc = o.document, win = o.window, side = o.sidePanel;
  const $ = (sel: string) => doc.querySelector<HTMLElement>(sel);
  const visible = (e: Element | null): e is HTMLElement => !!e && (e as HTMLElement).getClientRects().length > 0;
  const touch = () => win.matchMedia?.('(hover: none)').matches;

  let step: StepId | null = null, stage = '', order: StepId[] = [];
  let plate: HTMLElement | null = null, screen: PanelDisplay | null = null, lamps: HTMLElement[] = [], side_: HTMLElement | null = null;
  let ring: HTMLElement | null = null, caps: HTMLElement | null = null, keyEl: HTMLButtonElement | null = null, closeEl: HTMLButtonElement | null = null;
  let nextEl: HTMLButtonElement | null = null, legend: HTMLElement | null = null;
  // What a step started from: the sound named, the layers recorded, the drum steps set; a pass seen recording.
  let soundAt = '', layersAt = 0, sawRecording = false, drumStepsAt = 0, lastLoop: LooperState | null = null;

  // ===== The plate (built once; a step rewrites its display, lamps and key).
  function build(): void {
    plate = dealKit(h('div', 'kit guide-plate')); plate.id = 'guide';
    plate.setAttribute('role', 'group'); plate.setAttribute('aria-label', 'First steps');
    // The display printed straight on the plate, in its type ink (styles/transport-ui.css: the screen's colour).
    screen = display({printed: true}); screen.el.classList.add('guide-screen');
    const lampRow = h('div', 'guide-lamps');
    // Printed on the faceplate under the lamps (a step); the finish has Done there instead.
    legend = h('span', 'guide-legend'); legend.textContent = 'First steps'; legend.setAttribute('aria-hidden', 'true');
    side_ = h('div', 'guide-side', lampRow, legend);
    // The kit's close key (as the Home plate's): ends the guide for good; under it the skip key (a step; not at the
    // finish), a group of two compact icon keys 2 apart. In the page's order after Done, close then skip.
    closeEl = iconKey('close', 'Close the guide', {compact: true, run: skip});
    closeEl.classList.add('guide-close');
    nextEl = iconKey('next', 'Skip this step', {compact: true, run: next});
    nextEl.classList.add('guide-next');
    plate.append(screen.el, side_, h('div', 'guide-keys', closeEl, nextEl));
    lamps = [];
    for (let i = 0; i < 4; i++) { const l = h('span', 'lamp'); lamps.push(l); lampRow.append(l); }
    ring = dealKit(h('div', 'kit guide-ring')); ring.setAttribute('aria-hidden', 'true');
    caps = dealKit(h('div', 'kit guide-caps')); caps.setAttribute('aria-hidden', 'true');
    doc.body.append(plate, ring, caps);
  }
  /** A step: the printed legend and the skip key; the finish: Done in the legend's place, and no skip key. */
  function setKey(done: boolean): void {
    legend!.hidden = done; nextEl!.hidden = done;
    if (!done) { keyEl?.remove(); keyEl = null; return; }
    if (keyEl) return;
    keyEl = key('Done', {compact: true, primary: true, run: finish});
    keyEl.classList.add('guide-key');
    side_!.append(keyEl);
  }

  // ===== What each step says and rings.
  const count = () => order.filter(s => s !== 'done').length;
  function words(): {parts?: DisplayPart[]; w?: Words4} {
    switch (step) {
      case 'play': return {w: touch() ? GUIDE_WORDS.playTouch : GUIDE_WORDS.play};
      case 'sound': return {w: stage === 'open' ? GUIDE_WORDS.soundOpen : GUIDE_WORDS.sound};
      case 'record': return {w: stage === 'recording' ? GUIDE_WORDS.recording : stage === 'kept' ? GUIDE_WORDS.kept : GUIDE_WORDS.record};
      case 'drums': return {w: stage === 'open' ? GUIDE_WORDS.drumsOpen : GUIDE_WORDS.drums};
      default: {
        // A host without Home (the play-only web host: no songs, files or help): the visuals are what is left to find.
        if (o.desktop && !desktopCapabilities.home) return {parts: [{label: 'scenes', value: 'visual'}]};
        // The desktop: Home holds the songs, Help (and this guide), Settings and the assistant.
        if (o.desktop) return {parts: [{label: 'songs, help, settings, assistant', value: $('#home-key') ? 'Home' : 'Home ⇧⌘H'}, {label: 'export', value: 'File ⇧⌘E'}]};
        const parts: DisplayPart[] = [];
        if ($('#library-toggle')) parts.push({label: 'takes', value: 'Library'});
        if (side.panels().some(p => p.id === 'help')) parts.push({label: 'this guide', value: 'Help'});
        return {parts};
      }
    }
  }
  /** The ringed control: a selector, 'keys' (the eight white keys A–K play), or null (no ring). */
  function target(): string | null {
    switch (step) {
      case 'play': return 'keys';
      case 'sound': return side.shows('sound') === 'floating' ? null : side.shows('sound') === 'docked' ? '#side-panel .sound-list-col' : '#audio-toggle';
      case 'record': return stage === 'kept' ? '#display-play' : '#display-record';
      case 'drums': return side.shows('drums') === 'floating' ? null : side.shows('drums') === 'docked' ? '#side-panel .dm-grid' : '#drums-toggle';
      case 'done': return $('#home-key') ? '#home-key' : o.desktop && !desktopCapabilities.home ? '#scene-browse' : o.desktop || side.shows('library') ? null : '#library-toggle';
      default: return null;
    }
  }
  function render(): void {
    if (!plate) build();
    const {parts, w} = words(), n = count(), at = order.indexOf(step!) + 1;
    if (parts) screen!.rest(parts), screen!.hint('');
    else { screen!.rest([{label: `step ${at} of ${n}`, value: w!.value}]); screen!.hint(w!.hint); }
    lamps.forEach((l, i) => { l.hidden = i >= n; l.classList.toggle('on', step === 'done' || i < at); });
    setKey(step === 'done');
    plate!.dataset.step = step!; plate!.dataset.stage = stage;
    doc.body.classList.add('guide-on');
    // A step is placed as it is shown, never where the last one stood or where a new plate fell (a frame can be a long
    // way off: a window not on screen gets none); what moves after it is measured on the next frame (place).
    if (asked) { win.cancelAnimationFrame(asked); asked = 0; }
    layout();
  }

  // ===== Placement: measured when something moved, once a frame at most.
  let asked = 0;
  function place(): void { if (!asked && step) asked = win.requestAnimationFrame(layout); }
  function sceneRect(): DOMRect | null {
    let best: DOMRect | null = null;
    for (const c of doc.querySelectorAll('canvas[id$="-canvas"]')) {
      if (!visible(c)) continue;
      const r = c.getBoundingClientRect();
      if (r.width > 1 && r.height > 1 && (!best || r.width * r.height > best.width * best.height)) best = r;
    }
    return best;
  }
  function homeRow(): HTMLElement[] {
    const white = [...doc.querySelectorAll<HTMLElement>('#console .white-key')].filter(visible).sort((a, b) => +a.dataset.midi! - +b.dataset.midi!);
    const c = white.findIndex(k => +k.dataset.midi! % 12 === 0);
    return white.slice(Math.max(0, c), Math.max(0, c) + 8);
  }
  function layout(): void {
    asked = 0;
    if (!plate || !step) return;
    const scene = sceneRect(), sel = target();
    let tr: {left: number; right: number; top: number; bottom: number} | null = null, keys: HTMLElement[] = [];
    if (sel === 'keys') {
      keys = homeRow();
      if (keys.length) { const a = keys[0].getBoundingClientRect(), b = keys[keys.length - 1].getBoundingClientRect(); tr = {left: a.left, right: b.right, top: a.top, bottom: Math.min(a.bottom, win.innerHeight)}; }
    } else if (sel) {
      const e = $(sel);
      if (visible(e)) {
        const r = e.getBoundingClientRect();
        // A Display cap (record) is painted on the Display inside a wider box: its 36 px face.
        if (e.classList.contains('display-cap')) { const cx = (r.left + r.right) / 2, cy = (r.top + r.bottom) / 2; tr = {left: cx - 18, right: cx + 18, top: cy - 18, bottom: cy + 18}; }
        else tr = {left: r.left, right: r.right, top: r.top, bottom: r.bottom};
      }
    }
    // The ring: the kit's focus ring (2 px of the on ink, 2 px off); the keys run to the page's foot, so theirs sits inside.
    ring!.hidden = !tr;
    if (tr) {
      const off = keys.length ? -2 : 4;
      Object.assign(ring!.style, {left: tr.left - off + 'px', top: tr.top - off + 'px', width: tr.right - tr.left + 2 * off + 'px', height: tr.bottom - tr.top + 2 * off + 'px'});
      ring!.classList.toggle('keys', !!keys.length);
    }
    // Step 1: the home row's letters printed on its keys (keycaps: legends, never pressed). Not on a touch screen.
    caps!.replaceChildren();
    if (keys.length && !touch()) 'ASDFGHJK'.split('').forEach((ch, i) => {
      const k = keys[i]?.getBoundingClientRect(); if (!k) return;
      const c = keycap(ch); c.style.left = Math.round(k.left + k.width / 2 - 14) + 'px'; c.style.top = Math.round(k.bottom - 54) + 'px'; caps!.append(c);
    });
    // The plate: centred on the control, on the scene's lower edge (12 in, clear of the scene's Sound key). A scene too
    // short to keep it out of its middle half (a small window with the Tracks band open) puts it on the band's lanes'
    // lower edge instead, right of the lane headers: the scene's middle is never covered.
    const sr = scene || {left: 0, right: win.innerWidth, width: win.innerWidth, height: win.innerHeight, bottom: win.innerHeight} as DOMRect;
    const ph = plate.offsetHeight || 68;
    const band = doc.body.classList.contains('tracks-open') ? $('#tracks-band') : null, br = visible(band) ? band.getBoundingClientRect() : null;
    const onBand = !!br && sr.height / 4 < ph + 12 && br.height >= ph + 24;
    let lo = sr.left + 12, hi = sr.right - 12;
    if (onBand) {
      let heads = br!.left;
      for (const head of doc.querySelectorAll('#tracks-band .tracks-head')) if (visible(head)) heads = Math.max(heads, head.getBoundingClientRect().right);
      lo = heads + 12; hi = br!.right - 12;
      plate.style.bottom = Math.round(win.innerHeight - br!.bottom + 12) + 'px';
    } else {
      plate.style.bottom = '';
      const sound = $('#sound-toggle')?.getBoundingClientRect();
      // The scene's own Sound key (older layouts had it at the scene's lower right; it is on the rail now): kept clear.
      if (sound && sound.width && sound.top < sr.bottom && sound.bottom > sr.bottom - ph - 24 && sound.left > lo + 200) hi = Math.min(hi, sound.left - 16);
    }
    plate.classList.toggle('on-band', onBand);
    // The desktop's finish names Home and export in full: 560 wherever the room allows it.
    const W = Math.round(Math.min(step === 'done' && o.desktop ? 560 : hi - lo >= 976 ? (step === 'done' ? 440 : 560) : 440, hi - lo));
    plate.style.width = W + 'px';
    const cx = tr ? (tr.left + tr.right) / 2 : (lo + hi) / 2;
    plate.style.left = Math.round(Math.max(lo, Math.min(hi - W, cx - W / 2))) + 'px';
  }

  // ===== The steps.
  function go(next: StepId): void {
    step = next; stage = ''; sawRecording = false;
    if (next === 'sound') soundAt = NoteStore.get().session.readout.sound || '';
    if (next === 'record') layersAt = lastLoop?.layers ?? 0;
    if (next === 'drums') drumStepsAt = stepsOf(o.drums?.machine ?? null);
    if (next === 'done') NoteStorage.write('guide', DONE);
    restage(); render();
  }
  function advance(from: StepId): void { if (step !== from) return; go(order[order.indexOf(from) + 1] || 'done'); }
  function restage(): void {
    if (step === 'sound') stage = side.shows('sound') === 'docked' ? 'open' : '';
    if (step === 'drums') stage = side.shows('drums') === 'docked' ? 'open' : '';
  }
  function end(): void {
    step = null; stage = '';
    NoteStorage.write('guide', DONE);
    if (asked) { win.cancelAnimationFrame(asked); asked = 0; }
    plate?.remove(); ring?.remove(); caps?.remove(); plate = ring = caps = null; keyEl = closeEl = nextEl = null; legend = null;
    doc.body.classList.remove('guide-on');
    bridge?.changed();
  }
  function skip(): void { end(); }
  /** The skip key: on to the next step without doing this one. */
  function next(): void { if (step && step !== 'done') advance(step); }
  function finish(): void { end(); }
  function start(): void {
    order = ['play'];
    if ($('#audio-toggle') && side.panels().some(p => p.id === 'sound')) order.push('sound');
    // Recording a loop needs a host with tracks and recording (the app's; the web host's too, MIDI tracks).
    if ($('#display-record') && o.looperHost && desktopCapabilities.tracks && desktopCapabilities.recording) order.push('record');
    if ($('#drums-toggle') && o.drums) order.push('drums');
    order.push('done');
    go('play');
    bridge?.changed();
  }

  // ===== What the app says (each listener does nothing unless its step is on show).
  o.bus.subscribe({name: 'guide', press: note => { if (note.player && step === 'play') advance('play'); }});
  NoteStore.subscribe(s => s.session.readout.sound, sound => {
    if (step !== 'sound' || !sound) return;
    if (!soundAt) { soundAt = sound; return; }
    if (sound !== soundAt) advance('sound');
  });
  o.looperHost?.subscribe(s => {
    lastLoop = s;
    if (step !== 'record') return;
    // The step's one transition (guide-record.ts) reads the published phase: a first take or an overdub; kept with the
    // transport stopped (the desktop engine pauses), play is what is left.
    const r = recordStep(sawRecording, s, layersAt);
    sawRecording = r.saw;
    if (r.done) { advance('record'); return; }
    if (stage !== r.stage) { stage = r.stage; render(); }
  });
  o.drums?.subscribe(change => {
    if (step !== 'drums' || change !== 'machine') return;
    if (stepsOf(o.drums!.machine) > drumStepsAt) advance('drums');
  });
  side.subscribe(() => { if (!step) return; const was = stage; restage(); if (stage !== was) render(); else place(); });

  // Placement follows the frame: the window, the scene's and the keys' sizes, the frame's travel ending, the body's state.
  win.addEventListener('resize', place);
  doc.addEventListener('transitionend', e => { if ((e.target as Element)?.matches?.('body, #side-panel, #tracks-band, #console')) place(); });
  if (typeof ResizeObserver === 'function') {
    const ro = new ResizeObserver(place);
    for (const sel of ['#console', '#instrument-rail', '#side-panel']) { const e = $(sel); if (e) ro.observe(e); }
  }
  if (typeof MutationObserver === 'function') {
    new MutationObserver(place).observe(doc.body, {attributes: true, attributeFilter: ['class']});
    // The page's own state (the loading cover lifting, the title strip) moves the frame too.
    new MutationObserver(place).observe(doc.documentElement, {attributes: true, attributeFilter: ['class']});
  }
  // The faces arriving change the keys' and the Display's measure.
  void doc.fonts?.ready.then(place, () => {});

  // A Help in a window of its own asks the main window to run it.
  const bridge = o.desktop ? serveBridge('guide', {state: () => ({showing: step}), actions: {start}}) : null;

  const goTo = (to: StepId): void => { if (!step) start(); if (order.includes(to)) go(to); };
  const guide: Guide = {start, skip, goTo, get step() { return step; }, get stage() { return stage; }};
  guideIsHere(guide);
  // By itself: a first launch only, once the instrument is on screen. Not while the page is still being put together
  // (this runs as the page's modules load, under the loading cover): then the plate would be measured against a frame
  // that is not laid out yet, the steps would be chosen before every control is there, and what the app does as it
  // starts (the native state, the song, the instrument and the drums arriving, the welcome tour) would be heard as the
  // user's doing, walking the guide on, even to its finish (which is remembered as done), before anyone saw it. So it
  // waits for the cover to lift and the frame after it, and then asks again whether it is still wanted.
  const query = new URLSearchParams(win.location.search);
  // ?test: the tests' handle (docs/testing.md).
  if (query.has('test')) (win as Window & {__noteGuide?: Guide}).__noteGuide = guide;
  const harness = query.has('test') && query.get('guide') !== '1';
  const wanted = () => !harness && query.get('guide') !== '0' && NoteStorage.readText('guide') !== DONE;
  if (wanted()) whenShown(doc, win, () => { if (!step && wanted()) start(); });
  return guide;
}

/** Run `then` once the page is on screen: the loading cover (index.html's note-loading, lifted by note-intro.ts) gone,
    and the frame after that laid out. Two frames when the page gets frames; a short timer when it does not (a window
    not on screen yet gets none), so the start never hangs on one. */
function whenShown(doc: Document, win: Window, then: () => void): void {
  const root = doc.documentElement;
  let done = false;
  const go = () => { if (!done) { done = true; then(); } };
  const settle = () => { win.requestAnimationFrame(() => win.requestAnimationFrame(go)); win.setTimeout(go, 400); };
  if (!root.classList.contains('note-loading')) { settle(); return; }
  const watch = new MutationObserver(() => { if (!root.classList.contains('note-loading')) { watch.disconnect(); settle(); } });
  watch.observe(root, {attributes: true, attributeFilter: ['class']});
}
