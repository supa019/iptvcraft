import {captionPanel} from './captions.js';
const send=(pane,action,args={})=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'embedded',pane,request:{action,...args}});
export function embeddedPlayer(catalog){
 const dialog=document.createElement('dialog');
 dialog.style.cssText='position:fixed;inset:0;margin:0;border:0;padding:0;width:100vw;height:100vh;max-width:none;max-height:none;background:#10151d;color:white';
 dialog.innerHTML='<div><div></div><div><output aria-live="off"></output></div></div>';
 const screen=dialog.firstChild.firstChild,bar=screen.nextSibling,out=bar.firstChild;
 dialog.firstChild.style.cssText='height:100vh;display:flex;flex-direction:column';
 screen.style.cssText='flex:1;background:black';
 bar.style.cssText='padding:8px;display:flex;gap:5px;flex-wrap:wrap;align-items:center';
 const host=document.createElement('div');document.body.append(host);host.attachShadow({mode:'open'}).append(dialog);
 const second=screen.cloneNode();second.hidden=true;
 const area=document.createElement('div');screen.before(area);area.append(screen,second);
 area.style.cssText='display:flex;flex:1;min-height:0;gap:3px;background:#73839a';
 bar.style.maxHeight='45vh';bar.style.overflow='auto';
 dialog.setAttribute('aria-label','Embedded player');
 let active=0,covered=false,split=false,origin;
 const call=(...args)=>send(active,...args);
 const shared=(action,args)=>action==='style'&&split?Promise.all([send(0,action,args),send(1,action,args)]):call(action,args);
 const captions=captionPanel(host.shadowRoot,shared,async hide=>{covered=hide;await bounds();});
 let timer,owner,state,full=false,reading=false,progress=0;
 function place(node,pane){
  if(covered||!dialog.open||node.hidden)return send(pane,'bounds',{x:0,y:0,width:0,height:0});
  const {x,y,width,height}=node.getBoundingClientRect();
  const px=n=>Math.round(n*devicePixelRatio);
  return send(pane,'bounds',{x:px(x),y:px(y),width:px(width),height:px(height)});
 }
 async function bounds(){
  const both=await Promise.all([place(screen,0),place(second,1)]);return both[active];
 }
 async function focusPane(n){
  active=n;
  for(const [i,b] of paneButtons.entries())b.setAttribute('aria-pressed',String(i===active));
  if(split)await Promise.all([0,1].map(i=>send(i,'control',{name:'mute',value:i===active?0:1})));
  state=await call('status');
  paneButtons[n].focus();await refresh();
 }
 async function add(source,headers={}){
  if(split)await remove();
  area.style.flexDirection='row';second.hidden=false;split=true;
  try{
   await bounds();await send(1,'open',{source,headers,start:0,muted:true});

   await captions.apply((...args)=>send(1,...args));
   multi.hidden=false;await bounds();await focusPane(0);
  }catch(e){await remove();throw e;}
 }
 async function remove(){
  split=false;active=0;second.hidden=true;multi.hidden=true;screen.style.order='';
  await bounds();await send(1,'stop');await control('mute',0);state=await call('status');addButton.focus();
 }
 new ResizeObserver(()=>{if(dialog.open)bounds().catch(error);}).observe(screen);
 window.addEventListener('resize',()=>{if(dialog.open)bounds().catch(error);});
 function error(e){out.textContent=String(e);}
 async function save(){
  if(active)return;
  if(owner&&state?.duration>0&&state.position>0){
   progress=state.position;
   await catalog.progress([{id:owner,seconds:Math.min(state.position,state.duration),duration:state.duration}]);
  }
 }
 async function refresh(){
  if(reading||!dialog.open)return;
  reading=true;
  try{
   const pane=active,next=await call('status');
   if(pane!==active||!dialog.open)return;
   state=next;
   window.iptvcraft.playback('embedded',!state.ended&&!state.paused||split);
   for(const select of bar.querySelectorAll('select'))if(select!==picker&&select!==bar.getRootNode().activeElement){
    const v=state[select.getAttribute('aria-label')];
    select.selectedIndex=Math.max(0,[...select.options].findIndex(o=>Math.abs(+o.value-v)<0.001));
   }
   mute.setAttribute('aria-pressed',String(state.muted));mute.textContent=state.muted?'Unmute':'Mute';
   if(bar.getRootNode().activeElement!==vol)vol.value=state.volume;
   out.textContent=(state.ended?'Stopped · ':state.paused?'Paused · ':'')+Math.floor(state.position)+' / '+Math.floor(state.duration)+' s · '+state.volume+'% · '+state.speed+'×'+(state.recording?' · REC':'');
   if(Math.abs(progress-state.position)>=5)await save();
  }finally{reading=false;}
 }
 async function stop(){
  clearInterval(timer);
  if(captions.dialog.open)await captions.close();
  if(split)await remove();
  await save().catch(error);
  dialog.close();picker.options.length=1;
  await bounds();
  await call('stop');
  await window.iptvcraft.playback('embedded',false);
  if(full){full=await call('fullscreen');}
  await call('focus');origin?.focus();
 }
 async function open(source,{headers={},start=0,owner:id}={}){
  if(dialog.open)await stop();
  origin=document.activeElement;vol.value=100;
  for(const s of bar.querySelectorAll('select'))s.selectedIndex=0;
  owner=id;progress=start;state=null;dialog.showModal();
  try{
   await bounds();
   state=await call('open',{source,headers,start});
   await captions.apply();
   timer=setInterval(()=>refresh().catch(error),700);
   await call('focus');bar.querySelector('button').focus();
   return state;
  }catch(e){await stop();throw e;}
 }
 const control=(name,value=0)=>call('control',{name,value});
 function button(label,fn){
  const el=document.createElement('button');el.textContent=label;
  el.onclick=async()=>{try{await fn();await refresh();}catch(e){error(e);}};
  bar.append(el);return el;
 }
 button('Play / pause',()=>control('pause'));
 for(const n of [-10,10])button((n>0?'+':'')+n+' s',()=>control('step',n));
 for(const n of [-1,1])button(n<0?'Prev chapter':'Next chapter',()=>control('chapter',n));
 const vol=document.createElement('input');vol.type='range';vol.setAttribute('aria-label','Volume');vol.value=100;
 vol.oninput=()=>control('volume',+vol.value).catch(error);bar.append(vol);
 for(const [name,items] of [['speed',[1,0.5,0.75,1.25,1.5,2]],['aspect',[-1,16/9,4/3,2.35]],['fit',[0,1,2]]]){
  const select=document.createElement('select');select.setAttribute('aria-label',name);
  items.forEach((v,i)=>select.add(new Option(name==='speed'?v+'×':name==='fit'?['Fit','Fill and crop','Stretch'][i]:['Auto aspect','16:9','4:3','2.35:1'][i],v)));
  select.onchange=()=>control(name,+select.value).catch(error);bar.append(select);
 }
 const cc=button('CC',()=>captions.open());
 cc.setAttribute('aria-label','CC - Subtitles and tracks');
 const mute=button('Mute',()=>control('mute',state.muted?0:1));
 const picker=document.createElement('select');picker.setAttribute('aria-label','Second stream');
 function choices(){
  picker.replaceChildren(new Option('Local file',''));
  for(const x of catalog.browse({rail:'Live TV'}))picker.add(new Option(x.title,x.key));
 }
 picker.add(new Option("Local file",""));picker.style.maxWidth='180px';
 picker.onfocus=()=>{if(picker.options.length===1)choices();};bar.append(picker);
 const addButton=button('Split',async()=>{
  if(!picker.value)return add({type:'local'});
  const media=await catalog.stream(picker.value);return add({type:'network',url:media.url},media.headers);
 });
 const multi=document.createElement('span');bar.append(multi);multi.hidden=true;
 const paneButtons=[0,1].map(n=>button('Pane '+(n+1),()=>focusPane(n)));
 multi.append(...paneButtons,button('Swap',async()=>{screen.style.order=screen.style.order?'':'1';await bounds();}),
 button('Stack / side by side',async()=>{area.style.flexDirection=area.style.flexDirection==='column'?'row':'column';await bounds();}),
 button('Single view',remove));
 button('Record / finish',()=>control('record'));
 button('Reconnect',()=>control('reconnect'));
 const fullButton=button('Fullscreen',async()=>{full=await call('fullscreen');});
 button('Stop',stop);
 dialog.oncancel=e=>{e.preventDefault();stop().catch(error);};
 dialog.onkeydown=e=>{
  e.stopPropagation();
  if(e.altKey||e.ctrlKey||e.metaKey||e.target.matches('select,input'))return;
  const key=e.key.toLowerCase();
  const fn={c:()=>cc.click(),m:()=>mute.click(),f:()=>fullButton.click(),k:()=>control('pause'),
    arrowleft:()=>control('step',-10),arrowright:()=>control('step',10),
    '1':()=>split&&focusPane(0),'2':()=>split&&focusPane(1)}[key];
  if(fn){e.preventDefault();Promise.resolve().then(fn).catch(error);}
 };
 for(const [el,key] of [[cc,'C'],[mute,'M'],[fullButton,'F'],[bar.querySelector('button'),'K'],[paneButtons[0],'1'],[paneButtons[1],'2']])el.setAttribute('aria-keyshortcuts',key);
 return {captions,add,remove,focusPane,second,open,stop,bounds,control,refresh,bar,screen,call};
}
