'use strict';
const work=require('./host-input.cjs'),fs=require('fs'),path=require('path'),assert=require('assert/strict'),cp=require('child_process');
for(const name of ['IPTVCRAFT_ACCESS_TOKEN','IPTVCRAFT_MAX_PROVIDER_RESPONSE_MB'])delete process.env[name];
const host=path.join(work,'Runtime/Hosted'),cwd=fs.mkdtempSync(work+'/Test-'),delay=n=>new Promise(r=>setTimeout(r,n));
console.log(path.basename(cwd));
async function port(){
 const s=require('net').createServer();await new Promise(r=>s.listen(0,'127.0.0.1',r));const p=s.address().port;await new Promise(r=>s.close(r));return p;
}
function worker(){
 const c=cp.spawn(path.join(work,'../debug/iptvcraft-shell.exe'),['--check-host',host],{cwd,stdio:['pipe','pipe','ignore'],windowsHide:true});
 const exit=new Promise(r=>c.once('exit',r));
 const lines=require('readline').createInterface({input:c.stdout})[Symbol.asyncIterator]();
 async function call(d){
  if(d)c.stdin.write(JSON.stringify(d)+'\n');
  const line=await lines.next();assert(!line.done,'host closed');return JSON.parse(line.value);
 }
 return {call,api:(path,body,method=body?'POST':'GET',headers={})=>call({action:'api',path,method,body,headers}),stop:()=>{c.stdin.end();return exit;}};
}
async function http(origin,p,token,body,method=body?'POST':'GET',extra={}){
 const headers={'Content-Type':'application/json',...extra};
 if(token)headers.Authorization='Bearer '+token;
 const res=await fetch(origin+'/api/'+p,{method,headers,body:JSON.stringify(body),signal:AbortSignal.timeout(5000)});
 const text=await res.text();let data;try{data=JSON.parse(text);}catch{}
 return {status:res.status,data,etag:res.headers.get('etag')};
}
async function run(){
 const config={port:await port()};
 let w=worker();
 try{
 const info=await w.call(config);assert(info.ready);
 const {origin,instanceId}=info;
 const h={'x-iptvcraft-instance-id':instanceId};
 const req=(p,...args)=>http(origin,'v1/'+p,...args);
 const conflict=worker();
 try{assert.equal((await conflict.call(config)).error,'port');}finally{await conflict.stop();}
 for(const p of ['/','/assets/app-config.js','/remote/','/remote/remote.js','/pair-device','/api/tv/setup']){
  const res=await fetch(origin+p);assert.equal(res.status,200,p);const s=await res.text();assert(!s.includes('__TAURI_INTERNALS__')&&!s.includes(info.code)&&s.length>30,p);
 }
 // Every file of the web app arrives as its list says, wherever it lies.
 const list=(await (await fetch(origin+'/ngsw.json')).json()).hashTable;for(const [name,sum] of Object.entries(list)){const res=await fetch(origin+name);assert.equal(res.status,200,name);assert.equal(require('node:crypto').createHash('sha1').update(Buffer.from(await res.arrayBuffer())).digest('hex'),sum,name);}
 {const a=await fetch(origin+'/media/'+Object.keys(list).find(n=>n.startsWith('/media/')).slice(7)),b=await fetch(a.url,{headers:{'If-None-Match':a.headers.get('etag')}});assert.equal(b.status,304);await a.arrayBuffer();}
 {const root=path.resolve(__dirname,'../target/Hosted web');for(const e of fs.readdirSync(root,{recursive:true,withFileTypes:true}))if(e.isFile()&&e.name!=='app-config.js'){const name=path.relative(root,path.join(e.parentPath,e.name)).split(path.sep).join('/'),res=await fetch(origin+'/'+name);assert.equal(res.status,200,name);assert(Buffer.from(await res.arrayBuffer()).equals(fs.readFileSync(path.join(root,name))),name);}}
 for(const p of ['/nothing.js','/../bridge.js','/assets/none.png'])assert.equal((await fetch(origin+p)).status,404,p);
 assert.equal((await http(origin,'desktop')).status,401);
 assert.equal((await http(origin,'remote-control/status')).status,401);
 assert.equal((await req('sources','invalid')).status,401);
 assert.equal((await req('sources',null,undefined,'GET',{Origin:'http://other.invalid'})).status,403);
 assert.equal((await req('device-pairing/invite',info.code,{})).status,403);
 assert.equal((await http(origin,'tv/pairing',null,{})).status,401);
 const tv=await http(origin,'tv/pairing',info.code,{});assert.equal(tv.status,201);
 assert.equal((await http(origin,'tv/pairing/'+tv.data.id+'/tv',null,undefined,'GET',{'X-TV-Pairing':tv.data.tvToken})).status,200);
 assert.equal((await w.api('/device-pairing/browser-settings',{password:'temporary-test-password'})).status,204);
 assert((await w.api('/device-pairing/browser-settings')).body.passwordConfigured);
 async function pair(name){
  const invite=await w.api('/device-pairing/invite',{});assert.equal(invite.status,201);
  const claim=await req('device-pairing/claim',null,{name,inviteId:invite.body.inviteId});assert.equal(claim.status,201);
  const {claimId,claimSecret}=claim.data;
  const finish=()=>req('device-pairing/complete',null,{claimId,claimSecret});
  assert.equal((await finish()).data.status,'pending');
  assert.equal((await w.api('/device-pairing/approve',{claimId})).status,204);
  const r=await finish();assert.equal(r.data.status,'approved');return r.data.token;
 }
 const a=await pair('A'),b=await pair('B');
 const report=(token,body)=>http(origin,'screen-report',token,body);
 assert.equal((await report(a)).status,410);
 assert((await w.call({action:'diagnostics',enabled:true})).enabled);
 assert.equal((await report(null)).status,401);
 assert.equal((await report(a)).status,204);
 const sample={event:'layout',device:'iphone',viewport:[393,852],url:'secret',state:['secret'],title:'secret'};
 assert.equal((await report(a,sample)).status,204);
 const log=fs.readFileSync(path.join(cwd,'Diagnostics/screen.jsonl'),'utf8');
 assert(!log.includes('secret'));assert.deepEqual(JSON.parse(log).viewport,[393,852]);
 fs.utimesSync(path.join(cwd,'Diagnostics/enable-screen-diagnostics.txt'),1,1);
 assert.equal((await report(a,sample)).status,410);
 assert.equal((await w.call({action:'diagnostics',enabled:false})).enabled,false);
 assert.equal((await report(a)).status,410);
 console.log('Paired opt-in, redaction, expiry and disable passed');
 assert.equal((await req('devices',a)).status,403);
 console.log('Assets, isolation, port conflict, code, TV, approval passed');
 const source={kind:'xtream',id:'sample',title:'Fixture',serverUrl:'http://127.0.0.1',username:'fixture',password:'fixture'};
 const created=await req('sources/sample',a,source,'PUT',{'if-none-match':'*'});assert.equal(created.status,201);
 const patch=t=>req('sources/sample',t,{...source,title:'Updated'},'PATCH',{'if-match':created.etag});
 assert.deepEqual((await Promise.all([patch(a),patch(b)])).map(x=>x.status).sort(),[200,412]);
 assert.equal((await req('sources',a,undefined,'GET',{'x-iptvnator-instance-id':'stale'})).status,409);
 const ids=[];
 for(const name of ['A','B']){const r=await req('profiles',a,{name},'POST',h);assert.equal(r.status,201);ids.unshift(r.data.id);}
 assert.equal((await req('profiles/order',b,{ids},'PUT',h)).status,200);
 assert.deepEqual((await req('profiles',a,undefined,'GET',h)).data.profiles.map(x=>x.name),['Default','B','A']);
 for(const [ns,value] of [['xtream-favorites',['live:4']],['xtream-recent-items',[{id:'live:4',timestamp:123}]]]){
  const url='user-state/'+ns+'/sample';
  const x=await req(url,a,{value},'PUT',{'if-none-match':'*'});assert.equal(x.status,200);
  assert.deepEqual((await req('user-state',b)).data.entries[ns].sample,value);
  assert.equal((await req(url,b,{value:[]},'PUT',{'if-match':'stale'})).status,412);
 }
 assert.equal((await http(origin,'remote-control/channel/select-number',a,{number:3})).status,200);
 assert.deepEqual((await w.call()).command,{type:'channel-select-number',number:3});
 assert.equal((await http(origin,'remote-control/status',b)).data.isLiveView,false);
 const device=(await w.api('/devices')).body.devices.find(x=>x.name==='A');
 assert.equal((await w.api('/devices/'+device.id,undefined,'DELETE')).status,204);
 assert.equal((await req('sources',a)).status,401);
 assert.equal(await w.stop(),0);
 w=worker();assert.equal((await w.call(config)).instanceId,instanceId);
 assert.equal((await req('sources',a)).status,401);assert.equal((await req('sources',b)).data.entries[0].source.title,'Updated');
 assert.equal((await req('user-state',b)).data.entries['xtream-favorites'].sample[0],'live:4');
 console.log('Concurrent stale writes, profiles, state, remote, revoke and reconnect passed');
 await w.stop();
 const secure={port:await port(),tls:true,domain:'localhost'};
 w=worker();assert.equal((await w.call(secure)).error,'tls');await w.stop();
 const folder=path.join(cwd,'Hosted');
 cp.execFileSync('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'host-cert.ps1'),folder],{windowsHide:true});
 w=worker();assert((await w.call(secure)).ready);
 const tls=await new Promise((resolve,reject)=>require('https').get({host:'127.0.0.1',port:secure.port,servername:'localhost',headers:{Host:'localhost:'+secure.port},ca:fs.readFileSync(path.join(folder,'certificate.pem'))},res=>{res.resume();resolve(res.statusCode);}).on('error',reject));assert.equal(tls,200);
 console.log('TLS invalid and verified certificate passed');
 await w.stop();
 w=worker();assert.equal((await w.call({...config,tunnel:true,domain:'fixture.invalid',team:'fixture',audience:'bad'})).error,'startup');
 await w.stop();
 w=worker();assert((await w.call({...config,tunnel:true,domain:'fixture.invalid',team:'fixture',audience:'a'.repeat(64)})).ready);
 const denial=await new Promise((resolve,reject)=>require('http').get({host:'127.0.0.1',port:4335,headers:{Host:'fixture.invalid'}},res=>{res.resume();resolve(res.statusCode);}).on('error',reject));
 assert.equal(denial,403);console.log('Local Access listener rejected unauthenticated client');
 }finally{await w.stop();}
}
run().catch(e=>{console.error(e.stderr||e.stack);process.exitCode=1;});
