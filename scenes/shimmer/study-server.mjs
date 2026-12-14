#!/usr/bin/env node
/* Shimmer study server (development only: never shipped): serves the worktree root on 127.0.0.1 and stores stills and film frames the study page posts.
     node scenes/shimmer/study-server.mjs --port=8086 [--main=<NOTE checkout holding the Signal videos>]
   GET  /                      redirects to /scenes/shimmer/study.html?play=1
   GET  /media/<clip>.mp4|jpg  Signal's footage, from the main checkout's scenes/signal/assets/collection (byte ranges)
   GET  /gust-study/<path>     the approved look-dev folder, artifacts/scenes/gust-study in the main checkout (read only)
   GET  /<path>                static file under the root (no traversal out of it)
   POST /__still/[<folder>/]<name>.png  body = PNG bytes; written to artifacts/shimmer/stills/[<folder>/]<name>.png
                                (folder and name: [a-z0-9-]+)
   POST /__film/<name>/<00000>.png  body = PNG bytes; written to artifacts/shimmer/film/<name>/<00000>.png (name [a-z0-9-]+)
   POST /__film/<name>/<00000>.rgba?w=&h=  (and /__still/....rgba?w=&h= the same way)  body = raw RGBA from gl.readPixels (bottom row first); encoded here as the PNG
                                (the page's own PNG encoder takes about a second a frame) */
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import zlib from 'node:zlib';

const CRC = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
const crc32 = buf => { let c = -1; for (let i = 0; i < buf.length; i++) c = CRC[(c ^ buf[i]) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
const chunk = (type, data) => {
  const out = Buffer.alloc(12 + data.length), td = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  out.writeUInt32BE(data.length, 0); td.copy(out, 4); out.writeUInt32BE(crc32(td), 8 + data.length);
  return out;
};
/** Raw RGBA rows, bottom first (as gl.readPixels gives them), to an RGB PNG. */
function pngFromRGBA(raw, w, h) {
  const rows = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    const src = (h - 1 - y) * w * 4, dst = y * (w * 3 + 1);
    rows[dst] = 0;
    for (let x = 0; x < w; x++) { rows[dst + 1 + x * 3] = raw[src + x * 4]; rows[dst + 2 + x * 3] = raw[src + x * 4 + 1]; rows[dst + 3 + x * 3] = raw[src + x * 4 + 2]; }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2; ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(rows, {level: 3})), chunk('IEND', Buffer.alloc(0))]);
}

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const stills = path.join(root, 'artifacts', 'shimmer', 'stills');
const films = path.join(root, 'artifacts', 'shimmer', 'film');
const portArg = process.argv.find(a => a.startsWith('--port='));
const port = portArg ? Number(portArg.slice(7)) : 8086;
const mainArg = process.argv.find(a => a.startsWith('--main='));
const main = mainArg ? path.resolve(mainArg.slice(7)) : path.resolve(root, '..', '..', '..');
const mounts = {'/media/': path.join(main, 'scenes', 'signal', 'assets', 'collection'), '/gust-study/': path.join(main, 'artifacts', 'scenes', 'gust-study')};
const TYPES = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8', '.json': 'application/json', '.wasm': 'application/wasm', '.png': 'image/png',
  '.jpg': 'image/jpeg', '.mp4': 'video/mp4', '.f32': 'application/octet-stream', '.jpeg': 'image/jpeg', '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.ts': 'text/plain; charset=utf-8'
};

const server = http.createServer((req, res) => {
  const url = new URL(req.url || '/', 'http://127.0.0.1');
  const send = (code, body, type = 'text/plain; charset=utf-8') => { res.writeHead(code, {'content-type': type, 'cache-control': 'no-store'}); res.end(body); };
  // Clip picking: the list of every Signal clip, and the owner's picks written to artifacts/shimmer/picks.json.
  if (url.pathname === '/__clips') {
    const ids = fs.readdirSync(mounts['/media/']).filter(f => /^c[0-9]+-[0-9]+\.mp4$/.test(f)).map(f => f.slice(0, -4)).sort();
    return send(200, JSON.stringify(ids), 'application/json');
  }
  if (url.pathname === '/__picks' && req.method === 'POST') {
    const chunks = [];
    req.on('data', c => chunks.push(c));
    req.on('end', () => {
      try {
        const picks = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        if (!Array.isArray(picks) || !picks.every(p => typeof p === 'string' && /^c[0-9]+-[0-9]+$/.test(p))) return send(400, 'bad picks');
        fs.mkdirSync(path.join(root, 'artifacts', 'shimmer'), {recursive: true});
        fs.writeFileSync(path.join(root, 'artifacts', 'shimmer', 'picks.json'), JSON.stringify(picks, null, 1) + '\n');
        send(200, JSON.stringify({ok: true, count: picks.length}), 'application/json');
      } catch { send(400, 'bad json'); }
    });
    return;
  }
  if (url.pathname === '/__picks') {
    const f = path.join(root, 'artifacts', 'shimmer', 'picks.json');
    return send(200, fs.existsSync(f) ? fs.readFileSync(f) : '[]', 'application/json');
  }
  const film = req.method === 'POST' && url.pathname.startsWith('/__film/');
  if (film || (req.method === 'POST' && url.pathname.startsWith('/__still/'))) {
    const m = film ? /^\/__film\/([a-z0-9-]+\/[0-9]{5})\.(png|rgba)$/.exec(url.pathname) : /^\/__still\/((?:[a-z0-9-]+\/)?[a-z0-9-]+)\.(png|rgba)$/.exec(url.pathname);
    if (!m) return send(400, film ? 'bad film frame name' : 'bad still name');
    const chunks = [];
    let size = 0;
    req.on('data', c => { size += c.length; if (size > 64 * 1024 * 1024) req.destroy(); else chunks.push(c); });
    req.on('end', () => {
      let body = Buffer.concat(chunks);
      if (m[2] === 'rgba') {
        const w = Number(url.searchParams.get('w')), h = Number(url.searchParams.get('h'));
        if (!(w > 0 && h > 0 && w * h * 4 === body.length)) return send(400, 'raw frame size does not match w x h');
        body = pngFromRGBA(body, w, h);
      }
      if (body.length < 8 || body.readUInt32BE(0) !== 0x89504e47) return send(400, 'not a PNG');
      const file = path.join(film ? films : stills, m[1] + '.png');
      fs.mkdirSync(path.dirname(file), {recursive: true});
      fs.writeFileSync(file, body);
      send(200, JSON.stringify({saved: path.relative(root, file), bytes: body.length}), 'application/json');
    });
    return;
  }
  if (req.method !== 'GET' && req.method !== 'HEAD') return send(405, 'method not allowed');
  if (url.pathname === '/') { res.writeHead(302, {location: '/scenes/shimmer/study.html?play=1'}); return res.end(); }
  let rel;
  try { rel = decodeURIComponent(url.pathname); } catch { return send(400, 'bad path'); }
  let base = root, sub = rel;
  for (const [prefix, dir] of Object.entries(mounts)) if (rel.startsWith(prefix)) { base = dir; sub = '/' + rel.slice(prefix.length); }
  const file = path.resolve(base, '.' + sub);
  if (file !== base && !file.startsWith(base + path.sep)) return send(403, 'forbidden');
  if (path.basename(file).startsWith('._')) return send(404, 'not found');
  fs.stat(file, (err, st) => {
    if (err || !st.isFile()) return send(404, 'not found');
    const type = TYPES[path.extname(file).toLowerCase()] || 'application/octet-stream';
    // Byte ranges, so the video element can seek.
    const range = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range || '');
    if (range && (range[1] || range[2])) {
      let start = range[1] ? Number(range[1]) : Math.max(0, st.size - Number(range[2]));
      let end = range[1] && range[2] ? Math.min(Number(range[2]), st.size - 1) : st.size - 1;
      if (start > end || start >= st.size) { res.writeHead(416, {'content-range': 'bytes */' + st.size}); return res.end(); }
      res.writeHead(206, {'content-type': type, 'content-length': end - start + 1, 'content-range': `bytes ${start}-${end}/${st.size}`, 'accept-ranges': 'bytes', 'cache-control': 'no-store'});
      if (req.method === 'HEAD') return res.end();
      return fs.createReadStream(file, {start, end}).pipe(res);
    }
    res.writeHead(200, {'content-type': type, 'content-length': st.size, 'accept-ranges': 'bytes', 'cache-control': 'no-store'});
    if (req.method === 'HEAD') return res.end();
    fs.createReadStream(file).pipe(res);
  });
});
server.listen(port, '127.0.0.1', () => console.log('Shimmer study on http://127.0.0.1:' + port + '/'));
// Exit cleanly when the launcher stops us: stop listening, drop idle keep-alive sockets, and don't wait forever.
for (const signal of ['SIGTERM', 'SIGINT']) process.on(signal, () => {
  server.close(() => process.exit(0));
  server.closeAllConnections?.();
  setTimeout(() => process.exit(0), 1000).unref();
});
