// The one list of messages (src/core/messages.ts) and what the native side's words become (src/desktop/problem-words.ts):
// levels, what is unread, a problem that ends or comes back, the log without names. Pure Node.
//   node tests/messages.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {createMessages, KEEP, REPEAT_MS} from '../src/core/messages.js';
import {audioProblem, storageProblems} from '../src/desktop/problem-words.js';
import {firstForm} from '../src/ui/message-line.js';

let clock = 1e6;
const fresh = () => createMessages(() => clock);
const problem = (key, more = {}) => ({level: 'attention', key, text: key, log: key + ' (log)', ...more});
{
  const list = fresh();
  const news = list.raise({level: 'news', text: 'Track 2 cleared'}); list.left(news);
  assert.equal(list.unread, false, 'news is never unread');
  const gap = list.raise(problem('gap')); assert.equal(list.unread, false, 'not while it is on the scene');
  list.left(gap); assert.ok(gap.place === 'gone' && gap.over && list.unread, 'a one-time problem leaves, unread');
  assert.equal(list.waiting, null);
  list.read(); assert.equal(list.unread, false, 'opening the list reads it');
  console.log('ok levels, and what is unread');
}
{
  const list = fresh(), sound = list.raise(problem('sound', {ongoing: true}));
  list.left(sound); assert.equal(list.waiting, sound, 'one that goes on waits in the strip');
  list.raise(problem('sound', {ongoing: true, text: 'still'})); assert.ok(sound.place === 'strip' && sound.text === 'still' && list.all.length === 1, 'its words change where it waits');
  list.end('sound'); assert.ok(!list.waiting && sound.over && list.unread, 'it ends by itself, and is still unread');
  clock += REPEAT_MS - 1; list.raise(problem('sound', {ongoing: true})); assert.ok(list.all.length === 1 && sound.place === 'scene' && !sound.over && !list.unread, 'soon again: the same entry, told again');
  list.end('sound'); clock += REPEAT_MS; list.raise(problem('sound', {ongoing: true})); assert.equal(list.all.length, 2, 'much later: a new one');
  console.log('ok a problem that goes on, ends and comes back');
}
{
  const list = fresh(); let ran = 0, fails = true;
  const sound = list.raise(problem('sound', {ongoing: true, action: {label: 'Larger buffer', run: () => { ran++; return fails ? Promise.reject(Error('no')) : null; }}}));
  await list.press(sound); assert.ok(ran === 1 && sound.place === 'strip' && sound.action, 'a key that did not help brings it back');
  fails = false; await list.press(sound); assert.ok(ran === 2 && sound.place === 'gone' && !list.unread, 'dealt with: gone and not unread');
  const saving = list.raise({level: 'risk', key: 'saving', text: 'x', ongoing: true, action: {label: 'Try again', run: () => ran++}});
  await list.press(saving); assert.ok(ran === 3 && saving.place === 'scene' && saving.action, 'work at risk stays until it ends');
  list.left(saving); assert.equal(saving.place, 'gone', 'and never goes to the strip');
  const undo = list.raise({level: 'news', key: 'removed', text: 'Track 3 removed', action: {label: 'Undo', run() {}}});
  list.raise({level: 'news', key: 'removed', text: 'Track 2 removed', action: {label: 'Undo', run() {}}});
  assert.equal(undo.action, null, 'an older Undo no longer holds');
  console.log('ok its one key');
}
{
  const list = fresh(), logged = []; list.onLog((level, words) => logged.push(level + ': ' + words));
  const waits = list.raise(problem('sound', {ongoing: true})); list.raise(problem('sound', {ongoing: true}));
  list.raise({level: 'news', text: 'hello'});
  for (let i = 0; i < 40; i++) list.raise({level: 'news', text: 'news ' + i});
  assert.deepEqual(logged, ['attention: sound (log)'], 'a problem is logged once, news never');
  assert.ok(list.all.length === KEEP && list.all.includes(waits) && list.all[0].text === 'news 39', 'the last ' + KEEP + ', and what still goes on');
  console.log('ok the log, and how many are kept');
}
{
  const s = (error, canRetry = true) => storageProblems({label: 'Not saved', error, canRetry});
  assert.equal(firstForm(s('Song: No space left on device (os error 28)').song.text), 'Your song is not being saved. The drive is full.');
  const both = s('Preferences: Permission denied (os error 13)');
  assert.ok(!both.song && firstForm(both.settings.text) === 'Your settings are not being saved. NOTE is not allowed to write to the drive.');
  assert.equal(s('Your saved song is waiting: NOTE had music before it loaded. Clear all to load it; nothing is saved until then.').song.retry, false);
  assert.equal(s('Your saved song could not be read just now (x). The file has not been touched, nothing is saved over it, and NOTE keeps trying.').song.text, 'Your saved work is not read yet');
  assert.deepEqual(storageProblems({label: 'Saved locally', error: null, canRetry: true}), {song: null, settings: null});
  const lost = audioProblem('The take could not be recorded: No space left on device (os error 28)');
  assert.ok(lost.level === 'risk' && firstForm(lost.text) === 'The take could not be recorded. The drive is full.');
  assert.equal(audioProblem('Finish recording before changing the buffer.'), null, 'a refusal stays a refusal');
  const added = audioProblem('Secret demo.wav was not added: the song changed.');
  assert.ok(added && !/Secret/.test(added.log), 'the log has no file name');
  console.log('ok the native side’s words');
}
