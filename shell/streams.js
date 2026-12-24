 // IPTVCraft: picture and sound, connection guard, "Continue on another device" and the source health report.
 // checks/player-patch.cjs puts this into craft-media.js. The list of streams in use is in shell/src/work/streams.rs.
 // The desktop page loads bridge.js, which brings window.electron later.
 const desktop=!!document.querySelector('script[src="bridge.js"]'),views=new Map();
 const svg=d=>{const s=document.createElementNS('http://www.w3.org/2000/svg','svg'),h=document.createElementNS('http://www.w3.org/2000/svg','path');s.setAttribute('viewBox','0 0 24 24');s.setAttribute('aria-hidden','true');h.setAttribute('d',d);s.append(h);return s};
 const pause=ms=>new Promise(r=>setTimeout(r,ms)),code=n=>Array.from(crypto.getRandomValues(new Uint8Array(n)),b=>b.toString(16).padStart(2,'0')).join('');
 const mine=(()=>{
  if(desktop)return {id:'pc'};
  let device;try{device=localStorage.getItem('craft.device');if(!/^[0-9a-f]{24}$/.test(device||'')){device=code(12);localStorage.setItem('craft.device',device)}}catch{device=code(12)}
  const ua=navigator.userAgent,touch=navigator.maxTouchPoints>1;
  const name=/iPhone|iPod/.test(ua)?'iPhone':/iPad/.test(ua)||/Macintosh/.test(ua)&&touch?'iPad':/Android/.test(ua)?/TV|AFT/.test(ua)?'Android TV':/Mobile/.test(ua)?'Android phone':'Android tablet':/Macintosh/.test(ua)?'Mac browser':/Windows/.test(ua)?'Windows browser':'Browser';
  return {id:device+':'+code(4),name};
 })();
 let off=false,door;
 // The desktop asks its own backend, a device asks the server it is signed in to.
 async function request(op,args={},options={}){
  if(desktop){if(!window.craftCall)throw Object.assign(Error('unavailable'),{off:true});return window.craftCall('craft:streams',op,args)}
  if(off)throw Object.assign(Error('unavailable'),{off:true});
  door??=await import('./chunk-TwB8zojg.js');
  const connection=door.l(),token=connection&&door.c('/api/craft-link')&&door.t(connection);
  if(!token)throw Object.assign(Error('Sign in to the server first.'),{off:true});
  // Past the service worker: it would stay awake for every wait, and a goodbye would end with it when the browser closes.
  const r=await fetch('/api/craft-link',{method:'POST',redirect:'error',headers:{'ngsw-bypass':'1','Content-Type':'application/json',Authorization:'Bearer '+token},body:JSON.stringify({op,args,client:mine}),...options});
  if(r.status===404)off=true;
  const v=await r.json().catch(()=>null);
  if(!r.ok)throw Object.assign(Error(v?.error||'The server does not answer.'),{off:r.status===404||r.status===401});
  return v;
 }
 const plain=e=>String(e?.message||e).replace(/^.*?remote method '[^']*': (\w*Error: )?/,'');
 // One dialog for all of this, with the look of the subtitle panel.
 let sheet=null;
 function show(title,player,onclose){
  sheet?.close();
  const box=el('dialog','craft-dialog'),head=el('header'),h=el('h2','',title),x=el('button'),body=el('section'),held=[],focus=document.activeElement;
  h.id='craft-sheet-title';box.setAttribute('aria-labelledby',h.id);x.type='button';x.setAttribute('aria-label','Close');
  x.append(svg('M19 6.4 17.6 5 12 10.6 6.4 5 5 6.4 10.6 12 5 17.6 6.4 19 12 13.4 17.6 19 19 17.6 13.4 12z'));head.append(h,x);box.append(head,body);
  // The player leaves its keys to the window.
  const cover=()=>{for(const p of players.values()){const s=p.owner.overlayVisibility;if(s?.acquireExternalModalSurface&&!held.some(x=>x.s===s))held.push({s,free:s.acquireExternalModalSurface()})}};
  const layout=()=>{
   const r=player?.root.getBoundingClientRect(),low=innerWidth<=650&&innerHeight>innerWidth,side=!low&&!!r;
   box.classList.toggle('craft-sheet',low);box.classList.toggle('craft-side',side);
   if(side)Object.assign(box.style,{right:Math.max(16,innerWidth-r.right+16)+'px',top:Math.max(16,r.top+16)+'px',maxHeight:innerHeight-Math.max(16,r.top+16)-16+'px'});else box.removeAttribute('style');
  };
  const api={box,body,cover,close(value){
   if(sheet!==api)return;sheet=null;removeEventListener('resize',layout);
   if(box.open)box.close();box.remove();for(const h of held)h.free();if(focus?.isConnected)focus.focus({preventScroll:true});onclose?.(value);
  }};
  x.onclick=()=>api.close();box.oncancel=e=>{e.preventDefault();api.close()};box.onkeydown=e=>{e.stopPropagation();if(e.key==='Escape')api.close()};
  box.onclick=e=>{e.stopPropagation();if(e.target!==box)return;const r=box.getBoundingClientRect();if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom)api.close()};
  (document.fullscreenElement||document.webkitFullscreenElement||document.body).append(box);sheet=api;
  try{cover();box.showModal();layout();addEventListener('resize',layout)}catch(e){api.close();throw e}
  return api;
 }
 const choice=(label,run)=>{const b=el('button','craft-option');b.type='button';b.append(el('span','',label));b.onclick=run;return b};
 function toast(text,actions=[],life=12000){
  const box=el('div','craft-toast');box.setAttribute('role','status');box.append(el('span','',text));
  for(const [label,run] of [...actions,['Close',()=>{}]]){const b=el('button','',label);b.type='button';b.onclick=()=>{box.remove();run()};box.append(b)}
  const host=()=>document.fullscreenElement||document.webkitFullscreenElement||document.body,move=()=>{if(box.isConnected)host().append(box);else document.removeEventListener('fullscreenchange',move)};
  host().append(box);document.addEventListener('fullscreenchange',move);
  if(life)setTimeout(()=>box.remove(),life);return box;
 }

 // Picture and sound of the PC player. Everything starts switched off.
 const tuneKey='iptvcraft.picture.v1',plainTune={delay:0,speech:false,night:false,deinterlace:'off',sharp:false};
 let tune={...plainTune,...load(tuneKey)};
 const tuned=()=>Object.keys(plainTune).some(k=>tune[k]!==plainTune[k]);
 function sendTune(){for(const p of players.values())if(p.session)native(p.session,{tune});}
 function saveTune(){try{localStorage.setItem(tuneKey,JSON.stringify(tune))}catch{}sendTune();for(const p of players.values())litTune(p)}
 function litTune(p){if(p.tuneButton)p.tuneButton.classList.toggle('craft-on',tuned())}
 function openTune(p){
  const s=show('Picture and sound',p),fill=()=>{
   s.body.replaceChildren(el('div','craft-title','Sound'));
   const delay=el('label','craft-row','Audio delay'),range=el('input'),out=el('output');Object.assign(range,{type:'range',min:-2,max:2,step:.05,value:tune.delay});
   const say=()=>{out.value=(tune.delay>0?'+':'')+tune.delay.toFixed(2)+' s'};say();range.oninput=()=>{tune.delay=Math.round(range.valueAsNumber*100)/100;say();saveTune()};delay.append(range,out);
   const toggle=(key,label,hint)=>{const row=el('label','craft-row',label),i=el('input');i.type='checkbox';i.checked=tune[key];i.dataset.tune=key;i.onchange=()=>{tune[key]=i.checked;saveTune()};row.append(i);return [row,el('small','',hint)]};
   const seg=el('div','craft-seg');seg.setAttribute('role','radiogroup');seg.setAttribute('aria-label','Deinterlacing');
   for(const [v,label] of [['off','Off'],['auto','Automatic'],['yes','On']]){const b=el('button','',label);b.type='button';b.dataset.tune='deinterlace-'+v;b.setAttribute('role','radio');b.setAttribute('aria-checked',String(tune.deinterlace===v));b.onclick=()=>{tune.deinterlace=v;for(const o of seg.children)o.setAttribute('aria-checked',String(o===b));saveTune()};seg.append(b)}
   // Belongs to this player and not to the saved options.
   const v=p.owner,size=[];
   if(v.videoFitAvailable?.()){
    const row=el('div','craft-seg');row.setAttribute('role','radiogroup');row.setAttribute('aria-label','Picture size');
    for(const [id,label] of [['original','Fit'],['crop','Fill'],['stretch','Stretch']]){const b=el('button','',label);b.type='button';b.dataset.tune='size-'+id;b.setAttribute('role','radio');b.setAttribute('aria-checked',String(v.videoFitMode()===id));b.onclick=()=>{v.selectVideoFit(id);for(const o of row.children)o.setAttribute('aria-checked',String(o===b))};row.append(b)}
    size.push(el('div','craft-label','Picture size'),row);
   }
   const reset=choice('Reset to defaults',()=>{tune={...plainTune};saveTune();if(size.length)v.selectVideoFit('original');fill()});reset.classList.add('craft-load');reset.dataset.tune='reset';
   s.body.append(delay,el('small','','Move the sound when it does not fit the lips. + is later.'),
    ...toggle('speech','Clearer speech','Raises voices and lowers rumble.'),...toggle('night','Night mode','Quiet parts louder, loud parts softer.'),
    el('div','craft-title','Picture'),...size,el('div','craft-label','Deinterlacing'),seg,el('small','','Removes the comb lines of older TV channels.'),
    ...toggle('sharp','Sharper upscaling','For low resolution pictures. Uses more of the graphics card.'),reset,el('small','','Saved for this profile and used for every video on this PC.'));
  };fill();
 }

 // Players of this page. The player view asks before it opens a stream (checks/player-patch.cjs).
 let gesture=0;for(const n of ['pointerdown','keydown','click'])addEventListener(n,()=>{gesture=Date.now()},{capture:true,passive:true});
 const leaseId=()=>desktop?'pc:page':mine.id,stateOf=p=>[...views.values()].find(s=>s.surface.contains(p.root));
 const standing=s=>{const own=s.view.embeddedMpvPlayer?.()?.session?.();if(own)return own.positionSeconds||0;return s.surface.querySelector('video')?.currentTime||0};
 const nameOf=v=>{const m=v.resolvedMediaTitle?.();return m?.primary?[m.primary,m.secondary].filter(t=>typeof t==='string'&&t).join(' · '):v.resolvedPlayback()?.title||''};
 function details(s){
  const b=s.view.resolvedPlayback(),c=b.contentInfo,live=!!s.view.resolvedIsLive();
  return {url:b.streamUrl,title:nameOf(s.view),live,position:live?0:standing(s),
   item:{type:c?.contentType||(live?'live':''),id:c?.contentXtreamId,series:c?.seriesXtreamId,season:c?.seasonNumber,episode:c?.episodeNumber,playlist:c?.playlistId||/\/workspace\/\w+\/([^/?]+)\//.exec(location.pathname)?.[1]}};
 }
 const uses=r=>r.name.replace(/^the /,'The ')+({recording:' is recording ',download:' is downloading '}[r.kind]||' is watching ')+(r.title?'“'+r.title+'”':'something');
 const refusal=r=>{const first=r.others[0];return (first?uses(first)+'. ':'')+(r.limit===1?'This source allows one stream at a time.':'This source allows '+r.limit+' streams at a time.')};
 // Returns true, or the text to show. Only a tap or key brings the question, never an automatic reconnect.
 async function permit(want){
  let r;try{r=await request('ask',want)}catch{return true}
  if(r.ok){want.at=r.at;return true}
  if(Date.now()-gesture>10000)return refusal(r);
  return new Promise(resolve=>{
   let result=refusal(r);const s=show('Already in use',null,()=>resolve(result)),fill=()=>{
    s.body.replaceChildren(el('p','craft-say',r.limit===1?'This source allows one stream at a time.':'This source allows '+r.limit+' streams at a time.'));
    for(const o of r.others){
     const b=choice({recording:'Stop the recording and play here',download:'Pause the download and play here'}[o.kind]||'Take over here',async()=>{
      for(const x of s.body.querySelectorAll('button'))x.disabled=true;b.firstChild.textContent='Waiting for the source…';
      try{r=await request('ask',{...want,take:[o.id]})}catch(e){result=plain(e);s.close();return}
      if(r.ok){want.at=r.at;result=true;s.close()}else if(sheet===s)fill();
     });
     b.classList.add('craft-main');s.body.append(el('p','craft-say',uses(o)+'.'),b);
    }
    if(r.outside>0)s.body.append(el('small','','The provider also counts '+r.outside+(r.outside===1?' stream':' streams')+' outside IPTVCraft.'));
    s.body.append(choice('Cancel',()=>s.close()));
   };fill();
  });
 }
 function clear(s){s.card?.remove();s.card=null}
 function leave(s,position){
  clearInterval(s.timer);if(!s.lease)return;const id=s.lease;s.lease=null;
  request('release',{id,position},desktop?{}:{keepalive:true}).catch(()=>{});
 }
 // A browser keeps loading a video that left the page.
 function shut(s){
  const all=[...s.surface.querySelectorAll('video')];
  if(all.length)setTimeout(()=>{for(const v of all)if(!v.isConnected){v.pause();v.removeAttribute('src');v.replaceChildren();v.load()}},100);
 }
 // Closes the player and with it the connection, and says why.
 function hold(s,text,position){
  shut(s);s.turn++;s.heldAt??=Date.now();s.view.craftOpen.set(false);clear(s);
  // The source counts the stream until its connection is closed, so say so only then.
  const turn=s.turn;setTimeout(()=>{if(s.turn===turn)leave(s,position)},desktop?0:250);
  const card=s.card=el('div','craft-held'),b=el('button','','Play here');b.type='button';
  b.onclick=e=>{e.stopPropagation();s.resume=details(s).live?0:position;if(s.resume)s.view.craftAt.set(s.resume);clear(s);enter(s)};card.append(el('p','',text),b);s.surface.append(card);
 }
 // How long this player was stopped. The answer holds the place where another device went on meanwhile.
 const away=s=>s?.heldAt?{since:Date.now()-s.heldAt}:{};
 function enter(s){
  const v=s.view,b=v.resolvedPlayback(),url=b?.streamUrl,turn=++s.turn;clear(s);
  if(s.embedded||!url||!/^https?:/i.test(url)||new URL(url).origin===location.origin){leave(s);v.craftOpen.set(true);return}
  if(!s.lease)v.craftOpen.set(false);
  const want={...details(s),position:0,...away(s)};
  permit(want).then(r=>{
   if(turn!==s.turn||!views.has(v))return;
   if(r!==true){hold(s,r,0);return}
   s.heldAt=undefined;if(want.at){s.resume=want.at;v.craftAt.set(want.at)}
   s.lease=leaseId();v.craftOpen.set(true);clearInterval(s.timer);link();
   s.timer=setInterval(()=>{
    const video=s.surface.querySelector('video');
    request('beat',{id:s.lease,position:want.live?0:standing(s),duration:Number.isFinite(video?.duration)?video.duration:0,paused:!!video?.paused}).then(r=>{
     // The time ran out while this device slept.
     if(r.gone&&s.lease)request('ask',want).then(r=>{if(!r.ok&&s.lease)hold(s,refusal(r),standing(s))}).catch(()=>{});
    }).catch(()=>{});
   },10000);
  });
 }
 let begin=null;
 const streams=window.craftStreams={
  id:mine.id,permit:async want=>{
   const s=[...views.values()].find(s=>s.heldAt&&s.url===want.url);Object.assign(want,away(s));
   const r=await permit(want);if(r!==true)throw Error(r);
   if(s){s.heldAt=undefined;if(want.at)s.resume=want.at}
  },
  view(v,embedded,key){
   let s=views.get(v);if(!s)views.set(v,s={view:v,surface:v.fullscreenSurface,turn:0});
   // Another title or a retry. A retry keeps the place.
   const url=v.resolvedPlayback()?.streamUrl;if(s.url!==url){s.url=url;s.resume=0;s.heldAt=undefined;v.craftAt.set(null)}
   s.embedded=embedded;enter(s);
  },
  // The PC player starts here after "Play here".
  resume(url){for(const s of views.values())if(s.url===url&&s.resume)return s.resume},
  gone(v){const s=views.get(v);if(!s)return;const at=standing(s);
   if(s.embedded&&at&&!v.resolvedIsLive())request('release',{url:s.url,position:at}).catch(()=>{});
   shut(s);views.delete(v);clear(s);leave(s,at)},
  // A continued film or episode: where to start, and whether to start at all.
  start(kind,id){if(!begin||begin.kind!==kind||begin.id!==Number(id)||Date.now()>begin.until)return;const at=begin.position;begin=null;return at},
  ready:(kind,playlist,id)=>!!begin&&begin.kind===kind&&begin.playlist===playlist&&begin.id===Number(id)&&Date.now()<begin.until,
  event(m){
   if(m.stop){
    for(const s of views.values())if(s.lease===m.stop||s.view.embeddedMpvPlayer?.()?.session?.()?.id===m.stop){hold(s,m.by,standing(s));return}
    if(!desktop)request('release',{id:m.stop}).catch(()=>{});
   }
   if(m.offer)offered(m.offer);
   if(m.done&&m.done===offerId){offerCard?.remove();offerCard=null}
  }
 };
 // Continue on another device.
 const clock=n=>{n=Math.floor(n);const h=Math.floor(n/3600),t=String(Math.floor(n/60)%60),x=String(n%60).padStart(2,'0');return h?h+':'+t.padStart(2,'0')+':'+x:t+':'+x};
 let offerCard=null,offerId=null;
 function offered(o){
  if(offerId===o.id)return;offerId=o.id;offerCard?.remove();const text='Continue “'+o.title+'”'+(o.live?'':' at '+clock(o.position))+' from '+o.from+'?';
  const yes=async()=>{
   const busy=toast('Taking over from '+o.from+'…',[],0);
   try{const r=await request('accept',{id:o.id});await go(r)}catch(e){toast(plain(e))}finally{busy.remove()}
  },no=()=>request('accept',{id:o.id,no:true}).catch(()=>{});
  // Where something plays already, ask in a window.
  if(desktop&&[...players.values()].some(p=>p.session)){
   let run=no;const s=show('Continue here?',null,()=>run()),b=choice('Play here',()=>{run=yes;s.close()});b.classList.add('craft-main');s.body.append(el('p','craft-say',text),b,choice('Not now',()=>s.close()));return;
  }
  offerCard=toast(text,[['Play here',yes],['Not now',no]],0);offerCard.classList.add('craft-offer');offerCard.lastChild.remove();
 }
 async function go({item,title,position}){
  const router=window.craftRouter;if(!router)throw Error('Open the library first.');
  if(document.fullscreenElement)await document.exitFullscreen().catch(()=>{});
  if(item.kind==='m3u')return router.navigate(['/workspace','playlists',item.playlist,'all'],{state:{openM3uChannelUrl:item.url}});
  if(item.kind==='live')return router.navigate(['/workspace','xtreams',item.playlist,'live'],{state:{openXtreamLiveItemId:item.id,openXtreamLivePlaylistId:item.playlist,openXtreamLiveTitle:title}});
  begin={...item,position,until:Date.now()+60000};
  for(const s of views.values()){s.resume=0;s.heldAt=undefined}
  const film=item.kind==='vod',id=film?item.id:item.series,type=film?'movie':'series';
  const state={collectionViewState:{scope:'all'},openCollectionDetailItem:{item:{uid:'xtream::'+item.playlist+'::'+type+':'+id,name:title,contentType:type,sourceType:'xtream',playlistId:item.playlist,playlistName:'',posterUrl:null,xtreamId:id},
   ...(film?{}:{seriesResume:{seriesXtreamId:item.series,contentXtreamId:item.id,seasonNumber:item.season,episodeNumber:item.episode}})}};
  // The page opens the item when it is entered.
  if(location.pathname==='/workspace/global-recent')await router.navigate(['/workspace','dashboard']);
  return router.navigate(['/workspace','global-recent'],{state});
 }
 async function openContinue(p){
  const s=show('Continue on',p);s.body.append(el('p','craft-say','Looking for devices…'));
  try{
   const rows=await request('targets');s.body.replaceChildren();
   if(!rows.length)s.body.append(el('p','craft-say','No other device has used this library yet. Start the server in the settings and open its address on your phone or tablet.'));
   for(const t of rows){
    const b=choice(t.name,async()=>{
     const state=stateOf(p);if(!state)return;for(const x of s.body.querySelectorAll('button'))x.disabled=true;
     try{
      await request('offer',{to:t.id,...details(state),from:state.view.embeddedMpvPlayer?.()?.session?.()?.id||state.lease||leaseId()});
      s.body.replaceChildren(el('p','craft-say',t.online?'Tap “Play here” on '+t.name+'. This one plays on until then.':t.name+' is asleep. Open IPTVCraft there and tap “Play here”.'),choice('Done',()=>s.close()));
     }catch(e){s.body.replaceChildren(el('p','craft-say',plain(e)),choice('Close',()=>s.close()))}
    });
    b.dataset.target=t.id;b.append(el('small','',t.online?'Ready':'Asleep'));s.body.append(b);
   }
  }catch(e){s.body.replaceChildren(el('p','craft-say',plain(e)))}
 }
 // A device waits for news while it is in use. The PC gets them pushed.
 let linking=false,known=false,seen=false,abort=null,tried=Date.now();
 async function link(){
  if(desktop||off||linking)return;linking=true;known=false;let fails=0;
  const used=()=>document.visibilityState==='visible'||[...views.values()].some(s=>s.lease);
  try{
   const m=await request('offered');if(m.offer)streams.event(m);known=seen=true;
   while(!off&&used()){
    abort=new AbortController();const limit=setTimeout(()=>abort.abort(),40000);
    try{const list=await request('wait',{known},{signal:abort.signal});known=true;fails=0;for(const m of list||[])streams.event(m)}
    catch(e){if(e.off)break;if(used())await pause(Math.min(60000,1000*2**Math.min(6,fails++)))}
    finally{clearTimeout(limit)}
   }
  }catch{}finally{linking=false}
 }
 if(!desktop){
  document.addEventListener('visibilitychange',()=>{if(document.visibilityState==='visible')link();else if(![...views.values()].some(s=>s.lease))abort?.abort()});
  addEventListener('pagehide',()=>{for(const s of views.values())if(s.lease)request('release',{id:s.lease,position:standing(s)},{keepalive:true}).catch(()=>{})});
 }
 // Two buttons beside CC.
 function moreButtons(p){
  const make=(title,icon,run)=>{const b=el('button','craft-tool');b.type='button';b.title=title;b.setAttribute('aria-label',title);b.append(svg(icon));for(const t of ['pointerdown','pointerup','dblclick'])b.addEventListener(t,e=>e.stopPropagation());b.onclick=e=>{e.preventDefault();e.stopPropagation();run(p)};return b};
  if(typeof p.owner.session==='function'&&!p.tuneButton){p.tuneButton=make('Picture and sound','M3 17v2h6v-2zM3 5v2h10V5zm10 16v-2h8v-2h-8v-2h-2v6zM7 9v2H3v2h4v2h2V9zm14 4v-2H11v2zm-6-4h2V7h4V5h-4V3h-2z',openTune);litTune(p)}
  if(p.targets===undefined){p.targets=false;request('targets').then(r=>{p.targets=r.length>0}).catch(()=>{})}
  if(p.targets&&!p.moveButton)p.moveButton=make('Continue on another device','M4 6h18V4H4a2 2 0 0 0-2 2v11H0v3h14v-3H4zm19 2h-6a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h6a1 1 0 0 0 1-1V9a1 1 0 0 0-1-1zm-1 9h-4v-7h4z',openContinue);
  let last=p.cc;const place=p.cc?.parentElement;if(!place||p.cc.classList.contains('craft-native'))return;
  for(const b of [p.tuneButton,p.moveButton])if(b){if(b.previousSibling!==last||b.parentElement!==place)last.after(b);last=b}
 }

 // Source health.
 const words={ok:['Works','good'],file:['File on this PC','good'],expired:['Subscription expired','bad'],disabled:['Account disabled','bad'],auth:['Access denied. Check the login','bad'],http:['The server returned an error','bad'],timeout:['No answer in time','bad'],network:['Could not connect','bad'],invalid:['The answer is not a playlist or account','bad']};
 const ago=t=>{const d=Math.max(0,Date.now()-t),f=new Intl.RelativeTimeFormat('en',{numeric:'auto'});return d<9e4?'just now':d<54e5?f.format(-Math.round(d/6e4),'minute'):d<792e5?f.format(-Math.round(d/36e5),'hour'):f.format(-Math.round(d/864e5),'day')};
 async function openHealth(){
  let shut=false;const s=show('Source health',null,()=>{shut=true});s.box.classList.add('craft-wide');
  const list=el('div','craft-health'),all=choice('Check all',()=>run());all.classList.add('craft-main');s.body.append(all,list);
  const cards=new Map();
  const paint=r=>{
   const c=cards.get(r.id)||el('article');if(!c.isConnected){list.append(c);cards.set(r.id,c)}c.dataset.state=r.busy?'busy':r.state||'';
   const [word,tone]=r.busy?['Checking…','']:words[r.state]||['Not checked yet',''],head=el('div','craft-health-head'),days=r.expires?Math.ceil((r.expires-Date.now())/864e5):null;
   const soon=days!==null&&days<=7&&r.state!=='expired',pill=el('span','craft-pill '+(soon&&tone==='good'?'warn':tone),soon&&tone==='good'?days<=1?'Expires today':'Expires in '+days+' days':word+(r.state==='http'&&r.status?' ('+r.status+')':''));
   head.append(el('strong','',r.title),pill);const lines=[];
   lines.push([r.type,r.items?r.items.toLocaleString('en')+' items':'',r.refreshed?'refreshed '+ago(r.refreshed):''].filter(Boolean).join(' · '));
   if(!r.busy&&r.at)lines.push([r.ms!==undefined?'answered in '+(r.ms<1000?r.ms+' ms':(r.ms/1000).toFixed(1)+' s'):'',r.max?r.active+' of '+r.max+(r.max===1?' stream':' streams')+' in use':'',r.expires?(r.expires<Date.now()?'expired ':'expires ')+new Date(r.expires).toLocaleDateString('en',{day:'numeric',month:'short',year:'numeric'}):'','checked '+ago(r.at)].filter(Boolean).join(' · '));
   if(r.failed&&r.error&&r.state==='ok')lines.push('Last problem '+ago(r.failed)+': '+(words[r.error]?.[0]||'unknown'));
   else if(r.ok&&r.state!=='ok'&&r.state!=='file')lines.push('Last worked '+ago(r.ok));
   const again=choice('Check',()=>one(r));again.disabled=!!r.busy;again.setAttribute('aria-label','Check '+r.title);
   const text=el('div','craft-health-text');for(const l of lines)if(l)text.append(el('small','',l));
   const row=el('div','craft-health-row');row.append(text,again);c.replaceChildren(head,row);
  };
  const one=async r=>{paint({...r,busy:true});try{Object.assign(r,await request('check',{id:r.id}))}catch(e){r.state='network'}if(!shut)paint(r)};
  let rows=[];
  async function run(){all.disabled=true;const queue=[...rows];await Promise.all([1,2,3,4].map(async()=>{while(queue.length&&!shut)await one(queue.shift())}));all.disabled=false}
  try{rows=await request('health');if(!rows.length)list.append(el('p','craft-say','No sources yet.'));rows.forEach(paint);const old=rows.filter(r=>!r.at||Date.now()-r.at>36e5);if(old.length)run()}catch(e){list.append(el('p','craft-say',plain(e)))}
 }
 function healthButton(){
  // Signed in only now, or for the first time.
  if(!desktop&&!seen&&!off&&Date.now()-tried>4000){tried=Date.now();link()}
  if(location.pathname!=='/workspace/sources'||document.querySelector('.craft-health-open')||(desktop?!window.craftCall:off))return;
  if(!desktop&&!seen)return;
  const head=document.querySelector('app-workspace-sources .sources-header__actions');if(!head)return;
  const b=el('button','craft-health-open');b.type='button';b.append(svg('M10.5 13H8v-3h2.5V7.5h3V10H16v3h-2.5v2.5h-3zM12 2 4 5v6.1c0 5 3.4 9.7 8 10.9 4.600-1.200 8-5.900 8-10.900V5z'),el('span','','Source health'));b.onclick=openHealth;head.prepend(b);
 }
 if(desktop)setTimeout(()=>request('notices').then(async rows=>{
  const day=new Date().toDateString();let seen;try{seen=localStorage.getItem('craft.expiry')}catch{}if(!rows.length||seen===day)return;
  const all=await request('health'),row=rows.map(r=>({...r,title:all.find(a=>a.id===r.id)?.title})).filter(r=>r.title).sort((a,b)=>a.expires-b.expires)[0];if(!row)return;
  try{localStorage.setItem('craft.expiry',day)}catch{}
  const days=Math.ceil((row.expires-Date.now())/864e5);toast('“'+row.title+'” expires '+(days<=1?'today':'in '+days+' days')+'.',[['Details',openHealth]],30000);
 }).catch(()=>{}),6000);
