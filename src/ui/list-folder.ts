/* A folder in a list (Sound's instruments, Settings' skills, the visuals): its header (a chevron, its name, a quiet count,
   its own keys at the right) over its rows. Left closes it, Right opens it, Return and a click do either; the list's own
   Up and Down travel the headers with the rows (family-menu.ts navigateFamilies). Closed over the chosen row, the header
   takes the class `holds`, which lights its lamp. Styled in styles/panels.css (.sound-folder). */
import {h, icon} from './kit.js';

export interface ListFolder {
  readonly el: HTMLElement;
  readonly head: HTMLButtonElement;
  /** Where its rows go. */
  readonly body: HTMLElement;
  /** Show its rows, or only its header. */
  open(on: boolean): void;
  count(n: number): void;
}
export function listFolder(o: {id: string; name: string; toggle(): void; keys?: (HTMLElement | null | undefined | false)[]}): ListFolder {
  const head = h('button', 'sound-folder'), count = h('span', 'count'), body = h('div', 'sound-folder-body');
  head.type = 'button'; head.dataset.folder = o.id; head.setAttribute('aria-expanded', 'true');
  head.append(icon('chevron', head), h('i', 'lamp'), h('span', 'name', o.name), count);
  head.addEventListener('click', () => o.toggle());
  head.addEventListener('keydown', e => {
    const open = !body.hidden;
    if (!((e.key === 'ArrowLeft' && open) || (e.key === 'ArrowRight' && !open) || e.key === 'Enter' || e.key === ' ')) return;
    e.preventDefault(); e.stopPropagation(); o.toggle();
  });
  const el = h('div', 'sound-folder-group', h('div', 'sound-folder-head', head, ...(o.keys || [])), body);
  el.dataset.folder = o.id; el.setAttribute('role', 'group'); el.setAttribute('aria-label', o.name);
  return {el, head, body,
    open(on) { body.hidden = !on; head.setAttribute('aria-expanded', String(on)); },
    count(n) { count.textContent = String(n); }};
}
