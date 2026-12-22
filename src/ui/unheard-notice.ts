/* Says that what the player plays cannot be heard, for as long as that is true: the reason on the Display's sound part
   (the armed track's, or the drums' while the computer keys play them), the rail's Mixer key in the attention ink with
   the reason as its name, and, when the player plays into it, one passing line. Reads the mix the page already holds;
   never changes it. */
import {unheard, songUnheard, type Mix, type StripId, type Unheard} from './unheard.js';
import {toast, dismiss} from './notify.js';
import {formsText} from './message-line.js';
import {FADER} from './kit.js';
import {trackChannel, trackLabel, tracksShown} from '../core/tracks.js';
import {stripOf, hasBeat} from '../drums/drum-model.js';
import type {Display} from './note-display.js';
import type {Instrument} from '../core/instrument.js';
import type {LooperHost} from '../record/looper-host.js';
import type {NoteBus} from '../core/note-bus.js';
import type {KeysTargetState} from '../input/keys-target.js';
import type {DesktopSnapshot} from '../desktop/protocol.js';
import type {SidePanelHost} from './side-panel.js';

/** Still playing into it this long after the line: it is said again. */
const AGAIN_MS = 20000;
/** A state that changes this soon after the player used a Mute, Solo or fader is their own doing: no line for it. */
const OWN_MS = 1500;
const OWN = '.mx-strip, .tracks-mute, .tracks-solo';
const KEY = 'unheard';

export interface UnheardOptions {
  document: Document;
  window: Window;
  bus: Pick<NoteBus, 'subscribe'>;
  instrument: Pick<Instrument, 'mixer' | 'muted'>;
  looperHost: Pick<LooperHost, 'looper' | 'subscribe'>;
  display: Pick<Display, 'set' | 'refreshIcons'>;
  keys: Pick<KeysTargetState, 'target' | 'subscribe'>;
  panels: Pick<SidePanelHost, 'shows'>;
  snapshot(): DesktopSnapshot;
  subscribe(fn: () => void): unknown;
  /** The engine takes notes now (else another line says why not). */
  canPlay(): boolean;
}

export function connectUnheard(o: UnheardOptions): void {
  const looper = () => o.looperHost.looper;
  function mix(): Mix {
    const lp = looper(), info = lp.trackInfo?.() ?? [], machine = o.snapshot().drums?.machine ?? null;
    const level = (channel: Parameters<typeof o.instrument.mixer.get>[0]) => o.instrument.mixer.get(channel).level;
    const drums = machine ? stripOf(machine) : null;
    return {
      floor: FADER.FLOOR, master: level('master'),
      tracks: Array.from({length: tracksShown(lp)}, (_, t) => ({level: level(trackChannel(t)), muted: !!lp.muted(t), soloed: !!lp.soloed(t),
        music: !!(info[t]?.layers || info[t]?.notes)})),
      drums: drums && {level: drums.level, muted: !!drums.mute, soloed: !!drums.solo, music: hasBeat(machine)},
    };
  }
  const name = (strip: StripId) => strip === 'drums' ? 'Drums' : trackLabel(looper(), strip);
  const reasonFor = (why: Unheard) => why.cause === 'muted' ? 'muted' : why.cause === 'solo' ? 'solo on' : 'no volume';
  /** The state in words: the Mixer key's name. */
  const stateOf = (why: Unheard) => why.cause === 'master' ? 'the master has no volume'
    : why.cause === 'level' ? name(why.strip) + ' has no volume'
    : why.cause === 'muted' ? name(why.strip) + ' is muted'
    : why.by.length === 1 ? name(why.by[0]) + ' is soloed, ' + name(why.strip) + ' is silent'
    : 'other tracks are soloed, ' + name(why.strip) + ' is silent';
  /** The passing line: what is wrong and how to undo it, then what is wrong alone. */
  function line(why: Unheard): string {
    const track = name(why.strip);
    if (why.cause === 'master') return formsText('The master has no volume. Raise its fader in the Mixer.', 'The master has no volume');
    if (why.cause === 'level') return formsText(track + ' has no volume. Raise its fader in the Mixer.', track + ' has no volume');
    if (why.cause === 'muted') return formsText(track + ' is muted. Turn off Mute on the track to hear it.', track + ' is muted');
    if (why.by.length > 1) return formsText('Other tracks are soloed, so ' + track + ' is silent. Turn off Solo to hear it.', track + ' is silent: solo on');
    const other = name(why.by[0]);
    return formsText(other + ' is soloed, so ' + track + ' is silent. Turn off Solo on ' + other + ' to hear both.', other + ' is soloed');
  }

  // The player's own hand on a Mute, a Solo or a fader.
  let holding = false, usedAt = -Infinity;
  const within = (e: Event) => !!(e.target as Element | null)?.closest?.(OWN);
  const used = () => { usedAt = performance.now(); };
  o.document.addEventListener('pointerdown', e => { if (within(e)) { holding = true; used(); } }, true);
  for (const type of ['pointerup', 'pointercancel']) o.window.addEventListener(type, () => { if (holding) { holding = false; used(); } }, true);
  for (const type of ['keydown', 'wheel']) o.document.addEventListener(type, e => { if (within(e)) used(); }, {capture: true, passive: true});
  const own = () => holding || performance.now() - usedAt < OWN_MS || o.panels.shows('mixer') === 'floating';

  // The line's state: which silence the armed track is in, whether it was the player's own change, when it was said.
  let current = '', held = false, saidAt = -Infinity, shown = '';
  const armedWhy = (m: Mix) => unheard(m, Math.max(0, looper().armed ?? 0));
  function sync(): Unheard | null {
    const m = mix(), armed = armedWhy(m);
    const why = o.keys.target === 'drums' ? unheard(m, 'drums') : armed;
    const next = armed ? [armed.cause, armed.strip, ...armed.by].join(' ') : '';
    if (next !== current) {
      if (current) dismiss(KEY);
      current = next; held = !!next && own(); saidAt = -Infinity;
    }
    const word = why ? reasonFor(why) : '';
    const label = why ? 'Mixer: ' + stateOf(why) : songUnheard(m) ? 'Mixer: nothing in the song can be heard' : '';
    if (word + '\n' + label !== shown) {
      shown = word + '\n' + label;
      o.display.set({silent: word});
      const button = o.document.getElementById('mixer-toggle');
      if (button) {
        if (label) { button.setAttribute('aria-label', label); button.title = label; button.dataset.unheard = ''; }
        else { button.removeAttribute('aria-label'); button.title = 'Mixer'; delete button.dataset.unheard; }
        o.display.refreshIcons();
      }
    }
    return armed;
  }

  o.bus.subscribe({name: 'unheard', request: note => {
    // The player's own notes only: the song playing says nothing.
    if (note.source === 'demo' || note.source === 'loop') return;
    const why = sync(), output = o.snapshot().output;
    // Sound off (and MIDI Only), a lost output or a stopped engine say so themselves.
    if (!why || held || o.instrument.muted || !o.canPlay() || output?.error || output?.available === false) return;
    const now = performance.now();
    if (now - saidAt < AGAIN_MS) return;
    saidAt = now;
    toast(line(why), {key: KEY, ms: 6000});
  }});
  o.looperHost.subscribe(() => { sync(); });
  o.window.addEventListener('note-mixer', () => { sync(); });
  o.subscribe(() => { sync(); });
  o.keys.subscribe(() => { sync(); });
}
