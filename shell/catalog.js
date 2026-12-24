import {transfers} from './transfers.js';
const call=(action,args={})=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'profile',request:{action,...args}});
const identity=(...parts)=>JSON.stringify(parts);
const nativeKey=(source,id)=>identity('sqlite',source,id);
const normalize=s=>String(s||'').normalize('NFKC').trim().toLowerCase();
const match=item=>identity(item.type,normalize(item.title),String(item.year||''));
const distinct=a=>[...new Set(a)];
export function player(value){return ['mpv','vlc'].includes(value)?value:'embedded-mpv';}
export async function createCatalog(sources,library){
 const state=await call('workspace');
 const defaults=await library.dbGetAppState('liveTv').catch(()=>null);
 state.view??={rail:'Home',source:'',group:'',query:''};
 state.preferences??={player:player(defaults?.player??library.importedPlayer),layout:defaults?.layout||'grid',autoplay:true};
 state.preferences.player=player(state.preferences.player);
 state.pins??={};state.progress??={};state.hidden??=[];state.locked??=[];state.metadata??={};state.episodes??={};
 let items=new Map(),tail=Promise.resolve(),expires=0,lockTimer;
 const observers=new Set();
 function save(){
  const snapshot=structuredClone(state);
  const work=tail.then(()=>call('workspace',{value:snapshot}));
  tail=work.catch(()=>{});
  return work;
 }
 function announce(){for(const fn of observers)fn();}
 const files=await transfers(state,save);
 async function reload(){
  const legacy=await call('catalog');
  expires=legacy.expires?Date.now()+legacy.expires:0;
  clearTimeout(lockTimer);
  if(expires)lockTimer=setTimeout(()=>window.dispatchEvent(new Event('craft-lock')),legacy.expires+1);
  const ordered=field=>legacy.m3u.filter(x=>x[field]!=null).sort((a,b)=>a[field]-b[field]).map(x=>nativeKey(x.playlist,x.id));
  state.favorites??=distinct([...legacy.favorites.map(x=>nativeKey(...x)),...ordered('favoriteOrder')]);
  state.history??=distinct([...legacy.history.map(x=>nativeKey(...x)),...ordered('recentOrder')]);
  const entries=[];
  for(const row of [...legacy.items,...legacy.m3u]){
   const key=nativeKey(row.playlist,row.id);
   entries.push({...row,key,origin:'sqlite',groupKey:identity('sqlite',row.playlist,row.group)});
  }
  if(!state.seeded){
   for(const p of legacy.progress){
    const row=entries.find(x=>x.playlist===p.playlist&&x.providerId===(p.series??p.providerId)&&x.type===(p.series?'series':'movie'));
    if(!row)continue;
    const id=p.series?identity(row.key,'episode:'+p.providerId):row.key;
    state.progress[id]={seconds:p.seconds,duration:p.duration,watched:p.duration>0&&p.seconds>=p.duration*0.95};
   }
   state.seeded=true;
  }
  for(const source of sources.list()){
   const s=sources.read(source);
   if(s.config.kind==='xmltv')continue;
   for(const x of s.items){
    if(x.hidden||x.locked)continue;
    const key=identity(s.config.kind,source,x.id);
    entries.push({...x,key,origin:s.config.kind,source,groupKey:identity(s.config.kind,source,x.group),type:x.radio?'radio':x.type});
   }
  }
  items=new Map(entries.map(i=>[i.key,i]));
  for(const [parent,episodes] of Object.entries(state.episodes)){
   const series=items.get(parent);
   if(!series)continue;
   for(const ep of episodes){
    const key=identity(parent,ep.id);
    items.set(key,{...ep,key,parent,source:series.source,origin:series.origin,groupKey:series.groupKey,group:series.group,groupName:series.groupName,locked:series.locked,playlist:series.playlist});
   }
  }
  await save();announce();
 }
 await reload();
 sources.subscribe((_,status)=>{if(['ready','removed'].includes(status))reload().catch(console.error);});
 const open=x=>Date.now()<expires||!x.locked&&!state.locked.includes(x.groupKey);
 sources.concealed=(id,x)=>{
  const kind=sources.read(id).config.kind;
  return !open({locked:x.locked,groupKey:identity(kind,id,x.group)});
 };
 function visible(id){
  const item=items.get(id);
  return item&&open(item)&&!state.hidden.includes(item.groupKey)?item:null;
 }
 function get(id){
  const x=visible(id);
  if(!x)throw Error('Unavailable title');
  return {...x,...state.metadata[id],favorite:state.favorites.includes(id),progress:state.progress[id]};
 }
 function browse(view=state.view){
  const {rail,query,source,group}=view;
  const order=rail==='Favorites'?state.favorites:rail==='History'||rail==='Resume'?state.history:[...items.keys()];
  const type={'Live TV':'live',Radio:'radio',Movies:'movie',Series:'series'}[rail];
  let rows=order.filter(visible).map(get).filter(x=>
   (!type||x.type===type)&&(!source||x.source===source)&&(!group||x.groupKey===group)&&
   (rail!=='Resume'||x.progress?.seconds>0&&!x.progress.watched)&&
   (rail!=='Watched'||x.progress?.watched)&&
   (!query||normalize([x.title,x.groupName||x.group,x.actors,x.overview,x.source].join(' ')).includes(normalize(query)))&&
   (rail!=='Discover'||['movie','series'].includes(x.type)));
  if(rail==='Discover')rows.sort((a,b)=>Number(b.rating||0)-Number(a.rating||0));
  if(rail==='Recent additions')rows.sort((a,b)=>String(b.added||'').localeCompare(String(a.added||'')));
  return rows;
 }
 async function change(fn){fn();await save();announce();}
 function edit(list,ids,action,index=0){
  const current=state[list];
  const valid=distinct(ids);
  valid.forEach(get);
  return change(()=>{
   const rest=current.filter(id=>!valid.includes(id));
   if(action!=='remove')rest.splice(index,0,...valid);
   state[list]=rest;
  });
 }
 function alternatives(id){
  const target=get(id),token=match(target);
  const list=['movie','series'].includes(target.type)?[...items.values()].filter(x=>visible(x.key)&&match(x)===token):[target];
  const first=state.pins[token]||id;
  return list.sort((a,b)=>Number(b.key===first)-Number(a.key===first));
 }
 async function choose(id,available=async row=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'provider',request:{action:'probe',...await stream(row.key)}})){
  const rows=alternatives(id);
  // Portal links can be single use. Leave a lone title for the player.
  if(rows.length===1&&rows[0].origin==='stalker')return get(id);
  for(const row of rows){
   try{if(await available(row))return get(row.key);}catch{/* Try the next matching provider. */}
  }
  throw Error('No available source');
 }
 async function select(id){
  get(id);
  await change(()=>{state.selected=id;state.history=distinct([id,...state.history]);});
  return get(id);
 }
 async function episodes(id){
  const x=get(id);
  if(x.type!=='series')throw Error('Not a series');
  if(!state.episodes[id]&&x.origin!=='m3u'){
   state.episodes[id]=await sources.episodes(x);
   await reload();
  }
  return [...items.values()].filter(x=>x.parent===id).map(x=>get(x.key));
 }
 function upNext(id){
  const row=get(id);
  if(!row.parent)return null;
  const siblings=[...items.values()].filter(x=>x.parent===row.parent);
  const next=siblings[siblings.findIndex(x=>x.key===id)+1];
  return next?get(next.key):null;
 }
 async function progress(batch){
  for(const {id,seconds,duration} of batch){
   get(id);
   if(!Number.isFinite(seconds)||seconds<0||!Number.isFinite(duration)||duration<0)throw Error('Invalid position');
  }
  await change(()=>{for(const {id,seconds,duration,watched} of batch){
   state.progress[id]={seconds,duration,watched:watched??(duration>0&&seconds>=duration*0.95)};
   state.history=distinct([id,...state.history]);
  }});
 }
 async function finish(id){
  const x=get(id),duration=x.progress?.duration||0;
  await progress([{id,seconds:duration,duration,watched:true}]);
  const next=upNext(id);
  return next&&state.preferences.autoplay?select(next.key):null;
 }
 async function metadata(id,token,base='https://api.themoviedb.org/3'){
  const item=get(id);
  if(state.metadata[id]&&!state.metadata[id].provider)return state.metadata[id];
  if(!/^\d+$/.test(item.tmdb)||!token)throw Error('TMDB ID and token required');
  const type=item.type==='series'?'tv':'movie';
  const data=JSON.parse(await window.__TAURI_INTERNALS__.invoke('desktop',{op:'provider',request:{action:'fetch',id:crypto.getRandomValues(new Uint32Array(1))[0],url:base+'/'+type+'/'+item.tmdb+'?append_to_response=credits',headers:{Authorization:'Bearer '+token}}}));
  if(String(data.id)!==String(item.tmdb))throw Error('Wrong title');
  const value={overview:data.overview||'',actors:(data.credits?.cast||[]).map(a=>a.name).join(', '),rating:data.vote_average};
  await change(()=>{state.metadata[id]=value;});
  return value;
 }
 async function info(id){
  const item=get(id),value={provider:true};
  for(const [key,v] of Object.entries(await sources.info(item)))if(v&&!(key==='tmdb'&&item.tmdb))value[key]=v;
  await change(()=>{state.metadata[id]={...value,...(state.metadata[id]?.provider===undefined?state.metadata[id]:{})};});
  return value;
 }
 const stream=async id=>sources.stream(get(id));
 // Portal links expire, so a retry asks for a new one.
 async function retry(key){
  const job=files.get(key);
  let media;
  if(job.owner&&['download','recording'].includes(job.kind)&&get(job.owner).origin==='stalker')media=await stream(job.owner);
  return files.retry(key,media);
 }
 async function lockGroup(key,locked){
  const row=[...items.values()].find(x=>x.groupKey===key);
  if(!row)throw Error('Unknown group');
  if(Date.now()>=expires)throw Error('Unlock first');
  await call('lockGroup',{playlist:row.origin==='sqlite'?row.playlist:'',group:row.group||'',locked});
  await change(()=>{state.locked=locked?distinct([...state.locked,key]):state.locked.filter(k=>k!==key);});
  await reload();
 }
 async function setPin(pin){
  await call('setPin',{pin});
  if(pin===null)state.locked=[];
  await reload();
 }
 async function capture(id,kind,program){
  const x=get(id);
  let media;
  if(kind==='artwork')media={url:x.logo};
  else if(kind==='catchup'){
   media=await sources.archive(x,program,{file:true});
  }else media=await stream(id);
  return files.start({...media,title:x.title,kind,owner:id,program});
 }
 return {mergeHosted:(rail,ids)=>edit(rail==='History'?'history':'favorites',ids,'add'),browse,get,files,stream,capture,reload,select,progress,finish,upNext,episodes,metadata,alternatives,choose,info,retry,lockGroup,setPin,protection:()=>call('protected'),
  unlock:async pin=>{await library.unlock(pin);await reload();},lock:()=>library.lock(),
  observe:fn=>{observers.add(fn);return ()=>observers.delete(fn);},
  groups:()=>[...new Map([...items.values()].filter(open).map(x=>[x.groupKey,{key:x.groupKey,name:x.groupName||x.group||'Other',source:x.source,hidden:state.hidden.includes(x.groupKey),locked:!!x.locked||state.locked.includes(x.groupKey)}])).values()],
  hide:(key,hidden)=>change(()=>{state.hidden=hidden?distinct([...state.hidden,key]):state.hidden.filter(k=>k!==key);}),
  preferences:()=>({...state.preferences}),configure:settings=>change(()=>{Object.assign(state.preferences,settings);state.preferences.player=player(state.preferences.player);}),
  view:()=>({...state.view}),navigate:view=>change(()=>{state.view={...state.view,...view};}),
  selected:()=>visible(state.selected)?get(state.selected):null,
  favorites:(ids,action,index)=>edit('favorites',ids,action,index),
  clearHistory:ids=>edit('history',ids??state.history.filter(visible),'remove'),
  clearProgress:ids=>change(()=>{for(const id of ids??Object.keys(state.progress).filter(visible))delete state.progress[id];}),
  pin:(id,enabled=true)=>change(()=>{const token=match(get(id));if(enabled)state.pins[token]=id;else delete state.pins[token];}),
  cacheSize:()=>Object.keys(state.metadata).length,clearCache:()=>change(()=>{state.metadata={};})};
}
