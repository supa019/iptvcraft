'use strict';
const {app,BrowserWindow,session}=require('electron');
const fs=require('node:fs'),path=require('node:path');
app.disableHardwareAcceleration();
app.commandLine.appendSwitch('disable-background-networking');
const folder=app.commandLine.getSwitchValue('user-data-dir');
if(!folder||!path.isAbsolute(folder))throw Error('Expected isolated staging');
app.setPath('userData',folder);
async function readStorage(){
 const request=r=>new Promise((resolve,reject)=>{
  r.onsuccess=()=>resolve(r.result); r.onerror=()=>reject(r.error);
 });
 const result={local:Object.entries(localStorage),databases:[]};
 for(const {name,version} of await indexedDB.databases()){
  const db=await request(indexedDB.open(name,version));
  const stores=[];
  for(const key of db.objectStoreNames){
   const store=db.transaction(key).objectStore(key);
   const indexes=Array.from(store.indexNames,n=>{
    const {keyPath,unique,multiEntry}=store.index(n);
    return {name:n,keyPath,unique,multiEntry};
   });
   const [keys,values]=await Promise.all([request(store.getAllKeys()),request(store.getAll())]);
   stores.push({name:key,keyPath:store.keyPath,autoIncrement:store.autoIncrement,indexes,keys,values});
  }
  db.close();
  result.databases.push({name,version,stores});
 }
 // Refuse values that JSON would silently truncate.
 function validate(v){
  if(v===null||typeof v==='string'||typeof v==='boolean'||Number.isFinite(v))return;
  if(typeof v!=='object'||(!Array.isArray(v)&&Object.getPrototypeOf(v)!==Object.prototype))throw Error('unsupported record');
  Object.values(v).forEach(validate);
 }
 validate(result);
 return JSON.stringify(result);
}
app.whenReady().then(async()=>{
 session.defaultSession.webRequest.onBeforeRequest((details,done)=>done({cancel:!details.url.startsWith('file:')}));
 const win=new BrowserWindow({show:false,webPreferences:{sandbox:true,contextIsolation:true,nodeIntegration:false}});
 await win.loadFile(path.join(__dirname,'index.html'));
 const result=await win.webContents.executeJavaScript('('+readStorage.toString()+')()');
 fs.writeFileSync(path.join(folder,'storage.json'),result,{flag:'wx'});
 session.defaultSession.flushStorageData();
 win.destroy();
 app.quit();
}).catch(()=>app.exit(2));

