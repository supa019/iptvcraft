'use strict';
// Automatic sharing: this computer runs the server, a separate browser profile is the connecting device.
// Usage: node checks/share.cjs [application folder]. Needs port 4334, Microsoft Edge and an interactive desktop.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
const target=path.resolve(__dirname,'../target'),given=process.argv[2]&&path.resolve(process.argv[2]),work=given||fs.mkdtempSync(path.join(target,'Share test ')),S=ms=>new Promise(r=>setTimeout(r,ms));
if(!given){
 fs.mkdirSync(path.join(work,'Runtime'));
 for(const [a,b] of [['Hosted fixtures/Runtime/Hosted','Hosted'],['Hosted fixtures/Runtime/FFmpeg','FFmpeg']])fs.cpSync(path.join(target,a),path.join(work,'Runtime',b),{recursive:true});
 fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),path.join(work,'IPTVCraft.exe'));
}
assert(!fs.existsSync(path.join(work,'Data')),'Use a fresh copy');console.log(path.basename(work));
const stamp=()=>new Date().toISOString().slice(0,19).replace('T',' ');
// Lists keep naming an image server that is gone. The provider itself has those files, except for movie 4.
const hash=n=>String(n).padStart(32,'0'),old='http://old-server.invalid:8080/images/',pixel=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==','base64');
const provider=http.createServer((q,r)=>{
 const u=new URL(q.url,'http://x'),a=u.searchParams.get('action'),json=v=>{r.setHeader('Content-Type','application/json');r.end(JSON.stringify(v));};
 if(u.pathname==='/list.m3u')return r.end(`#EXTM3U\n#EXTINF:-1 group-title="Group",List one\n${origin}/one.ts\n#EXTINF:-1 group-title="Group",List two\n${origin}/two.ts\n`);
 if(/^\/images\/0+\d+\.png$/.test(u.pathname)&&!u.pathname.endsWith('/'+hash(4)+'.png')){r.setHeader('Content-Type','image/png');return r.end(pixel);}
 if(u.pathname!=='/player_api.php'){r.writeHead(404);return r.end();}
 if(!a||a==='get_account_info')return json({user_info:{auth:1,status:'Active',username:'fixture',max_connections:'1',active_cons:'0',exp_date:'1999999999',created_at:'1600000000',allowed_output_formats:['ts']},server_info:{url:'127.0.0.1',port:'80',server_protocol:'http',timezone:'Europe/London',time_now:stamp(),timestamp_now:Math.floor(Date.now()/1000)}});
 if(/_categories$/.test(a))return json([{category_id:'1',category_name:'First',parent_id:0}]);
 if(a==='get_live_streams')return json(Array.from({length:20},(_,i)=>({num:i+1,name:'Channel '+i,stream_type:'live',stream_id:i+1,category_id:'1',added:'1700000000'})));
 if(a==='get_vod_streams')return json(Array.from({length:20},(_,i)=>({num:i+1,name:'Movie '+i,stream_type:'movie',stream_id:i+1,stream_icon:i>=2&&!u.searchParams.get('category_id')?null:old+hash(i+1)+'.png',category_id:'1',added:'1700000000',container_extension:'ts'})));
 if(a==='get_series')return json(Array.from({length:5},(_,i)=>({num:i+1,name:'Series '+i,series_id:i+1,category_id:'1',last_modified:'1700000000'})));
 return json([]);
});
let origin,app,device;
const free=()=>new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
async function attach(port,match,child){
 let page;for(let i=0;i<400&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&match(p.url));}catch{}if(!page)await S(50);}
 assert(page,'No page');const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});
 let id=0;const wait=new Map(),errors=[];
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});await send('Runtime.enable');await send('Page.enable');
 const run=async code=>{const {result:r}=await Promise.race([S(20000).then(()=>{throw Error('No answer from the page')}),send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron,$=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)];${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true})]);if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||'page');return r.result.value;};
 const shot=async name=>{const r=await send('Page.captureScreenshot',{format:'png'});if(r.result?.data)fs.writeFileSync(path.join(work,name+'.png'),Buffer.from(r.result.data,'base64'));};
 const until=async(what,ms=25000)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end){await shot('failed').catch(()=>{});throw Error('Timed out: '+what+'\n'+(await run('return location.href+"\\n"+document.body.innerText').catch(()=>'')).slice(0,900)+errors.slice(0,3));}await S(80);}};
 return {child,port,send,run,until,errors,shot};
}
async function open(){
 const port=await free(),child=cp.spawn(path.join(work,'IPTVCraft.exe'),[],{cwd:work,stdio:process.env.IPTVCRAFT_BACKEND_LOG?'inherit':'ignore',env:{...process.env,IPTVCRAFT_PROXY_ALLOW_PRIVATE_NETWORKS:'true',IPTVNATOR_PROXY_ALLOW_PRIVATE_NETWORKS:'true',WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
 app=await attach(port,u=>u.includes('tauri.localhost'),child);await app.until("typeof e?.dbAddFavorite==='function'&&document.querySelector('[data-test-id=header-add-source]')");return app;
}
async function close(){const done=new Promise(r=>app.child.on('exit',r));await app.run('e.closeWindow()').catch(()=>{});assert.equal(await Promise.race([done,S(15000)]),0,'Clean exit');assert.deepEqual(app.errors,[]);}
const edge=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].map(p=>path.join(p,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
async function browser(name){
 const port=await free(),child=cp.spawn(edge,['--headless=new','--no-first-run','--window-size=1280,800','--user-data-dir='+path.join(work,name),'--remote-debugging-port='+port,'http://127.0.0.1:4334/'],{stdio:'ignore'});
 return attach(port,u=>u.startsWith('http://127.0.0.1:4334'),child);
}
const stop=async d=>{const done=new Promise(r=>d.child.on('exit',r));await Promise.race([d.send('Browser.close'),S(3000)]);await Promise.race([done,S(5000)]);if(d.child.exitCode===null)d.child.kill();};
let code,instance;
const api=async(route,method='GET',body,headers={})=>{const r=await fetch('http://127.0.0.1:4334/api/v1'+route,{method,headers:{Authorization:'Bearer '+code,'X-IPTVCraft-Instance-Id':instance??'',...(body&&{'Content-Type':'application/json'}),...headers},body:body&&JSON.stringify(body)});return {status:r.status,etag:r.headers.get('etag'),body:await r.json().catch(()=>null)};};
const sources=async()=>(await api('/sources')).body.entries.map(e=>e.source),favorites=async id=>(await api(`/favorites/sources/${id}/items`)).body.entries,views=async id=>(await api('/history/sources/'+id)).body.state.items,positions=async id=>(await api(`/activity/sources/${id}/items`)).body.entries;
const eventually=async(name,f,ms=40000)=>{const end=Date.now()+ms;let v,err;for(;;){try{v=await f();if(v)return v;}catch(e){err=e;}if(Date.now()>end)throw Error('Never: '+name+' '+(err?.message||''));await S(250);}};
const on=list=>list.filter(e=>e.state.member).map(e=>e.address.content.id??e.address.content.urlHash).sort();
async function serve(){await app.run('await e.hostedServerControl({start:true})');await app.until("(await e.hostedServerControl('status')).state==='running'",40000);code=await app.run('return await e.hostedServerAccessCode()');instance=(await (await fetch('http://127.0.0.1:4334/api/v1/instance')).json()).instanceId;}
async function main(){
 origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port)));
 await open();
 // The library of this computer through the visible form and the page's own functions.
 const press=(t,s='document')=>app.run(`const b=[...${s}.querySelectorAll('button,a')].filter(b=>b.offsetParent&&b.innerText.includes(${JSON.stringify(t)})).at(-1);if(!b)throw Error('No button');b.click()`);
 await app.run("$('[data-test-id=header-add-source]').click()");await app.until("$('mat-dialog-container')");await S(300);
 if(!await app.run("return !!$('mat-dialog-container [formcontrolname=serverUrl]')"))await press('Xtream credentials');await app.until("$('mat-dialog-container [formcontrolname=serverUrl]')");
 for(const [k,v] of Object.entries({title:'Fixture account',serverUrl:origin,username:'fixture',password:'fixture'}))await app.run(`const i=$('mat-dialog-container [formcontrolname=${k}]');i.value=${JSON.stringify(v)};i.dispatchEvent(new Event('input',{bubbles:true}))`);
 await S(100);await press('Add source',"document.querySelector('mat-dialog-container')");
 const id=await app.until("(await e.dbGetAppPlaylists()).find(p=>p.title==='Fixture account')?._id");
 const item=async(type,n)=>app.until(`(await e.dbGetContent('${id}','${type}')).find(c=>c.xtream_id===${n})?.id`,40000);
 const movies=[await item('movie',1),await item('movie',2),await item('movie',3)];
 const m3u=await app.run(`const p=await e.fetchPlaylistByUrl('${origin}/list.m3u','List');p.recentlyViewed=[];p.favorites=['${origin}/one.ts'];await e.dbUpsertAppPlaylist(p);return p._id`);
 await app.run(`await e.dbAddFavorite(${movies[0]},'${id}');await e.dbAddFavorite(${movies[1]},'${id}');await e.dbAddRecentItem(${movies[0]},'${id}');await e.dbSavePlaybackPosition('${id}',{contentXtreamId:1,contentType:'vod',positionSeconds:300,durationSeconds:3000})`);
 const local=()=>app.run(`return JSON.stringify([await e.dbGetAppPlaylists(),await e.dbGetFavorites('${id}'),await e.dbGetAllPlaybackPositions('${id}')])`);
 const before=await local();
 await serve();
 let list=await eventually('both sources',async()=>{const s=await sources();return s.length===2&&s;});
 const xt=list.find(s=>s.kind==='xtream').id,pl=list.find(s=>s.kind!=='xtream').id;
 await eventually('all data',async()=>on(await favorites(xt)).join()==='1,2'&&on(await favorites(pl)).length===1&&(await views(xt)).length===1&&(await positions(xt))[0]?.state.resume?.positionSeconds===300);
 assert.equal(await local(),before,'The local library stays as it is');
 console.log('Sources, favorites, recently viewed and progress are on the server without any step');
 // A new device: sign in once, change no settings.
 device=await browser('Device');
 await sign(device);
 await device.until("/Fixture account/.test(document.body.innerText)&&/List/.test(document.body.innerText)");await device.shot('device-sources');
 const key=`iptvcraft-server:${instance}:`,consents=d=>d.run(`return ['activity','favorites','history'].map(k=>localStorage.getItem('${key}'+k+'-consent-v1')).join()`);
 await eventually('the three syncs',async()=>/^(\{[^}]*true[^}]*\},?){3}$/.test(await consents(device)));
 // Movies have their own tab beside the live channels.
 const tab="$$('app-root button,app-root a,app-root [role=tab],app-root [role=radio],app-root [role=option]').find(x=>x.offsetParent&&x.textContent.trim().endsWith('Movies'))";
 for(const [page,text] of [['global-favorites','List one'],['global-favorites','Movie 0'],['global-favorites','Movie 1'],['global-recent','Movie 0']]){
  await device.run(`$('a[href="/workspace/${page}"]').click()`);await S(500);if(text.startsWith('Movie')){await device.until(tab,15000);await device.run(tab+'.click()');}
  await device.until(`$('app-root').innerText.includes('${text}')`,30000);await S(300);await device.shot('device-'+page);}
 console.log('The device lists the sources, has the three syncs on and shows favorites and recently viewed');
 // The side menu of a tablet offers the pages of a source before one is opened and after a reload.
 await device.send('Emulation.setDeviceMetricsOverride',{width:1180,height:820,deviceScaleFactor:2,mobile:true});
 const menu=s=>`$$('a[href*="/workspace/xtreams/"][href$="/${s}"]').find(a=>a.checkVisibility()&&a.getBoundingClientRect().height>20)`,kept="localStorage.getItem('craft.source.last')";
 assert.equal(await device.run('return '+kept),null);for(const s of ['vod','live','series','recently-added','search'])await device.until(menu(s),8000);await device.shot('tablet-menu');
 await device.run(menu('vod')+'.click()');await device.until("location.pathname.endsWith('/vod')&&/First/.test($('app-root').innerText)",30000);await device.until(kept);
 await device.run("$$('app-root *').filter(n=>n.checkVisibility()&&/^First/.test(n.innerText?.trim()||'')).at(-1).click()");await device.until("[...document.images].filter(i=>i.src.startsWith('"+origin+"/images/')&&i.naturalWidth).length>=5",20000);await device.shot('tablet-movies');console.log('Posters of a moved provider passed');
 await device.run("$('a[href=\"/workspace/global-recent\"]').click()");await S(500);await device.run('location.reload()').catch(()=>{});await S(3000);
 for(const s of ['vod','live','series'])await device.until("location.pathname.endsWith('/global-recent')&&"+menu(s),20000);
 await device.send('Emulation.clearDeviceMetricsOverride');console.log('The tablet menu keeps Movies, Live TV and Series');
 // Changes on this computer.
 await app.run(`await e.dbAddFavorite(${movies[2]},'${id}');await e.dbRemoveFavorite(${movies[0]},'${id}');await e.dbSavePlaybackPosition('${id}',{contentXtreamId:1,contentType:'vod',positionSeconds:600,durationSeconds:3000})`);
 await eventually('later changes',async()=>on(await favorites(xt)).join()==='2,3'&&(await positions(xt))[0]?.state.resume?.positionSeconds===600);console.log('Later changes arrive');
 // A choice made on a device stays.
 const e2=(await favorites(xt)).find(e=>e.address.content.id==='2');
 const removed=await api('/favorites/operations','POST',{address:e2.address,operation:{operationId:crypto.randomUUID(),deviceId:crypto.randomUUID(),expectedRevision:e2.state.revision,member:false}});assert(removed.status<300,String(removed.status));
 await app.run(`await e.dbAddRecentItem(${movies[2]},'${id}')`);await eventually('second view',async()=>(await views(xt)).length===2,12000).catch(async x=>{throw Error(x.message+JSON.stringify([await views(xt),await app.run(`return await e.dbGetRecentItems('${id}')`)]));});
 assert.deepEqual(on(await favorites(xt)),['3']);
 // An opt-out on the device stays after a reload.
 await device.run(`localStorage.setItem('${key}favorites-consent-v1',JSON.stringify({...JSON.parse(localStorage.getItem('${key}favorites-consent-v1')),enabled:false}));location.reload()`).catch(()=>{});await S(6000);
 assert.match((await consents(device)).split('},')[1],/false/);console.log('Choices on the device are kept');
 // No work without a change, then a restart without duplicates.
 const state=async()=>JSON.stringify([await sources(),await favorites(xt),await views(xt),await positions(xt)]),quiet=await state(),ledger=path.join(fs.readdirSync(path.join(work,'Data'),{recursive:true}).map(f=>path.join(work,'Data',f)).find(f=>f.endsWith('share.json'))),at=fs.statSync(ledger).mtimeMs;
 await S(5000);assert.equal(fs.statSync(ledger).mtimeMs,at,'Idle');assert(!/fixture|http/i.test(fs.readFileSync(ledger,'utf8')),'No sign-in details in the ledger');
 await app.run("await e.hostedServerControl('stop')");await close();await open();await serve();await S(5000);assert.equal(await state(),quiet,'A restart changes nothing');console.log('Idle and restart passed');
 // The switch.
 await app.run("window.craftMenu('/workspace/settings/server')");const box="$$('mat-checkbox').find(x=>/Share this computer/.test(x.innerText))";await app.until(box+"?.querySelector('input').checked");await S(400);await app.shot('switch');assert(await app.run("const s=$('[data-test-id=hosted-server-stop]').closest('div').parentElement;return s.getBoundingClientRect().height<190&&s.firstElementChild.offsetHeight<70&&s.scrollWidth<=s.clientWidth"),'Layout of the server row');
 await app.run(box+".querySelector('input').click()");await app.until("(await e.hostedServerControl('status')).share===false");
 await app.run(`await e.dbAddFavorite(${movies[0]},'${id}')`);await S(5000);assert.deepEqual(on(await favorites(xt)),['3'],'Off');
 await app.run(box+".querySelector('input').click()");await eventually('on again',async()=>on(await favorites(xt)).join()==='1,3');console.log('The switch works');
 // A source removed here goes from the server.
 await app.run(`await e.dbDeleteAppPlaylist?.('${m3u}')??await e.dbDeletePlaylist('${m3u}')`);await eventually('removal',async()=>(await sources()).length===1);assert.equal((await sources())[0].id,xt);
 console.log('Removing a source passed');
 // A source removed on a device stays away, until sharing is switched on again.
 const gone=await api('/sources/'+xt);assert((await api('/sources/'+xt,'DELETE',undefined,{'If-Match':gone.etag})).status<300);
 await app.run(`await e.dbAddFavorite(${movies[1]},'${id}');await e.dbRemoveFavorite(${movies[2]},'${id}')`);await S(4000);assert.equal((await sources()).length,0);
 await app.run(box+".querySelector('input').click()");await app.until("(await e.hostedServerControl('status')).share===false");await S(300);await app.run(box+".querySelector('input').click()");
 await eventually('the source returns',async()=>{const [s]=await sources();return s&&on(await favorites(s.id)).join()==='1,2';});console.log('A source removed on a device passed');assert.deepEqual(device.errors,[]);
 await stop(device);device=null;
 // One of the sync options on this computer: it starts the server, moves the app to it and turns the sync on.
 await app.run("await e.hostedServerControl('stop')");await app.until("(await e.hostedServerControl('status')).state==='stopped'");await app.run("window.craftMenu('/workspace/settings/server')");
 const sync="$$('.craft-sync mat-checkbox').find(x=>/Sync favorites/.test(x.innerText))?.querySelector('input')";await app.until(sync+"?.disabled===false");await app.shot('sync-choices');
 const old=app,left=new Promise(r=>old.child.on('exit',r));await app.run(sync+'.click()').catch(()=>{});assert(await Promise.race([left.then(()=>true),S(45000)]),'The option restarts the app');await S(500);
 app=await attach(old.port,u=>u.includes('tauri.localhost'));await app.until("typeof e?.dbAddFavorite==='function'&&$('[data-test-id=header-add-source]')",40000);await app.run("window.craftMenu('/workspace/settings/server')");
 await app.until("['activity-sync-enabled','favorites-sync-enabled','history-sync-enable'].every(t=>$('[data-test-id='+t+'] input')?.checked)",30000);await app.until("['activity','favorites','history'].every(k=>/synchronized/i.test($('[data-test-id='+k+'-sync-state]')?.innerText||''))",30000);await app.shot('sync-enabled');
 assert((await app.run("return JSON.stringify(await e.dbGetAppPlaylists())")).includes('Fixture account'),'The library is there');assert.equal(await app.run("return localStorage.getItem('craft.sync.wanted')"),null);
 await app.run('e.closeWindow()').catch(()=>{});const gonePage=async()=>{try{await fetch('http://127.0.0.1:'+app.port+'/json');return false;}catch{return true;}};await eventually('closing',gonePage,15000);assert.deepEqual(app.errors,[]);app=null;
 console.log('The sync options on this computer work');console.log('Sharing checks passed');
}
async function sign(d){
 await d.until("$('a[href=\"/workspace/settings/server\"]')");await d.run("$('a[href=\"/workspace/settings/server\"]').click()");await d.until("$('[data-test-id=source-server-token]')");await S(300);
 await d.run(`const i=$('[data-test-id=source-server-token]');i.value=${JSON.stringify(code)};i.dispatchEvent(new Event('input',{bubbles:true}))`);
 await d.until("$('[data-test-id=source-server-connect]').disabled===false");await d.run("$('[data-test-id=source-server-connect]').click()").catch(()=>{});await S(1500);
 await d.until("$('a[href=\"/workspace/sources\"]')");await d.run("$('a[href=\"/workspace/sources\"]').click()");
}
main().then(()=>0,e=>{console.error(e.stack);return 1;}).then(async c=>{if(device)await stop(device);if(app&&app.child?.exitCode!==0){await app.run('e.closeWindow()').catch(()=>{});await S(4000);if(app.child?.exitCode===null)app.child.kill();}provider.closeAllConnections();provider.close();process.exit(c);});
