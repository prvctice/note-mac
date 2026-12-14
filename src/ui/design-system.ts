// The rail's own controls and the record menu (index.html's markup). The rail's click (#rail-metronome) taps the
// metronome; main.js's click writes its aria-pressed. The record menu (#record-menu, in #corner-tr): the Display's ●
// (#display-record, transport-ui.ts) opens it (the record menu src/app.ts hands the Tracks band), anchored above ● and
// kept inside the visible viewport; Film + sound and Sound only start the take (main.ts's recorder); View recordings
// opens Library. It is a layer (src/ui/layer.ts): one of the five exclusive surfaces, Esc and its × close it back to ●,
// a press outside it (or ●) closes it. src/app.ts makes it (createRecordMenu).
import type {Instrument} from '../core/instrument.js';
import type {Layers} from './layer.js';

/** The record menu, opened from the Display's ● (transport-ui.ts). */
export interface RecordMenu { isOpen(): boolean; open(): void; close(): void; toggle(): void }
export interface RecordMenuOptions {
  instrument: Pick<Instrument, 'toggleMetronome' | 'startRecording'>;
  layers: Layers;
  /** View recordings: Library → Recordings (field-ui.ts, made after this menu). */
  showRecordings(): void;
}

/** The rail's click and the record menu; null on a page without the instrument's interface. */
export function createRecordMenu({instrument: app, layers, showRecordings}: RecordMenuOptions): RecordMenu | null {
  if (!document.body.classList.contains('instrument-ui')) return null;
  const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
  $('rail-metronome').onclick = () => app.toggleMetronome();

  const recordMenu = $('record-menu'), anchorOf = () => ($('display-record') || $('rail-display')).getBoundingClientRect();
  let recordPositionFrame = 0, wasOpen = false;
  function positionRecordMenu() {
    recordPositionFrame = 0; if (!recordMenu.classList.contains('open')) return;
    const viewport = window.visualViewport;
    const left = viewport?.offsetLeft || 0, top = viewport?.offsetTop || 0;
    const width = viewport?.width || innerWidth, height = viewport?.height || innerHeight;
    const margin = 12, anchor = anchorOf();
    const anchorTop = Math.min(anchor.top, $('instrument-rail')?.getBoundingClientRect().top ?? anchor.top);
    const menuWidth = Math.min(recordMenu.classList.contains('field-utility') ? 440 : 420, Math.max(0, width - margin * 2));
    const availableAbove = anchorTop - top - margin * 2;
    const maxHeight = Math.max(0, Math.min(640, availableAbove >= 200 ? availableAbove : height - margin * 2));
    recordMenu.style.width = menuWidth + 'px'; recordMenu.style.maxWidth = menuWidth + 'px'; recordMenu.style.maxHeight = maxHeight + 'px';
    const x = Math.max(left + margin, Math.min(anchor.right - menuWidth, left + width - menuWidth - margin));
    const y = Math.max(top + margin, Math.min(anchorTop - recordMenu.getBoundingClientRect().height - margin, top + height - recordMenu.getBoundingClientRect().height - margin));
    recordMenu.style.left = x + 'px'; recordMenu.style.top = y + 'px';
  }
  function queueRecordPosition() { if (!recordPositionFrame) recordPositionFrame = requestAnimationFrame(positionRecordMenu); }
  // The menu's own size and the viewport's: legitimate layout watchers.
  new ResizeObserver(queueRecordPosition).observe(recordMenu);
  window.addEventListener('resize', queueRecordPosition);
  window.visualViewport?.addEventListener('resize', queueRecordPosition);
  window.visualViewport?.addEventListener('scroll', queueRecordPosition);
  document.addEventListener('transitionend', queueRecordPosition);

  // Opened, it takes focus (Film + sound) and the stack; closed, focus inside it goes back to ●.
  function changed() {
    const open = recordMenu.classList.contains('open');
    queueMicrotask(() => {
      const now = recordMenu.classList.contains('open');
      if (now === wasOpen) return;
      recordMenu.inert = !now;
      $('display-record')?.setAttribute('aria-expanded', String(now));
      if (now) {
        queueRecordPosition();
        const deadline = performance.now() + 1000;
        const enter = () => {
          if (!recordMenu.classList.contains('open')) return;
          const preferred = $('rec-video');
          const target = preferred?.getClientRects().length && getComputedStyle(preferred).visibility === 'visible' ? preferred : [...recordMenu.querySelectorAll<HTMLElement>('button:not(:disabled),select,input,a')].find(el => el.getClientRects().length && getComputedStyle(el).visibility === 'visible');
          if (target) { target.focus({preventScroll: true}); if (document.activeElement === target) return; }
          if (performance.now() < deadline) requestAnimationFrame(enter);
        };
        requestAnimationFrame(enter);
      } else if (recordMenu.contains(document.activeElement)) $('display-record')?.focus({preventScroll: true});
      wasOpen = now;
    });
    layer.changed();
    return open;
  }
  const close = () => { recordMenu.classList.remove('open'); changed(); };
  const api: RecordMenu = {
    isOpen: () => recordMenu.classList.contains('open'),
    open() { recordMenu.classList.add('open'); changed(); },
    close,
    toggle() { recordMenu.classList.toggle('open'); changed(); },
  };
  const layer = layers.register({id: 'record', el: recordMenu, isOpen: api.isOpen, panel: () => 'record',
    close: back => { if (back) $('record-close').click(); else close(); },
    inside: target => recordMenu.contains(target as Node | null) || !!(target as Element | null)?.closest?.('#display-record')});
  // × returns to ●; a choice closes the menu and starts that take.
  $('record-close').onclick = () => { close(); $('display-record')?.focus(); };
  $('rec-video').addEventListener('click', () => { close(); app.startRecording('video'); });
  $('rec-audio').addEventListener('click', () => { close(); app.startRecording('audio'); });
  recordMenu.querySelector<HTMLElement>(':scope > .field-action')!.onclick = () => showRecordings();
  changed();
  return api;
}
