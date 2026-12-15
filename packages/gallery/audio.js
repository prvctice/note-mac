import {createPlayer, loadEngine} from '@note/audio';
import {knob, latch} from '@note/ui';

const root = document.querySelector('#audio');
root.innerHTML = `
  <div id="instrument">
    <div class="bar"><select aria-label="Instrument"></select><button data-demo="audio">&lt;/&gt; Code</button></div>
    <div class="demo"></div>
    <div class="piano" role="group" aria-label="Play notes from C4 to C5"></div>
    <div class="bottom"><output>Play a key or type A S D F G H J K</output><button id="stop">Stop audio</button></div>
  </div>`;
const select = root.querySelector('select'), status = root.querySelector('output');
for (const {name,id} of BANK) select.add(new Option(name, id));
const dials = root.querySelector('.demo');
let player, loading, module, generation = 0, pedal = false;
const held = new Map(), buttons = new Map();
const settings = {volume: 70, low: 0, mid: 0, high: 0};
function adjust(name) {
  if (name === 'volume') player?.volume(settings.volume / 100);
  else player?.mix(name, settings[name]);
}
for (const [i, name] of Object.keys(settings).entries()) {
  const initial = settings[name], gain = name === 'volume';
  const dial = knob({
    label: name[0].toUpperCase() + name.slice(1), bipolar: !gain, step: 1,
    min: gain ? 0 : -12, max: gain ? 100 : 12,
    read: () => ({value: settings[name], text: settings[name] + (gain ? '%' : ' dB')}),
    input(n) { settings[name] = n; dial.sync(); adjust(name); },
    reset() { settings[name] = initial; dial.sync(); adjust(name); }
  });
  dial.el.style.setProperty('--kit-ink', 'var(--note-track-' + (i+1) + ')');
  dials.append(dial.el);
}
const sustain = latch('Sustain', {
  on: () => pedal, set(value) { pedal = value; player?.sustain(value); }
});
dials.append(sustain.el);

function release() {
  for (const b of buttons.values()) b.classList.remove('down');
  held.clear();
  pedal = false;
  sustain.sync();
  player?.releaseAll();
}
function stop() {
  generation++;
  void player?.close();
  player = loading = null;
  release();
  status.textContent = 'Play a key to start again';
}
async function start() {
  const token = generation;
  const url = 'data:text/javascript;charset=utf-8,' + encodeURIComponent(WORKLET);
  function failed(error) {
    if (token !== generation) return;
    stop();
    status.textContent = error.message;
  }
  status.textContent = 'Starting audio…';
  try {
    module ??= loadEngine(Uint8Array.from(atob(document.getElementById('wasm').textContent), c => c.charCodeAt(0)));
    const instance = await createPlayer({engine: module, worklet: url, instrument: select.value, onError: failed});
    if (token !== generation) return instance.close();
    player = instance;
    for (const name of Object.keys(settings)) adjust(name);
    player.sustain(pedal);
    status.textContent = 'Ready';
  } catch (error) { module = null; failed(error); }
}
select.onchange = () => {
  if (player) { release(); player.select(select.value); status.textContent = 'Ready'; }
  else if (loading) stop();
};

const letters = 'awsedftgyhujk';
const labels = 'C C♯ D D♯ E F F♯ G G♯ A A♯ B C'.split(' ');
async function press(midi, source) {
  const previous = held.get(midi);
  if (previous && !previous.tapped) return;
  if (previous?.started) player.noteOff(midi);
  const b = buttons.get(midi);
  const entry = {source, started: false};
  held.set(midi, entry);
  b.classList.add('down');
  if (!player) await (loading ??= start());
  if (!player || held.get(midi) !== entry) return;
  player.noteOn(midi);
  entry.started = true;
  status.textContent = b.getAttribute('aria-label') + ' · MIDI ' + midi;
  if (entry.tapped) setTimeout(() => { if (held.get(midi) === entry) lift(midi, source); }, 220);
}
function lift(midi, source) {
  const entry = held.get(midi);
  if (!entry || source !== entry.source) return;
  if (!entry.started) { entry.tapped = true; return; }
  buttons.get(midi).classList.remove('down');
  held.delete(midi);
  player.noteOff(midi);
}
let white = 0;
for (const [i, note] of labels.entries()) {
  const midi = i + 60, button = document.createElement('button');
  button.textContent = letters[i].toUpperCase();
  button.setAttribute('aria-label', note + (i === 12 ? '5' : '4'));
  if (note.includes('♯')) {
    button.className = 'sharp';
    button.style.left = white * 12.5 + '%';
  } else white++;
  button.onpointerdown = e => {
    if (e.button !== 0) return;
    button.setPointerCapture(e.pointerId);
    press(midi, e.pointerId);
  };
  button.onlostpointercapture = e => lift(midi, e.pointerId);
  button.onclick = e => {
    if (e.detail !== 0) return;
    press(midi, 'click');
    setTimeout(() => lift(midi, 'click'), 300);
  };
  buttons.set(midi, button);
  root.querySelector('.piano').append(button);
}
window.addEventListener('keydown', e => {
  if (root.hidden || document.querySelector('dialog[open]') || e.metaKey || e.ctrlKey || e.altKey || e.repeat ||
      e.target.closest('select, input, textarea, [contenteditable]')) return;
  const i = letters.indexOf(e.key.toLowerCase());
  if (i >= 0) press(60 + i, 'keyboard');
});
window.addEventListener('keyup', e => lift(60 + letters.indexOf(e.key.toLowerCase()), 'keyboard'));
window.addEventListener('blur', release);
window.addEventListener('pagehide', stop);
document.addEventListener('parts-navigation', () => { if (root.hidden && loading) stop(); });
root.querySelector('#stop').onclick = stop;
