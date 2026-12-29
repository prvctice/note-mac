/* The native side says what went wrong in one plain string per part (storage's error, the audio tracks' notice). Here each
   becomes a message: its level, its words and what the app's log says of it, which never names a song, a recording or a
   file. Pure; src/ui/problems.ts and src/ui/audio-track-ui.ts tell them. */
import {formsText} from '../ui/message-line.js';
import type {Level} from '../core/messages.js';

export interface Problem {
  level: Exclude<Level, 'news'>;
  key: string;
  text: string;
  log: string;
  /** It goes on until its notice does. */
  ongoing?: boolean;
  ms?: number;
}

/** What to say of a system error: the reasons a person can do something about, in plain words; else ''. */
export function reasonOf(error: string): string {
  if (/no space left|os error 28\b|disk is full|not enough (free )?disk space/i.test(error)) return 'The drive is full.';
  if (/permission denied|not permitted|read-only|os error (1|13|30)\b/i.test(error)) return 'NOTE is not allowed to write to the drive.';
  return '';
}
const joined = (said: string, reason: string) => reason ? said + ' ' + reason : said;

export interface StorageWords { text: string; log: string; retry: boolean }
/** What storage says of the song and of the settings (rust/native-window persistence.rs combined_status: a line each).
    The song's are work at risk; settings alone are not. */
export function storageProblems(storage: {label: string; error: string | null; canRetry: boolean}): {song: StorageWords | null; settings: StorageWords | null} {
  const out: {song: StorageWords | null; settings: StorageWords | null} = {song: null, settings: null};
  for (const line of (storage.error ?? '').split('\n').filter(Boolean)) {
    const settings = /^(Preferences:|Your settings)/.test(line), what = settings ? 'settings' : 'song';
    if (out[what]) continue;
    // Held over music that was there first: only clearing loads it, so there is nothing to try again.
    if (/^Your saved song is waiting/.test(line)) out.song = {text: formsText(line, 'Your saved song is waiting. Clear all to load it.', 'Your saved song is waiting'), log: 'the saved song waits: there was music before it loaded', retry: false};
    else if (/could not be read just now/.test(line)) out[what] = {text: 'Your saved ' + (settings ? 'settings are' : 'work is') + ' not read yet', log: 'the saved ' + what + ' could not be read', retry: true};
    else if (/^Your (latest change|song is too big)/.test(line)) out[what] = {text: formsText(line, 'Your song is not being saved'), log: 'the song could not be saved as it is', retry: storage.canRetry};
    else {
      const said = settings ? 'Your settings are not being saved' : 'Your song is not being saved', reason = reasonOf(line);
      out[what] = {text: reason ? formsText(said + '. ' + reason, said) : said, log: 'the ' + what + (settings ? ' are' : ' is') + ' not being saved' + (reason ? ': ' + reason : ''), retry: storage.canRetry};
    }
  }
  return out;
}

const once = (key: string, text: string, log: string, ms?: number): Problem => ({level: 'attention', key, text, log, ms});
/** An audio-track notice that needs the person (rust/native-audio audio_tracks.rs), or null: any other answers something
    they just asked for, and is told as a refusal. */
export function audioProblem(notice: string): Problem | null {
  const failed = /^(The take could not be recorded|This take is not being recorded)[:.]\s*(.*)$/s.exec(notice);
  if (failed) {
    const reason = reasonOf(failed[2]) || (/os error/.test(failed[2]) ? '' : failed[2]);
    return {level: 'risk', key: 'recording', text: formsText(joined(failed[1] + '.', reason), failed[1]), log: 'a take was not recorded' + (reasonOf(failed[2]) && ': ' + reasonOf(failed[2]))};
  }
  if (/hears only silence/.test(notice)) return {...once('audio-input', formsText(notice, 'NOTE hears only silence from this input'), 'the audio input is silent'), ongoing: true};
  if (/^Recording stopped after a problem/.test(notice)) return once('take', formsText(notice, 'Recording stopped after a problem'), 'recording stopped after a problem; the take was kept');
  if (/^The disk fell behind while recording/.test(notice)) return once('take-gap', formsText(notice, 'The take may have a gap'), 'the disk fell behind while recording', 8000);
  if (/^The audio input disconnected/.test(notice)) return once('audio-input', formsText(notice, 'The audio input disconnected'), 'the audio input disconnected');
  if (/^There is too much recorded audio/.test(notice)) return once('audio-room', formsText(notice, 'Too much recorded audio to play'), 'too much recorded audio is loaded');
  if (/^A take could not (start|load|be loaded)/.test(notice)) return once('take-silent', formsText(notice, 'A take could not be played'), 'a take could not be played');
  if (/timing notes could not be saved/.test(notice)) return once('take-notes', formsText(notice, 'The take’s timing was not saved'), 'a take’s timing notes could not be saved');
  if (/^The take was saved, but/.test(notice)) return once('take-silent', formsText(notice, 'The take was saved'), 'the take loader stopped');
  if (/^This take is recording, but/.test(notice)) return once('take-notes', formsText(notice, 'This take would not come back after a crash'), 'a take’s start could not be noted');
  if (/so it keeps its own\.$/.test(notice)) return once('take-tempo', formsText(notice, 'A take keeps its own tempo'), 'a take could not be fitted to the tempo');
  if (/ (was|were) not added: the song changed\.$/.test(notice)) return once('audio-import', notice, 'files were not added: the song changed');
  return null;
}
