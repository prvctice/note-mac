import {theme, repaintAll} from '@note/ui';
import {colors, palette, palettes, contrast, foreground, generatePalette} from '@note/color';
import {mount as display} from './demos/display.js';
import {mount as faders} from './demos/faders.js';
import {mount as knobs} from './demos/knobs.js';
import {mount as buttons} from './demos/buttons.js';
import {mount as type} from './demos/type.js';

const el = id => document.getElementById(id);
const dialog = document.querySelector('dialog');
const snippets = SNIPPETS;
const titles = {ui: 'Controls', color: 'Color', audio: 'Audio'};
const labels = {display: 'Dot matrix', faders: 'Faders & meters', knobs: 'Knobs', buttons: 'Selectors & switches', type: 'Text & keycaps'};
const titleCase = s => s[0].toUpperCase() + s.slice(1);
let current = palette();
const setPalette = name => theme(document.querySelector('#' + name + ' .demo'), current);
for (const [id, mount] of Object.entries({display, faders, knobs, buttons, type})) {
  const article = document.createElement('article');
  article.id = id;
  article.innerHTML = '<div class="bar"><h3>' + labels[id] + '</h3><button data-demo="' + id +
    '" aria-label="View code for ' + labels[id] + '">&lt;/&gt; Code</button></div><div class="demo"></div>';
  el('ui').append(article);
  mount(setPalette(id));
}

function show(title, help, source) {
  el('caption').textContent = title;
  el('help').textContent = help;
  dialog.querySelector('code').textContent = source;
  el('message').textContent = '';
  if (!dialog.open) dialog.showModal();
  dialog.querySelector('pre').scrollTop = 0;
}
el('close').onclick = () => dialog.close();
async function copy(value, button) {
  try {
    await navigator.clipboard.writeText(value);
    const original = button.innerText;
    button.disabled = true;
    button.textContent = 'Copied';
    setTimeout(() => { button.textContent = original; button.disabled = false; }, 1100);
  } catch {
    show('Copy manually', 'Select the text below and use your keyboard to copy it.', value);
    const range = document.createRange();
    range.selectNodeContents(dialog.querySelector('code'));
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  }
}
el('copyCode').onclick = () => copy(dialog.querySelector('code').textContent, el('copyCode'));
el('setup').onclick = () => {
  if (!el('audio').hidden) return rootCode('audio');
  if (!el('color').hidden) return rootCode('color');
  show('Get started',
  'Copy the folders you need from the toolkit into your project. Serve the page on localhost or HTTPS. This example assumes the ui folder is next to your HTML.',
    snippets.setup);
};
document.addEventListener('click', event => {
  const id = event.target.closest('[data-demo]')?.dataset.demo;
  if (id) rootCode(id);
});
function rootCode(id) {
  if (id === 'color') {
    const call = current.id.startsWith('mix-') ? 'generatePalette(' + current.id.slice(4) + ')' : "palette('" + current.id + "')";
    return show('Color', 'Copy the color folder beside your page and paste this into a module to recreate the current palette.', snippets.color.replace('CURRENT', call));
  }
  if (id === 'audio') return show('Audio', 'Save this as HTML beside the audio folder and serve it on localhost or HTTPS.', snippets.audio);
  show(labels[id], 'Put a <div id="demo"></div> on your page, link ui/style.css and paste this into a module beside the ui folder.', snippets[id]);
}

function chips(deal) {
  return deal.tracks.map(({bg}) => {
    const chip = document.createElement('i');
    chip.style.background = bg;
    return chip;
  });
}
function renderPalette(deal) {
  current = deal;
  for (const id of Object.keys(labels)) setPalette(id);
  const ui = el('display').querySelector('.demo').style;
  document.documentElement.style.setProperty('--accent', ui.getPropertyValue('--deal-on'));
  document.documentElement.style.setProperty('--letter', ui.getPropertyValue('--deal-on-pair'));
  el('preview').replaceChildren(...chips(deal));
  el('theme').querySelector('[data-mix]')?.remove();
  if (!palettes.includes(deal.id)) {
    const option = new Option('Custom', deal.id);
    option.dataset.mix = '';
    el('theme').add(option);
  }
  el('theme').value = deal.id;
  for (const b of el('presets').children) b.setAttribute('aria-pressed', String(b.value === deal.id));
  el('swatches').replaceChildren(...deal.tracks.map(({name, bg, fg}) => {
    const b = document.createElement('button');
    b.style.background = bg;
    b.style.color = fg;
    b.title = 'Copy ' + name;
    b.setAttribute('aria-label', b.title);
    b.innerHTML = '<b>Aa</b><span>' + titleCase(name) + ' · ' + contrast(bg, fg).toFixed(1) + '∶1</span>';
    b.onclick = () => copy(bg, b.lastElementChild);
    return b;
  }));
  const {bg, fg} = deal.tracks[0];
  el('bg').value = bg;
  el('fg').value = fg;
  updateContrast();
  if (WITH_AUDIO) theme(el('audio'), deal);
}
function updateContrast() {
  const bg = el('bg').value, fg = el('fg').value;
  const ratio = contrast(bg, fg);
  el('sample').style.background = bg;
  el('sample').style.color = fg;
  el('ratio').textContent = ratio.toFixed(2) + '∶1 · ' + (ratio >= 4.5 ? 'Meets 4.5∶1' : 'Below 4.5∶1');
}
for (const id of ['bg', 'fg']) {
  for (const [name, hex] of Object.entries(colors)) el(id).add(new Option(titleCase(name), hex));
  el(id).onchange = updateContrast;
}
el('suggest').onclick = () => {
  const fg = foreground(el('bg').value);
  if (![...el('fg').options].some(o => o.value === fg)) el('fg').add(new Option('Black', fg));
  el('fg').value = fg;
  updateContrast();
};
for (const id of palettes) {
  el('theme').add(new Option(titleCase(id), id));
  const b = document.createElement('button');
  b.value = id;
  const strip = document.createElement('span');
  strip.className = 'strip';
  strip.append(...chips(palette(id)));
  b.append(strip, titleCase(id));
  b.onclick = () => renderPalette(palette(id));
  el('presets').append(b);
}
el('theme').onchange = event => renderPalette(palette(event.target.value));
el('generate').onclick = () => renderPalette(generatePalette());
el('copy').onclick = () => {
  const lines = current.tracks.map(({bg, fg}, i) => '  --track-' + (i + 1) + ': ' + bg + ';\n  --track-' + (i + 1) + '-text: ' + fg + ';');
  for (const [role, color] of Object.entries(current.roles)) lines.push('  --note-' + role + ': ' + color + ';');
  copy(':root {\n' + lines.join('\n') + '\n}', el('copy'));
};
function navigate() {
  const links = [...document.querySelectorAll('nav a:not([hidden])')];
  const id = links.find(a => a.hash === location.hash)?.hash.slice(1) || 'ui';
  for (const a of links) {
    if (a.hash === '#' + id) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
  }
  for (const page of Object.keys(titles)) el(page).hidden = id !== page;
  el('title').textContent = titles[id];
  if (id !== 'ui') el('faders').querySelector('.latch[aria-pressed=true]')?.click();
  document.dispatchEvent(new Event('parts-navigation'));
  repaintAll();
  scrollTo(0, 0);
}
if (WITH_AUDIO) document.querySelector('[href="#audio"]').hidden = false;
renderPalette(current);
window.addEventListener('hashchange', navigate);
navigate();
