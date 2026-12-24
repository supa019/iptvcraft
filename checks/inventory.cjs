'use strict';
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const root=path.resolve(__dirname,'../..'),opt=path.join(root,'optz-build');
const label='IPTVCraft_v0.0.2_conservative_optz',zip=path.join(root,label,label+'_x64.zip');
const proof=JSON.parse(fs.readFileSync(path.join(__dirname,'baseline.json')));
assert.equal(require('node:crypto').createHash('sha256').update(fs.readFileSync(zip)).digest('hex'),proof.digest);
const b=require('node:child_process').execFileSync('tar.exe',['-xOf',zip,'Portable/Runtime/App/resources/app.asar'],{maxBuffer:100000000,windowsHide:true});
const h=JSON.parse(b.subarray(16,16+b.readUInt32LE(12))),base=8+b.readUInt32LE(4),files={};
function index(tree,p=''){for(const [n,f] of Object.entries(tree)){if(f.files)index(f.files,p+n+'/');else files[p+n]=f}}
index(h.files);
const read=k=>{const f=files[k];assert(f&&!f.unpacked,k);const i=base+Number(f.offset);return b.toString('utf8',i,i+f.size)};
const keys=Object.keys(files),backend=keys.filter(k=>/^(electron-backend|hosted-backend)\/.*\.c?js$/.test(k));
const ui=JSON.parse(read('web/assets/i18n/en.json'));
const p=read(backend[5]);let api;
const empty=()=>{},stub=new Proxy({},{get:()=>empty});
const electron={contextBridge:{exposeInMainWorld:(name,obj)=>{if(name==='electron')api=obj}},ipcRenderer:stub,webFrame:stub};
require('node:vm').runInNewContext(p,{TextEncoder,TextDecoder,URL,exports:{},require:k=>{if(k==='electron')return electron;throw Error(k)},document:{readyState:'loading',addEventListener:empty},window:{addEventListener:empty},process:{platform:'win32',env:{},versions:{},argv:[]},console:{log:empty,debug:empty,warn:empty,error:empty}},{timeout:2000});
assert.equal(Object.keys(api).length,227);
const unique=x=>[...new Set(x)].sort();
const matches=(s,re)=>unique([...s.matchAll(re)].map(m=>m[1]));
const desktop=backend.filter(k=>k.startsWith('electron-backend/')).map(read).join('\n');
const symbols=Object.fromEntries([...desktop.matchAll(/(?:exports\.|const )([A-Z][A-Z_0-9]*)\s*=\s*['"]([\w:-]+)['"]/g)].map(m=>m.slice(1)));
function calls(s){
 return [...s.matchAll(/\b(ipcRenderer|ipcMain|webContents)\.(invoke|sendSync|send|on|once|removeAllListeners|removeListener|handle|handleOnce)\(\s*([^,\n)]{1,110})/g)].map(([,port,op,raw])=>{
  const name=raw.trim().split('.').pop();
  const channel=/^['"]/.test(raw)?raw.slice(1,-1):symbols[name]||raw.trim();
  return {port,op,channel};
 });
}
const body=p.split('const electronApi = {')[1].split('\n};')[0];
const blocks=Object.fromEntries([...body.matchAll(/^    (\w+)(?=:|,|\()[\s\S]*?(?=^    \w+[:(,]|(?![\s\S]))/gm)].map(m=>[m[1],m[0]]));
const owner=name=>{
 for(const [part,re] of [
 [6,/getChannelPrograms|getCurrentProgramsBatch|autoUpdatePlaylists/i],[13,/PlaylistOpen|PathForFile|saveFileDialog|writeFile/i],[11,/sourceSync|hosted|remote|localIp/i],[10,/subtitle|audioTrack|craftMedia/i],
 [7,/download|recording|tmdb|favorite|recent|pin|playbackPosition|history|activity|matchTitle|titleSources/i],
 [9,/embedded|frame/i],[8,/externalPlayer|mpv|vlc/i],[13,/Window|menu|zoom|appVersion|platform|keepAwake/i],
 [6,/epg|probe|stalker|xtream|portal|refresh|fetchPlaylist|playlistFrom|userAgent|connectivity/i],
 [5,/^db|settings|parental/i]])if(re.test(name))return 'P'+String(part).padStart(2,'0');
 return 'P04';
};
const preload=Object.keys(api).map(name=>({name,owner:owner(name),type:typeof api[name],calls:calls(blocks[name]||'')}));
const allCalls=calls(desktop.replaceAll('ipc.handle(', 'ipcMain.handle(').replace(/(?:handleWorkerRequest\)|\bhandleEmbeddedMpv)\(/g,'ipcMain.handle('));
const unmatched=unique(allCalls.filter(c=>c.port==='ipcRenderer'&&['invoke','sendSync'].includes(c.op)&&!allCalls.some(x=>x.port==='ipcMain'&&x.channel===c.channel)).map(c=>c.channel));
console.log('unmatched',unmatched);
const assets={};
for(const area of ['web','hosted-pwa','remote-control-web','hosted-backend','electron-backend']){
 const entries=keys.filter(k=>k.startsWith(area+'/'));
 assets[area]={files:entries.length,paths:entries.map(k=>k.slice(area.length+1))};
}
const routes={};
for(const area of ['web','hosted-pwa'])routes[area]=unique(keys.filter(k=>k.startsWith(area+'/')&&k.endsWith('.js')).flatMap(k=>matches(read(k),/\bpath:[`'"]([\w\-/:*]+)[`'"]/g))).filter(k=>!k.startsWith('/'));
const hosted=read('hosted-backend/main.cjs');
const endpoints=unique([...hosted.matchAll(/\b(?:app|router)\.(get|post|put|patch|delete|options|use)\(\s*['"](\/[^'"]*)['"]/g)].map(m=>m[1]+' '+m[2]));
const services=matches(desktop,/\.\/apps\/electron-backend\/src\/app\/([\w./-]+\.ts)/g);
const runtime=fs.readFileSync(path.join(opt,'src/manifest.tsv'),'utf8').trim().split(/\r?\n/).map(l=>l.split('\t')[2]);
const settings=Object.keys(ui.SETTINGS);
const report={preload,unmatched,allCalls,routes,settings,uiGroups:Object.keys(ui),services,endpoints,
 nodeImports:matches(desktop+'\n'+hosted,/\brequire\(['"]([\w@./:-]+)['"]\)/g),
 packages:Object.keys(h.files.node_modules.files),
 nativeAndWorkers:runtime.filter(k=>/\.node$|\.exe$|libmpv-2\.dll$|\/workers\//.test(k)),
 browserWorkers:keys.filter(k=>!k.startsWith('node_modules/')&&k.includes('worker')),assets};
assert(services.length>10&&endpoints.length>20&&settings.length>300&&allCalls.length>200);
if(process.argv.includes('--compare'))assert.deepEqual(JSON.parse(JSON.stringify(report)),require('./contracts.json'));
else fs.writeFileSync(path.join(__dirname,'contracts.json'),JSON.stringify(report,null,2)+'\n');
console.log('Preload',preload.length,'IPC sites',allCalls.length,'setting keys',settings.length,'services',services.length,'HTTP',endpoints.length);
console.log('No direct IPC',preload.filter(a=>!a.calls.length).map(a=>a.name).join(' '));
console.log('Indirect',unique(allCalls.filter(c=>c.channel.includes('.')).map(c=>c.channel)).slice(0,22));

