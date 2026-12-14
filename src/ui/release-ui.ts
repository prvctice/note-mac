/* Keyboard navigation for menus and popovers; all playing controls remain reachable. Also About, the take player's
   layer, Enter/Space on a focused key and the tempo readout's arrows. src/app.ts makes it last (createNavigation). */
import {createKeyActivation} from '../input/key-activation.js';
import type {Instrument, Parts} from '../core/instrument.js';
import {dealKit, icon} from './kit.js';

/** The take player tells its layer it opened or closed (src/ui/takes-shelf.ts, through main.ts's take view). */
export interface NotePlayer { changed(): void }
export interface NavigationOptions {
  instrument: Pick<Instrument, 'inputReady' | 'ensureAudio' | 'tempo' | 'setTempo'>;
  parts: Pick<Parts, 'layers' | 'bus'>;
  /** The NOTE mark opens this instead of About (the website: src/ui/web-about.ts, which wires the mark itself). */
  about?: 'elsewhere';
}

/** Returns the take player's layer hook; null on a page without About (only the focus rings are wired then). */
export function createNavigation({instrument: app, parts: {layers, bus}, about: aboutElsewhere}: NavigationOptions): NotePlayer | null {
  // Playing notes is not keyboard navigation: only the keys that move focus (Tab, arrows,
  // Home, End, Esc) show focus rings, also after a click. Pointer input clears them again
  // before menu code moves focus programmatically.
  const NAVIGATION = ['Tab', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'Escape', 'PageUp', 'PageDown'];
  document.addEventListener('keydown', event => {
    if (NAVIGATION.includes(event.key) && !event.metaKey && !event.ctrlKey) document.body.classList.add('keyboard-navigation');
  }, true);
  document.addEventListener('pointerdown', () => document.body.classList.remove('keyboard-navigation'), true);
  const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
  if (!$('about-toggle')) return null;
  // About: a modal dialog over everything (it handles its own Esc); while it is up it is the panel in front.
  const about = $<HTMLDialogElement>('about-dialog');
  const aboutLayer = layers.register({id: 'about', el: about, isOpen: () => about.open, close: () => about.close(), exclusive: false, escape: false, panel: () => 'about'});
  if (!aboutElsewhere) $('about-toggle').addEventListener('click', () => { about.showModal(); aboutLayer.changed(); });
  // A kit sheet (kit.css, release.css): the page's deal on it, its close the kit's close key.
  dealKit(about);
  const close = $('about-close'); if (!close.querySelector('.kit-icon')) close.append(icon('close', close));
  close.addEventListener('click', () => about.close());
  about.addEventListener('click', event => {
    const bounds = about.getBoundingClientRect();
    if (event.target === about && (event.clientX < bounds.left || event.clientX > bounds.right || event.clientY < bounds.top || event.clientY > bounds.bottom)) about.close();
  });
  // Keep instrument shortcuts quiet while reading; keyup still releases held notes.
  about.addEventListener('keydown', event => event.stopPropagation());
  about.addEventListener('close', () => { aboutLayer.changed(); $('about-toggle').focus({preventScroll:true}); });
  // The take player (src/ui/takes-shelf.ts opens and closes it) sits over Library without closing it; Esc closes it
  // first. Opened, focus goes in; closed with focus inside, it goes to its Close.
  const player = $('player-overlay');
  let playerWasOpen = false;
  const playerLayer = layers.register({id: 'player', el: player, isOpen: () => player.classList.contains('open'), close: () => $('player-close').click(), exclusive: false});
  const playerHook: NotePlayer = {changed() {
    playerLayer.changed();
    queueMicrotask(() => {
      const open = player.classList.contains('open'); player.inert = !open;
      if (open && !playerWasOpen) {
        const deadline = performance.now() + 1000;
        function enter() {
          if (!player.classList.contains('open')) return;
          const target = [...player.querySelectorAll<HTMLElement>('button:not(:disabled),select,input,a')].find(el => el.getClientRects().length && getComputedStyle(el).visibility === 'visible');
          if (target) { target.focus({preventScroll:true}); if (document.activeElement === target) return; }
          if (performance.now() < deadline) requestAnimationFrame(enter);
        }
        requestAnimationFrame(enter);
      }
      if (!open && playerWasOpen && player.contains(document.activeElement)) $('player-close').focus({preventScroll:true});
      playerWasOpen = open;
    });
  }};
  // Enter or Space on a focused key plays it through the note bus (src/input/key-activation.ts).
  const keys = $('keys'), activation = createKeyActivation(bus, {ready: () => app.inputReady, ensureAudio: () => app.ensureAudio()});
  keys.addEventListener('keydown',event => {
    const key = (event.target as Element).closest<HTMLElement>('[data-midi]'); if (!key) return;
    if (['ArrowLeft','ArrowRight','Home','End'].includes(event.key)) {
      event.preventDefault();
      const notes = [...keys.querySelectorAll<HTMLElement>('[data-midi]')].sort((a,b)=>Number(a.dataset.midi)-Number(b.dataset.midi));
      const i = notes.indexOf(key), next = event.key === 'Home' ? 0 : event.key === 'End' ? notes.length-1 : Math.max(0,Math.min(notes.length-1,i+(event.key==='ArrowRight'?1:-1)));
      notes.forEach(el=>el.tabIndex=-1); notes[next].tabIndex=0; notes[next].focus(); return;
    }
    if (!['Enter',' '].includes(event.key)) return;
    event.preventDefault(); if (event.repeat) return;
    activation.press(key);
  });
  keys.addEventListener('keyup',event=>{if(['Enter',' '].includes(event.key)){event.preventDefault();activation.release(event.target as Element);}});
  keys.addEventListener('focusout',event=>activation.release(event.target as Element));
  window.addEventListener('blur',()=>activation.releaseAll());
  // The tempo readout (Play → Key & tempo) is a spinbutton (its value: src/audio/click.ts): arrows step it.
  $('bpm-display').addEventListener('keydown', event => {
    if (!['ArrowUp','ArrowDown'].includes(event.key)) return;
    event.preventDefault(); app.setTempo(app.tempo + (event.key === 'ArrowUp' ? 1 : -1));
  });
  return playerHook;
}
