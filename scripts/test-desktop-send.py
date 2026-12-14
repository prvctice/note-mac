"""Run python3 scripts/test-desktop-send.py /path/to/NOTE.app on a Mac.

No song, input, notes, Link session or hardware output. Check the live port
registration through the packaged WebView and the actual music worker.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


DRIVER = r"""(async () => {
  const invoke = window.__TAURI__.core.invoke;
  const call = (action, options = {}) => invoke('desktop_settings', {
    version: window.__noteBridgeVersion, request: {action, ...options}
  });
  const check = (ok, what) => {if (!ok) throw Error(what)};
  const snap = () => window.NoteDesktop?.snapshot();
  const result = {success:false};
  try {
    const deadline = performance.now() + 25000;
    while (!(window.__vizi?.inputReady && snap()?.audio?.initialized && !snap().storage.loading)) {
      check(performance.now() < deadline, "desktop startup");
      await new Promise(r => setTimeout(r, 50));
    }
    check(snap().hardMuted && snap().monitor === false, "requires hard mute");
    const stopped = s => !s.enabled && !s.audioEnabled && !s.audioSending && !s.peers;
    const initial = await call("linkStatus");
    check(stopped(initial) && !initial.midiOut.enabled, "unexpected opt-in");
    const checkMode = async mode => {
      const button = document.querySelector('#sound-toggle');
      const until = performance.now() + 4000;
      while ((button.dataset.monitorMode || '') !== mode) {
        check(performance.now() < until, "monitor mode " + mode + " missing");
        await new Promise(r => setTimeout(r, 30));
      }
      check(button.getAttribute('aria-pressed') === 'false', "speaker must stay off");
    };
    const active = await call("setMidiOut", {enabled:true});
    check(stopped(active) && active.midiOut.enabled && active.midiOut.port === "NOTE", "port not ready");
    await checkMode("MIDI Only");
    result.monitorMode = document.querySelector('#sound-toggle').dataset.monitorMode;
    const again = await call("setMidiOut", {enabled:true});
    check(stopped(again) && again.midiOut.enabled, "repeated opt-in");
    const status = await call("linkStatus");
    check(status.midiOut.enabled && !status.midiOut.error && status.midiOut.messages === 0, "unexpected MIDI");
    result.port = status.midiOut;
    const off = await call("setMidiOut", {enabled:false});
    check(stopped(off) && !off.midiOut.enabled, "port still open");
    await checkMode("");
    const refused = await call("setLinkAudio", {enabled:true}).then(() => "", String);
    check(refused.includes("silent mode"), "hard mute must block streaming");
    const after = await call("linkStatus");
    check(stopped(after) && !after.midiOut.enabled && snap().hardMuted, "output still active");
    result.success = true;
  } catch (e) { result.error = String(e); }
  await invoke("desktop_qa_finish", {value:result});
})();"""


def run(app, folder):
    data = folder / 'data'
    data.mkdir()
    driver = folder / 'driver.js'
    driver.write_text(DRIVER)
    env = {k: v for k, v in os.environ.items() if not k.startswith(('NOTE_', 'VIZI_'))}
    env.update(NOTE_DESKTOP_DATA_DIR=str(data), NOTE_LIBRARY_DIR=str(data),
               NOTE_DESKTOP_QA_DIR=str(folder), NOTE_DESKTOP_QA_AUTORUN='1',
               NOTE_DESKTOP_SILENT='1', NOTE_DESKTOP_QA_CLOSE='mix',
               NOTE_DESKTOP_QA_FILM='send', NOTE_DESKTOP_QA_FILM_SCRIPT=str(driver))
    proc = subprocess.run([app/'Contents/MacOS/note-desktop'], env=env, timeout=60)
    result = json.loads((folder/'results.json').read_text())
    native = json.loads((folder/'native.json').read_text())
    device = native['device']
    assert device['hardMuted'] and not device['monitorEnabled'] and device['nonzeroOutputSamples'] == 0
    assert proc.returncode == 0 and result['success'] and native['success'], (result, native.get('error'))
    assert not native['clock']['callbackFault'] and not native['capture']['nonfinite']
    return dict(result, nonzeroOutputSamples=device['nonzeroOutputSamples'], hardMuted=True)


if __name__ == '__main__':
    if not __debug__ or len(sys.argv) != 2:
        raise SystemExit(__doc__)
    with tempfile.TemporaryDirectory(prefix='note-send-') as directory:
        print(json.dumps(run(Path(sys.argv[1]).resolve(), Path(directory))))
