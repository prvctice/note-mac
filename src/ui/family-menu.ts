// The heading only reveals the stock instruments. Only a row changes the sound.
import {h} from './kit.js';
import {drawFamilyArt} from './family-art.js';
import {FAMILIES} from '../core/families.js';

type Entry = {id: string; el: HTMLElement};
type Family = {head: HTMLButtonElement; body: HTMLElement; art: HTMLCanvasElement; remembered: Entry};
export interface FamilyMenu {
  el: HTMLElement;
  sync(id: string): void;
  reveal(id: string): void;
  recolor(): void;
}

export function familyMenu(rows: Entry[], refit: () => void): FamilyMenu {
  const rail = h('div', 'family-rail');
  const families: Family[] = [];
  const owner = new Map<string, Family>();
  const entries = new Map(rows.map(row => [row.id, row]));
  let selected: string | undefined, open: Family | undefined;
  let ink = '#f6badd';
  const picture = (f: Family, entry: Entry) => {
    const label = entry.el.querySelector('button.main')?.getAttribute('aria-label');
    if (!label || f.art.dataset.label === label) return;
    f.art.dataset.label = label;
    drawFamilyArt(f.art, label, ink);
  };
  function expand(f?: Family) {
    open = f;
    for (const group of families) {
      group.body.hidden = group !== f;
      group.head.setAttribute('aria-expanded', String(group === f));
      group.head.classList.toggle('holds', group !== f && owner.get(selected ?? '') === group);
    }
    if (f) picture(f, f.remembered);
    refit();
  }
  for (const [name, ids] of Object.entries(FAMILIES)) {
    const members = ids.flatMap((id: string) => entries.get(id) || []);
    if (!members.length) continue;
    const head = h('button', 'family-name', name);
    head.type = 'button';
    head.dataset.family = name;
    const art = h('canvas', 'family-art');
    art.setAttribute('aria-hidden', 'true');
    const body = h('div', 'family-choices', art);
    body.id = 'family-sound-' + name;
    body.setAttribute('role', 'list');
    body.setAttribute('aria-label', name);
    head.setAttribute('aria-controls', body.id);
    const group: Family = {head, body, art, remembered: members[0]};
    families.push(group);
    head.onclick = () => {
      if (open === group) { expand(); return; }
      expand(group);
      // A heading may have moved as the preceding family closed.
      requestAnimationFrame(() => {
        if (group !== open || !head.offsetHeight) return;
        const scroller = rail.closest('.scroll');
        if (scroller && head.getBoundingClientRect().top < scroller.getBoundingClientRect().top) {
          head.scrollIntoView({block: 'nearest'});
        }
      });
    };
    for (const item of members) {
      owner.set(item.id, group);
      body.append(item.el);
    }
    rail.append(h('div', 'family-group', head, body));
  }
  // A later instrument with no family still has its original button.
  for (const item of rows) if (!owner.has(item.id)) rail.append(item.el);
  rail.addEventListener('keydown', e => {
    const target = e.target as HTMLElement;
    const group = families.find(f => f.head === target);
    if (group && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault(); e.stopPropagation();
      if (!e.repeat) group.head.click();
    } else if (group && e.key === 'ArrowRight') {
      e.preventDefault(); e.stopPropagation();
      if (group !== open) expand(group);
      group.body.querySelector<HTMLButtonElement>('button.main:not(:disabled)')?.focus();
    } else if (e.key === 'ArrowLeft' && open) {
      if (group === open) {
        e.preventDefault(); e.stopPropagation(); expand();
      } else if (open.body.contains(target)) {
        e.preventDefault(); e.stopPropagation(); open.head.focus();
      }
    }
  });
  function reveal(id: string) {
    const f = owner.get(id);
    if (f && open !== f) expand(f);
  }
  return {
    el: rail, reveal,
    sync(id) {
      // A closed family stays closed through routine refreshes of the same instrument.
      if (id === selected) return;
      selected = id;
      const group = owner.get(id);
      if (group) group.remembered = entries.get(id)!;
      if (families.length) expand(group || open || families[0]);
    },
    recolor() {
      const color = getComputedStyle(rail).getPropertyValue('--deal-on').trim();
      if (color && color !== ink) {
        ink = color;
        for (const f of families) delete f.art.dataset.label;
        if (open) picture(open, open.remembered);
      }
    },
  };
}

// Sound also includes the player's library folders in arrow navigation.
export function navigateFamilies(list: HTMLElement, e: KeyboardEvent): void {
  if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)) return;
  const buttons = [...list.querySelectorAll<HTMLButtonElement>('.sound-folder, .family-name, .kit-row > button.main:not(:disabled)')]
    .filter(b => b.getClientRects().length);
  const at = buttons.indexOf(e.target as HTMLButtonElement);
  if (at < 0) return;
  const to = e.key === 'ArrowDown' ? Math.min(buttons.length - 1, at + 1) : e.key === 'ArrowUp' ? Math.max(0, at - 1) : e.key === 'Home' ? 0 : buttons.length - 1;
  e.preventDefault(); e.stopPropagation();
  buttons[to].focus();
  buttons[to].scrollIntoView({block: 'nearest'});
}
