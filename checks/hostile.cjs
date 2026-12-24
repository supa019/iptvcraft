'use strict';
// Malformed and random requests to the server of the shell. It may refuse them, but it must neither panic nor stop:
// the shipped program ends on a panic. Usage: node checks/hostile.cjs [requests] [seed]. Needs target/Hosted fixtures and the debug shell.
const fs=require('node:fs'),path=require('node:path'),net=require('node:net'),cp=require('node:child_process'),assert=require('node:assert/strict');
const target=path.resolve(__dirname,'../target'),cwd=fs.mkdtempSync(path.join(target,'Hostile test ')),total=+process.argv[2]||20000;let seed=+process.argv[3]||1;
const rnd=n=>{seed=(seed*1103515245+12345)&0x7fffffff;return Math.floor(seed/0x80000000*n);},pick=l=>l[rnd(l.length)];
async function main(){
 const port=await new Promise(r=>{const s=net.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
 const child=cp.spawn(path.join(target,'debug/iptvcraft-shell.exe'),['--check-host',path.join(target,'Hosted fixtures/Runtime/Hosted')],{cwd,windowsHide:true,stdio:['pipe','pipe','pipe'],env:{...process.env,IPTVCRAFT_MEDIA_LOCAL:'1',IPTVCRAFT_FFMPEG_DIR:path.join(target,'Hosted fixtures/Runtime/FFmpeg')}});
 let said='';child.stderr.on('data',b=>said+=b);
 const lines=require('node:readline').createInterface({input:child.stdout})[Symbol.asyncIterator](),ask=async d=>{child.stdin.write(JSON.stringify(d)+'\n');for(;;){const v=JSON.parse((await lines.next()).value);if(!v.command)return v;}},info=await ask({port});assert(info.ready);
 const base=info.origin+'/api/v1',post=async(p,b)=>(await fetch(base+'/device-pairing/'+p,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(b)})).json();
 const {inviteId}=(await ask({action:'api',path:'/device-pairing/invite',method:'POST',body:{}})).body,{claimId,claimSecret}=await post('claim',{name:'x',inviteId});await ask({action:'api',path:'/device-pairing/approve',method:'POST',body:{claimId}});const {token}=await post('complete',{claimId,claimSecret});assert(token);
 const id=require('node:crypto').randomUUID();
 const put=await fetch(base+'/sources/'+id,{method:'PUT',headers:{Authorization:'Bearer '+token,'Content-Type':'application/json','If-None-Match':'*'},body:JSON.stringify({id,kind:'xtream',title:'Fixture',serverUrl:'http://127.0.0.1:9',username:'a',password:'b'})});assert.equal(put.status,201);
 const routes=['/','/index.html','/remote/','/pair-device','/api/','/api/health','/api/tv/setup','/api/tv/pairing',`/api/tv/pairing/${id}/tv`,'/api/v1/instance','/api/v1/instance/status','/api/v1/sources','/api/v1/sources/'+id,'/api/v1/favorites/sources/'+id,`/api/v1/favorites/sources/${id}/items`,'/api/v1/history/sources/'+id,`/api/v1/activity/sources/${id}/items`,'/api/v1/profiles','/api/v1/profiles/x','/api/v1/device-pairing/claim','/api/v1/device-pairing/complete','/api/v1/device-pairing/invite','/api/craft','/api/craft/'+id,`/api/craft/${id}/index.m3u8`,'/api/craft-link','/api/screen-report','/api/remote-control/status','/api/remote-control/channel/select-number','/api/xtream','/api/stalker','/api/parse','/api/parse-xml','/ngsw.json','/main-3FKE5A56.js'];
 const odd=['%','%zz','%00','%2e%2e%2f','..%5c','é','\u0000','東京','💥','%F0%9F%92','%ff','a'.repeat(9000),'?','#','//','\\','C:','::$DATA','.git','CON',' ','&url=','=','[]'];
 const value=d=>{const k=rnd(14);return k===0?null:k===1?-1:k===2?1e308:k===3?'':k===4?pick(odd):k===5?true:k===6&&d?[value(d-1),value(d-1)]:k===7&&d?object(d-1):k===8?id:k===9?'http://127.0.0.1:9/movie/a/b/1.ts':k===10?9007199254740993:k===11?'xtream':k===12?'2026-13-45T99:99:99Z':rnd(1e6)-5e5;};
 const names=['id','kind','title','url','serverUrl','username','password','op','client','args','device','name','number','session','state','member','address','content','cursor','operation','reference','snapshot','viewedAt','position','duration','items','mutations','playlist','pin','avatar','client','bars','fillRatio','leftShare','trimBars','claimId','claimSecret','inviteId','action','params'];
 const object=d=>Object.fromEntries(Array.from({length:rnd(7)},()=>[pick(names),value(d)]));
 const statuses={};
 const one=()=>new Promise(done=>{
  // Three of four are well formed, so they reach the parts behind the door.
  const tame=rnd(4)>0;let p=pick(routes);if(tame){if(rnd(3)===0)p+='?'+pick(['url','cursor','limit','action','serverUrl'])+'='+encodeURIComponent(String(value(0)));}else for(let k=rnd(3);k--;)p+=pick(['/','?','&','','?url=','?cursor=','?limit='])+pick(odd);
  const method=pick(['GET','GET','POST','POST','PUT','PATCH','DELETE','HEAD','OPTIONS','BREW','']),b=tame||rnd(5)?JSON.stringify(object(3)):pick(['{','[',"\"é",'{"a":'.repeat(3000),'\u0000\u0001','']),n=Buffer.byteLength(b);
  const h=[`Host: ${tame?'127.0.0.1:'+port:pick(['127.0.0.1:'+port,'127.0.0.1:'+port,'x','é','[::1',''])}`];if(tame||rnd(6))h.push('Authorization: Bearer '+token);
  h.push('Content-Type: '+(tame?'application/json':pick(['application/json','application/json','text/plain','é;;='])));h.push('Content-Length: '+(tame?n:pick([n,n,n,n,n,n-1,n+5,-1,'x','99999999999999999999','1e3'])));
  for(let k=tame?0:rnd(4);k--;)h.push(pick(['Range: bytes=','Range: bytes=0-','Range: bytes=-','Range: bytes=9-2,1-','If-None-Match: ','If-Match: ','Accept-Encoding: gzip','Transfer-Encoding: chunked','X-IPTVCraft-Instance-Id: ','X-IPTVnator-Instance-Id: ','X-TV-Pairing: ','Origin: ','Connection: close','X-Forwarded-For: ','Cookie: ','Expect: 100-continue',': ','é','Accept: '])+pick([...odd.filter(o=>o.length<100),'5','18446744073709551615','*','"x"','W/"','99-1']));
  const s=net.connect(port,'127.0.0.1');let got='';const end=()=>{if(over)return;over=true;clearTimeout(t);s.destroy();const k=/^HTTP\/1\.[01] (\d+)/.exec(got)?.[1]||'none';statuses[k]=(statuses[k]||0)+1;done();},t=setTimeout(end,1500);let over=false;
  s.on('error',end).on('close',end).on('data',d=>{got+=d.toString('latin1');if(got.includes('\r\n\r\n'))end();});
  s.write(Buffer.from(`${tame&&!/^[A-Z]+$/.test(method)?'POST':method} ${p.replace(/[\r\n]/g,'')} HTTP/${tame?'1.1':pick(['1.1','1.1','1.1','1.0','9.9','é'])}\r\n${h.join('\r\n')}\r\n\r\n${b}`,rnd(10)?'utf8':'latin1'));
 });
 let left=total;await Promise.all(Array.from({length:24},async()=>{while(left-->0&&child.exitCode===null)await one();}));
 console.log(statuses);
 assert(!/panicked/.test(said),said.slice(0,4000));assert.equal(child.exitCode,null,'It still runs');
 const again=await fetch(base+'/sources',{headers:{Authorization:'Bearer '+token}});assert.equal(again.status,200);
 const over=new Promise(r=>child.once('exit',r));child.stdin.end();assert.equal(await over,0);fs.rmSync(cwd,{recursive:true,maxRetries:20,retryDelay:250});console.log('Hostile requests passed',total);
}
main().then(()=>process.exit(0),e=>{console.error(e);process.exit(1);});
