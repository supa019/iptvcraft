'use strict';
// Matched embedded playback. Both apps decode one clip in a native child window.
// Seek time ends when the new picture is composited on screen.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),assert=require('node:assert/strict');
const {zip}=require('./optimized-input.cjs');
const only=process.argv.find(a=>a.startsWith('--only='))?.slice(7);
const report=path.join(__dirname,'p15-embedded.json');
assert(only||!fs.existsSync(report),'Preserve the earlier report');
const root=fs.mkdtempSync(path.resolve('target')+'/P15-Embedded-');
console.log(path.basename(root));
const wait=ms=>new Promise(r=>setTimeout(r,ms));
const run=(cmd,args)=>cp.execFileSync(cmd,args,{cwd:root,windowsHide:true,timeout:180000});
run('tar.exe',['-xf',zip]);
fs.mkdirSync(root+'/Tauri/Runtime/MPV',{recursive:true});
fs.copyFileSync('target/measure/iptvcraft-shell.exe',root+'/Tauri/IPTVCraft.exe');
fs.copyFileSync('target/Embedded fixtures/Runtime/MPV/libmpv-2.dll',root+'/Tauri/Runtime/MPV/libmpv-2.dll');
// Red, green and blue blocks identify the ten-second section on screen.
const block=(c,a)=>`drawbox=x=340:y=160:w=600:h=400:color=${c}:t=fill:enable='between(t,${a},${a+9.99})'`;
run('ffmpeg.exe',['-v','error','-nostdin','-f','lavfi','-i','testsrc2=d=40:s=1280x720:r=30','-f','lavfi','-i','sine=frequency=440:duration=40','-vf',[block('red',0),block('green',10),block('blue',20),block('white',30)].join(','),'-af','volume=0.02','-c:v','libx264','-preset','veryfast','-g','60','-pix_fmt','yuv420p','-c:a','aac','-movflags','+faststart','clip.mp4']);
const bytes=fs.readFileSync(root+'/clip.mp4');
const server=require('node:http').createServer((req,res)=>{
 if(req.url!=='/clip.mp4'){res.writeHead(404);return res.end();}
 const m=req.headers.range?.match(/bytes=(\d+)-(\d*)/),a=+(m?.[1]||0),b=Math.min(+(m?.[2]||bytes.length-1),bytes.length-1);
 res.writeHead(m?206:200,{'Content-Type':'video/mp4','Accept-Ranges':'bytes','Content-Length':b-a+1,...(m?{'Content-Range':`bytes ${a}-${b}/${bytes.length}`}:{})});
 res.end(bytes.subarray(a,b+1));
});
function watcher(){
 const c=cp.spawn('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'p15-screen.ps1')],{stdio:['pipe','pipe','inherit'],windowsHide:true});
 const lines=require('node:readline').createInterface({input:c.stdout})[Symbol.asyncIterator]();
 return {ask:async t=>{c.stdin.write(t+'\n');const l=await lines.next();assert(!l.done,'watcher');const v=JSON.parse(l.value);assert(!v.error,v.error);return v;},end:()=>c.stdin.end()};
}
async function attach(port){
 for(let i=0;i<200;i++){
  try{
   const page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&!p.url.startsWith('devtools'));
   if(page){
    const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((ok,no)=>{ws.onopen=ok;ws.onerror=no;});
    let id=0;const open=new Map();
    ws.onmessage=e=>{const m=JSON.parse(e.data);open.get(m.id)?.(m);open.delete(m.id);};
    return {close:()=>ws.close(),run:expression=>new Promise((ok,no)=>{open.set(++id,m=>m.result?.exceptionDetails||m.error?no(Error(JSON.stringify(m).slice(0,400))):ok(m.result.result.value));ws.send(JSON.stringify({id,method:'Runtime.evaluate',params:{expression,awaitPromise:true,returnByValue:true}}));})};
   }
  }catch{}
  await wait(100);
 }
 throw Error('No debug page');
}
const url=()=>`http://127.0.0.1:${server.address().port}/clip.mp4`;
const apps={
 Portable:{ready:'!!window.electron?.createEmbeddedMpvSession&&!!document.querySelector("app-root[ng-version]")',
  start:()=>`(async()=>{const e=window.electron;await e.prepareEmbeddedMpv?.();const s=await e.createEmbeddedMpvSession({x:0,y:0,width:innerWidth,height:innerHeight},'Fixture',100);window.fixtureId=s.id;await e.loadEmbeddedMpvPlayback(s.id,{streamUrl:${JSON.stringify(url())},title:'Fixture'});return s.status})()`,
  seek:t=>`window.electron.seekEmbeddedMpv(window.fixtureId,${t}).then(()=>1)`,stop:'window.electron.disposeEmbeddedMpvSession(window.fixtureId).then(()=>1)'},
 Tauri:{ready:'!!window.iptvcraft?.players&&!!document.querySelector("app-root[ng-version]")',
  start:()=>`window.iptvcraft.players.embedded.open({type:'network',url:${JSON.stringify(url())}}).then(()=>1)`,
  seek:t=>`window.iptvcraft.players.embedded.control('seek',${t}).then(()=>1)`,stop:'window.iptvcraft.players.embedded.stop().then(()=>1)'}
};
function launch(name,port){
 const data=path.join(root,name,'Data');
 const env=Object.fromEntries(Object.entries(process.env).filter(([k])=>!/^(IPTVNATOR_|IPTVCRAFT_|WEBVIEW2_|ELECTRON_|NODE_OPTIONS|NODE_PATH)/i.test(k)));
 if(name==='Tauri')return cp.spawn(path.join(root,'Tauri/IPTVCraft.exe'),[],{cwd:root+'/Tauri',windowsHide:false,stdio:'ignore',env:{...env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
 for(const d of ['','AppData','LocalAppData','Temp','Profile'])fs.mkdirSync(path.join(data,d),{recursive:true});
 return cp.spawn(path.join(root,'Portable/Runtime/App/IPTVCraft.exe'),['--user-data-dir='+path.join(data,'Profile'),'--remote-debugging-port='+port],{cwd:path.join(root,'Portable/Runtime/App'),stdio:'ignore',
  env:{...env,IPTVNATOR_DATA_DIR:data,APPDATA:data+'\\AppData',LOCALAPPDATA:data+'\\LocalAppData',TEMP:data+'\\Temp',TMP:data+'\\Temp',MPV_HOME:path.join(root,'Portable/Runtime/MPV/portable_config')}});
}
async function measure(name,round,screen){
 const app=apps[name],port=9300+round*2+(name==='Tauri'?1:0),child=launch(name,port);
 let page;
 try{
  page=await attach(port);
  for(let i=0;!await page.run(app.ready);i++){assert(i<150,'not ready');await wait(100);}
  await wait(1500);
  const place=await screen.ask('window '+child.pid);
  await page.run(app.start());
  try{await screen.ask('color red 15000');}catch(e){console.log(name,'point',await screen.ask('point'),name==='Tauri'?await page.run('Promise.all([window.iptvcraft.players.embedded.call("status"),window.iptvcraft.players.embedded.bounds()]).then(JSON.stringify)'):'');throw e;}
  await wait(1500);
  const usage=await screen.ask('cpu '+child.pid+' 5000');
  const seeks=[];
  for(const [target,color] of [[24,'blue'],[12,'green'],[34,'white'],[4,'red'],[25,'blue'],[14,'green']]){
   // The watcher polls before the command leaves, so its own start is excluded.
   const seen=screen.ask('color '+color+' 5000');
   await wait(120);
   const begin=performance.now();
   const sent=page.run(app.seek(target));
   await seen;const ms=performance.now()-begin;await sent;
   seeks.push({target,ms:Math.round(ms)});
   await wait(400);
  }
  await page.run(app.stop);
  return {app:name,round,...place,cpuOneCorePercent:usage.percent,processes:usage.count,workingSet:usage.workingSet,privateBytes:usage.privateBytes,seeks};
 }finally{
  page?.close();
  if(child.exitCode===null){
   await screen.ask('close '+child.pid).catch(()=>{});
   for(let i=0;i<100&&child.exitCode===null;i++)await wait(100);
   if(child.exitCode===null)child.kill();
  }
  await wait(800);
 }
}
const median=v=>{const s=[...v].sort((a,b)=>a-b),m=s.length>>1;return s.length%2?s[m]:(s[m-1]+s[m])/2;};
async function main(){
 await new Promise(r=>server.listen(0,'127.0.0.1',r));
 const screen=watcher(),rows=[];
 try{
  for(const round of [1,2,3])for(const name of only?[only]:round===2?['Tauri','Portable']:['Portable','Tauri']){
   const row=await measure(name,round,screen);rows.push(row);
   console.log(name,round,row.width+'x'+row.height,row.cpuOneCorePercent+'%',row.seeks.map(s=>s.ms).join(' '));
  }
 }finally{screen.end();server.closeAllConnections();server.close();}
 if(only)return;
 const medians=Object.fromEntries(Object.keys(apps).map(name=>{
  const list=rows.filter(r=>r.app===name);
  return [name,{cpuOneCorePercent:median(list.map(r=>r.cpuOneCorePercent)),seekVisibleMs:median(list.flatMap(r=>r.seeks.map(s=>s.ms))),workingSet:median(list.map(r=>r.workingSet)),privateBytes:median(list.map(r=>r.privateBytes))}];
 }));
 fs.writeFileSync(report,JSON.stringify({fixture:path.basename(root),clip:'1280x720 30 fps H.264 AAC',medians,rows},null,2)+'\n');
 console.log(medians);
}
main().catch(e=>{console.error(e.stack);process.exitCode=1;});
