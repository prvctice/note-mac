import {latch, selector, readout} from '@note/ui';

export function mount(root) {
  let division = '1/4', locked = false;
  const display = readout(division, {ink: 'visual'});
  const choice = selector({
    label: 'Division', value: () => division,
    options: ['1/4','1/8','1/16'].map(value => ({label: value, value})),
    choose(next) { division = next; display.set(next); choice.sync(); },
    disabled: () => locked
  });
  const lock = latch('Lock', {
    on: () => locked,
    set(on) { locked = on; choice.sync(); }
  });
  root.append(choice.el, display.el, lock.el);
}
