import {initialize} from './storage.js';
import {desktop} from './desktop.js';
import {connectBackend} from './electron.js';
import {rename} from './names.js';
const ipc=window.__TAURI_INTERNALS__;
const request=(op,fields={})=>ipc.invoke('desktop',{op,...fields});
async function watch(handler){
 let active=true;
 const id=ipc.transformCallback(packet=>{
   if(active && packet.message) handler(packet.message);
 });
 try {await request('watch',{callback:'__CHANNEL__:'+id});}
 catch(e){ipc.unregisterCallback(id);throw e;}
 return async()=>{
   if(!active)return false;
   active=false;
   try{return await request('cancel');}finally{ipc.unregisterCallback(id);}
 };
}
// Angular expects a synchronous unsubscribe function.
const listeners=new Set();
let pending=Promise.resolve(), stop;
function onWindowStateChange(handler){
 if(typeof handler!=='function')throw TypeError('listener');
 const entry={handler};
 listeners.add(entry);
 function reconcile(){
   pending=pending.then(async()=>{
     if(listeners.size&&!stop){
       stop=await watch(value=>{for(const item of listeners)item.handler(value);});
     }else if(!listeners.size&&stop){
       const cancel=stop;
       stop=undefined;
       await cancel();
     }
   }).catch(console.error);
 }
 reconcile();
 return ()=>{if(listeners.delete(entry))reconcile();};
}
async function check(){
 const state=await request('state');
 if(typeof state.isMaximized!=='boolean')throw Error('state');
 let received;
 const first=new Promise(resolve=>{received=resolve});
 const cancel=await watch(received);
 if(typeof (await first).isFullScreen!=='boolean')throw Error('event');
 async function reject(p,expected){
   try{await p;}catch(e){if(e===expected)return;throw e;}
   throw Error('accepted '+expected);
 }
 await reject(watch(()=>{}),'busy');
 if(!await cancel()||await request('cancel'))throw Error('cancel');
 await reject(request('version',{extra:true}),'invalid');
 await reject(request('watch',{callback:1}),'invalid');
 await reject(request('getAiSettings'),'invalid');
 let calls=0;
 let off;
 await new Promise(resolve=>{
   off=window.iptvcraft.onWindowStateChange(()=>{calls++;resolve();});
 });
 off();
 await pending;
 if(calls!==1||await request('cancel'))throw Error('unsubscribe');
 let denied=false;
 try{await ipc.invoke('plugin:window|is_maximized');}catch{denied=true;}
 if(!denied)throw Error('unexpected permission');
}
async function rendered(){
 const n=Number(localStorage.getItem('shell.launches')||0)+1;
 localStorage.setItem('shell.launches',String(n));
 for(let i=0;i<100;i++){
   const root=document.querySelector('app-root[ng-version]');
   if(root?.innerText.trim().length>3){
     if(/iptvnator/i.test(root.innerText))throw Error('Legacy brand in rendered welcome');
     if(!root.innerText.toLowerCase().includes('welcome to iptvcraft')){await new Promise(r=>setTimeout(r,100));continue;}
     location.assign('http://127.0.0.1:1/hosted');
     await new Promise(resolve=>setTimeout(resolve,250));
     if(await request('version')!==window.iptvcraft.version) throw Error('navigation');
     document.title='IPTVCraft | Angular bridge '+n;
     return;
   }
   await new Promise(r=>setTimeout(r,100));
 }
 throw Error('Angular '+document.querySelector('app-root')?.innerHTML.slice(0,80));
}
try{
 // Release any subscription belonging to a previous document on reload.
 await request('cancel');
 const version=await request('version');
 if(!/^\d+\.\d+\.\d+$/.test(version))throw Error('version');
 const shell=desktop(request);
 // The complete desktop screens. The panels below serve copies without Runtime/Backend.
 let full;
 try{full=await connectBackend(request,shell.api,version);}
 catch(e){
  // Try a failed start once more before reporting it.
  if(!sessionStorage.getItem('craft.start')){sessionStorage.setItem('craft.start',String(e?.message||e).slice(0,200));location.reload();await new Promise(()=>{});}
  throw e;
 }
 const library=await initialize();
 await rename();
 if(full){
  window.electron.onWindowStateChange=onWindowStateChange;
  window.iptvcraft=Object.assign({...window.electron,version},{bindSettings:shell.api.bindSettings});
  await import('./main-3FKE5A56.js');
  await shell.start();
  if(window.checkFull)await window.checkFull();
 }else{
 // The small panels exist for the checks of debug builds only.
 const {mountHosted,createPlayers,playerPanel,createCatalog,mountCatalog,createSources,mountSources,installSearch}=await import('./panels.js');
 const sources=await createSources();
 const catalog=await createCatalog(sources,library);
 const players=createPlayers(catalog,sources);
 window.iptvcraft=Object.freeze({...shell.api,players,catalog,sources,library,version,getAppVersion:()=>request('version'),getWindowState:()=>request('state'),onWindowStateChange});
 if(window.checkBridge)await check();
 await import('./main-3FKE5A56.js');
 installSearch(library);
 mountSources(sources);
 mountCatalog(catalog,sources,players);
 playerPanel(players,catalog,document.querySelector('#craft-library'));
 const hosted=mountHosted(catalog,sources,players);
 await shell.start(players);
 if(window.checkDesktop)await window.checkDesktop(window.iptvcraft);
 if(window.checkHosted)await window.checkHosted(hosted);
 if(window.checkPlayers)await window.checkPlayers(players,catalog);
 if(window.checkCatalog)await window.checkCatalog(catalog,sources);
 if(window.checkSources)await window.checkSources(sources);
 if(window.checkBridge)await rendered();
 if(window.checkProfile)await window.checkProfile(library);
 }
}catch(e){
 document.title='Bridge error '+String(e).slice(0,120);
 console.error(e);
 if(!document.querySelector('app-root[ng-version]')){
  const box=document.createElement('main'),text=document.createElement('p'),again=document.createElement('button');
  box.id='craft-failed';box.style.cssText='position:fixed;inset:0;display:grid;place-content:center;gap:16px;justify-items:center;font:16px system-ui;background:#111;color:#eee';
  text.textContent='IPTVCraft could not start. '+String(e?.message||e).slice(0,200);again.textContent='Retry';
  again.onclick=()=>{sessionStorage.removeItem('craft.start');location.reload();};
  box.append(text,again);document.body.append(box);
 }
}
