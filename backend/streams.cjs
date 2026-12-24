'use strict';
// Everything that uses a stream of a source: the players, recordings and downloads of this computer and each connected
// device. Three features read this list: the connection guard, "Continue on another device" and the source health report.
// Nothing runs while nobody asks. Addresses, user names and passwords stay in this process.
const {createHash,randomUUID}=require('node:crypto'),path=require('node:path');
const wait=ms=>new Promise(r=>setTimeout(r,ms)),LEASE=35000,DAY=864e5;
const text=(v,n=200)=>typeof v==='string'?v.replace(/\p{Cc}/gu,' ').trim().slice(0,n):'';
const log=(what,e)=>{if(process.env.IPTVCRAFT_BACKEND_LOG)process.stderr.write('streams '+what+' '+(e?.cause?.code||e?.message)+'\n');};
const number=v=>Number.isFinite(v)&&v>=0?v:0;
// An Xtream address names the account. Two servers of one provider count as one.
function account(url){
 try{
  const u=new URL(url);let m=/^\/(?:(live|movie|series|timeshift)\/)?([^/]+)\/([^/]+)\/(?:.*\/)?([^/]+?)(?:\.\w+)?$/.exec(u.pathname),user,pass;
  if(!/^https?:$/.test(u.protocol))return null;
  if(u.searchParams.get('username')&&u.searchParams.get('password')){user=u.searchParams.get('username');pass=u.searchParams.get('password');}
  else if(m){user=decodeURIComponent(m[2]);pass=decodeURIComponent(m[3]);}else return null;
  return {key:keyOf(user,pass),origin:u.origin,user,pass,type:m?.[1]||'live',id:m&&/^\d+$/.test(m[4])?Number(m[4]):0};
 }catch{return null;}
}
const keyOf=(user,pass)=>createHash('sha256').update(user+'\0'+pass).digest('hex').slice(0,24);
const REASONS={ETIMEDOUT:'timeout',UND_ERR_CONNECT_TIMEOUT:'timeout',UND_ERR_HEADERS_TIMEOUT:'timeout',UND_ERR_BODY_TIMEOUT:'timeout'};
const reason=e=>['TimeoutError','AbortError'].includes(e?.name)?'timeout':REASONS[e?.cause?.code]||'network';
exports.create=({call,store,ledger,page,server,players,externals,data})=>{
 const leases=new Map(),devices=new Map(),limits=new Map(),offers=new Map(),waiting=new Map(),mail=new Map();let downloads=false;
 const known=()=>{if(!devices.size)for(const d of store()?.get('IPTVCRAFT_DEVICES',[])||[])if(Date.now()-d.seen<30*DAY)devices.set(d.id,{...d});return devices;};
 const remember=()=>store()?.set('IPTVCRAFT_DEVICES',[...devices.values()].sort((a,b)=>b.seen-a.seen).slice(0,8).map(({id,name,seen})=>({id,name,seen})));
 function meet(client){
  if(client.id==='pc')return;
  const old=known().get(client.device),name=text(client.name,40)||'Device';
  if(old?.name===name&&Date.now()-old.seen<DAY){old.now=Date.now();return;}
  devices.set(client.device,{id:client.device,name,seen:Date.now(),now:Date.now()});remember();
 }
 const label=id=>{
  if(id==='pc')return 'the PC';
  const d=known().get(id);if(!d)return 'A device';
  const same=[...devices.values()].filter(x=>x.name===d.name).sort((a,b)=>a.id<b.id?-1:1);return same.length>1?d.name+' '+(same.indexOf(d)+1):d.name;
 };
 const seen=(r,client)=>r.device!==client.device?label(r.device):client.id==='pc'?'This PC':'This device';
 // Messages for one browser tab. A tab that waits gets them at once.
 function tell(client,message){
  if(client==='pc'){page(message);return;}
  const box=mail.get(client)||[];box.push(message);mail.set(client,box.slice(-10));waiting.get(client)?.();
 }
 function drop(id){const l=leases.get(id);if(!l)return;leases.delete(id);if(l.client!=='pc')server({drop:l.client});}
 async function list(sweep){
  for(const [id,l] of leases)if(Date.now()-l.at>LEASE)sweep?drop(id):leases.delete(id);
  const rows=[...leases.values()].map(l=>({...l,device:l.device,position:l.position+(l.live||l.paused?0:(Date.now()-l.at)/1000)}));
  for(const s of players().streams())rows.push({...s,client:'pc',device:'pc',player:true});
  for(const s of externals()?.listOpenSessions()||[])rows.push({id:s.id,url:s.streamUrl,title:text(s.title),client:'pc',device:'pc',kind:'external',position:0});
  if(downloads){
   const all=await call('DOWNLOADS_GET_LIST').catch(()=>[]),busy=all.filter(d=>['downloading','queued','pending'].includes(d.status));
   if(!busy.length)downloads=false;
   for(const d of busy)if(d.status==='downloading')rows.push({id:'download:'+d.id,url:d.url,title:text(d.title),client:'pc',device:'pc',kind:'download',position:0});
  }
  return rows.map(r=>({...r,key:account(r.url)?.key}));
 }
 function learn(key,info){
  const max=Number(info?.max_connections),active=Number(info?.active_cons);
  const v={max:Number.isInteger(max)&&max>0?max:0,active:Number.isInteger(active)&&active>0?active:0,at:Date.now()};limits.set(key,v);return v;
 }
 async function info(a,ms){
  const u=new URL('/player_api.php',a.origin);u.searchParams.set('username',a.user);u.searchParams.set('password',a.pass);
  const r=await fetch(u,{signal:AbortSignal.timeout(ms),headers:{'User-Agent':a.agent||'IPTVCraft/1.0',Accept:'application/json'}});
  if(!r.ok){await r.body?.cancel();throw Object.assign(Error('http'),{status:r.status});}
  if(Number(r.headers.get('content-length'))>1e6){await r.body?.cancel();throw Error('invalid');}
  return r.json();
 }
 async function limit(a,fresh){
  const old=limits.get(a.key);if(old&&!fresh&&Date.now()-old.at<600000)return old;
  try{return learn(a.key,(await info(a,4000)).user_info);}catch(e){log('limit',e);return old||{max:0,active:0};}
 }
 // Stops one use and returns where it stood.
 async function halt(id,to){
  const row=(await list()).find(r=>r.id===id);if(!row)return null;
  const by=to===row.device?'Stopped for the other stream.':'Playback continues on '+label(to)+'.';
  if(row.kind==='download')await call('DOWNLOADS_PAUSE',Number(id.slice(9)));
  else if(row.kind==='external')await externals().closeSession(id,true);
  else if(row.player){
   page({stop:id,by});
   for(let i=0;i<20&&players().streams().some(s=>s.id===id);i++)await wait(100);
   if(players().streams().some(s=>s.id===id))players().halt(id,by);
  }else{
   tell(row.client,{stop:id,by});
   for(let i=0;i<30&&leases.has(id);i++)await wait(100);
   drop(id);
  }
  const at=left.get(id)??row.position;if(!row.live)note(row.url,at,row.device);return at;
 }
 const left=new Map();
 // Where a title was last watched, so a player that was stopped goes on there.
 const places=new Map(),titleOf=url=>{const a=account(url);return a?.id?a.key+a.type+a.id:url};
 function note(url,position,device){
  if(!number(position))return;const k=titleOf(url);places.delete(k);places.set(k,{position,device,at:Date.now()});
  if(places.size>50)places.delete(places.keys().next().value);
 }
 function placeFor(client,want){
  const p=want.since>0&&!want.live&&places.get(titleOf(want.url));
  return p&&p.device!==client.device&&p.at>=Date.now()-want.since?{at:Math.floor(p.position)}:{};
 }
 // The title plays here now, so a card that offers it is done.
 function answered(client,want){
  const o=offers.get(client.device);if(!o||!want.since||titleOf(o.url)!==titleOf(want.url))return;
  offers.delete(client.device);tell(client.id,{done:o.id});
 }
 // The provider needs a moment to notice. Without an answer, start after a short pause.
 async function free(a){
  if(!a)return;
  await wait(300);
  for(const end=Date.now()+8000;Date.now()<end;await wait(600)){const l=await limit(a,true);if(!l.max||l.active<l.max)return;}
 }
 async function ask(client,want){
  const a=account(want.url),slot=want.session||(client.id==='pc'?'pc:page':client.id);
  if(a){
   const others=async()=>(await list(true)).filter(r=>r.key===a.key&&r.id!==slot);let rows=await others();
   if(rows.length){
    const l=await limit(a);
    if(l.max){
     // A player that is just closing on the same device.
     for(let i=0;i<8&&rows.length>=l.max&&rows.every(r=>r.client===client.id&&(r.player||!r.kind));i++){await wait(200);rows=await others();}
     if(rows.length>=l.max){
      const take=rows.filter(r=>want.take?.includes(r.id));
      if(rows.length-take.length>=l.max)return {ok:false,limit:l.max,outside:Math.max(0,(await limit(a,true)).active-rows.length),
       others:rows.map(r=>({id:r.id,name:seen(r,client),title:r.title,kind:r.recording?'recording':r.kind||'watching'}))};
      for(const r of take)await halt(r.id,client.device);
      await free(a);
     }
    }
   }
  }
  if(want.session)players().allow(want.session);
  else if(!want.once)leases.set(slot,{id:slot,client:client.id,device:client.device,url:want.url,title:text(want.title),live:!!want.live,position:number(want.position),duration:0,item:want.item||null,paused:false,at:Date.now()});
  answered(client,want);return {ok:true,...placeFor(client,want)};
 }
 // One source has different ids here and on the server.
 async function place(item,url,to){
  const map=ledger(),a=account(url),metas=await call('DB_GET_APP_PLAYLIST_METAS').catch(()=>[]);
  let pc=a&&metas.find(m=>m.username&&m.serverUrl&&keyOf(m.username,m.password||'')===a.key)?._id,kind='xtream';
  if(!pc){kind='m3u';const p=String(item.playlist||'');pc=metas.some(m=>m._id===p)?p:Object.keys(map).find(k=>map[k]===p);}
  if(!pc)return null;
  const playlist=to==='pc'?pc:map[pc];if(!playlist)return null;
  if(kind==='m3u')return {kind,playlist,url};
  if(item.type==='episode'&&item.series)return {kind:'episode',playlist,id:item.id,series:item.series,season:number(item.season),episode:number(item.episode)};
  return a.id?{kind:item.type==='vod'?'vod':'live',playlist,id:item.type==='vod'?item.id:a.id}:null;
 }
 const current=o=>o&&Date.now()-o.at<DAY/2?o:null,card=o=>({offer:{id:o.id,title:o.title,position:o.position,live:o.live,from:label(o.from)}});
 const ops={
  ask,
  // Every ten seconds while something plays.
  beat(client,{id,position,duration,paused}){
   const l=leases.get(id);if(!l||l.client!==client.id)return {gone:true};
   Object.assign(l,{position:number(position),duration:number(duration),paused:!!paused,at:Date.now()});if(!l.live)note(l.url,position,l.device);return {};
  },
  release(client,{id,position,url}){
   if(url){if(client.id==='pc')note(url,position,'pc');return {};}
   const l=leases.get(id);if(!l&&client.id!=='pc'||l&&l.client!==client.id)return {};
   if(l&&!l.live)note(l.url,position,l.device);
   if(number(position)){left.set(id,number(position));setTimeout(()=>left.delete(id),20000).unref();}
   if(l)drop(id);return {};
  },
  targets(client){
   const on=id=>[...waiting.keys()].some(k=>k.startsWith(id+':'))||Date.now()-(devices.get(id)?.now||0)<30000;
   const rows=[...known().keys()].map(id=>({id,name:label(id),online:on(id)}));if(client.id!=='pc')rows.unshift({id:'pc',name:'PC',online:true});
   return rows.filter(r=>r.id!==client.device).sort((a,b)=>b.online-a.online);
  },
  async offer(client,{to,url,title,item,position,live,from}){
   const target=to==='pc'?'pc':known().has(to)?to:null;if(!target)throw Error('That device is not known any more.');
   const a=await place(item||{},url,target);
   if(!a)throw Error(target==='pc'?'This source is not on the PC.':'This source is not shared with that device. Switch on "Share this computer’s sources" in the server settings.');
   const o={id:randomUUID(),title:text(title)||'this',item:a,url,position:number(position),live:!!live,from:client.device,stream:from,at:Date.now()};offers.set(target,o);
   if(target==='pc')tell('pc',card(o));else for(const k of waiting.keys())if(k.startsWith(target+':'))tell(k,card(o));
   return {sent:true};
  },
  offered:client=>{const o=current(offers.get(client.device));return o?card(o):{};},
  async accept(client,{id,no}){
   const o=current(offers.get(client.device));if(o?.id!==id)throw Error('This is not available any more.');
   offers.delete(client.device);if(no)return {};
   const at=await halt(o.stream,client.device);if(at!==null)await free(account(o.url));
   return {item:o.item,title:o.title,position:o.live?0:Math.floor(at??left.get(o.stream)??o.position)};
  },
  uses:async client=>(await list()).map(r=>({name:seen(r,client),title:r.title,kind:r.recording?'recording':r.kind||'watching'})),
  health:()=>report(),check:(_,{id})=>check(id),notices:()=>soon(),
 };
 // The health report. Saved without address or login, so it is there before the next check.
 const saved=()=>store()?.get('IPTVCRAFT_HEALTH',{})||{};
 function save(id,v){const all=saved();store()?.set('IPTVCRAFT_HEALTH',{...all,[id]:{...all[id],...v}});}
 function counts(){
  const out={};
  try{const D=require('better-sqlite3'),db=new D(path.join(data,'databases/iptvnator.db'),{readonly:true});
   try{for(const r of db.prepare('SELECT c.playlist_id AS id,COUNT(*) AS n FROM content x JOIN categories c ON x.category_id=c.id GROUP BY c.playlist_id').all())out[r.id]=r.n;}finally{db.close();}
  }catch(e){log('health',e);}
  return out;
 }
 async function metas(){return (await call('DB_GET_APP_PLAYLIST_METAS')).filter(m=>m&&m._id);}
 const typeOf=m=>m.macAddress?'Stalker portal':m.serverUrl?'Xtream account':m.url?'M3U address':'M3U file';
 async function report(){
  const all=await metas(),old=saved(),n=counts(),rows=await list(),keep=Object.fromEntries(Object.entries(old).filter(([id])=>all.some(m=>m._id===id)));
  if(Object.keys(keep).length!==Object.keys(old).length)store()?.set('IPTVCRAFT_HEALTH',keep);
  return all.map(m=>({...keep[m._id],id:m._id,title:text(m.title)||'Untitled',type:typeOf(m),
   refreshed:stamp(m.updateDate)||stamp(m.importDate),items:n[m._id]??number(m.count),
   here:m.username?rows.filter(r=>r.key===keyOf(m.username,m.password||'')).length:0}));
 }
 const stamp=v=>{const t=typeof v==='number'?v:Date.parse(v||'');return Number.isFinite(t)&&t>0?t:0;};
 async function check(id){
  const m=(await metas()).find(m=>m._id===id);if(!m)throw Error('This source was removed.');
  const begin=performance.now(),v={at:Date.now(),max:0,active:0,expires:0};let state;
  try{
   if(m.serverUrl&&!m.macAddress){
    const a={origin:new URL(m.serverUrl).origin,user:m.username||'',pass:m.password||'',agent:m.userAgent},r=await info(a,12000),u=r?.user_info;
    if(!u||typeof u!=='object')state='invalid';
    else{
     const l=learn(keyOf(a.user,a.pass),u),end=Number(u.exp_date)*1000;Object.assign(v,{max:l.max,active:l.active,expires:end>0?end:0});
     const s=String(u.status||'').toLowerCase();
     state=u.auth===0||u.auth==='0'?'auth':s==='expired'||v.expires&&v.expires<Date.now()?'expired':s&&s!=='active'&&s!=='trial'?'disabled':'ok';
    }
   }else if(m.url||m.portalUrl){
    const r=await fetch(m.portalUrl||m.url,{signal:AbortSignal.timeout(12000),headers:{'User-Agent':m.userAgent||'IPTVCraft/1.0',...(!m.macAddress&&{Range:'bytes=0-1023'})}});
    if([401,403].includes(r.status))state='auth';else if(!r.ok)state='http',v.status=r.status;
    else if(m.macAddress)state='ok';
    else{const {value}=await r.body.getReader().read();state=/^\uFEFF?\s*#EXTM3U/.test(Buffer.from(value||[]).toString('utf8'))?'ok':'invalid';}
    await r.body?.cancel().catch(()=>{});
   }else state='file';
  }catch(e){state=e.status===401||e.status===403?'auth':e.status?'http':e instanceof SyntaxError||e.message==='invalid'?'invalid':reason(e);if(e.status)v.status=e.status;}
  v.state=state;if(state!=='file')v.ms=Math.round(performance.now()-begin);
  if(state==='ok')v.ok=v.at;else if(state!=='file'){v.failed=v.at;v.error=state;if(!v.expires)delete v.expires;}
  save(id,v);return (await report()).find(r=>r.id===id);
 }
 function soon(){return Object.entries(saved()).filter(([,v])=>v.expires&&v.expires>Date.now()&&v.expires-Date.now()<7*DAY).map(([id,v])=>({id,expires:v.expires}));}
 async function run(client,op,args={}){
  if(!Object.hasOwn(ops,op))throw Error('Unknown request');
  meet(client);return ops[op](client,args&&typeof args==='object'?args:{});
 }
 return {
  // Something runs or waits here, also a download that is about to start.
  busy:async()=>(await list(true)).length>0||downloads||waiting.size>0||[...offers.values()].some(current),
  page:(op,args)=>run({id:'pc',device:'pc'},op,args),
  // A message of the server process: a request of a paired device, or a device that waits for news.
  async device(m){
   const id=text(m.client?.id,80),client={id,device:id.split(':')[0],name:m.client?.name},done=(value,error)=>server({n:m.n,value,error});
   if(!/^[\w-]{8,40}:[\w-]{4,20}$/.test(id))return done(null,'Unknown device');
   if(m.gone){if(waiting.get(id)?.n===m.n)waiting.get(id)();return;}
   if(m.op!=='wait')return run(client,m.op,m.args).then(v=>done(v),e=>done(null,e.message));
   meet(client);waiting.get(id)?.();
   if(!m.args?.known){const o=current(offers.get(client.device));if(o)tell(id,card(o));}
   const send=()=>{clearTimeout(timer);if(waiting.get(id)===send)waiting.delete(id);const d=devices.get(client.device);if(d)d.now=Date.now();const list=mail.get(id)||[];mail.delete(id);done(list);};
   const timer=setTimeout(send,25000);timer.unref();send.n=m.n;waiting.set(id,send);
   if(mail.get(id)?.length)send();
  },
  // Answers that pass by anyway.
  passed(channel,args,value){
   if(/^DOWNLOADS_(START|RESUME|RETRY|REDOWNLOAD)/.test(channel))downloads=true;
   else if(channel==='XTREAM_REQUEST'&&value?.payload?.user_info&&args[0]?.params?.username){
    const p=args[0].params,u=value.payload.user_info;learn(keyOf(String(p.username),String(p.password||'')),u);
   }
  },
  closed(){for(const [id,l] of leases)if(l.client!=='pc')leases.delete(id);waiting.clear();mail.clear();},
 };
};
exports.account=account;
