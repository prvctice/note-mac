import {figures, readout, key} from '@note/ui';

export function mount(root) {
  const clock = figures({hero: true, reserve: '00:00.0', ink: () => 'sound'});
  const state = readout('Ready', {ink: 'visual'});
  let elapsed = 0, since = 0, timer;
  const render = () => {
    const ms = elapsed + (timer ? performance.now() - since : 0);
    const text = new Date(ms).toISOString().slice(14, 21);
    clock.set(text);
    clock.el.setAttribute('aria-label', text);
  };
  clock.el.setAttribute('role', 'timer');
  const toggle = key('Start', {primary: true, run() {
    if (timer) {
      elapsed += performance.now() - since;
      clearInterval(timer);
      timer = null;
    } else {
      since = performance.now();
      timer = setInterval(render, 100);
    }
    state.set(timer ? 'Running' : 'Paused');
    toggle.querySelector('.kit-label').textContent = timer ? 'Pause' : 'Start';
    render();
  }});
  const reset = key('Reset', {run() {
    since = performance.now();
    elapsed = 0;
    if (!timer) state.set('Ready');
    render();
  }});
  root.append(clock.el, state.el, toggle, reset);
  render();
}
