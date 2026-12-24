'use strict';
// Updates the pins of the parts that are put together here from the staged target folders only, never from an installation.
const fs=require('fs'),c=require('crypto'),file='shell/runtime-pins.json';
const p=JSON.parse(fs.readFileSync(file,'utf8').replace(/^\ufeff/,''));delete p.Backend;
for(const [group,r] of [['Hosted','target/Hosted fixtures/Runtime/Hosted'],['MPV','target/Player fixtures/Runtime/MPV'],['FFmpeg','target/Hosted fixtures/Runtime/FFmpeg']]){
 const files=fs.readdirSync(r,{recursive:true}).map(x=>x.replaceAll('\\','/')).filter(n=>fs.lstatSync(r+'/'+n).isFile()&&n!=='libmpv-2.dll').sort();
 const h=c.createHash('sha256');for(const n of files)h.update(n).update('\0').update(c.createHash('sha256').update(fs.readFileSync(r+'/'+n)).digest());
 p[group]=[files.length,h.digest('hex')];console.log(group,...p[group]);
}
fs.writeFileSync(file,JSON.stringify(p,null,2)+'\n');
