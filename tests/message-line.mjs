// One line, several owners (src/ui/message-line.ts; docs/state-machines/README.md pattern 8, ts-ui #18): a held line
// lasts while its owner's state does, a passing line covers it for its moment and gives it back, the highest priority
// shows, and an error no longer stays until someone else writes.
//
//   node tests/message-line.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {createMessageLine, PRIORITY} from '../src/ui/message-line.js';

const queue = new Map(); let next = 0;
const timers = {set: (fn, ms) => { queue.set(++next, fn); return next; }, clear: id => queue.delete(id)};
const run = () => { for (const [id, fn] of [...queue]) { queue.delete(id); fn(); } };
const shown = [];
const line = createMessageLine((text, quiet) => shown.push([text, quiet]), timers);

// "Waiting for your first note" is held; a passing line covers it, then it comes back (README row 24).
line.hold('looper', 'Waiting for your first note');
assert.equal(line.text, 'Waiting for your first note');
line.say('Copied 2 notes');
assert.equal(line.text, 'Copied 2 notes');
run();
assert.equal(line.text, 'Waiting for your first note', 'the held line comes back');
// Its owner releases it: the line clears; another owner's held line shows.
line.hold('audio', 'Sound off');
assert.equal(line.text, 'Sound off', 'the newest held line of equal priority shows');
line.release('audio');
assert.equal(line.text, 'Waiting for your first note');
line.release('looper');
assert.equal(line.text, '');
// An error passes over a notice and over held state, and goes after its moment.
line.hold('audio', 'Sound off');
line.say('The native session is busy.', 8000, false, PRIORITY.error);
line.say('Copied a part', 3000, false, PRIORITY.notice);
assert.equal(line.text, 'The native session is busy.', 'a passing notice never cuts a passing error short');
line.say('');
assert.equal(line.text, 'The native session is busy.', 'an empty say ends only a notice, not an error');
line.say('Could not save', 8000, false, PRIORITY.error);
assert.equal(line.text, 'Could not save', 'a newer passing line of equal priority replaces the passing one');
line.hold('looper', 'Recording', PRIORITY.state);
assert.equal(line.text, 'Could not save', 'held state never hides a passing error');
run();
assert.equal(line.text, 'Recording', 'the error passed; the newest held line shows');
// A newer passing notice replaces a passing notice; an empty say ends it at once.
line.say('Copied a part'); line.say('Copied 2 notes');
assert.equal(line.text, 'Copied 2 notes');
line.say('');
assert.equal(line.text, 'Recording', 'an empty say ends the passing notice');
// A held error stays over a passing notice.
line.hold('storage', 'Your song could not be saved.', PRIORITY.error);
line.say('Copied 1 note');
assert.equal(line.text, 'Your song could not be saved.');
line.release('storage'); run();
assert.equal(line.text, 'Recording');
console.log('PASS message line: held lines by owner, passing lines for their moment, priority, errors that pass and are never cut short');
