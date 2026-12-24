'use strict';
// Start, page and memory figures of a package with a large synthetic library. Usage: node checks/speed.cjs <package folder> <report.json> [starts]
// The folder must be a disposable extraction. The library is made on the first use and kept there. Run nothing else meanwhile. SPEED_NO_SETTLED=1 leaves out the background use, which takes five minutes.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
process.env.IPTVCRAFT_LOCAL_ONLY='1';
const target=fs.realpathSync(path.join(__dirname,'../target')),work=fs.realpathSync(path.resolve(process.argv[2]));assert(work.startsWith(target+path.sep),'Use a disposable copy under target');
const report=process.argv[3]&&path.resolve(process.argv[3]);assert(!report||!fs.existsSync(report),'Choose a new report name');
// "settled" instead of a number: one start and only the background use.
const quick=process.argv[4]==='settled',starts=quick?1:+process.argv[4]||5,S=ms=>new Promise(r=>setTimeout(r,ms)),median=a=>[...a].sort((x,y)=>x-y)[a.length>>1];
const pixel=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==','base64');
let origin;const cats=k=>Array.from({length:k},(_,i)=>({category_id:String(i+1),category_name:'Category '+(i+1),parent_id:0})),many=(n,f)=>Array.from({length:n},(_,i)=>f(i));
const provider=http.createServer((q,r)=>{
 const u=new URL(q.url,'http://x'),a=u.searchParams.get('action'),json=v=>{r.setHeader('Content-Type','application/json');r.end(JSON.stringify(v));};
 if(u.pathname.endsWith('.png')){r.setHeader('Content-Type','image/png');return r.end(pixel);}
 if(u.pathname!=='/player_api.php'){r.writeHead(404);return r.end();}
 if(!a||a==='get_account_info')return json({user_info:{auth:1,status:'Active',username:'fixture',max_connections:'1',active_cons:'0',exp_date:'1999999999',created_at:'1600000000',allowed_output_formats:['ts']},server_info:{url:'127.0.0.1',port:'80',server_protocol:'http',timezone:'Europe/London',time_now:'2026-01-01 00:00:00',timestamp_now:Math.floor(Date.now()/1000)}});
 if(/_categories$/.test(a))return json(cats(150));
 const added=i=>String(1600000000+i*1000);
 if(a==='get_live_streams')return json(many(15000,i=>({num:i+1,name:'Channel '+i,stream_type:'live',stream_id:i+1,stream_icon:origin+'/c'+i+'.png',epg_channel_id:null,added:added(i),category_id:String(i%150+1),tv_archive:0,direct_source:'',tv_archive_duration:0})));
 if(a==='get_vod_streams')return json(many(67000,i=>({num:i+1,name:'Movie number '+i+' (2026) (Hindi)',stream_type:'movie',stream_id:i+1,stream_icon:origin+'/m'+i+'.png',rating:'7',added:added(i),category_id:String(i%150+1),container_extension:'mp4',direct_source:''})));
 if(a==='get_series')return json(many(18000,i=>({num:i+1,name:'Series '+i,series_id:i+1,cover:origin+'/s'+i+'.png',plot:'',cast:'',director:'',genre:'',releaseDate:'',last_modified:added(i),rating:'5',category_id:String(i%150+1)})));
 json([]);
});
async function open(args=[]){
 const port=await new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
 const at=Date.now(),child=cp.spawn(path.join(work,'IPTVCraft.exe'),args,{cwd:work,stdio:'ignore',env:{...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
 let page;while(!page){assert(Date.now()-at<30000,'No page');try{page=(await(await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&p.url.includes('tauri.localhost'));}catch{}if(!page)await S(15);}
 const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise(r=>ws.onopen=r);let id=0;const wait=new Map(),errors=[];
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);else if(m.method==='Runtime.consoleAPICalled'&&/error|warning/.test(m.params.type))errors.push(m.params.type+' '+m.params.args.map(a=>a.value||a.description).join(' ').slice(0,300));else if(m.method==='Log.entryAdded'&&m.params.entry.level==='error')errors.push('log '+m.params.entry.text.slice(0,200)+' '+(m.params.entry.url||''));};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});await send('Runtime.enable');await send('Log.enable');
 const run=async c=>{const{result:r}=await send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron;${c}})()`,awaitPromise:true,returnByValue:true,userGesture:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description);return r.result.value;};
 const until=async(w,ms=60000,step=15)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+w).catch(()=>0);if(v)return v;if(Date.now()>end)throw Error('Timed out '+w+'\n'+(await run('return location.href+document.body.innerText')).slice(0,600)+errors.slice(0,5));await S(step);}};
 return {child,at,run,until,errors,send,close:async()=>{const done=new Promise(r=>child.on('exit',r));await run('e.closeWindow()').catch(()=>{});await Promise.race([done,S(12000)]);assert.notEqual(child.exitCode,null,'Closed');}};
}
// Percent of one core in seven windows of 3 seconds. Browsing leaves memory to clean up once, so a page gets time to settle first.
const settled=pid=>JSON.parse(cp.execFileSync('powershell.exe',['-NoProfile','-Command',`$a=Get-CimInstance Win32_Process;$ids=@(${pid});do{$n=$ids.Count;foreach($r in $a){if($r.ParentProcessId -in $ids -and $r.ProcessId -notin $ids){$ids+=$r.ProcessId}}}while($n -ne $ids.Count);$o=@();for($i=0;$i -lt 7;$i++){$c=@{};Get-Process -Id $ids -ErrorAction SilentlyContinue|ForEach-Object{$c[$_.Id]=$_.CPU};Start-Sleep 3;$n=0;Get-Process -Id $ids -ErrorAction SilentlyContinue|ForEach-Object{if($c.ContainsKey($_.Id)){$n+=$_.CPU-$c[$_.Id]}};$o+=[math]::Round($n*100/3,2)};ConvertTo-Json $o -Compress`],{encoding:'utf8',windowsHide:true}));
const memory=pid=>JSON.parse(cp.execFileSync('powershell.exe',['-NoProfile','-Command',`$a=Get-CimInstance Win32_Process;$ids=@(${pid});do{$n=$ids.Count;foreach($r in $a){if($r.ParentProcessId -in $ids -and $r.ProcessId -notin $ids){$ids+=$r.ProcessId}}}while($n -ne $ids.Count);$p=Get-Process -Id $ids -ErrorAction SilentlyContinue;$c=($p|Measure-Object CPU -Sum).Sum;Start-Sleep 5;$p=Get-Process -Id $ids -ErrorAction SilentlyContinue;@{cpuPercent=[math]::Round((($p|Measure-Object CPU -Sum).Sum-$c)*20,2);parts=@($p|Group-Object Name|ForEach-Object{@{name=$_.Name;count=$_.Count;privateMB=[math]::Round(($_.Group|Measure-Object PrivateMemorySize64 -Sum).Sum/1MB)}})}|ConvertTo-Json -Depth 4 -Compress`],{encoding:'utf8',windowsHide:true}));
(async()=>{
 const saved=path.join(work,'port.txt');const port=fs.existsSync(saved)?+fs.readFileSync(saved,'utf8'):0;
 await new Promise(r=>provider.listen(port,'127.0.0.1',r));origin='http://127.0.0.1:'+provider.address().port;const out={package:path.basename(work),starts:[]};
 if(!port){
  fs.writeFileSync(saved,String(provider.address().port));const a=await open();await a.until("document.querySelector('[data-test-id=header-add-source]')");
  await a.run("document.querySelector('[data-test-id=header-add-source]').click()");await a.until("document.querySelector('mat-dialog-container')");await S(400);
  const press=t=>a.run(`[...document.querySelectorAll('mat-dialog-container button')].filter(b=>b.offsetParent&&b.innerText.includes('${t}')).at(-1).click()`);
  if(!await a.run("return !!document.querySelector('mat-dialog-container [formcontrolname=serverUrl]')"))await press('Xtream credentials');await a.until("document.querySelector('mat-dialog-container [formcontrolname=serverUrl]')");
  for(const[k,v]of Object.entries({title:'Large',serverUrl:origin,username:'fixture',password:'pass'}))await a.run(`const i=document.querySelector('mat-dialog-container [formcontrolname=${k}]');i.value='${v}';i.dispatchEvent(new Event('input',{bubbles:true}))`);
  await S(150);const t=Date.now();await press('Add source');await a.until("(async()=>{const p=(await e.dbGetAppPlaylists())[0];return p&&(await e.dbGetContent(p._id||p.id,'series')).length===18000})()",120000,300);out.importMs=Date.now()-t;await S(3000);await a.close();await S(1500);
 }
 for(let i=0;i<starts;i++){
  const a=await open(),m={};
  await a.until("document.querySelector('app-root *')?.checkVisibility()");m.screen=Date.now()-a.at;
  await a.until("/Large/.test(document.body.innerText)");m.library=Date.now()-a.at;
  const nav=await a.run("const n=performance.getEntriesByType('navigation')[0],p=performance.getEntriesByName('first-contentful-paint')[0];return {origin:performance.timeOrigin,dom:n.domContentLoadedEventEnd,paint:p?.startTime,files:performance.getEntriesByType('resource').length}");
  m.pageCreated=Math.round(nav.origin-a.at);m.firstPaint=Math.round(nav.origin-a.at+(nav.paint||0));m.files=nav.files;
  await a.until("document.querySelector('.rail__card img, [data-test-id$=-card-link] img')?.naturalWidth",20000).then(()=>m.posters=Date.now()-a.at,()=>m.posters=null);
  if(i===starts-1){
   await S(12000);out.idle=memory(a.child.pid);
   const id=await a.run('const p=(await e.dbGetAppPlaylists())[0];return p._id||p.id');
   out.pages={};for(const p of ['vod','series','live']){const t=Date.now();await a.run(`history.pushState({},'','/workspace/xtreams/${id}/${p}');dispatchEvent(new PopStateEvent('popstate',{state:{}}))`);await a.until(p==='live'?"/15,?000|Category 1\\b/.test(document.body.innerText)":p==='vod'?"/67,?000 items/.test(document.body.innerText)&&/Movie number/.test(document.body.innerText)":"/18,?000 items/.test(document.body.innerText)&&/Series \\d/.test(document.body.innerText)",25000).then(()=>out.pages[p]=Date.now()-t,e=>out.pages[p]=String(e.message).slice(0,400));await S(1200);}
   await S(4000);out.afterPages=memory(a.child.pid);
   out.settled={};if(!process.env.SPEED_NO_SETTLED)for(const [k,p] of Object.entries({dashboard:'dashboard',sources:'sources',vod:`xtreams/${id}/vod`,series:`xtreams/${id}/series`,live:`xtreams/${id}/live`,settings:'settings'})){await a.run(`history.pushState({},'','/workspace/${p}');dispatchEvent(new PopStateEvent('popstate',{state:{}}))`);await S(12000);out.settled[k]=settled(a.child.pid);}
  }
  m.errors=a.errors.length;out.errors=[...new Set([...(out.errors||[]),...a.errors])];out.starts.push(m);await a.close();await S(1500);
 }
 if(!process.env.SPEED_NO_SETTLED){const t=await open(['--minimized']);await S(15000);out.settled.tray=settled(t.child.pid);await t.close();}
 out.median=Object.fromEntries(['pageCreated','firstPaint','screen','library','posters'].map(k=>[k,median(out.starts.map(s=>s[k]))]));
 console.log(JSON.stringify(out,null,1));if(report)fs.writeFileSync(report,JSON.stringify(out,null,2)+'\n');
 for(const [k,v] of Object.entries(out.settled))assert(median(v)<1,'Background use on '+k+' '+v);
 provider.closeAllConnections();provider.close();
})().catch(e=>{console.error(e);process.exit(1);});
