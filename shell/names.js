// Versions before 0.1.0 rc22 kept their browser data under the former name of the app. It moves once, before the app opens it.
// Used by the desktop app and the web app. The former name must stay in this file.
const old=/iptvnator(?!Android|:android-)/g,done='iptvcraft.names';
const fresh=name=>name.replace(old,'iptvcraft');
const ask=r=>new Promise((a,b)=>{r.onsuccess=()=>a(r.result);r.onerror=()=>b(r.error);});
function keys(store){
 for(const key of Object.keys(store)){
  const name=fresh(key),value=store.getItem(key);
  if(name===key){if(value?.includes('__iptvnator_xtream'))store.setItem(key,value.replaceAll('__iptvnator_xtream','__iptvcraft_xtream'));continue;}
  // Removed first, so a full storage has room for the copy.
  store.removeItem(key);
  if(store.getItem(name)===null)try{store.setItem(name,value.replaceAll('__iptvnator_xtream','__iptvcraft_xtream'));}catch(e){store.setItem(key,value);throw e;}
 }
}
// One transaction, so a copy is there completely or not at all.
async function database(name,known){
 const from=await ask(indexedDB.open(name)),stores=[];
 try{
  for(const key of from.objectStoreNames){
   const s=from.transaction(key).objectStore(key),index=[...s.indexNames].map(n=>{const {keyPath,unique,multiEntry}=s.index(n);return [n,keyPath,{unique,multiEntry}];});
   const [ids,values]=await Promise.all([ask(s.getAllKeys()),ask(s.getAll())]);
   stores.push({key,index,ids,values,keyPath:s.keyPath,autoIncrement:s.autoIncrement});
  }
  const add=(s,store)=>s.values.forEach((v,i)=>{const r=s.keyPath===null?store.add(v,s.ids[i]):store.add(v);r.onerror=e=>{e.preventDefault();e.stopPropagation();};});
  const open=indexedDB.open(fresh(name),known?undefined:from.version);
  if(!known)open.onupgradeneeded=()=>{for(const s of stores){const store=open.result.createObjectStore(s.key,{keyPath:s.keyPath,autoIncrement:s.autoIncrement});for(const i of s.index)store.createIndex(...i);add(s,store);}};
  const to=await ask(open);
  try{
   // The app already made its own. It keeps what it has and gets the rest.
   if(known)for(const s of stores)if(to.objectStoreNames.contains(s.key)){const tx=to.transaction(s.key,'readwrite');add(s,tx.objectStore(s.key));await new Promise((a,b)=>{tx.oncomplete=a;tx.onabort=()=>b(tx.error);});}
  }finally{to.close();}
 }finally{from.close();}
 await new Promise(r=>{const d=indexedDB.deleteDatabase(name);d.onsuccess=d.onerror=d.onblocked=r;});
}
export async function rename(){
 try{
  if(localStorage.getItem(done))return;
  keys(localStorage);keys(sessionStorage);
  const names=(await indexedDB.databases?.()||[]).map(d=>d.name);
  for(const n of names)if(fresh(n)!==n)await database(n,names.includes(fresh(n)));
  localStorage.setItem(done,'1');
 }catch(e){console.warn('Former names',e);}
}
