'use strict';
const fs=require('node:fs'),path=require('node:path'),os=require('node:os'),crypto=require('node:crypto');
const {execFileSync}=require('node:child_process'),assert=require('node:assert/strict');
const root=path.resolve(__dirname,'../..'),opt=path.join(root,'optz-build');
const label='IPTVCraft_v0.0.2_conservative_optz',file=label+'_x64.zip',folder=path.join(root,label),zip=path.join(folder,file);
const read=p=>fs.readFileSync(p,'utf8').trim(),sha=p=>crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const digest=sha(zip);
assert.equal(digest,'44eddad0a8186c4af647652a4d1e2ae717374242274add7c13d887ffbd53d8a3');
assert.equal(read(path.join(folder,'SHA256SUMS.txt')),digest+'  '+file);
assert.equal(fs.statSync(zip).size,426435229);
const manifest=new Map(read(path.join(opt,'src/manifest.tsv')).split(/\r?\n/).map(line=>{
 const [hash,n,p]=line.split('\t');return ['Portable/Runtime/'+p,[hash,+n]];
}));
const members=execFileSync('tar.exe',['-tf',zip],{encoding:'utf8',windowsHide:true}).trim().split(/\r?\n/).map(x=>x.replaceAll('\\','/'));
const extras=['IPTVCraft.exe','Tools/Import profile.exe','Tools/Verify files.exe','Read me.txt','Notices/Components.txt','Notices/IPTVnator.md','Notices/GPL-2.0.txt'];
assert.deepEqual(members.sort(),[...manifest.keys(),...extras.map(x=>'Portable/'+x)].sort());
assert.equal(members.length,714);
for(const f of members)assert(!/[:\\]|(^|\/)\.\.?\/|\/Data(?:-|\/)/i.test(f)&&f.startsWith('Portable/'));
const tmp=fs.realpathSync(os.tmpdir()),wd=fs.mkdtempSync(path.join(tmp,'IPTVCraft-P01-'));
try{
 const env={...process.env,APPDATA:wd,LOCALAPPDATA:wd,TEMP:wd,TMP:wd,CRAFT_CHECK_X86:'0'};
 const options={cwd:wd,env,windowsHide:true,encoding:'utf8',timeout:180000};
 execFileSync('tar.exe',['-xf',zip],options);
 let bytes=0;
 for(const f of members){
  const p=path.join(wd,f),stat=fs.lstatSync(p);
  assert(stat.isFile());bytes+=stat.size;
  if(manifest.has(f))assert.deepEqual([sha(p),stat.size],manifest.get(f),f);
 }
 assert.equal(bytes,1099733503);
 const smoke=execFileSync(process.execPath,[path.join(opt,'checks/smoke.cjs'),'Portable'],options).trim().split(/\r?\n/).filter(Boolean);
 assert.equal(smoke.length,4);
 for(const d of ['src','checks'])fs.mkdirSync(path.join(wd,d));
 for(const f of ['VERSION','src/app.ico','src/media-panel.js','src/media-panel.css'])fs.copyFileSync(path.join(opt,f),path.join(wd,f));
 for(const f of ['screen','stream','media','players','branding','picker','local-only']){
  const args=f==='players'?['--experimental-vm-modules']:[];
  execFileSync(process.execPath,[...args,path.join(opt,'checks',f+'.cjs')],{...options,stdio:['ignore','pipe','pipe']});
  console.log(f,'passed');
 }
 assert(!fs.existsSync(path.join(wd,'Portable/Data')));
 const result={digest,zipBytes:fs.statSync(zip).size,extractedBytes:bytes,members:members.length,runtimeHashes:manifest.size,smoke,checks:['screen','stream','media','players','branding','picker','local-only'],verifiedUTC:new Date().toISOString()};
 fs.writeFileSync(path.join(__dirname,process.argv.includes('--p15')?'p15-baseline.json':'baseline.json'),JSON.stringify(result,null,2)+'\n');
 console.log(result);
}finally{
 assert.equal(path.dirname(fs.realpathSync(wd)),tmp);
 assert(path.basename(wd).startsWith('IPTVCraft-P01-'));
 assert(!fs.existsSync(path.join(wd,'Portable/Data')));
 for(const entry of fs.readdirSync(wd,{recursive:true,withFileTypes:true}))assert(!entry.isSymbolicLink());
 fs.rmSync(wd,{recursive:true,maxRetries:5});
}
