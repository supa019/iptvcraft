const profile=(action,fields={})=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'profile',request:{action,...fields}});
const result=req=>new Promise((resolve,reject)=>{
 req.onsuccess=()=>resolve(req.result);
 req.onerror=()=>reject(req.error);
});
const done=tx=>new Promise((resolve,reject)=>{
 tx.oncomplete=resolve;
 tx.onabort=()=>reject(tx.error);
});
async function restore(snapshot){
 // Retry in an uninitialized profile only. Angular has not opened these stores yet.
 for(const {name,version,stores} of snapshot.databases){
  await result(indexedDB.deleteDatabase(name));
  const open=indexedDB.open(name,version);
  open.onupgradeneeded=()=>{
   for(const s of stores){
    const store=open.result.createObjectStore(s.name,{keyPath:s.keyPath,autoIncrement:s.autoIncrement});
    for(const index of s.indexes)store.createIndex(index.name,index.keyPath,index);
   }
  };
  const db=await result(open);
  try{
   if(!stores.length)continue;
   const tx=db.transaction(stores.map(s=>s.name),'readwrite');
   for(const s of stores){
    const store=tx.objectStore(s.name);
    if(s.values.length!==s.keys.length)throw Error('record count');
    s.values.forEach((value,i)=>s.keyPath===null?store.add(value,s.keys[i]):store.add(value));
   }
   await done(tx);
   for(const s of stores){
    const store=db.transaction(s.name).objectStore(s.name);
    const [keys,values]=await Promise.all([result(store.getAllKeys()),result(store.getAll())]);
    if(JSON.stringify([keys,values])!==JSON.stringify([s.keys,s.values]))throw Error('storage verification');
   }
  }finally{db.close();}
 }
 for(const [key,value] of snapshot.local){
  localStorage.setItem(key,value);
  if(localStorage.getItem(key)!==value)throw Error('local storage verification');
 }
 await profile('imported');
}
export async function initialize(){
 const pending=await profile('storage');
 if(pending)await restore(pending);
 let importedPlayer;
 if((await indexedDB.databases()).some(d=>d.name==='ngStorage')){
  const db=await result(indexedDB.open('ngStorage'));
  try{
   if(db.objectStoreNames.contains('localStorage')){
    const settings=await result(db.transaction('localStorage').objectStore('localStorage').get('settings'));
    importedPlayer=settings?.player;
   }
  }finally{db.close();}
 }
 return Object.freeze({
  importedPlayer,
  counts:()=>profile('counts'),
  dbSearchContent:(playlist,text)=>profile('search',{text,playlist}),
  dbGlobalSearch:text=>profile('search',{text}),
  dbGetAppState:key=>profile('getState',{key}),
  dbSetAppState:(key,value)=>profile('setState',{key,value}),
  unlock:pin=>profile('unlock',{pin}),
  lock:async()=>{await profile('lock');window.dispatchEvent(new Event('craft-lock'));}
 });
}
