const ipc=window.__TAURI_INTERNALS__;
const invoke=(action,args={},callback)=>ipc.invoke('desktop',{op:'hosted',request:{action,...args},callback});
const remote=(action,args={})=>ipc.invoke('desktop',{op:'remote',request:{action,...args}});
// Exchange sources and activity with one server.
function exchange(api,catalog,sources){
 const revisions=new Map();
 let snapshot;
 async function checked(...args){
  const r=await api(...args);
  if(!(r.status>=200&&r.status<300))throw Error([409,412].includes(r.status)?'Changes conflict. Refresh before editing.':'Hosted request failed ('+(r.status||'offline')+')');
  return r;
 }
 async function push(id,update=false){
  const c=sources.read(id).config;
  const item={id,title:id,kind:c.kind};
  if(c.kind==='xtream')Object.assign(item,{serverUrl:c.url,username:c.username,password:c.password});
  else if(c.kind==='stalker')Object.assign(item,{portalUrl:c.url,macAddress:c.mac});
  else if(c.kind==='m3u'&&c.url)Object.assign(item,{kind:'m3u-url',url:c.url});
  else throw Error('Choose a URL playlist');
  if(update&&!revisions.has(id))throw Error('Refresh and select a shared source');
  const result=await checked('/sources/'+encodeURIComponent(id),item,update?'PATCH':'PUT',update?{'if-match':revisions.get(id)}:{'if-none-match':'*'});
  if(result.body?.id!==id)throw Error('A matching source already exists under another name');
  revisions.set(id,result.etag);return result;
 }
 async function pull(id,update=false){
  const {body:s}=await checked('/sources/'+encodeURIComponent(id));
  const c={id,kind:s.kind,url:s.url};
  if(s.kind==='xtream')Object.assign(c,{url:s.serverUrl,username:s.username,password:s.password});
  if(s.kind==='stalker')Object.assign(c,{url:s.portalUrl,mac:s.macAddress});
  if(s.kind.startsWith('m3u-'))c.kind='m3u';
  if(sources.list().includes(id)){
   if(!update)throw Error('Name already in use');
   const previous=sources.read(id).config;
   if(c.kind!==previous.kind)throw Error('Different source type');
   for(const key of ['auto','hours','shift'])if(previous[key]!==undefined)c[key]=previous[key];
  }
  await sources.run(c,s.kind==='m3u-text'?{file:new File([s.rawM3u],'server.m3u')}:{});
  await catalog.reload();
 }
 async function sync(id,upload){
  if(!snapshot)throw Error('Refresh first');
  const map=new Map(catalog.browse({}).filter(r=>r.source===id&&r.origin==='xtream').map(x=>[x.id,x.key]));
  if(!map.size)throw Error('Choose a local Xtream source');
  for(const [ns,rail] of [['xtream-favorites','Favorites'],['xtream-recent-items','History']]){
   const tag=snapshot.tags[ns][id];
   if(upload){
    const value=catalog.browse({rail}).filter(x=>map.has(x.id)&&x.source===id).map((x,i)=>rail==='Favorites'?x.id:{id:x.id,timestamp:Date.now()-i});
    const r=await checked('/user-state/'+ns+'/'+encodeURIComponent(id),{value},'PUT',tag?{'if-match':tag}:{'if-none-match':'*'});
    snapshot.tags[ns][id]=r.body.tag;snapshot.entries[ns][id]=value;
   }else{
    const value=snapshot.entries[ns][id];
    if(Array.isArray(value))await catalog.mergeHosted(rail,value.map(x=>map.get(x?.id??x)).filter(Boolean));
   }
  }
 }
 async function refresh(){
  const entries=(await checked('/sources')).body.entries;
  revisions.clear();for(const e of entries)revisions.set(e.source.id,e.revision);
  snapshot=(await checked('/user-state')).body;
  return [...new Set([...sources.list(),...entries.map(e=>e.source.id)])];
 }
 const actions=[['Share source and credentials',push],['Import new source',pull],['Replace server source',id=>push(id,true)],['Refresh local source from server',id=>pull(id,true)],['Publish Xtream favorites and history',id=>sync(id,true)],['Merge from server',id=>sync(id,false)]];
 return {checked,push,pull,sync,refresh,actions,clear:()=>{revisions.clear();snapshot=undefined;}};
}
export function mountHosted(catalog,sources,players){
 let info,channel,pending=Promise.resolve(),last='';
 const panel=document.createElement('details');
 panel.innerHTML='<summary>Hosted server</summary><label>Address <input value="127.0.0.1" list="host-ips"></label><datalist id="host-ips"></datalist> <label>Port <input type="number" value="4334" min="443" max="65535"></label> <select aria-label="Listener"><option>HTTP</option><option>HTTPS</option><option>Cloudflare Access</option></select><div hidden><input placeholder="HTTPS hostname"><input placeholder="Access team"><input placeholder="Access audience"><p>HTTPS uses Hosted/certificate.pem and key.pem in this profile. Cloudflare Access uses loopback port 4335. Use the optional connector or an existing tunnel.</p></div><p></p><output role="status">Stopped</output><section hidden></section>';
 document.querySelector('#craft-library section').prepend(panel);
 const [address,port,domain,team,audience]=panel.querySelectorAll('input'),mode=panel.querySelector('select'),out=panel.querySelector('output'),tools=panel.querySelector('section');
 mode.onchange=()=>{mode.nextSibling.hidden=!mode.selectedIndex;team.hidden=audience.hidden=mode.selectedIndex!==2;};
 function button(parent,text,fn){
  const b=document.createElement('button');b.textContent=text;b.type='button';
  b.onclick=async()=>{b.disabled=true;try{await fn();}catch(e){(parent.closest('details')?.querySelector('output[role=status]')||out).textContent=String(e);}finally{b.disabled=false;}};
  parent.append(b);
 }
 const api=(path,body,method=body===undefined?'GET':'POST',headers={})=>invoke('api',{path,method,body,headers});
 const local=exchange(api,catalog,sources),{checked}=local;
 const live=()=>catalog.browse({rail:'Live TV'});
 async function publish(){
  if(!info)return;
  const current=catalog.selected(),playing=players.embedded.screen.closest('dialog').open;
  const active=current?.type==='live'&&playing;
  const status={portal:current?.origin||'unknown',isLiveView:!!active,supportsVolume:playing};
  if(active){status.channelName=current.title;status.channelNumber=live().findIndex(x=>x.key===current.key)+1;}
  if(playing){
   const s=await players.embedded.call('status').catch(()=>null);
   if(s)Object.assign(status,{volume:s.volume,muted:s.muted});
  }
  const text=JSON.stringify(status);if(last===text)return;
  await invoke('status',{status});last=text;
 }
 async function remote(command){
  const p=players.embedded;
  if(command.type.startsWith('volume-')){
   const s=await p.call('status');
   if(command.type==='volume-toggle-mute')await p.control('mute',s.muted?0:1);
   else await p.control('volume',Math.min(100,Math.max(0,s.volume+(command.type==='volume-up'?5:-5))));
   await p.refresh();
  }else{
   const rows=live();if(!rows.length)return;
   const i=rows.findIndex(x=>x.key===catalog.selected()?.key);
   const n=command.type==='channel-select-number'?command.number-1:(i+(command.type==='channel-up'?1:-1)+rows.length)%rows.length;
   if(rows[n])await players.play(rows[n].key);
  }
  await publish();
 }
 catalog.observe(()=>publish().catch(()=>{}));
 players.embedded.screen.closest('dialog').addEventListener('close',()=>publish().catch(()=>{}));
 function clear(){
  if(channel!==undefined)ipc.unregisterCallback(channel);
  info=channel=undefined;local.clear();last='';tools.hidden=true;tools.replaceChildren();out.textContent='Stopped';
 }
 async function start(config){
  if(info)throw Error('Already running');
  channel=ipc.transformCallback(packet=>{
   if(packet.message)pending=pending.then(()=>remote(packet.message)).catch(()=>{out.textContent='Remote command unavailable';});
  });
  try{info=await invoke('start',{config},'__CHANNEL__:'+channel);}catch(e){clear();throw e;}
  out.textContent=info.origin+'  |  Remote /remote/  |  TV /api/tv/setup';
  panel.querySelector('datalist').replaceChildren(...info.addresses.map(a=>new Option(a,a)));
  tools.hidden=false;buildTools();await publish();return info;
 }
 async function stop(){await invoke('stop');clear();}
 button(panel.querySelector('p'),'Start',()=>start({address:address.value,port:+port.value,tls:mode.selectedIndex===1,tunnel:mode.selectedIndex===2,domain:domain.value,team:team.value,audience:audience.value}));
 button(panel.querySelector('p'),'Stop',stop);
 button(panel.querySelector('p'),'Status',async()=>{const v=await invoke('info');if(!v)clear();else out.textContent='Running '+v.origin;});
 function buildTools(){
  const label=document.createElement('p');
  label.textContent=info.conversion?'FFmpeg conversion available':'Conversion unavailable. Set IPTVCRAFT_FFMPEG_DIR or provide Runtime/FFmpeg.';
  tools.append(label);
  for(const enabled of [true,false])button(tools,enabled?'Enable screen reports for 24 hours':'Disable screen reports',async()=>{
   const result=await invoke('diagnostics',{enabled});
   if(result.enabled!==enabled)throw Error('Unable to change diagnostics');
   out.textContent=enabled?'Screen reporting enabled for 24 hours':'Screen reporting disabled';
  });
  if(info.mode==='cloudflare'){
   const token=document.createElement('input');token.type='password';token.placeholder='Optional connector token';tools.append(token);
   for(const command of ['status','start','stop','forget'])button(tools,'Tunnel '+command,async()=>{
    const result=await invoke('tunnel',{command,token:command==='start'&&token.value||null});token.value='';
    out.textContent=result.state+(result.saved?' | Token saved on this Windows account':'');
   });
  }
  const description=document.createElement('p');
  description.textContent='Pair with an invite, then refresh to compare the code and approve. Shared sources include login details. Use HTTPS on untrusted networks.';
  tools.append(description);
  const code=document.createElement('output'),devices=document.createElement('div'),select=document.createElement('select');
  select.setAttribute('aria-label','Source to sync');
  const password=document.createElement('input');password.type='password';password.placeholder='Browser pairing password';
  button(tools,'TV access code',()=>{code.textContent=code.textContent?'':info.code;});tools.append(code,password);
  button(tools,'Set password',async()=>{if(!password.value)return;await checked('/device-pairing/browser-settings',{password:password.value});password.value='';out.textContent='Password set';});
  button(tools,'Clear password',async()=>{await checked('/device-pairing/browser-settings',{password:null});out.textContent='Password removed';});
  button(tools,'Invite',async()=>{const {body}=await checked('/device-pairing/invite',{});code.textContent=info.origin+(info.mode==='cloudflare'?'/connect-device.html#iptvcraft-access='+info.instanceId+'&invite=':'/pair-device#')+body.inviteId;});
  async function refresh(){
   const {body}=await checked('/devices');devices.replaceChildren();
   for(const d of [...body.pending,...body.devices]){
    const row=document.createElement('div');row.textContent=d.name+' '+(d.confirmationCode||'');devices.append(row);
    if(d.claimId)button(row,'Approve',async()=>{await checked('/device-pairing/approve',{claimId:d.claimId});await refresh();});
    else{
     const path='/devices/'+encodeURIComponent(d.id);
     button(row,'Revoke',async()=>{await checked(path,undefined,'DELETE');await refresh();});
     button(row,d.canApprove?'Remove approval rights':'Allow approval',async()=>{await checked(path+'/approval',{canApprove:!d.canApprove},'PUT');await refresh();});
    }
   }
   select.replaceChildren(...(await local.refresh()).map(id=>new Option(id,id)));
   out.textContent=info.origin+' | '+body.devices.length+' paired';
  }
  button(tools,'Refresh devices and sources',refresh);tools.append(devices,select);
  for(const [label,fn] of local.actions){
   button(tools,label,async()=>{if(!select.value)throw Error('Refresh and select a source');await fn(select.value);out.textContent='Completed';});
  }
 }
 const other=remotePanel(catalog,sources,button);
 return {start,stop,api,push:local.push,pull:local.pull,sync:local.sync,remote:other,refresh:local.refresh,tunnel:command=>invoke('tunnel',{command}),info:()=>invoke('info')};
}
function remotePanel(catalog,sources,button){
 const api=(path,body,method=body===undefined?'GET':'POST',headers={})=>remote('api',{path,method,body,headers});
 const link=exchange(api,catalog,sources);
 const panel=document.createElement('details');
 panel.innerHTML='<summary>Connect to another server</summary><p>Import and share sources with a server on another computer. Use HTTPS on untrusted networks.</p><label>Server address <input type="url" placeholder="https://"></label> <label>Access code <input type="password" autocomplete="off"></label><p></p><output role="status">Not connected</output><section hidden><select aria-label="Source on the other server"></select><div></div></section>';
 document.querySelector('#craft-library section').prepend(panel);
 const [url,code]=panel.querySelectorAll('input'),row=panel.querySelectorAll('p')[1],status=panel.querySelector('output'),tools=panel.querySelector('section'),select=panel.querySelector('select');
 let attempt=0;
 async function refresh(){select.replaceChildren(...(await link.refresh()).map(id=>new Option(id,id)));}
 async function ready(state){
  tools.hidden=!state.authorized;
  status.textContent=state.authorized?'Connected to '+state.url:'Server found. Enter an access code or pair this computer.';
  if(state.authorized)await refresh();
  return state;
 }
 async function connect(address=url.value,token=code.value){
  attempt++;code.value='';
  return ready(await remote('open',{url:address,token:token||null}));
 }
 // The other server shows the same number before its owner approves.
 async function pair(address=url.value,name='IPTVCraft desktop'){
  const turn=++attempt;
  await remote('open',{url:address,token:null});
  const claim=await link.checked('/device-pairing/start',{name});
  status.textContent='Approve code '+claim.body.confirmationCode+' on the server';
  const {claimId,claimSecret}=claim.body;
  for(let i=0;i<150&&turn===attempt;i++){
   const r=await link.checked('/device-pairing/complete',{claimId,claimSecret});
   if(r.body?.token)return ready(await remote('open',{url:address,token:r.body.token}));
   await new Promise(done=>setTimeout(done,2000));
  }
  throw Error(turn===attempt?'Pairing timed out':'Pairing cancelled');
 }
 async function leave(action){attempt++;await remote(action);link.clear();tools.hidden=true;select.replaceChildren();status.textContent='Not connected';}
 const resume=async()=>ready(await remote('resume'));
 button(row,'Connect',()=>connect());button(row,'Pair this computer',()=>pair());button(row,'Reconnect saved server',resume);
 button(row,'Disconnect',()=>leave('disconnect'));button(row,'Forget server',()=>leave('forget'));
 button(tools.querySelector('div'),'Refresh sources',refresh);
 for(const [label,fn] of link.actions)button(tools.querySelector('div'),label,async()=>{if(!select.value)throw Error('Refresh and select a source');await fn(select.value);status.textContent='Completed';});
 panel.ontoggle=async()=>{if(panel.open&&!url.value)url.value=(await remote('status')).saved||'';};
 return {...link,connect,pair,resume,leave,status:()=>remote('status')};
}
