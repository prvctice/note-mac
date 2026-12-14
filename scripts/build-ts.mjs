#!/usr/bin/env node
/* TypeScript build for NOTE: type-checks tsconfig.json's program and writes each src/**\/*.ts and scenes/**\/*.ts as the
   .js beside it (no bundling, no outDir), then lists those outputs in .gitignore.

   node scripts/build-ts.mjs                    check + emit, sync the .gitignore block (npm run build)
   node scripts/build-ts.mjs --noEmit           check only (npm run check)
   node scripts/build-ts.mjs --watch            check + emit on every change (npm run dev runs this)
   node scripts/build-ts.mjs --project <dir>    build another copy, e.g. the release builder's clean archive
   node scripts/build-ts.mjs --no-ignore        leave .gitignore alone (the release builder passes it)
   node scripts/build-ts.mjs --typescript <dir> the typescript package to use (else $NOTE_TYPESCRIPT, else the nearest
                                                node_modules/typescript above the project or this script)

   Why not plain `tsc -p`: with allowJs and no outDir, tsc refuses to build (TS5055) as soon as a .ts file imports a .js
   module, because it would also "emit" that .js over itself. This runs the same compiler and writes only the outputs
   of .ts sources, so .ts files can import the not-yet-converted .js modules. */
import fs from 'node:fs';
import path from 'node:path';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2), flag = n => argv.includes(n), value = n => { const i = argv.indexOf(n); return i < 0 ? null : argv[i + 1]; };
const project = path.resolve(value('--project') || path.join(here, '..'));
const configPath = path.join(project, 'tsconfig.json');

export function findTypeScript(starts) {
  const explicit = value('--typescript') || process.env.NOTE_TYPESCRIPT;
  if (explicit) return path.resolve(explicit);
  for (const start of starts) for (let dir = start; ; dir = path.dirname(dir)) {
    const candidate = path.join(dir, 'node_modules', 'typescript');
    if (fs.existsSync(path.join(candidate, 'package.json'))) return candidate;
    if (path.dirname(dir) === dir) break;
  }
  return null;
}
// The .gitignore block lists every emitted file, so a converted module's .js is never committed by accident.
const BEGIN = '# >>> TypeScript output (scripts/build-ts.mjs keeps this list; do not edit by hand)', END = '# <<< TypeScript output';
export function tsSources(dir) {
  const out = [];
  const walk = d => { for (const e of fs.readdirSync(d, {withFileTypes: true})) {
    if (e.name.startsWith('.') || e.name === 'node_modules') continue;
    const p = path.join(d, e.name);
    if (e.isDirectory()) walk(p); else if (/\.ts$/.test(e.name) && !/\.d\.ts$/.test(e.name)) out.push(path.relative(dir, p).split(path.sep).join('/'));
  } };
  for (const top of ['src', 'scenes']) if (fs.existsSync(path.join(dir, top))) walk(path.join(dir, top));
  return out.sort();
}
export function ignoreBlock(dir) { return [BEGIN, ...tsSources(dir).map(f => '/' + f.replace(/\.ts$/, '.js')), END].join('\n'); }
export function syncIgnore(dir) {
  const file = path.join(dir, '.gitignore'), text = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
  const block = ignoreBlock(dir), at = text.indexOf(BEGIN), end = text.indexOf(END);
  const next = at >= 0 && end > at ? text.slice(0, at) + block + text.slice(end + END.length) : text.replace(/\n*$/, '\n\n') + block + '\n';
  if (next !== text) fs.writeFileSync(file, next);
}

if (path.resolve(process.argv[1] || '') === fileURLToPath(import.meta.url)) {
  const tsDir = findTypeScript([project, here]);
  if (!tsDir || !fs.existsSync(path.join(tsDir, 'package.json'))) {
    console.error('TypeScript is not installed: run npm install in the NOTE checkout' +
      ' (or point --typescript / NOTE_TYPESCRIPT at a node_modules/typescript folder).');
    process.exit(2);
  }
  const ts = createRequire(path.join(tsDir, 'package.json'))('typescript');

  // Only a .ts source's output is written: X.js when X.ts exists (never a .js input over itself).
  const fromTs = file => /\.js$/.test(file) && fs.existsSync(file.replace(/\.js$/, '.ts'));
  const IGNORED = new Set([5055]); // "would overwrite input file": the .js inputs this script never writes
  const host = {getCanonicalFileName: f => f, getCurrentDirectory: () => project, getNewLine: () => '\n'};
  const report = list => {
    const shown = list.filter(d => !IGNORED.has(d.code));
    if (shown.length) process.stderr.write(ts.formatDiagnosticsWithColorAndContext(shown, host));
    return shown.filter(d => d.category === ts.DiagnosticCategory.Error).length;
  };
  const writeFile = (file, data) => { if (fromTs(file)) ts.sys.writeFile(file, data); };
  if (!fs.existsSync(configPath)) { console.error('No tsconfig.json in ' + project); process.exit(2); }
  const noEmit = flag('--noEmit'), sync = () => { if (!noEmit && !flag('--no-ignore')) syncIgnore(project); };
  if (flag('--watch')) {
    const system = {...ts.sys, writeFile};
    const watchHost = ts.createWatchCompilerHost(configPath, noEmit ? {noEmit: true} : {}, system, ts.createEmitAndSemanticDiagnosticsBuilderProgram,
      d => report([d]), d => { console.log(ts.flattenDiagnosticMessageText(d.messageText, '\n')); sync(); });
    ts.createWatchProgram(watchHost);
  } else {
    const parsed = ts.getParsedCommandLineOfConfigFile(configPath, noEmit ? {noEmit: true} : {}, {...ts.sys, onUnRecoverableConfigFileDiagnostic: d => { report([d]); process.exit(2); }});
    const program = ts.createProgram({rootNames: parsed.fileNames, options: parsed.options, projectReferences: parsed.projectReferences});
    let errors = report([...parsed.errors, ...ts.getPreEmitDiagnostics(program)]);
    if (!noEmit) errors += report(program.emit(undefined, writeFile).diagnostics);
    sync();
    if (errors) { console.error(errors + ' TypeScript error' + (errors > 1 ? 's' : '')); process.exit(1); }
    const n = parsed.fileNames.filter(f => /\.ts$/.test(f)).length;
    console.log('TypeScript: ' + n + ' file' + (n === 1 ? '' : 's') + (noEmit ? ' checked' : ' checked and emitted') + ' (' + ts.version + ')');
  }
}
