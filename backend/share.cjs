'use strict';
// Copies this computer's library to its own running server, so connected devices get the sources, favorites,
// recently viewed and playback progress without manual imports. Runs after a change only. It never writes to the local library.
// The ledger holds what was sent last. Only differences go out, so choices made on a device stay.
const fs=require('node:fs'),path=require('node:path'),{randomUUID,createHash}=require('node:crypto');
const sha=x=>createHash('sha256').update(x).digest('hex');
const watched=/^DB_(ADD|REMOVE|CLEAR|SAVE|REPLACE|RESTORE|UPSERT|MUTATE|TOUCH|CREATE|UPDATE|DELETE|MIGRATE)_.*(PLAYLIST|FAVORITE|RECENT|POSITION|M3U)/;
const time=v=>{
 if(typeof v==='number'||/^\d+$/.test(String(v??'').trim())){const n=Number(v);return Number.isFinite(n)?(n>1e10?n:n*1000):0;}
 const s=String(v??'').trim(),t=Date.parse(/^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d(\.\d+)?$/.test(s)?s.replace(' ','T')+'Z':s);return Number.isFinite(t)?t:0;
};
const title=v=>typeof v==='string'?v.replace(/\p{Cc}/gu,' ').slice(0,512).trim():undefined;
const clean=o=>Object.fromEntries(Object.entries(o).filter(([,v])=>v!==undefined));
const digits=v=>v!=null&&/^\d+$/.test(String(v))?String(v):undefined;
const key=ref=>sha(JSON.stringify(Object.values(ref)));
const kinds=['live','movie','series'];
function xtream(item){
 const kind=item.type==='vod'?'movie':item.type,id=Number(item.xtream_id);
 if(!kinds.includes(kind)||!Number.isSafeInteger(id)||id<=0)return null;
 return {ref:{provider:'xtream',kind,id:String(id)},snapshot:clean({title:title(item.title),tmdbId:digits(item.tmdb_id),releaseYear:digits(item.release_year),identityConflict:item.catalog_missing_reason==='identity_conflict'?true:undefined})};
}
// Same rules as the original favorites-stalker-reference.ts and favorites-reference-adapters.ts.
function stalker(item){
 if(!item||typeof item!=='object')return null;
 const id=[item.id,item.stream_id,item.series_id,item.movie_id].find(v=>v!=null&&String(v).trim());
 if(id==null||/[/?#@\s]/.test(String(id).trim()))return null;
 const category=item.favoriteContentType??String(item.category_id??''),on=v=>v===true||v===1||v==='1';
 const series=category==='series'||item.series_id!=null||on(item.is_series)||!!item.series?.length;
 const radio=['true','1'].includes(String(item.radio??'').trim().toLowerCase())||category.toLowerCase()==='radio';
 const kind=series?'series':radio?'radio':category==='itv'||item.stream_type==='live'?'live':category==='vod'||item.movie_id!=null||item.stream_type==='movie'?'movie':null;
 if(!kind)return null;
 const mode=item.series?.length?'embedded':on(item.is_series)?'lazy':'regular';let episodes;
 if(series&&mode==='embedded'){episodes=item.series.map(Number).filter(n=>Number.isSafeInteger(n)&&n>0);if(!episodes.length||episodes.length>2000)return null;}
 return {ref:{provider:'stalker',kind,id:String(id).trim(),...(series&&{mode})},snapshot:clean({title:title(item.title??item.name),categoryId:category||undefined,stalkerSeriesCatalog:item.favoriteContentType==='series'&&series&&mode!=='regular'?'series':undefined,episodes})};
}
function m3u(value,channels){
 if(typeof value!=='string')return null;
 let url=value.includes('://')?value:undefined;
 if(!url){const urls=new Set(channels.filter(c=>c.id===value||c.channel_id===value).map(c=>c.url).filter(Boolean));if(urls.size!==1)return null;url=[...urls][0];}
 return {ref:{provider:'m3u',version:1,urlHash:sha(url)},snapshot:clean({title:title(channels.find(c=>c.url===url)?.name)})};
}
exports.create=({local,ready,file,connected,source,enabled,setEnabled})=>{
 let session,timer,due=0,running=false,again=false,failures=0,ledger,restore=false;
 const log=m=>{if(process.env.IPTVCRAFT_BACKEND_LOG)process.stderr.write('share '+m+'\n');};
 const active=()=>session&&enabled()&&!connected();
 function touch(delay){
  if(!active())return;
  if(running){again=true;return;}
  const at=Date.now()+delay;if(timer&&due<=at)return;
  clearTimeout(timer);due=at;timer=setTimeout(run,delay);timer.unref?.();
 }
 async function run(){
  timer=undefined;if(!active())return;
  if(!ready()){touch(1000);return;}
  running=true;again=false;const owner=session;
  try{await push(owner);failures=0;}
  catch(e){log(e?.message);if(++failures<6)again=true;}
  finally{running=false;if(again)touch(failures?15000*failures:3000);}
 }
 function open(instance){
  if(ledger?.instance===instance)return;
  try{ledger=JSON.parse(fs.readFileSync(file,'utf8'));}catch{ledger=null;}
  if(ledger?.instance!==instance||!ledger.sources)ledger={instance,device:randomUUID(),sources:{}};
 }
 function save(){const temp=file+'.tmp';fs.mkdirSync(path.dirname(file),{recursive:true});fs.writeFileSync(temp,JSON.stringify(ledger));fs.renameSync(temp,file);}
 async function push(owner){
  const instance=owner.instanceId;
  const api=async(method,route,body,headers={},accept=[])=>{
   if(session!==owner||!active())throw Error('stopped');
   headers={'X-IPTVnator-Instance-Id':instance,...headers};let r;
   if(owner.request)r=await owner.request({method,path:route,headers,body});
   else{
    const f=await fetch('http://127.0.0.1:4334/api'+route,{method,headers:{...headers,Authorization:'Bearer '+owner.code,...(body&&{'Content-Type':'application/json'})},body:body&&JSON.stringify(body),signal:AbortSignal.timeout(120000)});
    r={status:f.status,etag:f.headers.get('etag'),body:await f.json().catch(()=>null)};
   }
   if(r.status>=400&&!accept.includes(r.status))throw Error(method+' '+route.split('/')[2]+' '+r.status);
   return r;
  };
  const metas=await local('DB_GET_APP_PLAYLIST_METAS');if(!Array.isArray(metas))throw Error('library');
  open(instance);
  const {sourceFromPlaylist,validateSource}=source(),shared=new Set((await api('GET','/v1/sources')).body.entries.map(e=>e.source.id));
  const device=ledger.device,op=()=>({operationId:randomUUID(),deviceId:device}),views=[],lists=[],full=new Map();
  const document=async id=>{if(!full.has(id))full.set(id,await local('DB_GET_APP_PLAYLIST',id));return full.get(id);};
  // After switching on again, sources removed on a device return.
  if(restore){for(const [id,entry] of Object.entries(ledger.sources))if(!shared.has(entry.id))delete ledger.sources[id];restore=false;}
  for(const meta of metas){
   const id=meta._id;full.clear();
   try{
    const plain=sourceFromPlaylist(meta,false),text=plain.kind==='m3u-text',hash=sha(JSON.stringify([{...plain,id:''},text?[meta.updateDate,meta.count]:0]));
    let entry=ledger.sources[id];
    const complete=async target=>validateSource({...(text?sourceFromPlaylist(await document(id)):plain),id:target});
    if(!entry){
     let body;try{body=await complete(randomUUID());}catch{log('skipped a source');continue;}
     const r=await api('PUT','/v1/sources/'+body.id,body,{'If-None-Match':'*'});
     entry=ledger.sources[id]={id:r.body.id,made:r.status===201,hash};shared.add(entry.id);save();
    }else if(!shared.has(entry.id))continue; // Removed on a device.
    else if(entry.hash!==hash){
     const now=await api('GET','/v1/sources/'+entry.id);
     if(now.body.kind===plain.kind){let body;try{body=await complete(entry.id);}catch{continue;}await api('PATCH','/v1/sources/'+entry.id,body,{'If-Match':now.etag});}
     entry.hash=hash;save();
    }
    const context=(await api('GET','/v1/favorites/sources/'+entry.id)).body;
    if(entry.incarnation!==context.sourceIncarnation)Object.assign(entry,{incarnation:context.sourceIncarnation,favorites:{},views:{},positions:{}});
    const place={instanceId:instance,scope:'shared',sourceId:entry.id,sourceIncarnation:entry.incarnation};
    const states=async area=>{const map=new Map();let cursor;do{const {body}=await api('GET',`/v1/${area}/sources/${entry.id}/items`+(cursor?'?cursor='+encodeURIComponent(cursor):''));for(const e of body.entries)map.set(key(e.address.content),e.state);cursor=body.cursor;}while(cursor);return map;};
    const provider=context.provider;
    // Favorites. Entries hidden by the parental lock stay as they are.
    let hidden=new Set(),favorites;
    if(provider==='xtream'){
     favorites=(await local('DB_GET_FAVORITES',id)).map(xtream);
     const open=new Set(favorites.filter(Boolean).map(f=>key(f.ref)));
     hidden=new Set((await local('DB_GET_FAVORITES_FOR_BACKUP',id)).map(xtream).filter(Boolean).map(f=>key(f.ref)).filter(k=>!open.has(k)));
    }else{
     const list=meta.favorites??[],recent=meta.recentlyViewed??[];
     const items=provider==='m3u'&&(list.length||recent.length)&&sha(JSON.stringify([list,recent]))!==entry.m3u?await document(id):null;
     const channels=items?items.playlist?.items??items.items??[]:[];
     if(provider==='stalker')favorites=list.map(stalker);
     else if(items||!list.length){favorites=list.map(v=>m3u(v,channels));entry.lists={views:recent.map(v=>{const url=m3u(v?.url,channels);return url&&{...url,at:time(v.added_at)};}).filter(Boolean)};}
     else favorites=null;
     if(provider==='m3u')lists.push([entry,sha(JSON.stringify([list,recent]))]);
    }
    if(favorites){
     const want=new Map(favorites.filter(Boolean).map(f=>[key(f.ref),f])),add=[...want].filter(([k])=>entry.favorites[k]?.on!==1),gone=Object.entries(entry.favorites).filter(([k,v])=>v.on===1&&!want.has(k)&&!hidden.has(k));
     if(add.length||gone.length){
      const now=await states('favorites');
      const set=async(k,ref,member,snapshot)=>{
       const state=now.get(k)??{revision:0,member:false},known=entry.favorites[k];
       // Without a record here, a removal on a device wins.
       if(state.member!==member&&(known||!state.revision))await api('POST','/v1/favorites/operations',{address:{...place,content:ref},operation:{...op(),expectedRevision:state.revision,member,...(member&&{snapshot})}},{},[400]);
       entry.favorites[k]={on:+member,ref};
      };
      // Older favorites first, as the server lists them by change.
      for(const [k,f] of add)await set(k,f.ref,true,f.snapshot);
      for(const [k,v] of gone)await set(k,v.ref,false);
     }
    }
    // Recently viewed. The server stamps the order, so all sources are sent together below.
    const recent=provider==='xtream'?(await local('DB_GET_RECENT_ITEMS',id,{all:true})).map(i=>{const x=xtream(i);return x&&{...x,at:time(i.viewed_at)};}):provider==='stalker'?(meta.recentlyViewed??[]).map(i=>{const x=stalker(i);return x&&{...x,at:time(i.added_at)};}):favorites?entry.lists.views:null;
    delete entry.lists;
    if(recent){
     const want=new Map(recent.filter(Boolean).map(v=>[key(v.ref),v])),oldest=Math.min(...[...want.values()].map(v=>v.at));
     const add=[...want].filter(([k,v])=>!(entry.views[k]?.at>=v.at)),gone=Object.entries(entry.views).filter(([k,v])=>v.on!==0&&!want.has(k)&&(!want.size||v.at>oldest));
     if(add.length||gone.length)views.push({entry,add,gone});
    }
    // Playback progress of movies and episodes.
    if(provider!=='m3u'){
     const want=new Map();
     for(const p of await local('DB_GET_ALL_PLAYBACK_POSITIONS',id)){
      const content=p.contentType==='vod'?{provider,kind:'vod',id:String(p.contentXtreamId)}:p.contentType==='episode'&&provider==='xtream'&&p.seriesXtreamId!=null?{provider,kind:'episode',id:String(p.contentXtreamId),seriesId:String(p.seriesXtreamId)}:null;
      const duration=Math.floor(p.durationSeconds??0),seconds=Math.max(0,Math.floor(p.positionSeconds??0));
      if(!content||!Number.isSafeInteger(p.contentXtreamId)||p.contentXtreamId<0)continue;
      const done=duration>0&&Math.round(seconds/duration*100)>=90,number=(n,v)=>Number.isSafeInteger(v)&&v>=0?{[n]:v}:{};
      want.set(key(content),{content,sum:seconds+'/'+duration,operation:{kind:'import',watched:done,resume:done?null:{positionSeconds:seconds,...(duration>0&&{durationSeconds:duration})},positionMetadata:{contentXtreamId:p.contentXtreamId,...number('seriesXtreamId',p.seriesXtreamId),...number('seasonNumber',p.seasonNumber),...number('episodeNumber',p.episodeNumber),...(time(p.updatedAt)&&{playedAt:new Date(time(p.updatedAt)).toISOString()})}}});
     }
     const add=[...want].filter(([k,v])=>entry.positions[k]?.sum!==v.sum),gone=Object.entries(entry.positions).filter(([k,v])=>v.sum&&!want.has(k));
     if(add.length||gone.length){
      const now=await states('activity');
      const send=async(k,content,sum,operation)=>{
       const revision=now.get(k)?.revision??0;
       if(entry.positions[k]||!revision)await api('POST','/v1/activity/operations',{address:{...place,content},operation:{...op(),expectedRevision:revision,...operation}},{},[400]);
       entry.positions[k]={sum,content};
      };
      for(const [k,v] of add)await send(k,v.content,v.sum,v.operation);
      for(const [k,v] of gone)await send(k,v.content,'',{kind:'reset'});
     }
    }
   }finally{save();}
  }
  const scopes=new Map(),history=async(entry,operation)=>{
   let s=scopes.get(entry);if(!s)scopes.set(entry,s=(await api('GET','/v1/history/sources/'+entry.id)).body);
   s.state=(await api('POST','/v1/history/operations',{scope:s.scope,operation:{...op(),baseRevision:s.state.revision,...operation}})).body.state;
  };
  try{
   for(const {entry,k,v} of views.flatMap(({entry,add})=>add.map(([k,v])=>({entry,k,v}))).sort((a,b)=>a.v.at-b.v.at)){
    let s=scopes.get(entry);if(!s)scopes.set(entry,s=(await api('GET','/v1/history/sources/'+entry.id)).body);
    if(entry.views[k]||!s.state.items.some(i=>key(i.reference)===k))await history(entry,{kind:'touch',viewedAt:v.at,reference:v.ref,snapshot:v.snapshot});
    entry.views[k]={at:v.at,ref:v.ref};
   }
   for(const {entry,gone} of views)for(const [k,v] of gone){await history(entry,{kind:'remove',viewedAt:Date.now(),reference:v.ref});entry.views[k]={...v,on:0};}
   for(const [entry,sum] of lists)entry.m3u=sum;
  }finally{save();}
  // A source deleted here goes from the server too, if this feature added it.
  const present=new Set(metas.map(m=>m._id));
  for(const [id,entry] of Object.entries(ledger.sources))if(!present.has(id)){
   if(entry.made&&shared.has(entry.id)){const now=await api('GET','/v1/sources/'+entry.id,undefined,{},[404]);if(now.status<400)await api('DELETE','/v1/sources/'+entry.id,undefined,{'If-Match':now.etag});}
   delete ledger.sources[id];save();
  }
  log('done');
 }
 return {
  session(value){session=value;ledger=undefined;clearTimeout(timer);timer=undefined;failures=0;touch(1000);},
  changed(channel){if(session&&watched.test(channel)){failures=0;touch(/POSITION/.test(channel)?10000:1500);}},
  enabled,
  // Local source id to server source id, for backend/streams.cjs.
  map(){
   let l=ledger;if(!l)try{l=JSON.parse(fs.readFileSync(file,'utf8'));}catch{}
   return Object.fromEntries(Object.entries(l?.sources||{}).map(([id,e])=>[id,e.id]));
  },
  // Everything is on the server before this app moves to it.
  async flush(){
   if(!active())return;
   clearTimeout(timer);timer=undefined;failures=0;
   while(running)await new Promise(r=>setTimeout(r,50));
   clearTimeout(timer);timer=undefined;failures=0;await run();
   if(failures)throw Error('The library could not be shared');
  },
   set(on){setEnabled(on);if(on){restore=true;failures=0;touch(100);}else{clearTimeout(timer);timer=undefined;}},
 };
};
