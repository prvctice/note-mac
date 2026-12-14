#!/usr/bin/env node
/* Local development: the TypeScript build in watch mode beside the local NOTE server (scripts/preview-server.mjs:
   the repo root on 127.0.0.1, with Range support). Ctrl-C stops both.

   npm run dev                  http://127.0.0.1:8882
   npm run dev -- --port=8890   another port */
import {spawn} from 'node:child_process';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const port = process.argv.find(a => a.startsWith('--port='));
console.log('Rust website: http://127.0.0.1:' + (port?.split('=')[1] || '8882') + '/');
const children = [
  spawn(process.execPath, [path.join(root, 'scripts/build-ts.mjs'), '--watch'], {cwd: root, stdio: 'inherit'}),
  spawn(process.execPath, [path.join(root, 'scripts/preview-server.mjs'), ...(port ? [port] : [])], {cwd: root, stdio: 'inherit'}),
];
const stop = code => { for (const c of children) if (c.exitCode === null) c.kill('SIGTERM'); process.exit(code); };
for (const c of children) c.on('exit', code => stop(code ?? 1));
process.on('SIGINT', () => stop(0));
process.on('SIGTERM', () => stop(0));
