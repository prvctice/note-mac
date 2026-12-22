/* One sheet owns a frozen performance. Only trim bounds cross the bridge. A slow reply from a dismissed
   sheet can only close its own token, never a newer review. */
import {desktopRecall, webRecallMidi} from '../desktop/client.js';
import {desktopCapabilities} from '../desktop/capabilities.js';
import {downloadFile} from './web-save.js';
import type {RecallAction, RecallRange, RecallView} from '../platform/protocol.generated.js';
import {h, key, selector} from './kit.js';

function draw(roll: SVGSVGElement, view: RecallView) {
  const pitches = view.marks.map(mark => mark[2]);
  const low = Math.min(...pitches), high = Math.max(...pitches);
  const center = (high + low) / 2, step = Math.min(7, 64 / Math.max(1, high - low));
  const scale = 396 / (view.duration || view.seconds);
  // One path for the entire drawing, bounded independently of the performance.
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', view.marks.map(([start, end, pitch]) =>
    'M' + (2 + start * scale).toFixed(2) + ' ' + (40 - (pitch - center) * step).toFixed(2)
    + 'h' + Math.max(1.5, (end - start) * scale).toFixed(2)).join(''));
  roll.replaceChildren(path);
}

export function recallSheet(done: (message: string) => void, undo: string) {
  let view: RecallView | null = null, closed = false, busy = false, confirming = false;
  let playing: ReturnType<typeof setTimeout> | undefined, waiting: ReturnType<typeof setTimeout> | undefined;
  type Edge = 'from' | 'to';
  let drag: {id: number; edge?: Edge; x: number; rect: DOMRect} | undefined;
  const status = h('p', 'recall-status', 'Finding recent notes…');
  status.setAttribute('role', 'status');
  const range = selector<RecallRange>({
    label: 'Recent playing', compact: true, fill: true,
    options: [{value: 'threeMinutes', label: '3 min'}, {value: 'minute', label: '1 min'}, {value: 'fifteen', label: '15 sec'}],
    value: () => view?.range ?? 'fifteen',
    choose: choice => { if (view && choice !== view.range) void send({kind: 'select', range: choice, token: view.token}); },
  });
  const roll = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  roll.setAttribute('viewBox', '0 0 400 80');
  roll.setAttribute('preserveAspectRatio', 'none');
  roll.setAttribute('aria-hidden', 'true');
  const seek = h('i', 'recall-cursor');
  const start = handle('from', 'Selection start'), end = handle('to', 'Selection end');
  const lane = h('div', 'recall-lane', roll, h('i', 'recall-shade before'), h('i', 'recall-shade after'), seek, start, end);
  const score = h('div', 'recall-score', lane);
  score.title = 'Drag across the notes to select a phrase';
  const bounds = h('span', 'recall-bounds');
  const reset = key('All notes', {compact: true, title: 'Restore the entire range', run: () => {
    if (view) commit(0, view.duration);
  }});
  const trimRow = h('div', 'recall-row', bounds, reset);
  const summary = h('span', 'recall-summary');
  const listen = key('Listen', {compact: true, run: () => {
    if (view) void send({kind: playing === undefined ? 'listen' : 'stop', token: view.token});
  }});
  const midi = key('Save MIDI…', {compact: true, run: () => {
    if (view) void send({kind: 'midi', token: view.token});
  }});
  const keep = key('Keep', {compact: true, primary: true, run: () => {
    if (view && view.track !== null) void send({kind: view.alternative ? 'take' : 'keep', token: view.token});
  }});
  const forget = key('Forget', {compact: true, title: 'Clear all recent playing from memory', run: () => {
    if (busy || drag || !view) return;
    if (confirming) { void send({kind: 'forget'}); return; }
    confirming = true;
    setLabel(forget, 'Forget all?');
    forget.classList.add('danger');
    status.textContent = 'Press again to erase recent playing. Saved tracks stay in the song.';
  }});
  const controls = h('div', 'recall-controls', range.el, score, trimRow, h('div', 'recall-row', summary, listen),
    h('div', 'recall-row recall-actions', forget, midi, keep));
  controls.hidden = true;
  const el = h('div', 'tracks-recall', controls, status);
  function setLabel(button: HTMLButtonElement, label: string) {
    button.querySelector('.kit-label')!.textContent = label;
  }
  function resetPlayback() {
    clearTimeout(playing); clearTimeout(waiting);
    playing = undefined;
    setLabel(listen, 'Listen');
    seek.getAnimations?.().forEach(a => a.cancel());
  }
  function dismiss(token: number) {
    void desktopRecall({kind: 'close', token}).catch(() => {});
  }
  const seconds = (s: number) => s.toFixed(2) + ' s';
  const percent = (time: number, duration: number) => time * 100 / duration + '%';
  // A small positive span, even when the two handles land on the same pixel.
  const gap = (v: RecallView) => Math.min(.02, v.duration);
  function handle(edge: Edge, label: string) {
    const button = h('button', 'recall-handle ' + edge);
    button.type = 'button';
    button.setAttribute('role', 'slider');
    button.setAttribute('aria-label', label);
    button.title = label + ' · Drag or use arrow keys. Shift for larger steps, Option for fine steps.';
    button.addEventListener('keydown', e => {
      if (!view || busy || drag || e.ctrlKey || e.metaKey) return;
      const step = e.shiftKey ? .5 : e.altKey ? .01 : .05;
      const value = view[edge];
      let next: number;
      switch (e.key) {
        case 'ArrowRight': case 'ArrowUp': next = value + step; break;
        case 'ArrowLeft': case 'ArrowDown': next = value - step; break;
        case 'Home': next = 0; break;
        case 'End': next = view.duration; break;
        default: return;
      }
      e.preventDefault(); e.stopPropagation();
      // The host trims away outer silence. When expanding into a gap, reach
      // the adjacent note so repeated keystrokes don't stick on the same edge.
      if (edge === 'from' && next < value && !view.marks.some(([a, b]) => a < value - 1e-8 && b > next)) {
        next = Math.max(0, ...view.marks.filter(([a]) => a < next).map(([a]) => a));
      } else if (edge === 'to' && next > value && !view.marks.some(([a, b]) => b > value + 1e-8 && a < next)) {
        next = Math.min(view.duration, ...view.marks.filter(([, b]) => b > next).map(([, b]) => b));
      }
      const [from, to] = adjust(view, edge, next);
      commit(from, to);
    });
    return button;
  }
  function adjust(v: RecallView, edge: Edge, next: number): [number, number] {
    return edge === 'from'
      ? [Math.max(0, Math.min(next, v.to - gap(v))), v.to]
      : [v.from, Math.min(v.duration, Math.max(next, v.from + gap(v)))];
  }
  function paint(v: RecallView, from = v.from, to = v.to) {
    lane.style.setProperty('--from', percent(from, v.duration));
    lane.style.setProperty('--to', percent(to, v.duration));
    bounds.textContent = seconds(from) + ' – ' + seconds(to);
    reset.disabled = from === 0 && to === v.duration;
    for (const [button, now, min, max] of [[start, from, 0, to - gap(v)], [end, to, from + gap(v), v.duration]] as const) {
      button.setAttribute('aria-valuemin', String(min));
      button.setAttribute('aria-valuemax', String(max));
      button.setAttribute('aria-valuenow', String(now));
      button.setAttribute('aria-valuetext', seconds(now));
    }
  }
  function commit(from: number, to: number) {
    if (!view || (view.from === from && view.to === to)) return;
    void send({kind: 'trim', token: view.token, from, to});
  }
  // The roll previews the selection locally. A fast flick includes the release position,
  // and neither a lost pointer nor a canceled gesture edits the reviewed phrase.
  score.addEventListener('pointerdown', e => {
    if (busy || drag || !view?.duration || e.button !== 0) return;
    const edge = e.target === start ? 'from' : e.target === end ? 'to' : undefined;
    const rect = lane.getBoundingClientRect();
    if (!rect.width) return;
    e.preventDefault();
    score.setPointerCapture(e.pointerId);
    drag = {id: e.pointerId, edge, x: e.clientX, rect};
    window.addEventListener('blur', abortDrag);
    if (edge) (edge === 'from' ? start : end).focus({preventScroll: true});
    if (playing !== undefined) {
      resetPlayback();
      status.textContent = hint(view);
      void desktopRecall({kind: 'stop', token: view.token}).catch(() => {});
    }
  });
  function selection(v: RecallView, d: NonNullable<typeof drag>, x: number): [number, number] {
    const scale = v.duration / d.rect.width;
    if (d.edge) return adjust(v, d.edge, v[d.edge] + (x - d.x) * scale);
    if (Math.abs(x - d.x) < 3) return [v.from, v.to];
    const from = Math.max(0, (Math.min(d.x, x) - d.rect.left) * scale);
    const to = Math.min(v.duration, (Math.max(d.x, x) - d.rect.left) * scale);
    return to - from >= gap(v) ? [from, to] : [v.from, v.to];
  }
  score.addEventListener('pointermove', e => {
    if (drag?.id === e.pointerId && view) paint(view, ...selection(view, drag, e.clientX));
  });
  score.addEventListener('pointerup', e => {
    if (drag?.id !== e.pointerId || !view) return;
    const next = selection(view, drag, e.clientX);
    drag = undefined;
    window.removeEventListener('blur', abortDrag);
    paint(view, ...next);
    commit(...next);
  });
  function abortDrag() {
    drag = undefined;
    window.removeEventListener('blur', abortDrag);
    if (view) paint(view);
  }
  const cancel = (e: PointerEvent) => { if (drag?.id === e.pointerId) abortDrag(); };
  score.addEventListener('pointercancel', cancel);
  score.addEventListener('lostpointercapture', cancel);
  function show(v: RecallView) {
    view = v;
    controls.hidden = false;
    range.sync();
    draw(roll, v);
    // A host that only supports fixed windows still has the original review controls.
    start.hidden = end.hidden = trimRow.hidden = !v.duration;
    if (v.duration) paint(v);
    summary.textContent = v.instrument + ' · ' + v.count + (v.count === 1 ? ' note' : ' notes') + ' · ' + seconds(v.seconds);
    listen.disabled = !!v.mixed;
    keep.disabled = v.track === null;
    setLabel(keep, v.track === null ? 'Keep' : (v.alternative ? 'Keep as take on track ' : 'Keep on track ') + (v.track + 1));
  }
  function hint(v: RecallView) {
    if (v.mixed) return 'Select one sound to listen or keep. Save MIDI includes the entire selection.';
    if (v.track === null) return 'No compatible MIDI track. You can still save this phrase as MIDI.';
    if (v.alternative) return 'The current take stays active. Choose the new take in Tracks.';
    return v.at > 0 ? 'Starts at beat ' + (v.at + 1).toFixed(2) + ' in the song.' : 'Starts at the beginning of the song.';
  }
  async function send(action: RecallAction) {
    if (closed || busy || drag) return;
    busy = true;
    el.setAttribute('aria-busy', 'true');
    resetPlayback();
    confirming = false;
    setLabel(forget, 'Forget');
    forget.classList.remove('danger');
    try {
      if (action.kind === 'midi' && !desktopCapabilities.desktopApp) {
        const bytes = await webRecallMidi(action.token);
        downloadFile(document, 'NOTE Recall.mid', bytes, 'audio/midi');
        if (!closed) status.textContent = 'Downloaded NOTE Recall.mid';
        return;
      }
      const result = await desktopRecall(action);
      if (closed) {
        if (action.kind === 'open' && result) dismiss(result.token);
        return;
      }
      if (action.kind === 'forget') {
        view = null;
        done('Recent playing forgotten');
        return;
      }
      if ((action.kind === 'keep' || action.kind === 'take') && result && result.track !== null) {
        view = null;
        done((action.kind === 'take' ? 'New take on track ' : 'Kept on track ') + (result.track + 1) + ' · ' + undo + ' to undo');
        return;
      }
      if (action.kind === 'trim' && !result) throw Error('Could not select those notes.');
      if (result) show(result);
      if (!view) throw Error('Play a few notes, then open Recall again.');
      const message = hint(view);
      status.textContent = message;
      if (action.kind === 'listen') {
        setLabel(listen, 'Stop');
        const delay = Math.max(0, result?.waitSeconds ?? 0) * 1000, duration = view.seconds * 1000;
        if (delay > 0) {
          status.textContent = 'Waiting for the next pass…';
          waiting = setTimeout(() => { if (!confirming) status.textContent = message; }, delay);
        }
        playing = setTimeout(resetPlayback, delay + duration);
        if (!window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
          const total = view.duration || view.seconds;
          seek.animate?.([{left: percent(view.from ?? 0, total), opacity: 1},
            {left: percent(view.to ?? total, total), opacity: 1}], {duration, delay});
        }
      }
    } catch (error) {
      if (!closed) {
        if (action.kind === 'trim' && view) paint(view);
        status.textContent = String((error as Error)?.message ?? error);
      }
    } finally {
      busy = false;
      el.removeAttribute('aria-busy');
    }
  }
  void send({kind: 'open'});
  return {el, dispose() {
    closed = true;
    if (drag) abortDrag();
    resetPlayback();
    if (view) dismiss(view.token);
  }};
}
