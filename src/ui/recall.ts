/* One sheet owns one immutable selection. A slow reply from a dismissed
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
  const scale = 396 / view.seconds;
  // One path for the entire drawing, bounded independently of the performance.
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', view.marks.map(([start, end, pitch]) =>
    'M' + (2 + start * scale).toFixed(2) + ' ' + (40 - (pitch - center) * step).toFixed(2)
    + 'h' + Math.max(1.5, (end - start) * scale).toFixed(2)).join(''));
  roll.replaceChildren(path);
}

export function recallSheet(done: (message: string) => void, undo: string) {
  let view: RecallView | null = null, closed = false, busy = false, confirming = false;
  let playing: ReturnType<typeof setTimeout> | undefined;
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
  const score = h('div', 'recall-score');
  score.append(roll, seek);
  const summary = h('span', 'recall-summary');
  const listen = key('Listen', {compact: true, run: () => {
    if (view) void send({kind: playing === undefined ? 'listen' : 'stop', token: view.token});
  }});
  const midi = key('Save MIDI…', {compact: true, run: () => {
    if (view) void send({kind: 'midi', token: view.token});
  }});
  const keep = key('Keep', {compact: true, primary: true, run: () => {
    if (view && view.track !== null) void send({kind: 'keep', token: view.token});
  }});
  const forget = key('Forget', {compact: true, title: 'Clear all recent playing from memory', run: () => {
    if (busy || !view) return;
    if (confirming) { void send({kind: 'forget'}); return; }
    confirming = true;
    setLabel(forget, 'Forget all?');
    forget.classList.add('danger');
    status.textContent = 'Press again to erase recent playing. Saved tracks stay in the song.';
  }});
  const controls = h('div', 'recall-controls', range.el, score, h('div', 'recall-row', summary, listen),
    h('div', 'recall-row', forget, midi, keep));
  controls.hidden = true;
  const el = h('div', 'tracks-recall', controls, status);
  function setLabel(button: HTMLButtonElement, label: string) {
    button.querySelector('.kit-label')!.textContent = label;
  }
  function resetPlayback() {
    clearTimeout(playing);
    playing = undefined;
    setLabel(listen, 'Listen');
    seek.getAnimations?.().forEach(a => a.cancel());
  }
  function dismiss(token: number) {
    void desktopRecall({kind: 'close', token}).catch(() => {});
  }
  function show(v: RecallView) {
    view = v;
    controls.hidden = false;
    range.sync();
    draw(roll, v);
    summary.textContent = v.instrument + ' · ' + v.count + (v.count === 1 ? ' note' : ' notes') + ' · ' + v.seconds.toFixed(1) + ' s';
    keep.disabled = v.track === null;
    setLabel(keep, v.track === null ? 'Keep' : 'Keep on track ' + (v.track + 1));
  }
  async function send(action: RecallAction) {
    if (closed || busy) return;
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
      if (action.kind === 'keep' && result && result.track !== null) {
        view = null;
        done('Kept on track ' + (result.track + 1) + ' · ' + undo + ' to undo');
        return;
      }
      if (result) show(result);
      if (!view) throw Error('Play a few notes, then open Recall again.');
      if (action.kind === 'listen') {
        setLabel(listen, 'Stop');
        const duration = view.seconds * 1000;
        playing = setTimeout(resetPlayback, duration);
        if (!window.matchMedia('(prefers-reduced-motion: reduce)').matches)
          seek.animate?.([{left: '0%', opacity: 1}, {left: '100%', opacity: 1}], {duration});
      }
      status.textContent = view.track === null ? 'No empty MIDI track. You can still save the phrase as MIDI.'
        : view.at > 0 ? 'Starts at beat ' + (view.at + 1).toFixed(2) + ' in the song.' : 'Starts at the beginning of the song.';
    } catch (error) {
      if (!closed) status.textContent = String((error as Error)?.message ?? error);
    } finally {
      busy = false;
      el.removeAttribute('aria-busy');
    }
  }
  void send({kind: 'open'});
  return {el, dispose() {
    closed = true;
    resetPlayback();
    if (view) dismiss(view.token);
  }};
}
