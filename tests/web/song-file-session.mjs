// The musician can keep playing and editing during a browser file operation.
import assert from 'node:assert/strict';
import {createSongFileSession} from '../../src/web/song-file-session.js';

let key = 'empty', inPass = false, pause = null;
const source = Uint8Array.of(1), events = [];
const session = createSongFileSession({
  current: () => ({key, hasWork: key !== 'empty', inPass}), snapshot: () => key,
  read: async bytes => {
    await pause;
    if (bytes !== source) throw Error('Invalid file');
    return {document: 'original', title: 'My song'};
  },
  open: doc => { key = doc; return null; },
  write: async (doc, title, bytes) => { assert.equal(bytes, source); await pause; return doc; },
  changed: s => events.push(s),
});

assert.deepEqual(session.status(), {title: null, dirty: false});
await session.open(source);
assert.deepEqual(session.status(), {title: 'My song', dirty: false});
let resume;
pause = new Promise(r => { resume = r; });
const opening = session.open(source);
key = 'new note';
await assert.rejects(session.save(), /Another song file/);
resume();
await assert.rejects(opening, /song changed/);
assert.equal(key, 'new note');
await assert.rejects(session.open(Uint8Array.of(2)), /Invalid file/);
assert.equal(key, 'new note');
assert.equal(session.status().dirty, true);

pause = new Promise(r => { resume = r; });
const saving = session.save('My / song.notesong');
key = 'another edit';
resume();
const first = await saving;
assert.equal(first.bytes, 'new note');
assert.equal(first.file, 'My   song.notesong');
session.saved(first.token);
assert.equal(session.status().dirty, true);
const second = await session.save();
assert.equal(session.saved(second.token).dirty, false);
session.saved(first.token);
assert.equal(session.status().dirty, false);
inPass = true;
await assert.rejects(session.open(source), /Stop recording/);
await assert.rejects(session.save(), /Stop recording/);
assert.equal(events.at(-1).dirty, false);
console.log('Browser song files preserve concurrent edits, saved revisions and the current song on failure.');
