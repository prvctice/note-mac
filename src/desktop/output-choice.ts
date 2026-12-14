// The audio output NOTE chose last, and its Buffer step, kept across launches (note.output-device.v1,
// note.output-buffer.v1). The engine owns the output and opens the system default at the default step (256) at start;
// this main-window owner remembers every change of the engine's selected output and step (Settings → Audio, or the
// native chooser) and asks for the remembered ones once, on connect. A device that is gone (an interface unplugged) is
// let go quietly: NOTE stays on what it opened, and the choice is kept for next time. A saved step that is not a step
// reads as the default.
import {NoteStorage} from '../core/storage.js';
import {desktop, panelWindow, subscribe, desktopSelectOutput, desktopSetBuffer, desktopCanOpenDevice} from './client.js';
import type {DesktopSnapshot} from './protocol.js';

/** The Buffer steps, each its size at 44.1 and 48 kHz (rust/native-audio/src/device.rs BUFFER_STEPS). */
export const BUFFER_STEPS = [128, 256, 512, 1024] as const;
export const DEFAULT_BUFFER = 256;
/** The frames a step asks for at `rate`: the same milliseconds at any rate (device.rs buffer_frames_for). */
export function bufferFrames(step: number, rate: number): number {
  const want = Math.ceil(step * Math.max(1, rate) / 48000);
  return Math.min(4096, Math.max(64, 2 ** Math.ceil(Math.log2(want))));
}

/** The remembered choice: a device id, '' for the system default, null when none was ever made. */
export function rememberedOutput(): string | null { return NoteStorage.readText('outputDevice'); }
/** The remembered Buffer step; the default when none was made or what is stored is not a step. */
export function rememberedBuffer(): number {
  const n = Number(NoteStorage.readText('outputBuffer'));
  return (BUFFER_STEPS as readonly number[]).includes(n) ? n : DEFAULT_BUFFER;
}

let connected = false;
/** Start remembering (the main window, once). */
export function connectOutputChoice(o: {select?: (id: string | null) => Promise<unknown>; buffer?: (step: number) => Promise<unknown>} = {}): void {
  if (connected || !desktop || panelWindow) return;
  connected = true;
  const select = o.select || desktopSelectOutput, buffer = o.buffer || desktopSetBuffer;
  // undefined until the first output state is read; then the engine's selection and step as last seen.
  let seen: string | null | undefined, seenBuffer: number | undefined, asked = false;
  subscribe((s: DesktopSnapshot) => {
    const output = s.output;
    // Read once the session can open a device, and never mid-switch (the selection is settled only after).
    if (!output || output.changing || !desktopCanOpenDevice()) return;
    const now = output.deviceId ?? null, step = output.buffer;
    if (seen === undefined) {
      seen = now; seenBuffer = step;
      if (asked) return;
      asked = true;
      const wanted = rememberedOutput(), wantedBuffer = rememberedBuffer();
      // The device first, then the step on it (each reopens the output; one at a time).
      void (async () => {
        if (wanted != null && (wanted || null) !== now) await select(wanted || null).catch(() => {});   // unplugged, or refused: stay on what is open
        if (wantedBuffer !== step) await buffer(wantedBuffer).catch(() => {});
      })();
      return;
    }
    if (now !== seen) { seen = now; NoteStorage.write('outputDevice', now ?? ''); }
    if (step !== seenBuffer) { seenBuffer = step; NoteStorage.write('outputBuffer', String(step)); }
  });
}
