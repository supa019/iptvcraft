import {address,endpoint,m3u,xtream,stalker,portal,pages,title,playable,xmltv} from './adapters.js';
const ipc=(op,action,args={})=>window.__TAURI_INTERNALS__.invoke('desktop',{op,request:{action,...args}});
const storage=(action,args)=>ipc('profile',action,args);
const hour=3600000;
let next=0;
async function download(url,headers,signal){
 signal.throwIfAborted();
 const id=++next;
 const pending=ipc('provider','fetch',{url:address(url),headers,id});
 const cancel=()=>{ipc('provider','cancel',{id}).catch(()=>{});};
 signal.addEventListener('abort',cancel,{once:true});
 try{
  const text=await pending;
  signal.throwIfAborted();
  return text;
 }finally{signal.removeEventListener('abort',cancel);}
}
async function readFile(file){
 if(file.size>32*1024*1024)throw Error('File too large');
 if(!file.name.endsWith('.gz'))return file.text();
 const reader=file.stream().pipeThrough(new DecompressionStream('gzip')).getReader();
 const chunks=[];
 let size=0;
 while(true){
  const {value,done}=await reader.read();
  if(done)break;
  if((size+=value.length)>32*1024*1024){await reader.cancel();throw Error('Guide too large');}
  chunks.push(value);
 }
 return new Blob(chunks).text();
}
const cancelled=()=>new DOMException('Cancelled','AbortError');
const key=s=>s.trim().toLowerCase();
// The start time in a timeshift address follows the server clock.
function wall(time,zone){
 let format;
 const options={year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23'};
 try{format=new Intl.DateTimeFormat('en-CA',{...options,timeZone:zone||'UTC'});}
 catch{format=new Intl.DateTimeFormat('en-CA',{...options,timeZone:'UTC'});}
 const p=Object.fromEntries(format.formatToParts(time).map(x=>[x.type,x.value]));
 return p.year+'-'+p.month+'-'+p.day+':'+p.hour+'-'+p.minute;
}
function identity(c){
 return JSON.stringify([c.kind,c.url||c.filename,c.username||c.mac||'']);
}
export async function createSources(){
 const saved=new Map((await storage('sources')).map(s=>[s.config.id,s]));
 const jobs=new Map(),failures=new Map(),listeners=new Set();
 const notify=(id,state)=>{for(const listener of listeners)listener({id,state});};
 const source=id=>{const s=saved.get(id);if(!s)throw Error('Unknown source');return s;};
 function fresh(id,now=Date.now()){
  const {config,updated}=source(id);
  return !failures.has(id)&&now>=updated&&now-updated<(config.hours??12)*hour;
 }
 async function run(config,{file,probe=false}={}){
  const c=structuredClone(config);
  const id=c.id?.trim();
  if(!id||id!==c.id||id.length>120||!['m3u','xmltv','stalker','xtream'].includes(c.kind))throw Error('Invalid source');
  if(file){delete c.url;c.filename=file.name;c.auto=false;}
  else c.url=address(c.url);
  if(!Number.isFinite(c.hours??12)||(c.hours??12)<=0||!Number.isFinite(c.shift??0)||Math.abs(c.shift??0)>48)throw Error('Invalid interval');
  const signature=identity(c);
  if(jobs.has(id)||[...jobs.values()].some(j=>j.signature===signature))throw Error('Busy');
  if(!probe&&[...saved].some(([k,s])=>k!==id&&identity(s.config)===signature))throw Error('Duplicate source');
  const job={controller:new AbortController(),signature};
  const signal=job.controller.signal;
  jobs.set(id,job);
  notify(id,'loading');
  try{
   const get=(url,extra)=>download(url,{...c.headers,...extra},signal);
   let result;
   if(c.kind==='xtream')result=await xtream(c,get,probe,signal);
   else if(c.kind==='stalker')result=await stalker(c,get,probe,signal);
   else{
    const text=file?await readFile(file):await get(c.url);
    signal.throwIfAborted();
    result=c.kind==='xmltv'?await xmltv(text,signal):await m3u(text,c.url,signal);
   }
   signal.throwIfAborted();
   if(!probe){
    const previous=saved.get(id);
    if(result.partial&&previous&&identity(previous.config)===signature){
     const known=new Set(result.items.map(x=>x.id));
     result.items.push(...previous.items.filter(x=>x.found&&!known.has(x.id)));
    }
    const mappings=previous&&identity(previous.config)===signature?previous.mappings??[]:[];
    const snapshot={config:c,updated:Date.now(),mappings,...result};
    job.committing=true;
    await storage('publish',{id,snapshot});
    saved.set(id,snapshot);
    failures.delete(id);
   }
   notify(id,'ready');
   return result.items.length;
  }catch(e){
   if(signal.aborted){notify(id,'cancelled');throw cancelled();}
   if(!probe&&saved.has(id))failures.set(id,Date.now()+60000);
   notify(id,'failed');
   throw e;
  }finally{jobs.delete(id);}
 }
 function cancel(id){
  const job=jobs.get(id);
  if(!job||job.committing)return false;
  job.controller.abort();
  return true;
 }
 async function remove(id){
  if(jobs.has(id))throw Error('Busy');
  await storage('removeSource',{id});
  saved.delete(id);failures.delete(id);notify(id,'removed');
 }
 async function schedule(now=Date.now()){
  for(const [id,{config}] of saved){
   if(!config.auto||!config.url||jobs.has(id)||fresh(id,now)||(failures.get(id)??0)>now)continue;
   try{await run(config);}catch{/* keep previous snapshot until retry */}
  }
 }
 const root=c=>address(c.url).replace(/\/$/,'').replace(/\/player_api\.php$/,'');
 const text=(url,headers)=>download(url,headers,new AbortController().signal);
 const xt=async(c,params)=>JSON.parse(await text(endpoint(root(c)+'/player_api.php',{username:c.username,password:c.password,...params}),c.headers||{}));
 const open=c=>portal(c,(url,extra)=>text(url,{...c.headers,...extra}));
 // Imported Electron rows keep credentials in their original table until playback.
 async function configuration(entry){
  if(entry.origin!=='sqlite')return source(entry.source).config;
  const c=await storage('connection',{playlist:entry.playlist});
  c.headers={};
  for(const [key,name] of [['agent','User-Agent'],['referer','Referer'],['origin','Origin']])if(c[key])c.headers[name]=c[key];
  return c;
 }
 async function episodes(entry){
  const c=await configuration(entry),numbers=entry.numbers||[];
  const row=(id,season,episode,more)=>({id:'episode:'+id,providerId:String(id),season:Number(season)||1,episode:Number(episode)||0,type:'episode',title:'Episode '+episode,overview:'',...more});
  let list;
  if(c.kind==='xtream'){
   const data=await xt(c,{action:'get_series_info',series_id:entry.providerId});
   list=Object.values(data.episodes||{}).flat().map(e=>row(e.id,e.season,e.episode_num,{title:e.title||'Episode '+e.episode_num,extension:e.container_extension||'mp4',overview:e.info?.plot||'',logo:e.info?.movie_image}));
  }else if(c.kind==='stalker'&&numbers.length){
   list=numbers.map(n=>row(entry.providerId+':'+n,1,n,{portal:'vod',command:entry.command,number:n}));
  }else if(c.kind==='stalker'){
   const {api}=await open(c);
   const seasons=(await pages(api,entry.portal,{movie_id:entry.providerId})).rows;
   list=[];
   for(const [i,s] of seasons.entries()){
    const season=Number(s.season_number||/\d+/.exec(s.name||'')?.[0])||i+1;
    if(Array.isArray(s.series)&&s.series.length)for(const n of s.series)list.push(row(s.id+':'+n,season,n,{portal:'vod',command:s.cmd,number:n}));
    else if(entry.portal==='vod')for(const e of (await pages(api,'vod',{movie_id:s.video_id||entry.providerId,season_id:s.id})).rows){
     const n=Number(e.series_number)||list.length+1;
     list.push(row(s.id+':'+e.id,season,n,{title:e.name||'Episode '+n,portal:'vod',command:typeof e.cmd==='string'?e.cmd:'',file:{movie_id:s.video_id||entry.providerId,season_id:s.id,episode_id:e.id}}));
    }
   }
  }else throw Error('No episode provider');
  return list.sort((a,b)=>a.season-b.season||a.episode-b.episode);
 }
 async function linked(c,entry){
  const base=address(c.url);
  if(entry.direct&&/^\S*\s*https?:/i.test(entry.command)){
   const url=playable(base,'',entry.command);
   if(!/^(localhost|127\.|0\.0\.0\.0|\[::)/i.test(new URL(url).hostname))return {url,headers:{...c.headers}};
  }
  const {api,headers}=await open(c);
  let command=entry.command;
  if(!command&&entry.file){
   const file=(await pages(api,'vod',entry.file)).rows.find(f=>['1','true'].includes(String(f.is_file))&&(f.file_type==null||f.file_type==='video')&&f.cmd);
   if(!file)throw Error('Nothing to play');
   command=file.protocol==='custom'?'/media/file_'+Number(file.id)+'.mpg':file.cmd;
  }
  const js=await api(entry.portal&&entry.portal!=='itv'?'vod':'itv','create_link',{cmd:command,...(entry.number?{series:entry.number}:{})});
  if(js?.error)throw Error('Portal refused the title');
  const url=playable(base,command,js?.cmd);
  // Portal credentials stay on the portal host.
  const own=new URL(url).hostname===new URL(base).hostname&&!(base.startsWith('https:')&&url.startsWith('http:'));
  return {url,headers:own?{...c.headers,...headers}:{...c.headers}};
 }
 async function stream(entry){
  const c=await configuration(entry);
  const headers={...c.headers,...entry.headers};
  if(entry.url)return {url:address(entry.url),headers};
  if(c.kind==='stalker'){
   if(entry.type==='series')throw Error('No stream');
   if(entry.origin==='sqlite')throw Error('Add this portal in Playlists and guide');
   return linked(c,entry);
  }
  if(c.kind!=='xtream'||entry.type==='series')throw Error('No stream');
  let extension=entry.extension;
  // The Electron database does not store the container type.
  if(!extension&&entry.type==='movie')extension=(await xt(c,{action:'get_vod_info',vod_id:entry.providerId}).catch(()=>null))?.movie_data?.container_extension;
  const type=entry.type==='episode'?'series':entry.type==='radio'?'live':entry.type;
  const parts=[type,c.username,c.password,entry.providerId].map(encodeURIComponent);
  return {url:root(c)+'/'+parts.join('/')+'.'+encodeURIComponent(extension||(type==='live'?'ts':'mp4')),headers};
 }
 async function info(entry){
  const c=await configuration(entry);
  if(c.kind!=='xtream'||!['movie','series'].includes(entry.type))throw Error('No provider details');
  const v=(await xt(c,entry.type==='movie'?{action:'get_vod_info',vod_id:entry.providerId}:{action:'get_series_info',series_id:entry.providerId})).info||{};
  return {overview:String(v.plot||v.description||''),actors:String(v.cast||v.actors||''),rating:Number(v.rating)||undefined,genre:String(v.genre||''),tmdb:/^\d+$/.test(v.tmdb_id)?String(v.tmdb_id):undefined};
 }
 // Large portals expose more titles than the bounded refresh stores.
 async function find(id,query){
  const snapshot=source(id),c=snapshot.config;
  if(c.kind!=='stalker'||!query.trim())throw Error('No portal search');
  if(jobs.has(id))throw Error('Busy');
  const {api}=await open(c),known=new Set(snapshot.items.map(x=>x.id)),names=new Map(snapshot.items.map(x=>[x.group,x.groupName]));
  const items=[...snapshot.items];
  let matches=0;
  for(const kind of ['vod','series']){
   const found=await pages(api,kind,{category:'*',search:query.trim()},5).catch(()=>({rows:[]}));
   for(const row of found.rows){
    const item={...title(row,kind),found:true};item.groupName=names.get(item.group)||'';
    matches++;
    if(!known.has(item.id)){known.add(item.id);items.push(item);}
   }
  }
  if(items.length>snapshot.items.length)await commit(id,{...snapshot,items});
  return matches;
 }
 async function commit(id,snapshot){
  if(jobs.has(id))throw Error('Busy');
  jobs.set(id,{committing:true,signature:identity(snapshot.config)});
  try{
   await storage('publish',{id,snapshot});
   saved.set(id,snapshot);
  }finally{jobs.delete(id);}
  notify(id,'ready');
 }
 // Playlists and panels can advertise their own XMLTV address.
 async function addGuides(id){
  const {config:c,guides=[]}=source(id);
  let added=0;
  for(const [i,url] of guides.entries()){
   if([...saved.values()].some(s=>s.config.kind==='xmltv'&&s.config.url===url))continue;
   let name=(id+' guide'+(i?' '+(i+1):'')).slice(-120);
   while(saved.has(name))name=(name+'+').slice(-120);
   added+=await run({id:name,kind:'xmltv',url,auto:true,headers:c.headers||{}});
  }
  return added;
 }
 async function unassign(id,entryId){
  const snapshot=source(id);
  await commit(id,{...snapshot,mappings:(snapshot.mappings||[]).filter(m=>m.entryId!==entryId)});
 }
 async function searchGuides(query,{signal,limit=250}={}){
  const rows=[];
  for(const [id,s] of saved){
   if(s.config.kind!=='xmltv')continue;
   const names=new Map(s.channels.map(c=>[c.id,c.name]));
   for(const p of await programs(id,{query,signal}))rows.push({...p,guide:id,name:names.get(p.channel)});
  }
  return rows.sort((a,b)=>a.start-b.start).slice(0,limit);
 }
 async function assign(playlist,entryId,guide,channel){
  if(jobs.has(playlist))throw Error('Busy');
  const catalog=source(playlist);
  if(!catalog.items.some(x=>x.id===entryId)||!source(guide).channels?.some(c=>c.id===channel))throw Error('Unknown mapping');
  const mappings=(catalog.mappings||[]).filter(m=>m.entryId!==entryId);
  mappings.push({entryId,guide,channel});
  const snapshot={...catalog,mappings};
  jobs.set(playlist,{committing:true,signature:identity(catalog.config)});
  try{
   await storage('publish',{id:playlist,snapshot});
   saved.set(playlist,snapshot);
  }finally{jobs.delete(playlist);}
 }
 function mapping(playlist,entry){
  const override=source(playlist).mappings?.find(m=>m.entryId===entry.id);
  if(override&&saved.get(override.guide)?.channels?.some(c=>c.id===override.channel))return override;
  for(const [guide,s] of saved){
   if(!s.channels)continue;
   const channel=mapChannel(guide,entry);
   if(channel)return {guide,channel};
  }
 }
 async function guideFor(playlist,entryId,options={}){
  const catalog=source(playlist);
  const entry=catalog.items.find(e=>e.id===entryId);
  if(!entry)throw Error('Unknown entry');
  const match=mapping(playlist,entry);
  if(!match)return [];
  return programs(match.guide,{...options,channels:[match.channel],shift:(catalog.config.shift??0)+(entry.shift??0)});
 }
 function mapChannel(id,entry,mapping){
  const {channels}=source(id);
  if(mapping)return channels.find(c=>c.id===mapping)?.id;
  return channels.find(c=>c.id===entry.epg)?.id??channels.find(c=>key(c.name)===key(entry.title))?.id;
 }
 async function programs(id,{channels,start=-Infinity,stop=Infinity,shift=0,query='',signal}={}){
  const guide=source(id);
  if(guide.config.kind!=='xmltv'||!Number.isFinite(shift)||stop<=start)throw Error('Invalid guide query');
  const wanted=channels&&new Set(channels.map(v=>v.trim()));
  const offset=((guide.config.shift??0)+shift)*hour,needle=key(query);
  const rows=[];
  for(let i=0;i<guide.items.length;i++){
   if(signal&&i%500===0){await new Promise(r=>setTimeout(r,0));signal.throwIfAborted();}
   const p=guide.items[i];
   if(wanted&&!wanted.has(p.channel)||p.stop+offset<=start||p.start+offset>=stop)continue;
   if(needle&&!key(p.title+' '+p.description).includes(needle))continue;
   rows.push({...p,start:p.start+offset,stop:p.stop+offset});
  }
  return rows;
 }
 async function current(id,channels,now=Date.now(),shift=0){
  const rows=await programs(id,{channels,start:now,stop:now+1,shift});
  return Object.fromEntries(rows.map(p=>[p.channel,p]));
 }
 const archived=(entry,program,now)=>entry.days>0&&program.start<now&&now-program.start<=entry.days*24*hour;
 function catchup(entry,program,now=Date.now()){
  if(!archived(entry,program,now)||!entry.template)return null;
  const vars={utc:Math.floor(program.start/1000),duration:Math.floor((program.stop-program.start)/1000),now:Math.floor(now/1000)};
  return address(entry.template.replace(/\{(utc|duration|now)\}/g,(_,k)=>vars[k]),entry.url);
 }
 // Panels support different archive routes. Return the first that answers.
 async function archive(entry,program,{file=false,now=Date.now()}={}){
  if(!archived(entry,program,now))throw Error('Outside the archive');
  const c=await configuration(entry),headers={...c.headers,...entry.headers};
  const url=catchup(entry,program,now);
  if(url)return {url,headers};
  if(c.kind!=='xtream')throw Error('No catch-up URL');
  const zone=saved.get(entry.source)?.timezone||(await xt(c,{})).server_info?.timezone;
  const start=wall(program.start,zone),minutes=Math.max(1,Math.round((program.stop-program.start)/60000));
  const base=root(c),path=base+'/timeshift/'+[c.username,c.password,minutes].map(encodeURIComponent).join('/')+'/'+start+'/'+encodeURIComponent(entry.providerId);
  const legacy=endpoint(base+'/streaming/timeshift.php',{username:c.username,password:c.password,stream:entry.providerId,start,duration:minutes});
  for(const candidate of [path+'.ts',...(file?[]:[path+'.m3u8']),legacy]){
   try{await ipc('provider','probe',{url:candidate,headers});return {url:candidate,headers};}catch{/* try the next route */}
  }
  throw Error('Archive unavailable');
 }
 return Object.seal({run,probe:(c,file)=>run(c,{probe:true,file}),cancel,remove,fresh,schedule,
  refresh:id=>run(source(id).config),list:()=>[...saved.keys()],read:id=>structuredClone(source(id)),
  subscribe:fn=>{listeners.add(fn);return ()=>listeners.delete(fn);},
  programs,current,mapChannel,catchup,archive,assign,unassign,mapping,guideFor,stream,episodes,info,find,addGuides,searchGuides,
  concealed:()=>false});
}
