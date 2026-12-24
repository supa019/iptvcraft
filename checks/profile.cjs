'use strict';
process.env.IPTVCRAFT_PANELS='1'; // The small panels of the shell, debug builds only.
const fs=require('node:fs'),path=require('node:path'),{DatabaseSync}=require('node:sqlite');
const {spawnSync}=require('node:child_process'),assert=require('node:assert/strict'),crypto=require('node:crypto');
const target=path.resolve(__dirname,'../target');
const root=fs.mkdtempSync(path.join(target,'Migration test '));
console.log(root);
const exe=path.join(root,'IPTVCraft.exe');
fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),exe);
const hash=b=>crypto.createHash('sha256').update(b).digest('hex');
function digest(dir){
 return hash(JSON.stringify(fs.readdirSync(dir,{recursive:true}).sort().map(k=>{
 const p=path.join(dir,k);return [k,fs.statSync(p).isFile()?hash(fs.readFileSync(p)):null];
 })));
}
function run(cmd,args,code=0){
 const r=spawnSync(cmd,args,{windowsHide:true,timeout:30000,encoding:'utf8',env:{...process.env,IPTVCRAFT_FIXTURE_DIAG:'1'}});
 assert.equal(r.status,code,String(r.error||r.stderr));
 return r.stdout.trim();
}
const command=(id,args,code)=>run(exe,['--profile',id,...args],code);
const folder=id=>path.join(root,'Data/Profiles/user-'+id);
const active=id=>path.join(folder(id),'active');
const dbfile=dir=>['iptvcraft.db','iptvnator.db'].map(n=>path.join(dir,'databases',n)).find(f=>fs.existsSync(f))||path.join(dir,'databases/iptvnator.db');
const legacy=path.join(root,'Original 移動');
const browser=path.join(legacy,'Profile');
fs.mkdirSync(browser,{recursive:true});
fs.mkdirSync(path.join(legacy,'databases'));
const db=new DatabaseSync(dbfile(legacy));
db.exec(fs.readFileSync(path.resolve(__dirname,'../../../iptvnator/libs/shared/database/src/lib/testing/fixtures/v0.24.0-schema.sql'),'utf8'));
db.exec(`ALTER TABLE categories ADD COLUMN locked INTEGER DEFAULT 0;
 INSERT INTO playlists(id,name,type) VALUES('p','Québec','xtream');
 INSERT INTO categories(id,playlist_id,name,type,xtream_id,locked) VALUES(1,'p','General','live',1,0),(2,'p','Locked','live',2,1);
 INSERT INTO content(id,category_id,title,xtream_id,type) VALUES(1,1,'Café 東京 One',1,'live'),(2,2,'Café 東京 Two',2,'live');
 INSERT INTO playback_positions(playlist_id,content_xtream_id,content_type,position_seconds) VALUES('p',1,'vod',57);
 INSERT INTO app_state(key,value) VALUES('liveTv','{"layout":"grid","player":"mpv"}');`);
const salt=crypto.randomBytes(16);
db.prepare('INSERT INTO app_state(key,value) VALUES(?,?)').run('parental-lock:pin',['v1',100000,salt.toString('base64'),crypto.pbkdf2Sync('4826',salt,100000,32,'sha256').toString('base64')].join('$'));
db.close();
fs.writeFileSync(path.join(browser,'config.json'),JSON.stringify({language:'fr',theme:'dark'}));
// Use a separate Electron application for fixture creation.
const seed=path.join(root,'seed');
fs.cpSync(path.join(target,process.argv.includes('--compact')?'compact/import-runtime':'debug/import-runtime'),path.join(root,'import-runtime'),{recursive:true});
fs.cpSync(path.join(root,'import-runtime'),seed,{recursive:true});
const script=path.join(seed,'resources/app/export.cjs');
const js=`(async()=>{
 localStorage.setItem('fixture','東京');
 const open=indexedDB.open('ngStorage',1);
 open.onupgradeneeded=()=>open.result.createObjectStore('localStorage');
 const db=await new Promise((ok,fail)=>{open.onsuccess=()=>ok(open.result);open.onerror=fail});
 const tx=db.transaction('localStorage','readwrite');
 tx.objectStore('localStorage').put({language:'fr',player:'mpv',fixture:'Québec'},'settings');
 await new Promise((ok,fail)=>{tx.oncomplete=ok;tx.onabort=fail});
 db.close();
})()`;
fs.writeFileSync(script,fs.readFileSync(script,'utf8').replace(' const result=await win',' await win.webContents.executeJavaScript('+JSON.stringify(js)+');\n const result=await win'));
run(path.join(seed,'IPTVCraft-Import.exe'),['--user-data-dir='+browser]);
assert.equal(JSON.parse(fs.readFileSync(path.join(browser,'storage.json'))).databases.length,1);
fs.unlinkSync(path.join(browser,'storage.json'));
const original=digest(legacy),name='Famille',load=['--import',legacy];
const counts=JSON.parse(command(name,load));
assert.deepEqual(counts,{playlists:1,categories:2,content:2,playback_positions:1,app_state:2,favorites:0,recently_viewed:0});
assert.equal(JSON.parse(fs.readFileSync(path.join(active(name),'pending.json'))).databases[0].stores[0].values[0].fixture,'Québec');
assert.equal(JSON.parse(fs.readFileSync(path.join(active(name),'Profile/config.json'))).language,'fr');
assert.deepEqual(JSON.parse(command(name,load)),counts);
assert.equal(digest(legacy),original);
console.log('Populated import, repeat, config, IndexedDB and original hashes OK');
function ui(id,title){
 console.log(run('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'profile-ui.ps1'),exe,id,title]));
}
ui(name,'Library 1');
ui('Other','Empty');
ui(name,'Library 2');
const snapshot=new DatabaseSync(dbfile(active(name)),{readOnly:true});
assert.equal(snapshot.prepare('SELECT position_seconds FROM playback_positions').get().position_seconds,57);
snapshot.close();
const before=digest(active(name));
function refused(args){
 command(name,args,1);
 assert.equal(digest(active(name)),before);
}
const bad=path.join(root,'Invalid');
fs.mkdirSync(path.join(bad,'databases'),{recursive:true});
fs.writeFileSync(dbfile(bad),'invalid');
refused(['--import',bad]);
const held=new DatabaseSync(dbfile(legacy),{readOnly:true});
held.exec('BEGIN; SELECT * FROM playlists');
refused(load);
held.close();
const wal=path.join(root,'Pending');
fs.cpSync(legacy,wal,{recursive:true});
const writer=new DatabaseSync(dbfile(wal));
writer.exec("PRAGMA journal_mode=WAL; UPDATE playlists SET name='WAL'");
assert(fs.statSync(dbfile(wal)+'-wal').size>0);
const saved=digest(wal);
refused(['--import',wal]);
assert.equal(digest(wal),saved);
writer.close();
command(name,['--reset']);
assert.equal(digest(active(name)),before);
assert.equal(digest(legacy),original);
console.log('Invalid, exclusive lock, WAL, cancelled reset and isolation OK');
const backup=command(name,['--backup']);
assert.match(backup,/^backup-\d+$/);
const savedBackup=digest(path.join(folder(name),backup));
command(name,['--reset-confirmed']);
ui(name,'Empty');
command(name,['--rollback']);
ui(name,'Library 3');
command(name,['--restore',backup]);
assert.equal(digest(path.join(folder(name),backup)),savedBackup);
ui(name,'Library 3');
const current=digest(active(name));
fs.writeFileSync(path.join(folder(name),backup,'Profile/config.json'),'broken export');
command(name,['--restore',backup],1);
assert.equal(digest(active(name)),current);
// Exact filesystem state at the interruption between renaming active and publishing stage.
const previous=path.join(folder(name),'previous');
fs.renameSync(previous,path.join(folder(name),'saved-for-test'));
fs.renameSync(active(name),previous);
fs.mkdirSync(path.join(folder(name),'stage-123'));
fs.writeFileSync(path.join(folder(name),'stage-123/partial'),'incomplete');
ui(name,'Library 4');
assert.equal(digest(legacy),original);
console.log('Backup, restore, corrupt export, reset, rollback, interrupted publish and source preservation OK');
