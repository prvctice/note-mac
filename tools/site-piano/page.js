// Renders every phrase of the score on the website's own audio graph (render.mjs serves the deployed modules) in an
// OfflineAudioContext, and posts each clip back as a 32-bit float WAV. See render.mjs.
import {buildGraph} from './src/audio/audio-engine.js';

const VOICES = {
  felt: {instrument: 'lofi', brightness: 6200, releaseMs: 900, reverb: .52},
  grand: {instrument: 'piano', brightness: 8500, releaseMs: 700, reverb: .35},
  'felt-dry': {instrument: 'lofi', brightness: 6200, releaseMs: 900, reverb: 0},
  'grand-dry': {instrument: 'piano', brightness: 8500, releaseMs: 700, reverb: 0},
};

function wav(buffer) {
  const n = buffer.length, ch = buffer.numberOfChannels, bytes = 44 + n * ch * 4, view = new DataView(new ArrayBuffer(bytes));
  const text = (at, s) => { for (let i = 0; i < s.length; i++) view.setUint8(at + i, s.charCodeAt(i)); };
  text(0, 'RIFF'); view.setUint32(4, bytes - 8, true); text(8, 'WAVE'); text(12, 'fmt ');
  view.setUint32(16, 16, true); view.setUint16(20, 3, true); view.setUint16(22, ch, true);
  view.setUint32(24, buffer.sampleRate, true); view.setUint32(28, buffer.sampleRate * ch * 4, true);
  view.setUint16(32, ch * 4, true); view.setUint16(34, 32, true); text(36, 'data'); view.setUint32(40, n * ch * 4, true);
  const data = [...Array(ch)].map((_, c) => buffer.getChannelData(c));
  for (let i = 0, at = 44; i < n; i++) for (let c = 0; c < ch; c++, at += 4) view.setFloat32(at, data[c][i], true);
  return view.buffer;
}

async function render(voice, music, rate) {
  const ctx = new OfflineAudioContext(2, Math.ceil(music.seconds * rate), rate);
  const settings = {reverb: voice.reverb, volume: .85, rotary: 'slow', organChorus: 'off'};
  const graph = buildGraph(ctx, settings, {sampleBase: new URL('assets/audio/piano/', location.href)});
  const keys = music.notes.map(n => n.key);
  await graph.suite.prepare(Math.min(...keys), Math.max(...keys));
  // The suite cleans a released voice on a wall-clock timer measured from ctx.currentTime (0 before an offline
  // render): it must not fire while the render runs, so timers are held off until it is done. Sources still end on
  // their own schedule.
  const setTimer = window.setTimeout;
  window.setTimeout = () => 0;
  try {
    const destination = graph.input('track0', voice.instrument);
    for (const n of music.notes) {
      const v = graph.suite.voice(voice.instrument, n.key, n.velocity, n.on, {
        attack: .008, release: Math.max(.05, voice.releaseMs / 1000), brightness: voice.brightness / 8500, volume: 1, destination,
      });
      v.release(n.off);
    }
    return await ctx.startRendering();
  } finally {
    window.setTimeout = setTimer;
  }
}

window.__site = {count: 0};
try {
  const score = await (await fetch('score.json')).json();
  for (const [name, voice] of Object.entries(VOICES)) {
    for (const music of score.music) {
      const buffer = await render(voice, music, score.rate);
      const r = await fetch(`/save/${name}/${music.id}.wav`, {method: 'POST', body: wav(buffer)});
      if (!r.ok) throw Error('save failed: ' + name + '/' + music.id);
      window.__site.count++;
    }
  }
  window.__site.done = true;
} catch (e) {
  window.__site.error = String(e && e.stack || e);
}
