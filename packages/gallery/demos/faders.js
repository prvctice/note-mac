import {fader, latch} from '@note/ui';

export function mount(root) {
  let running = false, timer, phase = 0;
  const strips = [-4, -11, 2, -7].map((start, i) => {
    let db = start;
    const strip = fader({
      label: 'Channel ' + (i + 1), height: 182,
      read: () => ({db, text: db <= -60 ? 'off' : db.toFixed(1)}),
      input(value) { db = value; strip.sync(); },
      meter() {
        // Simulated stereo levels in dB. Supply your own levels here.
        const left = db - 8 - 6 * Math.sin(phase * (1 + i / 4) + i);
        return {level: [left, left - 3], peak: [db - 1, db - 3]};
      }
    });
    strip.el.style.setProperty('--kit-ink', 'var(--note-track-' + (i + 1) + ')');
    root.append(strip.el);
    return strip;
  });
  const demo = latch('Animate meters', {
    on: () => running,
    set(on) {
      running = on;
      clearInterval(timer);
      if (on) timer = setInterval(() => {
        phase += .14;
        for (const strip of strips) strip.tick();
      }, 40);
    }
  });
  root.append(demo.el);
}
