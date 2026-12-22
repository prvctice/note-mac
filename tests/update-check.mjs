// The update check's rules (src/desktop/update-check.ts) in Node, against a local HTTP server: the version compare, the
// once-a-day gate, the kept memory, and the whole check with a real fetch of a version file that is newer, the same,
// older, broken, missing, too slow, or not there at all (the server gone). No browser, no window, nothing leaves 127.0.0.1.
//   node tests/update-check.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {compareVersions, isNewer, due, readMemory, writeMemory, versionIn, fetchLatest, noticeFor, checkForUpdate, NO_MEMORY, EVERY_MS, UPDATE_URL}
  from '../src/desktop/update-check.js';

let checks = 0;
const eq = (a, b, what) => { assert.deepEqual(a, b, what); checks++; };

// ===== The version compare (semantic versions; build metadata ignored; a pre-release before its release).
const order = ['0.1.0', '0.9.0-alpha', '0.9.0-alpha.1', '0.9.0-alpha.beta', '0.9.0-beta', '0.9.0-beta.2', '0.9.0-beta.11', '0.9.0-rc.1', '0.9.0',
  '0.9.1', '0.9.10', '0.10.0', '1.0.0', '1.0.1', '2.0.0', '10.0.0'];
for (let i = 0; i < order.length; i++) for (let j = 0; j < order.length; j++)
  eq(compareVersions(order[i], order[j]), Math.sign(i - j), `${order[i]} vs ${order[j]}`);
eq(compareVersions('0.9.1+build.7', '0.9.1'), 0, 'build metadata is ignored');
eq(compareVersions(' 0.9.1 ', '0.9.0'), 1, 'spaces around a version are ignored');
for (const bad of ['', '0.9', '0.9.1.2', 'v0.9.1', '0.9.x', null, 3, '0.9.1-', '0.9.1-a..b']) {
  eq(compareVersions(bad, '0.9.0'), null, 'not a version: ' + JSON.stringify(bad));
  eq(isNewer(bad, '0.9.0'), false, 'never newer: ' + JSON.stringify(bad));
}
eq(isNewer('0.9.1', '0.9.0'), true, 'newer');
eq(isNewer('0.9.0', '0.9.0'), false, 'the same is not newer');
eq(isNewer('0.8.9', '0.9.0'), false, 'older is not newer');
eq(isNewer('0.9.1-beta.1', '0.9.0'), true, 'a pre-release of the next version is newer');

// ===== Every four hours.
const T = Date.UTC(2026, 11, 9, 10);
eq(due(null, T), true, 'never checked: due');
eq(EVERY_MS, 4 * 60 * 60 * 1000, 'four hours');
eq(due(T - EVERY_MS / 2, T), false, 'two hours: not due');
eq(due(T - EVERY_MS + 2 * 60_000, T), false, 'two minutes short: not due');
eq(due(T - EVERY_MS + 30_000, T), true, 'a timer a moment early still counts');
eq(due(T - EVERY_MS, T), true, 'four hours: due');
eq(due(T - 3 * EVERY_MS, T), true, 'longer: due');
eq(due(T, T), false, 'just checked: not due');
eq(due(T + 60_000, T), true, 'a check in the future (the clock set back): due');

// ===== The kept memory: round trip; anything unreadable is none.
const m = {checkedAt: T, latest: '0.9.1', dismissed: '0.9.1'};
eq(readMemory(writeMemory(m)), m, 'memory round trip');
for (const bad of [null, '', '{', '[]', 'null', '3', '{"checkedAt":"x","latest":"new","dismissed":7}'])
  eq(readMemory(bad), NO_MEMORY, 'unreadable memory: none ' + JSON.stringify(bad));
eq(readMemory('{"checkedAt":5,"latest":"0.9.1"}'), {checkedAt: 5, latest: '0.9.1', dismissed: null}, 'missing fields read as none');

// ===== The version file.
eq(versionIn({name: 'NOTE', version: '0.9.1', date: '2026-12-09'}), '0.9.1', 'the version file names its version');
for (const bad of [null, 'x', [], {}, {version: 9}, {version: 'soon'}, {Version: '0.9.1'}]) eq(versionIn(bad), null, 'no version: ' + JSON.stringify(bad));

// ===== What shows.
eq(noticeFor({checkedAt: T, latest: '0.9.1', dismissed: null}, '0.9.0'), '0.9.1', 'newer: shown');
eq(noticeFor({checkedAt: T, latest: '0.9.1', dismissed: '0.9.1'}, '0.9.0'), null, 'dismissed: not shown');
eq(noticeFor({checkedAt: T, latest: '0.9.2', dismissed: '0.9.1'}, '0.9.0'), '0.9.2', 'a newer one than the dismissed one: shown');
eq(noticeFor({checkedAt: T, latest: '0.9.1', dismissed: null}, '0.9.1'), null, 'updated to it: not shown');
eq(noticeFor(NO_MEMORY, '0.9.0'), null, 'nothing known: not shown');

// ===== The URL: one plain address, no query string (nothing about the person).
eq(new URL(UPDATE_URL).search, '', 'the address has no query string');
eq(new URL(UPDATE_URL).protocol, 'https:', 'the address is https');

// ===== The whole check against a local server.
const FILES = {
  '/newer.json': [200, JSON.stringify({name: 'NOTE', version: '0.9.1', date: '2026-12-09', minimumMacOS: '11.0', file: 'NOTE-mac-arm64.zip'})],
  '/same.json': [200, JSON.stringify({name: 'NOTE', version: '0.9.0'})],
  '/older.json': [200, JSON.stringify({name: 'NOTE', version: '0.8.4'})],
  '/broken.json': [200, '{"name": "NOTE", "version": '],
  '/html.json': [200, '<!doctype html><title>Not found</title>'],
  '/wrong.json': [200, JSON.stringify({name: 'NOTE', version: 'latest'})],
  '/huge.json': [200, JSON.stringify({version: '0.9.1', pad: 'x'.repeat(100_000)})],
  '/error.json': [500, JSON.stringify({version: '0.9.1'})],
};
const seen = [];
const server = createServer((req, res) => {
  seen.push({url: req.url, method: req.method, cookie: req.headers.cookie ?? null});
  if (req.url === '/slow.json') { setTimeout(() => res.writeHead(200).end(JSON.stringify({version: '0.9.1'})), 1500); return; }
  const [status, body] = FILES[req.url] ?? [404, 'not found'];
  res.writeHead(status, {'Content-Type': 'application/json', 'Access-Control-Allow-Origin': '*'}).end(body);
});
await new Promise(ok => server.listen(0, '127.0.0.1', ok));
const base = `http://127.0.0.1:${server.address().port}`;
try {
  eq(await fetchLatest(base + '/newer.json'), '0.9.1', 'fetch: newer');
  eq(await fetchLatest(base + '/same.json'), '0.9.0', 'fetch: same');
  eq(await fetchLatest(base + '/older.json'), '0.8.4', 'fetch: older');
  for (const f of ['/broken.json', '/html.json', '/wrong.json', '/huge.json', '/error.json', '/missing.json'])
    eq(await fetchLatest(base + f), null, 'fetch fails quietly: ' + f);
  eq(await fetchLatest(base + '/slow.json', undefined, 200), null, 'fetch: a timeout fails quietly');
  eq(await fetchLatest('http://127.0.0.1:9/none.json'), null, 'fetch: no server fails quietly');
  eq(seen.every(r => r.method === 'GET' && !r.url.includes('?') && r.cookie == null), true, 'every request a plain GET with no query and no cookie');

  const run = (file, memory = NO_MEMORY, now = T, current = '0.9.0') => checkForUpdate({current, memory, now, url: base + file});
  let r = await run('/newer.json');
  eq([r.asked, r.show, r.memory], [true, '0.9.1', {checkedAt: T, latest: '0.9.1', dismissed: null}], 'newer: asked, shown, remembered');
  const asked = seen.length;
  r = await run('/older.json', r.memory, T + EVERY_MS / 2);
  eq([r.asked, r.show, seen.length], [false, '0.9.1', asked], 'soon after: not asked again (no request), still shown from memory');
  r = await run('/same.json', r.memory, T + EVERY_MS);
  eq([r.asked, r.show, r.memory.latest], [true, null, '0.9.0'], 'four hours later, the file names this version: nothing shows');
  r = await run('/older.json', NO_MEMORY);
  eq([r.asked, r.show], [true, null], 'older: nothing shows');
  r = await run('/broken.json', {checkedAt: T - EVERY_MS, latest: '0.9.1', dismissed: null});
  eq([r.asked, r.show, r.memory], [true, '0.9.1', {checkedAt: T, latest: '0.9.1', dismissed: null}], 'broken: the check counts, what was known stays');
  r = await run('/broken.json', NO_MEMORY);
  eq([r.asked, r.show, r.memory.checkedAt], [true, null, T], 'broken with nothing known: nothing shows, and no second try for four hours');
  r = await run('/newer.json', {checkedAt: null, latest: null, dismissed: '0.9.1'});
  eq(r.show, null, 'newer but dismissed: nothing shows');
  r = await run('/newer.json', NO_MEMORY, T, '0.9.1');
  eq(r.show, null, 'already on it: nothing shows');
} finally { server.close(); }

console.log(`ok update check: ${checks} checks`);
