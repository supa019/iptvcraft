window.checkProfile=async library=>{
 const assert=(condition,label)=>{if(!condition)throw Error(label)};
 const counts=await library.counts();
 const marker=localStorage.getItem('fixture');
 let label='Empty';
 if(counts.content){
  assert(marker==='東京','local');
  const request=indexedDB.open('ngStorage');
  const db=await new Promise((ok,fail)=>{request.onsuccess=()=>ok(request.result);request.onerror=fail});
  const read=db.transaction('localStorage').objectStore('localStorage').get('settings');
  const settings=await new Promise((ok,fail)=>{read.onsuccess=()=>ok(read.result);read.onerror=fail});
  db.close();
  assert(settings.player==='mpv'&&settings.language==='fr','indexedDB');
  assert(counts.content===2&&counts.playlists===1&&counts.playback_positions===1,'counts');
  assert(window.iptvcraft.catalog.preferences().player==='mpv'&&window.iptvcraft.catalog.preferences().layout==='grid','catalog defaults');
  const preference=await library.dbGetAppState('liveTv');
  assert(preference.layout==='grid'&&preference.player==='mpv','preferences');
  document.dispatchEvent(new KeyboardEvent('keydown',{ctrlKey:true,shiftKey:true,code:'KeyF'}));
  const dialog=document.querySelector('dialog[aria-label="Portable library"]');
  assert(dialog.open,'shortcut');
  const form=dialog.querySelector('#find');
  form.elements[0].value='Café';
  form.requestSubmit();
  for(let i=0;i<100&&!dialog.querySelector('li');i++)await new Promise(r=>setTimeout(r,25));
  assert(dialog.querySelectorAll('li').length===1&&dialog.querySelector('li').textContent==='Café 東京 One','rendered search');
  const closed=new Promise(r=>dialog.addEventListener('close',r,{once:true}));
  dialog.close();
  await closed;
  const rows=await library.dbGlobalSearch('café');
  assert(rows.length===1&&rows[0].title==='Café 東京 One','locked FTS');
  assert((await library.dbSearchContent('p','東京')).length===1,'unicode');
  assert(!(await library.dbSearchContent('other','Café')).length,'scope');
  assert(!(await library.dbGlobalSearch("' OR 1=1 --")).length,'literal');
  let denied=false;
  try{await library.dbGetAppState('parental-lock:pin');}catch{denied=true;}
  assert(denied,'private state');
  denied=false;
  try{await library.unlock('1111')}catch{denied=true;}
  assert(denied,'wrong pin');
  await new Promise(r=>setTimeout(r,1050));
  await library.unlock('4826');
  assert((await library.dbGlobalSearch('Café')).length===2,'pin');
  await library.lock();
  assert((await library.dbGlobalSearch('Café')).length===1,'relock');
  const n=await library.dbGetAppState('windowZoom')??0;
  await library.dbSetAppState('windowZoom',n+1);
  label='Library '+(n+1);
 }else{
  assert(!marker&&!(await library.dbGetAppState('liveTv')),'leak');
  assert(!(await library.dbGlobalSearch('café')).length,'empty');
 }
 for(let i=0;i<100&&!document.querySelector('app-root[ng-version]');i++)await new Promise(r=>setTimeout(r,50));
 assert(document.querySelector('app-root[ng-version]'),'Angular');
 document.title='Profile OK '+label;
};

