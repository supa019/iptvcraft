import {embeddedPlayer} from './embedded.js';
const invoke=(action,args={})=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'player',request:{action,...args}});
const names={mpv:'MPV',vlc:'VLC'};

export function createPlayers(catalog,sources){
 const embedded=embeddedPlayer(catalog);
 const owners=new Map(),positions=new Map(),listeners=new Set(),last=new Map();
 let timer,reading=false;
 const available=()=>invoke('available');
 const list=()=>invoke('list');
 const control=(id,type,args={})=>invoke('control',{id,command:{type,...args}});
 const publish=rows=>{for(const listener of listeners)listener(rows);};
 async function checkpoint(s){
  const owner=owners.get(s.id);
  if(owner&&s.duration>0&&s.position>0&&s.position<=s.duration){
   try{catalog.get(owner);}catch{return;}
   await catalog.progress([{id:owner,seconds:s.position,duration:s.duration}]);
  }
 }
 async function poll(){
  if(reading)return;
  reading=true;
  try{
   const rows=await list();
   for(const row of rows){
    const old=last.get(row.id);
    if(!row.playing&&!row.paused&&old?.playing&&!old.paused){
     await checkpoint(old);
     await invoke('close',{id:row.id});
     owners.delete(row.id);positions.delete(row.id);last.delete(row.id);
     continue;
    }
    last.set(row.id,row);
    if(row.playing&&row.duration>0&&Math.abs((positions.get(row.id)||0)-row.position)>=5){
     await checkpoint(row);
     positions.set(row.id,row.position);
    }
   }
   for(const [id,s] of last){
    if(!rows.some(x=>x.id===id)){
     await checkpoint(s);last.delete(id);owners.delete(id);positions.delete(id);
    }
   }
   publish([...last.values()]);
  }finally{
   reading=false;
   if(!last.size){clearInterval(timer);timer=undefined;}
  }
 }
 async function open(player,source,{headers={},start=0,reuse=true,owner}={}){
  if(player==='embedded-mpv')return embedded.open(source,{headers,start,owner});
  if(reuse)for(const s of last.values())if(s.player===player)await checkpoint(await control(s.id,'status').catch(()=>s));
  const row=await invoke('open',{player,source,headers,start,reuse,style:embedded.captions.external(player)});
  owners.set(row.id,owner);
  positions.set(row.id,row.position);
  last.set(row.id,row);
  publish([...last.values()]);
  timer??=setInterval(()=>poll().catch(()=>{}),1200);
  return row;
 }
 async function close(id){
  const state=await control(id,'status').catch(()=>last.get(id));
  if(state)await checkpoint(state).catch(()=>{});
  await invoke('close',{id});
  owners.delete(id);positions.delete(id);last.delete(id);
  publish([...last.values()]);
 }
 async function choose(){
  const enabled=await available();
  const dialog=document.createElement('dialog');
  dialog.setAttribute('aria-label','Choose external player');
  dialog.innerHTML='<form method="dialog"><h3>Open with</h3><button value="vlc">VLC</button> <button value="mpv">MPV</button> <button value="cancel">Cancel</button></form>';
  for(const key of Object.keys(names))dialog.querySelector('[value="'+key+'"]').disabled=!enabled[key];
  if(!enabled.mpv&&!enabled.vlc)dialog.querySelector('h3').textContent='Set a player path in Players';
  document.body.append(dialog);
  const selected=new Promise(resolve=>dialog.onclose=()=>{const value=dialog.returnValue;dialog.remove();resolve(Object.hasOwn(names,value)?value:null);});
  dialog.showModal();
  return selected;
 }
 async function play(id,saved,external=false,program){
  let item=catalog.get(id);
  const preference=catalog.preferences().player;
  const player=external||preference!=='embedded-mpv'&&['movie','episode'].includes(item.type)?await choose():preference;
  if(!player)return null;
  if(!saved&&item.type==='movie')item=await catalog.choose(id);
  const media=saved?{}:program?await sources.archive(item,program):await catalog.stream(item.key);
  const source=saved?{type:'saved',key:saved}:{type:'network',url:media.url};
  const result=await open(player,source,{headers:media.headers,start:program||item.progress?.watched?0:item.progress?.seconds||0,
   reuse:catalog.preferences().reuse!==false,owner:['movie','episode'].includes(item.type)?item.key:undefined});
  await catalog.select(item.key);
  return result;
 }
 return {embedded,open,available,list,control,close,choose,play,subscribe:fn=>{listeners.add(fn);return ()=>listeners.delete(fn);},
  pick:player=>invoke('pick',{player}),reset:player=>invoke('reset',{player})};
}
export function playerPanel(players,catalog,dialog){
 const panel=document.createElement('details');
 panel.innerHTML='<summary>Players</summary><label><input type="checkbox"> Reuse player windows</label><div></div><output></output><div></div>';
 dialog.querySelector('section').prepend(panel);
 const [paths,sessions]=panel.querySelectorAll('div'),message=panel.querySelector('output'),reuse=panel.querySelector('input');
 reuse.checked=catalog.preferences().reuse!==false;
 reuse.onchange=()=>catalog.configure({reuse:reuse.checked});
 function button(text,action){
  const el=document.createElement('button');el.textContent=text;
  el.onclick=async()=>{message.textContent='';try{await action();}catch(e){message.textContent=e==='cancelled'?'':'Player error: '+String(e);}};
  return el;
 }
 async function settings(){
  const flags=await players.available();paths.replaceChildren(button('Playback - Subtitle settings',()=>players.embedded.captions.open(false)),button('Embedded MPV - Open local file',()=>players.open('embedded-mpv',{type:'local'})));
  for(const key of Object.keys(names)){
   const group=document.createElement('div');
   group.append(names[key]+(flags[key]?' available ':' missing '),
    button('Choose executable',async()=>{await players.pick(key);await settings();}),
    button('Use bundled',async()=>{await players.reset(key);await settings();}),
    button('Open local file',()=>players.open(key,{type:'local'},{reuse:reuse.checked})));
   paths.append(group);
  }
 }
 function render(rows){
  sessions.replaceChildren();
  for(const s of rows){
   const row=document.createElement('div');
   const send=(type,args)=>async()=>{await players.control(s.id,type,args);render(await players.list());};
   row.append(names[s.player]+' · '+Math.floor(s.position)+' / '+Math.floor(s.duration)+' s ',
    button(s.paused?'Resume':'Pause',send(s.paused?'resume':'pause')),
    button('−10 s',send('seek',{seconds:Math.max(0,s.position-10)})),
    button('+10 s',send('seek',{seconds:s.position+10})),
    button('Volume',()=>{const v=prompt('Volume (0–100)');if(v!==null)return send('volume',{percent:Number(v)})();}),
    button('Fullscreen',send('fullscreen')),button('Close player',()=>players.close(s.id)));
   sessions.append(row);
  }
 }
 panel.ontoggle=()=>{if(panel.open){settings();players.list().then(render);}};
 players.subscribe(rows=>{if(rows.length)panel.open=true;render(rows);});
}
