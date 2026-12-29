/* Says on the main screen that the sound is breaking up, for as long as it is, with a key for the next larger buffer where
   one would help, and once after a take that may have a gap (notify.ts attention). When to say it is
   src/core/dropouts.ts. */
import {createDropoutWatch, type DropoutSnapshot} from '../core/dropouts.js';
import {desktopSetBuffer} from '../desktop/client.js';
import {BUFFER_STEPS} from '../desktop/output-choice.js';
import {alert, attention, ended} from './notify.js';
import {formsText} from './message-line.js';

const KEY = 'dropouts', UP = 'Sound is breaking up';

export function connectDropoutNotice(subscribe: (fn: (s: DropoutSnapshot) => void) => unknown): void {
  const watch = createDropoutWatch(BUFFER_STEPS[BUFFER_STEPS.length - 1]);
  let shown = '';
  subscribe(state => {
    const {breaking, gap} = watch.accept(state, performance.now());
    // The buffer stays as it is while a take records from the audio input (Settings → Audio says the same).
    const next = breaking === 'buffer' && state.audioTracks?.recording == null ? BUFFER_STEPS.find(step => step > (state.output?.buffer ?? 0)) ?? null : null;
    const now = breaking ? breaking + next : '';
    if (now !== shown) {
      shown = now;
      if (!breaking) ended(KEY);
      else attention(KEY, breaking === 'buffer' ? UP : formsText(UP + '. Close other busy apps.', UP), {ongoing: true, log: 'the sound is breaking up',
        action: next == null ? null : {label: 'Larger buffer', run: () => desktopSetBuffer(next).catch(error => { void alert(String((error as Error)?.message ?? error)); throw error; })}});
    }
    if (gap) attention('take-gap', formsText('The take may have a gap. Play it back to check.', 'The take may have a gap'), {ms: 8000, log: 'a take may have a gap'});
  });
}
