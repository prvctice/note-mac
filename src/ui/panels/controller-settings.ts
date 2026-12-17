import {bridgeClient} from '../panel-bridge.js';
import {h, key, picker, setting, section, reading, latch} from '../kit.js';
import {labels, targetLabel, continuous, type Target, type Mode, type ControllerView} from '../../desktop/controller-map.js';

export function controllerSettings() {
  const bridge = bridgeClient<ControllerView>('controllers');
  let target: Target = 'k1', mode: Mode = 'absolute';
  const input = reading('Waiting', {screen: true});
  input.el.id = 'controller-monitor';
  const status = h('span', 'controller-status');
  status.setAttribute('role', 'status');
  const factory = latch('MiniLab 37', {on: () => !!bridge.state()?.factory,
    set: on => bridge.ask('factory', on), hint: 'Use factory knobs, faders and transport'});
  const profile = setting('Factory controls', factory.el, 'Use the Arturia program.');
  const guide = h('p', 'set-note', 'Use Minilab37 MIDI and the Arturia program. Turn and click to choose a sound. Hold Shift for presets. If one key plays a chord, tap Shift + Hold to switch Chord mode off.');
  const targets = picker<Target>({label: 'Action', width: 196,
    options: (Object.keys(labels) as Target[]).map(value => ({value, label: targetLabel(value)})),
    value: () => target, choose: v => { target = v; sync(); }});
  const modes = picker<Mode>({label: 'Knob type', width: 150, options: [
    {value: 'absolute', label: 'Absolute'}, {value: 'relative', label: 'Relative'}],
    value: () => mode, choose: v => { mode = v; modes.sync(); }});
  const kind = setting('Knob type', modes.el, 'Use Absolute for sliders.');
  const learn = key('Learn', {run: () => bridge.state()?.learning ? bridge.ask('cancel') : bridge.ask('learn', target, mode)});
  learn.id = 'controller-learn';
  const clear = key('Forget', {run: () => bridge.ask('forget', target)});
  const assigned = h('span', 'controller-status');
  function sync() {
    const state = bridge.state();
    if (state?.learning) target = state.learning;
    guide.hidden = profile.hidden = !state?.mini;
    factory.sync();
    targets.sync(); modes.sync();
    kind.hidden = !continuous(target);
    const mapped = Object.entries(state?.assignments ?? {}).filter(([, b]) => b.target === target)
      .map(([source]) => { const [ch, cc] = source.split('/'); return 'Ch ' + (+ch + 1) + ' · CC ' + cc; });
    assigned.textContent = mapped.join(', ') || 'No learned control';
    clear.disabled = !mapped.length || !!state?.learning;
    learn.disabled = !state?.device;
    learn.querySelector('.kit-label')!.textContent = state?.learning ? 'Cancel' : 'Learn';
    targets.el.disabled = modes.el.disabled = !!state?.learning;
    input.set(state?.monitor || 'Waiting');
    status.textContent = state?.learning ? 'Move a control for ' + targetLabel(state.learning)
      : !state?.device ? 'Connect a keyboard first.' : state.result || 'Move a knob or fader.';
  }
  const off = bridge.subscribe(sync);
  sync();
  return {
    body: section('Controllers', profile, guide,
      h('p', 'set-note', 'Option-click a Sound knob or Mixer control, then move a hardware control. Or choose an action below.'), setting('MIDI input', input.el, status),
      setting('Action', targets.el, 'Choose what to control.'), kind,
      setting('MIDI Learn', h('div', 'controller-keys', learn, clear), assigned)),
    visible(on: boolean) { bridge.ask('watch', on); },
    dispose() { bridge.ask('watch', false); off(); }
  };
}
