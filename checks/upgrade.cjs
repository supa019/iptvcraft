'use strict';
// Extracts a new package over a used older one. The library, the running server, a paired device and a browser that signed in must stay.
// Saved data under the former name of the app moves to the new names (shell/names.js, settle in shell/src/profile.rs).
// Usage: node checks/upgrade.cjs <older ZIP> <newer ZIP>. Needs port 4334 and an interactive desktop.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),assert=require('node:assert/strict');
const [older,newer]=process.argv.slice(2).map(z=>path.resolve(z)),target=path.resolve(__dirname,'../target'),root=fs.mkdtempSync(path.join(target,'Upgrade test ')),work=path.join(root,'Portable');
const extract=z=>fs.statSync(z).isDirectory()?fs.cpSync(z,work,{recursive:true,force:true}):cp.execFileSync('C:\\Windows\\System32\\tar.exe',['-xf',z],{cwd:root,windowsHide:true});extract(older);
const whole=fs.readFileSync(path.join(__dirname,'share.cjs'),'utf8').replace(/\r\n/g,'\n'),head=whole.split('async function main(){')[0]+/async function sign\(d[\s\S]*?\n\}\n/.exec(whole)[0];
const lib=new Function('require','__dirname','process',head+'\nreturn {provider,browser,sign,stop,open:async()=>app=await open(),close,serve,sources,favorites,eventually,on,set:o=>origin=o,code:()=>code};')(require,__dirname,{...process,argv:[...process.argv.slice(0,2),work],env:process.env});
const S=ms=>new Promise(r=>setTimeout(r,ms)),at='http://127.0.0.1:4334/api/v1',call=async(p,o={},t)=>{const r=await fetch(at+p,{...o,headers:{'Content-Type':'application/json',...(t&&{Authorization:'Bearer '+t})},body:o.body&&JSON.stringify(o.body)});return {status:r.status,body:await r.json().catch(()=>null)};};
async function main(){
 const origin=await new Promise(r=>lib.provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+lib.provider.address().port)));lib.set(origin);
 let app=await lib.open();
 const id=require('node:crypto').randomUUID();
 await app.run(`await e.dbUpsertAppPlaylist({_id:'${id}',title:'Fixture account',serverUrl:'${origin}',username:'fixture',password:'fixture',count:0,importDate:new Date().toISOString(),lastUsage:new Date().toISOString(),autoRefresh:false});const p=await e.fetchPlaylistByUrl('${origin}/list.m3u','List');p.recentlyViewed=[];p.favorites=['${origin}/one.ts'];await e.dbUpsertAppPlaylist(p)`);
 await lib.serve();const code=lib.code(),list=await lib.eventually('both sources',async()=>{const s=await lib.sources();return s.length===2&&s;});
 const see=()=>app.run('return JSON.stringify((await e.dbGetAppPlaylists()).map(p=>[p._id,p.title,p.favorites]).sort())'),before=await see();
 // A browser with the older web app, a list in IndexedDB and a saved setting.
 let tablet=await lib.browser('Device');await lib.sign(tablet);await tablet.until("/Fixture account/.test(document.body.innerText)");
 const stored="JSON.stringify({keys:Object.keys(localStorage).sort(),bases:(await indexedDB.databases()).map(d=>d.name).sort()})";
 await tablet.run("localStorage.setItem('iptvnator-sort-options','kept');const o=indexedDB.open('iptvnator-test',3);o.onupgradeneeded=()=>{const s=o.result.createObjectStore('list',{keyPath:'id'});s.createIndex('byName','name');s.add({id:1,name:'one'});s.add({id:2,name:'two'})};await new Promise(r=>o.onsuccess=r);o.result.close()");
 const past=JSON.parse(await tablet.run('return '+stored));await lib.stop(tablet);
 await app.run("localStorage.setItem('iptvnator-sort-options','kept')");
 await lib.close();
 // A device paired earlier, as pair.rs records it. Pairing itself needs the network and is in hosted.cjs.
 const token=require('node:crypto').randomBytes(32).toString('base64url'),files=fs.readdirSync(path.join(work,'Data'),{recursive:true}).filter(n=>n.endsWith('.db')).map(n=>path.join(work,'Data',n));let paired=0;
 for(const n of files){const db=new(require('node:sqlite').DatabaseSync)(n);if(db.prepare("SELECT 1 FROM sqlite_master WHERE name='server_paired_devices'").get()){db.prepare('INSERT INTO server_paired_devices(id,name,token_digest) VALUES(?,?,?)').run(require('node:crypto').randomUUID(),'Tablet',require('node:crypto').createHash('sha256').update(token).digest('hex'));paired++;}db.close();}
 assert.equal(paired,1);
 console.log('Used the older package',past.keys.length,'saved keys, databases',past.bases.join());
 extract(newer);const names=()=>fs.readdirSync(path.join(work,'Runtime'),{recursive:true}).length;console.log('Runtime entries after extracting',names());
 app=await lib.open();assert.equal(await see(),before);
 // The server comes back by itself, in its mode for paired devices.
 await app.until("(await e.hostedServerControl('status')).state==='running'",30000);
 const again=await lib.eventually('the server',async()=>{const r=await call('/sources',{},token);return r.status===200&&r;});assert.deepEqual(again.body.entries.map(e=>e.source.id).sort(),list.map(s=>s.id).sort());
 console.log('The paired device still sees both sources');
 assert(!fs.existsSync(path.join(work,'Runtime/Backend'))&&!fs.existsSync(path.join(work,'Runtime/Hosted/node.exe')),'Old parts are removed');console.log('Runtime entries after the start',names());
 assert.equal(await app.run("return localStorage.getItem('iptvcraft-sort-options')"),'kept');assert(!/iptvnator/.test(await app.run('return '+stored)));
 const data=fs.readdirSync(path.join(work,'Data'),{recursive:true}).filter(n=>/databases.*\.db$/.test(n));assert(data.length>1&&data.every(n=>/iptvcraft\.db$/.test(n)),data.join());
 // The browser first shows its saved copy of the older web app and takes the new one with a later visit.
 tablet=await lib.browser('Device');await tablet.until("/Fixture account/.test(document.body.innerText)",40000);console.log('The older web app still works with the new server');
 let after;for(let i=0;i<6;i++){await S(4000);await tablet.run('location.reload()').catch(()=>{});await S(1500);await tablet.until("/Fixture account/.test(document.body.innerText)",40000);after=JSON.parse(await tablet.run('return '+stored));if(!/iptvnator/.test(JSON.stringify(after)))break;}
 assert(!/iptvnator/.test(JSON.stringify(after)),JSON.stringify(after));assert.equal(await tablet.run("return localStorage.getItem('iptvcraft-sort-options')"),'kept');
 for(const n of past.bases)assert(after.bases.includes(n.replace(/iptvnator/g,'iptvcraft')),n);
 assert.equal(await tablet.run("const o=indexedDB.open('iptvcraft-test');await new Promise(r=>o.onsuccess=r);const s=o.result.transaction('list').objectStore('list');const g=await new Promise(r=>{const q=s.index('byName').get('two');q.onsuccess=()=>r(q.result)});return o.result.version+':'+g.id"),'3:2');
 assert.deepEqual(tablet.errors,[]);await lib.stop(tablet);console.log('The browser stayed signed in and its data has the new names');
 await lib.close();const r=cp.spawnSync(path.join(work,'IPTVCraft.exe'),['--verify-runtime'],{encoding:'utf8',windowsHide:true});assert.equal(r.status,0,r.stderr);
 console.log('Upgrade checks passed');
}
main().then(()=>process.exit(0),e=>{console.error(e);process.exit(1);});
