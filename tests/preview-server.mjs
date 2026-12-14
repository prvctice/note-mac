import assert from 'node:assert/strict';
import {once} from 'node:events';
import {createPreviewServer} from '../scripts/preview-server.mjs';

const server = createPreviewServer().listen(0, '127.0.0.1');
await once(server, 'listening');
const base = 'http://127.0.0.1:' + server.address().port;
try {
  const home = await fetch(base + '/?song=1', {redirect: 'manual'});
  assert.equal(home.status, 307);
  assert.equal(home.headers.get('location'), '/?song=1&engine=web');
  const page = base + '/index.html?engine=web';
  const head = await fetch(page, {method: 'HEAD'});
  assert.equal(head.status, 200);
  assert.equal(await head.text(), '');
  const part = await fetch(page, {headers: {Range: 'bytes=1-8'}});
  assert.equal(part.status, 206);
  assert.equal((await part.arrayBuffer()).byteLength, 8);
  assert.equal((await fetch(base + '/scripts/install.sh')).status, 404);
  const retired = base + '/api/song-import';
  assert.equal((await fetch(retired)).status, 404);
  assert.equal((await fetch(retired, {method: 'POST'})).status, 405);
  console.log('PASS local preview, byte ranges and retired import endpoint');
} finally {
  server.close();
  server.closeAllConnections();
}
