'use strict';
process.env.IPTVCRAFT_PANELS='1'; // The small panels of the shell, debug builds only.
const fs=require('fs'),path=require('path'),assert=require('assert/strict'),cp=require('child_process');
const work=path.resolve('target/Hosted fixtures'),pwa=path.resolve('target/Hosted web');
const dir=fs.mkdtempSync(path.resolve('target')+'/Browser-');
const profile='Media'+Date.now(),exe=path.join(dir,'IPTVCraft.exe');
console.log(path.basename(dir),profile);
fs.copyFileSync(path.resolve('target/debug/iptvcraft-shell.exe'),exe);
const ff=args=>cp.execFileSync(path.join(work,'Runtime/FFmpeg/ffmpeg.exe'),['-v','error','-nostdin',...args],{cwd:dir,windowsHide:true});
for(const [file,size] of [['movie','320x180'],['portrait','180x320']])
 ff(['-f','lavfi','-i','testsrc2=size='+size+':rate=20','-f','lavfi','-i','sine','-t','8','-g','40','-c:v','libx264','-pix_fmt','yuv420p','-c:a','aac','-movflags','+faststart',file+'.mp4']);
for(const args of [['-f','hls','-hls_time','2','list.m3u8'],['-f','dash','-seg_duration','2','dash.mpd'],['-f','mpegts','movie.ts']])ff(['-i','movie.mp4','-c','copy',...args]);
const results=[];
const server=require('http').createServer((req,res)=>{
 const key=new URL(req.url,'http://localhost').pathname.slice(1);
 if(key==='test'){
  res.setHeader('Content-Type','text/html');res.setHeader('Content-Security-Policy',"default-src 'self' blob:; style-src 'self' 'unsafe-inline'; connect-src 'self' blob:");
  return res.end('<!doctype html><title>Browser media</title><body><script type="module" src="/fixture.js"></script></body>');
 }
 if(key.startsWith('passed/')){results.push(key.slice(7));console.log(key);return res.end();}
 if(!/^[\w.-]+$/.test(key)||key.includes('..'))return res.writeHead(404).end();
 const ext=path.extname(key);
 const type={'.mp4':'video/mp4','.mpd':'application/dash+xml','.m4s':'video/iso.segment','.m3u8':'application/vnd.apple.mpegurl','.ts':'video/mp2t','.js':'text/javascript'}[ext];
 const file=key==='fixture.js'?path.join(__dirname,'browser-media.js'):path.join(ext==='.js'?pwa:dir,key);
 if(!type||!fs.existsSync(file))return res.writeHead(404).end();
 let bytes=fs.readFileSync(file);
 if(key==='chunk-Lm1gLc3O.js')bytes=Buffer.concat([bytes,Buffer.from('\nexport {L as fixturePlayer};')]);
 res.setHeader('Content-Type',type);res.setHeader('Accept-Ranges','bytes');
 const range=req.headers.range?.match(/bytes=(\d+)-(\d*)/);
 if(range){
  const start=+range[1],end=range[2]?Math.min(+range[2],bytes.length-1):bytes.length-1;
  res.statusCode=206;res.setHeader('Content-Range','bytes '+start+'-'+end+'/'+bytes.length);bytes=bytes.subarray(start,end+1);
 }
 res.setHeader('Content-Length',bytes.length);res.end(bytes);
});
server.listen(0,'127.0.0.1',async()=>{
 try{
 const r=await require('util').promisify(cp.execFile)('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'profile-ui.ps1'),exe,profile,'Media','media'],{windowsHide:true,timeout:75000,env:{...process.env,IPTVCRAFT_TEST_PORT:String(server.address().port)}});
 assert.deepEqual(results,['HTML5','portrait','HLS','DASH','TS','VideoJS']);console.log(r.stdout.trim());
 }catch(e){console.error(e.stderr||e.message);process.exitCode=1;}
 finally{server.closeAllConnections();server.close();}
});
