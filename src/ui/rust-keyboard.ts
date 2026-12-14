/* DOM projection of the shared Rust keyboard layout. The normalizer remains
   authoritative for transposition, and music.noteName for the visible C labels.
   Each build owns a transient immutable layout: nested builds and host failures
   cannot overwrite or leak it. No Rust resources survive between view calls. */
import type {KeyboardView, KeyboardViewFactory, KeyboardViewHost, KeyElement} from './keyboard.js';
import {OCTAVE_MIN, OCTAVE_MAX, ONE_OCTAVE_BELOW} from './keyboard.js';
import {noteName} from '../core/music.js';

export interface RustKeyboardViewCore {
  note_keyboard_view_version(): number;
  note_keyboard_view_limit(index: number): number;
  note_keyboard_view_new(low: number, width: number): number;
  note_keyboard_view_free(id: number): void;
  note_keyboard_view_live(): number;
  note_keyboard_view_layout(id: number, field: number): number;
  note_keyboard_view_key(id: number, index: number, field: number): number;
  note_keyboard_view_pc(pitch: number): number;
  note_keyboard_view_octave(pitch: number): number;
  note_keyboard_view_spoken(index: number, byte: number): number;
  note_keyboard_view_shift(base: number, delta: number): number;
  note_keyboard_view_dim(locked: number, index: number): number;
  note_keyboard_view_level(velocity: number): number;
}
const FUNCTIONS = ['note_keyboard_view_version', 'note_keyboard_view_limit', 'note_keyboard_view_new',
  'note_keyboard_view_free', 'note_keyboard_view_live', 'note_keyboard_view_layout', 'note_keyboard_view_key',
  'note_keyboard_view_pc', 'note_keyboard_view_octave', 'note_keyboard_view_spoken', 'note_keyboard_view_shift',
  'note_keyboard_view_dim', 'note_keyboard_view_level'] as const;
export function readRustKeyboardViewCore(exports: WebAssembly.Exports): RustKeyboardViewCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust keyboard view is missing ' + name);
  const core = exports as unknown as RustKeyboardViewCore;
  if (core.note_keyboard_view_version() !== 1 || core.note_keyboard_view_limit(0) !== OCTAVE_MIN
    || core.note_keyboard_view_limit(1) !== OCTAVE_MAX || core.note_keyboard_view_limit(2) !== ONE_OCTAVE_BELOW) {
    throw new Error('Rust keyboard view has an unsupported ABI; rebuild the website.');
  }
  return core;
}
export interface RustKeyboardView extends KeyboardView { readonly backend: 'rust' }

export function createRustKeyboardViewBackend(exports: WebAssembly.Exports): KeyboardViewFactory {
  const core = readRustKeyboardViewCore(exports);
  const spoken: string[] = [];
  for (let index = 0; index < 12; index++) {
    let word = '';
    for (let byte = 0; ; byte++) {
      const code = core.note_keyboard_view_spoken(index, byte);
      if (!code) break;
      word += String.fromCharCode(code);
    }
    spoken.push(word);
  }
  function name(el: KeyElement, pitch: number, first: boolean): void {
    el.setAttribute('role', 'button');
    el.setAttribute('aria-label', spoken[core.note_keyboard_view_pc(pitch)] + ' ' + core.note_keyboard_view_octave(pitch));
    el.tabIndex = first ? 0 : -1;
    el.setAttribute('aria-pressed', 'false');
  }
  const membershipIndex = (value: unknown): number => typeof value === 'number' ? value : NaN;
  return (host: KeyboardViewHost): RustKeyboardView => {
    const keys = new Map<number, KeyElement>();
    const n = host.normalizer;
    const make = (): KeyElement => host.document.createElement('div') as KeyElement;
    function applyScaleDim(): void {
      const lock = host.settings().scaleMode === 'scale', scalePcs = n.scalePcs;
      keys.forEach((el, midi) => {
        // Preserve indexOf receiver, lookup and short-circuit evaluation. A
        // supplied normalizer may expose observable membership callbacks.
        el.classList.toggle('out', !!core.note_keyboard_view_dim(Number(lock), lock ? membershipIndex(scalePcs.indexOf(core.note_keyboard_view_pc(midi))) : 0));
      });
    }
    function buildPitchGuide(): void {
      const lines = host.document.getElementById('guide-lines') as {innerHTML: string} | null;
      if (lines) lines.innerHTML = '';
    }
    function rebuildScale(): void {
      n.rebuild();
      applyScaleDim();
      buildPitchGuide();
      host.keyChanged();
    }
    function build(): void {
      const low = host.settings().octaveBase;
      const layout = core.note_keyboard_view_new(low, host.viewportWidth());
      if (!layout) throw new RangeError('Rust keyboard could not construct a finite progressing layout.');
      try {
        const high = core.note_keyboard_view_layout(layout, 0);
        n.setKeys(low, high);
        const down = host.document.getElementById('oct-down') as {disabled: boolean} | null;
        const up = host.document.getElementById('oct-up') as {disabled: boolean} | null;
        if (down) down.disabled = !!core.note_keyboard_view_layout(layout, 1);
        if (up) up.disabled = !!core.note_keyboard_view_layout(layout, 2);
        const container = host.document.getElementById('keys') as {innerHTML: string; appendChild(child: unknown): unknown};
        container.innerHTML = '';
        keys.clear();
        const count = core.note_keyboard_view_layout(layout, 3);
        for (let index = 0; index < count; index++) {
          const midi = core.note_keyboard_view_key(layout, index, 0);
          const black = !!core.note_keyboard_view_key(layout, index, 1);
          const el = make();
          el.className = black ? 'key black-key' : 'key white-key';
          el.dataset.midi = String(midi);
          el.dataset.pitch = String(n.transpose(midi));
          const left = core.note_keyboard_view_key(layout, index, 2), width = core.note_keyboard_view_key(layout, index, 3);
          el.style.left = black ? left + '%' : 'calc(' + left + '% + 1px)';
          el.style.width = black ? width + '%' : 'calc(' + width + '% - 2px)';
          if (core.note_keyboard_view_key(layout, index, 4)) {
            const label = host.document.createElement('span') as KeyElement;
            label.className = 'key-label';
            label.textContent = noteName(n.transpose(midi));
            el.appendChild(label);
          }
          name(el, n.transpose(midi), !!core.note_keyboard_view_key(layout, index, 5));
          container.appendChild(el);
          keys.set(n.transpose(midi), el);
        }
        host.held().forEach((note, midi) => {
          note.keyEl = keys.get(midi) || null;
          if (note.keyEl) { (note.keyEl as KeyElement).classList.add('pressed'); (note.keyEl as KeyElement).setAttribute('aria-pressed', 'true'); }
        });
        rebuildScale();
      } finally { core.note_keyboard_view_free(layout); }
    }
    function shiftOctave(delta: number): void {
      const settings = host.settings();
      const next = core.note_keyboard_view_shift(settings.octaveBase, delta);
      if (next === settings.octaveBase) return;
      host.releaseAll();
      settings.octaveBase = next;
      host.save();
      build();
      host.prepare();
    }
    return {
      backend: 'rust', build, rebuildScale, shiftOctave, keys,
      keyBounds(pitch) { const el = keys.get(pitch); return el && el.getBoundingClientRect(); },
      destination: {
        name: 'keys',
        lightOn(note, event) {
          const el = keys.get(event.midi);
          if (el) {
            el.classList.add('pressed');
            el.setAttribute('aria-pressed', 'true');
            el.style.setProperty('--pressed-level', core.note_keyboard_view_level(event.velocity).toFixed(2));
          }
          note.keyEl = el;
        },
        lightOff(note) { if (note.keyEl) { (note.keyEl as KeyElement).classList.remove('pressed'); (note.keyEl as KeyElement).setAttribute('aria-pressed', 'false'); } },
      },
    };
  };
}
