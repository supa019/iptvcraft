export function desktop(request){
 const call=(kind,data)=>request('shell',{action:{kind,...data}});
 const events=new EventTarget(),on=name=>fn=>{
  const cb=e=>fn(e.detail);
  events.addEventListener(name,cb);
  return ()=>events.removeEventListener(name,cb);
 };
 const emit=(name,detail)=>events.dispatchEvent(new CustomEvent(name,{detail}));
 let zoom=Math.max(-4,Math.min(6,Number(localStorage.getItem("iptvcraft.zoom"))||0)),dirty=false,angularGuard=false,sequence=0,settings;
 const locks=new Set();
 function awake(id,enabled){
  const before=locks.size;
  if(enabled)locks.add(id);else locks.delete(id);
  return !!before!==!!locks.size?call('awake',{enabled:!!locks.size}):Promise.resolve();
 }
 const guard=()=>call('guard',{enabled:dirty||angularGuard});
 const paths=new WeakMap();
 const api={
  bindSettings:fn=>{settings=fn},playback:awake,
  platform:'win32',showApplicationMenu:()=>call('menu'),minimizeWindow:()=>call('minimize'),
  toggleMaximizeWindow:async()=>{await call('maximize');return request('state')},toggleFullScreenWindow:()=>call('fullscreen'),
  closeWindow:()=>call('close'),dragWindow:()=>call('drag'),async adjustZoomLevel(action){
   const next=action==='reset'?0:Math.max(-4,Math.min(6,zoom+(action==='in'?.5:-.5)));
   await call('zoom',{factor:1.2**next});zoom=next;localStorage.setItem('iptvcraft.zoom',String(next));return next;
  },
  setWindowCloseGuard:enabled=>{angularGuard=enabled;return guard()},confirmWindowClose:()=>{angularGuard=false;return call('confirm')},
  cancelWindowClose:()=>call('cancel'),setPlaybackKeepAwake:enabled=>awake('angular',enabled),
  onWindowBackRequested:on('back'),onWindowCloseRequested:on('close'),onAppMenuAction:on('menu'),
  onPlaylistOpenRequest:on('playlist'),announcePlaylistOpenListener:async()=>{
   const file=await call('playlist');if(file)emit('playlist',file);
  },acknowledgePlaylistOpenRequest:async id=>id>0&&call('ack',{id}),
  getPathForFile:file=>paths.get(file)||'',saveFileDialog:()=>call('save'),writeFile:(_name,text)=>call('write',{text})
 };
 const d=document.createElement('dialog');
 d.id='craft-settings';
 d.innerHTML='<h2>IPTVCraft</h2><form><label><span></span> <select name="theme"><option>dark</option><option>light</option></select></label><p><select aria-label="Language" name="locale"><option value="en">English</option><option value="fr">Français</option></select></p><label><input type="checkbox" name="tray"><span></span></label><p></p><button></button> <button type="button"></button></form>';
 document.body.append(d);
 const f=d.querySelector('form'),[save,discard]=d.querySelectorAll('button'),key='iptvcraft.desktop.v1';
 let prefs={theme:'dark',locale:'en',tray:false};
 try{Object.assign(prefs,JSON.parse(localStorage.getItem(key)))}catch{}
 function apply(){
  const {locale,theme,tray}=prefs;
  if(!document.documentElement.lang)document.documentElement.lang=locale;
  document.documentElement.style.colorScheme=theme;
  for(const el of document.querySelectorAll('dialog[id^="craft-"]')){
   el.style.background=theme==='light'?'white':'#182433';
   el.style.color=theme==='light'?'#112233':'white';
  }
  const fr=locale==='fr';
  d.querySelector('span').textContent=fr?'Thème':'Theme';
  d.querySelectorAll('span')[1].textContent=fr?'Réduire à la fermeture':'Close to tray';
  d.querySelector('p:last-of-type').textContent=fr?'Mises à jour hors ligne uniquement':'Offline updates only';
  save.textContent=fr?'Enregistrer':'Save';discard.textContent=fr?'Annuler':'Discard';
  return call('tray',{enabled:tray});
 }
 function open(){
  if(d.open)return;
  if(settings)settings().then(({language,theme})=>{
   if(dirty||!d.open)return;
   if(['fr','en'].includes(language))f.locale.value=prefs.locale=language;
   if(['LIGHT_THEME','DARK_THEME'].includes(theme))f.theme.value=prefs.theme=theme==='LIGHT_THEME'?'light':'dark';
  });
  f.theme.value=prefs.theme;f.locale.value=prefs.locale;f.tray.checked=prefs.tray;d.showModal();
 }
 f.onchange=()=>{dirty=true;guard()};
 function reset(){dirty=false;d.close();return guard()}
 discard.onclick=reset;
 d.oncancel=e=>{e.preventDefault();reset()};
 f.onsubmit=async e=>{
  e.preventDefault();
  const next={theme:f.theme.value,locale:f.locale.value,tray:f.tray.checked};
  const patch={};
  if(next.locale!==prefs.locale)patch.language=next.locale;
  if(next.theme!==prefs.theme)patch.theme=next.theme.toUpperCase()+'_THEME';
  if(settings&&Object.keys(patch).length)await settings(patch);
  localStorage.setItem(key,JSON.stringify(next));prefs=next;apply();reset();
 };
 window.craftMenu=id=>{
  if(id==='close'){
   if(!dirty)return emit('close',++sequence);
   if(!confirm(prefs.locale==='fr'?'Abandonner les modifications ?':'Discard unsaved changes?'))return api.cancelWindowClose();
   dirty=false;d.close();if(angularGuard)return emit('close',++sequence);return api.confirmWindowClose();
  }
  emit('menu',id);
  if(['in','out','reset'].includes(id))api.adjustZoomLevel(id);
  if(id==='open')call('pick').then(()=>window.craftPlaylist()).catch(console.warn);
  if(id==='settings')open();
  if(id==='fullscreen')api.toggleFullScreenWindow();
  if(id==='back'){emit('back');if(!window.electron)history.back()}
  if(id==='library'||id==='sources')document.dispatchEvent(new KeyboardEvent('keydown',{ctrlKey:true,shiftKey:true,code:id==='library'?'KeyL':'KeyG'}));
 };
 window.addEventListener('keydown',e=>{
  const action=e.key==='F11'?api.toggleFullScreenWindow:e.key==='F10'?api.showApplicationMenu:
   e.altKey&&e.key==='ArrowLeft'?()=>window.craftMenu('back'):
   e.ctrlKey&&e.code==='Comma'?open:e.ctrlKey&&['Equal','Minus','Digit0'].includes(e.code)?()=>api.adjustZoomLevel({Equal:'in',Minus:'out',Digit0:'reset'}[e.code]):null;
  if(action){e.preventDefault();action()}
 });
 const formOpen=async({id,name,text,path})=>{
  const f=document.querySelector('dialog[aria-label="Playlists and guide"] #edit');
  const dt=new DataTransfer();dt.items.add(new File([text],name));
  if(f.closest('dialog').open&&!confirm('Replace the current playlist draft?'))return api.acknowledgePlaylistOpenRequest(id);
  f.reset();f.elements.namedItem('file').files=dt.files;
  paths.set(f.elements.namedItem('file').files[0],path);
  f.elements.namedItem('id').value=name.slice(0,120);
  f.closest('dialog').showModal();
  await api.acknowledgePlaylistOpenRequest(id);
 };
 return {api,start:async players=>{
  if(zoom)await call('zoom',{factor:1.2**zoom});
  await apply();
  if(!players)return;
  api.onPlaylistOpenRequest(formOpen);window.craftPlaylist=api.announcePlaylistOpenListener;
  players.subscribe(rows=>awake('external',rows.some(row=>row.playing&&!row.paused)));
  await api.announcePlaylistOpenListener()}};
}
