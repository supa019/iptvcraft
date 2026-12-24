'use strict';
// This computer shows the library of another server, and opens playlist files that Windows hands over.
// Usage: node checks/far.cjs. Needs the debug shell and an interactive desktop, not port 4334.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),assert=require('node:assert/strict');
// Provider, page and window helpers of the sharing check.
const head=fs.readFileSync(path.join(__dirname,'share.cjs'),'utf8').split('async function main(){')[0].replace('Share test ','Server test ').replace("path.join(work,'IPTVCraft.exe'),[]","path.join(work,'IPTVCraft.exe'),global.launch||[]");
const {provider,open,close,work,S,target,attach,setApp,free}=new Function('require','__dirname','process',head+'\nreturn {provider,open:async()=>app=await open(),close,work,S,target,attach,free,setApp:a=>app=a};')(require,__dirname,{...process,argv:process.argv.slice(0,2),env:process.env});
async function server(port){
 const cwd=path.join(work,'Other');fs.mkdirSync(cwd,{recursive:true});
 const child=cp.spawn(path.join(work,'IPTVCraft.exe'),['--check-host',path.join(work,'Runtime/Hosted')],{cwd,windowsHide:true,stdio:['pipe','pipe','ignore'],env:{...process.env,IPTVCRAFT_PROXY_ALLOW_PRIVATE_NETWORKS:'true'}}),gone=new Promise(r=>child.once('exit',r));
 const lines=require('node:readline').createInterface({input:child.stdout})[Symbol.asyncIterator]();
 const ask=async d=>{child.stdin.write(JSON.stringify(d)+'\n');return JSON.parse((await lines.next()).value);},info=await ask({port});assert(info.ready,JSON.stringify(info));
 return {info,api:(route,method='GET',body,headers={})=>ask({action:'api',path:route,method,body,headers}),stop:()=>{child.stdin.end();return gone;}};
}
async function main(){
 const origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port)));
 const list=path.join(work,'My list.m3u'),later=path.join(work,'Later list.m3u8');
 for(const [f,n] of [[list,'From a file'],[later,'From a second start']])fs.writeFileSync(f,`#EXTM3U\n#EXTINF:-1,${n}\n${origin}/one.ts\n`);
 global.launch=[list];let app=await open();
 const has=t=>app.until(`(await e.dbGetAppPlaylists()).find(p=>p.title.includes(${JSON.stringify(t)}))?._id`,30000);
 await has('My list');console.log('A playlist file given at the start was added');
 const twin=cp.spawn(path.join(work,'IPTVCraft.exe'),[later],{cwd:work,stdio:'ignore'});assert.equal(await Promise.race([new Promise(r=>twin.on('exit',r)),S(15000)]),0);
 await has('Later list');console.log('A playlist file given by a second start was added');global.launch=[];
 const own=await app.run('return JSON.stringify((await e.dbGetAppPlaylists()).map(p=>p.title).sort())');
 // Another computer with one source.
 const port=await free();let far=await server(port);
 const id=require('node:crypto').randomUUID(),put=await far.api('/sources/'+id,'PUT',{id,kind:'xtream',title:'Far account',serverUrl:origin,username:'fixture',password:'fixture'},{'If-None-Match':'*'});assert.equal(put.status,201,JSON.stringify(put));
 const url=far.info.origin,post=async(p,b)=>(await fetch(url+'/api/v1/device-pairing/'+p,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(b)})).json();
 const {inviteId}=(await far.api('/device-pairing/invite','POST',{})).body,{claimId,claimSecret}=await post('claim',{name:'PC',inviteId});assert.equal((await far.api('/device-pairing/approve','POST',{claimId})).status,204);
 const {token}=await post('complete',{claimId,claimSecret});assert(token);
 await assert.rejects(app.run(`await e.sourceSyncConfigure('${url}','wrong',true)`),/LOCKED/);
 // The program starts anew under another process id, so its page tells the two apart.
 const again=async code=>{const port=app.port,pid=()=>cp.execFileSync('powershell.exe',['-NoProfile','-Command',"(Get-CimInstance Win32_Process -Filter \"Name='IPTVCraft.exe'\" | Where-Object {$_.ExecutablePath -eq '"+path.join(work,'IPTVCraft.exe').replace(/'/g,"''")+"' -and $_.CommandLine -notmatch 'check-host'}).ProcessId"],{encoding:'utf8',windowsHide:true}).trim(),old=pid();await app.run(code).catch(()=>{});
  for(let k=0;;k++){const n=pid();if(n&&n!==old)break;assert(k<40,'The app restarts');await S(500);}
  app=await attach(port,u=>u.includes('tauri.localhost'));setApp(app);await app.until("typeof e?.dbAddFavorite==='function'&&$('[data-test-id=header-add-source]')",40000);};
 await again(`await e.sourceSyncConfigure('${url}','${token}',true)`);
 assert.equal((await app.run('return await e.sourceSyncConnection()')).instanceId,far.info.instanceId);
 await has('Far account');assert(!(await app.run('return JSON.stringify(await e.dbGetAppPlaylists())')).includes('My list'),'Only the library of the server');
 assert((await app.run('return JSON.stringify(await e.sourceSyncLocalSources())')).includes('My list'),'The local sources can be copied to the server');
 console.log('The library of another server is shown');
 const saved=fs.readFileSync(path.join(work,'Data/source-server.json'),'utf8');assert(!saved.includes(token),'The token is encrypted');
 // Its films load here.
 await app.run("[...document.querySelectorAll('button,a,mat-card,[role=button]')].filter(b=>b.offsetParent&&/Far account/.test(b.innerText)).at(-1).click()");
 const film=await app.until(`(await e.dbGetContent('${id}','movie')).find(c=>c.xtream_id===2)?.id`,40000);assert(film);
 assert.equal((await app.run(`return await e.sourceSyncRequest({operation:'list'})`)).status,200);
 // The server goes away and returns.
 await far.stop();await assert.rejects(app.run(`const r=await e.sourceSyncRequest({operation:'list'});if(r.status>=500)throw Error('OFFLINE')`),/OFFLINE/);
 far=await server(port);await app.until(`(await e.sourceSyncRequest({operation:'list'})).status===200`,20000);console.log('The connection returns with the server');
 // Back to the own library.
 await again('await e.sourceSyncDisconnect()');await has('My list');assert.equal(await app.run('return JSON.stringify((await e.dbGetAppPlaylists()).map(p=>p.title).sort())'),own);
 assert((await app.run('return await e.sourceSyncSavedConnection()')).hasToken);await app.run('await e.sourceSyncForget()');assert.equal(await app.run('return await e.sourceSyncSavedConnection()'),null);
 console.log('The own library is back unchanged');
 await app.run('e.closeWindow()').catch(()=>{});await far.stop();console.log('Server checks passed');
}
main().then(()=>process.exit(0),e=>{console.error(e);process.exit(1);});
