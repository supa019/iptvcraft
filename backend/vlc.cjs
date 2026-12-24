'use strict';
// Where VLC is installed: the entry of its installer, the usual folders, then what Windows lists for videos (apps.cjs).
const fs=require('node:fs'),path=require('node:path').win32,{spawnSync}=require('node:child_process');
let registered,listed;
function fromRegistry(){
 if(registered&&fs.existsSync(registered))return registered;
 const reg=path.join(process.env.SystemRoot||'C:\\Windows','System32','reg.exe');
 for(const root of ['HKLM','HKCU'])for(const view of ['/reg:64','/reg:32']){
  const r=spawnSync(reg,['query',root+'\\SOFTWARE\\VideoLAN\\VLC','/v','InstallDir',view],{encoding:'utf8',windowsHide:true,timeout:3000});
  const dir=/InstallDir\s+REG_SZ\s+(.+?)\s*$/m.exec(r.stdout||'')?.[1];
  if(dir&&fs.existsSync(path.join(dir,'vlc.exe')))return registered=path.join(dir,'vlc.exe');
 }
}
const usual=()=>[process.env.ProgramW6432,process.env.ProgramFiles,process.env['ProgramFiles(x86)']].filter(Boolean).map(p=>path.join(p,'VideoLAN','VLC','vlc.exe'));
exports.paths=()=>{
 const found=usual().filter(p=>fs.existsSync(p));
 // The registry needs a process, so ask it only when the usual folders have none.
 return [...new Set([...found,...(found.length?[]:[fromRegistry()]),listed].filter(Boolean))];
};
exports.listed=p=>{listed=p;};
