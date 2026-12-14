// The TypeScript toolchain (scripts/build-ts.mjs, run by scripts/test.mjs before any test): every .ts emits the .js
// beside it, that .js is listed in .gitignore and never tracked, and no .ts source is ever published.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {createRequire} from 'node:module';
import {tsSources, ignoreBlock, findTypeScript} from '../scripts/build-ts.mjs';
import {NEVER_SHIP} from '../scripts/build-release.mjs';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const config = JSON.parse(fs.readFileSync(path.join(repo, 'tsconfig.json'), 'utf8').replace(/^\s*\/\/.*$/gm, ''));
const o = config.compilerOptions;
assert.equal(o.strict, true, 'strict for .ts files');
assert.equal(o.allowJs, true, '.ts files may import the .js modules not converted yet');
assert.equal(o.checkJs, false, '.js files are not checked until they are converted');
assert.equal(o.isolatedModules, true, 'every file transpiles on its own');
assert.ok(!o.outDir && !o.outFile, 'output lands beside each .ts, so relative URLs keep working');

const sources = tsSources(repo);
assert.ok(sources.includes('src/core/events.ts'), 'src/core/events.ts is part of the build');
for (const ts of sources) assert.ok(fs.existsSync(path.join(repo, ts.replace(/\.ts$/, '.js'))), ts + ' was emitted');
assert.ok(fs.readFileSync(path.join(repo, '.gitignore'), 'utf8').includes(ignoreBlock(repo)), '.gitignore lists exactly the emitted files (npm run build syncs it)');

let tracked = null;
try { tracked = execFileSync('git', ['ls-files', '-z'], {cwd: repo, encoding: 'utf8'}).split('\0').filter(Boolean); } catch { /* not a git checkout */ }
if (tracked) {
  const set = new Set(tracked);
  for (const ts of sources) assert.ok(!set.has(ts.replace(/\.ts$/, '.js')), ts.replace(/\.ts$/, '.js') + ' is build output, not a tracked file');
  const ignored = execFileSync('git', ['check-ignore', ...sources.map(f => f.replace(/\.ts$/, '.js'))], {cwd: repo, encoding: 'utf8'}).trim().split('\n');
  assert.equal(ignored.length, sources.length, 'git ignores every emitted file');
}
for (const ts of sources) assert.ok(NEVER_SHIP.test(ts), ts + ' is never published');
assert.ok(!NEVER_SHIP.test('src/core/events.js'), 'emitted .js ships when something references it');

// The page's scripts (Phase 5b): index.html tags exactly the two classic <head> scripts (startup.js arms recovery,
// scene-catalog.js publishes NoteScenes for the inline loading line; both run during parse, so both stay classic),
// the web host's hook (src/web/host-hook.js, plain JS, classic: it installs __NOTE_WEB_HOST__ before any module
// runs; added by 5646a845, docs/web/WEB-HOST.md) and the one module entry,
// src/rust-app.js. Everything else is imported. A file is loaded by a script tag or by import, never both (a tag and
// an import are two URLs in a dev checkout: the module would run twice).
const isScript = ts => !/^(?:import|export)[\s{*]/m.test(fs.readFileSync(path.join(repo, ts), 'utf8'));
const tagsOf = page => [...fs.readFileSync(path.join(repo, page), 'utf8').matchAll(/<script[^>]*\ssrc="([^"?]+)[?"]/g)].map(m => m[1]);
assert.deepEqual(tagsOf('index.html'), ['src/core/startup.js', 'src/core/scene-catalog.js', 'src/web/host-hook.js', 'src/core/loading-scene.js', 'src/rust-app.js'],
  'index.html loads the two classic <head> scripts, the web host hook, scene loader and one module entry');
assert.match(fs.readFileSync(path.join(repo, 'index.html'), 'utf8'), /<script type="module" data-note-script src="src\/rust-app\.js"><\/script>/, 'the Rust entry is a module tag startup recovery counts');
assert.match(fs.readFileSync(path.join(repo, 'index.html'), 'utf8'), /<script data-note-script src="src\/web\/host-hook\.js[?"]/, 'the web host hook is a classic tag (not a module) that startup recovery counts');
assert.ok(isScript('src/core/startup.ts') && isScript('src/core/scene-catalog.ts') && isScript('src/core/loading-scene.ts') && isScript('src/web/host-hook.js'), 'the <head> scripts, scene loader and web host hook stay classic');
assert.deepEqual(tagsOf('help.html'), [], 'Help does not load scripts');
const tags = new Set([...tagsOf('index.html'), ...tagsOf('help.html')]);
// Every import specifier in the app's sources (static, side-effect and dynamic), resolved against its file.
const imported = new Set(), importsOf = new Map();
const walk = dir => { for (const e of fs.readdirSync(path.join(repo, dir), {withFileTypes: true})) {
  if (e.name.startsWith('.') || e.name === 'node_modules' || e.name === 'vendor') continue;
  const rel = dir + '/' + e.name;
  if (e.isDirectory()) { walk(rel); continue; }
  if (!/\.(?:ts|js)$/.test(e.name) || /\.d\.ts$/.test(e.name) || (/\.js$/.test(e.name) && fs.existsSync(path.join(repo, rel.replace(/\.js$/, '.ts'))))) continue;
  // Comments carry words like 'export' and file names; scan the code only.
  const text = fs.readFileSync(path.join(repo, rel), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
  const statics = [];
  for (const m of text.matchAll(/(?:^|[\s;])(?:import|export)\s+(?:type\s)?[^'";]*?from\s*['"]([^'"]+)['"]|(?:^|[\s;])import\s*(\(?)\s*['"]([^'"]+)['"]/gm)) {
    if (/^\s*(?:import|export)\s+type\b/.test(m[0].trimStart())) continue;
    const spec = (m[1] || m[3]).split('?')[0];
    if (!spec.startsWith('.')) continue;
    const target = path.posix.normalize(path.posix.join(path.posix.dirname(rel), spec));
    imported.add(target);
    if (!m[2]) statics.push(target);
  }
  importsOf.set(rel.replace(/\.ts$/, '.js'), statics);
} };
for (const top of ['src', 'scenes']) walk(top);
for (const file of tags) assert.ok(!imported.has(file), file + ' is loaded by a script tag and imported');

// The entry keeps every page module's evaluation where its own tag had it: src/app.ts imports them in that order, and
// the graph (static imports, depth first) evaluates them in it (what runs code as it evaluates: the modules above
// main.js, and main.js itself, which builds the instrument). A module may be reached earlier only through an import
// of something above it, and only if it runs nothing when it evaluates (PURE: it defines and exports, nothing else).
// Whether a module runs code is read from its source (codeLine below: no top-level statement but imports, exports and
// declarations, and no call or `new` outside a function body, but for an empty module-level cache: `new Map()`,
// `new Set()`, `new WeakMap()`, `new WeakSet()`, whose arguments are read the same way); PURE lists, by hand, the
// modules allowed to go early although that reading finds code in them (scene-quality.ts builds a Proxy).
const ts = createRequire(import.meta.url)(findTypeScript([repo]));
const COLLECTIONS = new Set(['Map', 'Set', 'WeakMap', 'WeakSet']);
const isCollection = n => ts.isNewExpression(n) && ts.isIdentifier(n.expression) && COLLECTIONS.has(n.expression.text);
const runsCode = node => { let found = false; const visit = n => { if (found || ts.isFunctionLike(n) || ts.isClassLike(n)) return; if (!isCollection(n) && (ts.isCallExpression(n) || ts.isNewExpression(n) || ts.isTaggedTemplateExpression(n))) { found = true; return; } ts.forEachChild(n, visit); }; ts.forEachChild(node, visit); return found; };
// The line of the first top-level statement that runs code when the file evaluates, or 0 when it only defines.
const codeLine = file => {
  const src = fs.existsSync(path.join(repo, file.replace(/\.js$/, '.ts'))) ? file.replace(/\.js$/, '.ts') : file;
  const source = ts.createSourceFile(src, fs.readFileSync(path.join(repo, src), 'utf8'), ts.ScriptTarget.ES2022, true);
  for (const st of source.statements) {
    const declares = ts.isImportDeclaration(st) || ts.isExportDeclaration(st) || ts.isInterfaceDeclaration(st) || ts.isTypeAliasDeclaration(st) || ts.isFunctionDeclaration(st) || ts.isClassDeclaration(st) || ts.isVariableStatement(st)
      || (ts.isModuleDeclaration(st) && !!(ts.getCombinedModifierFlags(st) & ts.ModifierFlags.Ambient)); // a type-only augmentation (declare module)
    if (!declares || (ts.isVariableStatement(st) && runsCode(st))) return source.getLineAndCharacterOfPosition(st.getStart()).line + 1;
  }
  return 0;
};
const PURE = new Set(['src/input/note-expression.js', 'src/core/scene-quality.js']);
const listed = importsOf.get('src/app.js'), order = [], seen = new Set();
const visit = file => { if (seen.has(file)) return; seen.add(file); for (const dep of importsOf.get(file) || []) visit(dep); order.push(file); };
visit('src/app.js');
const pure = new Map(listed.map(f => [f, PURE.has(f) || codeLine(f) === 0]));
const keep = list => list.filter(f => listed.includes(f) && !pure.get(f));
assert.deepEqual(keep(order), keep(listed), 'src/app.ts evaluates the modules that run code in the order it lists them');
for (const file of PURE) assert.ok(listed.includes(file) && order.indexOf(file) <= order.indexOf(listed[listed.indexOf(file) + 1]), file + ' still evaluates no later than its place');
// The Play panel's view (docs/ui-pass/PLAN.md stage 5) is built before main.js: main.js's controls find its ids.
assert.ok(listed.includes('src/ui/panels/play-panel.js') && order.indexOf('src/ui/panels/play-panel.js') < order.indexOf('src/core/main.js'), 'the Play panel\'s view is built before main.js evaluates');
assert.ok(listed.includes('src/ui/panels/sound-panel.js') && order.indexOf('src/ui/panels/sound-panel.js') < order.indexOf('src/core/main.js'), 'the Sound panel\'s view is built before main.js evaluates');
// The interface (Phase 6b): every module src/app.ts imports after main.js only defines (its surfaces are made by the
// entry's create…() calls, in the entry's order), so where it evaluates cannot matter.
const afterMain = listed.slice(listed.indexOf('src/core/main.js') + 1);
assert.ok(afterMain.length >= 11, 'src/app.ts imports the interface after main.js');
for (const file of afterMain) { const line = codeLine(file); assert.equal(line, 0, file + ' runs code when it evaluates (line ' + line + '): the entry makes the interface'); }
// Startup recovery counts the boot scenes src/app.ts imports (their tags were data-note-script), and no others.
const bootScenes = listed.filter(f => f.startsWith('scenes/'));
assert.deepEqual(bootScenes, ['scenes/prism/prism-scene.js', 'scenes/walk/skate-scene.js']);
assert.ok(fs.readFileSync(path.join(repo, 'src/core/startup.ts'), 'utf8').includes("const BOOT_SCENES = " + JSON.stringify(bootScenes).replace(/,/g, ', ').replace(/"/g, "'") + ';'), 'startup.ts names the boot scenes src/app.ts imports');

// package.json says "type": "module": Node loads the emitted modules as such, quietly.
const {WINDOW_EVENTS, ELEMENT_EVENTS, windowEvent} = await import('../src/core/events.js');
assert.equal(JSON.parse(fs.readFileSync(path.join(repo, 'package.json'), 'utf8')).type, 'module', 'package.json: every .js is an ES module');
assert.ok(WINDOW_EVENTS.includes('note-readout') && ELEMENT_EVENTS.includes('note-display-zones'), 'the emitted module runs');
assert.equal(typeof windowEvent, 'function');
console.log('PASS TypeScript: ' + sources.length + ' source(s) emitted beside themselves, ignored by git, never published');
