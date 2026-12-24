'use strict';
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto'),assert=require('node:assert/strict'),{execFileSync}=require('node:child_process');
const work=path.resolve(__dirname,'../target/Player fixtures');
const app=path.resolve(__dirname,'../..');
const label='IPTVCraft_v0.0.2_conservative_optz';
const zip=path.join(app,label,label+'_x64.zip');
const hash=file=>crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const manifest=fs.readFileSync(path.join(app,'optz-build/src/manifest.tsv'),'utf8').trim().split(/\r?\n/).map(x=>x.split('\t')).filter(x=>/^(MPV|VLC)\//.test(x[2]));
fs.mkdirSync(work,{recursive:true});
// The complete MPV is the source of the small one that ships (player/).
const pinned=path.join(work,'Pinned');
if(!fs.existsSync(path.join(pinned,'MPV/mpv.exe'))){
 fs.mkdirSync(pinned,{recursive:true});
 assert.equal(hash(zip),'44eddad0a8186c4af647652a4d1e2ae717374242274add7c13d887ffbd53d8a3');
 execFileSync('tar.exe',['-xf',zip,'--strip-components','2','Portable/Runtime/MPV','Portable/Runtime/VLC'],{cwd:pinned,windowsHide:true});
}
const bytes={};
for(const [digest,n,name] of manifest){
 const p=path.join(pinned,name);
 assert.equal(hash(p),digest,name);
 const id=name.split('/')[0];bytes[id]=(bytes[id]||0)+Number(n);
}
console.log(manifest.length,bytes);
const small=path.resolve(__dirname,'../target/release/mpv.exe'),out=path.join(work,'Runtime/MPV');assert(fs.existsSync(small),'Run player/build.ps1 first');
fs.rmSync(path.join(work,'Runtime'),{recursive:true,force:true});fs.cpSync(path.join(pinned,'VLC'),path.join(work,'Runtime/VLC'),{recursive:true});
// Only listed files. A test of the complete program can leave a cache beside it.
for(const [,,n] of manifest.filter(x=>/^MPV\/(portable_config|mpv)\//.test(x[2]))){fs.mkdirSync(path.dirname(path.join(work,'Runtime',n)),{recursive:true});fs.copyFileSync(path.join(pinned,n),path.join(work,'Runtime',n));}
fs.copyFileSync(small,path.join(out,'mpv.exe'));
const dll=path.join(out,'libmpv-2.dll');fs.copyFileSync(path.join(require('./host-input.cjs'),'Runtime/MPV/libmpv-2.dll'),dll);assert.equal(hash(dll),'4cb5254c4cbbd3c8e47f2f7ce226ff1a52b543baacb6d0a7e80ac8e8a6e5dbf0');
module.exports=work;
