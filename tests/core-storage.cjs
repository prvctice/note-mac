// The storage layer (src/core/storage.ts): reads that never throw, invalid values that read as the default, legacy
// names, failed writes reported through one channel (callbacks, the note-storage-error event, one warning per key),
// coalesced writes that a read sees and that pagehide / a hidden page flush, and the registry the docs come from.
const assert = require('node:assert/strict');
const {storage: {createStorage, STORAGE_KEYS, STORAGE_RECORDS, isQuotaError}} = require('./lib/core.cjs');

function memory(seed = {}) {
  const items = new Map(Object.entries(seed)), log = [];
  return {items, log, getItem: k => items.has(k) ? items.get(k) : null,
    setItem(k, v) { log.push(['set', k, v]); items.set(k, String(v)); }, removeItem(k) { log.push(['remove', k]); items.delete(k); }};
}
function timers() {
  let next = 1; const due = new Map();
  return {due, set: (fn, ms) => { const id = next++; due.set(id, {fn, ms}); return id; }, clear: id => { due.delete(id); },
    run() { const all = [...due]; due.clear(); for (const [, t] of all) t.fn(); }};
}
class Target {
  constructor() { this.handlers = {}; }
  addEventListener(type, fn) { (this.handlers[type] ||= []).push(fn); }
  dispatchEvent(e) { (this.handlers[e.type] || []).forEach(fn => fn(e)); return true; }
}
const quota = () => Object.assign(new Error('The quota has been exceeded.'), {name: 'QuotaExceededError', code: 22});

// ---- Reads never throw; invalid values read as the default
{
  const local = memory({'note.scene-looks.v1': '{', 'note.midi-device.v1': '[1]', 'note.settings': 'garbage', 'note.tracks-loop.v1': '0'});
  const s = createStorage({local: () => local});
  assert.deepEqual(s.read('sceneLooks'), {}, 'invalid JSON reads as the default');
  assert.equal(s.read('midiDevice'), null, 'a value of the wrong shape reads as the default');
  assert.deepEqual(s.read('settings'), {}, 'a settings blob that is not JSON reads as {} (the old loader\'s rule)');
  assert.equal(s.read('tracksLoop'), '0', 'text keys read as stored');
  assert.equal(s.read('tracksOpen'), null, 'absent: the default');
  local.items.set('note.scene-looks.v1', JSON.stringify({ink: 'x', pool: 'night'}));
  assert.deepEqual(s.read('sceneLooks'), {ink: 'x', pool: 'night'});
  local.items.set('note.midi-device.v1', JSON.stringify({id: 'a', name: 'Keys'}));
  assert.deepEqual(s.read('midiDevice'), {id: 'a', name: 'Keys'});

  const failures = [];
  const broken = createStorage({local: () => ({getItem() { throw Object.assign(new Error('denied'), {name: 'SecurityError'}); }, setItem() {}, removeItem() {}})});
  broken.onError(f => failures.push(f));
  assert.deepEqual(broken.read('sceneLooks'), {}, 'a throwing getItem reads as the default');
  assert.equal(broken.readText('settings'), null);
  assert.deepEqual(failures.map(f => [f.id, f.operation, f.name, f.quota]), [['sceneLooks', 'read', 'SecurityError', false], ['settings', 'read', 'SecurityError', false]]);
  const none = createStorage({local: () => { throw new Error('window.localStorage is not available'); }});
  assert.deepEqual(none.read('sceneLooks'), {}, 'storage that cannot even be reached reads as the default');
  assert.equal(none.write('firstNote', '1'), false, 'and a write to it says it did not land');
  console.log('PASS reads never throw: invalid JSON, wrong shapes, a throwing getItem and unreachable storage read as each key\'s default');
}

// ---- Quota failures reach one channel
{
  const local = memory(), warnings = [], events = new Target(), heard = [], seen = [];
  local.setItem = () => { throw quota(); };
  const s = createStorage({local: () => local, events, warn: m => warnings.push(m)});
  events.addEventListener('note-storage-error', e => heard.push(e.detail));
  const off = s.onError(f => seen.push(f));
  assert.equal(s.write('sceneLooks', {ink: 'x'}), false, 'a failed write answers false');
  assert.equal(s.write('sceneLooks', {ink: 'y'}), false);
  assert.equal(seen.length, 2);
  assert.deepEqual({...seen[0], error: undefined}, {id: 'sceneLooks', key: 'note.scene-looks.v1', kind: 'local', operation: 'write', quota: true,
    name: 'QuotaExceededError', message: 'The quota has been exceeded.', error: undefined});
  assert.equal(heard.length, 2, 'the note-storage-error event carries it too');
  assert.equal('error' in heard[0], false, 'the event detail is plain data');
  assert.equal(heard[0].quota, true);
  assert.equal(warnings.length, 1, 'one warning per key and operation, not per failure');
  off(); s.write('sceneLooks', {}); assert.equal(seen.length, 2, 'unsubscribed');
  // Reported from outside (an IndexedDB save): same channel, same shape.
  const f = s.report({id: 'loop', key: 'note-library/media note:current-loop', kind: 'indexeddb', error: new DOMException('full', 'QuotaExceededError')});
  assert.deepEqual([f.id, f.kind, f.operation, f.quota, f.name], ['loop', 'indexeddb', 'write', true, 'QuotaExceededError']);
  assert.equal(heard.at(-1).id, 'loop');
  assert.equal(s.failures().length, 4);
  assert.ok(isQuotaError({code: 1014}) && isQuotaError({name: 'NS_ERROR_DOM_QUOTA_REACHED'}) && !isQuotaError(new Error('x')) && !isQuotaError(null));
  // A listener that throws does not stop the others; its error surfaces on its own.
  const later = timers(), order = [];
  const t = createStorage({local: () => local, setTimer: later.set, clearTimer: later.clear});
  t.onError(() => { order.push(1); throw new Error('listener bug'); }); t.onError(() => order.push(2));
  t.write('firstNote', '1');
  assert.deepEqual(order, [1, 2]);
  assert.throws(() => later.run(), /listener bug/, 'rethrown in a later task');
  console.log('PASS failed writes: answered false, reported once each to every listener and as note-storage-error (quota named), one warning per key, IndexedDB failures through the same channel');
}

// ---- Coalescing: one serialization per window, a read sees the pending value, pagehide / hidden flush it
{
  const local = memory(), later = timers(), win = new Target(), doc = new Target();
  doc.visibilityState = 'visible';
  const s = createStorage({local: () => local, setTimer: later.set, clearTimer: later.clear, lifecycle: {window: win, document: doc}});
  const settings = {bpm: 100};
  for (let bpm = 100; bpm < 160; bpm++) { settings.bpm = bpm; s.write('settings', settings); }
  assert.equal(local.log.length, 0, 'sixty slider steps write nothing yet');
  assert.equal(later.due.size, 1, 'one timer for them all');
  assert.equal([...later.due.values()][0].ms, STORAGE_KEYS.settings.coalesceMs);
  assert.equal(s.pending('settings'), true);
  assert.equal(s.read('settings').bpm, 159, 'a read sees the pending value');
  assert.equal(s.origin('settings'), 'current');
  later.run();
  assert.deepEqual(local.log.map(([, k]) => k), ['vizi-light-v1', 'note.settings'], 'then one write of each: the rollback copy, then the settings');
  assert.equal(JSON.parse(local.items.get('note.settings')).bpm, 159);
  assert.equal(JSON.parse(local.items.get('note.settings')).schemaVersion, STORAGE_KEYS.settings.version);
  // Serialized when it lands, so a change after the write call is in it.
  s.write('settings', settings); settings.bpm = 70;
  win.dispatchEvent({type: 'pagehide'});
  assert.equal(JSON.parse(local.items.get('note.settings')).bpm, 70, 'pagehide flushes, with the latest value');
  assert.equal(later.due.size, 0, 'and cancels the timer');
  s.write('settings', settings); settings.bpm = 71;
  doc.dispatchEvent({type: 'visibilitychange'});
  assert.equal(s.pending('settings'), true, 'visible again: nothing to do');
  doc.visibilityState = 'hidden'; doc.dispatchEvent({type: 'visibilitychange'});
  assert.equal(JSON.parse(local.items.get('note.settings')).bpm, 71, 'hidden flushes');
  // {now} writes at once and drops the pending value; small keys are never coalesced.
  s.write('settings', settings); settings.bpm = 72; s.write('settings', settings, {now: true});
  assert.equal(JSON.parse(local.items.get('note.settings')).bpm, 72); assert.equal(s.pending(), false); assert.equal(later.due.size, 0);
  s.write('tracksSplit', '0.420'); assert.equal(local.items.get('note.tracks-split.v1'), '0.420', 'small keys write at once');
  // A coalesced write that fails reports when it lands.
  const failing = memory(), seen = [], t2 = timers(); failing.setItem = () => { throw quota(); };
  const f = createStorage({local: () => failing, setTimer: t2.set, clearTimer: t2.clear}); f.onError(x => seen.push(x));
  assert.equal(f.write('settings', {bpm: 1}), true, 'accepted');
  t2.run(); assert.equal(seen.length, 1); assert.equal(seen[0].id, 'settings'); assert.equal(seen[0].quota, true);
  // A timer that runs at once (tests) still writes, and the next write still schedules.
  const sync = createStorage({local: () => local, setTimer: fn => { fn(); return 0; }, clearTimer() {}});
  sync.write('settings', {bpm: 81}); sync.write('settings', {bpm: 82});
  assert.equal(JSON.parse(local.items.get('note.settings')).bpm, 82);
  console.log('PASS coalescing: sixty writes serialize once, reads see the pending value, pagehide and a hidden page flush it, {now} and small keys write at once');
}

// ---- The rollback copy (the settings' mirror, vizi-light-v1): written beside note.settings in the previous release's
// format (the settings as JSON, no schemaVersion), with its fingerprint in note.settings; a copy the previous release
// rewrote since is newer and is read instead.
{
  const {fingerprint} = require('../src/core/storage.js');
  const local = memory(), s = createStorage({local: () => local});
  const settings = {world: 'ink', ground: 'ink', bpm: 120, cloudRhodesV1: true};
  s.write('settings', settings, {now: true});
  assert.equal(local.items.get('vizi-light-v1'), JSON.stringify(settings), 'the previous release\'s format: its saveSettings\' JSON');
  const stored = JSON.parse(local.items.get('note.settings'));
  assert.deepEqual(Object.keys(stored).slice(0, 2), ['schemaVersion', 'legacyPrint']);
  assert.equal(stored.legacyPrint, fingerprint(JSON.stringify(settings)));
  assert.equal(s.read('settings').bpm, 120); assert.equal(s.origin('settings'), 'current', 'unchanged copy: note.settings is read');
  // A rollback: the previous release loads vizi-light-v1, and its save writes it again with a change.
  local.items.set('vizi-light-v1', JSON.stringify({...settings, bpm: 96}));
  assert.equal(s.read('settings').bpm, 96, 'the previous release\'s newer write is read'); assert.equal(s.origin('settings'), 'legacy');
  assert.equal(s.read('settings').schemaVersion, undefined, 'as the old format it is (the loader migrates it by its flags)');
  s.write('settings', {...settings, bpm: 96}, {now: true});
  assert.equal(s.read('settings').bpm, 96); assert.equal(s.origin('settings'), 'current', 'written back: current again');
  // The previous release rewrote it with the same text: nothing changed, either key will do.
  local.items.set('vizi-light-v1', JSON.stringify({...settings, bpm: 96})); assert.equal(s.read('settings').bpm, 96);
  // A note.settings without a fingerprint (written before the copy existed) is kept: the copy cannot be dated.
  const older = memory({'note.settings': JSON.stringify({schemaVersion: 5, bpm: 140}), 'vizi-light-v1': JSON.stringify({bpm: 90})});
  const o = createStorage({local: () => older}); assert.equal(o.read('settings').bpm, 140); assert.equal(o.origin('settings'), 'current');
  // The copy's write fails (and is reported) but note.settings lands: its fingerprint is of the copy as it stands, so
  // the stale copy is not taken for the previous release's.
  const half = memory({'vizi-light-v1': JSON.stringify({bpm: 90})}), seen = [];
  const set = half.setItem.bind(half); half.setItem = (k, v) => { if (k === 'vizi-light-v1') throw quota(); set(k, v); };
  const h = createStorage({local: () => half}); h.onError(f => seen.push([f.id, f.key, f.quota]));
  assert.equal(h.write('settings', {bpm: 130}, {now: true}), true);
  assert.deepEqual(seen, [['settings', 'vizi-light-v1', true]], 'the copy\'s failure is reported');
  assert.equal(h.read('settings').bpm, 130); assert.equal(h.origin('settings'), 'current');
  console.log('PASS the rollback copy: vizi-light-v1 written in the previous release\'s format beside note.settings, a newer write there by the previous release read instead, a failed copy never mistaken for it');
}

// ---- Legacy names, removal, the Web Storage view, the session kind
{
  const local = memory({'vizi-light-v1': '{"world":"pool"}'}), session = memory();
  const s = createStorage({local: () => local, session: () => session});
  assert.equal(s.readText('settings'), '{"world":"pool"}'); assert.equal(s.origin('settings'), 'legacy');
  s.write('settings', {world: 'ink'}, {now: true});
  assert.equal(s.read('settings').world, 'ink'); assert.equal(s.origin('settings'), 'current');
  assert.equal(local.items.get('vizi-light-v1'), '{"world":"ink"}', 'the legacy key is written too, in the previous release\'s format');
  s.remove('settings'); assert.equal(s.read('settings').world, 'ink', 'removing the key falls back to the legacy one again');
  assert.ok(!local.log.some(([op, k]) => op === 'remove' && k === 'vizi-light-v1'), 'and never removed');
  s.write('displayDeal', 'night'); assert.equal(session.items.get('note.display-deal.v1'), 'night', 'session keys go to sessionStorage');
  const view = s.webStorage('signalMix');
  view.setItem('note.signal.mix.v2', '{"version":2}'); assert.equal(local.items.get('note.signal.mix.v2'), '{"version":2}');
  assert.equal(view.getItem('note.signal.mix.v2'), '{"version":2}');
  console.log('PASS legacy names read (never removed), session keys, and the Web Storage view');
}

// ---- The registry: every key named once, documented, versioned
{
  const keys = Object.values(STORAGE_KEYS).flatMap(k => [k.key, ...(k.legacy || [])]);
  assert.equal(new Set(keys).size, keys.length, 'every key name once');
  for (const [id, k] of Object.entries(STORAGE_KEYS)) {
    assert.ok(k.holds && k.writer && Number.isInteger(k.version) && ['local', 'session'].includes(k.kind), id + ' is documented');
    assert.doesNotThrow(() => k.fallback(), id);
  }
  for (const [id, r] of Object.entries(STORAGE_RECORDS)) assert.ok(r.where && r.key && r.holds && r.writer, id);
  // The app's sources use no Web Storage outside the layer, except the loading line in loading-scene.ts and the case's color in
  // case.ts (they run before any module, read only). Signal imports the layer too (its harness pages included).
  const fs = require('node:fs'), path = require('node:path'), root = path.join(__dirname, '..');
  const walk = d => fs.readdirSync(path.join(root, d), {withFileTypes: true}).flatMap(e => e.name.startsWith('.') || e.name === 'assets' ? [] : e.isDirectory() ? walk(d + '/' + e.name) : /\.(js|ts)$/.test(e.name) ? [d + '/' + e.name] : []);
  const emitted = new Set([...walk('src'), ...walk('scenes')].filter(f => f.endsWith('.ts')).map(f => f.replace(/\.ts$/, '.js')));
  const users = [...walk('src'), ...walk('scenes')].filter(f => !emitted.has(f) && /\b(localStorage|sessionStorage)\b/.test(fs.readFileSync(path.join(root, f), 'utf8').replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, '')));
  assert.deepEqual(users.sort(), ['scenes/aquarium/study.js', 'src/core/case.ts', 'src/core/loading-scene.ts', 'src/core/storage.ts'],
    'Only the loading label, the case (before the first paint) and Aquarium study page may read Web Storage directly');
  const html = fs.readFileSync(path.join(root, 'index.html'), 'utf8');
  assert.ok(html.includes('src/core/loading-scene.js'), 'the loading line runs before modules');
  const loader = fs.readFileSync(path.join(root, 'src/core/loading-scene.ts'), 'utf8');
  assert.equal((loader.match(/\b(?:localStorage|sessionStorage)\b/g) || []).length, 2, 'the loader only reads two keys');
  assert.ok(loader.includes("localStorage.getItem('" + STORAGE_KEYS.settings.key + "') ?? localStorage.getItem('" + STORAGE_KEYS.settings.legacy[0] + "')"), 'the loading line reads the registry\'s settings key, then its legacy name');
  console.log('PASS registry: ' + Object.keys(STORAGE_KEYS).length + ' keys and ' + Object.keys(STORAGE_RECORDS).length + ' records, each documented; the loading label reads the two settings keys');
}
