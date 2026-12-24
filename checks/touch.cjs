'use strict';
// Touch gestures and the single subtitle entry in the real web app from the real server. Headless Edge with emulated
// touch plays an Android phone, an iPhone and an iPad. It is no evidence for a real device.
// Usage: node checks/touch.cjs [application folder]. Needs ffmpeg.exe, port 4334 and Microsoft Edge.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
const target=path.resolve(__dirname,'../target'),given=process.argv[2]&&path.resolve(process.argv[2]),work=given||fs.mkdtempSync(path.join(target,'Touch test ')),S=ms=>new Promise(r=>setTimeout(r,ms));
if(!given){
 fs.mkdirSync(path.join(work,'Runtime'));
 for(const [a,b] of [['Hosted fixtures/Runtime/Hosted','Hosted'],['Hosted fixtures/Runtime/FFmpeg','FFmpeg']])fs.cpSync(path.join(target,a),path.join(work,'Runtime',b),{recursive:true});
 fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),path.join(work,'IPTVCraft.exe'));
}
assert(!fs.existsSync(path.join(work,'Data')),'Use a fresh copy');console.log(path.basename(work));
const clip=path.join(work,'clip.mp4');
cp.execFileSync('ffmpeg.exe',['-v','error','-f','lavfi','-i','color=gray:s=640x320:r=10:d=120,pad=640:360:0:20:black','-f','lavfi','-i','sine=d=120','-c:v','libx264','-preset','ultrafast','-pix_fmt','yuv420p','-g','10','-c:a','aac','-movflags','+faststart',clip],{windowsHide:true});
const provider=http.createServer((q,r)=>{
 if(q.url==='/list.m3u')return r.end('#EXTM3U\n#EXTINF:-1 group-title="Group",Film\n'+origin+'/clip.mp4\n');
 if(!['/clip.mp4'].includes(q.url)){r.writeHead(404);return r.end();}
 const size=fs.statSync(clip).size,m=/bytes=(\d+)-(\d*)/.exec(q.headers.range||''),from=m?+m[1]:0,to=m&&m[2]?+m[2]:size-1;
 r.writeHead(m?206:200,{'Content-Type':'video/mp4','Accept-Ranges':'bytes','Content-Length':to-from+1,...(m&&{'Content-Range':'bytes '+from+'-'+to+'/'+size})});fs.createReadStream(clip,{start:from,end:to}).pipe(r);
});
let origin,app,code;const devices=[];
const free=()=>new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
async function attach(port,match,child){
 let page;for(let i=0;i<400&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&match(p.url));}catch{}if(!page)await S(50);}
 assert(page,'No page');const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});
 let id=0;const wait=new Map(),errors=[],pick={};
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}else if(m.method==='Page.fileChooserOpened')pick.file(m.params);else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});await send('Runtime.enable');await send('Page.enable');
 const run=async code=>{const {result:r}=await Promise.race([S(20000).then(()=>{throw Error('No answer from the page')}),send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron,$=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)];${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true})]);if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||'page');return r.result.value;};
 const shot=async name=>{const r=await send('Page.captureScreenshot',{format:'png'});if(r.result?.data)fs.writeFileSync(path.join(work,name+'.png'),Buffer.from(r.result.data,'base64'));};
 const until=async(what,ms=25000)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end){await shot('failed').catch(()=>{});throw Error('Timed out: '+what+'\n'+(await run('return location.href+"\\n"+document.body.innerText').catch(()=>'')).slice(0,900)+errors.slice(0,3));}await S(80);}};
 return {pick,child,port,send,run,until,errors,shot};
}async function open(){
 const port=await free(),child=cp.spawn(path.join(work,'IPTVCraft.exe'),[],{cwd:work,stdio:process.env.IPTVCRAFT_BACKEND_LOG?'inherit':'ignore',env:{...process.env,IPTVCRAFT_PROXY_ALLOW_PRIVATE_NETWORKS:'true',WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
 app=await attach(port,u=>u.includes('tauri.localhost'),child);await app.until("typeof e?.dbAddFavorite==='function'&&document.querySelector('[data-test-id=header-add-source]')");return app;
}
async function close(){const done=new Promise(r=>app.child.on('exit',r));await app.run('e.closeWindow()').catch(()=>{});assert.equal(await Promise.race([done,S(15000)]),0,'Clean exit');assert.deepEqual(app.errors,[]);}
const edge=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].map(p=>path.join(p,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
const stop=async d=>{const done=new Promise(r=>d.child.on('exit',r));await Promise.race([d.send('Browser.close'),S(3000)]);await Promise.race([done,S(5000)]);if(d.child.exitCode===null)d.child.kill();};
async function sign(d){
 await d.until("$('a[href=\"/workspace/settings/server\"]')");await d.run("$('a[href=\"/workspace/settings/server\"]').click()");await d.until("$('[data-test-id=source-server-token]')");await S(300);
 await d.run(`const i=$('[data-test-id=source-server-token]');i.value=${JSON.stringify(code)};i.dispatchEvent(new Event('input',{bubbles:true}))`);
 await d.until("$('[data-test-id=source-server-connect]').disabled===false");await d.run("$('[data-test-id=source-server-connect]').click()").catch(()=>{});await S(1500);
 await d.until("$('a[href=\"/workspace/sources\"]')");await d.run("$('a[href=\"/workspace/sources\"]').click()");
}
const agents={android:'Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36',iphone:'Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15',ipad:'Mozilla/5.0 (iPad; CPU OS 26_1 like Mac OS X) AppleWebKit/605.1.15'};
// Headless Edge refuses the full screen that Android uses, so that device gets a window.
async function browser(name,w,h){
 const port=await free(),child=cp.spawn(edge,[...(name==='android'?['--window-size=500,1000','--disable-backgrounding-occluded-windows','--disable-renderer-backgrounding','--disable-features=CalculateNativeWinOcclusion']:['--headless=new']),'--no-first-run','--autoplay-policy=no-user-gesture-required','--user-data-dir='+path.join(work,name),'--remote-debugging-port='+port,'about:blank'],{stdio:'ignore'}),d=await attach(port,()=>true,child);
 const apple=name!=='android';
 await d.send('Emulation.setUserAgentOverride',{userAgent:agents[name],platform:apple?name==='ipad'?'iPad':'iPhone':'Linux armv8l'});
 await d.send('Emulation.setDeviceMetricsOverride',{width:w,height:h,deviceScaleFactor:1,mobile:true});await d.send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:5});
 // Apple keeps the volume at 1 whatever a page writes. The installed app reports standalone.
 if(apple)await d.send('Page.addScriptToEvaluateOnNewDocument',{source:"Object.defineProperty(navigator,'standalone',{value:true});Object.defineProperty(HTMLMediaElement.prototype,'volume',{get(){return 1},set(){}});"});
 await d.send('Page.navigate',{url:'http://127.0.0.1:4334/'});return d;
}
async function main(){
 origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port)));
 await open();await app.run(`const p=await e.fetchPlaylistByUrl('${origin}/list.m3u','List');p.recentlyViewed=[];p.favorites=[];await e.dbUpsertAppPlaylist(p)`);
 await app.run('await e.hostedServerControl({start:true})');await app.until("(await e.hostedServerControl('status')).state==='running'",40000);code=await app.run('return await e.hostedServerAccessCode()');
 const visit=async([name,w,h])=>{
 let device;const time=()=>device.run("return $('video').currentTime"),bubble=()=>device.run("return $('.craft-touch span')?.innerText.trim()||''"),fullscreen="(!!document.fullscreenElement||!!$('.craft-window'))";
 const touch=(type,x,y)=>device.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:[{x,y}]});
 const tap=async(x,y)=>{await touch('touchStart',x,y);await touch('touchEnd');};
 const slide=async(x,from,to)=>{await touch('touchStart',x,from);for(let i=1;i<=8;i++){await touch('touchMove',x,from+(to-from)*i/8);await S(16);}await touch('touchEnd');await S(60);};
 // Average brightness of the picture between two points.
 const level=async(x,y)=>{const f=path.join(work,name+'-level.png');fs.writeFileSync(f,Buffer.from((await device.send('Page.captureScreenshot',{format:'png',clip:{x,y,width:20,height:20,scale:1}})).result.data,'base64'));
  const px=cp.execFileSync('ffmpeg.exe',['-v','error','-i',f,'-f','rawvideo','-pix_fmt','gray','-'],{windowsHide:true});return px.reduce((a,b)=>a+b)/px.length;};
  device=await browser(name,w,h);devices.push(device);await sign(device);await device.until("/List/.test(document.body.innerText)");
  await device.run("[...document.querySelectorAll('app-root *')].filter(x=>x.children.length===0&&x.textContent.trim()==='List').at(-1).click()");
  await device.until("!!$('.channel-list-item')");await S(500);await device.run("const add=window.craftRegisterPlayer;window.craftRegisterPlayer=o=>{window.owner=o;add(o)};$('.channel-list-item').click()");await device.until("$('video')?.currentTime>.5&&!!$('app-player-controls')?.craftControls",20000);
  const box=async()=>device.run("const r=$('.html-video-player-shell').getBoundingClientRect();return {l:r.left,t:r.top,w:r.width,h:r.height}");
  // Playback waits at 30 s, so every step is exact.
  const at=async s=>{await device.run(`const v=$('video');v.pause();v.currentTime=${s}`);await S(300);};
  await S(500);await device.shot(name+'-inline');await at(30);
  // The small player of a series page with both episode buttons: no button may touch another one.
  if(name==='iphone'){
   const bad=await device.run("const s=$('.html-video-player-shell'),old=s.style.cssText,added=[];s.style.cssText+=';width:323px!important;height:220px!important;min-height:0!important';for(const side of $$('.player-controls__transport-side'))if(side.children.length<2){const c=side.children[0].cloneNode(true);side.append(c);added.push(c)}$('app-player-controls').craftControls.reveal();await new Promise(r=>setTimeout(r,500));const b=$$('app-player-controls button,app-player-controls .player-controls__timeline-bar').filter(x=>x.offsetParent).map(x=>[x.getAttribute('aria-label')||x.className,x.getBoundingClientRect()]),o=s.getBoundingClientRect(),hit=[];b.forEach(([n,r],i)=>{if(r.left<o.left||r.right>o.right||r.top<o.top||r.bottom>o.bottom)hit.push(n+' outside');for(const [m,q] of b.slice(i+1))if(r.left<q.right-.5&&q.left<r.right-.5&&r.top<q.bottom-.5&&q.top<r.bottom-.5)hit.push(n+' / '+m)});window.undo=()=>{s.style.cssText=old;added.forEach(x=>x.remove())};return {hit,count:b.length}");
   await device.shot(name+'-small');await device.run('window.undo()');assert(bad.count>=9&&!bad.hit.length,JSON.stringify(bad));console.log(name,'small player, buttons apart',bad.count);await S(300);
  }
  for(const mode of ['inline','full']){
   if(mode==='full'){await device.run("$('app-player-controls').craftControls.reveal()");await S(400);const p=await device.run("const r=$$('.player-controls__actions button').at(-1).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]");await device.run("window.fs=[];for(const t of ['touchstart','click','fullscreenchange','fullscreenerror'])document.addEventListener(t,x=>window.fs.push(t+':'+(x.target.className||x.target.tagName)),true)");await tap(...p);await device.until(fullscreen,8000).catch(async x=>{throw Error('No full screen '+p+JSON.stringify(await device.run('return [window.fs,document.hasFocus(),document.visibilityState]')))});await device.send('Emulation.setDeviceMetricsOverride',{width:h,height:w,deviceScaleFactor:1,mobile:true});await S(1500);await at(30);}
   const b=await box(),left=b.l+b.w*.2,right=b.l+b.w*.8,y=b.t+b.h*.4,was=await device.run('return '+fullscreen);
   assert(b.w>200&&b.h>100,JSON.stringify(b));
   await tap(right,y);await S(80);await tap(right,y);await S(120);assert.equal(await time(),35,name+' '+mode+' forward');assert.equal(await bubble(),'+5 s');
   await S(80);await tap(right,y);await S(120);assert.equal(await time(),40);assert.equal(await bubble(),'+10 s');await device.shot(name+'-'+mode+'-forward');
   await S(900);await tap(left,y);await S(80);await tap(left,y);await S(120);assert.equal(await time(),35,name+' '+mode+' back');assert.equal(await bubble(),'−5 s');
   await S(900);await tap(left,y);await S(450);await tap(left,y);await S(150);assert.equal(await time(),35,'Two slow taps do nothing');
   await S(700);await tap(left,y);await S(60);await tap(right,y);await S(150);assert.equal(await time(),35,'One tap on each half does nothing');
   assert(await device.run("return $('video').paused"));assert.equal(await device.run('return '+fullscreen),was,'Full screen stays');
   await S(700);const volume=()=>device.run("return $('video').volume"),muted=()=>device.run("return $('video').muted");
   const scrolls=mode==='inline'&&await device.run("let n=$('.html-video-player-shell');for(;n;n=n.parentElement)if(n.scrollHeight>n.clientHeight+4&&/auto|scroll/.test(getComputedStyle(n).overflowY))return true;return false");
   console.log(name,mode,Math.round(b.w)+'x'+Math.round(b.h),scrolls?'page scrolls':'');
   if(scrolls)continue;
   const high=b.t+b.h*.25,low=Math.min(b.t+b.h*.75,await device.run("return $('.player-controls__bar').getBoundingClientRect().top")-20),part=(low-high)/(b.h*.6);
   if(name==='android'){
    await device.run("$('app-player-controls').craftControls.volume.set(.1)");await slide(right,high,low);assert(Math.abs(await volume()-Math.min(1,.1+part))<.12,'Down is louder '+await volume()+' '+part);assert.match(await bubble(),/^Volume \d+%$/);
    const s=await device.run("const i=$('.craft-slider i').getBoundingClientRect(),k=$('.craft-slider b').getBoundingClientRect(),n=$$('.craft-slider small').map(x=>x.getBoundingClientRect().top);return {tall:i.height>i.width*4,top:Math.abs(k.top-i.top)<1,fill:k.height/i.height,order:n[0]<i.top&&n[1]>i.top,text:$$('.craft-slider small').map(x=>x.innerText).join(),inside:i.right<innerWidth}");
    assert(s.tall&&s.top&&s.order&&s.inside&&s.text==='0,100'&&Math.abs(s.fill-await volume())<.03,JSON.stringify(s));await device.shot(name+'-'+mode+'-volume');await slide(right,low,high);assert(await volume()<.25,'Up is quieter '+await volume());
   }else{
    await slide(right,low,high);assert.equal(await muted(),true);assert.match(await bubble(),/^Muted/);await slide(right,high,low);assert.equal(await muted(),false);assert.match(await bubble(),/volume buttons/);
   }
   await S(4500);const middle=[b.l+b.w/2-10,b.t+b.h/2-10],normal=await level(...middle);
   await slide(left,low,high);assert.match(await bubble(),/^Brightness \d+%$/);await device.shot(name+'-'+mode+'-brightness');await S(1200);const dark=await level(...middle);assert(dark<normal*.75,[dark,normal].join());
   await slide(left,high,low);await slide(left,high,low);assert.equal(await bubble(),'Brightness 100%');await S(1200);assert(Math.abs(await level(...middle)-normal)<normal*.08,'Back to normal');
   assert.equal(await time(),35,'A slide never skips');assert.equal(await device.run('return '+fullscreen),was);
   // A tap still shows and hides the controls.
   await S(4000);const shown="$('app-player-controls').craftControls.controlsAreVisible()";await device.run("$('app-player-controls').craftControls.visibility.hide?.()");const v0=await device.run('return '+shown);await tap(left,y);await S(700);if(!await device.run("return $('video').paused"))assert.notEqual(await device.run('return '+shown),v0);
  }
  // One subtitle entry. The settings panel keeps its other sections.
  await device.run("$('app-player-controls').craftControls.reveal()");assert.equal(await device.run("return $$('.craft-cc').filter(b=>b.offsetParent).length"),1);
  await device.run("$('.player-controls__tune').click()");await device.until("!!$('app-player-settings-panel [data-group]')");assert(!await device.run("return !!$('[data-group=subtitles]')||/subtitle/i.test($('app-player-settings-panel').innerText)"));await device.shot(name+'-settings');
  await device.run("$('app-player-controls').craftControls.settings.close();$('.craft-cc').click()");await device.until("!!$('dialog.craft-dialog[open]')");
  assert(await device.run("const t=$('dialog.craft-dialog').innerText;return ['Load subtitle file','Text color','Presets'].every(x=>new RegExp(x,'i').test(t))"));await device.shot(name+'-cc');
  // Files of every text kind, one that cannot be read, a picker left without a choice.
  await device.send('Page.setInterceptFileChooserDialog',{enabled:true});
  const listed="$$('dialog.craft-dialog[open] [data-group=Subtitles] [role=radio]').map(b=>b.innerText+(b.getAttribute('aria-checked')==='true'?'*':'')).join('|')",note="$('.craft-status').textContent";
  for(const [file,data,line] of [['one.srt','1\r\n00:00:00,000 --> 00:01:50,000\r\nSRT line\r\n','SRT line'],['two.ass','[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:01:50.00,Default,,0,0,0,,{\\i1}ASS, line\n','ASS, line'],['three.sub','{1}{1}25\n{2}{2750}SUB|line\n','SUB\nline'],['four.vtt','WEBVTT\n\n00:00.000 --> 01:50.000\nVTT line\n','VTT line'],['bad.srt','nothing here',null]]){
   const at=path.join(work,name+'-'+file);fs.writeFileSync(at,data);const got=new Promise(r=>device.pick.file=r);
   await device.run("$('dialog.craft-dialog [data-key=load]').click()");const {backendNodeId}=await Promise.race([got,S(5000).then(()=>{throw Error('No picker')})]);
   if(line===null){await device.run("$('.craft-file').dispatchEvent(new Event('cancel',{bubbles:true}))");assert(await device.run("return $('dialog.craft-dialog').open"),'A closed picker keeps the panel');}
   await device.send('DOM.setFileInputFiles',{files:[at],backendNodeId});
   if(line===null)await device.until("/bad.srt.*could not be loaded/.test("+note+")",6000);else{await device.until(listed+".includes('"+name+'-'+file+"*')&&!"+note,6000);await device.until("$('.craft-overlay').innerText.trim()==="+JSON.stringify(line),6000);}
  }
  await device.shot(name+'-cc-file');
  // The film has black bars of 20 in 360 lines. The text stays on the picture between them.
  const within=async()=>{const r=await device.run("const v=$('video'),b=v.getBoundingClientRect(),k=Math[getComputedStyle(v).objectFit==='cover'?'max':'min'](b.width/v.videoWidth,b.height/v.videoHeight),h=v.videoHeight*k,y=b.top+(b.height-h)/2,t=$('.craft-overlay span').getBoundingClientRect(),o=$('.html-video-player-shell').getBoundingClientRect();return {top:Math.max(o.top,y+h/18),end:Math.min(o.bottom,y+h*17/18),t:t.top,b:t.bottom}");assert(r.t>=r.top-1&&r.b<=r.end+1&&r.b>r.end-(r.end-r.top)*.2,name+' '+JSON.stringify(r));return r;};
  if(name==='android')await S(1500);
  // As a film. The server refuses films on this PC, so its answer is given here. checks/media.cjs tests the real one.
  else{
   await device.run("const real=window.fetch;window.fetch=(u,o)=>String(u)==='/api/craft'?(window.asked=JSON.parse(o.body),Promise.resolve(Response.json({direct:true,bar:1/18}))):real(u,o);const o=window.owner;o.isLive=()=>false;o.playChannel({name:'Film',url:'"+origin+"/clip.mp4'})");
   await device.until("$('video').craftBar===1/18&&window.asked.bars===true&&$('video').currentTime>.3",15000);
   await device.until("$('.craft-overlay').innerText.trim()==='VTT line'",8000);await S(400);console.log(name,'subtitle on the picture',JSON.stringify(await within()));
  }
  if(name!=='android'){
   // Apple's player follows the cue position. This only checks the position it is given.
   const cue="[...$('video').textTracks].find(t=>t.mode==='showing').cues[0]",was=await device.run('const c='+cue+';return [c.line,c.snapToLines]');
   await device.run("Object.defineProperty($('video'),'webkitDisplayingFullscreen',{value:true,configurable:true})");await S(500);
   const [line,snap]=await device.run('const c='+cue+';return [c.line,c.snapToLines]');assert(snap===false&&line>75&&line<86,'Native cue '+line);
   await device.run("delete $('video').webkitDisplayingFullscreen");await S(500);assert.deepEqual(await device.run('const c='+cue+';return [c.line,c.snapToLines]'),was);console.log(name,'native cue',line);
  }
  // A reconnect clears the tracks of the video. The file returns.
  await device.run("const o=window.owner;o.bindControlsSource(o.controlsSource)");assert(!(await device.run("return [...$('video').textTracks].some(t=>t.mode==='showing')")),'Cleared');
  await device.until("$('.craft-overlay').innerText.trim()==='VTT line'&&"+listed+".includes('four.vtt*')",8000);
  await device.run("$('dialog.craft-dialog .craft-done').click()");assert.equal(await device.run("return $('dialog.craft-dialog').open"),false);
  assert.deepEqual(device.errors,[]);console.log(name,'passed');
 };
 const all=await Promise.allSettled([['android',412,915],['iphone',393,852],['ipad',820,1180]].map(visit)),bad=all.filter(r=>r.status==='rejected');for(const b of bad)console.error(b.reason.stack);assert(!bad.length);
 await app.run('e.closeWindow()').catch(()=>{});await S(1500);console.log('Touch checks passed');
}
main().then(()=>0,e=>{console.error(e.stack);return 1;}).then(async c=>{for(const d of devices)await stop(d).catch(()=>{});if(app&&app.child.exitCode===null){await app.run('e.closeWindow()').catch(()=>{});await S(4000);if(app.child.exitCode===null)app.child.kill();}provider.closeAllConnections();provider.close();process.exit(c);});
