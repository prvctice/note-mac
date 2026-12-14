// Constellation colourways ("stocks").
//
// Each THEME is a complete look, not a hue swap:
//   colors[8]  band emission colours, pole -> equator (mirrored). These are
//              additive HDR light values (~0.1-1.8 per channel) fed straight
//              into the bead shader, then through the scene's
//              colour-reversal tone curve -- NOT 0-1 sRGB paint values.
//   hot[8]     white-hot core tint per band (what clips when a bead is hot).
//   pole       the pole-apex colour (== colors[0], exported separately so
//              the centre logo and anything else can read it by name).
//   ground     the clear colour, in the same pre-tone-curve space. Keep its
//              magnitude near 1972's [9,8,15]/255 (displays ~RGB 16,13,26).
//   bloomTint  multiplier on the WIDE bloom only: the halation fringe hue.
//   logoTint   reflection tint for the centre NOTE badge (logo.js).
//
// Band layout (see bandForT in app-scene.js): 0 pole cluster (big beads),
// 1-4 the high/mid latitudes (medium beads), 5-6 the broad tropical zone
// (SMALL, dimmer beads -- colours there need extra luminance to read), 7 a
// thin equator line of big beads (the natural accent slot).
//
// Every theme is held to 1972's bar: saturated and luminous, 1-2 dominant
// families + 1-2 accents, never a rainbow walk, never mud.

// sRGB hex -> the scene's HDR emission range (same scale as 1972's
// hand-tuned values). k=1.9 lands a pure primary at ~1.9 peak.
/** A colour triple in the scene's HDR emission range. */
export type RGB=number[];
/** A theme as authored in DEFS (complete() fills in what it leaves out). */
interface ThemeDef{label:string;colors:RGB[];hot?:RGB[];hotWhite?:RGB;hotOverride?:Record<number,RGB>;ground:RGB;bloomTint:RGB;logoTint:RGB}
/** A complete colourway: THEMES' frozen entries, and the director's live (blended) theme. */
export interface Theme{key:string;label:string;colors:RGB[];hot:RGB[];pole:RGB;ground:RGB;bloomTint:RGB;logoTint:RGB}

export function hx(hexStr:string,k=1.9){
 const n=parseInt(hexStr.replace('#',''),16);
 return[((n>>16)&255)/255*k,((n>>8)&255)/255*k,(n&255)/255*k];
}
// Scale a colour's intensity without touching its hue.
const sc=(c:RGB,k:number)=>[c[0]*k,c[1]*k,c[2]*k];
// A white-hot core that keeps a whisper of the band's own hue. `tint`
// raises how much of the band colour survives into the core (0.30 matches
// 1972's hand-authored cores within ~0.1 per channel).
export function hotify(c:RGB,tint=0.30,base=1.45){return[tint*c[0]+base,tint*c[1]+base,tint*c[2]+base];}

const G=(v:number)=>v/255;

const DEFS:Record<string,ThemeDef>={
 // The original look, unchanged: pink-white poles, lilac/cobalt, turquoise/
 // pale cyan, gold + yellow-green tropics, a vermilion equator line.
 '1972':{
  label:'1972 · computer film',
  colors:[
   [1.45,0.55,0.85],[0.60,0.56,1.28],[0.22,0.30,1.35],[0.22,0.85,1.05],
   [0.55,1.05,1.10],[1.30,0.95,0.22],[0.72,1.25,0.18],[1.55,0.30,0.08],
  ],
  hot:[
   [1.75,1.62,1.68],[1.65,1.60,1.75],[1.35,1.42,1.75],[1.55,1.68,1.72],
   [1.65,1.70,1.72],[1.70,1.55,1.10],[1.55,1.78,1.10],[1.75,1.15,0.30],
  ],
  ground:[G(9),G(8),G(15)], bloomTint:[1,1,1], logoTint:[1.30,0.95,0.22],
 },
 // P1/P31 vector-scope phosphor: one green family, a cooler P7 blue-green
 // cap zone for depth, lime-yellow equator line, phosphor-green cores.
 phosphor:{
  label:'Phosphor · vector scope',
  colors:[
   [1.05,1.65,1.05],[0.35,1.50,0.70],[0.12,1.25,1.05],[0.15,1.35,0.85],
   [0.25,1.55,0.55],[0.40,1.65,0.40],[0.55,1.70,0.30],[1.05,1.60,0.12],
  ],
  hotWhite:[0.85,1.0,0.85],
  ground:[G(7),G(11),G(9)], bloomTint:[0.80,1.15,0.85], logoTint:[0.35,1.45,0.45],
 },
 // Warm slide film: rose and amber/gold dominate, one Ektachrome-sky blue
 // band as the cool accent, a crimson equator line.
 ektachrome:{
  label:'Ektachrome · slide film',
  colors:[
   [1.75,1.40,1.15],[0.25,1.10,1.65],[0.20,0.50,1.75],[0.35,0.70,1.70],
   [1.60,0.30,0.85],[1.80,0.46,0.62],[1.82,0.55,0.45],[1.80,1.35,0.22],
  ],
  ground:[G(11),G(8),G(13)], bloomTint:[1.05,0.95,1.05], logoTint:[0.30,0.80,1.70],
 },

 // Mid-century poster inks, curated like a print: a sunny pole cap and
 // equator line, royal-blue high latitudes, vermilion tropics (the lead
 // trio), with gold and sky-blue as thin accent rings.
 poster:{
  label:'Poster · mid-century inks',
  colors:[
   hx('#f5e345'), hx('#e8a33d'), hx('#2242c8'), hx('#2242c8'),
   hx('#8fc7e8'), hx('#e44a1f'), hx('#e44a1f'), hx('#f5e345'),
  ],
  hotOverride:{5:[1.85,1.05,0.55],6:[1.85,1.05,0.55]},
  ground:[G(9),G(9),G(16)], bloomTint:[1.05,1.00,0.95], logoTint:hx('#2242c8'),
 },

 // Polar curtains: violet crowns at the poles, teal falling into a broad
 // green tropics, a magenta equator fringe.
 aurora:{
  label:'Aurora · polar curtains',
  colors:[
   [1.25,1.00,1.80],[0.80,0.35,1.75],[0.45,0.45,1.75],[0.12,1.40,1.35],
   [0.18,1.60,1.00],[0.35,1.78,0.55],[0.50,1.80,0.45],[1.70,0.25,1.00],
  ],
  ground:[G(7),G(10),G(18)], bloomTint:[0.85,1.10,1.15], logoTint:[0.20,1.40,1.30],
 },

 // Late sun: gold/amber tropics, coral and rose high latitudes, a deep red
 // equator line, one pale sky-blue ring as the cool accent.
 solar:{
  label:'Solar · late sun',
  colors:[
   [1.75,1.50,1.00],[1.65,1.00,0.25],[1.70,0.58,0.40],[1.60,0.42,0.65],
   [0.60,1.05,1.65],[1.60,1.10,0.25],[1.65,0.92,0.20],[1.70,0.18,0.12],
  ],
  ground:[G(13),G(8),G(9)], bloomTint:[1.15,0.95,0.80], logoTint:[1.50,0.90,0.25],
 },
 // UV poster: violet and electric blue dominate, a hot-pink ring and a
 // hot-pink equator, one lime ring as the fluorescent accent.
 blacklight:{
  label:'Blacklight · UV poster',
  colors:[
   [1.30,1.10,1.75],[0.65,0.25,1.65],[0.25,0.55,1.75],[0.45,0.35,1.70],
   [1.55,0.25,0.95],[0.75,1.65,0.25],[0.30,0.60,1.75],[1.65,0.20,1.05],
  ],
  ground:[G(10),G(7),G(18)], bloomTint:[1.05,0.85,1.30], logoTint:[0.30,0.60,1.70],
 },
 // Ice light: white, pale cyan, silver-lilac and ice blue; the equator line
 // is the single warm gold accent.
 glacier:{
  label:'Glacier · ice light',
  colors:[
   [1.70,1.72,1.78],[0.85,1.55,1.70],[0.45,1.05,1.80],[1.25,1.15,1.75],
   [0.55,1.30,1.78],[0.95,1.60,1.75],[1.25,1.40,1.80],[1.75,1.25,0.35],
  ],
  ground:[G(9),G(11),G(17)], bloomTint:[1.00,1.10,1.25], logoTint:[0.60,1.20,1.65],
 },

 // Monochrome P3 amber terminal: one hue, tonal from pale yellow-white at
 // the poles down to deep orange at the equator; cores stay amber-white.
 amber:{
  label:'Amber · P3 terminal',
  colors:[
   [1.80,1.60,1.00],[1.75,1.40,0.55],[1.75,1.20,0.30],[1.75,1.00,0.15],
   [1.75,0.85,0.10],[1.78,1.18,0.20],[1.75,0.95,0.12],[1.80,0.45,0.05],
  ],
  hotWhite:[1.0,0.86,0.50],
  ground:[G(12),G(9),G(6)], bloomTint:[1.10,0.95,0.75], logoTint:[1.50,0.90,0.35],
 },

 // Spring night: pink, peach and cream, a mint ring for air, a plum
 // equator line as the dark accent.
 sakura:{
  label:'Sakura · spring night',
  colors:[
   [1.80,1.45,1.55],[1.75,0.55,0.95],[0.55,1.60,1.10],[1.85,0.95,0.72],
   [1.80,1.55,1.05],[1.85,1.08,1.28],[1.85,0.60,1.12],[1.15,0.28,1.25],
  ],
  ground:[G(13),G(9),G(14)], bloomTint:[1.15,1.00,1.10], logoTint:[1.55,1.00,1.05],
 },

};

// Core tint follows 1972's own hand-tuned structure: the big high-latitude
// beads (bands 0-4) get near-white cores; the SMALL tropical beads (5-6) are
// mostly core, so their cores keep much more of the band hue (otherwise
// they wash out to pastel); the equator line (7) keeps the most.
const CORE_BY_BAND=[[0.30,1.45],[0.30,1.45],[0.30,1.45],[0.30,1.45],[0.30,1.45],[0.55,0.95],[0.55,0.95],[0.72,0.62]];
function complete(key:string,d:ThemeDef){
 const colors=d.colors.map(c=>c.slice());
 const hw=d.hotWhite||[1,1,1];
 const hot=d.hot?d.hot.map(c=>c.slice()):colors.map((c,i)=>{
  const [tint,base]=CORE_BY_BAND[i];
  return c.map((v,j)=>tint*v+base*hw[j]);
 });
 if(d.hotOverride)for(const i in d.hotOverride)hot[i as `${number}`]=d.hotOverride[i as `${number}`].slice();
 return Object.freeze({
  key,label:d.label,colors,hot,pole:colors[0].slice(),
  ground:d.ground.slice(),bloomTint:d.bloomTint.slice(),logoTint:d.logoTint.slice(),
 });
}
export const THEMES=Object.freeze(Object.fromEntries(Object.entries(DEFS).map(([k,d])=>[k,complete(k,d)])));
export const THEME_KEYS=Object.freeze(Object.keys(THEMES));
export const DEFAULT_THEME='1972';
// For a settings <select>: every theme plus the autonomous 'drift' cycle.
export const STOCK_OPTIONS=Object.freeze([
 ...THEME_KEYS.map(k=>({value:k,label:THEMES[k].label})),
 {value:'drift',label:'Drift · all stocks, slowly'},
]);

// A complete theme object for `key` (falls back to 1972). Callers must not
// mutate it -- it's frozen and shared.
export function themeColors(key:string){return THEMES[key]||THEMES[DEFAULT_THEME];}
// The centre-logo reflection tint for a theme key.
export function logoTint(key:string){return themeColors(key).logoTint;}

// ---- perceptual (Oklab / OkLCh) colour interpolation ----
// Theme values are display-referred (they go through a tone curve and are
// shown as sRGB), so decode with a 2.2 power first, blend in OkLCh (L and
// chroma linearly, hue the short way round, achromatic ends borrowing the
// other end's hue), then re-encode. A straight RGB lerp between two hues
// passes through grey; this keeps every in-between frame saturated.
const dec=(x:number)=>x>0?Math.pow(x,2.2):0, enc=(x:number)=>x>0?Math.pow(x,1/2.2):0;
function rgbToOklch(c:RGB,out:RGB){
 const r=dec(c[0]),g=dec(c[1]),b=dec(c[2]);
 const l=Math.cbrt(0.4122214708*r+0.5363325363*g+0.0514459929*b);
 const m=Math.cbrt(0.2119034982*r+0.6806995451*g+0.1073969566*b);
 const s=Math.cbrt(0.0883024619*r+0.2817188376*g+0.6299787005*b);
 const L=0.2104542553*l+0.7936177850*m-0.0040720468*s;
 const A=1.9779984951*l-2.4285922050*m+0.4505937099*s;
 const B=0.0259040371*l+0.7827717662*m-0.8086757660*s;
 out[0]=L;out[1]=Math.hypot(A,B);out[2]=Math.atan2(B,A);
 return out;
}
function oklchToRgb(L:number,C:number,h:number,out:RGB){
 const A=Math.cos(h)*C,B=Math.sin(h)*C;
 const l=L+0.3963377774*A+0.2158037573*B, m=L-0.1055613458*A-0.0638541728*B, s=L-0.0894841775*A-1.2914855480*B;
 const l3=l*l*l,m3=m*m*m,s3=s*s*s;
 out[0]=enc(4.0767416621*l3-3.3077115913*m3+0.2309699292*s3);
 out[1]=enc(-1.2684380046*l3+2.6097574011*m3-0.3413193965*s3);
 out[2]=enc(-0.0041960863*l3-0.7034186147*m3+1.7076147010*s3);
 return out;
}
const _p=[0,0,0],_q=[0,0,0];
// Blend two colours perceptually; writes into `out` (allocation-free when
// `out` is supplied) and returns it.
export function mixColor(a:RGB,b:RGB,t:number,out=[0,0,0]){
 if(t<=0){out[0]=a[0];out[1]=a[1];out[2]=a[2];return out;}
 if(t>=1){out[0]=b[0];out[1]=b[1];out[2]=b[2];return out;}
 rgbToOklch(a,_p);rgbToOklch(b,_q);
 const CHROMA_EPS=0.02;
 let h1=_p[2],h2=_q[2];
 if(_p[1]<CHROMA_EPS)h1=h2; else if(_q[1]<CHROMA_EPS)h2=h1;
 let d=h2-h1;
 while(d>Math.PI)d-=2*Math.PI;
 while(d<-Math.PI)d+=2*Math.PI;
 return oklchToRgb(_p[0]+(_q[0]-_p[0])*t,_p[1]+(_q[1]-_p[1])*t,h1+d*t,out);
}
function blankTheme():Theme{
 const v=()=>[0,0,0];
 return{key:'',label:'',colors:Array.from({length:8},v),hot:Array.from({length:8},v),pole:v(),ground:v(),bloomTint:v(),logoTint:v()};
}
function copyInto(out:Theme,src:Theme){
 for(let i=0;i<8;i++){for(let j=0;j<3;j++){out.colors[i][j]=src.colors[i][j];out.hot[i][j]=src.hot[i][j];}}
 for(const k of ['pole','ground','bloomTint','logoTint'] as const)for(let j=0;j<3;j++)out[k][j]=src[k][j];
 out.key=src.key;out.label=src.label;
 return out;
}
// Perceptual blend of two complete themes (every band, core, ground,
// halation, pole and logo tint). Pass `out` (e.g. from a previous call) to
// reuse its arrays and avoid per-frame allocation.
export function mixThemes(a:Theme,b:Theme,t:number,out=blankTheme()){
 for(let i=0;i<8;i++){mixColor(a.colors[i],b.colors[i],t,out.colors[i]);mixColor(a.hot[i],b.hot[i],t,out.hot[i]);}
 mixColor(a.pole,b.pole,t,out.pole);mixColor(a.ground,b.ground,t,out.ground);
 mixColor(a.bloomTint,b.bloomTint,t,out.bloomTint);mixColor(a.logoTint,b.logoTint,t,out.logoTint);
 out.key=t<0.5?a.key:b.key;out.label=t<0.5?a.label:b.label;
 return out;
}

// ---- the live colourway: manual crossfades + autonomous Drift ----
// update(time, stock) returns the currently DISPLAYED (already-blended)
// theme. A change of `stock` crossfades over MANUAL_FADE seconds; 'drift'
// holds each theme DRIFT_HOLD seconds then crossfades over DRIFT_FADE, in a
// shuffle-bag order with no immediate repeat, on its own clock (never
// note-driven). Any new transition starts from whatever is on screen right
// now, so an interrupted fade never pops.
export const MANUAL_FADE=1.5,DRIFT_HOLD=[60,90],DRIFT_FADE=[8,10];
function mulberry32(seed:number){let a=seed>>>0;return()=>{a=(a+0x6D2B79F5)>>>0;let t=a;t=Math.imul(t^(t>>>15),t|1);t^=t+Math.imul(t^(t>>>7),t|61);return((t^(t>>>14))>>>0)/4294967296;};}
export function createThemeDirector({seed=null,hold=null}:{seed?:number|string|null;hold?:number|string|null}={}){
 const random=seed!=null&&Number.isFinite(+seed)?mulberry32(+seed):Math.random;
 const holdRange=hold!=null&&Number.isFinite(+hold)?[+hold,+hold]:DRIFT_HOLD;
 const live=blankTheme(),from=blankTheme();
 let toKey:string|null=null,blendStart=0,blendDur=MANUAL_FADE,blending=false,progress=1;
 let bag:string[]=[],phase='hold',nextAt=0,wasDrift=false;
 const between=([a,b]:number[])=>a+random()*(b-a);
 function pickNext(exclude:string|null){
  if(!bag.length){
   const order=THEME_KEYS.slice();
   for(let i=order.length-1;i>0;i--){const j=Math.floor(random()*(i+1));[order[i],order[j]]=[order[j],order[i]];}
   if(order[0]===exclude){const j=1+Math.floor(random()*(order.length-1));[order[0],order[j]]=[order[j],order[0]];}
   bag=order;
  }
  return bag.shift()!;
 }
 function start(key:string,dur:number,time:number){
  if(!THEMES[key])key=DEFAULT_THEME;
  if(toKey===null){toKey=key;copyInto(live,THEMES[key]);return;} // first frame: no fade in from nothing
  if(key===toKey)return;
  copyInto(from,live);
  toKey=key;blendStart=time;blendDur=dur;blending=true;progress=0;
 }
 function update(time:number,stock:string){
  const isDrift=stock==='drift';
  if(isDrift&&!wasDrift){
   if(toKey===null)start(DEFAULT_THEME,0,time);
   phase='hold';nextAt=time+between(holdRange);
  }
  wasDrift=isDrift;
  if(isDrift){
   if(phase==='hold'&&time>=nextAt){
    const dur=between(DRIFT_FADE);
    start(pickNext(toKey),dur,time);
    phase='fade';nextAt=time+dur;
   } else if(phase==='fade'&&time>=nextAt){
    phase='hold';nextAt=time+between(holdRange);
   }
  } else {
   start(THEMES[stock]?stock:DEFAULT_THEME,MANUAL_FADE,time);
  }
  if(blending){
   const t=Math.min(1,Math.max(0,(time-blendStart)/blendDur));
   progress=t;
   mixThemes(from,THEMES[toKey!],t*t*(3-2*t),live);
   if(t>=1){blending=false;copyInto(live,THEMES[toKey!]);}
  }
  return live;
 }
 return{
  update,
  get key(){return toKey;},
  get fading(){return blending;},
  get progress(){return progress;},
  // e.g. "poster" or "poster>aurora 0.42" -- for canvas.dataset / tests.
  describe(){return blending?`${from.key}>${toKey} ${progress.toFixed(2)}`:String(toKey);},
 };
}
