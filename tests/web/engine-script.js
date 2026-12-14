// A scripted phrase for the production engine processor (src/web/engine-processor.js): messages with context frames
// (`at`), as a page would send them, for every stock instrument. Shared by the Node reference and the test page.
export function engineScript(index, rate = 48000) {
  const f = s => Math.round(s * rate);
  const start = f(0.2); // the instruments bind within the first quanta
  const m = [{type: 'select', track: 0, index, at: 0}];
  const at = s => start + f(s);
  const on = (s, key, velocity) => m.push({type: 'on', key, velocity, at: at(s)});
  const off = (s, key) => m.push({type: 'off', key, at: at(s)});
  on(0, 48, .7); on(0, 55, .55); on(.05, 64, .6);
  m.push({type: 'control', n: 0, value: .8, at: at(.2)});
  off(.4, 48); on(.42, 67, .9);
  m.push({type: 'pedal', down: true, at: at(.5)});
  off(.55, 64); off(.6, 67);
  m.push({type: 'control', n: 3, value: .6, at: at(.62)});
  m.push({type: 'square', x: .75, y: .6, at: at(.7)});
  m.push({type: 'pedal', down: false, at: at(.9)});
  on(.95, 60, .5); on(.97, 63, .8); off(1.1, 63);
  m.push({type: 'control', n: 1, value: .3, at: at(1.0)});
  m.push({type: 'square', x: .3, y: .9, at: at(1.15)});
  off(1.25, 55); off(1.3, 60);
  m.push({type: 'squareReset', at: at(1.35)});
  // The Sound panel's attack, release and Tone (an instrument without a pad shows them), then a note with them.
  m.push({type: 'sound', attack: .004, release: 1.2, brightness: .5, at: at(1.38)});
  on(1.4, 72, .85); m.push({type: 'volume', value: .6, at: at(1.5)}); off(1.6, 72);
  m.push({type: 'releaseAll', at: at(1.7)});
  m.sort((a, b) => a.at - b.at);
  return {frames: start + f(2.2), messages: m};
}
