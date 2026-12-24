'use strict';
// Compare only. Never refresh trusted pins from an installed runtime.
const fs=require('node:fs'),crypto=require('node:crypto'),assert=require('node:assert/strict');
const manifest=fs.readFileSync('../optz-build/src/manifest.tsv','utf8').split(/\r?\n/);
const hash=()=>crypto.createHash('sha256');
const groups={MPV:'Player fixtures',VLC:'Player fixtures',Hosted:'Hosted fixtures',FFmpeg:'Hosted fixtures',Embedded:'Hosted fixtures','import-runtime':'debug','import-compact':'compact'};
const pins={};
for(const [group,fixture] of Object.entries(groups)){
 const root='target/'+fixture+(group.startsWith('import-')?'/import-runtime':'/Runtime/'+(group==='Embedded'?'MPV':group));
 const files=fs.readdirSync(root,{recursive:true}).map(x=>x.replaceAll('\\','/')).filter(n=>fs.lstatSync(root+'/'+n).isFile()).sort();
 const h=hash();
 for(const n of files){
  if(group==='import-runtime'&&n==='debug.log'||group==='MPV'&&n==='libmpv-2.dll')continue;
  const bytes=fs.readFileSync(root+'/'+n),digest=hash().update(bytes).digest();
  if(['MPV','VLC','FFmpeg'].includes(group)&&n!=='mpv.exe')assert(manifest.includes([digest.toString('hex'),bytes.length,group+'/'+n].join('\t')),n);
  if(group==='Embedded')assert.equal(digest.toString('hex'),'4cb5254c4cbbd3c8e47f2f7ce226ff1a52b543baacb6d0a7e80ac8e8a6e5dbf0');
  h.update(n).update('\0').update(digest);
 }
 pins[group]=[files.filter(n=>(group!=='import-runtime'||n!=='debug.log')&&(group!=='MPV'||n!=='libmpv-2.dll')).length,h.digest('hex')];
}
assert.deepEqual(pins,require('../shell/runtime-pins.json'));
console.log('Verified seven components and compact import variant');
