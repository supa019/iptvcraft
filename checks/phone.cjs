'use strict';
// iPhone playback rules of the staged web app at an iPhone 15 Pro size in headless Edge. Needs ffmpeg.exe.
// It proves layout and routing only. It is no evidence for a real iPhone.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
const pwa=path.resolve(__dirname,'../target/Hosted web'),work=fs.mkdtempSync(path.resolve(__dirname,'../target/Phone test ')),S=ms=>new Promise(r=>setTimeout(r,ms));
const read=f=>fs.readFileSync(path.join(pwa,f),'utf8');console.log(path.basename(work));
// What the server is asked for: the display shape in the Home Screen app, 1.9 in a Safari tab.
{
 const chunk=read('chunk-C_pex_3G.js'),a=chunk.indexOf('playChannel(channel){'),route=chunk.slice(a,chunk.indexOf(' craftLoad(e){',a));
 for(const [app,camera,ratio,share] of [[true,null,852/393,0],[true,'on',852/393,.07],[false,null,1.9,0],[false,'on',1.9,0]]){
  let sent;const video=Object.assign(new EventTarget(),{canPlayType:()=>true});
  new Function('navigator','localStorage','ja','l','De','fetch','screen','craftConnection','return ({'+route+'}).playChannel')({userAgent:'iPhone',standalone:app},{getItem:k=>k==='craft.iphone.camera'?camera:null},()=>0,{Dash:1,Hls:2,MpegTs:3},{},(_,o)=>{sent=JSON.parse(o.body);throw Error('fixture')},{width:393,height:852},()=>null)
   .call({craftVideo:video,videoPlayer:{nativeElement:video},isLive:()=>false,craftLoad(){}},{url:'https://example.invalid/a.mp4'});
  assert.equal(sent.fillRatio,ratio);assert.equal(sent.leftShare,share);assert(sent.trimBars);
 }
 console.log('Requested picture shapes passed');
}
const controls=read('chunk-w9s4wKzW.js'),apple=controls.slice(controls.lastIndexOf('function appleScreen('));
cp.execFileSync('ffmpeg.exe',['-v','error','-f','lavfi','-i','color=white:s=1280x720:r=10:d=20','-c:v','libx264','-pix_fmt','yuv420p',path.join(work,'white.mp4')],{windowsHide:true});
const server=http.createServer((q,r)=>{
 if(q.url==='/craft-media.css')return r.setHeader('Content-Type','text/css'),r.end(read('craft-media.css'));
 if(q.url==='/white.mp4')return r.setHeader('Content-Type','video/mp4'),r.end(fs.readFileSync(path.join(work,'white.mp4')));
 r.setHeader('Content-Type','text/html');r.end(`<!doctype html><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="stylesheet" href="/craft-media.css"><style>body{margin:0;background:#222}.card{transform:translateX(9px);overflow:hidden;width:300px;height:170px}</style>
<div class="card"><div class="web-player-view"><app-html-video-player><div class="html-video-player-shell"><video id="video-player" src="/white.mp4" muted autoplay loop playsinline></video></div></app-html-video-player></div></div>
<script>${apple};const video=document.querySelector('video'),host=document.querySelector('.web-player-view');window.control={video:()=>video,target:()=>host,sync(){},exitNativeVideo(){}}</script>`);
});
async function main(){
 const origin=await new Promise(r=>server.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+server.address().port)));
 const port=await new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
 const edge=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].map(p=>path.join(p,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
 const child=cp.spawn(edge,['--headless=new','--no-first-run','--user-data-dir='+path.join(work,'Browser'),'--remote-debugging-port='+port,'about:blank'],{stdio:'ignore'});
 try{
  let page;for(let i=0;i<200&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page');}catch{}if(!page)await S(50);}
  const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise(r=>ws.onopen=r);let id=0;const wait=new Map();ws.onmessage=e=>{const m=JSON.parse(e.data);wait.get(m.id)?.(m.result);};
  const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));}),run=async x=>{const r=await send('Runtime.evaluate',{expression:x,returnByValue:true,awaitPromise:true,userGesture:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description);return r.result.value;};
  await send('Page.enable');await send('Emulation.setUserAgentOverride',{userAgent:'Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15'});
  const size=(w,h)=>send('Emulation.setDeviceMetricsOverride',{width:w,height:h,deviceScaleFactor:1,mobile:true});
  let shots=0;
  // Share of white pixels along each edge of the screen.
  const edges=async(w,h)=>{
   const f=path.join(work,++shots+'.png');fs.writeFileSync(f,Buffer.from((await send('Page.captureScreenshot',{format:'png'})).data,'base64'));
   const px=cp.execFileSync('ffmpeg.exe',['-v','error','-i',f,'-f','rawvideo','-pix_fmt','gray','-'],{windowsHide:true,maxBuffer:1e8});assert.equal(px.length,w*h);
   const share=a=>a.filter(v=>v>200).length/a.length,row=y=>[...px.subarray(y*w,y*w+w)],col=x=>Array.from({length:h},(_,y)=>px[y*w+x]);
   return {left:share(col(0)),right:share(col(w-1)),top:share(row(0)),bottom:share(row(h-1))};
  };
  const full={left:1,right:1,top:1,bottom:1};
  await send('Page.addScriptToEvaluateOnNewDocument',{source:"Object.defineProperty(navigator,'standalone',{value:!location.search.includes('tab')})"});
  const load=async(query,prepare='')=>{await size(852,393);await send('Page.navigate',{url:origin+'/?'+query});await S(700);await run(prepare+"video.play().then(()=>1)");await S(200);};
  for(const [name,state] of [['a movie','video.craftPhoneMovie=true;video.craftFill=true;'],['Live TV','']]){
   await load('app',state);await run('appleScreen(control)');await S(400);assert.deepEqual(await edges(852,393),full,name);
   assert(await run("document.querySelector('meta[name=viewport]').content.includes('viewport-fit=cover')"));
   // Turn to portrait and back.
   await size(393,852);await S(500);const p=await edges(393,852);assert(p.left>.2&&p.left<.4&&p.top===0,'Portrait shows the whole picture');
   await size(852,393);await S(500);assert.deepEqual(await edges(852,393),full,name+' after rotation');
   await run('appleScreen(control)');assert(!await run("host.className.includes('craft-w')||document.querySelector('meta[name=viewport]').content.includes('cover')"),'Leaves cleanly');
  }
  console.log('Home Screen app: movies and Live TV touch all four edges, also after rotation');
  await load('app','video.craftPhoneMovie=true;video.craftFill=true;video.craftCamera=true;');await run('appleScreen(control)');await S(400);
  const c=await edges(852,393);assert(c.left===0&&c.right===1&&[c.top,c.bottom].every(v=>v>.92&&v<.94),'Camera option');
  await load('app',"localStorage.setItem('craft.iphone.fill','off');");await run('appleScreen(control)');await S(400);const o=await edges(852,393);assert(o.top>.7&&o.left===0,'Fill off keeps the whole picture');await run('localStorage.clear()');
  console.log('Camera space and Fill off passed');
  await load('tab',"video.craftFill=true;video.webkitSupportsFullscreen=true;video.webkitEnterFullscreen=()=>{window.entered=true;video.webkitDisplayingFullscreen=true;video.dispatchEvent(new Event('webkitbeginfullscreen'))};Object.defineProperty(document,'fullscreenEnabled',{value:false});");
  await run('appleScreen(control)');assert(await run("window.entered&&!host.classList.contains('craft-window')"));console.log('A Safari tab uses the Apple player');
  await send('Browser.close');
 }finally{await S(500);if(child.exitCode===null)child.kill();server.closeAllConnections();server.close();}
 console.log('Phone checks passed');
}
main().then(()=>process.exit(0),e=>{console.error(e.stack);process.exit(1);});
