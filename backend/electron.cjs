'use strict';
// The Electron surface used by the pinned desktop backend, over private pipes.
// Windows, dialogs and embedded video stay in the Rust shell.
const {EventEmitter}=require('node:events'),path=require('node:path'),fs=require('node:fs'),crypto=require('node:crypto'),cp=require('node:child_process');
const host=require('./link.cjs'),{data,locale}=host.config;
const folders={appData:'AppData',userData:'Profile',sessionData:'Profile',crashDumps:'CrashDumps',logs:'Logs',temp:'Temp',downloads:'Downloads',home:''};
const app=Object.assign(new EventEmitter(),{
 isPackaged:true,commandLine:{hasSwitch:()=>false,getSwitchValue:()=>'',appendSwitch(){},appendArgument(){}},
 getPath(name){
  if(name==='exe')return process.execPath;
  if(!(name in folders))throw Error('Unknown path '+name);
  const dir=path.join(data,folders[name]);fs.mkdirSync(dir,{recursive:true});return dir;
 },
 getAppPath:()=>__dirname,getVersion:()=>require('./package.json').version,getName:()=>'IPTVCraft',getLocale:()=>locale,getPreferredSystemLanguages:()=>[locale],
 setPath(){},setName(){},setAppLogsPath(){},setAppUserModelId(){},requestSingleInstanceLock:()=>true,hasSingleInstanceLock:()=>true,releaseSingleInstanceLock(){},
 isReady:()=>true,whenReady:()=>Promise.resolve(),focus(){},setAsDefaultProtocolClient:()=>false,setLoginItemSettings(){},disableHardwareAcceleration(){},
 quit(){let held=false;app.emit('before-quit',{preventDefault(){held=true;}});if(!held)app.emit('will-quit',{preventDefault(){held=true;}});if(!held)app.exit(0);},
 exit(code=0){process.exit(code);},relaunch(){host.send('host',{method:'relaunch'});},
});
const handlers=new Map(),ipcMain=Object.assign(new EventEmitter(),{
 handle(name,fn){if(handlers.has(name))throw Error('Duplicate handler '+name);handlers.set(name,fn);},
 handleOnce(name,fn){ipcMain.handle(name,(...a)=>{handlers.delete(name);return fn(...a);});},
 removeHandler:name=>handlers.delete(name),
});
ipcMain.setMaxListeners(0);
const mainFrame={url:'http://tauri.localhost/',routingId:1,processId:process.pid};
const contents=Object.assign(new EventEmitter(),{
 id:1,mainFrame,session:null,send:(channel,...args)=>host.send('event',{channel,args}),isDestroyed:()=>false,isLoading:()=>false,getURL:()=>mainFrame.url,
 setWindowOpenHandler(){},openDevTools(){},closeDevTools(){},isDevToolsOpened:()=>false,setZoomFactor(){},getZoomFactor:()=>1,setZoomLevel(){},getZoomLevel:()=>0,
 setAudioMuted(){},reload(){},focus(){},executeJavaScript:async()=>undefined,setBackgroundThrottling(){},setUserAgent(){},getUserAgent:()=>'IPTVCraft',getOSProcessId:()=>process.pid,
});
let only;
class BrowserWindow extends EventEmitter{
 constructor(){super();this.id=1;this.webContents=contents;only=this;this.setMaxListeners(0);contents.setMaxListeners(0);}
 static getAllWindows(){return only?[only]:[];}
 static getFocusedWindow(){return only||null;}
 static fromWebContents(){return only||null;}
 static fromId(){return only||null;}
 async loadFile(){contents.emit('did-start-loading');}
 async loadURL(){return this.loadFile();}
 isDestroyed(){return false;}isMinimized(){return false;}isMaximized(){return false;}isFullScreen(){return false;}isVisible(){return true;}isFocused(){return true;}
 getBounds(){return {x:0,y:0,width:1280,height:800};}getNormalBounds(){return this.getBounds();}getContentBounds(){return this.getBounds();}getSize(){return [1280,800];}getContentSize(){return [1280,800];}getPosition(){return [0,0];}
 getNativeWindowHandle(){const b=Buffer.alloc(8);b.writeBigUInt64LE(BigInt(host.config.window||0));return b;}
}
for(const name of ['setMenu','setMenuBarVisibility','setAutoHideMenuBar','center','maximize','unmaximize','minimize','restore','show','hide','focus','blur','close','destroy','setFullScreen','setTitle','setBounds','setSize','setPosition','setAlwaysOnTop','setTitleBarOverlay','setBackgroundColor','moveTop','flashFrame','setProgressBar','setWindowButtonVisibility','setSkipTaskbar','setMinimumSize','setAspectRatio','setIcon'])BrowserWindow.prototype[name]=function(){};
const ask=(method,args)=>host.ask(method,args);
const options=a=>a.find(x=>x&&typeof x==='object'&&!(x instanceof BrowserWindow))||{};
const dialog={
 showOpenDialog:async(...a)=>{const o=options(a),filePaths=await ask('open',{title:o.title||'IPTVCraft',folder:!!o.properties?.includes('openDirectory'),multiple:!!o.properties?.includes('multiSelections'),initial:o.defaultPath||'',filters:o.filters||[]});return {canceled:!filePaths.length,filePaths};},
 showSaveDialog:async(...a)=>{const o=options(a),filePath=await ask('save',{title:o.title||'IPTVCraft',initial:o.defaultPath||'',filters:o.filters||[]});return {canceled:!filePath,filePath:filePath||''};},
 showMessageBox:async(...a)=>{const o=options(a);return {response:await ask('message',{message:o.message||'',detail:o.detail||'',buttons:o.buttons||['OK'],cancelId:o.cancelId??0,defaultId:o.defaultId??0}),checkboxChecked:false};},
 showErrorBox:(title,content)=>{ask('message',{message:title,detail:content,buttons:['OK'],cancelId:0,defaultId:0}).catch(()=>{});},
};
const launch=(args)=>new Promise(resolve=>{const c=cp.spawn('explorer.exe',args,{detached:true,stdio:'ignore',windowsVerbatimArguments:true});c.on('error',e=>resolve(e.message));c.on('spawn',()=>{c.unref();resolve('');});});
const shell={
 openExternal:async url=>{const u=new URL(url);if(!['http:','https:','mailto:'].includes(u.protocol))throw Error('Blocked address');await launch(['"'+u.href.replaceAll('"','%22')+'"']);},
 openPath:file=>launch(['"'+path.resolve(file)+'"']),showItemInFolder:file=>{void launch(['/select,"'+path.resolve(file)+'"']);},beep(){},
};
// The shell keeps this key under Windows account protection.
const key=Buffer.from(host.config.key,'base64');
const legacy=host.config.legacy?Buffer.from(host.config.legacy,'base64'):null;
const safeStorage={
 isEncryptionAvailable:()=>key.length===32,getSelectedStorageBackend:()=>'dpapi',setUsePlainTextEncryption(){},
 encryptString(text){const iv=crypto.randomBytes(12),c=crypto.createCipheriv('aes-256-gcm',key,iv),body=Buffer.concat([c.update(String(text),'utf8'),c.final()]);return Buffer.concat([Buffer.from('ic1'),iv,c.getAuthTag(),body]);},
 decryptString(b){if(legacy&&b.subarray(0,3).toString()==='v10'){const d=crypto.createDecipheriv('aes-256-gcm',legacy,b.subarray(3,15));d.setAuthTag(b.subarray(-16));return Buffer.concat([d.update(b.subarray(15,-16)),d.final()]).toString('utf8');}
  if(b.subarray(0,3).toString()!=='ic1')throw Error('Saved on another installation');const d=crypto.createDecipheriv('aes-256-gcm',key,b.subarray(3,15));d.setAuthTag(b.subarray(15,31));return Buffer.concat([d.update(b.subarray(31)),d.final()]).toString('utf8');},
};
let next=1;const blockers=new Set();
const powerSaveBlocker={start(){blockers.add(next);host.send('host',{method:'awake',args:{on:true}});return next++;},stop(id){blockers.delete(id);if(!blockers.size)host.send('host',{method:'awake',args:{on:false}});},isStarted:id=>blockers.has(id)};
const display={id:1,scaleFactor:1,bounds:{x:0,y:0,width:1920,height:1080},workArea:{x:0,y:0,width:1920,height:1040},workAreaSize:{width:1920,height:1040},size:{width:1920,height:1080}};
const screen=Object.assign(new EventEmitter(),{getPrimaryDisplay:()=>display,getDisplayMatching:()=>display,getDisplayNearestPoint:()=>display,getAllDisplays:()=>[display],getCursorScreenPoint:()=>({x:0,y:0})});
const session=Object.assign(new EventEmitter(),{webRequest:{onBeforeSendHeaders:(...a)=>{session.before=a;},onHeadersReceived(){},onBeforeRequest(){}},clearStorageData:async()=>{},clearCache:async()=>{},getCacheSize:async()=>0,setPermissionRequestHandler(){},setPermissionCheckHandler(){},setProxy:async()=>{},resolveProxy:async()=>'DIRECT',flushStorageData(){},on(){},protocol:{handle(){}},cookies:{get:async()=>[],set:async()=>{},flushStore:async()=>{}},getUserAgent:()=>'IPTVCraft',setUserAgent(){}});
contents.session=session;
const schemes=new Map(),protocol={registerSchemesAsPrivileged(){},handle:(name,fn)=>{schemes.set(name,fn);},unhandle:name=>schemes.delete(name),isProtocolHandled:name=>schemes.has(name)};
const menu={items:[],popup(){},append(){},getMenuItemById:()=>null};
const Menu={buildFromTemplate:()=>menu,setApplicationMenu(){},getApplicationMenu:()=>menu};
// Hosted service in its own process, with Electron's parentPort contract.
let worker=null;
const toServer=m=>{if(worker?.connected)worker.send({craft:m});};
const utilityProcess={fork(file,args=[],o={}){
 const child=cp.fork(path.join(__dirname,'utility.cjs'),[file,...args],{env:{...(o.env||process.env),IPTVCRAFT_STREAMS:'1'},cwd:o.cwd,stdio:['ignore','ignore','ignore','ipc'],windowsHide:true,serialization:'advanced',execArgv:['--no-warnings']});
 worker=child;
 const u=new EventEmitter();u.stdout=null;u.stderr=null;u.pid=child.pid;
 child.on('spawn',()=>{u.pid=child.pid;u.emit('spawn');});child.on('message',m=>{if(m?.craft)globalThis.craftStreams?.device(m.craft);else u.emit('message',m);});child.on('exit',c=>{u.pid=undefined;if(worker===child){worker=null;globalThis.craftStreams?.closed();}u.emit('exit',c);});child.on('error',e=>u.emit('error',e));
 u.postMessage=m=>{if(child.connected)child.send(m);};u.kill=()=>child.kill();return u;
}};
const powerMonitor=new EventEmitter(),nativeTheme=Object.assign(new EventEmitter(),{shouldUseDarkColors:true,themeSource:'system'});
module.exports={app,ipcMain,BrowserWindow,dialog,shell,safeStorage,powerSaveBlocker,screen,session:{defaultSession:session,fromPath:()=>session,fromPartition:()=>session},protocol,Menu,MenuItem:class{},utilityProcess,powerMonitor,nativeTheme,net:{fetch:(...a)=>fetch(...a),isOnline:()=>true},nativeImage:{createFromPath:()=>({isEmpty:()=>true}),createEmpty:()=>({isEmpty:()=>true})},Notification:class{static isSupported(){return false;}show(){}on(){}},clipboard:{writeText(){},readText:()=>''},handlers,schemes,contents,toServer,window:()=>only};
