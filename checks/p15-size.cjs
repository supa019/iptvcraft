'use strict';
const fs=require('node:fs'),path=require('node:path'),z=require('node:zlib'),cp=require('node:child_process'),assert=require('node:assert/strict');
const {zip}=require('./optimized-input.cjs'),before=require('./p14-final-size.json'),baseline=require('./p15-baseline.json');
const compact=process.argv.includes('--compact');
const root=fs.mkdtempSync(path.resolve('target')+'/P15-');
console.log(path.basename(root));
const out=path.join(root,'Tauri');
fs.mkdirSync(out);
const run=(cmd,args)=>cp.execFileSync(cmd,args,{cwd:root,windowsHide:true,timeout:180000});
run('tar.exe',['-xf',zip]);
const groups={};
function add(group,p,n){
 const s=fs.lstatSync(p);
 assert(s.isFile()&&!s.isSymbolicLink()&&!/(^|\/)Data\//i.test(n));
 const data=fs.readFileSync(p);
 const size=z.deflateRawSync(data,{level:9}).length;
 const g=groups[group]??={files:0,bytes:0,deflate:0,zipEntries:0};
 g.files++;g.bytes+=s.size;g.deflate+=size;
 g.zipEntries+=Math.min(size,s.size)+76+2*Buffer.byteLength('Portable/'+n);
}
const tree=(dir,fn)=>{
 for(const name of fs.readdirSync(dir,{recursive:true})){
  const file=path.join(dir,name),stat=fs.lstatSync(file);
  assert(!stat.isSymbolicLink());
  if(stat.isFile())fn(file,name.replaceAll('\\','/'));
 }
};
tree(path.join(root,'Portable'),(p,n)=>add('electron',p,n));
assert.equal(groups.electron.bytes,baseline.extractedBytes);
assert.equal(groups.electron.files,714);
function copy(group,p,n){
 const dest=path.join(out,n);fs.mkdirSync(path.dirname(dest),{recursive:true});
 fs.copyFileSync(p,dest,fs.constants.COPYFILE_EXCL);add(group,dest,n);
}
copy('shell','target/measure/iptvcraft-shell.exe','IPTVCraft.exe');
assert(groups.shell.bytes>0);
for(const group of ['MPV','VLC','Hosted','FFmpeg']){
 const folder=['MPV','VLC'].includes(group)?'Player fixtures':'Hosted fixtures';
 tree('target/'+folder+'/Runtime/'+group,(p,n)=>copy(group,p,'Runtime/'+group+'/'+n));
}
copy('embedded','target/Embedded fixtures/Runtime/MPV/libmpv-2.dll','Runtime/MPV/libmpv-2.dll');
tree(compact?'target/compact/import-runtime':'target/debug/import-runtime',(p,n)=>{if(n!=='debug.log')copy('import',p,'import-runtime/'+n)});
tree(path.join(root,'Portable/Notices'),(p,n)=>copy('baselineNotices',p,'Notices/'+n));
run(path.join(out,'IPTVCraft.exe'),['--verify-runtime','--complete']);
const combine=names=>names.reduce((s,n)=>({files:s.files+groups[n].files,bytes:s.bytes+groups[n].bytes,zipEstimate:s.zipEstimate+groups[n].zipEntries}),{files:0,bytes:0,zipEstimate:22});
const full=Object.keys(groups).filter(k=>k!=='electron');
const cases={electron:combine(['electron']),shell:combine(['shell']),embedded:combine(['shell','embedded','baselineNotices']),withPlayers:combine(['shell','embedded','MPV','VLC','baselineNotices']),withoutImport:combine(full.filter(k=>k!=='import')),withImport:combine(full)};
const webview=path.join(process.env['ProgramFiles(x86)'],'Microsoft','EdgeWebView','Application');
const versions=fs.readdirSync(webview).filter(n=>/^\d+(\.\d+){3}$/.test(n)&&fs.existsSync(path.join(webview,n,'msedgewebview2.exe')));
const shared=[];
for(const version of versions){
 const v={version,bytes:0,files:0};tree(path.join(webview,version),(_,n)=>{v.bytes+=fs.statSync(path.join(webview,version,n)).size;v.files++});shared.push(v);
}
const report={fixture:path.basename(root),previousShell:before.after.bytes,shellDelta:groups.shell.bytes-before.after.bytes,referenceZip:baseline.zipBytes,groups,cases,shared};
fs.writeFileSync(compact?'checks/p15-compact.json':'checks/p15-size.json',JSON.stringify(report,null,2)+'\n');
console.log(cases,shared);
