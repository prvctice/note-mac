// The app's ES modules (src/, scenes/; the emitted .js beside each .ts, which scripts/test.mjs builds first) in a
// node:vm context of the test's own: fake timers, a fake indexedDB, a worklet scope, a fresh copy per context.
//
//   const {run} = require('./lib/modules.cjs');
//   const context = vm.createContext({setTimeout, clearTimeout});
//   const {NoteLooper, NoteTransport} = run(['src/record/note-looper.js', 'src/audio/audio-transport.js'], context);
//
// Each file is linked as the page links it: its relative imports load into the same context first (each file once
// per context, so two files that import the same module share it, as on the page), then its body runs in strict mode
// with import.meta.url its own file: URL (options.url overrides it for the files named). run() returns the named
// files' exports, merged (live bindings: an export read later reads its current value). Tests that need no globals of
// their own require() the files instead: Node loads them as ES modules, one instance per process.
//
// The emitted forms it links (TypeScript's output): `import {a, b as c} from './x.js';`, `import * as X from …`,
// `import './x.js';`, `export {a, b as c};`, `export {a} from './x.js';`, and `export function|class|const|let|var`
// declarations. Anything else (a bare specifier, export default) throws, so a test never runs a different graph than
// the page does.
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm'), {pathToFileURL} = require('node:url');

const ROOT = path.resolve(__dirname, '..', '..');
const linked = new WeakMap();

const names = list => list.split(',').map(s => s.trim()).filter(Boolean).map(s => { const [local, as] = s.split(/\s+as\s+/); return {local, as: as || local}; });

function transform(file, text) {
  const imports = [], exports = [];
  const spec = s => { if (!/^\.{1,2}\//.test(s)) throw new Error(file + ': only relative imports link in a vm (' + s + ')'); imports.push(s); return '__import(' + (imports.length - 1) + ')'; };
  let body = text
    .replace(/^import\s*\{([^}]*)\}\s*from\s*'([^']+)';?[ \t]*$/gm, (_, list, s) => 'const {' + names(list).map(n => n.local === n.as ? n.local : n.local + ': ' + n.as).join(', ') + '} = ' + spec(s) + ';')
    .replace(/^import\s*\*\s*as\s+([\w$]+)\s+from\s*'([^']+)';?[ \t]*$/gm, (_, name, s) => 'const ' + name + ' = ' + spec(s) + ';')
    .replace(/^import\s*'([^']+)';?[ \t]*$/gm, (_, s) => spec(s) + ';')
    .replace(/^export\s*\{([^}]*)\}\s*from\s*'([^']+)';?[ \t]*$/gm, (_, list, s) => { const from = spec(s); names(list).forEach(n => exports.push({as: n.as, get: from + '.' + n.local})); return ''; })
    .replace(/^export\s*\{([^}]*)\};?[ \t]*$/gm, (_, list) => { names(list).forEach(n => exports.push({as: n.as, get: n.local})); return ''; })
    .replace(/^export\s+((?:async\s+)?function\*?|class)\s+([\w$]+)/gm, (_, kind, name) => { exports.push({as: name, get: name}); return kind + ' ' + name; })
    .replace(/^export\s+(const|let|var)\s+(\{[^}=]*\}|[\w$]+)/gm, (_, kind, decl) => {
      (decl.startsWith('{') ? names(decl.slice(1, -1)).map(n => n.as) : [decl]).forEach(name => exports.push({as: name, get: name}));
      return kind + ' ' + decl;
    })
    .replace(/\bimport\.meta\.url\b/g, '__meta.url');
  if (/^\s*(import|export)\b/m.test(body)) throw new Error(file + ': a module form this linker does not know (tests/lib/modules.cjs)');
  // A later export of a const/let declared on the same line ("export const a = 1, b = 2") names only its first binding.
  const getters = exports.map(e => JSON.stringify(e.as) + ': {enumerable: true, configurable: true, get: () => ' + e.get + '}').join(', ');
  return {imports, source: '(function (__import, __meta) {\n"use strict";\n' + body + '\nreturn Object.defineProperties({}, {' + getters + '});\n})'};
}

function load(file, context, url) {
  const abs = path.resolve(ROOT, file), cache = linked.get(context) || new Map();
  linked.set(context, cache);
  if (cache.has(abs)) return cache.get(abs);
  const rel = path.relative(ROOT, abs), {imports, source} = transform(rel, fs.readFileSync(abs, 'utf8'));
  const deps = imports.map(s => load(path.join(path.dirname(abs), s.split('?')[0]), context));
  const fn = vm.runInContext(source, context, {filename: rel});
  cache.set(abs, null); // a cycle would read an unfinished module: the page has none
  const exported = fn(i => deps[i], {url: url || pathToFileURL(abs).href});
  cache.set(abs, exported);
  return exported;
}

// files: one path or several (relative to the repo root); options.url: import.meta.url for those files;
// options.use: {file: exports} modules the context links to as they are (instances from Node's own realm, so the
// objects they make compare deep-equal with the test's), instead of loading its own copy.
function run(files, context, {url, use = {}} = {}) {
  const cache = linked.get(context) || new Map();
  linked.set(context, cache);
  for (const [file, e] of Object.entries(use)) cache.set(path.resolve(ROOT, file), e);
  const exports = {};
  for (const file of [].concat(files)) {
    const e = load(file, context, url);
    for (const key of Object.keys(e)) Object.defineProperty(exports, key, Object.getOwnPropertyDescriptor(e, key));
  }
  return exports;
}

module.exports = {run, transform};
