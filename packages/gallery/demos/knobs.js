import {knob} from '@note/ui';

export function mount(root) {
  const controls = [
    ['Gain', 72], ['Pan', -24],
    ['Tone', 42], ['Send', 18]
  ];
  for (const [i, [label, initial]] of controls.entries()) {
    let value = initial;
    const bipolar = label === 'Pan';
    const dial = knob({
      label, bipolar, min: bipolar ? -100 : 0, max: 100, step: 1,
      read: () => ({value, text: bipolar ? String(value) : value + '%'}),
      input(n) { value = n; dial.sync(); },
      reset() { value = initial; dial.sync(); }
    });
    dial.el.style.setProperty('--kit-ink', 'var(--note-track-' + (i + 1) + ')');
    root.append(dial.el);
  }
}
