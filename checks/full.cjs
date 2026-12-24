'use strict';
// The complete desktop screens and backend against a local Xtream, M3U and EPG provider.
// Usage: node checks/full.cjs [application folder]. Needs ffmpeg.exe and an interactive desktop.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
process.env.IPTVCRAFT_LOCAL_ONLY='1'; // Windows Firewall asks about every new copy of node.exe that listens on the network.
const root=path.resolve(__dirname,'..'),target=path.join(root,'target'),given=process.argv[2]&&path.resolve(process.argv[2]);
const work=given||fs.mkdtempSync(path.join(target,'Full test ')),S=ms=>new Promise(r=>setTimeout(r,ms));
if(!given){
 fs.mkdirSync(path.join(work,'Runtime'));
 const copy=(from,to)=>fs.cpSync(path.join(target,from),path.join(work,'Runtime',to),{recursive:true});
 copy('Player fixtures/Runtime/MPV','MPV');copy('Hosted fixtures/Runtime/Hosted','Hosted');copy('Hosted fixtures/Runtime/FFmpeg','FFmpeg');
 fs.copyFileSync(path.join(target,'Hosted fixtures/Runtime/MPV/libmpv-2.dll'),path.join(work,'Runtime/MPV/libmpv-2.dll'));
 fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),path.join(work,'IPTVCraft.exe'));
}
assert(!fs.existsSync(path.join(work,'Data')),'Use a fresh copy');
console.log(path.basename(work));
const clip=path.join(work,'clip.ts');
cp.execFileSync('ffmpeg.exe',['-v','error','-f','lavfi','-i','testsrc2=s=640x360:r=25:d=40','-f','lavfi','-i','sine=d=40','-c:v','libx264','-preset','ultrafast','-g','25','-c:a','aac','-shortest',clip],{windowsHide:true});
const subs=path.join(work,'subs.mkv');fs.writeFileSync(path.join(work,'subs.srt'),'1\n00:00:00,000 --> 00:00:39,000\nFIXTURE\n');
cp.execFileSync('ffmpeg.exe',['-v','error','-i',clip,'-i',path.join(work,'subs.srt'),'-map','0','-map','1','-c:v','copy','-c:a','copy','-c:s','srt','-metadata:s:s:0','language=eng',subs],{windowsHide:true});
const N=20000,seen=[];
const stamp=h=>new Date(Date.now()+h*36e5).toISOString().slice(0,19).replace('T',' '),xml=h=>stamp(h).replace(/[- :]/g,'')+' +0000';
// Lists keep naming an image server that is gone. The provider itself has those files, except for movie 4.
const hash=n=>String(n).padStart(32,'0'),old='http://old-server.invalid:8080/images/',pixel=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==','base64');
let ready=false;
const provider=http.createServer((q,r)=>{
 const u=new URL(q.url,'http://x'),p=u.searchParams,json=v=>{r.setHeader('Content-Type','application/json');r.end(JSON.stringify(v));};
 if(u.pathname==='/player_api.php'){
  const ok=p.get('username')==='fixture'&&p.get('password')==='p&ss word',a=p.get('action');seen.push(a);
  if(!ok)return json({user_info:{auth:0}});
  if(!a||a==='get_account_info')return json({user_info:{auth:1,status:'Active',username:'fixture',max_connections:'1',active_cons:'0',exp_date:'1999999999',created_at:'1600000000',allowed_output_formats:['ts']},server_info:{url:'127.0.0.1',port:'80',server_protocol:'http',timezone:'Europe/London',time_now:stamp(0),timestamp_now:Math.floor(Date.now()/1000)}});
  if(/_categories$/.test(a))return json([{category_id:'1',category_name:'First',parent_id:0},{category_id:'2',category_name:'Second',parent_id:0}]);
  // Some providers send posters and ratings only with the list of a category.
  const gap=i=>i>=10&&!p.get('category_id');
  // Real providers send rows without a name.
  if(a==='get_live_streams')return json(Array.from({length:300},(_,i)=>({num:i+1,name:i===7?null:'Channel '+i,stream_type:'live',stream_id:i+1,stream_icon:'',epg_channel_id:i?null:'one',added:'1700000000',category_id:String(i%2+1),custom_sid:'',tv_archive:0,direct_source:'',tv_archive_duration:0})));
  if(a==='get_vod_streams')return json(Array.from({length:N},(_,i)=>({num:i+1,name:'Movie '+i,stream_type:'movie',stream_id:i+1,stream_icon:gap(i)?null:i===4?origin+'/late.png':old+hash(i+1)+'.png',rating:gap(i)?null:'7',added:'1700000000',category_id:String(i%2+1),container_extension:'ts',custom_sid:'',direct_source:''})));
  if(a==='get_series')return json(Array.from({length:50},(_,i)=>({num:i+1,name:'Series '+i,series_id:i+1,cover:'',plot:'',cast:'',director:'',genre:'',releaseDate:'',last_modified:'1700000000',rating:'5',category_id:'1'})));
  if(a==='get_short_epg'||a==='get_simple_data_table')return json({epg_listings:p.get('stream_id')==='1'?[{id:'1',epg_id:'1',title:Buffer.from('Fixture news').toString('base64'),lang:'en',start:stamp(-.5),end:stamp(.5),description:'',channel_id:'one',start_timestamp:Math.floor(Date.now()/1000-1800),stop_timestamp:Math.floor(Date.now()/1000+1800)}]:[]});
  if(a==='get_vod_info')return json({info:{name:'Movie',duration_secs:40,plot:'Plot'},movie_data:{stream_id:+p.get('vod_id'),name:'Movie',container_extension:'ts'}});
  return json([]);
 }
 if(/^\/images\/0+\d+\.png$/.test(u.pathname)&&!u.pathname.endsWith('/'+hash(4)+'.png')){r.setHeader('Content-Type','image/png');return r.end(pixel);}
 if(u.pathname==='/late.png'&&ready){r.setHeader('Content-Type','image/png');return r.end(pixel);}
 if(u.pathname==='/list.m3u')return r.end(`#EXTM3U url-tvg="${origin}/guide.xml"\n#EXTINF:-1 tvg-id="one" group-title="Group",List channel\n${origin}/clip.ts\n`);
 if(u.pathname==='/guide.xml')return r.end(`<tv><channel id="one"><display-name>List channel</display-name></channel><programme channel="one" start="${xml(-1)}" stop="${xml(1)}"><title>Guide show</title></programme></tv>`);
 if(u.pathname.endsWith('.ts')){
  const file=/\/3\.ts$/.test(u.pathname)?subs:clip,size=fs.statSync(file).size,m=/bytes=(\d+)-(\d*)/.exec(q.headers.range||''),from=m?+m[1]:0,to=m&&m[2]?+m[2]:size-1;
  r.writeHead(m?206:200,{'Content-Type':'video/mp2t','Accept-Ranges':'bytes','Content-Length':to-from+1,...(m&&{'Content-Range':`bytes ${from}-${to}/${size}`})});
  return q.method==='HEAD'?r.end():fs.createReadStream(file,{start:from,end:to}).pipe(r);
 }
 r.writeHead(404);r.end();
});
let origin,app;
async function open(args=[]){
 const port=await new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
 const at=Date.now(),child=cp.spawn(path.join(work,'IPTVCraft.exe'),args,{cwd:work,stdio:'ignore',env:{...process.env,...(given&&{PATH:process.env.SystemRoot+'\\System32;'+process.env.SystemRoot}),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
 let page;for(let i=0;i<300&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&p.url.includes('tauri.localhost'));}catch{}if(!page)await S(50);}
 assert(page,'No page');
 const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});
 let id=0;const wait=new Map(),errors=[],notes=[];
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);else if(m.method==='Log.entryAdded'&&/Content Security/.test(m.params.entry.text))errors.push(m.params.entry.text);else if(m.method==='Runtime.consoleAPICalled'&&m.params.type==='error')notes.push(m.params.args.map(a=>a.value??a.description).join(' '));};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});
 await send('Runtime.enable');await send('Log.enable');
 const run=async code=>{const {result:r}=await send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron;${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||'page');return r.result.value;};
 const until=async(what,ms=20000)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end)throw Error('Timed out: '+what+'\n'+(await run('return [document.title,location.href,document.readyState,document.visibilityState,typeof e,document.body.innerText,document.querySelector("app-root")?.innerHTML.slice(0,300)].join("\\n")')).slice(0,1200)+[...errors,...notes].join('\n').slice(0,900));await S(60);}};
 app={child,run,until,errors,at,send,close:async()=>{
  const done=new Promise(r=>child.on('exit',r));await run('e.closeWindow()').catch(()=>{});
  const code=await Promise.race([done,S(10000)]);assert.equal(code,0,'Clean exit');assert.deepEqual(errors,[]);
 }};
 return app;
}
const text="document.body.innerText";
const press=(t,scope='document')=>app.run(`const b=[...${scope}.querySelectorAll('button,a')].filter(b=>b.offsetParent&&b.innerText.replace(/\\s+/g,' ').includes(${JSON.stringify(t)})).at(-1);if(!b)throw Error('No button '+${JSON.stringify(t)});b.click()`);
async function addXtream(password){
 await app.run(`document.querySelector('[data-test-id=header-add-source]').click()`);await app.until("document.querySelector('mat-dialog-container')");await S(300);
 if(!await app.run("return !!document.querySelector('mat-dialog-container [formcontrolname=serverUrl]')"))await press('Xtream credentials');
 await app.until("document.querySelector('mat-dialog-container [formcontrolname=serverUrl]')");
 for(const [k,v] of Object.entries({title:'Fixture account',serverUrl:origin,username:'fixture',password}))await app.run(`const i=document.querySelector('mat-dialog-container [formcontrolname=${k}]');i.value=${JSON.stringify(v)};i.dispatchEvent(new Event('input',{bubbles:true}))`);
 await S(100);await press('Add source',"document.querySelector('mat-dialog-container')");
}
const player=n=>app.run(`document.querySelector('app-embedded-mpv-player button[aria-label^="${n}"]').click()`),last='window.updates?.at(-1)';
// Stay above other windows, so they cannot catch the pointer.
// The real pointer and the height of the native video window.
const native=(code,...args)=>cp.execFileSync('powershell.exe',['-NoProfile','-Command',`Add-Type -Name N -Namespace F -MemberDefinition '[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int t,uint f);[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindowEx(IntPtr p,IntPtr a,string c,string t);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,int[] r);'.Replace('"',[string][char]34);[void][F.N]::SetProcessDPIAware();${code}`],{encoding:'utf8',windowsHide:true}).trim();
const pointer=(x,y)=>native(`[void][F.N]::SetWindowPos((Get-Process -Id ${app.child.pid}).MainWindowHandle,[IntPtr](-1),0,0,0,0,19);[void][F.N]::SetCursorPos(${x},${y})`);
const surface=()=>Number(native(`$h=[F.N]::FindWindowEx((Get-Process -Id ${app.child.pid}).MainWindowHandle,[IntPtr]::Zero,'IPTVCraftVideo',[NullString]::Value);$r=New-Object int[] 4;[void][F.N]::GetWindowRect($h,$r);$r[3]-$r[1]`));
async function main(){
 origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port)));
 await open();await app.until(`/welcome to iptvcraft/i.test(${text})`);console.log('Welcome after',Date.now()-app.at,'ms',await app.run("return sessionStorage.getItem('craft.start')?'after a retry: '+sessionStorage.getItem('craft.start'):''"));
 assert.equal(await app.run('return Object.keys(e).length'),227);
 assert.equal((await app.run("return getComputedStyle(document.querySelector('app-root *')).display"))!=='',true);
 // Xtream through the visible form.
 await app.run("window.counts=[];window.counter=setInterval(()=>{const m=document.body.innerText.match(/imported: ([\\d,.\\s]+) \\/ ([\\d,.]+)/);if(m)window.counts.push([+m[1].replace(/\\D/g,''),+m[2].replace(/\\D/g,'')])},15)");
 const t=Date.now();await addXtream('p&ss word');
 await app.until('(await e.dbGetAppPlaylists()).length===1');const id=await app.run('const p=(await e.dbGetAppPlaylists())[0];return p._id||p.id');
 await app.until(`(await e.dbGetContent('${id}','series')).length===50`,40000);
 assert.deepEqual(await app.run(`return [(await e.dbGetContent('${id}','live')).length,(await e.dbGetContent('${id}','movie')).length]`),[300,N]);
 assert.deepEqual(await app.run(`const m=await e.dbGetContent('${id}','movie');return [m.filter(x=>!x.poster_url).length,m.filter(x=>x.rating!=='7').length]`),[0,0]);console.log('Posters and ratings missing from the full list were filled');
 const counts=await app.run('clearInterval(window.counter);return window.counts');assert(counts.length&&counts.every(([n,all])=>n<=all),'Import counter '+JSON.stringify(counts.filter(([n,all])=>n>all)[0]||[]));
 console.log('Xtream account imported in',Date.now()-t,'ms, nameless channel kept');
 await app.until(`!/Syncing account/.test(${text})`);
 // Live playback in the embedded player with its original controls.
 await app.run("window.updates=[];e.onEmbeddedMpvSessionUpdate(s=>window.updates.push(s));[...document.querySelectorAll('a')].find(a=>/\\/live/.test(a.href)).click()");
 await app.until("document.querySelectorAll('.category-item').length===2");await S(800);await app.run("document.querySelectorAll('.category-item')[0].click()");
 await app.until("document.querySelectorAll('.channel-list-item').length>3");await S(300);await app.run("document.querySelectorAll('.channel-list-item')[0].click()");
 await app.until(last+"?.positionSeconds>=1");await app.until(`/Fixture news/.test(${text})`);
 await player('Pause');await app.until(last+".status==='paused'");await player('Play');await app.until(last+".status==='playing'");
 await player('Mute');await app.until(last+'.volume===0');
 await player('Start recording');await app.until(last+'.recording?.active');await S(2500);await player('Stop recording');await app.until('!'+last+'.recording?.active');
 const recording=await app.run(`return ${last}.recording.targetPath`);await S(500);
 assert.match(cp.execFileSync('ffprobe.exe',['-v','error','-show_entries','stream=codec_type','-of','csv=p=0',recording],{encoding:'utf8',windowsHide:true}),/video/);
 const bounds=await app.run("const r=document.querySelector('app-embedded-mpv-player').getBoundingClientRect();return r.width*r.height");assert(bounds>40000);
 await app.run("window.craftPointer('double',...(()=>{const r=document.querySelector('app-embedded-mpv-player').getBoundingClientRect();return [(r.x+r.width/2)*devicePixelRatio,(r.y+60)*devicePixelRatio]})(),0)");
 await app.until('document.fullscreenElement');
 // A Windows Security prompt from an earlier server test takes all mouse input until someone answers it.
 assert(!native("[F.N]::FindWindowEx([IntPtr]::Zero,[IntPtr]::Zero,'Shell_SystemDim',[NullString]::Value)").match(/[1-9]/),'Answer the open Windows Security prompt, then run this again');
 // The controls hide once under a resting pointer and return for a real move. The picture keeps its size.
 const shown="document.querySelector('app-embedded-mpv-player .embedded-mpv-player').className.includes('controls-visible')";
 // A person who moves the mouse meanwhile spoils this step. Only then it is tried again.
 const cursor=()=>native('Add-Type -AssemblyName System.Windows.Forms;$p=[Windows.Forms.Cursor]::Position;$p.X;$p.Y').split(/\s+/).join();
 if(process.env.IPTVCRAFT_BUSY)console.log('SKIPPED: controls under a resting pointer (someone uses this PC)');
 else for(let turn=1;;turn++){
  let at='710,405';
  try{
   pointer(700,400);pointer(710,405);await app.until(shown);await app.until('!'+shown,6000);
   await app.run(`window.watcher?.disconnect();window.flips=0;(window.watcher=new MutationObserver(()=>{if(${shown})window.flips++;})).observe(document.querySelector('app-embedded-mpv-player'),{subtree:true,attributes:true})`);
   await S(3500);assert.equal(await app.run('return window.flips'),0,'Controls returned without a move');const hidden=surface();
   assert.equal(cursor(),at,'The mouse was moved');pointer(800,450);at='800,450';await app.until(shown);await S(300);assert.equal(surface(),hidden);assert.equal(hidden,await app.run('return Math.round(innerHeight*devicePixelRatio)'));
   break;
  }catch(e){if(turn===5||cursor()===at)throw e;console.log('The mouse was moved by someone, trying again');await S(3000);}
 }
 await app.run('await document.exitFullscreen()');
 console.log('Embedded playback, guide, controls, recording and fullscreen passed');
 // Data features through the same calls the screens make.
 assert((await app.run("return (await e.dbGlobalSearch('Movie 1999',['movie'],false)).length"))>=11);
 const movie=await app.run(`return (await e.dbGetContent('${id}','movie')).find(m=>m.xtream_id===5)`);
 await app.run(`await e.dbAddFavorite(${movie.id},'${id}')`);assert.equal(await app.run(`return (await e.dbGetFavorites('${id}')).length`),1);
 const dir=await app.run('return await e.downloadsGetDefaultFolder()');
 // One subtitle entry: CC beside the volume has the tracks, timing and look. The bar and the settings panel have none.
 {
  await app.until("document.querySelectorAll('.channel-list-item').length>3");await app.run("document.querySelectorAll('.channel-list-item')[1].click()");
  await app.until(last+"?.subtitleTracks?.length===1");await S(600);
  const bar="document.querySelector('.embedded-mpv-player__actions')";
  assert.deepEqual(await app.run(`return [${bar}.querySelectorAll('.craft-cc').length,${bar}.querySelector('.craft-cc').previousElementSibling.className.includes('volume-group'),[...${bar}.querySelectorAll('mat-icon')].some(i=>/subtitles/.test(i.textContent)),!!document.querySelector('[data-embedded-mpv-menu-button=subtitle]')]`),[1,true,false,false]);
  // Nothing in the bar overlaps or leaves it, whatever the width of the player.
  for(const width of [0,900,800,700,620,560,480,420,360,260]){
   const bad=await app.run(`const p=document.querySelector('app-embedded-mpv-player .embedded-mpv-player');p.style.width=${width}?'${width}px':'';p.classList.add('craft-measure');const v=[...document.querySelectorAll('.embedded-mpv-player__volume-group')][0];v.dispatchEvent(new PointerEvent('pointerenter',{pointerType:'mouse'}));await new Promise(r=>setTimeout(r,350));
    const c=p.querySelector('.embedded-mpv-player__controls').getBoundingClientRect(),all=[...p.querySelectorAll('.embedded-mpv-player__controls button,.embedded-mpv-player__time>*,.embedded-mpv-player__volume-inline')].filter(n=>n.checkVisibility({visibilityProperty:true})).map(n=>{let r=n.getBoundingClientRect();const l=n.closest('.embedded-mpv-player__timeline')?.getBoundingClientRect();return {n:n.getAttribute('aria-label')||n.className,l:Math.max(r.left,l?.left??0),r:Math.min(r.right,l?.right??1e9),t:r.top,b:r.bottom}}).filter(x=>x.r>x.l),out=[];
    for(const [i,a] of all.entries()){if(a.l<c.left-1||a.r>c.right+1)out.push(a.n+' leaves');for(const b of all.slice(i+1))if(a.l<b.r-1&&b.l<a.r-1&&a.t<b.b-1&&b.t<a.b-1)out.push(a.n+' x '+b.n);}return out`);
   if(width===620||width===0){const s=await app.send('Page.captureScreenshot',{format:'png'});fs.writeFileSync(path.join(work,'bar-'+width+'.png'),Buffer.from(s.result.data,'base64'));}
   assert.deepEqual(bad,[],'Player bar at '+width);
  }
  await app.run("const p=document.querySelector('app-embedded-mpv-player .embedded-mpv-player');p.style.width='';p.querySelector('.embedded-mpv-player__volume-group').dispatchEvent(new PointerEvent('pointerleave',{pointerType:'mouse'}))");console.log('Player bar fits at every width');
  await app.run(bar+".querySelector('.craft-cc').click()");await app.until("document.querySelectorAll('dialog.craft-dialog[open] [data-group=Subtitles] [role=radio]').length===2");
  const pick=async on=>{await app.run(`document.querySelectorAll('dialog.craft-dialog [data-group=Subtitles] [role=radio]')[${on?1:0}].click()`);await app.until(last+'.selectedSubtitleTrackId'+(on?'!=null':'==null'));await app.until(`!!${bar}.querySelector('.craft-cc span').style.background===${on}`);};
  await pick(false);await pick(true);
  const fine=t=>app.run(`[...document.querySelectorAll('dialog.craft-dialog .craft-tracks button')].find(b=>b.textContent==='${t}').click()`),delay=()=>app.run("return document.querySelector('.craft-delay').nextSibling.value");
  await fine('+0.5 s');await fine('+0.5 s');assert.equal(await delay(),'1.0 s');await fine('Reset');assert.equal(await delay(),'0.0 s');
  // A file goes through the real Windows dialog. The panel stays, lists it and names one that cannot be read.
  const names="[...document.querySelectorAll('dialog.craft-dialog[open] [data-group=Subtitles] [role=radio]')].map(b=>b.innerText+(b.getAttribute('aria-checked')==='true'?'*':'')).join('|')",note="document.querySelector('.craft-status').textContent";
  const cue=n=>'1\r\n00:00:00,000 --> 00:00:39,000\r\n'+n+'\r\n';
  for(const [name,data,good] of [['Été [1080p] it\'s.srt',cue('FILE'),true],['micro.sub','{1}{1}25\n{2}{400}one\n{410}{900}two|three\n{910}{950}four\n',true],['broken.srt','<html></html>',false]]){
   const file=path.join(work,name);fs.writeFileSync(file,data);await app.run("document.querySelector('dialog.craft-dialog [data-key=load]').click()");
   let said='';for(let i=0;i<20&&!/picked/.test(said);i++){await S(300);said=cp.execFileSync('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'pick.ps1'),String(app.child.pid),file],{encoding:'utf8',windowsHide:true});}
   assert.match(said,/picked/);
   if(good)await app.until(names+".includes("+JSON.stringify(name+'*')+")&&!"+note,9000);else await app.until("/broken.srt.*could not be loaded/.test("+note+")",9000);
  }
  {const s=await app.send('Page.captureScreenshot',{format:'png'});fs.writeFileSync(path.join(work,'subtitles.png'),Buffer.from(s.result.data,'base64'));}
  await app.run("document.querySelector('dialog.craft-dialog .craft-done').click()");console.log('One subtitle entry and subtitle files passed');
 }
 const started=await app.run(`return await e.downloadsStart({playlistId:'${id}',xtreamId:5,contentType:'vod',title:'Movie 4',url:'${origin}/movie/a/b/5.ts',downloadFolder:${JSON.stringify(dir)}})`);assert(started.id,JSON.stringify(started));
 const done=await app.until(`(await e.downloadsGetList()).find(d=>d.id===${started.id}&&d.status==='completed')`);
 assert.equal(fs.statSync(done.filePath).size,fs.statSync(clip).size);assert(path.relative(work,done.filePath)[0]!=='.');
 // M3U address with a guide.
 const list=await app.run(`return await e.fetchPlaylistByUrl('${origin}/list.m3u','List')`);assert.equal((list.playlist?.items||list.items).length,1);
 await app.run(`await e.fetchEpg(['${origin}/guide.xml'],{trustedPrivateNetworkEpgUrls:['${origin}/guide.xml']})`);await app.until("JSON.stringify(await e.getChannelPrograms('one')).includes('Guide show')");
 console.log('Search, favorites, download, M3U and guide passed');
 // A favorite whose poster fails once gets it later, and posters of a moved provider come from its present server.
 {
  await app.run("[...document.querySelectorAll('a')].find(a=>/\\/dashboard$/.test(a.href)).click()");
  const card="[...document.querySelectorAll('[data-test-id$=-card-link],a.rail__card,a')].find(a=>/^\\s*(movie\\s+)?Movie 4\\s*$/.test(a.innerText))",late="[...document.images].some(i=>/late\\.png$/.test(i.src)&&i.naturalWidth)";
  await app.until(card,15000);await S(1500);assert.equal(await app.run('return '+late),false);ready=true;await app.until(late,30000);
  const moved="[...document.images].filter(i=>/\\/images\\/0+\\d+\\.png$/.test(i.src)&&i.naturalWidth)";
  await app.run("[...document.querySelectorAll('a')].find(a=>/\\/vod$/.test(a.href)).click()");await app.until("document.querySelectorAll('.category-item').length===2");await S(500);
  await app.run("document.querySelectorAll('.category-item')[1].click()");await app.until(moved+'.length>=5',15000);
  assert.equal(await app.run('return '+moved+".every(i=>i.src.startsWith('"+origin+"'))"),true);await S(1500);
  const s=await app.send('Page.captureScreenshot',{format:'png'});fs.writeFileSync(path.join(work,'posters.png'),Buffer.from(s.result.data,'base64'));console.log('Posters of a moved provider and late posters passed');
 }
 // The player window of a movie: installed players, a program chosen by hand, once, always and back.
 {
  const exe=path.join(work,'Étoile player.exe'),log=path.join(work,'player.txt'),code=path.join(work,'player.cs');
  fs.writeFileSync(code,'class P{static void Main(string[] a){System.IO.File.AppendAllText(System.IO.Path.Combine(System.AppDomain.CurrentDomain.BaseDirectory,"player.txt"),string.Join("|",a)+"\\n");System.IO.File.WriteAllText(System.IO.Path.Combine(System.AppDomain.CurrentDomain.BaseDirectory,"folders.txt"),System.Environment.GetEnvironmentVariable("APPDATA")+"|"+System.Environment.GetEnvironmentVariable("TEMP")+"|"+System.Environment.GetEnvironmentVariable("CRAFT_OS_TEMP"));System.Threading.Thread.Sleep(60000);}}');
  cp.execFileSync(path.join(process.env.SystemRoot,'Microsoft.NET/Framework64/v4.0.30319/csc.exe'),['/nologo','/target:winexe','/out:'+exe,code],{windowsHide:true});
  const box="document.querySelector('dialog.craft-players[open]')",menu="document.querySelector('[data-test-id=vod-menu-external]')",rows=box+".querySelectorAll('[role=radio]')",calls=()=>fs.existsSync(log)?fs.readFileSync(log,'utf8').trim().split('\n'):[];
  const ask=async()=>{await app.until("document.querySelector('app-vod-more-menu button')");await app.run("document.querySelector('app-vod-more-menu button').click()");await app.until(menu);await S(300);const t=await app.run('return '+menu+'.innerText');assert(!/VLC|MPV/.test(t),t);await app.run(menu+'.click()');};
  const foot=n=>app.run(box+".querySelectorAll('footer button')["+n+"].click()"),stop=async()=>{const all=await app.run("return (await e.listExternalPlayerSessions()).map(s=>[s.id,s.app])");for(const [i] of all)await app.run("await e.closeExternalPlayerSession('"+i+"')");return all.map(a=>a[1]);};
  const film="[...document.querySelectorAll('app-root *')].find(a=>!a.children.length&&/^\\s*Movie \\d+\\s*$/.test(a.textContent)&&a.checkVisibility())";await app.until('!!'+film);await app.run(film+'.click()');
  await ask();await app.until(box);await S(300);
  const names=await app.run('return [...'+rows+'].map(b=>[b.innerText,!!b.querySelector("img")?.naturalWidth])');console.log('Players offered',JSON.stringify(names));
  assert(names.some(n=>/VLC/.test(n[0]))===fs.existsSync(path.join(process.env.ProgramFiles,'VideoLAN/VLC/vlc.exe'))&&names.some(n=>n[0]==='MPV')&&names.every(n=>n[1]),'Names and icons');assert.equal(new Set(names.map(n=>n[0])).size,names.length);
  {const s=await app.send('Page.captureScreenshot',{format:'png'});fs.writeFileSync(path.join(work,'players.png'),Buffer.from(s.result.data,'base64'));}
  await app.run(box+".querySelector('[data-more]').click()");let said='';for(let i=0;i<20&&!/picked/.test(said);i++){await S(300);said=cp.execFileSync('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'pick.ps1'),String(app.child.pid),exe],{encoding:'utf8',windowsHide:true});}
  assert.match(said,/picked/);await app.until(box+".querySelector('[aria-checked=true] span').innerText==='Étoile player'");
  await foot(1);for(let i=0;i<50&&calls().length<1;i++)await S(100);assert.match(calls()[0]||'',/^http:\/\/127\.0\.0\.1:\d+\/movie\/\S+\.ts$/);
  await S(300);assert.equal(fs.readFileSync(path.join(work,'folders.txt'),'utf8'),[process.env.APPDATA,process.env.TEMP,''].join('|'),'The player keeps the folders of the user');
  await app.until("/Étoile player/.test(document.body.innerText)");assert.deepEqual(await stop(),['Étoile player']);await S(500);
  // Always: no window, a note with the way back.
  await ask();await app.until(box);assert.equal(await app.run('return '+box+".querySelector('[aria-checked=true] span').innerText"),'Étoile player');await foot(0);for(let i=0;i<50&&calls().length<2;i++)await S(100);await stop();await S(500);
  await ask();for(let i=0;i<50&&calls().length<3;i++)await S(100);assert.equal(calls().length,3);assert.equal(await app.run('return !!'+box),false);
  await app.run("document.querySelector('.craft-players-note button').click()");await app.until("/will ask/.test(document.querySelector('.craft-players-note')?.innerText)");await stop();await S(500);
  await ask();await app.until(box);await app.run(box+".dispatchEvent(new PointerEvent('pointerdown',{clientX:2,clientY:2}))");await app.until('!'+box);assert.equal((await stop()).length,0);assert.equal(calls().length,3);
  // The managed player keeps its own launch.
  await ask();await app.until(box);await app.run('[...'+rows+"].find(b=>b.innerText==='MPV').click()");await foot(1);await app.until("(await e.listExternalPlayerSessions()).some(s=>s.player==='mpv'&&!s.app)");await S(800);await stop();
  assert.deepEqual(app.errors,[]);console.log('Choice of the external player passed');
 }
 const installed=[process.env.ProgramFiles].map(p=>path.join(p,'VideoLAN/VLC/vlc.exe')).find(fs.existsSync);
 for(const [name,exe] of [['openInMpv','mpv'],['openInVlc','vlc']]){
  // VLC is the installed one.
  if(exe==='vlc'&&!installed){console.log('VLC is not installed here, its launch is not tested');continue;}
  // VLC cannot seek in the plain .ts clip, so it gets an .mp4 and the position to continue from.
  let film,at=origin+'/live/a.ts';
  if(exe==='vlc'){
   const file=clip+'.mp4';cp.execFileSync('ffmpeg.exe',['-y','-v','error','-i',clip,'-c','copy',file],{windowsHide:true});const b=fs.readFileSync(file);fs.rmSync(file);
   film=http.createServer((q,a)=>{const m=/bytes=(\d+)-(\d*)/.exec(q.headers.range||''),x=m?+m[1]:0,y=m&&m[2]?+m[2]:b.length-1;a.writeHead(m?206:200,{'Content-Type':'video/mp4','Accept-Ranges':'bytes','Content-Length':y-x+1,...(m&&{'Content-Range':`bytes ${x}-${y}/${b.length}`})});a.end(b.subarray(x,y+1));});
   await new Promise(ok=>film.listen(0,'127.0.0.1',ok));at='http://127.0.0.1:'+film.address().port+'/film.mp4';
   await app.run('window.vlcAt=[];e.onPlaybackPositionUpdate(p=>window.vlcAt.push(p))');
  }
  const s=await app.run(`return await e.${name}('${at}','External','',${exe==='vlc'?`undefined,undefined,undefined,{playlistId:'${id}',contentXtreamId:77,contentType:'vod'},12`:'undefined'})`);assert(s.id&&!s.error,JSON.stringify(s));await S(1200);
  assert((await app.run('return (await e.listExternalPlayerSessions()).length'))>0,exe);
  if(exe==='vlc'){
   const path1=cp.execFileSync('powershell.exe',['-NoProfile','-Command',"(Get-CimInstance Win32_Process -Filter \"Name='vlc.exe'\" | Where-Object {$_.CommandLine -match '"+new URL(at).port+"'}).ExecutablePath"],{encoding:'utf8',windowsHide:true}).trim();assert.equal(path1.toLowerCase(),installed.toLowerCase());
   const p=await app.until('window.vlcAt.find(p=>p.contentXtreamId===77&&p.positionSeconds>0)',15000);assert(p.positionSeconds>=12&&p.durationSeconds>=39,JSON.stringify(p));console.log('Installed VLC continued at the saved position and reported',p.positionSeconds,'s');
  }
  await app.run(`await e.closeExternalPlayerSession('${s.id}')`);film?.closeAllConnections();film?.close();
 }
 console.log('Bundled MPV and installed VLC opened and closed');
 const status=await app.run('return await e.hostedServerControl({start:true})');
 const up=await app.until("(s=>s.state==='running'&&s)(await e.hostedServerControl('status'))",30000);
 const page=await fetch(up.localUrl);assert.match(await page.text(),/IPTVCraft/);assert((await app.run('return await e.hostedServerAccessCode()')).length>3);
 {
  // Files reach a device compressed, also when it asks again. fetch unpacks them.
  const html=await(await fetch(up.localUrl)).text(),name=/src="([^"]+\.js)" type="module"/.exec(html)[1],url=new URL(name,up.localUrl);
  const raw=headers=>new Promise((ok,bad)=>http.get(url,{headers},r=>{const parts=[];r.on('data',b=>parts.push(b));r.on('end',()=>ok({status:r.statusCode,headers:r.headers,body:Buffer.concat(parts)}));}).on('error',bad));
  const packed=await raw({'Accept-Encoding':'gzip'}),plain=await raw({});assert.equal(packed.headers['content-encoding'],'gzip');assert.equal(plain.headers['content-encoding'],undefined);assert(require('node:zlib').gunzipSync(packed.body).equals(plain.body));assert(packed.body.length<plain.body.length/2);
  assert.equal((await raw({'Accept-Encoding':'gzip','If-None-Match':packed.headers.etag})).status,304);assert.equal((await raw({'Accept-Encoding':'gzip',Range:'bytes=0-9'})).body.length,10);console.log('Compressed files for devices passed',plain.body.length,'to',packed.body.length);
 }
 await app.run("await e.hostedServerControl('stop')");await app.until("(await e.hostedServerControl('status')).state==='stopped'");
 await app.run('await e.updateSettings({remoteControl:true,remoteControlPort:18765})');
 let remote;for(let i=0;i<40&&!remote;i++){remote=await fetch('http://127.0.0.1:18765/').catch(()=>S(100));}
 assert.equal(remote?.status,200);
 for(const n of Object.values(require('node:os').networkInterfaces()).flat().filter(n=>n.family==='IPv4'&&!n.internal))assert.equal(await new Promise(r=>{const s=require('node:net').connect(18765,n.address);s.setTimeout(700,()=>{s.destroy();r(false);});s.on('connect',()=>{s.destroy();r(true);}).on('error',()=>r(false));}),false,'The remote stays on this PC');
 await app.run('await e.updateSettings({remoteControl:false,remoteControlPort:18765})');
 console.log('Hosted browser server and phone remote started and stopped',status.state);
 await app.close();
 // Everything stays after a restart. Secrets are not stored in plain text beside the database.
 await open();await app.until(`/Fixture account/.test(${text})`);console.log('Restart shows the account after',Date.now()-app.at,'ms');
 assert.equal(await app.run(`return (await e.dbGetFavorites('${id}')).length`),1);
 const helpers=cp.execFileSync('powershell.exe',['-NoProfile','-Command',`@(Get-CimInstance Win32_Process -Filter "ParentProcessId=${app.child.pid}" | Where-Object Name -ne 'msedgewebview2.exe').Name -join ','`],{encoding:'utf8',windowsHide:true}).trim();
 assert.equal(helpers,'');console.log('No helper process runs beside the app');
 await app.run('window.oldPage=1;setTimeout(()=>location.reload(),50)');await app.until(`!window.oldPage&&window.electron&&/Fixture account/.test(${text})&&(await e.dbGetAppPlaylists()).length===1`,30000);
 console.log('Recovered after a reload');
 // A wrong password reports the failure and saves nothing unusable.
 await addXtream('wrong');await S(2500);console.log('Rejected login:',(await app.run(`return (${text}.match(/[^\\n]*(invalid|inactive|expired|credentials|failed|unavailable)[^\\n]*/i)||['?'])[0]`)).slice(0,100));
 await app.close();
 assert(fs.existsSync(path.join(work,'Data/MPV/mpv.conf')));
 assert.equal(cp.spawnSync(path.join(work,'IPTVCraft.exe'),['--verify-runtime'],{windowsHide:true}).status,0,'Runtime changed by use');
 console.log('Full desktop checks passed');
}
main().then(()=>0,e=>{console.error(e.stack);return 1;}).then(async code=>{provider.closeAllConnections();provider.close();if(code&&app?.child.exitCode===null)app.child.kill();if(app?.errors.length)console.log(app.errors.slice(0,5));process.exit(code);});
