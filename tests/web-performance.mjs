import assert from 'node:assert/strict';
import {performanceMonitor, playbackContext} from '../src/web/performance.js';
import {installWebHostRig} from './lib/web-host-rig.mjs';
import {DESKTOP_BRIDGE_VERSION as version} from '../src/platform/protocol.generated.js';

// On an iPhone the page plays as media before any sound opens, so the silent switch does not mute it.
{
  const session = {type: 'auto'}, had = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  Object.defineProperty(globalThis, 'navigator', {configurable: true, value: {audioSession: session}});
  let opened = '';
  globalThis.AudioContext = class { sampleRate = 48000; constructor() { opened = session.type; } };
  playbackContext(new URLSearchParams());
  assert.equal(opened, 'playback');
  Object.defineProperty(globalThis, 'navigator', {configurable: true, value: {get audioSession() { throw Error('refused'); }}});
  assert.ok(playbackContext(new URLSearchParams()).context, 'a refusal does not stop the sound');
  if (had) Object.defineProperty(globalThis, 'navigator', had); else delete globalThis.navigator;
}

// One active clock, including browsers that refuse or ignore sampleRate.
for (const [device, mode, expected] of [[44100,'',44100],[48000,'',48000],[96000,'',48000],
    [192000,'',48000],[96000,'native',96000],[96000,'refuse',96000],[96000,'ignore',96000]]) {
  const opened = [];
  globalThis.AudioContext = class {
    constructor({latencyHint, sampleRate}) {
      assert.equal(latencyHint, 'interactive');
      if (mode === 'refuse' && sampleRate) throw new DOMException('Unsupported rate', 'NotSupportedError');
      this.sampleRate = mode === 'ignore' ? device : sampleRate || device;
      opened.push(this);
    }
    async close() { this.closed = true; }
  };
  const {context, deviceRate} = playbackContext(new URLSearchParams({rate: mode}));
  assert.equal(deviceRate,device);
  assert.equal(context.sampleRate, expected);
  assert.deepEqual(opened.filter(c => !c.closed), [context]);
  if (device <= 48000 || mode === 'native') assert.equal(opened.length,1);
}

const metrics = performanceMonitor({sampleRate:48000}, 48000);
const report = (ratio, phase='clear') => metrics.update({relief:{load:ratio*128/48, phase}});
for (let i=0; i<5; i++) report(.72);
assert.equal(metrics.strain(), 'clear');
report(.72);
assert.equal(metrics.strain(), 'strained');
report(.65);
assert.equal(metrics.strain(), 'strained');
report(.95,'relieving');
assert.equal(metrics.strain(), 'relieving');
report(.58);
assert.equal(metrics.strain(), 'clear');

const rig = installWebHostRig(), hook = rig.hook();
const host = await hook.ready();
rig.gesture(); rig.allow(); await rig.settle();
const send = configuration => host.invoke('desktop_command',{version,message:{type:'midiConfigure',configuration}});
const press = n => host.midiMessage(new Uint8Array([144,n,95]),performance.now()-20);
const lift = n => host.midiMessage([128,n,0],performance.now());
const struck = () => rig.posted.filter(m => m.type === 'on').at(-1).key;
await send({root:0,scale:0,inKey:true});
press(61);const snapped = struck();
assert.notEqual(snapped,61);
await send({root:1,scale:0,inKey:true});
lift(61);assert.equal(rig.posted.filter(m=>m.type==='off').at(-1).key,snapped);
press(61);assert.equal(struck(),61);lift(61);
await send({root:0,scale:0,inKey:false});
for (let n=0;n<100;n++) {press(61); assert.equal(struck(),61);lift(61);}
host.midiMessage([176,64,127],performance.now());
host.midiMessage([176,64,0],performance.now());
assert.equal(host.sent.on,102);
assert.equal(host.sent.off,102);
assert.equal(host.sent.pedal,2);
rig.node().port.deliver({type:'state', state:[], latency:480,engineBytes:62521344,
  pending:0,refused:0,peakLoad:3.2,relief:{load:2,phase:'clear',shed:3}});
const text = hook.performanceReport();
assert.match(text,/MIDI key events 204/);
assert.ok(Number(text.match(/delayed ≥10 ms (\d+)/)[1])>=102);
assert.match(text,/75% • peak average 120%/);
assert.match(text,/Mixer delay 10 ms/);
assert.match(text,/59.6 MiB/);
assert.match(text,/Voices shortened 3/);
console.log('PASS audio rate selection and fallback, early visual pressure, MIDI timing, scale changes and summary');

// Exercise the actual Help handlers with small element stand-ins, including a denied clipboard.
{
  const {createRequire} = await import('node:module');
  const {default:vm} = await import('node:vm');
  const {run} = createRequire(import.meta.url)('./lib/modules.cjs');
  const governor = await import('../src/core/scene-quality.js');
  const buttons = new Map(), navigator = {};
  let textarea, copied;
  const h = tag => {
    const el = {dataset:{}, classList:{add(){}}, setAttribute(){}, append(){}, querySelectorAll:()=>[],
      focus(){this.focused=true;},select(){this.selected=true;},remove(){}};
    if (tag==='textarea') textarea=el;
    return el;
  };
  const kit = {h, section:()=>h('section'), key(label,o) { buttons.set(label,o); return h('button'); },
    latch(label,o) { buttons.set(label,o); return {el:h('button')}; }};
  const {helpPanel} = run('src/ui/panels/help-panel.js',vm.createContext({navigator,document:{getElementById:()=>null}}),{use:{
    'src/desktop/client.js':{webPerformanceReport:hook.performanceReport},
    'src/core/scene-quality.js':governor, 'src/ui/kit.js':kit, 'src/ui/guide-replay.js':{},
    'src/ui/shortcuts.js':{shortcutGroups:()=>[]}, 'src/desktop/capabilities.js':{desktopCapabilities:{desktopApp:false}},
  }});
  const panel=helpPanel();
  panel.mount(h('div'),{page:()=> 'playing',onPage:()=>null});
  buttons.get('Performance mode').set(true);
  assert.equal(governor.performanceEnabled(),true);
  const copy=buttons.get('Copy audio report').run;
  await copy();
  assert.equal(textarea.hidden,false);
  assert.ok(textarea.focused && textarea.selected);
  assert.match(textarea.value,/MIDI key events 204/);
  navigator.clipboard={writeText:async s=>{copied=s;}};
  await copy();
  assert.equal(textarea.hidden,true);
  assert.equal(copied,textarea.value);
  assert.match(copied,/performance mode on/);
  panel.unmount();
  governor.setPerformanceMode(false);
  console.log('PASS web Help performance switch and both report copy paths');
}
