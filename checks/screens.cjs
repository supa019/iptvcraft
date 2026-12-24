'use strict';
// Guide rows, caption icons, profiles, sync options and the server start choice on the real screens.
// Usage: node checks/screens.cjs. Needs an interactive desktop and free port 4334. Screenshots stay in the test folder.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
const target=path.resolve(__dirname,'../target'),work=fs.mkdtempSync(path.join(target,'Screens test ')),S=ms=>new Promise(r=>setTimeout(r,ms));
fs.mkdirSync(path.join(work,'Runtime'));
for(const [a,b] of [['Hosted fixtures/Runtime/Hosted','Hosted'],['Hosted fixtures/Runtime/FFmpeg','FFmpeg']])fs.cpSync(path.join(target,a),path.join(work,'Runtime',b),{recursive:true});
fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),path.join(work,'IPTVCraft.exe'));
console.log(path.basename(work));
// Hours from the start of the current hour. A real provider listed these clashes.
const hour=Math.floor(Date.now()/36e5)*3600;
const clash=[[-6,-1,'Long tennis ball league'],[-6,-5,'One-Day International Cricket'],[-5.5,-5,'Women Under 19 Cup'],[-5,-4,'European Le Mans Series'],[-4.5,-4,'T20 Cricket'],[-4,-3,'World Rally Championship Highlights'],[-4,-3,'Asia Cup Highlights'],[-3,-2,'T20 Cricket'],[-3,-2,'One-Day International Cricket'],[-2,-1,'Quiet hour'],[-1,0,'Alone before now'],[0,1,'On air one'],[0,1,'On air two'],[1,2,'Later alone']];
const plain=Array.from({length:14},(_,i)=>[i-7,i-6,'Plain '+i]);
const provider=http.createServer((q,r)=>{
 const p=new URL(q.url,'http://x').searchParams,a=p.get('action'),json=v=>{r.setHeader('Content-Type','application/json');r.end(JSON.stringify(v));};
 if(!q.url.startsWith('/player_api.php')){r.writeHead(404);return r.end();}
 if(!a||a==='get_account_info')return json({user_info:{auth:1,status:'Active',username:'fixture',max_connections:'1',active_cons:'0',exp_date:'1999999999',created_at:'1600000000',allowed_output_formats:['ts']},server_info:{url:'127.0.0.1',port:'80',server_protocol:'http',timezone:'UTC',timestamp_now:Math.floor(Date.now()/1000)}});
 if(a==='get_live_categories')return json([{category_id:'1',category_name:'First',parent_id:0}]);
 if(a==='get_live_streams')return json(['Clashing channel','Plain channel'].map((name,i)=>({num:i+1,name,stream_type:'live',stream_id:i+1,stream_icon:'',epg_channel_id:'c'+i,added:'1700000000',category_id:'1',custom_sid:'',tv_archive:0,direct_source:'',tv_archive_duration:0})));
 if(a==='get_short_epg'||a==='get_simple_data_table'){
  const all=(p.get('stream_id')==='1'?clash:plain).map(([s,e,t],i)=>({id:String(i+1),epg_id:'1',title:Buffer.from(t).toString('base64'),lang:'en',start:new Date((hour+s*3600)*1e3).toISOString().slice(0,19).replace('T',' '),end:new Date((hour+e*3600)*1e3).toISOString().slice(0,19).replace('T',' '),description:Buffer.from('About '+t).toString('base64'),channel_id:'c',start_timestamp:hour+s*3600,stop_timestamp:hour+e*3600}));
  return json({epg_listings:a==='get_short_epg'?all.filter(e=>e.stop_timestamp>Date.now()/1000):all});
 }
 return json([]);
});
let app,shots=0;
const running=()=>cp.execFileSync('powershell.exe',['-NoProfile','-Command',`(Get-CimInstance Win32_Process -Filter "Name='IPTVCraft.exe'" | Where-Object ExecutablePath -eq '${path.join(work,'IPTVCraft.exe')}').ProcessId`],{encoding:'utf8',windowsHide:true}).trim();
async function open(scale=1.25,again){
 const port=again||await new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
 const child=again?null:cp.spawn(path.join(work,'IPTVCraft.exe'),[],{cwd:work,stdio:'ignore',env:{...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port} --force-device-scale-factor=${scale}`}});
 let page;for(let i=0;i<300&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&p.url.includes('tauri.localhost'));}catch{}if(!page)await S(50);}
 assert(page,'No page');
 const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});
 let id=0;const wait=new Map(),errors=[];
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);else if(m.method==='Runtime.consoleAPICalled'&&m.params.type==='error')errors.push('console: '+m.params.args.map(a=>a.description||a.value).join(' ').slice(0,300));else if(m.method==='Log.entryAdded'&&/Content Security/.test(m.params.entry.text))errors.push(m.params.entry.text);};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});
 await send('Runtime.enable');await send('Log.enable');await send('Page.enable');
 const run=async code=>{const {result:r}=await Promise.race([S(15000).then(()=>{throw Error('No answer from the page')}),send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron,$=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)];${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true})]);if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||'page');return r.result.value;};
 const until=async(what,ms=20000)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end){await shot('failed').catch(()=>{});throw Error('Timed out: '+what+'\n'+(await run('return location.href+"\\n"+document.body.innerText').catch(()=>'')).slice(0,1500)+errors);}await S(50);}};
 const shot=async(name,clip)=>{const r=await send('Page.captureScreenshot',{format:'png',...(clip&&{clip:{...clip,scale:3}})});const f=path.join(work,`${++shots}-${name}.png`);fs.writeFileSync(f,Buffer.from(r.result.data,'base64'));return f;};
 app={child,port,run,until,errors,send,shot,close:async()=>{if(!child){await run('e.closeWindow()').catch(()=>{});for(let i=0;i<300&&running();i++)await S(50);assert(!running(),'Closed after the restart');return;}const done=new Promise(r=>child.on('exit',r));await run('e.closeWindow()').catch(()=>{});assert.equal(await Promise.race([done,S(15000)]),0,'Clean exit');}};
 await until("/welcome to iptvcraft|Fixture account|Dashboard|Home|sources could not be loaded/i.test(document.body.innerText)");
 return app;
}
const go=async(url,ready)=>{await app.run(`window.craftMenu(${JSON.stringify(url)})`);if(ready)await app.until(ready);await S(400);};
// Every drawn edge of the maximize and restore glyphs, read from the picture itself.
async function glyph(name){
 const b=await app.run("const r=$('[data-test-id=window-maximize] svg').getBoundingClientRect();return {x:r.x-2,y:r.y-2,width:r.width+4,height:r.height+4}");
 const f=await app.shot(name,b);
 const [w,h]=cp.execFileSync('ffprobe.exe',['-v','error','-show_entries','stream=width,height','-of','csv=p=0',f],{encoding:'utf8',windowsHide:true}).trim().split(',').map(Number);
 const px=cp.execFileSync('ffmpeg.exe',['-v','error','-i',f,'-f','rawvideo','-pix_fmt','gray','-'],{windowsHide:true,maxBuffer:4e7});
 const at=(x,y)=>px[Math.min(h-1,Math.round(y*h/b.height))*w+Math.min(w-1,Math.round(x*w/b.width))];
 // Brightest pixel in a short run across each expected edge.
 const edge=(x,y,dx,dy)=>Math.max(...[-1,-.75,-.5,-.25,0,.25,.5,.75,1].map(k=>at(x+k*dx,y+k*dy)));
 return name==='maximize'?{left:edge(2.5,7,1,0),right:edge(11.5,7,1,0),top:edge(7,2.5,0,1),bottom:edge(7,11.5,0,1)}
  :{left:edge(2.5,9,1,0),bottom:edge(6,11.5,0,1),right:edge(11.5,5,1,0),top:edge(8,2.5,0,1)};
}
const cards=()=>app.run(`const b=$$('app-epg-timeline-track .epg-timeline__block').map(n=>{const r=n.getBoundingClientRect(),m=n.querySelector('.epg-timeline__block-meta').getBoundingClientRect(),t=n.querySelector('.epg-timeline__block-title').getBoundingClientRect(),i=n.querySelector('.epg-timeline__info').getBoundingClientRect(),c=getComputedStyle(n);return {title:n.querySelector('.epg-timeline__block-title').textContent.trim(),x:r.x,y:r.y,w:r.width,h:r.height,lane:n.style.getPropertyValue('--lane').trim(),m:[m.x,m.y,m.width,m.height],t:[t.x,t.y,t.width,t.height],i:[i.x,i.y,i.width,i.height],bg:c.backgroundColor,image:c.backgroundImage}});return b`);
const cover=(a,b)=>Math.min(a.x+a.w,b.x+b.w)-Math.max(a.x,b.x)>1&&Math.min(a.y+a.h,b.y+b.h)-Math.max(a.y,b.y)>1;
async function channel(n,title){
 await app.run(`$$('.channel-list-item')[${n}].click()`);await app.until(`$$('app-epg-timeline-track .epg-timeline__block-title').some(x=>x.textContent.includes(${JSON.stringify(title)}))`);await S(500);
}
// The Start button uses the network address, and Windows Firewall then asks about each new copy of node.exe.
// It is tested only with --network and while no other copy serves there.
let busyAddress=process.argv.includes('--network')?undefined:true;
async function startServer(){
 busyAddress??=await Promise.any(Object.values(require('node:os').networkInterfaces()).flat().filter(n=>n.family==='IPv4'&&!n.internal).map(n=>new Promise((yes,no)=>{const s=require('node:net').connect(4334,n.address);s.setTimeout(1500,()=>{s.destroy();no();});s.on('connect',()=>{s.destroy();yes(true);}).on('error',no);}))).catch(()=>false);
 if(!busyAddress)return app.run("$('[data-test-id=hosted-server-start]').click()");
 console.log('The server runs on this PC only, the Start button itself is not tested');await app.run('await e.hostedServerControl({start:true})');
}
async function main(){
 const origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port)));
 for(const scale of [1.25,1,1.5]){
  await open(scale);
  for(const name of ['maximize','restore']){
   if(name==='restore'){await app.run("$('[data-test-id=window-maximize]').click()");await app.until("$('[data-test-id=window-restore-glyph]')");await S(300);}
   const g=await glyph(name);assert(Object.values(g).every(v=>v>90),`${name} at ${scale}: `+JSON.stringify(g));
  }
  await app.run("$('[data-test-id=window-maximize]').click()");await app.until("$('[data-test-id=window-maximize-glyph]')");
  if(scale!==1.5){assert.deepEqual(app.errors,[]);await app.close();}
 }
 console.log('Maximize and restore icons are complete at 100, 125 and 150 percent');
 await app.close();await open();
 // Guide rows.
 await app.run(`$('[data-test-id=header-add-source]').click()`);await app.until("$('mat-dialog-container')");await S(300);
 if(!await app.run("return !!$('mat-dialog-container [formcontrolname=serverUrl]')"))await app.run("$$('mat-dialog-container button').find(b=>/Xtream credentials/.test(b.innerText)).click()");
 await app.until("$('mat-dialog-container [formcontrolname=serverUrl]')");
 for(const [k,v] of Object.entries({title:'Fixture account',serverUrl:origin,username:'u',password:'p'}))await app.run(`const i=$('mat-dialog-container [formcontrolname=${k}]');i.value=${JSON.stringify(v)};i.dispatchEvent(new Event('input',{bubbles:true}))`);
 await S(100);await app.run("$$('mat-dialog-container button').filter(b=>/Add source/.test(b.innerText)).at(-1).click()");
 await app.until('(await e.dbGetAppPlaylists()).length===1');const id=await app.run('const p=(await e.dbGetAppPlaylists())[0];return p._id||p.id');
 await app.until(`(await e.dbGetContent('${id}','live')).length===2`);await app.until("!/Syncing account/.test(document.body.innerText)");
 await app.run("$$('a').find(a=>/\\/live/.test(a.href)).click()");await app.until("$$('.category-item').length");await S(600);await app.run("$$('.category-item')[0].click()");await app.until("$$('.channel-list-item').length===2");
 await channel(1,'Plain');const normal=await cards();await app.shot('guide-plain');
 assert(normal.length>5&&normal.every(c=>!c.lane),'A guide without clashes has no rows');assert(new Set(normal.map(c=>Math.round(c.h))).size===1);
 await channel(0,'On air one');await app.shot('guide-now');
 const alone=(await cards()).find(c=>c.title==='Alone before now');assert(alone&&!alone.lane&&Math.round(alone.h)===Math.round(normal[0].h),'A programme without a clash keeps its size');
 for(const back of [0,300,350]){
  if(back)await app.run(`const t=$('app-epg-timeline-track');let s=t;while(s&&s.scrollWidth<=s.clientWidth+5)s=s.parentElement;s.scrollLeft=${'s.scrollLeft-'+back}`);
  await S(700);const all=await cards();if(back)await app.shot('guide-back-'+back);
  for(const [i,a] of all.entries()){
   for(const b of all.slice(i+1))assert(!cover(a,b),`${a.title} covers ${b.title}`);
   assert(!/^rgba\(.*, 0(\.\d+)?\)$/.test(a.bg),a.title+' is see-through '+a.bg);
   assert(a.t[1]>=a.y-1&&a.t[1]+Math.min(a.t[3],14)<=a.y+a.h+1,a.title+' text leaves its card '+JSON.stringify(a));
   assert(a.t[2]>=(a.w<70?a.w-19:Math.min(40,a.w-20)),a.title+' has no room for its title '+JSON.stringify(a));
   assert(!a.m[2]||a.m[0]+a.m[2]<=a.t[0]+1||a.m[1]+a.m[3]<=a.t[1]+1,a.title+' time and title meet '+JSON.stringify(a));
   if(a.i[2])assert(a.i[0]>=a.x-1&&a.i[1]>=a.y-1&&a.i[0]+a.i[2]<=a.x+a.w+1&&a.i[1]+a.i[3]<=a.y+a.h+1,a.title+' details button');
  }
  if(back===350){const bar=all.find(c=>/^Long/.test(c.title));assert.equal(bar?.lane,'bar');assert(bar.h<30);assert(all.filter(c=>c.lane==='row').length>5);}
 }
 // The card under the pointer is the one that reacts.
 const hit=await app.run("return $$('app-epg-timeline-track .epg-timeline__block').filter(n=>{const r=n.getBoundingClientRect(),x=r.x+r.width/2,y=r.y+r.height/2;if(x<0||x>innerWidth||y>innerHeight)return false;const t=document.elementFromPoint(x,y);return t?.closest('app-epg-timeline-track')&&t.closest('.epg-timeline__block')!==n}).map(n=>n.innerText)");assert.deepEqual(hit,[]);
 console.log('Clashing programmes use separate rows, others are unchanged');
 // The full guide uses the same rows.
 await app.run("$$('button').filter(b=>/^grid_view$/.test(b.innerText.trim())).at(-1).click()");await app.until("$$('app-epg-guide-row .epg-guide-row__block').length>4");await S(800);
 await app.run("const t=$$('*').filter(n=>n.scrollWidth>n.clientWidth+200&&/guide/.test(n.className)&&getComputedStyle(n).overflowX!=='visible').at(-1);t.scrollLeft-=900");await S(900);
 // Just after midnight the clashing programmes belong to the day before.
 if(new Date().getHours()<4){await app.run("$$('button').filter(b=>b.offsetParent&&/^chevron_left$/.test(b.innerText.trim())).find(b=>/Today/.test(b.parentElement.innerText)).click()");await S(1500);await app.run("const t=$$('*').filter(n=>n.scrollWidth>n.clientWidth+200&&/guide/.test(n.className)&&getComputedStyle(n).overflowX!=='visible').at(-1);t.scrollLeft=t.scrollWidth");await S(900);}
 await app.shot('full-guide');
 const wide=await app.run("return $$('app-epg-guide-row').map(row=>$$('.epg-guide-row__block').filter(n=>row.contains(n)).map(n=>{const r=n.getBoundingClientRect(),t=n.querySelector('.epg-guide-row__title')?.getBoundingClientRect();return {title:n.querySelector('.epg-guide-row__title')?.textContent.trim(),x:r.x,y:r.y,w:r.width,h:r.height,t:t&&[t.y,t.height,t.width]}}))");
 assert.equal(wide.length,2);assert(wide[0].length>5);for(const row of wide)for(const [i,a] of row.entries()){for(const b of row.slice(i+1))assert(!cover(a,b),a.title+' covers '+b.title+' in the full guide');assert(!a.t[2]||a.t[0]>=a.y-1&&a.t[0]+a.t[1]<=a.y+a.h+1,'Title leaves its card '+JSON.stringify(a));}
 assert.equal(new Set(wide[1].map(c=>Math.round(c.h))).size,1);console.log('The full guide uses the same rows');
 for(const [id,url] of [['library','dashboard'],['sources','sources'],['preferences','settings']]){await app.run(`window.craftMenu('${id}')`);await app.until(`location.pathname.startsWith('/workspace/${url}')`);}
 // Options before a server is connected.
 await go('/workspace/settings/server',"$$('.craft-sync mat-checkbox').length===3");await app.run("$('.craft-sync').scrollIntoView()");await app.shot('sync-off');
 const labels=await app.run("return $$('.craft-sync mat-checkbox').map(x=>[x.innerText.trim(),x.querySelector('input').disabled])");
 assert.deepEqual(labels,[['Synchronize progress and watched marks',false],['Sync favorites with this server',false],['Sync recently viewed on this device',false]]);
 assert(!/has no Profiles section/.test(await app.run('return document.body.innerText')));
 await go('/workspace/settings/profiles',"$('[data-test-id=profiles-connect]')");await app.shot('profiles-off');
 assert.match(await app.run("return $('[data-test-id=profiles-settings]').innerText"),/Connect this device to an IPTVCraft server/);
 await app.run("$('[data-test-id=profiles-connect]').click()");await app.until("/settings\\/server/.test(location.href)&&$('[data-test-id=hosted-server-start]')");
 console.log('Profiles and three sync options are listed without a server');
 // The start choice while the server runs. It outlives a manual start and a restart.
 await app.until("$('[data-test-id=hosted-server-start]').disabled===false");await startServer();
 await app.until("$('[data-test-id=hosted-server-stop]')",40000);const status="(await e.hostedServerControl('status'))";
 assert.equal(await app.run(`return ${status}.autoStart`),true);
 const box="$$('mat-checkbox').find(x=>/Disable automatic start/.test(x.innerText))";await app.until(box);await app.run(`${box}.querySelector('input').click()`);
 await app.until(`(s=>s.state==='running'&&!s.autoStart&&s.noAutoStart)${status}`);await S(300);await app.shot('server-manual');
 await app.run("$('[data-test-id=hosted-server-stop]').click()");await app.until("$('[data-test-id=hosted-server-start]')");await startServer();await app.until("$('[data-test-id=hosted-server-stop]')",40000);
 assert.deepEqual(await app.run(`const s=${status};return [s.state,s.autoStart,s.noAutoStart]`),['running',false,true]);await app.until(box+".querySelector('input').checked");
 // Connect to this server through its button.
 await app.until("$('[data-test-id=hosted-server-connect]')?.disabled===false");const old=app,left=new Promise(r=>old.child.on('exit',r));await app.run("$('[data-test-id=hosted-server-connect]').click()").catch(()=>{});
 assert(await Promise.race([left.then(()=>true),S(30000)]),'Connecting restarts the app');assert.deepEqual(old.errors,[]);await S(500);await open(1.25,old.port);
 assert.equal(await app.until(`(s=>s.state==='running'&&s)(await e.hostedServerControl('status'))`,30000).then(s=>s.noAutoStart),true,'The running server continues');
 await go('/workspace/settings/server');
 await app.until("$('[data-test-id=favorites-sync-enabled] input')&&$('[data-test-id=history-sync-enable] input')");
 for(const t of ['activity-sync-enabled','favorites-sync-enabled','history-sync-enable']){await app.until(`$('[data-test-id=${t}] input').disabled===false`);await app.run(`const i=$('[data-test-id=${t}] input');if(!i.checked)i.click()`);await app.until(`$('[data-test-id=${t}] input').checked`);}
 await app.until("['activity','favorites','history'].every(k=>/synchronized/i.test($('[data-test-id='+k+'-sync-state]')?.innerText||''))",30000);
 await app.run("$('[data-test-id=activity-sync-settings]').scrollIntoView()");await app.shot('sync-on');
 await go('/workspace/settings/profiles',"$('[data-test-id=profiles-enabled]')");await app.shot('profiles-on');
 console.log('Connected to the server on this computer, sync and profiles work');
 console.log('Messages',app.errors.slice(0,6));
 await app.close();
 await open();await S(4000);assert.equal(await app.run(`return ${status}.state`),'stopped','The server stays off after a restart');
 await go('/workspace/settings/server',"$('[data-test-id=hosted-server-start]')");await startServer();await app.until(box,40000);await app.run(`${box}.querySelector('input').click()`);await app.until(`${status}.autoStart===true`);
 await app.close();await open();await app.until(`${status}.state==='running'`,40000);console.log('The server start choice is kept');
 await app.run("await e.hostedServerControl('stop')");await app.close();
 console.log('Screen checks passed');
}
main().then(()=>0,e=>{console.error(e.stack);return 1;}).then(async code=>{provider.closeAllConnections();provider.close();if(code&&running()){console.log(app.errors.slice(0,5));for(const pid of running().split(/\s+/))process.kill(Number(pid));}process.exit(code);});
