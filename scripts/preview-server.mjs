// Local static preview for the web engine.
import http from 'node:http';
import fs from 'node:fs';
import {promises as fsp} from 'node:fs';
import path from 'node:path';
import {pipeline} from 'node:stream/promises';
import {fileURLToPath} from 'node:url';

const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const types={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.mjs':'text/javascript; charset=utf-8','.css':'text/css; charset=utf-8','.json':'application/json','.svg':'image/svg+xml','.png':'image/png','.jpg':'image/jpeg','.webp':'image/webp','.mp3':'audio/mpeg','.wav':'audio/wav','.flac':'audio/flac','.mp4':'video/mp4','.webm':'video/webm','.woff2':'font/woff2','.wasm':'application/wasm'};

function json(res,status,data){res.writeHead(status,{'Content-Type':'application/json','Cache-Control':'no-store'});res.end(JSON.stringify(data));}

export function createPreviewServer(){
  return http.createServer(async(req,res)=>{
    const authority='127.0.0.1:'+req.socket.localPort;
    if(req.headers.host!==authority){json(res,403,{error:'Open the local NOTE address.'});return;}
    const url=new URL(req.url,'http://'+authority);
    if ((req.method === 'GET' || req.method === 'HEAD') && (url.pathname === '/' || url.pathname === '/index.html') && !url.searchParams.has('engine')) {
      url.searchParams.set('engine', 'web');
      res.writeHead(307, {Location: url.pathname + url.search}).end();
      return;
    }
    if(!['GET','HEAD'].includes(req.method)){res.writeHead(405);res.end();return;}
    try{
      let pathname=decodeURIComponent(url.pathname);if(pathname.endsWith('/'))pathname+='index.html';
      if(pathname.split('/').some(p=>p.startsWith('.'))||/^\/(artifacts|scripts|deployment|demos\/local)(\/|$)/.test(pathname))throw Error('Private path');
      const file=await fsp.realpath(path.resolve(root,'.'+pathname));
      if(!file.startsWith(root+path.sep))throw Error('Outside root');
      const stat=await fsp.stat(file);if(!stat.isFile())throw Error('Not a file');
      const headers={'Content-Type':types[path.extname(file)]||'application/octet-stream','Cache-Control':'no-cache','X-Content-Type-Options':'nosniff','Accept-Ranges':'bytes'};
      let start=0,end=stat.size-1,status=200;
      if(req.headers.range){
        const match=/^bytes=(\d*)-(\d*)$/.exec(req.headers.range);
        if(match){start=match[1]?Number(match[1]):Math.max(0,stat.size-Number(match[2]));end=match[1]&&match[2]?Math.min(Number(match[2]),end):end;}
        if(!match||(!match[1]&&!match[2])||start>end||start>=stat.size){res.writeHead(416,{'Content-Range':'bytes */'+stat.size});res.end();return;}
        status=206;headers['Content-Range']=`bytes ${start}-${end}/${stat.size}`;
      }
      headers['Content-Length']=Math.max(0,end-start+1);res.writeHead(status,headers);
      if(req.method==='HEAD'||!stat.size)res.end();else await pipeline(fs.createReadStream(file,{start,end}),res);
    }catch{if(!res.headersSent){res.writeHead(404);res.end('Not found');}}
  });
}

if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
  const port=Number(process.argv.find(v=>v.startsWith('--port='))?.slice(7)||8882);
  const server=createPreviewServer();
  server.listen(port,'127.0.0.1',()=>console.log('NOTE preview: http://127.0.0.1:'+server.address().port));
}
