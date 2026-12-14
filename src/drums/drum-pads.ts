/* The drum pads on the computer keys: the piano's letters, in their order, one per voice (rust/src/computer_keys.rs
   BINDINGS: A W S E D F T G Y H U J). One per window, played while the keys play the drums (src/input/keys-target.ts),
   whether the drum panel is docked here, floating in its own window, or closed. The panel, while it is mounted in this
   window, lends its own choices (the voice's last velocity, its record quantize); without it a pad plays at the default
   velocity and the stored record quantize (note.drums-quantize.v1, which the panel writes).

   A pad's keydown plays it (⇧: full velocity; ⌥: the letter's key position, erasing while recording); a repeat, or a
   pad already held, plays nothing. Its keyup ends it only if the pads started it, so a piano note held from before the
   switch flipped still ends on the page as its key comes up. */
import type {DrumClient} from './drum-client.js';
import type {DrumQuantize} from '../platform/protocol.generated.js';
import {VOICES, PADS, DEFAULT_VELOCITY} from './drum-model.js';
import {NoteStorage} from '../core/storage.js';

/** The piano keys' order (rust/src/computer_keys.rs BINDINGS), one per voice. */
export const PAD_KEYS: readonly string[] = ['a', 'w', 's', 'e', 'd', 'f', 't', 'g', 'y', 'h', 'u', 'j'];
const PAD_CODES = PAD_KEYS.map(k => 'Key' + k.toUpperCase());
const QUANTIZE: readonly DrumQuantize[] = ['off', 'sixteenth', 'thirtySecond', 'triplet'];

/** The voice a key plays: its letter, or (⌥ held, or a key that is not a letter) its key position; −1: no pad. */
export function padVoice(e: Pick<KeyboardEvent, 'key' | 'code' | 'altKey'>): number {
  const key = typeof e.key === 'string' ? e.key.toLowerCase() : '';
  const letter = e.altKey ? PAD_CODES.indexOf(e.code) : PAD_KEYS.indexOf(key);
  const voice = letter >= 0 ? letter : PAD_CODES.indexOf(e.code) >= 0 && !/^[a-z]$/.test(key) ? PAD_CODES.indexOf(e.code) : -1;
  return voice < VOICES ? voice : -1;
}

/** What the mounted panel lends the pads. */
export interface DrumPadSource {
  velocity(voice: number): number;
  quantize(): DrumQuantize;
}
export interface DrumPads {
  /** A keydown it plays, or a keyup of a pad it started: true (the key goes no further). */
  key(event: KeyboardEvent): boolean;
  /** No keyup will come (the window lost focus): nothing is held. */
  reset(): void;
  /** The panel's choices while it is mounted; returns the release. */
  use(source: DrumPadSource): () => void;
  readonly held: ReadonlySet<number>;
}

export function createDrumPads(client: () => DrumClient): DrumPads {
  const held = new Set<number>();
  let source: DrumPadSource | null = null;
  const storedQuantize = (): DrumQuantize => {
    const q = NoteStorage.readText('drumsQuantize') as DrumQuantize | null;
    return q && QUANTIZE.includes(q) ? q : 'sixteenth';
  };
  return {
    held,
    key(e) {
      if (e.type === 'keyup') {
        // Whichever of its two readings the pads hold (the letter, or the key position).
        const key = typeof e.key === 'string' ? e.key.toLowerCase() : '';
        for (const voice of [padVoice(e), PAD_KEYS.indexOf(key), PAD_CODES.indexOf(e.code)]) if (voice >= 0 && held.delete(voice)) return true;
        return false;
      }
      if (e.type !== 'keydown' || e.metaKey || e.ctrlKey) return false;
      const voice = padVoice(e);
      if (voice < 0) return false;
      if (e.repeat || held.has(voice)) return true;
      held.add(voice);
      const velocity = e.shiftKey ? 1 : source ? source.velocity(voice) : DEFAULT_VELOCITY;
      client().hit(PADS[voice], velocity, {quantize: source ? source.quantize() : storedQuantize(), strength: 1, erase: e.altKey});
      return true;
    },
    reset() { held.clear(); },
    use(next) {
      source = next;
      return () => { if (source === next) source = null; };
    },
  };
}
