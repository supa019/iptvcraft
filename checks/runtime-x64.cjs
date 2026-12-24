'use strict';
// Local disposable measurement only. Copy code and notices, never profiles.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict'),cp=require('node:child_process');
const base=fs.realpathSync('target'),root=fs.mkdtempSync(path.join(base,'Runtime-'));
console.log(path.basename(root));
const exe=path.join(root,'IPTVCraft.exe'),runtime=path.join(root,'Runtime');
fs.copyFileSync(path.join(base,'measure/iptvcraft-shell.exe'),exe);
const input=source=>path.join(base,source);
fs.cpSync(input('Player fixtures/Runtime/MPV'),path.join(runtime,'MPV'),{recursive:true});
for(const group of ['Hosted','FFmpeg'])fs.cpSync(input('Hosted fixtures/Runtime/'+group),path.join(runtime,group),{recursive:true});
fs.copyFileSync(input('Embedded fixtures/Runtime/MPV/libmpv-2.dll'),path.join(runtime,'MPV/libmpv-2.dll'));
fs.cpSync(input(process.argv.includes('--compact')?'compact/import-runtime':'debug/import-runtime'),path.join(root,'import-runtime'),{recursive:true});
function verify(status){
 const r=cp.spawnSync(exe,['--verify-runtime','--complete'],{cwd:root,windowsHide:true,timeout:60000,encoding:'utf8'});
 assert.equal(r.status,status);
 assert.match(r.stdout+r.stderr,status?/Runtime integrity check failed/:/bundled runtime verified/);
 assert(!fs.existsSync(path.join(root,'Data')));
}
verify(0);
for(const name of ['MPV/mpv.exe','MPV/libmpv-2.dll','Hosted/web/index.html','Hosted/hosted-backend/tv-setup/setup.js','FFmpeg/ffmpeg.exe','../import-runtime/resources/app/export.cjs']){
 const file=path.join(runtime,name);
 const saved=path.join(root,'withheld');
 assert(file.startsWith(root+path.sep)&&fs.realpathSync(file)===file);
 fs.renameSync(file,saved);
 try{verify(1)}finally{fs.renameSync(saved,file)}
}
verify(0);
console.log('Combined measurement shell, six missing-component refusals and recovery passed');
for(const dir of [runtime,path.join(root,'import-runtime')]){
 assert.equal(path.dirname(fs.realpathSync(dir)),root);
 assert.equal(fs.realpathSync(dir),dir);
 fs.rmSync(dir,{recursive:true});
}
