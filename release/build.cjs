'use strict';
// Stage and zip the x64 candidate from verified local inputs. Never deploys.
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto'),cp=require('node:child_process'),assert=require('node:assert/strict');
const label=process.argv[2];assert.match(label||'',/^v\d+\.\d+\.\d+(_rc\d+)?$/);
const {files:packed,read,zip:reference}=require('../checks/optimized-input.cjs');
process.chdir(path.join(__dirname,'..'));
const out=path.resolve('..','IPTVCraft_'+label);assert(!fs.existsSync(out),'Choose a new label');
const stage=fs.mkdtempSync(path.resolve('target')+'/Stage-');
const main=path.join(stage,'main/Portable');
const walk=dir=>fs.readdirSync(dir,{recursive:true,withFileTypes:true}).filter(e=>{assert(!e.isSymbolicLink());return e.isFile();}).map(e=>path.relative(dir,path.join(e.parentPath,e.name)).replaceAll('\\','/')).sort();
function put(root,name,data){const f=path.join(root,name);fs.mkdirSync(path.dirname(f),{recursive:true});fs.writeFileSync(f,data,{flag:'wx'});}
function tree(from,root,name){for(const f of walk(from))put(root,name+'/'+f,fs.readFileSync(path.join(from,f)));}
const member=n=>cp.execFileSync('tar.exe',['-xOf',reference,'Portable/'+n],{maxBuffer:4e6,windowsHide:true});
put(main,'IPTVCraft.exe',fs.readFileSync('target/candidate/iptvcraft-shell.exe'));
for(const [g,f] of [['MPV','Player'],['Hosted','Hosted'],['FFmpeg','Hosted']])tree(`target/${f} fixtures/Runtime/${g}`,main,'Runtime/'+g);
const text=f=>fs.readFileSync(f,'utf8').replaceAll('@LABEL@',label).replace(/\r?\n/g,'\r\n');
put(main,'Read me.txt',text('release/guide.txt'));
for(const f of ['Verify files.cmd','Use own MPV.cmd','verify.ps1','own-mpv.ps1'])put(main,'Tools/'+f,fs.readFileSync('release/'+f));
// Notices
put(main,'Notices/IPTVnator.md',member('Notices/IPTVnator.md'));
for(const f of fs.readdirSync('release/licenses'))put(main,'Notices/'+f,fs.readFileSync('release/licenses/'+f));
put(main,'Notices/libmpv-provenance.json',member('Runtime/App/resources/app.asar.unpacked/electron-backend/native/embedded-mpv-runtime.json'));
put(main,'Notices/Source/mpv.rs',fs.readFileSync('player/src/main.rs'));
put(main,'Notices/Angular.txt',fs.readFileSync('target/angular/3rdpartylicenses.txt'));
const registry=k=>{const d='toolchain/home/registry/'+k;return path.join(d,fs.readdirSync(d)[0]);};
const src=registry('src'),cache=registry('cache'),audit=require('../checks/p14-audit.json'),texts=new Map(),missing=[];
const locked=fs.readFileSync('shell/Cargo.lock','utf8').replace(/\r/g,'');
for(const c of audit.crates){
 const [name,version]=c.name.split(' ');assert(locked.includes(`name = "${name}"\nversion = "${version.slice(1)}"`),c.name);
 const id=name+'-'+version.slice(1),dir=path.join(src,id),found=fs.readdirSync(dir).filter(n=>/^(licen[sc]e|copying|notice|unlicense)/i.test(n)&&fs.statSync(path.join(dir,n)).isFile());
 if(!found.length)missing.push(`${id}  ${c.license}`);
 for(const f of found){const t=fs.readFileSync(path.join(dir,f),'utf8').replace(/\r/g,'').trim();if(!texts.has(t))texts.set(t,[]);texts.get(t).push(`${id}  ${c.license}`);}
 if(c.license.includes('MPL'))put(main,'Notices/Source/'+id+'.crate',fs.readFileSync(path.join(cache,id+'.crate')));
}
put(main,'Notices/Rust.txt',['Rust libraries in IPTVCraft.exe. Build-only packages are included.','Packages without their own license file: '+missing.join(', '),...[...texts].map(([t,n])=>'='.repeat(70)+'\n'+[...new Set(n)].join('\n')+'\n\n'+t)].join('\n\n')+'\n');
// JavaScript packages that the pages use, and two whose way of reading lists the Rust code follows.
const names=new Set(['@noble/hashes','iptv-playlist-parser','epg-parser'].filter(n=>packed['node_modules/'+n+'/package.json']));assert(names.has('@noble/hashes')&&names.has('iptv-playlist-parser'));
const rows=[],gaps=[];
for(const n of [...names].sort()){
 const base='node_modules/'+n+'/',own=Object.keys(packed).filter(k=>k.startsWith(base)&&/^(license|licence|notice|copying)([.-].*)?$/i.test(k.slice(base.length))&&!packed[k].unpacked);
 const p=packed[base+'package.json'];
 if(!p||p.unpacked){gaps.push(n);continue;}
 const j=JSON.parse(read(base+'package.json')),who=j.author?.name||j.author||'';
 if(!own.length)gaps.push(n);
 rows.push('='.repeat(70)+`\n${n} ${j.version}  ${j.license}  ${who}  ${j.repository?.url||j.repository||''}\n\n`+own.map(k=>read(k)).join('\n'));
}
put(main,'Notices/JavaScript.txt','JavaScript packages beside those in Angular.txt.\n\nNo license file in the pinned input for: '+(gaps.join(', ')||'none')+'\n\n'+rows.join('\n\n')+'\n');
put(main,'Notices/Components.txt',text('release/components.txt'));
const summary={label,packages:{}};
fs.mkdirSync(out);
const sums=[],jobs=[],pack=require('node:util').promisify(cp.execFile);
for(const [root,file,list] of [[main,`IPTVCraft_${label}_x64.zip`,'Manifest.tsv']]){
 let bytes=0;
 put(root,list,walk(root).map(n=>{const b=fs.readFileSync(path.join(root,n));bytes+=b.length;return [crypto.createHash('sha256').update(b).digest('hex'),b.length,n].join('\t');}).join('\n')+'\n');
 const z=path.join(out,file);
 jobs.push(pack('tar.exe',['-a','--options','zip:compression-level=9','-cf',z,'-C',path.dirname(root),'Portable'],{windowsHide:true}).then(()=>{
 const h=crypto.createHash('sha256').update(fs.readFileSync(z)).digest('hex');
 sums.push(h+'  '+file);
 summary.packages[file]={zipBytes:fs.statSync(z).size,extractedBytes:bytes,files:walk(root).length,sha256:h};
 }));
}
(async()=>{
await Promise.all(jobs);
fs.writeFileSync(out+'/SHA256SUMS.txt',sums.join('\n')+'\n');
fs.writeFileSync(`checks/p16-${label.split('_')[1]||label}-size.json`,JSON.stringify({...summary,shell:fs.statSync(path.join(main,'IPTVCraft.exe')).size,referenceZip:fs.statSync(reference).size,rustWithoutNotice:missing,hostedWithoutNotice:gaps},null,2)+'\n');
assert.equal(path.dirname(fs.realpathSync(stage)),fs.realpathSync('target'));
fs.rmSync(stage,{recursive:true});
console.log(summary,{missing,gaps});
})().catch(e=>{console.error(e);process.exitCode=1;});
