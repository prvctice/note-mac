/* The Home key (docs/ui-pass/start-screen-mock/NOTES.md, Decisions): a small faced key at the right of the window's title
   strip. Its face is the NOTE mark itself (mark-view.ts, 14 dots: white at rest, in its two inks while the plate is
   open), then its word, then a lamp that lights in the selection ink while the plate is open (a latch's lamp). 22 high,
   a step down from the kit's compact key, to sit in the 32 px strip (styles/home.css). Clicking the little mark opens
   the plate where the big one greets you. */
import {h, dealKit} from '../kit.js';
import {markView, markInks} from '../mark-view.js';

export interface HomeKey {
  /** The key in its kit root (dealt). */
  readonly el: HTMLElement;
  readonly button: HTMLButtonElement;
  /** The plate is open (the lamp lit, the mark in its inks) or closed. */
  set(open: boolean): void;
}

export function homeKey(o: {toggle(): void; shortcut: string}): HomeKey {
  let open = false;
  const face = markView({rows: 14, pitch: 1, inks: () => open ? markInks() : null, rest: .85, idle: null});
  const button = h('button', 'kit-key compact home-key', face.el, h('span', 'word', 'Home'), h('i', 'lamp'));
  button.type = 'button'; button.id = 'home-key';
  button.title = 'Home: your songs, help and settings (' + o.shortcut + ')';
  button.setAttribute('aria-label', 'Home');
  button.setAttribute('aria-expanded', 'false');
  button.setAttribute('aria-haspopup', 'dialog');
  button.addEventListener('click', () => o.toggle());
  const el = dealKit(h('span', 'kit home-key-root', button));
  return {el, button,
    set(on) {
      open = on;
      button.classList.toggle('on', on);
      button.setAttribute('aria-expanded', String(on));
      face.repaint();
    }};
}
