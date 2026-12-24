'use strict';
// Streams in use across this computer and a device: connection guard, continue on another device, source health.
// The provider allows one stream per account and counts what is open. Headless Edge plays an iPad, which proves nothing about a real one.
// Usage: node checks/streams.cjs [application folder]. Needs ffmpeg.exe, port 4334, Microsoft Edge and an interactive desktop.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
const target=path.resolve(__dirname,'../target'),given=process.argv[2]&&path.resolve(process.argv[2]),work=given||fs.mkdtempSync(path.join(target,'Streams test ')),S=ms=>new Promise(r=>setTimeout(r,ms));
if(!given){
 fs.mkdirSync(path.join(work,'Runtime'));
 for(const [a,b] of [['Player fixtures/Runtime/MPV','MPV'],['Hosted fixtures/Runtime/Hosted','Hosted'],['Hosted fixtures/Runtime/FFmpeg','FFmpeg']])fs.cpSync(path.join(target,a),path.join(work,'Runtime',b),{recursive:true});
 fs.copyFileSync(path.join(target,'Hosted fixtures/Runtime/MPV/libmpv-2.dll'),path.join(work,'Runtime/MPV/libmpv-2.dll'));fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),path.join(work,'IPTVCraft.exe'));
}
assert(!fs.existsSync(path.join(work,'Data')),'Use a fresh copy');console.log(path.basename(work));
const film=path.join(work,'film.mp4'),live=path.join(work,'live.ts'),LONG=600;
cp.execFileSync('ffmpeg.exe',['-v','error','-f','lavfi','-i','testsrc=s=320x180:r=10:d='+LONG,'-f','lavfi','-i','sine=d='+LONG,'-c:v','libx264','-preset','ultrafast','-pix_fmt','yuv420p','-b:v','400k','-minrate','400k','-maxrate','400k','-bufsize','400k','-g','10','-c:a','aac','-movflags','+faststart',film],{windowsHide:true});
cp.execFileSync('ffmpeg.exe',['-v','error','-i',film,'-c','copy',live],{windowsHide:true});
const stamp=()=>new Date().toISOString().slice(0,19).replace('T',' '),day=n=>String(Math.floor(Date.now()/1000+n*86400));
const accounts={fixture:{max:1,end:day(400)},soon:{max:2,end:day(3)},ended:{max:1,end:day(-2),status:'Expired'},slow:{max:1,end:day(90)}},open_=new Map(),refused=[];let peak=0;
const busy=u=>open_.get(u)?.size||0;
const provider=http.createServer(async(q,r)=>{
 r.setHeader('Access-Control-Allow-Origin','*');if(q.method==='OPTIONS'){r.setHeader('Access-Control-Allow-Headers','*');return r.end();}
 const u=new URL(q.url,'http://x'),p=u.searchParams,user=p.get('username'),json=v=>{r.setHeader('Content-Type','application/json');r.end(JSON.stringify(v));};
 if(u.pathname==='/list.m3u')return r.end('#EXTM3U\n#EXTINF:-1 group-title="Group",List one\n'+origin+'/one.ts\n');
 if(u.pathname==='/page.m3u')return r.end('<html>Welcome</html>');
 if(u.pathname==='/player_api.php'){
  if(user==='refused'){r.writeHead(403);return r.end();}if(user==='slow')await S(2500);
  const a=accounts[user],x=p.get('action');if(!a)return json({user_info:{auth:0}});
  if(!x||x==='get_account_info')return json({user_info:{auth:1,status:a.status||'Active',username:user,max_connections:String(a.max),active_cons:String(busy(user)),exp_date:a.end,created_at:'1600000000',allowed_output_formats:['ts']},server_info:{url:'127.0.0.1',port:'80',server_protocol:'http',timezone:'Europe/London',time_now:stamp(),timestamp_now:Math.floor(Date.now()/1000)}});
  if(/_categories$/.test(x))return json([{category_id:'1',category_name:'First',parent_id:0}]);
  if(x==='get_live_streams')return json(Array.from({length:5},(_,i)=>({num:i+1,name:'Channel '+(i+1),stream_type:'live',stream_id:i+101,category_id:'1',added:'1700000000'})));
  if(x==='get_vod_streams')return json(Array.from({length:5},(_,i)=>({num:i+1,name:'Movie '+(i+1),stream_type:'movie',stream_id:i+1,category_id:'1',added:'1700000000',container_extension:'mp4'})));
  if(x==='get_series')return json([{num:1,name:'Series 1',series_id:7,category_id:'1',last_modified:'1700000000'}]);
  if(x==='get_vod_info')return json({info:{name:'Movie '+p.get('vod_id'),duration_secs:LONG,plot:'Plot'},movie_data:{stream_id:+p.get('vod_id'),name:'Movie '+p.get('vod_id'),category_id:'1',container_extension:'mp4'}});
  if(x==='get_series_info')return json({seasons:[{season_number:1,name:'Season 1',episode_count:2,id:1}],info:{name:'Series 1',plot:'Plot',category_id:'1'},episodes:{1:[1,2].map(n=>({id:String(200+n),episode_num:n,title:'Part '+n,container_extension:'mp4',season:1,info:{duration_secs:LONG}}))}});
  return json([]);
 }
 const m=/^\/(live|movie|series)\/(\w+)\/\w+\/(\d+)\.(ts|mp4|m3u8)$/.exec(u.pathname),name=m?.[2]||'list';
 if(!m&&u.pathname!=='/one.ts'||m?.[4]==='m3u8'){r.writeHead(404);return r.end();}
 if(q.method==='HEAD'){r.writeHead(200,{'Content-Type':m?.[4]==='mp4'?'video/mp4':'video/mp2t'});return r.end();}
 const set=open_.get(name)||new Set();open_.set(name,set);
 // A player closes its old connection a moment after it opens a new one.
 for(let i=0;i<10&&set.size>=(accounts[name]?.max||9);i++)await S(100);
 if(r.destroyed)return;if(set.size>=(accounts[name]?.max||9)){refused.push(u.pathname.replace(/\/\w+\/\w+\//,'/'));r.writeHead(403);return r.end();}
 set.add(r);peak=Math.max(peak,set.size);r.once('close',()=>set.delete(r));
 const file=m?.[4]==='mp4'?film:live,size=fs.statSync(file).size,range=/bytes=(\d+)-(\d*)/.exec(q.headers.range||''),from=range?+range[1]:0,to=range&&range[2]?+range[2]:size-1,fd=fs.openSync(file,'r');
 r.writeHead(range?206:200,{'Content-Type':file===film?'video/mp4':'video/mp2t','Accept-Ranges':'bytes','Content-Length':to-from+1,...(range&&{'Content-Range':'bytes '+from+'-'+to+'/'+size})});
 // Eight times real time after the first part, so a stream stays open like a real one.
 let at=from;const piece=Math.ceil(size/LONG);try{while(at<=to&&!r.destroyed){const b=Buffer.alloc(Math.min(piece,to-at+1));fs.readSync(fd,b,0,b.length,at);at+=b.length;if(!r.write(b))await new Promise(z=>{const f=()=>{r.off('drain',f);r.off('close',f);z();};r.on('drain',f);r.on('close',f);});if(at-from>piece*15)await S(125);}r.end();}finally{fs.closeSync(fd);}
});
let origin,app,device,code;
const free=()=>new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
async function attach(port,match,child){
 let page;for(let i=0;i<400&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&match(p.url));}catch{}if(!page)await S(50);}
 assert(page,'No page');const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});
 let id=0;const wait=new Map(),errors=[];
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});await send('Runtime.enable');await send('Page.enable');
 const run=async code=>{const {result:r}=await Promise.race([S(20000).then(()=>{throw Error('No answer from the page')}),send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron,$=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)];${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true})]);if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||'page');return r.result.value;};
 const shot=async name=>{const r=await send('Page.captureScreenshot',{format:'png'});if(r.result?.data)fs.writeFileSync(path.join(work,name+'.png'),Buffer.from(r.result.data,'base64'));};
 const until=async(what,ms=25000)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end){await shot('failed').catch(()=>{});throw Error('Timed out: '+what+'\n'+(await run('return location.href+"\\n"+document.body.innerText').catch(()=>'')).slice(-2600)+errors.slice(0,3));}await S(80);}};
 return {child,port,send,run,until,errors,shot};
}
async function open(){
 const port=await free(),child=cp.spawn(path.join(work,'IPTVCraft.exe'),[],{cwd:work,stdio:process.env.IPTVCRAFT_BACKEND_LOG?'inherit':'ignore',env:{...process.env,IPTVCRAFT_LOCAL_ONLY:'1',IPTVCRAFT_PROXY_ALLOW_PRIVATE_NETWORKS:'true',WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
 app=await attach(port,u=>u.includes('tauri.localhost'),child);await app.until("typeof e?.dbAddFavorite==='function'&&document.querySelector('[data-test-id=header-add-source]')");return app;
}
async function close(){const done=new Promise(r=>app.child.on('exit',r));await app.run('e.closeWindow()').catch(()=>{});assert.equal(await Promise.race([done,S(15000)]),0,'Clean exit');assert.deepEqual(app.errors,[]);}
const edge=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].map(p=>path.join(p,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
async function browser(name){
 const port=await free(),child=cp.spawn(edge,['--headless=new','--no-first-run','--window-size=1180,820','--autoplay-policy=no-user-gesture-required','--user-data-dir='+path.join(work,name),'--remote-debugging-port='+port,'about:blank'],{stdio:'ignore'}),d=await attach(port,()=>true,child);
 await d.send('Emulation.setUserAgentOverride',{userAgent:'Mozilla/5.0 (iPad; CPU OS 26_1 like Mac OS X) AppleWebKit/605.1.15',platform:'iPad'});await d.send('Emulation.setDeviceMetricsOverride',{width:1180,height:820,deviceScaleFactor:1,mobile:true});
 await d.send('Page.navigate',{url:'http://127.0.0.1:4334/'});return d;
}
const stop=async d=>{const done=new Promise(r=>d.child.on('exit',r));await Promise.race([d.send('Browser.close'),S(3000)]);await Promise.race([done,S(5000)]);if(d.child.exitCode===null)d.child.kill();};

const eventually=async(name,f,ms=40000)=>{const end=Date.now()+ms;let v,err;for(;;){try{v=await f();if(v)return v;}catch(e){err=e;}if(Date.now()>end)throw Error('Never: '+name+' '+(err?.message||''));await S(150);}};
async function serve(){await app.run('await e.hostedServerControl({start:true})');await app.until("(await e.hostedServerControl('status')).state==='running'",40000);code=await app.run('return await e.hostedServerAccessCode()');}
async function sign(d){
 await d.until("$('a[href=\"/workspace/settings/server\"]')");await d.run("$('a[href=\"/workspace/settings/server\"]').click()");await d.until("$('[data-test-id=source-server-token]')");await S(300);
 await d.run(`const i=$('[data-test-id=source-server-token]');i.value=${JSON.stringify(code)};i.dispatchEvent(new Event('input',{bubbles:true}))`);
 await d.until("$('[data-test-id=source-server-connect]').disabled===false");await d.run("$('[data-test-id=source-server-connect]').click()").catch(()=>{});await S(1500);
 await d.until("$('a[href=\"/workspace/sources\"]')");await d.run("$('a[href=\"/workspace/sources\"]').click()");
}
const dialogText="$('.craft-dialog[open]')?.innerText||''",click=(d,label)=>d.run(`const b=[...$$('.craft-dialog[open] button,.craft-held button,.craft-toast button')].find(b=>b.innerText.includes(${JSON.stringify(label)}));if(!b)throw Error('No button ${label}: '+(${dialogText}));b.click()`);
const pcTime="(()=>{const u=window.updates?.at(-1);return u?.status==='playing'?u.positionSeconds:0})()",padTime="($('video')&&!$('video').paused&&$('video').readyState>2?$('video').currentTime:0)";
const held="$('.craft-held p')?.innerText||''";
async function add(title,user,origin_=origin){return app.run(`const id=crypto.randomUUID();await e.dbUpsertAppPlaylist({_id:id,title:${JSON.stringify(title)},count:0,importDate:new Date().toISOString(),lastUsage:new Date().toISOString(),autoRefresh:false,favorites:[],recentlyViewed:[],serverUrl:${JSON.stringify(origin_)},username:${JSON.stringify(user)},password:'secretword'});return id`);}
const go=(d,url)=>d.run(`await craftRouter.navigateByUrl(${JSON.stringify(url)})`);
async function main(){
 origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port)));
 await open();await app.run("window.updates=[];e.onEmbeddedMpvSessionUpdate(s=>{updates.push(s);if(updates.length>50)updates.shift()})");
 const press=(t,s='document')=>app.run(`const b=[...${s}.querySelectorAll('button,a')].filter(b=>b.offsetParent&&b.innerText.includes(${JSON.stringify(t)})).at(-1);if(!b)throw Error('No button');b.click()`);
 await app.run("$('[data-test-id=header-add-source]').click()");await app.until("$('mat-dialog-container')");await S(300);
 if(!await app.run("return !!$('mat-dialog-container [formcontrolname=serverUrl]')"))await press('Xtream credentials');await app.until("$('mat-dialog-container [formcontrolname=serverUrl]')");
 for(const [k,v] of Object.entries({title:'Fixture account',serverUrl:origin,username:'fixture',password:'fixture'}))await app.run(`const i=$('mat-dialog-container [formcontrolname=${k}]');i.value=${JSON.stringify(v)};i.dispatchEvent(new Event('input',{bubbles:true}))`);
 await S(100);await press('Add source',"document.querySelector('mat-dialog-container')");
 const id=await app.until("(await e.dbGetAppPlaylists()).find(p=>p.title==='Fixture account')?._id");await app.until(`(await e.dbGetContent('${id}','series')).length`,40000);
 const dead=await free();
 await add('Slow provider','slow');await add('Old account','ended');await add('Refusing provider','refused');await add('Wrong login','nobody');await add('Dead provider','x','http://127.0.0.1:'+dead);await add('Ends soon','soon');
 await app.run(`for(const [n,f] of [['Small list','list'],['Not a list','page']])await e.dbUpsertAppPlaylist({_id:crypto.randomUUID(),title:n,count:1,url:'${origin}/'+f+'.m3u',importDate:new Date().toISOString(),lastUsage:new Date().toISOString(),autoRefresh:false,favorites:[],recentlyViewed:[],playlist:{items:[]}})`);
 // Source health.
 const report=async(d,name)=>{
  await d.run("$('a[href=\"/workspace/sources\"]').click()");await d.until("$('.craft-health-open')");await S(300);await d.shot(name+'-sources');await d.run("$('.craft-health-open').click()");
  await d.until("$$('.craft-health article').length===9&&$$('.craft-health article').every(a=>a.dataset.state&&a.dataset.state!=='busy')&&!$('.craft-dialog .craft-main').disabled",40000);await d.shot(name+'-health');
  const rows=await d.run("return Object.fromEntries($$('.craft-health article').map(a=>[a.querySelector('strong').innerText,[a.dataset.state,a.querySelector('.craft-pill').innerText,a.querySelector('.craft-health-text').innerText]]))");
  await d.run("$('.craft-dialog[open] header button').click()");return rows;
 };
 if(!process.env.STREAMS_QUICK){const h=await report(app,'pc');
 assert.deepEqual(Object.fromEntries(Object.entries(h).map(([k,v])=>[k,v[0]])),{'Fixture account':'ok','Slow provider':'ok','Old account':'expired','Refusing provider':'auth','Wrong login':'auth','Dead provider':'network','Ends soon':'ok','Small list':'ok','Not a list':'invalid'});
 assert.equal(h['Ends soon'][1],'Expires in 3 days');assert.match(h['Slow provider'][2],/answered in 2\.\d s/);assert.match(h['Fixture account'][2],/11 items.*0 of 1 stream in use/s);
 const kept=fs.readdirSync(path.join(work,'Data'),{recursive:true}).filter(f=>/\.json$/.test(f)&&!/WebView2/.test(f)).map(f=>fs.readFileSync(path.join(work,'Data',f),'utf8')).filter(t=>t.includes('IPTVCRAFT_HEALTH'));
 assert.equal(kept.length,1);assert(!/127\.0\.0\.1|secretword|"fixture"/.test(JSON.stringify(JSON.parse(kept[0]).IPTVCRAFT_HEALTH)),'No address or login in the saved report');
 console.log('Source health on this computer passed');}
 await serve();device=await browser('Device');await sign(device);await device.until("$$('app-source-row').length>=9||/Fixture account/.test(document.body.innerText)",40000);
 if(!process.env.STREAMS_QUICK){const h2=await report(device,'pad');assert.equal(h2['Dead provider'][0],'network');console.log('Source health on a device passed');}
 await device.run("$$('app-source-row').find(r=>/Fixture account/.test(r.innerText))?.querySelector('button,a,[role=button]')?.click()");await device.until("location.pathname.includes('/workspace/xtreams/')",30000);const xt=await device.run("return location.pathname.split('/')[3]");
 // The device watches a film, then this computer wants a channel.
 const button="$$('button').find(b=>b.checkVisibility()&&!b.disabled&&/^(play_arrow\\s*)?(Play|Resume)\\b/.test(b.innerText.trim()))";
 const play=async(d,pid,url)=>{await go(d,`/workspace/xtreams/${pid}/${url}`);await d.until(button,30000);await S(400);await d.run(button+'.click()');};
 await play(device,xt,'vod/1/1');await device.until(padTime+'>1',30000);await S(500);await device.shot('pad-player');
 assert.deepEqual((await app.run("return craftCall('craft:streams','uses',{})")).map(u=>[u.name,u.title,u.kind]),[['iPad','Movie 1','watching']]);
 await play(app,id,'vod/1/2');await app.until("/iPad is watching “Movie 1”/.test("+dialogText+")",15000);await app.shot('pc-question');
 assert.equal(busy('fixture'),1);await click(app,'Take over here');await app.until(pcTime+'>0.5',30000);
 assert.match(await device.until(held),/Playback continues on the PC/);await device.shot('pad-held');assert.equal(await device.run("return $$('video').length"),0);assert.deepEqual([refused,peak],[[],1]);
 console.log('This computer takes over from a device');
 await click(device,'Play here');await device.until("/The PC is watching “Movie 2”/.test("+dialogText+")",15000);await click(device,'Take over here');await device.until(padTime+'>0.5',30000);await app.until(held);await app.shot('pc-held');assert.deepEqual([refused,peak],[[],1]);
 console.log('A device takes over from this computer');
 // Continue: from here to the device and back, each time with one tap there.
 const move=async(from,to,name,title)=>{
  await from.until("$$('button.craft-tool').some(b=>/Continue on/.test(b.title))",10000);await from.run("$$('button.craft-tool').find(b=>/Continue on/.test(b.title)).click()");await from.until("$$('.craft-dialog[open] [data-target]').length");await S(200);await from.shot('continue-'+name);
  await from.run("$('.craft-dialog[open] [data-target]').click()");await from.until("/Tap “Play here”/.test("+dialogText+")");await click(from,'Done');
  const text=await to.until("$('.craft-offer')?.innerText||''",10000);assert(text.includes('Continue “')&&text.includes(title),text);await to.shot('offer-'+name);
  const at=await from.run('return '+(from===app?pcTime:padTime));await to.run("$('.craft-offer button').click()");const began=Date.now();
  await to.until((to===app?pcTime:padTime)+'>0',30000);const now=await to.run('return '+(to===app?pcTime:padTime));await from.until(held);
  await to.shot('continued-'+name);assert.deepEqual([refused,peak],[[],1]);return {at,now,took:Date.now()-began};
 };
 const near=(m,what)=>{console.log(what,'left at',m.at.toFixed(1),'continued at',m.now.toFixed(1),'after',(m.took/1000).toFixed(1)+' s');assert(m.now>=m.at-2&&m.now<=m.at+2+m.took/1000,what);};
 await device.run("$('video').currentTime=200");await S(2500);near(await move(device,app,'pc','Movie 1'),'Film to this computer');
 near(await move(app,device,'pad','Movie 1'),'Film to the device');
 // Several rounds with the same film open on both sides. Each side jumps somewhere else, forward and back.
 const jump=async(d,to)=>{if(d===app)await app.run('await e.seekEmbeddedMpv(updates.at(-1).id,'+to+')');else await device.run("$('video').currentTime="+to);await d.until('Math.abs('+(d===app?pcTime:padTime)+'-'+to+')<5',15000);};
 for(const [from,to,at] of [[device,app,350],[app,device,90],[device,app,420],[app,device,150]]){await jump(from,at);near(await move(from,to,'round','Movie 1'),'Round from '+at);}
 // The button on the stopped player goes on at the place of the other device too.
 const here=async(from,to,at,offer)=>{
  await jump(from,at);
  if(offer){
   await from.until("$$('button.craft-tool').some(b=>/Continue on/.test(b.title))",10000);await from.run("$$('button.craft-tool').find(b=>/Continue on/.test(b.title)).click()");await from.until("$$('.craft-dialog[open] [data-target]').length");await from.run("$('.craft-dialog[open] [data-target]').click()");await from.until("/Tap “Play here”/.test("+dialogText+")");await click(from,'Done');await to.until("$('.craft-offer')",10000);
  }const left=await from.run('return '+(from===app?pcTime:padTime));await to.run("$('.craft-held button').click()");await to.until(dialogText);await click(to,'Take over here');const t=Date.now();
  await to.until((to===app?pcTime:padTime)+'>0',30000);await S(300);near({at:left,now:await to.run('return '+(to===app?pcTime:padTime)),took:Date.now()-t+300},'Stopped player from '+at+(offer?' beside the offer':''));await from.until(held);
  if(offer)await to.until("!$('.craft-offer')",5000);
 };
 await here(device,app,500);await here(app,device,210);await here(device,app,330,true);await here(app,device,60,true);
 await go(device,'/workspace/dashboard');await go(app,'/workspace/dashboard');await eventually('the end',()=>!busy('fixture'),8000);
 // An episode.
 await go(app,`/workspace/xtreams/${id}/series/1/7`);const part="$('[data-episode-id=\"202\"] button')";await app.until(part,30000);await S(500);await app.run(part+'.click()');await app.until(pcTime+'>1',30000);
 await app.run("await e.seekEmbeddedMpv(updates.at(-1).id,120)");await S(1500);near(await move(app,device,'episode','S01E02'),'Episode to the device');
 // A channel goes over without a position.
 await go(app,'/workspace/dashboard');await go(device,'/workspace/dashboard');await eventually('the end',()=>!busy('fixture'),8000);
 await go(app,`/workspace/xtreams/${id}/live`);const channel=n=>"$$('app-root *').filter(x=>x.checkVisibility()&&/Channel "+n+"/.test(x.innerText||'')&&x.innerText.length<60).at(-1)";
 await app.until(channel(2)+"||$$('app-root *').filter(n=>n.checkVisibility()&&/^First/.test(n.innerText?.trim()||'')).at(-1)?.click()",30000);await S(400);await app.run(channel(2)+'.click()');await app.until(pcTime+'>1',30000);
 const m=await move(app,device,'live','Channel 2');console.log('Channel to the device after',(m.took/1000).toFixed(1)+' s');
 // The network of the device goes away: its place is free again after the lease ends, without a question.
 const child=device.child,gone=new Promise(r=>child.on('exit',r));child.kill();await gone;device=null;await eventually('its stream',()=>!busy('fixture'),8000);
 // Picture and sound of the PC player (checks/tune.cjs measures what they do).
 await go(app,'/workspace/dashboard');await eventually('the lease ends',async()=>!(await app.run("return await craftCall('craft:streams','uses',{})")).length,45000);
 await play(app,id,'vod/1/4');await app.until(pcTime+'>1',30000);const tool="$$('button.craft-tool').find(b=>b.title==='Picture and sound')",tuneOf="JSON.parse(localStorage.getItem('iptvcraft.picture.v1')||'null')";
 assert.equal(await app.run('return '+tuneOf),null);await app.until(tool);await app.run(tool+'.click()');await app.until("$('[data-tune=speech]')");
 assert.equal(await app.run("return $$('[data-embedded-mpv-menu-button=fit]').length"),0);for(const v of ['stretch','crop','original']){await app.run("$('[data-tune=size-"+v+"]').click()");await S(300);assert.equal(await app.run("return $$('[data-tune^=size-][aria-checked=true]').map(b=>b.dataset.tune).join()"),'size-'+v);}
 await app.run("for(const k of ['speech','night','sharp','deinterlace-auto'])$('[data-tune='+k+']').click();const r=$('.craft-dialog[open] input[type=range]');r.value=.25;r.dispatchEvent(new Event('input',{bubbles:true}))");await S(1200);await app.shot('picture-sound');
 assert.deepEqual(await app.run('return '+tuneOf),{delay:.25,speech:true,night:true,deinterlace:'auto',sharp:true});assert(await app.run('return '+tool+".classList.contains('craft-on')"));
 assert.equal(await app.run("return updates.at(-1).rejectedOptionKeys?.join()||''"),'','The player accepts every option');const from=await app.run('return '+pcTime);await app.until(pcTime+'>'+(from+1),8000);
 await app.run("$('[data-tune=reset]').click()");await S(1200);assert.equal(await app.run("return "+tuneOf+".speech||(updates.at(-1).rejectedOptionKeys?.join()||'')||"+tool+".classList.contains('craft-on')"),false);await app.run("$('.craft-dialog[open] header button').click()");console.log('Picture and sound options reach the player');
 // Asleep: the offer waits until the device opens the app again.
 await go(app,'/workspace/dashboard');await eventually('the lease ends',async()=>!(await app.run("return await craftCall('craft:streams','uses',{})")).length,45000);
 await play(app,id,'vod/1/3');await app.until(pcTime+'>1',30000);await app.run('await e.seekEmbeddedMpv(updates.at(-1).id,60)');await S(1200);
 await app.until("$$('button.craft-tool').some(b=>/Continue on/.test(b.title))",10000);await app.run("$$('button.craft-tool').find(b=>/Continue on/.test(b.title)).click()");await app.until("$('.craft-dialog[open] [data-target]')");
 await S(200);await app.run("$('.craft-dialog[open] [data-target]').click()");await app.until("/is asleep/.test("+dialogText+")");await app.shot('asleep');await click(app,'Done');
 device=await browser('Device');await sign(device);assert.match(await device.until("$('.craft-offer')?.innerText||''",30000),/Movie 3.* from the PC/s);await device.run("$('.craft-offer button').click()");
 await device.until(padTime+'>59',30000);assert.match(await app.until(held),/Playback continues on iPad/);assert.deepEqual([refused,peak],[[],1]);console.log('A sleeping device gets the offer when it opens');
 // A normal closing frees the place at once.
 await stop(device);device=null;await eventually('its place',async()=>!(await app.run("return await craftCall('craft:streams','uses',{})")).length,5000);
 // Recording, external player and download of this computer.
 await go(app,'/workspace/dashboard');const url=(kind,n,x)=>origin+'/'+kind+'/fixture/fixture/'+n+'.'+x;
 const session=await app.run("const b={x:0,y:0,width:300,height:200},s=await e.createEmbeddedMpvSession(b,'x');await e.loadEmbeddedMpvPlayback(s.id,{streamUrl:'"+url('live',102,'ts')+"',title:'Channel 2',isLive:true});return s.id");await app.until(pcTime+'>1',20000);
 await app.run(`await e.startEmbeddedMpvRecording('${session}',{directory:${JSON.stringify(work)},title:'Channel 2'})`);await app.until("updates.at(-1).recording.active",10000);
 const second=app.run("document.body.click();return await e.openInMpv('"+url('movie',1,'mp4')+"','Movie 1').then(()=>'started',x=>String(x))");await app.until("/This PC is recording “Channel 2”/.test("+dialogText+")",10000);await app.shot('recording-question');
 await click(app,'Cancel');assert.match(await second,/one stream at a time/);await S(300);assert.equal(await app.run("return updates.at(-1).recording.active&&(await craftCall('craft:streams','uses',{})).length"),1,'The recording goes on');
 const third=app.run("document.body.click();return await e.openInMpv('"+url('movie',1,'mp4')+"','Movie 1').then(()=>'started',x=>String(x))");await app.until("/is recording/.test("+dialogText+")",10000);await click(app,'Stop the recording');assert.equal(await third,'started');
 await eventually('the external player',async()=>(await app.run("return await craftCall('craft:streams','uses',{})")).map(u=>u.kind).join()==='external',10000);assert.deepEqual([refused,peak],[[],1]);
 await app.run("for(const s of await e.listExternalPlayerSessions())await e.closeExternalPlayerSession(s.id)");await eventually('nothing',()=>!busy('fixture'),8000);
 // A download holds the stream too. It pauses only after a yes.
 const load=n=>app.run("document.body.click();return await e.downloadsStart({playlistId:'"+id+"',xtreamId:"+n+",contentType:'vod',title:'Movie "+n+"',url:'"+url('movie',n,'mp4')+"',downloadFolder:await e.downloadsGetDefaultFolder()}).then(r=>JSON.stringify(r),x=>String(x))"),state=async()=>(await app.run("return await e.downloadsGetList()")).map(d=>d.status).join();
 console.log('Download',await load(5));await eventually('downloading',async()=>await state()==='downloading',10000);
 const fourth=app.run("document.body.click();return await e.openInMpv('"+url('movie',1,'mp4')+"','Movie 1').then(()=>'started',x=>String(x))");await app.until("/This PC is downloading “Movie 5”/.test("+dialogText+")",10000);await click(app,'Pause the download');assert.equal(await fourth,'started');
 await eventually('the pause',async()=>await state()==='paused',10000);await eventually('the external player',()=>busy('fixture')===1,10000);assert.deepEqual([refused,peak],[[],1]);await app.run('await e.downloadsCancel((await e.downloadsGetList())[0].id)');console.log('A download is asked about first');
 await app.run(`await e.disposeEmbeddedMpvSession('${session}');for(const s of await e.listExternalPlayerSessions())await e.closeExternalPlayerSession(s.id)`);await eventually('nothing',()=>!busy('fixture'),8000);
 console.log('Recording and external player are asked about first');
 assert.deepEqual(app.errors,[]);console.log('Stream checks passed');
}
main().then(()=>0,e=>{console.error(e.stack);console.error('refused',refused,'peak',peak);return 1;}).then(async c=>{if(device)await stop(device);if(app&&app.child?.exitCode!==0){await app.run('e.closeWindow()').catch(()=>{});await S(4000);if(app.child?.exitCode===null)app.child.kill();}provider.closeAllConnections();provider.close();process.exit(c);});
