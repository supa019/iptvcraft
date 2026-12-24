'use strict';
const link=require('./link.cjs'),{encode,decode}=require('./codec.cjs');
link.start=()=>{
 const {data}=link.config;
 process.env.IPTVNATOR_DATA_DIR=data;delete process.env.IPTVNATOR_E2E_DATA_DIR;
 process.resourcesPath=__dirname;
 const electron=require('electron'),{ipcMain,handlers,contents}=electron;
 const event={sender:contents,senderFrame:contents.mainFrame,processId:1,frameId:1,ports:[],reply:(c,...a)=>contents.send(c,...a),preventDefault(){}};
 const share=globalThis.craftShare=require('./share.cjs').create({
  local:(channel,...args)=>handlers.get(channel)(event,...args),
  ready:()=>!!globalThis.craftSource&&['DB_GET_APP_PLAYLIST_METAS','DB_GET_FAVORITES_FOR_BACKUP','DB_GET_RECENT_ITEMS','DB_GET_ALL_PLAYBACK_POSITIONS'].every(c=>handlers.has(c)),
  file:require('node:path').join(data,'hosted-server/share.json'),connected:()=>!!process.env.IPTVNATOR_SOURCE_PROFILE,source:()=>globalThis.craftSource,
  enabled:()=>!!globalThis.craftStore&&!globalThis.craftStore.get('IPTVCRAFT_NO_SHARE',false),setEnabled:on=>globalThis.craftStore.set('IPTVCRAFT_NO_SHARE',!on),
 });
 // Streams in use: connection guard, continue on another device, source health.
 const streams=globalThis.craftStreams=require('./streams.cjs').create({
  call:async(channel,...args)=>handlers.get(channel)(event,...args),store:()=>globalThis.craftStore,ledger:()=>share.map(),
  page:m=>contents.send('craft:streams',m),server:electron.toServer,players:()=>require('./mpv.cjs'),externals:()=>globalThis.craftExternals,data,
 });
 handlers.set('craft:streams',(_,op,args)=>streams.page(op,args));
 link.receive=(kind,id,body)=>{
  let channel,args;
  try{({channel,args}=decode(body.toString()));}catch(e){link.frame(2,id,encode({name:'Error',message:'Invalid message'}));return;}
  if(channel==='craft:open'){electron.app.emit('second-instance',{},[process.execPath,...args],process.cwd());return;}
  // The shell changed the library itself (shell/src/desk.rs).
  if(channel==='craft:changed'){share.changed(args[0]);return;}
  if(channel==='craft:setting'){globalThis.craftStore?.set(args[0],args[1]);return;}
  // True when this process could end without anybody noticing (shell/src/backend.rs).
  if(channel==='craft:idle'){idle().catch(()=>false).then(v=>link.frame(1,id,encode(v)));return;}
  if(channel==='craft:passed'){streams.passed(...args);return;}
  if(channel==='craft:pick'){
   pick(args[0]).then(v=>link.frame(1,id,encode(v))).catch(e=>link.frame(2,id,encode({name:'Error',message:e.message})));
   return;
  }
  if(kind===2){
   const e={...event,returnValue:undefined};
   ipcMain.emit(channel,e,...args);
   if(id)link.frame(1,id,encode(e.returnValue));
   return;
  }
  const fn=handlers.get(channel);
  Promise.resolve().then(()=>{if(!fn)throw Error(`No handler registered for '${channel}'`);return fn(event,...args);})
   .then(v=>{share.changed(channel);streams.passed(channel,args,v);link.frame(1,id,channel==='DB_GET_CONTENT'&&v?.craftJson instanceof Uint8Array?Buffer.from(v.craftJson.buffer,v.craftJson.byteOffset,v.craftJson.byteLength):encode(v));}).catch(e=>link.frame(2,id,encode({name:e?.name||'Error',message:e?.message||String(e)})));
 };
 async function idle(){
  const server=await handlers.get('hosted-server:control')?.(event);
  return ['stopped','unavailable'].includes(server?.state)&&!globalThis.craftStore.get('remoteControl',false)&&!require('./mpv.cjs').open()&&!await streams.busy();
 }
 // File inputs in the page. Only files chosen in the system dialog are read.
 async function pick({accept='',multiple}={}){
  const fs=require('node:fs/promises'),path=require('node:path');
  const extensions=String(accept).split(',').map(x=>x.trim()).filter(x=>/^\.[\w-]+$/.test(x)).map(x=>x.slice(1));
  const {filePaths}=await electron.dialog.showOpenDialog({properties:multiple?['openFile','multiSelections']:['openFile'],filters:[...(extensions.length?[{name:'Supported files',extensions}]:[]),{name:'All files',extensions:['*']}]});
  const files=[];
  for(const p of filePaths){if((await fs.stat(p)).size>256*1024*1024)throw Error('The file is too large');files.push({path:p,name:path.basename(p),bytes:await fs.readFile(p)});}
  return files;
 }
 let leaving=false;
 link.stop=()=>{if(leaving)return;leaving=true;setTimeout(()=>process.exit(0),5000).unref();try{electron.app.quit();}catch{process.exit(0);}};
 for(const name of ['uncaughtException','unhandledRejection'])process.on(name,e=>{if(process.env.IPTVCRAFT_BACKEND_LOG)process.stderr.write(name+' '+(e?.stack||e)+'\n');});
 require('./electron-backend/main.app.js');
 // The window load in the original bootstrap registers the remaining handlers.
 const wait=setInterval(()=>{if(handlers.size>100){clearInterval(wait);link.ready();}},10);
};
