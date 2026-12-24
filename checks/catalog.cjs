'use strict';
process.env.IPTVCRAFT_PANELS='1'; // The small panels of the shell, debug builds only.
const {createServer}=require('node:http'),{DatabaseSync}=require('node:sqlite');
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict'),exec=require('node:util').promisify(require('node:child_process').execFile);
const target=path.resolve(__dirname,'../target'),root=fs.mkdtempSync(path.join(target,'Library test '));
console.log(root);
const exe=path.join(root,'IPTVCraft.exe');
fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),exe);
const data=path.join(root,'Data/Profiles/user-Library/active');
const wave=Buffer.alloc(320044);
wave.write('RIFF');wave.writeUInt32LE(wave.length-8,4);wave.write('WAVEfmt ',8);wave.writeUInt32LE(16,16);
wave.writeUInt16LE(1,20);wave.writeUInt16LE(1,22);wave.writeUInt32LE(16000,24);wave.writeUInt32LE(32000,28);
wave.writeUInt16LE(2,32);wave.writeUInt16LE(16,34);wave.write('data',36);wave.writeUInt32LE(wave.length-44,40);
for(let i=44;i<wave.length;i+=2)wave.writeInt16LE(Math.round(300*Math.sin(i/12)),i);
const image=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=','base64');
let base,archive,range=0,retry=0,failover=0;
const server=createServer((req,res)=>{
 const {pathname:p,searchParams:q}=new URL(req.url,base);
 const send=obj=>res.end(JSON.stringify(obj));
 if(p.endsWith('/player_api.php')){
  switch(q.get('action')){
   case null:return send({user_info:{auth:1,status:'Active'},server_info:{timezone:'Asia/Kolkata'}});
   case 'get_live_streams':return send([{stream_id:1,name:'News',category_id:1,tv_archive:1,tv_archive_duration:3}]);
   case 'get_live_categories':return send([{category_id:1,category_name:'World'}]);
   case 'get_vod_info':return send({movie_data:{container_extension:'wav'},info:{plot:'Legacy plot'}});
   case 'get_vod_streams':return send([{stream_id:2,name:'Double',category_id:2,year:'2026',tmdb_id:'22',container_extension:'wav',stream_icon:base+'/cover.png'}]);
   case 'get_series':return send([{series_id:3,name:'Season',category_id:3}]);
   case 'get_series_info':return send({episodes:{1:[2,1].map(n=>({season:1,episode_num:n,title:'Part '+n,id:10+n,container_extension:'wav'}))}});
  }
 }
 if(p.includes('/timeshift/')){res.writeHead(404);return res.end();}
 if(p==='/good/streaming/timeshift.php')archive=q;
 if(p==='/movie/22'&&req.headers.authorization==='Bearer test')return send({id:22,credits:{cast:[{name:'Ada Example'}]},overview:'A local film',vote_average:9});
 if(p==='/cover.png')return res.end(image);
 if(p.startsWith('/bad/movie/')){failover++;res.writeHead(503);return res.end();}
 if(p==='/retry.wav'&&!retry++){res.writeHead(503);return res.end();}
 if(p==='/record.wav'){
  res.write(wave);
  const timer=setInterval(()=>res.write(Buffer.alloc(8192)),25);
  res.on('close',()=>clearInterval(timer));return;
 }
 let offset=0;
 if(req.headers.range){
  assert.equal(req.headers['if-range'],'"fixture"');
  range++;offset=Number(req.headers.range.slice(6,-1));
  res.statusCode=206;res.setHeader('Content-Range','bytes '+offset+'-'+(wave.length-1)+'/'+wave.length);
 }
 res.setHeader('ETag','"fixture"');
 res.setHeader('Content-Length',wave.length-offset);
 if(p.includes('/movie/')||p==='/interrupt.wav'){
  const timer=setInterval(()=>{
   res.write(wave.subarray(offset,offset+8192));offset+=8192;
   if(offset>=wave.length){clearInterval(timer);res.end();}
  },p==='/interrupt.wav'&&!offset?100:22);
  res.on('close',()=>clearInterval(timer));return;
 }
 res.end(wave.subarray(offset));
});
async function main(){
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 const port=server.address().port;
 base='http://127.0.0.1:'+port;
 await exec(exe,['--profile','Library','--reset-confirmed'],{windowsHide:true});
 const db=new DatabaseSync(path.join(data,'databases/iptvcraft.db'));
 db.exec(`INSERT INTO playlists(id,name,type) VALUES ('old','Legacy','xtream');
 INSERT INTO categories(id,name,playlist_id,type,xtream_id,hidden,locked) VALUES (1,'Classic','old','movies',1,0,0),(2,'Hidden','old','movies',2,1,0),(3,'Locked','old','movies',3,0,1);
 INSERT INTO content(id,category_id,title,xtream_id,type) VALUES (1,1,'Film 東京',7,'movie'),(2,2,'Should hide',8,'movie'),(3,3,'Should lock',9,'movie');
 INSERT INTO favorites(playlist_id,content_id) VALUES ('old',1),('old',2),('old',3);
 INSERT INTO recently_viewed(playlist_id,content_id) VALUES ('old',1),('old',3);
 INSERT INTO playback_positions(playlist_id,content_xtream_id,content_type,position_seconds,duration_seconds) VALUES ('old',7,'vod',25,100);`);
 db.exec("INSERT INTO playlists(id,name,type,favorites,recently_viewed) VALUES ('m','Original','m3u-file','[]','[]');CREATE TABLE playlist_payloads(playlist_id TEXT PRIMARY KEY,payload TEXT NOT NULL);");
 db.prepare("UPDATE playlists SET serverUrl=?,username='user',password='pass',userAgent='Imported' WHERE id='old'").run(base+'/good');
 const urls=['Visible','Secret','Hidden'].map(name=>base+'/'+name);
 db.prepare("UPDATE playlists SET favorites=?, recently_viewed=? WHERE id='m'").run(JSON.stringify(urls),JSON.stringify([{url:urls[0]}]));
 db.prepare('INSERT INTO playlist_payloads VALUES(?,?)').run('m',JSON.stringify({hiddenGroupTitles:['Hidden'],playlist:{items:urls.map((url,i)=>({name:'Imported '+i,url,group:{title:['Visible','Secret','Hidden'][i]}}))}}));
 db.prepare('INSERT INTO app_state(key,value) VALUES(?,?)').run('parental-lock:locks',JSON.stringify({m:{m3u:['Secret']}}));
 db.close();
 const downloads=path.join(data,'Downloads');
 fs.mkdirSync(downloads,{recursive:true});
 fs.mkdirSync(path.join(downloads,'craft-'+'a'.repeat(32)+'.part'));
 fs.mkdirSync(path.join(data,'../Picked 東京'),{recursive:true});
 async function ui(id,expected){
  const r=await exec('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'profile-ui.ps1'),exe,id,expected,'catalog'],{windowsHide:true,timeout:45000,env:{...process.env,IPTVCRAFT_TEST_PORT:String(port),IPTVCRAFT_TEST_PHASE:expected}});
  console.log(r.stdout.trim());
 }
 await ui('Library','First');
 console.log((await exec('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'reveal.ps1'),downloads],{windowsHide:true})).stdout.trim());
 const files=()=>fs.readdirSync(downloads,{withFileTypes:true}).filter(x=>x.isFile()).map(x=>x.name);
 assert(files().some(f=>f.endsWith('.part')));
 const saved=files().find(f=>f.endsWith('.wav')&&fs.statSync(path.join(downloads,f)).size===wave.length);
 assert(saved);assert.deepEqual(fs.readFileSync(path.join(downloads,saved)),wave);
 fs.unlinkSync(path.join(downloads,saved));
 const picked=fs.readdirSync(path.join(data,'../Picked 東京'));assert(picked.length===1&&picked[0].endsWith('.wav'),'chosen folder '+picked);
 assert.equal(archive.get('start'),'2026-12-20:23-30');assert.equal(archive.get('duration'),'45');
 await ui('Other','Isolated');
 await ui('Library','Restart');
 assert.equal(files().length,0);
 assert(range>=2&&retry>=2&&failover>=1);
 console.log('Library checks passed',{range,retry,failover});
}
main().catch(e=>{console.error(e.stderr||e.stack);process.exitCode=1;}).finally(()=>{server.closeAllConnections();server.close();});
