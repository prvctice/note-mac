// File/network and thread adapter only. Rust validates FLAC, decodes and resamples.
let e=null,active=null,closing=false;
async function encoded(url,signal) {
  const response=await fetch(url,{signal});if(!response.ok)throw Error('Sample fetch failed: '+response.status);
  const limit=e.note_asset_max_encoded_bytes(),length=Number(response.headers.get('content-length'));
  if(length>limit){await response.body?.cancel();throw Error('Encoded sample exceeds preparation bound');}
  const reader=response.body.getReader(),chunks=[];let total=0;
  try{for(;;){const {done,value}=await reader.read();if(done)break;total+=value.byteLength;if(total>limit)throw Error('Encoded sample exceeds preparation bound');chunks.push(value);}}
  catch(error){await reader.cancel().catch(()=>{});throw error;}
  const bytes=new Uint8Array(total);let at=0;for(const chunk of chunks){bytes.set(chunk,at);at+=chunk.length;}return bytes;
}
function closed(){self.postMessage({type:'closed',live:e?.note_asset_live()||0});self.close();}
self.onmessage=async({data})=>{
 if(data.type==='init'){
  try{e=new WebAssembly.Instance(data.module,{}).exports;if(e.note_asset_abi_version()!==1)throw Error('Rust asset ABI mismatch');self.postMessage({type:'ready',live:e.note_asset_live()});}
  catch(error){self.postMessage({type:'fault',message:String(error.message||error)});self.close();}return;
 }
 if(data.type==='cancel'){if(active?.id===data.id)active.controller.abort();return;}
 if(data.type==='close'){closing=true;if(active)active.controller.abort();else closed();return;}
 if(data.type!=='prepare'||!e||active||closing){self.postMessage({type:'fault',message:'Invalid sample worker state'});return;}
 const job=active={id:data.id,controller:new AbortController()};let host=0,result;
 try{
  const bytes=await encoded(data.url,job.controller.signal);
  if(job.controller.signal.aborted)throw Error('Sample preparation cancelled');
  host=e.note_asset_new(bytes.length);if(!host)throw Error('Rust asset input refused');
  new Uint8Array(e.memory.buffer,e.note_asset_input(host),bytes.length).set(bytes);
  const status=e.note_asset_decode(host,data.rate);if(status!==0)throw Error('Rust sample decode refused: '+status);
  const frames=e.note_asset_frames(host),channels=e.note_asset_channels(host),planes=[];
  for(let c=0;c<channels;c++)planes.push(new Float32Array(e.memory.buffer,e.note_asset_channel(host,c),frames).slice());
  result={type:'result',id:job.id,frames,channels,planes};
 }catch(error){result={type:'result',id:job.id,error:String(error.message||error),cancelled:job.controller.signal.aborted};}
 finally{if(host)e.note_asset_free(host);active=null;}
 result.live=e.note_asset_live();
 self.postMessage(result,result.planes?[...new Set(result.planes.map(p=>p.buffer))]:[]);
 if(closing)closed();
};
