// Bar numbers in this sheet are inclusive. The renderer uses [start, end) in beats.
import {barBeats} from './time-signature.js';
import {dealKit, h, key} from './kit.js';
import type {LoopData, TransportState} from '../platform/protocol.generated.js';

type Range = [number, number];
type Choice = Range | undefined | null; // exact cut, normal song with release, cancel
export function chooseExportRange(loop: LoopData & TransportState, format: string): Promise<Choice> {
  const {beats, cycle, loop: repeat} = loop.state;
  const bar = barBeats(loop.state.meter), bars = Math.ceil(beats / bar - 1e-9);
  const partEnd = loop.regions.reduce((max, r) => r.active === false ? max : Math.max(max, r.loopEnd ?? r.end), 0);
  const parts = Math.min(bars, Math.ceil(partEnd / bar - 1e-9));
  const hasLoop = cycle.end > cycle.start && cycle.end <= beats && (cycle.start > 0 || cycle.end < beats);
  const first = h('input'), last = h('input');
  for (const input of [first, last]) {
    input.type = 'number'; input.min = '1'; input.max = String(bars); input.step = '1'; input.required = true;
  }
  const sheet = h('dialog', 'kit note-alert export-range');
  const title = h('p', 'note-alert-message', 'Export ' + format);
  title.id = 'export-range-title'; sheet.setAttribute('aria-labelledby', title.id);
  const summary = h('p', 'note-alert-detail');
  summary.setAttribute('aria-live', 'polite');
  const presets = h('div', 'export-presets');
  let natural = false;
  const selection = (): Range => [(first.valueAsNumber - 1) * bar, Math.min(beats, last.valueAsNumber * bar)];
  const next = key('Continue…', {primary: true, run: () => sheet.close('ok')});
  const update = () => {
    const [start, end] = selection();
    next.disabled = !natural && !(first.validity.valid && last.validity.valid && start < end);
    const tenths = Math.round((end - start) * 600 / loop.tempo);
    const time = Math.floor(tenths / 600) + ':' + String(Math.floor(tenths / 10) % 60).padStart(2, '0') + (tenths % 10 ? '.' + tenths % 10 : '');
    summary.textContent = natural
      ? (loop.document?.endSet ? 'Through bar ' + bars : 'Through the end of the music') + ', including the final release.'
      : next.disabled ? 'Choose bars from 1 to ' + bars + ' in order.'
      : time + ' · All tracks, including drums, stop at the end of bar ' + last.value + '.';
    for (const b of presets.querySelectorAll('button')) {
      b.setAttribute('aria-pressed', String(b.value === (natural ? 'song' : [first.value, last.value].join('-'))));
    }
  };
  const select = (a: number, b: number, song = false) => {
    natural = song; first.value = String(a); last.value = String(b); update();
  };
  const preset = (label: string, a: number, b: number, song = false) => {
    const btn = key(label, {compact: true, run: () => select(a, b, song)});
    btn.value = song ? 'song' : [a, b].join('-'); presets.append(btn);
  };
  preset('Song + release', 1, bars, true);
  if (hasLoop) preset('Loop', cycle.start / bar + 1, cycle.end / bar);
  if (parts && parts < bars && !(hasLoop && cycle.start === 0 && cycle.end === parts * bar)) preset('Last part', 1, parts);
  for (const input of [first, last]) input.oninput = () => { natural = false; update(); };
  sheet.append(title, presets, h('div', 'export-bars', h('label', null, 'From bar', first), h('label', null, 'Through bar', last)),
    summary, h('div', 'note-alert-keys', key('Cancel', {run: () => sheet.close()}), next));
  if (hasLoop && repeat) select(cycle.start / bar + 1, cycle.end / bar);
  else select(1, bars, true);
  dealKit(sheet); document.body.append(sheet);
  return new Promise(resolve => {
    sheet.onclose = () => {
      sheet.remove();
      resolve(sheet.returnValue !== 'ok' ? null : natural ? undefined : selection());
    };
    sheet.onkeydown = event => {
      event.stopPropagation();
      if (event.key === 'Enter' && event.target instanceof HTMLInputElement) { event.preventDefault(); next.click(); }
    };
    sheet.showModal(); next.focus();
  });
}
