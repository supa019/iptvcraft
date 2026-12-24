'use strict';
const fs=require('fs'),path=require('path'),assert=require('assert/strict'),http=require('http'),cp=require('child_process');
const work=require('./host-input.cjs'),{zip,read:original}=require('./optimized-input.cjs');
const scratch=fs.mkdtempSync(path.join(work,'Media-')),bin=path.join(work,'Runtime/FFmpeg'),runtime=path.join(work,'Runtime/Hosted');
console.log(path.basename(scratch));
fs.mkdirSync(bin,{recursive:true});
const manifest=fs.readFileSync(path.resolve(__dirname,'../../optz-build/src/manifest.tsv'),'utf8');
for(const tool of ['ffmpeg.exe','LICENSE','README.txt']){
 const file=path.join(bin,tool);
 if(!fs.existsSync(file))cp.execFileSync('tar.exe',['-xf',zip,'--strip-components','3','Portable/Runtime/FFmpeg/'+tool],{cwd:bin,windowsHide:true});
 const hash=require('crypto').createHash('sha256').update(fs.readFileSync(file)).digest('hex');
 assert(manifest.includes([hash,fs.statSync(file).size,'FFmpeg/'+tool].join('\t')),tool);
}
// The real server of the shell. Only the second one may read from this PC (debug builds only).
async function host(name,local,ffmpeg=bin){
 const cwd=path.join(scratch,name);fs.mkdirSync(cwd);
 const free=require('net').createServer();await new Promise(r=>free.listen(0,'127.0.0.1',r));const port=free.address().port;await new Promise(r=>free.close(r));
 const env={...process.env,IPTVCRAFT_FFMPEG_DIR:ffmpeg};delete env.IPTVCRAFT_MEDIA_LOCAL;if(local)env.IPTVCRAFT_MEDIA_LOCAL='1';
 const child=cp.spawn(path.join(work,'../debug/iptvcraft-shell.exe'),['--check-host',runtime],{cwd,env,windowsHide:true,stdio:['pipe','pipe','ignore']}),exit=new Promise(r=>child.once('exit',r));
 const lines=require('readline').createInterface({input:child.stdout})[Symbol.asyncIterator](),ask=async d=>{child.stdin.write(JSON.stringify(d)+'\n');return JSON.parse((await lines.next()).value);};
 const info=await ask({port});assert(info.ready,JSON.stringify(info));
 // One paired device.
 const base=info.origin+'/api',own=(p,body)=>ask({action:'api',path:'/device-pairing/'+p,method:'POST',body}),far=async(p,body)=>(await fetch(base+'/v1/device-pairing/'+p,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)})).json();
 const {inviteId}=(await own('invite',{})).body,{claimId,claimSecret}=await far('claim',{name:'Fixture',inviteId});assert.equal((await own('approve',{claimId})).status,204);
 const {token}=await far('complete',{claimId,claimSecret});assert(token);
 return {info,cwd,base,headers:{'Content-Type':'application/json',Authorization:'Bearer '+token},stop:()=>{child.stdin.end();return exit;}};
}
process.chdir(scratch);
const read=name=>fs.readFileSync(path.join(runtime,name),'utf8');
const legacy=name=>fs.readFileSync(path.resolve(__dirname,'../../optz-build/checks',name+'.cjs'),'utf8');
const screen=legacy('screen');
const apple=screen.slice(screen.indexOf('const controls='));
assert(apple.startsWith('const controls=')&&apple.includes('VLC consent'));
new Function('assert','read','require',apple)(assert,name=>String(original(name)),require('module').createRequire(path.resolve(__dirname,'../../optz-build/checks/screen.cjs')));
const chunk=fs.readFileSync(path.resolve(__dirname,'../target/Hosted web/chunk-C_pex_3G.js'),'utf8');
const route=chunk.slice(chunk.indexOf('playChannel(channel){'),chunk.indexOf(' craftLoad(e){'));
for(const kind of [1,2,3]){
 let sent,loaded=false;
 const play=new Function('navigator','localStorage','ja','l','De','fetch','screen','craftConnection','return ({'+route+'}).playChannel')(
  {userAgent:'iPhone'},{getItem:()=>'off'},()=>kind,{Dash:1,Hls:2,MpegTs:4},{},(_,opts)=>{sent=JSON.parse(opts.body);throw Error('test')},{width:852,height:393},()=>null);
 const video=Object.assign(new EventTarget(),{canPlayType:()=>true});
 const player={craftVideo:video,videoPlayer:{nativeElement:video},isLive:()=>false,craftLoad(){loaded=true;}};
 play.call(player,{url:'https://example.invalid/video.mp4'});
 assert(player.craftNative&&loaded&&!video.craftFill);
 if(kind<3)assert.equal(sent,undefined);else assert(!sent.trimBars&&!sent.fillRatio);
}
console.log('Original mode and native HLS/DASH bypass verified');
const source=http.createServer((req,res)=>{
 if(req.url==='/hang'){res.writeHead(200);res.write('waiting');return;}
 const file=path.join(scratch,path.basename(req.url));
 if(!fs.existsSync(file)){res.writeHead(404);res.end();return;}
 const data=fs.readFileSync(file),start=Number(req.headers.range?.match(/^bytes=(\d+)/)?.[1]||0);
 res.setHeader('Accept-Ranges','bytes');res.setHeader('Content-Length',data.length-start);
 if(req.headers.range){res.statusCode=206;res.setHeader('Content-Range','bytes '+start+'-'+(data.length-1)+'/'+data.length);}
 res.end(data.subarray(start));
});
const listen=s=>new Promise(r=>s.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+s.address().port)));
const pause=ms=>new Promise(r=>setTimeout(r,ms));
async function test(){
 const empty=await host('Empty',false,scratch);assert.equal(empty.info.conversion,false);await empty.stop();
 const origin=await listen(source);
 const strict=await host('Strict',false),fixture=await host('Local',true),api=strict.base,base=fixture.base,headers=fixture.headers;assert(strict.info.conversion);
 try{
 const post=(url,auth=true)=>fetch(api+'/craft',{method:'POST',headers:auth?strict.headers:{'Content-Type':'application/json'},body:JSON.stringify({url})});
 assert.equal((await post(origin,false)).status,401);assert.equal((await post(origin)).status,403);assert.equal((await post('file:///test')).status,403);
 const suite=legacy('stream'),cases=suite.slice(suite.indexOf('for(const [file,v,a,result]'),suite.indexOf('}finally{local.close()')).replaceAll("path.join(bin,'ffprobe.exe')","'ffprobe.exe'"); // The package has no ffprobe. The one on PATH reads the results.
 assert(cases.includes('Left gutter')&&cases.includes('video.avi'));
 const AsyncFunction=Object.getPrototypeOf(async()=>{}).constructor;
 await new AsyncFunction('require','assert','path','origin','base','scratch','bin','headers',cases)(require,assert,path,origin,base,scratch,bin,headers);
 for(const name of ['copy.mkv','sound.mkv','video.avi']){
  const r=await fetch(base+'/craft',{method:'POST',headers,body:JSON.stringify({url:origin+'/'+name})});
  const info=await r.json();assert(info.id);
  const url=base+'/craft/'+info.id;
  const text=await (await fetch(url+'/index.m3u8')).text();
  const first=text.match(/seg\d+\.ts/)[0];
  const input=Buffer.from(await (await fetch(url+'/'+first)).arrayBuffer());
  cp.execFileSync(path.join(bin,'ffmpeg.exe'),['-v','error','-xerror','-i','pipe:0','-map','0:v','-map','0:a','-f','null','-'],{input,windowsHide:true});
  await fetch(url,{method:'DELETE',headers});
 }
 // The shape for Apple's player in a Safari tab: no camera strip, picture on every edge of the frame.
 cp.execFileSync(path.join(bin,'ffmpeg.exe'),['-v','error','-f','lavfi','-i','color=white:s=1920x1080:r=10:d=8','-c:v','libx264','-pix_fmt','yuv420p',path.join(scratch,'tab.mp4')],{windowsHide:true});
 {
  const info=await (await fetch(base+'/craft',{method:'POST',headers,body:JSON.stringify({url:origin+'/tab.mp4',trimBars:true,fillRatio:1.9,leftShare:0})})).json();assert.equal(info.padded,false);
  const input=Buffer.from(await (await fetch(base+'/craft/'+info.id+'/seg0.ts')).arrayBuffer());
  const px=cp.execFileSync(path.join(bin,'ffmpeg.exe'),['-v','error','-i','pipe:0','-frames:v','1','-f','rawvideo','-pix_fmt','gray','-'],{input,windowsHide:true,maxBuffer:1e8});
  assert.equal(px.length,1920*1010);for(const at of [0,1919,1920*1009,1920*1010-1])assert(px[at]>200);
  await fetch(base+'/craft/'+info.id,{method:'DELETE',headers});console.log('Safari tab picture has no strip');
 }
 // Bars inside a film: before a direct film starts, and from the finished segments of a converted one.
 for(const [name,filter,bar] of [['wide','testsrc2=s=1280x640:r=10:d=30,pad=1280:720:0:40',1/18],['plain','testsrc2=s=1280x720:r=10:d=30',0]]){
  cp.execFileSync(path.join(bin,'ffmpeg.exe'),['-v','error','-f','lavfi','-i',filter,'-f','lavfi','-i','sine=d=30','-c:v','libx264','-preset','ultrafast','-g','20','-pix_fmt','yuv420p','-c:a','aac','-movflags','+faststart',path.join(scratch,name+'.mp4')],{windowsHide:true});
  cp.execFileSync(path.join(bin,'ffmpeg.exe'),['-v','error','-i',path.join(scratch,name+'.mp4'),'-c','copy',path.join(scratch,name+'.mkv')],{windowsHide:true});
  const ask=async file=>(await fetch(base+'/craft',{method:'POST',headers,body:JSON.stringify({url:origin+'/'+file,bars:true})})).json();
  for(let i=0;i<2;i++){const at=Date.now(),r=await ask(name+'.mp4');assert(r.direct&&Math.abs(r.bar-bar)<.004,JSON.stringify(r));console.log(name,'measured in',Date.now()-at,'ms');}
  const {id}=await ask(name+'.mkv');assert(id);let got;
  for(let i=0;i<20&&typeof got?.bar!=='number';i++){await pause(300);got=await (await fetch(base+'/craft/'+id+'?bars=1',{method:'POST',headers})).json();}
  assert(Math.abs(got.bar-bar)<.004,JSON.stringify(got));await fetch(base+'/craft/'+id,{method:'DELETE',headers});
 }
 console.log('Black bars of direct and converted films measured');
 console.log('Remux and converted video/audio frames decoded');
 const cancel=new AbortController();
 const pending=fetch(base+'/craft',{method:'POST',headers,signal:cancel.signal,body:JSON.stringify({url:origin+'/hang'})});
 await pause(400);cancel.abort();await assert.rejects(pending,{name:'AbortError'});
 const form={method:'POST',headers,body:JSON.stringify({url:origin+'/video.avi'})};
 const active=await (await fetch(base+'/craft',form)).json();assert(active.id);
 const url=base+'/craft/'+active.id;
 assert.equal((await fetch(url,{method:'POST',headers})).status,204);
 const hang=fetch(base+'/craft',{method:'POST',headers,body:JSON.stringify({url:origin+'/hang'})});
 await pause(250);const ended=hang.then(r=>assert(r.status>=500),()=>{});const at=Date.now();await fixture.stop();await ended;assert(Date.now()-at<8000);
 await assert.rejects(fetch(base+'/craft',form));
 const left=fs.readdirSync(fixture.cwd,{recursive:true}).filter(n=>/seg\d|m3u8/.test(n));assert.deepEqual(left,[]);
 assert.equal(await new Promise(r=>source.getConnections((_,n)=>r(n))),0);
 console.log('Abort, heartbeat, shutdown and cleanup passed');
 }finally{
  await Promise.all([strict.stop(),fixture.stop()]);
  for(const s of [source]){s.closeAllConnections();s.close();}
 }
}
test().catch(e=>{console.error(e.stack);process.exitCode=1;});
