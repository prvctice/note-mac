"""Silent two-process Link integration test. Run on a network without other Link sessions.
cargo build --locked --release --manifest-path rust/native-window/Cargo.toml --no-default-features --example link_peer
python3 scripts/test-desktop-link.py /path/to/NOTE.app /path/to/release/examples/link_peer
"""
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager

DRIVER = r"""(async()=>{
const invoke=window.__TAURI__.core.invoke, snap=()=>window.NoteDesktop?.snapshot();
const sleep=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const check=(ok,label)=>{if(!ok)throw Error(label)};
const result={success:false,steps:[],samples:[]};
const settings=request=>invoke('desktop_settings',{version:window.__noteBridgeVersion,request});
const safe=()=>check(snap()?.hardMuted && snap()?.monitor===false,'No hard mute');
const status=async()=>{
  safe();
  const info=await settings({action:'linkStatus'});
  check(info.peers<=1,'Unexpected Link participant');
  return info;
};
const setLink=async(enabled,syncStartStop)=>{
  safe();
  const info=await settings({action:'setLink',enabled,syncStartStop});
  check(info.enabled===enabled && info.syncStartStop===syncStartStop,'Link mode');
};
const until=async(test,label,ms=10000)=>{
  const deadline=performance.now()+ms;
  while(!await test()){
    check(performance.now()<deadline,'Timeout '+label);
    await sleep(30);
  }
};
const tempo=()=>snap().audio.loop.tempo, at=bpm=>Math.abs(tempo()-bpm)<0.02;
const connected=async()=>check((await status()).peers===1,'Expected one Link participant');
const stage=async step=>{
  result.steps.push(step);
  await invoke('desktop_diagnostic',{value:{linkStep:step}});
};
// The normal desktop QA probe also writes frontend.json, once per second.
const report=setInterval(()=>invoke('desktop_diagnostic',{value:{linkStep:result.steps.at(-1)}}),150);
try {
  await until(()=>window.__vizi?.inputReady && snap()?.audio?.initialized && !snap().storage.loading &&
    snap().audio.loop?.document?.layers?.length===1,'restore',30000);
  const app=window.__vizi, l=app.looper;
  const playing=()=>l.state==='playing', toggle=()=>document.querySelector('#display-play').click();
  const off=await status();
  check(!off.enabled && !off.syncStartStop && !off.peers && !off.waiting && at(120),'Default off');
  await stage('join');
  const initial=l.position;
  check(initial===0,'Expected song at start');
  await setLink(true,false);
  await until(async()=>(await status()).peers===1 && at(131),'adopt existing session');
  await sleep(400);
  await connected();
  check(at(131) && !playing(),'Existing session changed');
  await stage('tempo');
  app.setTempo(137);
  await until(()=>at(141),'peer tempo');
  // The peer sent Start before the tempo. Observe a full bar with sync disabled.
  for(let i=0;i<40;i++){
    const s=await status();
    check(!s.syncStartStop && !s.waiting && !playing(),'Start without opt-in');
    await sleep(50);
  }
  await stage('ignored');
  await until(()=>at(143),'peer stopped');
  await connected();
  await setLink(true,true);
  check(l.position===initial,'Tempo edits moved a stopped transport');
  const attacks=snap().receipts.voiceOn;
  await stage('cancel');
  await until(async()=>(await status()).waiting,'remote bar queued');
  await setLink(true,false);
  await until(()=>l.state==='paused','revoked start');
  await sleep(1900);
  check(!playing() && snap().receipts.voiceOn===attacks,'Sound after opt-out');
  await stage('cancelled');
  await until(()=>at(144),'acknowledged stop');
  await setLink(true,true);
  await stage('inbound');
  await until(()=>playing() && l.position>0.3 && snap().receipts.voiceOn>attacks,'peer start');
  for(let i=0;i<6;i++){
    await connected();
    check(playing() && at(144),'Interrupted playback');
    const {clockMicros,beat}=await status();
    check(Number.isFinite(clockMicros) && Number.isFinite(beat),'Missing phase sample');
    result.samples.push({clockMicros,beat});
    await sleep(80);
  }
  const positionBeforeTempo=l.position;
  await stage('live-tempo');
  await until(()=>at(136),'tempo change while playing');
  await sleep(700);
  check(playing() && l.position>positionBeforeTempo+1,'Tempo change interrupted playback');
  check(snap().receipts.voiceOn===attacks+1,'Piano retriggered during the tempo change');
  await stage('stop');
  await until(()=>l.state==='paused','peer stop');
  await connected();
  await stage('outbound');
  toggle();
  await until(async()=>playing() && at(145) && !(await status()).waiting,'local start acknowledged');
  await connected();
  toggle();
  await until(()=>l.state==='paused' && at(147),'local stop acknowledged');
  await connected();
  // A second press inside 400 ms is NOTE's return-to-start gesture.
  await sleep(500);
  toggle();
  await until(async()=>playing() && !(await status()).waiting,'resume');
  await sleep(400);
  await stage('disconnect');
  await until(async()=>(await status()).peers===0,'peer disconnect',16000);
  const position=l.position;
  await sleep(450);
  check(playing() && l.position>position && at(147),'Peer loss interrupted playback');
  await setLink(false,false);
  await stage('disabled');
  for(let i=0;i<50;i++){
    const s=await status();
    check(!s.enabled && !s.peers && playing() && at(147),'Reacted while disabled');
    await sleep(50);
  }
  toggle();
  await until(()=>l.state==='paused','local stop after disabling');
  safe();
  result.success=true;
}catch(e){result.error=String(e);result.tempo=snap()?.audio?.loop?.tempo;result.state=window.__vizi?.looper?.state}
clearInterval(report);
try{await setLink(false,false)}catch{}
await invoke('desktop_qa_finish',{value:result});
})();"""


@contextmanager
def participant(binary, bpm):
    with subprocess.Popen([binary, str(bpm)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
        def query(command='status'):
            proc.stdin.write(str(command) + '\n')
            proc.stdin.flush()
            if not select.select([proc.stdout], [], [], 3)[0]:
                raise TimeoutError('Link peer did not respond')
            state = json.loads(proc.stdout.readline())
            if state['peers'] > 1:
                raise RuntimeError('Another Link participant joined, aborting')
            return state

        try:
            yield query
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()


def run(app, binary, d):
    data = d / 'data'
    data.mkdir()
    song = dict(version=6, length=64, tracks=6, bpm=120, instruments=['note-piano']*6,
                layers=[dict(track=0, notes=[dict(id=1, midi=60, beat=0, duration=1, velocity=.3)])])
    (data / 'current-loop.json').write_text(json.dumps(song))
    (d / 'driver.js').write_text(DRIVER)
    env = {k:v for k,v in os.environ.items() if not k.startswith(('NOTE_', 'VIZI_'))}
    env.update(NOTE_DESKTOP_SILENT='1', NOTE_DESKTOP_DATA_DIR=str(data), NOTE_LIBRARY_DIR=str(data),
               NOTE_DESKTOP_QA_DIR=str(d), NOTE_DESKTOP_QA_AUTORUN='1', NOTE_DESKTOP_QA_CLOSE='mix',
               NOTE_DESKTOP_QA_FILM='link', NOTE_DESKTOP_QA_FILM_SCRIPT=str(d / 'driver.js'))
    proc = None

    def wait(step, test=lambda s: True, timeout=15):
        deadline = time.monotonic()+timeout
        while time.monotonic()<deadline:
            try:
                current = json.loads((d/'frontend.json').read_text()).get('linkStep')
            except (FileNotFoundError, json.JSONDecodeError):
                current = None
            if proc.poll() is not None:
                raise RuntimeError((d/'results.json').read_text() if (d/'results.json').exists() else 'NOTE exited')
            state = peer() if step != 'disabled' else {}
            if current == step and test(state):
                return state
            time.sleep(.025)
        raise TimeoutError((step, current, state))

    try:
        with participant(binary, 131) as peer:
            # An existing session must never receive a tempo or transport command.
            for _ in range(100):
                assert peer()['peers'] == 0, 'Existing Link session, aborting'
                time.sleep(.03)
            proc = subprocess.Popen([app/'Contents/MacOS/note-desktop'], env=env, stdout=subprocess.DEVNULL)
            joined = wait('join', lambda s: s['peers']==1, 40)
            assert abs(joined['tempo']-131)<.02, joined
            wait('tempo', lambda s: abs(s['tempo']-137)<.02)
            peer('play')
            peer(141)
            wait('ignored', lambda s: s['playing'])
            peer('stop')
            peer(143)
            # Leave enough of the bar to revoke remote playback before onset.
            wait('cancel',lambda s: .25<s['phase']<1.25)
            peer('play')
            wait('cancelled')
            peer('stop')
            peer(144)
            wait('inbound')
            peer('play')
            reference = wait('live-tempo', lambda s: s['playing'])
            peer(136)
            wait('stop', lambda s: s['playing'])
            peer('stop')
            wait('outbound', lambda s: s['playing'])
            peer(145)
            wait('outbound', lambda s: not s['playing'])
            peer(147)
            wait('disconnect', lambda s: s['playing'])
        wait('disabled', timeout=22)
        with participant(binary, 157) as isolated:
            for _ in range(60):
                assert isolated()['peers']==0, 'Disabled NOTE still joined'
                time.sleep(.03)
        assert proc.wait(timeout=15) == 0
    finally:
        if proc and proc.poll() is None:
            proc.kill()
            proc.wait()
    native = json.loads((d/'native.json').read_text())
    result = json.loads((d/'results.json').read_text())
    device = native['device']
    assert device['hardMuted'] and not device['monitorEnabled'] and device['nonzeroOutputSamples']==0
    assert native['success'] and result['success'], (result, native.get('error'))
    assert not native['clock']['callbackFault'] and not native['capture']['nonfinite']
    # A single Mac gives both Link participants the same mach clock. Use
    # native speaker-time projections instead of a delayed WebView playhead.
    samples = result.pop('samples')
    def error(sample):
        phase = reference['phase'] + (sample['clockMicros']-reference['clockMicros'])*reference['tempo']/60_000_000
        return round((sample['beat']-phase+2)%4-2, 6)
    result.update(phaseErrorBeats=list(map(error, samples)), hardMuted=device['hardMuted'],
                  nonzeroOutputSamples=device['nonzeroOutputSamples'])
    assert len(samples)==6 and samples[-1]['beat']>samples[0]['beat']+.5, samples
    assert max(map(abs,result['phaseErrorBeats']))<.04, result
    assert native['capture']['peak']>.001 and not native['audioPressure']['lateNotes'], native['audioPressure']
    return result


if __name__ == '__main__':
    if not __debug__ or len(sys.argv)!=3:
        raise SystemExit(__doc__)
    with tempfile.TemporaryDirectory(prefix='note-link-') as directory:
        print(json.dumps(run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(directory))))
