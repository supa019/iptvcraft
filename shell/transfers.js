const call=(action,args={})=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'provider',request:{action,...args}});
const file=(key,operation)=>call('file',{key,operation});
let nextId=1000000000;
export async function transfers(state,save){
 const running=new Map(),listeners=new Set();
 const all=state.files??=[];
 const find=key=>{const job=all.find(x=>x.key===key);if(!job)throw Error('Unknown file');return job;};
 const notify=async job=>{await save();for(const listener of listeners)listener({...job});};
 async function reconcile(){
  for(const job of all){
   if(running.has(job.key))continue;
   const {complete,partial}=await file(job.key,'stat');
   job.bytes=complete??partial;
   if(complete)job.status='completed';
   else if(job.status==='completed')job.status='missing';
   else if(job.status==='saving')job.status='interrupted';
  }
 }
 await reconcile();
 async function run(job){
  if(running.has(job.key)||job.status==='completed')throw Error('File busy');
  const id=++nextId;
  const task={id};
  running.set(job.key,task);
  job.status='saving';
  task.done=(async()=>{
   try{
    await notify(job);
    if(task.pause)throw Error('paused');
    job.bytes=await call('transfer',{id,key:job.key,url:job.url,headers:job.headers||{},recording:job.kind==='recording'});
    job.status='completed';
   }catch(e){
    job.status=task.pause?'paused':'failed';
    job.bytes=(await file(job.key,'stat').catch(()=>({partial:0}))).partial;
   }finally{
    running.delete(job.key);
    await notify(job);
   }
   return job;
  })();
  return task.done;
 }
 function start({url,headers,title,kind,owner,program}){
  if(!['recording','download','catchup','artwork'].includes(kind))throw Error('Invalid kind');
  const suffix=new URL(url).pathname.split('.').pop().toLowerCase();
  const ext=['mp4','mp3','wav','mkv','ts','webm','jpg','png'].includes(suffix)?suffix:kind==='artwork'?'jpg':'ts';
  const key=Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,'0')).join('')+'.'+ext;
  const job={key,kind,owner,title,url,headers,program,bytes:0};
  all.unshift(job);
  return {key,done:run(job)};
 }
 async function stop(key){
  const task=running.get(key);
  if(!task)throw Error('Not running');
  task.pause=find(key).kind!=='recording';
  await call('cancel',{id:task.id});
  return task.done;
 }
 async function remove(key){
  if(running.has(key))await stop(key);
  const job=find(key);
  await file(key,'remove');
  all.splice(all.indexOf(job),1);
  await notify({...job,status:'removed'});
 }
 function media(key){
  if(find(key).status!=='completed')throw Error('Incomplete');
  return 'http://craftmedia.localhost/'+key;
 }
 return {start,stop,remove,reconcile,media,stat:key=>file(key,'stat'),retry:(key,media)=>{const job=find(key);if(media&&!running.has(key))Object.assign(job,media);return run(job);},
  folder:custom=>call('folder',{change:custom??null}),
  // Forget finished entries and keep their files.
  clearCompleted:async()=>{const done=all.filter(x=>x.status==='completed');for(const job of done)all.splice(all.indexOf(job),1);await save();for(const fn of listeners)fn({status:'removed'});return done.length;},
  reveal:key=>file(key,'reveal'),list:()=>structuredClone(all),get:key=>structuredClone(find(key)),
  update:async(key,program)=>{const job=find(key);job.program=program;await notify(job);},
  subscribe:fn=>{listeners.add(fn);return ()=>listeners.delete(fn);}};
}
