import {dealKit} from '../../src/ui/kit.js';
import {palette} from '../color/index.js';
export {
  key, iconKey, latch, selector, knob, fader, FADER, field, keycap, readout,
  figures, inked, repaintAll
} from '../../src/ui/kit.js';

// Keep styling local. Each root can have its own palette.
export function theme(root, deal = 'sunny') {
  const resolved = typeof deal === 'string' ? palette(deal) : deal;
  root.classList.add('kit');
  resolved.tracks.forEach(({bg, fg}, i) => {
    root.style.setProperty('--note-track-' + (i + 1), bg);
    root.style.setProperty('--note-track-' + (i + 1) + '-text', fg);
  });
  return dealKit(root, resolved);
}
