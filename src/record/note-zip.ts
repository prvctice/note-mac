/* Store-only ZIP writer (no compression, no dependencies). Audio does not deflate usefully.

   An ES module (the exports and the Library's batch import it). */

/** A part of the archive: bytes, or (a Blob entry's data) the Blob itself. */
export type ZipPart = Uint8Array<ArrayBuffer> | Blob;
/** An entry: text, bytes or parts (note-wav.js output), or a Blob with its crc (crcBlob) and size. */
export interface ZipEntry { name: string; data: string | Uint8Array<ArrayBuffer> | Uint8Array<ArrayBuffer>[] | Blob; crc?: number | null; size?: number }

let table: Uint32Array | null=null;
function crc32(bytes: Uint8Array,crc=0): number{
  if(!table){table=new Uint32Array(256);for(let n=0;n<256;n++){let c=n;for(let k=0;k<8;k++)c=c&1?0xedb88320^(c>>>1):c>>>1;table[n]=c>>>0;}}
  crc=~crc>>>0;
  for(let i=0;i<bytes.length;i++)crc=table![(crc^bytes[i])&255]^(crc>>>8);
  return ~crc>>>0;
}
const utf8=(s: string)=>new TextEncoder().encode(s);
function dosTime(date?: number | Date | null){
  const d=new Date(date||Date.now()),year=Math.max(1980,d.getFullYear());
  return {time:(d.getHours()<<11)|(d.getMinutes()<<5)|(d.getSeconds()>>1),date:((year-1980)<<9)|((d.getMonth()+1)<<5)|d.getDate()};
}
// The CRC of a Blob read chunk by chunk, so a long film is never held twice. progress(bytesRead) after each chunk.
async function crcBlob(blob: Blob,progress?: (bytesRead: number) => void): Promise<number>{
  // (A Blob without stream(): an older browser.)
  if(!(blob as Partial<Blob>).stream){const crc=crc32(new Uint8Array(await blob.arrayBuffer()));if(progress)progress(blob.size);return crc;}
  const reader=blob.stream().getReader();let crc=0,read=0;
  for(;;){const {done,value}=await reader.read();if(done)return crc;crc=crc32(value,crc);read+=value.length;if(progress)progress(read);}
}
// files: [{name, data: Uint8Array|string|Uint8Array[]}] -> array of Uint8Array parts (concatenate or wrap in a Blob).
// An array of parts (note-wav.js output) is stored as-is, so a long mix is never copied into one buffer.
// A Blob entry ({name, data: Blob, crc, size}, crc from crcBlob) goes in as the Blob itself: wrap the parts in a Blob.
function parts(files: ZipEntry[],date?: number | Date | null): ZipPart[]{
  const out: ZipPart[]=[],central: Uint8Array<ArrayBuffer>[]=[],{time,date:day}=dosTime(date);let offset=0;
  for(const file of files){
    const name=utf8(file.name),data: ZipPart[]=typeof file.data==='string'?[utf8(file.data)]:Array.isArray(file.data)?file.data:[file.data],known=file.crc!=null;
    // Without a crc the entry is bytes; a Blob entry carries its crc and size.
    const crc=known?file.crc!>>>0:data.reduce((c: number,p)=>crc32(p as Uint8Array,c),0),length=known?file.size as number:data.reduce((n: number,p)=>n+(p as Uint8Array).length,0);
    if(length>0xfffffffe||offset>0xfffffffe)throw new Error(known?'These recordings are too large for one zip. Save fewer at a time.':'Session is too large to package. Download the WAV and MIDI separately.');
    const local=new DataView(new ArrayBuffer(30));
    local.setUint32(0,0x04034b50,true);local.setUint16(4,20,true);local.setUint16(6,0x0800,true);local.setUint16(8,0,true);
    local.setUint16(10,time,true);local.setUint16(12,day,true);local.setUint32(14,crc,true);
    local.setUint32(18,length,true);local.setUint32(22,length,true);local.setUint16(26,name.length,true);local.setUint16(28,0,true);
    const entry=new DataView(new ArrayBuffer(46));
    entry.setUint32(0,0x02014b50,true);entry.setUint16(4,0x0314,true);entry.setUint16(6,20,true);entry.setUint16(8,0x0800,true);entry.setUint16(10,0,true);
    entry.setUint16(12,time,true);entry.setUint16(14,day,true);entry.setUint32(16,crc,true);entry.setUint32(20,length,true);entry.setUint32(24,length,true);
    entry.setUint16(28,name.length,true);entry.setUint32(38,0o100644<<16>>>0,true);entry.setUint32(42,offset,true);
    out.push(new Uint8Array(local.buffer),name);for(const p of data)out.push(p);central.push(new Uint8Array(entry.buffer),name);
    offset+=30+name.length+length;
  }
  const size=central.reduce((n,p)=>n+p.length,0),end=new DataView(new ArrayBuffer(22));
  end.setUint32(0,0x06054b50,true);end.setUint16(8,files.length,true);end.setUint16(10,files.length,true);
  end.setUint32(12,size,true);end.setUint32(16,offset,true);
  return out.concat(central,[new Uint8Array(end.buffer)]);
}
// Byte entries only (a Blob entry needs parts()).
function zip(files: ZipEntry[],date?: number | Date | null): Uint8Array<ArrayBuffer>{
  const list=parts(files,date) as Uint8Array<ArrayBuffer>[],bytes=new Uint8Array(list.reduce((n,p)=>n+p.length,0));let at=0;
  for(const p of list){bytes.set(p,at);at+=p.length;}
  return bytes;
}
const NoteZip={crc32,crcBlob,parts,zip};
export type NoteZipApi = typeof NoteZip;

export {crc32, crcBlob, parts, zip, NoteZip};

