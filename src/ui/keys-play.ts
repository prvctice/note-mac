/* The "Keys play" switch: what the computer keys play (src/input/keys-target.ts owns the value), as a kit selector
   (src/ui/kit.ts): its printed label, then two keys in a group, the instrument's
   real name ("Electric piano") and Drums, the chosen one a solid block. The instrument lights in the deal's on ink;
   Drums lights in the shown pattern's poster ink with its pair letters, flat. Pressing a key (or an arrow, as any
   radiogroup) is the only way, with ⌘K, the keys change what they play.

   It shows in the drum panel's settings (drum-machine.ts), in either window; each copy follows the one value, so they
   never disagree. Motion: the kit's plate glides over
   --note-dur-glide; reduced motion keeps the swap and drops the travel. */
import {KEYS_SHORTCUT, type KeysTarget, type KeysTargetState} from '../input/keys-target.js';
import {selector, dealKit, COLORS, type Option} from './kit.js';

export interface KeysPlayOptions {
  document: Document;
  target: KeysTargetState;
  /** The active pattern's poster ink and its pair; null: none yet (Drums lights in the deal's on ink). */
  ink?(): {ink: string; pair: string} | null;
  /** Hear the ink change (the pattern chosen); returns the release. */
  onInk?(fn: () => void): () => void;
  /** Extra classes (the panel's). */
  className?: string;
}
export interface KeysPlaySwitch {
  readonly el: HTMLElement;
  sync(): void;
  dispose(): void;
}

const NAMES: Record<KeysTarget, string> = {instrument: 'the instrument', drums: 'the drums'};

export function createKeysPlay(o: KeysPlayOptions): KeysPlaySwitch {
  const doc = o.document, target = o.target;
  const el = doc.createElement('div');
  el.className = 'keys-play kit' + (o.className ? ' ' + o.className : '');
  el.setAttribute('role', 'group'); el.setAttribute('aria-label', 'Keys play');
  dealKit(el);
  const label = doc.createElement('span'); label.className = 'keys-play-label'; label.textContent = 'Keys play';
  // The options are this switch's own: the instrument's name and Drums' ink change in place (kit selector keeps them).
  const options: Option<KeysTarget>[] = [{value: 'instrument', label: target.instrument || 'Instrument'}, {value: 'drums', label: 'Drums'}];
  const group = selector<KeysTarget>({label: 'Keys play', options, compact: true, value: () => target.target,
    choose(to) { target.set(to); }});
  const radios = [...group.el.querySelectorAll<HTMLButtonElement>('[role=radio]')];
  const buttons: Record<KeysTarget, HTMLButtonElement> = {instrument: radios[0], drums: radios[1]};
  for (const to of ['instrument', 'drums'] as const) { buttons[to].classList.add('keys-play-word'); buttons[to].dataset.target = to; }
  el.append(label, group.el);

  function sync(): void {
    const now = target.target, name = target.instrument || 'Instrument';
    const word = buttons.instrument.querySelector('.kit-label');
    if (word && word.textContent !== name) { word.textContent = name; options[0].label = name; }
    el.dataset.target = now;
    const ink = o.ink?.() ?? null, drums = options[1], b = buttons.drums;
    // Drums lights in the pattern's ink (its letters in the pattern's own pair); its label stays printed until lit.
    if (ink) {
      el.style.setProperty('--keys-ink', ink.ink); el.style.setProperty('--keys-pair', ink.pair);
      drums.ink = ink.ink; b.style.setProperty('--kit-ink', ink.ink); b.style.setProperty('--kit-ink-pair', ink.pair);
    } else {
      el.style.removeProperty('--keys-ink'); el.style.removeProperty('--keys-pair');
      drums.ink = undefined; b.style.removeProperty('--kit-ink'); b.style.removeProperty('--kit-ink-pair');
    }
    for (const to of ['instrument', 'drums'] as const) {
      const on = to === now, k = buttons[to];
      k.classList.toggle('on', on);
      k.title = on ? 'The keys play ' + (to === 'drums' ? NAMES.drums : name) + ' (' + KEYS_SHORTCUT + ' switches)'
        : 'Play ' + (to === 'drums' ? NAMES.drums : name) + ' on the keys (' + KEYS_SHORTCUT + ')';
    }
    group.sync();
    // The plate takes Drums' ink from its option; the pair it prints in is the pattern's own.
    const plate = group.el.querySelector<HTMLElement>(':scope > .plate');
    if (plate && now === 'drums' && ink) plate.style.setProperty('--kit-ink-pair', ink.pair);
  }
  const unsubscribe = target.subscribe(() => sync());
  const unInk = o.onInk?.(() => sync()) ?? (() => {});
  sync();
  el.addEventListener(COLORS, () => sync());
  return {
    el, sync,
    dispose() { unsubscribe(); unInk(); el.remove(); },
  };
}
