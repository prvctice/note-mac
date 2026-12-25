// Checks the NOTE tokens in instrument-tokens.css against WCAG contrast minimums.
// Panels are the instrument casing itself (solid, same colour as the frame), so
// text is checked on the casing and every surface alias. All three text levels
// and the danger text need 4.5:1; the scene accents and focus colour need 3:1 on
// the casing as non-text points of light. Disabled text is exempt. Accents come
// from scene-catalog.js when it exists, else the spec's accent table.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const root = path.join(__dirname, '..');
const cssPath = path.join(root, 'styles/instrument-tokens.css');
const css = fs.readFileSync(cssPath, 'utf8');

// ---- parse :root { --token: value; } declarations ----
function parseRootTokens(source) {
  // The materials (the black case's, with every black surface in a colored one), then the rest.
  const blocks = [...source.matchAll(/^:root(?:,[^{]*)?\s*\{([^}]*)\}/gm)].slice(0, 2);
  assert.equal(blocks.length, 2, 'styles/instrument-tokens.css must define its two :root blocks');
  const body = blocks.map(m => m[1]).join('\n');
  const tokens = {};
  const re = /--([\w-]+)\s*:\s*([^;]+);/g;
  let m;
  while ((m = re.exec(body))) {
    tokens[`--${m[1]}`] = m[2].trim();
  }
  return tokens;
}

const tokens = parseRootTokens(css);

// Aliases are written as var(--other); follow them to the literal value.
function resolve(value, seen = new Set()) {
  const ref = /^var\(\s*(--[\w-]+)\s*(?:,[^)]*)?\)$/.exec(value);
  if (!ref) return value;
  assert(!seen.has(ref[1]), `styles/instrument-tokens.css has a var() cycle at ${ref[1]}`);
  seen.add(ref[1]);
  assert(ref[1] in tokens, `styles/instrument-tokens.css aliases a missing token ${ref[1]}`);
  return resolve(tokens[ref[1]], seen);
}

function need(name) {
  assert(name in tokens, `styles/instrument-tokens.css is missing ${name}`);
  return resolve(tokens[name]);
}

// ---- color math: sRGB hex (#rgb, #rrggbb or #rrggbbaa) -> WCAG contrast ratio ----
// rgb(r g b / a) or rgba(r, g, b, a) -> {rgb:[r,g,b], a}
function parseRgba(value) {
  const m = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)\s*(?:[\/,]\s*([\d.]+%?))?\s*\)$/.exec(value.trim());
  assert(m, `not an rgb() colour: ${value}`);
  let a = m[4] === undefined ? 1 : parseFloat(m[4]);
  if (m[4] && m[4].endsWith('%')) a /= 100;
  return { rgb: [+m[1], +m[2], +m[3]], a };
}
const toHex = (rgb) => '#' + rgb.map((c) => Math.round(Math.max(0, Math.min(255, c))).toString(16).padStart(2, '0')).join('');
function over(top, a, bottom) { return top.map((c, i) => c * a + bottom[i] * (1 - a)); }

function hexToRgb(hex) {
  let h = hex.trim().replace(/^#/, '');
  if (h.length === 3 || h.length === 4) h = h.split('').map((c) => c + c).join('');
  assert(h.length === 6 || h.length === 8, `not a hex color: ${hex}`);
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}
function relLuminance(hex) {
  const [r, g, b] = hexToRgb(hex).map((c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(hexA, hexB) {
  let L1 = relLuminance(hexA), L2 = relLuminance(hexB);
  if (L1 < L2) [L1, L2] = [L2, L1];
  return (L1 + 0.05) / (L2 + 0.05);
}

// ---- scene accents: prefer scene-catalog.js (built by a parallel task), else
//      the accent table from the plan's spec §1 (ui-plan.md wave-1 table). ----
const FALLBACK_ACCENTS = {
  pool: '#8ecae6', aquarium: '#7fd3c4', cloud: '#b9a4ff',
  signal: '#ff8a5c', passage: '#ffb347',
  overflow: '#ff7ac6', garden: '#f59aa0',
  prism: '#f0cf73', constellation: '#8fb4ff', ink: '#e9e1c9'
};

function loadCatalogAccents() {
  const catalogPath = path.join(root, 'src/core/scene-catalog.js');
  if (!fs.existsSync(catalogPath)) return null;
  try {
    const scope = { window: {}, globalThis: null };
    scope.globalThis = scope;
    vm.createContext(scope);
    vm.runInContext(fs.readFileSync(catalogPath, 'utf8'), scope, { filename: 'src/core/scene-catalog.js' });
    const NoteScenes = scope.window.NoteScenes || scope.NoteScenes;
    if (!NoteScenes || typeof NoteScenes.list !== 'object') return null;
    const list = Array.isArray(NoteScenes.list) ? NoteScenes.list : null;
    if (!list || !list.length) return null;
    const accents = {};
    for (const scene of list) {
      if (scene && scene.id && scene.accent) accents[scene.id] = scene.accent;
    }
    return Object.keys(accents).length ? accents : null;
  } catch (err) {
    return null;
  }
}

const accents = loadCatalogAccents() || FALLBACK_ACCENTS;
const usingCatalog = accents !== FALLBACK_ACCENTS;

// ---- gather the tokens under test ----
// Every panel is the casing: solid, the frame's colour, cornered like the frame. The panel rule in
// design-system.css (the record menu) must paint the casing with no filter, and the older alias names must stay
// gone.
const casing = need('--note-casing');
const surfaces = { '--note-casing': casing };
for (const gone of ['--note-glass-bg', '--note-glass-filter', '--note-surface', '--note-mono', '--note-focus', '--note-space-1']) {
  assert(!(gone in tokens), `${gone} is a retired alias; read the real token instead`);
}
const fieldCss = fs.readFileSync(path.join(root, 'styles/design-system.css'), 'utf8');
const panelRule = /Material: the casing[^]*?\{([^}]*)\}/.exec(fieldCss);
assert(panelRule && /background:var\(--note-casing\)/.test(panelRule[1]) && /backdrop-filter:none/.test(panelRule[1]), 'panels must be the solid casing colour');
assert.equal(need('--note-radius-panel'), need('--note-radius-frame'), 'panel corners must match the frame');

const texts = {
  '--note-text': need('--note-text'),
  '--note-text-muted': need('--note-text-muted'),
  '--note-text-faint': need('--note-text-faint'),
  '--note-danger': need('--note-danger')
};
need('--note-text-disabled'); // exempt from the minimum, but must exist
const focus = need('--note-text'); // the focus outline is 1px of --note-text
const accentInk = need('--scene-accent-ink');

// The type scale is exactly five sizes, and nothing is smaller than 12px.
const scale = ['--note-text-xs', '--note-text-sm', '--note-text-md', '--note-text-lg', '--note-text-xl'].map((n) => parseFloat(need(n)));
assert.deepEqual(scale, [12, 14, 18, 28, 44], 'type scale must be 12/14/18/28/44');
// One sans, no monospace.
assert(!/mono|menlo|consolas|courier/i.test(need('--note-font')), '--note-font must be the sans');

let failures = [];

// 1) Text levels (and danger text) on the casing and every surface alias: >= 4.5:1
for (const [textName, textHex] of Object.entries(texts)) {
  for (const [surfName, surfHex] of Object.entries(surfaces)) {
    const ratio = contrast(textHex, surfHex);
    if (ratio < 4.5) failures.push(`${textName} (${textHex}) on ${surfName} (${surfHex}) = ${ratio.toFixed(2)}:1, need >= 4.5:1`);
  }
}

// 2) Accents (points of light) and the focus outline on the casing: >= 3:1
const accentLike = Object.assign({ 'focus (--note-text)': focus }, accents);
for (const [name, hex] of Object.entries(accentLike)) {
  const ratio = contrast(hex, casing);
  if (ratio < 3) failures.push(`accent ${name} (${hex}) on --note-casing (${casing}) = ${ratio.toFixed(2)}:1, need >= 3:1`);
}

// 3) --scene-accent-ink vs every accent: >= 4.5:1 (guards any ink set on light)
for (const [name, hex] of Object.entries(accents)) {
  const ratio = contrast(accentInk, hex);
  if (ratio < 4.5) failures.push(`--scene-accent-ink (${accentInk}) on accent ${name} (${hex}) = ${ratio.toFixed(2)}:1, need >= 4.5:1`);
}

if (failures.length) {
  console.error(`FAIL ui-contrast (${failures.length} issue${failures.length === 1 ? '' : 's'}, accents from ${usingCatalog ? 'src/core/scene-catalog.js' : 'fallback table'}):`);
  for (const f of failures) console.error('  - ' + f);
  process.exit(1);
}

console.log(`PASS ui-contrast: text, lowest ground per level (${Object.entries(texts).map(([n, h]) => `${n} ${Math.min(...Object.values(surfaces).map((g) => contrast(h, g))).toFixed(2)}:1`).join(', ')}; panels are solid casing with frame corners), accent and focus tokens meet WCAG minimums (accents from ${usingCatalog ? 'src/core/scene-catalog.js' : 'fallback table'}, ${Object.keys(accents).length} scenes checked)`);
