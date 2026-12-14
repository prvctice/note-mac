// Keep the saved baseline tied to the exact bytes handed to the browser.
// Encoding and decoding happen in a worker while musicians can still edit.
export function createSongFileSession({read, write, current, open, snapshot, changed}) {
  let original, title = null, baseline, pending, serial = 0, busy = false;
  let previousDirty = false, previousTitle = null;

  function status(state = current()) {
    const dirty = !!state.recordedPass || (baseline === undefined ? state.hasWork : state.key !== baseline);
    if (dirty !== previousDirty || title !== previousTitle) {
      previousDirty = dirty;
      previousTitle = title;
      changed({dirty, title});
    }
    return {dirty, title};
  }
  async function exclusive(action) {
    if (busy) throw Error('Another song file is opening or saving.');
    busy = true;
    try { return await action(); } finally { busy = false; }
  }
  return {
    status,
    open(bytes) {
      return exclusive(async () => {
        const before = current();
        if (before.inPass) throw Error('Stop recording before opening a song.');
        const file = await read(bytes);
        const now = current();
        if (now.inPass || now.key !== before.key) throw Error('Your song changed while the file was opening. Open it again when you are ready.');
        const notice = open(file.document);
        original = bytes;
        title = file.title;
        pending = null;
        baseline = current().key;
        status();
        return {title, notice};
      });
    },
    save(name) {
      return exclusive(async () => {
        const state = current();
        if (state.inPass) throw Error('Stop recording before saving a song.');
        const clean = String(name || title || 'Song').replace(/\.notesong$/i, '')
          .replace(/[\\/:*?"<>|\u0000-\u001f]/g, ' ').trim().slice(0, 120) || 'Song';
        const bytes = await write(snapshot(), clean, original);
        pending = {token: ++serial, key: state.key, title: clean};
        return {file: clean + '.notesong', bytes, token: pending.token};
      });
    },
    saved(token) {
      if (pending && pending.token === token) {
        baseline = pending.key;
        title = pending.title;
        pending = null;
      }
      return status();
    },
  };
}
