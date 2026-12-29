// Shared plumbing for the headless browser tests: a static server for the repo (with Range support, as Signal's
// footage needs) and a muted headless Google Chrome driven over the DevTools protocol. No dependencies: Node 22's
// global WebSocket and fetch, and a private copy of the installed Chrome (tests/lib/test-chrome.mjs).
//
// SILENCE: Chrome always runs with --mute-audio. Pages are the caller's to load with ?mute=1.
//
// Both ports are chosen by the OS (the server listens on port 0, Chrome on --remote-debugging-port=0 and reports its
// port in DevToolsActivePort), so any number of these tests can run side by side.
//
//   const {page, close} = await launch({root});
//   await page.goto(page.url('index.html?mute=1'));
//   await page.eval('1 + 1');               // Runtime.evaluate, awaits promises, returns by value
//   await page.key('a');                     // a trusted key press (keyDown + char + keyUp)
//   await page.click(x, y);                  // a trusted mouse click
import {freshWasm} from './wasm-fresh.cjs';
import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import {createReadStream, existsSync, readFileSync, readdirSync, statSync} from 'node:fs';
import {chromeProfile, chromeFlags} from './chrome-profile.mjs';
import {testChrome} from './test-chrome.mjs';
import {extname, join, normalize, sep} from 'node:path';

export const sleep = ms => new Promise(r => setTimeout(r, ms));
// Not the installed Chrome app: a private copy with its own bundle identity, so a test never blocks the Chrome in use
// (tests/lib/test-chrome.mjs). CHROME=<path> overrides.
export const CHROME = testChrome();

const MIME = {'.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json',
  '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.svg': 'image/svg+xml', '.webp': 'image/webp', '.mp4': 'video/mp4', '.m4a': 'audio/mp4',
  '.mp3': 'audio/mpeg', '.wav': 'audio/wav', '.ogg': 'audio/ogg', '.flac': 'audio/flac', '.glb': 'model/gltf-binary', '.gltf': 'model/gltf+json', '.woff2': 'font/woff2',
  '.ttf': 'font/ttf', '.bin': 'application/octet-stream', '.ktx2': 'image/ktx2', '.hdr': 'application/octet-stream', '.txt': 'text/plain',
  '.wasm': 'application/wasm', '.webmanifest': 'application/manifest+json'};

// The pages run the .js compiled beside each .ts (npm run build:ts). A source changed since, by an edit or a merge, would
// have a test judge the old code, so nothing is served then. The same goes for the .wasm files (wasm-fresh.cjs). A folder
// without sources (a release) is served as it is.
function compiled(root) {
  freshWasm(root);
  for (const dir of ['src', 'scenes']) {
    if (!existsSync(join(root, dir))) continue;
    for (const name of readdirSync(join(root, dir), {recursive: true})) {
      if (!name.endsWith('.ts') || name.endsWith('.d.ts')) continue;
      const source = join(root, dir, name), js = statSync(source.slice(0, -3) + '.js', {throwIfNoEntry: false});
      if (!js || js.mtimeMs < statSync(source).mtimeMs) throw Error(join(dir, name) + ' is newer than its compiled code. Run npm run build:ts first.');
    }
  }
}

// A static server for `root` on 127.0.0.1 (port 0: the OS picks). Resolves {server, port, base, offline}.
//   opts: {prefix '/' (the URL path root is served under, e.g. a release's basePath '/note/'), headers {} (sent with
//   every response, e.g. a release's headers.json)}. Setting `offline = true` on the result drops every request's
//   connection, as a network that has gone away.
export function serve(root, port = 0, {prefix = '/', headers = {}} = {}) {
  compiled(root);
  const state = {offline: false};
  const server = createServer((req, res) => {
    if (state.offline) { req.socket.destroy(); return; }
    let path;
    try { path = decodeURIComponent(new URL(req.url, 'http://x').pathname); } catch { res.writeHead(400).end(); return; }
    if (prefix !== '/') { if (path === prefix.slice(0, -1)) { res.writeHead(308, {Location: prefix}).end(); return; } if (!path.startsWith(prefix)) { res.writeHead(404).end(); return; } path = path.slice(prefix.length - 1); }
    if (path.endsWith('/')) path += 'index.html';
    const file = normalize(join(root, path));
    if (!file.startsWith(root + sep) && file !== root) { res.writeHead(403).end(); return; }
    let st; try { st = statSync(file); } catch { res.writeHead(404).end('not found'); return; }
    if (!st.isFile()) { res.writeHead(404).end(); return; }
    const head = {...headers, 'Content-Type': MIME[extname(file).toLowerCase()] || 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Cache-Control': 'no-cache'};
    const m = /bytes=(\d*)-(\d*)/.exec(req.headers.range || '');
    if (m) {
      const start = m[1] ? +m[1] : st.size - +m[2], end = Math.min(m[1] && m[2] ? +m[2] : st.size - 1, st.size - 1);
      if (start >= st.size || start > end) { res.writeHead(416, {'Content-Range': `bytes */${st.size}`}).end(); return; }
      res.writeHead(206, {...head, 'Content-Range': `bytes ${start}-${end}/${st.size}`, 'Content-Length': end - start + 1});
      createReadStream(file, {start, end}).pipe(res);
    } else { res.writeHead(200, {...head, 'Content-Length': st.size}); req.method === 'HEAD' ? res.end() : createReadStream(file).pipe(res); }
  });
  return new Promise((ok, fail) => { server.on('error', fail); server.listen(port, '127.0.0.1', () => { const p = server.address().port;
    ok(Object.assign(state, {server, port: p, base: `http://127.0.0.1:${p}${prefix}`})); }); });
}

// A CDP session over one WebSocket: send(method, params) -> result, on(fn) for events, once(method, ms).
export function session(ws) {
  let id = 0; const pending = new Map(), listeners = [];
  ws.onmessage = e => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) { const [ok, fail, method] = pending.get(m.id); pending.delete(m.id); m.error ? fail(Error(method + ': ' + m.error.message)) : ok(m.result); }
    else if (m.method) for (const l of [...listeners]) l(m);
  };
  ws.onclose = () => { for (const [, [, fail, method]] of pending) fail(Error(method + ': the DevTools connection closed')); pending.clear(); };
  const send = (method, params = {}) => new Promise((ok, fail) => { const i = ++id; pending.set(i, [ok, fail, method]); ws.send(JSON.stringify({id: i, method, params})); });
  const on = fn => { listeners.push(fn); return () => { const at = listeners.indexOf(fn); if (at >= 0) listeners.splice(at, 1); }; };
  const once = (method, ms = 60000) => new Promise((ok, fail) => {
    const t = setTimeout(() => { off(); fail(Error('timeout waiting for ' + method)); }, ms);
    const off = on(m => { if (m.method === method) { clearTimeout(t); off(); ok(m.params); } });
  });
  return {send, on, once};
}

// Keys CDP needs a code and a key code for (the browser's own handling); letters and digits are worked out.
const NAMED = {' ': ['Space', 32], Enter: ['Enter', 13], Escape: ['Escape', 27], Backspace: ['Backspace', 8], Delete: ['Delete', 46], Tab: ['Tab', 9],
  Home: ['Home', 36], End: ['End', 35], ArrowLeft: ['ArrowLeft', 37], ArrowUp: ['ArrowUp', 38], ArrowRight: ['ArrowRight', 39], ArrowDown: ['ArrowDown', 40],
  ']': ['BracketRight', 221], '[': ['BracketLeft', 219], '}': ['BracketRight', 221], '{': ['BracketLeft', 219], ';': ['Semicolon', 186], "'": ['Quote', 222], '=': ['Equal', 187], '-': ['Minus', 189]};
function keyInfo(k) {
  if (NAMED[k]) return NAMED[k];
  if (/^[a-z]$/i.test(k)) return ['Key' + k.toUpperCase(), k.toUpperCase().charCodeAt(0)];
  if (/^[0-9]$/.test(k)) return ['Digit' + k, k.charCodeAt(0)];
  throw Error('no key code for ' + JSON.stringify(k));
}

// Launch muted headless Chrome with a fresh profile and attach to its first page.
//   opts: {root (served when given), serving (serve()'s opts), width 1440, height 900, flags [], timeout ms for the
//   whole run (kills it)}
// Resolves {page, base, served, newPage, chrome, close}. close() is also run on exit; chrome() is the launch as the
// profile saw it ({pid, command, clones}: tests/lib/chrome-profile.mjs, cloneFaults); newPage({width, height}) opens a second
// page in the same browser.
export async function launch({root = null, serving = {}, width = 1440, height = 900, flags = [], chrome = CHROME} = {}) {
  const served = root ? await serve(root, 0, serving) : null;
  // Removed on close, on exit and on SIGINT/SIGTERM (tests/lib/chrome-profile.mjs).
  const temp = chromeProfile('note-browser-'), profile = temp.dir;
  // chromeFlags: no code-sign clone of the app bundle (tests/lib/chrome-profile.mjs).
  const proc = temp.own(spawn(chrome, chromeFlags(['--headless=new', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
    '--no-first-run', '--no-default-browser-check', '--autoplay-policy=no-user-gesture-required', '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--hide-scrollbars', `--window-size=${width},${height}`,
    // Motion on, whatever the machine asks: CI's machines have Reduce motion set, and these tests watch things move (one
    // that wants it reduced asks the page, with Emulation.setEmulatedMedia).
    '--force-prefers-no-reduced-motion',
    ...flags, 'about:blank']), {stdio: 'ignore'}));
  // Closing: Chrome is asked to close (Browser.close) and given a few seconds to exit cleanly, then the profile goes
  // (which kills it if it is still there, and removes a code-sign clone it left). On the process's exit (a test that
  // calls process.exit, a failure) the profile goes at once.
  let closed = false, finished = false, closing = null, askClose = null;
  const finish = () => {
    if (finished) return; finished = true;
    temp.remove();
    try { served?.server.close(); served?.server.closeAllConnections?.(); } catch (_) {}
  };
  const exited = ms => new Promise(ok => { if (proc.exitCode != null || proc.signalCode != null) return ok(); const t = setTimeout(ok, ms); proc.once('exit', () => { clearTimeout(t); ok(); }); });
  const close = () => {
    if (closed) return closing || Promise.resolve(); closed = true;
    if (!askClose || proc.exitCode != null || proc.signalCode != null) { finish(); return Promise.resolve(); }
    return closing = (async () => { try { await Promise.race([askClose().catch(() => {}), sleep(1500)]); } catch (_) {} await exited(4000); finish(); })();
  };
  process.on('exit', finish);
  try {
    const portFile = join(profile, 'DevToolsActivePort');
    let cdpPort = null, target = null;
    for (let i = 0; i < 200 && !target; i++) {
      await sleep(50);
      if (!cdpPort && existsSync(portFile)) cdpPort = +readFileSync(portFile, 'utf8').split('\n')[0] || null;
      if (cdpPort) try { target = (await (await fetch(`http://127.0.0.1:${cdpPort}/json/list`)).json()).find(t => t.type === 'page'); } catch (_) {}
    }
    if (!target) throw Error('Chrome DevTools did not start');
    temp.markClone();
    const ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = () => fail(Error('could not attach to Chrome')); });
    const page = makePage(session(ws), {base: served?.base, width, height});
    askClose = () => page.send('Browser.close');
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    await page.send('Emulation.setFocusEmulationEnabled', {enabled: true});
    for (const d of ['Page', 'Runtime']) await page.send(d + '.enable');
    const others = [];
    /** A second page in the same browser (same profile, same origin: a second window of the app, such as the Export
        window), at its own size. Its close() closes its tab. */
    async function newPage({width: w = width, height: ht = height} = {}) {
      const t = await (await fetch(`http://127.0.0.1:${cdpPort}/json/new?about:blank`, {method: 'PUT'})).json();
      const socket = new WebSocket(t.webSocketDebuggerUrl);
      await new Promise((ok, fail) => { socket.onopen = ok; socket.onerror = () => fail(Error('could not attach to the new page')); });
      const other = makePage(session(socket), {base: served?.base, width: w, height: ht});
      await other.send('Emulation.setDeviceMetricsOverride', {width: w, height: ht, deviceScaleFactor: 1, mobile: false});
      await other.send('Emulation.setFocusEmulationEnabled', {enabled: true});
      for (const d of ['Page', 'Runtime']) await other.send(d + '.enable');
      other.close = async () => { try { socket.close(); } catch (_) {} try { await fetch(`http://127.0.0.1:${cdpPort}/json/close/${t.id}`); } catch (_) {} };
      others.push(other);
      return other;
    }
    return {page, base: served?.base, served, newPage, chrome: () => temp.launched(), close: () => { for (const o of others) try { o.close(); } catch (_) {} return close().then(() => { try { ws.close(); } catch (_) {} }); }};
  } catch (e) { close(); throw e; }
}

function makePage({send, on, once}, {base}) {
  const page = {send, on, once, base,
    url: path => new URL(path, base).href,
    // Evaluate in the page; awaits promises, returns by value, throws the page's exception. A promise that has not
    // settled after `ms` is an error, so a test never waits for ever.
    async eval(expression, ms = 300000) {
      let timer;
      const late = new Promise((_, fail) => { timer = setTimeout(() => fail(Error(`no answer after ${ms} ms from: ${String(expression).slice(0, 200)}`)), ms); });
      const r = await Promise.race([send('Runtime.evaluate', {expression, returnByValue: true, awaitPromise: true}), late])
        .finally(() => clearTimeout(timer));
      if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
      return r.result.value;
    },
    // Navigate and wait for the load event.
    async goto(url, ms = 60000) { const loaded = once('Page.loadEventFired', ms); await send('Page.navigate', {url}); await loaded; },
    async reload(ms = 60000) { const loaded = once('Page.loadEventFired', ms); await send('Page.reload', {ignoreCache: false}); await loaded; },
    // Poll an expression until it is truthy; resolves its value or throws `what` on timeout.
    async waitFor(expression, {timeout = 15000, interval = 100, what = expression} = {}) {
      const t0 = Date.now(); let last;
      while (Date.now() - t0 < timeout) {
        try { last = await page.eval(expression); if (last) return last; } catch (e) { last = e.message; }
        await sleep(interval);
      }
      throw Error(`timed out after ${timeout} ms waiting for ${what} (last: ${JSON.stringify(last)})`);
    },
    // Trusted keys, as a person's: keyDown (with its text for printable keys), then keyUp.
    async keyDown(k, modifiers = 0) {
      const [code, kc] = keyInfo(k), printable = k.length === 1 && !(modifiers & ~8);
      await send('Input.dispatchKeyEvent', {type: printable ? 'keyDown' : 'rawKeyDown', key: k, code, windowsVirtualKeyCode: kc, modifiers, ...(printable ? {text: k, unmodifiedText: k} : {})});
    },
    async keyUp(k, modifiers = 0) { const [code, kc] = keyInfo(k); await send('Input.dispatchKeyEvent', {type: 'keyUp', key: k, code, windowsVirtualKeyCode: kc, modifiers}); },
    async key(k, modifiers = 0, hold = 0) { await page.keyDown(k, modifiers); if (hold) await sleep(hold); await page.keyUp(k, modifiers); },
    mouse(type, x, y, extra = {}) {
      // A held move names its button, as a real drag's does: without it a busy Chrome can take the pointer's capture away
      // at the first move, and the drag ends where it began.
      return send('Input.dispatchMouseEvent', {type, x, y, button: type === 'mouseMoved' && !extra.held ? 'none' : 'left',
        buttons: type === 'mousePressed' || (type === 'mouseMoved' && extra.held) ? 1 : 0, clickCount: type === 'mouseMoved' ? 0 : 1, ...extra});
    },
    async click(x, y, modifiers = 0) { await page.mouse('mouseMoved', x, y); await page.mouse('mousePressed', x, y, {modifiers}); await page.mouse('mouseReleased', x, y, {modifiers}); },
    // The centre of the first element matching a CSS selector that is laid out (null when none is).
    box(selector) {
      return page.eval(`(() => { for (const e of document.querySelectorAll(${JSON.stringify(selector)})) { const r = e.getBoundingClientRect();
        if (r.width && r.height) return {x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height}; } return null; })()`);
    },
    // A trusted click on the centre of the first laid-out element matching a selector.
    async clickOn(selector, what = selector) {
      const b = await page.box(selector);
      if (!b) throw Error(`nothing to click: ${what} (${selector}) is not on screen`);
      await page.click(b.x, b.y);
      return b;
    },
  };
  return page;
}
