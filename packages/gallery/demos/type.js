import {field, readout, keycap} from '@note/ui';

export function mount(root) {
  const dots = readout('Hello NOTE', {ink: 'time'});
  const text = field({label: 'Display text', placeholder: 'Type a message',
    input(value) { dots.set(value || ' '); }
  });
  text.input.maxLength = 16;
  text.input.value = 'Hello NOTE';
  root.append(text.el, keycap('Aa'), dots.el);
}
