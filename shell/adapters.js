const clean=value=>String(value??'').trim();
function requireValue(value){
 if(!value)throw Error('Malformed provider data');
 return value;
}
function number(value){
 const n=Number(value||0);
 if(!Number.isFinite(n))throw Error('Invalid offset');
 return n;
}
export function address(value,base){
 const url=new URL(value,base);
 requireValue(['http:','https:'].includes(url.protocol)&&!url.username&&!url.password);
 url.hash='';
 return url.href;
}
function attributes(line){
 const fields=Object.create(null);
 for(const match of line.matchAll(/([\w-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s,]+))/g)){
  fields[match[1].toLowerCase()]=match[2]??match[3]??match[4];
 }
 return fields;
}
const pause=()=>new Promise(resolve=>setTimeout(resolve,0));
export async function m3u(text,base,signal){
 const lines=text.trim().split(/\r?\n/);
 requireValue(/^#EXTM3U(?:\s|$)/i.test(lines[0]));
 const header=attributes(lines[0]),seen=new Set(),items=[];
 let entry;
 for(let i=1;i<lines.length;i++){
  if(i%1000===0){await pause();signal.throwIfAborted();}
  const line=lines[i].trim();
  if(!line)continue;
  if(line.startsWith('#EXTINF:')){
   requireValue(!entry);
   const parts=requireValue(line.match(/^#EXTINF:((?:"[^"]*"|[^",])*),(.*)$/));
   const a=attributes(parts[1]);
   entry={title:requireValue(clean(parts[2]||a['tvg-name'])),group:a['group-title']||'',logo:a['tvg-logo']||'',radio:/^(true|1|yes)$/i.test(a.radio),
    epg:a['tvg-id']||'',shift:number(a['tvg-shift']??header['tvg-shift']),
    catchup:a.catchup||header.catchup||'',days:number(a['catchup-days']??header['catchup-days']),
    template:a['catchup-source']||header['catchup-source']||'',headers:{}};
  }else if(line.startsWith('#EXTGRP:')&&entry)entry.group=line.slice(8);
  else if(line.startsWith('#EXTVLCOPT:')&&entry){
   const option=line.match(/^#EXTVLCOPT:http-(user-agent|referrer)=(.+)$/i);
   if(option)entry.headers[option[1].toLowerCase()==='user-agent'?'User-Agent':'Referer']=option[2];
  }else if(!line.startsWith('#')){
   requireValue(entry);
   const url=address(line,base);
   if(!seen.has(url)){seen.add(url);items.push({...entry,id:url,url,type:'live'});}
   entry=null;
  }
 }
 requireValue(items.length&&!entry);
 return {items,guides:(header['url-tvg']||header['x-tvg-url']||'').split(',').map(clean).filter(Boolean).map(v=>address(v,base))};
}
export function endpoint(base,params){
 const u=new URL(address(base));
 for(const [k,v] of Object.entries(params))u.searchParams.set(k,v);
 return u.href;
}
export async function xtream(c,get,probe,signal){
 const root=address(c.url).replace(/\/$/,'').replace(/\/player_api\.php$/,'');
 requireValue(c.username&&c.password);
 const auth={username:c.username,password:c.password};
 const api=async params=>JSON.parse(await get(endpoint(root+'/player_api.php',{...auth,...params})));
 const info=await api({});
 requireValue(Number(info.user_info?.auth)===1&&(!info.user_info.status||info.user_info.status==='Active'));
 const items=[],seen=new Set();
 if(!probe)for(const [type,action,list] of [['live','get_live_streams','get_live_categories'],['movie','get_vod_streams','get_vod_categories'],['series','get_series','get_series_categories']]){
  const rows=await api({action});
  const names=new Map();
  // Category names are optional. Titles still load without them.
  if(rows.length)try{for(const g of await api({action:list}))names.set(clean(g.category_id),clean(g.category_name));}catch(e){signal?.throwIfAborted();}
  requireValue(Array.isArray(rows));
  for(const row of rows){
   const key=requireValue(clean(row.stream_id??row.series_id));
   const id=type+':'+key;
   if(seen.has(id))continue;
   seen.add(id);
   items.push({id,type,title:clean(row.name)||type+' '+key,group:clean(row.category_id),groupName:names.get(clean(row.category_id))||'',logo:clean(row.stream_icon||row.cover),
    epg:clean(row.epg_channel_id),days:Number(row.tv_archive)?number(row.tv_archive_duration):0,
    extension:clean(row.container_extension),providerId:key,tmdb:clean(row.tmdb_id),year:clean(row.year),added:clean(row.added),rating:clean(row.rating),actors:clean(row.cast),overview:clean(row.plot)});
  }
 }
 requireValue(probe||items.length);
 return {items,timezone:clean(info.server_info?.timezone),guides:[endpoint(root+'/xmltv.php',auth)]};
}
const enabled=v=>!['','0','false','null','undefined'].includes(clean(v).toLowerCase());
export async function portal(c,get){
 requireValue(/^([a-f\d]{2}:){5}[a-f\d]{2}$/i.test(c.mac));
 const base=address(c.url);
 const headers={Cookie:'mac='+encodeURIComponent(c.mac)+'; stb_lang=en; timezone=UTC','X-User-Agent':'Model: MAG250; Link: Ethernet'};
 const api=async(type,action,extra={})=>JSON.parse(await get(endpoint(base,{type,action,...extra,JsHttpRequest:'1-xml'}),headers)).js;
 const token=requireValue((await api('stb','handshake'))?.token);
 headers.Authorization='Bearer '+token;
 requireValue(await api('stb','get_profile'));
 return {api,headers,base};
}
// Portals choose their own page size. Bound the crawl and report what remains.
export async function pages(api,type,params,limit=40){
 const rows=[],seen=new Set();
 let total=Infinity;
 for(let p=1;p<=limit&&rows.length<total;p++){
  const js=await api(type,'get_ordered_list',{...params,p});
  const data=Array.isArray(js)?js:js?.data;
  requireValue(Array.isArray(data));
  const fresh=data.filter(r=>r&&!seen.has(clean(r.id)));
  for(const r of fresh){seen.add(clean(r.id));rows.push(r);}
  const count=Number(js.total_items);
  if(js.total_items!=null&&Number.isSafeInteger(count))total=count;
  if(!fresh.length)return {rows,partial:false};
 }
 return {rows,partial:rows.length<total};
}
export function title(row,kind,names=new Map()){
 const type=kind==='itv'?'live':kind==='series'||enabled(row.is_series)||Array.isArray(row.series)&&row.series.length?'series':'movie';
 const id=requireValue(clean(row.id)),group=clean(kind==='itv'?row.tv_genre_id:row.category_id);
 return {id:kind==='itv'?id:kind+':'+id,providerId:id,portal:kind,type,title:requireValue(clean(row.name||row.o_name)),
  group:kind==='itv'?group:kind+':'+group,groupName:names.get(group)||'',command:clean(row.cmd),numbers:Array.isArray(row.series)?row.series:[],
  // Only an explicit negative from the portal allows skipping create_link.
  direct:(row.use_http_tmp_link!=null||row.use_load_balancing!=null)&&!enabled(row.use_http_tmp_link)&&!enabled(row.use_load_balancing),
  epg:clean(row.xmltv_id),logo:clean(row.logo||row.screenshot_uri),days:number(row.tv_archive_duration),
  year:clean(row.year).slice(0,4),actors:clean(row.actors),overview:clean(row.description),rating:clean(row.rating_imdb),added:clean(row.added)};
}
export async function stalker(c,get,probe,signal){
 const {api}=await portal(c,get);
 if(probe)return {items:[]};
 const names=async(type,action)=>{
  try{return new Map((await api(type,action)).map(g=>[clean(g.id),clean(g.title)]));}
  catch(e){signal?.throwIfAborted();return new Map();}
 };
 const rows=(await api('itv','get_all_channels'))?.data;
 requireValue(Array.isArray(rows)&&rows.length);
 const items=[],seen=new Set();
 const add=(list,kind,groups)=>{for(const row of list){
  const item=title(row,kind,groups);
  if(kind==='itv')requireValue(item.command);
  if(!seen.has(item.id)){seen.add(item.id);items.push(item);}
 }};
 add(rows,'itv',await names('itv','get_genres'));
 let partial=false;
 for(const kind of ['vod','series']){
  // Many portals provide live channels only.
  try{
   const found=await pages(api,kind,{category:'*'});
   add(found.rows,kind,found.rows.length?await names(kind,'get_categories'):undefined);
   partial||=found.partial;
  }catch(e){signal?.throwIfAborted();}
 }
 return {items,partial};
}
export function playable(base,original,value){
 const strip=v=>{const m=clean(v).match(/^\S+\s+((?:https?:\/\/|[/?]).*)$/i);return m?m[1].trim():clean(v);};
 const url=requireValue(strip(value));
 if(/^https?:/i.test(url))return address(url);
 const root=new URL(base);
 const folder=root.origin+root.pathname.replace(/\/(?:server\/load\.php|[^/]*\.php)$/i,'').replace(/\/$/,'');
 if(url.startsWith('?')){const first=strip(original);return address((/^https?:/i.test(first)?first:folder+first)+url);}
 requireValue(url.startsWith('/'));
 return address(folder+url);
}
function stamp(value){
 const m=requireValue(clean(value).match(/^(\d{4})(\d\d)(\d\d)(\d\d)(\d\d)(\d\d)?(?:\s*(Z|([+-])(\d\d):?(\d\d)))?$/));
 const [,y,month,d,h,min,s='00',,sign,oh='00',om='00']=m;
 const wall=Date.UTC(+y,month-1,+d,+h,+min,+s);
 requireValue(new Date(wall).toISOString().slice(0,19)===y+'-'+month+'-'+d+'T'+h+':'+min+':'+s&&+oh<=14&&+om<60);
 return wall-(sign==='-'?-1:1)*(+oh*60+Number(om))*60000;
}
export async function xmltv(text,signal){
 requireValue(!/<!DOCTYPE|<!ENTITY/i.test(text));
 const doc=new DOMParser().parseFromString(text,'application/xml');
 requireValue(doc.documentElement.localName==='tv'&&!doc.querySelector('parsererror'));
 const channels=new Map(),items=[],seen=new Set();
 let i=0;
 for(const el of doc.documentElement.children){
  if(++i%500===0){await pause();signal.throwIfAborted();}
  const attr=k=>clean(el.getAttribute(k)),field=k=>clean(el.querySelector(k)?.textContent);
  if(el.localName==='channel'){
   const id=requireValue(attr('id'));
   channels.set(id,{id,name:field('display-name')||id,logo:el.querySelector('icon')?.getAttribute('src')||''});
  }else if(el.localName==='programme'){
   const channel=requireValue(attr('channel')),start=stamp(attr('start')),stop=stamp(attr('stop')),title=requireValue(field('title'));
   requireValue(stop>start);
   const key=JSON.stringify([channel,start,stop,title]);
   if(seen.has(key))continue;
   seen.add(key);
   items.push({channel,start,stop,title,description:field('desc'),category:field('category'),episode:field('episode-num')});
  }
 }
 requireValue(items.length);
 for(const {channel} of items)if(!channels.has(channel))channels.set(channel,{id:channel,name:channel});
 items.sort((a,b)=>a.start-b.start||a.stop-b.stop||a.title.localeCompare(b.title));
 return {channels:[...channels.values()],items};
}
