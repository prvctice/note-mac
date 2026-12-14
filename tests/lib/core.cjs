// The core state layer (src/core/settings.ts, storage.ts, store.ts; their emitted .js, which scripts/test.mjs builds
// first) for tests that run settings code in node:vm. main.js imports these as NoteSettings, NoteStorage and
// NoteStore; code in a context sees them as its globals, so give them to the context:
//
//   const core = require('./lib/core.cjs');
//   core(context);                      // storage over context.localStorage / sessionStorage (looked up on each use)
//   core(context, {immediate: false});  // coalesced settings writes, as in the page (flush with context.NoteStorage.flush())
//
// Returns {NoteSettings, NoteStorage, NoteStore, storage, store} (the last two are the modules, for createStorage etc.).
const settings = require('../../src/core/settings.js');
const storage = require('../../src/core/storage.js');
const store = require('../../src/core/store.js');

function core(context, {immediate = true} = {}) {
  const NoteStorage = storage.createStorage({local: () => context.localStorage, session: () => context.sessionStorage, immediate});
  const NoteStore = store.createStore({persist: (s, now) => { NoteStorage.write('settings', s, {now}); }});
  Object.assign(context, {NoteSettings: settings, NoteStorage, NoteStore});
  return {NoteSettings: settings, NoteStorage, NoteStore, settings, storage, store};
}
// The modules themselves, loaded quietly: require('./lib/core.cjs').storage.createStorage(…).
module.exports = Object.assign(core, {settings, storage, store});
