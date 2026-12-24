'use strict';
// Players for "Open in external player": the managed VLC and MPV, the video apps Windows knows and programs added by hand.
const fs=require('node:fs'),path=require('node:path'),{spawn}=require('node:child_process'),{randomBytes}=require('node:crypto');
const host=require('./link.cjs'),{ipcMain,handlers,dialog,app}=require('electron');
const ALWAYS='IPTVCRAFT_PLAYER_ALWAYS',LAST='IPTVCRAFT_PLAYER_LAST',ADDED='IPTVCRAFT_PLAYERS_ADDED';
const real=/^(https?|rtsps?|rtmps?|rtp|udp|mms|mmsh):\/\/[^\s"]+$/i,own=/^iptvcraft-[a-f0-9]{16}\.m3u8$/;
// The shell keeps the folders of the user in CRAFT_OS_*. Nothing else of this app goes along.
const outside=()=>{
 const env={};
 for(const [k,v] of Object.entries(process.env))if(!/^(CRAFT_OS_|IPTVCRAFT_|IPTVNATOR_|WEBVIEW2_|NODE_|ELECTRON_)/i.test(k))env[k]=v;
 for(const k of ['TEMP','TMP','APPDATA','LOCALAPPDATA'])if(process.env['CRAFT_OS_'+k])env[k]=process.env['CRAFT_OS_'+k];
 return env;
};
exports.register=({sessions,playerPath})=>{
 globalThis.craftExternals=sessions;
 const store=()=>globalThis.craftStore,added=()=>{const v=store().get(ADDED,[]);return Array.isArray(v)?v.filter(p=>typeof p==='string'&&fs.existsSync(p)):[];};
 let known=new Map();
 // A playlist holds the address of the stream. Remove what an earlier run left.
 const temp=()=>app.getPath('temp');
 try{for(const n of fs.readdirSync(temp()))if(own.test(n))fs.rmSync(path.join(temp(),n),{force:true});}catch{}
 async function list(){
  let managed=await handlers.get('GET_EXTERNAL_PLAYER_AVAILABILITY')({});const paths={vlc:playerPath('vlc'),mpv:playerPath('mpv')},extra=added();
  const found=await host.ask('apps',{paths:[paths.vlc,paths.mpv,...extra]}),next=new Map();
  const other=!managed.vlc&&found.apps.find(a=>/[\\/]vlc\.exe$/i.test(a.path||''));
  if(other){require('./vlc.cjs').listed(other.path);managed=await handlers.get('GET_EXTERNAL_PLAYER_AVAILABILITY')({});}
  const base=p=>path.win32.basename(String(p||'')).toLowerCase(),add=a=>{if(!next.has(a.id))next.set(a.id,a);};
  // The first app is the one Windows opens videos with.
  found.apps.forEach((a,i)=>{
   const kind=managed.vlc&&base(a.path)==='vlc.exe'?'vlc':managed.mpv&&base(a.path)==='mpv.exe'?'mpv':null;
   add({id:kind||(a.path?'exe:'+a.path.toLowerCase():'app:'+a.key),name:kind==='mpv'?'MPV':a.name,icon:a.icon,path:a.path,key:a.key,standard:i===0});
  });
  if(managed.vlc)add({id:'vlc',name:'VLC media player',icon:found.icons[0]});
  if(managed.mpv)add({id:'mpv',name:'MPV',icon:found.icons[1]});
  extra.forEach((p,i)=>add({id:'exe:'+p.toLowerCase(),name:path.win32.basename(p).replace(/\.exe$/i,''),icon:found.icons[i+2],path:p}));
  known=next;
  const has=k=>{const id=store().get(k,null);return next.has(id)?id:null;};
  return {apps:[...next.values()].map(({id,name,icon,standard})=>({id,name,icon,standard:!!standard})),always:has(ALWAYS),last:has(LAST)};
 }
 ipcMain.handle('craft:apps',list);
 ipcMain.handle('craft:app-remember',(_,id,always)=>{
  if(id!==null&&!known.has(id))throw Error('Unknown player');
  if(id)store().set(LAST,id);
  store().set(ALWAYS,always&&id?id:'');
 });
 ipcMain.handle('craft:app-browse',async()=>{
  const {filePaths:[file]}=await dialog.showOpenDialog({title:'Choose a player',properties:['openFile'],filters:[{name:'Programs',extensions:['exe']}]});
  if(!file||!/\.exe$/i.test(file))return null;
  // A VLC or MPV chosen by hand gets the full launch when there is none yet.
  const kind={'vlc.exe':'vlc','mpv.exe':'mpv'}[path.win32.basename(file).toLowerCase()];
  if(kind&&!known.has(kind)){await handlers.get('SET_'+kind.toUpperCase()+'_PLAYER_PATH')({},file);await list();if(known.has(kind))return kind;}
  store().set(ADDED,[file,...added().filter(p=>p.toLowerCase()!==file.toLowerCase())].slice(0,20));
  await list();
  return [...known.values()].find(a=>a.path?.toLowerCase()===file.toLowerCase())?.id||({'vlc.exe':'vlc','mpv.exe':'mpv'})[path.win32.basename(file).toLowerCase()]||null;
 });
 ipcMain.handle('craft:app-open',async(_,id,url,title,thumbnail,userAgent,referer,origin,contentInfo,startTime,headers,launchId,requestId)=>{
  if(!known.has(id))await list();
  const a=known.get(id);if(!a||!a.path&&!a.key)throw Error('This player is no longer installed');
  if(!real.test(url))throw Error('This address cannot be opened in another app');
  const session=sessions.beginSession({player:'mpv',title,thumbnail,streamUrl:url,contentInfo,launchId,requestId});
  sessions.updateSession(session.id,{app:a.name});
  try{
   if(a.path){
    // Two players take the position to continue from.
    const s=Math.floor(startTime||0),at=[Math.floor(s/3600),Math.floor(s/60)%60,s%60].map(n=>String(n).padStart(2,'0')).join(':'),exe=path.win32.basename(a.path).toLowerCase();
    const args=[url,...(s>0?/^mpc-/.test(exe)?['/startpos',at]:/^potplayer/.test(exe)?['/seek='+at]:[]:[])];
    const child=spawn(a.path,args,{detached:true,stdio:'ignore',cwd:path.dirname(a.path),env:outside()});
    child.on('exit',()=>sessions.markClosed(session.id));
    await new Promise((ok,fail)=>{child.once('spawn',ok);child.once('error',fail);});
    child.unref();sessions.attachCloser(session.id,()=>{child.kill();});
    return sessions.markOpened(session.id);
   }
   const file=path.join(temp(),'iptvcraft-'+randomBytes(8).toString('hex')+'.m3u8');
   fs.writeFileSync(file,'#EXTM3U\r\n#EXTINF:-1,'+String(title||'IPTVCraft').replace(/[\r\n]+/g,' ')+'\r\n'+url+'\r\n');
   setTimeout(()=>fs.rm(file,{force:true},()=>{}),60000).unref();
   await host.ask('launch',{key:a.key,file});
   // Windows runs store apps itself, so there is no process to follow or to stop.
   sessions.markOpened(session.id);return sessions.markClosed(session.id);
  }catch(e){sessions.markError(session.id,e.message,{code:'start-failed'});throw e;}
 });
};
