'use strict';
process.env.IPTVCRAFT_PANELS='1'; // The small panels of the shell, debug builds only.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {spawnSync}=require('node:child_process');
const target=path.resolve('target'),root=fs.mkdtempSync(path.join(target,'Recovery-'));
console.log(path.basename(root));
const exe=path.join(root,'IPTVCraft.exe');
fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),exe);
const sentinel='private-'+require('node:crypto').randomUUID();
const run=(args,status,expected)=>{
 const r=spawnSync(exe,args,{windowsHide:true,cwd:root,encoding:'utf8',timeout:45000,env:{...process.env,IPTVCRAFT_FIXTURE_DIAG:'1'}});
 const output=r.stdout+r.stderr;
 assert(!output.includes(sentinel)&&!output.includes(root),'private data in output');
 assert.equal(r.status,status,'unexpected exit');
 assert.match(output,expected);
};
const verify=['--verify-runtime'],bad=/Runtime integrity check failed/;
run(verify,0,/verified/);
run([...verify,'--complete'],1,bad);
const bin=path.join(root,'Runtime/FFmpeg');
// A newer version extracted over an older one: its leftovers go, a file of somebody else stays.
const runtime=path.join(root,'Runtime'),old=['MPV/mpv.com','MPV/doc/manual.pdf','FFmpeg/ffprobe.exe','Backend/node_modules/axios/index.js'],other=path.join(runtime,'keep.txt');
for(const n of old){fs.mkdirSync(path.dirname(path.join(runtime,n)),{recursive:true});fs.writeFileSync(path.join(runtime,n),'old');}
fs.writeFileSync(other,'mine');spawnSync(exe,verify,{cwd:root,windowsHide:true,timeout:60000});
for(const n of old)assert(!fs.existsSync(path.join(runtime,n)),n);assert(fs.existsSync(other));fs.rmSync(other);
for(const n of ['MPV','FFmpeg','Backend'])fs.rmSync(path.join(runtime,n),{recursive:true,force:true});
fs.cpSync(path.join(target,'Hosted fixtures/Runtime/FFmpeg'),bin,{recursive:true});
run(verify,0,/verified/);
// An own MPV library is refused until its checksum is allowed, and only that one file then.
const player=path.join(runtime,'MPV'),dll=path.join(player,'libmpv-2.dll'),allow=path.join(runtime,'own-mpv.txt'),touch=(f,at)=>{const d=fs.openSync(f,'r+'),c=Buffer.alloc(1);fs.readSync(d,c,0,1,at);c[0]^=1;fs.writeSync(d,c,0,1,at);fs.closeSync(d);},sum=f=>require('node:crypto').createHash('sha256').update(fs.readFileSync(f)).digest('hex');
fs.cpSync(path.join(target,'Player fixtures/Runtime/MPV'),player,{recursive:true});run(verify,0,/verified/);
touch(dll,80);run(verify,1,bad);
fs.writeFileSync(allow,'');run(verify,1,bad);
fs.writeFileSync(allow,sum(dll).toUpperCase()+'\r\n');run(verify,0,/verified/);
touch(dll,81);run(verify,1,bad);touch(dll,81);run(verify,0,/verified/);
fs.mkdirSync(player+'/portable_config/cache');fs.writeFileSync(player+'/portable_config/playback-status.txt','x');fs.writeFileSync(player+'/portable_config/cache/shader_0c5c4c815d39a239','x');run(verify,0,/verified/);
fs.writeFileSync(player+'/portable_config/cache/other.dll','x');run(verify,1,bad);fs.rmSync(player+'/portable_config/cache/other.dll');run(verify,0,/verified/);
touch(path.join(player,'mpv.exe'),80);fs.appendFileSync(allow,sum(path.join(player,'mpv.exe')));run(verify,1,bad);
fs.rmSync(allow);fs.rmSync(player,{recursive:true});run(verify,0,/verified/);
const file=path.join(bin,'ffmpeg.exe');
const fd=fs.openSync(file,'r+'),b=Buffer.alloc(1);
fs.readSync(fd,b,0,1,512);b[0]^=1;fs.writeSync(fd,b,0,1,512);fs.closeSync(fd);
run(verify,1,bad);
fs.copyFileSync(path.join(target,'Hosted fixtures/Runtime/FFmpeg/ffmpeg.exe'),file);
run(verify,0,/verified/);
fs.writeFileSync(path.join(bin,sentinel+'.dll'),'fixture');
run(verify,1,bad);
assert(!fs.existsSync(path.join(root,'Data')));
run(['--profile','../'+sentinel],1,/Invalid profile/);
const db=path.join(root,'Data/Profiles/user-Test/active/databases/iptvcraft.db');
fs.mkdirSync(path.dirname(db),{recursive:true});
fs.writeFileSync(db,sentinel);
run(['--profile','Test'],1,/Invalid database/);
assert(fs.readFileSync(db,'utf8')===sentinel);
assert(!fs.existsSync(path.join(path.dirname(db),'../WebView2/EBWebView')));
console.log('Verified optional absence, clean runtime, damaged binary, repair, extra file, profile isolation, redaction and corrupt database refusal');
