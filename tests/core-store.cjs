// The app store (src/core/store.ts): notifications batched into one synchronous delivery per microtask, key and
// selector subscriptions, unsubscribe (also from inside a notification), the live settings object (same reference,
// commits persist), session values compared by content, and a throwing subscriber that does not stop the others.
const assert = require('node:assert/strict');
const {store: {createStore, initialSession}} = require('./lib/core.cjs');
const tick = () => new Promise(r => setImmediate(r));

(async () => {
  // ---- Batching: many sets in one task, one delivery, in a microtask, synchronous for every subscriber
  {
    const s = createStore(), calls = [];
    s.subscribe(['session'], (state, changed) => calls.push(['all', state.session.scene, changed.filter(c => c !== 'session').sort().join(',')]));
    s.subscribe(['session.scene'], state => calls.push(['scene', state.session.scene]));
    s.setSession({scene: 'ink'}); s.setSession({scene: 'pool'}); s.setSession({muted: true});
    assert.equal(calls.length, 0, 'nothing delivered synchronously');
    let inMicrotask = null; queueMicrotask(() => { inMicrotask = calls.length; });
    await null;
    assert.equal(inMicrotask, 2, 'delivered in the microtask queued by the first set, before later microtasks');
    assert.deepEqual(calls, [['all', 'pool', 'session.muted,session.scene'], ['scene', 'pool']], 'one call each, with every changed path, final state');
    calls.length = 0; s.setSession({muted: true}); await tick();
    assert.equal(calls.length, 0, 'setting the same value notifies no one');
    s.setSession({readout: {note: '', bpm: null, key: '', sound: ''}}); await tick();
    assert.equal(calls.length, 0, 'an equal plain object is the same value');
    s.setSession({readout: {note: 'C4', bpm: 100, key: 'C', sound: 'Rhodes'}}); await tick();
    assert.deepEqual(calls.map(c => c[0]), ['all'], 'a changed readout reaches session subscribers only');
    const before = s.get().session; s.setSession({panel: 'audio'});
    assert.notEqual(s.get().session, before, 'each change is a new session object'); assert.equal(before.panel, null, 'the old one is unchanged');
    s.notify(); assert.deepEqual(calls.at(-1)[0], 'all', 'notify() delivers at once');
    console.log('PASS batched: several sets in one task, one synchronous delivery per subscriber in a microtask; equal values notify no one');
  }

  // ---- Selectors and unsubscribe
  {
    const s = createStore(), seen = [];
    const off = s.subscribe(st => st.session.recording.state, (v, prev) => seen.push([prev, v]));
    s.setSession({recording: {state: 'starting', mode: 'audio'}}); s.setSession({recording: {state: 'recording', mode: 'audio'}}); await tick();
    assert.deepEqual(seen, [['idle', 'recording']], 'a selector hears the net change once, with the previous value');
    s.setSession({midi: {status: 'x', device: null}}); await tick();
    assert.equal(seen.length, 1, 'an unrelated change does not call it');
    off(); s.setSession({recording: {state: 'idle', mode: null}}); await tick();
    assert.equal(seen.length, 1, 'unsubscribed');
    const pairs = [];
    s.subscribe(st => [st.session.scene, st.session.look], v => pairs.push(v.join('/')), {equals: (a, b) => a[0] === b[0] && a[1] === b[1]});
    s.setSession({scene: 'aquarium'}); await tick(); s.setSession({midi: {status: 'y', device: null}}); await tick(); s.setSession({look: 'Opal'}); await tick();
    assert.deepEqual(pairs, ['aquarium/', 'aquarium/Opal'], 'equals decides what counts as a change');
    // Unsubscribing a later subscriber from an earlier one's callback: it is not called.
    const order = []; let offB = null;
    s.subscribe(['session.muted'], () => { order.push('a'); offB(); });
    offB = s.subscribe(['session.muted'], () => order.push('b'));
    s.setSession({muted: true}); await tick();
    assert.deepEqual(order, ['a'], 'removed during the delivery: not called');
    console.log('PASS selectors: the net change once with the previous value, equals, unsubscribe (also from inside a delivery)');
  }

  // ---- Settings: the live object, commits persist, settings keys diffed (nested too)
  {
    const writes = [], live = {bpm: 100, worlds: {pool: {pet: 'ducks'}}};
    const s = createStore({persist: (settings, now) => writes.push([settings, now])});
    assert.equal(s.adoptSettings(live), live); assert.equal(s.get().settings, live, 'the store holds the very object main.js uses');
    const keys = [], any = [];
    s.subscribe(['settings.bpm'], (st, changed) => keys.push(changed.filter(c => c.startsWith('settings.')).join(',')));
    s.subscribe(['settings'], () => any.push(1));
    s.subscribe(['settings.worlds'], () => keys.push('worlds'));
    await tick(); keys.length = any.length = 0;
    live.bpm = 120; s.commitSettings();
    assert.deepEqual(writes, [[live, false]], 'a commit persists the live object (coalescing is the storage layer\'s)');
    await tick();
    assert.deepEqual(keys, ['settings.bpm'], 'only the bpm subscriber, told which key changed'); assert.equal(any.length, 1);
    live.worlds.pool.pet = 'ball'; s.commitSettings(); await tick();
    assert.deepEqual(keys, ['settings.bpm', 'worlds'], 'a nested change in place is seen (by content)');
    s.set({settings: {bpm: 90}}); await tick();
    assert.equal(live.bpm, 90, 'set() assigns onto the live object'); assert.equal(s.get().settings, live);
    assert.equal(writes.length, 3); s.commitSettings({now: true}); assert.deepEqual(writes.at(-1), [live, true]);
    const next = {bpm: 60}; s.adoptSettings(next); await tick();
    assert.equal(s.get().settings, next, 'adopting a loaded setup swaps the live object'); assert.equal(writes.length, 4, 'without writing it');
    console.log('PASS settings: the live object, set() assigns onto it, commits persist it (now or coalesced), per-key and nested changes delivered');
  }

  // ---- A throwing subscriber does not stop the others
  {
    const thrown = [], s = createStore({rethrow: e => thrown.push(e.message)}), order = [];
    s.subscribe(['session'], () => { order.push(1); throw new Error('subscriber bug'); });
    s.subscribe(['session'], () => order.push(2));
    s.setSession({scene: 'ink'}); await tick();
    assert.deepEqual(order, [1, 2]); assert.deepEqual(thrown, ['subscriber bug']);
    assert.deepEqual(Object.keys(initialSession()).sort(), ['inputReady', 'loading', 'look', 'metronomeOn', 'midi', 'muted', 'panel', 'played', 'readout', 'recordStatus', 'recording', 'scene']);
    console.log('PASS a throwing subscriber is reported on its own and the others still hear the change; the session shape');
  }

  // ---- A subscriber hears what changed after it subscribed, whenever in the batch it subscribes (the page's modules
  // evaluate in one task: src/app.ts)
  {
    const s = createStore({settings: {bpm: 100}}), early = [], late = [], picked = [];
    s.subscribe(['session.scene', 'settings'], (st, changed) => early.push(changed.slice().sort().join(',')));
    s.setSession({scene: 'ink'}); s.commitSettings();
    s.subscribe(['session.scene', 'settings'], (st, changed) => late.push(changed.slice().sort().join(',')));
    s.subscribe(st => st.session.scene, v => picked.push(v));
    s.setSession({look: 'Paper'});
    await tick();
    assert.deepEqual(early, ['session,session.look,session.scene,settings'], 'subscribed first: every change in the batch');
    assert.deepEqual(late, [], 'subscribed after the scene and settings changed: nothing it listens for changed since');
    assert.deepEqual(picked, [], 'a selector compares with what it saw when it subscribed');
    s.setSession({scene: 'cloud'}); s.subscribe(['session.scene'], () => late.push('after')); await tick();
    assert.deepEqual(late, ['session,session.scene'], 'the next batch reaches the earlier one; one subscribed after it changed hears nothing');
    console.log('PASS a subscriber hears only the changes made after it subscribed, within a batch too');
  }
})().catch(e => { console.error(e); process.exit(1); });
