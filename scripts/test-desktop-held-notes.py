"""Run on a local NOTE macOS QA-capable build, for silent regression testing only.
Use python3 scripts/test-desktop-held-notes.py /absolute/path/to/NOTE.app. All songs are generated.
"""
import array,json,math,os,subprocess,sys,tempfile
from pathlib import Path

driver=r"""(async()=>{
const mode='RUNMODE',snap=()=>window.NoteDesktop?.snapshot(),q=x=>document.querySelector(x),wait=ms=>new Promise(r=>setTimeout(r,ms)),res={mode,success:false,events:[]};
const until=async(f,m,ms=6000)=>{let t=performance.now();while(!f()){if(performance.now()-t>ms)throw Error(m);await wait(10)}};
const safe=()=>{if(!snap()?.hardMuted||snap()?.monitor!==false)throw Error('No hard mute')};
try {
await until(()=>window.__vizi?.inputReady&&snap()?.audio?.initialized&&!snap().storage.loading&&snap().audio.loop?.document?.layers?.length===6&&snap().racks,'load',30000);
safe();await wait(600);
const app=window.__vizi,l=app.looper,mixer=mode.startsWith('mixer'),mute=mode.endsWith('-mute');
const read=()=>({t:snap().audio.time,pos:l.position,state:l.state,solo:l.soloed(0),muted:l.muted(0),revision:snap().audio.loop.revision,starts:snap().receipts.voiceOn});
if(!document.body.classList.contains('tracks-open'))q('#tracks-toggle').click();
await wait(740);
if(mixer && app.sidePanel.shows('mixer')!=='docked')q('#mixer-toggle').click();
await wait(1050);
const btn=q(mixer ? '#side-panel .mx-strip[data-channel=track0] .mx-ms button:'+(mute?'first':'last')+'-child'
    : '.tracks-head[data-track="0"] .tracks-'+(mute?'mute':'solo'));
btn.scrollIntoView({block:'nearest',inline:'nearest'});await wait(280);
res.label=btn.getAttribute('aria-label');
l.locate(0);await wait(350);safe();q('#display-play').click();await until(()=>l.state==='playing','play');
res.start=read();
for(const beat of [3.2,6.4]){
 await until(()=>l.position>=beat,'arrive');safe();
 const b=btn.getBoundingClientRect(), x=b.x+b.width/2,y=b.y+b.height/2;
 const r={beat,pre:read(),hit:document.elementFromPoint(x,y)?.closest('button')===btn};res.events.push(r);
 if(!r.hit)throw Error('Button obscured');
 if(mode!=='control')for (const type of ['pointerdown','mousedown','pointerup','mouseup','click']) {
   const E=type.startsWith('pointer')?PointerEvent:MouseEvent;
   btn.dispatchEvent(new E(type,{view:window,button:0,clientX:x,clientY:y,cancelable:true,bubbles:true,detail:1,pointerId:2,pointerType:'mouse',isPrimary:true,buttons:type.endsWith('down')?1:0}));
 }
 await wait(430);r.post=read();safe();
 if(l.state!=='playing')throw Error('Stopped');
}
await wait(500);safe();res.end=read();
res.errors=window.NoteDesktop.diagnostics().errors.slice(0,4);res.success=true;
}catch(e){res.error=String(e)}
try{if(window.__vizi.looper.state==='playing')q('#display-play').click();await wait(400)}catch{}
await window.__TAURI__.core.invoke('desktop_qa_finish',{value:res});
})();"""
def run(app,mode,d):
    data=d/'data'
    data.mkdir()
    layers=[dict(track=t, notes=[dict(id=t*12+k+1, midi=45+t*3+k*2, beat=k*1.7/12+t*.115,duration=10.,velocity=.78) for k in range(12)]) for t in range(6)]
    doc=dict(version=6,length=16,tracks=6,bpm=120,instruments=['note-piano']*6,layers=layers)
    (data/'current-loop.json').write_text(json.dumps(doc))
    (d/'driver.js').write_text(driver.replace('RUNMODE',mode))
    env={k:v for k,v in os.environ.items() if not k.startswith(('NOTE_','VIZI_'))}
    env.update(NOTE_DESKTOP_SILENT='1',NOTE_DESKTOP_DATA_DIR=str(data),NOTE_LIBRARY_DIR=str(data),NOTE_DESKTOP_QA_DIR=str(d),NOTE_DESKTOP_QA_AUTORUN='1',NOTE_DESKTOP_QA_FILM=mode,NOTE_DESKTOP_QA_FILM_SCRIPT=str(d/'driver.js'),NOTE_DESKTOP_QA_CLOSE='mix')
    with (d/'log').open('w') as log:
        subprocess.run([app/'Contents/MacOS/note-desktop'],env=env,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=70)
    n=json.loads((d/'native.json').read_text())
    r=json.loads((d/'results.json').read_text())
    assert n['device']['hardMuted'] and not n['device']['nonzeroOutputSamples'] and not n['device']['monitorEnabled']
    assert r['success'] and n['success'],(r,n.get('error'))
    raw=(d/'native.wav').read_bytes()
    samples=array.array('f',raw[raw.index(b'data')+8:])
    rate=n['device']['sampleRate']*2
    def stats(t,dur):
        a=samples[round(t*rate):round((t+dur)*rate)]
        return dict(peak=round(max(map(abs,a)),6),rms=round(math.sqrt(sum(x*x for x in a)/len(a)),6))
    for event in r['events']:
        t=event['pre']['t']
        before=event['before']=stats(t-.18,.15)
        after=event['after']=stats(t,.15)
        event['riseDB']=round(20*math.log10(max(after['rms'],1e-10)/max(before['rms'],1e-10)),2)
        event['voiceStarts']=event['post']['starts']-event['pre']['starts']
    r.update(allocated=n['cleanup']['allocatedVoices'],nonfinite=n['capture']['nonfinite'],callbackFault=n['clock']['callbackFault'],overruns=n['audioPressure']['overruns'],lateNotes=n['audioPressure']['lateNotes'],nonzeroOutputSamples=n['device']['nonzeroOutputSamples'],hardMuted=n['device']['hardMuted'])
    return r


def check(r, control):
    # All 72 real attacks predate the first press. No onset is due near
    # either press. Check the command actually took effect and compare to
    # the same full mix, since comparing to one soloed part is misleading.
    assert not r['errors'] and not r['nonfinite'] and not r['callbackFault'], r
    assert not r['overruns'] and not r['lateNotes'], r
    assert r['allocated'] == 72, r
    assert all(e['hit'] and e['voiceStarts'] == 0 and e['post']['pos'] > e['pre']['pos']
               for e in r['events']), r
    key = 'muted' if r['mode'].endswith('-mute') else 'solo'
    assert [e['post'][key] for e in r['events']] == [r['mode'] != 'control', False], r
    # Allow 6 dB for WebView timestamp jitter and phase variation. The
    # regression produced an extra 20+ dB at this same point in the score.
    base = control['events'][1]['after']['rms']
    assert base > 0.001, control
    ratio = r['events'][1]['after']['rms'] / base
    assert 0.5 < ratio < 2, r


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('Run without -O so all regression checks execute')
    reference = None
    for mode in ('control','header','mixer','header-mute','mixer-mute'):
        with tempfile.TemporaryDirectory(prefix='held-note-') as d:
            result = run(Path(sys.argv[1]).resolve(), mode, Path(d))
            print(json.dumps(result), flush=True)
            if mode == 'control':
                reference = result
            check(result, reference)
