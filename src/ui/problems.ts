/* What goes wrong by itself in the app, told in the main window (notify.ts): work not being saved, the output or a
   controller lost, a sample or an effect a song is missing, a backup that failed. Each part of the native side publishes
   its state; what it means is src/desktop/problem-words.ts. What a person can do nothing about stays in the log. */
import {desktopSave} from '../desktop/client.js';
import {storageProblems, type StorageWords} from '../desktop/problem-words.js';
import {attention, ended, risk, messages, toast, dismiss} from './notify.js';
import {formsText} from './message-line.js';
import type {DesktopSnapshot} from '../desktop/protocol.js';

/** Told once per change of `value`; the first one counts (a song opened at launch says what it misses). */
function changes<T>(tell: (value: T, before: T | null) => void): (value: T) => void {
  let last: T | null = null;
  return value => { if (value === last) return; const before = last; last = value; tell(value, before); };
}

export function connectProblems(subscribe: (fn: (state: DesktopSnapshot) => void) => unknown, win: Window): void {
  // Saving. While NOTE tries again nothing is known yet, so the line stays as it is.
  const tryAgain = {label: 'Try again', run: () => desktopSave().catch(() => {})};
  const saving = (key: string, tell: typeof risk) => {
    let said = '';
    return (w: StorageWords | null, pending: boolean) => {
      if (w ? w.text === said : !said || pending) return;
      said = w?.text ?? '';
      if (w) tell(key, w.text, {log: w.log, action: w.retry ? tryAgain : null}); else ended(key);
    };
  };
  const song = saving('song-saving', risk), settings = saving('settings-saving', (key, text, o) => attention(key, text, {...o, ongoing: true}));

  // The output lost: until sound is on again (its return is news: app.ts).
  const output = changes<string | null>(lost => {
    if (lost) attention('output', formsText(lost, 'Sound is off'), {ongoing: true, log: 'the audio output was lost'}); else ended('output');
  });

  // A controller unplugged while it played, each on its own line. One that was never there says nothing.
  const lost = new Set<string>();
  // One plugged in while NOTE runs says so once, as news; what was already there says nothing.
  let seen: Set<number> | null = null;
  const midi = ({midi}: DesktopSnapshot) => {
    if (seen) for (const input of midi.inputs) if (input.arrived && !seen.has(input.handle)) {
      const name = input.name || 'MIDI keyboard';
      toast(name + ' connected', {key: 'controller-on:' + name});
    }
    seen = new Set(midi.inputs.map(i => i.handle));
    const waiting = new Set(midi.waiting.map(d => d.name || 'MIDI keyboard'));
    for (const name of lost) if (!waiting.has(name)) { lost.delete(name); ended('controller:' + name); }
    for (const name of waiting) if (!lost.has(name)) {
      lost.add(name);
      dismiss('controller-on:' + name);
      attention('controller:' + name, name + ' disconnected', {log: 'a MIDI controller disconnected'});
    }
  };

  const missing = changes<string | null>(text => {
    if (text && /can[’']t be found, so its pad/.test(text)) attention('drum-sound', formsText(text, 'A drum sound can’t be found'), {log: 'a drum sound is missing'});
  });
  // The mixer's own panel tells what was refused there (mixer-rack.ts).
  const effects = changes<string | null>(text => {
    if (text && !messages.all.some(m => m.key === 'mixer-rack' && Date.now() - m.at < 3000)) attention('effects', formsText(text, 'Some effects can’t play'), {log: 'a strip’s effects could not play'});
  });
  // Which key listens to which track is a sound designer's matter, and stays in its page.
  const sound = changes<string | null>(text => {
    if (!text || /cannot hear the track it listens to/.test(text)) return;
    if (/^A mixer setting/.test(text)) attention('mixer', formsText(text, 'A mixer setting could not be applied'), {log: 'a mixer setting could not be applied'});
    else attention('sound', formsText('Part of this song’s sound could not be loaded. The rest plays as before.', 'Part of this song’s sound is missing'), {log: 'part of a song’s sound could not be loaded'});
  });

  subscribe(state => {
    const w = storageProblems(state.storage), {pending} = state.storage;
    song(w.song, pending); settings(w.song ? null : w.settings, pending && !w.song);
    output(state.output?.error ? state.output.notice ?? state.output.error : null);
    midi(state);
    missing(state.drumSamples?.notice ?? null);
    effects(state.racks?.notice ?? null);
    sound(state.soundFields?.notice ?? null);
  });

  // The day's backup (src-tauri/src/update.rs keep_daily_backups), which the native side logs itself.
  win.addEventListener('note-backup', event => {
    const {failed, space} = (event as CustomEvent<{failed: boolean; space: boolean}>).detail;
    if (!failed) ended('backup');
    else attention('backup', space ? formsText('The daily backup failed. There is not enough free disk space.', 'Backup failed: not enough space')
      : formsText('The daily backup failed. NOTE tries again by itself.', 'Backup failed'), {log: null});
  });
}
