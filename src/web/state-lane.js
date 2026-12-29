// The web host's state lane (desktop_state; docs/web/WEB-HOST.md): the song control's lanes kept by revision, and the
// deltas the page polls for. No DOM and no audio: src/web/host.js runs it in the page, tests/perf/control-speed.mjs and
// tests/state-lane.mjs in Node.
//
// The song's lanes come from the control in parts, each with a revision (rust/src/web_control.rs `lanes_since`): the
// host passes the revisions it holds and gets only the parts that changed, already serialised once by the control. A
// poll with nothing changed builds, parses, compares and copies nothing of the song; while a pass records, the song
// comes only when it changes, each drafted note once (the keys held, which grow with the playhead, come with the
// transport).
// The lanes are composed here in the desktop's wire shapes, exactly as the control's whole lanes (`lanes`) give them;
// a part that did not change is the same object as before (the page may compare identities).

/** The song control's lanes (`loop`, `transport`, `click`, `drums`, `mixer`) over `fetch(since)`: the control's answer
    to the revisions held (src/web/control.js `lanesSince`). `read()` takes what changed and gives the lanes now and
    each lane's version (moves when the lane is a new value). */
export function createControlLanes(fetch) {
  const held = {song: 0, loop: 0, draft: 0, transport: 0, click: 0, drums: 0, mixer: 0};
  const part = {song: null, loop: null, draft: [], transport: null};
  const lanes = {loop: null, transport: null, click: null, drums: null, mixer: null};
  const versions = {loop: 0, transport: 0, click: 0, drums: 0, mixer: 0};
  /** `loop` (LoopData) from the song's part and the loop's small part. */
  const loop = () => {
    const l = part.loop, s = part.song;
    return l === null || s === null ? null
      : {revision: l.revision, notes: s.notes, regions: l.regions, takes: s.takes, instruments: l.instruments, quantize: l.quantize, quantizeStrength: l.quantizeStrength, document: s.document};
  };
  /** `transport` (TransportState): the pass is the drafted notes, then the keys held. */
  const transport = () => {
    const t = part.transport;
    if (t === null) return null;
    const pass = !part.draft.length ? t.open : !t.open.length ? part.draft : part.draft.concat(t.open);
    return {state: t.state, position: t.position, at: t.at, rate: t.rate, tempo: t.tempo, pass, canUndo: t.canUndo, canRedo: t.canRedo, answered: t.answered};
  };
  function read() {
    const answer = fetch({...held});
    for (const name of ['song', 'loop', 'transport']) if (name in answer) part[name] = answer[name];
    // The drafted notes from `from` on (those before are the ones held: a pass's notes come once each).
    if ('draft' in answer) {
      const {from, notes} = answer.draft;
      if (!(from <= part.draft.length)) throw Error('The song control sent drafted notes past the ones held.');
      part.draft = from === 0 ? notes : part.draft.slice(0, from).concat(notes);
    }
    if (answer.revisions) Object.assign(held, answer.revisions);
    if ('song' in answer || 'loop' in answer) { lanes.loop = loop(); versions.loop++; }
    if ('transport' in answer || 'draft' in answer) { lanes.transport = transport(); versions.transport++; }
    for (const name of ['click', 'drums', 'mixer']) if (name in answer) { lanes[name] = answer[name]; versions[name]++; }
    return {lanes, versions};
  }
  return {read, get lanes() { return lanes; }, get held() { return {...held}; }};
}

/** The state lane's deltas (client.ts acceptState): full on the first poll (after 0) or after a gap, else the changes
    since the revision the page holds. `list()` gives every lane now as [type, value, version]: a lane with a version
    (the control's) changed when its version moved, and is handed over as it is (a fresh value the host never
    changes); one without (the host's own small lanes, which it changes in place) changed when its JSON did, and is
    copied, as before. */
export function createStateLane({version, list}) {
  let revision = 0, previousRevision = 0, lastChanges = [];
  const seen = new Map(), values = new Map();
  const out = c => c.copy ? {type: c.type, value: structuredClone(c.value)} : {type: c.type, value: c.value};
  function delta(after) {
    const changes = [];
    for (const [type, value, v] of list()) {
      const copy = v === undefined, key = copy ? JSON.stringify(value) : v;
      if (seen.has(type) && seen.get(type) === key) continue;
      const change = {type, value: copy ? structuredClone(value) : value, copy};
      seen.set(type, key); values.set(type, change); changes.push(change);
    }
    if (changes.length) { previousRevision = revision; revision++; lastChanges = changes; }
    const full = after === 0 || (after !== revision && after !== previousRevision);
    return {version, revision, baseRevision: after, full, changes: (full ? [...values.values()] : after === revision ? [] : lastChanges).map(out)};
  }
  return {delta};
}
