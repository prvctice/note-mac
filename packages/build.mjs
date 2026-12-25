// Separate toolchain. No dependency on the desktop installer or a global bundler.
import {build, transform} from 'esbuild';
import {existsSync, mkdirSync, readFileSync, writeFileSync, cpSync, copyFileSync, rmSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {homedir} from 'node:os';
import {resolve, join} from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));
const dest = join(root, 'dist/parts');
const read = file => readFileSync(join(root, file), 'utf8');
const write = (file, value) => writeFileSync(join(dest, file), value);
const args = process.argv.slice(2);
const audio = args.includes('--audio');
const tools = audio ? ['color', 'ui', 'audio'] : ['color', 'ui'];
const banner = {js: '// NOTE Parts · GPL-3.0-or-later. See LICENSE and THIRD_PARTY_NOTICES.md.'};
const options = {bundle: true, target: 'es2022', format: 'esm', write: false, banner, metafile: true};
const isolate = {name: 'portable-color', setup(builder) {
  builder.onResolve({filter: /^\.\/note-deal\.js$/}, () => ({path: join(root, 'packages/color/model.js')}));
  // Resolve source TypeScript even when an older adjacent .js build exists.
  builder.onResolve({filter: /^\..*\.js$/}, ({resolveDir, path}) => {
    const source = resolve(resolveDir, path.slice(0, -3) + '.ts');
    if (existsSync(source)) return {path: source};
  });
}};
const bundle = async (entry, extra = {}) => {
  const result = await build({...options, entryPoints: [join(root, entry)], plugins: [isolate], ...extra});
  for (const file of Object.keys(result.metafile.inputs)) {
    if (/src\/(core|platform|desktop|record)\//.test(file)) throw Error('Unexpected app dependency ' + file);
  }
  return result.outputFiles[0].text;
};

const wasmPath = args.find(arg => arg.startsWith('--wasm='))?.slice(7);
let wasm;
if (audio) {
  wasm = wasmPath ? readFileSync(resolve(wasmPath)) : (await import('../scripts/build-web-engine.mjs')).buildWebEngine({portable: true});
  for (const dir of [resolve(root), homedir(), '/private/tmp', '/Volumes', '/Users']) {
    if (dir.length > 1 && wasm.includes(dir + '/')) {
      throw Error('Engine contains local build paths. Rebuild without --wasm or overriding Rust flags.');
    }
  }
  const mod = new WebAssembly.Module(wasm);
  if (!WebAssembly.Module.exports(mod).some(e => e.name === 'note_suite_new')) throw Error('Expected the NOTE audio engine');
}
rmSync(dest, {recursive: true, force: true});
for (const tool of tools) {
  mkdirSync(join(dest, tool), {recursive: true});
  const exports = {'.': './index.js'};
  if (tool === 'ui') exports['./style.css'] = './style.css';
  if (tool === 'audio') Object.assign(exports, {'./engine.wasm': './engine.wasm', './worklet.js': './worklet.js'});
  write(tool + '/package.json', JSON.stringify({
    name: '@note/' + tool, version: '0.1.0', private: true, type: 'module', license: 'GPL-3.0-or-later', exports
  }, null, 2) + '\n');
  for (const f of ['LICENSE', 'THIRD_PARTY_NOTICES.md']) copyFileSync(join(root, f), join(dest, tool, f));
  write(tool + '/index.js', await bundle('packages/' + tool + '/index.js'));
  write(tool + '/README.md', read('packages/' + tool + '/README.md'));
}
const guide = read('packages/README.md');
write('README.md', audio ? guide : guide.replace(/^\| .*audio\/.*$/m, ''));
for (const f of ['LICENSE', 'THIRD_PARTY_NOTICES.md']) copyFileSync(join(root, f), join(dest, f));
// Only the shared design tokens belong in the kit. Never ship the app's
// keyboard, body or window geometry to a third-party page.
// The first two :root blocks: the black case's materials, without what only the app's colored cases use, and the rest.
const tokens = [...read('styles/instrument-tokens.css').matchAll(/^:root(?:,[^{]*)?\s*\{([^}]*)\}/gm)].slice(0, 2)
  .map(m => '.kit {' + m[1].replace(/\/\*[\s\S]*?\*\//g, '').replace(/^.*--(?:case|screen)-.*$/gm, '') + '}');
if (tokens.length < 2 || !tokens[0].includes('--note-casing')) throw Error('The shared token blocks are missing');
const css = (await transform(tokens.join('\n') + '\n' + read('styles/kit.css'), {loader: 'css'})).code;
write('ui/style.css', css);

if (audio) {
  for (const path of ['rust/dsp/licenses','rust/audio-assets/licenses','rust/audio-assets/THIRD-PARTY.md']) {
    cpSync(join(root,path), join(dest,'audio',path), {recursive: true});
  }
  write('audio/engine.wasm', wasm);
  write('audio/worklet.js', await bundle('src/web/engine-processor.js'));
}
console.log('Built ' + tools.join(', ') + ' in ' + dest);

const snippets = {
  setup: `<link rel="stylesheet" href="./ui/style.css">
<div id="demo"></div>
<script type="module">
  import {theme, key} from './ui/index.js';
  const root = theme(document.querySelector('#demo'), 'sunny');
  const button = key('Try me', {
    primary: true,
    run() { theme(root, root.dataset.deal === 'sky' ? 'sunny' : 'sky'); }
  });
  root.append(button);
</script>`,
  color: `import {palette, generatePalette, contrast} from './color/index.js';
const scheme = CURRENT;
const {bg, fg} = scheme.tracks[0];
console.log(bg, fg, contrast(bg, fg));`
};
for (const name of ['display', 'faders', 'knobs', 'buttons', 'type']) {
  const code = read('packages/gallery/demos/' + name + '.js');
  snippets[name] = code.replace('@note/ui', './ui/index.js').replace('import {', 'import {theme, ') +
    "\nconst root = theme(document.querySelector('#demo'));\nObject.assign(root.style, {display:'flex', gap:'16px', flexWrap:'wrap', alignItems:'center', background:'#171716', padding:'20px'});\nmount(root);";
}
let instrument = '';
if (audio) {
  const {readHostData} = await import('../src/web/host-data.js');
  const {suite} = await readHostData(async (path, kind) => kind === 'json' ? JSON.parse(read(path)) : read(path));
  snippets.audio = `<button id="play">Play C</button>
<script type="module">
  import {createPlayer} from './audio/index.js';
  const button = document.querySelector('#play');
  button.onclick = async () => {
    button.disabled = true;
    try {
      const player = await createPlayer({instrument: 'note-overtone'});
      player.mix('low', 2);
      player.noteOn(60, .75);
      setTimeout(() => player.noteOff(60), 600);
      setTimeout(() => { player.close(); button.disabled = false; }, 2400);
    } catch (error) {
      button.disabled = false;
      throw error;
    }
  };
</script>`;
  instrument = await bundle('packages/gallery/audio.js', {
    format: 'iife',
    alias: {'@note/ui': join(dest,'ui/index.js'), '@note/audio': join(dest,'audio/index.js')},
    define: {
      'import.meta.url': 'location.href',
      BANK: JSON.stringify(suite.map(({id, document}) => ({id, name: document.name}))),
      WORKLET: JSON.stringify(readFileSync(join(dest,'audio/worklet.js'), 'utf8'))
    }
  });
}
const gallery = await bundle('packages/gallery/gallery.js', {
  format: 'iife', alias: {'@note/ui': join(dest,'ui/index.js'), '@note/color': join(dest,'color/index.js')},
  define: {SNIPPETS: JSON.stringify(snippets), WITH_AUDIO: String(audio)}
});
write('index.html', read('packages/gallery/index.html')
  .replace('<script>/*GALLERY*/', () => (audio ? '<script type="application/octet-stream" id="wasm">' +
    wasm.toString('base64') + '</script>' : '') + '<script>/*GALLERY*/')
  .replace('/*STYLES*/', () => css + read('packages/gallery/style.css'))
  .replace('/*GALLERY*/', () => (gallery + '\n' + instrument).replaceAll('</script', '<\\/script')));
