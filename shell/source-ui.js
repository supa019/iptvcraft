// Place intervals on a shared horizontal scale, adding lanes on overlap.
function timeline(output,rows){
 const start=Math.min(...rows.map(r=>r.start));
 const end=Math.max(...rows.map(r=>r.stop));
 const scale=Math.min(200/3600000,32000/(end-start));
 const lanes=new Map();
 output.style.cssText='display:grid;overflow:auto;max-width:78vw;padding:0;gap:3px';
 let lane=0;
 for(const [index,r] of rows.entries()){
  if(!lanes.has(r.channel))lanes.set(r.channel,[]);
  const group=lanes.get(r.channel);
  let slot=group.find(x=>x.stop<=r.start);
  if(!slot){slot={row:++lane};group.push(slot);}
  slot.stop=r.stop;
  const li=output.children[index];
  li.title=li.textContent;
  li.style.cssText='grid-column:1;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;background:#236386;color:white;line-height:2.2';
  li.style.gridRow=String(slot.row);
  li.style.marginLeft=(r.start-start)*scale+'px';
  li.style.width=Math.max(1,(r.stop-r.start)*scale-2)+'px';
 }
}
export function mountSources(api){
 const dialog=document.createElement('dialog');
 dialog.setAttribute('aria-label','Playlists and guide');
 dialog.innerHTML=`<form method="dialog"><button>Close</button></form>
 <h2>Playlists and guide</h2>
 <label>Saved <select id="saved"></select></label>
 <button id="refresh">Refresh</button> <button id="change">Edit</button> <button id="everything">Remove all</button> <button id="cancel">Cancel</button> <button id="remove">Remove</button>
 <form id="edit">
 <p><input name="id" placeholder="Source name" required maxlength="120">
 <select name="kind"><option value="m3u">M3U</option><option value="xtream">Xtream</option><option value="stalker">Stalker portal</option><option value="xmltv">XMLTV</option></select></p>
 <p><input type="url" name="url" placeholder="Source URL"> or <input type="file" name="file" accept=".m3u,.m3u8,.xml,.gz"></p>
 <p><input name="username" placeholder="Username"><input name="password" type="password" placeholder="Password"><input name="mac" placeholder="Portal MAC"></p>
 <p><input name="agent" placeholder="User-Agent"><input name="referer" placeholder="Referer"><input name="origin" placeholder="Origin"></p>
 <label>Shift (hours) <input name="shift" type="number" min="-48" max="48" step="0.25" value="0"></label>
 <label><input name="auto" type="checkbox">Refresh every 12 hours</label>
 <button value="probe">Test</button> <button value="save">Save</button></form>
 <p role="status"></p>
 <input type="search" placeholder="Filter titles"> <select id="layout"><option>List</option><option>Timeline</option></select> <button id="guides">Search all guides</button> <button id="advertised" hidden>Add its guide</button> <button id="portal" hidden>Search portal</button>
 <div id="mapping" hidden><select aria-label="Playlist entry"></select><select aria-label="Guide channel"></select><button>Map channel</button><button>Remove mapping</button><button>Show programmes</button></div>
 <ol></ol>`;
 document.body.append(dialog);
 const el=s=>dialog.querySelector(s),select=el('#saved'),form=el('#edit'),status=el('[role=status]'),output=el('ol');
 let active,sequence=0;
 const [entry,channel]=dialog.querySelectorAll('#mapping select');
 const [map,unmap,show]=dialog.querySelectorAll('#mapping button');
 map.onclick=async()=>{
  if(!channel.value||!entry.value)return;
  try{
   await api.assign(select.value,entry.value,...JSON.parse(channel.value));
   status.textContent='Channel mapped';
  }catch{status.textContent='Mapping unavailable';}
 };
 unmap.onclick=async()=>{
  if(!entry.value)return;
  try{await api.unassign(select.value,entry.value);status.textContent='Mapping removed';}
  catch{status.textContent='Mapping unavailable';}
 };
 el('#guides').onclick=async()=>{
  const query=el('[type=search]').value.trim();
  if(!query)return;
  const seq=++sequence,rows=await api.searchGuides(query);
  if(seq!==sequence)return;
  output.style.cssText='';
  output.replaceChildren(...rows.map(p=>{
   const li=document.createElement('li');
   li.textContent=(p.name||p.channel)+' · '+new Date(p.start).toLocaleString()+' · '+p.title+' · '+p.guide;
   return li;
  }));
  status.textContent=rows.length+' programmes in all guides';
 };
 el('#advertised').onclick=()=>{const id=select.value;if(id)execute(id,()=>api.addGuides(id));};
 el('#portal').onclick=()=>{
  const id=select.value,query=el('[type=search]').value.trim();
  if(id&&query)execute(id,()=>api.find(id,query));
 };
 show.onclick=async()=>{
  if(!entry.value)return;
  const rows=await api.guideFor(select.value,entry.value);
  output.style.cssText='';
  output.replaceChildren(...rows.slice(0,250).map(row=>{
   const li=document.createElement('li');
   li.textContent=new Date(row.start).toLocaleString()+' - '+row.title;
   return li;
  }));
  status.textContent=rows.length+' programmes';
 };
 function choices(id){
  select.replaceChildren(...api.list().map(key=>new Option(key,key)));
  if(api.list().includes(id))select.value=id;
  display();
 }
 async function display(){
  const seq=++sequence;
  const id=select.value;
  output.replaceChildren();
  output.style.cssText='';
  el('#mapping').hidden=true;
  if(!id)return;
  const data=api.read(id),guide=data.config.kind==='xmltv',query=el('[type=search]').value.toLowerCase();
  const rows=guide?await api.programs(id,{query}):data.items.filter(x=>!api.concealed(id,x)&&x.title.toLowerCase().includes(query));
  el('#advertised').hidden=!data.guides?.length;
  el('#portal').hidden=data.config.kind!=='stalker';
  if(seq!==sequence)return;
  if(!guide){
   entry.replaceChildren(...rows.slice(0,250).map(r=>new Option(r.title,r.id)));
   const options=[];
   for(const guideId of api.list()){
    for(const c of api.read(guideId).channels||[])options.push(new Option(guideId+' / '+c.name,JSON.stringify([guideId,c.id])));
   }
   channel.replaceChildren(...options);
   el('#mapping').hidden=!options.length;
  }
  if(guide&&el('#layout').value==='Timeline')rows.sort((a,b)=>a.channel.localeCompare(b.channel)||a.start-b.start);
  status.textContent=rows.length+' entries'+(api.fresh(id)?'':' (stale)')+(data.partial?' (first portal pages, use Search portal for more)':'');
  for(const item of rows.slice(0,250)){
   const li=document.createElement('li');
   li.textContent=guide?item.channel+' · '+new Date(item.start).toLocaleString()+' – '+new Date(item.stop).toLocaleTimeString()+' · '+item.title:item.title;
   output.append(li);
  }
  if(guide&&rows.length&&el('#layout').value==='Timeline')timeline(output,rows.slice(0,250));
 }
 async function execute(id,job){
  if(active)return;
  active=id;status.textContent='Loading…';
  try{
   const result=await job();
   choices(id);
   status.textContent=typeof result==='number'?result+' entries':'Removed';
  }catch(e){
   status.textContent=e.name==='AbortError'?'Cancelled':'Source unavailable or invalid. Previous data retained.';
  }finally{active=null;}
 }
 form.onsubmit=e=>{
  e.preventDefault();
  const f=new FormData(form),file=f.get('file'),selected=file.name?file:undefined;
  const c={id:f.get('id').trim(),kind:f.get('kind'),auto:f.has('auto'),shift:Number(f.get('shift')),headers:{}};
  for(const field of ['url','username','password','mac'])if(f.get(field))c[field]=f.get(field);
  for(const [key,name] of [['agent','User-Agent'],['referer','Referer'],['origin','Origin']])if(f.get(key))c.headers[name]=f.get(key);
  execute(c.id,()=>e.submitter?.value==='probe'?api.probe(c,selected):api.run(c,{file:selected}));
 };
 select.onchange=display;el('[type=search]').oninput=display;el('#layout').onchange=display;
 el('#refresh').onclick=()=>{
  if(!select.value)return;
  const c=api.read(select.value).config;
  if(c.filename){
   form.elements.namedItem('id').value=c.id;
   form.elements.namedItem('kind').value=c.kind;
   status.textContent='Select the updated file and save.';
   form.elements.namedItem('file').click();
  }else execute(select.value,()=>api.refresh(select.value));
 };
 el('#change').onclick=()=>{
  if(!select.value)return;
  const c=api.read(select.value).config;
  form.reset();
  for(const name of ['id','kind','url','username','password','mac','shift'])if(c[name]!=null)form.elements.namedItem(name).value=c[name];
  for(const [key,name] of [['agent','User-Agent'],['referer','Referer'],['origin','Origin']])form.elements.namedItem(key).value=c.headers?.[name]||'';
  form.elements.namedItem('auto').checked=!!c.auto;
  status.textContent='Change the fields and save.';
 };
 el('#everything').onclick=()=>{
  const ids=api.list();
  if(ids.length&&confirm('Remove all '+ids.length+' saved sources?'))execute(ids[0],async()=>{for(const id of ids)await api.remove(id);});
 };
 el('#remove').onclick=()=>{if(select.value&&confirm('Remove saved source?'))execute(select.value,()=>api.remove(select.value));};
 el('#cancel').onclick=()=>api.cancel(active||select.value);
 dialog.onclose=()=>{if(dialog.open)return;if(active)api.cancel(active);form.reset();};
 document.addEventListener('keydown',event=>{
  if(event.ctrlKey&&event.shiftKey&&event.code==='KeyG'){event.preventDefault();choices(select.value);dialog.showModal();}
 });
 api.subscribe((id,state)=>{if(dialog.open&&state==='ready'&&select.value===id)display();});
 api.schedule();
 const timer=setInterval(()=>api.schedule(),60000);
 window.addEventListener('pagehide',()=>clearInterval(timer),{once:true});
}
