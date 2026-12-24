const rails=['Home','Live TV','Radio','Movies','Series','Discover','Recent additions','Favorites','History','Resume','Watched','Files'];
function askPin(message,confirmPin){
 const dialog=document.createElement('dialog');
 dialog.setAttribute('aria-label',message);
 dialog.innerHTML='<form><h3></h3><input type="password" inputmode="numeric" pattern="[0-9]{4,8}" autocomplete="off" aria-label="PIN, 4 to 8 digits" required> <input type="password" inputmode="numeric" autocomplete="off" aria-label="Repeat PIN"> <button>OK</button> <button type="button">Cancel</button><p role="alert"></p></form>';
 const form=dialog.firstChild,[pin,again]=form.querySelectorAll('input');
 form.querySelector('h3').textContent=message;again.hidden=!confirmPin;
 document.body.append(dialog);
 return new Promise(resolve=>{
  let value=null;
  form.onsubmit=e=>{e.preventDefault();if(confirmPin&&pin.value!==again.value){form.querySelector('p').textContent='PINs do not match';return;}value=pin.value;dialog.close();};
  form.querySelector('[type=button]').onclick=()=>dialog.close();
  dialog.onclose=()=>{dialog.remove();resolve(value);};
  dialog.showModal();
 });
}
export function mountCatalog(api,sources,players){
 const dialog=document.createElement('dialog');
 dialog.id='craft-library';
 dialog.setAttribute('aria-label','IPTVCraft library');
 dialog.innerHTML=`<header><strong>IPTVCraft</strong><input type="search" aria-label="Search library" placeholder="Search titles and actors"><button data-action="close">Close</button></header>
 <nav></nav><section><div class="controls">
 <select aria-label="Source"></select><select aria-label="Group"></select>
 <select aria-label="Player"><option value="embedded-mpv">Embedded MPV</option><option value="mpv">MPV</option><option value="vlc">VLC</option></select>
 <label><input type="checkbox"> Autoplay</label></div>
 <div class="tools"></div><p role="status"></p><div class="cards"></div><aside></aside></section>`;
 document.body.append(dialog);
 const find=s=>dialog.querySelector(s),nav=find('nav'),status=find('p'),tools=find('.tools'),cards=find('.cards'),aside=find('aside');
 const [source,group,player]=dialog.querySelectorAll('select'),autoplay=find('[type=checkbox]'),search=find('[type=search]');
 const checked=new Set();
 const text=(tag,label)=>{const el=document.createElement(tag);el.textContent=label;return el;};
 const guard=async fn=>{try{await fn();}catch{status.textContent='Unavailable. Check the source or saved file.';}};
 function button(label,fn){
  const b=text('button',label);b.type='button';b.onclick=()=>guard(fn);return b;
 }
 function navigate(view){
  checked.clear();aside.replaceChildren();return api.navigate(view);
 }
 function actor(name){return navigate({rail:'Home',query:name,source:'',group:''});}
 function details(id){
  const x=api.get(id);
  aside.replaceChildren(text('h3',x.title),text('p',[x.source,x.groupName||x.group,x.year,x.genre,x.rating].filter(Boolean).join(' · ')));
  if(x.overview)aside.append(text('p',x.overview));
  for(const name of (x.actors||'').split(',').map(x=>x.trim()).filter(Boolean))aside.append(button(name,()=>actor(name)));
  const favorite=button(x.favorite?'Unfavorite':'Favorite',async()=>{await api.favorites([id],x.favorite?'remove':'add');details(id);});
  aside.append(favorite,button(x.progress?.watched?'Mark unwatched':'Mark watched',async()=>{
   await api.progress([{id,seconds:0,duration:x.progress?.duration||0,watched:!x.progress?.watched}]);details(id);
  }));
  if(x.type==='series'){
   aside.append(button('Episodes',async()=>{
    const episodes=await api.episodes(id);
    details(id);
    for(const e of episodes)aside.append(button('S'+e.season+' E'+e.episode+' '+e.title,()=>details(e.key)));
   }));
  }else{
   aside.append(button(x.progress?.seconds?'Resume at '+x.progress.seconds+'s':'Select',async()=>{
    const picked=x.type==='movie'?await api.choose(id):x;
    await api.select(picked.key);details(picked.key);
   }));
   aside.append(button('Play',()=>players.play(id)),button('Open externally',()=>players.play(id,null,true)));
   const live=['live','radio'].includes(x.type);
   aside.append(button(live?'Record':'Download',async()=>{
    const target=x.type==='movie'?await api.choose(id):x;
    await api.capture(target.key,live?'recording':'download');await navigate({rail:'Files'});
   }));
   if(live&&x.days)aside.append(button('Catch-up',async()=>{
    const programs=await sources.guideFor(x.source,x.id,{start:Date.now()-x.days*86400000,stop:Date.now()});
    for(const p of programs){
     const at=new Date(p.start).toLocaleString()+' · '+p.title;
     aside.append(button('Play '+at,()=>players.play(id,null,false,p)),button('Save '+at,()=>api.capture(id,'catchup',p)));
    }
    if(!programs.length)status.textContent='No guide entries in the archive window';
   }));
  }
  if(x.type==='episode'){
   const next=api.upNext(id);
   if(next)aside.append(button('Up next · '+next.title,async()=>{await api.finish(id);details(next.key);}));
  }
  if(['movie','series'].includes(x.type)&&['xtream','sqlite'].includes(x.origin))aside.append(button('Provider details',async()=>{await api.info(id);details(id);}));
  if(x.tmdb)aside.append(button('TMDB details',async()=>{
   const token=prompt('TMDB read token for this request');
   if(token){await api.metadata(id,token);details(id);}
  }));
  if(x.logo)aside.append(button('Save artwork',()=>api.capture(id,'artwork')));
  const matches=api.alternatives(id);
  if(matches.length>1){
   for(const row of matches)aside.append(button('Pin '+row.source,()=>api.pin(row.key)));
   aside.append(button('Unpin',()=>api.pin(id,false)));
  }
 }
 async function replay(job){
  const media=document.createElement(job.kind==='artwork'?'img':'video');
  media.src=api.files.media(job.key);
  aside.replaceChildren(media);
  if(media.tagName!=='VIDEO')return;
  media.controls=true;
  if(job.owner&&job.kind==='download'){
   const row=api.get(job.owner);
   await api.select(job.owner);
   const resume=()=>{
    if(!row.progress?.watched&&row.progress?.seconds<media.duration)media.currentTime=row.progress.seconds;
   };
   if(media.readyState)resume();else media.onloadedmetadata=resume;
   let last=Date.now();
   const save=()=>{
    if(media.ended||!media.currentTime||!Number.isFinite(media.duration))return;
    last=Date.now();
    return api.progress([{id:row.key,seconds:media.currentTime,duration:media.duration}]);
   };
   media.ontimeupdate=()=>{if(Date.now()-last>=5000)guard(save);};
   media.onpause=()=>guard(save);
   media.onended=()=>guard(async()=>{
    const next=await api.finish(row.key);
    if(!next)return;
    const file=api.files.list().find(j=>j.owner===next.key&&j.status==='completed'&&j.kind==='download');
    if(file)await replay(file);else details(next.key);
   });
  }
  await media.play();
 }
 function saved(job){
  const row=text('article','');
  row.append(text('strong',job.title),text('small',job.kind+' · '+job.status+' · '+job.bytes+' bytes'));
  const f=api.files,k=job.key;
  if(job.status==='saving')row.append(button(job.kind==='recording'?'Stop':'Pause',()=>f.stop(k)));
  else if(job.status!=='completed')row.append(button(job.status==='paused'?'Resume':'Retry',()=>api.retry(k)));
  else{
   if(job.kind!=='artwork')row.append(button('Open externally',async()=>{
    if(job.owner)return players.play(job.owner,k);
    const player=await players.choose();
    if(player)await players.open(player,{type:'saved',key:k});
   }));
   row.append(button('Reveal',()=>f.reveal(k)),button(job.kind==='artwork'?'View':'Replay',()=>replay(job)));
  }
  row.append(button('Remove',async()=>{aside.replaceChildren();await f.remove(k);}));
  return row;
 }
 function draw(){
  if(!dialog.open)return;
  const view=api.view(),prefs=api.preferences(),groups=api.groups();
  player.value=prefs.player;autoplay.checked=prefs.autoplay;
  search.value=view.query;
  source.replaceChildren(new Option('All sources',''),...[...new Set(groups.map(g=>g.source))].map(k=>new Option(k,k)));
  source.value=view.source;
  group.replaceChildren(new Option('All groups',''),...groups.filter(g=>!view.source||g.source===view.source).map(g=>new Option((g.hidden?'Hidden · ':'')+g.name,g.key)));
  group.value=view.group;
  nav.replaceChildren(...rails.map(name=>{
   const b=button(name,()=>navigate({rail:name,query:'',group:'',source:''}));
   b.setAttribute('aria-pressed',String(view.rail===name));return b;
  }));
  const current=api.selected();
  status.textContent=current?'Selected · '+current.title+' · '+prefs.player:'Choose a title';
  tools.replaceChildren();cards.replaceChildren();
  if(view.rail==='Files'){
   const folder=button('Choose folder',()=>pickFolder(true));
   const label=text('small','');
   api.files.folder().then(p=>{label.textContent=p||'Portable Downloads folder';}).catch(()=>{});
   tools.append(folder,button('Use portable folder',()=>pickFolder(false)),label,button('Clear completed',()=>api.files.clearCompleted()));
   for(const job of api.files.list()){
    if(job.owner){try{api.get(job.owner);}catch{continue;}}
    cards.append(saved(job));
   }
   return;
  }
  const selected=groups.find(g=>g.key===view.group);
  if(selected)tools.append(button(selected.hidden?'Show group':'Hide group',()=>{aside.replaceChildren();return api.hide(selected.key,!selected.hidden);}));
  if(selected)tools.append(button(selected.locked?'Remove lock':'Lock group',async()=>{
   aside.replaceChildren();
   if(!(await api.protection()).pin){const pin=await askPin('Create a parental PIN',true);if(!pin)return;await api.setPin(pin);await api.unlock(pin);}
   else if(!await unlock())return;
   await api.lockGroup(selected.key,!selected.locked);
   if(!selected.locked)await api.navigate({group:''});
   await api.lock();
  }));
  tools.append(button('Parental lock',parental));
  tools.append(button('Add favorites',()=>api.favorites([...checked],'add')),button('Remove favorites',()=>api.favorites([...checked],'remove')));
  if(view.rail==='Favorites')tools.append(button('Move to top',()=>api.favorites([...checked],'move',0)));
  if(view.rail==='History')tools.append(button('Clear history',()=>api.clearHistory(checked.size?[...checked]:undefined)));
  if(view.rail==='Resume')tools.append(button('Clear progress',()=>api.clearProgress(checked.size?[...checked]:undefined)));
  if(view.rail==='Discover')tools.append(button('Clear metadata',()=>{aside.replaceChildren();return api.clearCache();}));
  const rows=api.browse();
  function page(start){
   for(const x of rows.slice(start,start+100)){
    const row=text('article',''),tick=document.createElement('input');tick.type='checkbox';tick.checked=checked.has(x.key);
    tick.setAttribute('aria-label','Select '+x.title);tick.onchange=()=>tick.checked?checked.add(x.key):checked.delete(x.key);
    row.append(tick,button(x.title,async()=>{
     if(['live','radio'].includes(x.type))await api.select(x.key);
     details(x.key);
    }),text('small',[x.source,x.groupName||x.group,x.favorite?'★':'',x.progress?.watched?'Watched':''].filter(Boolean).join(' · ')));
    cards.append(row);
   }
   if(start+100<rows.length){
    const more=button('Show more',()=>{more.remove();page(start+100);});cards.append(more);
   }
  }
  page(0);
 }
 async function pickFolder(custom){
  try{await api.files.folder(custom);}catch(e){if(e!=='cancelled')throw e;}
  draw();
 }
 async function unlock(){
  if((await api.protection()).unlocked)return true;
  const pin=await askPin('Enter the parental PIN');
  if(!pin)return false;
  try{await api.unlock(pin);return true;}catch(e){status.textContent=e==='retry'?'Wait a second and try again':'Wrong PIN';return false;}
 }
 async function parental(){
  aside.replaceChildren(text('h3','Parental lock'));
  const {pin,unlocked}=await api.protection();
  const refresh=fn=>async()=>{await fn();await parental();};
  if(!pin)return aside.append(button('Create PIN',refresh(async()=>{const value=await askPin('Create a parental PIN',true);if(value)await api.setPin(value);})));
  aside.append(unlocked?button('Lock now',refresh(()=>api.lock())):button('Unlock for five minutes',refresh(unlock)),
   button('Change PIN',refresh(async()=>{if(!await unlock())return;const value=await askPin('New parental PIN',true);if(value)await api.setPin(value);})),
   button('Remove PIN and all locks',refresh(async()=>{if(await unlock()&&confirm('Remove the PIN and show every locked group?'))await api.setPin(null);})));
 }
 const open=async()=>{await api.reload();if(!dialog.open)dialog.showModal();draw();};
 find('[data-action=close]').onclick=()=>dialog.close();
 dialog.onclose=()=>{aside.replaceChildren();checked.clear();};
 source.onchange=()=>navigate({source:source.value,group:''});
 group.onchange=()=>navigate({group:group.value});
 player.onchange=()=>api.configure({player:player.value});
 autoplay.onchange=()=>api.configure({autoplay:autoplay.checked});
 search.oninput=()=>navigate({query:search.value});
 api.observe(draw);api.files.subscribe(draw);
 document.addEventListener('keydown',e=>{
  if(e.ctrlKey&&e.shiftKey&&e.code==='KeyL'){e.preventDefault();guard(open);}
 });
 window.addEventListener('craft-lock',()=>{aside.replaceChildren();api.reload();});
}
