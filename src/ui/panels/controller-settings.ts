import {normalResponse, responses, responseAt, velocityTable} from '../../desktop/velocity.js';
import {bridgeClient} from '../panel-bridge.js';
import {h, key, openMenu, picker, selector, setting, section, reading, latch} from '../kit.js';
import {browserKeys, labels, targetLabel, continuous, type Target, type Mode, type ControllerView} from '../../desktop/controller-map.js';

export function controllerSettings() {
  const bridge = bridgeClient<ControllerView>('controllers');
  const custom = customResponse(bridge);
  const response = selector({
    label: 'Key response', options: responses, even: true,
    value: () => bridge.state()?.usingCustom ? -1 : bridge.state()?.touch ?? normalResponse,
    choose: amount => bridge.ask('touch', amount),
    disabled: () => !bridge.state()?.device,
    hint: 'Soft plays quieter. Hard plays louder.'
  });
  response.el.id = 'settings-key-response';
  const error = h('p', 'set-note');
  error.setAttribute('role', 'alert');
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
    response.sync(); custom.sync();
    error.hidden = !state?.touchError;
    error.textContent = state?.touchError ?? '';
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
    response: setting('Key response', h('div', 'controller-keys response-keys', response.el, custom.button, custom.dialog), 'Soft plays quieter. Hard plays louder.'),
    error,
    body: section('Controllers', profile, guide,
      h('p', 'set-note', 'Option-click a Sound knob or Mixer control, then move a hardware control. Or choose an action below.'), setting('MIDI input', input.el, status),
      setting('Action', targets.el, 'Choose what to control.'), kind,
      setting('MIDI Learn', h('div', 'controller-keys', learn, clear), assigned)),
    /** The channel of the keyboard shown here (null: all). */
    channel(value: number | null) { bridge.ask('channel', value); },
    visible(on: boolean) { bridge.ask('watch', on); },
    dispose() { custom.dispose(); bridge.ask('watch', false); off(); }
  };
}

// The three presets stay one click away. The optional editor remembers its
// own value even when a preset is selected again.
type TouchView = Pick<ControllerView, 'device' | 'touch' | 'port' | 'custom' | 'usingCustom' | 'strike' | 'touchError'>;
function customResponse(bridge: {
  state(): TouchView | null;
  ask(action: 'measure' | 'custom', value: boolean | number, port?: string): void;
}) {
  const button = key('Custom…', {run: open, hint: 'Adjust your own keyboard response'});
  button.id = 'settings-custom-response';
  button.setAttribute('aria-haspopup', 'dialog');
  const graph = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  graph.setAttribute('viewBox', '0 0 504 272');
  graph.setAttribute('role', 'img');
  graph.setAttribute('aria-label', 'Keyboard velocity across, played velocity up');
  function line(cls: string, d = '') {
    const path = document.createElementNS(graph.namespaceURI, 'path');
    path.setAttribute('class', cls); path.setAttribute('d', d);
    graph.append(path);
    return (v: string) => path.setAttribute('d', v);
  }
  const x = (v: number) => 12 + 480 * (v - 1) / 126;
  const y = (v: number) => 260 - 248 * (v - 1) / 126;
  const curve = (amount: number) => 'M' + Array.from({length: 127}, (_,i) =>
    x(i+1).toFixed(1)+' '+y(Math.max(1, responseAt(i+1, amount))).toFixed(1)).join('L');
  line('response-grid', [0,1,2,3,4].map(i => 'M12 '+(12+62*i)+'h480M'+(12+120*i)+' 12v248').join(''));
  const legend = h('div','response-legend');
  for (const {label,value} of responses) {
    line('ref-' + label, curve(value));
    legend.append(h('span','ref-' + label, label));
  }
  legend.append(h('span','ref-Custom','Custom'));
  const draw = line('ref-Custom'), guide = line('response-guide'), dot = line('response-dot');
  const input = h('input','');
  input.type = 'range'; input.min = '0'; input.max = '100'; input.step = '1';
  input.id = 'custom-amount'; input.setAttribute('aria-label', 'Custom response from softer to louder');
  const readout = h('span','response-live');
  const error = h('p','set-note'); error.setAttribute('role','alert');
  const title = h('h2','','Custom key response'); title.id = 'custom-title';
  const done = key('Done', {run: () => dialog.close()});
  done.id = 'response-done'; done.classList.add('lit');
  const dialog = h('dialog','response-editor', title,
    h('div','response-chart',h('span','','Played'), graph),
    h('div','response-axis',readout,h('span','','Keyboard →')), legend,
    h('div','response-slider',h('span','','Softer'),input,h('span','','Louder')),
    error, h('div','response-bottom',h('span','response-save','Changes are saved for this keyboard.'),done));
  dialog.setAttribute('aria-labelledby', title.id);
  let port = '', pending: number | null = null;
  function open() {
    const s = bridge.state();
    if (!s?.device) return;
    port = s.port;
    input.value = String(100 - (s.custom ?? s.touch));
    dialog.showModal();
    bridge.ask('measure', true);
    adjust();
    input.focus();
  }
  function adjust() {
    pending = 100 - input.valueAsNumber;
    render(pending, bridge.state()?.strike ?? null);
    bridge.ask('custom', pending, port);
  }
  input.addEventListener('input', adjust);
  function stop() { pending = null; bridge.ask('measure', false); }
  dialog.addEventListener('close', stop);
  function render(value: number, raw: number | null) {
    const table = velocityTable(value);
    draw(curve(value));
    input.setAttribute('aria-valuetext', 'Velocity 98 plays at ' + table[97]);
    if (raw == null) {
      dot(''); guide(''); readout.textContent = 'Play a key'; return;
    }
    const v = table[raw-1], px = x(raw), py = y(v);
    guide('M12 '+py+'H'+px+'V260');
    dot('M'+px+' '+py+'h.01');
    readout.textContent = 'Keyboard ' + raw + ' → Played ' + v;
  }
  return {button, dialog, open, sync() {
    const s = bridge.state();
    button.disabled = !s?.device;
    button.classList.toggle('lit', !!s?.usingCustom);
    button.setAttribute('aria-pressed', String(!!s?.usingCustom));
    if (!dialog.open) return;
    if (!s || port !== s.port) { dialog.close(); return; }
    if (s.touchError || (s.usingCustom && pending === s.touch)) pending = null;
    error.hidden = !s.touchError;
    dialog.querySelector<HTMLElement>('.response-save')!.hidden = !!s.touchError;
    error.textContent = s.touchError;
    const value = pending ?? s.touch;
    input.value = String(100 - value);
    render(value, s.strike);
  }, dispose() { if (dialog.open) { dialog.close(); stop(); } }};
}

// Play has no desktop Settings window. Keep the graph in the same
// optional dialog and put just one compact key in the Sound header.
export function webKeyResponse() {
  const editor = customResponse({
    state: browserKeys.state,
    ask(action, value, port) {
      if (action === 'measure') browserKeys.measure(!!value);
      else browserKeys.set(Number(value), true, port);
    }
  });
  const button = key('MIDI', {compact: true, hint: 'Key response', run: () => {
    const s = browserKeys.state();
    if (!s) return;
    openMenu(button, [
      {title: 'Key response · ' + s.device},
      ...responses.map(({label, value}) => ({
        label, checked: !s.usingCustom && s.touch === value,
        run: () => browserKeys.set(value)
      })),
      {label: 'Custom…', checked: !!s.usingCustom, run: editor.open}
    ], {label: 'Key response'});
  }});
  button.id = 'sound-midi-response';
  button.setAttribute('aria-haspopup', 'menu');
  button.setAttribute('aria-label', 'MIDI key response');
  browserKeys.subscribe(() => {
    button.hidden = !browserKeys.state();
    editor.sync();
  });
  return {button, dialog: editor.dialog, close: editor.dispose};
}
