import {key, latch, picker, section, selector, setting, type DisplayPart} from '../kit.js';
import {VIDEO_STATUS, videoCall, videoChannel, type VideoOptions, type VideoRequest, type VideoStatus} from '../../desktop/video-out.js';

// Only the output window does work between frames. Closing Settings leaves it playing.
export function videoSettings(changed: () => void) {
  const feedback = videoChannel(VIDEO_STATUS);
  const supported = !!feedback;
  let target = 'preview', active: string | null = null, busy = false, disposed = false;
  let options: VideoOptions = {high: false, fill: false, black: false};
  let targets = [{value: 'preview', label: 'Preview window'}];
  let error = '', timer = 0, serial = 0, lastFrame = 0, rate = 0, pixels = '';
  const display = picker<string>({label: 'Video display', width: 302, options: targets, value: () => target,
    disabled: () => !supported || busy || !!active, choose: v => { target = v; sync(); }});
  const mode = selector<string>({label: 'Picture size', options: [{value: 'fit', label: 'Fit'}, {value: 'fill', label: 'Fill'}],
    value: () => options.fill ? 'fill' : 'fit', choose: v => update({fill: v === 'fill'}), disabled: () => busy});
  const quality = selector<string>({label: 'Video resolution', options: [{value: '720', label: '720p'}, {value: '1080', label: '1080p'}],
    value: () => options.high ? '1080' : '720', choose: v => update({high: v === '1080'}), disabled: () => busy});
  const blackout = latch('Blackout', {on: () => options.black, set: black => update({black}), disabled: () => busy || !supported,
    hint: 'Hide the visual without stopping the music'});
  const toggle = key('Start preview', {primary: true, run: () => {
    if (active) void ask({action: 'stop'});
    else void ask({action: 'start', target, options});
  }});
  display.el.id = 'video-display';
  toggle.id = 'video-start';
  blackout.el.id = 'video-blackout';
  const body = [
    section('Video Out', setting('Display', display.el, 'Use an extended display or try a separate window.'),
      setting('Live visual', toggle, 'Only the scene goes out. Keep NOTE visible.')),
    section('Picture', setting('Framing', mode.el, 'Fit keeps the whole scene. Fill crops the edges.'),
      setting('Resolution limit', quality.el, 'Up to 30 fps. Use 720p for less load.')),
    section('Performance', setting('Hide picture', blackout.el, 'Keep the music playing under a black screen.')),
  ];
  function sync() {
    toggle.disabled = !supported || busy;
    toggle.querySelector('.kit-label')!.textContent = active ? 'Stop output' : target === 'preview' ? 'Start preview' : 'Start output';
    toggle.classList.toggle('primary', !active);
    display.sync(); mode.sync(); quality.sync(); blackout.sync(); changed();
  }
  function update(patch: Partial<VideoOptions>) {
    const next = {...options, ...patch};
    if (active) void ask({action: 'change', options: next});
    else { options = next; sync(); }
  }
  async function ask(request: VideoRequest) {
    if (busy || !supported || disposed) return;
    const ticket = ++serial;
    if (request.action !== 'status') { error = ''; busy = true; sync(); }
    try {
      const state: VideoStatus = await videoCall(request);
      if (disposed || ticket !== serial) return;
      const next = [{value: 'preview', label: 'Preview window'}, ...state.displays.map(([value, label]) => ({value, label}))];
      if (JSON.stringify(targets) !== JSON.stringify(next)) { targets = next; display.setOptions(targets); }
      if (active !== state.active) {
        lastFrame = performance.now(); rate = 0; pixels = '';
        if (active && !state.active && request.action !== 'stop') error = 'Output closed. Check the display connection.';
      }
      active = state.active;
      if (active) { target = active; options = state.options; }
      if (!targets.some(d => d.value === target)) target = 'preview';
    } catch (e) { if (ticket === serial) error = String((e as Error).message ?? e); }
    finally { if (!disposed && ticket === serial) { busy = false; sync(); } }
  }
  if (feedback) feedback.onmessage = ({data}) => {
    if (active && data?.fps > 0) {
      lastFrame = performance.now(); rate = data.fps;
      pixels = data.width + '×' + data.height;
      changed();
    }
  };
  const stalled = () => !!active && !options.black && performance.now() - lastFrame > 3200;
  toggle.disabled = !supported;
  return {
    body,
    visible(on: boolean) {
      clearInterval(timer);
      if (!on || !supported) return;
      void ask({action: 'status'});
      timer = window.setInterval(() => { void ask({action: 'status'}); }, 1800);
    },
    rest(): DisplayPart[] {
      const word = !active ? 'off' : options.black ? 'blackout' : stalled() ? 'waiting' : active === 'preview' ? 'preview' : 'live';
      return [{label: 'video', value: word}, ...(active && !options.black && rate && !stalled()
        ? [{label: 'size', value: pixels}, {label: 'fps', value: String(rate)}] : [])];
    },
    hint() {
      if (!supported) return 'Live video needs a Mac with BroadcastChannel support.';
      if (error) return error;
      if (stalled()) return 'Waiting for the scene. Keep the main window visible.';
      if (active) return options.black ? 'Turn off Blackout to reveal the scene.' : 'Close Settings to keep playing.';
      return targets.length === 1 ? 'For a projector, extend your desktop in macOS Displays.' : 'Choose the audience display, then start output.';
    },
    dispose() { disposed = true; clearInterval(timer); feedback?.close(); },
  };
}
