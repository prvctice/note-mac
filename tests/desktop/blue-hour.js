// Native QA only. NOTE_DESKTOP_QA_FILM_SCRIPT="$PWD/tests/desktop/blue-hour.js" node scripts/test-desktop-film.mjs --app="<QA bundle>" --phase=scenes --scene=blue-hour
// This probe imports the actual packaged scene. No transport, settings, library or film writes.
(async () => {
  const phase = window.__noteFilmPhase, id = window.__noteFilmScene;
  const result = window.__noteFilmProgress = {success:false, phase, id, stages:[], films:[], comparisons:{}};
  const check = (ok, why) => { if (!ok) throw Error(why); };
  const width = 640, height = 480, frames = [1,6,9,15,36,75,165], dt = 1/60;
  const conditions = [
    {name:'silent', level:0},
    {name:'middleC', midi:60, vel:.35, level:0},
    {name:'hardC', midi:60, vel:1, level:0},
    {name:'chord', chord:[48,55,60,64], vel:1, level:0},
    {name:'bass', midi:36, vel:.85, level:0},
    {name:'rmsSoft', level:.05},
    {name:'rmsHigh', level:.75},
    {name:'repeatSilent', level:0}
  ];
  const round = n => Math.round(n*1000)/1000;
  const wait = ms => new Promise(resolve => setTimeout(resolve,ms));
  const labels = ['Silent','C4   v=.35','C4   v=1','Four keys v=1','C2   v=.85','Meter .05','Meter .75','Silent repeat'];
  check(labels.length===conditions.length,'Mismatched preview labels');
  const sheet = document.createElement('canvas');
  sheet.width = conditions.length*192; sheet.height = frames.length*166;
  const dst = sheet.getContext('2d');
  function preview(data,col,row) {
    const tile = document.createElement('canvas');
    tile.width = width; tile.height = height;
    const pen = tile.getContext('2d');
    const pixels = pen.createImageData(width,height);
    // readPixels starts at the bottom left.
    const stride = width*4;
    for(let y=0;y<height;y++)
      pixels.data.set(data.subarray(y*stride,(y+1)*stride),(height-1-y)*stride);
    pen.putImageData(pixels,0,0);
    const x = col*192, y = row*166;
    dst.fillStyle = '#101010'; dst.fillRect(x,y,192,166);
    dst.fillStyle = 'white'; dst.font = '12px sans-serif';
    dst.fillText(labels[col]+'   f'+frames[row]+'  '+Math.round(frames[row]*dt*1000)+' ms',x+6,y+15,180);
    dst.drawImage(tile,x,y+22,192,144);
  }
  // Measure horizontal sync loss independently from static. On every fourth
  // scanline, find a translation that makes the image match the silent
  // reference substantially better than the unshifted picture does.
  function shiftedLines(a,b) {
    let moved=0, rows=0;
    for(let y=2;y<height;y+=4){
      const end=(y+1)*width-34;
      let zero=0, best=Infinity;
      for(let dx=-32;dx<=32;dx+=2){
        let error=0;
        for(let i=y*width+34;i<end;i+=5)error+=Math.abs(a[i]-b[i+dx]);
        if(!dx)zero=error;
        else best=Math.min(best,error);
      }
      if(zero>115 && best<.8*zero)moved++;
      rows++;
    }
    return round(100*moved/rows);
  }
  // A fixed partition alone can miss a stripe that straddles two regions.
  // Report six regions top to bottom and the strongest sliding 80-line span.
  function distribution(lines) {
    const span=height/6, regions=Array(6).fill(0);
    let total=0, windowSum=0, max=0;
    for(let row=0;row<height;row++){
      regions[Math.floor(row/span)]+=lines[row];
      total+=lines[row];
      windowSum+=lines[row]-(row>=span?lines[row-span]:0);
      max=Math.max(max,windowSum);
    }
    const pct=v=>total>0?round(100*v/total):0;
    return {regions:regions.map(pct),maxBandPct:pct(max)};
  }
  function compare(a,b) {
    let sum=0, squared=0, absolute=0, signed=0, over8=0, over24=0, peak=0, luma=0, white=0;
    const hist = new Uint32Array(256), count=a.length/4;
    const printed=new Float32Array(count), reference=new Float32Array(count);
    const lines=new Float64Array(height), texture=new Float64Array(height);
    const lit=new Uint16Array(height), lost=new Uint16Array(height);
    let horizontal=0, vertical=0;
    for(let i=0;i<a.length;i+=4){
      const r=a[i]-b[i], g=a[i+1]-b[i+1], z=a[i+2]-b[i+2];
      const y=.2126*r+.7152*g+.0722*z, dy=Math.abs(y);
      const delta=Math.max(Math.abs(r),Math.abs(g),Math.abs(z));
      const line=height-1-Math.floor(i/(4*width));
      const change=Math.abs(r)+Math.abs(g)+Math.abs(z);
      sum+=change;
      lines[line]+=change;
      squared+=r*r+g*g+z*z; absolute+=dy; signed+=y;
      over8+=delta>=8; over24+=delta>=24; peak=Math.max(peak,delta);
      hist[delta]++;
      const lum=.2126*a[i]+.7152*a[i+1]+.0722*a[i+2];
      luma+=lum; white+=lum>=250;
      const p=i/4;
      printed[p]=lum;
      reference[p]=lum-y;
      if(reference[p]>30){ lit[line]++; lost[line]+=lum<14; }
      // Spatial differences of the *residual* reject a uniform luma offset.
      if(p%width){
        const changeX=Math.abs(y-(printed[p-1]-reference[p-1]));
        horizontal+=changeX;
        texture[line]+=changeX;
      }
      if(p>=width)vertical+=Math.abs(y-(printed[p-width]-reference[p-width]));
    }
    // Ignore naturally dark rows where a blackout cannot be measured.
    const blackRows=[];
    for(let y=0;y<height;y++)if(lit[y]>=width/8 && lost[y]>.94*lit[y])blackRows.push(y);
    let n=0,p95=0;
    for(;p95<255;p95++){ n+=hist[p95]; if(n>=count*.95)break; }
    return {rgbMAE:round(sum/(3*count)),rgbRMSE:round(Math.sqrt(squared/(3*count))),
      lumaMAE:round(absolute/count),lumaShift:round(signed/count),meanLuma:round(luma/count),
      hfX:round(horizontal/((width-1)*height)),hfY:round(vertical/(width*(height-1))),
      picture:distribution(lines),static:distribution(texture),blackRows,
      pctShiftedLines:shiftedLines(printed,reference),
      pctNearWhite:round(100*white/count),pctChanged8:round(100*over8/count),
      pctChanged24:round(100*over24/count),p95MaxChannel:p95,maxChannel:peak};
  }
  // Match the same piece of sea in silence and isolate chroma on the
  // green/violet axis. Achromatic snow and uniform brightness cancel out.
  const tint=(a,b,i)=>.5*(a[i]-b[i]+a[i+2]-b[i+2])-(a[i+1]-b[i+1]);
  // Map local coloured breakup separately from the slower whole-picture
  // loss. Estimate the noise floor anew on each frame. A hard note should
  // reach farther than a tap, without lighting a full row of cells.
  function footprint(a,b,referenceThreshold) {
    const size=32, cols=width/size, rows=height/size;
    const energy=[];
    for(let row=0;row<rows;row++)for(let col=0;col<cols;col++){
      let sum=0,n=0;
      for(let y=row*size;y<(row+1)*size && y<height-4;y++)for(let x=col*size;x<(col+1)*size;x++){
        const i=4*(y*width+x);
        const d=tint(a,b,i)-tint(a,b,i+4*width*4);
        sum+=d*d;
        n++;
      }
      energy.push(Math.sqrt(sum/n));
    }
    const median=values=>values.slice().sort((x,y)=>x-y)[Math.floor(values.length/2)];
    const floor=median(energy);
    const threshold=referenceThreshold ?? (floor+Math.max(8,5*median(energy.map(v=>Math.abs(v-floor)))));
    // Separate the reach of the fault from its opacity. In affected tiles
    // compare strong local tint excursions and the surviving broad shapes
    // of the sea. Unaffected pixels elsewhere must not inflate agreement.
    const depths=[], peaks=[], hist=new Uint16Array(511);
    let n=0, sx=0, sy=0, xx=0, yy=0, xy=0, dx=0, dy=0;
    const luma=(data,i)=>.2126*data[i]+.7152*data[i+1]+.0722*data[i+2];
    function measureTile(x0,y0) {
      hist.fill(0);
      for(let v=0;v<size;v+=8)for(let u=0;u<size;u+=8){
        // Average out the fine snow before testing picture correlation.
        let sea=0, received=0;
        for(let y=v;y<v+8;y++)for(let x=u;x<u+8;x++){
          const i=4*((y0+y)*width+x0+x);
          const r=tint(a,b,i);
          hist[Math.round(Math.abs(r))]++;
          if(x<size-4)dx+=(r-tint(a,b,i+4*4))**2;
          if(y<size-4)dy+=(r-tint(a,b,i+4*width*4))**2;
          sea+=luma(b,i); received+=luma(a,i);
        }
        sea/=64; received/=64;
        n++; sx+=sea; sy+=received;
        xx+=sea*sea; yy+=received*received; xy+=sea*received;
      }
      let count=0;
      for(let i=0;i<hist.length;i++){
        count+=hist[i];
        if(count>=size*size*.95){peaks.push(i);break;}
      }
    }
    let activeTiles=0,edgeTiles=0,longestRun=0;
    const map=[];
    for(let row=rows-1;row>=0;row--){
      let line='',run=0;
      for(let col=0;col<cols;col++){
        const active=energy[row*cols+col]>threshold;
        line+=active?'#':'.';
        run=active?run+1:0;
        longestRun=Math.max(longestRun,run);
        if(active){
          activeTiles++;
          depths.push(100*Math.min(col+.5,cols-col-.5)/cols);
          measureTile(col*size,row*size);
          if(col<2 || col>=cols-2)edgeTiles++;
        }
      }
      map.push(line);
    }
    const pairs=activeTiles*size*(size-4);
    const variance=Math.max(0,n*xx-sx*sx)*Math.max(0,n*yy-sy*sy);
    depths.sort((a,b)=>a-b);
    return {floor:round(floor),threshold:round(threshold),activeTiles,edgeTiles,longestRun,map,
      depthPct:activeTiles?round(depths[Math.ceil(.95*activeTiles)-1]):0,
      tintX:pairs?round(Math.sqrt(dx/pairs)):0,tintY:pairs?round(Math.sqrt(dy/pairs)):0,
      tileTintP95:activeTiles?median(peaks):0,
      lumaCorr:variance?round((n*xy-sx*sy)/Math.sqrt(variance)):null};
  }
  function fringe(a,b,previous) {
    const w=width/5;
    function strip(x0) {
      let n=0,power=0,green=0,violet=0,grain=0,past=0,cross=0;
      for(let y=0;y<height-4;y+=2)for(let x=x0;x<x0+w;x+=2){
        const i=4*(y*width+x), j=i+4*width*4;
        const c=tint(a,b,i), d=c-tint(a,b,j);
        n++; power+=c*c; green+=c<-24; violet+=c>24; grain+=d*d;
        if(previous){
          const p=tint(previous.data,previous.ref,i)-tint(previous.data,previous.ref,j);
          past+=p*p; cross+=p*d;
        }
      }
      return {rms:round(Math.sqrt(power/n)),pctGreen:round(100*green/n),pctViolet:round(100*violet/n),
        texture:round(Math.sqrt(grain/n)),correlation:past&&grain?round(cross/Math.sqrt(past*grain)):null};
    }
    return {left:strip(0),center:strip(2*w),right:strip(4*w)};
  }
  function stats(scene) {
    const values = {};
    for(const k of ['source','times','uploads','interference','attack','hits','mix','channels','breaks']){
      const v = scene.stats?.[k], value = typeof v==='function' ? v.call(scene.stats) : v;
      if(value !== undefined) values[k] = ArrayBuffer.isView(value) || Array.isArray(value) ? Array.from(value) : value;
    }
    return values;
  }
  async function sample(create, input) {
    const canvas=document.createElement('canvas'), controller=new AbortController();
    canvas.width=width; canvas.height=height;
    const scale=1/Math.min(2,window.devicePixelRatio||1);
    const notes=new Map();
    const host={canvas,surface:canvas,signal:controller.signal,contexts:'replace',quality:{scale,cap:v=>Math.min(v,2)},
      settings:()=>({ground:id}),notes:()=>notes,expression:()=>({}),tempo:()=>120};
    let level=0;
    const scene=create(host,()=>level);
    try {
      await scene.ready;
      scene.setActive(true);
      await scene.prepareFilmFrame(0);
      const gl=canvas.getContext('webgl2');
      check(gl,'WebGL2 required');
      // Prime the meter at silence. Every subsequent draw and read is synchronous,
      // so requestVideoFrameCallback cannot advance a source between reads.
      scene.frame(dt);
      check(canvas.width===width && canvas.height===height,'Wrong backing size '+canvas.width+'x'+canvas.height);
      const start=stats(scene);
      level=input.level;
      const pitches=input.chord ?? (input.midi==null ? [] : [input.midi]);
      for(const midi of pitches){
        const note={midi,vel:input.vel,positioned:false,x:.5,y:.5};
        notes.set(note.midi,note);
        scene.noteOn(note);
      }
      const samples=[], interference=[], attack=[];
      for(let frame=1;frame<=frames[frames.length-1];frame++){
        // A single 100 ms gesture, followed by 2.65 seconds of silence.
        if(frame===7){
          level=0;
          notes.clear();
          for(const midi of pitches)scene.noteOff(midi);
        }
        scene.frame(dt);
        const state=stats(scene);
        interference.push(state.interference);
        attack.push(state.attack);
        if(!frames.includes(frame))continue;
        const data=new Uint8Array(width*height*4);
        gl.readPixels(0,0,width,height,gl.RGBA,gl.UNSIGNED_BYTE,data);
        const error=gl.getError();
        check(!error&&!gl.isContextLost(),'WebGL error '+error+' in '+input.name);
        samples.push({frame,data,state});
      }
      const peak=Math.max(...interference);
      const peakFrame=interference.indexOf(peak)+1;
      const maxStep=Math.max(...interference.map((v,i)=>Math.abs(v-(i?interference[i-1]:0))));
      const envelope={peak,peakFrame,maxStep,interference:interference.map(round),attack:attack.map(round)};
      return {start,samples,envelope};
    } finally {
      scene.setActive(false);
      scene.dispose();
      controller.abort();
    }
  }
  try {
    check(phase==='scenes' && id==='blue-hour','Expected --phase=scenes --scene=blue-hour');
    const deadline=Date.now()+60000;
    while(!window.__vizi?.inputReady || !window.NoteScenes?.byId(id)){
      check(!window.NoteRecovery?.active && Date.now()<deadline,'Native startup or scene catalog unavailable');
      await wait(40);
    }
    const url=new URL(window.NoteScenes.byId(id).module,document.baseURI);
    const {create}=await import(url.href);
    result.module=url.href;
    result.dimensions=[width,height];
    result.units='8-bit RGB and Rec.709 luma. pctChanged counts pixels where any channel reaches the threshold. hfX and hfY are mean absolute adjacent differences of the luma residual. Levels are injected outputLevel() units for 100 ms.';
    result.frames=frames;
    result.regions='Top to bottom, six equal-height regions as percentages of total RGB change (picture) and horizontal luma residual gradient (static). maxBandPct is the largest share in any contiguous 80 lines.';
    result.footprint='At each frame # marks 32px tiles where four-line tint difference RMS exceeds the frame median by max(8,5×MAD). The chord uses the threshold from the same frame of hard C. Edge counts cover the outer 10% on each side. Longest run is horizontal. Map reads top to bottom. '+
      'In active tiles depthPct is p95 distance of tile centers from the closer edge as a percent of width. tintX and tintY are RMS four-pixel tint differences. tileTintP95 is the median of tile p95 absolute tint residuals. lumaCorr compares 8px block mean luma against silence in the affected area.';
    result.fringe='Left, middle and right fifths. RMS of silent-subtracted (R+B)/2-G, percent beyond ±24, four-line difference RMS and correlation at f9 against f6 and f36 against f15.';
    result.timing='Envelope samples start at frame 1 at 60 fps. Release follows frame 6.';
    const refs=[];
    for(const [col,input] of conditions.entries()){
      const {start,samples,envelope}=await sample(create,input);
      const entry=result.comparisons[input.name]={input,start,envelope};
      let prior;
      for(const [row,{frame,data,state}] of samples.entries()){
        if(!col)refs[row]=data;
        const metrics=compare(data,refs[row]);
        // A loud chord can fill most of the frame. Re-estimating the
        // noise floor there would classify the bursts themselves as
        // background. Compare against the single note at equal velocity.
        const single=input.name==='chord' ? result.comparisons.hardC['frame'+frame].footprint : null;
        metrics.footprint=footprint(data,refs[row],single?.threshold);
        metrics.fringe=fringe(data,refs[row],frame===9||frame===36?prior:null);
        if(frame===6||frame===15)prior={data,ref:refs[row]};
        entry['frame'+frame]={ms:round(frame*dt*1000),...metrics,state};
        preview(data,col,row);
        check(metrics.meanLuma>0&&metrics.meanLuma<255,'Empty drawing buffer for '+input.name);
      }
      result.stages.push(input.name);
    }
    result.preview=sheet.toDataURL('image/jpeg',.88);
    const c=result.comparisons;
    const vector=(a,b,tolerance=1e-6)=>a?.length===3 && b?.length===3 && a.every((v,i)=>Math.abs(v-b[i])<=tolerance);
    const all=(test)=>Object.values(c).every(e=>frames.every(n=>test(e['frame'+n],c.silent['frame'+n],e.start)));
    const peak=(e,field)=>Math.max(e.frame15[field],e.frame36[field]);
    result.repeatSilentMAE=frames.map(n=>c.repeatSilent['frame'+n].rgbMAE);
    result.fixedUploads=all(({state:s},_,start)=>s.uploads===start.uploads && vector(s.channels,start.channels));
    result.sameSource=all(({state:s},{state:ref})=>s.source===ref.source && vector(s.times,ref.times,1/48));
    result.sameMix=all(({state:s},{state:ref})=>vector(s.mix,ref.mix));
    check(result.fixedUploads && result.sameSource, 'Source pictures moved between matched frames');
    check(c.silent.start.source.split('+').length===3 && c.silent.start.channels.every(x=>x>0),'Expected three exposed sources');
    check(result.repeatSilentMAE.every(x=>x<1),'Silent frames do not agree');
    check(result.sameMix,'Music changed the underlying image mix');
    check(all(({state:s})=>s.interference>=0 && s.interference<=1 && Number.isFinite(s.attack)),'Missing or invalid interference readings');
    check(all(({state:s})=>Array.isArray(s.breaks) && s.breaks.length<=6 &&
      s.breaks.every(x=>Number.isFinite(x) && x>=0 && x<=1)), 'Invalid breakup intensities');
    check(all(m=>!m.blackRows.length),'Opaque black line across picture');
    for(const k of ['silent','repeatSilent']){
      const e=c[k];
      check(frames.every(n=>!e['frame'+n].state.breaks.length),k+' has breakups at rest');
      check(e.envelope.peak<.001 && Math.max(...e.envelope.attack)<.001 && e.frame165.state.hits===0,k+' has a false attack at rest');
    }
    for(const k of ['middleC','hardC','chord','bass','rmsSoft','rmsHigh']){
      const e=c[k], first=e.frame1, tail=e.frame165, rf=e.envelope;
      const visible=peak(e,'rgbMAE');
      if(e.input.midi!=null)check(tail.state.hits===1,k+' failed to register exactly one strike');
      // The input may be captured immediately. The receiver must drift out
      // of lock over several frames and reach its worst point after release.
      check(rf.peak>0 && rf.peakFrame>6 && rf.peakFrame<75,k+' loss did not peak after release');
      check(first.state.interference<.18*rf.peak && rf.maxStep<.3*rf.peak,k+' abrupt change in reception');
      check(e.frame6.state.interference>first.state.interference && e.frame6.state.interference<.98*rf.peak,k+' did not roll in');
      // A brief local burst can peak well before the wider loss of lock.
      check(first.rgbMAE<.65+.35*Math.max(visible,e.frame6.rgbMAE),k+' picture broke up too early');
      check(visible>1 && peak(e,'pctChanged8')>2,k+' made no visible disturbance');
      check(peak(e,'pctShiftedLines')>=2 || Math.max(peak(e,'hfX'),peak(e,'hfY'))>1,k+' lacks sync loss or static');
      for(const n of frames){
        const m=e['frame'+n];
        check(m.lumaShift<=2+.12*m.lumaMAE && m.lumaShift>=-2-.55*m.lumaMAE,k+' exposure drift at frame '+n);
        // Once the local bursts die away, the slow fade still affects
        // the whole picture rather than a single strip.
        if(n<36 || m.rgbMAE<Math.max(.8,.35*visible))continue;
        check(m.picture.regions.every(p=>p>=4) && m.picture.maxBandPct<33.33,k+' concentrated loss at frame '+n);
        if(m.hfX>1)check(m.static.maxBandPct<33.33,k+' concentrated static at frame '+n);
      }
      check(!tail.state.breaks.length,k+' left a stale burst');
      check(e.frame75.state.interference<.85*rf.peak && tail.state.attack<.03 &&
        tail.state.interference<.05 && tail.rgbMAE<1+.12*visible,k+' did not recover after release');
    }
    for(const [soft,hard] of [['middleC','hardC'],['rmsSoft','rmsHigh']]){
      check(peak(c[hard],'rgbMAE')>peak(c[soft],'rgbMAE'),hard+' did not disturb the picture more than '+soft);
      check(c[hard].envelope.peak>c[soft].envelope.peak,hard+' and '+soft+' loss lack dynamics');
    }
    // Compare tap, accent and simultaneous attacks over the same three exposures.
    // Check both the onset envelope and what actually got drawn at 100 ms.
    for(const [name,count] of [['middleC',1],['hardC',1],['chord',4]]){
      const e=c[name], level=m=>Math.max(0,...m.state.breaks);
      check(e.frame6.state.breaks.filter(x=>x>.01).length===count,name+' wrong number of note breaks');
      check(level(e.frame1)<.8*level(e.frame6) && level(e.frame36)<.5*level(e.frame6),
        name+' breaks failed to swell and settle');
    }
    const soft=c.middleC.frame6.footprint, hard=c.hardC.frame6.footprint, chord=c.chord.frame6.footprint;
    check(hard.edgeTiles>0,'Hard note did not disturb either side of the picture');
    check(hard.activeTiles>soft.activeTiles,'Hard note covered no more area than a soft note');
    check(chord.activeTiles>hard.activeTiles,'Chord covered no more area than one hard note');
    const depth=e=>Math.max(e.frame6.footprint.depthPct,e.frame9.footprint.depthPct);
    check(depth(c.hardC)>depth(c.middleC),'Hard C did not reach farther into the picture than soft C');
    // Allow a bend through the crest. Across the attack there should
    // still be recognisable light and dark regions inside the damage.
    check([chord,c.chord.frame9.footprint].some(f=>f.lumaCorr>.4),'Chord buried the underlying picture');
    // Short streaks vary faster across rows than along them. Check
    // that the texture is directional even before the broad fade.
    for(const f of [hard,chord]){
      check(f.tintY>1.55*f.tintX,'Lost the horizontal texture inside the bursts');
    }
    for(const k of ['middleC','hardC','chord','bass','rmsSoft','rmsHigh']){
      for(const n of [6,9]){
        const f=c[k]['frame'+n].footprint;
        check(f.longestRun<.9*f.map[0].length,k+' produced a spanning stripe at frame '+n);
      }
    }
    result.success=true;
  } catch(e) {
    result.error=String(e)+'\n'+(e.stack||'');
    result.environment={visibility:document.visibilityState,focus:document.hasFocus()};
  } finally {
    await window.__TAURI__.core.invoke('desktop_qa_finish',{value:result});
  }
})();
