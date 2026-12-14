#!/usr/bin/env node
// Serve a play build (node scripts/build-release.mjs --play) on this computer only, as any plain static web server
// would: http://127.0.0.1:<port><base>. Open that address in a browser to play. Ctrl-C stops it. Nothing is uploaded.
//   node scripts/serve-play.mjs <play build folder (its site/)> [--port=8080] [--base=/play/]
import {createServer} from 'node:http';
import {createReadStream, statSync} from 'node:fs';
import {extname, join, normalize, resolve, sep} from 'node:path';

const opt = name => process.argv.find(a => a.startsWith('--' + name + '='))?.slice(name.length + 3);
const folder = process.argv.slice(2).find(a => !a.startsWith('--'));
if (!folder) { console.error('usage: serve-play.mjs <folder> [--port=8080] [--base=/play/]'); process.exit(2); }
const root = resolve(folder), port = Number(opt('port') || 8080), base = opt('base') || '/play/';
const MIME = {'.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json',
  '.webmanifest': 'application/manifest+json', '.wasm': 'application/wasm', '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg',
  '.svg': 'image/svg+xml', '.webp': 'image/webp', '.glb': 'model/gltf-binary', '.gltf': 'model/gltf+json', '.bin': 'application/octet-stream',
  '.mp4': 'video/mp4', '.txt': 'text/plain', '.md': 'text/plain'};
createServer((req, res) => {
  let path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  // --root-page: / answers with the build's page, as a host that serves one page at two addresses does (the page
  // then needs its <base>: build-release.mjs --play --base=<base>).
  if (process.argv.includes('--root-page') && (path === '/' || path === '/index.html')) path = base + 'index.html';
  if (path === base.slice(0, -1)) { res.writeHead(308, {Location: base}).end(); return; }
  if (!path.startsWith(base)) { res.writeHead(404).end('not found'); return; }
  path = path.slice(base.length - 1);
  if (path.endsWith('/')) path += 'index.html';
  const file = normalize(join(root, path));
  if (!file.startsWith(root + sep)) { res.writeHead(403).end(); return; }
  let st; try { st = statSync(file); } catch { res.writeHead(404).end('not found'); return; }
  if (!st.isFile()) { res.writeHead(404).end(); return; }
  res.writeHead(200, {'Content-Type': MIME[extname(file).toLowerCase()] || 'application/octet-stream', 'Content-Length': st.size, 'Cache-Control': 'no-cache'});
  createReadStream(file).pipe(res);
}).listen(port, '127.0.0.1', () => console.log(`NOTE play build: http://127.0.0.1:${port}${base}  (Ctrl-C stops it)`));
